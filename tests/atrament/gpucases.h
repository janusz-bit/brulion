#pragma once

// The scenes every GPU renderer of Atrament is checked with against the CPU renderer, its
// reference (docs/ATRAMENT.md "Testing"): each kind of primitive, its edge cases and malformed
// values, content masks, painter's order. Shared by the Qt host's QRhi renderer's test
// (tests/atrament/qt/tst_atrament_qt) and the standalone WebGPU renderer's
// (tests/atrament/gpu/tst_atrament_gpu): a case builds its scene and atlas and hands them to
// `compare`, which draws them with both renderers and checks every pixel.

#include "base/coverage.h"
#include "scene/atlas.h"
#include "scene/scene.h"

#include "raster/raster.h"

#include <QDir>
#include <QImage>
#include <QRegularExpression>
#include <QtTest>

#include <map>

#include <cmath>
#include <cstring>
#include <functional>
#include <limits>
#include <numbers>
#include <vector>

namespace gpucases {

using namespace brulion::atrament;

inline Pixel px(int r, int g, int b, int a)
{
    return {std::uint8_t(r), std::uint8_t(g), std::uint8_t(b), std::uint8_t(a)};
}

// A premultiplied test pattern: hues across, alpha falling down.
inline std::vector<Pixel> pattern(int w, int h)
{
    std::vector<Pixel> pixels;
    for (int y = 0; y < h; ++y) {
        for (int x = 0; x < w; ++x) {
            const int a = 255 - y * 160 / std::max(1, h - 1);
            const int r = (x * 255 / std::max(1, w - 1)) * a / 255;
            const int g = ((x + y) % 3 == 0 ? 255 : 40) * a / 255;
            const int b = (255 - x * 255 / std::max(1, w - 1)) * a / 255;
            pixels.push_back(px(r, g, b, a));
        }
    }
    return pixels;
}

// How close the GPU's pixels must be to the CPU's: every channel within `tolerance`, but for
// `allowed` pixels, which may be off by up to `limit`.
struct Tolerance {
    int tolerance = 2;
    std::size_t allowed = 0;
    int limit = 2;
};


// The pixels as a QImage (a failure's images).
inline QImage toImage(const std::vector<Pixel> &pixels, int w, int h)
{
    QImage image(w, h, QImage::Format_RGBA8888_Premultiplied);
    for (int y = 0; y < h; ++y)
        std::memcpy(image.scanLine(y), pixels.data() + std::size_t(y) * std::size_t(w), std::size_t(w) * 4);
    return image;
}

// Every pixel of `gpu` within `tolerance` of the CPU renderer's `cpu`; the largest difference
// goes into `maxDifference` (per test, data row and backend: the summary); a failure saves both
// images in the temporary folder, named after `prefix` and the test.
inline void check(const std::vector<Pixel> &gpu, const RasterTarget &cpu, const QString &backend, Tolerance tolerance,
                  std::map<QString, int> &maxDifference, const QString &prefix)
{
    QCOMPARE(gpu.size(), cpu.pixels.size());
    int largest = 0;
    std::size_t over = 0;
    int firstX = -1;
    int firstY = -1;
    for (std::size_t i = 0; i < gpu.size(); ++i) {
        const Pixel a = gpu[i];
        const Pixel b = cpu.pixels[i];
        const int d = std::max(std::max(std::abs(a.r - b.r), std::abs(a.g - b.g)),
                               std::max(std::abs(a.b - b.b), std::abs(a.a - b.a)));
        largest = std::max(largest, d);
        if (d > tolerance.tolerance && over++ == 0) {
            firstX = int(i % std::size_t(cpu.width));
            firstY = int(i / std::size_t(cpu.width));
        }
    }
    QString key = QString::fromLatin1(QTest::currentTestFunction());
    if (QTest::currentDataTag())
        key += QLatin1Char('/') + QString::fromLatin1(QTest::currentDataTag());
    key += QLatin1String(" on ") + backend;
    maxDifference[key] = std::max(maxDifference[key], largest);
    if (over > tolerance.allowed || largest > std::max(tolerance.tolerance, tolerance.limit)) {
        QString name = key;
        name.replace(QRegularExpression(QStringLiteral("[^A-Za-z0-9.-]+")), QStringLiteral("_"));
        const QString base = QDir::temp().filePath(QStringLiteral("%1-%2").arg(prefix, name));
        toImage(gpu, cpu.width, cpu.height).save(base + QStringLiteral("-gpu.png"));
        toImage(cpu.pixels, cpu.width, cpu.height).save(base + QStringLiteral("-cpu.png"));
        const std::size_t at = std::size_t(firstY) * std::size_t(cpu.width) + std::size_t(firstX);
        const Pixel g = gpu[at];
        const Pixel c = cpu.pixels[at];
        QFAIL(qPrintable(
                QStringLiteral("%1 pixels differ by more than %2 (largest %3), first at %4,%5: GPU %6,%7,%8,%9 "
                                        "CPU %10,%11,%12,%13; images: %14-{gpu,cpu}.png")
                                       .arg(over)
                                       .arg(tolerance.tolerance)
                                       .arg(largest)
                                       .arg(firstX)
                                       .arg(firstY)
                                       .arg(g.r)
                                       .arg(g.g)
                                       .arg(g.b)
                                       .arg(g.a)
                                       .arg(c.r)
                                       .arg(c.g)
                                       .arg(c.b)
                                       .arg(c.a)
                                       .arg(base)));
    }
}

// Draws `scene` with both renderers on a `w` × `h` target cleared to `clear`, compares.
using Compare = std::function<void(const Scene &scene, Atlas &atlas, int w, int h, Color clear, Tolerance tolerance)>;

inline const float kNaN = std::numeric_limits<float>::quiet_NaN();

inline ContentMask everywhere()
{
    return {Rect::fromXYWH(-1e6f, -1e6f, 2e6f, 2e6f)};
}

inline Quad quad(Rect bounds, Color fill, Corners radii = {}, Edges widths = {}, Color border = {})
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

inline Shadow shadow(Rect bounds, Color color, float blur, Corners radii = {})
{
    Shadow s;
    s.bounds = bounds;
    s.mask = everywhere();
    s.color = color;
    s.blurRadius = blur;
    s.cornerRadii = radii;
    return s;
}

// A glyph-like A8 bitmap: an anti-aliased quadrilateral with a bar cut out.
inline AtlasBitmap glyphBitmap(int w, int h, float inset)
{
    CoverageRasterizer r;
    r.reset(w, h);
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
    return bitmap;
}

inline AtlasBitmap colorBitmap(int w, int h, const std::vector<Pixel> &values)
{
    AtlasBitmap b;
    b.width = w;
    b.height = h;
    b.bytesPerPixel = 4;
    for (const Pixel &p : values) {
        b.pixels.push_back(p.r);
        b.pixels.push_back(p.g);
        b.pixels.push_back(p.b);
        b.pixels.push_back(p.a);
    }
    return b;
}

inline void quads(const Compare &compare)
{
    Atlas atlas;
    for (const Color clear : {transparent(), rgb(0x202124)}) {
        Scene scene;
        scene.insert(quad(Rect::fromXYWH(10.3f, 12.7f, 50.5f, 30.25f), rgb(0x3366cc)));
        scene.insert(quad(Rect::fromXYWH(30, 20, 60, 40), Color{1, 0.5f, 0, 0.4f}));
        scene.insert(quad(Rect::fromXYWH(100, 10, 60, 40), rgb(0x22aa55), Corners::all(8)));
        scene.insert(quad(Rect::fromXYWH(170.5f, 10.25f, 61, 41), rgb(0xaa2255), Corners{0, 4, 12, 20}));
        scene.insert(quad(Rect::fromXYWH(10, 70, 80, 24), rgb(0xeeeeee), Corners::all(1e6f))); // a pill
        scene.insert(quad(Rect::fromXYWH(100.4f, 70.6f, 0.6f, 0.6f), rgb(0xffffff)));
        scene.insert(quad(Rect::fromXYWH(110, 70, 30, 30), Color{0.2f, 0.9f, 0.8f, 0.7f}, Corners::all(15)));
        scene.insert(quad(Rect::fromXYWH(150.5f, 60.5f, 40, 40), Color{2, -1, 0.5f, 1.5f})); // components clamped
        // Huge, far beyond the target: its edges still exact where they cross it.
        scene.insert(
                quad(Rect::fromLTRB(-1e7f, 105.5f, 1e7f, 115.25f), Color{0.9f, 0.9f, 0.2f, 0.8f}, Corners::all(4)));
        // Malformed: nothing.
        scene.insert(quad(Rect::fromXYWH(kNaN, 10, 20, 20), rgb(0xff0000)));
        scene.insert(quad(Rect::fromXYWH(10, 10, -5, 20), rgb(0xff0000)));
        scene.insert(quad(Rect::fromXYWH(200, 70, 30, 30), rgb(0x8040ff), Corners{kNaN, -4, 8, 1e30f}));
        compare(scene, atlas, 240, 120, clear, {});
        if (QTest::currentTestFailed())
            return;
    }
}

inline void borders(const Compare &compare)
{
    Atlas atlas;
    Scene scene;
    scene.insert(
            quad(Rect::fromXYWH(10, 10, 60, 40), rgb(0xffffff), Corners::all(10), Edges{1, 2, 3, 4}, rgb(0x334455)));
    scene.insert(quad(Rect::fromXYWH(80.5f, 10.5f, 60, 40), rgb(0x99ccff), Corners{2, 14, 6, 0}, Edges::all(2.5f),
                      Color{0.8f, 0.1f, 0.1f, 0.5f})); // translucent over the fill
    scene.insert(
            quad(Rect::fromXYWH(150, 10, 60, 40), transparent(), Corners::all(12), Edges::all(1.5f), rgb(0x22aa55)));
    scene.insert(quad(Rect::fromXYWH(220, 10, 40, 40), Color{0, 0, 0, 0.3f}, Corners::all(20), Edges::all(3),
                      rgb(0xe0e0e0)));
    scene.insert(quad(Rect::fromXYWH(10, 60, 20, 16), rgb(0x404040), Corners::all(4), Edges::all(12),
                      rgb(0xffcc00))); // all border
    scene.insert(
            quad(Rect::fromXYWH(40.25f, 60.75f, 50, 30), rgb(0x5050a0), {}, Edges{0.5f, 0, 0.5f, 0}, rgb(0xffffff)));
    scene.insert(quad(Rect::fromXYWH(100, 60, 50, 30), rgb(0x5050a0), Corners::all(6), Edges::all(2),
                      transparent())); // none
    scene.insert(
            quad(Rect::fromXYWH(160, 60, 50, 30), rgb(0x5050a0), Corners::all(6), Edges{0, 0, 2, 0}, rgb(0xff8080)));
    scene.insert(
            quad(Rect::fromXYWH(220, 60, 40, 30), rgba(0xffffff40), Corners::all(30), Edges::all(1), rgba(0x00000080)));
    compare(scene, atlas, 270, 100, rgb(0x303030), {});
}

inline void gradients(const Compare &compare)
{
    Atlas atlas;
    Scene scene;
    const float angles[] = {0, 45, 90, 135, 180, 225, 270, 315, 33.3f, -90, 450, 1e-3f};
    for (int i = 0; i < int(std::size(angles)); ++i) {
        Quad q = quad(Rect::fromXYWH(8 + float(i % 6) * 44 + 0.3f, 8 + float(i / 6) * 50, 40, 44), {},
                      Corners::all(float(i % 4) * 5), i % 3 == 0 ? Edges::all(1.5f) : Edges{}, rgba(0x10101080));
        q.background = Background::linear(angles[i], rgba(0xff4060ff), i % 2 ? rgba(0x2040ff40) : rgb(0x40ff80));
        scene.insert(q);
    }
    Quad clear = quad(Rect::fromXYWH(8, 110, 120, 20), {});
    clear.background = Background::linear(90, transparent(), rgb(0x000000));
    scene.insert(clear);
    compare(scene, atlas, 280, 140, transparent(), {});
}

inline void shadows(const Compare &compare)
{
    Atlas atlas;
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 320, 160), rgb(0xf7f5f0)));
    scene.insert(shadow(Rect::fromXYWH(20, 20, 60, 40), Color{0, 0, 0, 0.3f}, 8, Corners::all(10)));
    scene.insert(shadow(Rect::fromXYWH(110.5f, 22.25f, 60, 40), Color{0.1f, 0, 0.4f, 0.5f}, 2));
    scene.insert(shadow(Rect::fromXYWH(200, 20, 80, 50), Color{0, 0, 0, 0.6f}, 24, Corners{0, 20, 6, 12}));
    scene.insert(shadow(Rect::fromXYWH(20, 100, 50, 30), Color{0, 0, 0, 0.5f}, 0, Corners::all(6))); // sharp
    scene.insert(shadow(Rect::fromXYWH(90, 100, 50, 30), Color{0, 0, 0, 0.5f}, 0.005f));             // sharp too
    scene.insert(shadow(Rect::fromXYWH(160, 110, 20, 6), Color{0.8f, 0.2f, 0.2f, 0.9f}, 5, Corners::all(3)));
    scene.insert(shadow(Rect::fromXYWH(220, 100, 60, 40), Color{0, 0, 0, 0.25f}, 1e-3f + 12, Corners::all(1e6f)));
    scene.insert(quad(Rect::fromXYWH(200, 20, 80, 50), white(), Corners{0, 20, 6, 12}));
    compare(scene, atlas, 320, 160, transparent(), {});
    if (QTest::currentTestFailed())
        return;
    // A blur that is not a number: sharp. (Not over an opaque quad: the CPU renderer's occlusion
    // skips such a shadow there, as its reach is not a number either.)
    Scene malformed;
    malformed.insert(shadow(Rect::fromXYWH(10, 10, 40, 20), Color{0, 0, 0, 0.5f}, kNaN, Corners::all(4)));
    malformed.insert(shadow(Rect::fromXYWH(60, 10, -40, 20), black(), 4));
    malformed.insert(shadow(Rect::fromXYWH(60, 10, 20, 20), transparent(), 4));
    compare(malformed, atlas, 100, 40, transparent(), {});
}

inline void monochromeSprites(const Compare &compare)
{
    Atlas atlas(128);
    std::vector<AtlasTile> tiles;
    for (int g = 0; g < 24; ++g) {
        const auto tile = atlas.getOrInsert(std::uint64_t(100 + g), AtlasKind::Alpha, [&] {
            return std::optional(glyphBitmap(5 + g % 7, 8 + g % 5, 0.3f + float(g % 5) / 10));
        });
        QVERIFY(tile);
        tiles.push_back(*tile);
    }
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 200, 60), rgb(0xfafafa)));
    for (int i = 0; i < 60; ++i) {
        MonochromeSprite s;
        s.tile = tiles[std::size_t(i) % tiles.size()];
        // Fractional origins round to whole pixels (half-way up).
        s.bounds = Rect::fromXYWH(4 + float(i % 20) * 9.5f + (i % 3 == 0 ? 0.5f : 0.25f), 4 + float(i / 20) * 18 - 0.5f,
                                  float(s.tile.width), float(s.tile.height));
        s.mask = everywhere();
        s.color = i % 4 == 0 ? Color{0.1f, 0.2f, 0.8f, 0.6f} : rgb(0x202020);
        scene.insert(s);
    }
    // A tile reaching past its page's edge, one before its start, one of no page, one on a colour
    // page: cut to what exists, or nothing.
    MonochromeSprite edge;
    edge.mask = everywhere();
    edge.color = black();
    edge.tile = tiles[0];
    edge.tile.x = atlas.pages()[edge.tile.page].width - 3;
    edge.tile.width = 8;
    edge.bounds = Rect::fromXYWH(150, 50, 8, float(edge.tile.height));
    scene.insert(edge);
    edge.tile.x = -2;
    edge.bounds = Rect::fromXYWH(170, 50, 8, float(edge.tile.height));
    scene.insert(edge);
    edge.tile.page = 99;
    scene.insert(edge);
    const auto colour =
            atlas.getOrInsert(7, AtlasKind::Color, [] { return std::optional(colorBitmap(1, 1, {px(1, 2, 3, 255)})); });
    QVERIFY(colour);
    edge.tile = *colour;
    scene.insert(edge);
    compare(scene, atlas, 200, 64, transparent(), {});
}

inline void colorSprites(const Compare &compare)
{
    Atlas atlas(64);
    const auto tile =
            atlas.getOrInsert(3, AtlasKind::Color, [] { return std::optional(colorBitmap(6, 5, pattern(6, 5))); });
    QVERIFY(tile);
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 160, 60), rgb(0x404850)));
    ColorSprite s;
    s.mask = everywhere();
    s.tile = *tile;
    s.bounds = Rect::fromXYWH(4.5f, 4.25f, 37, 23);
    scene.insert(s);
    s.bounds = Rect::fromXYWH(50, 4, 6, 5); // one to one
    scene.insert(s);
    s.bounds = Rect::fromXYWH(60.3f, 4.6f, 40, 30);
    s.opacity = 0.5f;
    scene.insert(s);
    s.bounds = Rect::fromXYWH(105, 4, 50, 50);
    s.opacity = 1;
    s.grayscale = true;
    scene.insert(s);
    s.bounds = Rect::fromXYWH(4, 34, 3, 2); // scaled down
    s.grayscale = false;
    scene.insert(s);
    s.opacity = kNaN; // malformed: nothing
    s.bounds = Rect::fromXYWH(20, 34, 20, 20);
    scene.insert(s);
    compare(scene, atlas, 160, 60, transparent(), {});
}

inline void pictures(const Compare &compare)
{
    Atlas atlas;
    const auto image = ImageData::make(16, 12, pattern(16, 12));
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 240, 100), rgb(0xe8e4dc)));
    Picture p;
    p.mask = everywhere();
    p.image = image;
    p.bounds = Rect::fromXYWH(4.5f, 4.5f, 53, 40);
    scene.insert(p);
    p.bounds = Rect::fromXYWH(62, 4, 60, 44);
    p.cornerRadii = Corners::all(10);
    scene.insert(p);
    p.bounds = Rect::fromXYWH(126.25f, 4.75f, 48, 36);
    p.cornerRadii = Corners{0, 18, 4, 9};
    p.source = Rect::fromXYWH(3.5f, 2, 8, 6);
    p.opacity = 0.7f;
    scene.insert(p);
    p.bounds = Rect::fromXYWH(180, 4, 50, 40);
    p.source = {};
    p.cornerRadii = {};
    p.opacity = 1;
    p.grayscale = true;
    scene.insert(p);
    p.bounds = Rect::fromXYWH(4, 60, 8, 6); // scaled down
    p.grayscale = false;
    scene.insert(p);
    // A second picture, and the first again: three batches, two textures.
    Picture q = p;
    q.image = ImageData::make(3, 3, pattern(3, 3));
    q.bounds = Rect::fromXYWH(20, 56, 30, 30);
    scene.insert(q);
    p.bounds = Rect::fromXYWH(60, 56, 30, 30);
    scene.insert(p);
    Picture broken = p;
    broken.image = nullptr;
    scene.insert(broken);
    auto wrong = std::make_shared<ImageData>();
    wrong->width = 4;
    wrong->height = 4; // no pixels
    broken.image = wrong;
    scene.insert(broken);
    compare(scene, atlas, 240, 100, transparent(), {});
}

inline void paths(const Compare &compare)
{
    Atlas atlas;
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 260, 120), rgb(0xffffff)));
    const auto star = [](Point c, float r) {
        PathBuilder b;
        for (int i = 0; i < 10; ++i) {
            const float a = float(i) * std::numbers::pi_v<float> / 5 - std::numbers::pi_v<float> / 2;
            const float rr = i % 2 ? r * 0.45f : r;
            const Point p{c.x + rr * std::cos(a), c.y + rr * std::sin(a)};
            if (i == 0)
                b.moveTo(p);
            else
                b.lineTo(p);
        }
        b.close();
        return b;
    };
    scene.insert(star({40.3f, 40.6f}, 32).build(rgb(0xd04020), everywhere()));
    PathBuilder ring;
    ring.arcTo({120, 40}, 30, 0, 2 * std::numbers::pi_v<float>);
    ring.close();
    ring.arcTo({120, 40}, 18, 2 * std::numbers::pi_v<float>, 0); // a hole, the other way round
    ring.close();
    scene.insert(std::move(ring).build(Color{0.1f, 0.3f, 0.9f, 0.7f}, everywhere()));
    // A five-pointed star as one contour crossing itself, even-odd: its middle a hole.
    PathBuilder pentagram;
    for (int i = 0; i < 5; ++i) {
        const float a = float(i) * 4 * std::numbers::pi_v<float> / 5 - std::numbers::pi_v<float> / 2;
        const Point p{60.2f + 26 * std::cos(a), 92.4f + 26 * std::sin(a)};
        if (i == 0)
            pentagram.moveTo(p);
        else
            pentagram.lineTo(p);
    }
    pentagram.close();
    PathPrimitive holed = std::move(pentagram).build(rgb(0x206040), everywhere());
    holed.fillRule = FillRule::EvenOdd;
    scene.insert(holed);
    PathBuilder curve;
    curve.moveTo({170, 10});
    curve.cubicTo({260, 0}, {250, 90}, {180, 70});
    curve.quadTo({150, 40}, {170, 10});
    curve.close();
    scene.insert(std::move(curve).build(rgba(0x30a05090), everywhere()));
    // Beyond the target's edges.
    scene.insert(star({250, 110}, 40).build(rgba(0x80008080), everywhere()));
    // Malformed: too few points, a NaN, nothing at all.
    PathBuilder two;
    two.moveTo({10, 90});
    two.lineTo({50, 110});
    scene.insert(std::move(two).build(black(), everywhere()));
    PathBuilder nan;
    nan.moveTo({10, 90});
    nan.lineTo({kNaN, 110});
    nan.lineTo({30, 100});
    scene.insert(std::move(nan).build(black(), everywhere()));
    compare(scene, atlas, 260, 120, transparent(), {});
}

inline void underlines(const Compare &compare)
{
    Atlas atlas;
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 220, 80), rgb(0xffffff)));
    const float thickness[] = {1, 1.5f, 2, 3};
    for (int i = 0; i < 4; ++i) {
        for (const bool wavy : {false, true}) {
            Underline u;
            u.mask = everywhere();
            u.color = wavy ? Color{0.85f, 0.2f, 0.2f, 0.9f} : rgb(0x203060);
            u.thickness = thickness[i];
            u.wavy = wavy;
            u.bounds = Rect::fromXYWH(6.3f + float(i) * 52, (wavy ? 40 : 10) + 0.5f * float(i), 47.4f,
                                      wavy ? 2 + thickness[i] * 2 : 4);
            scene.insert(u);
        }
    }
    Underline flat;
    flat.mask = everywhere();
    flat.color = black();
    flat.thickness = 0;
    flat.bounds = Rect::fromXYWH(10, 70, 40, 3); // no thickness: nothing
    scene.insert(flat);
    compare(scene, atlas, 220, 80, transparent(), {});
}

inline void masks(const Compare &compare, Rect mask)
{
    Atlas atlas(64);
    const auto glyph = atlas.getOrInsert(1, AtlasKind::Alpha, [] { return std::optional(glyphBitmap(9, 12, 0.4f)); });
    const auto colour =
            atlas.getOrInsert(2, AtlasKind::Color, [] { return std::optional(colorBitmap(4, 4, pattern(4, 4))); });
    QVERIFY(glyph && colour);
    const ContentMask m{mask};
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 200, 90), rgb(0x303030)));
    Quad q = quad(Rect::fromXYWH(10, 10, 80, 60), rgb(0x60a0ff), Corners::all(12), Edges::all(2), rgb(0xffffff));
    q.mask = m;
    scene.insert(q);
    Shadow s = shadow(Rect::fromXYWH(100, 20, 40, 30), Color{1, 1, 1, 0.5f}, 10, Corners::all(5));
    s.mask = m;
    scene.insert(s);
    for (int i = 0; i < 12; ++i) {
        MonochromeSprite g;
        g.tile = *glyph;
        g.bounds = Rect::fromXYWH(15 + float(i) * 10, 30, 9, 12);
        g.mask = m;
        g.color = rgb(0xffe080);
        scene.insert(g);
    }
    ColorSprite c;
    c.tile = *colour;
    c.bounds = Rect::fromXYWH(100, 50, 30, 30);
    c.mask = m;
    scene.insert(c);
    Picture p;
    p.image = ImageData::make(5, 5, pattern(5, 5));
    p.bounds = Rect::fromXYWH(25, 45, 40, 40);
    p.cornerRadii = Corners::all(8);
    p.mask = m;
    scene.insert(p);
    PathBuilder b;
    b.arcTo({160, 45}, 25, 0, 2 * std::numbers::pi_v<float>);
    b.close();
    scene.insert(std::move(b).build(rgba(0x40ff4080), m));
    Underline u;
    u.bounds = Rect::fromXYWH(15, 70, 150, 5);
    u.thickness = 1.5f;
    u.wavy = true;
    u.color = rgb(0xff6060);
    u.mask = m;
    scene.insert(u);
    compare(scene, atlas, 200, 90, transparent(), {});
}

inline void opaqueBackgroundAndOrder(const Compare &compare)
{
    // Painter's order across kinds and batches: a quad over glyphs over a quad, a shadow over a
    // picture; whatever the CPU renderer skips under opaque quads (its occlusion) must not show.
    Atlas atlas(64);
    const auto glyph = atlas.getOrInsert(1, AtlasKind::Alpha, [] { return std::optional(glyphBitmap(8, 10, 0.5f)); });
    QVERIFY(glyph);
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 120, 80), rgb(0xff0000)));
    for (int i = 0; i < 10; ++i) {
        MonochromeSprite g;
        g.tile = *glyph;
        g.bounds = Rect::fromXYWH(4 + float(i) * 11, 8, 8, 10);
        g.mask = everywhere();
        g.color = rgb(0x00ff00);
        scene.insert(g);
    }
    scene.insert(quad(Rect::fromXYWH(30, 0, 40, 80), rgb(0x0000ff)));
    Picture p;
    p.image = ImageData::make(4, 4, pattern(4, 4));
    p.bounds = Rect::fromXYWH(10, 30, 40, 40);
    p.mask = everywhere();
    scene.insert(p);
    scene.insert(shadow(Rect::fromXYWH(20, 40, 30, 20), Color{0, 0, 0, 0.7f}, 6));
    scene.insert(quad(Rect::fromXYWH(60, 40, 50, 30), rgba(0xffffffc0), Corners::all(8)));
    compare(scene, atlas, 120, 80, transparent(), {});
}

} // namespace gpucases
