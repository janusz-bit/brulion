#include "frametiming.h"

#include <algorithm>
#include <atomic>
#include <mutex>

namespace brulion::atrament {

namespace {

std::atomic<bool> g_enabled { false };

struct Ring {
    std::mutex mutex;
    std::vector<FrameTiming> frames = std::vector<FrameTiming>(kFrameTimingCapacity);
    std::uint64_t pushed = 0; // frames recorded ever; frame n lives at n % capacity
};

Ring &ring()
{
    static Ring r;
    return r;
}

} // namespace

void setFrameTimingEnabled(bool on)
{
    g_enabled.store(on, std::memory_order_relaxed);
}

bool frameTimingEnabled()
{
    return g_enabled.load(std::memory_order_relaxed);
}

void recordFrameTiming(const FrameTiming &timing)
{
    if (!frameTimingEnabled())
        return;
    Ring &r = ring();
    const std::lock_guard lock(r.mutex);
    r.frames[r.pushed % kFrameTimingCapacity] = timing;
    ++r.pushed;
}

FrameTimingCollector::FrameTimingCollector()
{
    Ring &r = ring();
    const std::lock_guard lock(r.mutex);
    m_cursor = r.pushed;
}

std::vector<FrameTiming> FrameTimingCollector::collectUnseen()
{
    Ring &r = ring();
    const std::lock_guard lock(r.mutex);
    // The oldest frame the ring still holds; older unseen ones were overwritten.
    const std::uint64_t oldest = r.pushed > kFrameTimingCapacity ? r.pushed - kFrameTimingCapacity : 0;
    std::vector<FrameTiming> out;
    for (std::uint64_t n = std::max(m_cursor, oldest); n < r.pushed; ++n)
        out.push_back(r.frames[n % kFrameTimingCapacity]);
    m_cursor = r.pushed;
    return out;
}

} // namespace brulion::atrament
