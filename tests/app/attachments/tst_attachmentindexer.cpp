// The attachments' text for the whole-notebook search (src/app/attachments/attachmentindexer.h;
// docs/UI.md "Searching attachments") on a notebook in a temporary folder with the fixtures of
// tests/data (a text PDF with Polish text, a scanned PDF page, a whiteboard's picture): the PDF's text
// layer found by page with excerpts, scans and pictures by their names only while OCR is off; the
// device cache (records by content hash, the notebook's manifest) reused after a restart without
// reading a file again, a renamed file's text following it unread, a changed file read again, a
// removed one gone; turned off; OCR (skipped without Tesseract's Polish and English models):
// pictures and scanned pages found by their words, highlights and the PDF viewer's lookup, pause and
// resume, OCR languages changed, the cache cleared. Pure helpers: EXIF orientations back to the
// file's pixels, the pages' OCR resolution, which files are read.
#include "attachmentindexer.h"
#include "ocr.h"
#include "pdfpages.h"
#include "pdfrenderpool.h"

#include "testtiming.h"
#include "exifjpeg.h"
#include "attachments/documenttext.h"
#include "attachments/manifest.h"
#include "attachments/record.h"
#include "io/zip.h"
#include "text/text.h"
#include "vault/vault.h"

#include <QBuffer>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QImage>
#include <QImageIOHandler>
#include <QImageReader>
#include <QPageSize>
#include <QPainter>
#include <QPdfWriter>
#include <QRandomGenerator>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::attachsearch;
using attachments::AttachmentSearch;
using attachments::Kind;

namespace {

QString data(const QString &name)
{
    return QStringLiteral(BRULION_TEST_DATA) + u'/' + name;
}

QByteArray bytesOf(const QString &file)
{
    QFile f(file);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

const AttachmentSearch::Hit *hitFor(const QList<AttachmentSearch::Hit> &hits, const QString &path)
{
    for (const AttachmentSearch::Hit &h : hits) {
        if (h.path == path)
            return &h;
    }
    return nullptr;
}

/// Wait (the event loop running) until `ready`, at most `ms` (× the sanitizer build's slowdown).
template<typename Ready>
bool waitFor(Ready ready, int ms = 60000)
{
    return QTest::qWaitFor(ready, ms * BRULION_TEST_SLOWDOWN);
}

/// The process's peak resident memory (VmHWM, KiB; 0 elsewhere than Linux).
qint64 peakKib()
{
    QFile status(u"/proc/self/status"_s);
    if (!status.open(QIODevice::ReadOnly))
        return 0;
    for (const QByteArray &line : status.readAll().split('\n')) {
        if (line.startsWith("VmHWM:"))
            return line.mid(6).trimmed().split(' ').value(0).toLongLong();
    }
    return 0;
}

/// The peak resident memory counted again from now (Linux: /proc/self/clear_refs "5").
void resetPeak()
{
    QFile refs(u"/proc/self/clear_refs"_s);
    if (refs.open(QIODevice::WriteOnly))
        refs.write("5");
}

bool ocrHere()
{
    return platform::ocrAvailable() && platform::ocrLanguages().contains(u"pol"_s)
           && platform::ocrLanguages().contains(u"eng"_s);
}

/// Every record file of the cache with its modification time (ms).
QHash<QString, qint64> records(const QString &dir)
{
    QHash<QString, qint64> out;
    for (const QFileInfo &fi : QDir(dir).entryInfoList({u"*.bat"_s}, QDir::Files))
        out.insert(fi.fileName(), fi.lastModified().toMSecsSinceEpoch());
    return out;
}

} // namespace

class TestAttachmentIndexer : public QObject {
    Q_OBJECT

private:
    QTemporaryDir m_dir;
    QString m_root;
    QString m_cache;
    QString m_manifest;
    std::unique_ptr<Vault> m_vault;
    std::unique_ptr<AttachmentIndexer> m_indexer;

    const QString Lecture = u"assets/Wykład – ćwiczenia.pdf"_s;
    const QString Scan = u"assets/skan.pdf"_s;
    const QString Board = u"zdjęcia/tablica.png"_s;

    void openIndexer(bool ocr = false)
    {
        m_indexer = std::make_unique<AttachmentIndexer>();
        m_indexer->setUiLanguage(u"pl"_s);
        m_indexer->setOcrEnabled(ocr);
        m_indexer->attach(m_vault.get(), m_cache, m_manifest);
        m_indexer->start(0);
    }
    bool waitIdle(int ms = 60000)
    {
        return waitFor([this] { return m_indexer->idle(); }, ms);
    }
    /// The OCR engine's probe has come back (the indexer asks on a thread of its own).
    bool waitProbed()
    {
        return waitFor([this] { return m_indexer->ocrUnavailableReason() != u"probing"_s; }, 30000);
    }

private Q_SLOTS:
    void initTestCase()
    {
        QVERIFY(m_dir.isValid());
        m_root = m_dir.filePath(u"Notatki"_s);
        m_cache = m_dir.filePath(u"cache/attachment-text"_s);
        m_manifest = m_cache + u"/notebooks/test.manifest"_s;
        QVERIFY(QDir().mkpath(m_root + u"/assets"_s));
        QVERIFY(QDir().mkpath(m_root + u"/zdjęcia"_s));
        QVERIFY(QFile::copy(data(u"pdf/wyklad.pdf"_s), m_root + u'/' + Lecture));
        QVERIFY(QFile::copy(data(u"attachments/skan.pdf"_s), m_root + u'/' + Scan));
        QVERIFY(QFile::copy(data(u"attachments/tablica.png"_s), m_root + u'/' + Board));
        QFile note(m_root + u"/Notatka.md"_s);
        QVERIFY(note.open(QIODevice::WriteOnly));
        note.write("# Notatka\n- żółw w notatce\n");
        note.close();
        m_vault = std::make_unique<Vault>(m_root);
        QVERIFY(m_vault->open());
    }

    void cleanup()
    {
        // (Each test leaves the indexer it made running for the next one only when it says so.)
    }

    void helpers()
    {
        QVERIFY(isSearchableAttachment(u"a/b.pdf"_s));
        QVERIFY(isSearchableAttachment(u"Zdjęcie.JPG"_s));
        QVERIFY(isSearchableAttachment(u"x.webp"_s));
        QVERIFY(isSearchableAttachment(u"umowy/Umowa.docx"_s));
        QVERIFY(isSearchableAttachment(u"Wykład.PPTX"_s));
        QVERIFY(isSearchableAttachment(u"opis.odt"_s));
        QVERIFY(isSearchableAttachment(u"książka.epub"_s));
        QVERIFY(!isSearchableAttachment(u"makro.docm"_s));
        QVERIFY(isSearchableAttachment(u"stare.doc"_s));
        QVERIFY(isSearchableAttachment(u"Wykład.PPT"_s));
        QVERIFY(!isSearchableAttachment(u"szablon.dot"_s));
        QVERIFY(!isSearchableAttachment(u".trash/Umowa.docx"_s));
        QVERIFY(!isSearchableAttachment(u"Umowa.sync-conflict-20260101-120000-ABCDEFG.docx"_s));
        QVERIFY(!isSearchableAttachment(u"rysunek.svg"_s));
        QVERIFY(!isSearchableAttachment(u"anim.gif"_s));
        QVERIFY(!isSearchableAttachment(u"Notatka.md"_s));
        QVERIFY(!isSearchableAttachment(u".trash/stary.pdf"_s));
        QVERIFY(!isSearchableAttachment(u"wykład.sync-conflict-20260101-120000-ABCDEFG.pdf"_s));

        // ~300 dpi, the long side within 1000…4200.
        const QSize a4 = ocrPagePixels(QSizeF(595.28, 841.89));
        QVERIFY2(qAbs(a4.width() - 2480) <= 1 && qAbs(a4.height() - 3508) <= 1,
                 qPrintable(u"%1×%2"_s.arg(a4.width()).arg(a4.height())));
        QCOMPARE(std::max(ocrPagePixels(QSizeF(5000, 3000)).width(), ocrPagePixels(QSizeF(5000, 3000)).height()), 4200);
        QCOMPARE(std::max(ocrPagePixels(QSizeF(50, 30)).width(), ocrPagePixels(QSizeF(50, 30)).height()), 1000);
        QVERIFY(ocrPagePixels(QSizeF()).isEmpty());

        // A document page's pictures: that page's, at most MaxPicturesPerPage of them.
        attachments::DocumentText text;
        text.pictures = {{1, u"a.png"_s}, {2, u"b.png"_s}, {1, u"c.png"_s}};
        QCOMPARE(picturesOn(text, 1), (QStringList{u"a.png"_s, u"c.png"_s}));
        QCOMPARE(picturesOn(text, 3), QStringList());
        for (int i = 0; i < AttachmentIndexer::MaxPicturesPerPage + 5; ++i)
            text.pictures.append({3, u"p%1.png"_s.arg(i)});
        QCOMPARE(picturesOn(text, 3).size(), AttachmentIndexer::MaxPicturesPerPage);
        QCOMPARE(picturesOn(text, 3).last(), u"p%1.png"_s.arg(AttachmentIndexer::MaxPicturesPerPage - 1));
        // Its page: its own text, then the pictures', a blank line apart; nothing read: failed.
        const attachments::Page page = documentPageFromOcr(u" Wstęp \n"_s, {u"tablica"_s, u"żółw"_s}, true, u"pol"_s);
        QCOMPARE(page.text, u"Wstęp\n\ntablica\n\nżółw"_s);
        QCOMPARE(page.source, attachments::PageSource::Ocr);
        QCOMPARE(page.ocrLanguages, u"pol"_s);
        QVERIFY(page.words.isEmpty());
        QCOMPARE(documentPageFromOcr(QString(), {u"tylko obraz"_s}, true, u"pol"_s).text, u"tylko obraz"_s);
        QCOMPARE(documentPageFromOcr(u"Wstęp"_s, {}, false, u"pol"_s).source, attachments::PageSource::OcrFailed);
        QCOMPARE(documentPageFromOcr(u"Wstęp"_s, {}, false, u"pol"_s).text, u"Wstęp"_s);
    }

    /// DOCX, PPTX, ODT and EPUB files of a notebook of their own: read without any PDF renderer or OCR,
    /// by slide / part, the cache reused, a rename followed, a change read again; a damaged, an
    /// encrypted, a bomb-like and a too large file found by its name only.
    void documents()
    {
        QTemporaryDir dir;
        QVERIFY(dir.isValid());
        const QString root = dir.filePath(u"Notatki"_s);
        const QString cache = dir.filePath(u"cache/attachment-text"_s);
        const QString manifest = cache + u"/notebooks/doc.manifest"_s;
        QVERIFY(QDir().mkpath(root + u"/Dokumenty"_s));
        const auto put = [&root](const QString &path, const QByteArray &bytes) {
            QFile f(root + u'/' + path);
            QVERIFY(QDir().mkpath(QFileInfo(f).absolutePath()));
            QVERIFY(f.open(QIODevice::WriteOnly));
            QCOMPARE(f.write(bytes), bytes.size());
        };
        const QString wns = u"xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'"_s;
        const QString ans = u"xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' "
                            "xmlns:p='http://schemas.openxmlformats.org/presentationml/2006/main'"_s;
        const auto entry = [](const QString &path, const QString &xml) { return io::FileEntry{path, xml.toUtf8()}; };
        const auto word = [&](const QString &text) {
            return io::writeZip({entry(u"word/document.xml"_s,
                                       u"<w:document "_s + wns + u"><w:body><w:p><w:r><w:t>"_s + text
                                               + u"</w:t></w:r></w:p></w:body></w:document>"_s)});
        };
        const auto slide = [&](const QString &text) {
            return u"<p:sld "_s + ans + u"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>"_s + text
                   + u"</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"_s;
        };
        const QString Contract = u"Dokumenty/Umowa o dzieło.docx"_s;
        const QString Slides = u"Wykłady/Algebra.pptx"_s;
        const QString Text = u"Dokumenty/Opis.odt"_s;
        const QString Book = u"Książki/Powieść.epub"_s;
        const QString Broken = u"Dokumenty/Zepsuty.docx"_s;
        const QString Locked = u"Dokumenty/Szyfrowany.docx"_s;
        const QString Bomb = u"Dokumenty/Bomba.docx"_s;
        const QString Huge = u"Dokumenty/Ogromny.docx"_s;
        put(Contract, word(u"Umowa o dzieło: żółw zielony przechodzi przez łąkę"_s));
        put(Slides,
            io::writeZip({entry(u"ppt/slides/slide1.xml"_s, slide(u"Wstęp do algebry"_s)),
                          entry(u"ppt/slides/slide2.xml"_s, slide(u"Macierze, wyznaczniki i gęślą jaźń"_s))}));
        put(Text,
            io::writeZip({entry(u"content.xml"_s,
                                u"<office:document-content xmlns:office='urn:oasis:names:tc:opendocument:xmlns:office:1.0' "
                                 "xmlns:text='urn:oasis:names:tc:opendocument:xmlns:text:1.0'><office:body><office:text>"
                                 "<text:p>Opis łódki wąskiej</text:p></office:text></office:body></office:document-content>"_s)}));
        put(Book,
            io::writeZip({{u"mimetype"_s, "application/epub+zip"},
                          entry(u"a.xhtml"_s, u"<html><body><p>Pewien wąż spotkał jeża</p></body></html>"_s)}));
        put(Broken, QByteArray("to nie jest archiwum ZIP, tylko tekst z ąęś"));
        // Word's and PowerPoint's own old formats (tests/data/office).
        const QString OldWord = u"Dokumenty/Sprawozdanie 2003.doc"_s;
        const QString OldSlides = u"Wykłady/Stare slajdy.ppt"_s;
        put(OldWord, bytesOf(data(u"office/stary.doc"_s)));
        put(OldSlides, bytesOf(data(u"office/slajdy.ppt"_s)));
        put(Locked, QByteArray("\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") + QByteArray(2000, '\0'));
        QString bomb = u"<w:document "_s + wns + u"><w:body><w:p><w:r><w:t>"_s + QString(64 << 20, u'a')
                       + u"</w:t></w:r></w:p></w:body></w:document>"_s;
        put(Bomb, io::writeZip({entry(u"word/document.xml"_s, bomb)}));
        bomb.clear();
        {
            // A file over the limit: sparse where the file system allows (else the test skips this part).
            QFile huge(root + u'/' + Huge);
            QVERIFY(huge.open(QIODevice::WriteOnly));
            huge.write(word(u"ukryty żółw"_s));
            if (!huge.resize(attachments::DocumentLimits().maxFileBytes + 1000))
                QVERIFY(huge.resize(100)); // (then it is small: read as damaged)
        }
        Vault vault(root);
        QVERIFY(vault.open());
        const auto open = [&] {
            auto indexer = std::make_unique<AttachmentIndexer>();
            indexer->setUiLanguage(u"pl"_s);
            indexer->attach(&vault, cache, manifest);
            indexer->start(0);
            return indexer;
        };
        std::unique_ptr<AttachmentIndexer> indexer = open();
        QVERIFY(waitFor([&] { return indexer->idle(); }));
        QCOMPARE(indexer->state(), u"idle"_s);
        QCOMPARE(indexer->indexedFiles(), 10);
        // A text and a slide, by Polish words, diacritics optional.
        QList<AttachmentSearch::Hit> hits = indexer->search(u"zolw lake"_s, 10);
        const AttachmentSearch::Hit *contract = hitFor(hits, Contract);
        QVERIFY(contract);
        QCOMPARE(contract->kind, Kind::Docx);
        QCOMPARE(contract->page, 1);
        QCOMPARE(contract->pageCount, 1);
        QVERIFY(!contract->ocr && !contract->nameOnly);
        QVERIFY2(contract->excerpt.contains(u"żółw zielony"_s), qPrintable(contract->excerpt));
        QVERIFY2(!contract->find.isEmpty(), "what to show the hit with");
        hits = indexer->search(u"gesla jazn"_s, 10);
        const AttachmentSearch::Hit *slides = hitFor(hits, Slides);
        QVERIFY(slides);
        QCOMPARE(slides->kind, Kind::Pptx);
        QCOMPARE(slides->page, 2); // (the second slide)
        QCOMPARE(slides->pageCount, 2);
        QVERIFY(slides->excerpt.contains(u"Macierze"_s));
        QCOMPARE(hitFor(indexer->search(u"lodki"_s, 10), Text)->kind, Kind::Odt);
        QCOMPARE(hitFor(indexer->search(u"jeza waz"_s, 10), Book)->kind, Kind::Epub);
        const QList<AttachmentSearch::Hit> oldWordHits = indexer->search(u"sprawozdanie roczne"_s, 10);
        const AttachmentSearch::Hit *oldWord = hitFor(oldWordHits, OldWord);
        QVERIFY(oldWord);
        QCOMPARE(oldWord->kind, Kind::Doc);
        QVERIFY(hitFor(indexer->search(u"przypisu o wezu"_s, 10), OldWord));
        const QList<AttachmentSearch::Hit> oldSlidesHits = indexer->search(u"wyznaczniki"_s, 10);
        const AttachmentSearch::Hit *oldSlides = hitFor(oldSlidesHits, OldSlides);
        QVERIFY(oldSlides);
        QCOMPARE(oldSlides->kind, Kind::Ppt);
        QCOMPARE(oldSlides->page, 2);
        QCOMPARE(oldSlides->pageCount, 3);
        // Kinds: documents are not PDFs; the filter's words.
        QVERIFY(hitFor(indexer->search(u"zolw"_s, 10, attachments::Scope::Documents), Contract));
        QVERIFY(!hitFor(indexer->search(u"zolw"_s, 10, attachments::Scope::Pdf), Contract));
        QVERIFY(!hitFor(indexer->search(u"zolw"_s, 10, attachments::Scope::Pictures), Contract));
        // The page as the cache holds it.
        const std::optional<attachments::Page> page = indexer->page(Slides, 2);
        QVERIFY(page && page->source == attachments::PageSource::TextLayer && page->text.contains(u"wyznaczniki"_s));
        // A damaged, an encrypted, a bomb-like and a too large file: found by name only, nothing of
        // their bytes in the index.
        for (const QString &path : {Broken, Locked, Bomb, Huge}) {
            const QList<AttachmentSearch::Hit> found = indexer->search(QFileInfo(path).completeBaseName(), 10);
            const AttachmentSearch::Hit *hit = hitFor(found, path); // (a pointer into `found`)
            QVERIFY2(hit && hit->nameOnly, qPrintable(path));
        }
        QVERIFY(!hitFor(indexer->search(u"ukryty"_s, 10), Huge));
        QVERIFY(!hitFor(indexer->search(u"aaaaaaaa"_s, 10), Bomb));
        // Records: one per readable content (and the damaged ones'), kept after the indexer goes.
        const QHash<QString, qint64> before = records(cache);
        QVERIFY(before.size() >= 5);
        indexer.reset();
        QVERIFY(QFileInfo::exists(manifest));

        // Again: nothing read again.
        QTest::qWait(20);
        indexer = open();
        QVERIFY(waitFor([&] { return indexer->idle(); }));
        QVERIFY(hitFor(indexer->search(u"zolw"_s, 10), Contract));
        QCOMPARE(records(cache), before);

        // Renamed: the text follows.
        const QString moved = u"Dokumenty/Umowa (stara).docx"_s;
        QVERIFY(vault.rename(Contract, moved));
        QVERIFY(waitFor([&] { return hitFor(indexer->search(u"zolw"_s, 10), moved) != nullptr; }));
        QVERIFY(!hitFor(indexer->search(u"zolw"_s, 10), Contract));
        QVERIFY(waitFor([&] { return indexer->idle(); }));
        QCOMPARE(records(cache), before);
        // Changed: read again.
        QVERIFY(vault.writeBinary(moved, word(u"Aneks: kowalska jaźń i wąż"_s)));
        QVERIFY(waitFor([&] { return hitFor(indexer->search(u"kowalska"_s, 10), moved) != nullptr; }));
        QVERIFY(!hitFor(indexer->search(u"zolw"_s, 10), moved));
        // Removed: gone.
        QVERIFY(vault.remove(moved));
        QVERIFY(waitFor([&] { return !indexer->index().contains(moved); }));
        // Turned off: nothing found.
        indexer->setEnabled(false);
        QVERIFY(indexer->search(u"algebry"_s, 10).isEmpty());
        indexer->setEnabled(true);
        QVERIFY(waitFor([&] { return indexer->idle(); }));
        QVERIFY(hitFor(indexer->search(u"algebry"_s, 10), Slides));
        QVERIFY(AttachmentIndexer::documentTextAvailable());
    }

    void orientations_data()
    {
        QTest::addColumn<int>("orientation");
        for (int exif = 1; exif <= 8; ++exif)
            QTest::addRow("EXIF %d", exif) << exif;
    }
    void orientations()
    {
        // A 5 × 3 grid of 16-pixel cells with one red cell, stored as a JPEG with that EXIF
        // orientation and read upright by Qt's reader (as a note and the picture view show it):
        // the red cell's box on the file's pixels lands where the shown picture has it.
        QFETCH(int, orientation);
        constexpr int Cell = 16;
        QImage raw(5 * Cell, 3 * Cell, QImage::Format_RGB32);
        raw.fill(Qt::white);
        QPainter(&raw).fillRect(QRect(1 * Cell, 0, Cell, Cell), Qt::red);
        QBuffer jpeg;
        jpeg.setData(brulion::test::exifOrientedJpeg(raw, quint16(orientation)));
        jpeg.open(QIODevice::ReadOnly);
        QImageReader reader(&jpeg, "jpeg");
        reader.setAutoTransform(true);
        const QImage shown = reader.read();
        QVERIFY(!shown.isNull());
        QCOMPARE(reader.transformation() == QImageIOHandler::TransformationNone, orientation == 1);
        const int columns = shown.width() / Cell;
        const int rows = shown.height() / Cell;
        QPoint red(-1, -1);
        for (int y = 0; y < rows; ++y) {
            for (int x = 0; x < columns; ++x) {
                if (qGreen(shown.pixel(x * Cell + Cell / 2, y * Cell + Cell / 2)) < 128)
                    red = QPoint(x, y);
            }
        }
        QVERIFY(red.x() >= 0);
        const QRectF box =
                orientedBox(QRectF(1.0 / 5, 0, 1.0 / 5, 1.0 / 3), int(reader.transformation().toInt()));
        const QRectF expected(qreal(red.x()) / columns, qreal(red.y()) / rows, 1.0 / columns, 1.0 / rows);
        QVERIFY2(qAbs(box.left() - expected.left()) < 1e-9 && qAbs(box.top() - expected.top()) < 1e-9
                         && qAbs(box.width() - expected.width()) < 1e-9
                         && qAbs(box.height() - expected.height()) < 1e-9,
                 qPrintable(u"%1,%2 %3×%4"_s.arg(box.left()).arg(box.top()).arg(box.width()).arg(box.height())));
    }

    void olderRecordsUpgraded()
    {
        // Version 1 kept a picture's OCR boxes on the file's own pixels: turned, as the picture
        // shows; a PDF's boxes and text stay. The current version is left as it is.
        attachments::Word word{0, 4, QRectF(0.1, 0.2, 0.3, 0.1)};
        attachments::Record picture;
        picture.kind = attachments::Kind::Picture;
        picture.extractor = 1;
        picture.pageCount = 1;
        picture.pages = {attachments::Page{attachments::PageSource::Ocr, u"łąka"_s, u"pol"_s, {word}}};
        const int quarter = int(QImageIOHandler::TransformationRotate90);
        const attachments::Record upgraded = upgradedRecord(picture, quarter);
        QCOMPARE(upgraded.extractor, AttachmentIndexer::ExtractorVersion);
        QCOMPARE(upgraded.pages.constFirst().text, u"łąka"_s);
        QCOMPARE(upgraded.pages.constFirst().words.constFirst().box, orientedBox(word.box, quarter));
        QVERIFY(upgraded.pages.constFirst().words.constFirst().box != word.box);
        attachments::Record pdf = picture;
        pdf.kind = attachments::Kind::Pdf;
        const attachments::Record pdfUpgraded = upgradedRecord(pdf, quarter);
        QCOMPARE(pdfUpgraded.extractor, AttachmentIndexer::ExtractorVersion);
        QCOMPARE(pdfUpgraded.pages, pdf.pages);
        QCOMPARE(upgradedRecord(upgraded, quarter), upgraded);
        // Version 2 read no pictures in documents: a document's record stays as old (read again),
        // a PDF's and a picture's come up as they are.
        attachments::Record document = pdf;
        document.kind = attachments::Kind::Docx;
        document.extractor = 2;
        QCOMPARE(upgradedRecord(document, 0).extractor, 2u);
        document.extractor = 1;
        QCOMPARE(upgradedRecord(document, 0).extractor, 2u);
        pdf.extractor = 2;
        QCOMPARE(upgradedRecord(pdf, quarter).extractor, AttachmentIndexer::ExtractorVersion);
        QCOMPARE(upgradedRecord(pdf, quarter).pages, pdf.pages);
    }

    void textLayer()
    {
        if (!platform::pdfTextAvailable())
            QSKIP("this build reads no PDF text");
        openIndexer();
        QVERIFY(waitIdle());
        QCOMPARE(m_indexer->state(), u"idle"_s);
        // No PDF kept open once read (Windows refuses to rename or replace an open file).
        QCOMPARE(pdfview::PdfReaderPool::instance().idleCount(), 0);
        // Page 3 of the lecture, diacritics optional.
        QList<AttachmentSearch::Hit> hits = m_indexer->search(u"zolw"_s, 10);
        const AttachmentSearch::Hit *lecture = hitFor(hits, Lecture);
        QVERIFY(lecture);
        QCOMPARE(lecture->kind, Kind::Pdf);
        QCOMPARE(lecture->page, 3);
        QCOMPARE(lecture->pageCount, 3);
        QVERIFY2(lecture->excerpt.contains(u"żółw"_s), qPrintable(lecture->excerpt));
        QCOMPARE(lecture->find, u"żółw"_s);
        QVERIFY(!lecture->ocr);
        // A phrase on page 1.
        hits = m_indexer->search(u"gesla jazn"_s, 10);
        QVERIFY(hitFor(hits, Lecture) && hitFor(hits, Lecture)->page == 1);
        // The scan and the picture: by their names only while OCR is off.
        QVERIFY(!hitFor(m_indexer->search(u"calka"_s, 10), Scan));
        hits = m_indexer->search(u"tablica"_s, 10);
        QVERIFY(hitFor(hits, Board) && hitFor(hits, Board)->nameOnly);
        QVERIFY(hitFor(m_indexer->search(u"skan"_s, 10), Scan));
        // Kinds.
        QVERIFY(!hitFor(m_indexer->search(u"zolw"_s, 10, attachments::Scope::Pictures), Lecture));
        QCOMPARE(m_indexer->indexedFiles(), 3);
        QCOMPARE(m_indexer->indexedPages(), 2); // (the lecture's pages 1 and 3: the slide has no text)
        // The page as the cache holds it.
        const std::optional<attachments::Page> page = m_indexer->page(Lecture, 3);
        QVERIFY(page && page->source == attachments::PageSource::TextLayer);
        QVERIFY(m_indexer->page(Lecture, 2)
                && m_indexer->page(Lecture, 2)->source == attachments::PageSource::NeedsOcr);
        // Records of the two PDFs, the manifest once the indexer goes.
        QCOMPARE(records(m_cache).size(), 2);
        m_indexer.reset();
        QVERIFY(QFileInfo::exists(m_manifest));
    }

    void reusedAfterRestart()
    {
        if (!platform::pdfTextAvailable())
            QSKIP("this build reads no PDF text");
        const QHash<QString, qint64> before = records(m_cache);
        QVERIFY(!before.isEmpty());
        QTest::qWait(20); // (a record written again would have a later time)
        openIndexer();
        QVERIFY(waitIdle());
        QVERIFY(hitFor(m_indexer->search(u"zolw"_s, 10), Lecture));
        QCOMPARE(records(m_cache), before); // nothing read again
    }

    void followsChanges()
    {
        if (!platform::pdfTextAvailable())
            QSKIP("this build reads no PDF text");
        QVERIFY(m_indexer);
        const QHash<QString, qint64> before = records(m_cache);
        QSignalSpy changed(m_indexer.get(), &AttachmentIndexer::contentChanged);
        // Renamed: the text follows, nothing read.
        const QString moved = u"Archiwum/Wykład 3.pdf"_s;
        QVERIFY(m_vault->createFolder(u"Archiwum"_s));
        QVERIFY(m_vault->rename(Lecture, moved));
        QVERIFY(waitFor([&] { return hitFor(m_indexer->search(u"zolw"_s, 10), moved) != nullptr; }));
        QVERIFY(!hitFor(m_indexer->search(u"zolw"_s, 10), Lecture));
        QVERIFY(waitIdle());
        QCOMPARE(records(m_cache), before);
        QVERIFY(changed.count() > 0 || changed.wait());
        // Changed: read again (another text).
        QVERIFY(m_vault->writeBinary(moved, bytesOf(data(u"attachments/skan.pdf"_s))));
        QVERIFY(waitFor([&] { return hitFor(m_indexer->search(u"zolw"_s, 10), moved) == nullptr; }));
        QVERIFY(waitIdle());
        // Removed: gone.
        QVERIFY(m_vault->remove(moved));
        QVERIFY(waitFor([&] { return !m_indexer->index().contains(moved); }));
        // Back as it was for the next tests.
        QVERIFY(m_vault->writeBinary(Lecture, bytesOf(data(u"pdf/wyklad.pdf"_s))));
        QVERIFY(waitFor([&] { return hitFor(m_indexer->search(u"zolw"_s, 10), Lecture) != nullptr; }));
        QVERIFY(waitIdle());
    }

    void turnedOff()
    {
        QVERIFY(m_indexer || platform::pdfTextAvailable() == false);
        if (!m_indexer)
            openIndexer();
        m_indexer->setEnabled(false);
        QCOMPARE(m_indexer->state(), u"off"_s);
        QVERIFY(m_indexer->search(u"tablica"_s, 10).isEmpty());
        QCOMPARE(m_indexer->indexedFiles(), 0);
        m_indexer->setEnabled(true);
        QVERIFY(waitIdle());
        QVERIFY(hitFor(m_indexer->search(u"tablica"_s, 10), Board));
    }

    void ocrLibraryLookedForWhenAsked()
    {
        // Text recognition is off unless the user turns it on: reading PDFs and documents never
        // loads the OCR library. The first question about it — the settings page, a PDF without
        // text, OCR turned on — starts the search, in the background.
        if (brulion::platform::ocrBackend() == u"none"_s)
            QSKIP("This build has no OCR to look for");
        AttachmentIndexer indexer;
        indexer.setUiLanguage(u"pl"_s);
        indexer.setEnabled(true);
        indexer.attach(m_vault.get(), m_cache, m_manifest);
        indexer.start(0);
        QVERIFY(waitFor([&] { return indexer.idle(); }, 60000));
        QVERIFY(!indexer.engineAsked());
        QVERIFY(!indexer.state().isEmpty());
        QVERIFY(!indexer.engineAsked());
        // Asked: not known yet, then known.
        QSignalSpy engine(&indexer, &AttachmentIndexer::engineChanged);
        QCOMPARE(indexer.ocrUnavailableReason(), u"probing"_s);
        QVERIFY(indexer.engineAsked());
        QVERIFY(!indexer.ocrAvailable());
        QVERIFY(waitFor([&] { return indexer.ocrUnavailableReason() != u"probing"_s; }, 30000));
        QCOMPARE(engine.size(), 1); // (looked for once)
        QCOMPARE(indexer.ocrAvailable(), indexer.ocrUnavailableReason().isEmpty());

        // Turning OCR on asks too.
        AttachmentIndexer other;
        QVERIFY(!other.engineAsked());
        other.setOcrEnabled(true);
        QVERIFY(other.engineAsked());
        QVERIFY(waitFor([&] { return other.ocrUnavailableReason() != u"probing"_s; }, 30000));
    }

    void ocr()
    {
        if (!m_indexer)
            openIndexer();
        QVERIFY(waitProbed());
        if (!ocrHere())
            QSKIP("Tesseract with Polish and English models is not available here");
        QVERIFY(m_indexer->ocrAvailable());
        QCOMPARE(m_indexer->ocrLanguages(), u"pol+eng"_s);
        QVERIFY(m_indexer->ocrInstalledLanguages().contains(u"pol"_s));
        // Paused first: nothing is recognised.
        m_indexer->setPaused(true);
        QCOMPARE(m_indexer->state(), u"paused"_s);
        m_indexer->setOcrEnabled(true);
        QTest::qWait(1500 * BRULION_TEST_SLOWDOWN);
        QCOMPARE(m_indexer->pagesRecognized(), 0);
        QVERIFY(!hitFor(m_indexer->search(u"tablica zolw"_s, 10), Board)
                || hitFor(m_indexer->search(u"tablica zolw"_s, 10), Board)->nameOnly);
        m_indexer->setPaused(false);
        QVERIFY(waitIdle(300000));

        // The whiteboard by its words, OCR's, with highlights in the picture's own pixels.
        QList<AttachmentSearch::Hit> hits = m_indexer->search(u"powoli"_s, 10);
        const AttachmentSearch::Hit *board = hitFor(hits, Board);
        QVERIFY(board);
        QVERIFY(board->ocr);
        QCOMPARE(board->kind, Kind::Picture);
        QVERIFY2(board->excerpt.contains(u"powoli"_s), qPrintable(board->excerpt));
        const QVariantList rects = m_indexer->matchRects(Board, 1, u"zolw"_s);
        QVERIFY(!rects.isEmpty());
        const QVariantMap r = rects.first().toMap();
        QVERIFY(r.value(u"x"_s).toReal() >= 0 && r.value(u"y"_s).toReal() > 0.4 && r.value(u"width"_s).toReal() > 0.05);
        QVERIFY(m_indexer->recognizedText(Board).contains(u"Spotkanie"_s));
        QVERIFY(m_indexer->matchRects(Board, 1, u"nieobecne"_s).isEmpty());

        // The scanned page, and the PDF viewer's lookup of it.
        hits = m_indexer->search(u"calka oznaczona"_s, 10);
        const AttachmentSearch::Hit *scan = hitFor(hits, Scan);
        QVERIFY(scan);
        QVERIFY(scan->ocr);
        QCOMPARE(scan->page, 1);
        const std::optional<FileStat> st = m_vault->stat(Scan);
        QVERIFY(st);
        const QString file = m_vault->absolutePath(Scan);
        std::optional<attachments::Page> page = m_indexer->pageOfFile(file, st->size, st->mtime, 1);
        QVERIFY(page && page->source == attachments::PageSource::Ocr);
        QVERIFY(text::foldKey(page->text).contains(u"calka"_s));
        QVERIFY(!m_indexer->pageOfFile(file, st->size, st->mtime + 1, 1));
        const AttachmentIndexer::PageLookup lookup = m_indexer->pageLookup();
        QVERIFY(lookup(file, st->size, st->mtime, 1));
        // The lecture's slide (no text) was read too; its text pages kept theirs.
        QCOMPARE(m_indexer->page(Lecture, 3)->source, attachments::PageSource::TextLayer);
        QCOMPARE(m_indexer->page(Lecture, 2)->source, attachments::PageSource::Ocr);

        // Another OCR language: read again in it (only the OCR pages).
        m_indexer->setOcrLanguagesSetting(u"pol"_s);
        QCOMPARE(m_indexer->ocrLanguages(), u"pol"_s);
        QVERIFY(waitIdle(300000));
        QCOMPARE(m_indexer->page(Board, 1)->ocrLanguages, u"pol"_s);

        // Restart: the OCR text comes from the cache, nothing read again.
        const QHash<QString, qint64> before = records(m_cache);
        m_indexer.reset();
        QVERIFY(!lookup(file, st->size, st->mtime, 1)); // (the lookup outlives the indexer)
        openIndexer(true);
        m_indexer->setOcrLanguagesSetting(u"pol"_s);
        QVERIFY(waitProbed());
        QVERIFY(waitIdle(300000));
        QVERIFY(hitFor(m_indexer->search(u"powoli"_s, 10), Board));
        QCOMPARE(records(m_cache), before);
    }

    void sidewaysPhoto()
    {
        if (!m_indexer)
            openIndexer();
        QVERIFY(waitProbed());
        if (!ocrHere())
            QSKIP("Tesseract with Polish and English models is not available here");
        m_indexer->setOcrEnabled(true);
        const QString photo = u"zdjęcia/obrocone.jpg"_s;
        QVERIFY(m_vault->writeBinary(photo, bytesOf(data(u"attachments/obrocone.jpg"_s))));
        QVERIFY(waitFor([&] { return hitFor(m_indexer->search(u"pitagorasa"_s, 10), photo) != nullptr; }, 300000));
        // The file stores the page sideways (its first line along the left edge, bottom up) with an
        // EXIF orientation: the box is on the picture as shown, upright — a wide one at the top.
        const QVariantList rects = m_indexer->matchRects(photo, 1, u"notatki"_s);
        QVERIFY2(!rects.isEmpty(), qPrintable(m_indexer->recognizedText(photo)));
        const QVariantMap r = rects.first().toMap();
        QVERIFY2(r.value(u"y"_s).toReal() < 0.3 && r.value(u"width"_s).toReal() > r.value(u"height"_s).toReal(),
                 qPrintable(u"%1 %2 %3 %4"_s.arg(r.value(u"x"_s).toReal())
                                    .arg(r.value(u"y"_s).toReal())
                                    .arg(r.value(u"width"_s).toReal())
                                    .arg(r.value(u"height"_s).toReal())));
    }

    // A picture inside a document (a whiteboard's photo pasted into Word, a slide that is one
    // picture): OCR reads it and its words find the document at that page, with the page's own
    // text kept; the hit is the document's, not "recognized text". A new OCR language reads it
    // again, its own text still there.
    void documentPictures()
    {
        if (!m_indexer)
            openIndexer();
        QVERIFY(waitProbed());
        if (!ocrHere())
            QSKIP("Tesseract with Polish and English models is not available here");
        m_indexer->setOcrEnabled(true);
        const QString wns = u"xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'"_s;
        const QString rns = u"xmlns='http://schemas.openxmlformats.org/package/2006/relationships'"_s;
        const QString body = u"<w:document "_s + wns + u"><w:body><w:p><w:r><w:t>Notatki z zebrania zarządu</w:t></w:r></w:p>"
                             "<w:p><w:r><w:drawing><a:blip xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' "
                             "xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:embed='rTablica'/>"
                             "</w:drawing></w:r></w:p></w:body></w:document>"_s;
        const QString rels = u"<Relationships "_s + rns
                             + u"><Relationship Id='rTablica' Type='x/image' Target='media/tablica.png'/></Relationships>"_s;
        const QString doc = u"Dokumenty/Zebranie.docx"_s;
        QVERIFY(m_vault->writeBinary(doc, io::writeZip({{u"word/document.xml"_s, body.toUtf8()},
                                                        {u"word/_rels/document.xml.rels"_s, rels.toUtf8()},
                                                        {u"word/media/tablica.png"_s, bytesOf(data(u"attachments/tablica.png"_s))}})));
        QVERIFY(waitFor([&] { return hitFor(m_indexer->search(u"powoli"_s, 10), doc) != nullptr; }, 300000));
        const QList<AttachmentSearch::Hit> hits = m_indexer->search(u"powoli"_s, 10);
        const AttachmentSearch::Hit *hit = hitFor(hits, doc); // (a pointer into `hits`)
        QCOMPARE(hit->kind, Kind::Docx);
        QCOMPARE(hit->page, 1);
        QVERIFY(!hit->ocr);
        QVERIFY(hitFor(m_indexer->search(u"zebrania zarzadu"_s, 10), doc));
        std::optional<attachments::Page> page = m_indexer->page(doc, 1);
        QVERIFY(page && page->source == attachments::PageSource::Ocr);
        QVERIFY2(page->text.startsWith(u"Notatki z zebrania zarządu\n\n"_s), qPrintable(page->text));
        m_indexer->setOcrLanguagesSetting(u"pol"_s);
        QVERIFY(waitIdle(300000));
        page = m_indexer->page(doc, 1);
        QVERIFY(page && page->ocrLanguages == u"pol"_s);
        QVERIFY(page->text.startsWith(u"Notatki z zebrania zarządu"_s));
        QVERIFY(text::foldKey(page->text).contains(u"powoli"_s));
        // Pictures that cannot be read (not a picture's bytes, an entry missing): the page fails,
        // its own text kept.
        const QString broken = u"Dokumenty/Zepsuty obraz.docx"_s;
        const QString badRels = u"<Relationships "_s + rns
                                + u"><Relationship Id='rTablica' Type='x/image' Target='media/zly.png'/>"
                                  "<Relationship Id='rBrak' Type='x/image' Target='media/brak.png'/></Relationships>"_s;
        QString badBody = body;
        badBody.replace(u"</w:body>"_s, u"<w:p><w:r><w:drawing><a:blip xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' "
                                         "xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:embed='rBrak'/>"
                                         "</w:drawing></w:r></w:p></w:body>"_s);
        QVERIFY(m_vault->writeBinary(broken, io::writeZip({{u"word/document.xml"_s, badBody.toUtf8()},
                                                           {u"word/_rels/document.xml.rels"_s, badRels.toUtf8()},
                                                           {u"word/media/zly.png"_s, QByteArray(5000, 'x')}})));
        QVERIFY(waitFor([&] {
            const std::optional<attachments::Page> p = m_indexer->page(broken, 1);
            return p && p->source == attachments::PageSource::OcrFailed;
        }, 300000));
        QCOMPARE(m_indexer->page(broken, 1)->text, u"Notatki z zebrania zarządu"_s);
        m_indexer->setOcrLanguagesSetting(u"auto"_s);
        QVERIFY(waitIdle(300000));
    }

    void olderRecordOfSidewaysPhotoTurned()
    {
        // A record version 1 wrote for a photo stored sideways (EXIF orientation 6): its OCR boxes
        // on the file's own pixels. Found in the cache, it is turned onto the picture as shown —
        // without OCR reading the photo again (its words stay the record's own).
        if (!m_indexer)
            openIndexer();
        QVERIFY(waitProbed());
        if (!ocrHere())
            QSKIP("Tesseract with Polish and English models is not available here");
        m_indexer->setOcrEnabled(true);
        const QByteArray bytes = bytesOf(data(u"attachments/obrocone.jpg"_s)) + "\n"; // (a content of its own)
        QBuffer content;
        content.setData(bytes);
        content.open(QIODevice::ReadOnly);
        const std::optional<QByteArray> hash = attachments::hashFile(content);
        QVERIFY(hash);
        const QRectF stored(0.05, 0.6, 0.1, 0.3); // along the file's left edge, tall
        attachments::Record old;
        old.kind = attachments::Kind::Picture;
        old.extractor = 1;
        old.pageCount = 1;
        old.pages = {attachments::Page{attachments::PageSource::Ocr, u"żółw stary"_s, m_indexer->ocrLanguages(),
                                       {attachments::Word{0, 4, stored}, attachments::Word{5, 5, stored}}}};
        QDir().mkpath(m_cache);
        QFile record(QDir(m_cache).filePath(attachments::recordFileName(*hash)));
        QVERIFY(record.open(QIODevice::WriteOnly));
        record.write(attachments::encodeRecord(old));
        record.close();
        const QString photo = u"zdjęcia/stare obrócone.jpg"_s;
        QVERIFY(m_vault->writeBinary(photo, bytes));
        QVERIFY(waitFor([&] { return hitFor(m_indexer->search(u"stary"_s, 10), photo) != nullptr; }, 60000));
        QVERIFY(waitIdle());
        const QVariantList rects = m_indexer->matchRects(photo, 1, u"żółw"_s);
        QCOMPARE(rects.size(), 1);
        const QRectF box = rects.first().toMap().value(u"box"_s).toRectF();
        const QRectF shown = orientedBox(stored, int(QImageIOHandler::TransformationRotate90));
        QVERIFY2(qAbs(box.left() - shown.left()) < 0.02 && qAbs(box.top() - shown.top()) < 0.02
                         && qAbs(box.right() - shown.right()) < 0.02 && qAbs(box.bottom() - shown.bottom()) < 0.02,
                 qPrintable(u"%1,%2 %3×%4"_s.arg(box.left()).arg(box.top()).arg(box.width()).arg(box.height())));
        QCOMPARE(m_indexer->recognizedText(photo), u"żółw stary"_s);
    }

    void largePdf()
    {
        // docs/PERFORMANCE.md "Searching attachments": BRULION_ATTACHMENT_BENCH=1 tst_attachmentindexer largePdf
        if (qEnvironmentVariableIsEmpty("BRULION_ATTACHMENT_BENCH"))
            QSKIP("a measurement: BRULION_ATTACHMENT_BENCH=1");
        if (!platform::pdfTextAvailable())
            QSKIP("this build reads no PDF text");
        QTemporaryDir dir;
        const QString root = dir.filePath(u"Notatki"_s);
        QVERIFY(QDir().mkpath(root + u"/assets"_s));
        // A 1000-page text PDF (a semester's slides as text: ~120 words a page) and a 100 MB scan
        // (60 A4 pages, each a 150 dpi picture of noisy grey — what a scanner makes).
        QElapsedTimer t;
        t.start();
        {
            QPdfWriter writer(root + u"/assets/Skrypt.pdf"_s);
            writer.setResolution(72);
            writer.setPageSize(QPageSize(QPageSize::A4));
            QPainter p(&writer);
            QFont font;
            font.setPointSize(9);
            p.setFont(font);
            const QStringList words{u"całka"_s,  u"pochodna"_s,    u"macierz"_s, u"wyznacznik"_s,
                                    u"żółw"_s,   u"granica"_s,     u"funkcja"_s, u"ciąg"_s,
                                    u"szereg"_s, u"twierdzenie"_s, u"dowód"_s,   u"lemat"_s};
            QRandomGenerator rng(7);
            for (int page = 1; page <= 1000; ++page) {
                if (page > 1)
                    writer.newPage();
                for (int line = 0; line < 12; ++line) {
                    QString text = u"Strona %1:"_s.arg(page);
                    for (int w = 0; w < 10; ++w)
                        text += u' ' + words.at(rng.bounded(int(words.size()))) + QString::number(rng.bounded(50));
                    p.drawText(QPointF(40, 60 + line * 40), text);
                }
            }
        }
        {
            QPdfWriter writer(root + u"/assets/Skan.pdf"_s);
            writer.setResolution(72);
            writer.setPageSize(QPageSize(QPageSize::A4));
            QPainter p(&writer);
            QImage scan(1240, 1754, QImage::Format_Grayscale8);
            QRandomGenerator rng(11);
            QFont font;
            font.setPixelSize(30);
            for (int page = 1; page <= 60; ++page) {
                if (page > 1)
                    writer.newPage();
                for (int y = 0; y < scan.height(); ++y) {
                    uchar *line = scan.scanLine(y);
                    for (int x = 0; x < scan.width(); ++x)
                        line[x] = uchar(200 + rng.bounded(56));
                }
                QPainter onScan(&scan);
                onScan.setFont(font);
                onScan.setPen(Qt::black);
                for (int row = 0; row < 24; ++row)
                    onScan.drawText(
                            QPointF(90, 120 + row * 64),
                            u"Wykład %1, akapit %2: całka oznaczona funkcji ciągłej na przedziale"_s.arg(page).arg(
                                    row));
                onScan.end();
                p.drawImage(QRectF(0, 0, 595.28, 841.89), scan);
            }
        }
        const qint64 textBytes = QFileInfo(root + u"/assets/Skrypt.pdf"_s).size();
        const qint64 scanBytes = QFileInfo(root + u"/assets/Skan.pdf"_s).size();
        qInfo("written in %lld ms: Skrypt.pdf %.1f MB (1000 pages), Skan.pdf %.1f MB (60 pages)", qint64(t.elapsed()),
              textBytes / 1e6, scanBytes / 1e6);

        Vault vault(root);
        QVERIFY(vault.open());
        AttachmentIndexer indexer;
        indexer.setUiLanguage(u"pl"_s);
        indexer.attach(&vault, dir.filePath(u"cache"_s), dir.filePath(u"cache/notebooks/x.manifest"_s));
        resetPeak();
        const qint64 before = peakKib();
        t.start();
        indexer.start(0);
        QVERIFY(waitFor([&] { return indexer.idle() && indexer.indexedFiles() == 2; }, 600000));
        const qint64 cold = t.elapsed();
        qInfo("text layers read and indexed: %lld ms (%.0f pages/s), peak RSS +%lld MiB, %d pages with text, cache %s",
              qint64(cold), 1060.0 * 1000 / std::max<qint64>(1, cold), (peakKib() - before) / 1024,
              indexer.indexedPages(), qPrintable(indexer.cacheSizeText()));
        // Searching it.
        QList<qint64> samples;
        for (const QString &q : {u"zolw"_s, u"calka pochodna"_s, u"wyzn"_s, u"twierdzenei"_s, u"strona 777"_s}) {
            QElapsedTimer s;
            s.start();
            const QList<AttachmentSearch::Hit> hits = indexer.search(q, 100);
            samples.append(s.nsecsElapsed() / 1000);
            QVERIFY(!hits.isEmpty());
        }
        qInfo("search (with excerpts): median %lld µs over 5 queries", brulion::test::medianOf(samples));
        // What the GUI thread does per event-loop turn: 24 pages merged (PagesPerPost).
        {
            QByteArray recordBytes;
            {
                QFile pdfFile(root + u"/assets/Skrypt.pdf"_s);
                QVERIFY(pdfFile.open(QIODevice::ReadOnly));
                QFile record(dir.filePath(u"cache"_s) + u'/'
                             + attachments::recordFileName(*attachments::hashFile(pdfFile)));
                QVERIFY(record.open(QIODevice::ReadOnly));
                recordBytes = record.readAll();
            }
            const std::optional<attachments::Record> record = attachments::decodeRecord(recordBytes);
            QVERIFY(record);
            AttachmentSearch::Prepared prepared = AttachmentSearch::prepare(u"assets/Skrypt.pdf"_s, *record);
            AttachmentSearch index;
            AttachmentSearch::Prepared first = prepared;
            first.pages.resize(24);
            QList<qint64> turns;
            QElapsedTimer turn;
            turn.start();
            index.set(std::move(first));
            turns.append(turn.nsecsElapsed() / 1000);
            for (qsizetype i = 24; i < prepared.pages.size(); i += 24) {
                turn.restart();
                for (qsizetype k = i; k < std::min<qsizetype>(i + 24, prepared.pages.size()); ++k)
                    index.setPage(u"assets/Skrypt.pdf"_s, prepared.pages.at(k));
                turns.append(turn.nsecsElapsed() / 1000);
            }
            qInfo("GUI thread per turn (24 pages merged): median %lld µs, longest %lld µs",
                  brulion::test::medianOf(turns), *std::ranges::max_element(turns));
        }
        // Again from the cache (a restart).
        indexer.detach();
        AttachmentIndexer again;
        again.attach(&vault, dir.filePath(u"cache"_s), dir.filePath(u"cache/notebooks/x.manifest"_s));
        t.start();
        again.start(0);
        QVERIFY(waitFor([&] { return again.idle() && again.indexedFiles() == 2; }, 600000));
        qInfo("from the cache after a restart: %lld ms", qint64(t.elapsed()));
        // OCR of a few scanned pages.
        QVERIFY(waitFor([&] { return again.ocrUnavailableReason() != u"probing"_s; }, 30000));
        if (ocrHere()) {
            again.setOcrEnabled(true);
            resetPeak();
            const qint64 base = peakKib();
            t.start();
            QVERIFY(waitFor([&] { return again.pagesRecognized() >= 10; }, 600000));
            qInfo("OCR (pol+eng, one thread): %.0f ms a page over 10 noisy A4 pages at 300 dpi, peak RSS +%lld MiB",
                  double(t.elapsed()) / 10, (peakKib() - base) / 1024);
            again.setPaused(true);
        }
        again.detach();
    }

    void ocrInterruptedGoesOn()
    {
        // OCR paused in the middle of a page reads that page again once resumed; a new file's
        // text, waiting while OCR reads, comes first and OCR goes on after it. Every page is read.
        if (!m_indexer)
            openIndexer();
        QVERIFY(waitProbed());
        if (!ocrHere())
            QSKIP("Tesseract with Polish and English models is not available here");
        m_indexer->setOcrEnabled(true);
        QVERIFY(waitIdle(300000));
        m_indexer->clearCache();
        QVERIFY(waitFor([&] { return m_indexer->state() == u"recognizing"_s; }, 300000));
        m_indexer->setPaused(true);
        QVERIFY(waitFor([&] { return m_indexer->state() == u"paused"_s; }, 60000));
        m_indexer->setPaused(false);
        QVERIFY(waitFor([&] { return m_indexer->state() == u"recognizing"_s; }, 300000));
        const QString copy = u"assets/kopia wykładu.pdf"_s;
        QVERIFY(m_vault->writeBinary(copy, bytesOf(m_root + u'/' + Lecture)));
        QVERIFY(waitIdle(300000));
        QVERIFY(hitFor(m_indexer->search(u"tablica"_s, 10), Board));
        QVERIFY(hitFor(m_indexer->search(u"powoli"_s, 10), Board));
        QCOMPARE(m_indexer->page(Lecture, 2)->source, attachments::PageSource::Ocr);
        QCOMPARE(m_indexer->page(copy, 2)->source, attachments::PageSource::Ocr);
        QVERIFY(m_vault->remove(copy));
        QVERIFY(waitIdle(300000));
    }

    void clearCache()
    {
        if (!m_indexer)
            openIndexer();
        QVERIFY(waitIdle(300000));
        m_indexer->clearCache();
        QVERIFY(waitIdle(300000));
        QVERIFY(hitFor(m_indexer->search(u"tablica"_s, 10), Board));
        if (platform::pdfTextAvailable())
            QVERIFY(hitFor(m_indexer->search(u"zolw"_s, 10), Lecture));
        m_indexer->detach();
        QCOMPARE(m_indexer->indexedFiles(), 0);
        QVERIFY(m_indexer->search(u"tablica"_s, 10).isEmpty());
    }
};

QTEST_MAIN(TestAttachmentIndexer)
#include "tst_attachmentindexer.moc"
