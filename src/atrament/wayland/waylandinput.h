#pragma once
// Wayland's input and buffers as Atrament takes them (docs/ATRAMENT.md "M4, step 1"): the pure
// parts of the Wayland platform, tested without a compositor.
#include "base/geometry.h"
#include "raster/raster.h"
#include "ui/events.h"

#include "ui/platform.h"

#include <chrono>
#include <cstdint>
#include <functional>
#include <optional>
#include <string>
#include <string_view>

struct xkb_context;
struct xkb_keymap;
struct xkb_state;

namespace brulion::atrament::wayland {

// An xkb keysym, the modifiers and the text the key types (xkb_state_key_get_utf8) as the Qt
// host's Keystroke: the key's name (`enter`, `left`, `pageup`, `f5`, a letter lower-case, any
// other character itself), the typed text only when printable and without Ctrl or Super.
Keystroke keystrokeFromKeysym(std::uint32_t keysym, Modifiers modifiers, std::u16string_view text);

// A Linux button code (linux/input-event-codes.h BTN_*) as a mouse button; nullopt: none of ours.
std::optional<MouseButton> buttonFromCode(std::uint32_t code);

// A cursor style as a shape of cursor-shape-v1 (wp_cursor_shape_device_v1's enum); 0 for None:
// no cursor (the pointer's surface unset).
std::uint32_t cursorShapeOf(CursorStyle style);

// A wl_pointer axis value (surface px; axis 0 vertical, 1 horizontal) as a wheel's delta.
Point wheelDelta(int axis, double value);

// How far apart two taps of a double tap may be (logical px, |dx| + |dy|).
inline constexpr float kFingerSlop = 24;

// Presses of a button counted as a double or triple click (near the last, soon enough).
struct ClickCounter {
    std::chrono::steady_clock::time_point last;
    Point lastPosition;
    std::optional<MouseButton> lastButton;
    int count = 0;
    // `slop`: how far apart (logical px, |dx| + |dy|) the presses may be — a mouse's few px, a
    // finger's more (kFingerSlop: where a second tap lands is a finger's width off).
    int press(Point p, MouseButton button, std::chrono::steady_clock::time_point now,
              std::chrono::milliseconds interval, float slop = 6);
};

// The seat's pointer and keyboard as Atrament's input, for the window the pointer is over and the
// one with the keyboard (opaque `Target`s: the platform's windows) — the Wayland listeners only
// unpack their arguments into it. The keyboard's keymap is compiled by xkbcommon; a key held
// repeats at the compositor's rate after its delay (timers through `schedule` / `cancel`).
class InputRouter {
public:
    using Target = void *;
    InputRouter();
    ~InputRouter();
    InputRouter(const InputRouter &) = delete;
    InputRouter &operator=(const InputRouter &) = delete;

    std::function<void(Target, const PlatformInput &)> send;
    std::function<void(Target, bool active)> activate;
    std::function<TimerId(std::chrono::milliseconds, std::function<void()>)> schedule;
    std::function<void(TimerId)> cancel;
    std::function<std::chrono::steady_clock::time_point()> now = [] { return std::chrono::steady_clock::now(); };

    void pointerEnter(Target target, Point p);
    void pointerLeave();
    void pointerMotion(Point p);
    void pointerButton(std::uint32_t code, bool pressed);
    void pointerAxis(int axis, double value);

    // The seat's touch: its first finger (wl_touch's id) as a pointer of kind Touch, the left
    // button held; other fingers are not used yet. A cancel ends the press without a click.
    void touchDown(Target target, std::int32_t id, Point p);
    void touchMotion(std::int32_t id, Point p);
    void touchUp(std::int32_t id);
    void touchCancel();

    // A keymap as the compositor sends it (XKB text v1), or one made from a layout's name ("pl");
    // false: it does not compile.
    bool setKeymap(std::string_view text);
    bool setLayout(const char *layout);
    void keyboardEnter(Target target);
    void keyboardLeave();
    void key(std::uint32_t evdev, bool pressed);
    void modifiers(std::uint32_t depressed, std::uint32_t latched, std::uint32_t locked, std::uint32_t group);
    void repeatInfo(int rate, int delay);
    // A window gone: no more events for it.
    void forget(Target target);

    Point pointer() const { return m_pointer; }
    Modifiers currentModifiers() const { return m_modifiers; }
    Target pointerTarget() const { return m_pointerTarget; }
    Target keyboardTarget() const { return m_keyboardTarget; }

private:
    Keystroke keystroke(std::uint32_t evdev) const;
    void deliver(Target target, const PlatformInput &input) const;
    void startRepeat(std::uint32_t evdev, std::chrono::milliseconds after);
    void endTouch(bool cancelled);
    void stopRepeat();
    void useKeymap(xkb_keymap *keymap);

    xkb_context *m_xkb = nullptr;
    xkb_keymap *m_keymap = nullptr;
    xkb_state *m_state = nullptr;
    Target m_pointerTarget = nullptr;
    Target m_keyboardTarget = nullptr;
    Point m_pointer;
    std::optional<MouseButton> m_pressed;
    struct Finger {
        Target target = nullptr;
        std::int32_t id = 0;
        Point position;
    };
    std::optional<Finger> m_finger; // the first one down
    ClickCounter m_clicks;
    Modifiers m_modifiers;
    int m_repeatRate = 25;
    int m_repeatDelay = 400;
    TimerId m_repeatTimer = 0;
    std::uint32_t m_repeatKey = 0;
};

// UTF-8 (xkb's text, the protocol's strings) and Atrament's UTF-16; a broken sequence as U+FFFD.
std::u16string utf16FromUtf8(std::string_view text);
std::string utf8FromUtf16(std::u16string_view text);

// A frame's premultiplied RGBA pixels into a wl_shm buffer of WL_SHM_FORMAT_ARGB8888 (native
// little-endian words, premultiplied), rows `strideBytes` apart (its padding left as it is).
void copyToArgb8888(const RasterTarget &frame, std::uint32_t *buffer, int strideBytes);

} // namespace brulion::atrament::wayland
