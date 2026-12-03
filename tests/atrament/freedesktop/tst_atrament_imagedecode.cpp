// Pictures decoded by the system's libraries on Linux (src/atrament/freedesktop/imagedecode.h)
// against QImage's own decoding (this test alone links QtGui): PNG of every kind exactly, JPEG
// (libjpeg-turbo for both) in each EXIF orientation and scaled while decoded, WebP lossy and
// lossless, fitted to a side; broken, truncated and huge-claiming bytes; several threads at once;
// the pure parts; the Linux platforms' decodeImage is this.
#include "freedesktop/imagedecode.h"
#include "freedesktop/loopplatform.h"

#include <QBuffer>
#include <QImage>
#include <QImageReader>
#include <QImageWriter>
#include <QPainter>
#include <QTest>

#include <cstdlib>
#include <thread>

using namespace brulion::atrament;
using namespace brulion::atrament::freedesktop;

namespace {

std::span<const std::uint8_t> span(const QByteArray &b)
{
    return {reinterpret_cast<const std::uint8_t *>(b.constData()), std::size_t(b.size())};
}

QByteArray written(const QImage &image, const QByteArray &format, int quality = -1)
{
    QByteArray bytes;
    QBuffer buffer(&bytes);
    buffer.open(QIODevice::WriteOnly);
    QImageWriter writer(&buffer, format);
    writer.setQuality(quality);
    return writer.write(image) ? bytes : QByteArray();
}

// QImage's decoding of `bytes`, upright, at most `side` long (smooth), premultiplied RGBA8.
QImage qtDecoded(const QByteArray &bytes, int side = 0)
{
    QBuffer buffer;
    buffer.setData(bytes);
    buffer.open(QIODevice::ReadOnly);
    QImageReader reader(&buffer);
    reader.setAutoTransform(true);
    QImage image = reader.read();
    if (side > 0 && std::max(image.width(), image.height()) > side)
        image = image.scaled(side, side, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    return image.convertToFormat(QImage::Format_RGBA8888_Premultiplied);
}

// How many channels differ by more than `slack`, and the largest difference.
std::pair<qsizetype, int> compare(const DecodedImage &mine, const QImage &qt, int slack)
{
    if (mine.width != qt.width() || mine.height != qt.height())
        return {-1, 256};
    qsizetype over = 0;
    int largest = 0;
    for (int y = 0; y < qt.height(); ++y) {
        const uchar *q = qt.constScanLine(y);
        const std::uint8_t *m = mine.pixels.data() + std::size_t(y) * std::size_t(mine.width) * 4;
        for (int i = 0; i < mine.width * 4; ++i) {
            const int d = std::abs(int(m[i]) - int(q[i]));
            largest = std::max(largest, d);
            over += d > slack;
        }
    }
    return {over, largest};
}

QImage sample(int w, int h, bool translucent)
{
    QImage image(w, h, QImage::Format_ARGB32);
    for (int y = 0; y < h; ++y)
        for (int x = 0; x < w; ++x)
            image.setPixel(x, y,
                           qRgba(x * 255 / std::max(1, w - 1), y * 255 / std::max(1, h - 1), (x * y) % 256,
                                 translucent ? (x + 2 * y) % 256 : 255));
    return image;
}

// Large blocks of colour with a mark at the top-left corner (JPEG keeps them).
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

QByteArray withExif(QByteArray jpeg, int orientation)
{
    QByteArray tiff("II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0", 18);
    tiff += char(orientation);
    tiff += QByteArray(7, '\0');
    const QByteArray payload = QByteArray("Exif\0\0", 6) + tiff;
    const int length = int(payload.size()) + 2;
    jpeg.insert(2, QByteArray("\xff\xe1", 2) + char(length >> 8) + char(length & 0xff) + payload);
    return jpeg;
}

class NoDisplay final : public LoopPlatform {
public:
    std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &) override { return nullptr; }
    void writeClipboard(std::u16string_view) override { }
    std::optional<std::u16string> readClipboard() override { return std::nullopt; }

protected:
    bool round(std::chrono::milliseconds) override { return true; }
    bool allClosed() const override { return true; }
};

} // namespace

class TestAtramentImageDecode : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void pngExactly_data()
    {
        QTest::addColumn<QByteArray>("bytes");
        QTest::newRow("opaque") << written(sample(33, 21, false), "png");
        QTest::newRow("translucent") << written(sample(33, 21, true), "png");
        QTest::newRow("grey") << written(sample(17, 9, false).convertToFormat(QImage::Format_Grayscale8), "png");
        QTest::newRow("16 bits") << written(sample(17, 9, true).convertToFormat(QImage::Format_RGBA64), "png");
        QTest::newRow("palette") << written(quadrants(16, 16).convertToFormat(QImage::Format_Indexed8), "png");
        QTest::newRow("1 × 1") << written(sample(1, 1, true), "png");
    }
    void pngExactly()
    {
        if (!decodesPng())
            QSKIP("built without libpng");
        QFETCH(QByteArray, bytes);
        const std::optional<DecodedImage> mine = decodeWithSystemLibraries(span(bytes), 0);
        QVERIFY(mine);
        const auto [over, largest] = compare(*mine, qtDecoded(bytes), 1);
        QVERIFY2(over == 0, qPrintable(QStringLiteral("%1 over, largest %2").arg(over).arg(largest)));
    }

    void jpegAsQt_data()
    {
        QTest::addColumn<int>("orientation");
        QTest::addColumn<int>("side");
        for (int o = 1; o <= 8; ++o)
            QTest::newRow(qPrintable(QStringLiteral("orientation %1").arg(o))) << o << 0;
        QTest::newRow("fitted by an eighth") << 1 << 50;
        QTest::newRow("fitted sideways") << 6 << 70;
        QTest::newRow("fitted, not by eighths") << 1 << 333;
    }
    void jpegAsQt()
    {
        if (!decodesJpeg())
            QSKIP("built without libjpeg");
        QFETCH(int, orientation);
        QFETCH(int, side);
        const QByteArray bytes = withExif(written(quadrants(400, 240), "jpeg", 95), orientation);
        const std::optional<DecodedImage> mine = decodeWithSystemLibraries(span(bytes), side);
        QVERIFY(mine);
        const QImage qt = qtDecoded(bytes, side);
        QCOMPARE(QSize(mine->width, mine->height), qt.size());
        // (The same libjpeg decodes both; scaled, Qt from the whole and this from an eighth.)
        const auto [over, largest] = compare(*mine, qt, side ? 24 : 2);
        QVERIFY2(over <= qsizetype(mine->pixels.size() / 50),
                 qPrintable(QStringLiteral("%1 over, largest %2").arg(over).arg(largest)));
    }

    void jpegKinds()
    {
        if (!decodesJpeg())
            QSKIP("built without libjpeg");
        const QByteArray grey = written(sample(40, 30, false).convertToFormat(QImage::Format_Grayscale8), "jpeg", 95);
        const std::optional<DecodedImage> g = decodeWithSystemLibraries(span(grey), 0);
        QVERIFY(g);
        QVERIFY(compare(*g, qtDecoded(grey), 2).first == 0);
        const QImage cmykImage = quadrants(40, 30).convertToFormat(QImage::Format_CMYK8888);
        const QByteArray cmyk = written(cmykImage, "jpeg", 95);
        if (!cmyk.isEmpty() && !qtDecoded(cmyk).isNull()) {
            const std::optional<DecodedImage> c = decodeWithSystemLibraries(span(cmyk), 0);
            QVERIFY(c);
            const auto [over, largest] = compare(*c, qtDecoded(cmyk), 3);
            QVERIFY2(over <= qsizetype(c->pixels.size() / 50),
                     qPrintable(QStringLiteral("cmyk: %1 over, largest %2").arg(over).arg(largest)));
        }
    }

    void webpAsQt()
    {
        if (!decodesWebp())
            QSKIP("built without libwebp");
        if (!QImageWriter::supportedImageFormats().contains("webp"))
            QSKIP("Qt has no WebP here to compare with");
        const QByteArray lossless = written(sample(48, 32, true), "webp", 100);
        const std::optional<DecodedImage> l = decodeWithSystemLibraries(span(lossless), 0);
        QVERIFY(l);
        QVERIFY(compare(*l, qtDecoded(lossless), 1).first == 0);
        const QByteArray lossy = written(quadrants(120, 80), "webp", 80);
        const std::optional<DecodedImage> y = decodeWithSystemLibraries(span(lossy), 0);
        QVERIFY(y);
        QVERIFY(compare(*y, qtDecoded(lossy), 2).first <= qsizetype(y->pixels.size() / 100));
        const std::optional<DecodedImage> fitted = decodeWithSystemLibraries(span(lossy), 30);
        QVERIFY(fitted);
        QCOMPARE(QSize(fitted->width, fitted->height), QSize(30, 20));
    }

    void pngFitted()
    {
        if (!decodesPng())
            QSKIP("built without libpng");
        const QByteArray bytes = written(sample(64, 40, true), "png");
        const std::optional<DecodedImage> mine = decodeWithSystemLibraries(span(bytes), 16);
        QVERIFY(mine);
        const QImage qt = qtDecoded(bytes, 16);
        QCOMPARE(QSize(mine->width, mine->height), QSize(16, 10));
        QVERIFY(compare(*mine, qt, 6).first <= qsizetype(mine->pixels.size() / 20));
        // Never enlarged.
        const std::optional<DecodedImage> big = decodeWithSystemLibraries(span(bytes), 1000);
        QCOMPARE(QSize(big->width, big->height), QSize(64, 40));
    }

    void brokenTruncatedHuge()
    {
        for (const QByteArray &bytes : {QByteArray("zażółć gęślą jaźń, nie obrazek"), QByteArray(4, '\xff'),
                                        QByteArray("\x89PNG\r\n\x1a\nxxxxxxxxxxxxxxxxxxxxxxxxx")})
            QVERIFY(!decodeWithSystemLibraries(span(bytes), 0));
        // Every prefix of a PNG and a JPEG: nothing, or a picture of the right size; never a crash.
        for (const QByteArray &whole : {written(sample(20, 10, true), "png"), written(quadrants(64, 48), "jpeg")}) {
            for (qsizetype n = 0; n < whole.size(); n += std::max<qsizetype>(1, whole.size() / 97)) {
                const std::optional<DecodedImage> part = decodeWithSystemLibraries(span(whole.first(n)), 0);
                if (part)
                    QVERIFY(part->width > 0 && part->height > 0
                            && part->pixels.size() == std::size_t(part->width * part->height * 4));
            }
        }
        // A PNG whose header claims 100 000 × 100 000: not decoded (nothing allocated for it).
        if (decodesPng()) {
            QByteArray huge = written(sample(4, 4, false), "png");
            const char sides[8] = {0, 1, char(0x86), char(0xa0), 0, 1, char(0x86), char(0xa0)};
            huge.replace(16, 8, QByteArray(sides, 8));
            QVERIFY(!decodeWithSystemLibraries(span(huge), 0));
        }
    }

    void severalThreadsAtOnce()
    {
        if (!decodesJpeg() || !decodesPng())
            QSKIP("built without libjpeg or libpng");
        const QByteArray jpeg = withExif(written(quadrants(300, 200), "jpeg"), 6);
        const QByteArray png = written(sample(90, 60, true), "png");
        const std::optional<DecodedImage> j0 = decodeWithSystemLibraries(span(jpeg), 64);
        const std::optional<DecodedImage> p0 = decodeWithSystemLibraries(span(png), 0);
        std::atomic<int> same{0};
        std::vector<std::thread> threads;
        for (int t = 0; t < 8; ++t) {
            threads.emplace_back([&, t] {
                for (int k = 0; k < 10; ++k) {
                    const QByteArray &b = (t + k) % 2 ? jpeg : png;
                    const std::optional<DecodedImage> d = decodeWithSystemLibraries(span(b), (t + k) % 2 ? 64 : 0);
                    const std::optional<DecodedImage> &want = (t + k) % 2 ? j0 : p0;
                    if (d && d->pixels == want->pixels)
                        ++same;
                }
            });
        }
        for (std::thread &t : threads)
            t.join();
        QCOMPARE(same.load(), 80);
    }

    void pureParts()
    {
        int w = 0, h = 0;
        fitSides(4000, 3000, 1024, &w, &h);
        QCOMPARE(QSize(w, h), QSize(4000, 3000).scaled(1024, 1024, Qt::KeepAspectRatio));
        fitSides(3000, 4000, 0, &w, &h);
        QCOMPARE(QSize(w, h), QSize(3000, 4000));
        DecodedImage flat{9, 5, {}};
        for (int i = 0; i < 45; ++i)
            flat.pixels.insert(flat.pixels.end(), {90, 60, 30, 200});
        const DecodedImage small = scaledDown(flat, 4, 2);
        QCOMPARE(small.pixels.size(), std::size_t(4 * 2 * 4));
        for (std::size_t i = 0; i < small.pixels.size(); i += 4)
            QVERIFY(small.pixels[i] == 90 && small.pixels[i + 1] == 60 && small.pixels[i + 2] == 30
                    && small.pixels[i + 3] == 200);
        QVERIFY(scaledDown(flat, 10, 5).pixels.empty()); // (never enlarged)
        DecodedImage row{3, 1, {1, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255}};
        const DecodedImage turned = turnedUpright(row, 6);
        QCOMPARE(turned.width, 1);
        QCOMPARE(turned.height, 3);
        QCOMPARE(turned.pixels[0], std::uint8_t(1));
        QCOMPARE(turnedUpright(row, 2).pixels[0], std::uint8_t(3));
        const QByteArray exif = withExif(QByteArray("\xff\xd8", 2), 8).mid(6);
        QCOMPARE(exifOrientation(span(exif)), 8);
        QCOMPARE(exifOrientation(span(QByteArray("Exif\0\0MM", 8))), 1);
    }

    void theLinuxPlatformsDecodeSo()
    {
        if (!decodesPng())
            QSKIP("built without libpng");
        NoDisplay platform;
        const QByteArray bytes = written(sample(12, 7, true), "png");
        const std::optional<DecodedImage> d = platform.decodeImage(span(bytes), 0);
        QVERIFY(d);
        QCOMPARE(QSize(d->width, d->height), QSize(12, 7));
    }
};

QTEST_GUILESS_MAIN(TestAtramentImageDecode)
#include "tst_atrament_imagedecode.moc"
