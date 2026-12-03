// PictureCache's QImage overloads (picturecache.h): a file of their own, so what links only the
// cache (the app's entry without Qt Quick) never links QImage (docs/ATRAMENT.md, E5's cut 3).
#include "picturecache.h"

#include <cstring>

namespace brulion::editor::atr {

util::Pixels PictureCache::pixels(QImage picture)
{
    picture = picture.convertToFormat(QImage::Format_RGBA8888_Premultiplied);
    if (picture.isNull())
        return {};
    util::Pixels p = util::makePixels(picture.width(), picture.height());
    for (int y = 0; y < picture.height(); ++y)
        std::memcpy(p.at(0, y), picture.constScanLine(y), std::size_t(picture.width()) * 4);
    return p;
}

std::shared_ptr<atrament::ImageData> PictureCache::imageData(QImage picture)
{
    return imageData(pixels(std::move(picture)));
}

} // namespace brulion::editor::atr
