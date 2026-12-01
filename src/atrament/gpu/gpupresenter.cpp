#include "gpupresenter.h"

#include "gpu/environment.h"
#include "gpu/gpulog.h"
#include "gpu/unavailablememory.h"

#if defined(ATRAMENT_HAS_WEBGPU)
#include "webgpurenderer.h"
#endif
#if defined(ATRAMENT_HAS_WEBGL2)
#include "webgl2renderer.h"
#endif

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <utility>
#include <vector>

namespace brulion::atrament {

namespace {

std::filesystem::path &unavailableMemoryPath()
{
    static std::filesystem::path path;
    return path;
}

// A GPU that would not start remembered (a Gpu default then draws on the CPU at once).
[[maybe_unused]] bool rememberedUnavailable()
{
    const std::filesystem::path &path = unavailableMemoryPath();
    return !path.empty() && GpuUnavailableMemory(path).remembered(std::chrono::system_clock::now());
}

} // namespace

void GpuPresenter::setUnavailableMemory(std::filesystem::path path)
{
    unavailableMemoryPath() = std::move(path);
}

#if defined(ATRAMENT_HAS_WEBGPU)

struct GpuPresenter::State {
    Preference byDefault = Preference::Cpu;
    Status status = Status::Off;
    bool asked = false;
    std::shared_ptr<WebGpuDevice> device;
    std::unique_ptr<WebGpuSurface> surface;
#if defined(ATRAMENT_HAS_WEBGL2)
    // The browser without WebGPU (or ?renderer=webgl2): the canvas's WebGL2 context instead.
    bool webgl2 = false;
    std::unique_ptr<WebGl2Surface> webgl2Surface;
#endif
};

namespace {

void fail(GpuPresenter::State &s, const std::string &why)
{
    s.status = GpuPresenter::Status::Failed;
    // The window's GPU surface goes now: on GL it is an EGL surface on the native window, which
    // keeps the CPU renderer's frames from showing (Android's ANativeWindow_lock drew nothing).
    s.surface.reset();
#if defined(ATRAMENT_HAS_WEBGL2)
    s.webgl2Surface.reset();
#endif
    // And its share of the device: the last window drawing on the CPU lets the instance, the
    // adapter and the device go (megabytes of the driver's heap kept for nothing).
    s.device.reset();
    gpuLog("atrament: the CPU renderer draws (no GPU renderer: " + why + ")");
}

// The process's device: made by the first window that needs it, shared by every window that has
// it (in the browser asynchronously). Only the presenters own it, so it goes with the last of them
// — never in the static destructors at exit, when the Vulkan driver may be unloaded already (a
// SIGTERM'd app crashed in wgpu's wait_for_fence there). A window opened after every other went
// makes it again; a failure is remembered for the process.
struct SharedDevice {
    std::weak_ptr<WebGpuDevice> device;
    std::string error; // (not empty: the device could not be made)
    bool asked = false;
    std::vector<std::weak_ptr<GpuPresenter::State>> waiting;
};

SharedDevice &shared()
{
    static SharedDevice d;
    return d;
}

void deliver(GpuPresenter::State &s, const std::shared_ptr<WebGpuDevice> &device, const std::string &error)
{
#if defined(ATRAMENT_HAS_WEBGL2)
    if (!device) {
        // No WebGPU here: WebGL2 on the same canvas (its context is made at the first present).
        gpuLog("atrament: no WebGPU (" + error + "): the WebGL2 renderer draws");
        s.webgl2 = true;
        s.status = GpuPresenter::Status::Ready;
        return;
    }
#endif
    if (!device)
        return fail(s, error);
    s.device = device;
    s.status = GpuPresenter::Status::Ready;
}

void ask(const std::shared_ptr<GpuPresenter::State> &state)
{
    SharedDevice &d = shared();
    if (!d.error.empty())
        return deliver(*state, nullptr, d.error);
    if (std::shared_ptr<WebGpuDevice> device = d.device.lock())
        return deliver(*state, device, {});
    d.waiting.push_back(state);
    if (d.asked)
        return;
    d.asked = true;
    WebGpuDevice::createAsync([](std::unique_ptr<WebGpuDevice> made, std::string error) {
        SharedDevice &d = shared();
        const std::shared_ptr<WebGpuDevice> device(std::move(made)); // (held while it is handed out)
        d.device = device;
        d.error = device ? std::string() : (error.empty() ? std::string("no WebGPU device") : std::move(error));
        d.asked = false;
        if (const std::filesystem::path &path = unavailableMemoryPath(); !path.empty()) {
            const GpuUnavailableMemory memory(path);
            if (device)
                memory.forget();
            else
                memory.remember(d.error, std::chrono::system_clock::now());
        }
        for (const auto &w : std::exchange(d.waiting, {}))
            if (auto s = w.lock())
                deliver(*s, device, d.error);
    });
}

} // namespace

// Asked for: BRULION_ATRAMENT_RENDERER=gpu; on Android (no environment for an app) the system
// property debug.atrament.renderer=gpu (`adb shell setprop debug.atrament.renderer gpu`; both
// through gpu/environment.h's setting); in the
// browser a build with the renderer wants it unless the environment says cpu (the page's
// ?renderer=cpu|gpu, given to Emscripten's ENV).
bool GpuPresenter::requested(Preference byDefault)
{
    const std::optional<std::string> renderer = setting("BRULION_ATRAMENT_RENDERER", "debug.atrament.renderer");
#if defined(__EMSCRIPTEN__)
    byDefault = Preference::Gpu; // (the browser's GPU build: ?renderer=cpu for the CPU's frames)
#endif
    if (renderer == "cpu")
        return false;
    if (renderer == "gpu" || renderer == "webgl2")
        return true;
    return byDefault == Preference::Gpu && !rememberedUnavailable();
}

#if defined(ATRAMENT_HAS_WEBGL2)
namespace {

// ?renderer=webgl2: WebGL2 even where WebGPU is (tests, measurements).
bool webgl2Asked()
{
    return setting("BRULION_ATRAMENT_RENDERER", "debug.atrament.renderer") == "webgl2";
}

// A frame through the canvas's WebGL2 context, made at the first one.
bool presentWithWebGl2(GpuPresenter::State &s, const NativeSurface &native, const Scene &scene, Atlas &atlas, int width,
                       int height, Color clear)
{
    if (!s.webgl2Surface) {
        const auto *canvas = std::get_if<NativeSurface::Canvas>(&native.handle);
        std::string error = "WebGL2 draws only into a canvas";
        if (canvas)
            s.webgl2Surface = WebGl2Surface::create(canvas->selector, &error);
        if (!s.webgl2Surface) {
            fail(s, error);
            return false;
        }
    }
    return s.webgl2Surface->present(scene, atlas, width, height, clear);
}

} // namespace
#endif

namespace {

// The first present: not asked for (Off); the device asked for (Pending, or at once Ready where
// the device is made synchronously); ?renderer=webgl2: WebGL2 at once.
void start(const std::shared_ptr<GpuPresenter::State> &state)
{
    GpuPresenter::State &s = *state;
    s.asked = true;
    if (!GpuPresenter::requested(s.byDefault))
        return;
#if defined(ATRAMENT_HAS_WEBGL2)
    if (webgl2Asked()) {
        s.webgl2 = true;
        s.status = GpuPresenter::Status::Ready;
        return;
    }
#endif
    s.status = GpuPresenter::Status::Pending;
    ask(state);
}

// A frame through the window's WebGPU surface, made at the first one.
bool presentWithWebGpu(GpuPresenter::State &s, const NativeSurface &native, const Scene &scene, Atlas &atlas, int width,
                       int height, Color clear)
{
    if (!s.surface) {
        std::string error;
        s.surface = WebGpuSurface::create(*s.device, native, &error);
        if (!s.surface) {
            fail(s, error);
            return false;
        }
    }
    // (Outdated or lost: configured again at the next frame; the CPU draws this one.)
    if (s.surface->present(scene, atlas, width, height, clear))
        return true;
    if (!s.surface->renderer().isValid())
        fail(s, "the GPU rejected a frame"); // (for good: the CPU renderer's frames from now on)
    return false;
}

} // namespace

bool GpuPresenter::present(const NativeSurface &native, const Scene &scene, Atlas &atlas, int width, int height,
                           Color clear)
{
    State &s = *m_state;
    if (!s.asked)
        start(m_state);
    if (s.status != Status::Ready)
        return false;
#if defined(ATRAMENT_HAS_WEBGL2)
    const bool drawn = s.webgl2 ? presentWithWebGl2(s, native, scene, atlas, width, height, clear)
                                : presentWithWebGpu(s, native, scene, atlas, width, height, clear);
#else
    const bool drawn = presentWithWebGpu(s, native, scene, atlas, width, height, clear);
#endif
    if (drawn)
        ++m_frames;
    return drawn;
}

#else

struct GpuPresenter::State {
    Preference byDefault = Preference::Cpu;
    Status status = Status::Off;
};

bool GpuPresenter::requested(Preference)
{
    return false;
}

bool GpuPresenter::present(const NativeSurface &, const Scene &, Atlas &, int, int, Color)
{
    return false;
}

#endif

GpuPresenter::GpuPresenter(Preference byDefault) : m_state(std::make_shared<State>())
{
    m_state->byDefault = byDefault;
}

bool GpuPresenter::wanted() const
{
    return requested(m_state->byDefault);
}

GpuPresenter::~GpuPresenter() = default;

GpuPresenter::Status GpuPresenter::status() const
{
    return m_state->status;
}

void GpuPresenter::reset()
{
    const Preference byDefault = m_state->byDefault;
    m_state = std::make_shared<State>();
    m_state->byDefault = byDefault;
}

} // namespace brulion::atrament
