#pragma once

// A GPU that would not start (no adapter, no device: a machine without Vulkan), remembered in a
// file of the platform's cache, so a platform whose default is the GPU does not try again at every
// start: for a week the CPU renderer draws at once (docs/ATRAMENT.md "M5: when the GPU renderer
// can be the default"). The file holds the time (seconds since the epoch) and the reason.

#include <chrono>
#include <filesystem>
#include <string>

namespace brulion::atrament {

class GpuUnavailableMemory {
public:
    static constexpr std::chrono::hours kKept{24 * 7};

    explicit GpuUnavailableMemory(std::filesystem::path path) : m_path(std::move(path)) { }

    // A failure remembered at most kKept before `now` (a time after `now`, an unreadable file:
    // none).
    bool remembered(std::chrono::system_clock::time_point now) const;
    // Writes the failure (its directory made); a file that cannot be written remembers nothing.
    void remember(const std::string &why, std::chrono::system_clock::time_point now) const;
    void forget() const;

private:
    std::filesystem::path m_path;
};

} // namespace brulion::atrament
