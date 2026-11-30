// The standalone WebGPU renderer (src/atrament/gpu/webgpurenderer.h) against the CPU renderer,
// its reference: the scenes every GPU renderer is checked with (tests/atrament/gpucases.h), drawn
// offscreen and read back, every pixel within 2 per channel (docs/ATRAMENT.md "Testing"). Runs on
// whatever adapter webgpu.h's implementation finds (a GPU, or a software Vulkan such as lavapipe);
// none: the tests skip. Also: atlas pages changed between frames reach the GPU (dirty rectangles,
// new pages), and the renderer's batches are GpuFrameBuilder's.

#include "gpu/gpuframe.h"
#include "gpu/webgpurenderer.h"
#include "gpucases.h"
#include "raster/raster.h"

#include <QtTest>

#include <map>
#include <memory>

using namespace brulion::atrament;
using namespace gpucases;

Q_DECLARE_METATYPE(brulion::atrament::Rect)

class TestAtramentGpu : public QObject {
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
    void atlasChangesReachTheGpu();
    void opacity();

private:
    void compare(const Scene &scene, Atlas &atlas, int w, int h, Color clear, Tolerance tolerance);
    // One GPU frame with a renderer and builder that persist, compared with the CPU's.
    void compareFrame(WebGpuRenderer &renderer, GpuFrameBuilder &builder, const Scene &scene, Atlas &atlas,
                      const RasterTarget &cpu, Color clear, Tolerance tolerance = {}, float opacity = 1);

    std::unique_ptr<WebGpuDevice> m_device;
    QString m_backend;
    std::map<QString, int> m_maxDifference;
    const Compare m_compare = [this](const Scene &scene, Atlas &atlas, int w, int h, Color clear,
                                     Tolerance tolerance) { compare(scene, atlas, w, h, clear, tolerance); };
};

void TestAtramentGpu::initTestCase()
{
    std::string error;
    m_device = WebGpuDevice::create(&error);
    if (m_device) {
        m_backend = QString::fromStdString(m_device->adapterName() + " (" + m_device->backendName() + ")");
        qInfo("WebGPU adapter: %s", qPrintable(m_backend));
    } else {
        qInfo("no WebGPU device: %s", error.c_str());
    }
}

void TestAtramentGpu::cleanupTestCase()
{
    for (const auto &[name, difference] : m_maxDifference)
        qInfo("largest difference %d: %s", difference, qPrintable(name));
}

void TestAtramentGpu::init()
{
    if (!m_device)
        QSKIP("no WebGPU adapter here");
}

void TestAtramentGpu::compareFrame(WebGpuRenderer &renderer, GpuFrameBuilder &builder, const Scene &scene,
                                   Atlas &atlas, const RasterTarget &cpu, Color clear, Tolerance tolerance,
                                   float opacity)
{
    QVERIFY(renderer.isValid());
    const GpuFrame frame = builder.build(scene, atlas, cpu.width, cpu.height);
    const auto gpu = renderToPixels(*m_device, renderer, frame, atlas, builder.pathAtlas(), clear, opacity);
    QVERIFY2(gpu, "the WebGPU renderer could not draw");
    check(*gpu, cpu, m_backend, tolerance, m_maxDifference, QStringLiteral("atrament-gpu"));
}

void TestAtramentGpu::compare(const Scene &scene, Atlas &atlas, int w, int h, Color clear, Tolerance tolerance)
{
    RasterTarget cpu;
    cpu.resize(w, h);
    RasterRenderer().render(scene, atlas, cpu, clear);
    WebGpuRenderer renderer(*m_device);
    GpuFrameBuilder builder;
    compareFrame(renderer, builder, scene, atlas, cpu, clear, tolerance);
}

void TestAtramentGpu::quads() { gpucases::quads(m_compare); }
void TestAtramentGpu::borders() { gpucases::borders(m_compare); }
void TestAtramentGpu::gradients() { gpucases::gradients(m_compare); }
void TestAtramentGpu::shadows() { gpucases::shadows(m_compare); }
void TestAtramentGpu::monochromeSprites() { gpucases::monochromeSprites(m_compare); }
void TestAtramentGpu::colorSprites() { gpucases::colorSprites(m_compare); }
void TestAtramentGpu::pictures() { gpucases::pictures(m_compare); }
void TestAtramentGpu::paths() { gpucases::paths(m_compare); }
void TestAtramentGpu::underlines() { gpucases::underlines(m_compare); }

void TestAtramentGpu::masks_data()
{
    QTest::addColumn<Rect>("mask");
    QTest::newRow("fractional") << Rect::fromXYWH(20.4f, 15.6f, 101.3f, 50.2f);
    QTest::newRow("whole pixels") << Rect::fromXYWH(30, 10, 60, 40);
    QTest::newRow("thin") << Rect::fromXYWH(0, 33.5f, 200, 0.5f);
    QTest::newRow("outside") << Rect::fromXYWH(300, 300, 10, 10);
    QTest::newRow("empty") << Rect::fromXYWH(50, 50, 0, 10);
}

void TestAtramentGpu::masks()
{
    QFETCH(Rect, mask);
    gpucases::masks(m_compare, mask);
}

void TestAtramentGpu::opaqueBackgroundAndOrder() { gpucases::opaqueBackgroundAndOrder(m_compare); }

// One renderer over three frames of one atlas: glyphs added to a page already on the GPU (its
// dirty rectangle), a new page, a page whose tiles were dropped and filled with others — each
// frame as the CPU draws it.
void TestAtramentGpu::atlasChangesReachTheGpu()
{
    Atlas atlas(64); // small pages: new ones come quickly
    GpuFrameBuilder builder;
    WebGpuRenderer renderer(*m_device);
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
            s.bounds = Rect::fromXYWH(2 + float(i % 20) * 9.75f, 2 + float(i / 20) * 12,
                                      float(s.tile.width), float(s.tile.height));
            s.mask = everywhere();
            s.color = rgb(0x202020);
            scene.insert(s);
        }
        RasterTarget cpu;
        cpu.resize(200, 100);
        RasterRenderer().render(scene, atlas, cpu, white());
        compareFrame(renderer, builder, scene, atlas, cpu, white());
        if (QTest::currentTestFailed())
            return;
        QVERIFY(renderer.stats().batches > 0);
        if (frame > 0)
            QVERIFY2(renderer.stats().uploadedBytes > 0, "the new glyphs were not uploaded");
    }
}

// Every colour × the frame's opacity (a fading window).
void TestAtramentGpu::opacity()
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
    WebGpuRenderer renderer(*m_device);
    GpuFrameBuilder builder;
    compareFrame(renderer, builder, scene, atlas, cpu, transparent(), Tolerance{3, 0, 3}, 0.5f);
}

QTEST_GUILESS_MAIN(TestAtramentGpu)
#include "tst_atrament_gpu.moc"
