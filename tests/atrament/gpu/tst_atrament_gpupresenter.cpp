// The platforms' GPU hook (src/atrament/gpu/gpupresenter.h): off unless asked for, the frame on
// the GPU when it can be, the CPU renderer's turn (false) whenever it cannot — and in a build
// without the WebGPU renderer, always the CPU's.

#include "gpu/gpupresenter.h"
#if defined(ATRAMENT_HAS_WEBGPU)
#include "gpu/webgpurenderer.h"
#endif
#include "gpu/unavailablememory.h"
#include "gpucases.h"

#include <QTemporaryDir>
#include <QtTest>

#include <fstream>

using namespace brulion::atrament;
using namespace gpucases;
using namespace Qt::StringLiterals;

class TestAtramentGpuPresenter : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void cleanup()
    {
        qunsetenv("BRULION_ATRAMENT_RENDERER");
        GpuPresenter::setUnavailableMemory({});
    }
    void offUnlessAskedFor();
    void aSurfaceThatCannotPresentLeavesTheCpu();
    void resetTriesAgain();
    void aPlatformWhoseDefaultIsTheGpu();
    void theGpuByDefaultFallsToTheCpu();
    void aGpuThatWouldNotStartIsRememberedForAWeek();
    void aRememberedFailureKeepsTheDefaultOnTheCpu();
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
    // Nothing of WebGPU stays for a window the CPU draws: its instance, adapter and device (3 MB
    // of heap on Mesa's Vulkan) went with the failure.
    QCOMPARE(WebGpuDevice::alive(), 0);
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

// The memory of a GPU that would not start: remembered with its time, forgotten after a week or
// when told; an unreadable file remembers nothing (the GPU is tried again).
void TestAtramentGpuPresenter::aGpuThatWouldNotStartIsRememberedForAWeek()
{
    QTemporaryDir dir;
    const std::filesystem::path path = dir.filePath(u"brulion/atrament-gpu-unavailable"_s).toStdString();
    const GpuUnavailableMemory memory(path);
    const auto now = std::chrono::system_clock::now();
    QVERIFY(!memory.remembered(now));
    memory.remember("no WebGPU adapter: żadnego Vulkana", now);
    QVERIFY(memory.remembered(now));
    QVERIFY(memory.remembered(now + std::chrono::hours(24 * 6)));
    QVERIFY(!memory.remembered(now + std::chrono::hours(24 * 8)));
    QVERIFY(!memory.remembered(now - std::chrono::hours(1))); // (a clock set back: tried again)
    memory.forget();
    QVERIFY(!memory.remembered(now));
    for (const char *junk : {"", "abc\n", "-5\n", "99999999999999999999999\n"}) {
        std::ofstream(path) << junk;
        QVERIFY2(!memory.remembered(now), junk);
    }
}

// With a failure remembered, a platform whose default is the GPU draws on the CPU at once; asked
// for explicitly (=gpu) it tries anyway; the memory touches nothing of a CPU-first platform.
void TestAtramentGpuPresenter::aRememberedFailureKeepsTheDefaultOnTheCpu()
{
    QTemporaryDir dir;
    const std::filesystem::path path = dir.filePath(u"atrament-gpu-unavailable"_s).toStdString();
    GpuUnavailableMemory(path).remember("no WebGPU adapter", std::chrono::system_clock::now());
    GpuPresenter::setUnavailableMemory(path);
    const GpuPresenter gpuFirst(GpuPresenter::Preference::Gpu);
    QVERIFY(!gpuFirst.wanted());
#if defined(ATRAMENT_HAS_WEBGPU)
    qputenv("BRULION_ATRAMENT_RENDERER", "gpu");
    QVERIFY(gpuFirst.wanted());
    qunsetenv("BRULION_ATRAMENT_RENDERER");
    GpuUnavailableMemory(path).forget();
    QVERIFY(gpuFirst.wanted());
#endif
}

QTEST_GUILESS_MAIN(TestAtramentGpuPresenter)
#include "tst_atrament_gpupresenter.moc"
