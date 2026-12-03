#pragma once
// Pictures decoded on Linux by the system's libraries (Platform::decodeImage on Wayland and X11;
// docs/ATRAMENT.md, E5's cut 3, step 4): PNG by libpng, JPEG by libjpeg-turbo (scaled by eighths
// while it decodes, toward the side asked), WebP by libwebp — the decoders Qt's own image plugins
// use on Linux, so untrusted notes meet the same code they met in the Qt app. Each where its
// library was found at build time (none: nullopt, the caller's own decoder). Platform's contract:
// turned by a JPEG's EXIF orientation, premultiplied RGBA8, the longer side at most `maxSide` (0: as
// it is; never enlarged), nullopt for anything else or broken bytes, safe from any thread.
#include "ui/platform.h"

#include <cstdint>
#include <optional>
#include <span>

namespace brulion::atrament::freedesktop {

std::optional<DecodedImage> decodeWithSystemLibraries(std::span<const std::uint8_t> bytes, int maxSide);

// The formats this build decodes ("png", "jpeg", "webp": those whose libraries were found).
bool decodesPng();
bool decodesJpeg();
bool decodesWebp();

// The most pixels a picture decodes to (Qt's default allocation limit, 256 MB of RGBA8): a larger
// one is not decoded at all — a header that claims huge sides costs nothing.
inline constexpr std::uint64_t MaxDecodedPixels = 256ull * 1024 * 1024 / 4;

// --- the pure parts

// The sides fitted so the longer is at most `maxSide` (0: as they are), alike, never enlarged, at
// least 1 — as QSize::scaled(KeepAspectRatio).
void fitSides(int width, int height, int maxSide, int *outWidth, int *outHeight);
// Premultiplied RGBA8 scaled down to `width` × `height` by area averaging (each pixel the mean of
// the area it covers); the same sides: as it is.
DecodedImage scaledDown(const DecodedImage &image, int width, int height);
// Turned upright by an EXIF orientation (1–8; anything else: as it is), as Qt's readers turn it.
DecodedImage turnedUpright(DecodedImage image, int orientation);
// A JPEG's EXIF orientation from its APP1 segment's payload ("Exif\0\0" and TIFF): 1 when none.
int exifOrientation(std::span<const std::uint8_t> app1);

} // namespace brulion::atrament::freedesktop
