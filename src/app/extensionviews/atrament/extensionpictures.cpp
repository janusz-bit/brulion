// ExtensionPageView's pictures (docs/ATRAMENT.md "Extension views (stream 8)", step 4), as
// ShellExtensionView shows them: side by side in 3:2 boxes on the sunken surface, each picture
// fitted into its box from the editor's picture cache (decoded at the box's size), a spinner while
// one loads, what keeps one from showing in its place ("No picture … in the notebook", "Picture
// from <host>", an error), a caption under it, and one "Show the pictures" ("Try again" after a
// failure) for those from the internet that wait.
#include "extensionpageview.h"

#include "picturecache.h"
#include "ui/controls.h"

#include <QCoreApplication>
#include <QUrl>

#include <algorithm>
#include <chrono>
#include <cmath>

using namespace Qt::StringLiterals;
using namespace std::chrono_literals;
namespace at = brulion::atrament;
namespace vt = brulion::extensions::ui;
using brulion::editor::atr::u16View;

namespace brulion::extensionviews::atr {

namespace {

QString tr(const char *text)
{
    return QCoreApplication::translate("ShellExtensionView", text);
}

constexpr float kGap = 8;
constexpr float kMaxBox = 360; // a box's height at most

} // namespace

// The cache tells when a picture came: the view draws again (subscribed while the view lives).
void ExtensionPageView::followPictures(at::Context<ExtensionPageView> &cx)
{
    if (m_picturesFollowed)
        return;
    m_picturesFollowed = true;
    at::App *app = &cx.app();
    const at::EntityId id = cx.entityId();
    m_pictureSubscription = editor::atr::PictureCache::shared()->subscribe([app, id] {
        app->updateEntity<ExtensionPageView>(
                id, [](ExtensionPageView &, at::Context<ExtensionPageView> &c) { c.notify(); });
    });
}

// While a picture from the internet loads, the view draws again every 33 ms (its spinner turns;
// every 100 ms with reduced motion, BSpinner's slower turn).
void ExtensionPageView::keepTurning(at::Context<ExtensionPageView> &cx)
{
    bool loading = false;
    const int count = m_model ? m_model->rowCount() : 0;
    for (int row = 0; row < count && !loading; ++row) {
        if (const auto *shown = m_model->picturesShownAt(row))
            loading = std::any_of(shown->cbegin(), shown->cend(), [](const auto &s) { return s.state == u"loading"; });
    }
    m_turn = loading ? cx.setTimeout(m_look.reducedMotion ? 100ms : 33ms,
                                     [](ExtensionPageView &, at::Context<ExtensionPageView> &c) { c.notify(); })
                     : at::Subscription();
}

// Why a picture does not show (none while it shows or loads): it is not in the notebook, it waits to
// be allowed, it could not be loaded.
QString ExtensionPageView::pictureProblem(const vt::Picture &p, const shell::ExtensionViewModel::PictureShown &shown)
{
    if (shown.state == u"ready" || shown.state == u"loading")
        return {};
    if (shown.state == u"missing")
        return tr("No picture “%1” in the notebook").arg(p.src);
    if (shown.state == u"ask")
        return tr("Picture from %1").arg(p.host);
    return shown.error.isEmpty() ? tr("The picture could not be loaded") : shown.error;
}

// What a picture shows in its box: the picture, a spinner while it loads, or why it does not.
at::AnyElement ExtensionPageView::pictureBox(const vt::Picture &p, const shell::ExtensionViewModel::PictureShown &shown,
                                             float width, float height)
{
    if (shown.state == u"loading")
        return spinnerElement();
    if (shown.state != u"ready")
        return boxMessage(pictureProblem(p, shown));
    const int side = editor::atr::PictureCache::sideFor(width - 2, height - 2, m_scale);
    const editor::atr::PictureCache::Result r =
            editor::atr::PictureCache::shared()->picture(p.src, QUrl(shown.url), side);
    if (r.image)
        return at::img(r.image)
                .objectFit(at::ObjectFit::Contain)
                .alt(u16View(pictureName(p)))
                .w(width - 2)
                .h(height - 2);
    if (!r.failed)
        return spinnerElement(); // (being decoded)
    return boxMessage(shown.error.isEmpty() ? tr("The picture could not be loaded") : shown.error);
}

at::AnyElement ExtensionPageView::boxMessage(const QString &text) const
{
    return at::div().px(12).textColor(m_look.muted).textCenter().lineClamp(3).child(at::text(u16View(text)));
}

// BSpinner: once around in 850 ms, in 2400 with reduced motion (drawn at a clock slowed so much).
at::AnyElement ExtensionPageView::spinnerElement() const
{
    return at::canvas([size = m_look.iconSize + 4, colour = m_look.muted,
                       calm = m_look.reducedMotion](at::Rect b, at::Window &w, at::App &a) {
               const std::chrono::steady_clock::time_point now = a.platform().now();
               const auto shown =
                       calm ? std::chrono::steady_clock::time_point(now.time_since_epoch() * 850 / 2400) : now;
               at::paintSpinner(w, b.center(), size, colour, shown);
           })
            .size(m_look.iconSize + 4);
}

// A picture's name for a screen reader: its words, else its caption, else its file's name.
QString ExtensionPageView::pictureName(const vt::Picture &p)
{
    if (!p.alt.isEmpty())
        return p.alt;
    if (!p.caption.isEmpty())
        return p.caption;
    return QUrl(p.src).fileName();
}

// A picture's tile: its box (the picture, a spinner, or why it does not show) and its caption under
// it; for a screen reader a picture named by its words, why it does not show its description.
at::AnyElement ExtensionPageView::pictureTile(const vt::Picture &p, const shell::ExtensionViewModel::PictureShown &s,
                                              float width, float height)
{
    at::Div tile =
            at::div()
                    .w(width)
                    .flexCol()
                    .gap(4)
                    .role(at::Role::Image)
                    .ariaLabel(u16View(pictureName(p)))
                    .ariaDescription(u16View(s.state == u"loading" ? QCoreApplication::translate("BSpinner", "Loading")
                                                                   : pictureProblem(p, s)))
                    .child(at::div()
                                   .w(width)
                                   .h(height)
                                   .rounded(m_look.cardRadius)
                                   .bg(m_look.sunken)
                                   .border(1)
                                   .borderColor(m_look.cardBorder)
                                   .overflowHidden()
                                   .flexCol()
                                   .itemsCenter()
                                   .justifyCenter()
                                   .ariaHidden()
                                   .child(pictureBox(p, s, width, height)));
    if (p.caption.isEmpty())
        return tile;
    return std::move(tile).child(at::div()
                                         .textSize(m_look.smallSize)
                                         .textColor(m_look.muted)
                                         .textCenter()
                                         .lineClamp(1)
                                         .ariaHidden()
                                         .child(at::text(u16View(p.caption))));
}

// A pictures line: its caption, its pictures two to a line on a phone and up to four on a wider
// screen, each in a 3:2 box (at most 360 px high) with its caption under it, and the button for
// those from the internet that wait.
at::AnyElement ExtensionPageView::lineOf(int row, bool inCard, const vt::Pictures &pictures)
{
    const QList<shell::ExtensionViewModel::PictureShown> *shown = m_model ? m_model->picturesShownAt(row) : nullptr;
    const int count = int(pictures.items.size());
    const int perLine = std::max(1, std::min(count, m_look.touch ? 2 : 4));
    const float width = std::floor((lineWidth(inCard) - float(perLine - 1) * kGap) / float(perLine));
    const float height = std::min(kMaxBox, std::round(width * 2 / 3));
    at::Div tiles = at::div().wFull().flexRow().flexWrap().gap(kGap);
    for (int i = 0; i < count; ++i)
        std::move(tiles).child(pictureTile(
                pictures.items[i], shown ? shown->value(i) : shell::ExtensionViewModel::PictureShown{}, width, height));
    const QString waiting = m_model ? m_model->picturesWaitingAt(row) : QString();
    return at::div()
            .wFull()
            .flexCol()
            .gap(kGap)
            .child(caption(pictures.label))
            .child(std::move(tiles))
            .when(!waiting.isEmpty(), [&](at::Div &&d) {
                // (Fetched as a note's "Show" fetches its picture: the model asks the device's cache.)
                const bool failed = waiting == u"failed";
                return std::move(d).child(at::div().flexRow().child(
                        smallButton(row, 0, failed ? tr("Try again") : tr("Show the pictures"),
                                    failed ? u"refresh-cw"_s : u"eye"_s, SmallAction::Pictures)));
            });
}

} // namespace brulion::extensionviews::atr
