#pragma once

// The cases a standalone GPU renderer (WebGPU, WebGL2) is checked with over several frames, beside
// gpucases.h's single scenes: one renderer and builder kept between frames (atlas pages changed
// between them reach the GPU), and the frame's opacity. `draw` draws a scene with the renderer
// under test (the same one each call), checks it against `cpu` and says what the frame did.

#include "gpucases.h"

#include <cstddef>
#include <functional>

namespace framecases {

using namespace brulion::atrament;
using namespace gpucases;

struct FrameStats {
    std::size_t batches = 0;
    std::size_t uploadedBytes = 0;
    std::size_t textures = 0;
};
using DrawFrame = std::function<FrameStats(const Scene &scene, Atlas &atlas, const RasterTarget &cpu, Color clear,
                                           Tolerance tolerance, float opacity)>;

// One renderer over three frames of one atlas: glyphs added to a page already on the GPU (its
// dirty rectangle), a new page, a page whose tiles were dropped and filled with others — each
// frame as the CPU draws it.
inline void atlasChangesReachTheGpu(const DrawFrame &draw)
{
    Atlas atlas(64); // small pages: new ones come quickly
    std::uint64_t next = 1;
    std::vector<AtlasTile> tiles;
    for (int frame = 0; frame < 3; ++frame) {
        atlas.beginFrame();
        for (int g = 0; g < 12 + frame * 20; ++g) {
            const std::uint64_t key = next++;
            const auto tile = atlas.getOrInsert(key, AtlasKind::Alpha, [&] {
                return std::optional(glyphBitmap(6 + int(key % 5), 9 + int(key % 3), 0.3f + float(key % 4) / 8));
            });
            QVERIFY(tile);
            tiles.push_back(*tile);
        }
        if (frame == 2) {
            atlas.collectGarbage(0); // the first frames' tiles go; their space is used again
            tiles.erase(tiles.begin(), tiles.begin() + 12);
        }
        Scene scene;
        scene.insert(quad(Rect::fromXYWH(0, 0, 200, 100), rgb(0xffffff)));
        for (std::size_t i = 0; i < tiles.size() && i < 200; ++i) {
            MonochromeSprite s;
            s.tile = tiles[i];
            s.bounds = Rect::fromXYWH(2 + float(i % 20) * 9.75f, 2 + float(i / 20) * 12, float(s.tile.width),
                                      float(s.tile.height));
            s.mask = everywhere();
            s.color = rgb(0x202020);
            scene.insert(s);
        }
        RasterTarget cpu;
        cpu.resize(200, 100);
        RasterRenderer().render(scene, atlas, cpu, white());
        const FrameStats stats = draw(scene, atlas, cpu, white(), {}, 1);
        if (QTest::currentTestFailed())
            return;
        QVERIFY(stats.batches > 0);
        if (frame > 0)
            QVERIFY2(stats.uploadedBytes > 0, "the new glyphs were not uploaded");
    }
}

// A glyph one texel wide added to a page already on the GPU: its dirty rectangle, one column.
inline void oneTexelWideChange(const DrawFrame &draw)
{
    Atlas atlas(64);
    const auto first = atlas.getOrInsert(1, AtlasKind::Alpha, [] { return std::optional(glyphBitmap(8, 10, 0.5f)); });
    QVERIFY(first);
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 40, 20), white()));
    MonochromeSprite s;
    s.mask = everywhere();
    s.color = black();
    s.tile = *first;
    s.bounds = Rect::fromXYWH(2, 2, 8, 10);
    scene.insert(s);
    RasterTarget cpu;
    cpu.resize(40, 20);
    RasterRenderer().render(scene, atlas, cpu, white());
    FrameStats stats = draw(scene, atlas, cpu, white(), {}, 1);
    AtlasBitmap bar;
    bar.width = 1;
    bar.height = 9;
    bar.pixels.assign(9, 255);
    const auto thin = atlas.getOrInsert(2, AtlasKind::Alpha, [&] { return std::optional(bar); });
    QVERIFY(thin);
    s.tile = *thin;
    s.bounds = Rect::fromXYWH(20, 2, 1, 9);
    scene.insert(s);
    RasterRenderer().render(scene, atlas, cpu, white());
    const Rect dirty = atlas.pages()[thin->page].dirty; // (the tile with the atlas's margin)
    QVERIFY(dirty.size.width <= 3);
    stats = draw(scene, atlas, cpu, white(), {}, 1);
    // The dirty rectangle went up, not the page.
    QCOMPARE(stats.uploadedBytes, std::size_t(dirty.size.width * dirty.size.height));
}

// A picture goes up once: its bytes the first frame, none while it stays.
inline void picturesUploadedOnce(const DrawFrame &draw)
{
    Atlas atlas;
    Scene scene;
    Picture p;
    p.mask = everywhere();
    p.image = ImageData::make(7, 5, pattern(7, 5));
    p.bounds = Rect::fromXYWH(4, 4, 28, 20);
    scene.insert(p);
    RasterTarget cpu;
    cpu.resize(40, 30);
    RasterRenderer().render(scene, atlas, cpu, transparent());
    FrameStats stats = draw(scene, atlas, cpu, transparent(), {}, 1);
    QCOMPARE(stats.uploadedBytes, std::size_t(7 * 5 * 4));
    QCOMPARE(stats.textures, std::size_t(1));
    stats = draw(scene, atlas, cpu, transparent(), {}, 1);
    QCOMPARE(stats.uploadedBytes, std::size_t(0));
}

// Every colour × the frame's opacity (a fading window).
inline void opacity(const DrawFrame &draw)
{
    Atlas atlas;
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(10, 10, 80, 40), rgb(0x3366cc), Corners::all(6), Edges::all(2), rgb(0xffffff)));
    scene.insert(shadow(Rect::fromXYWH(100, 10, 50, 40), Color{0, 0, 0, 0.6f}, 6));
    RasterTarget cpu;
    cpu.resize(160, 60);
    RasterRenderer().render(scene, atlas, cpu, transparent());
    // The CPU's frame faded by half: what the GPU's opacity must give, within a level more.
    for (Pixel &p : cpu.pixels)
        p = {std::uint8_t((p.r + 1) / 2), std::uint8_t((p.g + 1) / 2), std::uint8_t((p.b + 1) / 2),
             std::uint8_t((p.a + 1) / 2)};
    draw(scene, atlas, cpu, transparent(), Tolerance{3, 0, 3}, 0.5f);
}

// Two windows' renderers on one atlas: each marks the pages it copied clean; the other then takes
// the whole page instead of a dirty rectangle that misses what was cleaned (gpu/pagesync.h).
inline void atlasSharedByTwoRenderers(const DrawFrame &a, const DrawFrame &b)
{
    Atlas atlas(64);
    std::vector<AtlasTile> tiles;
    std::uint64_t key = 1;
    const auto add = [&](int n) {
        for (int i = 0; i < n; ++i) {
            const auto tile = atlas.getOrInsert(key, AtlasKind::Alpha, [&] {
                return std::optional(glyphBitmap(6 + int(key % 4), 9, 0.25f + float(key % 3) / 4));
            });
            ++key;
            QVERIFY(tile);
            tiles.push_back(*tile);
        }
    };
    const auto draw = [&](const DrawFrame &renderer) {
        Scene scene;
        for (std::size_t i = 0; i < tiles.size(); ++i) {
            MonochromeSprite s;
            s.tile = tiles[i];
            s.bounds = Rect::fromXYWH(2 + float(i % 12) * 10, 2 + float(i / 12) * 12, float(s.tile.width),
                                      float(s.tile.height));
            s.mask = everywhere();
            s.color = black();
            scene.insert(s);
        }
        RasterTarget cpu;
        cpu.resize(124, 40);
        RasterRenderer().render(scene, atlas, cpu, white());
        return renderer(scene, atlas, cpu, white(), {}, 1);
    };
    add(6);
    draw(a);
    add(4);
    draw(a); // a cleans the page
    QVERIFY(!QTest::currentTestFailed());
    draw(b); // b's first copy: whole
    add(3);
    draw(b); // b cleans: only b's copy is up to date from the dirty rectangle
    QVERIFY(!QTest::currentTestFailed());
    const FrameStats stats = draw(a); // a must take the whole page
    QVERIFY(!QTest::currentTestFailed());
    QCOMPARE(stats.uploadedBytes, std::size_t(64 * 64));
}

// A path drawn again at the same place within its pixel keeps its tile in the builder's path
// atlas: the second frame uploads nothing.
inline void pathTilesCached(const DrawFrame &draw)
{
    Atlas atlas;
    const auto blob = [](float x, float y) {
        PathBuilder b;
        b.moveTo({x, y});
        b.cubicTo({x + 30, y - 10}, {x + 40, y + 30}, {x + 10, y + 25});
        b.close();
        return std::move(b).build(rgba(0x3050c0c0), everywhere());
    };
    Scene scene;
    for (const Point p : {Point{5.25f, 15}, Point{55.25f, 15}, Point{105.5f, 15}})
        scene.insert(blob(p.x, p.y));
    RasterTarget cpu;
    cpu.resize(160, 60);
    RasterRenderer().render(scene, atlas, cpu, white());
    FrameStats stats = draw(scene, atlas, cpu, white(), {}, 1);
    if (QTest::currentTestFailed())
        return;
    QVERIFY(stats.uploadedBytes > 0);
    stats = draw(scene, atlas, cpu, white(), {}, 1);
    QCOMPARE(stats.uploadedBytes, std::size_t(0));
}

} // namespace framecases
