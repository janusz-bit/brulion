// readPictureHeader (src/core/util/pictureheader.h) against QImageReader itself (this test alone links
// QtGui): the size and the EXIF orientation of pictures Qt writes in every format it reads here — a
// JPEG in each of the eight orientations, one with its frame after long segments —, a hand-made GIF,
// BMP's headers, WebP's three kinds where Qt reads WebP; every truncation of them invalid or right,
// never a crash; the device put back where it was.
#include "util/pictureheader.h"

#include <QBuffer>
#include <QImage>
#include <QImageReader>
#include <QImageWriter>
#include <QTest>

using namespace brulion::util;
using namespace Qt::StringLiterals;

namespace {

// EXIF's orientations as Qt's transformations (qimageiohandler: exif2Qt).
QImageIOHandler::Transformations transformationOf(int orientation)
{
    switch (orientation) {
    case 2: return QImageIOHandler::TransformationMirror;
    case 3: return QImageIOHandler::TransformationRotate180;
    case 4: return QImageIOHandler::TransformationFlip;
    case 5: return QImageIOHandler::TransformationFlipAndRotate90;
    case 6: return QImageIOHandler::TransformationRotate90;
    case 7: return QImageIOHandler::TransformationMirrorAndRotate90;
    case 8: return QImageIOHandler::TransformationRotate270;
    default: return QImageIOHandler::TransformationNone;
    }
}

QImage sample(int width, int height)
{
    QImage image(width, height, QImage::Format_ARGB32);
    for (int y = 0; y < height; ++y)
        for (int x = 0; x < width; ++x)
            image.setPixel(x, y, qRgba(x * 7 % 256, y * 13 % 256, (x + y) % 256, 255));
    return image;
}

// An APP1 segment of EXIF with IFD0's orientation (a SHORT), the TIFF structure in either byte
// order, after `before` other entries of IFD0 (a camera's make and model come first).
QByteArray exifSegment(int orientation, bool littleEndian, int before = 2)
{
    QByteArray tiff;
    const auto u16 = [&](quint32 v) {
        const char low = char(v & 0xff), high = char((v >> 8) & 0xff);
        tiff += littleEndian ? low : high;
        tiff += littleEndian ? high : low;
    };
    const auto u32 = [&](quint32 v) {
        if (littleEndian) {
            u16(v & 0xffff);
            u16(v >> 16);
        } else {
            u16(v >> 16);
            u16(v & 0xffff);
        }
    };
    tiff += littleEndian ? "II"_ba : "MM"_ba;
    u16(42);
    u32(8); // IFD0 right after the header
    u16(quint32(before + 1));
    for (int k = 0; k < before; ++k) { // (tags below 0x0112: ImageDescription, Make — ASCII, empty)
        u16(0x010e + quint32(k));
        u16(2);
        u32(1);
        u32(0);
    }
    u16(0x0112);
    u16(3);
    u32(1);
    u16(quint32(orientation));
    u16(0);
    u32(0); // no next IFD
    const QByteArray payload = QByteArray("Exif\0\0", 6) + tiff;
    const int length = int(payload.size()) + 2;
    return "\xff\xe1"_ba + char(length >> 8) + char(length & 0xff) + payload;
}

// The picture as Qt writes it; a JPEG of another orientation with an EXIF segment after its SOI
// (Qt's writer writes none).
QByteArray written(const QImage &image, const QByteArray &format, int orientation = 1, const QString &text = {})
{
    QByteArray bytes;
    QBuffer buffer(&bytes);
    buffer.open(QIODevice::WriteOnly);
    QImageWriter writer(&buffer, format);
    if (!text.isEmpty())
        writer.setText(u"Description"_s, text);
    if (!writer.write(image))
        return {};
    if (orientation != 1)
        bytes.insert(2, exifSegment(orientation, orientation % 2 == 1));
    return bytes;
}

// What QImageReader says of `bytes`: the size as stored and the transformation.
struct QtSays {
    QSize size;
    QImageIOHandler::Transformations transformation;
};

QtSays qtSays(const QByteArray &bytes)
{
    QBuffer buffer;
    buffer.setData(bytes);
    buffer.open(QIODevice::ReadOnly);
    QImageReader reader(&buffer);
    return {reader.size(), reader.transformation()};
}

// A 1 × 1 GIF89a (a white pixel), its logical screen `width` × `height`.
QByteArray gif(int width, int height)
{
    QByteArray b("GIF89a");
    b += char(width & 0xff);
    b += char(width >> 8);
    b += char(height & 0xff);
    b += char(height >> 8);
    b += QByteArray::fromHex("800000ffffff000000"   // global table of two colours
                             "2c000000000100010000" // the image: at 0,0, 1 × 1
                             "02024401003b");       // LZW data, the trailer
    return b;
}

// A BMP's file header and a DIB header of `dibSize` bytes with these sides (no pixels).
QByteArray bmpHeader(quint32 dibSize, qint32 width, qint32 height)
{
    QByteArray b("BM");
    b += QByteArray(12, '\0');
    auto le32 = [&b](quint32 v) {
        for (int k = 0; k < 4; ++k)
            b += char((v >> (8 * k)) & 0xff);
    };
    le32(dibSize);
    if (dibSize == 12) {
        b += char(width & 0xff);
        b += char((width >> 8) & 0xff);
        b += char(height & 0xff);
        b += char((height >> 8) & 0xff);
    } else {
        le32(quint32(width));
        le32(quint32(height));
    }
    b += QByteArray(int(dibSize) - (dibSize == 12 ? 8 : 12) + 16, '\0');
    return b;
}

} // namespace

class TestPictureHeader : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void asQtReadsIt_data()
    {
        QTest::addColumn<QByteArray>("bytes");
        QTest::addColumn<int>("format");
        const QList<QByteArray> formats = QImageWriter::supportedImageFormats();
        const QImage wide = sample(37, 19);
        QTest::newRow("png") << written(wide, "png") << int(PictureFormat::Png);
        QTest::newRow("png 1 × 1") << written(sample(1, 1), "png") << int(PictureFormat::Png);
        QTest::newRow("bmp") << written(wide, "bmp") << int(PictureFormat::Bmp);
        for (int orientation = 1; orientation <= 8; ++orientation)
            QTest::newRow(qPrintable(u"jpeg, orientation %1"_s.arg(orientation)))
                    << written(wide, "jpeg", orientation) << int(PictureFormat::Jpeg);
        // The frame after a long comment (COM) and the EXIF segment.
        QTest::newRow("jpeg after long segments")
                << written(wide, "jpeg", 6, QString(30000, u'ż')) << int(PictureFormat::Jpeg);
        QTest::newRow("gif") << gif(1, 1) << int(PictureFormat::Gif);
        if (formats.contains("webp")) {
            QImage translucent = wide.convertToFormat(QImage::Format_ARGB32);
            translucent.setPixel(0, 0, qRgba(1, 2, 3, 4));
            QTest::newRow("webp") << written(wide, "webp") << int(PictureFormat::Webp);
            QTest::newRow("webp with alpha") << written(translucent, "webp") << int(PictureFormat::Webp);
        }
    }
    void asQtReadsIt()
    {
        QFETCH(QByteArray, bytes);
        QFETCH(int, format);
        QVERIFY(!bytes.isEmpty());
        const QtSays qt = qtSays(bytes);
        QVERIFY(qt.size.isValid());
        const PictureHeader mine = readPictureHeader(bytes);
        QVERIFY(mine.isValid());
        QCOMPARE(int(mine.format), format);
        QCOMPARE(QSize(mine.width, mine.height), qt.size);
        QCOMPARE(transformationOf(mine.orientation), qt.transformation);
        if (qstrcmp(QTest::currentDataTag(), "jpeg, orientation 6") == 0)
            QCOMPARE(mine.orientation, 6); // (the comparison above is not only of none to none)
        const bool sideways = qt.transformation.testFlag(QImageIOHandler::TransformationRotate90);
        QCOMPARE(QSize(mine.shownWidth(), mine.shownHeight()), sideways ? qt.size.transposed() : qt.size);
    }

    // Every prefix of a picture: nothing, or (once its header is whole) what the whole says.
    void truncatedNeverCrashes()
    {
        for (const QByteArray &whole : {written(sample(37, 19), "png"), written(sample(37, 19), "jpeg", 6),
                                        written(sample(37, 19), "bmp"), gif(3, 2)}) {
            const PictureHeader full = readPictureHeader(whole);
            QVERIFY(full.isValid());
            for (qsizetype n = 0; n < std::min<qsizetype>(whole.size(), 2048); ++n) {
                const PictureHeader part = readPictureHeader(QByteArrayView(whole).first(n));
                if (part.isValid()) {
                    QCOMPARE(part.width, full.width);
                    QCOMPARE(part.height, full.height);
                }
            }
        }
    }

    void brokenIsInvalid_data()
    {
        QTest::addColumn<QByteArray>("bytes");
        QTest::newRow("empty") << QByteArray();
        QTest::newRow("text") << "zażółć gęślą jaźń"_ba;
        QTest::newRow("png without IHDR") << QByteArray("\x89PNG\r\n\x1a\n\0\0\0\x0dIDAT\0\0\0\x01\0\0\0\x01", 24);
        QTest::newRow("png of width 0") << QByteArray("\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\0\0\0\0\x01", 24);
        QTest::newRow("jpeg, only SOI") << "\xff\xd8"_ba;
        QTest::newRow("jpeg, the scan first") << "\xff\xd8\xff\xda\x00\x02"_ba;
        QTest::newRow("jpeg, a length of 1") << "\xff\xd8\xff\xe0\x00\x01xxxx"_ba;
        QTest::newRow("jpeg, garbage between segments") << "\xff\xd8\xff\xe0\x00\x02zz\xff\xc0"_ba;
        QTest::newRow("webp, unknown chunk") << "RIFF\x20\0\0\0WEBPABCD\x10\0\0\0xxxxxxxxxxxxxxxx"_ba;
        QTest::newRow("webp VP8 without its start code")
                << "RIFF\x20\0\0\0WEBPVP8 \x10\0\0\0\0\0\0\0\0\0\x10\0\x10\0xxxxxx"_ba;
        QTest::newRow("bmp, DIB of 20 bytes") << bmpHeader(20, 5, 5).left(40);
    }
    void brokenIsInvalid()
    {
        QFETCH(QByteArray, bytes);
        QVERIFY(!readPictureHeader(bytes).isValid());
    }

    // EXIF's orientation outside 1–8, or an IFD0 beyond its segment: as stored, as Qt takes it.
    void exifBeyondItsRules()
    {
        QByteArray jpeg = written(sample(6, 3), "jpeg");
        QByteArray nine = jpeg;
        nine.insert(2, exifSegment(9, true));
        QCOMPARE(readPictureHeader(nine).orientation, 1);
        QCOMPARE(qtSays(nine).transformation, QImageIOHandler::Transformations());
        QByteArray far = jpeg;
        QByteArray segment = exifSegment(6, false);
        segment[4 + 6 + 7] = char(0x7f); // IFD0's offset (big-endian, its last byte): past the end
        far.insert(2, segment);
        const PictureHeader h = readPictureHeader(far);
        QVERIFY(h.isValid());
        QCOMPARE(h.orientation, 1);
        QCOMPARE(QSize(h.width, h.height), QSize(6, 3));
    }

    void bmpHeaders()
    {
        const PictureHeader core = readPictureHeader(bmpHeader(12, 640, 480));
        QCOMPARE(core.format, PictureFormat::Bmp);
        QCOMPARE(QSize(core.width, core.height), QSize(640, 480));
        const PictureHeader topDown = readPictureHeader(bmpHeader(40, 33, -21));
        QCOMPARE(QSize(topDown.width, topDown.height), QSize(33, 21));
        const PictureHeader v5 = readPictureHeader(bmpHeader(124, 7, 9));
        QCOMPARE(QSize(v5.width, v5.height), QSize(7, 9));
        QVERIFY(!readPictureHeader(bmpHeader(40, -3, 9)).isValid());
    }

    // GIF: the logical screen's size, as Qt's reader gives it.
    void gifScreen()
    {
        const QByteArray bytes = gif(300, 200);
        const PictureHeader mine = readPictureHeader(bytes);
        QCOMPARE(QSize(mine.width, mine.height), qtSays(bytes).size);
    }

    void devicePutBack()
    {
        QByteArray bytes = "xyz"_ba + written(sample(5, 4), "jpeg", 8);
        QBuffer buffer(&bytes);
        buffer.open(QIODevice::ReadOnly);
        buffer.seek(3);
        const PictureHeader h = readPictureHeader(&buffer);
        QVERIFY(h.isValid());
        QCOMPARE(h.orientation, 8);
        QCOMPARE(QSize(h.shownWidth(), h.shownHeight()), QSize(4, 5));
        QCOMPARE(buffer.pos(), 3);
        QVERIFY(!readPictureHeader(static_cast<QIODevice *>(nullptr)).isValid());
    }
};

QTEST_GUILESS_MAIN(TestPictureHeader)
#include "tst_pictureheader.moc"
