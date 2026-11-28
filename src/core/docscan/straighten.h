// brulion::docscan — a photographed page made flat and given a scan's look (docs/UI.md "Photo and
// scan"): straighten() maps the four corners the user confirmed onto a rectangle (the perspective
// of geometry.h, each pixel of the result sampled bilinearly from the photo), applyLook() then
// evens out the light and, for "black and white", keeps only ink and paper. Pure, any thread.
#pragma once

#include "docscan/geometry.h"
#include "docscan/raster.h"

#include <QStringView>

#include <optional>

namespace brulion::docscan {

/// The longest side a straightened page gets by default (pixels): about 300 dpi on an A4 page.
inline constexpr int MaxPageSide = 3508;

/// The page within `corners` (orderCorners()' order, the photo's pixels) of `photo` as a
/// rectangle (straightenedSize(corners, maxSide)); a null image for a quad that is not convex or a
/// null photo.
Rgb straighten(const Rgb &photo, const Quad &corners, int maxSide = MaxPageSide);

/// How a scanned page looks.
enum class Look {
    Original,   ///< the photo's colours as they are
    Document,   ///< gray, the light evened out over the page (shadows, a lamp's falloff), paper white
    BlackWhite, ///< Document, then black ink on white paper only
};
/// The look's name ("original", "document", "blackwhite") and back (std::nullopt for another).
QStringView lookName(Look look);
std::optional<Look> lookNamed(QStringView name);

/// `page` in the look `look`.
Rgb applyLook(const Rgb &page, Look look);

/// The light behind the page: its brightest pixels per block (the ink left out), smoothed and
/// grown back to the page's size. The same size as `page`.
Gray paperLight(const Gray &page);
/// `page` with the light evened out (each pixel against paperLight()), its darkest percent black.
Gray evenedOut(const Gray &page);

} // namespace brulion::docscan
