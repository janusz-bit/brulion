#pragma once
// A toplevel's frame on Wayland (docs/ATRAMENT.md "M4: Wayland in full"): who draws it
// (xdg-decoration's negotiated mode), its states from xdg_toplevel's configure, the protocol's
// codes for a resize's edge — the pure part, tested without a compositor.
#include "ui/platform.h"

#include <cstddef>
#include <cstdint>
#include <optional>

namespace brulion::atrament::wayland {

// The mode a compositor with xdg-decoration configured (1 client-side, 2 server-side; nullopt:
// not yet), or none when it has no xdg-decoration at all: the app's own frame then.
PlatformWindow::Decorations decorationsOf(bool hasDecorationManager, std::optional<std::uint32_t> mode);

// xdg_toplevel's states of a configure (its array of enum values).
struct ToplevelStates {
    bool maximized = false;
    bool fullscreen = false;
    bool activated = false;
    bool tiled = false; // any edge tiled against another window or the output
    bool operator==(const ToplevelStates &) const = default;
};
ToplevelStates toplevelStates(const std::uint32_t *values, std::size_t count);

// xdg_toplevel's resize_edge for an edge.
std::uint32_t resizeEdgeCode(PlatformWindow::ResizeEdge edge);

} // namespace brulion::atrament::wayland
