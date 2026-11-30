// Atrament on Wayland without Qt (src/atrament/wayland; docs/ATRAMENT.md "M4, step 1"): the pure
// parts without a compositor — keysyms as the Qt host's Keystrokes, Linux button codes, wheel axes,
// a frame's pixels in a shm buffer — and, where `weston` is on PATH, a headless weston: the gallery's
// view in a window that is configured, presents frames into its buffers and gets its frame
// callbacks, its loop running posted tasks and timers.
#include "ui/atrament.h"
#include "wayland/decorations.h"
#include "wayland/surfacescale.h"
#include "wayland/waylandclipboard.h"
#include "wayland/waylandinput.h"
#include "wayland/waylandplatform.h"
#if defined(ATRAMENT_WAYLAND_WEBGPU)
#include "gpu/webgpurenderer.h"
#endif

#include "testfonts.h"

#include <xkbcommon/xkbcommon-keysyms.h>

#include <QElapsedTimer>
#include <QProcess>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QtTest>

#include <sys/prctl.h>

#include <csignal>

#include <map>
#include <vector>

#include <linux/input-event-codes.h>
#include <unistd.h>

using namespace brulion::atrament;
using namespace brulion::atrament::wayland;
using brulion::atrament::wayland::test::loadFonts;
using namespace Qt::StringLiterals;

Q_DECLARE_METATYPE(brulion::atrament::Size)
Q_DECLARE_METATYPE(brulion::atrament::wayland::SurfaceScale)
Q_DECLARE_METATYPE(brulion::atrament::wayland::BufferGeometry)

namespace {

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

// A small view: a coloured band and a counter of clicks.
struct Probe {
    int clicks = 0;
    AnyElement render(Window &, Context<Probe> &cx)
    {
        return div()
                .sizeFull()
                .bg(rgb(0x2060c0))
                .child(div().id(u"band")
                               .w(100)
                               .h(40)
                               .bg(rgb(0xff8000))
                               .onClick(cx.listener([](Probe &p, const ClickEvent &, Window &, Context<Probe> &c) {
                                   ++p.clicks;
                                   c.notify();
                               })));
    }
};

} // namespace

class TestAtramentWayland : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void keystrokes_data();
    void keystrokes();
    void buttons();
    void cursorShapes();
    void decorationModes();
    void toplevelStatesParsed();
    void resizeEdges();
    void textMimeTypes_data();
    void textMimeTypes();
    void readsToTheEnd();
    void bufferGeometries_data();
    void bufferGeometries();
    void wheel();
    void clickCounts();
    void pixelsIntoShm();
    void utf_data();
    void utf();
    void pointerRouted();
    void touchRouted();
    void keyboardRouted();
    void keyRepeats();
    void noCompositor();
    void windowOnHeadlessWeston();
    void gpuWindowOnHeadlessWeston();
    void outputScaleOnWeston();
    void clientDecorationsOnWeston();
    void galleryWithoutQt();
};

void TestAtramentWayland::keystrokes_data()
{
    QTest::addColumn<uint>("keysym");
    QTest::addColumn<bool>("ctrl");
    QTest::addColumn<bool>("shift");
    QTest::addColumn<QString>("text");
    QTest::addColumn<QString>("key");
    QTest::addColumn<QString>("keyChar");
    QTest::newRow("Return") << uint(XKB_KEY_Return) << false << false << u"\r"_s << u"enter"_s << QString();
    QTest::newRow("keypad Enter") << uint(XKB_KEY_KP_Enter) << false << false << u"\r"_s << u"enter"_s << QString();
    QTest::newRow("Escape") << uint(XKB_KEY_Escape) << false << false << u"\x1b"_s << u"escape"_s << QString();
    QTest::newRow("Tab") << uint(XKB_KEY_Tab) << false << false << u"\t"_s << u"tab"_s << QString();
    QTest::newRow("Shift+Tab") << uint(XKB_KEY_ISO_Left_Tab) << false << true << QString() << u"tab"_s << QString();
    QTest::newRow("BackSpace") << uint(XKB_KEY_BackSpace) << false << false << u"\b"_s << u"backspace"_s << QString();
    QTest::newRow("Delete") << uint(XKB_KEY_Delete) << false << false << QString() << u"delete"_s << QString();
    QTest::newRow("arrows") << uint(XKB_KEY_Left) << false << false << QString() << u"left"_s << QString();
    QTest::newRow("Page_Up") << uint(XKB_KEY_Page_Up) << false << false << QString() << u"pageup"_s << QString();
    QTest::newRow("Next") << uint(XKB_KEY_Next) << false << false << QString() << u"pagedown"_s << QString();
    QTest::newRow("Home") << uint(XKB_KEY_Home) << false << false << QString() << u"home"_s << QString();
    QTest::newRow("End") << uint(XKB_KEY_End) << false << false << QString() << u"end"_s << QString();
    QTest::newRow("space") << uint(XKB_KEY_space) << false << false << u" "_s << u"space"_s << u" "_s;
    QTest::newRow("Ctrl+space") << uint(XKB_KEY_space) << true << false << u" "_s << u"space"_s << QString();
    QTest::newRow("F5") << uint(XKB_KEY_F5) << false << false << QString() << u"f5"_s << QString();
    QTest::newRow("F35, the last") << uint(XKB_KEY_F35) << false << false << QString() << u"f35"_s << QString();
    QTest::newRow("a") << uint(XKB_KEY_a) << false << false << u"a"_s << u"a"_s << u"a"_s;
    QTest::newRow("Shift+A: the key lower-case") << uint(XKB_KEY_A) << false << true << u"A"_s << u"a"_s << u"A"_s;
    QTest::newRow("Ctrl+c: no text") << uint(XKB_KEY_c) << true << false << u"\x03"_s << u"c"_s << QString();
    QTest::newRow("ą (Polish layout)") << uint(XKB_KEY_aogonek) << false << false << u"ą"_s << u"ą"_s << u"ą"_s;
    QTest::newRow("Ż") << uint(XKB_KEY_Zabovedot) << false << true << u"Ż"_s << u"ż"_s << u"Ż"_s;
    QTest::newRow("digit") << uint(XKB_KEY_7) << false << false << u"7"_s << u"7"_s << u"7"_s;
    QTest::newRow("minus") << uint(XKB_KEY_minus) << false << false << u"-"_s << u"-"_s << u"-"_s;
    QTest::newRow("Menu") << uint(XKB_KEY_Menu) << false << false << QString() << u"menu"_s << QString();
}

void TestAtramentWayland::keystrokes()
{
    QFETCH(uint, keysym);
    QFETCH(bool, ctrl);
    QFETCH(bool, shift);
    QFETCH(QString, text);
    QFETCH(QString, key);
    QFETCH(QString, keyChar);
    Modifiers m;
    m.control = ctrl;
    m.shift = shift;
    const Keystroke k = keystrokeFromKeysym(keysym, m, text.toStdU16String());
    QCOMPARE(str(k.key), key);
    QCOMPARE(str(k.keyChar), keyChar);
    QCOMPARE(k.modifiers.control, ctrl);
    QCOMPARE(k.modifiers.shift, shift);
}

void TestAtramentWayland::buttons()
{
    QCOMPARE(buttonFromCode(BTN_LEFT), MouseButton::Left);
    QCOMPARE(buttonFromCode(BTN_RIGHT), MouseButton::Right);
    QCOMPARE(buttonFromCode(BTN_MIDDLE), MouseButton::Middle);
    QCOMPARE(buttonFromCode(BTN_SIDE), MouseButton::Back);
    QCOMPARE(buttonFromCode(BTN_EXTRA), MouseButton::Forward);
    QVERIFY(!buttonFromCode(BTN_TASK));
    QVERIFY(!buttonFromCode(0));
}

// Every cursor style as a shape of cursor-shape-v1 (its enum's values); None hides the cursor (0).
void TestAtramentWayland::cursorShapes()
{
    const std::map<CursorStyle, std::uint32_t> expected{{CursorStyle::Arrow, 1},
                                                        {CursorStyle::IBeam, 9},
                                                        {CursorStyle::PointingHand, 4},
                                                        {CursorStyle::Crosshair, 8},
                                                        {CursorStyle::OpenHand, 16},
                                                        {CursorStyle::ClosedHand, 17},
                                                        {CursorStyle::ResizeLeftRight, 26},
                                                        {CursorStyle::ResizeUpDown, 27},
                                                        {CursorStyle::ResizeColumn, 30},
                                                        {CursorStyle::ResizeRow, 31},
                                                        {CursorStyle::NotAllowed, 15},
                                                        {CursorStyle::Wait, 6},
                                                        {CursorStyle::None, 0}};
    for (std::uint8_t k = 0; k <= std::uint8_t(CursorStyle::None); ++k) {
        const auto style = CursorStyle(k);
        QVERIFY2(expected.contains(style), qPrintable(QString::number(k)));
        QCOMPARE(cursorShapeOf(style), expected.at(style));
    }
}

void TestAtramentWayland::textMimeTypes_data()
{
    QTest::addColumn<QStringList>("offered");
    QTest::addColumn<QString>("chosen"); // empty: none
    QTest::newRow("UTF-8 by name first") << QStringList{u"text/plain"_s, u"UTF8_STRING"_s,
                                                        u"text/plain;charset=utf-8"_s}
                                         << u"text/plain;charset=utf-8"_s;
    QTest::newRow("X11's UTF-8") << QStringList{u"TEXT"_s, u"UTF8_STRING"_s} << u"UTF8_STRING"_s;
    QTest::newRow("upper-case charset") << QStringList{u"text/plain;charset=UTF-8"_s} << u"text/plain;charset=UTF-8"_s;
    QTest::newRow("plain text last") << QStringList{u"image/png"_s, u"text/plain"_s} << u"text/plain"_s;
    QTest::newRow("no text") << QStringList{u"image/png"_s, u"text/uri-list"_s} << QString();
    QTest::newRow("nothing") << QStringList{} << QString();
}

void TestAtramentWayland::textMimeTypes()
{
    QFETCH(QStringList, offered);
    QFETCH(QString, chosen);
    std::vector<std::string> types;
    for (const QString &t : offered)
        types.push_back(t.toStdString());
    const std::optional<std::string> got = textMimeType(types);
    QCOMPARE(got ? QString::fromStdString(*got) : QString(), chosen);
    // A copy offers UTF-8 by name first: what a reader asks for.
    QCOMPARE(QString::fromStdString(*textMimeType(copiedMimeTypes())), u"text/plain;charset=utf-8"_s);
}

// A pipe read to its end (a writer closing it), more than one chunk, and a writer that keeps it
// open without writing: given up after the timeout with what came.
void TestAtramentWayland::readsToTheEnd()
{
    int fds[2];
    QCOMPARE(pipe(fds), 0);
    const std::string big = std::string(10000, 'x') + "zażółć";
    QVERIFY(write(fds[1], big.data(), big.size()) == ssize_t(big.size()));
    close(fds[1]);
    QCOMPARE(readToEnd(fds[0], std::chrono::milliseconds(500)), big);
    QCOMPARE(pipe(fds), 0);
    QVERIFY(write(fds[1], "pół", 5) == 5); // (5 bytes of UTF-8)
    QElapsedTimer t;
    t.start();
    QCOMPARE(readToEnd(fds[0], std::chrono::milliseconds(100)), std::string("pół"));
    QVERIFY(t.elapsed() >= 90);
    close(fds[1]);
}

void TestAtramentWayland::bufferGeometries_data()
{
    QTest::addColumn<Size>("logical");
    QTest::addColumn<SurfaceScale>("scale");
    QTest::addColumn<BufferGeometry>("expected");
    QTest::newRow("1") << Size{800, 600} << SurfaceScale{} << BufferGeometry{800, 600, 1, false, 800, 600};
    QTest::newRow("1.5: a viewport") << Size{800, 600} << SurfaceScale::fromFraction(180)
                                     << BufferGeometry{1200, 900, 1, true, 800, 600};
    QTest::newRow("1.25 rounded half away from zero")
            << Size{333, 3} << SurfaceScale::fromFraction(150) << BufferGeometry{416, 4, 1, true, 333, 3};
    QTest::newRow("a fraction of 1") << Size{640, 480} << SurfaceScale::fromFraction(120)
                                     << BufferGeometry{640, 480, 1, true, 640, 480};
    QTest::newRow("2 as a whole: the buffer's scale")
            << Size{800, 600} << SurfaceScale::fromInteger(2) << BufferGeometry{1600, 1200, 2, false, 800, 600};
    QTest::newRow("3") << Size{10, 20} << SurfaceScale::fromInteger(3) << BufferGeometry{30, 60, 3, false, 10, 20};
    QTest::newRow("a part of a px: a whole one")
            << Size{99.5f, 0.2f} << SurfaceScale{} << BufferGeometry{100, 1, 1, false, 100, 1};
    QTest::newRow("empty: one px") << Size{0, 0} << SurfaceScale::fromFraction(240)
                                   << BufferGeometry{1, 1, 1, true, 1, 1};
    // A compositor's nonsense: no scale is 1.
    QTest::newRow("a fraction of 0") << Size{50, 50} << SurfaceScale::fromFraction(0)
                                     << BufferGeometry{50, 50, 1, true, 50, 50};
    QTest::newRow("a scale of 0") << Size{50, 50} << SurfaceScale::fromInteger(0)
                                  << BufferGeometry{50, 50, 1, false, 50, 50};
    QTest::newRow("a scale below 0") << Size{50, 50} << SurfaceScale::fromInteger(-2)
                                     << BufferGeometry{50, 50, 1, false, 50, 50};
}

void TestAtramentWayland::bufferGeometries()
{
    QFETCH(Size, logical);
    QFETCH(SurfaceScale, scale);
    QFETCH(BufferGeometry, expected);
    const BufferGeometry got = bufferGeometry(logical, scale);
    QVERIFY2(got == expected, qPrintable(u"%1×%2 at %3, viewport %4 (%5×%6)"_s.arg(got.width)
                                                 .arg(got.height)
                                                 .arg(got.bufferScale)
                                                 .arg(got.viewport)
                                                 .arg(got.logicalWidth)
                                                 .arg(got.logicalHeight)));
}

// No xdg-decoration: the app's frame; with it, the compositor's unless it configures client-side.
void TestAtramentWayland::decorationModes()
{
    using D = PlatformWindow::Decorations;
    QCOMPARE(decorationsOf(false, std::nullopt), D::Client);
    QCOMPARE(decorationsOf(false, 2u), D::Client);
    QCOMPARE(decorationsOf(true, std::nullopt), D::Server);
    QCOMPARE(decorationsOf(true, 2u), D::Server);
    QCOMPARE(decorationsOf(true, 1u), D::Client);
}

// xdg_toplevel's states: maximized 1, fullscreen 2, resizing 3, activated 4, tiled 5–8, others
// (suspended 9, unknown ones) ignored.
void TestAtramentWayland::toplevelStatesParsed()
{
    QCOMPARE(toplevelStates(nullptr, 0), ToplevelStates{});
    const std::uint32_t maximizedActive[] = {4, 1, 3};
    QCOMPARE(toplevelStates(maximizedActive, 3), (ToplevelStates{true, false, true, false}));
    const std::uint32_t fullscreen[] = {2};
    QCOMPARE(toplevelStates(fullscreen, 1), (ToplevelStates{false, true, false, false}));
    for (std::uint32_t edge : {5u, 6u, 7u, 8u})
        QCOMPARE(toplevelStates(&edge, 1), (ToplevelStates{false, false, false, true}));
    const std::uint32_t unknown[] = {9, 42};
    QCOMPARE(toplevelStates(unknown, 2), ToplevelStates{});
}

// Each edge as xdg_toplevel's resize_edge (top 1, bottom 2, left 4, right 8, corners their sums).
void TestAtramentWayland::resizeEdges()
{
    using E = PlatformWindow::ResizeEdge;
    QCOMPARE(resizeEdgeCode(E::Top), 1u);
    QCOMPARE(resizeEdgeCode(E::Bottom), 2u);
    QCOMPARE(resizeEdgeCode(E::Left), 4u);
    QCOMPARE(resizeEdgeCode(E::Right), 8u);
    QCOMPARE(resizeEdgeCode(E::TopLeft), 5u);
    QCOMPARE(resizeEdgeCode(E::TopRight), 9u);
    QCOMPARE(resizeEdgeCode(E::BottomLeft), 6u);
    QCOMPARE(resizeEdgeCode(E::BottomRight), 10u);
}

void TestAtramentWayland::wheel()
{
    // Vertical (axis 0) and horizontal (axis 1) in surface px; positive: towards the end.
    QCOMPARE(wheelDelta(0, 15.0), (Point{0, 15}));
    QCOMPARE(wheelDelta(1, -30.0), (Point{-30, 0}));
    QCOMPARE(wheelDelta(7, 10.0), (Point{0, 0}));
}

void TestAtramentWayland::clickCounts()
{
    using namespace std::chrono_literals;
    ClickCounter c;
    const auto t0 = std::chrono::steady_clock::time_point{} + 10s;
    QCOMPARE(c.press({10, 10}, MouseButton::Left, t0, 400ms), 1);
    QCOMPARE(c.press({12, 11}, MouseButton::Left, t0 + 200ms, 400ms), 2); // (near, in time)
    QCOMPARE(c.press({12, 11}, MouseButton::Left, t0 + 350ms, 400ms), 3);
    QCOMPARE(c.press({12, 11}, MouseButton::Left, t0 + 900ms, 400ms), 1);   // (too late)
    QCOMPARE(c.press({40, 11}, MouseButton::Left, t0 + 1000ms, 400ms), 1);  // (too far)
    QCOMPARE(c.press({40, 11}, MouseButton::Right, t0 + 1100ms, 400ms), 1); // (another button)
    QCOMPARE(c.press({44, 12}, MouseButton::Right, t0 + 1200ms, 400ms), 2); // (4 + 1 px off: near)
    QCOMPARE(c.press({49, 13}, MouseButton::Right, t0 + 1300ms, 400ms), 1); // (5 + 1 px off: too far)
}

void TestAtramentWayland::pixelsIntoShm()
{
    RasterTarget t;
    t.resize(3, 2);
    t.at(0, 0) = Pixel{255, 0, 0, 255};
    t.at(1, 0) = Pixel{0, 255, 0, 255};
    t.at(2, 0) = Pixel{0, 0, 255, 255};
    t.at(0, 1) = Pixel{64, 32, 16, 128}; // (premultiplied: as it is)
    t.at(1, 1) = Pixel{0, 0, 0, 0};
    t.at(2, 1) = Pixel{1, 2, 3, 4};
    // A stride wider than the row (the compositor's alignment): its padding untouched.
    std::vector<std::uint32_t> shm(4 * 2, 0xdeadbeefu);
    copyToArgb8888(t, shm.data(), 4 * 4);
    QCOMPARE(shm[0], 0xffff0000u);
    QCOMPARE(shm[1], 0xff00ff00u);
    QCOMPARE(shm[2], 0xff0000ffu);
    QCOMPARE(shm[3], 0xdeadbeefu);
    QCOMPARE(shm[4], 0x80402010u);
    QCOMPARE(shm[5], 0x00000000u);
    QCOMPARE(shm[6], 0x04010203u);
    QCOMPARE(shm[7], 0xdeadbeefu);
}

// What the router delivers, to which window.
struct Routed {
    InputRouter router;
    std::vector<std::pair<InputRouter::Target, PlatformInput>> events;
    std::vector<std::pair<InputRouter::Target, bool>> activations;
    std::map<TimerId, std::function<void()>> timers;
    std::vector<std::chrono::milliseconds> delays;
    TimerId next = 1;
    std::chrono::steady_clock::time_point clock = std::chrono::steady_clock::time_point{} + std::chrono::hours(1);
    Routed()
    {
        router.send = [this](InputRouter::Target t, const PlatformInput &e) { events.emplace_back(t, e); };
        router.activate = [this](InputRouter::Target t, bool on) { activations.emplace_back(t, on); };
        router.schedule = [this](std::chrono::milliseconds d, std::function<void()> f) {
            delays.push_back(d);
            timers.emplace(next, std::move(f));
            return next++;
        };
        router.cancel = [this](TimerId id) { timers.erase(id); };
        router.now = [this] { return clock; };
    }
    template<class E>
    const E *last() const
    {
        return events.empty() ? nullptr : std::get_if<E>(&events.back().second);
    }
    // Runs the one timer pending.
    void fire()
    {
        QCOMPARE(timers.size(), std::size_t(1));
        auto f = std::move(timers.begin()->second);
        timers.erase(timers.begin());
        f();
    }
};

// The seat's touch: the first finger as a pointer of kind Touch (press, drag, release over the
// window it went down on, a second tap soon after a double one), other fingers ignored, a cancel
// ending the press without a click, a window gone forgetting it.
void TestAtramentWayland::touchRouted()
{
    Routed r;
    int a = 0, b = 0;
    r.router.touchDown(&a, 7, {30, 40});
    QCOMPARE(r.events.back().first, &a);
    const auto *down = r.last<MouseDownEvent>();
    QVERIFY(down);
    QCOMPARE(down->pointer, PointerKind::Touch);
    QCOMPARE(down->button, MouseButton::Left);
    QCOMPARE(down->position, (Point{30, 40}));
    QCOMPARE(down->clickCount, 1);
    // A second finger, its moves and its lift: nothing.
    const std::size_t before = r.events.size();
    r.router.touchDown(&b, 8, {100, 100});
    r.router.touchMotion(8, {110, 100});
    r.router.touchUp(8);
    QCOMPARE(r.events.size(), before);
    // The first finger drags and lifts where it is.
    r.router.touchMotion(7, {35, 48});
    const auto *move = r.last<MouseMoveEvent>();
    QVERIFY(move);
    QCOMPARE(move->pointer, PointerKind::Touch);
    QCOMPARE(move->pressedButton, MouseButton::Left);
    QCOMPARE(move->position, (Point{35, 48}));
    r.router.touchUp(7);
    const auto *up = r.last<MouseUpEvent>();
    QVERIFY(up && !up->cancelled);
    QCOMPARE(up->position, (Point{35, 48}));
    QCOMPARE(up->pointer, PointerKind::Touch);
    QCOMPARE(r.events.back().first, &a);
    // A second tap soon after, near: a double tap.
    r.clock += std::chrono::milliseconds(150);
    r.router.touchDown(&a, 9, {36, 47});
    QCOMPARE(r.last<MouseDownEvent>()->clickCount, 2);
    // The compositor takes the touch (a gesture of its own): the press ends, cancelled.
    r.router.touchCancel();
    QVERIFY(r.last<MouseUpEvent>() && r.last<MouseUpEvent>()->cancelled);
    r.router.touchUp(9); // (nothing left to end)
    QVERIFY(r.last<MouseUpEvent>()->cancelled);
    // A tap a finger's width off is a double one (above); farther off, a new single one.
    r.clock += std::chrono::milliseconds(100);
    r.router.touchDown(&a, 11, {80, 47});
    QCOMPARE(r.last<MouseDownEvent>()->clickCount, 1);
    r.router.touchUp(11);
    // A window gone while touched: its finger is forgotten.
    r.router.touchDown(&b, 10, {1, 1});
    r.router.forget(&b);
    const std::size_t after = r.events.size();
    r.router.touchMotion(10, {2, 2});
    r.router.touchUp(10);
    QCOMPARE(r.events.size(), after);
}

void TestAtramentWayland::pointerRouted()
{
    Routed r;
    int a = 0, b = 0;
    // Nothing before the pointer enters a window.
    r.router.pointerMotion({5, 5});
    r.router.pointerButton(BTN_LEFT, true);
    QVERIFY(r.events.empty());
    r.router.pointerButton(BTN_LEFT, false);
    r.router.pointerEnter(&a, {10, 20});
    QCOMPARE(r.events.back().first, &a);
    QVERIFY(r.last<MouseMoveEvent>() && r.last<MouseMoveEvent>()->position == (Point{10, 20}));
    QCOMPARE(r.router.pointerTarget(), &a);
    // A press, a drag with it held, the release; a second press soon after: a double click.
    r.router.pointerButton(BTN_LEFT, true);
    QVERIFY(r.last<MouseDownEvent>() && r.last<MouseDownEvent>()->button == MouseButton::Left);
    QCOMPARE(r.last<MouseDownEvent>()->clickCount, 1);
    r.router.pointerMotion({11, 21});
    QCOMPARE(r.last<MouseMoveEvent>()->pressedButton, MouseButton::Left);
    r.router.pointerButton(BTN_LEFT, false);
    QVERIFY(r.last<MouseUpEvent>() && r.last<MouseUpEvent>()->position == (Point{11, 21}));
    r.clock += std::chrono::milliseconds(150);
    r.router.pointerButton(BTN_LEFT, true);
    QCOMPARE(r.last<MouseDownEvent>()->clickCount, 2);
    r.router.pointerButton(BTN_LEFT, false);
    QCOMPARE(r.last<MouseUpEvent>()->clickCount, 2);
    QVERIFY(!r.last<MouseUpEvent>() || !r.events.empty());
    r.router.pointerMotion({12, 22});
    QVERIFY(!r.last<MouseMoveEvent>()->pressedButton);
    // A button of none of ours: nothing.
    const std::size_t before = r.events.size();
    r.router.pointerButton(BTN_TASK, true);
    QCOMPARE(r.events.size(), before);
    // The wheel; the pointer leaving, entering another window.
    r.router.pointerAxis(0, 15);
    QVERIFY(r.last<ScrollWheelEvent>() && r.last<ScrollWheelEvent>()->delta == (Point{0, 15}));
    r.router.pointerLeave();
    QVERIFY(r.last<MouseExitEvent>());
    QCOMPARE(r.events.back().first, &a);
    QVERIFY(!r.router.pointerTarget());
    r.router.pointerEnter(&b, {1, 1});
    QCOMPARE(r.events.back().first, &b);
    // A window gone: forgotten.
    r.router.forget(&b);
    QVERIFY(!r.router.pointerTarget());
    QCOMPARE(r.router.pointer(), (Point{1, 1}));
}

void TestAtramentWayland::keyboardRouted()
{
    Routed r;
    int a = 0;
    // No keymap: nothing.
    r.router.keyboardEnter(&a);
    r.router.key(KEY_A, true);
    QVERIFY(r.events.empty());
    QVERIFY(!r.router.setKeymap("not a keymap"));
    if (!r.router.setLayout("pl"))
        QSKIP("no XKB data to compile the Polish layout from (xkeyboard-config)");
    // Entering: the window active; keys as keystrokes; leaving: inactive.
    QCOMPARE(r.activations.back(), (std::pair<InputRouter::Target, bool>{&a, true}));
    r.router.key(KEY_A, true);
    QVERIFY(r.last<KeyDownEvent>());
    QCOMPARE(str(r.last<KeyDownEvent>()->keystroke.key), u"a"_s);
    QCOMPARE(str(r.last<KeyDownEvent>()->keystroke.keyChar), u"a"_s);
    QVERIFY(!r.last<KeyDownEvent>()->isRepeat);
    r.router.key(KEY_A, false);
    QVERIFY(r.last<KeyUpEvent>());
    // Right Alt (AltGr) + a on the Polish layout: ą — the modifiers from the compositor's masks.
    const std::uint32_t altGr = 1u << 7; // (Mod5 in the "pl" keymap's level 3)
    r.router.modifiers(altGr, 0, 0, 0);
    QVERIFY(r.last<ModifiersChangedEvent>());
    r.router.key(KEY_A, true);
    QCOMPARE(str(r.last<KeyDownEvent>()->keystroke.keyChar), u"ą"_s);
    r.router.key(KEY_A, false);
    // Ctrl (mask 4): no text, the modifier set.
    r.router.modifiers(1u << 2, 0, 0, 0);
    QVERIFY(r.router.currentModifiers().control);
    r.router.key(KEY_C, true);
    QCOMPARE(str(r.last<KeyDownEvent>()->keystroke.key), u"c"_s);
    QVERIFY(r.last<KeyDownEvent>()->keystroke.keyChar.empty());
    QVERIFY(r.last<KeyDownEvent>()->keystroke.modifiers.control);
    r.router.key(KEY_C, false);
    r.router.modifiers(0, 0, 0, 0);
    QVERIFY(!r.router.currentModifiers().control);
    r.router.keyboardLeave();
    QCOMPARE(r.activations.back(), (std::pair<InputRouter::Target, bool>{&a, false}));
    QVERIFY(!r.router.keyboardTarget());
    // A real keymap's text (as the compositor sends it): compiled.
    QVERIFY(r.router.setKeymap(R"(xkb_keymap { xkb_keycodes { include "evdev" }; xkb_types { include "complete" };
        xkb_compat { include "complete" }; xkb_symbols { include "pc+us" }; };)"));
}

void TestAtramentWayland::keyRepeats()
{
    Routed r;
    int a = 0;
    if (!r.router.setLayout("pl"))
        QSKIP("no XKB data to compile the Polish layout from (xkeyboard-config)");
    r.router.keyboardEnter(&a);
    r.router.repeatInfo(20, 300);
    // Held: after the delay, then at the rate, repeated key downs.
    r.router.key(KEY_B, true);
    QCOMPARE(r.delays.back(), std::chrono::milliseconds(300));
    r.fire();
    QVERIFY(r.last<KeyDownEvent>() && r.last<KeyDownEvent>()->isRepeat);
    QCOMPARE(str(r.last<KeyDownEvent>()->keystroke.key), u"b"_s);
    QCOMPARE(r.delays.back(), std::chrono::milliseconds(50));
    r.fire();
    QVERIFY(r.last<KeyDownEvent>()->isRepeat);
    // Another key pressed meanwhile: it repeats instead (one timer).
    r.router.key(KEY_N, true);
    QCOMPARE(r.timers.size(), std::size_t(1));
    r.fire();
    QCOMPARE(str(r.last<KeyDownEvent>()->keystroke.key), u"n"_s);
    r.router.key(KEY_N, false);
    r.router.key(KEY_B, true);
    // Another key's release: still repeating; its own: stopped.
    r.router.key(KEY_X, false);
    QCOMPARE(r.timers.size(), std::size_t(1));
    r.router.key(KEY_B, false);
    QVERIFY(r.timers.empty());
    // Modifiers do not repeat; a rate of 0: no repeat; leaving stops one.
    r.router.key(KEY_LEFTSHIFT, true);
    QVERIFY(r.timers.empty());
    r.router.key(KEY_LEFTSHIFT, false);
    r.router.key(KEY_B, true);
    QCOMPARE(r.timers.size(), std::size_t(1));
    r.router.keyboardLeave();
    QVERIFY(r.timers.empty());
    r.router.keyboardEnter(&a);
    r.router.repeatInfo(0, 300);
    r.router.key(KEY_B, true);
    QVERIFY(r.timers.empty());
    // A window gone while a key repeats: stopped, forgotten.
    r.router.repeatInfo(30, 200);
    r.router.key(KEY_N, true);
    QCOMPARE(r.timers.size(), std::size_t(1));
    r.router.forget(&a);
    QVERIFY(r.timers.empty());
    QVERIFY(!r.router.keyboardTarget());
}

void TestAtramentWayland::utf_data()
{
    QTest::addColumn<QByteArray>("utf8");
    QTest::addColumn<QString>("utf16");
    QTest::newRow("ASCII") << QByteArray("abc") << u"abc"_s;
    QTest::newRow("Polish") << QByteArray("zażółć gęślą jaźń") << u"zażółć gęślą jaźń"_s;
    QTest::newRow("three bytes") << QByteArray("€ ⏰") << u"€ ⏰"_s;
    QTest::newRow("four bytes: a surrogate pair") << QByteArray("😀!") << u"😀!"_s;
    QTest::newRow("U+10000, the first pair") << QByteArray("\xf0\x90\x80\x80") << QString::fromUcs4(U"\U00010000");
    QTest::newRow("empty") << QByteArray() << QString();
}

void TestAtramentWayland::utf()
{
    // Broken: a lone continuation byte, a sequence cut short, a first byte of no form.
    QCOMPARE(str(utf16FromUtf8("a\x80"
                               "b")),
             u"a\ufffdb"_s);
    QCOMPARE(str(utf16FromUtf8("a\xc5")), u"a\ufffd"_s);
    QCOMPARE(str(utf16FromUtf8("\xc5"
                               "x")),
             u"\ufffdx"_s);
    QCOMPARE(str(utf16FromUtf8("\xff")), u"\ufffd"_s);
    // A lone high surrogate at the end: written as it is (three bytes), nothing read past the end.
    QCOMPARE(QByteArray::fromStdString(utf8FromUtf16(std::u16string(u"a") + char16_t(0xd83d))),
             QByteArray("a\xed\xa0\xbd"));
    QFETCH(QByteArray, utf8);
    QFETCH(QString, utf16);
    QCOMPARE(str(utf16FromUtf8(std::string_view(utf8.constData(), std::size_t(utf8.size())))), utf16);
    QCOMPARE(QByteArray::fromStdString(utf8FromUtf16(utf16.toStdU16String())), utf8);
}

void TestAtramentWayland::noCompositor()
{
    // A display that does not exist: no platform (the caller falls back or says so).
    QVERIFY(!WaylandPlatform::connect("brulion-no-such-wayland-display-42"));
}

// A headless weston on a socket of its own in a temporary runtime folder (stopped with it).
struct HeadlessWeston {
    QTemporaryDir runtime;
    QString socket = u"atrament-test-%1"_s.arg(QCoreApplication::applicationPid());
    QProcess process;
    bool glRenderer = false;
    bool start(const QStringList &extra = {})
    {
        const QString weston = QStandardPaths::findExecutable(u"weston"_s);
        if (weston.isEmpty() || !runtime.isValid())
            return false;
        QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
        env.insert(u"XDG_RUNTIME_DIR"_s, runtime.path());
        process.setProcessEnvironment(env);
        process.setProcessChannelMode(QProcess::MergedChannels);
        // The compositor dies with the test, however the test ends (a timeout's SIGKILL too, which
        // runs no destructor): an orphaned headless weston stays forever otherwise.
        process.setChildProcessModifier([] { ::prctl(PR_SET_PDEATHSIG, SIGKILL); });
        QStringList arguments = {u"--backend=headless"_s, u"--socket="_s + socket, u"--width=1200"_s,
                                 u"--height=900"_s,       u"--idle-time=0"_s,      u"--no-config"_s};
        if (glRenderer) // (linux-dmabuf: what a GPU client's Vulkan or EGL presents through)
            arguments << u"--renderer=gl"_s;
        process.start(weston, arguments + extra);
        if (!process.waitForStarted())
            return false;
        QElapsedTimer t;
        t.start();
        while (!QFileInfo::exists(runtime.path() + u'/' + socket) && t.elapsed() < 10000)
            QTest::qWait(20);
        qputenv("XDG_RUNTIME_DIR", runtime.path().toLocal8Bit());
        return QFileInfo::exists(runtime.path() + u'/' + socket);
    }
    ~HeadlessWeston()
    {
        process.terminate();
        process.waitForFinished(5000);
    }
};

void TestAtramentWayland::windowOnHeadlessWeston()
{
    if (QStandardPaths::findExecutable(u"weston"_s).isEmpty())
        QSKIP("no weston on PATH (nix shell nixpkgs#weston)");
    HeadlessWeston compositor;
    QVERIFY2(compositor.start(), compositor.process.readAll().constData());
    const QString socket = compositor.socket;
    std::unique_ptr<WaylandPlatform> platform = WaylandPlatform::connect(socket.toLocal8Bit().constData());
    QVERIFY2(platform, compositor.process.readAll().constData());
    auto shared = std::shared_ptr<WaylandPlatform>(platform.release());
    {
        // (The platform's windows outlive the app's: its windows detach from them when it goes.)
        WindowOptions options;
        options.title = u"Atrament — próba";
        options.size = {320, 200};
        std::unique_ptr<PlatformWindow> host = shared->openWindow(options);
        QVERIFY(host);
        App app{shared, loadFonts()};
        Entity<Probe> probe = app.newEntity<Probe>();
        Window &window = app.openWindow(*host, probe);
        // Posted tasks and timers run in the loop; the window is configured and draws frames.
        int posted = 0;
        shared->post([&posted] { ++posted; });
        bool timed = false;
        shared->postDelayed(std::chrono::milliseconds(30), [&timed] { timed = true; });
        const TimerId cancelled =
                shared->postDelayed(std::chrono::milliseconds(10), [] { QFAIL("a cancelled timer ran"); });
        shared->cancel(cancelled);
        shared->runUntil([&] { return posted == 1 && timed && shared->framesPresented() >= 1; },
                         std::chrono::seconds(10));
        QCOMPARE(posted, 1);
        QVERIFY(timed);
        QCOMPARE(shared->framesPresented(), 1); // (configured: the first frame)
        // A change draws again once the compositor has shown the frame before (its frame callback).
        probe.update(app, [](Probe &p, Context<Probe> &c) {
            ++p.clicks;
            c.notify();
        });
        QVERIFY(shared->runUntil([&] { return shared->framesPresented() >= 2; }, std::chrono::seconds(10)));
        QCOMPARE(window.viewportSize(), (Size{320, 200}));
        // Frames reuse their buffers (two at most: one shown, one drawn into).
        for (int k = 0; k < 4; ++k) {
            const int before = shared->framesPresented();
            probe.update(app, [](Probe &p, Context<Probe> &c) {
                ++p.clicks;
                c.notify();
            });
            QVERIFY(shared->runUntil([&] { return shared->framesPresented() > before; }, std::chrono::seconds(10)));
        }
        QVERIFY2(shared->buffersMade() <= 2, qPrintable(QString::number(shared->buffersMade())));
        // The buffer committed is the frame drawn: the band orange at its corner, the rest blue.
        const std::uint32_t *pixels = shared->lastBuffer();
        QVERIFY(pixels);
        const int stride = shared->lastBufferStride() / 4;
        QCOMPARE(pixels[5 * stride + 5], 0xffff8000u);
        QCOMPARE(pixels[100 * stride + 200], 0xff2060c0u);
        // A second window gone while its first draw is posted: the draw is dropped.
        {
            std::unique_ptr<PlatformWindow> other = shared->openWindow(options);
            Entity<Probe> second = app.newEntity<Probe>();
            Window &otherWindow = app.openWindow(*other, second);
            QVERIFY(shared->runUntil([&] { return other->contentSize().width > 0 && shared->framesPresented() > 0; },
                                     std::chrono::seconds(10)));
            other->requestFrame();
            app.closeWindow(otherWindow); // (the host detaches its window before it goes)
            other.reset();
        }
        const int frames = shared->framesPresented();
        QVERIFY(!shared->runUntil([&] { return shared->framesPresented() > frames; }, std::chrono::milliseconds(200)));
    }
}

// BRULION_ATRAMENT_RENDERER=gpu: the window presents through the standalone WebGPU renderer (its
// pixels are checked offscreen by tst_atrament_gpu): frames reach the compositor on the GPU, and
// changes draw again at the frame callbacks, as with the CPU renderer.
void TestAtramentWayland::gpuWindowOnHeadlessWeston()
{
#if !defined(ATRAMENT_WAYLAND_WEBGPU)
    QSKIP("no WebGPU renderer in this build");
#else
    if (QStandardPaths::findExecutable(u"weston"_s).isEmpty())
        QSKIP("no weston on PATH (nix shell nixpkgs#weston)");
    if (!WebGpuDevice::create())
        QSKIP("no WebGPU adapter here");
    HeadlessWeston compositor;
    compositor.glRenderer = true;
    QVERIFY2(compositor.start(), compositor.process.readAll().constData());
    qputenv("BRULION_ATRAMENT_RENDERER", "gpu");
    std::unique_ptr<WaylandPlatform> platform = WaylandPlatform::connect(compositor.socket.toLocal8Bit().constData());
    QVERIFY2(platform, compositor.process.readAll().constData());
    auto shared = std::shared_ptr<WaylandPlatform>(platform.release());
    {
        App app{shared, loadFonts()};
        Entity<Probe> probe = app.newEntity<Probe>();
        WindowOptions options;
        options.size = {320, 200};
        std::unique_ptr<PlatformWindow> host = shared->openWindow(options);
        app.openWindow(*host, probe);
        QVERIFY(shared->runUntil([&] { return shared->framesPresented() >= 1; }, std::chrono::seconds(10)));
        // (Where a device exists, its window must present on the GPU: no silent CPU fallback.)
        QCOMPARE(shared->gpuFramesPresented(), 1);
        for (int k = 0; k < 4; ++k) {
            const int before = shared->framesPresented();
            probe.update(app, [](Probe &p, Context<Probe> &c) {
                ++p.clicks;
                c.notify();
            });
            QVERIFY(shared->runUntil([&] { return shared->framesPresented() > before; }, std::chrono::seconds(10)));
        }
        QCOMPARE(shared->gpuFramesPresented(), shared->framesPresented());
        QCOMPARE(shared->buffersMade(), 0); // (no shm buffer: every frame was the GPU's)
    }
    qunsetenv("BRULION_ATRAMENT_RENDERER");
#endif
}

// An output of scale 2 on a compositor without fractional scales nor preferred_buffer_scale
// (weston: wl_compositor 5): the window on it draws a buffer of twice its size, set as the buffer's
// scale — the band 2 × as many px.
void TestAtramentWayland::outputScaleOnWeston()
{
    if (QStandardPaths::findExecutable(u"weston"_s).isEmpty())
        QSKIP("no weston on PATH (nix shell nixpkgs#weston)");
    HeadlessWeston compositor;
    QVERIFY2(compositor.start({u"--scale=2"_s}), compositor.process.readAll().constData());
    auto shared =
            std::shared_ptr<WaylandPlatform>(WaylandPlatform::connect(compositor.socket.toLocal8Bit().constData()));
    QVERIFY(shared);
    std::unique_ptr<PlatformWindow> host = shared->openWindow({u"Skala 2", {320, 200}});
    {
        App app{shared, loadFonts()};
        Entity<Probe> probe = app.newEntity<Probe>();
        app.openWindow(*host, probe);
        QVERIFY(shared->runUntil([&] { return host->scaleFactor() == 2 && shared->lastBufferStride() == 640 * 4; },
                                 std::chrono::seconds(10)));
        QCOMPARE(host->contentSize(), (Size{320, 200}));
        const std::uint32_t *pixels = shared->lastBuffer();
        const int stride = shared->lastBufferStride() / 4;
        QCOMPARE(pixels[70 * stride + 190], 0xffff8000u); // the band: 100 × 40 logical, 200 × 80 px
        QCOMPARE(pixels[90 * stride + 190], 0xff2060c0u);
    }
}

// weston draws no frames (no xdg-decoration): the window's decorations are the app's; maximized
// at its request it takes the output's width (and says so), restored it is its size again.
void TestAtramentWayland::clientDecorationsOnWeston()
{
    if (QStandardPaths::findExecutable(u"weston"_s).isEmpty())
        QSKIP("no weston on PATH (nix shell nixpkgs#weston)");
    HeadlessWeston compositor;
    QVERIFY2(compositor.start(), compositor.process.readAll().constData());
    auto shared =
            std::shared_ptr<WaylandPlatform>(WaylandPlatform::connect(compositor.socket.toLocal8Bit().constData()));
    QVERIFY(shared);
    std::unique_ptr<PlatformWindow> host = shared->openWindow({u"Ramka", {320, 200}});
    App app{shared, loadFonts()};
    Entity<Probe> probe = app.newEntity<Probe>();
    Window &window = app.openWindow(*host, probe);
    QVERIFY(shared->runUntil([&] { return shared->framesPresented() > 0; }, std::chrono::seconds(10)));
    QCOMPARE(host->decorations(), PlatformWindow::Decorations::Client);
    QVERIFY(!host->isMaximized());
    host->setMaximized(true);
    QVERIFY(shared->runUntil([&] { return host->isMaximized() && host->contentSize().width == 1200; },
                             std::chrono::seconds(10)));
    QCOMPARE(window.viewportSize().width, 1200.0f);
    host->setMaximized(false);
    QVERIFY(shared->runUntil([&] { return !host->isMaximized() && host->contentSize() == Size{320, 200}; },
                             std::chrono::seconds(10)));
    app.closeWindow(window);
}

// The gallery as its own program with no Qt library: on the compositor it draws its first frame and
// quits; none of its libraries is Qt's.
void TestAtramentWayland::galleryWithoutQt()
{
#ifndef ATRAMENT_GALLERY_WAYLAND
    QSKIP("no atrament-gallery-wayland in this build");
#else
    const QString gallery = QStringLiteral(ATRAMENT_GALLERY_WAYLAND);
    if (const QString ldd = QStandardPaths::findExecutable(u"ldd"_s); !ldd.isEmpty()) {
        QProcess libs;
        libs.start(ldd, {gallery});
        QVERIFY(libs.waitForFinished(30000));
        const QString linked = QString::fromLocal8Bit(libs.readAllStandardOutput());
        QVERIFY2(linked.contains(u"libwayland-client"_s), qPrintable(linked));
        QVERIFY2(!linked.contains(u"libQt"_s), qPrintable(linked));
    }
    if (QStandardPaths::findExecutable(u"weston"_s).isEmpty())
        QSKIP("no weston on PATH (nix shell nixpkgs#weston)");
    HeadlessWeston compositor;
    QVERIFY(compositor.start());
    for (const char *section : {"0", "1", "2", "3"}) {
        QProcess run;
        QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
        env.insert(u"WAYLAND_DISPLAY"_s, compositor.socket);
        run.setProcessEnvironment(env);
        run.setProcessChannelMode(QProcess::MergedChannels);
        run.start(gallery, {u"--section"_s, QString::fromLatin1(section), u"--quit-after-frames"_s, u"1"_s});
        QVERIFY(run.waitForFinished(30000));
        QVERIFY2(run.exitStatus() == QProcess::NormalExit && run.exitCode() == 0, run.readAll().constData());
    }
#endif
}

QTEST_GUILESS_MAIN(TestAtramentWayland)
#include "tst_atrament_wayland.moc"
