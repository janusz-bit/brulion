// Pixels (src/core/util/pixels.h) against QImage (this test alone links QtGui): scaling down and up
// as QImage's smooth scaling within a few levels, the sides QSize::scaled gives, the eight EXIF
// orientations as Qt's reader turns a JPEG, flattening as QPainter draws over white, grey as
// QImage's Grayscale8 (luminance in linear light, alpha left out), premultiplying as qPremultiply, and null or odd
// input.
#include "util/pixels.h"

#include <QBuffer>
#include <QImage>
#include <QImageReader>
#include <QImageWriter>
#include <QPainter>
#include <QTest>

#include <algorithm>
#include <cstdlib>

using namespace brulion::util;

namespace {

Pixels fromQImage(const QImage &image)
{
    const QImage c = image.convertToFormat(QImage::Format_RGBA8888_Premultiplied);
    Pixels p = makePixels(c.width(), c.height());
    for (int y = 0; y < c.height(); ++y)
        std::copy_n(c.constScanLine(y), std::size_t(c.width()) * 4, p.at(0, y));
    return p;
}

// The largest difference of a channel between the two, and how many channels differ by more than
// `slack`.
struct Difference {
    int largest = 0;
    qsizetype over = 0;
};

Difference difference(const Pixels &a, const QImage &b, int slack)
{
    const Pixels q = fromQImage(b);
    Difference d;
    if (a.width != q.width || a.height != q.height)
        return {256, 1};
    for (std::size_t i = 0; i < a.rgba.size(); ++i) {
        const int delta = std::abs(int(a.rgba[i]) - int(q.rgba[i]));
        d.largest = std::max(d.largest, delta);
        d.over += delta > slack;
    }
    return d;
}

// A picture with soft gradients, a hard edge and translucency.
QImage sample(int w, int h)
{
    QImage image(w, h, QImage::Format_ARGB32);
    for (int y = 0; y < h; ++y)
        for (int x = 0; x < w; ++x)
            image.setPixel(x, y,
                           qRgba(x * 255 / std::max(1, w - 1), y * 255 / std::max(1, h - 1), x < w / 2 ? 40 : 220,
                                 128 + (x + y) % 128));
    return image;
}

// Four quadrants of their own colours (red, green, blue, white) with a black mark at the top-left
// corner: where each went says how the picture was turned (and survives JPEG).
QImage quadrants(int w, int h)
{
    QImage image(w, h, QImage::Format_RGB32);
    QPainter p(&image);
    p.fillRect(0, 0, w / 2, h / 2, Qt::red);
    p.fillRect(w / 2, 0, w - w / 2, h / 2, Qt::green);
    p.fillRect(0, h / 2, w / 2, h - h / 2, Qt::blue);
    p.fillRect(w / 2, h / 2, w - w / 2, h - h / 2, Qt::white);
    p.fillRect(0, 0, w / 8, h / 8, Qt::black);
    return image;
}

QByteArray exifSegment(int orientation)
{
    QByteArray tiff("MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01", 18);
    tiff += char(0);
    tiff += char(orientation);
    tiff += QByteArray(6, '\0');
    const QByteArray payload = QByteArray("Exif\0\0", 6) + tiff;
    const int length = int(payload.size()) + 2;
    return QByteArray("\xff\xe1", 2) + char(length >> 8) + char(length & 0xff) + payload;
}

} // namespace

class TestPixels : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void scaledAsQImage_data()
    {
        QTest::addColumn<QSize>("from");
        QTest::addColumn<QSize>("to");
        QTest::addColumn<int>("slack");
        QTest::newRow("halved") << QSize(64, 48) << QSize(32, 24) << 2;
        QTest::newRow("by 3.7") << QSize(185, 111) << QSize(50, 30) << 3;
        QTest::newRow("a photo fitted") << QSize(400, 300) << QSize(128, 96) << 3;
        QTest::newRow("narrower only") << QSize(90, 40) << QSize(31, 40) << 3;
        QTest::newRow("doubled") << QSize(20, 10) << QSize(40, 20) << 3;
    }
    void scaledAsQImage()
    {
        QFETCH(QSize, from);
        QFETCH(QSize, to);
        QFETCH(int, slack);
        const QImage image = sample(from.width(), from.height()).convertToFormat(QImage::Format_ARGB32_Premultiplied);
        const QImage qt = image.scaled(to, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
        const Pixels mine = scaled(fromQImage(image), to.width(), to.height());
        QCOMPARE(QSize(mine.width, mine.height), to);
        const Difference d = difference(mine, qt, slack);
        // (Qt's smooth scaling rounds and weighs its edges a little differently: a few levels.)
        QVERIFY2(d.over <= qsizetype(mine.rgba.size() / 50),
                 qPrintable(QStringLiteral("%1 channels beyond %2, largest %3").arg(d.over).arg(slack).arg(d.largest)));
        QVERIFY2(d.largest <= 3 * slack, qPrintable(QString::number(d.largest)));
    }

    // A flat colour stays itself at any size; premultiplied colour never above its alpha.
    void flatStaysFlat()
    {
        Pixels p = makePixels(17, 9);
        for (std::size_t i = 0; i < p.rgba.size(); i += 4) {
            p.rgba[i] = 100, p.rgba[i + 1] = 50, p.rgba[i + 2] = 0, p.rgba[i + 3] = 200;
        }
        for (const QSize s : {QSize(5, 3), QSize(40, 21), QSize(1, 1)}) {
            const Pixels q = scaled(p, s.width(), s.height());
            for (std::size_t i = 0; i < q.rgba.size(); i += 4)
                QVERIFY(q.rgba[i] == 100 && q.rgba[i + 1] == 50 && q.rgba[i + 2] == 0 && q.rgba[i + 3] == 200);
        }
    }

    void fittedSidesAsQSize_data()
    {
        QTest::addColumn<QSize>("size");
        QTest::addColumn<int>("side");
        QTest::newRow("landscape") << QSize(4000, 3000) << 1024;
        QTest::newRow("portrait") << QSize(3000, 4000) << 1024;
        QTest::newRow("square") << QSize(500, 500) << 64;
        QTest::newRow("odd") << QSize(1001, 333) << 100;
        QTest::newRow("already small") << QSize(20, 30) << 1024;
    }
    void fittedSidesAsQSize()
    {
        QFETCH(QSize, size);
        QFETCH(int, side);
        int w = 0, h = 0;
        fittedSides(size.width(), size.height(), side, &w, &h);
        const QSize qt =
                std::max(size.width(), size.height()) > side ? size.scaled(side, side, Qt::KeepAspectRatio) : size;
        QCOMPARE(QSize(w, h), qt);
        fittedSides(size.width(), size.height(), 0, &w, &h);
        QCOMPARE(QSize(w, h), size);
    }

    // Each orientation as Qt's JPEG reader turns the picture (autoTransform).
    void orientedAsQtReads_data()
    {
        QTest::addColumn<int>("orientation");
        for (int o = 1; o <= 8; ++o)
            QTest::newRow(qPrintable(QString::number(o))) << o;
    }
    void orientedAsQtReads()
    {
        QFETCH(int, orientation);
        const QImage source = quadrants(64, 32);
        QByteArray jpeg;
        {
            QBuffer b(&jpeg);
            b.open(QIODevice::WriteOnly);
            QImageWriter w(&b, "jpeg");
            w.setQuality(100);
            QVERIFY(w.write(source));
        }
        jpeg.insert(2, exifSegment(orientation));
        QBuffer in(&jpeg);
        in.open(QIODevice::ReadOnly);
        QImageReader reader(&in);
        reader.setAutoTransform(true);
        const QImage qt = reader.read();
        QVERIFY(!qt.isNull());
        const Pixels mine = oriented(fromQImage(source), orientation);
        const Difference d = difference(mine, qt, 24); // (JPEG's blur at the colours' borders)
        QVERIFY2(d.over <= qsizetype(mine.rgba.size() / 25), qPrintable(QString::number(d.over)));
    }

    void flattenedAsPainted()
    {
        const QImage image = sample(23, 17).convertToFormat(QImage::Format_ARGB32_Premultiplied);
        QImage qt(image.size(), QImage::Format_RGB32);
        qt.fill(Qt::white);
        {
            QPainter p(&qt);
            p.drawImage(0, 0, image);
        }
        const Pixels mine = flattened(fromQImage(image), 255, 255, 255);
        const Difference d = difference(mine, qt, 1);
        QCOMPARE(d.over, qsizetype(0));
        for (std::size_t i = 3; i < mine.rgba.size(); i += 4)
            QCOMPARE(mine.rgba[i], std::uint8_t(255));
    }

    void greyAsGrayscale8()
    {
        QImage image = sample(29, 13).convertToFormat(QImage::Format_ARGB32_Premultiplied);
        // (Pure primaries and a dark, faint pixel: the luminance's ends.)
        image.setPixel(0, 0, qRgba(255, 0, 0, 255));
        image.setPixel(1, 0, qRgba(0, 255, 0, 255));
        image.setPixel(2, 0, qRgba(0, 0, 255, 255));
        image.setPixel(3, 0, qRgba(3, 2, 1, 9));
        const QImage qt = image.convertToFormat(QImage::Format_Grayscale8);
        const std::vector<std::uint8_t> mine = grey(fromQImage(image));
        QCOMPARE(mine.size(), std::size_t(29 * 13));
        int largest = 0;
        for (int y = 0; y < 13; ++y)
            for (int x = 0; x < 29; ++x)
                largest = std::max(largest, std::abs(int(mine[std::size_t(y * 29 + x)]) - int(qt.constScanLine(y)[x])));
        QVERIFY2(largest <= 1, qPrintable(QString::number(largest)));
    }

    // Straight to premultiplied as qPremultiply, and back within a level where the alpha allows.
    void premultiplyAsQt()
    {
        std::vector<std::uint8_t> straight;
        for (int a = 0; a < 256; a += 5)
            for (int c = 0; c < 256; c += 17)
                straight.insert(straight.end(),
                                {std::uint8_t(c), std::uint8_t(255 - c), std::uint8_t(c / 2), std::uint8_t(a)});
        const int n = int(straight.size() / 4);
        const Pixels p = fromStraightRgba(n, 1, straight);
        QVERIFY(!p.isNull());
        for (int i = 0; i < n; ++i) {
            const std::uint8_t *s = straight.data() + i * 4;
            const QRgb qt = qPremultiply(qRgba(s[0], s[1], s[2], s[3]));
            const std::uint8_t *m = p.at(i, 0);
            QCOMPARE((QList<int>{m[0], m[1], m[2], m[3]}), (QList<int>{qRed(qt), qGreen(qt), qBlue(qt), qAlpha(qt)}));
        }
        const std::vector<std::uint8_t> back = straightRgba(p);
        for (int i = 0; i < n; ++i) {
            const int a = straight[std::size_t(i * 4 + 3)];
            if (a < 64)
                continue; // (few levels survive a small alpha)
            for (int c = 0; c < 3; ++c)
                QVERIFY(std::abs(int(back[std::size_t(i * 4 + c)]) - int(straight[std::size_t(i * 4 + c)])) <= 2);
        }
        QVERIFY(fromStraightRgba(2, 2, std::vector<std::uint8_t>(15)).isNull());
    }

    // PNG as Qt reads it back: the translucent pixels within a level (straight alpha), an opaque
    // picture exactly (and as RGB).
    void pngAsQtReadsIt()
    {
        const Pixels translucent = fromQImage(sample(31, 7));
        const std::vector<std::uint8_t> png = encodedPng(translucent);
        QVERIFY(!png.empty());
        const QImage back = QImage::fromData(png.data(), int(png.size()), "PNG");
        QVERIFY(!back.isNull());
        QVERIFY(back.hasAlphaChannel());
        QVERIFY(difference(translucent, back, 1).over == 0);
        const Pixels opaque = fromQImage(quadrants(16, 10));
        const std::vector<std::uint8_t> rgb = encodedPng(opaque);
        const QImage rgbBack = QImage::fromData(rgb.data(), int(rgb.size()), "PNG");
        QVERIFY(!rgbBack.hasAlphaChannel());
        QCOMPARE(difference(opaque, rgbBack, 0).over, qsizetype(0));
        QVERIFY(encodedPng(Pixels{}).empty());
    }

    void nullAndOdd()
    {
        QVERIFY(scaled(Pixels{}, 5, 5).isNull());
        QVERIFY(scaled(makePixels(3, 3), 0, 5).isNull());
        QVERIFY(grey(Pixels{}).empty());
        Pixels broken = makePixels(4, 4);
        broken.rgba.pop_back();
        QVERIFY(broken.isNull());
        QVERIFY(fitted(broken, 2).isNull());
        const Pixels one = makePixels(1, 1);
        QCOMPARE(oriented(one, 99).width, 1);
        const Pixels tall = scaled(makePixels(1, 1), 1, 300);
        QCOMPARE(tall.height, 300);
        QCOMPARE(fitted(makePixels(3000, 2), 100).height, 1); // (never below 1 px)
    }
};

QTEST_GUILESS_MAIN(TestPixels)
#include "tst_pixels.moc"
