// DOCX without a picture preparer (io/paperpicture.h): QtCore only — no QtGui, no paper library —
// as an entry without QtGui or the CLI writes it. PNG and JPEG embedded as they are, their size
// read from their headers, a JPEG's EXIF orientation turning the drawing (DrawingML's rot / flipH);
// anything else, and a picture that cannot be read, shown as "Picture: …" with a warning; a
// picture larger than the page fitted to it.
#include "io/exporter.h"
#include "io/paperpicture.h"
#include "io/papersize.h"
#include "io/zip.h"

#include <QTest>

using namespace brulion::io;
using namespace Qt::StringLiterals;

namespace {

void be32(QByteArray &out, quint32 v)
{
    for (int shift : {24, 16, 8, 0})
        out.append(char((v >> shift) & 0xff));
}

void be16(QByteArray &out, quint16 v)
{
    out.append(char(v >> 8));
    out.append(char(v & 0xff));
}

/// A PNG's signature and IHDR (and an IEND): what the size is read from.
QByteArray png(quint32 width, quint32 height)
{
    QByteArray out("\x89PNG\r\n\x1a\n", 8);
    be32(out, 13);
    out += "IHDR";
    be32(out, width);
    be32(out, height);
    out += QByteArray("\x08\x06\x00\x00\x00", 5); // 8 bits, RGBA
    be32(out, 0);                                 // (the CRC: not checked)
    be32(out, 0);
    out += "IEND";
    be32(out, 0xae426082);
    return out;
}

/// A JPEG's markers: an APP1 Exif with the Orientation tag (0: none), a baseline SOF0 of
/// `width` × `height`, the end.
QByteArray jpeg(quint16 width, quint16 height, quint16 orientation)
{
    QByteArray out("\xff\xd8", 2);
    if (orientation) {
        QByteArray exif("Exif\0\0", 6);
        exif += "MM";
        be16(exif, 42);
        be32(exif, 8); // IFD0 right after the TIFF header
        be16(exif, 1);
        be16(exif, 0x0112); // Orientation, SHORT, one
        be16(exif, 3);
        be32(exif, 1);
        be16(exif, orientation);
        be16(exif, 0);
        be32(exif, 0); // no next IFD
        out += QByteArray("\xff\xe1", 2);
        be16(out, quint16(exif.size() + 2));
        out += exif;
    }
    out += QByteArray("\xff\xc0", 2);
    be16(out, 17);
    out.append(char(8));
    be16(out, height);
    be16(out, width);
    out += QByteArray("\x03\x01\x22\x00\x02\x11\x01\x03\x11\x01", 10);
    out += QByteArray("\xff\xd9", 2);
    return out;
}

/// The DOCX of a note showing `picture` (its file named `name`).
QHash<QString, QByteArray> docxOf(const QString &name, const QByteArray &picture, QStringList *warnings = nullptr)
{
    ExportInput in;
    in.files = {FileEntry(u"Zdjęcia.md"_s, (u"Przed ![["_s + name + u"]] po\n"_s).toUtf8()), FileEntry(name, picture)};
    in.vaultName = u"Notatki"_s;
    in.now = QDateTime(QDate(2026, 12, 1), QTime(9, 0));
    const Exporter *docx = exporterById(u"docx");
    if (!docx)
        return {};
    const ExportResult r = runExport(*docx, in);
    if (warnings)
        *warnings = r.warnings;
    QHash<QString, QByteArray> parts;
    if (!r.files.isEmpty())
        for (const FileEntry &e : readZip(r.files.first().data))
            parts.insert(e.path, e.data);
    return parts;
}

constexpr qint64 Emu = 9525; // a CSS px

QByteArray extent(QByteArrayView tag, qint64 cx, qint64 cy)
{
    return QByteArray("<") + tag.toByteArray() + QByteArray(" cx=\"") + QByteArray::number(cx) + QByteArray("\" cy=\"")
           + QByteArray::number(cy) + QByteArray("\"/>");
}

/// No preparer while it lives (a test of the QtCore path never depends on another's).
struct NoPreparer {
    PicturePreparer kept = picturePreparer();
    NoPreparer() { setPicturePreparer({}); }
    ~NoPreparer() { setPicturePreparer(kept); }
};

} // namespace

class TestIoDocx : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void pngAsItIs()
    {
        NoPreparer none;
        const QByteArray picture = png(40, 20);
        const auto parts = docxOf(u"płytka.png"_s, picture);
        QCOMPARE(parts.value(u"word/media/image1.png"_s), picture);
        const QByteArray document = parts.value(u"word/document.xml"_s);
        QVERIFY2(document.contains(extent("wp:extent", 40 * Emu, 20 * Emu)), document.constData());
        QVERIFY(!document.contains(" rot=\""));
        QVERIFY(!document.contains("flipH"));
    }

    void jpegTurnedByExif_data()
    {
        QTest::addColumn<int>("orientation");
        QTest::addColumn<QByteArray>("xfrm");
        QTest::addColumn<bool>("sideways"); // shown 20 × 40 (its pixels 40 × 20)
        QTest::newRow("upright") << 1 << QByteArray("<a:xfrm>") << false;
        QTest::newRow("no tag") << 0 << QByteArray("<a:xfrm>") << false;
        QTest::newRow("mirrored") << 2 << QByteArray("<a:xfrm flipH=\"1\">") << false;
        QTest::newRow("upside down") << 3 << QByteArray("<a:xfrm rot=\"10800000\">") << false;
        QTest::newRow("upside down, mirrored") << 4 << QByteArray("<a:xfrm rot=\"10800000\" flipH=\"1\">") << false;
        QTest::newRow("transposed") << 5 << QByteArray("<a:xfrm rot=\"16200000\" flipH=\"1\">") << true;
        QTest::newRow("a quarter clockwise") << 6 << QByteArray("<a:xfrm rot=\"5400000\">") << true;
        QTest::newRow("transversed") << 7 << QByteArray("<a:xfrm rot=\"5400000\" flipH=\"1\">") << true;
        QTest::newRow("a quarter anticlockwise") << 8 << QByteArray("<a:xfrm rot=\"16200000\">") << true;
    }
    void jpegTurnedByExif()
    {
        QFETCH(int, orientation);
        QFETCH(QByteArray, xfrm);
        QFETCH(bool, sideways);
        NoPreparer none;
        const QByteArray picture = jpeg(40, 20, quint16(orientation));
        const auto parts = docxOf(u"zdjęcie.jpg"_s, picture);
        QCOMPARE(parts.value(u"word/media/image1.jpeg"_s), picture); // its own bytes, never re-encoded
        const QByteArray document = parts.value(u"word/document.xml"_s);
        QVERIFY2(document.contains(xfrm), document.constData());
        // Both extents are its pixels' (ECMA-376: the shape before `rot`); turned sideways, the
        // effect extent gives the line the turned picture's room (Word's way: 10 px less on the
        // left and right, 10 px more above and below).
        QVERIFY2(document.contains(extent("wp:extent", 40 * Emu, 20 * Emu)), document.constData());
        QVERIFY(document.contains(extent("a:ext", 40 * Emu, 20 * Emu)));
        const QByteArray effect = QByteArray("<wp:effectExtent l=\"") + QByteArray::number(sideways ? -10 * Emu : 0)
                                  + QByteArray("\" t=\"") + QByteArray::number(sideways ? 10 * Emu : 0)
                                  + QByteArray("\" r=\"") + QByteArray::number(sideways ? -10 * Emu : 0)
                                  + QByteArray("\" b=\"") + QByteArray::number(sideways ? 10 * Emu : 0)
                                  + QByteArray("\"/>");
        QVERIFY2(document.contains(effect) == sideways, document.constData());
    }

    void jpegHeadersOfOtherShapes_data()
    {
        // Hand-made headers as cameras and editors write them: what is read of each.
        QTest::addColumn<QByteArray>("bytes");
        QTest::addColumn<QByteArray>("xfrm");
        QByteArray sof("\xff\xc0\x00\x11\x08\x00\x14\x00\x28\x03\x01\x22\x00\x02\x11\x01\x03\x11\x01", 19);
        // Intel byte order (II): Orientation 6 little-endian.
        QByteArray intel("\xff\xd8\xff\xe1\x00\x22"
                         "Exif\0\0II\x2a\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00"
                         "\x06\x00\x00\x00\x00\x00\x00\x00",
                         38);
        QTest::newRow("intel order") << intel + sof + QByteArray("\xff\xd9", 2)
                                     << QByteArray("<a:xfrm rot=\"5400000\">");
        // An orientation that is none of the eight: upright.
        QByteArray nine = jpeg(40, 20, 9);
        QTest::newRow("orientation 9") << nine << QByteArray("<a:xfrm>");
        // A table (DHT) and fill bytes before the frame.
        QByteArray dht("\xff\xc4\x00\x04\x00\x00\xff\xff", 8);
        QTest::newRow("a table and fill first")
                << QByteArray("\xff\xd8", 2) + dht + sof + QByteArray("\xff\xd9", 2) << QByteArray("<a:xfrm>");
        // An Exif cut short: no orientation, the frame still read.
        QByteArray cut("\xff\xd8\xff\xe1\x00\x0c"
                       "Exif\0\0MM\x00\x2a",
                       16);
        QTest::newRow("exif cut short") << cut + sof + QByteArray("\xff\xd9", 2) << QByteArray("<a:xfrm>");
    }
    void jpegHeadersOfOtherShapes()
    {
        QFETCH(QByteArray, bytes);
        QFETCH(QByteArray, xfrm);
        NoPreparer none;
        const auto parts = docxOf(u"zdjęcie.jpg"_s, bytes);
        QCOMPARE(parts.value(u"word/media/image1.jpeg"_s), bytes);
        const QByteArray document = parts.value(u"word/document.xml"_s);
        QVERIFY2(document.contains(xfrm), document.constData());
    }

    void othersAreLabels_data()
    {
        QTest::addColumn<QString>("name");
        QTest::addColumn<QByteArray>("bytes");
        QTest::newRow("gif") << u"ruch.gif"_s << QByteArray("GIF89a\x02\x00\x02\x00", 10);
        QTest::newRow("svg") << u"plan.svg"_s << QByteArray("<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
        QTest::newRow("a cut png") << u"zepsuty.png"_s << png(40, 20).left(20);
        QTest::newRow("a png of no size") << u"pusty.png"_s << png(0, 20);
        QTest::newRow("a jpeg without its frame") << u"pół.jpg"_s << QByteArray("\xff\xd8\xff\xd9", 4);
    }
    void othersAreLabels()
    {
        QFETCH(QString, name);
        QFETCH(QByteArray, bytes);
        NoPreparer none;
        QStringList warnings;
        const auto parts = docxOf(name, bytes, &warnings);
        const QByteArray document = parts.value(u"word/document.xml"_s);
        const QByteArray label = QByteArray("Picture: ") + name.toUtf8();
        QVERIFY2(document.contains(label), document.constData());
        QVERIFY(!document.contains("<w:drawing>"));
        QVERIFY(!warnings.isEmpty());
    }

    void largePictureFitsThePage()
    {
        NoPreparer none;
        const QByteArray picture = png(4000, 2000);
        const auto parts = docxOf(u"panorama.png"_s, picture);
        QCOMPARE(parts.value(u"word/media/image1.png"_s), picture); // (not scaled: there is no preparer)
        const qreal width = paperTextArea(PaperSize::A4).width();
        const QByteArray document = parts.value(u"word/document.xml"_s);
        const QByteArray cx = QByteArray("<wp:extent cx=\"") + QByteArray::number(qint64(qRound(width)) * Emu);
        QVERIFY2(document.contains(cx), document.constData());
    }
};

QTEST_GUILESS_MAIN(TestIoDocx)
#include "tst_io_docx.moc"
