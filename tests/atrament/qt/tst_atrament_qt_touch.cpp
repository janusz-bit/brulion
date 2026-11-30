// The Qt host's touch (src/atrament/qt/qthost.h): AtramentItem takes Qt Quick's QTouchEvents
// itself — the first finger is Atrament's pointer of kind Touch, with the events' times — and a
// TouchCancel or a grab taken away ends its press, while the ungrab Qt Quick sends after every
// release changes nothing; two fingers pinch, as a touchpad's pinch does. Driven with QTest's touch
// sequences and Qt's native gestures on an offscreen window.
#include "qthost.h"
#include "text/fonts.h"
#include "ui/atrament.h"

#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QtTest>
#include <qpa/qwindowsysteminterface.h>

#include <memory>

using namespace brulion::atrament;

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

// 100 rows of 50 px in a scroll view; rows count their clicks, the view keeps its pinches.
struct Rows {
    int clicks = 0;
    std::vector<PinchEvent> pinches;
    ScrollHandle scroll;
    AnyElement render(Window &, Context<Rows> &cx)
    {
        ArenaVector<AnyElement> rows;
        for (int i = 0; i < 100; ++i)
            rows.push_back(div().id(ElementId(u"row", std::uint64_t(i)))
                                   .h(50)
                                   .flexShrink0()
                                   .bg(i % 2 ? rgb(0xff0000) : rgb(0x0000ff))
                                   .onClick(cx.listener([](Rows &r, const ClickEvent &e, Window &, Context<Rows> &) {
                                       if (e.down.pointer == PointerKind::Touch)
                                           ++r.clicks;
                                   })));
        return div()
                .sizeFull()
                .flexCol()
                .overflowYScroll()
                .trackScroll(scroll)
                .onPinch(cx.listener(
                        [](Rows &r, const PinchEvent &e, Window &, Context<Rows> &) { r.pinches.push_back(e); }))
                .children(rows);
    }
};

struct Fixture {
    std::shared_ptr<QtPlatform> platform = std::make_shared<QtPlatform>();
    App app{platform, loadFonts()};
    Entity<Rows> rows = app.newEntity<Rows>();
    QQuickWindow window;
    AtramentItem *item = nullptr;
    QPointingDevice *finger = nullptr;

    Fixture()
    {
        window.resize(200, 300);
        item = new AtramentItem(window.contentItem());
        item->setSize(QSizeF(200, 300));
        item->attach(app, AnyView{rows.id(), &renderView<Rows>});
        window.show();
        draw();
        static QPointingDevice *device = QTest::createTouchDevice();
        finger = device;
    }
    ~Fixture() { delete item; }
    Window &atrament() { return *item->atramentWindow(); }
    void draw()
    {
        atrament().refresh();
        atrament().draw();
    }
    float offset() { return rows.read(app).scroll.offset().y; }
    int clicks() { return rows.read(app).clicks; }
    const std::vector<PinchEvent> &pinches() { return rows.read(app).pinches; }
};

// A pinch's step as the view had it.
bool pinchIs(const PinchEvent &e, TouchPhase phase, float scale, Point at, PointerKind pointer = PointerKind::Touch)
{
    const bool same = e.phase == phase && qFuzzyCompare(e.scale, scale) && qFuzzyCompare(e.position.x, at.x)
                      && qFuzzyCompare(e.position.y, at.y) && e.pointer == pointer;
    if (!same)
        qWarning("pinch %d × %g at %g,%g (%d)", int(e.phase), double(e.scale), double(e.position.x),
                 double(e.position.y), int(e.pointer));
    return same;
}

} // namespace

class TestAtramentQtTouch : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase();
    void fingerDragScrolls();
    void tapClicks();
    void twoFingersPinch();
    void fingersDownTogetherPinch();
    void fingersOnOnePoint();
    void lostFingerEndsThePress();
    void secondFingerEndsTheDrag();
    void thirdFingerChangesNothing();
    void cancelEndsThePress();
    void cancelEndsThePinch();
    void grabTakenEndsThePress();
    void touchpadPinch();
    void touchpadOtherGestures();
    void flingRunsOnFrames();
};

void TestAtramentQtTouch::initTestCase()
{
    QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
    // Every move delivered as it comes (Qt Quick otherwise merges a frame's moves into one).
    qputenv("QML_NO_TOUCH_COMPRESSION", "1");
}

void TestAtramentQtTouch::fingerDragScrolls()
{
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 250));
    QVERIFY(f.atrament().touchActive());
    QTest::touchEvent(&f.window, f.finger).move(0, QPoint(100, 245)); // within the slop
    QCOMPARE(f.offset(), 0.0f);
    QTest::touchEvent(&f.window, f.finger).move(0, QPoint(100, 200));
    QVERIFY(f.atrament().touchScrolling());
    const float slop = f.platform->touchSlop();
    QCOMPARE(f.offset(), 50 - slop);
    QTest::touchEvent(&f.window, f.finger).move(0, QPoint(100, 150));
    QCOMPARE(f.offset(), 100 - slop);
    QTest::qWait(60); // rest: no fling
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 150));
    QVERIFY(!f.atrament().touchActive());
    QVERIFY(f.atrament().touchScrolled());
    QVERIFY(!f.atrament().flinging());
    QCOMPARE(f.clicks(), 0);
}

void TestAtramentQtTouch::tapClicks()
{
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 125));
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 125));
    QCOMPARE(f.clicks(), 1);
    QVERIFY(!f.atrament().touchScrolled());
    // Held past the tap timeout (a Qt timer), then lifted.
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 125));
    QTest::qWait(150);
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 125));
    QCOMPARE(f.clicks(), 2);
    // The mouse Qt Quick could make of a touch never came (the clicks counted only touches).
    QCOMPARE(f.offset(), 0.0f);
}

// Two fingers pinch: the second down cancels the first's press (no tap) and starts it at their
// centre; a step's scale is their distance over the step before's; the first of them up ends it,
// and the finger left is no one's until it lifts. The next touch starts anew.
void TestAtramentQtTouch::twoFingersPinch()
{
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 100));
    QTest::touchEvent(&f.window, f.finger).stationary(0).press(1, QPoint(100, 200));
    QCOMPARE(f.pinches().size(), 1u);
    QVERIFY(pinchIs(f.pinches()[0], TouchPhase::Started, 1, {100, 150}));
    QVERIFY(!f.atrament().touchActive());
    QTest::touchEvent(&f.window, f.finger).move(0, QPoint(100, 50)).stationary(1);
    QTest::touchEvent(&f.window, f.finger).stationary(0).move(1, QPoint(100, 125));
    QCOMPARE(f.pinches().size(), 3u);
    QVERIFY(pinchIs(f.pinches()[1], TouchPhase::Moved, 1.5f, {100, 125}));
    QVERIFY(pinchIs(f.pinches()[2], TouchPhase::Moved, 0.5f, {100, 87.5f}));
    QTest::touchEvent(&f.window, f.finger).stationary(0).release(1, QPoint(100, 125));
    QCOMPARE(f.pinches().size(), 4u);
    QVERIFY(pinchIs(f.pinches()[3], TouchPhase::Ended, 1, {100, 87.5f}));
    QTest::touchEvent(&f.window, f.finger).move(0, QPoint(100, 250));
    QTest::touchEvent(&f.window, f.finger).stationary(0).press(2, QPoint(100, 125));
    QTest::touchEvent(&f.window, f.finger).stationary(0).release(2, QPoint(100, 125));
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 250));
    QCOMPARE(f.pinches().size(), 4u);
    QCOMPARE(f.clicks(), 0);
    QCOMPARE(f.offset(), 0.0f);
    QTest::touchEvent(&f.window, f.finger).press(1, QPoint(100, 125));
    QTest::touchEvent(&f.window, f.finger).release(1, QPoint(100, 125));
    QCOMPARE(f.clicks(), 1);
}

// Two fingers down in one event pinch as well; a finger moved in the event its pinch starts in
// starts it where it is.
void TestAtramentQtTouch::fingersDownTogetherPinch()
{
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 100)).press(1, QPoint(100, 200));
    QCOMPARE(f.pinches().size(), 1u);
    QVERIFY(pinchIs(f.pinches()[0], TouchPhase::Started, 1, {100, 150}));
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 100)).release(1, QPoint(100, 200));
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 100));
    QTest::touchEvent(&f.window, f.finger).move(0, QPoint(100, 50)).press(1, QPoint(100, 250));
    QCOMPARE(f.pinches().size(), 3u);
    QVERIFY(pinchIs(f.pinches()[2], TouchPhase::Started, 1, {100, 150}));
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 50)).release(1, QPoint(100, 250));
    QCOMPARE(f.clicks(), 0);
}

// Fingers on one point: a step from there or to there has the scale 1 (no division by nothing,
// no zoom to nothing); from 1 px apart to 2 the scale is 2.
void TestAtramentQtTouch::fingersOnOnePoint()
{
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 100));
    QTest::touchEvent(&f.window, f.finger).stationary(0).press(1, QPoint(100, 100));
    for (const int y : {101, 102, 101, 100})
        QTest::touchEvent(&f.window, f.finger).stationary(0).move(1, QPoint(100, y));
    QCOMPARE(f.pinches().size(), 5u);
    QVERIFY(pinchIs(f.pinches()[1], TouchPhase::Moved, 1, {100, 100.5f}));
    QVERIFY(pinchIs(f.pinches()[2], TouchPhase::Moved, 2, {100, 101}));
    QVERIFY(pinchIs(f.pinches()[3], TouchPhase::Moved, 0.5f, {100, 100.5f}));
    QVERIFY(pinchIs(f.pinches()[4], TouchPhase::Moved, 1, {100, 100}));
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 100)).release(1, QPoint(100, 100));
}

// The followed finger gone from an event without its release (a lost grab) ends its press: a
// finger down then is the pointer, no pinch; after its release the next finger down is too, and
// the lost one's own release is no one's.
void TestAtramentQtTouch::lostFingerEndsThePress()
{
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 125));
    QTest::touchEvent(&f.window, f.finger).press(1, QPoint(100, 175));
    QTest::touchEvent(&f.window, f.finger).release(1, QPoint(100, 175)).stationary(0);
    QVERIFY(f.pinches().empty());
    QCOMPARE(f.clicks(), 1);
    QTest::touchEvent(&f.window, f.finger).stationary(0).press(2, QPoint(100, 225));
    QTest::touchEvent(&f.window, f.finger).stationary(0).release(2, QPoint(100, 225));
    QVERIFY(f.pinches().empty());
    QCOMPARE(f.clicks(), 2);
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 125));
    QCOMPARE(f.clicks(), 2);
}

// A second finger while the first drags: the drag stops where it was (no fling), the pinch starts.
void TestAtramentQtTouch::secondFingerEndsTheDrag()
{
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 250));
    QTest::touchEvent(&f.window, f.finger).move(0, QPoint(100, 200));
    const float dragged = f.offset();
    QCOMPARE(dragged, 50 - f.platform->touchSlop());
    QTest::touchEvent(&f.window, f.finger).stationary(0).press(1, QPoint(100, 100));
    QVERIFY(!f.atrament().touchActive());
    QVERIFY(!f.atrament().flinging());
    QCOMPARE(f.pinches().size(), 1u);
    QVERIFY(pinchIs(f.pinches()[0], TouchPhase::Started, 1, {100, 150}));
    QTest::touchEvent(&f.window, f.finger).move(0, QPoint(100, 150)).stationary(1);
    QCOMPARE(f.offset(), dragged);
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 150)).release(1, QPoint(100, 100));
    QCOMPARE(f.offset(), dragged);
    QCOMPARE(f.pinches().back().phase, TouchPhase::Ended);
}

// A third finger changes nothing: the pinch stays the first two's.
void TestAtramentQtTouch::thirdFingerChangesNothing()
{
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 100));
    QTest::touchEvent(&f.window, f.finger).stationary(0).press(1, QPoint(100, 200));
    QTest::touchEvent(&f.window, f.finger).stationary(0).stationary(1).press(2, QPoint(50, 50));
    QTest::touchEvent(&f.window, f.finger).stationary(0).stationary(1).move(2, QPoint(50, 10));
    QCOMPARE(f.pinches().size(), 1u);
    QTest::touchEvent(&f.window, f.finger).stationary(0).stationary(1).release(2, QPoint(50, 10));
    QTest::touchEvent(&f.window, f.finger).move(0, QPoint(100, 50)).stationary(1);
    QCOMPARE(f.pinches().size(), 2u);
    QVERIFY(pinchIs(f.pinches()[1], TouchPhase::Moved, 1.5f, {100, 125}));
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 50)).release(1, QPoint(100, 200));
    QCOMPARE(f.clicks(), 0);
}

void TestAtramentQtTouch::cancelEndsThePress()
{
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 125));
    QTest::qWait(150); // the row has the press
    QVERIFY(f.atrament().touchActive());
    QWindowSystemInterface::handleTouchCancelEvent(&f.window, f.finger);
    QCoreApplication::processEvents();
    QVERIFY(!f.atrament().touchActive());
    QCOMPARE(f.clicks(), 0);
    // The next touch starts anew.
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 125));
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 125));
    QCOMPARE(f.clicks(), 1);
}

void TestAtramentQtTouch::grabTakenEndsThePress()
{
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 250));
    QTest::touchEvent(&f.window, f.finger).move(0, QPoint(100, 200));
    QVERIFY(f.atrament().touchScrolling());
    // Something else takes the finger (a Drawer's edge, a Flickable around the item).
    f.item->ungrabTouchPoints();
    QVERIFY(!f.atrament().touchActive());
    QVERIFY(!f.atrament().flinging());
    // A mouse click: its release's ungrab ends nothing more (one click, no cancel after it).
    QTest::mouseClick(&f.window, Qt::LeftButton, {}, QPoint(100, 125));
    QVERIFY(!f.atrament().touchActive());
}

// A cancelled touch or a grab taken ends the pinch; the next touch starts anew.
void TestAtramentQtTouch::cancelEndsThePinch()
{
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 100));
    QTest::touchEvent(&f.window, f.finger).stationary(0).press(1, QPoint(100, 200));
    QWindowSystemInterface::handleTouchCancelEvent(&f.window, f.finger);
    QCoreApplication::processEvents();
    QCOMPARE(f.pinches().size(), 2u);
    QVERIFY(pinchIs(f.pinches()[1], TouchPhase::Ended, 1, {100, 150}));
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 125));
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 125));
    QCOMPARE(f.clicks(), 1);
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 100));
    QTest::touchEvent(&f.window, f.finger).stationary(0).press(1, QPoint(100, 200));
    f.item->ungrabTouchPoints();
    QCOMPARE(f.pinches().size(), 4u);
    QCOMPARE(f.pinches().back().phase, TouchPhase::Ended);
}

// A touchpad's pinch (Qt's ZoomNativeGesture): Started at its first step, a step's scale 1 + its
// value, Ended with the gesture; its pointer the mouse's (the cursor's hover stays).
void TestAtramentQtTouch::touchpadPinch()
{
    Fixture f;
    static QPointingDevice *touchpad = QTest::createTouchDevice(QInputDevice::DeviceType::TouchPad);
    const QPointF at(100, 150);
    QWindowSystemInterface::handleGestureEvent(&f.window, 1, touchpad, Qt::BeginNativeGesture, at, at);
    QWindowSystemInterface::handleGestureEventWithRealValue(&f.window, 2, touchpad, Qt::ZoomNativeGesture, 0.25, at,
                                                            at);
    QWindowSystemInterface::handleGestureEventWithRealValue(&f.window, 3, touchpad, Qt::ZoomNativeGesture, -0.2, at,
                                                            at);
    QWindowSystemInterface::handleGestureEvent(&f.window, 4, touchpad, Qt::EndNativeGesture, at, at);
    QCoreApplication::processEvents();
    QCOMPARE(f.pinches().size(), 4u);
    QVERIFY(pinchIs(f.pinches()[0], TouchPhase::Started, 1, {100, 150}, PointerKind::Mouse));
    QVERIFY(pinchIs(f.pinches()[1], TouchPhase::Moved, 1.25f, {100, 150}, PointerKind::Mouse));
    QVERIFY(pinchIs(f.pinches()[2], TouchPhase::Moved, 0.8f, {100, 150}, PointerKind::Mouse));
    QVERIFY(pinchIs(f.pinches()[3], TouchPhase::Ended, 1, {100, 150}, PointerKind::Mouse));
    // The next pinch starts anew.
    QWindowSystemInterface::handleGestureEventWithRealValue(&f.window, 5, touchpad, Qt::ZoomNativeGesture, 0.5, at, at);
    QCoreApplication::processEvents();
    QCOMPARE(f.pinches().size(), 6u);
    QVERIFY(pinchIs(f.pinches()[4], TouchPhase::Started, 1, {100, 150}, PointerKind::Mouse));
}

// The touchpad's other gestures are no pinch: a rotation in the middle of one ends nothing, an end
// with no pinch before it ends nothing.
void TestAtramentQtTouch::touchpadOtherGestures()
{
    Fixture f;
    static QPointingDevice *touchpad = QTest::createTouchDevice(QInputDevice::DeviceType::TouchPad);
    const QPointF at(100, 150);
    QWindowSystemInterface::handleGestureEvent(&f.window, 1, touchpad, Qt::BeginNativeGesture, at, at);
    QWindowSystemInterface::handleGestureEvent(&f.window, 2, touchpad, Qt::EndNativeGesture, at, at);
    QCoreApplication::processEvents();
    QVERIFY(f.pinches().empty());
    QWindowSystemInterface::handleGestureEventWithRealValue(&f.window, 3, touchpad, Qt::ZoomNativeGesture, 0.25, at,
                                                            at);
    QWindowSystemInterface::handleGestureEventWithRealValue(&f.window, 4, touchpad, Qt::RotateNativeGesture, 15, at,
                                                            at);
    QCoreApplication::processEvents();
    QCOMPARE(f.pinches().size(), 2u);
    QCOMPARE(f.pinches().back().phase, TouchPhase::Moved);
}

void TestAtramentQtTouch::flingRunsOnFrames()
{
    // A fling asks for its frames from inside the frame: never a polish loop (Qt Quick would warn).
    QTest::failOnWarning(QRegularExpression(QStringLiteral("polish")));
    Fixture f;
    QTest::touchEvent(&f.window, f.finger).press(0, QPoint(100, 280));
    for (int i = 1; i <= 8; ++i) {
        QTest::qWait(10);
        QTest::touchEvent(&f.window, f.finger).move(0, QPoint(100, 280 - 25 * i));
    }
    QTest::touchEvent(&f.window, f.finger).release(0, QPoint(100, 80));
    const float released = f.offset();
    QVERIFY(f.atrament().flinging());
    // It goes on over Qt Quick's frames, then comes to rest.
    QTRY_VERIFY_WITH_TIMEOUT(f.offset() > released + 100, 3000);
    QTRY_VERIFY_WITH_TIMEOUT(!f.atrament().flinging(), 6000);
    const float rest = f.offset();
    QTest::qWait(100);
    QCOMPARE(f.offset(), rest);
}

QTEST_MAIN(TestAtramentQtTouch)
#include "tst_atrament_qt_touch.moc"
