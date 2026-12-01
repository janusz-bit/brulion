// The standalone WebGPU renderer (src/atrament/gpu/webgpurenderer.h) against the CPU renderer,
// its reference: the scenes every GPU renderer is checked with (tests/atrament/gpucases.h), drawn
// offscreen and read back, every pixel within 2 per channel (docs/ATRAMENT.md "Testing"). Runs on
// whatever adapter webgpu.h's implementation finds (a GPU, or a software Vulkan such as lavapipe);
// none: the tests skip. Also: atlas pages changed between frames reach the GPU (dirty rectangles,
// new pages), and the renderer's batches are GpuFrameBuilder's.

#include "framecases.h"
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
    void oneTexelWideChange();
    void picturesUploadedOnce();
    void opacity();
    void atlasSharedByTwoRenderers();
    void pathTilesCached();
    void offscreenTargetKeepsTheLastFrame();
    void anInvalidFrameIsNeverSubmitted();
    void aCanvasOutsideTheBrowser();
    void backendChosenByTheEnvironment();

private:
    void compare(const Scene &scene, Atlas &atlas, int w, int h, Color clear, Tolerance tolerance);
    // Frames through one renderer and builder (framecases.h).
    framecases::DrawFrame persistentRenderer();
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

// An HTML canvas is the browser's: natively, no surface, and why.
void TestAtramentGpu::aCanvasOutsideTheBrowser()
{
    std::string error;
    QVERIFY(!WebGpuSurface::create(*m_device, NativeSurface{NativeSurface::Canvas{"#canvas"}}, &error));
    QVERIFY(!error.empty());
}

// BRULION_WEBGPU_BACKEND picks wgpu-native's backend (where the machine has it).
void TestAtramentGpu::backendChosenByTheEnvironment()
{
    for (const auto &[value, name] : {std::pair{"vulkan", "Vulkan"}, std::pair{"gl", "OpenGL"}}) {
        qputenv("BRULION_WEBGPU_BACKEND", value);
        const std::unique_ptr<WebGpuDevice> device = WebGpuDevice::create();
        qunsetenv("BRULION_WEBGPU_BACKEND");
        if (device)
            QCOMPARE(QString::fromStdString(device->backendName()), QString::fromLatin1(name));
    }
}

framecases::DrawFrame TestAtramentGpu::persistentRenderer()
{
    auto renderer = std::make_shared<WebGpuRenderer>(*m_device);
    auto builder = std::make_shared<GpuFrameBuilder>();
    return [this, renderer, builder](const Scene &scene, Atlas &atlas, const RasterTarget &cpu, Color clear,
                                     Tolerance tolerance, float opacity) {
        compareFrame(*renderer, *builder, scene, atlas, cpu, clear, tolerance, opacity);
        const WebGpuRenderer::Stats &stats = renderer->stats();
        return framecases::FrameStats{stats.batches, stats.uploadedBytes, stats.textures};
    };
}

void TestAtramentGpu::atlasChangesReachTheGpu()
{
    framecases::atlasChangesReachTheGpu(persistentRenderer());
}
void TestAtramentGpu::oneTexelWideChange()
{
    framecases::oneTexelWideChange(persistentRenderer());
}
void TestAtramentGpu::picturesUploadedOnce()
{
    framecases::picturesUploadedOnce(persistentRenderer());
}
void TestAtramentGpu::opacity()
{
    framecases::opacity(persistentRenderer());
}

// One offscreen target drawn into twice (a benchmark's frames without a window): it holds the
// second frame, as the CPU draws it, once the GPU finished.
void TestAtramentGpu::offscreenTargetKeepsTheLastFrame()
{
    Atlas atlas;
    WebGpuRenderer renderer(*m_device);
    GpuFrameBuilder builder;
    WebGpuOffscreen target(*m_device, 120, 60);
    QVERIFY(target.isValid());
    Scene first;
    first.insert(quad(Rect::fromXYWH(0, 0, 120, 60), rgb(0xcc3333)));
    renderer.render(builder.build(first, atlas, 120, 60), atlas, builder.pathAtlas(), target.view(), white());
    Scene second;
    second.insert(quad(Rect::fromXYWH(10, 10, 60, 30), rgb(0x3366cc), Corners::all(6)));
    renderer.render(builder.build(second, atlas, 120, 60), atlas, builder.pathAtlas(), target.view(), white());
    target.finish();
    const auto gpu = target.read();
    QVERIFY(gpu);
    RasterTarget cpu;
    cpu.resize(120, 60);
    RasterRenderer().render(second, atlas, cpu, white());
    check(*gpu, cpu, m_backend, {}, m_maxDifference, QStringLiteral("atrament-gpu"));
}

// A frame the GPU rejects while it is encoded (here: a renderer made for another format than its
// target's) is not submitted — wgpu-native aborts the process on a rejected submission (the
// Android stream's GL backend did); the renderer turns invalid, so its presenter falls to the CPU.
void TestAtramentGpu::anInvalidFrameIsNeverSubmitted()
{
    Atlas atlas;
    WebGpuRenderer renderer(*m_device, 0x1B); // WGPUTextureFormat_BGRA8Unorm
    GpuFrameBuilder builder;
    WebGpuOffscreen target(*m_device, 40, 20); // RGBA8Unorm
    QVERIFY(renderer.isValid());
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 40, 20), rgb(0xcc3333)));
    renderer.render(builder.build(scene, atlas, 40, 20), atlas, builder.pathAtlas(), target.view(), white());
    QVERIFY(!renderer.isValid());
    QCOMPARE(renderer.stats().batches, std::size_t(0));
    renderer.render(builder.build(scene, atlas, 40, 20), atlas, builder.pathAtlas(), target.view(), white());
    target.finish(); // (the device still works)
}

void TestAtramentGpu::atlasSharedByTwoRenderers()
{
    framecases::atlasSharedByTwoRenderers(persistentRenderer(), persistentRenderer());
}

void TestAtramentGpu::pathTilesCached()
{
    framecases::pathTilesCached(persistentRenderer());
}

QTEST_GUILESS_MAIN(TestAtramentGpu)
#include "tst_atrament_gpu.moc"
