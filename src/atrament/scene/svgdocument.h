#pragma once

// SVG documents a note embeds (docs/ATRAMENT.md "M5: Qt Quick out", (3)): what a browser's <img>
// draws of an SVG file, as far as Atrament draws it too — the basic shapes and paths with their own
// fill and stroke colours, their opacities (fill-opacity, stroke-opacity, opacity multiplied down
// the tree), transforms (matrix, translate, scale, rotate, skewX, skewY), the document's size
// (width / height, else the viewBox's, else 300 × 150 as an <img>'s) and preserveAspectRatio, the
// presentation as attributes or as inline style (style="fill:…; stroke-width:…").
//
// Anything beyond that subset makes the document not supported — the caller shows the file's
// card, never a wrong picture: text, paint servers (gradients, patterns), <use>, <image>, filters,
// masks and clips, CSS in <style>, <foreignObject>, nested <svg>, any other element, a colour or
// transform it cannot read, more path data than kMaxPathCommands — and always scripts (<script>,
// on… attributes) and references outside the document. The reading is VectorIcon's
// (scene/svgreader_p.h).
//
// Opacity of a group is multiplied into each of its shapes: exact for one shape, an approximation
// where a translucent group's shapes overlap (a browser composites the group first).

#include "base/color.h"
#include "base/geometry.h"
#include "scene/scene.h"
#include "scene/vectorpath.h"

#include <cstddef>
#include <memory>
#include <string>
#include <string_view>
#include <vector>

namespace brulion::atrament {

class SvgDocument {
public:
    static constexpr std::size_t kMaxSvgBytes = 4 * 1024 * 1024;
    static constexpr std::size_t kMaxPathCommands = 200000;

    // The document of an SVG file's text (UTF-8); nullptr when it holds no <svg> or is larger than
    // kMaxSvgBytes.
    static std::shared_ptr<const SvgDocument> parse(std::string_view svg);

    // False: something beyond the subset (unsupported() says what) — show the file's card.
    bool supported() const { return m_unsupported.empty(); }
    std::string_view unsupported() const { return m_unsupported; }
    // Its size in CSS px, as an <img> of it would be without a size of its own.
    Size size() const { return m_size; }
    Rect viewBox() const { return m_viewBox; }

    // A 2D affine transform: p → (a x + c y + e, b x + d y + f), SVG's matrix(a b c d e f).
    struct Affine {
        float a = 1, b = 0, c = 0, d = 1, e = 0, f = 0;
        constexpr Point apply(Point p) const { return {a * p.x + c * p.y + e, b * p.x + d * p.y + f}; }
        // This transform, then `outer`.
        Affine then(const Affine &outer) const;
        // How much it stretches at most (for the flattening's tolerance).
        float maxScale() const;
    };
    struct Shape {
        VectorPath path;  // in its own user units
        Affine transform; // to the viewBox's units
        bool filled = false;
        Color fill;
        FillRule fillRule = FillRule::NonZero; // the fill's (a stroke's outline is always non-zero)
        bool stroked = false;
        Color stroke;
        StrokeStyle style; // in its own units
    };
    const std::vector<Shape> &shapes() const { return m_shapes; }

    // The picture fitted into `box` (device px) as preserveAspectRatio says, cut to it: each
    // shape's fill and then its stroke, in document order, their colours set (one with no points
    // left out).
    std::vector<PathPrimitive> paint(Rect box) const;

    struct Fit {
        // preserveAspectRatio: x and y alignment (0 min, 0.5 mid, 1 max), none, slice.
        float alignX = 0.5f;
        float alignY = 0.5f;
        bool none = false;
        bool slice = false;
    };

private:
    friend class SvgDocumentReader;
    Size m_size{300, 150};
    Rect m_viewBox;
    Fit m_fit;
    std::vector<Shape> m_shapes;
    std::string m_unsupported;
};

} // namespace brulion::atrament
