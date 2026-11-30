#pragma once
// Android's input as Atrament takes it (docs/ATRAMENT.md "M4, step 2"): a MotionEvent's and a
// KeyEvent's values, as AtramentView hands them over through JNI, into Atrament's events. Pure:
// built and tested on every platform (Android's constants written out below).
#include "base/geometry.h"
#include "ui/events.h"

#include <chrono>
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

namespace brulion::atrament::droid {

// android.view.MotionEvent's masked actions, tool types and button states; KeyEvent's meta state.
namespace motion {
inline constexpr int Down = 0, Up = 1, Move = 2, Cancel = 3, PointerDown = 5, PointerUp = 6, HoverMove = 7, Scroll = 8,
                     HoverEnter = 9, HoverExit = 10;
inline constexpr int ToolFinger = 1, ToolStylus = 2, ToolMouse = 3, ToolEraser = 4;
inline constexpr int ButtonPrimary = 1, ButtonSecondary = 2, ButtonTertiary = 4, ButtonBack = 8, ButtonForward = 16,
                     ButtonStylusPrimary = 32, ButtonStylusSecondary = 64;
} // namespace motion
namespace meta {
inline constexpr int Shift = 0x1, Alt = 0x2, Ctrl = 0x1000, Meta = 0x10000, Function = 0x8;
} // namespace meta

Modifiers modifiersFromMeta(int metaState);

// A KeyEvent: its key code, meta state, the character the key gives without modifiers
// (`getUnicodeChar(0)`: its name when it has no name of its own) and the one it types
// (`getUnicodeChar(metaState)`; 0: none). Named as the other platforms name keys (`enter`,
// `backspace`, `left`, `pageup`, `f5`, a letter lower-case); the typed text only when printable
// and without Ctrl or Meta.
Keystroke keystrokeFromKeyCode(int keyCode, int metaState, char32_t baseChar, char32_t typedChar);

// One MotionEvent as AtramentView hands it over: the masked action, the tool and buttons of the
// pointer it is about, the first pointer's position (dp), the wheel's axes (ACTION_SCROLL:
// AXIS_HSCROLL, AXIS_VSCROLL), its time (the input clock, ms) and how many pointers are down.
struct Motion {
    int action = motion::Down;
    int toolType = motion::ToolFinger;
    int buttonState = 0;
    int metaState = 0;
    Point position;
    Point scroll;
    EventTime time{0};
    int pointerCount = 1;
    Point second{}; // the second pointer's position (dp), while two are down
};

// The view's MotionEvents as Atrament's events: the first pointer is the one followed (a finger
// or a pen as PointerKind::Touch / Pen, a mouse with its buttons); a second finger cancels its
// press (the window's touch gesture then ends, nothing is clicked) and starts a pinch around the
// two (PinchEvent: each step's scale relative to the one before) until one of them is up — the rest
// of that gesture is ignored; taps soon after one another near the last count as double and
// triple clicks.
class MotionRouter {
public:
    std::chrono::milliseconds doubleTapInterval{300};
    float doubleTapSlop = 32; // dp

    std::vector<PlatformInput> route(const Motion &m);

private:
    std::vector<PlatformInput> pressed(const Motion &m);
    std::vector<PlatformInput> pinch(const Motion &m, TouchPhase phase);
    std::vector<PlatformInput> moved(const Motion &m, bool followed);
    std::vector<PlatformInput> secondDown(const Motion &m);
    std::vector<PlatformInput> lifted(const Motion &m, bool followed);
    std::vector<PlatformInput> hovering(const Motion &m) const;
    std::vector<PlatformInput> press(const Motion &m, PointerKind kind);
    std::vector<PlatformInput> release(const Motion &m, bool cancelled);
    int countClick(Point p, EventTime time);

    std::optional<MouseButton> m_pressed;
    PointerKind m_kind = PointerKind::Touch;
    bool m_ignoring = false;   // after a second finger, until every finger is up
    bool m_pinching = false;   // two fingers: a pinch between the second's down and a finger up
    float m_pinchDistance = 0; // between them at the step before
    int m_clickCount = 1;
    std::optional<EventTime> m_lastTap;
    Point m_lastTapAt;
    int m_tapCount = 0;
};

// One notch of a mouse wheel (AXIS_VSCROLL 1.0) in logical px, as Wayland's discrete steps.
inline constexpr float kWheelLine = 40;

} // namespace brulion::atrament::droid
