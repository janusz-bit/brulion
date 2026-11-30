#include "unavailablememory.h"

#include <fstream>
#include <system_error>

namespace brulion::atrament {

namespace {

long long secondsOf(std::chrono::system_clock::time_point t)
{
    return std::chrono::duration_cast<std::chrono::seconds>(t.time_since_epoch()).count();
}

} // namespace

bool GpuUnavailableMemory::remembered(std::chrono::system_clock::time_point now) const
{
    std::ifstream in(m_path);
    long long at = 0;
    if (!(in >> at) || at <= 0)
        return false;
    const long long age = secondsOf(now) - at;
    return age >= 0 && age <= std::chrono::duration_cast<std::chrono::seconds>(kKept).count();
}

void GpuUnavailableMemory::remember(const std::string &why, std::chrono::system_clock::time_point now) const
{
    std::error_code ignored;
    if (m_path.has_parent_path())
        std::filesystem::create_directories(m_path.parent_path(), ignored);
    std::ofstream(m_path) << secondsOf(now) << '\n' << why << '\n';
}

void GpuUnavailableMemory::forget() const
{
    std::error_code ignored;
    std::filesystem::remove(m_path, ignored);
}

} // namespace brulion::atrament
