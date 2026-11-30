// Atrament on X11 without Qt (src/atrament/x11; docs/ATRAMENT.md "M4: X11"): the pure parts — X's
// buttons as evdev's, the wheel's buttons, the cursor theme's names, Xft.dpi as the scale — and,
// where `Xvfb` is on PATH, a virtual X server: a window maps and its frames are what the server
// shows (its pixels read back), the input of XTEST (as a person's: the server's own devices) reaches
// the element under it and the focused field, the cursor follows the element, a close from the
// window manager's protocol closes it, and the gallery runs with no Qt library.
#include "freedesktop/xkbinput.h"
#include "ui/atrament.h"
#include "x11/x11input.h"
#include "x11/x11platform.h"
#include "x11/xdndmessages.h"

#include "../freedesktop/dragtest.h"

#include "../freedesktop/testbus.h"

#include <xcb/xcb.h>
#include <xcb/xtest.h>

#if defined(ATRAMENT_DBUS)
#include <dbus/dbus.h>
#endif

#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QProcess>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QScopeGuard>
#include <QtTest>

#include <sys/prctl.h>

#include <algorithm>
#include <array>
#include <atomic>
#include <csignal>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <mutex>
#include <memory>
#include <optional>
#include <thread>

#include <linux/input-event-codes.h>

using namespace brulion::atrament;
using namespace brulion::atrament::x11;
using namespace brulion::atrament::test;
using namespace Qt::StringLiterals;

namespace {

QString q(std::u16string_view s)
{
    return QString::fromUtf16(s.data(), qsizetype(s.size()));
}

std::shared_ptr<FontCollection> loadFonts()
{
    static std::shared_ptr<FontCollection> fonts = [] {
        auto f = std::make_shared<FontCollection>();
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Regular.ttf");
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

// A band that counts its clicks (a pointing hand over it), a search field under it.
struct View {
    Entity<TextInput> search;
    int clicks = 0;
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
                .bg(rgb(0x2060c0))
                .child(div().id(u"band")
                               .w(100)
                               .h(40)
                               .bg(rgb(0xff8000))
                               .cursorPointer()
                               .onClick(cx.listener([](View &v, const ClickEvent &, Window &, Context<View> &c) {
                                   ++v.clicks;
                                   c.notify();
                               })))
                .child(div().h(30).bg(rgb(0xffffff)).child(search));
    }
};

// A virtual X server on a display of its own (gone with the test, however it ends).
struct Xvfb {
    QProcess process;
    QByteArray display;
    static bool available() { return !QStandardPaths::findExecutable(u"Xvfb"_s).isEmpty(); }
    bool start()
    {
        int n = 90 + int(QCoreApplication::applicationPid() % 400);
        while (QFileInfo::exists(u"/tmp/.X%1-lock"_s.arg(n)) || QFileInfo::exists(u"/tmp/.X11-unix/X%1"_s.arg(n)))
            ++n;
        display = ":" + QByteArray::number(n);
        process.setProcessChannelMode(QProcess::MergedChannels);
        process.setChildProcessModifier([] { prctl(PR_SET_PDEATHSIG, SIGKILL); });
        process.start(QStandardPaths::findExecutable(u"Xvfb"_s),
                      {QString::fromLatin1(display), u"-screen"_s, u"0"_s, u"1200x900x24"_s, u"-nolisten"_s, u"tcp"_s});
        if (!process.waitForStarted())
            return false;
        QElapsedTimer t;
        t.start();
        while (t.elapsed() < 10000 && process.state() == QProcess::Running) {
            if (QFileInfo::exists(u"/tmp/.X11-unix/X%1"_s.arg(n)))
                return true;
            QTest::qWait(20);
        }
        return false;
    }
    ~Xvfb()
    {
        process.terminate();
        process.waitForFinished(5000);
    }
};

// The test's own client: XTEST input, the window's pixels, the window manager's messages.
struct Client {
    xcb_connection_t *c = nullptr;
    xcb_screen_t *screen = nullptr;
    explicit Client(const QByteArray &display)
    {
        c = xcb_connect(display.constData(), nullptr);
        screen = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    }
    ~Client() { xcb_disconnect(c); }
    void fake(std::uint8_t type, std::uint8_t detail, std::int16_t x = 0, std::int16_t y = 0)
    {
        xcb_test_fake_input(c, type, detail, XCB_CURRENT_TIME, screen->root, x, y, 0);
        xcb_flush(c);
    }
    void moveTo(int x, int y) { fake(XCB_MOTION_NOTIFY, 0, std::int16_t(x), std::int16_t(y)); }
    void click(int x, int y)
    {
        moveTo(x, y);
        fake(XCB_BUTTON_PRESS, 1);
        fake(XCB_BUTTON_RELEASE, 1);
    }
    void key(std::uint32_t evdev, bool pressed)
    {
        fake(pressed ? XCB_KEY_PRESS : XCB_KEY_RELEASE, std::uint8_t(evdev + 8));
    }
    void tap(std::uint32_t evdev)
    {
        key(evdev, true);
        key(evdev, false);
    }
    void chord(std::uint32_t modifier, std::uint32_t evdev)
    {
        key(modifier, true);
        tap(evdev);
        key(modifier, false);
    }
    // The keyboard's focus given to a window (a window manager's job; Xvfb has none).
    void focus(std::uint32_t window)
    {
        xcb_set_input_focus(c, XCB_INPUT_FOCUS_POINTER_ROOT, window, XCB_CURRENT_TIME);
        xcb_flush(c);
    }
    // A pixel the server shows in a window (0xRRGGBB).
    std::uint32_t pixel(std::uint32_t window, int x, int y)
    {
        xcb_get_image_reply_t *r = xcb_get_image_reply(
                c, xcb_get_image(c, XCB_IMAGE_FORMAT_Z_PIXMAP, window, std::int16_t(x), std::int16_t(y), 1, 1, ~0u),
                nullptr);
        std::uint32_t value = 0;
        if (r && xcb_get_image_data_length(r) >= 4)
            std::memcpy(&value, xcb_get_image_data(r), 4);
        std::free(r);
        return value & 0xffffff;
    }
    xcb_atom_t atom(const char *name)
    {
        xcb_intern_atom_reply_t *r =
                xcb_intern_atom_reply(c, xcb_intern_atom(c, 0, std::uint16_t(std::strlen(name)), name), nullptr);
        const xcb_atom_t a = r ? r->atom : XCB_ATOM_NONE;
        std::free(r);
        return a;
    }
    // As a window manager: hears the client messages sent to the root window.
    void listenAsManager()
    {
        const std::uint32_t mask = XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY;
        xcb_change_window_attributes(c, screen->root, XCB_CW_EVENT_MASK, &mask);
        xcb_flush(c);
    }
    // The next client message of `type` the manager heard (its five words), within the wait.
    std::optional<std::array<std::uint32_t, 5>> heard(xcb_atom_t type,
                                                      const std::function<bool(const std::function<bool()> &)> &until)
    {
        std::optional<std::array<std::uint32_t, 5>> got;
        until([&] {
            while (xcb_generic_event_t *e = xcb_poll_for_event(c)) {
                const auto *m = reinterpret_cast<xcb_client_message_event_t *>(e);
                if ((e->response_type & 0x7f) == XCB_CLIENT_MESSAGE && m->type == type && !got)
                    got = std::array<std::uint32_t, 5>{m->data.data32[0], m->data.data32[1], m->data.data32[2],
                                                       m->data.data32[3], m->data.data32[4]};
                std::free(e);
            }
            return got.has_value();
        });
        return got;
    }
    // The window manager's close (WM_DELETE_WINDOW).
    void askToClose(std::uint32_t window)
    {
        const auto atom = [this](const char *name) {
            xcb_intern_atom_reply_t *r =
                    xcb_intern_atom_reply(c, xcb_intern_atom(c, 0, std::uint16_t(std::strlen(name)), name), nullptr);
            const xcb_atom_t a = r->atom;
            std::free(r);
            return a;
        };
        xcb_client_message_event_t e{};
        e.response_type = XCB_CLIENT_MESSAGE;
        e.format = 32;
        e.window = window;
        e.type = atom("WM_PROTOCOLS");
        e.data.data32[0] = atom("WM_DELETE_WINDOW");
        xcb_send_event(c, 0, window, XCB_EVENT_MASK_NO_EVENT, reinterpret_cast<const char *>(&e));
        xcb_flush(c);
    }
};

// Another application's clipboard on a thread of its own (the platform's loop answers it
// meanwhile): reading the CLIPBOARD's text, or owning it with a text and answering its requests.
struct OtherApplication {
    QByteArray display;
    std::atomic<bool> stop = false;
    static xcb_atom_t atom(xcb_connection_t *c, const char *name)
    {
        xcb_intern_atom_reply_t *r =
                xcb_intern_atom_reply(c, xcb_intern_atom(c, 0, std::uint16_t(std::strlen(name)), name), nullptr);
        const xcb_atom_t a = r ? r->atom : XCB_ATOM_NONE;
        std::free(r);
        return a;
    }
    static xcb_window_t window(xcb_connection_t *c)
    {
        const xcb_window_t w = xcb_generate_id(c);
        xcb_create_window(c, XCB_COPY_FROM_PARENT, w, xcb_setup_roots_iterator(xcb_get_setup(c)).data->root, 0, 0, 1, 1,
                          0, XCB_WINDOW_CLASS_INPUT_ONLY, XCB_COPY_FROM_PARENT, 0, nullptr);
        return w;
    }
    // The clipboard's UTF-8 text, as xclip -o reads it (empty: none) — a large one in INCR's pieces
    // (`pieces`: how many came that way; 0: the text in one).
    QString read(const char *selection = "CLIPBOARD", int *pieces = nullptr, qint64 *announced = nullptr)
    {
        xcb_connection_t *c = xcb_connect(display.constData(), nullptr);
        const xcb_window_t w = window(c);
        const std::uint32_t mask = XCB_EVENT_MASK_PROPERTY_CHANGE; // (INCR's pieces)
        xcb_change_window_attributes(c, w, XCB_CW_EVENT_MASK, &mask);
        const xcb_atom_t property = atom(c, "OTHER");
        xcb_convert_selection(c, w, atom(c, selection), atom(c, "UTF8_STRING"), property, XCB_CURRENT_TIME);
        xcb_flush(c);
        QString text;
        while (xcb_generic_event_t *e = xcb_wait_for_event(c)) {
            const bool notified = (e->response_type & 0x7f) == XCB_SELECTION_NOTIFY;
            const bool converted = notified && reinterpret_cast<xcb_selection_notify_event_t *>(e)->property;
            std::free(e);
            if (!notified)
                continue;
            if (converted) {
                const auto take = [&](xcb_atom_t *type) {
                    xcb_get_property_reply_t *r = xcb_get_property_reply(
                            c, xcb_get_property(c, 1, w, property, XCB_ATOM_ANY, 0, 1 << 20), nullptr);
                    const QByteArray bytes(static_cast<const char *>(xcb_get_property_value(r)),
                                           xcb_get_property_value_length(r));
                    *type = r->type;
                    std::free(r);
                    return bytes;
                };
                xcb_atom_t type = XCB_ATOM_NONE;
                QByteArray bytes = take(&type);
                if (type == atom(c, "INCR")) {
                    // (Deleting it asked for the first piece; each new value is the next, the empty one the end.)
                    if (announced && bytes.size() == 4)
                        *announced = *reinterpret_cast<const std::uint32_t *>(bytes.constData());
                    bytes.clear();
                    int n = 0;
                    while (xcb_generic_event_t *p = xcb_wait_for_event(c)) {
                        const auto *notify = reinterpret_cast<xcb_property_notify_event_t *>(p);
                        const bool piece = (p->response_type & 0x7f) == XCB_PROPERTY_NOTIFY && notify->atom == property
                                && notify->state == XCB_PROPERTY_NEW_VALUE;
                        std::free(p);
                        if (!piece)
                            continue;
                        const QByteArray more = take(&type);
                        if (more.isEmpty())
                            break;
                        bytes += more;
                        ++n;
                    }
                    if (pieces)
                        *pieces = n;
                }
                text = QString::fromUtf8(bytes);
            }
            break;
        }
        xcb_disconnect(c);
        return text;
    }
    // Owns the clipboard with `text` and answers UTF8_STRING requests until `stop`; `incrChunk` > 0:
    // as a large selection goes (ICCCM's INCR), in pieces of that many bytes, each when the
    // requestor deleted the one before.
    // How a broken owner answers instead (BadOwner): never; the text as 32-bit items; "converted"
    // without the property set.
    enum class Answer { Text, Never, Format32, NoProperty };
    void copy(const QString &text, std::atomic<bool> &owning, const char *selection = "CLIPBOARD",
              std::size_t incrChunk = 0, Answer answer = Answer::Text)
    {
        xcb_connection_t *c = xcb_connect(display.constData(), nullptr);
        const xcb_window_t w = window(c);
        const xcb_atom_t clipboard = atom(c, selection);
        xcb_set_selection_owner(c, w, clipboard, XCB_CURRENT_TIME);
        xcb_flush(c);
        owning = true;
        const QByteArray utf8 = text.toUtf8();
        struct Incr {
            xcb_window_t requestor;
            xcb_atom_t property;
            xcb_atom_t target;
            std::size_t sent;
        };
        std::optional<Incr> incr;
        while (!stop) {
            xcb_generic_event_t *e = xcb_poll_for_event(c);
            if (!e) {
                std::this_thread::sleep_for(std::chrono::milliseconds(5));
                continue;
            }
            if ((e->response_type & 0x7f) == XCB_PROPERTY_NOTIFY && incr) {
                const auto *p = reinterpret_cast<xcb_property_notify_event_t *>(e);
                if (p->window == incr->requestor && p->atom == incr->property && p->state == XCB_PROPERTY_DELETE) {
                    // The next piece (an empty one ends it).
                    const std::size_t n = std::min(incrChunk, std::size_t(utf8.size()) - incr->sent);
                    xcb_change_property(c, XCB_PROP_MODE_REPLACE, incr->requestor, incr->property, incr->target, 8,
                                        std::uint32_t(n), utf8.constData() + incr->sent);
                    xcb_flush(c);
                    incr->sent += n;
                    if (n == 0)
                        incr.reset();
                }
            }
            if ((e->response_type & 0x7f) == XCB_SELECTION_REQUEST && answer == Answer::Never) {
                std::free(e);
                continue;
            }
            if ((e->response_type & 0x7f) == XCB_SELECTION_REQUEST) {
                const auto *r = reinterpret_cast<xcb_selection_request_event_t *>(e);
                if (answer == Answer::Format32) {
                    const std::uint32_t words[] = {0x017c0061, 0x00f3};
                    xcb_change_property(c, XCB_PROP_MODE_REPLACE, r->requestor, r->property, r->target, 32, 2, words);
                } else if (answer == Answer::NoProperty) {
                    // (nothing written: the notification below names a property all the same)
                } else if (incrChunk > 0) {
                    const std::uint32_t size = std::uint32_t(utf8.size());
                    const std::uint32_t mask = XCB_EVENT_MASK_PROPERTY_CHANGE;
                    xcb_change_window_attributes(c, r->requestor, XCB_CW_EVENT_MASK, &mask);
                    xcb_change_property(c, XCB_PROP_MODE_REPLACE, r->requestor, r->property, atom(c, "INCR"), 32,
                                        1, &size);
                    incr = Incr{r->requestor, r->property, r->target, 0};
                } else {
                    xcb_change_property(c, XCB_PROP_MODE_REPLACE, r->requestor, r->property, r->target, 8,
                                        std::uint32_t(utf8.size()), utf8.constData());
                }
                alignas(xcb_selection_notify_event_t) char event[32] = {}; // (sent: 32 bytes)
                auto &n = *reinterpret_cast<xcb_selection_notify_event_t *>(event);
                n.response_type = XCB_SELECTION_NOTIFY;
                n.requestor = r->requestor;
                n.selection = r->selection;
                n.target = r->target;
                n.property = r->property;
                n.time = r->time;
                xcb_send_event(c, 0, r->requestor, XCB_EVENT_MASK_NO_EVENT, event);
                xcb_flush(c);
            }
            std::free(e);
        }
        xcb_disconnect(c);
    }
};

constexpr auto kWait = std::chrono::seconds(10);

// The server, the platform on it, the view in a 400 × 300 window, the test's client.
struct Fixture {
    Xvfb server;
    std::shared_ptr<X11Platform> platform;
    std::unique_ptr<PlatformWindow> host;
    std::unique_ptr<App> app;
    Entity<View> view;
    Window *window = nullptr;
    std::unique_ptr<Client> client;
    // `sessionBus`: the session's D-Bus (an input method's); none by default — never the user's.
    bool start(const QString &sessionBus = {})
    {
        if (!server.start())
            return false;
        qputenv("DBUS_SESSION_BUS_ADDRESS",
                sessionBus.isEmpty() ? QByteArray("unix:path=/nonexistent/brulion-test-bus") : sessionBus.toUtf8());
        platform = std::shared_ptr<X11Platform>(X11Platform::connect(server.display.constData()));
        if (!platform)
            return false;
        host = platform->openWindow({u"Atrament — X11", {400, 300}});
        app = std::make_unique<App>(platform, loadFonts());
        view = app->newEntity<View>();
        window = &app->openWindow(*host, view);
        client = std::make_unique<Client>(server.display);
        return platform->runUntil([&] { return platform->framesPresented() > 0; }, kWait);
    }
    ~Fixture()
    {
        client.reset();
        view = {};
        app.reset();
        host.reset();
    }
    std::uint32_t xWindow() const { return X11Platform::xWindowOf(*host); }
    const View &read() { return view.read(*app); }
    const TextInput &search() { return read().search.read(*app); }
    bool until(const std::function<bool()> &done) { return platform->runUntil(done, kWait); }
};

// Another client on the same server (its own connection, platform and app) with the same view.
struct OtherClient {
    std::shared_ptr<X11Platform> platform;
    std::unique_ptr<PlatformWindow> host;
    std::unique_ptr<App> app;
    Entity<View> view;
    bool open(const QByteArray &display)
    {
        platform = std::shared_ptr<X11Platform>(X11Platform::connect(display.constData()));
        if (!platform)
            return false;
        host = platform->openWindow({u"Atrament — drugi klient", {400, 300}});
        app = std::make_unique<App>(platform, loadFonts());
        view = app->newEntity<View>();
        app->openWindow(*host, view);
        return true;
    }
    ~OtherClient()
    {
        view = {};
        app.reset();
        host.reset();
    }
};

// One round of a platform's loop (at most 10 ms).
void oneRound(X11Platform &p)
{
    int rounds = 0;
    p.runUntil([&] { return rounds++ > 0; }, std::chrono::milliseconds(10));
}

} // namespace

class TestAtramentX11 : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void buttons();
    void wheel();
    void cursors();
    void moveResizeDirections();
    void scales_data();
    void scales();
    void noServer();
    void windowOnXvfb();
    void inputOnXvfb();
    void cursorOnXvfb();
    void closedByTheWindowManager();
    void copyAndPaste();
    void appIdNamesTheWindow();
    void pasteOfALargeText();
    void pasteFromABrokenOwner_data();
    void pasteFromABrokenOwner();
    void primarySelection();
    void xdndMessages();
    void dragAndDropBetweenClients();
    void dragAndDropWithinTheWindow();
    void dropRefused();
    void windowManagerRequests();
    void inputMethodOverIbus();
    void galleryWithoutQt();
};

void TestAtramentX11::buttons()
{
    QCOMPARE(evdevButton(1), std::uint32_t(BTN_LEFT));
    QCOMPARE(evdevButton(2), std::uint32_t(BTN_MIDDLE));
    QCOMPARE(evdevButton(3), std::uint32_t(BTN_RIGHT));
    QCOMPARE(evdevButton(8), std::uint32_t(BTN_SIDE));
    QCOMPARE(evdevButton(9), std::uint32_t(BTN_EXTRA));
    for (std::uint8_t b : {0, 4, 5, 6, 7, 10, 255})
        QCOMPARE(evdevButton(b), 0u);
}

void TestAtramentX11::wheel()
{
    QCOMPARE(wheelStep(4), (WheelStep{0, -40}));
    QCOMPARE(wheelStep(5), (WheelStep{0, 40}));
    QCOMPARE(wheelStep(6), (WheelStep{1, -40}));
    QCOMPARE(wheelStep(7), (WheelStep{1, 40}));
    for (std::uint8_t b : {0, 1, 3, 8, 9})
        QVERIFY(!wheelStep(b));
}

// EWMH's directions: a move 8, the edges clockwise from the top-left corner (0) to the left (7).
void TestAtramentX11::moveResizeDirections()
{
    using E = PlatformWindow::ResizeEdge;
    QCOMPARE(moveResizeDirection(std::nullopt), 8u);
    QCOMPARE(moveResizeDirection(E::TopLeft), 0u);
    QCOMPARE(moveResizeDirection(E::Top), 1u);
    QCOMPARE(moveResizeDirection(E::TopRight), 2u);
    QCOMPARE(moveResizeDirection(E::Right), 3u);
    QCOMPARE(moveResizeDirection(E::BottomRight), 4u);
    QCOMPARE(moveResizeDirection(E::Bottom), 5u);
    QCOMPARE(moveResizeDirection(E::BottomLeft), 6u);
    QCOMPARE(moveResizeDirection(E::Left), 7u);
}

// Every style has its theme's CSS name and X's old one; None is the invisible cursor.
void TestAtramentX11::cursors()
{
    QCOMPARE(QString::fromLatin1(cursorNames(CursorStyle::Arrow)->name), u"default"_s);
    QCOMPARE(QString::fromLatin1(cursorNames(CursorStyle::Arrow)->fallback), u"left_ptr"_s);
    QCOMPARE(QString::fromLatin1(cursorNames(CursorStyle::IBeam)->fallback), u"xterm"_s);
    QCOMPARE(QString::fromLatin1(cursorNames(CursorStyle::PointingHand)->name), u"pointer"_s);
    QCOMPARE(QString::fromLatin1(cursorNames(CursorStyle::Wait)->name), u"wait"_s);
    QVERIFY(!cursorNames(CursorStyle::None));
    for (std::uint8_t k = 0; k < std::uint8_t(CursorStyle::None); ++k) {
        const std::optional<CursorNames> n = cursorNames(CursorStyle(k));
        QVERIFY(n && n->name && n->fallback && *n->name && *n->fallback);
    }
}

void TestAtramentX11::scales_data()
{
    QTest::addColumn<QString>("resources");
    QTest::addColumn<float>("scale");
    QTest::newRow("none") << QString() << 1.0f;
    QTest::newRow("96") << u"Xft.dpi:\t96\n"_s << 1.0f;
    QTest::newRow("144 among others") << u"Xcursor.size: 24\nXft.dpi: 144\nXft.antialias: 1\n"_s << 1.5f;
    QTest::newRow("192, last line without newline") << u"Xft.hinting: 1\nXft.dpi:192"_s << 2.0f;
    QTest::newRow("a fraction") << u"Xft.dpi: 120.0\n"_s << 1.25f;
    QTest::newRow("nonsense") << u"Xft.dpi: lots\n"_s << 1.0f;
    QTest::newRow("too small") << u"Xft.dpi: 1\n"_s << 1.0f;
    QTest::newRow("a key that only starts alike") << u"Xft.dpix: 192\n"_s << 1.0f;
}

void TestAtramentX11::scales()
{
    QFETCH(QString, resources);
    QFETCH(float, scale);
    QCOMPARE(scaleFromResources(resources.toStdString()), scale);
}

void TestAtramentX11::noServer()
{
    QVERIFY(!X11Platform::connect(":4242"));
}

// The window maps, its first frame is what the server shows: the band orange at its place, the
// rest blue; a change is drawn again, and so is a new size.
void TestAtramentX11::windowOnXvfb()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY2(f.start(), f.server.process.readAll().right(2000).constData());
    QCOMPARE(f.host->contentSize(), (Size{400, 300}));
    QCOMPARE(f.client->pixel(f.xWindow(), 20, 20), 0xff8000u);
    QCOMPARE(f.client->pixel(f.xWindow(), 300, 20), 0x2060c0u);
    const int frames = f.platform->framesPresented();
    f.view.update(*f.app, [](View &v, Context<View> &c) {
        ++v.clicks;
        c.notify();
    });
    QVERIFY(f.until([&] { return f.platform->framesPresented() > frames; }));
    // Resized (as a window manager does): the new size is the view's, drawn at it.
    const std::uint32_t size[] = {500, 350};
    xcb_configure_window(f.client->c, f.xWindow(), XCB_CONFIG_WINDOW_WIDTH | XCB_CONFIG_WINDOW_HEIGHT, size);
    xcb_flush(f.client->c);
    QVERIFY(f.until([&] { return f.host->contentSize() == Size{500, 350}; }));
    QVERIFY(f.until([&] { return f.window->viewportSize() == Size{500, 350}; }));
    QVERIFY(f.until([&] { return f.client->pixel(f.xWindow(), 480, 330) == 0x2060c0u; }));
}

// XTEST's input — the server's own devices: a click on the band, typing in the focused field
// (Shift for a capital), Ctrl+A and Backspace as shortcuts.
void TestAtramentX11::inputOnXvfb()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY2(f.start(), f.server.process.readAll().right(2000).constData());
    f.client->click(50, 30);
    QVERIFY(f.until([&] { return f.read().clicks == 1; }));
    QCOMPARE(f.host->mousePosition(), (Point{50, 30}));
    f.client->focus(f.xWindow());
    QVERIFY(f.until([&] { return f.host->isActive(); }));
    f.client->click(200, 75); // (the keys right after: they wait for the field's frame)
    f.client->tap(KEY_Z);
    f.client->tap(KEY_A);
    f.client->chord(KEY_LEFTSHIFT, KEY_L);
    QVERIFY2(f.until([&] { return f.search().text() == u"zaL"; }), qPrintable(q(f.search().text())));
    f.client->chord(KEY_LEFTCTRL, KEY_A);
    f.client->tap(KEY_BACKSPACE);
    QVERIFY2(f.until([&] { return f.search().text().empty(); }), qPrintable(q(f.search().text())));
}

// The cursor from the theme (or X's own font when there is none): the hand over the band, the
// I-beam over the field.
void TestAtramentX11::cursorOnXvfb()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY2(f.start(), f.server.process.readAll().right(2000).constData());
    f.client->moveTo(50, 30);
    QVERIFY2(f.until([&] { return f.platform->cursorShown() == "pointer" || f.platform->cursorShown() == "hand2"; }),
             f.platform->cursorShown().c_str());
    f.client->moveTo(200, 75);
    QVERIFY2(f.until([&] { return f.platform->cursorShown() == "text" || f.platform->cursorShown() == "xterm"; }),
             f.platform->cursorShown().c_str());
}

// The window manager asks the window to close (WM_DELETE_WINDOW): it is closed, run() returns.
void TestAtramentX11::closedByTheWindowManager()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY2(f.start(), f.server.process.readAll().right(2000).constData());
    bool closed = false;
    PlatformWindow::Callbacks callbacks = f.host->callbacks();
    auto previous = callbacks.closed;
    callbacks.closed = [&closed, previous] {
        closed = true;
        if (previous)
            previous();
    };
    f.host->setCallbacks(callbacks);
    f.client->askToClose(f.xWindow());
    QVERIFY(f.until([&] { return closed; }));
    QCOMPARE(f.platform->run(), 0);
}

// XDND's messages written and read back: the version and the more-types bit of an enter, its
// first three types, a position off the screen's top left, a refusal's action, a finish.
void TestAtramentX11::xdndMessages()
{
    const XdndWords enter = enterWords({0x1234, 5, true, {11, 12, 13, 14}});
    QCOMPARE(enter[0], 0x1234u);
    QCOMPARE(enter[1], (5u << 24) | 1u);
    QCOMPARE((std::vector<std::uint32_t>(enter.begin() + 2, enter.end())), (std::vector<std::uint32_t>{11, 12, 13}));
    const XdndEnter e = enterOf(enter);
    QCOMPARE(e.source, 0x1234u);
    QCOMPARE(e.version, 5u);
    QVERIFY(e.moreTypes);
    QCOMPARE(e.types, (std::vector<std::uint32_t>{11, 12, 13}));
    const XdndEnter few = enterOf(enterWords({7, 3, false, {21}}));
    QCOMPARE(few.version, 3u);
    QVERIFY(!few.moreTypes);
    QCOMPARE(few.types, std::vector<std::uint32_t>{21}); // (the empty slots are no types)

    const XdndPosition p = positionOf(positionWords({9, -5, 1200, 777, 42}));
    QCOMPARE(p.source, 9u);
    QCOMPARE(p.rootX, std::int16_t(-5));
    QCOMPARE(p.rootY, std::int16_t(1200));
    QCOMPARE(p.time, 777u);
    QCOMPARE(p.action, 42u);
    QCOMPARE(positionWords({9, 2, 3, 0, 0})[2], (2u << 16) | 3u);

    const XdndWords accepts = statusWords({5, true, 42});
    QCOMPARE(accepts, (XdndWords{5, 3, 0, 0, 42})); // (accepts, every position wanted: no rectangle)
    QCOMPARE(statusOf(accepts).accepts, true);
    QCOMPARE(statusOf(accepts).action, 42u);
    QCOMPARE(statusOf(accepts).target, 5u);
    const XdndWords refuses = statusWords({5, false, 42});
    QCOMPARE(refuses, (XdndWords{5, 2, 0, 0, 0})); // (no action when refused)
    QCOMPARE(statusOf(refuses).action, 0u);

    QCOMPARE(dropWords(8, 99), (XdndWords{8, 0, 99, 0, 0}));
    QCOMPARE(leaveWords(8), (XdndWords{8, 0, 0, 0, 0}));
    const XdndFinished taken = finishedOf(finishedWords({6, true, 43}));
    QCOMPARE(taken.target, 6u);
    QVERIFY(taken.taken);
    QCOMPARE(taken.action, 43u);
    QCOMPARE(finishedWords({6, false, 43}), (XdndWords{6, 0, 0, 0, 0}));
    QCOMPARE(finishedOf(XdndWords{6, 0, 43, 0, 0}).action, 0u);
}

// A drag between two clients on Xvfb (two platforms, their windows side by side): started by a
// press in the first window, over its own window (refused there), then over the other's — the
// types and the actions at the enter, the point as it moves — and dropped there: the text and the
// file converted from XdndSelection, the action the other chose told to the source.
void TestAtramentX11::dragAndDropBetweenClients()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY(f.start());
    OtherClient other;
    QVERIFY(other.open(f.server.display));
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
    // Moved beside ours once the server has the other's window (drawn: its connection's requests
    // done — a configure from this connection could come first, fail, and leave it over ours).
    QVERIFY(both([&] { return other.platform->framesPresented() > 0; }));
    const std::uint32_t otherWindow = X11Platform::xWindowOf(*other.host);
    const std::uint32_t x = 500;
    xcb_configure_window(f.client->c, otherWindow, XCB_CONFIG_WINDOW_X, &x);
    xcb_get_geometry_reply_t *g =
            xcb_get_geometry_reply(f.client->c, xcb_get_geometry(f.client->c, otherWindow), nullptr);
    QVERIFY(g && g->x == 500); // (the same connection: answered after the configure)
    std::free(g);
    DragLog ours;
    DragLog theirs;
    ours.answer = DropAction::None;
    logDrags(*f.host, ours);
    logDrags(*other.host, theirs);
    const DropActions copyOrMove = dropActions({DropAction::Copy, DropAction::Move});
    QVERIFY(!f.host->startDrag(draggedPolish(), copyOrMove)); // (no button down)

    f.client->moveTo(100, 100);
    f.client->fake(XCB_BUTTON_PRESS, 1);
    QVERIFY(both([&] { return f.platform->buttonsDown() == 1; }));
    QVERIFY(f.host->startDrag(draggedPolish(), copyOrMove));
    f.client->moveTo(110, 100);
    QVERIFY(both([&] { return ours.entered == 1; })); // (its own window first)
    f.client->moveTo(600, 150);
    QVERIFY(both([&] { return theirs.entered == 1 && ours.left == 1; }));
    QCOMPARE(qtList(theirs.offer.mimeTypes), (QStringList{u"text/plain;charset=utf-8"_s, u"UTF8_STRING"_s,
                                                          u"text/plain"_s, u"text/uri-list"_s}));
    QCOMPARE(theirs.offer.allowed, DropActions(DropAction::Copy)); // (the source asks for copy)
    QCOMPARE(theirs.at, (Point{100, 150}));
    f.client->moveTo(650, 200);
    QVERIFY(both([&] { return theirs.moved >= 1 && theirs.at == Point{150, 200}; }));
    f.client->fake(XCB_BUTTON_RELEASE, 1);
    QVERIFY(both([&] { return theirs.dropped == 1; }));
    QCOMPARE(theirs.action, DropAction::Copy);
    QCOMPARE(theirs.at, (Point{150, 200}));
    QCOMPARE(theirs.data.texts.size(), std::size_t(2));
    QCOMPARE(QString::fromStdString(theirs.data.texts[0].first), u"text/plain"_s);
    QCOMPARE(QString::fromStdU16String(theirs.data.texts[0].second), u"przeciągnięty tekst: żółć"_s);
    QCOMPARE(qtList(theirs.data.files), QStringList{u"/tmp/zażółć gęślą.txt"_s});
    QCOMPARE(ours.dropped, 0);
    QVERIFY(both([&] { return ours.ended == 1; }));
    QCOMPARE(ours.endedWith, DropAction::Copy);
    QCOMPARE(f.platform->buttonsDown(), 0);
}

// A drag dropped in the window it started from (its own messages and conversions).
void TestAtramentX11::dragAndDropWithinTheWindow()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY(f.start());
    DragLog log;
    log.answer = DropAction::Move;
    logDrags(*f.host, log);
    f.client->moveTo(100, 100);
    f.client->fake(XCB_BUTTON_PRESS, 1);
    QVERIFY(f.until([&] { return f.platform->buttonsDown() == 1; }));
    QVERIFY(f.host->startDrag(draggedPolish(), dropActions({DropAction::Move})));
    f.client->moveTo(300, 200);
    QVERIFY(f.until([&] { return log.entered == 1 && log.at == Point{300, 200}; }));
    QCOMPARE(log.offer.allowed, dropActions({DropAction::Copy, DropAction::Move}));
    f.client->fake(XCB_BUTTON_RELEASE, 1);
    QVERIFY(f.until([&] { return log.dropped == 1; }));
    QCOMPARE(log.action, DropAction::Move);
    QCOMPARE(QString::fromStdU16String(log.data.texts[0].second), u"przeciągnięty tekst: żółć"_s);
    QCOMPARE(qtList(log.data.files), QStringList{u"/tmp/zażółć gęślą.txt"_s});
    QVERIFY(f.until([&] { return log.ended == 1; }));
    QCOMPARE(log.endedWith, DropAction::Move);
}

// A drop the element does not take: XdndFinished says so, the drag ends with no action (after one
// it took, which ended with copy).
void TestAtramentX11::dropRefused()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY(f.start());
    DragLog log;
    logDrags(*f.host, log);
    const auto dragOnce = [&](int y) {
        f.client->moveTo(100, 100);
        f.client->fake(XCB_BUTTON_PRESS, 1);
        QVERIFY(f.until([&] { return f.platform->buttonsDown() == 1; }));
        QVERIFY(f.host->startDrag(draggedPolish(), dropActions({DropAction::Copy})));
        f.client->moveTo(300, y);
        QVERIFY(f.until([&] { return log.at == Point{300, float(y)}; }));
        const int dropped = log.dropped;
        f.client->fake(XCB_BUTTON_RELEASE, 1);
        QVERIFY(f.until([&] { return log.dropped == dropped + 1 && log.ended == dropped + 1; }));
    };
    dragOnce(200);
    QCOMPARE(log.endedWith, DropAction::Copy);
    log.take = false;
    dragOnce(210);
    QCOMPARE(log.endedWith, DropAction::None);
}

// The primary selection is X's PRIMARY, apart from the clipboard: what the app selects another
// application reads, what another selects the app reads.
void TestAtramentX11::primarySelection()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY(f.start());
    f.client->click(200, 75); // (an input's time for the ownership)
    QVERIFY(f.until([&] { return f.search().focusHandle().isFocused(*f.window); }));
    f.platform->writePrimarySelection(u"pół");
    f.platform->writeClipboard(u"schowek");
    OtherApplication other{f.server.display};
    const auto read = [&](const char *selection) {
        QString text;
        std::atomic<bool> done = false;
        std::thread reader([&] {
            text = other.read(selection);
            done = true;
        });
        f.until([&] { return done.load(); });
        reader.join();
        return text;
    };
    QCOMPARE(read("PRIMARY"), u"pół"_s);
    QCOMPARE(read("CLIPBOARD"), u"schowek"_s);
    std::atomic<bool> owning = false;
    std::thread owner([&] { other.copy(u"jaźń"_s, owning, "PRIMARY"); });
    QVERIFY(f.until([&] { return owning.load(); }));
    const bool read2 = f.until([&] { return f.platform->readPrimarySelection() == u"jaźń"; });
    other.stop = true;
    owner.join();
    QVERIFY(read2);
    QCOMPARE(f.platform->readClipboard(), std::optional<std::u16string>(u"schowek")); // (untouched)
}

// A client-side title bar's requests to the window manager (EWMH): a move and a resize from the
// press's place on the screen (_NET_WM_MOVERESIZE), maximize (_NET_WM_STATE), minimize
// (WM_CHANGE_STATE) — heard by the test as a manager hears them; the manager's maximized state
// set on the window is the window's.
void TestAtramentX11::windowManagerRequests()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY(f.start());
    QCOMPARE(f.host->decorations(), PlatformWindow::Decorations::Server);
    Client &wm = *f.client;
    wm.listenAsManager();
    const auto until = [&](const std::function<bool()> &done) { return f.until(done); };
    // A press on the window (its place on the screen: the window at 0, 0), then the move.
    wm.moveTo(120, 40);
    wm.fake(XCB_BUTTON_PRESS, 1);
    QVERIFY(f.until([&] { return f.host->mousePosition() == Point{120, 40}; }));
    f.platform->runUntil([] { return false; }, std::chrono::milliseconds(50)); // (the press read)
    f.host->startMove();
    QCOMPARE(wm.heard(wm.atom("_NET_WM_MOVERESIZE"), until),
             (std::optional<std::array<std::uint32_t, 5>>{{120, 40, 8, 1, 1}}));
    f.host->startResize(PlatformWindow::ResizeEdge::BottomRight);
    QCOMPARE(wm.heard(wm.atom("_NET_WM_MOVERESIZE"), until),
             (std::optional<std::array<std::uint32_t, 5>>{{120, 40, 4, 1, 1}}));
    wm.fake(XCB_BUTTON_RELEASE, 1);
    const xcb_atom_t vert = wm.atom("_NET_WM_STATE_MAXIMIZED_VERT");
    const xcb_atom_t horz = wm.atom("_NET_WM_STATE_MAXIMIZED_HORZ");
    f.host->setMaximized(true);
    QCOMPARE(wm.heard(wm.atom("_NET_WM_STATE"), until),
             (std::optional<std::array<std::uint32_t, 5>>{{1, vert, horz, 1, 0}}));
    f.host->minimize();
    QCOMPARE(wm.heard(wm.atom("WM_CHANGE_STATE"), until),
             (std::optional<std::array<std::uint32_t, 5>>{{3, 0, 0, 0, 0}}));
    // The manager maximizes it: the window says so (and its view lays out again); then restores it.
    QVERIFY(!f.host->isMaximized());
    const xcb_atom_t state[] = {vert, horz};
    xcb_change_property(wm.c, XCB_PROP_MODE_REPLACE, f.xWindow(), wm.atom("_NET_WM_STATE"), XCB_ATOM_ATOM, 32, 2,
                        state);
    xcb_flush(wm.c);
    QVERIFY(f.until([&] { return f.host->isMaximized(); }));
    xcb_change_property(wm.c, XCB_PROP_MODE_REPLACE, f.xWindow(), wm.atom("_NET_WM_STATE"), XCB_ATOM_ATOM, 32, 1,
                        state);
    xcb_flush(wm.c);
    QVERIFY(f.until([&] { return !f.host->isMaximized(); }));
}

// The clipboard is the CLIPBOARD selection: what the field copies another application reads, and
// what another application copies the field pastes — Polish letters both ways.
void TestAtramentX11::copyAndPaste()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY(f.start());
    f.client->focus(f.xWindow());
    f.client->click(200, 75);
    QVERIFY(f.until([&] { return f.search().focusHandle().isFocused(*f.window); }));
    // (The field's own text: what it copies.)
    Entity<TextInput> search = f.read().search;
    search.update(*f.app, [](TextInput &t, Context<TextInput> &tc) { t.setText(u"zażółć gęślą", tc); });
    f.client->chord(KEY_LEFTCTRL, KEY_A);
    f.client->chord(KEY_LEFTCTRL, KEY_C);
    QVERIFY(f.until([&] { return f.platform->readClipboard() == u"zażółć gęślą"; }));
    OtherApplication other{f.server.display};
    QString read;
    std::atomic<bool> done = false;
    std::thread reader([&] {
        read = other.read();
        done = true;
    });
    QVERIFY(f.until([&] { return done.load(); }));
    reader.join();
    QCOMPARE(read, u"zażółć gęślą"_s);
    // Another application copies: the field pastes its text.
    std::atomic<bool> owning = false;
    std::thread owner([&] { other.copy(u"jaźń"_s, owning); });
    QVERIFY(f.until([&] { return owning.load(); }));
    QVERIFY(f.until([&] { return !f.platform->readClipboard() || *f.platform->readClipboard() == u"jaźń"; }));
    f.client->chord(KEY_LEFTCTRL, KEY_A);
    f.client->chord(KEY_LEFTCTRL, KEY_V);
    const bool pasted = f.until([&] { return f.search().text() == u"jaźń"; });
    other.stop = true;
    owner.join();
    QVERIFY2(pasted, qPrintable(q(f.search().text())));
}

// A window's app id (WindowOptions::appId) is its WM_CLASS, both of its names — what window
// managers and docks match with a .desktop file's StartupWMClass —; none given: the platform's
// default ("brulion-atrament", "Brulion").
void TestAtramentX11::appIdNamesTheWindow()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY(f.start());
    std::unique_ptr<PlatformWindow> named =
            f.platform->openWindow({u"Brulion — próba", {300, 200}, "io.github.januszbit.brulion"});
    f.platform->runUntil([] { return false; }, std::chrono::milliseconds(100));
    // Every top-level window's WM_CLASS, read as another client does.
    xcb_connection_t *c = xcb_connect(f.server.display.constData(), nullptr);
    const xcb_window_t root = xcb_setup_roots_iterator(xcb_get_setup(c)).data->root;
    xcb_query_tree_reply_t *tree = xcb_query_tree_reply(c, xcb_query_tree(c, root), nullptr);
    QVERIFY(tree);
    QList<QByteArray> classes;
    const xcb_window_t *children = xcb_query_tree_children(tree);
    for (int i = 0; i < xcb_query_tree_children_length(tree); ++i) {
        xcb_get_property_reply_t *r = xcb_get_property_reply(
                c, xcb_get_property(c, 0, children[i], XCB_ATOM_WM_CLASS, XCB_ATOM_STRING, 0, 256), nullptr);
        if (r && xcb_get_property_value_length(r) > 0)
            classes << QByteArray(static_cast<const char *>(xcb_get_property_value(r)), xcb_get_property_value_length(r));
        std::free(r);
    }
    std::free(tree);
    xcb_disconnect(c);
    QVERIFY2(classes.contains(QByteArray("io.github.januszbit.brulion\0io.github.januszbit.brulion\0", 56)),
             classes.join(" | ").replace('\0', '/').constData());
    QVERIFY(classes.contains(QByteArray("brulion-atrament\0Brulion\0", 25)));
}

// A large text another application copies comes as ICCCM's INCR (Qt and GTK above a request's
// size): the field's paste reads it piece by piece (~570 kB of Polish text in 64 kB pieces), and the
// app's own large copy is given another application that way (pieces of a plain request's size).
void TestAtramentX11::pasteOfALargeText()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Fixture f;
    QVERIFY(f.start());
    // (Pieces of a plain request's size: the server's maximum without BIG-REQUESTS, less a header.
    // The text 2.2 pieces long: a piece's size off by a quarter would change their count.)
    xcb_connection_t *probe = xcb_connect(f.server.display.constData(), nullptr);
    const qint64 piece = qint64(xcb_get_setup(probe)->maximum_request_length) * 4 - 64;
    xcb_disconnect(probe);
    QString large;
    for (qint64 i = 0, bytes = 0; bytes < piece * 22 / 10; ++i) {
        const QString line = u"wiersz %1: zażółć gęślą jaźń — ŹDŹBŁO\n"_s.arg(i);
        large += line;
        bytes += line.toUtf8().size();
    }
    OtherApplication other{f.server.display};
    std::atomic<bool> owning = false;
    std::thread owner([&] { other.copy(large, owning, "CLIPBOARD", 64 * 1024); });
    auto end = qScopeGuard([&] {
        other.stop = true;
        owner.join();
    });
    QVERIFY(f.until([&] { return owning.load(); }));
    std::optional<std::u16string> pasted;
    QVERIFY2(f.until([&] {
        pasted = f.platform->readClipboard();
        return pasted && pasted->size() == std::size_t(large.size());
    }), qPrintable(u"%1 of %2"_s.arg(pasted ? qsizetype(pasted->size()) : -1).arg(large.size())));
    QVERIFY(QString::fromStdU16String(*pasted) == large);
    end.dismiss();
    other.stop = true;
    owner.join();
    // The other way: the app's large copy read by another application in pieces.
    f.platform->writeClipboard(large.toStdU16String());
    QVERIFY(f.until([&] { return f.platform->readClipboard() == large.toStdU16String(); }));
    // (Their own state: on a failure a thread is left waiting on a server that goes with the fixture.)
    // Two applications read it at once: each gets the whole text, in pieces, the size announced.
    struct Read {
        OtherApplication app;
        QString text;
        int pieces = 0;
        qint64 announced = -1;
        std::atomic<bool> done = false;
    };
    std::vector<std::shared_ptr<Read>> reads;
    std::vector<std::thread> threads;
    for (int i = 0; i < 2; ++i) {
        auto r = std::make_shared<Read>();
        r->app.display = f.server.display;
        reads.push_back(r);
        threads.emplace_back([r] {
            r->text = r->app.read("CLIPBOARD", &r->pieces, &r->announced);
            r->done = true;
        });
    }
    const bool finished = f.until([&] { return reads[0]->done.load() && reads[1]->done.load(); });
    for (std::thread &t : threads) {
        if (finished)
            t.join();
        else
            t.detach();
    }
    QVERIFY(finished);
    const qint64 bytes = large.toUtf8().size();
    for (const auto &r : reads) {
        QCOMPARE(qint64(r->pieces), (bytes + piece - 1) / piece);
        QCOMPARE(r->announced, qint64(large.toUtf8().size()));
        QVERIFY(r->text == large);
    }
}

// Owners that do not give the text: one that never answers (the paste gives up after its wait),
// one that gives 32-bit items, one that says it converted without writing the property — no text,
// no crash, the loop going on.
void TestAtramentX11::pasteFromABrokenOwner_data()
{
    QTest::addColumn<int>("answer");
    QTest::newRow("never answers") << int(OtherApplication::Answer::Never);
    QTest::newRow("32-bit items") << int(OtherApplication::Answer::Format32);
    QTest::newRow("no property") << int(OtherApplication::Answer::NoProperty);
}

void TestAtramentX11::pasteFromABrokenOwner()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    QFETCH(int, answer);
    Fixture f;
    QVERIFY(f.start());
    OtherApplication other{f.server.display};
    std::atomic<bool> owning = false;
    std::thread owner([&] { other.copy(u"żółw"_s, owning, "CLIPBOARD", 0, OtherApplication::Answer(answer)); });
    auto end = qScopeGuard([&] {
        other.stop = true;
        owner.join();
    });
    QVERIFY(f.until([&] { return owning.load(); }));
    QCOMPARE(f.platform->readClipboard(), std::optional<std::u16string>());
    // (The platform goes on: its own copy is read back.)
    f.platform->writeClipboard(u"jeż");
    QCOMPARE(f.platform->readClipboard(), std::optional<std::u16string>(u"jeż"));
}

// An input method over IBus's portal on a private session bus — the test's own, as IBus and
// fcitx5 serve it: the platform creates an input context, focuses it with the field, tells it the
// surrounding text and where the caret is on the screen, gives it the field's keys; the method
// takes "z" and answers with a preedit, then commits "ż"; it lets "x" through and gives "q" back
// (both typed by the platform itself).
#if defined(ATRAMENT_DBUS)
namespace {

// The test's IBus (libdbus on a thread of its own: the platform's calls block for its answers).
struct FakeIbus {
    std::string address;
    std::string path = "/org/freedesktop/IBus/InputContext_1";
    std::vector<std::string> calls;
    std::mutex mutex;
    std::atomic<bool> stop = false;
    std::atomic<bool> ready = false;
    DBusConnection *c = nullptr;

    // An IBusText of `t` (s "IBusText", a{sv}, s, v (s "IBusAttrList", a{sv}, av)).
    static void appendText(DBusMessageIter &it, const char *t)
    {
        DBusMessageIter v, st, a, attrs, ast, aa, av;
        dbus_message_iter_open_container(&it, DBUS_TYPE_VARIANT, "(sa{sv}sv)", &v);
        dbus_message_iter_open_container(&v, DBUS_TYPE_STRUCT, nullptr, &st);
        const char *type = "IBusText";
        dbus_message_iter_append_basic(&st, DBUS_TYPE_STRING, &type);
        dbus_message_iter_open_container(&st, DBUS_TYPE_ARRAY, "{sv}", &a);
        dbus_message_iter_close_container(&st, &a);
        dbus_message_iter_append_basic(&st, DBUS_TYPE_STRING, &t);
        dbus_message_iter_open_container(&st, DBUS_TYPE_VARIANT, "(sa{sv}av)", &attrs);
        dbus_message_iter_open_container(&attrs, DBUS_TYPE_STRUCT, nullptr, &ast);
        const char *list = "IBusAttrList";
        dbus_message_iter_append_basic(&ast, DBUS_TYPE_STRING, &list);
        dbus_message_iter_open_container(&ast, DBUS_TYPE_ARRAY, "{sv}", &aa);
        dbus_message_iter_close_container(&ast, &aa);
        dbus_message_iter_open_container(&ast, DBUS_TYPE_ARRAY, "v", &av);
        dbus_message_iter_close_container(&ast, &av);
        dbus_message_iter_close_container(&attrs, &ast);
        dbus_message_iter_close_container(&st, &attrs);
        dbus_message_iter_close_container(&v, &st);
        dbus_message_iter_close_container(&it, &v);
    }
    void signal(const char *member, const char *text, bool preedit)
    {
        DBusMessage *s = dbus_message_new_signal(path.c_str(), "org.freedesktop.IBus.InputContext", member);
        DBusMessageIter it;
        dbus_message_iter_init_append(s, &it);
        appendText(it, text);
        if (preedit) {
            const dbus_uint32_t cursor = 1;
            const dbus_bool_t visible = true;
            dbus_message_iter_append_basic(&it, DBUS_TYPE_UINT32, &cursor);
            dbus_message_iter_append_basic(&it, DBUS_TYPE_BOOLEAN, &visible);
        }
        dbus_connection_send(c, s, nullptr);
        dbus_message_unref(s);
    }
    void forward(dbus_uint32_t keysym, dbus_uint32_t code, dbus_uint32_t state)
    {
        DBusMessage *s = dbus_message_new_signal(path.c_str(), "org.freedesktop.IBus.InputContext", "ForwardKeyEvent");
        dbus_message_append_args(s, DBUS_TYPE_UINT32, &keysym, DBUS_TYPE_UINT32, &code, DBUS_TYPE_UINT32, &state,
                                 DBUS_TYPE_INVALID);
        dbus_connection_send(c, s, nullptr);
        dbus_message_unref(s);
    }
    static DBusHandlerResult handle(DBusConnection *, DBusMessage *m, void *data)
    {
        auto &f = *static_cast<FakeIbus *>(data);
        if (dbus_message_get_type(m) != DBUS_MESSAGE_TYPE_METHOD_CALL)
            return DBUS_HANDLER_RESULT_NOT_YET_HANDLED;
        const std::string member = dbus_message_get_member(m);
        {
            const std::lock_guard lock(f.mutex);
            f.calls.push_back(member);
        }
        DBusMessage *r = dbus_message_new_method_return(m);
        if (member == "CreateInputContext") {
            const char *p = f.path.c_str();
            dbus_message_append_args(r, DBUS_TYPE_OBJECT_PATH, &p, DBUS_TYPE_INVALID);
        } else if (member == "ProcessKeyEvent") {
            dbus_uint32_t keysym = 0, code = 0, state = 0;
            dbus_message_get_args(m, nullptr, DBUS_TYPE_UINT32, &keysym, DBUS_TYPE_UINT32, &code, DBUS_TYPE_UINT32,
                                  &state, DBUS_TYPE_INVALID);
            const dbus_bool_t take = keysym == 'z' || keysym == 'q';
            if (keysym == 'z' && !(state & (1u << 30))) {
                f.signal("UpdatePreeditText", "ż", true);
                f.signal("CommitText", "ż", false);
            }
            if (keysym == 'q') // (taken, then given back)
                f.forward(keysym, code, state);
            dbus_message_append_args(r, DBUS_TYPE_BOOLEAN, &take, DBUS_TYPE_INVALID);
        }
        dbus_connection_send(f.c, r, nullptr);
        dbus_message_unref(r);
        return DBUS_HANDLER_RESULT_HANDLED;
    }
    void run()
    {
        c = dbus_connection_open_private(address.c_str(), nullptr);
        dbus_bus_register(c, nullptr);
        dbus_bus_request_name(c, "org.freedesktop.portal.IBus", 0, nullptr);
        static const DBusObjectPathVTable vtable{nullptr, handle, nullptr, nullptr, nullptr, nullptr};
        dbus_connection_register_fallback(c, "/org/freedesktop/IBus", &vtable, this);
        ready = true;
        while (!stop)
            dbus_connection_read_write_dispatch(c, 10);
        dbus_connection_close(c);
        dbus_connection_unref(c);
    }
    bool called(const std::string &member)
    {
        const std::lock_guard lock(mutex);
        return std::find(calls.begin(), calls.end(), member) != calls.end();
    }
};

} // namespace

void TestAtramentX11::inputMethodOverIbus()
{
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    const QString daemon = QStandardPaths::findExecutable(u"dbus-daemon"_s);
    if (daemon.isEmpty())
        QSKIP("no dbus-daemon on PATH");
    QTemporaryDir busDir;
    QProcess bus;
    bus.setChildProcessModifier([] { prctl(PR_SET_PDEATHSIG, SIGKILL); });
    // (A bus that activates nothing: the platform asks the portal for the desktop's appearance.)
    bus.start(daemon, test::privateBusArguments(QDir(busDir.path())));
    QVERIFY(bus.waitForStarted() && bus.waitForReadyRead(10000));
    const QString address = QString::fromUtf8(bus.readLine()).trimmed();
    // The method on a thread of its own (its bus served while the platform's loop runs).
    FakeIbus ibus;
    ibus.address = address.toStdString();
    std::thread method([&] { ibus.run(); });
    QTRY_VERIFY_WITH_TIMEOUT(ibus.ready.load(), 10000);
    Fixture f;
    QVERIFY(f.start(address));
    QVERIFY(f.platform->hasInputMethod());
    f.client->focus(f.xWindow());
    f.client->click(200, 75);
    QVERIFY(f.until([&] { return f.search().focusHandle().isFocused(*f.window); }));
    // (The method is told of the field with the field's frame: its keys after that.)
    const int frames = f.platform->framesPresented();
    QVERIFY(f.until([&] { return f.platform->framesPresented() > frames; }));
    f.client->tap(KEY_X); // let through
    f.client->tap(KEY_Z); // taken: "ż"
    f.client->tap(KEY_Q); // taken and given back: typed by the platform
    const bool typed = f.until([&] { return f.search().text() == u"xżq" && !f.search().markedRange(); });
    ibus.stop = true;
    method.join();
    bus.terminate();
    bus.waitForFinished(3000);
    QVERIFY2(typed, qPrintable(q(f.search().text())));
    for (const char *call : {"CreateInputContext", "SetCapabilities", "FocusIn", "SetSurroundingText",
                             "SetCursorLocation", "ProcessKeyEvent"})
        QVERIFY2(ibus.called(call), call);
}
#else
void TestAtramentX11::inputMethodOverIbus()
{
    QSKIP("built without libdbus: no IBus");
}
#endif

// The gallery as its own program with no Qt library: its four sections drawn on the server.
void TestAtramentX11::galleryWithoutQt()
{
#ifndef ATRAMENT_GALLERY_X11
    QSKIP("no atrament-gallery-x11 in this build");
#else
    const QString gallery = QStringLiteral(ATRAMENT_GALLERY_X11);
    if (const QString ldd = QStandardPaths::findExecutable(u"ldd"_s); !ldd.isEmpty()) {
        QProcess libs;
        libs.start(ldd, {gallery});
        QVERIFY(libs.waitForFinished(30000));
        const QString linked = QString::fromLocal8Bit(libs.readAllStandardOutput());
        QVERIFY2(linked.contains(u"libxcb"_s), qPrintable(linked));
        QVERIFY2(!linked.contains(u"libQt"_s), qPrintable(linked));
    }
    if (!Xvfb::available())
        QSKIP("no Xvfb on PATH (nix shell nixpkgs#xvfb)");
    Xvfb server;
    QVERIFY2(server.start(), server.process.readAll().right(2000).constData());
    for (const char *section : {"0", "1", "2", "3"}) {
        QProcess run;
        QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
        env.insert(u"DISPLAY"_s, QString::fromLatin1(server.display));
        env.remove(u"DBUS_SESSION_BUS_ADDRESS"_s); // (no screen reader's bus: the user's own stays out)
        run.setProcessEnvironment(env);
        run.setProcessChannelMode(QProcess::MergedChannels);
        run.start(gallery, {u"--section"_s, QString::fromLatin1(section), u"--quit-after-frames"_s, u"1"_s});
        QVERIFY(run.waitForFinished(30000));
        QVERIFY2(run.exitStatus() == QProcess::NormalExit && run.exitCode() == 0, run.readAll().constData());
    }
#endif
}

QTEST_GUILESS_MAIN(TestAtramentX11)
#include "tst_atrament_x11.moc"
