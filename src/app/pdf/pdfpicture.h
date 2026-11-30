// The PDF viewer's pictures without Qt Quick (src/app/pdf; docs/UI.md "PDF viewer"): what a picture's
// id asks for — the id of PdfViewModel's URLs, `image://pdfview/<id>`:
//
//   <absolute file, percent-encoded>?page=N&v=<mtime-size>&w=<full logical width>
//                                    &h=<full logical height>[&clip=x,y,cw,ch]
//
// — its pixels at the ratio asked for, and the drawing itself (a reader leased from PdfReaderPool,
// on one of PdfRenderPool's threads). PdfPagePictures (the pages drawn by Atrament) and the QML image
// provider "pdfview" (pdfviewimageprovider.h, library brulion_pdfview_qml) both draw through them.
// Only absolute `.pdf` paths without ".." segments, finite numbers; the page's long side at most
// MaxPdfFullSide (larger: drawn at that size), the picture at most MaxPdfClipPixels. A page that
// cannot be drawn is a 16 × 16 light grey picture, its failure reported (PdfReaderPool::reportFailure
// → the view model's "cannot be shown").
#pragma once

#include <QImage>
#include <QRect>
#include <QRectF>
#include <QSize>
#include <QSizeF>
#include <QString>

#include <atomic>

namespace brulion::pdfview {

/// What an id asks for.
struct PdfPictureRequest {
    bool valid = false;
    QString file;
    int page = 0;
    QString version;
    QSizeF full; ///< logical
    QRectF clip; ///< logical, page-local; empty: the whole page
};
PdfPictureRequest parsePictureId(const QString &id);
/// The pixel sizes for `request` and the size asked for (`requestedSize`: logical × the screen's
/// ratio, as Qt Quick asks a provider): the page drawn at `full`, its part `clip` (empty: all).
/// False when nothing may be drawn.
bool picturePixels(const PdfPictureRequest &request, const QSize &requestedSize, QSize *full, QRect *clip);
/// The picture picturePixels() gave for `request` (on one of PdfRenderPool's threads): a null image
/// once `cancelled`, the light grey one (its failure reported) for a page that cannot be drawn.
QImage renderPicture(const PdfPictureRequest &request, QSize full, QRect clip, const std::atomic_bool &cancelled);

} // namespace brulion::pdfview
