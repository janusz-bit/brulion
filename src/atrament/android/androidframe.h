#pragma once
// A window buffer's pixels as the CPU renderer's view (raster/raster.h's RasterView): AndroidWindow
// draws a frame straight into the buffer ANativeWindow_lock gives when its format is the renderer's
// pixel (RGBA8: WINDOW_FORMAT_RGBA_8888, or RGBX_8888 whose fourth byte the compositor ignores),
// else — another format, a buffer smaller than the frame — it draws into its own target and copies.
// Pure (no NDK): the desktop's tests decide it too.
#include "raster/raster.h"

#include <cstdint>
#include <optional>

namespace brulion::atrament::droid {

// ANativeWindow_Buffer's fields (in pixels), and the frame's size.
struct WindowBuffer {
    void *bits = nullptr;
    std::int32_t width = 0;
    std::int32_t height = 0;
    std::int32_t stride = 0;
    std::int32_t format = 0;
};

// The buffer as the frame's view; nullopt: draw elsewhere and copy (never a wrong picture).
std::optional<RasterView> directView(const WindowBuffer &buffer, int frameWidth, int frameHeight);

// What ANativeWindow_lock answered to draw (its inOutDirtyBounds, pixels) as the renderer's damage:
// nullopt for the whole frame (or more).
std::optional<Rect> damageOf(int left, int top, int right, int bottom, int frameWidth, int frameHeight);

} // namespace brulion::atrament::droid
