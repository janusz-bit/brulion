#include "android/androidassets.h"

#include <android/asset_manager.h>

#include <cstdint>
#include <memory>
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

} // namespace

void addFontsFromAssets(FontCollection &fonts, AAssetManager *assets, const std::string &dir)
{
    AAssetDir *d = assets ? AAssetManager_openDir(assets, dir.c_str()) : nullptr;
    if (!d)
        return;
    while (const char *name = AAssetDir_getNextFileName(d)) {
        const std::string file = name;
        if (file.ends_with(".ttf") || file.ends_with(".otf"))
            addFont(fonts, assets, dir + "/" + file);
    }
    AAssetDir_close(d);
}

} // namespace brulion::atrament::droid
