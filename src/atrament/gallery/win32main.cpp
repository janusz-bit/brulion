// atrament-gallery-win32 — the gallery on Windows with no Qt at all (docs/ATRAMENT.md "M4, Win32"):
// Atrament's own platform (src/atrament/win32), the CPU renderer into a DIB, UI Automation.
//
//   atrament-gallery-win32 [--section 0-3] [--quit-after-frames n]
#include "standalone.h"
#include "win32/win32accessibility.h"
#include "win32/win32platform.h"

#include <cstdio>

using namespace brulion::atrament;

int main(int argc, char **argv)
{
    auto platform = std::shared_ptr<win32::Win32Platform>(win32::Win32Platform::create());
    if (!platform) {
        std::fprintf(stderr, "atrament-gallery-win32: no window class\n");
        return 2;
    }
    // (Screen readers read the gallery through UI Automation.)
    return gallery::runGallery(platform, argc, argv, BRULION_ATRAMENT_FONTS,
                               [](PlatformWindow &host, Window &window) { win32::exposeToUiAutomation(host, window); });
}
