#pragma once
// X11's input as Atrament takes it (docs/ATRAMENT.md "M4: X11"): the pure part of the X11
// platform, tested without a display. Keys go through freedesktop's router (an X keycode is evdev's
// + 8, its keymap xkbcommon's); buttons and the wheel are X's own numbers.
#include "ui/platform.h"

#include <cstdint>
#include <optional>
#include <string_view>

namespace brulion::atrament::x11 {

// An X button (1 left, 2 middle, 3 right, 8 back, 9 forward) as evdev's code (BTN_*); 0 for the
// wheel's (4–7) and any other.
std::uint32_t evdevButton(std::uint8_t button);

// A wheel button as a step on an axis (0 vertical, 1 horizontal; positive towards the end: 5 down,
// 7 right), in px — a notch is a line of 40; nullopt for any other button.
struct WheelStep {
    int axis = 0;
    double value = 0;
    bool operator==(const WheelStep &) const = default;
};
std::optional<WheelStep> wheelStep(std::uint8_t button);

// A cursor style's names in the cursor theme (the CSS name first, then X's old one); null for
// None: an invisible cursor.
struct CursorNames {
    const char *name;
    const char *fallback;
};
std::optional<CursorNames> cursorNames(CursorStyle style);

// _NET_WM_MOVERESIZE's direction for a resize from an edge (top-left 0, clockwise to left 7), or
// for a move (nullopt: 8).
std::uint32_t moveResizeDirection(std::optional<PlatformWindow::ResizeEdge> edge);

// The scale of the screen's Xft.dpi in its RESOURCE_MANAGER resources (96 dpi: 1; none or
// nonsense: 1), as GTK and Qt read it.
float scaleFromResources(std::string_view resources);

} // namespace brulion::atrament::x11
