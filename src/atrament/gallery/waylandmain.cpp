// atrament-gallery-wayland — the gallery on Wayland with no Qt at all (docs/ATRAMENT.md "M4, step
// 1"): Atrament's own platform (src/atrament/wayland), the CPU renderer into wl_shm buffers.
//
//   atrament-gallery-wayland [--section 0-3] [--quit-after-frames n]
//
// The fonts come from the source tree's assets/fonts (a developer tool, not installed), or from
// the folder in BRULION_ATRAMENT_FONTS.
#include "gallery.h"
#include "wayland/waylandplatform.h"

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <string>

using namespace brulion::atrament;

namespace {

bool isFont(const std::filesystem::directory_entry &entry)
{
    const std::string ext = entry.path().extension().string();
    return entry.is_regular_file() && (ext == ".ttf" || ext == ".otf");
}

void addFontsIn(FontCollection &fonts, const std::filesystem::path &dir)
{
    std::error_code error;
    for (const auto &entry : std::filesystem::directory_iterator(dir, error))
        if (isFont(entry))
            fonts.addFontFile(entry.path().string());
}

std::shared_ptr<FontCollection> loadFonts()
{
    const char *env = std::getenv("BRULION_ATRAMENT_FONTS");
    const std::filesystem::path root = env && *env ? env : BRULION_ATRAMENT_FONTS;
    auto fonts = std::make_shared<FontCollection>();
    addFontsIn(*fonts, root / "ui");
    addFontsIn(*fonts, root);
    fonts->setFallbackFamilies({u"Brulion Emoji", u"Brulion Math", u"Brulion Inter"});
    return fonts;
}

int optionValue(int argc, char **argv, const char *name, int fallback)
{
    for (int i = 1; i + 1 < argc; ++i)
        if (std::strcmp(argv[i], name) == 0)
            return std::atoi(argv[i + 1]);
    return fallback;
}

} // namespace

int main(int argc, char **argv)
{
    auto platform = std::shared_ptr<wayland::WaylandPlatform>(wayland::WaylandPlatform::connect());
    if (!platform) {
        std::fprintf(stderr, "atrament-gallery-wayland: no Wayland compositor (WAYLAND_DISPLAY)\n");
        return 2;
    }
    App app(platform, loadFonts());
    Entity<gallery::Gallery> root = app.newEntity<gallery::Gallery>();
    const int section = optionValue(argc, argv, "--section", 0);
    root.update(app, [section](gallery::Gallery &g, Context<gallery::Gallery> &) { g.section = section; });
    std::unique_ptr<PlatformWindow> host = platform->openWindow({u"Atrament — galeria", {1100, 800}});
    app.openWindow(*host, root);
    if (const int frames = optionValue(argc, argv, "--quit-after-frames", 0); frames > 0)
        return platform->runUntil([&] { return platform->framesPresented() >= frames; }, std::chrono::seconds(30)) ? 0
                                                                                                                   : 1;
    return platform->run();
}
