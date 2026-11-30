#pragma once
// A surface's scale on Wayland (docs/ATRAMENT.md "M4: Wayland in full"): what the compositor
// prefers — a fraction in 120ths (wp_fractional_scale_v1) or a whole number (wl_surface's
// preferred_buffer_scale, the outputs' scale before version 6) — and the buffer drawn for it.
#include "base/geometry.h"

#include <cstdint>

namespace brulion::atrament::wayland {

struct SurfaceScale {
    // Device px per logical px × 120 (wp_fractional_scale_v1's unit; 120: 1, 180: 1.5).
    std::uint32_t per120 = 120;
    // A fraction the compositor gave: the buffer at that scale shown through a viewport; else a
    // whole scale set as the buffer's (wl_surface_set_buffer_scale).
    bool fractional = false;

    static SurfaceScale fromFraction(std::uint32_t per120) { return {per120 > 0 ? per120 : 120, true}; }
    static SurfaceScale fromInteger(std::int32_t scale) { return {std::uint32_t(scale > 0 ? scale : 1) * 120, false}; }
    float factor() const { return float(per120) / 120.0f; }
    bool operator==(const SurfaceScale &) const = default;
};

// The buffer for a surface of `logical` size at `scale`: its size in device px (a fraction's
// rounded half away from zero, as the protocol asks), the scale set on it (1 with a viewport) and
// whether a viewport maps it onto the logical size (whole px: the viewport's destination).
struct BufferGeometry {
    int width = 1;
    int height = 1;
    int bufferScale = 1;
    bool viewport = false;
    int logicalWidth = 1;
    int logicalHeight = 1;
    bool operator==(const BufferGeometry &) const = default;
};
BufferGeometry bufferGeometry(Size logical, SurfaceScale scale);

} // namespace brulion::atrament::wayland
