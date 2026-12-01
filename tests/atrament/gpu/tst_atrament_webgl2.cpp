// The WebGL2 renderer (src/atrament/gpu/webgl2renderer.h) against the CPU renderer, its reference:
// the scenes every GPU renderer is checked with (tests/atrament/gpucases.h, framecases.h), drawn
// offscreen and read back, every pixel within 2 per channel (docs/ATRAMENT.md "Testing"). The
// renderer is OpenGL ES 3.0, which WebGL2 is: here on a native GLES 3 context through EGL (the
// surfaceless platform: Mesa or NVIDIA, a GPU or llvmpipe, no window, no browser); none: the tests
// skip. The browser's own WebGL2 is checked by tests/atrament/web/atrament-web.mjs --webgl2.

#include "framecases.h"
#include "gpu/gpuframe.h"
#include "gpu/webgl2renderer.h"
#include "gpucases.h"
#include "raster/raster.h"

#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES3/gl3.h>

#include <QtTest>

#include <map>
#include <memory>

using namespace brulion::atrament;
using namespace gpucases;

Q_DECLARE_METATYPE(brulion::atrament::Rect)

namespace {

// A GLES 3.0 context current on this thread with no surface (EGL's surfaceless platform).
class EglContext {
public:
    ~EglContext()
    {
        if (m_display == EGL_NO_DISPLAY)
            return;
        eglMakeCurrent(m_display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
        if (m_context != EGL_NO_CONTEXT)
            eglDestroyContext(m_display, m_context);
        eglTerminate(m_display);
    }

    // Empty: made; else why not.
    QString make()
    {
        const auto getPlatformDisplay =
                reinterpret_cast<PFNEGLGETPLATFORMDISPLAYEXTPROC>(eglGetProcAddress("eglGetPlatformDisplayEXT"));
        if (!getPlatformDisplay)
            return QStringLiteral("no eglGetPlatformDisplayEXT");
        m_display = getPlatformDisplay(EGL_PLATFORM_SURFACELESS_MESA, EGL_DEFAULT_DISPLAY, nullptr);
        if (m_display == EGL_NO_DISPLAY || !eglInitialize(m_display, nullptr, nullptr)) {
            m_display = EGL_NO_DISPLAY;
            return QStringLiteral("no surfaceless EGL display");
        }
        eglBindAPI(EGL_OPENGL_ES_API);
        // (No surface: EGL_SURFACE_TYPE's default would ask for windows.)
        const EGLint configAttributes[] = {EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_SURFACE_TYPE, 0, EGL_NONE};
        EGLConfig config = nullptr;
        EGLint configs = 0;
        if (!eglChooseConfig(m_display, configAttributes, &config, 1, &configs) || configs < 1)
            return QStringLiteral("no GLES 3 configuration");
        const EGLint contextAttributes[] = {EGL_CONTEXT_MAJOR_VERSION, 3, EGL_CONTEXT_MINOR_VERSION, 0, EGL_NONE};
        m_context = eglCreateContext(m_display, config, EGL_NO_CONTEXT, contextAttributes);
        if (m_context == EGL_NO_CONTEXT)
            return QStringLiteral("no GLES 3 context");
        if (!eglMakeCurrent(m_display, EGL_NO_SURFACE, EGL_NO_SURFACE, m_context))
            return QStringLiteral("the context cannot be made current without a surface");
        return {};
    }

private:
    EGLDisplay m_display = EGL_NO_DISPLAY;
    EGLContext m_context = EGL_NO_CONTEXT;
};

} // namespace

class TestAtramentWebGl2 : public QObject {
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
    void picturesIdleLoseTheirTextures();

private:
    void compare(const Scene &scene, Atlas &atlas, int w, int h, Color clear, Tolerance tolerance);
    void compareFrame(WebGl2Renderer &renderer, GpuFrameBuilder &builder, const Scene &scene, Atlas &atlas,
                      const RasterTarget &cpu, Color clear, Tolerance tolerance = {}, float opacity = 1);
    framecases::DrawFrame persistentRenderer();

    std::unique_ptr<EglContext> m_egl;
    QString m_backend;
    std::map<QString, int> m_maxDifference;
    const Compare m_compare = [this](const Scene &scene, Atlas &atlas, int w, int h, Color clear, Tolerance tolerance) {
        compare(scene, atlas, w, h, clear, tolerance);
    };
};

void TestAtramentWebGl2::initTestCase()
{
    m_egl = std::make_unique<EglContext>();
    const QString why = m_egl->make();
    if (!why.isEmpty()) {
        qInfo("no GLES 3 context: %s", qPrintable(why));
        m_egl.reset();
        return;
    }
    m_backend = QString::fromLatin1(reinterpret_cast<const char *>(glGetString(GL_RENDERER)));
    qInfo("GLES 3 context: %s (%s)", qPrintable(m_backend), reinterpret_cast<const char *>(glGetString(GL_VERSION)));
}

void TestAtramentWebGl2::cleanupTestCase()
{
    for (const auto &[name, difference] : m_maxDifference)
        qInfo("largest difference %d: %s", difference, qPrintable(name));
    m_egl.reset();
}

void TestAtramentWebGl2::init()
{
    if (!m_egl)
        QSKIP("no GLES 3 context here");
}

void TestAtramentWebGl2::compareFrame(WebGl2Renderer &renderer, GpuFrameBuilder &builder, const Scene &scene,
                                      Atlas &atlas, const RasterTarget &cpu, Color clear, Tolerance tolerance,
                                      float opacity)
{
    QVERIFY2(renderer.isValid(), renderer.error().c_str());
    const GpuFrame frame = builder.build(scene, atlas, cpu.width, cpu.height);
    const auto gpu = renderToPixels(renderer, frame, atlas, builder.pathAtlas(), clear, opacity);
    QVERIFY2(gpu, "the WebGL2 renderer could not draw");
    check(*gpu, cpu, m_backend, tolerance, m_maxDifference, QStringLiteral("atrament-webgl2"));
}

void TestAtramentWebGl2::compare(const Scene &scene, Atlas &atlas, int w, int h, Color clear, Tolerance tolerance)
{
    RasterTarget cpu;
    cpu.resize(w, h);
    RasterRenderer().render(scene, atlas, cpu, clear);
    WebGl2Renderer renderer;
    GpuFrameBuilder builder;
    compareFrame(renderer, builder, scene, atlas, cpu, clear, tolerance);
}

framecases::DrawFrame TestAtramentWebGl2::persistentRenderer()
{
    auto renderer = std::make_shared<WebGl2Renderer>();
    auto builder = std::make_shared<GpuFrameBuilder>();
    return [this, renderer, builder](const Scene &scene, Atlas &atlas, const RasterTarget &cpu, Color clear,
                                     Tolerance tolerance, float opacity) {
        compareFrame(*renderer, *builder, scene, atlas, cpu, clear, tolerance, opacity);
        const WebGl2Renderer::Stats &stats = renderer->stats();
        return framecases::FrameStats{stats.batches, stats.uploadedBytes, stats.textures};
    };
}

void TestAtramentWebGl2::quads()
{
    gpucases::quads(m_compare);
}
void TestAtramentWebGl2::borders()
{
    gpucases::borders(m_compare);
}
void TestAtramentWebGl2::gradients()
{
    gpucases::gradients(m_compare);
}
void TestAtramentWebGl2::shadows()
{
    gpucases::shadows(m_compare);
}
void TestAtramentWebGl2::monochromeSprites()
{
    gpucases::monochromeSprites(m_compare);
}
void TestAtramentWebGl2::colorSprites()
{
    gpucases::colorSprites(m_compare);
}
void TestAtramentWebGl2::pictures()
{
    gpucases::pictures(m_compare);
}
void TestAtramentWebGl2::paths()
{
    gpucases::paths(m_compare);
}
void TestAtramentWebGl2::underlines()
{
    gpucases::underlines(m_compare);
}

void TestAtramentWebGl2::masks_data()
{
    QTest::addColumn<Rect>("mask");
    QTest::newRow("fractional") << Rect::fromXYWH(20.4f, 15.6f, 101.3f, 50.2f);
    QTest::newRow("whole pixels") << Rect::fromXYWH(30, 10, 60, 40);
    QTest::newRow("thin") << Rect::fromXYWH(0, 33.5f, 200, 0.5f);
    QTest::newRow("outside") << Rect::fromXYWH(300, 300, 10, 10);
    QTest::newRow("empty") << Rect::fromXYWH(50, 50, 0, 10);
}

void TestAtramentWebGl2::masks()
{
    QFETCH(Rect, mask);
    gpucases::masks(m_compare, mask);
}

void TestAtramentWebGl2::opaqueBackgroundAndOrder()
{
    gpucases::opaqueBackgroundAndOrder(m_compare);
}
void TestAtramentWebGl2::atlasChangesReachTheGpu()
{
    framecases::atlasChangesReachTheGpu(persistentRenderer());
}
void TestAtramentWebGl2::oneTexelWideChange()
{
    framecases::oneTexelWideChange(persistentRenderer());
}
void TestAtramentWebGl2::picturesUploadedOnce()
{
    framecases::picturesUploadedOnce(persistentRenderer());
}
void TestAtramentWebGl2::opacity()
{
    framecases::opacity(persistentRenderer());
}

// A picture shown once keeps its texture while frames without it are drawn, and loses it once it
// was idle for the renderers' limit (gpu/pagesync.h): the page's textures do not grow with every
// picture ever shown.
void TestAtramentWebGl2::picturesIdleLoseTheirTextures()
{
    const auto picture = ImageData::make(4, 4, pattern(4, 4));
    Scene withPicture;
    Picture p;
    p.bounds = Rect::fromXYWH(0, 0, 8, 8);
    p.mask = everywhere();
    p.image = picture;
    withPicture.insert(p);
    Atlas atlas;
    GpuFrameBuilder builder;
    WebGl2Renderer renderer;
    QVERIFY(renderToPixels(renderer, builder.build(withPicture, atlas, 16, 16), atlas, builder.pathAtlas(), white()));
    const std::size_t shown = renderer.stats().textures;
    QVERIFY(shown >= 1);
    const Scene empty;
    for (int i = 0; i < 5; ++i)
        renderer.render(builder.build(empty, atlas, 16, 16), atlas, builder.pathAtlas(), 0, white());
    QCOMPARE(renderer.stats().textures, shown); // still kept
    for (int i = 0; i < 130; ++i)
        renderer.render(builder.build(empty, atlas, 16, 16), atlas, builder.pathAtlas(), 0, white());
    QCOMPARE(renderer.stats().textures, shown - 1);
}

void TestAtramentWebGl2::atlasSharedByTwoRenderers()
{
    framecases::atlasSharedByTwoRenderers(persistentRenderer(), persistentRenderer());
}

void TestAtramentWebGl2::pathTilesCached()
{
    framecases::pathTilesCached(persistentRenderer());
}

QTEST_GUILESS_MAIN(TestAtramentWebGl2)
#include "tst_atrament_webgl2.moc"
