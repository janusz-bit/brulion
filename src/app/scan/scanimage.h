// brulion::scan — photos as the scan's core sees them (docs/UI.md "Photo and scan"): a photo read
// upright (a phone stores many sideways, with an EXIF orientation: QImageReader::setAutoTransform)
// and small enough to work on, QImage to docscan's pixel buffers and back, and a page written as
// the JPEG its PDF carries. Thread-safe (no shared state).
#pragma once

#include "docscan/geometry.h"
#include "docscan/raster.h"

#include <QByteArray>
#include <QImage>
#include <QString>

namespace brulion::scan {

/// The longest side a photo is worked on at (pixels): about 220 dpi on an A4 page, ~20 MB a copy.
inline constexpr int MaxPhotoSide = 2600;
/// The JPEG quality of a scanned page.
inline constexpr int PageQuality = 85;

/// The picture at `file` upright (its EXIF orientation applied), shrunk to at most `maxSide` on
/// its longer side; a null image when it cannot be read (`error`, when given, says why in English).
QImage readPhoto(const QString &file, int maxSide = MaxPhotoSide, QString *error = nullptr);

/// The image's pixels (transparency dropped onto white).
docscan::Rgb rasterOf(const QImage &image);
/// The pixels as an image (RGB32).
QImage imageOf(const docscan::Rgb &raster);

/// `page` as a JPEG of `quality` (gray when every pixel is gray: a third of the size); empty when it
/// cannot be written.
QByteArray jpegOf(const QImage &page, int quality = PageQuality);

/// A photo of a sheet for the self-tests and screenshots (`--editor-script scantest`, ctest
/// tst_scanview): an A4 sheet with lines of "text", a grid and a dark mark in each corner, lying in
/// perspective at `corners` of a size × size photo on a dark desk, written to `file` as a JPEG —
/// stored sideways with the EXIF orientation "turned 90° clockwise" when `sideways`, so it is only
/// upright when read upright. False when it cannot be written.
bool writeSamplePhoto(const QString &file, QSize size, const docscan::Quad &corners, bool sideways = false);

} // namespace brulion::scan
