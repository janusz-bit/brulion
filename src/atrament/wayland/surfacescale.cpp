#include "wayland/surfacescale.h"

#include <algorithm>
#include <cmath>

namespace brulion::atrament::wayland {

namespace {

// A logical length at a scale in 120ths, rounded half away from zero; at least one px.
int scaled(float logical, std::uint32_t per120)
{
    return std::max(1, int(std::lround(double(std::ceil(logical)) * per120 / 120.0)));
}

} // namespace

BufferGeometry bufferGeometry(Size logical, SurfaceScale scale)
{
    BufferGeometry g;
    g.width = scaled(logical.width, scale.per120);
    g.height = scaled(logical.height, scale.per120);
    g.viewport = scale.fractional;
    g.bufferScale = scale.fractional ? 1 : int(scale.per120 / 120);
    g.logicalWidth = scaled(logical.width, 120);
    g.logicalHeight = scaled(logical.height, 120);
    return g;
}

} // namespace brulion::atrament::wayland
