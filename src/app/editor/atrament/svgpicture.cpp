#include "svgpicture.h"

#include "raster/raster.h"
#include "scene/atlas.h"
#include "scene/svgdocument.h"

#include <algorithm>
#include <cmath>

namespace brulion::editor::atr {

namespace at = brulion::atrament;

std::optional<SvgPicture> drawSvg(std::string_view svg, int side)
{
    const std::shared_ptr<const at::SvgDocument> doc = at::SvgDocument::parse(svg);
    if (!doc || !doc->supported())
        return std::nullopt;
    const at::Size own = doc->size();
    if (!(own.width > 0 && own.height > 0) || side <= 0)
        return std::nullopt;
    const float k = float(side) / std::max(own.width, own.height);
    const int w = std::max(1, int(std::lround(own.width * k)));
    const int h = std::max(1, int(std::lround(own.height * k)));
    at::Scene scene;
    for (at::PathPrimitive &p : doc->paint(at::Rect::fromXYWH(0, 0, float(w), float(h))))
        scene.insert(std::move(p));
    const at::Atlas atlas; // (paths only: no glyphs, no pictures)
    at::RasterTarget target;
    target.resize(w, h);
    at::RasterRenderer().render(scene, atlas, target, at::transparent());
    return SvgPicture{at::ImageData::make(w, h, std::move(target.pixels)),
                      QSize(int(std::lround(own.width)), int(std::lround(own.height)))};
}

} // namespace brulion::editor::atr
