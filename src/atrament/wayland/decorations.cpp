#include "wayland/decorations.h"

#include "xdg-decoration-unstable-v1-client-protocol.h"
#include "xdg-shell-client-protocol.h"

#include <iterator>

namespace brulion::atrament::wayland {

PlatformWindow::Decorations decorationsOf(bool hasDecorationManager, std::optional<std::uint32_t> mode)
{
    using D = PlatformWindow::Decorations;
    if (!hasDecorationManager)
        return D::Client;
    // (Asked for server-side: until the compositor says otherwise, that.)
    return mode == ZXDG_TOPLEVEL_DECORATION_V1_MODE_CLIENT_SIDE ? D::Client : D::Server;
}

ToplevelStates toplevelStates(const std::uint32_t *values, std::size_t count)
{
    ToplevelStates s;
    for (std::size_t i = 0; i < count; ++i) {
        switch (values[i]) {
        case XDG_TOPLEVEL_STATE_MAXIMIZED: s.maximized = true; break;
        case XDG_TOPLEVEL_STATE_FULLSCREEN: s.fullscreen = true; break;
        case XDG_TOPLEVEL_STATE_ACTIVATED: s.activated = true; break;
        case XDG_TOPLEVEL_STATE_TILED_LEFT:
        case XDG_TOPLEVEL_STATE_TILED_RIGHT:
        case XDG_TOPLEVEL_STATE_TILED_TOP:
        case XDG_TOPLEVEL_STATE_TILED_BOTTOM: s.tiled = true; break;
        default: break; // (resizing, suspended, constraints: not used)
        }
    }
    return s;
}

std::uint32_t resizeEdgeCode(PlatformWindow::ResizeEdge edge)
{
    // In ResizeEdge's order.
    static constexpr std::uint32_t kCodes[] = {
            XDG_TOPLEVEL_RESIZE_EDGE_TOP,         XDG_TOPLEVEL_RESIZE_EDGE_BOTTOM,
            XDG_TOPLEVEL_RESIZE_EDGE_LEFT,        XDG_TOPLEVEL_RESIZE_EDGE_RIGHT,
            XDG_TOPLEVEL_RESIZE_EDGE_TOP_LEFT,    XDG_TOPLEVEL_RESIZE_EDGE_TOP_RIGHT,
            XDG_TOPLEVEL_RESIZE_EDGE_BOTTOM_LEFT, XDG_TOPLEVEL_RESIZE_EDGE_BOTTOM_RIGHT,
    };
    static_assert(std::size(kCodes) == std::size_t(PlatformWindow::ResizeEdge::BottomRight) + 1);
    return kCodes[std::size_t(edge)];
}

} // namespace brulion::atrament::wayland
