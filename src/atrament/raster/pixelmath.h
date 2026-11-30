#pragma once

// The pixel arithmetic every renderer shares, so the GPU renderers' instances (gpu/gpuframe.cpp)
// land on the very pixels and colours the CPU renderer (raster/raster.cpp) draws: which whole
// pixels a rectangle touches, where a sprite's origin falls, radii, border widths and far
// rectangles clamped, a colour premultiplied, CSS's gradient line. One place for each decision;
// header-only, so a renderer includes it without linking the CPU renderer.

#include "base/color.h"
#include "base/geometry.h"
#include "scene/atlas.h"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <numbers>
#include <optional>

namespace brulion::atrament::pixelmath {

// Whole pixels [x0, x1) × [y0, y1).
struct IRect {
    int x0 = 0;
    int y0 = 0;
    int x1 = 0;
    int y1 = 0;

    bool isEmpty() const { return x0 >= x1 || y0 >= y1; }
    std::size_t area() const { return isEmpty() ? 0 : std::size_t(x1 - x0) * std::size_t(y1 - y0); }
    IRect intersected(const IRect &o) const
    {
        return {std::max(x0, o.x0), std::max(y0, o.y0), std::min(x1, o.x1), std::min(y1, o.y1)};
    }
};

// floor / ceil of `v` kept within [lo, hi]; NaN gives lo. Without libm's calls: the per-row
// bounds use them several times a row.
inline int floorIn(float v, int lo, int hi)
{
    if (!(v > float(lo)))
        return lo;
    if (!(v < float(hi)))
        return hi;
    const int i = int(v);
    return float(i) > v ? i - 1 : i;
}

inline int ceilIn(float v, int lo, int hi)
{
    if (!(v > float(lo)))
        return lo;
    if (!(v < float(hi)))
        return hi;
    const int i = int(v);
    return float(i) < v ? i + 1 : i;
}

// The whole pixels a rectangle touches (edges rounded outwards), cut to `clip`; nothing for an
// empty or NaN rectangle.
inline IRect pixelsCovering(const Rect &r, const IRect &clip)
{
    if (r.isEmpty())
        return {};
    IRect p{floorIn(r.left(), clip.x0, clip.x1), floorIn(r.top(), clip.y0, clip.y1),
            ceilIn(r.right(), clip.x0, clip.x1), ceilIn(r.bottom(), clip.y0, clip.y1)};
    return p.isEmpty() ? IRect{} : p;
}

// The whole pixel a sprite's origin falls on (half-way rounds up), or nullopt for NaN and far away
// values. Without libm's call, once a glyph.
inline std::optional<int> pixelOrigin(float v)
{
    if (!(std::abs(v) < 1e9f))
        return std::nullopt;
    return floorIn(v + 0.5f, -1000000000, 1000000000);
}

// Where a monochrome sprite's texels land: those of its tile that exist in its page (a malformed
// tile may reach past the page's edge) at texel + (sx, sy), cut to `clip`; nullopt for a NaN or far
// origin or nothing left.
struct SpritePlacement {
    IRect region;
    std::int64_t sx = 0;
    std::int64_t sy = 0;
};

inline std::optional<SpritePlacement> spritePlacement(const AtlasTile &tile, int pageWidth, int pageHeight,
                                                      const Rect &bounds, const IRect &clip)
{
    const std::optional<int> originX = pixelOrigin(bounds.left());
    const std::optional<int> originY = pixelOrigin(bounds.top());
    if (!originX || !originY)
        return std::nullopt;
    const std::int64_t tx0 = std::max<std::int64_t>(tile.x, 0);
    const std::int64_t ty0 = std::max<std::int64_t>(tile.y, 0);
    const std::int64_t tx1 = std::min<std::int64_t>(std::int64_t(tile.x) + tile.width, pageWidth);
    const std::int64_t ty1 = std::min<std::int64_t>(std::int64_t(tile.y) + tile.height, pageHeight);
    SpritePlacement at;
    at.sx = std::int64_t(*originX) - tile.x;
    at.sy = std::int64_t(*originY) - tile.y;
    const auto within = [](std::int64_t v, int lo, int hi) { return int(std::clamp<std::int64_t>(v, lo, hi)); };
    at.region = {within(tx0 + at.sx, clip.x0, clip.x1), within(ty0 + at.sy, clip.y0, clip.y1),
                 within(tx1 + at.sx, clip.x0, clip.x1), within(ty1 + at.sy, clip.y0, clip.y1)};
    if (at.region.isEmpty())
        return std::nullopt;
    return at;
}

// A colour sprite's texels that may be read: its tile within its page.
inline IRect tileTexels(const AtlasTile &tile, int pageWidth, int pageHeight)
{
    IRect t;
    t.x0 = std::clamp(tile.x, 0, pageWidth);
    t.y0 = std::clamp(tile.y, 0, pageHeight);
    t.x1 = int(std::clamp<std::int64_t>(std::int64_t(tile.x) + tile.width, t.x0, pageWidth));
    t.y1 = int(std::clamp<std::int64_t>(std::int64_t(tile.y) + tile.height, t.y0, pageHeight));
    return t;
}

// [0, 1]; NaN gives 0.
inline float clamp01(float v)
{
    return v > 0 ? (v < 1 ? v : 1) : 0;
}

// A colour premultiplied in [0, 1], its components clamped first (NaN: 0).
struct Premul {
    float r = 0;
    float g = 0;
    float b = 0;
    float a = 0;
};

inline Premul premul(Color c)
{
    const float a = clamp01(c.a);
    return {clamp01(c.r) * a, clamp01(c.g) * a, clamp01(c.b) * a, a};
}

// Radii no larger than half the shorter side; NaN and negative radii are 0.
inline Corners clampRadii(const Corners &c, Size size)
{
    const float limit = std::max(0.0f, std::min(size.width, size.height) / 2);
    const auto f = [limit](float r) { return r > 0 ? std::min(r, limit) : 0.0f; };
    return {f(c.topLeft), f(c.topRight), f(c.bottomRight), f(c.bottomLeft)};
}

// Border widths; NaN and negative widths are 0.
inline Edges clampWidths(const Edges &e)
{
    const auto f = [](float w) { return w > 0 ? w : 0.0f; };
    return {f(e.top), f(e.right), f(e.bottom), f(e.left)};
}

// A rectangle far larger than the target loses float precision at its far edges: such sides move
// to `margin` outside the target, which changes no pixel of it when `margin` exceeds every radius
// and width that shapes those sides.
inline Rect limitTo(const Rect &r, const IRect &target, float margin)
{
    return Rect::fromLTRB(std::max(r.left(), float(target.x0) - margin), std::max(r.top(), float(target.y0) - margin),
                          std::min(r.right(), float(target.x1) + margin),
                          std::min(r.bottom(), float(target.y1) + margin));
}

// CSS's linear-gradient(angle) over `box` as t = gx·x + gy·y + g0: 0° to the top, 90° to the
// right; the gradient line runs through the centre, as long as the box's projection onto it, so
// the start and end colours fall on the corners (or edges) it points from and to.
struct GradientLine {
    float gx = 0;
    float gy = 0;
    float g0 = 0;
};

inline GradientLine gradientLine(const Rect &box, float angleDegrees)
{
    float a = std::fmod(angleDegrees, 360.0f);
    if (a < 0)
        a += 360.0f;
    float dx;
    float dy;
    if (a == 0) {
        dx = 0;
        dy = -1;
    } else if (a == 90) {
        dx = 1;
        dy = 0;
    } else if (a == 180) {
        dx = 0;
        dy = 1;
    } else if (a == 270) {
        dx = -1;
        dy = 0;
    } else {
        const double rad = double(a) * std::numbers::pi / 180.0;
        dx = float(std::sin(rad));
        dy = float(-std::cos(rad));
    }
    const float length = std::abs(box.width() * dx) + std::abs(box.height() * dy);
    GradientLine line;
    line.gx = dx / length;
    line.gy = dy / length;
    const Point c = box.center();
    line.g0 = 0.5f - (c.x * line.gx + c.y * line.gy);
    return line;
}

} // namespace brulion::atrament::pixelmath
