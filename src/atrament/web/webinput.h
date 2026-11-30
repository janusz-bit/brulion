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

namespace brulion::atrament::web {

// The modifier bits the page's script packs from a DOM event (ctrlKey, altKey, shiftKey, metaKey,
// getModifierState("AltGraph")).
enum ModifierBit : unsigned { ModCtrl = 1, ModAlt = 2, ModShift = 4, ModMeta = 8, ModAltGraph = 16 };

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

    // The hidden textarea: compositionupdate's text marked in the field; compositionend's (or an
    // `input` event's insertText) committed where the composition, else the selection, is.
    void compose(std::u16string_view text);
    void commit(std::u16string_view text);
    // An `input` event's deleteContentBackward (Android's keyboards send no key): Backspace.
    bool deleteBackward();
    // A `paste` event's text: the clipboard, then ctrl-v.
    bool paste(std::u16string_view text);

    Point pointer() const { return m_pointer; }
    Modifiers modifiers() const { return m_modifiers; }

private:
    bool deliver(const PlatformInput &input) const { return send && send(input); }
    bool stroke(const Keystroke &keystroke);

    Point m_pointer;
    Modifiers m_modifiers;
    std::optional<MouseButton> m_pressed;
};

} // namespace brulion::atrament::web
