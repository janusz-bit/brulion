// PictureCache (src/app/editor/atrament/picturecache.h; docs/ATRAMENT.md M2 step 5, "Pictures"): a
// note's pictures decoded off the GUI thread for Atrament — at the side their place shows them
// (PictureDecode's steps, never enlarged), premultiplied RGBA, from local files and data: URLs,
// held pictures never evicted, the least recently asked for going first over the byte budget, a
// header claiming too many pixels refused, a failure remembered until the file changes; the
// platform's decoders first for still pictures (Platform::decodeImage on the workers), its
// asynchronous ones (the browser's) when nothing else decodes the file.
#include "animatedgif.h"
#include "exifjpeg.h"
#include "picturecache.h"
#include "qtpicturecodec.h"
#include "svgpicture.h"

#include <QBuffer>
#include <QImage>
#include <QImageWriter>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QThread>
#include <QTimer>
#include <QUrl>

#include "ui/platform.h"

#include <array>
#include <atomic>

using namespace brulion::editor::atr;
using namespace Qt::StringLiterals;

namespace {

QByteArray png(int w, int h, QColor colour)
{
    QImage image(w, h, QImage::Format_ARGB32);
    image.fill(colour);
    QByteArray bytes;
    QBuffer buffer(&bytes);
    buffer.open(QIODevice::WriteOnly);
    QImageWriter writer(&buffer, "png");
    writer.write(image);
    return bytes;
}

QUrl writeFile(const QTemporaryDir &dir, const QString &name, const QByteArray &bytes)
{
    QFile f(dir.filePath(name));
    if (!f.open(QIODevice::WriteOnly))
        return {};
    f.write(bytes);
    return QUrl::fromLocalFile(f.fileName());
}

quint32 crc32(const QByteArray &data)
{
    quint32 c = 0xffffffffu;
    for (const char ch : data) {
        c ^= quint8(ch);
        for (int k = 0; k < 8; ++k)
            c = (c >> 1) ^ (0xedb88320u & (0u - (c & 1u)));
    }
    return c ^ 0xffffffffu;
}

QByteArray be32(quint32 v)
{
    return QByteArray(std::array<char, 4>{char(v >> 24), char(v >> 16), char(v >> 8), char(v)}.data(), 4);
}

// A PNG whose header says `w` × `h` and nothing else (a picture of 10 000 × 10 000 for nothing).
QByteArray pngHeaderOnly(quint32 w, quint32 h)
{
    QByteArray ihdr = "IHDR" + be32(w) + be32(h);
    ihdr.append(char(8)).append(char(6)).append(char(0)).append(char(0)).append(char(0));
    return QByteArray("\x89PNG\r\n\x1a\n", 8) + be32(13) + ihdr + be32(crc32(ihdr));
}

// The same with an empty IDAT and IEND after it: a header the reader reads (libpng's info needs
// the chunks up to the first IDAT), pixels it never gets.
QByteArray pngHugeHeader(quint32 w, quint32 h)
{
    const auto chunk = [](const QByteArray &type) { return be32(0) + type + be32(crc32(type)); };
    return pngHeaderOnly(w, h) + chunk("IDAT") + chunk("IEND");
}

namespace at = brulion::atrament;

// A picture of one colour as a platform's decoder returns it (premultiplied RGBA8).
at::DecodedImage solid(int w, int h, std::array<std::uint8_t, 4> rgba)
{
    at::DecodedImage d{w, h, {}};
    for (int i = 0; i < w * h; ++i)
        d.pixels.insert(d.pixels.end(), rgba.begin(), rgba.end());
    return d;
}

// A platform with decoders the test sets: `decoder` as Platform::decodeImage (any thread), and,
// when `later` is set, an asynchronous one as the browser's (decodeImage has none; the answer
// posted to the main thread). Its main-thread tasks run in Qt's event loop.
class DecodingPlatform final : public at::Platform {
public:
    std::function<std::optional<at::DecodedImage>(std::span<const std::uint8_t>, int)> decoder;
    std::function<std::optional<at::DecodedImage>(std::span<const std::uint8_t>, int)> later;
    std::atomic<int> calls = 0;
    std::atomic<int> laterCalls = 0;
    std::atomic<int> lastSide = 0;
    std::atomic<bool> offTheMainThread = false;
    bool laterOnTheMainThread = false;
    bool hold = false; // keep the asynchronous answer for answerHeld()
    std::function<void()> held;

    std::optional<at::DecodedImage> decodeImage(std::span<const std::uint8_t> bytes, int maxSide) override
    {
        ++calls;
        lastSide = maxSide;
        offTheMainThread = QThread::currentThread() != qApp->thread();
        return decoder ? decoder(bytes, maxSide) : std::nullopt;
    }
    void decodeImageAsync(std::span<const std::uint8_t> bytes, int maxSide,
                          std::function<void(std::optional<at::DecodedImage>)> done) override
    {
        if (!later) {
            at::Platform::decodeImageAsync(bytes, maxSide, std::move(done));
            return;
        }
        ++laterCalls;
        laterOnTheMainThread = QThread::currentThread() == qApp->thread();
        auto answer = [done = std::move(done), image = later(bytes, maxSide)]() mutable { done(std::move(image)); };
        if (hold)
            held = std::move(answer);
        else
            post(std::move(answer));
    }
    std::unique_ptr<at::PlatformWindow> openWindow(const at::WindowOptions &) override { return nullptr; }
    void post(std::function<void()> task) override { QTimer::singleShot(0, qApp, std::move(task)); }
    at::TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) override
    {
        QTimer::singleShot(delay, qApp, std::move(task));
        return 0;
    }
    void cancel(at::TimerId) override { }
    std::chrono::steady_clock::time_point now() const override { return std::chrono::steady_clock::now(); }
    void writeClipboard(std::u16string_view) override { }
    std::optional<std::u16string> readClipboard() override { return std::nullopt; }
};

} // namespace

class TestAtramentPictureCache : public QObject {
    Q_OBJECT
private Q_SLOTS:
    // (Pictures the Qt app's codec decodes — animations, SVG beyond Atrament's subset, any plugin's
    // format: platform/picturecodec.h, as main.cpp installs it.)
    void initTestCase() { brulion::platform::installQtPictureCodec(); }

    void sidesInSteps();
    void decodesForTheSide();
    void dataUrlsAndNames();
    void budgetEvictsTheLeastRecent();
    void refusesHugeHeaders();
    void failureRemembered();
    void animatedGifFrames();
    void largeAnimationDecodedSmaller();
    void imageProviderPictures();
    void photosTurnedByTheirOrientation_data();
    void photosTurnedByTheirOrientation();
    void platformDecodesStillPictures();
    void animationsStayWithTheReader();
    void readerWhenThePlatformHasNone();
    void browserDecodesLater();
    void hugePicturesNeverReachThePlatform();
    void wrongAnswersAreNone_data();
    void wrongAnswersAreNone();
    void svgDrawnByAtrament();
    void svgBeyondTheSubsetIsNotDrawn();
    void svgInTheCache();
};

void TestAtramentPictureCache::sidesInSteps()
{
    QCOMPARE(PictureCache::sideFor(10, 10, 1), PictureCache::MinSide);
    QCOMPARE(PictureCache::sideFor(400, 300, 1), 448);  // 64 px steps up to 512
    QCOMPARE(PictureCache::sideFor(400, 300, 2), 896);  // 128 px steps above
    QCOMPARE(PictureCache::sideFor(1500, 800, 2), PictureCache::MaxSide);
    QCOMPARE(PictureCache::sideFor(0, 0, 0), PictureCache::MinSide);
    QVERIFY(PictureCache::readable(QUrl::fromLocalFile(u"/tmp/łąka.png"_s)));
    QVERIFY(PictureCache::readable(QUrl(u"data:image/png;base64,AAAA"_s)));
    QVERIFY(!PictureCache::readable(QUrl(u"image://drawing/szkic.svg"_s)));
    QVERIFY(!PictureCache::readable(QUrl(u"https://example.com/kot.jpg"_s)));
}

void TestAtramentPictureCache::decodesForTheSide()
{
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"żółw.png"_s, png(1000, 500, QColor(200, 30, 30)));
    PictureCache cache;
    int changes = 0;
    const int id = cache.subscribe([&changes] { ++changes; });
    PictureCache::Result r = cache.picture(u"assets/żółw.png"_s, url, 256, QSize(1000, 500));
    QVERIFY(!r.image);
    QVERIFY(r.loading);
    QTRY_VERIFY(cache.contains(u"assets/żółw.png"_s));
    QCOMPARE(changes, 1);
    r = cache.picture(u"assets/żółw.png"_s, url, 256, QSize(1000, 500));
    QVERIFY(r.image);
    QVERIFY(!r.loading);
    // Fitted into 256 × 256, its shape kept; the file's own size known.
    QCOMPARE(r.image->width, 256);
    QCOMPARE(r.image->height, 128);
    QCOMPARE(r.natural, QSize(1000, 500));
    // Premultiplied RGBA of the file's colour.
    const brulion::atrament::Pixel p = r.image->pixels[std::size_t(64 * 256 + 128)];
    QCOMPARE(int(p.r), 200);
    QCOMPARE(int(p.g), 30);
    QCOMPARE(int(p.a), 255);
    QCOMPARE(cache.bytes(), qint64(256 * 128 * 4));
    // A larger side: decoded again, the smaller one shown meanwhile.
    r = cache.picture(u"assets/żółw.png"_s, url, 640, QSize(1000, 500));
    QVERIFY(r.image);
    QCOMPARE(r.image->width, 256);
    QVERIFY(r.loading);
    QTRY_COMPARE(cache.picture(u"assets/żółw.png"_s, url, 640, QSize(1000, 500)).image->width, 640);
    QCOMPARE(cache.count(), 1);
    // A side twice as large as asked for is good enough (no decode for a smaller frame).
    r = cache.picture(u"assets/żółw.png"_s, url, 384, QSize(1000, 500));
    QVERIFY(!r.loading);
    QCOMPARE(r.image->width, 640);
    // Never enlarged: a small picture at its own size satisfies any larger side.
    const QUrl small = writeFile(dir, u"mały.png"_s, png(40, 30, Qt::blue));
    cache.picture(u"mały"_s, small, 1024, QSize(40, 30));
    QTRY_VERIFY(cache.contains(u"mały"_s));
    r = cache.picture(u"mały"_s, small, 2048, QSize(40, 30));
    QCOMPARE(r.image->width, 40);
    QVERIFY(!r.loading);
    cache.unsubscribe(id);
}

void TestAtramentPictureCache::dataUrlsAndNames()
{
    // The browser's attachments: data: URLs.
    const QByteArray bytes = png(64, 32, QColor(10, 200, 10));
    const QUrl url(u"data:image/png;base64,"_s + QString::fromLatin1(bytes.toBase64()));
    PictureCache cache;
    cache.picture(u"assets/trawa.png"_s, url, 64);
    QTRY_VERIFY(cache.contains(u"assets/trawa.png"_s));
    const PictureCache::Result r = cache.peek(u"assets/trawa.png"_s);
    QCOMPARE(r.image->width, 64);
    QCOMPARE(r.image->height, 32);
    QCOMPARE(int(r.image->pixels[0].g), 200);
    QVERIFY(PictureCache::decodableName(u"assets/łąka.png"_s));
    QVERIFY(PictureCache::decodableName(u"notatka"_s));
}

void TestAtramentPictureCache::budgetEvictsTheLeastRecent()
{
    QTemporaryDir dir;
    PictureCache cache;
    const qint64 one = 100 * 100 * 4;
    cache.setBudget(one * 3 / 2);
    const QStringList names{u"jeden"_s, u"dwa"_s, u"trzy"_s};
    QList<QUrl> urls;
    for (const QString &n : names)
        urls.append(writeFile(dir, n + u".png"_s, png(100, 100, Qt::red)));
    cache.picture(names[0], urls[0], 128, QSize(100, 100));
    QTRY_VERIFY(cache.contains(names[0]));
    // Nobody holds the first: the second puts it out.
    cache.picture(names[1], urls[1], 128, QSize(100, 100));
    QTRY_VERIFY(cache.contains(names[1]));
    QVERIFY(!cache.contains(names[0]));
    QCOMPARE(cache.bytes(), one);
    // Its size stays known (its frame keeps its place), only the pixels went.
    QCOMPARE(cache.peek(names[0]).natural, QSize(100, 100));
    // A held picture (on screen) stays, over the budget: nothing is decoded twice per frame.
    auto held = cache.picture(names[1], urls[1], 128, QSize(100, 100)).image;
    QVERIFY(held);
    cache.picture(names[2], urls[2], 128, QSize(100, 100));
    QTRY_VERIFY(cache.contains(names[2]));
    QVERIFY(cache.contains(names[1]));
    QCOMPARE(cache.bytes(), 2 * one);
    // Let go of, the least recently asked for goes when the budget is next looked at.
    held.reset();
    cache.setBudget(one * 3 / 2);
    QVERIFY(!cache.contains(names[1]));
    QVERIFY(cache.contains(names[2]));
    QCOMPARE(cache.bytes(), one);
}

void TestAtramentPictureCache::refusesHugeHeaders()
{
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"olbrzym.png"_s, pngHugeHeader(10000, 10000));
    PictureCache cache;
    QSignalSpy decoded(&cache, &PictureCache::decoded);
    cache.picture(u"olbrzym"_s, url, 512, QSize(10000, 10000));
    QTRY_COMPARE(decoded.count(), 1);
    const PictureCache::Result r = cache.picture(u"olbrzym"_s, url, 512, QSize(10000, 10000));
    QVERIFY(r.failed);
    QVERIFY(!r.image);
    QCOMPARE(cache.bytes(), 0);
}

void TestAtramentPictureCache::failureRemembered()
{
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"zepsuty.png"_s, QByteArray("to nie jest obrazek, tylko tekst"));
    PictureCache cache;
    QSignalSpy decoded(&cache, &PictureCache::decoded);
    cache.picture(u"zepsuty"_s, url, 256, QSize(20, 20));
    QTRY_COMPARE(decoded.count(), 1);
    QVERIFY(cache.picture(u"zepsuty"_s, url, 256, QSize(20, 20)).failed);
    QCOMPARE(cache.pending(), 0); // (no new try every frame)
    // The file replaced by one of another size: tried again.
    writeFile(dir, u"zepsuty.png"_s, png(30, 20, Qt::green));
    const PictureCache::Result r = cache.picture(u"zepsuty"_s, url, 256, QSize(30, 20));
    QVERIFY(!r.failed);
    QTRY_VERIFY(cache.contains(u"zepsuty"_s));
}

void TestAtramentPictureCache::animatedGifFrames()
{
    // A GIF of three frames: every frame decoded (whole), how long each shows, the first as `image`.
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"ruch.gif"_s, animatedGif(40, 20, {Qt::red, Qt::green, Qt::blue}, 10));
    PictureCache cache;
    QVERIFY(!cache.picture(u"ruch"_s, url, 64).image);
    QTRY_VERIFY(cache.contains(u"ruch"_s));
    {
        const PictureCache::Result r = cache.picture(u"ruch"_s, url, 64);
        QVERIFY(r.image);
        QVERIFY(r.animation);
        QCOMPARE(int(r.animation->frames.size()), 3);
        QCOMPARE(r.animation->delays, (std::vector<int>{100, 100, 100}));
        QCOMPARE(r.animation->duration, 300);
        QCOMPARE(r.image, r.animation->frames.front());
        QCOMPARE(r.natural, QSize(40, 20));
        const QList<QColor> colours{Qt::red, Qt::green, Qt::blue};
        for (int k = 0; k < 3; ++k) {
            const auto &frame = *r.animation->frames[std::size_t(k)];
            QCOMPARE(frame.width, 40);
            QCOMPARE(frame.height, 20);
            const brulion::atrament::Pixel p = frame.pixels[std::size_t(20 * 40 + 10) % frame.pixels.size()];
            QCOMPARE(int(p.r), colours[k].red());
            QCOMPARE(int(p.g), colours[k].green());
            QCOMPARE(int(p.b), colours[k].blue());
        }
        QCOMPARE(cache.bytes(), qint64(3 * 40 * 20 * 4));
    }
    // Held while somebody draws it, the frames with it: the budget lets go of nothing then.
    std::shared_ptr<const PictureCache::Animation> held = cache.peek(u"ruch"_s).animation;
    QVERIFY(held);
    cache.setBudget(0);
    QVERIFY(cache.contains(u"ruch"_s));
    held.reset();
    cache.setBudget(0);
    QVERIFY(!cache.contains(u"ruch"_s));
    // A GIF of one frame is a still picture.
    const QUrl still = writeFile(dir, u"jeden.gif"_s, animatedGif(8, 8, {Qt::yellow}, 10));
    cache.setBudget(48LL * 1024 * 1024);
    (void)cache.picture(u"jeden"_s, still, 64);
    QTRY_VERIFY(cache.contains(u"jeden"_s));
    QVERIFY(!cache.picture(u"jeden"_s, still, 64).animation);
}

void TestAtramentPictureCache::largeAnimationDecodedSmaller()
{
    // Four frames of 1600 × 1600 would be 41 MB: decoded smaller, all of them within the cap.
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"duży.gif"_s, animatedGif(1600, 1600, {Qt::red, Qt::green, Qt::blue, Qt::black}, 1));
    PictureCache cache;
    (void)cache.picture(u"duży"_s, url, 2048);
    QTRY_VERIFY_WITH_TIMEOUT(cache.contains(u"duży"_s), 20000);
    const PictureCache::Result r = cache.picture(u"duży"_s, url, 2048);
    QVERIFY(r.animation);
    QCOMPARE(int(r.animation->frames.size()), 4);
    QVERIFY(r.image->width < 1600 && r.image->width == r.image->height);
    QVERIFY(cache.bytes() <= PictureCache::MaxAnimationBytes);
    QCOMPARE(r.animation->delays.front(), 100); // (a hundredth: shown for 100 ms, as browsers do)
}

void TestAtramentPictureCache::imageProviderPictures()
{
    // image://<id>/…: a provider's picture (a drawing's preview), fitted into the side asked for,
    // its own size known; an unregistered provider's URL is not the cache's.
    const QUrl url(u"image://rysunek/assets/szkic.excalidraw?v=1&dark=1"_s);
    QVERIFY(!PictureCache::readable(url));
    QString asked;
    QSize requested;
    PictureCache::setImageProvider(u"rysunek"_s, [&asked, &requested](const QString &id, QSize *size, const QSize &req) {
        // (On the cache's thread: the test reads it after the decode came back.)
        asked = id;
        requested = req;
        if (size)
            *size = QSize(800, 400);
        QImage picture(req.width(), req.width() / 2, QImage::Format_ARGB32);
        picture.fill(QColor(20, 40, 160));
        return PictureCache::pixels(picture);
    });
    QVERIFY(PictureCache::readable(url));
    PictureCache cache;
    (void)cache.picture(u"drawing:szkic"_s, url, 256, QSize(800, 400), true);
    QTRY_VERIFY(cache.contains(u"drawing:szkic"_s));
    const PictureCache::Result r = cache.picture(u"drawing:szkic"_s, url, 256, QSize(800, 400), true);
    QCOMPARE(asked, u"assets/szkic.excalidraw?v=1&dark=1"_s);
    QCOMPARE(requested, QSize(256, 256));
    QCOMPARE(r.natural, QSize(800, 400));
    QCOMPARE(r.image->width, 256);
    QCOMPARE(r.image->height, 128);
    QCOMPARE(int(r.image->pixels.front().b), 160);
    PictureCache::setImageProvider(u"rysunek"_s, {});
    QVERIFY(!PictureCache::readable(url));
}

// A photo stored sideways with its EXIF orientation shown upright, as QML's Image (autoTransform)
// and editor::pictureSize give it: its size the upright one (a quarter turn transposes it), the
// side asked for fitting the upright picture, its pixels turned — the file's left column the
// picture's top row for a quarter turn clockwise (6).
void TestAtramentPictureCache::photosTurnedByTheirOrientation_data()
{
    QTest::addColumn<int>("orientation");
    QTest::addColumn<QSize>("shown");
    QTest::newRow("upright (1)") << 1 << QSize(80, 40);
    QTest::newRow("upside down (3)") << 3 << QSize(80, 40);
    QTest::newRow("a quarter turn clockwise (6)") << 6 << QSize(40, 80);
    QTest::newRow("a quarter turn back (8)") << 8 << QSize(40, 80);
}

void TestAtramentPictureCache::photosTurnedByTheirOrientation()
{
    QFETCH(int, orientation);
    QFETCH(QSize, shown);
    // 80 × 40 as stored: its left half red, its right half blue.
    QImage stored(80, 40, QImage::Format_RGB32);
    stored.fill(Qt::blue);
    for (int y = 0; y < 40; ++y)
        for (int x = 0; x < 40; ++x)
            stored.setPixel(x, y, qRgb(255, 0, 0));
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"zdjęcie.jpg"_s, brulion::test::exifOrientedJpeg(stored, quint16(orientation)));
    PictureCache cache;
    cache.picture(u"zdjęcie"_s, url, 64, shown);
    QTRY_VERIFY(cache.contains(u"zdjęcie"_s));
    const PictureCache::Result r = cache.picture(u"zdjęcie"_s, url, 64, shown);
    QVERIFY(r.image);
    QCOMPARE(r.natural, shown);
    // Fitted into 64 × 64 upright: 64 × 32 or 32 × 64.
    QCOMPARE(QSize(r.image->width, r.image->height), shown.scaled(64, 64, Qt::KeepAspectRatio));
    if (orientation == 6) {
        // The file's left (red) half is the upright picture's top half.
        const brulion::atrament::Pixel top = r.image->pixels[std::size_t(4 * r.image->width + r.image->width / 2)];
        const brulion::atrament::Pixel bottom =
                r.image->pixels[std::size_t((r.image->height - 5) * r.image->width + r.image->width / 2)];
        QVERIFY2(top.r > 200 && top.b < 60, qPrintable(u"top %1,%2,%3"_s.arg(top.r).arg(top.g).arg(top.b)));
        QVERIFY2(bottom.b > 200 && bottom.r < 60, qPrintable(u"bottom %1,%2,%3"_s.arg(bottom.r).arg(bottom.g).arg(bottom.b)));
    }
    if (orientation == 3) {
        // Upside down: the file's left (red) half is the picture's right half.
        const brulion::atrament::Pixel right = r.image->pixels[std::size_t(16 * r.image->width + r.image->width - 5)];
        QVERIFY2(right.r > 200 && right.b < 60, qPrintable(u"right %1,%2,%3"_s.arg(right.r).arg(right.g).arg(right.b)));
    }
}

// On a platform with decoders of its own (Android's ImageDecoder, Windows' WIC) a still picture is
// theirs, decoded on the cache's workers at the side asked for; its own size from the file's header.
void TestAtramentPictureCache::platformDecodesStillPictures()
{
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"łódź.png"_s, png(1000, 500, QColor(200, 30, 30)));
    auto platform = std::make_shared<DecodingPlatform>();
    platform->decoder = [](std::span<const std::uint8_t> bytes, int) {
        // (A PNG's bytes, as the file has them.)
        return bytes.size() > 8 && bytes[1] == 'P' ? std::optional(solid(4, 2, {0, 128, 0, 255})) : std::nullopt;
    };
    PictureCache cache;
    cache.setPlatform(platform);
    (void)cache.picture(u"łódź"_s, url, 256);
    QTRY_VERIFY(cache.contains(u"łódź"_s));
    const PictureCache::Result r = cache.picture(u"łódź"_s, url, 256);
    QCOMPARE(r.image->width, 4);
    QCOMPARE(r.image->height, 2);
    QCOMPARE(int(r.image->pixels[0].g), 128);
    QCOMPARE(int(r.image->pixels[0].a), 255);
    QCOMPARE(r.natural, QSize(1000, 500)); // the header's
    QCOMPARE(platform->calls.load(), 1);
    QCOMPARE(platform->lastSide.load(), 256);
    QVERIFY(platform->offTheMainThread);
    QCOMPARE(cache.bytes(), qint64(4 * 2 * 4));
    // Asked again larger: decoded again (the platform's picture was made smaller than the file).
    (void)cache.picture(u"łódź"_s, url, 512);
    QTRY_COMPARE(platform->calls.load(), 2);
    QCOMPARE(platform->lastSide.load(), 512);
    // A file smaller than the side: at its own size, good for any larger side.
    const QUrl small = writeFile(dir, u"mały.png"_s, png(4, 2, Qt::blue));
    (void)cache.picture(u"mały"_s, small, 256);
    QTRY_VERIFY(cache.contains(u"mały"_s));
    QTRY_COMPARE(cache.pending(), 0);
    const int before = platform->calls.load();
    QVERIFY(!cache.picture(u"mały"_s, small, 1024).loading);
    QCOMPARE(platform->calls.load(), before);
    // A picture of one pixel is one.
    platform->decoder = [](std::span<const std::uint8_t>, int) { return std::optional(solid(1, 1, {0, 128, 0, 255})); };
    const QUrl dot = writeFile(dir, u"kropka.png"_s, png(1, 1, Qt::blue));
    (void)cache.picture(u"kropka"_s, dot, 64);
    QTRY_VERIFY(cache.contains(u"kropka"_s));
    QCOMPARE(int(cache.picture(u"kropka"_s, dot, 64).image->pixels[0].g), 128); // the platform's
}

// An animated picture stays QImageReader's (the platforms give its first frame only).
void TestAtramentPictureCache::animationsStayWithTheReader()
{
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"ruch.gif"_s, animatedGif(40, 20, {Qt::red, Qt::green, Qt::blue}, 10));
    auto platform = std::make_shared<DecodingPlatform>();
    platform->decoder = [](std::span<const std::uint8_t>, int) { return std::optional(solid(1, 1, {0, 0, 0, 255})); };
    PictureCache cache;
    cache.setPlatform(platform);
    (void)cache.picture(u"ruch"_s, url, 64);
    QTRY_VERIFY(cache.contains(u"ruch"_s));
    const PictureCache::Result r = cache.picture(u"ruch"_s, url, 64);
    QVERIFY(r.animation);
    QCOMPARE(int(r.animation->frames.size()), 3);
    QCOMPARE(platform->calls.load(), 0);
}

// The platform has no decoder for it (the desktop's Qt platform has none at all): QImageReader's.
void TestAtramentPictureCache::readerWhenThePlatformHasNone()
{
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"żółw.png"_s, png(1000, 500, QColor(200, 30, 30)));
    auto platform = std::make_shared<DecodingPlatform>();
    PictureCache cache;
    cache.setPlatform(platform);
    (void)cache.picture(u"żółw"_s, url, 256);
    QTRY_VERIFY(cache.contains(u"żółw"_s));
    const PictureCache::Result r = cache.picture(u"żółw"_s, url, 256);
    QCOMPARE(r.image->width, 256);
    QCOMPARE(r.image->height, 128);
    QCOMPARE(int(r.image->pixels[0].r), 200);
    QCOMPARE(platform->calls.load(), 1);
    QCOMPARE(platform->laterCalls.load(), 0);
    // A thin strip: never thinner than a pixel.
    const QUrl strip = writeFile(dir, u"pasek.png"_s, png(2000, 1, Qt::red));
    (void)cache.picture(u"pasek"_s, strip, 64);
    QTRY_VERIFY(cache.contains(u"pasek"_s));
    QCOMPARE(cache.picture(u"pasek"_s, strip, 64).image->height, 1);
    QCOMPARE(cache.picture(u"pasek"_s, strip, 64).image->width, 64);
    const QUrl tall = writeFile(dir, u"słup.png"_s, png(1, 2000, Qt::red));
    (void)cache.picture(u"słup"_s, tall, 64);
    QTRY_VERIFY(cache.contains(u"słup"_s));
    QCOMPARE(cache.picture(u"słup"_s, tall, 64).image->width, 1);
    QCOMPARE(cache.picture(u"słup"_s, tall, 64).image->height, 64);
}

// A platform's answer against its contract (no size, too few pixels) is none: the reader's picture.
void TestAtramentPictureCache::wrongAnswersAreNone_data()
{
    QTest::addColumn<int>("w");
    QTest::addColumn<int>("h");
    QTest::addColumn<int>("pixels");
    QTest::newRow("no width") << 0 << 2 << 0;
    QTest::newRow("no height") << 2 << 0 << 0;
    QTest::newRow("negative") << -2 << -2 << 16;
    QTest::newRow("too few pixels") << 2 << 2 << 3;
    QTest::newRow("too many pixels") << 2 << 2 << 5;
}

void TestAtramentPictureCache::wrongAnswersAreNone()
{
    QFETCH(int, w);
    QFETCH(int, h);
    QFETCH(int, pixels);
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"kwadrat.png"_s, png(8, 8, Qt::red));
    const QUrl heic = writeFile(dir, u"kwadrat.heic"_s, QByteArray("ftypheic"));
    auto platform = std::make_shared<DecodingPlatform>();
    const auto wrong = [=](std::span<const std::uint8_t>, int) {
        at::DecodedImage d{w, h, std::vector<std::uint8_t>(std::size_t(pixels) * 4, 255)};
        return std::optional(d);
    };
    platform->decoder = wrong;
    platform->later = wrong;
    PictureCache cache;
    cache.setPlatform(platform);
    (void)cache.picture(u"png"_s, url, 64);
    QTRY_VERIFY(cache.contains(u"png"_s));
    QCOMPARE(cache.picture(u"png"_s, url, 64).image->width, 8); // QImageReader's
    (void)cache.picture(u"heic"_s, heic, 64);
    QTRY_VERIFY(cache.picture(u"heic"_s, heic, 64).failed); // nothing else decodes it
}

// The browser decodes later (createImageBitmap is a promise): a file nothing else decodes is asked
// of decodeImageAsync on the main thread; its answer (or none: a failure) comes back as a decode.
void TestAtramentPictureCache::browserDecodesLater()
{
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"zdjęcie.heic"_s, QByteArray("ftypheic, nie dla QImageReader"));
    auto platform = std::make_shared<DecodingPlatform>();
    platform->later = [](std::span<const std::uint8_t> bytes, int) {
        return bytes.size() > 4 && bytes[0] == 'f' ? std::optional(solid(3, 3, {0, 0, 255, 255})) : std::nullopt;
    };
    PictureCache cache;
    cache.setPlatform(platform);
    int changes = 0;
    cache.subscribe([&changes] { ++changes; });
    QVERIFY(cache.picture(u"heic"_s, url, 128).loading);
    QTRY_VERIFY(cache.contains(u"heic"_s));
    const PictureCache::Result r = cache.picture(u"heic"_s, url, 128);
    QCOMPARE(r.image->width, 3);
    QCOMPARE(int(r.image->pixels[4].b), 255);
    QCOMPARE(r.natural, QSize(3, 3)); // no header it could read: what came out
    QCOMPARE(platform->laterCalls.load(), 1);
    QCOMPARE(platform->calls.load(), 1); // its synchronous decoders asked once, before the reader
    QVERIFY(platform->laterOnTheMainThread);
    QCOMPARE(platform->lastSide.load(), 128);
    QCOMPARE(changes, 1);
    QCOMPARE(cache.pending(), 0);
    // Nothing decodes it, not even later: a failure, remembered.
    const QUrl broken = writeFile(dir, u"zepsuty.heic"_s, QByteArray("xxxx, nic"));
    (void)cache.picture(u"zepsuty"_s, broken, 128);
    QTRY_VERIFY(cache.picture(u"zepsuty"_s, broken, 128).failed);
    QCOMPARE(platform->laterCalls.load(), 2);
    QCOMPARE(cache.pending(), 0);
    // The cache gone before the answer: nothing happens.
    platform->hold = true;
    {
        PictureCache gone;
        gone.setPlatform(platform);
        (void)gone.picture(u"heic"_s, url, 128);
        QTRY_VERIFY(platform->held);
    }
    platform->held();
}

// A header saying more than MaxPixels: refused before any decoder sees it.
void TestAtramentPictureCache::hugePicturesNeverReachThePlatform()
{
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"ogromny.png"_s, pngHugeHeader(10000, 10000));
    auto platform = std::make_shared<DecodingPlatform>();
    platform->decoder = [](std::span<const std::uint8_t>, int) { return std::optional(solid(1, 1, {0, 0, 0, 255})); };
    platform->later = platform->decoder;
    PictureCache cache;
    cache.setPlatform(platform);
    (void)cache.picture(u"ogromny"_s, url, 256);
    QTRY_VERIFY(cache.picture(u"ogromny"_s, url, 256).failed);
    QCOMPARE(platform->calls.load(), 0);
    QCOMPARE(platform->laterCalls.load(), 0);
}

// An SVG Atrament reads (scene/svgdocument.h): drawn by its CPU renderer at the side asked, its
// shape kept, transparent where nothing is drawn; its own size the document's.
void TestAtramentPictureCache::svgDrawnByAtrament()
{
    const std::optional<SvgPicture> p = drawSvg(
            R"svg(<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><rect width="100" height="100" fill="#d32f2f"/></svg>)svg",
            128);
    QVERIFY(p);
    QCOMPARE(p->natural, QSize(200, 100));
    QCOMPARE(p->image->width, 128);
    QCOMPARE(p->image->height, 64);
    const auto at = [&](int x, int y) { return p->image->pixels[std::size_t(y * p->image->width + x)]; };
    QCOMPARE(int(at(32, 32).r), 0xd3);
    QCOMPARE(int(at(32, 32).g), 0x2f);
    QCOMPARE(int(at(32, 32).a), 255);
    QCOMPARE(int(at(100, 32).a), 0); // nothing drawn there: transparent
    // Scalable: drawn larger than its own size too.
    const std::optional<SvgPicture> big = drawSvg("<svg viewBox='0 0 4 2'><rect width='4' height='2'/></svg>", 256);
    QCOMPARE(big->image->width, 256);
    QCOMPARE(big->image->height, 128);
    QCOMPARE(big->natural, QSize(4, 2));
    // Thin either way: never thinner than a pixel; the smallest size drawn too.
    const std::optional<SvgPicture> wide =
            drawSvg("<svg width='1000' height='1'><rect width='1000' height='1'/></svg>", 64);
    QCOMPARE(wide->image->width, 64);
    QCOMPARE(wide->image->height, 1);
    const std::optional<SvgPicture> tall =
            drawSvg("<svg width='1' height='1000'><rect width='1' height='1000'/></svg>", 64);
    QCOMPARE(tall->image->width, 1);
    QCOMPARE(tall->image->height, 64);
    QCOMPARE(drawSvg("<svg width='1' height='1'><rect width='1' height='1'/></svg>", 1)->image->width, 1);
}

// Beyond the subset (text, a gradient, a script), empty, or not an SVG: not drawn (the caller
// decodes it otherwise, or shows the file's card).
void TestAtramentPictureCache::svgBeyondTheSubsetIsNotDrawn()
{
    QVERIFY(!drawSvg("<svg width='10' height='10'><text>Zażółć</text></svg>", 64));
    QVERIFY(!drawSvg("<svg width='10' height='10'><script>alert(1)</script></svg>", 64));
    QVERIFY(!drawSvg("<svg width='0' height='10'><rect width='5' height='5'/></svg>", 64));
    QVERIFY(!drawSvg("<svg width='10' height='0'><rect width='5' height='5'/></svg>", 64));
    QVERIFY(!drawSvg("<svg width='10' height='10'><rect width='5' height='5'/></svg>", 0)); // no side
    QVERIFY(!drawSvg("\x89PNG nie svg", 64));
    QVERIFY(!drawSvg("", 64));
}

// The cache draws an SVG attachment with Atrament at the side asked; one beyond the subset is
// QImageReader's where Qt Svg is (the desktop), else a failure: the file's card.
void TestAtramentPictureCache::svgInTheCache()
{
    QTemporaryDir dir;
    const QUrl url = writeFile(dir, u"plan.svg"_s,
                               "<svg xmlns='http://www.w3.org/2000/svg' width='300' height='150'>"
                               "<rect width='300' height='150' fill='#1565c0'/></svg>");
    PictureCache cache;
    (void)cache.picture(u"plan"_s, url, 256, {}, true);
    QTRY_VERIFY(cache.contains(u"plan"_s));
    PictureCache::Result r = cache.picture(u"plan"_s, url, 256, {}, true);
    QCOMPARE(r.image->width, 256);
    QCOMPARE(r.image->height, 128);
    QCOMPARE(r.natural, QSize(300, 150));
    QCOMPARE(int(r.image->pixels[0].b), 0xc0);
    QVERIFY(!r.loading); // (the same side again: drawn once)
    const QUrl text = writeFile(dir, u"napis.svg"_s,
                                "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'>"
                                "<text x='0' y='15'>Łąka</text></svg>");
    (void)cache.picture(u"napis"_s, text, 64, {}, true);
    QTRY_VERIFY(cache.contains(u"napis"_s) || cache.picture(u"napis"_s, text, 64, {}, true).failed);
    QCOMPARE(cache.contains(u"napis"_s), PictureCache::decodableName(u"napis.svg"_s));
}

QTEST_MAIN(TestAtramentPictureCache)
#include "tst_atrament_picturecache.moc"
