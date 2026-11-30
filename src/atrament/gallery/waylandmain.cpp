// atrament-gallery-wayland — the gallery on Wayland with no Qt at all (docs/ATRAMENT.md "M4, step
// 1"): Atrament's own platform (src/atrament/wayland), the CPU renderer into wl_shm buffers.
//
//   atrament-gallery-wayland [--section 0-3] [--quit-after-frames n]
#include "standalone.h"
#include "wayland/waylandplatform.h"

#include <cstdio>

using namespace brulion::atrament;

int main(int argc, char **argv)
{
    auto platform = std::shared_ptr<wayland::WaylandPlatform>(wayland::WaylandPlatform::connect());
    if (!platform) {
        std::fprintf(stderr, "atrament-gallery-wayland: no Wayland compositor (WAYLAND_DISPLAY)\n");
        return 2;
    }
    // (Screen readers read it through AT-SPI where the desktop has an accessibility bus.)
    return gallery::runGallery(platform, argc, argv, BRULION_ATRAMENT_FONTS, [&](PlatformWindow &host, Window &window) {
        platform->exposeAccessibility(host, window, "atrament-gallery-wayland");
    });
}
