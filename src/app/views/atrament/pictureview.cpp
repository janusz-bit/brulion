#include "pictureview.h"

#include "lookmap.h"

#include "picturecache.h"
#include "renderedspans.h"

#include <QCoreApplication>
#include <QMetaObject>

#include <algorithm>
#include <cmath>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using editor::atr::PictureCache;
using editor::atr::u16View;
using namespace Qt::StringLiterals;

namespace picturelayout {

int decodeSide(QSizeF natural, QSizeF box, float scale, bool actual, bool scalable)
{
    if (scalable || natural.isEmpty())
        return PictureCache::MaxSide;
    const int longer = int(std::ceil(std::max(natural.width(), natural.height())));
    const int own = std::min(longer, PictureCache::MaxSide);
    if (actual)
        return own;
    return std::min(own, PictureCache::sideFor(float(box.width()), float(box.height()), scale));
}

Actual actualLayout(QSizeF natural, QSizeF view)
{
    const QSizeF content(std::max(natural.width(), view.width()), std::max(natural.height(), view.height()));
    return {content, QRectF(QPointF((content.width() - natural.width()) / 2, (content.height() - natural.height()) / 2),
                            natural)};
}

QRectF placeIn(QRectF bounds, QSizeF natural, bool actual)
{
    if (!actual || natural.isEmpty())
        return bounds;
    return QRectF(bounds.x() + (bounds.width() - natural.width()) / 2, bounds.y() + (bounds.height() - natural.height()) / 2,
                  natural.width(), natural.height());
}

QRectF matchFrame(QRectF place, QRectF picture)
{
    return QRectF(picture.x() + place.x() * picture.width() - 2, picture.y() + place.y() * picture.height() - 2,
                  place.width() * picture.width() + 4, place.height() * picture.height() + 4);
}

} // namespace picturelayout

namespace {

constexpr ColorField<PictureLook> kColors[] = {{"background", &PictureLook::background},
                                               {"backing", &PictureLook::backing},
                                               {"match", &PictureLook::match},
                                               {"matchFill", &PictureLook::matchFill}};
constexpr SizeField<PictureLook> kSizes[] = {{"matchBorder", &PictureLook::matchBorder},
                                             {"matchRadius", &PictureLook::matchRadius}};
constexpr FlagField<PictureLook> kFlags[] = {{"showBacking", &PictureLook::showBacking},
                                             {"scalable", &PictureLook::scalable},
                                             {"actual", &PictureLook::actual}};

QRectF placeOf(const QVariantMap &m)
{
    return QRectF(m.value(u"x"_s).toDouble(), m.value(u"y"_s).toDouble(), m.value(u"width"_s).toDouble(),
                  m.value(u"height"_s).toDouble());
}

at::Rect rectOf(QRectF r)
{
    return at::Rect::fromXYWH(float(r.x()), float(r.y()), float(r.width()), float(r.height()));
}

QVariantMap statusMap(const PictureView::Status &s)
{
    return {{u"loaded"_s, s.loaded},
            {u"loading"_s, s.loading},
            {u"failed"_s, s.failed},
            {u"width"_s, s.natural.width()},
            {u"height"_s, s.natural.height()}};
}

PictureView::Status statusOf(const PictureCache::Result &r)
{
    // (A picture shown is not loading, even while another size of it decodes.)
    return {r.image != nullptr, r.loading && !r.image, r.failed, r.image ? r.natural : QSize(0, 0)};
}

} // namespace

PictureLook PictureLook::fromMap(const QVariantMap &map)
{
    PictureLook look = lookFields(map, kColors, kSizes); // (no text: no uiFamily)
    for (const auto &[key, field] : kFlags)
        look.*field = map.value(QString::fromLatin1(key), look.*field).toBool();
    look.path = map.value(u"path"_s).toString();
    look.url = map.value(u"url"_s).toUrl();
    const QSizeF natural(map.value(u"naturalWidth"_s).toDouble(), map.value(u"naturalHeight"_s).toDouble());
    look.natural = natural.isEmpty() ? QSizeF() : natural;
    look.matches = mapsAs<QRectF>(map.value(u"matches"_s).toList(), &placeOf);
    return look;
}

PictureView::PictureView(at::Context<PictureView> &cx, QObject *)
    : m_pictures(PictureCache::shared())
    , m_alive(std::make_shared<bool>(true))
{
    at::App *app = &cx.app();
    const at::EntityId id = cx.entityId();
    // A decode finished: drawn again (the frame tells its state).
    m_subscription = m_pictures->subscribe([app, id, alive = std::weak_ptr<bool>(m_alive)] {
        if (alive.expired())
            return;
        app->updateEntity<PictureView>(id, [](PictureView &, at::Context<PictureView> &c) { c.notify(); });
    });
}

PictureView::~PictureView()
{
    m_pictures->unsubscribe(m_subscription);
}

void PictureView::setLook(PictureLook look, at::Context<PictureView> &cx)
{
    // (Another URL of the same file — a drawing in the other theme, saved again — keeps the
    // picture shown until the new one is decoded.)
    const bool another = look.path != m_look.path;
    if (look.actual && (!m_look.actual || another))
        m_centre = true;
    if (another)
        m_held.reset();
    m_look = std::move(look);
    cx.notify();
}

std::optional<at::Rect> PictureView::pictureBounds() const
{
    return m_drawn;
}

at::AnyElement PictureView::render(at::Window &window, at::Context<PictureView> &cx)
{
    const at::EntityId id = cx.entityId();
    auto update = [id](at::App &a, auto f) { a.updateEntity<PictureView>(id, f); };
    auto root = at::div()
                        .id(u"picture")
                        .sizeFull()
                        .bg(m_look.background)
                        .role(at::Role::Image)
                        .ariaLabel(u16View(m_look.path))
                        .cursorPointer()
                        .onClick([update](const at::ClickEvent &, at::Window &, at::App &a) {
                            update(a, [](PictureView &v, at::Context<PictureView> &) {
                                if (!v.m_dragged)
                                    v.act(u"toggle"_s);
                            });
                        });
    PictureView *self = this;
    auto painter = at::canvas([self](at::Rect b, at::Window &w, at::App &) { self->paint(b, w); });
    if (!m_look.actual)
        return std::move(root).child(std::move(painter).absolute().inset(0));

    // At its own pixels: the picture (or the view, where larger) scrolled; centred when it is new.
    const at::Size view = window.viewportSize();
    const QSizeF own = natural();
    const picturelayout::Actual a = picturelayout::actualLayout(own, QSizeF(view.width, view.height));
    const at::Size content{float(a.content.width()), float(a.content.height())};
    if (m_centre && !own.isEmpty()) {
        const std::shared_ptr<at::ScrollState> s = m_scroll.shared();
        s->viewport = view;
        s->content = content;
        s->offset = {(content.width - view.width) / 2, (content.height - view.height) / 2};
        m_centre = false;
    }
    return std::move(root)
            .overflowScroll()
            .trackScroll(m_scroll)
            .onMouseDown(at::MouseButton::Left,
                         [update](const at::MouseDownEvent &e, at::Window &, at::App &app) {
                             update(app, [&e](PictureView &v, at::Context<PictureView> &) { v.press(e.position, e.pointer); });
                         })
            .onMouseMove([update](const at::MouseMoveEvent &e, at::Window &, at::App &app) {
                if (e.pressedButton == at::MouseButton::Left && e.pointer == at::PointerKind::Mouse)
                    update(app, [&e](PictureView &v, at::Context<PictureView> &c) { v.drag(e.position, c); });
            })
            .child(at::div().w(content.width).h(content.height).flexShrink0().child(std::move(painter).absolute().inset(0)));
}

void PictureView::press(at::Point p, at::PointerKind pointer)
{
    m_dragged = false;
    m_pressAt = pointer == at::PointerKind::Mouse ? std::optional<at::Point>(p) : std::nullopt;
    m_lastAt = p;
}

// The mouse drags the picture around (the Flickable's drag): past a few px it is no click.
void PictureView::drag(at::Point p, at::Context<PictureView> &cx)
{
    if (!m_pressAt)
        return;
    if (!m_dragged && std::hypot(p.x - m_pressAt->x, p.y - m_pressAt->y) < 4)
        return;
    m_dragged = true;
    const std::shared_ptr<at::ScrollState> s = m_scroll.shared();
    if (s->scrollBy({m_lastAt.x - p.x, m_lastAt.y - p.y}))
        cx.notify();
    m_lastAt = p;
}

QSizeF PictureView::natural() const
{
    return m_look.natural.isEmpty() ? QSizeF(m_told.natural) : m_look.natural;
}

// The picture of what is shown asked for (the decode at its size), its state told; drawn once
// there is one (at its own pixels: once its size is known, the next frame's when decoded).
void PictureView::paint(at::Rect bounds, at::Window &window)
{
    m_drawn.reset();
    if (m_look.path.isEmpty() || !m_look.url.isValid())
        return;
    const QSizeF own = natural();
    const QRectF place = picturelayout::placeIn(QRectF(bounds.left(), bounds.top(), bounds.width(), bounds.height()), own,
                                                m_look.actual);
    const int side = picturelayout::decodeSide(own, place.size(), window.scaleFactor(), m_look.actual, m_look.scalable);
    const PictureCache::Result r = m_pictures->picture(m_look.path, m_look.url, side, m_look.natural.toSize(), m_look.scalable);
    tell(statusOf(r));
    if (r.image)
        m_held = r.image;
    if (m_held && !(m_look.actual && own.isEmpty()))
        paintAt(place, window);
}

// The backing, the picture filling its place, the places found over it.
void PictureView::paintAt(QRectF place, at::Window &window)
{
    const at::Rect drawn = rectOf(place);
    m_drawn = drawn;
    if (m_look.showBacking)
        window.paintQuad(drawn, at::Background::solid(m_look.backing), {}, {}, {});
    window.paintPicture(drawn, {}, m_held);
    for (const QRectF &found : m_look.matches) {
        const at::Rect frame = rectOf(picturelayout::matchFrame(found, place));
        window.paintQuad(frame, at::Background::solid(m_look.matchFill), at::Edges::all(m_look.matchBorder), m_look.match,
                         at::Corners::all(m_look.matchRadius));
    }
}

// The state told to the host when it changed: later, out of the frame being drawn (the host's
// bindings may lay the item out again).
void PictureView::tell(const Status &status)
{
    if (m_toldOnce && status == m_told)
        return;
    m_told = status;
    m_toldOnce = true;
    const QVariantMap args = statusMap(status);
    QMetaObject::invokeMethod(
            QCoreApplication::instance(),
            [alive = std::weak_ptr<bool>(m_alive), action = onAction, args] {
                if (!alive.expired() && action)
                    action(u"status"_s, args);
            },
            Qt::QueuedConnection);
}

void PictureView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

} // namespace brulion::views::atr
