// PdfViewImageProvider — the QML image provider "pdfview" of the PDF viewer's pages and their detail
// pictures (library brulion_pdfview_qml: only the Qt Quick app links it; PdfViewModel builds the
// URLs, qml/content/ContentPdfView.qml shows them). The id and the drawing are pdfpicture.h's
// (shared with PdfPagePictures, the pages drawn by Atrament): the page drawn at w × h logical pixels
// × the ratio Qt asks for (requestedSize / the clip's or the page's logical size: Qt multiplies an
// Image's sourceSize by the screen's ratio for providers), or only its part `clip`. Asynchronous and
// cancellable: each picture is a task on PdfRenderPool (a page before a detail picture), a cancelled
// one (scrolled away) not drawn.
#pragma once

#include <QQuickAsyncImageProvider>

namespace brulion::pdfview {

class PdfViewImageProvider : public QQuickAsyncImageProvider {
public:
    QQuickImageResponse *requestImageResponse(const QString &id, const QSize &requestedSize) override;
};

} // namespace brulion::pdfview
