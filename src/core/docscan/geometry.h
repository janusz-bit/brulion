// brulion::docscan — the geometry of a photographed page (docs/UI.md "Photo and scan"): its four
// corners (Quad) and the perspective that maps the page's rectangle onto them (Homography, from
// four pairs of points). Coordinates are an image's pixels: x to the right, y down, (0, 0) the top
// left corner of the top left pixel. Pure, any thread.
#pragma once

#include <QPointF>
#include <QSize>
#include <QSizeF>

#include <array>
#include <optional>

namespace brulion::docscan {

/// A page's corners in the order top left, top right, bottom right, bottom left (clockwise on the
/// screen).
using Quad = std::array<QPointF, 4>;

/// The four points `points` (any order) as a Quad: clockwise around their centre, the one nearest
/// the image's top left corner (the least x + y) first.
Quad orderCorners(const Quad &points);
/// The quad is convex and not flat: every turn of its outline goes the same way.
bool isConvex(const Quad &quad);
/// Its area (the shoelace formula), 0 for a flat one.
double area(const Quad &quad);
/// The rectangle of a width × height image, `inset` (a fraction of each side, 0 … 0.45) inside its
/// edges: where the corners start when no page is found.
Quad fullQuad(QSizeF size, double inset = 0);
/// The quad with each corner moved into the size × size rectangle.
Quad clamped(const Quad &quad, QSizeF size);
/// The size of the straightened page: its longer top / bottom side wide and its longer left / right
/// side high, scaled down to at most `maxSide` on the longer side; at least 1 × 1, empty for a
/// quad that is not convex.
QSize straightenedSize(const Quad &quad, int maxSide);

/// A plane's perspective: the 3 × 3 matrix (row by row, the last element 1) that maps a point
/// (x, y) to ((m0 x + m1 y + m2) / w, (m3 x + m4 y + m5) / w), w = m6 x + m7 y + m8.
struct Homography {
    std::array<double, 9> m{1, 0, 0, 0, 1, 0, 0, 0, 1};

    QPointF map(QPointF p) const;
    /// The perspective back; std::nullopt when this one is singular.
    std::optional<Homography> inverted() const;
};

/// The perspective that maps each corner of `from` onto the same corner of `to`; std::nullopt when
/// there is none (three corners on a line, a corner twice).
std::optional<Homography> homography(const Quad &from, const Quad &to);

} // namespace brulion::docscan
