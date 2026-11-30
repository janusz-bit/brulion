#pragma once

// Atrament's GPU renderer on WebGL2 (docs/ATRAMENT.md "The GPU renderer"): the browsers without
// WebGPU. The same GpuFrame as the WebGPU and QRhi renderers (gpu/gpuframe.h) — one instanced draw
// per batch, painter's order, premultiplied source-over on sRGB components as the CPU renderer —
// with shaders/atrament.glsl, atrament.wgsl's port to GLSL ES 3.00.
//
// Written against OpenGL ES 3.0, which WebGL2 is: Emscripten maps it to the canvas's WebGL2
// context; natively the same code runs on any GLES 3 context (the tests: Mesa through EGL, no
// browser needed).
//
//   WebGl2Renderer   draws GpuFrames into the bound framebuffer of the current context; mirrors
//                    the atlases' pages and the pictures as textures (what changed since its last
//                    copy)
//   WebGl2Surface    an HTML canvas's WebGL2 context (the browser only): present(scene) builds the
//                    frame and draws it (the browser shows it when the task returns)
//   renderToPixels   the frame drawn into an offscreen framebuffer and read back (tests)
//
// Threads: the context's (the UI thread). GL's names stay inside the .cpp.

#include "base/color.h"
#include "gpu/gpuframe.h"

#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <vector>

namespace brulion::atrament {

class Scene;

class WebGl2Renderer {
public:
    // On the current context (GLES 3.0 / WebGL2).
    WebGl2Renderer();
    ~WebGl2Renderer();
    WebGl2Renderer(const WebGl2Renderer &) = delete;
    WebGl2Renderer &operator=(const WebGl2Renderer &) = delete;

    // False when a shader did not build (the caller draws with the CPU renderer); why in error().
    bool isValid() const;
    std::string error() const;

    // Copies what changed in the atlases since this renderer's last copy (and marks their pages
    // clean), then draws `frame` into framebuffer `framebuffer` (0: the canvas / default one) over
    // frame.width × frame.height, cleared to `clear` first; every colour × `opacity`.
    void render(const GpuFrame &frame, Atlas &atlas, Atlas &pathAtlas, unsigned framebuffer, Color clear,
                float opacity = 1);

    struct Stats {
        std::size_t batches = 0; // draw calls of the last render()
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

// `frame` drawn offscreen (RGBA8, premultiplied, rows from the top, as RasterTarget) on the current
// context and read back: nullopt when it could not be.
std::optional<std::vector<Pixel>> renderToPixels(WebGl2Renderer &renderer, const GpuFrame &frame, Atlas &atlas,
                                                 Atlas &pathAtlas, Color clear, float opacity = 1);

#if defined(__EMSCRIPTEN__)
class WebGl2Surface {
public:
    // A WebGL2 context on the canvas `selector` (e.g. "#atrament"); nullptr with the reason in
    // `error` when the browser has none (or the canvas has another kind of context).
    static std::unique_ptr<WebGl2Surface> create(const std::string &selector, std::string *error = nullptr);
    ~WebGl2Surface();
    WebGl2Surface(const WebGl2Surface &) = delete;
    WebGl2Surface &operator=(const WebGl2Surface &) = delete;

    // The scene for a canvas of `width` × `height` device pixels: built, drawn; false when the
    // context is lost (the caller draws with the CPU renderer).
    bool present(const Scene &scene, Atlas &atlas, int width, int height, Color clear);

    WebGl2Renderer &renderer() { return *m_renderer; }

private:
    WebGl2Surface() = default;
    std::string m_selector;
    std::uintptr_t m_context = 0; // EMSCRIPTEN_WEBGL_CONTEXT_HANDLE
    std::unique_ptr<WebGl2Renderer> m_renderer;
    GpuFrameBuilder m_builder;
    int m_width = 0;
    int m_height = 0;
};
#endif

} // namespace brulion::atrament
