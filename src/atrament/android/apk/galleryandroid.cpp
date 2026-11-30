// The gallery in an APK with no Qt (docs/ATRAMENT.md "M4, step 2"): what its AtramentView shows —
// the gallery's views (src/atrament/gallery) with their fonts from the APK's assets.
#include "android/androidcontent.h"
#include "gallery.h"

#include <android/asset_manager.h>

#include <string>
#include <vector>

namespace brulion::atrament::droid {

namespace {

void addFont(FontCollection &fonts, AAssetManager *assets, const std::string &path)
{
    AAsset *asset = AAssetManager_open(assets, path.c_str(), AASSET_MODE_BUFFER);
    if (!asset)
        return;
    const auto *data = static_cast<const std::uint8_t *>(AAsset_getBuffer(asset));
    if (data)
        fonts.addFontData(std::make_shared<const std::vector<std::uint8_t>>(data, data + AAsset_getLength(asset)));
    AAsset_close(asset);
}

void addFontsIn(FontCollection &fonts, AAssetManager *assets, const std::string &dir)
{
    AAssetDir *d = AAssetManager_openDir(assets, dir.c_str());
    if (!d)
        return;
    while (const char *name = AAssetDir_getNextFileName(d)) {
        const std::string file = name;
        if (file.ends_with(".ttf") || file.ends_with(".otf"))
            addFont(fonts, assets, dir + "/" + file);
    }
    AAssetDir_close(d);
}

} // namespace

std::unique_ptr<App> makeAndroidApp(std::shared_ptr<Platform> platform, AAssetManager *assets)
{
    auto fonts = std::make_shared<FontCollection>();
    addFontsIn(*fonts, assets, "fonts/ui");
    addFontsIn(*fonts, assets, "fonts");
    fonts->setFallbackFamilies({u"Brulion Emoji", u"Brulion Math", u"Brulion Inter"});
    return std::make_unique<App>(std::move(platform), std::move(fonts));
}

// (The gallery's state: the section shown, as its number.)
AndroidContent openAndroidContent(App &app, PlatformWindow &window, std::string_view savedState)
{
    Entity<gallery::Gallery> root = app.newEntity<gallery::Gallery>();
    if (!savedState.empty() && savedState.front() >= '0' && savedState.front() <= '3') {
        const int section = savedState.front() - '0';
        root.update(app, [section](gallery::Gallery &g, Context<gallery::Gallery> &) { g.section = section; });
    }
    Window &w = app.openWindow(window, root);
    return {&w, [&app, root] { return std::to_string(root.read(app).section); }};
}

} // namespace brulion::atrament::droid
