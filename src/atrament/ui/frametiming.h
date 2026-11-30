#pragma once

// Atrament's frame profiler, after GPUI's (crates/gpui/src/profiler.rs: FrameTiming,
// FrameTimingCollector): while tracing is on, every frame a window draws is recorded — when it
// started, when its layout, prepaint and paint ended, its present's start and end — into a ring
// of the latest kFrameTimingCapacity frames, which any number of collectors read without a hook
// in the code they measure (a benchmark, a debug overlay). Off, a frame costs one relaxed load.
// Frames are drawn on the UI thread; collectors may read from any.

#include <chrono>
#include <cstddef>
#include <cstdint>
#include <vector>

namespace brulion::atrament {

class Window;

struct FrameTiming {
    using Clock = std::chrono::steady_clock;
    const Window *window = nullptr; // (an identity only: it may be gone when read)
    std::uint64_t frame = 0;        // the window's frame count
    Clock::time_point start;        // the draw began
    Clock::time_point laidOut;      // the views rendered and the layout computed
    Clock::time_point prepainted;   // bounds, hitboxes, text at its width
    Clock::time_point painted;      // the scene complete
    Clock::time_point presentStart; // the platform's present (a renderer: raster or GPU submission)
    Clock::time_point presentEnd;
    std::size_t primitives = 0;
};

inline constexpr std::size_t kFrameTimingCapacity = 256;

void setFrameTimingEnabled(bool on);
bool frameTimingEnabled();
// (Window::draw's: records a frame while tracing is on.)
void recordFrameTiming(const FrameTiming &timing);

// Reads the frames recorded after it was made, each once.
class FrameTimingCollector {
public:
    FrameTimingCollector();
    // The frames recorded since the last call (or since it was made) that the ring still holds.
    std::vector<FrameTiming> collectUnseen();

private:
    std::uint64_t m_cursor = 0;
};

} // namespace brulion::atrament
