#pragma once
// The gallery as a program of its own on one of Atrament's platforms, no Qt (docs/ATRAMENT.md M4):
// atrament-gallery-wayland and atrament-gallery-win32 differ only in the platform they make.
//
//   atrament-gallery-<platform> [--section 0-3] [--quit-after-frames n]
//
// The fonts come from the source tree's assets/fonts (a developer tool, not installed), or from
// the folder in BRULION_ATRAMENT_FONTS.
#include "gallery.h"

#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <functional>
#include <memory>
#include <string>

namespace brulion::atrament::gallery {

inline void addFontsIn(FontCollection &fonts, const std::filesystem::path &dir)
{
    std::error_code error;
    for (const auto &entry : std::filesystem::directory_iterator(dir, error)) {
        const std::string ext = entry.path().extension().string();
        if (entry.is_regular_file() && (ext == ".ttf" || ext == ".otf"))
            fonts.addFontFile(entry.path().string());
    }
}

inline std::shared_ptr<FontCollection> loadFonts(const char *sourceFonts)
{
    const char *env = std::getenv("BRULION_ATRAMENT_FONTS");
    const std::filesystem::path root = env && *env ? env : sourceFonts;
    auto fonts = std::make_shared<FontCollection>();
    addFontsIn(*fonts, root / "ui");
    addFontsIn(*fonts, root);
    fonts->setFallbackFamilies({u"Brulion Emoji", u"Brulion Math", u"Brulion Inter"});
    return fonts;
}

inline int optionValue(int argc, char **argv, const char *name, int fallback)
{
    for (int i = 1; i + 1 < argc; ++i)
        if (std::strcmp(argv[i], name) == 0)
            return std::atoi(argv[i + 1]);
    return fallback;
}

// Shows the gallery in a window of `platform` until it is closed, or for `--quit-after-frames`
// frames (exit code 1 when they did not come within 30 s). `opened` gets the window once it is
// open (a platform's accessibility bridge, say).
template<typename PlatformType>
int runGallery(std::shared_ptr<PlatformType> platform, int argc, char **argv, const char *sourceFonts,
               const std::function<void(PlatformWindow &, Window &)> &opened = {})
{
    // (The platform's window outlives the App: its Window detaches from it when the App goes.)
    std::unique_ptr<PlatformWindow> host = platform->openWindow({u"Atrament — galeria", {1100, 800}});
    App app(platform, loadFonts(sourceFonts));
    Entity<Gallery> root = app.newEntity<Gallery>();
    const int section = optionValue(argc, argv, "--section", 0);
    root.update(app, [section](Gallery &g, Context<Gallery> &) { g.section = section; });
    Window &window = app.openWindow(*host, root);
    if (opened)
        opened(*host, window);
    if (const int frames = optionValue(argc, argv, "--quit-after-frames", 0); frames > 0)
        return platform->runUntil([&] { return platform->framesPresented() >= frames; }, std::chrono::seconds(30)) ? 0
                                                                                                                   : 1;
    return platform->run();
}

} // namespace brulion::atrament::gallery
