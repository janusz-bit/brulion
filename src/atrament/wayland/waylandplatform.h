#pragma once
// Atrament's own Wayland platform (docs/ATRAMENT.md "M4, step 1"): windows as xdg-shell toplevels
// drawn by the CPU renderer into wl_shm buffers, the pointer and the keyboard (xkbcommon), the
// loop's tasks and timers — no Qt. `connect()` gives null without a compositor.
//
//   auto platform = std::shared_ptr<WaylandPlatform>(WaylandPlatform::connect());
//   App app(platform, fonts);
//   auto host = platform->openWindow({u"Galeria", {1100, 800}});
//   app.openWindow(*host, root);
//   return platform->run(); // until the last window is closed
#include "ui/platform.h"

#include <chrono>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <string>

namespace brulion::atrament::wayland {

class WaylandWindow;

class WaylandPlatform final : public Platform {
public:
    // The compositor's display (`name`; null: WAYLAND_DISPLAY), its globals bound; null when there
    // is none or it lacks wl_compositor, wl_shm or xdg_wm_base.
    static std::unique_ptr<WaylandPlatform> connect(const char *name = nullptr);
    ~WaylandPlatform() override;
    WaylandPlatform(const WaylandPlatform &) = delete;
    WaylandPlatform &operator=(const WaylandPlatform &) = delete;

    std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &options) override;
    void post(std::function<void()> task) override;
    TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) override;
    void cancel(TimerId timer) override;
    std::chrono::steady_clock::time_point now() const override { return std::chrono::steady_clock::now(); }
    // The seat's selection (wl_data_device; the process's own without a seat).
    void writeClipboard(std::u16string_view text) override;
    std::optional<std::u16string> readClipboard() override;

    // The loop: the compositor's events, posted tasks and due timers, until every window opened is
    // closed (its exit code: 0) or the connection is lost (1).
    int run();
    // The loop until `done()` holds (checked after each round) or `timeout` passes; false: it did
    // not hold in time, or the connection was lost.
    bool runUntil(const std::function<bool()> &done, std::chrono::milliseconds timeout);

    // For tests: frames presented by every window, the last buffer committed (ARGB8888) and its
    // stride in bytes.
    int framesPresented() const { return m_frames; }
    const std::uint32_t *lastBuffer() const { return m_lastBuffer; }
    int lastBufferStride() const { return m_lastStride; }
    int buffersMade() const { return m_buffersMade; }
    // Frames presented through the GPU renderer (BRULION_ATRAMENT_RENDERER=gpu, where the build has
    // the WebGPU renderer and an adapter presents to this compositor; the others: the CPU's).
    int gpuFramesPresented() const { return m_gpuFrames; }
    // The pointer's cursor last set over a window of ours (a cursor-shape-v1 shape, 0: hidden;
    // nullopt: none yet), and whether the compositor takes shapes by name.
    std::optional<std::uint32_t> cursorShape() const;
    bool hasCursorShapes() const;
    // Whether the input method (text-input-v3) is enabled for a focused field now.
    bool inputMethodEnabled() const;

    struct Globals;

private:
    friend class WaylandWindow;
    WaylandPlatform();
    bool round(std::chrono::milliseconds wait);
    void readEvents(short revents);
    void runDue();
    std::chrono::milliseconds untilNextTimer(std::chrono::milliseconds most) const;

    std::unique_ptr<Globals> m_globals;
    int m_frames = 0;
    const std::uint32_t *m_lastBuffer = nullptr;
    int m_lastStride = 0;
    int m_buffersMade = 0;
    int m_gpuFrames = 0;
};

} // namespace brulion::atrament::wayland
