// The Qt host's side of the platform interface's additions (src/atrament/qt/qthost.h): the window's
// appearance from Qt's style hints and their change signals, the safe area from the window's
// safe-area margins over the item, no share sheet, Android's fling limits.
#include "qthost.h"
#include "text/fonts.h"
#include "ui/atrament.h"

#include <QAccessibilityHints>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QStyleHints>
#include <QtTest>

#include <memory>

using namespace brulion::atrament;

Q_DECLARE_METATYPE(brulion::atrament::Edges)

namespace {

std::shared_ptr<FontCollection> loadFonts()
{
    static std::shared_ptr<FontCollection> fonts = [] {
        auto f = std::make_shared<FontCollection>();
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Regular.ttf");
        return f;
    }();
    return fonts;
}

struct Plain {
    AnyElement render(Window &, Context<Plain> &) { return div().sizeFull().bg(white()); }
};

// An item in an offscreen window, its Atrament window's callbacks counted as the host calls them.
struct Fixture {
    std::shared_ptr<QtPlatform> platform = std::make_shared<QtPlatform>();
    App app{platform, loadFonts()};
    Entity<Plain> view = app.newEntity<Plain>();
    QQuickWindow window;
    AtramentItem *item = nullptr;
    int appearanceTold = 0;
    int resizeTold = 0;
    Fixture()
    {
        window.resize(200, 120);
        item = new AtramentItem(window.contentItem());
        item->setSize(QSizeF(200, 120));
        item->attach(app, AnyView{view.id(), &renderView<Plain>});
        PlatformWindow::Callbacks c = item->callbacks();
        c.appearanceChanged = [this, inner = c.appearanceChanged] {
            ++appearanceTold;
            inner();
        };
        c.resized = [this, inner = c.resized] {
            ++resizeTold;
            inner();
        };
        item->setCallbacks(std::move(c));
        window.show();
    }
    ~Fixture() { delete item; }
};

} // namespace

class TestAtramentQtPlatform : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void appearanceFromHints_data();
    void appearanceFromHints();
    void appearanceFollowsStyleHints();
    void safeAreaWithinItem_data();
    void safeAreaWithinItem();
    void safeAreaFollowsTheWindow();
    void noShareSheetDefaultFlingLimits();
};

void TestAtramentQtPlatform::appearanceFromHints_data()
{
    QTest::addColumn<Qt::ColorScheme>("scheme");
    QTest::addColumn<Qt::ContrastPreference>("contrast");
    QTest::addColumn<Qt::MotionPreference>("motion");
    QTest::addColumn<bool>("dark");
    QTest::addColumn<bool>("highContrast");
    QTest::addColumn<bool>("reducedMotion");
    QTest::newRow("unknown") << Qt::ColorScheme::Unknown << Qt::ContrastPreference::NoPreference
                             << Qt::MotionPreference::NoPreference << false << false << false;
    QTest::newRow("light") << Qt::ColorScheme::Light << Qt::ContrastPreference::NoPreference
                           << Qt::MotionPreference::NoPreference << false << false << false;
    QTest::newRow("dark") << Qt::ColorScheme::Dark << Qt::ContrastPreference::NoPreference
                          << Qt::MotionPreference::NoPreference << true << false << false;
    QTest::newRow("high contrast") << Qt::ColorScheme::Light << Qt::ContrastPreference::HighContrast
                                   << Qt::MotionPreference::NoPreference << false << true << false;
    QTest::newRow("reduced motion") << Qt::ColorScheme::Unknown << Qt::ContrastPreference::NoPreference
                                    << Qt::MotionPreference::ReducedMotion << false << false << true;
    QTest::newRow("all") << Qt::ColorScheme::Dark << Qt::ContrastPreference::HighContrast
                         << Qt::MotionPreference::ReducedMotion << true << true << true;
}

void TestAtramentQtPlatform::appearanceFromHints()
{
    QFETCH(Qt::ColorScheme, scheme);
    QFETCH(Qt::ContrastPreference, contrast);
    QFETCH(Qt::MotionPreference, motion);
    QFETCH(bool, dark);
    QFETCH(bool, highContrast);
    QFETCH(bool, reducedMotion);
    // The text's scale stays 1: the app's Theme scales its own fonts.
    QCOMPARE(appearanceFromQt(scheme, contrast, motion), (Appearance{dark, reducedMotion, highContrast, 1}));
}

void TestAtramentQtPlatform::appearanceFollowsStyleHints()
{
    Fixture f;
    QTRY_VERIFY(f.item->atramentWindow()->frameCount() > 0);
    const QStyleHints *hints = QGuiApplication::styleHints();
    QCOMPARE(f.item->appearance(), appearanceFromQt(hints->colorScheme(), hints->accessibility()->contrastPreference(),
                                                    hints->accessibility()->motionPreference()));
    // Each of the three hints' changes is told, and draws a frame. (The offscreen platform has no
    // settings to change: the signals as Qt sends them.)
    std::uint64_t frames = f.item->atramentWindow()->frameCount();
    Q_EMIT QGuiApplication::styleHints()->colorSchemeChanged(Qt::ColorScheme::Dark);
    QCOMPARE(f.appearanceTold, 1);
    QTRY_VERIFY(f.item->atramentWindow()->frameCount() > frames);
    frames = f.item->atramentWindow()->frameCount();
    auto *accessibility = const_cast<QAccessibilityHints *>(hints->accessibility());
    Q_EMIT accessibility->contrastPreferenceChanged(Qt::ContrastPreference::HighContrast);
    QCOMPARE(f.appearanceTold, 2);
    QTRY_VERIFY(f.item->atramentWindow()->frameCount() > frames);
    Q_EMIT accessibility->motionPreferenceChanged(Qt::MotionPreference::ReducedMotion);
    QCOMPARE(f.appearanceTold, 3);
    QCOMPARE(f.resizeTold, 0);
    // An item gone tells nothing more.
    delete f.item;
    f.item = nullptr;
    Q_EMIT QGuiApplication::styleHints()->colorSchemeChanged(Qt::ColorScheme::Light);
    QCOMPARE(f.appearanceTold, 3);
}

void TestAtramentQtPlatform::safeAreaWithinItem_data()
{
    QTest::addColumn<QMargins>("margins"); // left, top, right, bottom
    QTest::addColumn<QSizeF>("window");
    QTest::addColumn<QRectF>("item");
    QTest::addColumn<Edges>("expected"); // top, right, bottom, left
    // A phone upright: the status bar's 24 px, the navigation bar's 16.
    const QMargins phone(0, 24, 0, 16);
    const QSizeF upright(400, 800);
    QTest::newRow("none") << QMargins() << upright << QRectF(0, 0, 400, 800) << Edges{};
    QTest::newRow("filling the window") << phone << upright << QRectF(0, 0, 400, 800) << Edges{24, 0, 16, 0};
    QTest::newRow("below the status bar") << phone << upright << QRectF(0, 30, 400, 700) << Edges{};
    QTest::newRow("partly under it") << phone << upright << QRectF(0, 10, 400, 790) << Edges{14, 0, 16, 0};
    QTest::newRow("bottom half") << phone << upright << QRectF(0, 400, 400, 400) << Edges{0, 0, 16, 0};
    QTest::newRow("short of the bottom") << phone << upright << QRectF(0, 0, 400, 790) << Edges{24, 0, 6, 0};
    // Turned: the camera's cut-out at the left, the navigation bar at the right.
    const QMargins landscape(48, 0, 32, 0);
    const QSizeF turned(800, 400);
    QTest::newRow("landscape") << landscape << turned << QRectF(0, 0, 800, 400) << Edges{0, 32, 0, 48};
    QTest::newRow("right pane") << landscape << turned << QRectF(300, 0, 500, 400) << Edges{0, 32, 0, 0};
    QTest::newRow("left pane") << landscape << turned << QRectF(0, 0, 300, 400) << Edges{0, 0, 0, 48};
    QTest::newRow("inset pane") << landscape << turned << QRectF(20, 0, 770, 400) << Edges{0, 22, 0, 28};
    // Never more than the item itself.
    QTest::newRow("short item") << phone << upright << QRectF(0, 0, 400, 10) << Edges{10, 0, 0, 0};
    QTest::newRow("narrow item") << landscape << turned << QRectF(780, 0, 20, 400) << Edges{0, 20, 0, 0};
    QTest::newRow("thin item at the left") << landscape << turned << QRectF(0, 0, 20, 400) << Edges{0, 0, 0, 20};
    QTest::newRow("low item") << phone << upright << QRectF(0, 795, 400, 5) << Edges{0, 0, 5, 0};
}

void TestAtramentQtPlatform::safeAreaWithinItem()
{
    QFETCH(QMargins, margins);
    QFETCH(QSizeF, window);
    QFETCH(QRectF, item);
    QFETCH(Edges, expected);
    const Edges got = safeAreaWithin(margins, window, item);
    QVERIFY2(got == expected,
             qPrintable(QStringLiteral("%1 %2 %3 %4").arg(got.top).arg(got.right).arg(got.bottom).arg(got.left)));
}

void TestAtramentQtPlatform::safeAreaFollowsTheWindow()
{
    Fixture f;
    QTRY_VERIFY(f.item->atramentWindow()->frameCount() > 0);
    // The offscreen platform has no system bars.
    QCOMPARE(f.item->safeArea(), Edges{});
    QCOMPARE(f.item->atramentWindow()->safeArea(), Edges{});
    // A change of the window's margins (the bars shown or hidden, the phone turned) is told as a
    // resize, and draws a frame.
    const std::uint64_t frames = f.item->atramentWindow()->frameCount();
    Q_EMIT f.window.safeAreaMarginsChanged(QMargins(0, 24, 0, 16));
    QCOMPARE(f.resizeTold, 1);
    QTRY_VERIFY(f.item->atramentWindow()->frameCount() > frames);
    QCOMPARE(f.appearanceTold, 0);
    // A move (no margins here) is no resize; a new size is.
    f.item->setPosition(QPointF(10, 10));
    QCOMPARE(f.resizeTold, 1);
    f.item->setSize(QSizeF(180, 100));
    QCOMPARE(f.resizeTold, 2);
    // Another window: its margins are followed, the old one's no more.
    QQuickWindow other;
    other.resize(200, 120);
    f.item->setParentItem(other.contentItem());
    const int told = f.resizeTold;
    Q_EMIT f.window.safeAreaMarginsChanged(QMargins(0, 24, 0, 0));
    QCOMPARE(f.resizeTold, told);
    Q_EMIT other.safeAreaMarginsChanged(QMargins(0, 24, 0, 0));
    QCOMPARE(f.resizeTold, told + 1);
    f.item->setParentItem(f.window.contentItem()); // (before `other` goes)
    // An item in no window has none.
    AtramentItem alone;
    QCOMPARE(alone.safeArea(), Edges{});
}

void TestAtramentQtPlatform::noShareSheetDefaultFlingLimits()
{
    // The app's own AndroidBridge shares today: the Qt host has no sheet (the caller copies).
    QtPlatform platform;
    ShareRequest request;
    request.title = u"Udostępnij notatkę";
    request.text = u"Zażółć gęślą jaźń";
    QVERIFY(!platform.share(request));
    QCOMPARE(platform.flingLimits().minVelocity, FlingLimits{}.minVelocity);
    QCOMPARE(platform.flingLimits().maxVelocity, FlingLimits{}.maxVelocity);
}

QTEST_MAIN(TestAtramentQtPlatform)
#include "tst_atrament_qt_platform.moc"
