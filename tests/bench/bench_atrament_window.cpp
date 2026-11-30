// bench_atrament_window — bench_atrament_page's 1 000-block page drawn by Atrament in a real
// window, measured the way docs/GPUI-EVALUATION.md measures its GPUI prototype (the same
// scenario, the same JSON lines), so the two frameworks compare on one machine:
//
//   bench_atrament_window --export-md FILE           the page's Markdown (the GPUI prototype reads it)
//   bench_atrament_window --screenshot FILE.png [--row N]
//                                                    the test platform's CPU renderer at 1280 × 800
//   bench_atrament_window --host wayland|qt [--json FILE]
//       wayland: Atrament's own Wayland platform (no Qt in the window path), the CPU renderer
//                into wl_shm buffers (BRULION_ATRAMENT_RENDERER=gpu: the WebGPU renderer);
//       qt:      a QQuickWindow with an AtramentItem, the QRhi GPU renderer
//                (BRULION_ATRAMENT_RENDERER=cpu: the CPU renderer into a texture).
//
// The scenario (one window of 1280 × 800):
//   1. an empty window, 30 frames → memory "empty";
//   2. the page opened (PageView over PageController's model) → memory "opened", the time from
//      the page set to its first frame presented;
//   3. a pass through the page in programmatic scroll steps of 120 px (ListHandle::scrollBy, as
//      the GPUI prototype's ListState::scroll_by), each step injected right after the previous
//      frame was presented → per step: input → presented, the frame's work, its scene (render,
//      layout, prepaint, paint) and its present (raster + buffer commit; wayland only) → memory
//      "pass1";
//   4. the same again from the top → "pass2";
//   5. block 500 edited, 39 keystrokes (Polish letters) each sent through the window's input
//      dispatch → per key: input → presented.
// Memory: /proc/self/smaps_rollup (Rss, Pss, Private_*) and glibc's heap in use (mallinfo2).
// CPU: the process's user + system time over a pass, per step (every thread: Qt's render thread too).
#include "atramentbenchpage.h"
#include "blocklistmodel.h"
#include "fakeeditorhost.h"
#include "pagecontroller.h"
#include "pageview.h"
#include "qt/qthost.h"
#include "ui/testplatform.h"
#if __has_include("wayland/waylandplatform.h") && defined(BRULION_BENCH_WAYLAND)
#include "wayland/waylandplatform.h"
#define BENCH_HAS_WAYLAND 1
#endif

#include <QFile>
#include <QGuiApplication>
#include <QImage>
#include <QQuickWindow>
#include <QTimer>

#include <linux/perf_event.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <unistd.h>

#include <algorithm>
#include <atomic>
#include <clocale>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <functional>
#include <map>
#include <optional>
#include <sstream>
#include <string>
#include <vector>

#if defined(__GLIBC__)
#include <malloc.h>
#endif

using namespace brulion;
using namespace brulion::editor;
using namespace brulion::editor::atr;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
using Clock = std::chrono::steady_clock;

namespace {

constexpr int Blocks = 1000;
const Clock::time_point MainStarted = Clock::now(); // (static initialisation: main()'s start)
constexpr float Step = 120;
constexpr int EditedRow = 500;
const std::u16string Typed = u"zażółć gęślą jaźń pchnąć w tę łódź jeża";

double ms(Clock::duration d)
{
    return std::chrono::duration<double, std::milli>(d).count();
}

// --- what the run measures

struct Memory {
    long rssKb = 0, pssKb = 0, privateKb = 0;
    double heapKb = 0;
};

Memory memoryNow()
{
    Memory m;
    std::ifstream f("/proc/self/smaps_rollup");
    std::string line;
    while (std::getline(f, line)) { // (the first line is the address range)
        std::istringstream fields(line);
        std::string key;
        long value = 0;
        if (!(fields >> key >> value))
            continue;
        if (key == "Rss:")
            m.rssKb = value;
        else if (key == "Pss:")
            m.pssKb = value;
        else if (key == "Private_Clean:" || key == "Private_Dirty:")
            m.privateKb += value;
    }
#if defined(__GLIBC__)
    m.heapKb = double(mallinfo2().uordblks) / 1024;
#endif
    return m;
}

double cpuMsNow()
{
    rusage u {};
    getrusage(RUSAGE_SELF, &u);
    return double(u.ru_utime.tv_sec + u.ru_stime.tv_sec) * 1e3 + double(u.ru_utime.tv_usec + u.ru_stime.tv_usec) / 1e3;
}

// The calling (GUI) thread's user-space instructions: work independent of the CPU's clock
// (perf_event_paranoid 2 allows counting one's own threads).
class ThreadInstructions {
public:
    ThreadInstructions()
    {
        perf_event_attr a {};
        a.type = PERF_TYPE_HARDWARE;
        a.size = sizeof a;
        a.config = PERF_COUNT_HW_INSTRUCTIONS;
        a.exclude_kernel = 1;
        a.exclude_hv = 1;
        m_fd = int(syscall(SYS_perf_event_open, &a, 0, -1, -1, 0));
    }
    ~ThreadInstructions()
    {
        if (m_fd >= 0)
            close(m_fd);
    }
    double now() const
    {
        long long v = 0;
        return m_fd >= 0 && read(m_fd, &v, sizeof v) == sizeof v ? double(v) : 0;
    }

private:
    int m_fd = -1;
};

std::string stats(std::vector<double> v)
{
    if (v.empty())
        return "null";
    std::sort(v.begin(), v.end());
    auto q = [&](double p) { return v[std::min(v.size() - 1, std::size_t(p * double(v.size() - 1) + 0.5))]; };
    char buf[160];
    std::snprintf(buf, sizeof buf, R"({"n":%zu,"p50":%.3f,"p95":%.3f,"max":%.3f})", v.size(), q(0.5), q(0.95), v.back());
    return buf;
}

// One frame as the platform saw it: wayland from the frame callback (its start) through the
// scene to the buffer committed (the present); qt only the render thread's part (its render
// pass recorded and submitted until the swap: the present), the GUI thread's not seen.
struct FrameTimes {
    std::optional<Clock::time_point> frameStart;
    Clock::time_point presentStart, presentEnd;
    double sceneInsns = 0, presentInsns = 0; // the GUI thread's (wayland)
};

// --- the views

// The window's root: nothing, then the page.
struct Root {
    std::optional<at::Entity<PageView>> page;
    explicit Root(at::Context<Root> &) { }
    at::AnyElement render(at::Window &, at::Context<Root> &)
    {
        if (page)
            return at::div().sizeFull().child(page->intoElement());
        return at::div().sizeFull().bg(at::white());
    }
};

// --- the scenario, driven by the frames the platform presents

class Driver {
public:
    // The platform glue calls presented() after each frame shown (with its times where the
    // platform knows them); the driver asks for the next frame through `window().refresh()`.
    Driver(at::App &app, std::function<at::Window &()> window, std::function<void()> finished)
        : m_app(app), m_window(std::move(window)), m_finished(std::move(finished))
    {
        m_host.setFile(u"Strona.md"_s, bench::atramentBenchPage(Blocks));
        m_controller.setNow(u"2026-11-27 10:00"_s);
        m_controller.setSaveDelay(1000000);
        m_controller.setHost(&m_host);
        m_controller.setPath(u"Strona.md"_s);
        m_root = m_app.newEntity<Root>();
    }
    const at::Entity<Root> &root() const { return m_root; }
    std::string json() const { return m_out.str(); }
    void setPlatformName(std::function<std::string()> name) { m_platform = std::move(name); }

    void presented(std::optional<FrameTimes> times)
    {
        const Clock::time_point now = Clock::now();
        if (++m_frames == 1)
            m_out << R"({"event":"start","main_to_first_frame_ms":)" << ms((times ? times->presentEnd : now) - MainStarted)
                  << "}\n";
        switch (m_phase) {
        case Phase::Empty:
            if (m_frames >= 30) {
                memory("empty");
                openPage();
            } else
                m_window().refresh();
            break;
        case Phase::Settle:
            if (!m_firstPageFrame) {
                m_firstPageFrame = true;
                m_out << R"({"event":"open","page_to_first_frame_ms":)"
                      << ms((times ? times->presentEnd : now) - m_openedAt) << "}\n";
            }
            if (++m_settle >= 10) {
                auto next = std::move(m_afterSettle);
                next();
            } else
                m_window().refresh();
            break;
        case Phase::Pass:
            record(now, times);
            if (!step())
                endPass();
            break;
        case Phase::Typing:
            m_latency.push_back(ms((times ? times->presentEnd : now) - m_injected));
            if (m_typed < Typed.size())
                typeOne();
            else
                finish();
            break;
        case Phase::Done:
            break;
        }
    }

private:
    enum class Phase { Empty, Settle, Pass, Typing, Done };

    void memory(const char *at)
    {
        const Memory m = memoryNow();
        m_out << R"({"event":"memory","at":")" << at << R"(","rss_kb":)" << m.rssKb << R"(,"pss_kb":)" << m.pssKb
              << R"(,"private_kb":)" << m.privateKb << R"(,"heap_kb":)" << m.heapKb << "}\n";
    }
    void openPage()
    {
        m_openedAt = Clock::now();
        settleThen([this] {
            memory("opened");
            startPass("pass1");
        });
        PageController *ctl = &m_controller;
        m_root.update(m_app, [ctl](Root &r, at::Context<Root> &cx) {
            r.page = cx.newEntity<PageView>(ctl->blocks());
            r.page->update(cx.app(), [ctl](PageView &v, at::Context<PageView> &pcx) {
                PageMetrics m = v.metrics();
                m.contentX = 240;
                m.contentWidth = 760;
                m.gutter = m.arrowColumn + m.bulletColumn;
                v.setStyle(m, v.palette());
                v.setController(ctl, pcx);
            });
            cx.notify();
        });
    }
    void startPass(const char *name)
    {
        m_phase = Phase::Pass;
        m_pass = name;
        m_latency.clear();
        m_work.clear();
        m_scene.clear();
        m_present.clear();
        m_sceneInsns.clear();
        m_presentInsns.clear();
        m_cpuAtStart = cpuMsNow();
        m_insnsAtStart = m_insns.now();
        m_steps = 0;
        if (!step())
            endPass();
    }
    // Scrolls one step; false: the page's end (nothing moved).
    bool step()
    {
        bool moved = false;
        m_root.read(m_app).page->update(m_app, [&moved](PageView &v, at::Context<PageView> &cx) {
            moved = v.handle().scrollBy(Step);
            if (moved)
                cx.notify();
        });
        if (!moved)
            return false;
        ++m_steps;
        m_injected = Clock::now();
        m_window().refresh();
        return true;
    }
    void record(Clock::time_point now, const std::optional<FrameTimes> &t)
    {
        m_latency.push_back(ms((t ? t->presentEnd : now) - m_injected));
        if (t) {
            if (t->frameStart) {
                m_work.push_back(ms(t->presentEnd - std::max(*t->frameStart, m_injected)));
                m_scene.push_back(ms(t->presentStart - *t->frameStart));
                m_sceneInsns.push_back(t->sceneInsns / 1e6);
                m_presentInsns.push_back(t->presentInsns / 1e6);
            }
            m_present.push_back(ms(t->presentEnd - t->presentStart));
        }
    }
    void endPass()
    {
        const double cpu = cpuMsNow() - m_cpuAtStart;
        m_out << R"({"event":"pass","name":")" << m_pass << R"(","steps":)" << m_steps << R"(,"input_to_present_ms":)"
              << stats(m_latency) << R"(,"work_ms":)" << stats(m_work) << R"(,"scene_ms":)" << stats(m_scene)
              << R"(,"present_ms":)" << stats(m_present) << R"(,"scene_minsns":)" << stats(m_sceneInsns)
              << R"(,"present_minsns":)" << stats(m_presentInsns) << R"(,"cpu_ms_per_step":)"
              << (m_steps ? cpu / m_steps : 0) << R"(,"ui_thread_minsns_per_step":)"
              << (m_steps ? (m_insns.now() - m_insnsAtStart) / 1e6 / m_steps : 0) << "}\n";
        memory(m_pass.c_str());
        if (m_pass == "pass1") {
            m_root.read(m_app).page->update(m_app, [](PageView &v, at::Context<PageView> &cx) {
                v.handle().scrollToRow(0);
                cx.notify();
            });
            settleThen([this] { startPass("pass2"); });
            return;
        }
        m_root.read(m_app).page->update(m_app, [](PageView &v, at::Context<PageView> &cx) {
            v.handle().scrollToRow(EditedRow - 5);
            cx.notify();
        });
        m_controller.startEditing(EditedRow, -1);
        settleThen([this] { startTyping(); });
    }
    // Ten more frames (each asked for), then `next`.
    void settleThen(std::function<void()> next)
    {
        m_phase = Phase::Settle;
        m_settle = 0;
        m_afterSettle = std::move(next);
        m_window().refresh();
    }
    void startTyping()
    {
        m_phase = Phase::Typing;
        m_latency.clear();
        m_typed = 0;
        typeOne();
    }
    void typeOne()
    {
        at::Keystroke k;
        k.keyChar = Typed.substr(m_typed, 1);
        k.key = k.keyChar == u" " ? std::u16string(u"space") : k.keyChar;
        ++m_typed;
        at::KeyDownEvent down;
        down.keystroke = k;
        m_injected = Clock::now();
        m_window().dispatchInput(down);
        m_window().refresh();
    }
    void finish()
    {
        m_phase = Phase::Done;
        const QString text = m_controller.blocks()->editTextAt(EditedRow);
        m_out << R"({"event":"typing","row":)" << EditedRow << R"(,"keys":)" << Typed.size()
              << R"(,"input_to_present_ms":)" << stats(m_latency) << R"(,"typed_ok":)"
              << (text.endsWith(u"łódź jeża"_s) ? "true" : "false") << "}\n";
        m_out << R"({"event":"done","framework":"atrament","platform":")" << m_platform() << R"(","frames":)" << m_frames
              << "}\n";
        m_finished();
    }

private:
    at::App &m_app;
    std::function<at::Window &()> m_window;
    std::function<void()> m_finished;
    FakeEditorHost m_host;
    PageController m_controller;
    at::Entity<Root> m_root;
    std::ostringstream m_out;
    std::function<std::string()> m_platform;
    Phase m_phase = Phase::Empty;
    int m_frames = 0;
    int m_settle = 0;
    bool m_firstPageFrame = false;
    Clock::time_point m_openedAt, m_injected;
    std::string m_pass;
    std::function<void()> m_afterSettle;
    std::vector<double> m_latency, m_work, m_scene, m_present, m_sceneInsns, m_presentInsns;
    double m_cpuAtStart = 0;
    ThreadInstructions m_insns;
    double m_insnsAtStart = 0;
    int m_steps = 0;
    std::size_t m_typed = 0;
};

#if defined(BENCH_HAS_WAYLAND)
// A platform window that times its frames: the frame callback's start, the present's start and end.
class TimedWindow final : public at::PlatformWindow {
public:
    explicit TimedWindow(std::unique_ptr<at::PlatformWindow> inner) : m_inner(std::move(inner)) { }
    at::Size contentSize() const override { return m_inner->contentSize(); }
    float scaleFactor() const override { return m_inner->scaleFactor(); }
    at::Point mousePosition() const override { return m_inner->mousePosition(); }
    at::Modifiers modifiers() const override { return m_inner->modifiers(); }
    bool isActive() const override { return m_inner->isActive(); }
    void requestFrame() override { m_inner->requestFrame(); }
    void requestAnimationFrame() override { m_inner->requestAnimationFrame(); }
    void present(const at::Scene &scene, at::Atlas &atlas) override
    {
        m_times.presentStart = Clock::now();
        const double i1 = m_insns.now();
        m_times.sceneInsns = i1 - m_frameInsns;
        m_inner->present(scene, atlas);
        m_times.presentInsns = m_insns.now() - i1;
        m_times.presentEnd = Clock::now();
        m_presented = true;
    }
    void setCursor(at::CursorStyle c) override { m_inner->setCursor(c); }
    void inputStateChanged() override { m_inner->inputStateChanged(); }
    // After Window set this wrapper's callbacks: the inner window calls them, the frame timed.
    // `atFrameStart` gets the previous frame's times at the next frame's signal, before it is
    // drawn — where the GPUI prototype acts (Window::on_next_frame) — and a presented frame asks
    // for the next signal, so the scenario keeps ticking at the compositor's rate.
    void forward(std::function<void(const FrameTimes &)> atFrameStart)
    {
        Callbacks c = callbacks();
        std::function<void()> frame = c.frame;
        c.frame = [this, frame, atFrameStart] {
            if (m_pending) {
                m_pending = false;
                atFrameStart(m_times);
            }
            m_presented = false;
            m_times.frameStart = Clock::now();
            m_frameInsns = m_insns.now();
            frame();
            if (m_presented) {
                m_pending = true;
                m_inner->requestFrame();
            }
        };
        m_inner->setCallbacks(std::move(c));
    }

private:
    std::unique_ptr<at::PlatformWindow> m_inner;
    FrameTimes m_times;
    bool m_presented = false;
    bool m_pending = false;
    ThreadInstructions m_insns;
    double m_frameInsns = 0;
};

int runWayland(const char *jsonPath)
{
    auto platform = std::shared_ptr<at::wayland::WaylandPlatform>(at::wayland::WaylandPlatform::connect());
    if (!platform) {
        std::fprintf(stderr, "bench_atrament_window: no Wayland compositor\n");
        return 2;
    }
    at::App app(platform, bench::atramentBenchFonts());
    TimedWindow host(platform->openWindow({u"Atrament — strona", {1280, 800}}));
    at::Window *window = nullptr;
    bool done = false;
    Driver d(app, [&]() -> at::Window & { return *window; }, [&] { done = true; });
    d.setPlatformName([&] { return std::string(platform->gpuFramesPresented() > 0 ? "wayland-gpu" : "wayland-cpu"); });
    window = &app.openWindow(host, d.root());
    host.forward([&d](const FrameTimes &t) { d.presented(t); });
    const bool ok = platform->runUntil([&] { return done; }, std::chrono::minutes(5));
    std::fputs(d.json().c_str(), stdout);
    if (jsonPath) {
        std::ofstream(jsonPath) << d.json();
    }
    app.closeWindow(*window);
    return ok ? 0 : 1;
}
#endif

int runQt(int argc, char **argv, const char *jsonPath)
{
    QGuiApplication qapp(argc, argv);
    std::setlocale(LC_NUMERIC, "C"); // (the JSON's decimal points, whatever the user's locale)
    auto platform = std::make_shared<at::QtPlatform>();
    at::App app(platform, bench::atramentBenchFonts());
    QQuickWindow quick;
    quick.setTitle(u"Atrament — strona"_s);
    quick.resize(1280, 800);
    quick.setColor(Qt::white);
    auto *item = new at::AtramentItem(quick.contentItem());
    item->setSize(quick.size());
    bool done = false;
    Driver d(app, [&]() -> at::Window & { return *item->atramentWindow(); }, [&] { done = true; });
    item->attach(app, at::AnyView { d.root().id(), &at::renderView<Root> });
    d.setPlatformName([&] {
        return std::string(item->usesGpuRenderer() ? "qt-gpu-api" : "qt-cpu-api")
               + std::to_string(int(quick.rendererInterface()->graphicsApi()));
    });
    // The render thread's part of a frame: its render pass to the swap, measured there (the
    // next frame's beforeRendering may come before the GUI thread reads it).
    std::atomic<Clock::rep> renderStart { 0 }, renderTook { 0 };
    QObject::connect(&quick, &QQuickWindow::beforeRendering, &quick,
                     [&] { renderStart = Clock::now().time_since_epoch().count(); }, Qt::DirectConnection);
    QObject::connect(&quick, &QQuickWindow::frameSwapped, &quick,
                     [&] { renderTook = Clock::now().time_since_epoch().count() - renderStart.load(); },
                     Qt::DirectConnection);
    QObject::connect(&quick, &QQuickWindow::frameSwapped, item, [&] {
        if (done)
            return;
        FrameTimes t; // (the swap's time is this slot's: queued right after it)
        t.presentEnd = Clock::now();
        t.presentStart = t.presentEnd - Clock::duration(renderTook.load());
        d.presented(t);
        if (done)
            QTimer::singleShot(0, &qapp, [&] { qapp.quit(); });
    }, Qt::QueuedConnection);
    QTimer::singleShot(std::chrono::minutes(5), &qapp, [&] { qapp.exit(1); });
    quick.show();
    const int result = qapp.exec();
    std::fputs(d.json().c_str(), stdout);
    if (jsonPath)
        std::ofstream(jsonPath) << d.json();
    delete item;
    return result == 0 && done ? 0 : 1;
}

// The page drawn once by the test platform's CPU renderer, saved as a PNG (the side-by-side
// screenshots); `row` scrolled to the top first.
int screenshot(const char *path, int row)
{
    auto platform = std::make_shared<at::TestPlatform>();
    at::App app(platform, bench::atramentBenchFonts());
    at::TestWindow &tw = platform->newWindow({1280, 800}, 1);
    tw.setRasterize(true);
    Driver d(app, [&]() -> at::Window & { return *app.windows().front(); }, [] { });
    app.openWindow(tw, d.root());
    tw.settle();
    // The driver's own steps, without its frame loop: the page opened, scrolled to `row`.
    FakeEditorHost host;
    PageController controller;
    host.setFile(u"Strona.md"_s, bench::atramentBenchPage(Blocks));
    controller.setNow(u"2026-11-27 10:00"_s);
    controller.setSaveDelay(1000000);
    controller.setHost(&host);
    controller.setPath(u"Strona.md"_s);
    auto view = app.newEntity<PageView>(controller.blocks());
    view.update(app, [&](PageView &v, at::Context<PageView> &cx) {
        PageMetrics m = v.metrics();
        m.contentX = 240;
        m.contentWidth = 760;
        m.gutter = m.arrowColumn + m.bulletColumn;
        v.setStyle(m, v.palette());
        v.setController(&controller, cx);
        if (row > 0)
            v.handle().scrollToRow(std::size_t(row));
    });
    at::TestWindow &shot = platform->newWindow({1280, 800}, 1);
    shot.setRasterize(true);
    app.openWindow(shot, view);
    shot.settle();
    const at::RasterTarget &img = shot.image();
    QImage out(img.width, img.height, QImage::Format_RGBA8888_Premultiplied);
    for (int y = 0; y < img.height; ++y)
        std::memcpy(out.scanLine(y), &img.pixels[std::size_t(y) * std::size_t(img.width)], std::size_t(img.width) * 4);
    return out.convertToFormat(QImage::Format_RGB32).save(QString::fromUtf8(path)) ? 0 : 1;
}

const char *option(int argc, char **argv, const char *name)
{
    for (int i = 1; i + 1 < argc; ++i)
        if (std::strcmp(argv[i], name) == 0)
            return argv[i + 1];
    return nullptr;
}

} // namespace

int main(int argc, char **argv)
{
    if (const char *path = option(argc, argv, "--export-md")) {
        QFile f(QString::fromUtf8(path));
        if (!f.open(QIODevice::WriteOnly))
            return 1;
        f.write(bench::atramentBenchPage(Blocks).toUtf8());
        return 0;
    }
    if (const char *path = option(argc, argv, "--screenshot")) {
        QGuiApplication qapp(argc, argv); // (QImage's PNG writer)
        const char *row = option(argc, argv, "--row");
        return screenshot(path, row ? std::atoi(row) : 0);
    }
    const char *platform = option(argc, argv, "--host");
    const char *json = option(argc, argv, "--json");
    if (platform && std::strcmp(platform, "qt") == 0)
        return runQt(argc, argv, json);
#if defined(BENCH_HAS_WAYLAND)
    if (platform && std::strcmp(platform, "wayland") == 0)
        return runWayland(json);
#endif
    std::fprintf(stderr, "usage: bench_atrament_window --export-md FILE | --screenshot FILE.png [--row N] | "
                         "--host wayland|qt [--json FILE]\n");
    return 2;
}
