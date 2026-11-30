#include "canvasboardview.h"

#include "canvas/geometry.h"
#include "canvaseditor.h"
#include "canvasmodels.h"
#include "scene/vectoricon.h"
#include "scene/vectorpath.h"

#include <QColor>

#include <algorithm>
#include <cmath>
#include <string>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using canvasview::CanvasEdgeModel;
using canvasview::CanvasEditor;
using canvasview::CanvasNodeModel;
using namespace Qt::StringLiterals;

namespace canvasboard {

double edgeWidth(double zoom)
{
    const double px = 1 / std::max(0.01, zoom);
    return std::max(1.2 * px, 2.5);
}

double groupBorder(double zoom, bool selected)
{
    return (selected ? 2.5 : 1.5) / std::max(0.01, zoom);
}

Frame snappedFrame(QRectF outer, double border, double scale)
{
    const auto snap = [scale](double v) { return std::round(v * scale) / scale; };
    Frame f;
    f.outer = QRectF(QPointF(snap(outer.left()), snap(outer.top())), QPointF(snap(outer.right()), snap(outer.bottom())));
    // (Never thinner than a device pixel.)
    const auto side = [&](double edge, double inner) { return std::max(1 / scale, std::abs(snap(inner) - snap(edge))); };
    f.left = side(outer.left(), outer.left() + border);
    f.top = side(outer.top(), outer.top() + border);
    f.right = side(outer.right(), outer.right() - border);
    f.bottom = side(outer.bottom(), outer.bottom() - border);
    return f;
}

} // namespace canvasboard

namespace {

constexpr ColorField<CanvasBoardLook> kColors[] = {{"accent", &CanvasBoardLook::accent},
                                                   {"line", &CanvasBoardLook::line},
                                                   {"strongBorder", &CanvasBoardLook::strongBorder},
                                                   {"sunken", &CanvasBoardLook::sunken}};
constexpr SizeField<CanvasBoardLook> kSizes[] = {{"radius", &CanvasBoardLook::radius}};

// An SVG path's data (the board's edges: canvas::edgeShape) as Atrament's path.
at::VectorPath pathOf(const QString &svg)
{
    at::VectorPath path;
    const std::string d = svg.toStdString();
    at::parseSvgPathData(d, path);
    return path;
}

} // namespace

CanvasBoardLook CanvasBoardLook::fromMap(const QVariantMap &map)
{
    CanvasBoardLook look = lookFields(map, kColors, kSizes);
    look.dark = map.value(u"dark"_s).toBool();
    return look;
}

CanvasBoardView::CanvasBoardView(at::Context<CanvasBoardView> &cx, CanvasEditor *board)
    : m_board(board)
{
    if (!board)
        return;
    at::App *app = &cx.app();
    const at::EntityId id = cx.entityId();
    auto redraw = [app, id] {
        app->updateEntity<CanvasBoardView>(id, [](CanvasBoardView &, at::Context<CanvasBoardView> &c) { c.notify(); });
    };
    // (The cards' and edges' lists in view follow the content, the view and the selection: these
    // three redraw it.)
    for (const auto signal : {&CanvasEditor::contentChanged, &CanvasEditor::viewChanged, &CanvasEditor::selectionChanged})
        m_connections.push_back(QObject::connect(board, signal, board, redraw));
}

CanvasBoardView::~CanvasBoardView()
{
    for (const QMetaObject::Connection &c : m_connections)
        QObject::disconnect(c);
}

void CanvasBoardView::setLook(CanvasBoardLook look, at::Context<CanvasBoardView> &cx)
{
    m_look = look;
    cx.notify();
}

std::optional<at::Rect> CanvasBoardView::partBounds(int row, Part part) const
{
    const std::vector<Drawn> &drawn = part == Part::Edge ? m_edges : m_groups;
    const auto it = std::ranges::find(drawn, row, &Drawn::row);
    return it == drawn.end() ? std::nullopt : std::optional<at::Rect>(it->bounds);
}

at::AnyElement CanvasBoardView::render(at::Window &, at::Context<CanvasBoardView> &)
{
    CanvasBoardView *self = this;
    return at::div()
            .id(u"canvasboard")
            .sizeFull()
            .ariaHidden() // (the board and the cards speak for the canvas)
            .child(at::canvas([self](at::Rect b, at::Window &w, at::App &) { self->paint(b, w); }).absolute().inset(0));
}

// The groups (under everything), then the edges: the board's world on its camera.
void CanvasBoardView::paint(at::Rect bounds, at::Window &window)
{
    m_groups.clear();
    m_edges.clear();
    if (!m_board)
        return;
    const at::PathTransform t{float(m_board->zoom()),
                              {bounds.left() + float(m_board->panX()), bounds.top() + float(m_board->panY())}};
    paintGroups(window, t);
    paintEdges(window, t);
}

at::Color CanvasBoardView::tinted(const QString &canvasColor, at::Color fallback) const
{
    const QColor c(canvas::colorHex(canvasColor, m_look.dark));
    return c.isValid() ? at::Color{float(c.redF()), float(c.greenF()), float(c.blueF()), 1.0f} : fallback;
}

// A group's frame (CanvasCard.qml's groupFrame): its fill, its border; rounded as Theme.radiusLg in
// canvas units (the world is scaled).
void CanvasBoardView::paintGroups(at::Window &window, const at::PathTransform &t)
{
    const CanvasNodeModel *nodes = m_board->nodes();
    for (int row = 0; row < nodes->rowCount(); ++row) {
        const QModelIndex i = nodes->index(row, 0);
        if (nodes->data(i, CanvasNodeModel::KindRole).toString() != u"group")
            continue;
        const QRectF world(nodes->data(i, CanvasNodeModel::XRole).toDouble(), nodes->data(i, CanvasNodeModel::YRole).toDouble(),
                           nodes->data(i, CanvasNodeModel::WidthRole).toDouble(),
                           nodes->data(i, CanvasNodeModel::HeightRole).toDouble());
        const bool selected = nodes->data(i, CanvasNodeModel::SelectedRole).toBool();
        const QString color = nodes->data(i, CanvasNodeModel::ColorRole).toString();
        const at::Color tint = tinted(color, at::transparent());
        const bool tinted = tint.a > 0;
        // (As Qt Quick draws a Rectangle without antialiasing in the scaled world: its outer and
        // its inner edges each on whole device pixels — a 1.5 px border is 1 or 2 by side.)
        const at::Point topLeft = t.apply({float(world.left()), float(world.top())});
        const at::Point bottomRight = t.apply({float(world.right()), float(world.bottom())});
        const float width = float(canvasboard::groupBorder(m_board->zoom(), selected)) * t.scale;
        const canvasboard::Frame snapped = canvasboard::snappedFrame(
                QRectF(QPointF(topLeft.x, topLeft.y), QPointF(bottomRight.x, bottomRight.y)), width, window.scaleFactor());
        const at::Rect frame = at::Rect::fromXYWH(float(snapped.outer.x()), float(snapped.outer.y()),
                                                  float(snapped.outer.width()), float(snapped.outer.height()));
        const at::Edges border{float(snapped.top), float(snapped.right), float(snapped.bottom), float(snapped.left)};
        window.paintQuad(frame, at::Background::solid(tinted ? tint.fadedBy(0.08f) : m_look.sunken.fadedBy(0.55f)),
                         border, selected ? m_look.accent : tinted ? tint : m_look.strongBorder,
                         at::Corners::all(m_look.radius * t.scale));
        m_groups.push_back({row, frame});
    }
}

// An edge (CanvasEdge.qml): the selection's ring under it, the curve with round caps, the
// arrowheads filled.
void CanvasBoardView::paintEdges(at::Window &window, const at::PathTransform &t)
{
    const CanvasEdgeModel *edges = m_board->edges();
    const float width = float(canvasboard::edgeWidth(m_board->zoom()));
    const float px = 1 / std::max(0.01f, t.scale);
    for (int row = 0; row < edges->rowCount(); ++row) {
        const QModelIndex i = edges->index(row, 0);
        const at::VectorPath curve = pathOf(edges->data(i, CanvasEdgeModel::PathRole).toString());
        const at::VectorPath arrows = pathOf(edges->data(i, CanvasEdgeModel::ArrowsRole).toString());
        const bool selected = edges->data(i, CanvasEdgeModel::SelectedRole).toBool();
        const at::Color color = selected ? m_look.accent : tinted(edges->data(i, CanvasEdgeModel::ColorRole).toString(), m_look.line);
        at::StrokeStyle style;
        style.cap = at::LineCap::Round;
        if (selected) {
            style.width = width + 6 * px;
            window.strokePath(curve, t, style, m_look.accent.fadedBy(0.4f));
        }
        style.width = width;
        window.strokePath(curve, t, style, color);
        window.fillPath(arrows, t, color);
        const at::Rect box = curve.bounds();
        const at::Point a = t.apply({box.left(), box.top()});
        m_edges.push_back({row, at::Rect::fromXYWH(a.x, a.y, box.width() * t.scale, box.height() * t.scale)});
    }
}

} // namespace brulion::views::atr
