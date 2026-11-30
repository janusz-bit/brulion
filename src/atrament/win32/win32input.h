#pragma once
// Win32's input and pixels as Atrament takes them (docs/ATRAMENT.md "M4, Win32"): the pure parts of
// the Win32 platform — virtual keys as Keystrokes, mouse messages as buttons, wheel deltas, double
// clicks, the modifiers, a frame's pixels in a DIB — tested without a window.
#include "base/geometry.h"
#include "raster/raster.h"
#include "ui/events.h"
#include "ui/platform.h"

#include <chrono>
#include <cstdint>
#include <functional>
#include <optional>
#include <span>
#include <string>
#include <string_view>

namespace brulion::atrament::win32 {

// A key as Windows tells it: its virtual key (WM_KEYDOWN's wParam), the character it types
// without modifiers (MapVirtualKeyW(vk, MAPVK_VK_TO_CHAR), lower-case; 0 for none), the
// modifiers held and the text its WM_CHAR messages typed (`lowerText`: that text lower-case).
struct KeyPress {
    std::uint32_t vk = 0;
    char16_t base = 0;
    Modifiers modifiers;
    std::u16string text;
    std::u16string lowerText;
};

// As the Qt host's Keystroke: the key's name (`enter`, `left`, `pageup`, `f5`, a letter
// lower-case, any other character itself), the typed text only when printable and without Ctrl or
// the Windows key. AltGr is Ctrl+Alt on Windows: a key that types printable text with both held
// is AltGr's character (ą on a Polish keyboard: the key named by it, no Ctrl, no Alt).
Keystroke keystrokeOf(const KeyPress &key);

// The modifiers held, asked of `down(vk)` (GetKeyState's high bit).
Modifiers modifiersOf(const std::function<bool(std::uint32_t vk)> &down);

// A mouse message (WM_LBUTTONDOWN … WM_XBUTTONUP; `xbutton`: GET_XBUTTON_WPARAM) as a button and
// whether it went down; nullopt: no button message.
struct ButtonMessage {
    MouseButton button;
    bool down;
};
std::optional<ButtonMessage> buttonOf(std::uint32_t message, std::uint32_t xbutton);

// A wheel's delta (WM_MOUSEWHEEL / WM_MOUSEHWHEEL, WHEEL_DELTA = 120 a notch) in logical px:
// `lines` (SPI_GETWHEELSCROLLLINES, or …CHARS sideways) of 40 px a notch; positive y scrolls
// towards the end (the wheel turned towards the user), positive x to the right. A page a notch
// (WHEEL_PAGESCROLL) is `page` px.
Point wheelDelta(int delta, bool horizontal, std::uint32_t lines, float page);

// Presses of a button counted as a double or triple click: the same button within the system's
// double-click time and rectangle (GetDoubleClickTime, SM_CXDOUBLECLK × SM_CYDOUBLECLK, device px)
// of the last.
struct ClickCounter {
    std::chrono::steady_clock::time_point last;
    Point lastPosition;
    std::optional<MouseButton> lastButton;
    int count = 0;
    int press(Point p, MouseButton button, std::chrono::steady_clock::time_point now,
              std::chrono::milliseconds interval, Size slop);
};

// A frame's premultiplied RGBA pixels into a top-down 32-bit DIB (BGRA words, premultiplied: what
// SetDIBitsToDevice and UpdateLayeredWindow take), rows `strideBytes` apart.
void copyToDib(const RasterTarget &frame, std::uint32_t *dib, int strideBytes);

// What an IMM32 WM_IME_COMPOSITION carried (ImmGetCompositionStringW): the text committed
// (GCS_RESULTSTR), the text being composed (GCS_COMPSTR), the caret in it (GCS_CURSORPOS; -1
// none: its end) and the clause being converted (GCS_COMPATTR's target: targetClause).
struct ImeComposition {
    std::optional<std::u16string> result;
    std::optional<std::u16string> composing;
    int cursor = -1;
    std::optional<Range> target = {};
};
// The clause an IME is converting (its candidates are for it): the first run of
// ATTR_TARGET_CONVERTED or ATTR_TARGET_NOTCONVERTED in GCS_COMPATTR's bytes, one a character of the
// composition; nullopt when none is.
std::optional<Range> targetClause(std::span<const std::uint8_t> attributes);
// Into the focused element: the result replaces the marked text (or the selection), then the
// composition is marked with its target clause selected in it (else the caret at `cursor`); an
// empty composition leaves nothing marked.
void applyComposition(InputHandler &handler, const ImeComposition &composition);
// The composition ended (WM_IME_ENDCOMPOSITION): text still marked was cancelled, and goes.
void endComposition(InputHandler &handler);
// Where the input method's candidate window goes (device px): under the marked text's start while
// composing, else under the caret; nullopt: the element cannot tell.
std::optional<Rect> candidateRect(InputHandler &handler, float scale);

// How the user set Windows to look and move, as core's Appearance (ui/platform.h): dark apps
// (Settings → Personalisation → Colours: AppsUseLightTheme 0), a contrast theme
// (SPI_GETHIGHCONTRAST's HCF_HIGHCONTRASTON), animations off (SPI_GETCLIENTAREAANIMATION false)
// and the text size (Accessibility → Text size: TextScaleFactor, 100–225 %). AppsUseLightTheme or
// the text size nullopt: not set. A contrast theme is never "dark" (its colours are its own).
Appearance appearanceFrom(std::optional<std::uint32_t> appsUseLightTheme, std::uint32_t highContrastFlags,
                          bool clientAreaAnimation, std::optional<std::uint32_t> textScaleFactor);

// A WM_POINTER pointer's type (GetPointerType: PT_TOUCH, PT_PEN, PT_MOUSE, PT_TOUCHPAD) as
// Atrament's pointer; nullopt for the mouse and the touchpad, which come as mouse messages.
std::optional<PointerKind> pointerKindOf(std::uint32_t pointerType);
// A mouse message Windows made from a finger or a pen (GetMessageExtraInfo's signature
// 0xFF515700): already given as WM_POINTER, not to be given twice.
bool madeFromTouchOrPen(std::uintptr_t extraInfo);

// The system cursor (IDC_ARROW, IDC_IBEAM… as its resource number) shown for a style; 0: none.
std::uint32_t cursorIdOf(CursorStyle style);

// A point of the window's client area (device px) in logical px at `scale`.
Point logicalPoint(int x, int y, float scale);

} // namespace brulion::atrament::win32
