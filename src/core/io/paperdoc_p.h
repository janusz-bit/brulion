// The paper document behind the PDF exporter and printNotes() (io/paper.h): the paper HTML
// (paperhtml_p.h: the notes' single HTML export adapted for paper, its pictures prepared) made into
// a QTextDocument laid out and painted on pages. Internal to the io module.
//
// Its pictures are QImage's (qimagePicturePreparer(): what the app's paper documents have always
// held — decoded, turned by EXIF, scaled to MaxPictureSide, re-encoded when neither PNG nor JPEG, an
// SVG rasterized at twice its size); the document loads only those (loadResource: never a file,
// the app's resources or the network). Task checkboxes become the list items' markers, list
// indents and margins are capped.
#pragma once

#include "io/exporter.h"
#include "io/paper.h"
#include "io/paperhtml_p.h"
#include "io/paperpicture.h"

#include <QHash>
#include <QImage>
#include <QPageLayout>
#include <QSizeF>
#include <QStringList>

#include <memory>

class QPagedPaintDevice;
class QTextDocument;

namespace brulion::io::detail {

/// A picture of the paper document: the prepared one and the image painted.
struct PaperPicture {
    QImage image;
    /// What the DOCX embeds: PNG or JPEG bytes (the attachment's own when it is one of those).
    QByteArray data;
    QString format; ///< "png" | "jpeg"
    /// The size it is shown at, in CSS pixels (1/96 inch).
    QSizeF size;
    QString alt;
};

/// QImage's picture preparer (registerPaperExporters() sets it for io's paper documents).
PicturePreparer qimagePicturePreparer();

class PaperDocument {
public:
    static constexpr int MaxTableRows = PaperHtml::MaxTableRows;
    static constexpr int MaxTableCells = PaperHtml::MaxTableCells;
    /// The deepest list level and the widest indentation (a fraction of the text width).
    static constexpr int MaxListIndent = PaperHtml::MaxListIndent;
    static constexpr qreal MaxIndentFraction = 0.35;
    /// The largest side of a picture kept for paper, in pixels (larger ones are scaled down).
    static constexpr int MaxPictureSide = 2400;

    /// The notes of `input` (cleaned: runExport()) for pages of `layout`.
    PaperDocument(const ExportInput &input, const QPageLayout &layout);
    ~PaperDocument();
    PaperDocument(const PaperDocument &) = delete;
    PaperDocument &operator=(const PaperDocument &) = delete;

    QTextDocument *document() const;
    /// The paper HTML the document was made of.
    const PaperHtml &paperHtml() const { return *m_html; }
    /// The pictures by their resource names ("brulion-picture:1"…).
    const QHash<QString, PaperPicture> &pictures() const { return m_pictures; }
    const QStringList &warnings() const { return m_html->warnings(); }
    /// The note's title (one note), else the notebook's name.
    QString title() const { return m_html->title(); }
    int noteCount() const { return m_html->noteCount(); }
    const QPageLayout &layout() const { return m_layout; }
    /// The text width of the layout in CSS pixels.
    qreal textWidth() const;

    /// Lays the document out for `device` and paints it page by page (a page number at the
    /// bottom); the number of pages painted.
    int paint(QPagedPaintDevice *device);

private:
    void finish();

    QPageLayout m_layout;
    std::unique_ptr<PaperHtml> m_html;
    QHash<QString, PaperPicture> m_pictures; // outlives m_document, which loads them
    std::unique_ptr<QTextDocument> m_document;
};

/// The text area of `layout` in CSS pixels (1/96 inch).
QSizeF paperTextArea(const QPageLayout &layout);

/// The page size of a paper size.
QPageSize pageSizeOf(PaperSize size);

} // namespace brulion::io::detail
