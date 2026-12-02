#include "gpuframe.h"

#include "base/hash.h"
#include "raster/pixelmath.h"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <numbers>
#include <optional>
#include <variant>

namespace brulion::atrament {

namespace {

// ---- The CPU renderer's arithmetic (raster/pixelmath.h), so both draw the same pixels ----------

using namespace pixelmath;

// Centre and half sizes of a rounded rectangle, as the CPU renderer's RoundedRect::of (zero for an
// empty one).
void setBox(float out[4], const Rect &r)
{
    if (r.isEmpty()) {
        out[0] = out[1] = out[2] = out[3] = 0;
        return;
    }
    const float hw = r.width() / 2;
    const float hh = r.height() / 2;
    out[0] = r.left() + hw;
    out[1] = r.top() + hh;
    out[2] = hw;
    out[3] = hh;
}

void set4(float out[4], float a, float b, float c, float d)
{
    out[0] = a;
    out[1] = b;
    out[2] = c;
    out[3] = d;
}

void setColor(float out[4], const Premul &p)
{
    set4(out, p.r, p.g, p.b, p.a);
}

void setRadii(float out[4], const Corners &c)
{
    set4(out, c.topLeft, c.topRight, c.bottomRight, c.bottomLeft);
}

void setRect(float out[4], const IRect &r)
{
    set4(out, float(r.x0), float(r.y0), float(r.x1), float(r.y1));
}

// CSS's linear-gradient(angle) over `box`: gx, gy, g0 of t = gx·x + gy·y + g0.
void setGradient(float out[4], const Rect &box, float angleDegrees)
{
    const GradientLine line = gradientLine(box, angleDegrees);
    set4(out, line.gx, line.gy, line.g0, 1);
}

// Below this blur a shadow is a sharp rounded rectangle.
constexpr float kMinBlur = 0.01f;

// ---- Building ------------------------------------------------------------------------------------

// A batch's instances as bytes: appended with their size known when compiled (an inline copy, no
// zeroing), the storage grown by doubling and kept from frame to frame (GpuFrameBuilder's spare).
struct InstanceBytes {
    std::vector<std::byte> storage; // its size is the capacity; [0, size) is used
    std::size_t size = 0;

    template<typename T>
    void append(const T &instance)
    {
        if (size + sizeof(T) > storage.size())
            storage.resize(std::max(storage.size() * 2, size + sizeof(T) * 64));
        std::memcpy(storage.data() + size, &instance, sizeof(T));
        size += sizeof(T);
    }
};

class Writer {
public:
    Writer(GpuFrame &frame, const Atlas &atlas, Atlas &paths, CoverageRasterizer &rasterizer,
           std::vector<std::vector<std::byte>> &spare)
        : m_frame(frame)
        , m_atlas(atlas)
        , m_paths(paths)
        , m_rasterizer(rasterizer)
        , m_spare(spare)
        , m_full{0, 0, frame.width, frame.height}
    { }

    void add(const Primitive &p, const IRect &visible)
    {
        std::visit([&](const auto &prim) { draw(prim, visible); }, p);
    }

private:
    // The batches in painter's order, each with its instances and the pixels they reach, until
    // finish() lays them out in the frame.
    struct Pending {
        GpuBatch batch;
        IRect bounds;
        InstanceBytes bytes;
    };

    template<typename T>
    void emit(GpuKind kind, GpuTexture texture, const T &instance)
    {
        static_assert(sizeof(T) % 16 == 0);
        const IRect r{int(instance.rect[0]), int(instance.rect[1]), int(instance.rect[2]), int(instance.rect[3])};
        Pending *into = joinable(kind, texture, r);
        if (!into) {
            InstanceBytes bytes;
            if (!m_spare.empty()) {
                bytes.storage = std::move(m_spare.back());
                m_spare.pop_back();
            }
            m_pending.push_back(Pending{GpuBatch{kind, texture, 0, 0}, r, std::move(bytes)});
            into = &m_pending.back();
        }
        into->bounds = {std::min(into->bounds.x0, r.x0), std::min(into->bounds.y0, r.y0),
                        std::max(into->bounds.x1, r.x1), std::max(into->bounds.y1, r.y1)};
        into->bytes.append(instance);
        ++into->batch.count;
        ++m_frame.primitives;
    }

    // The latest batch of this kind and texture that the pixels `r` may join: none of the batches
    // drawn after it reaches them (painter's order only matters where pixels overlap). A page's
    // rows — a highlight under its glyphs, row after row — become one batch of quads and one of
    // glyphs instead of two a row.
    Pending *joinable(GpuKind kind, const GpuTexture &texture, const IRect &r)
    {
        constexpr int kLookback = 64; // (the batches looked back over: a frame has a few dozen)
        int looked = 0;
        for (auto it = m_pending.rbegin(); it != m_pending.rend() && looked < kLookback; ++it, ++looked) {
            if (it->batch.kind == kind && it->batch.texture == texture)
                return &*it;
            if (overlaps(it->bounds, r))
                return nullptr;
        }
        return nullptr;
    }

    static bool overlaps(const IRect &a, const IRect &b)
    {
        return a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1;
    }

public:
    // The batches into the frame: their instances one after another, each batch's at its offset.
    void finish()
    {
        std::size_t total = 0;
        for (const Pending &p : m_pending)
            total += p.bytes.size;
        m_frame.instances.reserve(total);
        for (Pending &p : m_pending) {
            p.batch.offset = m_frame.instances.size();
            m_frame.instances.insert(m_frame.instances.end(), p.bytes.storage.begin(),
                                     p.bytes.storage.begin() + std::ptrdiff_t(p.bytes.size));
            m_frame.batches.push_back(p.batch);
            m_spare.push_back(std::move(p.bytes.storage));
        }
        m_pending.clear();
    }
    std::size_t batchCount() const { return m_pending.size(); }

private:
    // The quad's fill (a gradient's second colour and line) and border colour; false when none of
    // them shows.
    static bool setQuadPaint(GpuQuadInstance &g, const Quad &q, const Edges &widths)
    {
        const Premul fill = premul(q.background.color);
        Premul fill2 = fill;
        set4(g.gradient, 0, 0, 0, 0);
        if (q.background.kind == Background::Kind::LinearGradient) {
            fill2 = premul(q.background.color2);
            setGradient(g.gradient, q.bounds, q.background.angle);
        }
        Premul border = premul(q.borderColor);
        const bool hasBorder = border.a > 0 && !widths.isZero();
        if (!hasBorder)
            border = {};
        setColor(g.fill, fill);
        setColor(g.fill2, fill2);
        setColor(g.border, border);
        return hasBorder || fill.a > 0 || fill2.a > 0;
    }

    // The rounded box (limited to near the target) and, with a border, the box inside it.
    void setQuadShape(GpuQuadInstance &g, const Quad &q, const Edges &widths, bool hasBorder) const
    {
        const Corners radii = clampRadii(q.cornerRadii, q.bounds.size);
        const float maxWidth = std::max(std::max(widths.top, widths.right), std::max(widths.bottom, widths.left));
        const Rect geometry = limitTo(q.bounds, m_full, radii.max() + maxWidth + 2);
        setBox(g.outer, geometry);
        setRadii(g.outerRadii, radii);
        if (!hasBorder)
            return;
        const Rect innerRect = geometry.inset(widths);
        const Corners innerRadii = clampRadii(Corners{radii.topLeft - std::max(widths.top, widths.left),
                                                      radii.topRight - std::max(widths.top, widths.right),
                                                      radii.bottomRight - std::max(widths.bottom, widths.right),
                                                      radii.bottomLeft - std::max(widths.bottom, widths.left)},
                                              innerRect.size);
        setBox(g.inner, innerRect);
        setRadii(g.innerRadii, innerRadii);
    }

    void draw(const Quad &q, const IRect &clip)
    {
        if (q.bounds.isEmpty())
            return;
        const IRect region = pixelsCovering(q.bounds, clip);
        if (region.isEmpty())
            return;
        GpuQuadInstance g{};
        const Edges widths = clampWidths(q.borderWidths);
        if (!setQuadPaint(g, q, widths))
            return;
        setRect(g.rect, region);
        setQuadShape(g, q, widths, g.border[3] > 0);
        emit(GpuKind::Quad, {}, g);
    }

    void draw(const Shadow &s, const IRect &clip)
    {
        if (s.bounds.isEmpty())
            return;
        const Premul color = premul(s.color);
        if (!(color.a > 0))
            return;
        const Corners radii = clampRadii(s.cornerRadii, s.bounds.size);
        if (!(s.blurRadius >= kMinBlur)) {
            Quad sharp;
            sharp.bounds = s.bounds;
            sharp.background = Background::solid(s.color);
            sharp.cornerRadii = radii;
            draw(sharp, clip);
            return;
        }
        const float sigma = s.blurRadius / 2;
        const float reach = 3 * sigma;
        const IRect region = pixelsCovering(s.bounds.dilated(reach), clip);
        if (region.isEmpty())
            return;
        GpuShadowInstance g{};
        setRect(g.rect, region);
        setBox(g.box, limitTo(s.bounds, m_full, radii.max() + 6 * sigma + 2));
        setRadii(g.radii, radii);
        setColor(g.color, color);
        set4(g.blur, sigma, std::numbers::sqrt2_v<float> / 2 / sigma,
             1 / (std::sqrt(2 * std::numbers::pi_v<float>) * sigma), reach);
        emit(GpuKind::Shadow, {}, g);
    }

    // Coverage texels at `shift` (texel = pixel − shift), tinted.
    void sprite(GpuTexture texture, const IRect &region, std::int64_t sx, std::int64_t sy, const Premul &color)
    {
        GpuSpriteInstance g{};
        setRect(g.rect, region);
        set4(g.shift, float(sx), float(sy), 0, 0);
        setColor(g.color, color);
        emit(GpuKind::Sprite, texture, g);
    }

    void draw(const MonochromeSprite &s, const IRect &clip)
    {
        const AtlasTile &tile = s.tile;
        if (tile.isEmpty() || tile.page >= m_atlas.pages().size() || s.bounds.isEmpty())
            return;
        const AtlasPage &page = m_atlas.pages()[tile.page];
        if (page.kind != AtlasKind::Alpha)
            return;
        const Premul color = premul(s.color);
        if (!(color.a > 0))
            return;
        const std::optional<SpritePlacement> at = spritePlacement(tile, page.width, page.height, s.bounds, clip);
        if (!at)
            return;
        sprite(GpuTexture{GpuTexture::Source::Atlas, tile.page, 0}, at->region, at->sx, at->sy, color);
    }

    // `source` (texel space, within `limits`) scaled into `bounds`, cut to the rounded corners.
    void image(GpuTexture texture, const Rect &bounds, const Corners &cornerRadii, const IRect &limits,
               const Rect &source, float opacity, bool grayscale, const IRect &clip)
    {
        if (bounds.isEmpty() || source.isEmpty() || limits.isEmpty())
            return;
        const float alpha = clamp01(opacity);
        if (!(alpha > 0))
            return;
        const IRect region = pixelsCovering(bounds, clip);
        if (region.isEmpty())
            return;
        const Corners radii = clampRadii(cornerRadii, bounds.size);
        GpuImageInstance g{};
        setRect(g.rect, region);
        setBox(g.shape, limitTo(bounds, m_full, radii.max() + 2));
        setRadii(g.radii, radii);
        set4(g.map, bounds.left(), bounds.top(), source.width() / bounds.width(), source.height() / bounds.height());
        set4(g.source, source.left(), source.top(), alpha, grayscale ? 1.0f : 0.0f);
        setRect(g.limits, limits);
        emit(GpuKind::Image, texture, g);
    }

    void draw(const ColorSprite &s, const IRect &clip)
    {
        const AtlasTile &tile = s.tile;
        if (tile.isEmpty() || tile.page >= m_atlas.pages().size())
            return;
        const AtlasPage &page = m_atlas.pages()[tile.page];
        if (page.kind != AtlasKind::Color)
            return;
        const IRect limits = tileTexels(tile, page.width, page.height);
        const Rect source = Rect::fromXYWH(float(tile.x), float(tile.y), float(tile.width), float(tile.height));
        image(GpuTexture{GpuTexture::Source::Atlas, tile.page, 0}, s.bounds, Corners{}, limits, source, s.opacity,
              s.grayscale, clip);
    }

    void draw(const Picture &p, const IRect &clip)
    {
        const ImageData *data = p.image.get();
        if (!data || data->width <= 0 || data->height <= 0
            || data->pixels.size() < std::size_t(data->width) * std::size_t(data->height))
            return;
        const Rect whole = Rect::fromXYWH(0, 0, float(data->width), float(data->height));
        const Rect source = p.source.isEmpty() ? whole : p.source;
        const IRect limits{floorIn(source.left(), 0, data->width), floorIn(source.top(), 0, data->height),
                           ceilIn(source.right(), 0, data->width), ceilIn(source.bottom(), 0, data->height)};
        const std::size_t batches = batchCount();
        image(GpuTexture{GpuTexture::Source::Picture, 0, data->id}, p.bounds, p.cornerRadii, limits, source, p.opacity,
              p.grayscale, clip);
        if (batchCount() != batches)
            m_frame.pictures.push_back(p.image);
    }

    // A path's points relative to its tile's origin, far ones clamped (as the CPU renderer's).
    struct PathFrame {
        float ox = 0;
        float oy = 0;
        Point operator()(const Point &pt) const
        {
            constexpr float kFar = 1e7f;
            return Point{std::clamp(pt.x - ox, -kFar, kFar), std::clamp(pt.y - oy, -kFar, kFar)};
        }
    };

    // Each contour's [begin, end) as the CPU renderer reads them (ends clamped, the rest one more
    // contour).
    template<typename F>
    static void forEachContour(const PathPrimitive &p, F &&contour)
    {
        const std::size_t n = p.points.size();
        std::size_t start = 0;
        for (const std::uint32_t e : p.contourEnds) {
            const std::size_t end = std::clamp<std::size_t>(e, start, n);
            contour(start, end);
            start = end;
        }
        if (start < n)
            contour(start, n);
    }

    // The path atlas's key: the tile's size, the fill rule and every contour's local points.
    static std::uint64_t pathKey(const PathPrimitive &p, const PathFrame &local, int w, int h)
    {
        std::uint64_t key = hashCombine(hashCombine(hashValue(w), std::uint64_t(h)), std::uint64_t(p.fillRule));
        forEachContour(p, [&](std::size_t begin, std::size_t end) {
            key = hashCombine(key, end - begin);
            for (std::size_t i = begin; i < end; ++i) {
                const Point l = local(p.points[i]);
                key = hashFloat(l.y, hashFloat(l.x, key));
            }
        });
        return key;
    }

    // The path's coverage in a w × h tile.
    AtlasBitmap rasterizePath(const PathPrimitive &p, const PathFrame &local, int w, int h)
    {
        m_rasterizer.reset(w, h);
        m_rasterizer.setFillRule(p.fillRule);
        forEachContour(p, [&](std::size_t begin, std::size_t end) {
            if (end < begin + 2)
                return;
            m_rasterizer.moveTo(local(p.points[begin]));
            for (std::size_t i = begin + 1; i < end; ++i)
                m_rasterizer.lineTo(local(p.points[i]));
            m_rasterizer.close();
        });
        AtlasBitmap bitmap;
        bitmap.width = w;
        bitmap.height = h;
        bitmap.bytesPerPixel = 1;
        bitmap.pixels.resize(std::size_t(w) * std::size_t(h));
        m_rasterizer.accumulate(bitmap.pixels.data(), w);
        return bitmap;
    }

    static bool finitePoints(const PathPrimitive &p)
    {
        return std::all_of(p.points.begin(), p.points.end(),
                           [](const Point &pt) { return std::isfinite(pt.x) && std::isfinite(pt.y); });
    }

    void draw(const PathPrimitive &p, const IRect &clip)
    {
        if (p.points.size() < 3)
            return;
        const Premul color = premul(p.color);
        if (!(color.a > 0))
            return;
        const IRect region = pixelsCovering(p.bounds, clip);
        if (region.isEmpty() || !finitePoints(p))
            return;
        // The coverage of the whole path within the target, whatever its mask: a tile shared by
        // every frame that draws the same path at the same subpixel offset.
        const IRect tileRegion = pixelsCovering(p.bounds, m_full);
        const int w = tileRegion.x1 - tileRegion.x0;
        const int h = tileRegion.y1 - tileRegion.y0;
        const PathFrame local{float(tileRegion.x0), float(tileRegion.y0)};
        const std::optional<AtlasTile> tile =
                m_paths.getOrInsert(pathKey(p, local, w, h), AtlasKind::Alpha,
                                    [&]() -> std::optional<AtlasBitmap> { return rasterizePath(p, local, w, h); });
        if (!tile || tile->isEmpty())
            return;
        sprite(GpuTexture{GpuTexture::Source::PathAtlas, tile->page, 0}, region, std::int64_t(tileRegion.x0) - tile->x,
               std::int64_t(tileRegion.y0) - tile->y, color);
    }

    void draw(const Underline &u, const IRect &clip)
    {
        if (u.bounds.isEmpty())
            return;
        const float height = u.bounds.height();
        const float thickness = u.thickness > 0 ? std::min(u.thickness, height) : 0.0f;
        if (!(thickness > 0))
            return;
        if (!u.wavy) {
            Quad line;
            line.bounds =
                    Rect::fromLTRB(u.bounds.left(), u.bounds.bottom() - thickness, u.bounds.right(), u.bounds.bottom());
            line.background = Background::solid(u.color);
            draw(line, clip);
            return;
        }
        const Premul color = premul(u.color);
        if (!(color.a > 0))
            return;
        const IRect region = pixelsCovering(u.bounds, clip);
        if (region.isEmpty())
            return;
        const float period = std::max(4 * thickness, 2.0f);
        GpuUnderlineInstance g{};
        setRect(g.rect, region);
        set4(g.wave, u.bounds.left(), u.bounds.right(), u.bounds.top() + height / 2, (height - thickness) / 2);
        set4(g.wave2, 2 * std::numbers::pi_v<float> / period, thickness / 2 + 0.5f, 0, 0);
        setColor(g.color, color);
        emit(GpuKind::Underline, {}, g);
    }

    GpuFrame &m_frame;
    std::vector<Pending> m_pending;
    const Atlas &m_atlas;
    Atlas &m_paths;
    CoverageRasterizer &m_rasterizer;
    std::vector<std::vector<std::byte>> &m_spare;
    IRect m_full;
};

} // namespace

GpuFrameBuilder::GpuFrameBuilder() : m_paths(1024) { }

const GpuKindLayout &gpuKindLayout(GpuKind kind)
{
    static const GpuKindLayout kinds[kGpuKinds] = {
            {"quad", sizeof(GpuQuadInstance), int(sizeof(GpuQuadInstance) / 16), false},
            {"shadow", sizeof(GpuShadowInstance), int(sizeof(GpuShadowInstance) / 16), false},
            {"sprite", sizeof(GpuSpriteInstance), int(sizeof(GpuSpriteInstance) / 16), true},
            {"image", sizeof(GpuImageInstance), int(sizeof(GpuImageInstance) / 16), true},
            {"underline", sizeof(GpuUnderlineInstance), int(sizeof(GpuUnderlineInstance) / 16), false},
    };
    return kinds[int(kind)];
}

GpuFrame GpuFrameBuilder::build(const Scene &scene, const Atlas &atlas, int width, int height)
{
    GpuFrame frame;
    frame.width = std::max(0, width);
    frame.height = std::max(0, height);
    if (frame.width == 0 || frame.height == 0)
        return frame;
    m_paths.beginFrame();
    Writer writer(frame, atlas, m_paths, m_rasterizer, m_spare);
    const IRect target{0, 0, frame.width, frame.height};
    for (const Primitive &p : scene.primitives()) {
        const ContentMask &mask = std::visit([](const auto &prim) -> const ContentMask & { return prim.mask; }, p);
        const IRect visible = pixelsCovering(mask.bounds, target);
        if (!visible.isEmpty())
            writer.add(p, visible);
    }
    writer.finish();
    // Paths not drawn for a while leave the path atlas (pages left empty are packed again).
    if (++m_frames % 64 == 0)
        m_paths.collectGarbage(128);
    return frame;
}

} // namespace brulion::atrament
