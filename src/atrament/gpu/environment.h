#pragma once

// The renderer's switches (BRULION_ATRAMENT_RENDERER, BRULION_WEBGPU_BACKEND): an environment
// variable's value (nullopt: unset) — std::getenv without MSVC's C4996, which wants _dupenv_s
// there — or, on Android, where an app gets no environment, a system property first
// (`adb shell setprop debug.atrament.renderer gpu`).

#include <cstdlib>
#include <optional>
#include <string>

#if defined(__ANDROID__)
#include <sys/system_properties.h>
#endif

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

// `androidProperty`'s value where it is set (Android), else the environment's `variable`.
inline std::optional<std::string> setting(const char *variable, [[maybe_unused]] const char *androidProperty)
{
#if defined(__ANDROID__)
    char value[PROP_VALUE_MAX] = {};
    if (__system_property_get(androidProperty, value) > 0)
        return std::string(value);
#endif
    return environmentValue(variable);
}

} // namespace brulion::atrament
