#include "android/androidplatform.h"

#include "android/androidframe.h"
#include "base/color.h"

#include <android/choreographer.h>
#include <android/log.h>
#include <android/looper.h>
#include <android/native_window.h>
#include <unistd.h>

#include <algorithm>
#include <cmath>
#include <cstring>

namespace brulion::atrament::droid {

static_assert(sizeof(Pixel) == 4, "a raster pixel is one RGBA8 word, as WINDOW_FORMAT_RGBA_8888");

// --- AndroidPlatform

AndroidPlatform::AndroidPlatform() = default;
AndroidPlatform::~AndroidPlatform() = default;

std::unique_ptr<PlatformWindow> AndroidPlatform::openWindow(const WindowOptions &)
{
    return std::make_unique<AndroidWindow>();
}

void AndroidPlatform::post(std::function<void()> task)
{
    m_loop.post(std::move(task)); // (from any thread: a media player's frames, a probe's answer)
}

TimerId AndroidPlatform::postDelayed(std::chrono::milliseconds delay, std::function<void()> task)
{
    return m_loop.postDelayed(delay, std::move(task));
}

void AndroidPlatform::cancel(TimerId timer)
{
    m_loop.cancel(timer);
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
    const bool gpu = m_gpu.present(NativeSurface{NativeSurface::Android{m_surface}}, scene, atlas, m_widthPx,
                                   m_heightPx, white());
    if ((gpu || drawIntoWindow(scene, atlas)) && m_frames++ == 0)
        __android_log_print(ANDROID_LOG_INFO, "Atrament", "first frame: %dx%d px at %.2f px/dp%s", m_widthPx,
                            m_heightPx, double(m_density), gpu ? " (GPU)" : "");
}

// The CPU renderer's frame into the window's buffer: straight into it when it is the renderer's
// pixel, else drawn apart and copied. The whole frame is asked for (the platform's frames are whole);
// the lock answers what to draw, the rest copied back from the frame before by the system.
bool AndroidWindow::drawIntoWindow(const Scene &scene, Atlas &atlas)
{
    const int w = m_widthPx;
    const int h = m_heightPx;
    ARect dirty{0, 0, w, h};
    ANativeWindow_Buffer buffer{};
    if (ANativeWindow_setBuffersGeometry(m_surface, w, h, WINDOW_FORMAT_RGBA_8888) != 0
        || ANativeWindow_lock(m_surface, &buffer, &dirty) != 0)
        return false;
    if (const std::optional<RasterView> view =
                directView({buffer.bits, buffer.width, buffer.height, buffer.stride, buffer.format}, w, h)) {
        m_target = RasterTarget{}; // (no frame of its own, no copy)
        m_renderer.render(scene, atlas, *view, white(),
                          damageOf(dirty.left, dirty.top, dirty.right, dirty.bottom, w, h));
    } else {
        drawAndCopy(scene, atlas, buffer);
    }
    ANativeWindow_unlockAndPost(m_surface);
    return true;
}

// (Another pixel format, or a buffer not yet the frame's size: the whole frame drawn apart, then
// copied row by row.)
void AndroidWindow::drawAndCopy(const Scene &scene, Atlas &atlas, const ANativeWindow_Buffer &buffer)
{
    const int w = m_widthPx;
    const int h = m_heightPx;
    if (m_target.width != w || m_target.height != h)
        m_target.resize(w, h);
    m_renderer.render(scene, atlas, m_target, white());
    const int rows = std::min(h, buffer.height);
    const std::size_t rowBytes = std::size_t(std::min(w, buffer.width)) * sizeof(Pixel);
    auto *out = static_cast<std::uint8_t *>(buffer.bits);
    for (int y = 0; y < rows; ++y)
        std::memcpy(out + std::size_t(y) * std::size_t(buffer.stride) * 4,
                    &m_target.pixels[std::size_t(y) * std::size_t(w)], rowBytes);
}

void AndroidWindow::trimMemory()
{
    m_target = RasterTarget{};
}

} // namespace brulion::atrament::droid
