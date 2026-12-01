#include "pdfpagesview.h"

#include "lookmap.h"

#include "pdfviewmodel.h"
#include "picturecache.h"

#include <QAbstractItemModel>
#include <QCoreApplication>

#include <cmath>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using pdfview::PdfViewModel;
using pdfview::PdfVisiblePages;
using namespace Qt::StringLiterals;

namespace pdfgeometry {

QRectF Viewport::toView(QRectF content) const
{
    const QPointF topLeft = (content.topLeft() - origin) * scale + origin - scroll;
    return QRectF(topLeft, content.size() * scale);
}

QRectF onPage(QRectF fraction, QRectF page)
{
    return QRectF(page.x() + fraction.x() * page.width(), page.y() + fraction.y() * page.height(),
                  fraction.width() * page.width(), fraction.height() * page.height());
}

QRectF snapped(QRectF r, double scale)
{
    const auto snap = [scale](double v) { return std::round(v * scale) / scale; };
    return QRectF(snap(r.x()), snap(r.y()), snap(r.width()), snap(r.height()));
}

} // namespace pdfgeometry

namespace {

constexpr ColorField<PdfPagesLook> kColors[] = {{"background", &PdfPagesLook::background},
                                                {"paper", &PdfPagesLook::paper},
                                                {"border", &PdfPagesLook::border},
                                                {"hit", &PdfPagesLook::hit},
                                                {"selection", &PdfPagesLook::selection}};

at::Rect rectOf(QRectF r, at::Rect bounds)
{
    return at::Rect::fromXYWH(bounds.left() + float(r.x()), bounds.top() + float(r.y()), float(r.width()),
                              float(r.height()));
}

QRectF boxOf(const QVariant &entry)
{
    const QVariantMap m = entry.toMap();
    return QRectF(m.value(u"x"_s).toDouble(), m.value(u"y"_s).toDouble(), m.value(u"width"_s).toDouble(),
                  m.value(u"height"_s).toDouble());
}

} // namespace

PdfPagesLook PdfPagesLook::fromMap(const QVariantMap &map)
{
    PdfPagesLook look; // (colours and the frame)
    for (const auto &[key, field] : kColors)
        look.*field = colorAt(map, QString::fromLatin1(key), look.*field);
    look.frame = map.value(u"frame"_s, true).toBool();
    return look;
}

PdfPagesView::PdfPagesView(at::Context<PdfPagesView> &cx, PdfViewModel *model)
    : m_model(model)
{
    at::App *app = &cx.app();
    const at::EntityId id = cx.entityId();
    auto redraw = [app, id] { app->updateEntity<PdfPagesView>(id, [](PdfPagesView &, at::Context<PdfPagesView> &c) { c.notify(); }); };
    m_connections.push_back(QObject::connect(&m_pictures, &pdfview::PdfPagePictures::changed, &m_pictures, redraw));
    if (!model)
        return;
    // (The visible pages change with the viewport the host tells, or with the model's layout: no
    // signal of PdfVisiblePages' own is needed.)
    for (const auto signal : {&PdfViewModel::layoutChanged, &PdfViewModel::detailChanged, &PdfViewModel::searchChanged,
                              &PdfViewModel::selectionChanged, &PdfViewModel::statusChanged})
        m_connections.push_back(QObject::connect(model, signal, model, redraw));
}

PdfPagesView::~PdfPagesView()
{
    for (const QMetaObject::Connection &c : m_connections)
        QObject::disconnect(c);
}

void PdfPagesView::setLook(PdfPagesLook look, at::Context<PdfPagesView> &cx)
{
    m_look = look;
    cx.notify();
}

void PdfPagesView::command(const QString &name, const QVariantMap &args, at::Context<PdfPagesView> &cx)
{
    if (name != u"viewport")
        return;
    m_viewport.scroll = QPointF(args.value(u"x"_s).toDouble(), args.value(u"y"_s).toDouble());
    m_viewport.scale = args.value(u"scale"_s, 1.0).toDouble();
    m_viewport.origin = QPointF(args.value(u"originX"_s).toDouble(), args.value(u"originY"_s).toDouble());
    cx.notify();
}

std::optional<at::Rect> PdfPagesView::pageBounds(int page) const
{
    const auto it = m_pages.constFind(page);
    return it == m_pages.cend() ? std::nullopt : std::optional<at::Rect>(*it);
}

at::AnyElement PdfPagesView::render(at::Window &, at::Context<PdfPagesView> &)
{
    PdfPagesView *self = this;
    return at::div()
            .id(u"pdfpages")
            .sizeFull()
            .bg(m_look.background)
            .ariaHidden() // (the pages' QML delegates name them for screen readers)
            .child(at::canvas([self](at::Rect b, at::Window &w, at::App &) { self->paint(b, w); }).absolute().inset(0));
}

// The pages near the view, each with its pictures, hits and selection; the pictures of pages no
// longer drawn let go.
void PdfPagesView::paint(at::Rect bounds, at::Window &window)
{
    m_pages.clear();
    m_details.clear();
    QSet<QString> slots;
    if (m_model && m_model->status() == PdfViewModel::Status::Ready) {
        const QAbstractItemModel *pages = m_model->pages();
        for (int row = 0; row < pages->rowCount(); ++row)
            paintPage(row, bounds, window, slots);
    }
    m_pictures.keep(slots);
    for (auto it = m_shown.begin(); it != m_shown.end();)
        it = slots.contains(it.key()) ? std::next(it) : m_shown.erase(it);
}

PdfPagesView::Row PdfPagesView::rowAt(int row) const
{
    const QAbstractItemModel *pages = m_model->pages();
    const QModelIndex index = pages->index(row, 0);
    const auto value = [&](PdfVisiblePages::Role role) { return pages->data(index, role); };
    return {value(PdfVisiblePages::PageRole).toInt(),
            QRectF(value(PdfVisiblePages::XRole).toDouble(), value(PdfVisiblePages::YRole).toDouble(),
                   value(PdfVisiblePages::WidthRole).toDouble(), value(PdfVisiblePages::HeightRole).toDouble()),
            QSizeF(value(PdfVisiblePages::BaseWidthRole).toDouble(), value(PdfVisiblePages::BaseHeightRole).toDouble()),
            value(PdfVisiblePages::DetailUrlRole).toUrl(), value(PdfVisiblePages::DetailBoxRole).toRectF()};
}

void PdfPagesView::paintPage(int row, at::Rect bounds, at::Window &window, QSet<QString> &slots)
{
    const Row r = rowAt(row);
    // (On whole device pixels, as Qt Quick places the page's Rectangle: a frame not smeared.)
    const QRectF shown = pdfgeometry::snapped(m_viewport.toView(r.content), window.scaleFactor());
    if (!shown.intersects(QRectF(0, 0, bounds.width(), bounds.height())))
        return;
    const at::Rect paper = rectOf(shown, bounds);
    m_pages.insert(r.page, paper);
    // The frame over the background, the paper inside it (as the Rectangle: its translucent border
    // is not blended over the white); unframed, the paper to its edge.
    const double inset = m_look.frame ? 1 : 0;
    if (m_look.frame)
        window.paintQuad(paper, std::nullopt, at::Edges::all(1), m_look.border, {});
    const at::Rect inside = rectOf(shown.adjusted(inset, inset, -inset, -inset), bounds);
    window.paintQuad(inside, at::Background::solid(m_look.paper), {}, {}, {});
    const QString base = QString::number(r.page) + u"/base"_s;
    slots.insert(base);
    if (const auto image = pictureOf(base, m_model->pageUrl(r.page), r.base, window.scaleFactor()))
        window.paintPicture(inside, {}, image);
    if (r.detailBox.width() > 0 && !r.detailUrl.isEmpty())
        paintDetail(r, bounds, window, slots);
    paintMarks(r.page, shown, bounds, window);
}

// The visible part at full resolution, zoomed in (only once drawn for this box: an older one would
// sit at another place).
void PdfPagesView::paintDetail(const Row &r, at::Rect bounds, at::Window &window, QSet<QString> &slots)
{
    const QString detail = QString::number(r.page) + u"/detail"_s;
    slots.insert(detail);
    const float scale = window.scaleFactor();
    const auto image = pictureOf(detail, r.detailUrl, r.detailBox.size(), scale);
    if (!image || !m_pictures.current(detail, r.detailUrl, (r.detailBox.size() * scale).toSize()))
        return;
    window.paintPicture(rectOf(m_viewport.toView(r.detailBox.translated(r.content.topLeft())), bounds), {}, image);
    m_details.insert(r.page);
}

// The search's hits (the current one with its border) and the selected text over the page.
void PdfPagesView::paintMarks(int page, QRectF shown, at::Rect bounds, at::Window &window) const
{
    for (const QVariant &hit : m_model->hitRects(page)) {
        const bool current = hit.toMap().value(u"current"_s).toBool();
        const QRectF r = pdfgeometry::onPage(boxOf(hit), shown).adjusted(-1, -1, 1, 1);
        window.paintQuad(rectOf(r, bounds), at::Background::solid(m_look.hit.fadedBy(current ? 0.45f : 0.25f)),
                         at::Edges::all(current ? 2.0f : 0.0f), m_look.hit, at::Corners::all(2));
    }
    for (const QVariant &line : m_model->selectionRects(page))
        window.paintQuad(rectOf(pdfgeometry::onPage(boxOf(line), shown), bounds), at::Background::solid(m_look.selection),
                         {}, {}, {});
}

// The slot's picture as Atrament's, made once per picture drawn.
std::shared_ptr<const at::ImageData> PdfPagesView::pictureOf(const QString &slot, const QUrl &url, QSizeF logical,
                                                             float scale)
{
    const QImage image = m_pictures.picture(slot, url, (logical * scale).toSize());
    if (image.isNull())
        return nullptr;
    const QString key = QString::number(image.cacheKey());
    Shown &s = m_shown[slot];
    if (s.key != key) {
        s.key = key;
        s.image = editor::atr::PictureCache::imageData(image);
    }
    return s.image;
}

} // namespace brulion::views::atr
