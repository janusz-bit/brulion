#include "mediascreenview.h"

#include "pageicons.h"
#include "picturecache.h"
#include "renderedspans.h"

namespace brulion::views::atr {

namespace at = brulion::atrament;
using editor::atr::MediaCardState;
using editor::atr::u16View;
using namespace Qt::StringLiterals;

namespace {

constexpr ColorField<MediaScreenLook> kColors[] = {{"card", &MediaScreenLook::card},
                                                   {"border", &MediaScreenLook::border},
                                                   {"playing", &MediaScreenLook::playing},
                                                   {"icon", &MediaScreenLook::icon},
                                                   {"muted", &MediaScreenLook::muted}};
constexpr SizeField<MediaScreenLook> kSizes[] = {{"radius", &MediaScreenLook::radius},
                                                 {"iconSize", &MediaScreenLook::iconSize},
                                                 {"textSize", &MediaScreenLook::textSize}};

// The player could not read the file (it says so only where something plays).
bool cannotPlay(const MediaCardState &c)
{
    return c.info.state == u"failed";
}

} // namespace

MediaScreenLook MediaScreenLook::fromMap(const QVariantMap &map)
{
    MediaScreenLook look = lookFrom(map, kColors, kSizes);
    look.path = map.value(u"path"_s).toString();
    look.name = map.value(u"name"_s).toString();
    look.failedText = map.value(u"failedText"_s).toString();
    look.videoKind = map.value(u"videoKind"_s).toBool();
    look.startMs = map.value(u"startMs"_s, -1).toDouble();
    look.endMs = map.value(u"endMs"_s, -1).toDouble();
    return look;
}

MediaScreenView::MediaScreenView(at::Context<MediaScreenView> &cx, QObject *)
    : m_pictures(editor::atr::PictureCache::shared())
    , m_app(&cx.app())
    , m_id(cx.entityId())
{
    // A poster decoded: drawn again.
    at::App *app = m_app;
    const at::EntityId id = m_id;
    m_subscription = m_pictures->subscribe([app, id] {
        app->updateEntity<MediaScreenView>(id, [](MediaScreenView &, at::Context<MediaScreenView> &c) { c.notify(); });
    });
}

MediaScreenView::~MediaScreenView()
{
    m_pictures->unsubscribe(m_subscription);
    if (!m_source)
        return;
    m_source->unlisten(this);
    if (!m_videoShown.isEmpty())
        m_source->showVideo(m_videoShown, false); // (a video plays only where it is seen)
}

void MediaScreenView::setMediaSource(std::shared_ptr<editor::atr::MediaSource> source, at::Context<MediaScreenView> &cx)
{
    if (m_source)
        m_source->unlisten(this);
    m_source = std::move(source);
    if (m_source) {
        at::App *app = m_app;
        const at::EntityId id = m_id;
        m_source->listen(this, [app, id] {
            app->updateEntity<MediaScreenView>(id, [](MediaScreenView &, at::Context<MediaScreenView> &c) { c.notify(); });
        });
    }
    cx.notify();
}

void MediaScreenView::setLook(MediaScreenLook look, at::Context<MediaScreenView> &cx)
{
    if (look.path != m_look.path && m_source && !m_videoShown.isEmpty()) {
        m_source->showVideo(m_videoShown, false);
        m_videoShown.clear();
    }
    m_look = std::move(look);
    cx.notify();
}

MediaCardState MediaScreenView::card() const
{
    MediaCardState c;
    c.path = m_look.path;
    c.name = m_look.name;
    c.videoKind = m_look.videoKind;
    c.startMs = m_look.startMs;
    c.endMs = m_look.endMs;
    c.available = m_source && m_source->available();
    if (c.available && !c.path.isEmpty())
        c.withPlayer(*m_source);
    else
        c.video = c.videoKind;
    return c;
}

at::AnyElement MediaScreenView::render(at::Window &, at::Context<MediaScreenView> &)
{
    const MediaCardState c = card();
    MediaScreenView *self = this;
    auto root = at::div()
                        .id(u"screen")
                        .sizeFull()
                        .relative()
                        .rounded(m_look.radius)
                        .overflowHidden()
                        .bg(c.video ? at::rgb(0x000000) : m_look.card)
                        .border(c.video ? 0.0f : 1.0f)
                        .borderColor(m_look.border)
                        .cursorPointer()
                        .role(c.video ? at::Role::Image : at::Role::Group)
                        .ariaLabel(u16View(m_look.name))
                        .onClick([self](const at::ClickEvent &, at::Window &, at::App &) {
                            const MediaScreenLook &l = self->m_look;
                            if (self->m_source && !l.path.isEmpty())
                                self->m_source->toggle(l.path, l.startMs, l.endMs);
                        })
                        .child(at::canvas([self](at::Rect b, at::Window &w, at::App &) { self->paint(b, w); })
                                       .absolute()
                                       .inset(0));
    if (c.video || !cannotPlay(c))
        return std::move(root);
    // A sound the player could not read: the words under its icon (BText "muted").
    return std::move(root).flexCol().itemsCenter().justifyEnd().pb(m_look.radius).child(
            at::div()
                    .textSize(m_look.textSize)
                    .textColor(m_look.muted)
                    .fontFamily(m_look.uiFamily)
                    .child(at::text(u16View(m_look.failedText))));
}

// A video: the editor's screen (paintMediaScreen); a sound: its icon in the middle.
void MediaScreenView::paint(at::Rect bounds, at::Window &window)
{
    m_screen = bounds;
    const MediaCardState c = card();
    if (!c.video) {
        paintSound(bounds, window, c);
        return;
    }
    if (c.started)
        m_videoShown = c.path;
    editor::atr::paintMediaScreen(bounds, window, c, m_source.get(), *m_pictures);
}

// The sound's icon (48 px), the accent while it plays; a little above the middle when the words
// "cannot be played" are under it (QML's Column: the icon, the words).
void MediaScreenView::paintSound(at::Rect bounds, at::Window &window, const MediaCardState &c)
{
    const auto icon = editor::atr::pageIcon(u"audio-lines"_s);
    if (!icon)
        return;
    const float size = m_look.iconSize;
    const float shift = cannotPlay(c) ? (m_look.textSize * 1.5f + 8) / 2 : 0;
    const at::Rect box = at::Rect::fromXYWH(bounds.center().x - size / 2, bounds.center().y - size / 2 - shift, size, size);
    window.paintIcon(*icon, box, c.playing ? m_look.playing : m_look.icon);
}

} // namespace brulion::views::atr
