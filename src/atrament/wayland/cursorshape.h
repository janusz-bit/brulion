#pragma once
// The pointer's cursor on Wayland (docs/ATRAMENT.md "M4: Wayland in full"): cursor-shape-v1's names.
#include "ui/platform.h"

#include <cstdint>

namespace brulion::atrament::wayland {

// A cursor style as a shape of cursor-shape-v1 (wp_cursor_shape_device_v1's enum); 0 for None:
// no cursor (the pointer's surface unset).
std::uint32_t cursorShapeOf(CursorStyle style);

} // namespace brulion::atrament::wayland
