#pragma once

// The GPU renderer's few lines for whoever runs the program: stderr, and on Android, where an app's
// stderr goes nowhere, logcat (tag "atrament").

#include <cstdio>
#include <string>

#if defined(__ANDROID__)
#include <android/log.h>
#endif

namespace brulion::atrament {

inline void gpuLog(const std::string &line)
{
    std::fprintf(stderr, "%s\n", line.c_str());
#if defined(__ANDROID__)
    __android_log_write(ANDROID_LOG_WARN, "atrament", line.c_str());
#endif
}

} // namespace brulion::atrament
