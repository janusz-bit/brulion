#pragma once
// The fonts the Wayland tests draw with: the source tree's Brulion Inter (one collection per run).
#include "text/fonts.h"

#include <memory>
#include <string>

namespace brulion::atrament::wayland::test {

inline std::shared_ptr<FontCollection> loadFonts()
{
    static std::shared_ptr<FontCollection> fonts = [] {
        auto f = std::make_shared<FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

} // namespace brulion::atrament::wayland::test
