// atrament-gallery-x11 — the gallery on X11 with no Qt at all (docs/ATRAMENT.md "M4: X11"):
// Atrament's own X11 platform (src/atrament/x11), the CPU renderer's frames put as images.
//
//   atrament-gallery-x11 [--section 0-3] [--quit-after-frames n]
#include "standalone.h"
#include "x11/x11platform.h"

#include <cstdio>

using namespace brulion::atrament;

int main(int argc, char **argv)
{
    auto platform = std::shared_ptr<x11::X11Platform>(x11::X11Platform::connect());
    if (!platform) {
        std::fprintf(stderr, "atrament-gallery-x11: no X server (DISPLAY)\n");
        return 2;
    }
    // (Screen readers read it through AT-SPI where the desktop has an accessibility bus.)
    return gallery::runGallery(platform, argc, argv, BRULION_ATRAMENT_FONTS, [&](PlatformWindow &host, Window &window) {
        platform->exposeAccessibility(host, window, "atrament-gallery-x11");
    });
}
