// A picture attachment drawn by Atrament (src/app/views/atrament/pictureview.h; docs/ATRAMENT.md
// "Views of the notebook", Pictures): a PNG written to a temporary folder, decoded by the
// PictureCache and drawn headless on Atrament's test platform as ContentPictureView's Image draws it
// — fitted into its box, or at its own pixels centred and scrolled (the wheel, a finger, the mouse
// dragging it) —, with the light backing in a dark theme, the places a search found framed, the
// status told to the host and a click toggling the size.
#include "pictureview.h"
#include "qtpicturecodec.h"

#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QColor>
#include <QImage>
#include <QTemporaryDir>
#include <QTest>

#include <cmath>
#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
namespace pl = brulion::views::atr::picturelayout;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Regular.ttf");
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

bool near(at::Pixel p, QColor c, int tolerance = 3)
{
    return std::abs(int(p.r) - c.red()) <= tolerance && std::abs(int(p.g) - c.green()) <= tolerance
           && std::abs(int(p.b) - c.blue()) <= tolerance;
}

// A picture of `size` px, its left half red and its right half blue (where it is drawn shows).
QString writePicture(const QTemporaryDir &dir, const QString &name, QSize size, bool transparent = false)
{
    QImage image(size, QImage::Format_ARGB32);
    image.fill(transparent ? Qt::transparent : QColor(Qt::red));
    if (!transparent)
        for (int y = 0; y < size.height(); ++y)
            for (int x = size.width() / 2; x < size.width(); ++x)
                image.setPixelColor(x, y, Qt::blue);
    const QString path = dir.filePath(name);
    return image.save(path) ? path : QString();
}

struct Harness {
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<PictureView> view;
    QStringList actions;

    explicit Harness(at::Size size, const PictureLook &look)
        : tw(platform->newWindow(size, 1))
    {
        view = app.newEntity<PictureView>(static_cast<QObject *>(nullptr));
        view.update(app, [this, &look](PictureView &v, at::Context<PictureView> &cx) {
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    parts.append(it.key() + u'=' + it.value().toString());
                actions.append(parts.join(u' '));
            };
            v.setLook(look, cx);
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    const PictureView &picture() { return view.read(app); }
    at::Window &window() { return *app.windows().front(); }
    void setLook(const PictureLook &look)
    {
        view.update(app, [&look](PictureView &v, at::Context<PictureView> &cx) { v.setLook(look, cx); });
        tw.settle();
    }
    // The pixel at (x, y) once the decoded picture is drawn (the cache decodes on its threads).
    bool shows(int x, int y, QColor c)
    {
        QCoreApplication::processEvents();
        tw.settle();
        return near(tw.pixel(x, y), c);
    }
    QString lastStatus() const
    {
        for (qsizetype i = actions.size() - 1; i >= 0; --i)
            if (actions.at(i).startsWith(u"status"_s))
                return actions.at(i);
        return {};
    }
};

PictureLook lookOf(const QString &file, QSize natural)
{
    PictureLook look;
    look.path = u"assets/"_s + QFileInfo(file).fileName();
    look.url = QUrl::fromLocalFile(file);
    look.natural = natural;
    return look;
}

} // namespace

class TestAtramentPicture : public QObject {
    Q_OBJECT
private Q_SLOTS:
    // (Pictures decoded as the Qt app does: platform/picturecodec.h, installed by main.cpp.)
    void initTestCase() { brulion::platform::installQtPictureCodec(); }

    void decodeSide_data();
    void decodeSide();
    void actualLayout_data();
    void actualLayout();
    void placeIn();
    void matchFrame();
    void fittedFillsItsBox();
    void actualSizeCentredAndScrolled();
    void mouseDragPansAndClickToggles();
    void fingerScrollsAndTapToggles();
    void placesFoundAndBacking();
    void failedAndUnknownSize();
    void anotherFileAndNoUrl();
    void centredOnEnteringOnly();
    void smallMouseMoveStillClicks();
    void statusFromTheCacheToldOnce();
    void lookFromItsMap();
};

void TestAtramentPicture::decodeSide_data()
{
    QTest::addColumn<QSizeF>("natural");
    QTest::addColumn<QSizeF>("box");
    QTest::addColumn<float>("scale");
    QTest::addColumn<bool>("actual");
    QTest::addColumn<bool>("scalable");
    QTest::addColumn<int>("side");
    // A 12 MP photo fitted into 800 × 600 at 1×: 800 in 128 px steps → 896.
    QTest::newRow("fitted photo") << QSizeF(4000, 3000) << QSizeF(800, 600) << 1.0f << false << false << 896;
    QTest::newRow("fitted at 2×") << QSizeF(4000, 3000) << QSizeF(800, 600) << 2.0f << false << false << 1664;
    QTest::newRow("fitted small box") << QSizeF(4000, 3000) << QSizeF(100, 75) << 1.0f << false << false << 128;
    // Never more than its own pixels (a raster picture is not decoded larger).
    QTest::newRow("fitted smaller picture") << QSizeF(300, 200) << QSizeF(300, 200) << 2.0f << false << false << 300;
    QTest::newRow("actual photo") << QSizeF(4000, 3000) << QSizeF(800, 600) << 1.0f << true << false << 2048;
    QTest::newRow("actual small") << QSizeF(640, 480) << QSizeF(800, 600) << 1.0f << true << false << 640;
    QTest::newRow("svg") << QSizeF(100, 100) << QSizeF(800, 600) << 1.0f << false << true << 2048;
    QTest::newRow("unknown") << QSizeF() << QSizeF(800, 600) << 1.0f << false << false << 2048;
}

void TestAtramentPicture::decodeSide()
{
    QFETCH(QSizeF, natural);
    QFETCH(QSizeF, box);
    QFETCH(float, scale);
    QFETCH(bool, actual);
    QFETCH(bool, scalable);
    QFETCH(int, side);
    QCOMPARE(pl::decodeSide(natural, box, scale, actual, scalable), side);
}

void TestAtramentPicture::actualLayout_data()
{
    QTest::addColumn<QSizeF>("natural");
    QTest::addColumn<QSizeF>("view");
    QTest::addColumn<QSizeF>("content");
    QTest::addColumn<QRectF>("picture");
    QTest::newRow("larger both ways") << QSizeF(1000, 800) << QSizeF(400, 300) << QSizeF(1000, 800)
                                      << QRectF(0, 0, 1000, 800);
    QTest::newRow("wider only") << QSizeF(1000, 100) << QSizeF(400, 300) << QSizeF(1000, 300)
                                << QRectF(0, 100, 1000, 100);
    QTest::newRow("smaller") << QSizeF(100, 50) << QSizeF(400, 300) << QSizeF(400, 300) << QRectF(150, 125, 100, 50);
}

void TestAtramentPicture::actualLayout()
{
    QFETCH(QSizeF, natural);
    QFETCH(QSizeF, view);
    QFETCH(QSizeF, content);
    QFETCH(QRectF, picture);
    const pl::Actual a = pl::actualLayout(natural, view);
    QCOMPARE(a.content, content);
    QCOMPARE(a.picture, picture);
}

void TestAtramentPicture::placeIn()
{
    const QRectF bounds(10, 20, 400, 300);
    QCOMPARE(pl::placeIn(bounds, QSizeF(800, 600), false), bounds);
    QCOMPARE(pl::placeIn(bounds, QSizeF(100, 50), true), QRectF(160, 145, 100, 50));
    QCOMPARE(pl::placeIn(bounds, QSizeF(), true), bounds);
}

void TestAtramentPicture::matchFrame()
{
    QCOMPARE(pl::matchFrame(QRectF(0.5, 0.25, 0.25, 0.5), QRectF(10, 20, 200, 100)), QRectF(108, 43, 54, 54));
}

// Fitted: the picture fills the item (ContentPictureView sized it to the fitted box), left red, right
// blue; its status told once decoded (its own pixels); named for screen readers by its path; a click
// asks for the other size.
void TestAtramentPicture::fittedFillsItsBox()
{
    QTemporaryDir dir;
    const QString file = writePicture(dir, u"łąka.png"_s, QSize(400, 200));
    QVERIFY(!file.isEmpty());
    Harness h({200, 100}, lookOf(file, QSize(400, 200)));
    QTRY_VERIFY(h.shows(20, 50, Qt::red));
    QVERIFY(h.shows(180, 50, Qt::blue));
    QTRY_COMPARE(h.lastStatus(), u"status failed=false height=200 loaded=true loading=false width=400"_s);
    // (Told first while it decoded: the spinner.)
    QCOMPARE(h.actions.filter(u"status"_s).first(), u"status failed=false height=0 loaded=false loading=true width=0"_s);
    QCOMPARE(*h.picture().pictureBounds(), at::Rect::fromXYWH(0, 0, 200, 100));
    const at::AccessibilityNode *node = nullptr;
    for (const at::AccessibilityNode *n : h.window().accessibilityTree().nodes())
        if (n->role == at::Role::Image && n->name == u"assets/łąka.png")
            node = n;
    QVERIFY(node);
    h.actions.clear();
    h.tw.simulateClick({100, 50});
    QCOMPARE(h.actions, QStringList{u"toggle"_s});
}

// At its own pixels: a picture wider than the view, centred at first (half its overflow scrolled),
// its own size drawn (1 px a pixel); the wheel scrolls it to its edge, not past; shorter than the
// view, centred on that axis.
void TestAtramentPicture::actualSizeCentredAndScrolled()
{
    QTemporaryDir dir;
    const QString file = writePicture(dir, u"panorama.png"_s, QSize(600, 100));
    PictureLook look = lookOf(file, QSize(600, 100));
    look.actual = true;
    Harness h({300, 300}, look);
    QTRY_VERIFY(h.shows(140, 150, Qt::red)); // (x 150 of 600 at the view's left edge: red until 300)
    QCOMPARE(h.picture().scrollOffset().x, 150.0f);
    QCOMPARE(h.picture().pictureBounds()->top(), 100.0f);
    QCOMPARE(h.picture().pictureBounds()->width(), 600.0f);
    QVERIFY(h.shows(160, 150, Qt::blue));
    QVERIFY(h.shows(150, 50, QColor(Qt::white))); // above it: the background
    h.tw.simulateScroll({150, 150}, {1000, 0});
    h.tw.settle();
    QCOMPARE(h.picture().scrollOffset().x, 300.0f);
    QVERIFY(h.shows(10, 150, Qt::blue));
}

// The mouse drags the picture around at its own pixels (as the Flickable did); a press released where
// it was toggles the size, a drag does not.
void TestAtramentPicture::mouseDragPansAndClickToggles()
{
    QTemporaryDir dir;
    const QString file = writePicture(dir, u"mapa.png"_s, QSize(800, 800));
    PictureLook look = lookOf(file, QSize(800, 800));
    look.actual = true;
    Harness h({400, 400}, look);
    QCOMPARE(h.picture().scrollOffset(), (at::Point{200, 200}));
    h.actions.clear();
    h.tw.simulateMouseDown({200, 200});
    h.tw.simulateMouseMove({250, 230}, at::MouseButton::Left);
    h.tw.simulateMouseMove({300, 260}, at::MouseButton::Left);
    h.tw.simulateMouseUp({300, 260});
    QCOMPARE(h.picture().scrollOffset(), (at::Point{100, 140}));
    QVERIFY(!h.actions.contains(u"toggle"_s));
    h.tw.simulateClick({200, 200});
    QVERIFY(h.actions.contains(u"toggle"_s));
}

// A finger's drag scrolls the picture at its own pixels (no toggle); a tap toggles.
void TestAtramentPicture::fingerScrollsAndTapToggles()
{
    QTemporaryDir dir;
    const QString file = writePicture(dir, u"plan.png"_s, QSize(800, 800));
    PictureLook look = lookOf(file, QSize(800, 800));
    look.actual = true;
    Harness h({400, 400}, look);
    h.actions.clear();
    h.tw.simulateTouchDrag({200, 300}, {200, 100}, std::chrono::milliseconds(400));
    h.tw.advance(std::chrono::milliseconds(2000));
    QVERIFY2(h.picture().scrollOffset().y > 300, qPrintable(QString::number(h.picture().scrollOffset().y)));
    QVERIFY(!h.actions.contains(u"toggle"_s));
    h.tw.simulateTap({200, 200});
    h.tw.advance(std::chrono::milliseconds(500));
    QVERIFY(h.actions.contains(u"toggle"_s));
}

// The places a search found: framed in the accent over the picture (its fill inside, its border
// around); in a dark theme a transparent picture over the light backing.
void TestAtramentPicture::placesFoundAndBacking()
{
    QTemporaryDir dir;
    const QString file = writePicture(dir, u"tablica.png"_s, QSize(400, 400));
    PictureLook look = lookOf(file, QSize(400, 400));
    look.matches = {QRectF(0.25, 0.25, 0.5, 0.25)};
    look.match = at::rgb(0x00ff00);
    look.matchFill = at::rgba(0x00ff0080);
    Harness h({400, 400}, look);
    QTRY_VERIFY(h.shows(60, 300, Qt::red));
    QVERIFY(h.shows(99, 150, QColor(0, 255, 0))); // (the frame's border: 98–100, 2 px around the place)
    const at::Pixel inside = h.tw.pixel(150, 150); // red under half green
    QVERIFY(inside.g > 100 && inside.r > 100);

    const QString clear = writePicture(dir, u"schemat.png"_s, QSize(100, 100), true);
    PictureLook dark = lookOf(clear, QSize(100, 100));
    dark.background = at::rgb(0x101010);
    dark.backing = at::rgb(0xf0f0e0);
    dark.showBacking = true;
    h.setLook(dark);
    QTRY_VERIFY(h.shows(200, 200, QColor(0xf0, 0xf0, 0xe0)));
    dark.showBacking = false;
    h.setLook(dark);
    QVERIFY(h.shows(200, 200, QColor(0x10, 0x10, 0x10)));
}

// A file that is no picture: "failed" told (ContentPictureView says it cannot load it), nothing
// drawn; a header without a size: the decoded picture's own pixels told.
void TestAtramentPicture::failedAndUnknownSize()
{
    QTemporaryDir dir;
    QFile broken(dir.filePath(u"zepsuty.png"_s));
    QVERIFY(broken.open(QIODevice::WriteOnly));
    broken.write("to nie jest obraz");
    broken.close();
    Harness h({200, 200}, lookOf(broken.fileName(), QSize(50, 50)));
    QTRY_VERIFY((QCoreApplication::processEvents(), h.tw.settle(), h.lastStatus().contains(u"failed=true"_s)));
    QVERIFY(!h.picture().pictureBounds());

    const QString file = writePicture(dir, u"bez rozmiaru.png"_s, QSize(120, 80));
    h.setLook(lookOf(file, QSize()));
    QTRY_VERIFY((QCoreApplication::processEvents(), h.tw.settle(),
                 h.lastStatus() == u"status failed=false height=80 loaded=true loading=false width=120"_s));
}

// Another file: the last one's picture is not drawn while the new one is decoded (a broken one never
// is); no URL: nothing drawn.
void TestAtramentPicture::anotherFileAndNoUrl()
{
    QTemporaryDir dir;
    const QString file = writePicture(dir, u"czerwony.png"_s, QSize(200, 200));
    Harness h({200, 200}, lookOf(file, QSize(200, 200)));
    QTRY_VERIFY(h.shows(20, 100, Qt::red));
    QFile broken(dir.filePath(u"pusty.png"_s));
    QVERIFY(broken.open(QIODevice::WriteOnly));
    broken.write("nic");
    broken.close();
    h.setLook(lookOf(broken.fileName(), QSize(200, 200)));
    QVERIFY(!h.picture().pictureBounds());
    QVERIFY(h.shows(20, 100, QColor(Qt::white)));
    PictureLook noUrl = lookOf(file, QSize(200, 200));
    noUrl.url = QUrl();
    h.setLook(noUrl);
    QVERIFY(!h.picture().pictureBounds());
    h.setLook(lookOf(file, QSize(200, 200)));
    QTRY_VERIFY(h.picture().pictureBounds().has_value());
    PictureLook noPath = lookOf(file, QSize(200, 200));
    noPath.path.clear();
    h.setLook(noPath);
    QVERIFY(!h.picture().pictureBounds());
}

// Centred when its own pixels are shown (from fitted) or another file comes; the same look again
// (a theme, the places found changing) keeps where the user scrolled.
void TestAtramentPicture::centredOnEnteringOnly()
{
    QTemporaryDir dir;
    const QString file = writePicture(dir, u"mapa.png"_s, QSize(800, 800));
    const QString other = writePicture(dir, u"inna.png"_s, QSize(600, 600));
    PictureLook look = lookOf(file, QSize(800, 800));
    Harness h({400, 400}, look);
    look.actual = true;
    h.setLook(look);
    QCOMPARE(h.picture().scrollOffset(), (at::Point{200, 200}));
    h.tw.simulateScroll({200, 200}, {0, 100});
    h.tw.settle();
    QCOMPARE(h.picture().scrollOffset(), (at::Point{200, 300}));
    look.matches = {QRectF(0, 0, 0.1, 0.1)};
    h.setLook(look);
    QCOMPARE(h.picture().scrollOffset(), (at::Point{200, 300}));
    PictureLook another = lookOf(other, QSize(600, 600));
    another.actual = true;
    h.setLook(another);
    QCOMPARE(h.picture().scrollOffset(), (at::Point{100, 100}));
}

// A mouse's press moved less than 4 px is still a click (the size toggled, nothing panned).
void TestAtramentPicture::smallMouseMoveStillClicks()
{
    QTemporaryDir dir;
    const QString file = writePicture(dir, u"mapa.png"_s, QSize(800, 800));
    PictureLook look = lookOf(file, QSize(800, 800));
    look.actual = true;
    Harness h({400, 400}, look);
    h.actions.clear();
    h.tw.simulateMouseDown({200, 200});
    h.tw.simulateMouseMove({203, 200}, at::MouseButton::Left);
    h.tw.simulateMouseUp({203, 200});
    QCOMPARE(h.picture().scrollOffset(), (at::Point{200, 200}));
    QVERIFY(h.actions.contains(u"toggle"_s));
    h.actions.clear();
    h.tw.simulateMouseDown({200, 200});
    h.tw.simulateMouseMove({200, 196}, at::MouseButton::Left);
    h.tw.simulateMouseUp({200, 196});
    QCOMPARE(h.picture().scrollOffset(), (at::Point{200, 204}));
    QVERIFY(!h.actions.contains(u"toggle"_s));
}

// A picture the cache already holds: its state told from the first frame (no decode to wait for),
// once however many frames follow.
void TestAtramentPicture::statusFromTheCacheToldOnce()
{
    QTemporaryDir dir;
    const QString file = writePicture(dir, u"wspólny.png"_s, QSize(300, 150));
    {
        Harness first({300, 150}, lookOf(file, QSize(300, 150)));
        QTRY_VERIFY(first.shows(20, 75, Qt::red));
    }
    Harness h({300, 150}, lookOf(file, QSize(300, 150)));
    QTRY_COMPARE(h.lastStatus(), u"status failed=false height=150 loaded=true loading=false width=300"_s);
    for (int i = 0; i < 3; ++i) {
        h.tw.simulateMouseMove({float(10 + i), 10});
        h.window().refresh();
        h.tw.settle();
        QCoreApplication::processEvents();
    }
    QCOMPARE(h.actions.filter(u"status"_s).size(), 1);
}

void TestAtramentPicture::lookFromItsMap()
{
    const PictureLook look = PictureLook::fromMap({
            {u"background"_s, QColor(u"#101010"_s)},
            {u"backing"_s, QColor(u"#eeeeee"_s)},
            {u"match"_s, QColor(u"#ff0000"_s)},
            {u"matchBorder"_s, 3},
            {u"showBacking"_s, true},
            {u"scalable"_s, true},
            {u"actual"_s, true},
            {u"path"_s, u"assets/żółw.svg"_s},
            {u"url"_s, QUrl(u"file:///x/żółw.svg"_s)},
            {u"naturalWidth"_s, 640},
            {u"naturalHeight"_s, 480},
            {u"matches"_s, QVariantList{QVariantMap{{u"x"_s, 0.1}, {u"y"_s, 0.2}, {u"width"_s, 0.3}, {u"height"_s, 0.4}}}},
    });
    QCOMPARE(look.background, at::rgb(0x101010));
    QCOMPARE(look.backing, at::rgb(0xeeeeee));
    QCOMPARE(look.match, at::rgb(0xff0000));
    QCOMPARE(look.matchBorder, 3.0f);
    QVERIFY(look.showBacking && look.scalable && look.actual);
    QCOMPARE(look.path, u"assets/żółw.svg"_s);
    QCOMPARE(look.url, QUrl(u"file:///x/żółw.svg"_s));
    QCOMPARE(look.natural, QSizeF(640, 480));
    QCOMPARE(look.matches.size(), std::size_t(1));
    QCOMPARE(look.matches.front(), QRectF(0.1, 0.2, 0.3, 0.4));
    // A size of 0 (no header): unknown.
    QVERIFY(PictureLook::fromMap({{u"naturalWidth"_s, 0}, {u"naturalHeight"_s, 0}}).natural.isEmpty());
}

QTEST_GUILESS_MAIN(TestAtramentPicture)
#include "tst_atrament_picture.moc"
