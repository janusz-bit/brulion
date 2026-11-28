// brulion::docscan — finding the page on a photo (docs/UI.md "Photo and scan"): where a sheet of
// paper, a receipt or a page of a book lies, as the four corners the scan view starts with (the user
// moves them where they are wrong). Our own method, no OpenCV:
//
//   1. the photo shrunk to WorkSide pixels on its longer side and blurred;
//   2. the background's brightness: the median of the photo's edge (a page lies inside the photo);
//   3. what differs from it (Otsu's threshold of the differences, at least MinContrast) is the page,
//      its text and lines filled in (whatever the background around it does not reach);
//   4. the largest such region, touching the photo's edge with at most a quarter of it, its convex
//      hull and the largest quadrilateral on that hull's corners;
//   5. each side fitted again to the region's edge (a line through the edge's pixels, least squares)
//      and the corners where those lines meet.
//
// No page (std::nullopt): a photo too small, without contrast against its edge, a region too small
// (under a tenth of the photo), or one that is no quadrilateral (a plate, a face: the quadrilateral
// covers less than 85 % of it). Pure, any thread.
#pragma once

#include "docscan/geometry.h"
#include "docscan/raster.h"

#include <optional>

namespace brulion::docscan {

/// The size the photo is looked at in (its longer side, in pixels).
inline constexpr int WorkSide = 320;
/// The least difference of brightness between the page and its background (0 … 255).
inline constexpr int MinContrast = 24;
/// The least a photo has on its shorter side to be looked at.
inline constexpr int MinSide = 16;

/// The page on `photo`: its corners in the photo's pixels (orderCorners()' order), or std::nullopt.
std::optional<Quad> detectDocument(const Gray &photo);

/// Otsu's threshold of a histogram: the value that best splits it into two classes (those above it
/// are the second). 0 for an empty histogram.
int otsuThreshold(const std::array<int, 256> &histogram);

} // namespace brulion::docscan
