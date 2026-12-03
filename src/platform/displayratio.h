#pragma once

#include <QtGlobal>

#include <functional>

namespace brulion::platform {

/// The display's device pixels per logical pixel, for the C++ that sizes pictures without QScreen
/// (the PDF's thumbnails) — docs/ATRAMENT.md, E5's first cut: the app's entry without Qt Quick has no
/// screens to ask. Read when asked, from a source: the Qt app's primary screen (main.cpp), the
/// entry's window (appentry.cpp). 1 without a source (tests).
using DisplayRatioSource = std::function<qreal()>;

/// The source from now on; an empty one goes back to 1.
void setDisplayRatioSource(DisplayRatioSource source);
/// The source's ratio; 1 without a source or for a ratio not above 0.
qreal displayRatio();

} // namespace brulion::platform
