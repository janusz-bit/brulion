// Atrament on Wayland without Qt (src/atrament/wayland; docs/ATRAMENT.md "M4, step 1"): the pure
// parts without a compositor — keysyms as the Qt host's Keystrokes, Linux button codes, wheel axes,
// a frame's pixels in a shm buffer — and, where `weston` is on PATH, a headless weston: the gallery's
// view in a window that is configured, presents frames into its buffers and gets its frame
// callbacks, its loop running posted tasks and timers.
#include "freedesktop/xkbinput.h"
#include "ui/atrament.h"
#include "wayland/cursorshape.h"
#include "wayland/decorations.h"
#include "wayland/surfacescale.h"
#include "wayland/waylandclipboard.h"
#include "wayland/waylanddrag.h"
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

#include <fcntl.h>
#include <sys/prctl.h>
#include <unistd.h>

#include <csignal>
#include <thread>

#include <map>
#include <vector>

#include <linux/input-event-codes.h>
#include <unistd.h>

using namespace brulion::atrament;
using namespace brulion::atrament::wayland;
using namespace brulion::atrament::freedesktop;
using brulion::atrament::wayland::test::loadFonts;
using namespace Qt::StringLiterals;

Q_DECLARE_METATYPE(brulion::atrament::Size)
Q_DECLARE_METATYPE(brulion::atrament::wayland::SurfaceScale)
Q_DECLARE_METATYPE(brulion::atrament::wayland::BufferGeometry)

namespace {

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
    // The platform draws on the GPU by default: these tests read shm buffers and count them, so the
    // CPU renderer is pinned (the GPU's tests ask for it); the GPU's failures are remembered in a
    // cache of the test's own.
    void initTestCase()
    {
        QVERIFY(m_cache.isValid());
        qputenv("XDG_CACHE_HOME", m_cache.path().toLocal8Bit());
        qputenv("BRULION_ATRAMENT_RENDERER", "cpu");
    }
    void cursorShapes();
    void decorationModes();
    void toplevelStatesParsed();
    void resizeEdges();
    void readsToTheEnd();
    void writesAll();
    void drainsAPipe();
    void dropActionsOnWayland();
    void bufferGeometries_data();
    void bufferGeometries();
    void noCompositor();
    void windowOnHeadlessWeston();
    void gpuWindowOnHeadlessWeston();
    void gpuByDefaultOnHeadlessWeston();
    void outputScaleOnWeston();
    void clientDecorationsOnWeston();
    void galleryWithoutQt();

private:
    QTemporaryDir m_cache;
};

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

// Written whole into a pipe a reader drains slowly, though it was non-blocking (a compositor's fd
// may be): more than the pipe holds, nothing lost; then closed (the reader sees the end).
void TestAtramentWayland::writesAll()
{
    int fds[2];
    QCOMPARE(pipe2(fds, O_NONBLOCK), 0);
    const std::string big = std::string(300000, 'y') + "źdźbło";
    std::string got;
    std::thread reader([&] {
        std::this_thread::sleep_for(std::chrono::milliseconds(50));
        got = readToEnd(fds[0], std::chrono::milliseconds(2000));
    });
    writeAll(fds[1], big);
    reader.join();
    QCOMPARE(got.size(), big.size());
    QVERIFY(got == big);
}

// A non-blocking pipe drained of what it has now: more to come while its writer holds it, the end
// once it closed — everything that came, in order.
void TestAtramentWayland::drainsAPipe()
{
    int fds[2];
    QCOMPARE(pipe2(fds, O_NONBLOCK), 0);
    std::string bytes;
    QVERIFY(!drainPipe(fds[0], bytes)); // (nothing yet)
    QVERIFY(write(fds[1], "pół", 5) == 5);
    QVERIFY(!drainPipe(fds[0], bytes));
    QCOMPARE(bytes, std::string("pół"));
    const std::string big(10000, 'z');
    QVERIFY(write(fds[1], big.data(), big.size()) == ssize_t(big.size()));
    close(fds[1]);
    QVERIFY(drainPipe(fds[0], bytes));
    QCOMPARE(bytes, "pół" + big);
    close(fds[0]);
    std::string none;
    QVERIFY(drainPipe(fds[0], none)); // (a closed fd: failed, it ends)
    QVERIFY(none.empty());
}

// Atrament's actions as Wayland's (copy 1, move 2; link has none) and back (ask: none), the
// preferred of a set.
void TestAtramentWayland::dropActionsOnWayland()
{
    QCOMPARE(waylandActions(dropActions({DropAction::Copy})), 1u);
    QCOMPARE(waylandActions(dropActions({DropAction::Move})), 2u);
    QCOMPARE(waylandActions(dropActions({DropAction::Copy, DropAction::Move, DropAction::Link})), 3u);
    QCOMPARE(waylandActions(dropActions({DropAction::Link})), 0u);
    QCOMPARE(dropActionsOf(1), DropActions(DropAction::Copy));
    QCOMPARE(dropActionsOf(2), DropActions(DropAction::Move));
    QCOMPARE(dropActionsOf(7), dropActions({DropAction::Copy, DropAction::Move}));
    QCOMPARE(dropActionsOf(4), DropActions(0));
    QCOMPARE(preferredAction(dropActions({DropAction::Copy, DropAction::Move})), DropAction::Copy);
    QCOMPARE(preferredAction(dropActions({DropAction::Move})), DropAction::Move);
    QCOMPARE(preferredAction(dropActions({DropAction::Link})), DropAction::None);
    QCOMPARE(preferredAction(0), DropAction::None);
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
        // (The platform's window first: the App's Window goes before it, as in the tests above.)
        WindowOptions options;
        options.size = {320, 200};
        std::unique_ptr<PlatformWindow> host = shared->openWindow(options);
        App app{shared, loadFonts()};
        Entity<Probe> probe = app.newEntity<Probe>();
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
    qputenv("BRULION_ATRAMENT_RENDERER", "cpu");
#endif
}

// Nothing said (no BRULION_ATRAMENT_RENDERER): where an adapter is, every frame is the GPU's; where
// none is, the CPU renderer's in shm buffers — the window is drawn either way.
void TestAtramentWayland::gpuByDefaultOnHeadlessWeston()
{
    if (QStandardPaths::findExecutable(u"weston"_s).isEmpty())
        QSKIP("no weston on PATH (nix shell nixpkgs#weston)");
    // (Asked before the window: a second device made beside a window's swap chain may wait.)
#if defined(ATRAMENT_WAYLAND_WEBGPU)
    const bool adapter = bool(WebGpuDevice::create());
#else
    const bool adapter = false;
#endif
    HeadlessWeston compositor;
    compositor.glRenderer = true;
    QVERIFY2(compositor.start(), compositor.process.readAll().constData());
    qunsetenv("BRULION_ATRAMENT_RENDERER");
    std::unique_ptr<WaylandPlatform> platform = WaylandPlatform::connect(compositor.socket.toLocal8Bit().constData());
    QVERIFY2(platform, compositor.process.readAll().constData());
    auto shared = std::shared_ptr<WaylandPlatform>(platform.release());
    {
        // (The platform's window first: the App's Window goes before it, as in the tests above.)
        WindowOptions options;
        options.size = {320, 200};
        std::unique_ptr<PlatformWindow> host = shared->openWindow(options);
        App app{shared, loadFonts()};
        Entity<Probe> probe = app.newEntity<Probe>();
        app.openWindow(*host, probe);
        QVERIFY(shared->runUntil([&] { return shared->framesPresented() >= 1; }, std::chrono::seconds(10)));
        const int before = shared->framesPresented();
        probe.update(app, [](Probe &p, Context<Probe> &c) {
            ++p.clicks;
            c.notify();
        });
        QVERIFY(shared->runUntil([&] { return shared->framesPresented() > before; }, std::chrono::seconds(10)));
        if (adapter) {
            QCOMPARE(shared->gpuFramesPresented(), shared->framesPresented());
            QCOMPARE(shared->buffersMade(), 0);
        } else {
            QCOMPARE(shared->gpuFramesPresented(), 0);
            QVERIFY(shared->buffersMade() > 0);
        }
    }
    qputenv("BRULION_ATRAMENT_RENDERER", "cpu");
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
        env.remove(u"DBUS_SESSION_BUS_ADDRESS"_s); // (no screen reader's bus: the user's own stays out)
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
