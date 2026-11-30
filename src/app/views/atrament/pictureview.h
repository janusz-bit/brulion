// PictureView — a picture attachment opened as a page, drawn by Atrament (docs/ATRAMENT.md "Views of
// the notebook", Pictures): ContentPictureView.qml's picture, its light backing in a dark theme and
// the places a search found on it (OCR's words), in the Image's place; the bar, the references
// under the fitted picture, the recognized text and the file as text stay QML. AtramentView's
// model-less kind "picture": the look's map brings the file (its path, the URL it is read from, its
// size from the header, whether it is drawn at any size: an SVG, a drawing), the mode (fitted or its
// own pixels) and the places found.
//
// Fitted (the default) the item is the fitted picture's box (ContentPictureView lays it out, its
// references under it in its Flickable): the picture fills it. At its own pixels the item is the
// whole view and the view scrolls the picture itself: centred while smaller than the view, a
// finger's drag, the wheel, the scroll bars, the mouse dragging it around (as the Flickable did).
// Decoded by the PictureCache (a worker thread) at what is shown: fitted, the box's longer side in
// device px in PictureDecode's steps; at its own pixels at most 2048 px a side; an SVG or a
// drawing at 2048 — the picture shown stays while another size is decoded.
//
// What it tells its host (ContentPictureView.qml) goes to `onAction(action, args)`:
//
//   "toggle"                                    a click (a tap) on the picture: the other size
//   "status" {loaded, loading, failed, width, height}   the picture's state changed (its own
//                                               pixels once read: a header without a size)
#pragma once

#include "ui/atrament.h"

#include <QRectF>
#include <QSize>
#include <QSizeF>
#include <QString>
#include <QUrl>
#include <QVariantMap>

#include <functional>
#include <memory>
#include <optional>
#include <vector>

namespace brulion::editor::atr {
class PictureCache;
}

namespace brulion::views::atr {

// Where things are on a picture view. Pure (the view's and the tests').
namespace picturelayout {
// The side a picture of `natural` px is decoded at (PictureCache's square): drawn at any size
// (`scalable`) 2048; at its own pixels its longer side, at most 2048; fitted into `box` (logical px)
// at `scale` device px per px, the box's longer side in PictureDecode's steps — never more than
// its own (a raster picture is never decoded larger). `natural` unknown (empty): 2048.
int decodeSide(QSizeF natural, QSizeF box, float scale, bool actual, bool scalable);
// At its own pixels: the scrolled content (the view, or the picture where larger) and the picture
// in it — centred on an axis where it is smaller than the view.
struct Actual {
    QSizeF content;
    QRectF picture;
};
Actual actualLayout(QSizeF natural, QSizeF view);
// Where the picture goes in `bounds` (its element's box): fitted, all of it (the item is the fitted
// box); at its own pixels (`actual`), its `natural` size in the middle (the content is at least as
// large) — all of it while that is unknown.
QRectF placeIn(QRectF bounds, QSizeF natural, bool actual);
// A place found (fractions of the picture's own pixels) framed on the picture drawn at `picture`:
// 2 px around it.
QRectF matchFrame(QRectF place, QRectF picture);
} // namespace picturelayout

struct PictureLook {
    atrament::Color background = atrament::rgb(0xffffff);              // Theme.bg
    atrament::Color backing = atrament::rgb(0xf6f5f1);                 // Theme.pictureBacking
    atrament::Color match = atrament::rgb(0x3b5bdb);                   // Theme.accent
    atrament::Color matchFill = atrament::rgba(0x3b5bdb38);            // Theme.accent at 0.22
    float matchBorder = 2;
    float matchRadius = 2;
    bool showBacking = false; // a dark theme with AppSettings.lightPictureBacking, not a drawing
    bool scalable = false;    // an SVG, a drawing: drawn (and decoded) at any size
    bool actual = false;      // its own pixels (else fitted into the item)
    QString path;             // the attachment (the cache's key; the name for screen readers)
    QUrl url;                 // where it is read from (Workspace.assetUrl / drawingUrl)
    QSizeF natural;           // its pixels by the header (empty: not in the header)
    std::vector<QRectF> matches; // the places found: fractions of its own pixels

    static PictureLook fromMap(const QVariantMap &look);
};

class PictureView {
public:
    using Look = PictureLook;
    enum class Part { Picture };
    static Part partNamed(const QString &) { return Part::Picture; }

    PictureView(atrament::Context<PictureView> &cx, QObject *);
    ~PictureView();
    PictureView(const PictureView &) = delete;
    PictureView &operator=(const PictureView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<PictureView> &cx);
    void setLook(PictureLook look, atrament::Context<PictureView> &cx);
    const PictureLook &look() const { return m_look; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;

    // Where the picture was drawn in the last frame (window px).
    std::optional<atrament::Rect> pictureBounds() const;
    atrament::Point scrollOffset() const { return m_scroll.offset(); }

    // AtramentView's views (EntityViews): the picture is the one part.
    std::optional<atrament::Rect> partBounds(int, Part) const { return pictureBounds(); }
    int currentRow() const { return 0; }
    void revealRow(int, atrament::Context<PictureView> &) { }

    // The status told last ({loaded, loading, failed, width, height}).
    struct Status {
        bool loaded = false;
        bool loading = false;
        bool failed = false;
        QSize natural;
        bool operator==(const Status &) const = default;
    };

private:
    QSizeF natural() const; // its pixels: the header's, else the decoded picture's
    void paint(atrament::Rect bounds, atrament::Window &window);
    void paintAt(QRectF place, atrament::Window &window);
    void tell(const Status &status);
    void act(const QString &action, const QVariantMap &args = {}) const;
    void press(atrament::Point p, atrament::PointerKind pointer);
    void drag(atrament::Point p, atrament::Context<PictureView> &cx);

    std::shared_ptr<editor::atr::PictureCache> m_pictures;
    int m_subscription = 0;
    PictureLook m_look;
    atrament::ScrollHandle m_scroll;
    bool m_centre = false; // at its own pixels anew: centred in the next frame
    std::optional<atrament::Rect> m_drawn;
    std::shared_ptr<const atrament::ImageData> m_held; // the picture of the last frame
    Status m_told;
    bool m_toldOnce = false;
    // A mouse's press on the picture at its own pixels: a drag pans it, a release where it was
    // toggles the size.
    std::optional<atrament::Point> m_pressAt;
    atrament::Point m_lastAt;
    bool m_dragged = false;
    // Gone with the view: what is told later (a decode, a queued status) checks it.
    std::shared_ptr<bool> m_alive;
};

} // namespace brulion::views::atr
