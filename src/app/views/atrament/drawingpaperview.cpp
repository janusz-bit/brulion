#include "drawingpaperview.h"

#include "drawingcanvas.h"
#include "drawingrender.h"
#include "lookmap.h"
#include "picturecache.h"
#include "scene/vectorpath.h"

#include "drawing/drawing.h"
#include "drawing/geometry.h"
#include "drawing/palette.h"

#include <QPainter>

#include <algorithm>
#include <cmath>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using drawingview::DrawingCanvas;
using drawingview::Prepared;
using namespace Qt::StringLiterals;

at::VectorPath vectorPathOf(const QPainterPath &path)
{
    at::VectorPath out;
    const auto point = [](const QPainterPath::Element &e) { return at::Point{float(e.x), float(e.y)}; };
    bool open = false;
    for (int i = 0; i < path.elementCount(); ++i) {
        const QPainterPath::Element e = path.elementAt(i);
        switch (e.type) {
        case QPainterPath::MoveToElement:
            out.moveTo(point(e));
            open = true;
            break;
        case QPainterPath::LineToElement: out.lineTo(point(e)); break;
        case QPainterPath::CurveToElement:
            if (i + 2 < path.elementCount()) {
                out.cubicTo(point(e), point(path.elementAt(i + 1)), point(path.elementAt(i + 2)));
                i += 2;
            }
            break;
        case QPainterPath::CurveToDataElement: break;
        }
    }
    Q_UNUSED(open)
    return out;
}

// An element's paths as Atrament's (made once per version).
struct DrawingPaperView::Paths {
    QString key;
    at::VectorPath area, ink, outline;
    at::VectorPath hatch;
    std::vector<at::VectorPath> heads;
};

namespace {

at::Color colorOf(const QColor &c)
{
    return c.isValid() ? at::Color{float(c.redF()), float(c.greenF()), float(c.blueF()), float(c.alphaF())}
                       : at::transparent();
}

QString versionKey(const Prepared &p)
{
    return p.key + u'/' + QString::number(p.version) + u'/' + QString::number(p.nonce) + u'/'
           + QString::number(p.updated);
}

bool rastered(const drawing::Stroke &e)
{
    return e.type == drawing::ElementType::Text || e.type == drawing::ElementType::Image;
}

// "#rrggbb" of an opaque colour.
QString nameOf(at::Color c)
{
    return QColor::fromRgbF(c.r, c.g, c.b).name();
}

} // namespace

DrawingPaperLook DrawingPaperLook::fromMap(const QVariantMap &map)
{
    DrawingPaperLook look;
    look.newLook = map.value(u"newLook"_s).toBool();
    look.dark = map.value(u"dark"_s).toBool();
    look.ground = colorAt(map, u"ground"_s, look.ground);
    return look;
}

PaperShown paperShown(QStringView paper, bool dark, const DrawingPaperLook &look)
{
    const bool plain = drawing::displayPaper(paper, false) == drawing::DefaultPaper;
    if (!look.newLook || !plain || dark != look.dark)
        return {drawing::displayPaper(paper, dark), drawing::displayRule(dark, paper)};
    const QString ground = nameOf(look.ground);
    // (At night the dark theme's rule, a blue grey on any near-black; by day the rule multiplied
    // into the ground, as on white.)
    return {ground, dark ? drawing::displayRule(true) : drawing::displayRule(false, ground)};
}

DrawingPaperView::DrawingPaperView(at::Context<DrawingPaperView> &cx, DrawingCanvas *canvas)
    : m_canvas(canvas)
{
    if (!canvas)
        return;
    at::App *app = &cx.app();
    const at::EntityId id = cx.entityId();
    auto redraw = [app, id] {
        app->updateEntity<DrawingPaperView>(id, [](DrawingPaperView &, at::Context<DrawingPaperView> &c) { c.notify(); });
    };
    for (const auto signal : {&DrawingCanvas::layerChanged, &DrawingCanvas::viewChanged, &DrawingCanvas::renderChanged})
        m_connections.push_back(QObject::connect(canvas, signal, canvas, redraw));
}

DrawingPaperView::~DrawingPaperView()
{
    for (const QMetaObject::Connection &c : m_connections)
        QObject::disconnect(c);
}

std::optional<at::Rect> DrawingPaperView::partBounds(int index, Part) const
{
    const auto it = std::ranges::find(m_drawn, index, &std::pair<int, at::Rect>::first);
    return it == m_drawn.end() ? std::nullopt : std::optional<at::Rect>(it->second);
}

at::AnyElement DrawingPaperView::render(at::Window &, at::Context<DrawingPaperView> &)
{
    DrawingPaperView *self = this;
    return at::div()
            .id(u"drawingpaper")
            .sizeFull()
            .ariaHidden() // (the canvas over it speaks for the drawing)
            .child(at::canvas([self](at::Rect b, at::Window &w, at::App &) { self->paint(b, w); }).absolute().inset(0));
}

void DrawingPaperView::paint(at::Rect bounds, at::Window &window)
{
    m_drawn.clear();
    m_rules = 0;
    if (!m_canvas)
        return;
    const DrawingCanvas::Layer layer = m_canvas->layer();
    m_scale = float(layer.sceneToItem.m11());
    m_offset = {float(layer.sceneToItem.dx()), float(layer.sceneToItem.dy())};
    paintPaper(bounds, window);
    const QRectF visible = layer.sceneToItem.inverted().mapRect(QRectF(0, 0, bounds.width(), bounds.height()));
    QSet<QString> shown;
    for (qsizetype i = 0; i < layer.prepared->size(); ++i) {
        const Prepared &p = layer.prepared->at(i);
        if (!p.bounds.intersects(visible) || layer.hidden.contains(p.key))
            continue;
        shown.insert(p.key);
        if (rastered(layer.drawing->strokes.at(i)))
            paintRaster(int(i), bounds, window);
        else
            paintElement(int(i), bounds, window);
        const QRectF b = layer.sceneToItem.mapRect(p.bounds);
        m_drawn.push_back({int(i), at::Rect::fromXYWH(bounds.left() + float(b.x()), bounds.top() + float(b.y()),
                                                       float(b.width()), float(b.height()))});
    }
    letGo(shown);
}

// The paths and pictures of elements gone from view let go.
void DrawingPaperView::letGo(const QSet<QString> &shown)
{
    for (auto it = m_paths.begin(); it != m_paths.end();)
        it = shown.contains(it.key()) ? std::next(it) : m_paths.erase(it);
    for (auto it = m_rasters.begin(); it != m_rasters.end();)
        it = shown.contains(it.key()) ? std::next(it) : m_rasters.erase(it);
}

std::vector<double> ruleOffsets(double from, double to, double spacing)
{
    std::vector<double> out;
    // Counted by index: a step added to a huge coordinate would change nothing.
    const double first = std::ceil(from / spacing);
    const double last = std::floor(to / spacing);
    if (!std::isfinite(first) || !std::isfinite(last) || last < first || last - first > 10000)
        return out;
    for (int i = 0; i <= int(last - first); ++i)
        out.push_back((first + i) * spacing);
    return out;
}

// drawingrender.h paintPaper: the colour, then one device pixel per rule at the scene's multiples of
// the spacing (none closer than 6 px).
void DrawingPaperView::paintPaper(at::Rect bounds, at::Window &window)
{
    const DrawingCanvas::Layer layer = m_canvas->layer();
    const drawing::Drawing &d = *layer.drawing;
    const PaperShown shown = paperShown(d.paper, layer.dark, m_look);
    window.paintQuad(bounds, at::Background::solid(colorOf(drawingview::toQColor(shown.paper))), {}, {}, {});
    const double spacing = d.background == drawing::Background::Lines ? drawing::LineSpacing : drawing::GridSpacing;
    if (d.background == drawing::Background::Plain || spacing * m_scale < 6)
        return;
    const at::Color rule = colorOf(drawingview::toQColor(shown.rule));
    const float dpr = window.scaleFactor();
    // (The device pixel a cosmetic line through its middle covers.)
    const auto snap = [dpr](double v) { return float(std::round(v * dpr) / dpr); };
    const QRectF visible = layer.sceneToItem.inverted().mapRect(QRectF(0, 0, bounds.width(), bounds.height()));
    for (const double y : ruleOffsets(visible.top(), visible.bottom(), spacing))
        paintRule(window, at::Rect::fromXYWH(bounds.left(), bounds.top() + snap(y * m_scale + m_offset.y), bounds.width(), 1 / dpr),
                  rule);
    if (d.background != drawing::Background::Grid)
        return;
    for (const double x : ruleOffsets(visible.left(), visible.right(), spacing))
        paintRule(window, at::Rect::fromXYWH(bounds.left() + snap(x * m_scale + m_offset.x), bounds.top(), 1 / dpr, bounds.height()),
                  rule);
}

void DrawingPaperView::paintRule(at::Window &window, at::Rect line, at::Color color)
{
    window.paintQuad(line, at::Background::solid(color), {}, {}, {});
    ++m_rules;
}

const DrawingPaperView::Paths &DrawingPaperView::pathsOf(int index)
{
    const Prepared &p = m_canvas->layer().prepared->at(index);
    const QString key = versionKey(p);
    std::shared_ptr<Paths> &paths = m_paths[p.key];
    if (paths && paths->key == key)
        return *paths;
    paths = std::make_shared<Paths>();
    paths->key = key;
    paths->area = vectorPathOf(p.area);
    paths->ink = vectorPathOf(p.ink);
    paths->outline = vectorPathOf(p.outline);
    for (const QLineF &l : p.hatch) {
        paths->hatch.moveTo({float(l.x1()), float(l.y1())});
        paths->hatch.lineTo({float(l.x2()), float(l.y2())});
    }
    for (const QPainterPath &h : p.heads)
        paths->heads.push_back(vectorPathOf(h));
    return *paths;
}

// drawingrender.h paintElement for paths: a freehand line's area and ink; a shape's fill, then its
// lines — its opacity in its colours.
void DrawingPaperView::paintElement(int index, at::Rect bounds, at::Window &window)
{
    const DrawingCanvas::Layer layer = m_canvas->layer();
    const drawing::Stroke &e = layer.drawing->strokes.at(index);
    const Prepared &p = layer.prepared->at(index);
    const Paths &paths = pathsOf(index);
    const at::PathTransform t{m_scale, {bounds.left() + m_offset.x, bounds.top() + m_offset.y}};
    const at::Color color = colorOf(layer.dark ? p.dark : p.light);
    const at::Color fill = colorOf(layer.dark ? p.fillDark : p.fillLight);
    if (e.type == drawing::ElementType::Freedraw) {
        if (fill.a > 0 && !p.area.isEmpty())
            window.fillPath(paths.area, t, fill);
        window.fillPath(paths.ink, t, color);
        return;
    }
    const float k = float(std::clamp(e.opacity, 0, 100)) / 100;
    if (fill.a > 0)
        paintFill(window, p, paths, t, fill.fadedBy(k));
    paintLines(window, e, p, paths, t, color.fadedBy(k));
}

// A shape's area filled, its hatching (round caps) where it has one.
void DrawingPaperView::paintFill(at::Window &window, const Prepared &p, const Paths &paths, const at::PathTransform &t,
                                 at::Color fill) const
{
    if (!p.area.isEmpty())
        window.fillPath(paths.area, t, fill);
    if (p.hatch.isEmpty())
        return;
    at::StrokeStyle hatch;
    hatch.width = float(std::max(0.05, p.hatchWidth));
    hatch.cap = at::LineCap::Round;
    window.strokePath(paths.hatch, t, hatch, fill);
}

// A shape's outline (round caps and joins, its dashes in scene units) and its arrowheads (filled
// where they are, outlined solid).
void DrawingPaperView::paintLines(at::Window &window, const drawing::Stroke &e, const Prepared &p, const Paths &paths,
                                  const at::PathTransform &t, at::Color ink) const
{
    at::StrokeStyle pen;
    pen.width = float(std::max(0.05, e.width));
    pen.cap = at::LineCap::Round;
    pen.join = at::LineJoin::Round;
    if (!p.outline.isEmpty()) {
        at::StrokeStyle outline = pen;
        for (const double d : drawing::dashPattern(e))
            outline.dashes.push_back(float(d));
        window.strokePath(paths.outline, t, outline, ink);
    }
    for (std::size_t i = 0; i < paths.heads.size(); ++i) {
        if (p.headFilled.value(qsizetype(i)))
            window.fillPath(paths.heads[i], t, ink);
        window.strokePath(paths.heads[i], t, pen, ink);
    }
}

// Text and pictures as DrawingCanvas painted them: a picture of the element's box on whole device
// pixels (made again when the element, the zoom or the theme change).
void DrawingPaperView::paintRaster(int index, at::Rect bounds, at::Window &window)
{
    const DrawingCanvas::Layer layer = m_canvas->layer();
    const Prepared &p = layer.prepared->at(index);
    const float dpr = window.scaleFactor();
    const QRectF box = pixelBox(layer.sceneToItem.mapRect(p.bounds).adjusted(-1, -1, 1, 1), dpr);
    const QString key = versionKey(p) + u'@' + QString::number(m_scale) + (layer.dark ? u"d"_s : u"l"_s) + u'@'
                        + QString::number(dpr);
    Raster &r = m_rasters[p.key];
    if (r.key != key) {
        r.key = key;
        r.image = rasterOf(index, box, dpr);
    }
    if (r.image)
        window.paintPicture(at::Rect::fromXYWH(bounds.left() + float(box.x()), bounds.top() + float(box.y()),
                                               float(box.width()), float(box.height())),
                            {}, r.image);
}

QRectF pixelBox(QRectF exact, double dpr)
{
    return QRectF(QPointF(std::floor(exact.left() * dpr) / dpr, std::floor(exact.top() * dpr) / dpr),
                  QPointF(std::ceil(exact.right() * dpr) / dpr, std::ceil(exact.bottom() * dpr) / dpr));
}

// drawingrender.h paintElement into a picture of `box` (item px) at `dpr`: the same fonts, rotation,
// flips, the backdrop's dark twin (none for a box too large: 16 M pixels).
std::shared_ptr<const at::ImageData> DrawingPaperView::rasterOf(int index, QRectF box, float dpr) const
{
    const QSize pixels(int(std::lround(box.width() * dpr)), int(std::lround(box.height() * dpr)));
    if (pixels.width() <= 0 || pixels.height() <= 0 || qint64(pixels.width()) * pixels.height() > 16'000'000)
        return nullptr;
    const DrawingCanvas::Layer layer = m_canvas->layer();
    const drawing::Stroke &e = layer.drawing->strokes.at(index);
    QImage image(pixels, QImage::Format_ARGB32_Premultiplied);
    image.fill(Qt::transparent);
    QPainter painter(&image);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.setRenderHint(QPainter::TextAntialiasing);
    painter.scale(dpr, dpr);
    painter.translate(-box.topLeft());
    painter.setTransform(layer.sceneToItem, true);
    drawingview::PictureCache pictures;
    const bool darkBackdrop = index == layer.backdrop && layer.dark;
    if (e.type == drawing::ElementType::Image) {
        pictures.insert(e.fileId, m_canvas->picture(e.fileId, false));
        if (darkBackdrop)
            pictures.insert(drawingview::darkPictureKey(e.fileId), m_canvas->picture(e.fileId, true));
    }
    drawingview::paintElement(painter, e, layer.prepared->at(index), layer.dark, layer.drawing->files, pictures,
                              index == layer.backdrop);
    painter.end();
    return editor::atr::PictureCache::imageData(image);
}

} // namespace brulion::views::atr
