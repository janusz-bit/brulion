// The platforms' GPU hook (src/atrament/gpu/gpupresenter.h): off unless asked for, the frame on
// the GPU when it can be, the CPU renderer's turn (false) whenever it cannot — and in a build
// without the WebGPU renderer, always the CPU's.

#include "gpu/gpupresenter.h"
#include "gpucases.h"

#include <QtTest>

using namespace brulion::atrament;
using namespace gpucases;

class TestAtramentGpuPresenter : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void cleanup() { qunsetenv("BRULION_ATRAMENT_RENDERER"); }
    void offUnlessAskedFor();
    void aSurfaceThatCannotPresentLeavesTheCpu();
    void resetTriesAgain();
    void aPlatformWhoseDefaultIsTheGpu();
    void theGpuByDefaultFallsToTheCpu();
};

void TestAtramentGpuPresenter::offUnlessAskedFor()
{
    GpuPresenter gpu;
    Atlas atlas;
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 10, 10), rgb(0x3366cc)));
    QVERIFY(!GpuPresenter::requested());
    QVERIFY(!gpu.present(NativeSurface{NativeSurface::Canvas{"#c"}}, scene, atlas, 10, 10, white()));
    QCOMPARE(gpu.status(), GpuPresenter::Status::Off);
    QCOMPARE(gpu.framesPresented(), 0);
}

// Asked for, with a device (or none) and a native surface it cannot present to (a canvas outside
// the browser): Failed, the CPU renderer draws — and it does not try again every frame.
void TestAtramentGpuPresenter::aSurfaceThatCannotPresentLeavesTheCpu()
{
    qputenv("BRULION_ATRAMENT_RENDERER", "gpu");
#if !defined(ATRAMENT_HAS_WEBGPU)
    QVERIFY(!GpuPresenter::requested()); // (no renderer in this build: never asked for)
#else
    QVERIFY(GpuPresenter::requested());
    GpuPresenter gpu;
    Atlas atlas;
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 10, 10), rgb(0x3366cc)));
    QVERIFY(!gpu.present(NativeSurface{NativeSurface::Canvas{"#c"}}, scene, atlas, 10, 10, white()));
    QCOMPARE(gpu.status(), GpuPresenter::Status::Failed);
    QVERIFY(!gpu.present(NativeSurface{NativeSurface::Canvas{"#c"}}, scene, atlas, 10, 10, white()));
    QCOMPARE(gpu.status(), GpuPresenter::Status::Failed);
    QCOMPARE(gpu.framesPresented(), 0);
#endif
}

// reset() (a native surface gone): the next present starts over.
void TestAtramentGpuPresenter::resetTriesAgain()
{
    qputenv("BRULION_ATRAMENT_RENDERER", "gpu");
    GpuPresenter gpu;
    Atlas atlas;
    Scene scene;
    gpu.present(NativeSurface{NativeSurface::Canvas{"#c"}}, scene, atlas, 10, 10, white());
    gpu.reset();
    QCOMPARE(gpu.status(), GpuPresenter::Status::Off);
    qunsetenv("BRULION_ATRAMENT_RENDERER");
    QVERIFY(!gpu.present(NativeSurface{NativeSurface::Canvas{"#c"}}, scene, atlas, 10, 10, white()));
    QCOMPARE(gpu.status(), GpuPresenter::Status::Off); // (not asked for any more)
}

// A platform whose default is the GPU (Wayland): wanted when nothing is said, not when the
// environment says cpu; a platform whose default is the CPU only when asked for.
void TestAtramentGpuPresenter::aPlatformWhoseDefaultIsTheGpu()
{
    const GpuPresenter gpuFirst(GpuPresenter::Preference::Gpu);
    const GpuPresenter cpuFirst;
#if defined(ATRAMENT_HAS_WEBGPU)
    QVERIFY(gpuFirst.wanted());
#else
    QVERIFY(!gpuFirst.wanted()); // (no renderer in this build: the CPU's, whatever the default)
#endif
    QVERIFY(!cpuFirst.wanted());
    qputenv("BRULION_ATRAMENT_RENDERER", "cpu");
    QVERIFY(!gpuFirst.wanted());
    QVERIFY(!cpuFirst.wanted());
    qputenv("BRULION_ATRAMENT_RENDERER", "gpu");
#if defined(ATRAMENT_HAS_WEBGPU)
    QVERIFY(gpuFirst.wanted());
    QVERIFY(cpuFirst.wanted());
#endif
}

// The GPU by default where it cannot present (no adapter, a surface it cannot use): Failed, the
// CPU renderer draws every frame — the default never leaves a window without frames.
void TestAtramentGpuPresenter::theGpuByDefaultFallsToTheCpu()
{
    GpuPresenter gpu(GpuPresenter::Preference::Gpu);
    Atlas atlas;
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 10, 10), rgb(0x3366cc)));
    QVERIFY(!gpu.present(NativeSurface{NativeSurface::Canvas{"#c"}}, scene, atlas, 10, 10, white()));
#if defined(ATRAMENT_HAS_WEBGPU)
    QCOMPARE(gpu.status(), GpuPresenter::Status::Failed);
#else
    QCOMPARE(gpu.status(), GpuPresenter::Status::Off);
#endif
    QVERIFY(!gpu.present(NativeSurface{NativeSurface::Canvas{"#c"}}, scene, atlas, 10, 10, white()));
    QCOMPARE(gpu.framesPresented(), 0);
    gpu.reset(); // (a surface gone: the default stays the platform's)
#if defined(ATRAMENT_HAS_WEBGPU)
    QVERIFY(gpu.wanted());
#endif
}

QTEST_GUILESS_MAIN(TestAtramentGpuPresenter)
#include "tst_atrament_gpupresenter.moc"
