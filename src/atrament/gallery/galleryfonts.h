#pragma once
// The gallery's fonts in a Qt app (the developer app, Brulion's `--atrament` page): read from Qt
// resource or file folders. The gallery's views themselves are Qt-free (gallery.h).
#include "text/fonts.h"

#include <QStringList>

#include <memory>

namespace brulion::atrament::gallery {

// Fonts from resource or file folders (every .ttf / .otf in them) into a collection, with
// Brulion's fallback chain set. The developer app's: ":/atrament/fonts/ui", ":/atrament/fonts";
// the Brulion app's: ":/fonts/ui", ":/fonts".
std::shared_ptr<FontCollection> loadFonts(const QStringList &folders);

} // namespace brulion::atrament::gallery
