#pragma once

// An environment variable's value (nullopt: unset) — std::getenv without MSVC's C4996, which wants
// _dupenv_s there. The renderer's switches (BRULION_ATRAMENT_RENDERER, BRULION_WEBGPU_BACKEND).

#include <cstdlib>
#include <optional>
#include <string>

namespace brulion::atrament {

inline std::optional<std::string> environmentValue(const char *name)
{
#if defined(_MSC_VER)
    char *value = nullptr;
    std::size_t size = 0;
    if (_dupenv_s(&value, &size, name) != 0 || !value)
        return std::nullopt;
    std::string result(value);
    std::free(value);
    return result;
#else
    const char *value = std::getenv(name);
    return value ? std::optional<std::string>(value) : std::nullopt;
#endif
}

} // namespace brulion::atrament
