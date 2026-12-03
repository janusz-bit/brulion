#pragma once

#include <QString>
#include <QStringView>

#include <optional>

namespace brulion::util {

/// A colour's channels, each 0 … 1.
struct Rgba {
    double r = 0, g = 0, b = 0, a = 1;
};

/// A colour from text as QColor::fromString reads it — "#rgb", "#rrggbb", "#aarrggbb", "#rrrgggbbb",
/// "#rrrrggggbbbb" (hex digits of either case), an SVG colour name or "transparent" (either case,
/// spaces and tabs ignored) — without QtGui (docs/ATRAMENT.md, E5's cut 2: the app's entry without
/// Qt Quick has no QColor). Nothing for anything else.
std::optional<Rgba> parseColor(QStringView text);

/// "#rrggbb" (lowercase), or "#aarrggbb" when the colour is not opaque — QColor::name()'s HexRgb or
/// HexArgb as Qt's QVariant gives a colour as text; each channel rounded to 8 bits.
QString colorHex(const Rgba &color);

} // namespace brulion::util
