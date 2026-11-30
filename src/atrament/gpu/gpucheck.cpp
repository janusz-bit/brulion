// atrament-gpu-check — the standalone GPU renderer against the CPU renderer on whatever adapter
// this machine has, without Qt (docs/ATRAMENT.md "The standalone GPU renderer"): a scene of every
// primitive kind — quads with borders and a gradient, shadows, glyphs, a colour sprite, a picture,
// a path, wavy underlines, a content mask — drawn by both and compared pixel by pixel. For the
// platforms' own builds (Win32 on CI's runners, which have only WARP; Android; the Nix sandbox),
// where tst_atrament_gpu (QtTest) is not built.
//
//   atrament-gpu-check [--tolerance N]       exit 0: every pixel within N (default 2) per channel;
//                                            1: a difference; 2: no adapter (nothing compared)

#include "base/coverage.h"
#include "gpu/gpuframe.h"
#include "gpu/webgpurenderer.h"
#include "raster/raster.h"
#include "scene/atlas.h"
#include "scene/scene.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <numbers>
#include <string>
#include <vector>

using namespace brulion::atrament;

namespace {

ContentMask everywhere()
{
    return {Rect::fromXYWH(-1e6f, -1e6f, 2e6f, 2e6f)};
}

Quad quad(Rect bounds, Color fill, Corners radii = {}, Edges widths = {}, Color border = {})
{
    Quad q;
    q.bounds = bounds;
    q.mask = everywhere();
    q.background = Background::solid(fill);
    q.cornerRadii = radii;
    q.borderWidths = widths;
    q.borderColor = border;
    return q;
}

AtlasBitmap glyphBitmap(int w, int h)
{
    CoverageRasterizer r;
    r.reset(w, h);
    r.moveTo({0.5f, 0.5f});
    r.lineTo({float(w) - 0.5f, 1.2f});
    r.lineTo({float(w) - 0.7f, float(h) - 0.5f});
    r.lineTo({1.4f, float(h) - 0.6f});
    r.close();
    AtlasBitmap b;
    b.width = w;
    b.height = h;
    b.pixels.resize(std::size_t(w * h));
    r.accumulate(b.pixels.data(), w);
    return b;
}

std::vector<Pixel> pattern(int w, int h)
{
    std::vector<Pixel> p;
    for (int y = 0; y < h; ++y)
        for (int x = 0; x < w; ++x) {
            const int a = 255 - y * 120 / std::max(1, h - 1);
            p.push_back({std::uint8_t(x * 255 / std::max(1, w - 1) * a / 255),
                         std::uint8_t(((x + y) % 3 ? 40 : 255) * a / 255),
                         std::uint8_t((255 - x * 255 / std::max(1, w - 1)) * a / 255), std::uint8_t(a)});
        }
    return p;
}

Scene everyKind(Atlas &atlas)
{
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 320, 200), rgb(0xf7f5f0)));
    scene.insert(
            quad(Rect::fromXYWH(10.5f, 10.25f, 80, 40), rgb(0x3366cc), Corners::all(8), Edges::all(2), rgb(0x203060)));
    Quad g = quad(Rect::fromXYWH(100, 10, 80, 40), {}, Corners{0, 12, 4, 20});
    g.background = Background::linear(45, rgba(0xff4060ff), rgba(0x2040ff40));
    scene.insert(g);
    Shadow s;
    s.bounds = Rect::fromXYWH(200, 14, 60, 32);
    s.mask = everywhere();
    s.color = Color{0, 0, 0, 0.4f};
    s.blurRadius = 8;
    s.cornerRadii = Corners::all(6);
    scene.insert(s);
    scene.insert(quad(Rect::fromXYWH(200, 14, 60, 32), white(), Corners::all(6)));
    if (const auto glyph = atlas.getOrInsert(1, AtlasKind::Alpha, [] { return std::optional(glyphBitmap(7, 10)); })) {
        for (int i = 0; i < 24; ++i) {
            MonochromeSprite m;
            m.tile = *glyph;
            m.bounds = Rect::fromXYWH(12 + float(i) * 9.5f, 62.25f, 7, 10);
            m.mask = everywhere();
            m.color = i % 3 ? rgb(0x202020) : Color{0.8f, 0.1f, 0.2f, 0.7f};
            scene.insert(m);
        }
    }
    AtlasBitmap colour;
    colour.width = 6;
    colour.height = 5;
    colour.bytesPerPixel = 4;
    for (const Pixel &p : pattern(6, 5))
        colour.pixels.insert(colour.pixels.end(), {p.r, p.g, p.b, p.a});
    if (const auto tile = atlas.getOrInsert(2, AtlasKind::Color, [&] { return std::optional(colour); })) {
        ColorSprite c;
        c.tile = *tile;
        c.bounds = Rect::fromXYWH(12.5f, 84.5f, 30, 25);
        c.mask = everywhere();
        scene.insert(c);
    }
    Picture p;
    p.image = ImageData::make(16, 12, pattern(16, 12));
    p.bounds = Rect::fromXYWH(60.25f, 84.75f, 64, 48);
    p.cornerRadii = Corners::all(10);
    p.mask = everywhere();
    scene.insert(p);
    PathBuilder star;
    for (int i = 0; i < 10; ++i) {
        const float a = float(i) * std::numbers::pi_v<float> / 5 - std::numbers::pi_v<float> / 2;
        const float r = i % 2 ? 14 : 30;
        const Point q{180 + r * std::cos(a), 110 + r * std::sin(a)};
        if (i == 0)
            star.moveTo(q);
        else
            star.lineTo(q);
    }
    star.close();
    scene.insert(std::move(star).build(Color{0.1f, 0.5f, 0.2f, 0.8f}, everywhere()));
    Underline u;
    u.bounds = Rect::fromXYWH(220.3f, 100, 80, 5);
    u.thickness = 1.5f;
    u.wavy = true;
    u.color = Color{0.85f, 0.2f, 0.2f, 0.9f};
    u.mask = everywhere();
    scene.insert(u);
    Quad masked = quad(Rect::fromXYWH(10, 150, 300, 40), rgb(0x8040ff), Corners::all(12));
    masked.mask = {Rect::fromXYWH(20.4f, 155.6f, 120.3f, 30.2f)};
    scene.insert(masked);
    return scene;
}

} // namespace

int main(int argc, char **argv)
{
    int tolerance = 2;
    for (int i = 1; i + 1 < argc; ++i)
        if (std::strcmp(argv[i], "--tolerance") == 0)
            tolerance = std::atoi(argv[i + 1]);
    std::string error;
    const std::unique_ptr<WebGpuDevice> device = WebGpuDevice::create(&error);
    if (!device) {
        std::printf("atrament-gpu-check: no adapter (%s)\n", error.c_str());
        return 2;
    }
    std::printf("atrament-gpu-check: %s (%s)\n", device->adapterName().c_str(), device->backendName().c_str());
    constexpr int W = 320;
    constexpr int H = 200;
    Atlas atlas(64);
    const Scene scene = everyKind(atlas);
    RasterTarget cpu;
    cpu.resize(W, H);
    RasterRenderer().render(scene, atlas, cpu, white());
    GpuFrameBuilder builder;
    WebGpuRenderer renderer(*device);
    const GpuFrame frame = builder.build(scene, atlas, W, H);
    const auto gpu = renderToPixels(*device, renderer, frame, atlas, builder.pathAtlas(), white());
    if (!gpu) {
        std::printf("atrament-gpu-check: the GPU renderer did not draw\n");
        return 1;
    }
    int largest = 0;
    std::size_t over = 0;
    for (std::size_t i = 0; i < gpu->size(); ++i) {
        const Pixel a = (*gpu)[i];
        const Pixel b = cpu.pixels[i];
        const int d = std::max({std::abs(a.r - b.r), std::abs(a.g - b.g), std::abs(a.b - b.b), std::abs(a.a - b.a)});
        largest = std::max(largest, d);
        over += d > tolerance ? 1 : 0;
    }
    std::printf("atrament-gpu-check: %zu primitives in %zu batches; largest difference %d, %zu pixels over %d\n",
                frame.primitives, frame.batches.size(), largest, over, tolerance);
    return over == 0 ? 0 : 1;
}
