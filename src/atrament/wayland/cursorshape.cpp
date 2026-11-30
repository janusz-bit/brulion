#include "wayland/cursorshape.h"

#include "cursor-shape-v1-client-protocol.h"

#include <iterator>

namespace brulion::atrament::wayland {

std::uint32_t cursorShapeOf(CursorStyle style)
{
    // In CursorStyle's order.
    static constexpr std::uint32_t kShapes[] = {
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_DEFAULT,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_TEXT,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_POINTER,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_CROSSHAIR,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_GRAB,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_GRABBING,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_EW_RESIZE,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_NS_RESIZE,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_COL_RESIZE,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_ROW_RESIZE,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_NOT_ALLOWED,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_WAIT,
            0, // None
    };
    static_assert(std::size(kShapes) == std::size_t(CursorStyle::None) + 1);
    return kShapes[std::size_t(style)];
}

} // namespace brulion::atrament::wayland
