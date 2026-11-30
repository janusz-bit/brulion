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

QTEST_GUILESS_MAIN(TestAtramentGpuPresenter)
#include "tst_atrament_gpupresenter.moc"
