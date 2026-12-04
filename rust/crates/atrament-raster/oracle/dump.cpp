// The C++ oracle of atrament-rs's CPU renderer (rust/crates/atrament-raster/tests/goldens.rs):
// every scene the GPU renderers are checked with (tests/atrament/gpucases.h), each drawn whole and
// within a damage rectangle, and the synthetic UI frame of tst_atrament_raster's uiFrameTime —
// written as scenes (scenedump.h) with the C++ CPU renderer's pixels beside them, and the UI
// frame's time measured as the C++ test measures it. Built and run by oracle/run.sh; not part of
// the C++ build (docs/RUST.md Phase 8: the C++ framework is not changed).
#include "gpucases.h"
#include "scenedump.h"

#include "base/hash.h"

#include <QCoreApplication>
#include <QImage>

#include <chrono>
#include <cstdio>
#include <ctime>
#include <string>

using namespace brulion::atrament;

namespace {

std::string g_dir;
int g_written = 0;

void writePng(const std::string &path, const RasterTarget &t)
{
    // The premultiplied bytes as they are, in an RGBA PNG (no conversion: exact).
    QImage image(t.width, t.height, QImage::Format_RGBA8888);
    for (int y = 0; y < t.height; ++y)
        std::memcpy(image.scanLine(y), t.pixels.data() + std::size_t(y) * std::size_t(t.width), std::size_t(t.width) * 4);
    if (!image.save(QString::fromStdString(path)))
        std::fprintf(stderr, "cannot write %s\n", path.c_str());
}

void dump(const std::string &name, const Scene &scene, const Atlas &atlas, int w, int h, Color clear,
          std::optional<Rect> damage)
{
    RasterTarget target;
    target.resize(w, h);
    // A damaged frame draws over what was there: a pattern, so the clip shows.
    if (damage)
        for (std::size_t i = 0; i < target.pixels.size(); ++i)
            target.pixels[i] = {std::uint8_t(i * 7), std::uint8_t(i * 13), std::uint8_t(i * 29), 255};
    RasterRenderer().render(scene, atlas, target, clear, damage);
    scenedump::writeFile(g_dir + "/" + name + ".atsc", scenedump::serialize(scene, atlas, w, h, clear, damage));
    writePng(g_dir + "/" + name + ".png", target);
    ++g_written;
}

gpucases::Compare dumping(const std::string &name)
{
    auto counter = std::make_shared<int>(0);
    return [name, counter](const Scene &scene, Atlas &atlas, int w, int h, Color clear, gpucases::Tolerance t) {
        const std::string base = *counter == 0 ? name : name + "-" + std::to_string(*counter);
        ++*counter;
        // What a GPU renderer's pixels may differ by (gpucases.h's check): per channel, how many
        // pixels past it, and the most any may.
        std::FILE *tolerances = std::fopen((g_dir + "/tolerances.txt").c_str(), "a");
        if (tolerances) {
            std::fprintf(tolerances, "%s %d %zu %d\n", base.c_str(), t.tolerance, t.allowed, t.limit);
            std::fclose(tolerances);
        }
        dump(base, scene, atlas, w, h, clear, std::nullopt);
        dump(base + "-damage", scene, atlas, w, h, clear,
             Rect::fromXYWH(float(w) / 3 + 0.4f, float(h) / 4 + 0.6f, float(w) / 3, float(h) / 2));
    };
}

double cpuNow()
{
    timespec ts;
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &ts);
    return double(ts.tv_sec) * 1e3 + double(ts.tv_nsec) / 1e6;
}

// tst_atrament_raster's uiFrameTime, the scene built the same way.
void uiFrame()
{
    constexpr int kWidth = 1280;
    constexpr int kHeight = 800;
    std::uint32_t seed = 0x9e3779b9u;
    const auto next = [&seed](int n) {
        seed = seed * 1664525u + 1013904223u;
        return int((seed >> 8) % std::uint32_t(n));
    };
    Atlas atlas(1024);
    std::vector<AtlasTile> glyphs;
    for (int g = 0; g < 160; ++g) {
        const int w = 5 + next(5);
        const int h = 8 + next(6);
        const auto tile = atlas.getOrInsert(std::uint64_t(1000 + g), AtlasKind::Alpha, [&] {
            CoverageRasterizer r;
            r.reset(w, h);
            const float inset = 0.3f + float(next(10)) / 20;
            r.moveTo({inset, inset});
            r.lineTo({float(w) - inset, inset * 2});
            r.lineTo({float(w) - inset, float(h) - inset});
            r.lineTo({inset * 3, float(h) - inset});
            r.close();
            r.moveTo({float(w) / 2 - 1.2f, float(h) / 3});
            r.lineTo({float(w) / 2 - 1.2f, float(h) * 2 / 3});
            r.lineTo({float(w) / 2 + 1.2f, float(h) * 2 / 3});
            r.lineTo({float(w) / 2 + 1.2f, float(h) / 3});
            r.close();
            AtlasBitmap bitmap;
            bitmap.width = w;
            bitmap.height = h;
            bitmap.pixels.resize(std::size_t(w * h));
            r.accumulate(bitmap.pixels.data(), w);
            return std::optional(bitmap);
        });
        glyphs.push_back(*tile);
    }
    const ContentMask window{Rect::fromXYWH(0, 0, kWidth, kHeight)};
    const auto color = [&](float alpha) {
        return Color{float(next(256)) / 255, float(next(256)) / 255, float(next(256)) / 255, alpha};
    };
    Scene scene;
    const auto add = [&](Quad q) {
        q.mask = window;
        scene.insert(q);
    };
    add(gpucases::quad(Rect::fromXYWH(0, 0, kWidth, kHeight), rgb(0xf7f5f0)));
    add(gpucases::quad(Rect::fromXYWH(0, 0, 260, kHeight), rgb(0xebe7df), {}, Edges{0, 1, 0, 0}, rgb(0xd8d2c6)));
    add(gpucases::quad(Rect::fromXYWH(260, 0, kWidth - 260, 44), rgb(0xfbfaf7), {}, Edges{0, 0, 1, 0}, rgb(0xd8d2c6)));
    for (int i = 0; i < 4; ++i) {
        const Rect card = Rect::fromXYWH(290.0f + float(i) * 240, 70, 220, 140);
        Shadow s = gpucases::shadow(card.translated({0, 2}), Color{0, 0, 0, 0.12f}, 12, Corners::all(10));
        s.mask = window;
        scene.insert(s);
        add(gpucases::quad(card, white(), Corners::all(10), Edges::all(1), rgb(0xe2ddd3)));
    }
    std::size_t quads = 0;
    while (quads < 2000) {
        const float w = float(12 + next(70));
        const float h = float(12 + next(18));
        const float x = float(next(kWidth - int(w)));
        const float y = float(next(kHeight - int(h)));
        const bool translucent = next(10) < 3;
        Quad q = gpucases::quad(Rect::fromXYWH(x, y, w, h), color(translucent ? 0.25f : 1),
                                Corners::all(float(next(int(h / 2) + 1))), next(2) ? Edges::all(1) : Edges{}, color(1));
        if (next(20) == 0)
            q.background = Background::linear(float(next(360)), color(1), color(1));
        add(q);
        ++quads;
    }
    std::size_t sprites = 0;
    for (int line = 0; sprites < 5000; ++line) {
        const float y = float(56 + (line % 40) * 18);
        float x = 280.0f + float((line / 40) * 7);
        while (x < float(kWidth - 20) && sprites < 5000) {
            const AtlasTile &tile = glyphs[std::size_t(next(int(glyphs.size())))];
            MonochromeSprite s;
            s.bounds = Rect::fromXYWH(x, y + float(next(3)), float(tile.width), float(tile.height));
            s.mask = window;
            s.color = next(10) == 0 ? Color{0.2f, 0.3f, 0.8f, 0.8f} : rgb(0x2b2a28);
            s.tile = tile;
            scene.insert(s);
            ++sprites;
            x += float(tile.width + 1 + (next(7) == 0 ? 5 : 0));
        }
    }
    const Rect popup = Rect::fromXYWH(700, 300, 420, 280);
    Shadow ps = gpucases::shadow(popup.translated({0, 8}), Color{0, 0, 0, 0.25f}, 32, Corners::all(12));
    ps.mask = window;
    scene.insert(ps);
    add(gpucases::quad(popup, white(), Corners::all(12), Edges::all(1), rgb(0xd8d2c6)));

    // Its files are 1.4 MB: written on request only; the Rust test compares its pixels' hash.
    if (qEnvironmentVariable("ATRAMENT_ORACLE_UIFRAME") == QLatin1String("1"))
        dump("uiframe", scene, atlas, kWidth, kHeight, white(), std::nullopt);

    // The time, as uiFrameTime measures it: the fastest of 15 frames, the thread's CPU over 30.
    RasterTarget target;
    target.resize(kWidth, kHeight);
    RasterRenderer renderer;
    RasterStats stats = renderer.render(scene, atlas, target, white());
    // ATRAMENT_UIFRAME_FRAMES=n: n more frames and nothing else, for perf stat's counts.
    if (const int frames = qEnvironmentVariableIntValue("ATRAMENT_UIFRAME_FRAMES"); frames > 0) {
        for (int i = 0; i < frames; ++i)
            renderer.render(scene, atlas, target, white());
        return;
    }
    double fastest = 1e9;
    for (int i = 0; i < 15; ++i) {
        const auto t0 = std::chrono::steady_clock::now();
        renderer.render(scene, atlas, target, white());
        fastest = std::min(fastest, std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count());
    }
    const double c0 = cpuNow();
    for (int i = 0; i < 30; ++i)
        renderer.render(scene, atlas, target, white());
    const double cpu = (cpuNow() - c0) / 30;
    std::printf("C++ uiframe %dx%d: %zu primitives (%zu drawn), %zu pixels evaluated, pixels' FNV-1a %016llx: "
                "%.3f ms (fastest of 15), %.3f ms of CPU (mean of 30)\n",
                kWidth, kHeight, scene.size(), stats.primitives, stats.pixelsTouched,
                (unsigned long long)hashBytes(target.pixels.data(), target.pixels.size() * sizeof(Pixel)), fastest, cpu);
}

} // namespace

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    if (argc < 2) {
        std::fprintf(stderr, "usage: %s <output directory>\n", argv[0]);
        return 2;
    }
    g_dir = argv[1];
    if (qEnvironmentVariableIntValue("ATRAMENT_UIFRAME_FRAMES") > 0) {
        uiFrame();
        return 0;
    }
    std::remove((g_dir + "/tolerances.txt").c_str());
    gpucases::quads(dumping("quads"));
    gpucases::borders(dumping("borders"));
    gpucases::gradients(dumping("gradients"));
    gpucases::shadows(dumping("shadows"));
    gpucases::monochromeSprites(dumping("monochrome-sprites"));
    gpucases::colorSprites(dumping("color-sprites"));
    gpucases::pictures(dumping("pictures"));
    gpucases::paths(dumping("paths"));
    gpucases::underlines(dumping("underlines"));
    gpucases::masks(dumping("masks-fractional"), Rect::fromXYWH(20.4f, 15.6f, 101.3f, 50.2f));
    gpucases::masks(dumping("masks-whole-pixels"), Rect::fromXYWH(30, 10, 60, 40));
    gpucases::masks(dumping("masks-thin"), Rect::fromXYWH(0, 33.5f, 200, 0.5f));
    gpucases::masks(dumping("masks-outside"), Rect::fromXYWH(300, 300, 10, 10));
    gpucases::masks(dumping("masks-empty"), Rect::fromXYWH(50, 50, 0, 10));
    gpucases::opaqueBackgroundAndOrder(dumping("opaque-background-and-order"));
    uiFrame();
    std::printf("%d scenes written to %s\n", g_written, g_dir.c_str());
    return 0;
}
