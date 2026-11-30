#pragma once
// The browser's input as Atrament takes them (docs/ATRAMENT.md "M4, the browser"): the
// pure parts of the web platform, tested natively. The page's script (atramentweb.js) hands the
// DOM's events over as plain numbers and UTF-16 strings; WebInput turns them into PlatformInput for
// the window, and the hidden textarea's composition and text into calls of the focused element's
// InputHandler.
#include "base/geometry.h"
#include "ui/events.h"
#include "ui/platform.h"

#include <cstdint>
#include <functional>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace brulion::atrament::web {

// The modifier bits the page's script packs from a DOM event (ctrlKey, altKey, shiftKey, metaKey,
// getModifierState("AltGraph")).
enum ModifierBit : unsigned { ModCtrl = 1, ModAlt = 2, ModShift = 4, ModMeta = 8, ModAltGraph = 16 };

// The page's media queries as bits (atramentweb.js): prefers-color-scheme: dark,
// prefers-reduced-motion: reduce, prefers-contrast: more or forced-colors: active.
enum AppearanceBit : unsigned { AppearanceDark = 1, AppearanceReducedMotion = 2, AppearanceHighContrast = 4 };
// The system's look and motion as the platform reports it (ui/platform.h Appearance); the browser
// tells no text scale (its zoom is the device pixel ratio's).
Appearance appearanceFromMask(unsigned mask);

// AltGr types a letter: Ctrl and Alt (as Windows browsers report AltGr) do not count with it.
Modifiers modifiersFromMask(unsigned mask);

// A KeyboardEvent's `key` and `code` as the Qt host's Keystroke: the key's name (`enter`, `left`,
// `pageup`, `f5`, `space`, a letter lower-case, any other character itself), its text only when it
// types one (no Ctrl, no Super). With Ctrl or Super on a layout whose key is no ASCII letter or
// digit, the name is the key's position (`KeyC` → c): shortcuts stay where they are. Nullopt for a
// modifier alone, a dead key and the input method's keys (Process, Unidentified).
std::optional<Keystroke> keystrokeFromDom(std::u16string_view key, std::u16string_view code, Modifiers modifiers);

// MouseEvent.button as a mouse button; nullopt: none of ours.
std::optional<MouseButton> buttonFromDom(int button);

// A WheelEvent's deltas in its deltaMode (0 pixels, 1 lines of 40 px, 2 pages of the view).
Point wheelDelta(double dx, double dy, int deltaMode, Size viewport);

// The name at `index` of a table of an enum's names in its order; `fallback` past its end.
template<std::size_t N>
constexpr std::string_view nameAt(const std::string_view (&names)[N], std::size_t index, std::string_view fallback)
{
    return index < N ? names[index] : fallback;
}

// The CSS `cursor` of a cursor style.
std::string_view cssCursor(CursorStyle cursor);

// The focused field's text around its caret as the hidden textarea holds it, for an input method's
// context (Gboard's autocorrect and suggestions read it): `text` is the field's text from `base`
// (a sentinel space first when that is the field's start: `base` -1, so a Backspace there is an
// edit too), the selection's ends as offsets in `text`.
struct TextMirror {
    int base = 0;
    std::u16string text;
    int anchor = 0;
    int focus = 0;
    bool operator==(const TextMirror &) const = default;
};

// A rectangle of the canvas in whole device pixels.
struct PixelRect {
    int x = 0;
    int y = 0;
    int width = 0;
    int height = 0;
    bool operator==(const PixelRect &) const = default;
};
// What of a frame goes onto the canvas (putImageData's dirty rectangle): the scene's damage
// (Scene::damage, device px) rounded out to whole pixels inside the canvas; the whole canvas when
// there is no damage (a first frame, a new size or scale) or the target was resized; nullopt when
// nothing changed.
std::optional<PixelRect> putRect(std::optional<Rect> damage, int width, int height, bool resized);

// A wheel event that is a touchpad's pinch: browsers send it as ctrl+wheel in pixels with small,
// fractional deltas (a mouse's ctrl+wheel comes in whole notches or lines and stays a wheel).
bool isTouchpadPinch(unsigned mask, int deltaMode, double deltaY);
// The scale of one pinch step from its wheel delta (fingers apart: deltaY < 0, larger).
float pinchScale(double deltaY);

// A picker request as the page's <input type=file>: its `accept` (the MIME types, comma-separated),
// `multiple`, and `webkitdirectory` for a folder (every file under it); nullopt for SaveFile, which
// a file input cannot do (the browser saves by downloading).
struct FileInputOptions {
    std::u16string accept;
    bool multiple = false;
    bool directory = false;
};
std::optional<FileInputOptions> fileInputOptions(const FilePickRequest &request);

// A picture's size for the decoders' contract (Platform::decodeImage): both sides scaled alike so
// the longer is at most `maxSide` (0: as it is), never enlarged, at least a pixel each.
std::pair<int, int> fitWithin(int width, int height, int maxSide);
// ImageData's straight RGBA premultiplied in place (the decoders' contract).
void premultiply(std::vector<std::uint8_t> &rgba);

// The lines of `text` ('\n' between them), the empty ones left out: the page's lists of paths.
std::vector<std::string> linesOf(std::string_view text);
// A DataTransfer's effectAllowed as the actions a drop may take ("uninitialized", a drag from
// outside the page: any; an unknown name: none).
DropActions dropActionsFromDom(std::string_view effectAllowed);
// A DataTransfer's types (newline-separated) as an offer's MIME types: its files ("Files") are
// text/uri-list, as on the other platforms; each once.
std::vector<std::string> dragTypesFromDom(std::string_view types);

enum class MouseAction : std::uint8_t { Down, Up, Move, Leave };
enum class TouchAction : std::uint8_t { Start, Move, End, Cancel };

class WebInput {
public:
    // The window's input; returns whether something handled it.
    std::function<bool(const PlatformInput &)> send;
    // The focused element's text input, or null.
    std::function<InputHandler *()> handler;
    // The page's clipboard text (a `paste` event's) becomes the platform's.
    std::function<void(std::u16string_view)> setClipboard;

    // A mouse event: `button` is MouseEvent.button, `detail` the browser's click count, `time` the
    // event's timeStamp (ms).
    bool mouse(MouseAction action, Point position, int button, int detail, unsigned mask, double time);
    // The first finger of a touch (a finger's drags scroll: docs/ATRAMENT.md "Touch").
    bool touch(TouchAction action, Point position, double time);
    bool wheel(Point position, double dx, double dy, int deltaMode, unsigned mask, Size viewport);
    bool key(bool down, std::u16string_view key, std::u16string_view code, unsigned mask, bool repeat);

    // A pinch (ui/events.h PinchEvent): a touchpad's ctrl+wheel steps until pinchEnd() (the page
    // ends it after a pause); two fingers at `a` and `b` (the first finger's touch cancelled), to
    // fingersUp().
    bool pinchWheel(Point position, double deltaY, unsigned mask);
    void pinchEnd();
    bool fingers(Point a, Point b, double time);
    void fingersUp() { pinchEnd(); }

    // A composition's end: its text committed where it was marked, else at the selection.
    void commit(std::u16string_view text);
    // Backspace as a keystroke (the mirror's sentinel deleted: at the field's start).
    bool deleteBackward();
    // A `paste` event's text: the clipboard, then ctrl-v.
    bool paste(std::u16string_view text);

    // The textarea's mirror of the focused field: at most `radius` code units on each side of the
    // selection; empty with no field.
    TextMirror mirror(int radius) const;
    // The textarea changed from `before` to `after`, its selection now [selectionStart,
    // selectionEnd]: outside a composition the edit (what differs) replaces its range of the field
    // and the caret follows; inside one `composition` is the whole composed text, ending at the
    // selection, marked where it was (a word the input method took back included); the sentinel
    // deleted is Backspace.
    void mirrorEdited(const TextMirror &before, std::u16string_view after, int selectionStart, int selectionEnd,
                      std::optional<std::u16string_view> composition);

    // Drag and drop onto the canvas (PlatformWindow::Callbacks' drag and drop): the window's
    // answers, none where nothing listens.
    std::function<DropAction(Point, const DragOffer &)> dragEntered;
    std::function<DropAction(Point)> dragMoved;
    std::function<void()> dragLeft;
    std::function<bool(Point, const DragData &, DropAction)> dropped;
    // dragenter / dragover: the action the element under the point takes (the dropEffect the
    // page answers), within what the source allows.
    DropAction dragEnter(Point position, std::string_view types, std::string_view effectAllowed);
    DropAction dragOver(Point position);
    void dragLeave();
    // The drop: each of its texts by type, then the files the page wrote (their paths,
    // newline-separated) — given to the window with the action answered last; true when an
    // element took it.
    void dropText(std::string mimeType, std::u16string text);
    bool drop(Point position, std::string_view paths);

    Point pointer() const { return m_pointer; }
    Modifiers modifiers() const { return m_modifiers; }

private:
    bool deliver(const PlatformInput &input) const { return send && send(input); }
    bool stroke(const Keystroke &keystroke);

    bool pinchStep(TouchPhase phase, Point center, float scale);
    DropAction allowed(DropAction action) const;

    Point m_pointer;
    Modifiers m_modifiers;
    bool m_touching = false;
    bool m_pinching = false;
    Point m_pinchCenter;
    float m_pinchDistance = 0;
    PointerKind m_pinchPointer = PointerKind::Touch;
    std::optional<MouseButton> m_pressed;
    DropActions m_dragAllowed = 0;
    DropAction m_dragAction = DropAction::None; // answered last (None: no drag, or refused)
    DragData m_drop;                            // the drop's texts so far
};

} // namespace brulion::atrament::web
