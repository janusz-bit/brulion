// Atrament's Wayland platform on a compositor with a seat (docs/ATRAMENT.md "M4: Wayland in full"):
// a headless sway and a virtual seat (headlesssway.h) — the pointer's clicks reach the element
// under them, the keyboard types through the compositor's keymap (the Polish layout: AltGr+a is
// ą), shortcuts reach the field. Skipped without `sway` on PATH (nix shell nixpkgs#sway).
#include "ui/atrament.h"
#include "wayland/waylandplatform.h"

#include "cursor-shape-v1-client-protocol.h"
#include "headlesssway.h"
#include "testfonts.h"

#include "../freedesktop/dragtest.h"

#include <QtTest>

#include <linux/input-event-codes.h>
#include <sys/prctl.h>

#include <csignal>

using namespace brulion::atrament;
using namespace brulion::atrament::wayland;
using namespace brulion::atrament::wayland::test;
using namespace brulion::atrament::test;
using namespace Qt::StringLiterals;

namespace {

QString q(std::u16string_view s)
{
    return QString::fromUtf16(s.data(), qsizetype(s.size()));
}

// A band that counts its clicks, a search field under it, a box without a cursor under that.
struct View {
    Entity<TextInput> search;
    int clicks = 0;
    bool searching = true; // the field shown

    explicit View(Context<View> &cx)
        : search(cx.newEntity<TextInput>(
                  TextInputOptions{u"Szukaj…", false, InputHandler::Purpose::Text, {}, u"Szukaj"}))
    { }

    AnyElement render(Window &, Context<View> &cx)
    {
        return div()
                .sizeFull()
                .flexCol()
                .p(10)
                .gap(10)
                .textSize(16)
                .bg(rgb(0xffffff))
                .child(div().id(u"band")
                               .w(100)
                               .h(40)
                               .bg(rgb(0xff8000))
                               .cursorPointer()
                               .onClick(cx.listener([](View &v, const ClickEvent &, Window &, Context<View> &c) {
                                   ++v.clicks;
                                   c.notify();
                               })))
                .child(div().h(30).when(searching, [&](Div &&d) -> Div && { return std::move(d).child(search); }))
                .child(div().id(u"hidden").w(100).h(40).cursor(CursorStyle::None));
    }
};

constexpr auto kWait = std::chrono::seconds(10);

// sway, the platform on it, the view in a window filling the output, and the seat.
struct Fixture {
    HeadlessSway sway;
    std::shared_ptr<WaylandPlatform> platform;
    std::unique_ptr<App> app;
    std::unique_ptr<PlatformWindow> host;
    Entity<View> view;
    Window *window = nullptr;
    std::unique_ptr<VirtualSeat> seat;

    // The output's scale (1.5: a window of 800 × 600 logical px on its 1200 × 900).
    // `ownInputMethod`: the seat's input method is the test bed's (false: none, or another's).
    bool start(double scale = 1, bool ownInputMethod = true)
    {
        if (!sway.start(1200, 900, scale))
            return false;
        platform = std::shared_ptr<WaylandPlatform>(WaylandPlatform::connect(sway.socket().constData()));
        if (!platform)
            return false;
        app = std::make_unique<App>(platform, loadFonts());
        view = app->newEntity<View>();
        host = platform->openWindow({u"Atrament — sway", {400, 300}});
        window = &app->openWindow(*host, view);
        seat = std::make_unique<VirtualSeat>(sway.socket(), 1200, 900, ownInputMethod);
        // Mapped: the compositor's size (the whole output), drawn, the keyboard's focus.
        return seat->ok()
               && platform->runUntil(
                       [&] {
                           return host->contentSize() == Size{float(1200 / scale), float(900 / scale)}
                                  && platform->framesPresented() > 0 && host->isActive();
                       },
                       kWait);
    }
    ~Fixture()
    {
        seat.reset();
        // The view's handle into the app goes first, the app's window before the platform's.
        view = {};
        app.reset();
        host.reset();
        platform.reset();
    }
    const View &read() { return view.read(*app); }
    const TextInput &search() { return read().search.read(*app); }
    bool until(const std::function<bool()> &done) { return platform->runUntil(done, kWait); }
    // Another client (wl-copy, wl-paste) run to its end while the platform's loop serves the
    // compositor; its output.
    QString otherClient(const QString &program, const QStringList &arguments)
    {
        QProcess p;
        QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
        env.insert(u"WAYLAND_DISPLAY"_s, QString::fromLocal8Bit(sway.socket()));
        p.setProcessEnvironment(env);
        p.start(QStandardPaths::findExecutable(program), arguments);
        if (!p.waitForStarted() || !until([&] { return p.waitForFinished(10); }))
            return u"(%1 did not finish)"_s.arg(program);
        return QString::fromUtf8(p.readAllStandardOutput());
    }
    // Typed on the Polish layout: AltGr with a letter is its Polish one (ż, ó, ł, ć, ę, ś, ą, ź, ń).
    void typePolish(std::initializer_list<std::pair<bool, std::uint32_t>> keys)
    {
        for (const auto &[altGr, key] : keys)
            altGr ? seat->chord(KEY_RIGHTALT, key) : seat->tap(key);
    }
};

// Another client on the same sway (its own connection, platform and app) with the same view.
struct OtherClient {
    std::shared_ptr<WaylandPlatform> platform;
    std::unique_ptr<App> app;
    std::unique_ptr<PlatformWindow> host;
    Entity<View> view;

    bool open(const QByteArray &socket)
    {
        platform = std::shared_ptr<WaylandPlatform>(WaylandPlatform::connect(socket.constData()));
        if (!platform)
            return false;
        app = std::make_unique<App>(platform, loadFonts());
        view = app->newEntity<View>();
        host = platform->openWindow({u"Atrament — drugi klient"_s.toStdU16String(), {400, 300}});
        app->openWindow(*host, view);
        return true;
    }
    ~OtherClient()
    {
        view = {};
        app.reset();
        host.reset();
        platform.reset();
    }
};

// One round of a platform's loop (at most 10 ms).
void oneRound(WaylandPlatform &p)
{
    int rounds = 0;
    p.runUntil([&] { return rounds++ > 0; }, std::chrono::milliseconds(10));
}

} // namespace

class TestAtramentWaylandSway : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void init()
    {
        if (!HeadlessSway::available())
            QSKIP("no sway on PATH (nix shell nixpkgs#sway)");
    }
    void clicksReachTheElement();
    void typingThroughTheKeymap();
    void cursorFollowsTheElement();
    void appIdNamesTheWindow();
    void fractionalScale();
    void scaleChangesWhileShown();
    void copyAndPaste();
    void primarySelection();
    void dragAndDropBetweenClients();
    void dragAndDropWithinTheWindow();
    void dropRefused();
    void inputMethodComposesPolish();
    void fcitx5ComposesPolish();
    void serverDecorationsAndADraggedFrame();
};

void TestAtramentWaylandSway::clicksReachTheElement()
{
    Fixture f;
    QVERIFY2(f.start(), f.sway.log().constData());
    f.seat->click({50, 30}); // on the band (10, 10, 100 × 40)
    QVERIFY(f.until([&] { return f.read().clicks == 1; }));
    QCOMPARE(f.host->mousePosition(), (Point{50, 30}));
    f.seat->click({300, 30}); // beside it
    f.seat->click({60, 20});
    QVERIFY(f.until([&] { return f.read().clicks == 2; }));
    QCOMPARE(f.read().clicks, 2);
}

void TestAtramentWaylandSway::typingThroughTheKeymap()
{
    Fixture f;
    QVERIFY2(f.start(), f.sway.log().constData());
    if (!f.seat->setLayout("pl"))
        QSKIP("no XKB data to compile the Polish layout from (xkeyboard-config)");
    f.seat->click({200, 75}); // into the field (10, 60, 1180 × 30); the keys right after it
    f.seat->tap(KEY_Z);
    f.seat->chord(KEY_RIGHTALT, KEY_A); // AltGr+a: ą
    f.seat->chord(KEY_LEFTSHIFT, KEY_L);
    QVERIFY2(f.until([&] { return f.search().text() == u"ząL"; }), qPrintable(q(f.search().text())));
    // A shortcut, not text: Ctrl+A selects it all, Backspace removes it.
    f.seat->chord(KEY_LEFTCTRL, KEY_A);
    f.seat->tap(KEY_BACKSPACE);
    QVERIFY2(f.until([&] { return f.search().text().empty(); }), qPrintable(q(f.search().text())));
}

// The cursor's shape by name (cursor-shape-v1): the band's pointing hand, the field's I-beam, none
// over the box under it, the arrow elsewhere — set as the pointer moves over them.
void TestAtramentWaylandSway::cursorFollowsTheElement()
{
    Fixture f;
    QVERIFY2(f.start(), f.sway.log().constData());
    QVERIFY(f.platform->hasCursorShapes());
    const auto shown = [&](std::uint32_t shape) { return f.until([&] { return f.platform->cursorShape() == shape; }); };
    f.seat->moveTo({50, 30});
    QVERIFY(shown(WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_POINTER));
    f.seat->moveTo({200, 75});
    QVERIFY(shown(WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_TEXT));
    f.seat->moveTo({50, 120}); // (10, 100, 100 × 40): no cursor
    QVERIFY(shown(0));
    f.seat->moveTo({600, 500});
    QVERIFY(shown(WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_DEFAULT));
}

// A window's app id (WindowOptions::appId) is its xdg_toplevel's — what the compositor matches with
// a .desktop file —; none given: the platform's default (the fixture's window, "brulion-atrament").
void TestAtramentWaylandSway::appIdNamesTheWindow()
{
    Fixture f;
    QVERIFY2(f.start(), f.sway.log().constData());
    QVERIFY(f.until([&] { return f.sway.windowRect(u"brulion-atrament"_s).has_value(); }));
    std::unique_ptr<PlatformWindow> named =
            f.platform->openWindow({u"Brulion — próba", {300, 200}, "io.github.januszbit.brulion.test"});
    // The app — with its window over `named` — goes before `named` does, as the fixture's own
    // window goes before its platform's (a Window outliving its platform window writes into it).
    const auto appFirst = qScopeGuard([&f] {
        f.view = {};
        f.app.reset();
    });
    // (Shown once it has a frame: the same view drawn into it.)
    f.app->openWindow(*named, f.app->newEntity<View>());
    QVERIFY(f.until([&] { return f.sway.windowRect(u"io.github.januszbit.brulion.test"_s).has_value(); }));
}

// An output at 1.5 (wp_fractional_scale_v1): the window is 800 × 600 logical px drawn into a
// buffer of 1200 × 900 shown through a viewport — the band at 1.5 × its place and size — and the
// pointer's surface coordinates are logical: a click on the band is its own.
void TestAtramentWaylandSway::fractionalScale()
{
    Fixture f;
    QVERIFY2(f.start(1.5), f.sway.log().constData());
    QVERIFY(f.until([&] { return f.host->scaleFactor() == 1.5f && f.platform->lastBufferStride() == 1200 * 4; }));
    QCOMPARE(f.host->contentSize(), (Size{800, 600}));
    const std::uint32_t *pixels = f.platform->lastBuffer();
    const int stride = f.platform->lastBufferStride() / 4;
    QCOMPARE(pixels[20 * stride + 20], 0xffff8000u);  // the band: (10, 10, 100 × 40) → (15, 15, 150 × 60)
    QCOMPARE(pixels[20 * stride + 170], 0xffffffffu); // beside it
    QCOMPARE(pixels[70 * stride + 160], 0xffff8000u);
    // On the screen too (the viewport): the band at 1.5 × its place and size, whatever the buffer.
    const QImage screen = f.seat->screenshot();
    QCOMPARE(screen.size(), QSize(1200, 900));
    QCOMPARE(screen.pixel(20, 20) & 0xffffff, 0xff8000u);
    QCOMPARE(screen.pixel(160, 70) & 0xffffff, 0xff8000u);
    QCOMPARE(screen.pixel(170, 20) & 0xffffff, 0xffffffu);
    QCOMPARE(screen.pixel(160, 80) & 0xffffff, 0xffffffu);
    f.seat->click({150, 60}); // output px: logical (100, 40), on the band
    QVERIFY(f.until([&] { return f.read().clicks == 1; }));
    QCOMPARE(f.host->mousePosition(), (Point{100, 40}));
}

// The output's scale changed while the window is shown (1.5 → 2): it is drawn again at the new
// one, a 600 × 450 window in a 1200 × 900 buffer, the band twice its size on the screen.
void TestAtramentWaylandSway::scaleChangesWhileShown()
{
    Fixture f;
    QVERIFY2(f.start(1.5), f.sway.log().constData());
    QVERIFY(f.until([&] { return f.host->scaleFactor() == 1.5f; }));
    QVERIFY(f.sway.command(u"output HEADLESS-1 scale 2"_s));
    QVERIFY(f.until([&] { return f.host->scaleFactor() == 2 && f.host->contentSize() == Size{600, 450}; }));
    QVERIFY(f.until([&] {
        const QImage screen = f.seat->screenshot();
        return (screen.pixel(210, 90) & 0xffffff) == 0xff8000u && (screen.pixel(230, 90) & 0xffffff) == 0xffffffu;
    }));
    QCOMPARE(f.platform->lastBufferStride(), 1200 * 4);
}

// The clipboard is the seat's selection: what the field copies another client pastes (wl-paste),
// and what another client copies (wl-copy) the field pastes — Polish letters both ways.
void TestAtramentWaylandSway::copyAndPaste()
{
    if (QStandardPaths::findExecutable(u"wl-copy"_s).isEmpty())
        QSKIP("no wl-copy on PATH (nix shell nixpkgs#wl-clipboard)");
    Fixture f;
    QVERIFY2(f.start(), f.sway.log().constData());
    if (!f.seat->setLayout("pl"))
        QSKIP("no XKB data to compile the Polish layout from (xkeyboard-config)");
    f.seat->click({200, 75});
    QVERIFY(f.until([&] { return f.search().focusHandle().isFocused(*f.window); }));
    f.typePolish({{false, KEY_Z}, {false, KEY_A}, {true, KEY_Z}, {true, KEY_O}, {true, KEY_L}, {true, KEY_C}});
    QVERIFY2(f.until([&] { return f.search().text() == u"zażółć"; }), qPrintable(q(f.search().text())));
    f.seat->chord(KEY_LEFTCTRL, KEY_A);
    f.seat->chord(KEY_LEFTCTRL, KEY_C);
    QVERIFY(f.until([&] { return f.platform->readClipboard() == u"zażółć"; })); // (copied: ours)
    QCOMPARE(f.otherClient(u"wl-paste"_s, {u"--no-newline"_s}), u"zażółć"_s);
    f.otherClient(u"wl-copy"_s, {u"gęślą jaźń"_s});
    f.seat->chord(KEY_LEFTCTRL, KEY_A);
    f.seat->chord(KEY_LEFTCTRL, KEY_V);
    QVERIFY2(f.until([&] { return f.search().text() == u"gęślą jaźń"; }), qPrintable(q(f.search().text())));
}

// The primary selection is the seat's too (primary-selection-unstable-v1): what this process
// writes another client reads with wl-paste --primary, what another writes it reads — apart from
// the clipboard.
void TestAtramentWaylandSway::primarySelection()
{
    if (QStandardPaths::findExecutable(u"wl-copy"_s).isEmpty())
        QSKIP("no wl-copy on PATH (nix shell nixpkgs#wl-clipboard)");
    Fixture f;
    QVERIFY2(f.start(), f.sway.log().constData());
    f.seat->click({200, 75}); // (a serial: the compositor sets a selection only for a client just used)
    QVERIFY(f.until([&] { return f.search().focusHandle().isFocused(*f.window); }));
    f.platform->writeClipboard(u"schowek");
    f.platform->writePrimarySelection(u"zaznaczone: żółć");
    QCOMPARE(f.platform->readPrimarySelection(), (std::optional<std::u16string>{u"zaznaczone: żółć"}));
    QCOMPARE(f.otherClient(u"wl-paste"_s, {u"--primary"_s, u"--no-newline"_s}), u"zaznaczone: żółć"_s);
    QCOMPARE(f.otherClient(u"wl-paste"_s, {u"--no-newline"_s}), u"schowek"_s);
    f.otherClient(u"wl-copy"_s, {u"--primary"_s, u"gęślą jaźń"_s});
    QVERIFY(f.until([&] { return f.platform->readPrimarySelection() == u"gęślą jaźń"; }));
    QCOMPARE(f.platform->readClipboard(), (std::optional<std::u16string>{u"schowek"}));
}

// A drag between two clients (two platforms on one sway, side by side): started by a press in
// the first window, offered as text and a file; over its own window first (refused there), then
// over the other's — the types and the source's actions at the enter, the point as it moves — and
// dropped there: the text and the file read through the pipes, the action the other chose.
void TestAtramentWaylandSway::dragAndDropBetweenClients()
{
    Fixture f;
    QVERIFY2(f.start(), f.sway.log().constData());
    OtherClient other;
    QVERIFY(other.open(f.sway.socket()));
    const auto both = [&](const std::function<bool()> &done) {
        QElapsedTimer t;
        t.start();
        while (!done()) {
            if (t.elapsed() > 10000)
                return false;
            oneRound(*f.platform);
            oneRound(*other.platform);
        }
        return true;
    };
    // Tiled: each half the output.
    QVERIFY(both([&] {
        return f.host->contentSize() == Size{600, 900} && other.host->contentSize() == Size{600, 900}
               && other.platform->framesPresented() > 0;
    }));
    // (The drop's data comes through its pipes, not after the timeout: none within the test.)
    other.platform->setDropTimeout(std::chrono::minutes(1));
    DragLog ours;
    DragLog theirs;
    ours.answer = DropAction::None;
    logDrags(*f.host, ours);
    logDrags(*other.host, theirs);
    const DropActions copyOrMove = dropActions({DropAction::Copy, DropAction::Move});
    QVERIFY(!f.host->startDrag(draggedPolish(), copyOrMove)); // (no button down)

    f.seat->moveTo({300, 450});
    f.seat->button(0x110, true);
    QVERIFY(both([&] { return f.platform->buttonsDown() == 1; }));
    const int fds = openFds();
    QVERIFY(f.host->startDrag(draggedPolish(), copyOrMove));
    QVERIFY(both([&] { return ours.entered == 1; })); // (the drag starts over its own window)
    f.seat->moveTo({900, 450});
    QVERIFY(both([&] { return theirs.entered == 1 && ours.left == 1; }));
    QCOMPARE(qtList(theirs.offer.mimeTypes), (QStringList{u"text/plain;charset=utf-8"_s, u"UTF8_STRING"_s,
                                                      u"text/plain"_s, u"text/uri-list"_s}));
    QCOMPARE(theirs.offer.allowed, copyOrMove);
    QCOMPARE(theirs.at, (Point{300, 450}));
    // Back over its own window, and over the other's again.
    f.seat->moveTo({300, 300});
    QVERIFY(both([&] { return ours.entered == 2 && theirs.left == 1; }));
    f.seat->moveTo({900, 450});
    QVERIFY(both([&] { return theirs.entered == 2 && ours.left == 2; }));
    f.seat->moveTo({950, 500});
    QVERIFY(both([&] {
        return theirs.moved >= 1 && theirs.at == Point{350, 500}
               && other.platform->dropActionNow() == DropAction::Copy;
    }));
    f.seat->button(0x110, false);
    QVERIFY2(both([&] { return theirs.dropped == 1; }),
             qPrintable(u"theirs: entered %1 left %2 dropped %3; ours: entered %4 left %5; ended %6"_s
                                .arg(theirs.entered)
                                .arg(theirs.left)
                                .arg(theirs.dropped)
                                .arg(ours.entered)
                                .arg(ours.left)
                                .arg(ours.ended)));
    QCOMPARE(theirs.action, DropAction::Copy);
    QCOMPARE(theirs.at, (Point{350, 500}));
    QCOMPARE(theirs.data.texts.size(), std::size_t(2));
    QCOMPARE(QString::fromStdString(theirs.data.texts[0].first), u"text/plain"_s);
    QCOMPARE(q(theirs.data.texts[0].second), u"przeciągnięty tekst: żółć"_s);
    QCOMPARE(qtList(theirs.data.files), QStringList{u"/tmp/zażółć gęślą.txt"_s});
    QCOMPARE(ours.dropped, 0);
    // The source told the action, then ended.
    QVERIFY(both([&] { return ours.ended == 1; }));
    QCOMPARE(ours.endedWith, DropAction::Copy);
    QCOMPARE(openFds(), fds); // (the drop's pipes closed)
}

// A drop the element does not take: no finish, so the drag ends with no action — the source keeps
// what it dragged (after one it took, which ended with move).
void TestAtramentWaylandSway::dropRefused()
{
    Fixture f;
    QVERIFY2(f.start(), f.sway.log().constData());
    DragLog log;
    log.answer = DropAction::Move;
    logDrags(*f.host, log);
    const auto dragOnce = [&](float y) {
        f.seat->moveTo({300, 450});
        f.seat->button(0x110, true);
        QVERIFY(f.until([&] { return f.platform->buttonsDown() == 1; }));
        QVERIFY(f.host->startDrag(draggedPolish(), dropActions({DropAction::Move})));
        f.seat->moveTo({700, y});
        // (Released once the compositor matched the answer: the seat is another client, its
        // release could come first and drop with no action.)
        QVERIFY(f.until([&] {
            return log.at == Point{700, y} && f.platform->dropActionNow() == DropAction::Move;
        }));
        const int dropped = log.dropped;
        f.seat->button(0x110, false);
        QVERIFY(f.until([&] { return log.dropped == dropped + 1 && log.ended == dropped + 1; }));
    };
    dragOnce(200);
    QCOMPARE(log.endedWith, DropAction::Move);
    log.take = false;
    dragOnce(210);
    QCOMPARE(log.endedWith, DropAction::None);
}

// A drag dropped in the window it started from: its own data as it is (no pipes to itself).
void TestAtramentWaylandSway::dragAndDropWithinTheWindow()
{
    Fixture f;
    QVERIFY2(f.start(), f.sway.log().constData());
    DragLog log;
    log.answer = DropAction::Move;
    logDrags(*f.host, log);
    f.seat->moveTo({300, 450});
    f.seat->button(0x110, true);
    QVERIFY(f.until([&] { return f.platform->buttonsDown() == 1; }));
    QVERIFY(f.host->startDrag(draggedPolish(), dropActions({DropAction::Move})));
    QVERIFY(f.until([&] { return log.entered == 1; }));
    QCOMPARE(log.offer.allowed, DropActions(DropAction::Move));
    f.seat->moveTo({700, 200});
    QVERIFY(f.until([&] {
        return log.at == Point{700, 200} && f.platform->dropActionNow() == DropAction::Move;
    }));
    f.seat->button(0x110, false);
    QVERIFY(f.until([&] { return log.dropped == 1; }));
    QCOMPARE(log.action, DropAction::Move);
    QCOMPARE(q(log.data.texts[0].second), u"przeciągnięty tekst: żółć"_s);
    QCOMPARE(qtList(log.data.files), QStringList{u"/tmp/zażółć gęślą.txt"_s});
    QVERIFY(f.until([&] { return log.ended == 1; }));
    QCOMPARE(log.endedWith, DropAction::Move);
}

// An input method (the test bed's, input-method-v2, as fcitx5 is one) composing in the field
// through text-input-v3: enabled once the field has the focus, told the surrounding text; its
// preedit shown marked, then committed; an autocorrection deleting a letter before the caret and
// committing another; disabled once nothing takes text.
void TestAtramentWaylandSway::inputMethodComposesPolish()
{
    Fixture f;
    QVERIFY2(f.start(), f.sway.log().constData());
    const auto im = [&](const std::function<bool()> &done) {
        return f.until([&] {
            f.seat->sync();
            return done();
        });
    };
    f.seat->click({200, 75});
    QVERIFY(im([&] { return f.seat->imActive(); }));
    QVERIFY(f.platform->inputMethodEnabled());
    QCOMPARE(f.seat->surroundingText(), QString());
    // The preedit: shown in the field, marked, the caret after its first letter.
    // (Each step waits for the field's reply — its state, a done for the input method — as an input
    // method does before its next commit: a commit naming an older done is the compositor's to drop.)
    const int before = f.seat->imDone();
    f.seat->preedit(u"żó"_s, 2, 2);
    f.seat->commitIm();
    QVERIFY2(im([&] { return f.search().text() == u"żó" && f.seat->imDone() > before; }),
             qPrintable(q(f.search().text())));
    QCOMPARE(f.search().markedRange(), (std::optional<Range>{Range{0, 2}}));
    // Committed (longer than the preedit was): the text once, nothing marked, the input method
    // told where the caret is (bytes).
    f.seat->commitString(u"żółw"_s);
    f.seat->commitIm();
    QVERIFY2(im([&] { return f.seat->surroundingText() == u"żółw"; }), qPrintable(f.seat->surroundingText()));
    QCOMPARE(f.search().text(), u"żółw");
    QVERIFY(!f.search().markedRange());
    QCOMPARE(f.seat->surroundingCursor(), 7);
    // An autocorrection: the "w" before the caret replaced.
    f.seat->deleteSurrounding(1, 0);
    f.seat->commitString(u"ć"_s);
    f.seat->commitIm();
    QVERIFY2(im([&] { return f.seat->surroundingText() == u"żółć"; }), qPrintable(f.seat->surroundingText()));
    QCOMPARE(f.search().text(), u"żółć");
    // Nothing takes text (the field gone): disabled.
    f.view.update(*f.app, [](View &v, Context<View> &c) {
        v.searching = false;
        c.notify();
    });
    QVERIFY(im([&] { return !f.seat->imActive(); }));
    QVERIFY(!f.platform->inputMethodEnabled());
}

// fcitx5 as the seat's input method (its keyboard engine, the Polish layout): it takes the
// keyboard (input-method-v2's grab) and composes, and what it commits reaches the field through
// text-input-v3 — Compose, ".", "z" is "ż", which the platform's own keyboard does not compose
// (no xkb compose table): only fcitx5 makes it. Skipped without fcitx5 on PATH.
void TestAtramentWaylandSway::fcitx5ComposesPolish()
{
    const QString fcitx5 = QStandardPaths::findExecutable(u"fcitx5"_s);
    if (fcitx5.isEmpty())
        QSKIP("no fcitx5 on PATH (nix shell nixpkgs#fcitx5)");
    Fixture f;
    QVERIFY2(f.start(1, false), f.sway.log().constData());
    QTemporaryDir config;
    QDir(config.path()).mkpath(u"fcitx5"_s);
    QFile profile(config.filePath(u"fcitx5/profile"_s));
    QVERIFY(profile.open(QIODevice::WriteOnly));
    profile.write("[Groups/0]\nName=Default\nDefault Layout=pl\nDefaultIM=keyboard-pl\n\n"
                  "[Groups/0/Items/0]\nName=keyboard-pl\nLayout=\n\n[GroupOrder]\n0=Default\n");
    profile.close();
    QProcess im;
    QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
    env.insert(u"WAYLAND_DISPLAY"_s, QString::fromLocal8Bit(f.sway.socket()));
    env.insert(u"XDG_CONFIG_HOME"_s, config.path());
    env.remove(u"DISPLAY"_s);
    im.setProcessEnvironment(env);
    im.setProcessChannelMode(QProcess::MergedChannels);
    im.setChildProcessModifier([] { prctl(PR_SET_PDEATHSIG, SIGTERM); });
    im.start(fcitx5, {u"--replace"_s, u"--verbose=*=5"_s});
    QVERIFY(im.waitForStarted());
    QVERIFY(f.seat->setLayout("pl", "compose:ralt"));
    f.seat->click({200, 75});
    QVERIFY(f.until([&] { return f.platform->inputMethodEnabled(); }));
    // (fcitx5 binding its input method to the seat: the loop serving the compositor meanwhile.)
    f.platform->runUntil([] { return false; }, std::chrono::milliseconds(1500));
    f.typePolish({{false, KEY_RIGHTALT}, {false, KEY_DOT}, {false, KEY_Z}});
    // (The sequence is fcitx5's preedit on the way, "·" then "." — too brief to sample reliably;
    // the test bed's own input method checks preedits.) "ż" committed, nothing left marked.
    const bool composed = f.until([&] { return f.search().text() == u"ż" && !f.search().markedRange(); });
    im.terminate();
    im.waitForFinished(3000);
    if (!composed)
        qWarning().noquote() << "fcitx5:" << QString::fromLocal8Bit(im.readAll());
    QVERIFY2(composed, qPrintable(q(f.search().text())));
}

// sway draws frames (xdg-decoration: server-side, the window's decorations Server). A client-side
// title bar's drag is the system's: a press on the window, startMove, the pointer moved and let go
// moves the floating window as far; startResize from its bottom right corner makes it as much
// larger.
void TestAtramentWaylandSway::serverDecorationsAndADraggedFrame()
{
    Fixture f;
    QVERIFY2(f.start(), f.sway.log().constData());
    QCOMPARE(f.host->decorations(), PlatformWindow::Decorations::Server);
    QVERIFY(f.sway.command(
            u"[app_id=\"brulion-atrament\"] floating enable, resize set 400 300, move position 100 100"_s));
    QVERIFY(f.until([&] { return f.host->contentSize() == Size{400, 300}; }));
    const auto pressed = [&](QPointF at) {
        f.seat->moveTo(at);
        f.seat->button(BTN_LEFT, true);
        f.platform->runUntil([] { return false; }, std::chrono::milliseconds(100)); // (the press read)
    };
    pressed({300, 120});
    f.host->startMove();
    f.platform->runUntil([] { return false; }, std::chrono::milliseconds(50));
    f.seat->moveTo({420, 170});
    f.seat->button(BTN_LEFT, false);
    QVERIFY(f.until([&] { return f.sway.windowRect() == QRect(220, 150, 400, 300); }));
    pressed({615, 445});
    f.host->startResize(PlatformWindow::ResizeEdge::BottomRight);
    f.platform->runUntil([] { return false; }, std::chrono::milliseconds(50));
    f.seat->moveTo({665, 485});
    f.seat->button(BTN_LEFT, false);
    QVERIFY2(f.until([&] { return f.host->contentSize() == Size{450, 340}; }),
             qPrintable(u"%1×%2"_s.arg(f.host->contentSize().width).arg(f.host->contentSize().height)));
}

QTEST_GUILESS_MAIN(TestAtramentWaylandSway)
#include "tst_atrament_wayland_sway.moc"
