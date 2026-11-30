#include "gpupresenter.h"

#if defined(ATRAMENT_HAS_WEBGPU)
#include "webgpurenderer.h"
#endif
#if defined(ATRAMENT_HAS_WEBGL2)
#include "webgl2renderer.h"
#endif

#if defined(__ANDROID__)
#include <sys/system_properties.h>
#endif

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <utility>
#include <vector>

namespace brulion::atrament {

#if defined(ATRAMENT_HAS_WEBGPU)

struct GpuPresenter::State {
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
    std::fprintf(stderr, "atrament: the CPU renderer draws (no GPU renderer: %s)\n", why.c_str());
}

// The process's device, made once (the first window that needs it asks, every window waiting
// gets it): in the browser asynchronously.
struct SharedDevice {
    std::shared_ptr<WebGpuDevice> device;
    std::string error;
    bool asked = false;
    bool done = false;
    std::vector<std::weak_ptr<GpuPresenter::State>> waiting;
};

SharedDevice &shared()
{
    static SharedDevice d;
    return d;
}

void deliver(GpuPresenter::State &s, const SharedDevice &d)
{
#if defined(ATRAMENT_HAS_WEBGL2)
    if (!d.device) {
        // No WebGPU here: WebGL2 on the same canvas (its context is made at the first present).
        std::fprintf(stderr, "atrament: no WebGPU (%s): the WebGL2 renderer draws\n", d.error.c_str());
        s.webgl2 = true;
        s.status = GpuPresenter::Status::Ready;
        return;
    }
#endif
    if (!d.device)
        return fail(s, d.error);
    s.device = d.device;
    s.status = GpuPresenter::Status::Ready;
}

void ask(const std::shared_ptr<GpuPresenter::State> &state)
{
    SharedDevice &d = shared();
    if (d.done)
        return deliver(*state, d);
    d.waiting.push_back(state);
    if (d.asked)
        return;
    d.asked = true;
    WebGpuDevice::createAsync([](std::unique_ptr<WebGpuDevice> device, std::string error) {
        SharedDevice &d = shared();
        d.device = std::move(device);
        d.error = std::move(error);
        d.done = true;
        for (const auto &w : std::exchange(d.waiting, {}))
            if (auto s = w.lock())
                deliver(*s, d);
    });
}

} // namespace

// Asked for: BRULION_ATRAMENT_RENDERER=gpu; on Android (no environment for an app) the system
// property debug.atrament.renderer=gpu (`adb shell setprop debug.atrament.renderer gpu`); in the
// browser a build with the renderer wants it unless the environment says cpu (the page's
// ?renderer=cpu|gpu, given to Emscripten's ENV).
bool GpuPresenter::requested()
{
#if defined(__ANDROID__)
    char value[PROP_VALUE_MAX] = {};
    if (__system_property_get("debug.atrament.renderer", value) > 0)
        return std::strcmp(value, "gpu") == 0;
#endif
    const char *renderer = std::getenv("BRULION_ATRAMENT_RENDERER");
#if defined(__EMSCRIPTEN__)
    return !renderer || std::strcmp(renderer, "cpu") != 0;
#else
    return renderer && std::strcmp(renderer, "gpu") == 0;
#endif
}

#if defined(ATRAMENT_HAS_WEBGL2)
namespace {

// ?renderer=webgl2: WebGL2 even where WebGPU is (tests, measurements).
bool webgl2Asked()
{
    const char *renderer = std::getenv("BRULION_ATRAMENT_RENDERER");
    return renderer && std::strcmp(renderer, "webgl2") == 0;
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
    if (!GpuPresenter::requested())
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
    return s.surface->present(scene, atlas, width, height, clear);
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
    Status status = Status::Off;
};

bool GpuPresenter::requested()
{
    return false;
}

bool GpuPresenter::present(const NativeSurface &, const Scene &, Atlas &, int, int, Color)
{
    return false;
}

#endif

GpuPresenter::GpuPresenter() : m_state(std::make_shared<State>()) { }

GpuPresenter::~GpuPresenter() = default;

GpuPresenter::Status GpuPresenter::status() const
{
    return m_state->status;
}

void GpuPresenter::reset()
{
    m_state = std::make_shared<State>();
}

} // namespace brulion::atrament
