#pragma once

// The platform interface (docs/ATRAMENT.md "Architecture"): what Atrament needs from the system —
// windows that take a frame and give input, a main-thread queue, timers, the clipboard, cursors,
// the window's appearance and safe area, the share sheet.
// Implemented by the Qt host (src/atrament/qt, today), by the test platform (ui/testplatform.h) and
// later by Wayland, Win32, Android and the browser directly.

#include "base/geometry.h"
#include "ui/events.h"

#include <chrono>
#include <cstdint>
#include <functional>
#include <initializer_list>
#include <memory>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace brulion::atrament {

class Scene;
class Atlas;
struct AccessibilityEvent;

enum class CursorStyle : std::uint8_t {
    Arrow,
    IBeam,
    PointingHand,
    Crosshair,
    OpenHand,
    ClosedHand,
    ResizeLeftRight,
    ResizeUpDown,
    ResizeColumn,
    ResizeRow,
    NotAllowed,
    Wait,
    None,
};

// The text editing interface of a focused element, for the platform's input method (D10): how the
// candidate window, autocorrect, gesture typing and composition (preedit) reach an editor. Offsets
// are UTF-16 code units of the element's text. Modelled on NSTextInputClient and Android's
// InputConnection; the Qt host maps it onto inputMethodQuery / QInputMethodEvent.
class InputHandler {
public:
    virtual ~InputHandler() = default;
    virtual std::u16string textForRange(Range range) = 0;
    virtual int textLength() = 0;
    // The selection (anchor may be after focus); nullopt when the element has none.
    struct Selection {
        int anchor = 0;
        int focus = 0;
        Range range() const { return {std::min(anchor, focus), std::max(anchor, focus)}; }
        bool operator==(const Selection &) const = default;
    };
    virtual std::optional<Selection> selection() = 0;
    // The text being composed (shown underlined), if any.
    virtual std::optional<Range> markedRange() = 0;
    // Replaces `range` (nullopt: the marked text, else the selection) with committed text.
    virtual void replaceText(std::optional<Range> range, std::u16string_view text) = 0;
    // Replaces `range` (as above) with composing text, marked; `selectedWithinMarked` places the
    // caret / selection inside it (nullopt: at its end).
    virtual void replaceAndMarkText(std::optional<Range> range, std::u16string_view text,
                                    std::optional<Range> selectedWithinMarked) = 0;
    virtual void unmarkText() = 0;
    virtual void setSelection(Selection selection) = 0;
    // Where a range is on screen (window logical px), for the candidate window.
    virtual std::optional<Rect> boundsForRange(Range range) = 0;
    // The offset under a point (window logical px), or nullopt when it is outside the text.
    virtual std::optional<int> offsetForPoint(Point point) = 0;
    // The element's own rectangle (window logical px): where a touch edits it, where a virtual
    // keyboard must not cover it.
    virtual std::optional<Rect> inputBounds() { return std::nullopt; }
    // Hints for a virtual keyboard. Search: a field whose every letter counts as it is typed (a
    // filter, a search) — no word predictions, so a keyboard does not hold a word back until it is
    // committed; its action key says "search". (The values are the hosts' too: JNI, the web's JS.)
    enum class Purpose : std::uint8_t { Text, Url, Email, Number, Password, Multiline, Search };
    virtual Purpose purpose() { return Purpose::Multiline; }
};

// How the user set the system to look and move: night mode, animations off (Android's "Remove
// animations", the web's prefers-reduced-motion, Windows' animation effects), a contrast theme, the
// text's scale (Android's fontScale, Windows' text size). Views read it through
// Window::appearance(); for `reducedMotion` the core ends its own animations at once (a fling
// stops where it would have, the spinner stands still).
struct Appearance {
    bool dark = false;
    bool reducedMotion = false;
    bool highContrast = false;
    float textScale = 1;
    friend bool operator==(const Appearance &, const Appearance &) = default;
};

// What may happen to dragged data where it is dropped (Wayland's dnd actions, XDND's
// XdndAction*, OLE's DROPEFFECT): a set of them as bits (DropActions).
enum class DropAction : std::uint8_t { None = 0, Copy = 1, Move = 2, Link = 4 };
using DropActions = std::uint8_t;
constexpr DropActions dropActions(std::initializer_list<DropAction> actions)
{
    DropActions bits = 0;
    for (DropAction a : actions)
        bits |= DropActions(a);
    return bits;
}

// What a drag offers while it moves over a window: its MIME types and the actions its source
// allows. The data comes only with the drop (Wayland's offer and XDND's types before the drop).
struct DragOffer {
    std::vector<std::string> mimeTypes;
    DropActions allowed = 0;
};

// A drag's data at the drop, or what the app drags: texts by MIME type ("text/plain",
// "text/uri-list" as given, …) and files as UTF-8 paths (the platform decodes text/uri-list's
// file:// URIs).
struct DragData {
    std::vector<std::pair<std::string, std::u16string>> texts;
    std::vector<std::string> files;
};

// A client-side title bar's buttons, on each side, as the system lays them out (GNOME's
// gtk-decoration-layout: "appmenu:minimize,maximize,close" — before ':' leading, after it
// trailing; an unknown name or appmenu left out).
enum class TitleButton : std::uint8_t { Minimize, Maximize, Close };
struct TitleBarButtons {
    std::vector<TitleButton> leading;
    std::vector<TitleButton> trailing{TitleButton::Minimize, TitleButton::Maximize, TitleButton::Close};
};

class PlatformWindow {
public:
    virtual ~PlatformWindow() = default;

    virtual Size contentSize() const = 0;  // logical px
    virtual float scaleFactor() const = 0; // device px per logical px
    virtual Point mousePosition() const = 0;
    virtual Modifiers modifiers() const = 0;
    virtual bool isActive() const = 0;

    // Asks for one frame: the platform calls `Callbacks::frame` once, at its next vertical blank.
    virtual void requestFrame() = 0;
    // A frame of an animation in progress (a fling): at the display's next refresh, however soon
    // the last one was — the test platform draws it when its virtual clock reaches the next 16 ms.
    virtual void requestAnimationFrame() { requestFrame(); }
    // Shows a frame (called from inside `Callbacks::frame`). A GPU renderer mirrors the atlas's
    // pages as textures and marks them clean once it has copied what changed.
    virtual void present(const Scene &scene, Atlas &atlas) = 0;
    // Whether present() draws only `scene.damage()` (the pixels changed since the frame presented
    // before): the Window works it out only for a platform that does (the browser's CPU path).
    virtual bool usesDamage() const { return false; }
    virtual void setCursor(CursorStyle cursor) = 0;
    virtual void setTitle(std::u16string_view) { }
    // The system's look and motion for this window; a change calls `Callbacks::appearanceChanged`.
    virtual Appearance appearance() const { return {}; }
    // What of the window the system's bars, a display's cut-out or rounded corners cover (insets
    // in logical px from each edge; zero: nothing). A change calls `Callbacks::resized`.
    virtual Edges safeArea() const { return {}; }

    // Who draws the window's title bar and frame: the system (server-side decorations, the
    // default) or the app (client-side: on a compositor that draws none — GNOME, weston — the app's
    // root view draws its title bar and drags it with the calls below). A change is a resize.
    enum class Decorations : std::uint8_t { Server, Client };
    virtual Decorations decorations() const { return Decorations::Server; }
    // An interactive move or resize the system carries out, started by the press being handled (a
    // client-side title bar's or edge's); nothing where the system decorates.
    enum class ResizeEdge : std::uint8_t { Top, Bottom, Left, Right, TopLeft, TopRight, BottomLeft, BottomRight };
    virtual void startMove() { }
    virtual void startResize(ResizeEdge) { }
    virtual void minimize() { }
    virtual void setMaximized(bool) { }
    virtual bool isMaximized() const { return false; }
    // The buttons the app's own title bar shows where decorations() is Client (titleBar in
    // ui/controls.h), and on which side.
    virtual TitleBarButtons titleBarButtons() const { return {}; }
    // Starts a drag of `data` (the app's element dragged past the slop, during the press that
    // began it — the platform takes that press's serial); false: none started (no button down, no
    // drag and drop here).
    virtual bool startDrag(const DragData &, DropActions /*allowed*/) { return false; }
    // The focused element's text input state changed (its selection, its marked text, whether it
    // takes text at all): the input method should ask again.
    virtual void inputStateChanged() { }
    // The frame just presented changed the window's accessibility tree (ui/accessibility.h; only
    // while Window::accessibilityEnabled()). The events' strings are valid during the call.
    virtual void accessibilityChanged(const std::vector<AccessibilityEvent> &) { }

    struct Callbacks {
        std::function<void()> frame;
        // Returns whether the input was handled.
        std::function<bool(const PlatformInput &)> input;
        std::function<void()> resized;
        std::function<void(bool)> activeChanged;
        std::function<void()> closed;
        // The focused element's input handler, or nullptr when no element takes text.
        std::function<InputHandler *()> inputHandler;
        // appearance() changed (no resize: the window's size and safe area stay).
        std::function<void()> appearanceChanged;
        // Drag and drop from outside or from the app itself, in logical px: entered and moved
        // return the action the element under the point would take (None: refused there — the
        // platform tells the source: Wayland's set_actions, XdndStatus); left: it went out or
        // was cancelled; dropped: the data read at the drop and the action chosen, true when an
        // element took it.
        std::function<DropAction(Point, const DragOffer &)> dragEntered;
        std::function<DropAction(Point)> dragMoved;
        std::function<void()> dragLeft;
        std::function<bool(Point, const DragData &, DropAction)> dropped;
        // The app's drag (startDrag true) ended: the action its target chose (None: refused or
        // cancelled), told once — Wayland's dnd_finished / cancelled, XdndFinished.
        std::function<void(DropAction)> dragEnded;
    };
    void setCallbacks(Callbacks callbacks) { m_callbacks = std::move(callbacks); }
    const Callbacks &callbacks() const { return m_callbacks; }

protected:
    Callbacks m_callbacks;
};

struct WindowOptions {
    std::u16string title;
    Size size{1024, 768};
    // The app's id the system names the window by — the .desktop file's name on Linux (Wayland's
    // xdg_toplevel app id, X11's WM_CLASS); empty: the platform's default. Win32 may map it to an
    // AppUserModelID one day (SetCurrentProcessExplicitAppUserModelID); Android ignores it.
    std::string appId = {};
};

using TimerId = std::uint64_t;

// How fast a fling may be (logical px/s): a slower release does not fling, a faster one flings as
// the maximum would (ui/touch.h's FlingCurve). Android's ViewConfiguration (dp there) by default.
struct FlingLimits {
    float minVelocity = 50;
    float maxVelocity = 8000;
};

// What the system's share sheet sends (Android's ACTION_SEND / ACTION_SEND_MULTIPLE chooser, the
// web's navigator.share, Windows' DataTransferManager, the desktop portal).
struct ShareRequest {
    std::u16string title;           // the sheet's title ("Udostępnij notatkę")
    std::u16string text;            // plain text, may be empty
    std::vector<std::string> files; // UTF-8 paths of files to attach, may be empty
    std::u16string mimeType;        // of the files ("text/markdown", "image/png"); empty: guessed
};

// A picture decoded by the platform's own decoders (Android's ImageDecoder, the browser's
// createImageBitmap): premultiplied RGBA8 rows of `width` pixels, no padding.
struct DecodedImage {
    int width = 0;
    int height = 0;
    std::vector<std::uint8_t> pixels; // width × height × 4
};

// What the system's file picker is asked for (Android's Storage Access Framework, the web's
// <input type=file>, the desktop portal's FileChooser, Windows' IFileDialog).
struct FilePickRequest {
    enum class Kind : std::uint8_t { OpenFile, OpenFiles, OpenFolder, SaveFile };
    Kind kind = Kind::OpenFile;
    std::u16string title;
    std::vector<std::u16string> mimeTypes; // "image/*", "application/pdf"; empty: any
    std::u16string suggestedName;          // SaveFile's
};

// A player of the platform's own (Android's MediaPlayer, the browser's <audio>/<video>, the
// desktop's GStreamer or Media Foundation): audio, and video whose frames come as pictures
// (docs/ATRAMENT.md "M5: Qt Quick out"). Its contract, for every platform:
//   * callbacks on the main thread, and none after the player is destroyed (a frame decoded on
//     another thread that lands after the destructor is dropped);
//   * frames shared, not copied (a 1080p RGBA frame is 8 MB): currentFrame() hands the player's
//     latest, which the renderer keeps while it uploads — decodeImage's contract otherwise
//     (sRGB, premultiplied RGBA8, turned upright);
//   * frames decoded only while setFramesWanted(true) (a view that shows them).
class MediaPlayer {
public:
    enum class State : std::uint8_t { Loading, Ready, Playing, Buffering, Paused, Ended, Failed };
    struct Callbacks {
        std::function<void()> stateChanged; // state(), duration() known, an error
        std::function<void()> frameReady;   // a new frame for currentFrame()
    };
    virtual ~MediaPlayer() = default;
    virtual void setCallbacks(Callbacks callbacks) = 0;
    virtual State state() const = 0;
    virtual std::string error() const { return {}; }
    virtual void play() = 0;
    virtual void pause() = 0;
    virtual void seek(std::chrono::milliseconds position) = 0;
    virtual std::chrono::milliseconds position() const = 0;
    virtual std::chrono::milliseconds duration() const = 0; // 0: unknown (a stream)
    virtual void setVolume(float) { }                         // 0..1
    virtual void setRate(float) { }                           // 1, 1.5, 2
    virtual float rate() const { return 1; }
    virtual void setFramesWanted(bool) { }
    virtual Size videoSize() const { return {}; } // the video's own pixels; empty: audio
    virtual std::shared_ptr<const DecodedImage> currentFrame() const { return nullptr; }
};

// A file's card before anything plays: its length, whether it has a picture, the video's size and
// its poster (the first frame; none for audio).
struct MediaInfo {
    std::chrono::milliseconds duration{0};
    bool hasVideo = false;
    Size size;
    std::shared_ptr<const DecodedImage> poster;
};

class Platform {
public:
    virtual ~Platform() = default;

    // A window of the platform's own; hosts that make their windows themselves return nullptr.
    virtual std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &options) = 0;

    // Runs `task` on the main thread soon (never inside the call).
    virtual void post(std::function<void()> task) = 0;
    virtual TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) = 0;
    virtual void cancel(TimerId timer) = 0;
    virtual std::chrono::steady_clock::time_point now() const = 0;

    virtual void writeClipboard(std::u16string_view text) = 0;
    virtual std::optional<std::u16string> readClipboard() = 0;
    // The primary selection (X11's PRIMARY, Wayland's primary-selection protocol): a text input
    // writes what is selected in it as that changes, a middle click pastes it. None by default.
    virtual void writePrimarySelection(std::u16string_view) { }
    virtual std::optional<std::u16string> readPrimarySelection() { return std::nullopt; }

    // Time between two clicks that makes them a double click, and how far apart they may be.
    virtual std::chrono::milliseconds doubleClickInterval() const { return std::chrono::milliseconds(400); }
    // How far (logical px) a finger or a pen moves from where it went down before its drag scrolls
    // instead of tapping (Android's touch slop is 8 dp; Qt's start drag distance).
    virtual float touchSlop() const { return 8; }
    // A finger held still this long is a long press (Android's GestureDetector: 400 ms by default),
    // when the platform's input method selects a word in a focused field.
    virtual std::chrono::milliseconds longPressInterval() const { return std::chrono::milliseconds(400); }
    // The smallest box a press is taken in (logical px; Android's 48 dp, Material's minimum
    // interactive size): a pressable element's hitbox and accessibility bounds grow to it around
    // their drawn box, never over another's own; 0, the default: the drawn box only.
    virtual float minimumHitSize() const { return 0; }
    // The fling's limits of the platform's own lists (Android: ViewConfiguration's scaled ones).
    virtual FlingLimits flingLimits() const { return {}; }
    // Shows the system's share sheet with `request`; false: the platform has none (the caller
    // copies instead).
    virtual bool share(const ShareRequest &) { return false; }
    // Hands `url` (UTF-8, percent-encoded: https:, mailto:, file:// of a file or a folder) to the
    // system's app for it — the browser, the mail client, the file manager. The caller decides what
    // may be opened (never a scheme a note could make run something). False: not handed over (the
    // platform has no way, or nothing takes it).
    virtual bool openUrl(const std::string & /*url*/) { return false; }
    // The picture in `bytes` (PNG, JPEG, WebP, GIF's first frame, HEIF…) decoded by the platform's
    // own decoders — the contract every platform keeps:
    //   * turned by its EXIF Orientation already (a phone's photo stands as taken: Android's
    //     ImageDecoder does it, BitmapFactory does not, QImageReader with setAutoTransform(true));
    //   * sRGB, premultiplied alpha, RGBA8;
    //   * both sides scaled alike so the longer is at most `maxSide` px (0: as it is), never
    //     enlarged;
    //   * nullopt when the platform has no decoder, the format is unknown or the bytes are broken
    //     (the caller decodes it itself or shows the picture's frame);
    //   * safe from any thread at once (the picture cache decodes on its workers): no state shared
    //     without a lock.
    virtual std::optional<DecodedImage> decodeImage(std::span<const std::uint8_t> /*bytes*/, int /*maxSide*/)
    {
        return std::nullopt;
    }
    // decodeImage for a platform whose decoders answer later (the browser's createImageBitmap is a
    // promise; its single thread cannot wait): the same contract, `done` always later on the main
    // thread (through post(), never inside the call). The bytes are the caller's for the call only
    // (a platform copies what it needs after it). The default decodes now with decodeImage and
    // posts the answer: a platform with a synchronous decoder overrides nothing.
    // Whether decodeImage (or decodeImageAsync) reads pictures of `format` — a file's suffix in
    // lower case ("png", "jpeg", "jpg", "webp", "gif", "heic"…); none by default.
    virtual bool decodesImageFormat(std::string_view /*format*/) const { return false; }
    virtual void decodeImageAsync(std::span<const std::uint8_t> bytes, int maxSide,
                                  std::function<void(std::optional<DecodedImage>)> done)
    {
        post([done = std::move(done), image = decodeImage(bytes, maxSide)]() mutable { done(std::move(image)); });
    }
    // A player for `source` (UTF-8: a path, a content:// URI, an https URL); nullptr: no player here
    // (the view shows the file's card).
    virtual std::unique_ptr<MediaPlayer> openMedia(const std::string & /*source*/) { return nullptr; }
    // The card's information about `source`, `done` later on the main thread (nullopt: unreadable);
    // false: the platform cannot tell (`done` is never called).
    virtual bool probeMedia(const std::string & /*source*/, std::function<void(std::optional<MediaInfo>)> /*done*/)
    {
        return false;
    }
    // Shows the system's file picker; `done` gets, later and on the main thread, what was chosen
    // (UTF-8: paths, or URIs where the platform has no paths — Android's content://), empty when
    // the picker was cancelled. False: the platform has no picker (`done` is never called).
    virtual bool pickFiles(const FilePickRequest &, std::function<void(std::vector<std::string>)> /*done*/)
    {
        return false;
    }
};

} // namespace brulion::atrament
