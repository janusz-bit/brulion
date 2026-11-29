// PDFs on the real Workspace (src/app/shell/workspacepdf.cpp, docs/UI.md "PDF viewer"): isPdf and a
// file's version; "Open in another app" through a recording hook (a PDF of the notebook handed
// over, and the other kinds of the allow-list — a DOCX, a text file — with their MIME types; a path
// leaving the notebook, a missing file, a folder, HTML named .pdf, a program named .docx, a ZIP, a
// note refused with the message; no app / a blocked browser tab told); "Draw on this page" (the drawing stored
// and embedded right after the PDF's block, byte for byte; a second one with a free name; no note or
// a deleted one → today's journal; a failed item refused); the drawings of a page found again; the
// drawing editor's previous / next page (the note a drawing belongs to, the new drawing before or
// after the current one's block); the
// thumbnails relayed by vault path with this build's renderer (a locked PDF failing with its reason).
#include "workspace.h"

#include "drawing/backdrop.h"
#include "drawing/drawing.h"
#include "drawing/svgwrite.h"
#include "openexternal.h"
#include "pdfpages.h"
#include "pdfrenderpool.h"
#include "pdfoutline/pdfannotate.h"
#include "io/zip.h"

#include <QBuffer>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QImage>
#include <QLocale>
#include <QSaveFile>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QThreadPool>

using namespace Qt::StringLiterals;
using brulion::platform::OpenResult;
using brulion::shell::Workspace;

namespace {

bool writeFile(const QString &file, const QByteArray &bytes)
{
    QDir().mkpath(QFileInfo(file).absolutePath());
    QSaveFile f(file);
    return f.open(QIODevice::WriteOnly) && f.write(bytes) == bytes.size() && f.commit();
}

QByteArray fixture(const QString &name)
{
    QFile f(QDir(QStringLiteral(BRULION_TEST_DATA)).filePath(u"pdf/"_s + name));
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

QString readFile(const QString &file)
{
    QFile f(file);
    return f.open(QIODevice::ReadOnly) ? QString::fromUtf8(f.readAll()) : QString();
}

/// What DrawingBackdrops.prepare(pdf, [page], true) delivers: a drawing on a page's raster.
QVariantMap preparedDrawing(const QString &pdf, int page, const QString &name)
{
    QImage image(120, 170, QImage::Format_RGB32);
    image.fill(Qt::white);
    QByteArray png;
    QBuffer buffer(&png);
    buffer.open(QIODevice::WriteOnly);
    image.save(&buffer, "PNG");
    const brulion::drawing::BackdropImage raster{png, u"image/png"_s, image.size()};
    const std::optional<brulion::drawing::Drawing> d = brulion::drawing::newDrawingOnBackdrop(
            raster, brulion::drawing::BackdropSource{pdf, page}, brulion::drawing::randomEditStamp(1'790'000'000'000));
    return {{u"svg"_s, d ? brulion::drawing::toSvg(*d) : QByteArray()},
            {u"path"_s, pdf},
            {u"page"_s, page},
            {u"name"_s, name},
            {u"error"_s, QString()}};
}

} // namespace

class TestWorkspacePdf : public QObject {
    Q_OBJECT
    QTemporaryDir m_tmp;

    struct Opened {
        QString root;
        std::unique_ptr<Workspace> ws;
    };
    Opened open(const QString &name)
    {
        Opened o;
        o.root = m_tmp.filePath(name);
        writeFile(o.root + u"/assets/wykład.pdf"_s, fixture(u"wyklad.pdf"_s));
        writeFile(o.root + u"/assets/sejf.pdf"_s, fixture(u"zaszyfrowany.pdf"_s));
        writeFile(o.root + u"/assets/strona.pdf"_s, "<!doctype html><p>Zażółć gęślą jaźń</p>");
        writeFile(o.root + u"/notatka.txt"_s, "%PDF-1.4 to jednak tekst");
        writeFile(o.root + u"/assets/Sprawozdanie – źródła.docx"_s,
                  QByteArray("PK\x03\x04", 4) + QByteArray(26, '\0') + "[Content_Types].xml<Types/>"
                          + QByteArray("PK\x03\x04", 4) + QByteArray(26, '\0') + "word/document.xml<w:document/>");
        writeFile(o.root + u"/assets/faktura.docx"_s, QByteArray("MZ\x90\0\x03\0\0\0 program", 16));
        writeFile(o.root + u"/assets/archiwum.zip"_s, QByteArray("PK\x03\x04", 4) + QByteArray(26, '\0') + "a.exe");
        QDir().mkpath(o.root + u"/assets/katalog.pdf"_s);
        writeFile(o.root + u"/Wykład – ćwiczenia.md"_s, "- Wstęp\n- Slajdy ![[wykład.pdf]]\n  - uwaga\n- Dalej\n");
        o.ws = std::make_unique<Workspace>();
        o.ws->setClock([] { return QDateTime(QDate(2026, 11, 1), QTime(10, 0)); });
        o.ws->setPdfThumbnailCacheDir(m_tmp.filePath(name + u"-thumbs"_s));
        if (!o.ws->open(o.root, m_tmp.filePath(name + u"-state"_s)))
            return {};
        o.ws->finishIndexing();
        return o;
    }

private Q_SLOTS:
    void cleanup()
    {
        brulion::platform::setOpenFileHook({});
        if (QThreadPool *pool = brulion::pdfview::PdfRenderPool::pool())
            pool->waitForDone(10000);
        // The files closed, so that the temporary folder goes (Windows keeps open files).
        brulion::pdfview::PdfReaderPool::instance().closeIdle();
    }

    // A highlight and a note made in the viewer: written into the PDF (an incremental update), read
    // back; refused for an encrypted PDF, a file that is no PDF, a page or an area that is none.
    void annotations()
    {
        Opened o = open(u"adnotacje"_s);
        QVERIFY(o.ws);
        const QString path = u"assets/wykład.pdf"_s;
        const QByteArray before = fixture(u"wyklad.pdf"_s);
        const QVariantList line{QVariantMap{{u"x"_s, 0.1}, {u"y"_s, 0.2}, {u"width"_s, 0.5}, {u"height"_s, 0.03}}};
        QCOMPARE(o.ws->annotatePdf(path, 1, line, u"highlight"_s, u"Ważne zdanie"_s), QString());
        QCOMPARE(o.ws->addPdfNote(path, 1, 0.5, 0.25, u"Zapytać o to"_s), QString());
        QFile f(o.root + u"/"_s + path);
        QVERIFY(f.open(QIODevice::ReadOnly));
        const QByteArray after = f.readAll();
        f.close(); // (Windows replaces no file that is open: the next change could not be saved)
        QVERIFY(after.startsWith(before));
        const QList<brulion::pdfoutline::Annotation> got = brulion::pdfoutline::readAnnotations(after);
        QCOMPARE(got.size(), 2);
        QCOMPARE(got[0].kind, u"Highlight"_s);
        QCOMPARE(got[0].text, u"Ważne zdanie"_s);
        QCOMPARE(got[1].kind, u"Text"_s);
        QCOMPARE(got[1].text, u"Zapytać o to"_s);
        QVERIFY(std::abs(got[1].area.left() - 0.5) < 1e-3 && std::abs(got[1].area.top() - 0.25) < 1e-3);
        // The annotation under a point (the note's icon, the highlight's line), then changed and removed.
        QVariantMap at = o.ws->pdfAnnotationAt(path, 1, 0.5 + 0.005, 0.25 + 0.005);
        QCOMPARE(at.value(u"kind"_s).toString(), u"note"_s);
        QCOMPARE(at.value(u"text"_s).toString(), u"Zapytać o to"_s);
        const int note = at.value(u"index"_s).toInt();
        at = o.ws->pdfAnnotationAt(path, 1, 0.3, 0.21);
        QCOMPARE(at.value(u"kind"_s).toString(), u"highlight"_s);
        QVERIFY(o.ws->pdfAnnotationAt(path, 1, 0.95, 0.95).isEmpty());
        QCOMPARE(o.ws->setPdfAnnotationText(path, 1, note, u"Zapytać o termin"_s), QString());
        QCOMPARE(o.ws->pdfAnnotationAt(path, 1, 0.505, 0.255).value(u"text"_s).toString(), u"Zapytać o termin"_s);
        QCOMPARE(o.ws->removePdfAnnotation(path, 1, at.value(u"index"_s).toInt()), QString());
        QVERIFY(o.ws->pdfAnnotationAt(path, 1, 0.3, 0.21).isEmpty());
        QVERIFY(!o.ws->removePdfAnnotation(path, 1, 42).isEmpty());
        {
            QFile again(o.root + u"/"_s + path);
            QVERIFY(again.open(QIODevice::ReadOnly));
            QCOMPARE(brulion::pdfoutline::readAnnotations(again.readAll()).size(), 1);
        }
        // "Make searchable" before OCR read anything: said, nothing written.
        QVERIFY(o.ws->makePdfSearchable(path).startsWith(u"No recognized text yet"_s));
        // What cannot be: said, nothing written.
        QVERIFY(!o.ws->annotatePdf(u"assets/sejf.pdf"_s, 1, line, u"highlight"_s, QString()).isEmpty());
        QVERIFY(!o.ws->annotatePdf(u"assets/strona.pdf"_s, 1, line, u"highlight"_s, QString()).isEmpty());
        QVERIFY(!o.ws->annotatePdf(path, 999, line, u"highlight"_s, QString()).isEmpty());
        QVERIFY(!o.ws->annotatePdf(path, 1, {}, u"highlight"_s, QString()).isEmpty());
        QVERIFY(!o.ws->annotatePdf(path, 1, line, u"strzałka"_s, QString()).isEmpty());
        QVERIFY(!o.ws->annotatePdf(u"assets/brak.pdf"_s, 1, line, u"highlight"_s, QString()).isEmpty());
        QVERIFY(f.open(QIODevice::ReadOnly));
        QCOMPARE(brulion::pdfoutline::readAnnotations(f.readAll()).size(), 1);
    }

    // A document attachment (DOCX…) read as its text, not its bytes: what its read-only page shows.
    void documentsReadAsText()
    {
        Opened o = open(u"dokumenty"_s);
        QVERIFY(o.ws);
        const QByteArray w = "xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'";
        const QByteArray docx = brulion::io::writeZip(
                {{u"word/document.xml"_s,
                  "<w:document " + w + "><w:body><w:p><w:r><w:t>Zażółć gęślą jaźń</w:t></w:r></w:p>"
                  "<w:p><w:r><w:t>Druga linia</w:t></w:r></w:p></w:body></w:document>"}});
        QVERIFY(writeFile(o.root + u"/assets/Umowa.docx"_s, docx));
        o.ws->finishIndexing();
        bool ok = false;
        QCOMPARE(o.ws->read(u"assets/Umowa.docx"_s, &ok), u"Zażółć gęślą jaźń\nDruga linia"_s);
        QVERIFY(ok);
        // One that is no document after all: said in its place, never its bytes.
        ok = false;
        const QString broken = o.ws->read(u"assets/faktura.docx"_s, &ok);
        QVERIFY(ok);
        QVERIFY2(!broken.contains(u"MZ"_s) && !broken.isEmpty(), qPrintable(broken));
        // Notes and other files as before.
        QCOMPARE(o.ws->read(u"notatka.txt"_s, &ok), u"%PDF-1.4 to jednak tekst"_s);
    }

    void namesAndVersions()
    {
        Opened o = open(u"wersje"_s);
        QVERIFY(o.ws);
        QVERIFY(o.ws->isPdf(u"assets/wykład.pdf"_s));
        QVERIFY(o.ws->isPdf(u"Ćwiczenia.PDF"_s));
        QVERIFY(!o.ws->isPdf(u"Wykład – ćwiczenia.md"_s));
        QCOMPARE(o.ws->pdfViewable(), brulion::platform::pdfAvailable());
        QCOMPARE(o.ws->pdfSearchable(), brulion::platform::pdfTextAvailable());
        const QString before = o.ws->fileVersion(u"assets/wykład.pdf"_s);
        QVERIFY(before.contains(u'-'));
        QVERIFY(before.endsWith(u'-' + QString::number(fixture(u"wyklad.pdf"_s).size())));
        QVERIFY(o.ws->fileVersion(u"assets/brak.pdf"_s).isEmpty());
        QVERIFY(o.ws->fileVersion(u"assets/katalog.pdf"_s).isEmpty());
        // The size as people read it (the viewer's panel when it cannot draw the pages).
        QCOMPARE(o.ws->fileSizeText(u"assets/wykład.pdf"_s),
                 QLocale().formattedDataSize(fixture(u"wyklad.pdf"_s).size(), 1, QLocale::DataSizeTraditionalFormat));
        QVERIFY(o.ws->fileSizeText(u"assets/brak.pdf"_s).isEmpty());
        QVERIFY(o.ws->fileSizeText(u"assets/katalog.pdf"_s).isEmpty());
        QVERIFY(o.ws->fileSizeText(QString()).isEmpty());
        QVERIFY(o.ws->writeAttachment(u"assets/wykład.pdf"_s, fixture(u"tylko-wlasciciel.pdf"_s)));
        QVERIFY(o.ws->fileVersion(u"assets/wykład.pdf"_s) != before);
    }

    void openInOtherApp_data()
    {
        QTest::addColumn<QString>("path");
        QTest::addColumn<QString>("mime"); // "" refused
        QTest::addColumn<QString>("refusal");
        const QString notPdf = u"is not a PDF file"_s;
        const QString notListed = u"does not hand"_s;
        QTest::newRow("a PDF of the notebook") << u"assets/wykład.pdf"_s << u"application/pdf"_s << QString();
        QTest::newRow("a locked PDF") << u"assets/sejf.pdf"_s << u"application/pdf"_s << QString();
        QTest::newRow("a DOCX") << u"assets/Sprawozdanie – źródła.docx"_s
                                << u"application/vnd.openxmlformats-officedocument.wordprocessingml.document"_s
                                << QString();
        QTest::newRow("a text file") << u"notatka.txt"_s << u"text/plain"_s << QString();
        QTest::newRow("leaves the notebook") << u"../poza.pdf"_s << QString() << notPdf;
        QTest::newRow("missing") << u"assets/brak.pdf"_s << QString() << notPdf;
        QTest::newRow("a folder") << u"assets/katalog.pdf"_s << QString() << notPdf;
        QTest::newRow("HTML named .pdf") << u"assets/strona.pdf"_s << QString() << notPdf;
        QTest::newRow("a program named .docx") << u"assets/faktura.docx"_s << QString() << notListed;
        QTest::newRow("a ZIP") << u"assets/archiwum.zip"_s << QString() << notListed;
        QTest::newRow("a note") << u"Wykład – ćwiczenia.md"_s << QString() << notListed;
        QTest::newRow("empty") << QString() << QString() << QString();
    }

    void openInOtherApp()
    {
        QFETCH(QString, path);
        QFETCH(QString, mime);
        QFETCH(QString, refusal);
        const bool handed = !mime.isEmpty();
        Opened o = open(u"otworz"_s);
        QVERIFY(o.ws);
        writeFile(m_tmp.filePath(u"poza.pdf"_s), fixture(u"wyklad.pdf"_s));
        QStringList calls;
        brulion::platform::setOpenFileHook([&calls](const QString &file, const QString &type) {
            calls.append(file + u'|' + type);
            return OpenResult::Opened;
        });
        QSignalSpy errors(o.ws.get(), &Workspace::errorOccurred);
        QCOMPARE(o.ws->canOpenInOtherApp(path), handed);
        QCOMPARE(o.ws->openInOtherApp(path), handed);
        if (handed) {
            QCOMPARE(calls, QStringList{o.ws->absoluteFilePath(path) + u'|' + mime});
            QVERIFY(errors.isEmpty());
        } else {
            QVERIFY(calls.isEmpty());
            if (!path.isEmpty()) {
                QCOMPARE(errors.size(), 1);
                QVERIFY2(errors.first().first().toString().contains(refusal),
                         qPrintable(errors.first().first().toString()));
            }
        }
    }

    void openInOtherAppOutcomes()
    {
        Opened o = open(u"wyniki"_s);
        QVERIFY(o.ws);
        QSignalSpy errors(o.ws.get(), &Workspace::errorOccurred);
        QSignalSpy notices(o.ws.get(), &Workspace::noticeOccurred);
        brulion::platform::setOpenFileHook([](const QString &, const QString &) { return OpenResult::NoApp; });
        QVERIFY(!o.ws->openInOtherApp(u"assets/wykład.pdf"_s));
        QCOMPARE(errors.size(), 1);
        QVERIFY(errors.last().first().toString().contains(u"No app"_s));
        brulion::platform::setOpenFileHook([](const QString &, const QString &) { return OpenResult::Blocked; });
        QVERIFY(o.ws->openInOtherApp(u"assets/wykład.pdf"_s));
        QCOMPARE(notices.size(), 1);
        QVERIFY(notices.last().first().toString().contains(u"downloaded"_s));
        brulion::platform::setOpenFileHook([](const QString &, const QString &) { return OpenResult::Failed; });
        QVERIFY(!o.ws->openInOtherApp(u"assets/wykład.pdf"_s));
        QCOMPARE(errors.size(), 2);
        QVERIFY(errors.last().first().toString().contains(u"wykład.pdf"_s));
        // Another kind: its own wording.
        brulion::platform::setOpenFileHook([](const QString &, const QString &) { return OpenResult::NoApp; });
        QVERIFY(!o.ws->openInOtherApp(u"notatka.txt"_s));
        QVERIFY(errors.last().first().toString().contains(u"notatka.txt"_s));
        brulion::platform::setOpenFileHook([](const QString &, const QString &) { return OpenResult::Blocked; });
        QVERIFY(o.ws->openInOtherApp(u"notatka.txt"_s));
        QVERIFY(notices.last().first().toString().contains(u"the file was downloaded"_s));
    }

    void drawingAfterThePdf()
    {
        Opened o = open(u"rysunek"_s);
        QVERIFY(o.ws);
        const QString note = u"Wykład – ćwiczenia.md"_s;
        const QVariantMap out = o.ws->addDrawingOnPdfPage(
                u"assets/wykład.pdf"_s, preparedDrawing(u"assets/wykład.pdf"_s, 2, u"wykład"_s), note, 1);
        QCOMPARE(out.value(u"path"_s).toString(), u"assets/wykład p. 2.svg"_s);
        QCOMPARE(out.value(u"note"_s).toString(), note);
        QVERIFY(!out.value(u"journal"_s).toBool());
        QVERIFY(QFileInfo(o.root + u"/assets/wykład p. 2.svg"_s).isFile());
        const QString target = o.ws->linkTarget(u"assets/wykład p. 2.svg"_s, note);
        QVERIFY(!target.isEmpty());
        // Right after the PDF's block (after its child), the rest byte for byte.
        QCOMPARE(readFile(o.root + u"/"_s + note),
                 u"- Wstęp\n- Slajdy ![[wykład.pdf]]\n  - uwaga\n- ![[%1]]\n- Dalej\n"_s.arg(target));
        // The same page again: a free name.
        const QVariantMap again = o.ws->addDrawingOnPdfPage(
                u"assets/wykład.pdf"_s, preparedDrawing(u"assets/wykład.pdf"_s, 2, u"wykład"_s), note, 1);
        QCOMPARE(again.value(u"path"_s).toString(), u"assets/wykład p. 2 2.svg"_s);
        // The drawings of page 2 the note embeds (the backdrop's marker), none of page 3.
        const QVariantList onTwo = o.ws->drawingsOnPdfPage(u"assets/wykład.pdf"_s, 2, note);
        QCOMPARE(onTwo.size(), 2);
        QCOMPARE(onTwo.first().toMap().value(u"path"_s).toString(), u"assets/wykład p. 2 2.svg"_s);
        QCOMPARE(onTwo.first().toMap().value(u"name"_s).toString(), u"wykład p. 2 2"_s);
        QVERIFY(o.ws->drawingsOnPdfPage(u"assets/wykład.pdf"_s, 3, note).isEmpty());
        QVERIFY(o.ws->drawingsOnPdfPage(u"assets/sejf.pdf"_s, 2, note).isEmpty());
        QVERIFY(o.ws->drawingsOnPdfPage(u"assets/wykład.pdf"_s, 2, u"brak.md"_s).isEmpty());
    }

    void drawingsOfNeighbouringPages()
    {
        // The drawing editor's previous / next PDF page: the note a drawing belongs to, the new
        // drawing put right after (next) or before (previous) the current one's block.
        Opened o = open(u"strony"_s);
        QVERIFY(o.ws);
        const QString note = u"Wykład – ćwiczenia.md"_s;
        const QString pdf = u"assets/wykład.pdf"_s;
        const QString two = o.ws->addDrawingOnPdfPage(pdf, preparedDrawing(pdf, 2, u"wykład"_s), note, 1)
                                    .value(u"path"_s)
                                    .toString();
        QCOMPARE(two, u"assets/wykład p. 2.svg"_s);
        // The note it was opened from — read now, before the index has seen the embed —, else the
        // first that links to it; none for a drawing nothing embeds.
        QCOMPARE(o.ws->noteOfDrawing(two, note), note);
        QTRY_COMPARE(o.ws->noteOfDrawing(two, QString()), note);
        QCOMPARE(o.ws->noteOfDrawing(two, u"Brak.md"_s), note);
        QCOMPARE(o.ws->noteOfDrawing(u"assets/nic.svg"_s, QString()), QString());
        QCOMPARE(o.ws->noteOfDrawing(QString(), note), QString());

        const QVariantMap three = o.ws->addDrawingBeside(two, preparedDrawing(pdf, 3, u"wykład"_s), note, false);
        QCOMPARE(three.value(u"path"_s).toString(), u"assets/wykład p. 3.svg"_s);
        QCOMPARE(three.value(u"note"_s).toString(), note);
        QVERIFY(!three.value(u"journal"_s).toBool());
        const QVariantMap one = o.ws->addDrawingBeside(two, preparedDrawing(pdf, 1, u"wykład"_s), note, true);
        QCOMPARE(one.value(u"path"_s).toString(), u"assets/wykład p. 1.svg"_s);
        const auto target = [&](const QString &path) { return o.ws->linkTarget(path, note); };
        QCOMPARE(readFile(o.root + u"/"_s + note),
                 u"- Wstęp\n- Slajdy ![[wykład.pdf]]\n  - uwaga\n- ![[%1]]\n- ![[%2]]\n- ![[%3]]\n- Dalej\n"_s.arg(
                         target(u"assets/wykład p. 1.svg"_s), target(two), target(u"assets/wykład p. 3.svg"_s)));
        // Found again by page.
        QCOMPARE(o.ws->drawingsOnPdfPage(pdf, 3, note).size(), 1);
        QCOMPARE(o.ws->drawingsOnPdfPage(pdf, 1, note).first().toMap().value(u"path"_s).toString(),
                 u"assets/wykład p. 1.svg"_s);
        // No note: today's journal; a failed item: nothing.
        const QVariantMap alone = o.ws->addDrawingBeside(two, preparedDrawing(pdf, 3, u"wykład"_s), QString(), false);
        QVERIFY(alone.value(u"journal"_s).toBool());
        QSignalSpy errors(o.ws.get(), &Workspace::errorOccurred);
        QVariantMap broken = preparedDrawing(pdf, 4, u"wykład"_s);
        broken.insert(u"error"_s, u"pdf"_s);
        QVERIFY(o.ws->addDrawingBeside(two, broken, note, false).isEmpty());
        QVERIFY(o.ws->addDrawingBeside(QString(), preparedDrawing(pdf, 4, u"wykład"_s), note, false).isEmpty());
        QCOMPARE(errors.size(), 2);
    }

    void drawingIntoTheJournal()
    {
        Opened o = open(u"dziennik"_s);
        QVERIFY(o.ws);
        // Opened from the tree: no note.
        const QVariantMap out = o.ws->addDrawingOnPdfPage(
                u"assets/wykład.pdf"_s, preparedDrawing(u"assets/wykład.pdf"_s, 1, u"wykład"_s), QString(), -1);
        QVERIFY(out.value(u"journal"_s).toBool());
        const QString journal = out.value(u"note"_s).toString();
        QCOMPARE(journal, o.ws->journalPath(u"2026-11-01"_s));
        QVERIFY(readFile(o.root + u"/"_s + journal).contains(u"![["_s));
        QVERIFY(readFile(o.root + u"/"_s + journal).contains(u"p. 1"_s));
        // The note went meanwhile: the journal too.
        const QVariantMap gone = o.ws->addDrawingOnPdfPage(
                u"assets/wykład.pdf"_s, preparedDrawing(u"assets/wykład.pdf"_s, 3, u"wykład"_s), u"Usunięta.md"_s, 4);
        QVERIFY(gone.value(u"journal"_s).toBool());
        QVERIFY(readFile(o.root + u"/"_s + journal).contains(u"p. 3"_s));
    }

    void failedItemRefused()
    {
        Opened o = open(u"blad"_s);
        QVERIFY(o.ws);
        QSignalSpy errors(o.ws.get(), &Workspace::errorOccurred);
        QVariantMap broken = preparedDrawing(u"assets/sejf.pdf"_s, 1, u"sejf"_s);
        broken.insert(u"error"_s, u"locked"_s);
        QVERIFY(o.ws->addDrawingOnPdfPage(u"assets/sejf.pdf"_s, broken, u"Wykład – ćwiczenia.md"_s, 1).isEmpty());
        QCOMPARE(errors.size(), 1);
        QVERIFY(o.ws->addDrawingOnPdfPage(u"assets/sejf.pdf"_s, {}, u"Wykład – ćwiczenia.md"_s, 1).isEmpty());
        QCOMPARE(readFile(o.root + u"/Wykład – ćwiczenia.md"_s),
                 u"- Wstęp\n- Slajdy ![[wykład.pdf]]\n  - uwaga\n- Dalej\n"_s);
    }

    void thumbnails()
    {
        Opened o = open(u"miniatury"_s);
        QVERIFY(o.ws);
        if (!brulion::platform::pdfAvailable()) {
            QCOMPARE(o.ws->pdfThumbnail(u"assets/wykład.pdf"_s, 1).value(u"state"_s).toString(), u"unsupported"_s);
            return;
        }
        QSignalSpy changed(o.ws.get(), &Workspace::pdfThumbnailChanged);
        QCOMPARE(o.ws->pdfThumbnail(u"assets/wykład.pdf"_s, 1).value(u"state"_s).toString(), u"loading"_s);
        QTRY_VERIFY_WITH_TIMEOUT(!changed.isEmpty(), 20000);
        QCOMPARE(changed.first().first().toString(), u"assets/wykład.pdf"_s);
        const QVariantMap ready = o.ws->pdfThumbnail(u"assets/wykład.pdf"_s, 1);
        QCOMPARE(ready.value(u"state"_s).toString(), u"ready"_s);
        QVERIFY(ready.value(u"url"_s).toUrl().isLocalFile());
        QVERIFY(ready.value(u"url"_s).toUrl().toLocalFile().startsWith(m_tmp.filePath(u"miniatury-thumbs"_s)));
        QCOMPARE(ready.value(u"pages"_s).toInt(), 3);
        QVERIFY(ready.value(u"width"_s).toInt() > 0);
        QVERIFY(ready.value(u"pageHeight"_s).toDouble() > ready.value(u"pageWidth"_s).toDouble());
        // A locked PDF: failed, with its reason.
        changed.clear();
        o.ws->pdfThumbnail(u"assets/sejf.pdf"_s, 1);
        QTRY_VERIFY_WITH_TIMEOUT(!changed.isEmpty(), 20000);
        const QVariantMap locked = o.ws->pdfThumbnail(u"assets/sejf.pdf"_s, 1);
        QCOMPARE(locked.value(u"state"_s).toString(), u"failed"_s);
        QVERIFY(locked.value(u"locked"_s).toBool());
        QVERIFY(locked.value(u"error"_s).toString().contains(u"password"_s));
        // A missing file fails at once.
        QCOMPARE(o.ws->pdfThumbnail(u"assets/brak.pdf"_s, 1).value(u"state"_s).toString(), u"failed"_s);
        // The file changed: told again (a new mtime is a new thumbnail). Brulion's own write closes
        // the idle reader the thumbnail left open first (Windows cannot replace an open file).
        changed.clear();
        QVERIFY(brulion::pdfview::PdfReaderPool::instance().idleCount() > 0);
        QVERIFY(o.ws->writeAttachment(u"assets/wykład.pdf"_s, fixture(u"tylko-wlasciciel.pdf"_s)));
        QTRY_VERIFY_WITH_TIMEOUT(!changed.isEmpty(), 5000);
        QCOMPARE(changed.first().first().toString(), u"assets/wykład.pdf"_s);
    }
};

QTEST_MAIN(TestWorkspacePdf)
#include "tst_workspace_pdf.moc"
