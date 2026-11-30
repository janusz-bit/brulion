// Paper exporters (io/paper.h): PDF painted by Qt's PDF writer (fonts embedded, the page size of
// ExportInput::paperSize) from the paper document (paperdoc_p.h), and printNotes() for the app's
// printer; the QImage picture preparer the DOCX export (export_docx.cpp, brulion_core_io) uses too.
#include "io/exporters_p.h"
#include "io/exportutil_p.h"
#include "io/messages_p.h"
#include "io/paper.h"
#include "io/paperdoc_p.h"

#include <QBuffer>
#include <QGuiApplication>
#include <QPagedPaintDevice>
#include <QPdfWriter>

namespace brulion::io {

using namespace Qt::StringLiterals;
using namespace detail;

QPageLayout paperLayout(PaperSize size)
{
    return QPageLayout(pageSizeOf(size), QPageLayout::Portrait, QMarginsF(20, 20, 20, 20), QPageLayout::Millimeter);
}

int printNotes(const ExportInput &input, QPagedPaintDevice *device, QStringList *warnings)
{
    if (!device || !qobject_cast<QGuiApplication *>(QCoreApplication::instance()))
        return 0;
    PaperDocument document(cleanExportInput(input), device->pageLayout());
    const int pages = document.paint(device);
    if (warnings)
        warnings->append(document.warnings());
    return pages;
}

namespace detail {

namespace {

bool haveFonts(ExportResult &result)
{
    if (qobject_cast<QGuiApplication *>(QCoreApplication::instance()))
        return true;
    result.warnings.append(IoMessages::tr("PDF and Word documents are made by the app (they need its fonts)."));
    return false;
}

class PdfExporter final : public Exporter {
public:
    QString id() const override { return u"pdf"_s; }
    QString name() const override { return IoMessages::tr("PDF document"); }
    QString fileExtension() const override { return u".pdf"_s; }

    ExportResult run(const ExportInput &input) const override
    {
        ExportResult r;
        if (!haveFonts(r))
            return r;
        const QPageLayout layout = paperLayout(paperSizeFromId(input.paperSize));
        PaperDocument document(input, layout);
        QByteArray pdf;
        {
            QBuffer buffer(&pdf);
            if (!buffer.open(QIODevice::WriteOnly))
                return r;
            QPdfWriter writer(&buffer);
            // CSS pixels: the document's sizes (pictures, margins) are laid out as on paper.
            writer.setResolution(96);
            writer.setPageLayout(layout);
            writer.setTitle(document.title());
            writer.setCreator(u"Brulion"_s);
            writer.setPdfVersion(QPagedPaintDevice::PdfVersion_1_6);
            document.paint(&writer);
        }
        r.warnings += document.warnings();
        r.files.append(ExportedFile{paperFileName(input, u".pdf"_s), u"application/pdf"_s, pdf});
        return r;
    }
};

} // namespace

std::unique_ptr<Exporter> makePdfExporter()
{
    return std::make_unique<PdfExporter>();
}

} // namespace detail

void registerPaperExporters()
{
    // (QImage's preparer for the paper documents' pictures: the same one at every call.)
    setPicturePreparer(detail::qimagePicturePreparer());
    detail::registerExporter(detail::makePdfExporter(), u"html-single");
}

} // namespace brulion::io
