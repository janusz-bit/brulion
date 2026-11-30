// The Linux desktop's input as Atrament takes it (src/atrament/freedesktop/xkbinput.h), shared by
// the Wayland and X11 platforms, without a display: xkb keysyms as the Qt host's Keystrokes, evdev's
// button codes, wheel axes, clicks counted, a frame's pixels as ARGB8888, UTF-8 both ways, and the
// router's pointer, touch and keyboard (a real "pl" keymap, repeat).
#include "freedesktop/xkbinput.h"

#include <xkbcommon/xkbcommon-keysyms.h>

#include <QtTest>

#include <functional>
#include <map>
#include <vector>

#include <linux/input-event-codes.h>

using namespace brulion::atrament;
using namespace brulion::atrament::freedesktop;
using namespace Qt::StringLiterals;

namespace {

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

} // namespace

class TestAtramentXkbInput : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void keystrokes_data();
    void keystrokes();
    void buttons();
    void wheel();
    void clickCounts();
    void pixelsIntoShm();
    void utf_data();
    void utf();
    void pointerRouted();
    void touchRouted();
    void keyboardRouted();
    void keyRepeats();
};

void TestAtramentXkbInput::keystrokes_data()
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

void TestAtramentXkbInput::keystrokes()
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

void TestAtramentXkbInput::buttons()
{
    QCOMPARE(buttonFromCode(BTN_LEFT), MouseButton::Left);
    QCOMPARE(buttonFromCode(BTN_RIGHT), MouseButton::Right);
    QCOMPARE(buttonFromCode(BTN_MIDDLE), MouseButton::Middle);
    QCOMPARE(buttonFromCode(BTN_SIDE), MouseButton::Back);
    QCOMPARE(buttonFromCode(BTN_EXTRA), MouseButton::Forward);
    QVERIFY(!buttonFromCode(BTN_TASK));
    QVERIFY(!buttonFromCode(0));
}

void TestAtramentXkbInput::wheel()
{
    // Vertical (axis 0) and horizontal (axis 1) in surface px; positive: towards the end.
    QCOMPARE(wheelDelta(0, 15.0), (Point{0, 15}));
    QCOMPARE(wheelDelta(1, -30.0), (Point{-30, 0}));
    QCOMPARE(wheelDelta(7, 10.0), (Point{0, 0}));
}

void TestAtramentXkbInput::clickCounts()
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

void TestAtramentXkbInput::pixelsIntoShm()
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
void TestAtramentXkbInput::touchRouted()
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

void TestAtramentXkbInput::pointerRouted()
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

void TestAtramentXkbInput::keyboardRouted()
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

void TestAtramentXkbInput::keyRepeats()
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

void TestAtramentXkbInput::utf_data()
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

void TestAtramentXkbInput::utf()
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

QTEST_GUILESS_MAIN(TestAtramentXkbInput)
#include "tst_atrament_xkbinput.moc"
