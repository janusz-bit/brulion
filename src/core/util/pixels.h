#pragma once

#include <cstddef>
#include <cstdint>
#include <vector>

namespace brulion::util {

/// A picture's pixels without QtGui (docs/ATRAMENT.md, E5's cut 3, step 2): RGBA8, rows from the
/// top, alpha premultiplied — Atrament's `DecodedImage`'s contract, what the platforms' decoders give.
struct Pixels {
    int width = 0;
    int height = 0;
    std::vector<std::uint8_t> rgba; ///< width × height × 4 bytes

    /// No pixels, or a buffer of another size than the sides say.
    bool isNull() const
    {
        return width <= 0 || height <= 0 || rgba.size() != std::size_t(width) * std::size_t(height) * 4;
    }
    std::uint8_t *at(int x, int y) { return rgba.data() + (std::size_t(y) * std::size_t(width) + std::size_t(x)) * 4; }
    const std::uint8_t *at(int x, int y) const
    {
        return rgba.data() + (std::size_t(y) * std::size_t(width) + std::size_t(x)) * 4;
    }
};

/// Pixels of `width` × `height` (each side at least 1), transparent.
Pixels makePixels(int width, int height);

/// `pixels` at `width` × `height`: a side made smaller by area averaging (each pixel the mean of the
/// area it covers — QImage's smooth scaling), a side made larger by bilinear filtering of the pixels'
/// centres. Null for null pixels or a side below 1.
Pixels scaled(const Pixels &pixels, int width, int height);

/// The side `pixels` fit into a `maxSide` square at: both sides alike, the longer at most `maxSide`
/// (0 or less: as they are), never enlarged, never below 1 px — as QSize::scaled(KeepAspectRatio).
/// fitted() scales to it (a copy when it is the same).
void fittedSides(int width, int height, int maxSide, int *outWidth, int *outHeight);
Pixels fitted(const Pixels &pixels, int maxSide);

/// Turned upright from an EXIF orientation (1–8; anything else: as they are), as Qt's readers with
/// autoTransform: 2 mirrored, 3 half a turn, 4 flipped, 5 flipped then a quarter turn clockwise, 6 a
/// quarter turn, 7 mirrored then a quarter turn, 8 three quarters.
Pixels oriented(const Pixels &pixels, int orientation);

/// Drawn over an opaque colour: every pixel opaque (a JPEG has no transparency — a page shows a
/// picture on white).
Pixels flattened(const Pixels &pixels, std::uint8_t red, std::uint8_t green, std::uint8_t blue);

/// One byte of grey per pixel, rows from the top, as Qt 6's conversion to Grayscale8 gives it: the
/// colour's luminance in linear light (sRGB's primaries), back in sRGB; alpha left out.
std::vector<std::uint8_t> grey(const Pixels &pixels);

/// The pixels with straight (not premultiplied) alpha, for an encoder (PNG keeps it so).
std::vector<std::uint8_t> straightRgba(const Pixels &pixels);
/// The pixels as a PNG file (miniz's writer: RGB when every pixel is opaque, else RGBA with
/// straight alpha); empty for null pixels.
std::vector<std::uint8_t> encodedPng(const Pixels &pixels);

/// Pixels from straight RGBA8 (a decoder's or PNG's), alpha premultiplied; null when `rgba` is not
/// width × height × 4 bytes.
Pixels fromStraightRgba(int width, int height, std::vector<std::uint8_t> rgba);

} // namespace brulion::util
