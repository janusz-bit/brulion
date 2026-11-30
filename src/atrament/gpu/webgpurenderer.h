#pragma once

// Atrament's standalone GPU renderer on WebGPU (docs/ATRAMENT.md "The GPU renderer"): the same
// GpuFrame as the Qt host's QRhi renderer (gpu/gpuframe.h) — one instanced draw per batch,
// painter's order, premultiplied source-over on sRGB components as the CPU renderer — through the
// standard webgpu.h, so one renderer serves every platform: natively over wgpu-native or Dawn
// (Vulkan, D3D12, Metal), in the browser over the browser's WebGPU (Emscripten's emdawnwebgpu).
//
//   WebGpuDevice     the instance, adapter, device and queue (one per process)
//   WebGpuRenderer   draws GpuFrames into a texture view; mirrors the atlases' pages and the
//                    pictures as textures (what changed since its last copy)
//   WebGpuSurface    a platform window's surface (Wayland, Win32, Android, an HTML canvas):
//                    present(scene) builds the frame, draws and presents it
//   renderToPixels   the frame drawn into an offscreen texture and read back (tests, screenshots)
//
// Threads: everything on the thread that made the device (the UI thread: Atrament draws where it
// lays out). webgpu.h's handles stay inside the .cpp: platforms only pass their native handles.

#include "base/color.h"
#include "gpu/gpuframe.h"

#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <variant>
#include <vector>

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

class WebGpuDevice {
public:
    // The default adapter (high performance) and a device on it; nullopt-like nullptr with the
    // reason in `error` when there is none (no GPU, no driver, no Vulkan loader).
    static std::unique_ptr<WebGpuDevice> create(std::string *error = nullptr);
    ~WebGpuDevice();
    WebGpuDevice(const WebGpuDevice &) = delete;
    WebGpuDevice &operator=(const WebGpuDevice &) = delete;

    std::string adapterName() const { return m_adapterName; }
    std::string backendName() const { return m_backendName; }

    struct Handles;
    Handles &handles() { return *m_handles; }

private:
    WebGpuDevice();
    std::unique_ptr<Handles> m_handles;
    std::string m_adapterName;
    std::string m_backendName;
};

class WebGpuRenderer {
public:
    // Draws into targets of `format` (a WGPUTextureFormat; 0: RGBA8Unorm).
    explicit WebGpuRenderer(WebGpuDevice &device, std::uint32_t format = 0);
    ~WebGpuRenderer();
    WebGpuRenderer(const WebGpuRenderer &) = delete;
    WebGpuRenderer &operator=(const WebGpuRenderer &) = delete;

    // False when a pipeline did not build (the caller draws with the CPU renderer).
    bool isValid() const;

    // Copies what changed in the atlases since this renderer's last copy (and marks their pages
    // clean), then records and submits `frame` into `targetView` (a WGPUTextureView of the
    // renderer's format), cleared to `clear` first; every colour × `opacity`.
    void render(const GpuFrame &frame, Atlas &atlas, Atlas &pathAtlas, void *targetView, Color clear,
                float opacity = 1);

    struct Stats {
        std::size_t batches = 0;       // draw calls of the last render()
        std::size_t instances = 0;
        std::size_t uploadedBytes = 0; // texture bytes the last render() uploaded
        std::size_t textures = 0;      // atlas pages and pictures mirrored
    };
    const Stats &stats() const { return m_stats; }

    struct State;

private:
    std::unique_ptr<State> m_state;
    Stats m_stats;
};

// `frame` drawn offscreen (RGBA8, premultiplied, as RasterTarget) and read back: nullopt when the
// GPU failed. Waits for the GPU (not in the browser's main loop).
std::optional<std::vector<Pixel>> renderToPixels(WebGpuDevice &device, WebGpuRenderer &renderer,
                                                 const GpuFrame &frame, Atlas &atlas, Atlas &pathAtlas,
                                                 Color clear, float opacity = 1);

class WebGpuSurface {
public:
    // A surface on `native`; nullptr when the device cannot present to it.
    static std::unique_ptr<WebGpuSurface> create(WebGpuDevice &device, const NativeSurface &native,
                                                 std::string *error = nullptr);
    ~WebGpuSurface();
    WebGpuSurface(const WebGpuSurface &) = delete;
    WebGpuSurface &operator=(const WebGpuSurface &) = delete;

    // The scene for a window of `width` × `height` device pixels: built (GpuFrameBuilder), drawn
    // and presented. False when the surface could not give a texture (lost, outdated: the caller
    // asks for another frame).
    bool present(const Scene &scene, Atlas &atlas, int width, int height, Color clear);

    GpuFrameBuilder &builder() { return m_builder; }
    WebGpuRenderer &renderer() { return *m_renderer; }

    struct Handles;

private:
    WebGpuSurface(WebGpuDevice &device);
    WebGpuDevice &m_device;
    std::unique_ptr<Handles> m_handles;
    std::unique_ptr<WebGpuRenderer> m_renderer;
    GpuFrameBuilder m_builder;
    int m_width = 0;
    int m_height = 0;
};

} // namespace brulion::atrament
