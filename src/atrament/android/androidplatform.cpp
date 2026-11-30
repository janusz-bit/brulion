#include "android/androidplatform.h"

#include "base/color.h"

#include <android/choreographer.h>
#include <android/log.h>
#include <android/looper.h>
#include <android/native_window.h>
#include <sys/eventfd.h>
#include <sys/timerfd.h>
#include <unistd.h>

#include <algorithm>
#include <cmath>
#include <cstring>

namespace brulion::atrament::droid {

static_assert(sizeof(Pixel) == 4, "a raster pixel is one RGBA8 word, as WINDOW_FORMAT_RGBA_8888");

// --- AndroidPlatform

AndroidPlatform::AndroidPlatform() : m_looper(ALooper_forThread())
{
    m_taskFd = eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC);
    m_timerFd = timerfd_create(CLOCK_MONOTONIC, TFD_NONBLOCK | TFD_CLOEXEC);
    if (m_looper) {
        ALooper_acquire(m_looper);
        ALooper_addFd(m_looper, m_taskFd, ALOOPER_POLL_CALLBACK, ALOOPER_EVENT_INPUT, &AndroidPlatform::onTasks, this);
        ALooper_addFd(m_looper, m_timerFd, ALOOPER_POLL_CALLBACK, ALOOPER_EVENT_INPUT, &AndroidPlatform::onTimer, this);
    }
}

AndroidPlatform::~AndroidPlatform()
{
    if (m_looper) {
        ALooper_removeFd(m_looper, m_taskFd);
        ALooper_removeFd(m_looper, m_timerFd);
        ALooper_release(m_looper);
    }
    close(m_taskFd);
    close(m_timerFd);
}

std::unique_ptr<PlatformWindow> AndroidPlatform::openWindow(const WindowOptions &)
{
    return std::make_unique<AndroidWindow>();
}

void AndroidPlatform::post(std::function<void()> task)
{
    // (From any thread: a media player's frames, a probe's answer.)
    {
        const std::lock_guard lock(m_tasksLock);
        m_tasks.push_back(std::move(task));
    }
    const std::uint64_t one = 1;
    [[maybe_unused]] const ssize_t written = write(m_taskFd, &one, sizeof one);
}

int AndroidPlatform::onTasks(int fd, int, void *data)
{
    std::uint64_t count = 0;
    [[maybe_unused]] const ssize_t got = read(fd, &count, sizeof count);
    static_cast<AndroidPlatform *>(data)->runTasks();
    return 1; // keep watching
}

void AndroidPlatform::runTasks()
{
    // Tasks posted while these run wait for the next round (never inside the call).
    std::vector<std::function<void()>> tasks;
    {
        const std::lock_guard lock(m_tasksLock);
        tasks.swap(m_tasks);
    }
    for (auto &task : tasks)
        task();
}

TimerId AndroidPlatform::postDelayed(std::chrono::milliseconds delay, std::function<void()> task)
{
    const TimerId id = m_nextTimer++;
    m_timers.emplace(id, Timer{now() + std::max(delay, std::chrono::milliseconds(0)), std::move(task)});
    armTimer();
    return id;
}

void AndroidPlatform::cancel(TimerId timer)
{
    m_timers.erase(timer);
    armTimer();
}

void AndroidPlatform::armTimer()
{
    itimerspec spec{};
    if (!m_timers.empty()) {
        const auto nearest = std::ranges::min_element(m_timers, {}, [](const auto &t) { return t.second.due; });
        const auto wait = std::max(std::chrono::nanoseconds(1), std::chrono::nanoseconds(nearest->second.due - now()));
        spec.it_value.tv_sec = time_t(wait.count() / 1'000'000'000);
        spec.it_value.tv_nsec = long(wait.count() % 1'000'000'000);
    }
    timerfd_settime(m_timerFd, 0, &spec, nullptr); // (all zero: disarmed)
}

int AndroidPlatform::onTimer(int fd, int, void *data)
{
    std::uint64_t expirations = 0;
    [[maybe_unused]] const ssize_t got = read(fd, &expirations, sizeof expirations);
    static_cast<AndroidPlatform *>(data)->runDueTimers();
    return 1;
}

void AndroidPlatform::runDueTimers()
{
    const auto t = now();
    std::vector<std::function<void()>> due;
    for (auto it = m_timers.begin(); it != m_timers.end();) {
        if (it->second.due <= t) {
            due.push_back(std::move(it->second.task));
            it = m_timers.erase(it);
        } else {
            ++it;
        }
    }
    armTimer();
    for (auto &task : due)
        task();
}

void AndroidPlatform::writeClipboard(std::u16string_view text)
{
    if (clipboardWriter)
        clipboardWriter(text);
    else
        m_ownClipboard = std::u16string(text);
}

std::optional<std::u16string> AndroidPlatform::readClipboard()
{
    return clipboardReader ? clipboardReader() : m_ownClipboard;
}

bool AndroidPlatform::pickFiles(const FilePickRequest &request, std::function<void(std::vector<std::string>)> done)
{
    const int id = m_nextPick++;
    if (!picker || !picker(id, request))
        return false;
    m_picks.emplace(id, std::move(done));
    return true;
}

void AndroidPlatform::pickAnswered(int request, std::vector<std::string> chosen)
{
    const auto it = m_picks.find(request);
    if (it == m_picks.end())
        return;
    auto done = std::move(it->second);
    m_picks.erase(it);
    // (Later, on the main thread, never inside the call that answers.)
    post([done = std::move(done), chosen = std::move(chosen)]() mutable { done(std::move(chosen)); });
}

void AndroidPlatform::setGestureValues(float touchSlopDp, std::chrono::milliseconds doubleTap,
                                       std::chrono::milliseconds longPress)
{
    m_touchSlop = touchSlopDp;
    m_doubleTap = doubleTap;
    m_longPress = longPress;
}

// --- AndroidWindow

struct AndroidWindow::VsyncPending {
    AndroidWindow *window;
    std::shared_ptr<bool> alive;
};

AndroidWindow::~AndroidWindow()
{
    *m_alive = false;
    setSurface(nullptr);
}

void AndroidWindow::setSurface(ANativeWindow *surface)
{
    if (m_surface == surface)
        return;
    m_gpu.reset(); // (its WebGPU surface on the old window goes before the window)
    if (m_surface)
        ANativeWindow_release(m_surface);
    m_surface = surface;
    if (m_surface) {
        ANativeWindow_acquire(m_surface);
        requestFrame(); // a new surface has nothing on it yet
    }
}

void AndroidWindow::setSize(int widthPx, int heightPx, float density)
{
    widthPx = std::max(1, widthPx);
    heightPx = std::max(1, heightPx);
    density = std::max(0.25f, density);
    if (widthPx == m_widthPx && heightPx == m_heightPx && density == m_density)
        return;
    m_widthPx = widthPx;
    m_heightPx = heightPx;
    m_density = density;
    m_size = {float(widthPx) / density, float(heightPx) / density};
    if (m_callbacks.resized)
        m_callbacks.resized();
    requestFrame();
}

void AndroidWindow::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    if (m_callbacks.activeChanged)
        m_callbacks.activeChanged(active);
}

void AndroidWindow::setAppearance(const Appearance &appearance)
{
    if (appearance == m_appearance)
        return;
    m_appearance = appearance;
    __android_log_print(ANDROID_LOG_INFO, "Atrament", "appearance: dark %d, reduced motion %d, text scale %.2f",
                        int(appearance.dark), int(appearance.reducedMotion), double(appearance.textScale));
    if (m_callbacks.appearanceChanged)
        m_callbacks.appearanceChanged();
    requestFrame();
}

bool AndroidWindow::deliver(const PlatformInput &input)
{
    if (const auto *move = std::get_if<MouseMoveEvent>(&input))
        m_pointer = move->position;
    return m_callbacks.input && m_callbacks.input(input);
}

void AndroidWindow::requestFrame()
{
    m_wantFrame = true;
    if (m_vsyncPending || !m_surface)
        return; // (the vsync draws it, or the next surface)
    AChoreographer *choreographer = AChoreographer_getInstance();
    if (!choreographer)
        return;
    m_vsyncPending = true;
    AChoreographer_postFrameCallback(choreographer, &AndroidWindow::onVsync, new VsyncPending{this, m_alive});
}

void AndroidWindow::onVsync(long, void *data)
{
    // (The window outlives no callback: the callback knows whether it is still alive.)
    const std::unique_ptr<VsyncPending> pending(static_cast<VsyncPending *>(data));
    if (!*pending->alive)
        return;
    pending->window->m_vsyncPending = false;
    pending->window->frameNow();
}

void AndroidWindow::frameNow()
{
    if (!m_wantFrame || !m_surface)
        return;
    m_wantFrame = false;
    if (m_callbacks.frame)
        m_callbacks.frame();
}

void AndroidWindow::present(const Scene &scene, Atlas &atlas)
{
    if (!m_surface)
        return;
    const int w = m_widthPx;
    const int h = m_heightPx;
    if (m_gpu.present(NativeSurface{NativeSurface::Android{m_surface}}, scene, atlas, w, h, white())) {
        if (m_frames++ == 0)
            __android_log_print(ANDROID_LOG_INFO, "Atrament", "first frame: %dx%d px at %.2f px/dp (GPU)", w, h,
                                double(m_density));
        return;
    }
    if (m_target.width != w || m_target.height != h)
        m_target.resize(w, h);
    m_renderer.render(scene, atlas, m_target, white());
    if (ANativeWindow_setBuffersGeometry(m_surface, w, h, WINDOW_FORMAT_RGBA_8888) != 0)
        return;
    ANativeWindow_Buffer buffer{};
    if (ANativeWindow_lock(m_surface, &buffer, nullptr) != 0)
        return;
    const int rows = std::min(h, buffer.height);
    const std::size_t rowBytes = std::size_t(std::min(w, buffer.width)) * sizeof(Pixel);
    auto *out = static_cast<std::uint8_t *>(buffer.bits);
    for (int y = 0; y < rows; ++y)
        std::memcpy(out + std::size_t(y) * std::size_t(buffer.stride) * 4,
                    &m_target.pixels[std::size_t(y) * std::size_t(w)], rowBytes);
    ANativeWindow_unlockAndPost(m_surface);
    if (m_frames++ == 0)
        __android_log_print(ANDROID_LOG_INFO, "Atrament", "first frame: %dx%d px at %.2f px/dp", w, h,
                            double(m_density));
}

void AndroidWindow::trimMemory()
{
    m_target = RasterTarget{};
}

} // namespace brulion::atrament::droid
