// The DOCX exporter (QtCore, brulion_core_io; docs/ATRAMENT.md "M5", E5): the paper HTML
// (paperhtml_p.h) with the pictures of the preparer set (io/paperpicture.h: the app's QImage one;
// none: PNG and JPEG as they are) written as Office Open XML by Brulion (docx_p.h). Word lays it
// out: no fonts or layout of ours are needed.
#include "io/docx_p.h"
#include "io/exporters_p.h"
#include "io/exportutil_p.h"
#include "io/messages_p.h"
#include "io/paperhtml_p.h"
#include "io/papersize.h"

namespace brulion::io::detail {

using namespace Qt::StringLiterals;

QString paperFileName(const ExportInput &input, const QString &extension)
{
    ExportInput named;
    named.vaultName = input.vaultName;
    named.now = input.now;
    return ExportVault(named).fileName({}, extension);
}

namespace {

class DocxExporter final : public Exporter {
public:
    QString id() const override { return u"docx"_s; }
    QString name() const override { return IoMessages::tr("Word document (DOCX)"); }
    QString fileExtension() const override { return u".docx"_s; }

    ExportResult run(const ExportInput &input) const override
    {
        ExportResult r;
        const PaperSize paper = paperSizeFromId(input.paperSize);
        // (The paper HTML only: Word lays the document out, no QTextDocument is made.)
        const PaperHtml document(input, paperTextArea(paper), picturePreparer());
        r.warnings += document.warnings();
        const QByteArray docx =
                writeDocx(document, {.title = document.title(), .created = input.now, .paper = paper}, &r.warnings);
        r.files.append(ExportedFile{paperFileName(input, u".docx"_s),
                                    u"application/vnd.openxmlformats-officedocument.wordprocessingml.document"_s,
                                    docx});
        return r;
    }
};

} // namespace

std::unique_ptr<Exporter> makeDocxExporter()
{
    return std::make_unique<DocxExporter>();
}

} // namespace brulion::io::detail
