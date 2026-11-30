#pragma once

// The one hook every own platform (Wayland, Win32, Android, the web) draws through the GPU with
// (docs/ATRAMENT.md "The standalone GPU renderer"): a window keeps a GpuPresenter for its native
// surface and calls present() from its PlatformWindow::present; false means "draw this frame with
// the CPU renderer" — no GPU renderer in this build, not asked for, no adapter, a surface that
// cannot present. So a platform needs no #ifdef and no fallback logic of its own:
//
//   void MyWindow::present(const Scene &scene, Atlas &atlas)
//   {
//       if (m_gpu.present(NativeSurface{NativeSurface::Android{m_surface}}, scene, atlas, w, h, white()))
//           return;
//       … the CPU renderer, as before
//   }
//
// Asked for by BRULION_ATRAMENT_RENDERER=gpu, on Android the system property
// debug.atrament.renderer=gpu, in the browser by a build with the renderer unless the page's
// environment says BRULION_ATRAMENT_RENDERER=cpu (until the GPU renderer is the default). One WebGPU
// device per process, made by the first window that needs it; each window's surface is made at
// its first present and again when its native surface changes (Android's surfaceDestroyed /
// surfaceCreated: call reset()). In the browser a canvas without WebGPU (no navigator.gpu, no
// adapter) gets the WebGL2 renderer (gpu/webgl2renderer.h) instead: still Pending until the
// WebGPU answer came, then Ready; BRULION_ATRAMENT_RENDERER=webgl2 (?renderer=webgl2) takes WebGL2
// at once.

#include "base/color.h"
#include "scene/atlas.h"
#include "scene/scene.h"

#include <filesystem>
#include <memory>
#include <string>
#include <variant>

namespace brulion::atrament {

// A window's native handles, as a platform knows them.
struct NativeSurface {
    struct Wayland {
        void *display = nullptr; // wl_display *
        void *surface = nullptr; // wl_surface *
    };
    struct Win32 {
        void *hinstance = nullptr;
        void *hwnd = nullptr;
    };
    struct Android {
        void *window = nullptr; // ANativeWindow *
    };
    struct Canvas {
        std::string selector; // an HTML canvas, e.g. "#canvas"
    };
    std::variant<Wayland, Win32, Android, Canvas> handle;
};

class GpuPresenter {
public:
    // What a platform draws with when nothing is asked for: the CPU renderer (Win32 and Android
    // today) or the GPU, the CPU renderer behind it when the GPU cannot present (Wayland; the
    // browser's GPU build whatever is passed).
    enum class Preference { Cpu, Gpu };

    explicit GpuPresenter(Preference byDefault = Preference::Cpu);
    ~GpuPresenter();
    GpuPresenter(const GpuPresenter &) = delete;
    GpuPresenter &operator=(const GpuPresenter &) = delete;

    // Whether the GPU renderer is wanted and built in: BRULION_ATRAMENT_RENDERER=gpu (Android:
    // debug.atrament.renderer), or nothing said (=cpu: never) where the default is the GPU.
    static bool requested(Preference byDefault = Preference::Cpu);
    // requested() with this presenter's default (a platform asks for frame callbacks with it).
    bool wanted() const;

    // Where the process remembers a GPU that would not start (gpu/unavailablememory.h: a file in
    // the platform's cache; empty: nothing remembered). With it, a Gpu default within a week of a
    // failure draws on the CPU at once; a device made forgets it.
    static void setUnavailableMemory(std::filesystem::path path);

    // Off: not asked for (or not built in); Pending: the device is being requested (in the
    // browser its promises are in flight — draw nothing into a canvas the GPU will take);
    // Ready: frames go to the GPU; Failed: the CPU renderer draws for good (until reset()).
    enum class Status { Off, Pending, Ready, Failed };
    Status status() const;

    // `scene` drawn on the GPU into `native` at `width` × `height` device pixels and presented;
    // false: the caller draws this frame with the CPU renderer. Tries once per surface: a failure
    // (said once on stderr) leaves the CPU renderer drawing until reset().
    bool present(const NativeSurface &native, const Scene &scene, Atlas &atlas, int width, int height, Color clear);
    // The native surface is gone or changed: the next present makes a new one.
    void reset();
    // Frames this presenter drew on the GPU.
    int framesPresented() const { return m_frames; }

    struct State; // (shared with the device's asynchronous arrival)

private:
    std::shared_ptr<State> m_state;
    int m_frames = 0;
};

} // namespace brulion::atrament
