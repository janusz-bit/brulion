// brulion::docscan — scanned pages as one PDF (docs/UI.md "Photo and scan"): each page a JPEG
// picture as it is (DCTDecode — no second compression, the file as small as the pictures), on a page
// as large as A4's longer side allows for its proportions. Written by hand (a catalogue, the pages,
// a content stream and a picture each, the cross-reference table), so it needs no QtGui and every
// byte is known. Pure, any thread.
#pragma once

#include <QByteArray>
#include <QByteArrayView>
#include <QList>
#include <QSizeF>

#include <optional>

namespace brulion::docscan {

/// A page's longer side in a scan's PDF: A4's, 297 mm in points (1/72 inch).
inline constexpr double PdfLongSide = 297.0 / 25.4 * 72.0;

/// What a JPEG file says of its picture (its frame header).
struct JpegInfo {
    int width = 0;
    int height = 0;
    int components = 0; ///< 1 gray, 3 colour (YCbCr), 4 CMYK
};
/// The picture's size and components from a JPEG's frame header (SOF0 … SOF15); std::nullopt for
/// what is no JPEG, or one cut short before its frame.
std::optional<JpegInfo> jpegInfo(QByteArrayView jpeg);

/// The size of a page for a picture of `width` × `height` (points): its longer side PdfLongSide.
QSizeF pdfPageSize(int width, int height);

/// The JPEG pictures `pages` (in order) as a PDF of as many pages; empty when there is none or one
/// is no JPEG (jpegInfo()).
QByteArray scanPdf(const QList<QByteArray> &pages);

} // namespace brulion::docscan
