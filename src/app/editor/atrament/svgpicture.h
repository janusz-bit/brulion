// An SVG attachment drawn by Atrament (docs/ATRAMENT.md "M5: Qt Quick out", (3)): the document read
// by scene/svgdocument.h — the subset a browser's <img> draws — and drawn by the CPU renderer into a
// picture fitted into a side × side square (an SVG is scalable: larger than its own size too),
// premultiplied RGBA, transparent where nothing is drawn. What it does not read is not drawn: the
// picture cache decodes it otherwise (Qt Svg where Qt has it) or shows the file's card. Pure and
// thread-safe: the cache calls it on its workers.
#pragma once

#include "scene/scene.h"

#include <QSize>

#include <memory>
#include <optional>
#include <string_view>

namespace brulion::editor::atr {

struct SvgPicture {
    std::shared_ptr<atrament::ImageData> image;
    QSize natural; // the document's own size (CSS px, rounded)
};

// The SVG's text (UTF-8) drawn at `side`; nullopt when it is no SVG, beyond the subset, or empty.
std::optional<SvgPicture> drawSvg(std::string_view svg, int side);

} // namespace brulion::editor::atr
