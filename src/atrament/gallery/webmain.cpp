// atrament-gallery-web — the gallery in the browser with no Qt at all (docs/ATRAMENT.md "M4, the
// browser"): Atrament's own web platform (src/atrament/web), the CPU renderer into the page's
// canvas, or the GPU's WebGPU renderer in a --webgpu build (gpu/gpupresenter.h). The page
// (index.html beside it) passes `?section=0-3` as `--section n`, `?renderer=cpu|gpu` as
// `--renderer`: BRULION_ATRAMENT_RENDERER, which the GPU presenter reads.
//
// The fonts are the source tree's assets/fonts, preloaded into the program's file system at /fonts.
#include "gallery.h"
#include "standalone.h"
#include "web/webplatform.h"

#include <cstdlib>
#include <cstring>
#include <memory>

using namespace brulion::atrament;

namespace {

// Everything the page shows: alive after main() returns (the browser's loop keeps running).
struct Page {
    std::shared_ptr<web::WebPlatform> platform = std::make_shared<web::WebPlatform>();
    App app{platform, gallery::loadFonts("/fonts")};
    Entity<gallery::Gallery> root = app.newEntity<gallery::Gallery>();
    std::unique_ptr<PlatformWindow> host;
};

} // namespace

int main(int argc, char **argv)
{
    for (int i = 1; i + 1 < argc; ++i)
        if (std::strcmp(argv[i], "--renderer") == 0)
            setenv("BRULION_ATRAMENT_RENDERER", argv[i + 1], 1);
    static Page *page = new Page;
    const int section = gallery::optionValue(argc, argv, "--section", 0);
    page->root.update(page->app, [section](gallery::Gallery &g, Context<gallery::Gallery> &) { g.section = section; });
    page->host = page->platform->openWindow({u"Atrament — galeria", {}});
    page->platform->bridgeAccessibility(page->app.openWindow(*page->host, page->root));
    return 0;
}
