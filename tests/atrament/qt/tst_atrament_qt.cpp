// The GPU renderer (src/atrament/qt/qrhirenderer.h) against the CPU renderer, its reference: the
// same scenes (tests/atrament/gpucases.h, shared with the WebGPU renderer's test) drawn by both,
// every pixel within 2 per channel (docs/ATRAMENT.md "Testing"). Each
// QRhi backend that can be created headless here runs every test (Vulkan from the loader, under
// any platform plugin; OpenGL where the platform plugin has it); none: the tests skip.
//
// Also: atlas pages updated across frames (dirty rectangles, new pages, pages emptied and filled
// again, two renderers on one atlas), the path tile cache, batching, a window's scene at several
// scale factors, a busy synthetic frame with its timings, and the Qt host's CPU fallback.

#include "base/coverage.h"
#include "gpu/gpuframe.h"
#include "gpucases.h"
#include "offscreenrhi.h"
#include "qrhirenderer.h"
#include "qtfixtures.h"
#include "qthost.h"
#include "raster/raster.h"
#include "text/fonts.h"
#include "ui/atrament.h"
#include "ui/testplatform.h"

#include <QDir>
#include <QImage>
#include <QQuickWindow>
#include <QRegularExpression>
#include <QSGRendererInterface>
#include <QtTest>
#include <rhi/qrhi.h>

#include <chrono>
#include <cmath>
#include <limits>
#include <map>
#include <numbers>

using namespace brulion::atrament;
using namespace qtfixtures;
using namespace gpucases;

Q_DECLARE_METATYPE(brulion::atrament::Rect)

namespace {


} // namespace

class TestAtramentQt : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void initTestCase();
    void cleanupTestCase();
    void init();

    void quads();
    void borders();
    void gradients();
    void shadows();
    void monochromeSprites();
    void colorSprites();
    void pictures();
    void paths();
    void underlines();
    void masks_data();
    void masks();
    void opaqueBackgroundAndOrder();
    void scaleFactors_data();
    void scaleFactors();
    void atlasUpdatesAcrossFrames();
    void atlasSharedByTwoRenderers();
    void pathTilesCached();
    void batching();
    void opacity();
    void busyFrame();
    void cpuFallback();

private:
    // Both renderers draw `scene`, compared.
    void compare(const Scene &scene, Atlas &atlas, int w, int h, Color clear, Tolerance tolerance = {});
    // One GPU frame on `backend`, compared with the CPU's; `renderer` and `builder` persist.
    void compareFrame(OffscreenRhi &backend, QRhiRenderer &renderer, GpuFrameBuilder &builder, const Scene &scene,
                      Atlas &atlas, const RasterTarget &cpu, Color clear, Tolerance tolerance = {});
    void check(const std::vector<Pixel> &gpu, const RasterTarget &cpu, const QString &backend, Tolerance tolerance);

    std::vector<std::unique_ptr<OffscreenRhi>> m_backends;
    std::map<QString, int> m_maxDifference; // per test and backend, for the summary
    const Compare m_compare = [this](const Scene &scene, Atlas &atlas, int w, int h, Color clear,
                                     Tolerance tolerance) { compare(scene, atlas, w, h, clear, tolerance); };
};

void TestAtramentQt::initTestCase()
{
    if (!atramentGpuShadersBuilt()) {
        qInfo("built without Qt Shader Tools: no GPU renderer to compare");
        return;
    }
    QString why;
    for (const auto backend : {OffscreenRhi::Backend::Vulkan, OffscreenRhi::Backend::OpenGL}) {
        if (auto rhi = OffscreenRhi::create(backend, &why)) {
            // A context the renderer cannot draw on (an OpenGL compatibility context of the
            // offscreen platform on a desktop, say) is the CPU fallback's case, tested below.
            if (!QRhiRenderer::supports(rhi->rhi())) {
                qInfo("QRhi backend without what the renderer needs: %s", qPrintable(rhi->description()));
                continue;
            }
            qInfo("QRhi backend: %s", qPrintable(rhi->description()));
            m_backends.push_back(std::move(rhi));
        } else {
            qInfo("no %s here: %s", backend == OffscreenRhi::Backend::Vulkan ? "Vulkan" : "OpenGL", qPrintable(why));
        }
    }
}

void TestAtramentQt::cleanupTestCase()
{
    for (const auto &[name, difference] : m_maxDifference)
        qInfo("largest difference from the CPU renderer: %s %d", qPrintable(name), difference);
    m_backends.clear();
}

void TestAtramentQt::init()
{
    const QByteArray name = QTest::currentTestFunction();
    if (m_backends.empty() && name != "cpuFallback")
        QSKIP("no QRhi backend can be created here");
}

void TestAtramentQt::check(const std::vector<Pixel> &gpu, const RasterTarget &cpu, const QString &backend,
                           Tolerance tolerance)
{
    gpucases::check(gpu, cpu, backend, tolerance, m_maxDifference, QStringLiteral("atrament-qt"));
}

void TestAtramentQt::compareFrame(OffscreenRhi &backend, QRhiRenderer &renderer, GpuFrameBuilder &builder,
                                  const Scene &scene, Atlas &atlas, const RasterTarget &cpu, Color clear,
                                  Tolerance tolerance)
{
    renderer.setFrame(std::make_shared<const GpuFrame>(builder.build(scene, atlas, cpu.width, cpu.height)));
    renderer.syncAtlas(QRhiRenderer::AtlasSlot::Atlas, atlas);
    renderer.syncAtlas(QRhiRenderer::AtlasSlot::Paths, builder.pathAtlas());
    const std::optional<std::vector<Pixel>> gpu = backend.render(renderer, clear);
    QVERIFY2(gpu, qPrintable(QStringLiteral("the GPU renderer cannot draw on ") + backend.description()));
    check(*gpu, cpu, backend.description(), tolerance);
}

void TestAtramentQt::compare(const Scene &scene, Atlas &atlas, int w, int h, Color clear, Tolerance tolerance)
{
    RasterTarget cpu;
    cpu.resize(w, h);
    RasterRenderer().render(scene, atlas, cpu, clear);
    for (const auto &backend : m_backends) {
        GpuFrameBuilder builder;
        QRhiRenderer renderer;
        compareFrame(*backend, renderer, builder, scene, atlas, cpu, clear, tolerance);
        if (QTest::currentTestFailed())
            return;
    }
}

void TestAtramentQt::quads()
{
    gpucases::quads(m_compare);
}

void TestAtramentQt::borders()
{
    gpucases::borders(m_compare);
}

void TestAtramentQt::gradients()
{
    gpucases::gradients(m_compare);
}

void TestAtramentQt::shadows()
{
    gpucases::shadows(m_compare);
}

void TestAtramentQt::monochromeSprites()
{
    gpucases::monochromeSprites(m_compare);
}

void TestAtramentQt::colorSprites()
{
    gpucases::colorSprites(m_compare);
}

void TestAtramentQt::pictures()
{
    gpucases::pictures(m_compare);
}

void TestAtramentQt::paths()
{
    gpucases::paths(m_compare);
}

void TestAtramentQt::underlines()
{
    gpucases::underlines(m_compare);
}

void TestAtramentQt::masks_data()
{
    QTest::addColumn<Rect>("mask");
    QTest::newRow("fractional") << Rect::fromXYWH(20.4f, 15.6f, 101.3f, 50.2f);
    QTest::newRow("whole pixels") << Rect::fromXYWH(30, 10, 60, 40);
    QTest::newRow("thin") << Rect::fromXYWH(0, 33.5f, 200, 0.5f);
    QTest::newRow("outside") << Rect::fromXYWH(300, 300, 10, 10);
    QTest::newRow("empty") << Rect::fromXYWH(50, 50, 0, 10);
}

void TestAtramentQt::masks()
{
    QFETCH(Rect, mask);
    gpucases::masks(m_compare, mask);
}

void TestAtramentQt::opaqueBackgroundAndOrder()
{
    gpucases::opaqueBackgroundAndOrder(m_compare);
}

void TestAtramentQt::scaleFactors_data()
{
    QTest::addColumn<float>("scale");
    QTest::newRow("1") << 1.0f;
    QTest::newRow("1.25") << 1.25f;
    QTest::newRow("1.5") << 1.5f;
    QTest::newRow("2") << 2.0f;
}

void TestAtramentQt::scaleFactors()
{
    QFETCH(float, scale);
    auto platform = std::make_shared<TestPlatform>();
    App app(platform, loadFonts());
    TestWindow &tw = platform->newWindow({280, 210}, scale);
    Entity<Card> root = app.newEntity<Card>();
    app.openWindow(tw, root);
    tw.settle();
    QVERIFY(tw.lastScene());
    QVERIFY(tw.lastScene()->size() > 50);
    // TestWindow's CPU frame of the same scene and atlas, cleared to white.
    for (const auto &backend : m_backends) {
        GpuFrameBuilder builder;
        QRhiRenderer renderer;
        compareFrame(*backend, renderer, builder, *tw.lastScene(), app.atlas(), tw.image(), white());
        if (QTest::currentTestFailed())
            return;
    }
}

void TestAtramentQt::atlasUpdatesAcrossFrames()
{
    for (const auto &backend : m_backends) {
        Atlas atlas(64); // small pages: new ones come quickly
        GpuFrameBuilder builder;
        QRhiRenderer renderer;
        std::vector<AtlasTile> tiles;
        std::uint64_t nextKey = 1;
        const auto addTiles = [&](int n, float inset) {
            for (int i = 0; i < n; ++i) {
                const int w = 5 + int(nextKey % 6);
                const int h = 7 + int(nextKey % 4);
                const auto tile = atlas.getOrInsert(nextKey++, AtlasKind::Alpha,
                                                    [&] { return std::optional(glyphBitmap(w, h, inset)); });
                QVERIFY(tile);
                tiles.push_back(*tile);
            }
        };
        const auto frame = [&](std::size_t from) {
            atlas.beginFrame();
            Scene scene;
            scene.insert(quad(Rect::fromXYWH(0, 0, 200, 100), rgb(0xffffff)));
            for (std::size_t i = from; i < tiles.size(); ++i) {
                // Look the tile up as a frame does: it stays alive.
                const std::size_t n = i - from;
                MonochromeSprite s;
                s.tile = tiles[i];
                s.bounds = Rect::fromXYWH(2 + float(n % 18) * 11, 2 + float(n / 18) * 13, float(s.tile.width),
                                          float(s.tile.height));
                s.mask = everywhere();
                s.color = rgb(0x102030);
                scene.insert(s);
            }
            RasterTarget cpu;
            cpu.resize(200, 100);
            RasterRenderer().render(scene, atlas, cpu, transparent());
            compareFrame(*backend, renderer, builder, scene, atlas, cpu, transparent());
        };
        addTiles(10, 0.3f);
        frame(0);
        QVERIFY(!QTest::currentTestFailed());
        QCOMPARE(renderer.stats().uploadedBytes, std::size_t(64 * 64)); // the whole first page
        QVERIFY(atlas.pages()[0].dirty.isEmpty());
        // A few more glyphs: only the changed part goes up.
        addTiles(3, 0.6f);
        frame(0);
        QVERIFY(!QTest::currentTestFailed());
        QVERIFY2(renderer.stats().uploadedBytes > 0 && renderer.stats().uploadedBytes < std::size_t(64 * 64 / 2),
                 qPrintable(QString::number(renderer.stats().uploadedBytes)));
        // Nothing new: nothing uploaded.
        frame(0);
        QVERIFY(!QTest::currentTestFailed());
        QCOMPARE(renderer.stats().uploadedBytes, std::size_t(0));
        // Enough for more pages, added between frames.
        const std::size_t pagesBefore = atlas.pages().size();
        addTiles(60, 0.2f);
        QVERIFY(atlas.pages().size() > pagesBefore);
        frame(0);
        QVERIFY(!QTest::currentTestFailed());
        // The first tiles fall out of use, their pages empty and are packed again with other
        // glyphs at the same places: a stale texture would show the old ones.
        const std::size_t keep = tiles.size();
        for (int i = 0; i < 4; ++i) {
            atlas.beginFrame();
            for (std::size_t t = 13; t < keep; ++t)
                atlas.find(t + 1); // the later tiles stay in use
        }
        atlas.collectGarbage(2);
        tiles.erase(tiles.begin(), tiles.begin() + 13);
        addTiles(13, 1.1f);
        frame(0);
        QVERIFY(!QTest::currentTestFailed());
    }
}

void TestAtramentQt::atlasSharedByTwoRenderers()
{
    // Two windows' renderers on one atlas: each marks pages clean after its copy; the other then
    // takes the whole page instead of a dirty rectangle that misses what was cleaned.
    for (const auto &backend : m_backends) {
        Atlas atlas(64);
        GpuFrameBuilder builderA;
        GpuFrameBuilder builderB;
        QRhiRenderer a;
        QRhiRenderer b;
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
        const auto draw = [&](QRhiRenderer &renderer, GpuFrameBuilder &builder) {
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
            compareFrame(*backend, renderer, builder, scene, atlas, cpu, white());
        };
        add(6);
        draw(a, builderA);
        add(4);
        draw(a, builderA); // a cleans the page
        QVERIFY(!QTest::currentTestFailed());
        draw(b, builderB); // b's first copy: whole
        add(3);
        draw(b, builderB); // b cleans: only b's copy is up to date from the dirty rectangle
        QVERIFY(!QTest::currentTestFailed());
        draw(a, builderA); // a must take the whole page
        QVERIFY(!QTest::currentTestFailed());
        QCOMPARE(a.stats().uploadedBytes, std::size_t(64 * 64));
    }
}

void TestAtramentQt::pathTilesCached()
{
    for (const auto &backend : m_backends) {
        Atlas atlas;
        GpuFrameBuilder builder;
        QRhiRenderer renderer;
        const auto blob = [](float x, float y) {
            PathBuilder b;
            b.moveTo({x, y});
            b.cubicTo({x + 30, y - 10}, {x + 40, y + 30}, {x + 10, y + 25});
            b.close();
            return std::move(b).build(rgba(0x3050c0c0), everywhere());
        };
        const auto frame = [&](std::initializer_list<Point> at) {
            Scene scene;
            for (const Point p : at)
                scene.insert(blob(p.x, p.y));
            RasterTarget cpu;
            cpu.resize(160, 60);
            RasterRenderer().render(scene, atlas, cpu, white());
            compareFrame(*backend, renderer, builder, scene, atlas, cpu, white());
        };
        // Whole pixels apart: one tile; a quarter of a pixel off: another.
        frame({{5.25f, 15}, {55.25f, 15}, {105.5f, 15}});
        QVERIFY(!QTest::currentTestFailed());
        QCOMPARE(builder.pathAtlas().tileCount(), std::size_t(2));
        // The same paths again: no upload.
        frame({{5.25f, 15}, {55.25f, 15}, {105.5f, 15}});
        QVERIFY(!QTest::currentTestFailed());
        QCOMPARE(renderer.stats().uploadedBytes, std::size_t(0));
    }
}

void TestAtramentQt::batching()
{
    Atlas atlas(64);
    const auto glyph = atlas.getOrInsert(1, AtlasKind::Alpha, [] { return std::optional(glyphBitmap(6, 8, 0.4f)); });
    QVERIFY(glyph);
    Scene scene;
    const auto addQuads = [&](int n) {
        for (int i = 0; i < n; ++i)
            scene.insert(quad(Rect::fromXYWH(float(i % 20) * 6, float(i / 20) * 6, 5, 5), rgb(0x808080)));
    };
    const auto addGlyphs = [&](int n) {
        for (int i = 0; i < n; ++i) {
            MonochromeSprite s;
            s.tile = *glyph;
            s.bounds = Rect::fromXYWH(float(i % 20) * 6, float(i / 20) * 9, 6, 8);
            s.mask = everywhere();
            s.color = black();
            scene.insert(s);
        }
    };
    addQuads(100);
    addGlyphs(100);
    addQuads(100);
    scene.insert(shadow(Rect::fromXYWH(10, 10, 30, 20), Color{0, 0, 0, 0.4f}, 6));
    scene.insert(quad(Rect::fromXYWH(-50, -50, 10, 10), rgb(0xff0000))); // outside: no instance
    GpuFrameBuilder builder;
    const GpuFrame frame = builder.build(scene, atlas, 120, 60);
    QCOMPARE(frame.batches.size(), std::size_t(4));
    QCOMPARE(frame.batches[0].kind, GpuKind::Quad);
    QCOMPARE(frame.batches[0].count, 100u);
    QCOMPARE(frame.batches[1].kind, GpuKind::Sprite);
    QCOMPARE(frame.batches[2].kind, GpuKind::Quad);
    QCOMPARE(frame.batches[3].kind, GpuKind::Shadow);
    QCOMPARE(frame.primitives, std::size_t(301));
    for (const auto &backend : m_backends) {
        QRhiRenderer renderer;
        renderer.setFrame(std::make_shared<const GpuFrame>(frame));
        renderer.syncAtlas(QRhiRenderer::AtlasSlot::Atlas, atlas);
        QVERIFY(backend->render(renderer, white()));
        QCOMPARE(renderer.stats().batches, std::size_t(4));
        QCOMPARE(renderer.stats().instances, std::size_t(301));
    }
    compare(scene, atlas, 120, 60, white());
}

void TestAtramentQt::opacity()
{
    // Qt Quick's inherited opacity multiplies every premultiplied colour: half of the frame drawn
    // over transparency.
    Atlas atlas;
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(4, 4, 40, 30), rgb(0xff8040), Corners::all(6)));
    scene.insert(shadow(Rect::fromXYWH(50, 4, 30, 30), Color{0, 0, 1, 1}, 4));
    for (const auto &backend : m_backends) {
        GpuFrameBuilder builder;
        QRhiRenderer renderer;
        renderer.setFrame(std::make_shared<const GpuFrame>(builder.build(scene, atlas, 90, 40)));
        const auto full = backend->render(renderer, transparent());
        QVERIFY(full);
        // OffscreenRhi draws at opacity 1; the same frame at ½ through prepare() directly.
        QRhi *rhi = backend->rhi();
        std::unique_ptr<QRhiTexture> texture(rhi->newTexture(
                QRhiTexture::RGBA8, QSize(90, 40), 1, QRhiTexture::RenderTarget | QRhiTexture::UsedAsTransferSource));
        QVERIFY(texture->create());
        std::unique_ptr<QRhiTextureRenderTarget> rt(rhi->newTextureRenderTarget({texture.get()}));
        std::unique_ptr<QRhiRenderPassDescriptor> rp(rt->newCompatibleRenderPassDescriptor());
        rt->setRenderPassDescriptor(rp.get());
        QVERIFY(rt->create());
        QRhiCommandBuffer *cb = nullptr;
        QCOMPARE(rhi->beginOffscreenFrame(&cb), QRhi::FrameOpSuccess);
        QMatrix4x4 transform = rhi->clipSpaceCorrMatrix();
        transform.ortho(0, 90, 40, 0, -1, 1);
        QVERIFY(renderer.prepare(rhi, cb, rp.get(), 1, transform, 0.5f));
        cb->beginPass(rt.get(), QColor(0, 0, 0, 0), {1.0f, 0});
        renderer.render(cb, QSize(90, 40));
        QRhiReadbackResult result;
        QRhiResourceUpdateBatch *readback = rhi->nextResourceUpdateBatch();
        readback->readBackTexture({texture.get()}, &result);
        cb->endPass(readback);
        rhi->endOffscreenFrame();
        QCOMPARE(result.data.size(), qsizetype(90 * 40 * 4));
        const bool flip = rhi->isYUpInFramebuffer();
        int largest = 0;
        for (int y = 0; y < 40; ++y) {
            const auto *row =
                    reinterpret_cast<const Pixel *>(result.data.constData()) + std::size_t(flip ? 39 - y : y) * 90;
            for (int x = 0; x < 90; ++x) {
                const Pixel f = (*full)[std::size_t(y) * 90 + std::size_t(x)];
                const Pixel h = row[x];
                for (const auto [a, b] :
                     {std::pair{f.r, h.r}, std::pair{f.g, h.g}, std::pair{f.b, h.b}, std::pair{f.a, h.a}})
                    largest = std::max(largest, std::abs(int(a) - 2 * int(b)));
            }
        }
        if (largest > 2) {
            QImage half(90, 40, QImage::Format_RGBA8888_Premultiplied);
            for (int y = 0; y < 40; ++y)
                std::memcpy(half.scanLine(y), result.data.constData() + std::size_t(flip ? 39 - y : y) * 90 * 4,
                            90 * 4);
            half.save(QDir::temp().filePath(QStringLiteral("atrament-qt-opacity-half.png")));
            toImage(*full, 90, 40).save(QDir::temp().filePath(QStringLiteral("atrament-qt-opacity-full.png")));
        }
        QVERIFY2(largest <= 2, qPrintable(backend->description() + QStringLiteral(": ") + QString::number(largest)));
        renderer.releaseResources(); // before the render pass it was made for goes
    }
}

void TestAtramentQt::busyFrame()
{
    // A busy desktop window (tst_atrament_raster's uiFrameTime): a sidebar and panes, cards with
    // shadows, ≈2 000 small rounded quads with borders and gradients, ≈5 000 glyphs; then the
    // time of each renderer for it.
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
        const float inset = 0.3f + float(next(10)) / 20;
        const auto tile = atlas.getOrInsert(std::uint64_t(1000 + g), AtlasKind::Alpha,
                                            [&] { return std::optional(glyphBitmap(w, h, inset)); });
        QVERIFY(tile);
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
    add(quad(Rect::fromXYWH(0, 0, kWidth, kHeight), rgb(0xf7f5f0)));
    add(quad(Rect::fromXYWH(0, 0, 260, kHeight), rgb(0xebe7df), {}, Edges{0, 1, 0, 0}, rgb(0xd8d2c6)));
    add(quad(Rect::fromXYWH(260, 0, kWidth - 260, 44), rgb(0xfbfaf7), {}, Edges{0, 0, 1, 0}, rgb(0xd8d2c6)));
    for (int i = 0; i < 4; ++i) {
        const Rect card = Rect::fromXYWH(290.0f + float(i) * 240, 70, 220, 140);
        Shadow s = shadow(card.translated({0, 2}), Color{0, 0, 0, 0.12f}, 12, Corners::all(10));
        s.mask = window;
        scene.insert(s);
        add(quad(card, white(), Corners::all(10), Edges::all(1), rgb(0xe2ddd3)));
    }
    for (int quads = 0; quads < 2000; ++quads) {
        const float w = float(12 + next(70));
        const float h = float(12 + next(18));
        const float x = float(next(kWidth - int(w)));
        const float y = float(next(kHeight - int(h)));
        const bool translucent = next(10) < 3;
        Quad q = quad(Rect::fromXYWH(x, y, w, h), color(translucent ? 0.25f : 1),
                      Corners::all(float(next(int(h / 2) + 1))), next(2) ? Edges::all(1) : Edges{}, color(1));
        if (next(20) == 0)
            q.background = Background::linear(float(next(360)), color(1), color(1));
        add(q);
    }
    std::size_t sprites = 0;
    for (int line = 0; sprites < 5000; ++line) {
        const float y = float(56 + (line % 40) * 18);
        float x = 280.0f + float((line / 40) * 7);
        while (x < float(kWidth - 20) && sprites < 5000) {
            const AtlasTile &tile = glyphs[std::size_t(next(int(glyphs.size())))];
            MonochromeSprite s;
            s.bounds = Rect::fromXYWH(x, y, float(tile.width), float(tile.height));
            s.mask = window;
            s.color = rgb(0x2a2a2e);
            s.tile = tile;
            scene.insert(s);
            x += float(tile.width) + 1;
            ++sprites;
        }
    }
    RasterTarget cpu;
    cpu.resize(kWidth, kHeight);
    RasterRenderer raster;
    raster.render(scene, atlas, cpu, transparent());
    constexpr int kRuns = 5;
    const auto t0 = std::chrono::steady_clock::now();
    for (int i = 0; i < kRuns; ++i)
        raster.render(scene, atlas, cpu, transparent());
    const double cpuMs =
            std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count() / kRuns;
    qInfo("busy frame (%zu primitives), CPU renderer: %.2f ms", scene.size(), cpuMs);
    for (const auto &backend : m_backends) {
        GpuFrameBuilder builder;
        QRhiRenderer renderer;
        // Where several translucent quads overlap, both renderers round every layer to bytes, the
        // CPU its source before blending, the GPU (at its own precision) the blended result: up to
        // 3, a few pixels (of a million) up to 6.
        compareFrame(*backend, renderer, builder, scene, atlas, cpu, transparent(), {3, 50, 6});
        if (QTest::currentTestFailed())
            return;
        double buildMs = 0;
        double drawMs = 0;
        for (int i = 0; i < kRuns; ++i) {
            const auto a = std::chrono::steady_clock::now();
            renderer.setFrame(std::make_shared<const GpuFrame>(builder.build(scene, atlas, kWidth, kHeight)));
            renderer.syncAtlas(QRhiRenderer::AtlasSlot::Atlas, atlas);
            const auto b = std::chrono::steady_clock::now();
            QVERIFY(backend->render(renderer, transparent(), false));
            const auto c = std::chrono::steady_clock::now();
            buildMs += std::chrono::duration<double, std::milli>(b - a).count();
            drawMs += std::chrono::duration<double, std::milli>(c - b).count();
        }
        qInfo("busy frame on %s: instances %.2f ms, record + submit + wait %.2f ms; %zu draw calls",
              qPrintable(backend->description()), buildMs / kRuns, drawMs / kRuns, renderer.stats().batches);
    }
}

void TestAtramentQt::cpuFallback()
{
    QVERIFY(atramentGpuRendererWanted() || qEnvironmentVariable("BRULION_ATRAMENT_RENDERER") == QLatin1String("cpu"));
    qputenv("BRULION_ATRAMENT_RENDERER", "CPU");
    QVERIFY(!atramentGpuRendererWanted());
    qunsetenv("BRULION_ATRAMENT_RENDERER");
    QVERIFY(atramentGpuRendererWanted());
    // Under the offscreen platform plugin Qt Quick has no QRhi (its software backend): the item
    // draws with the CPU renderer into a texture.
    if (QGuiApplication::platformName() != QLatin1String("offscreen"))
        QSKIP("Qt Quick's software backend is chosen by the offscreen platform plugin only");
    auto platform = std::make_shared<QtPlatform>();
    App app(platform, loadFonts());
    Entity<Card> root = app.newEntity<Card>();
    QQuickWindow window;
    window.resize(200, 120);
    auto *item = new AtramentItem(window.contentItem());
    item->setSize(QSizeF(200, 120));
    item->attach(app, AnyView{root.id(), &renderView<Card>});
    window.show();
    QTRY_VERIFY(!item->frameImage().isNull());
    QCOMPARE(window.rendererInterface()->graphicsApi(), QSGRendererInterface::Software);
    QVERIFY(!item->usesGpuRenderer());
    QCOMPARE(item->frameImage().size(), QSize(200, 120));
    delete item; // before the App
}

QTEST_MAIN(TestAtramentQt)
#include "tst_atrament_qt.moc"
