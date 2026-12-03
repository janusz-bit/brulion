#pragma once
// Atrament's own Android platform (docs/ATRAMENT.md "M4, step 2"), over the NDK, no Qt: everything
// on the main thread — posted tasks and timers through its looper (an eventfd and a timerfd), a
// frame at the Choreographer's vertical blank, the CPU renderer's pixels into the view's surface.
// AtramentView (Kotlin) drives it through JNI (jni.cpp): the surface, the size, the input.
#include "android/androidlooper.h"
#include "gpu/gpupresenter.h"
#include "raster/raster.h"
#include "ui/platform.h"

#include <chrono>
#include <cstdint>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <string>

struct ANativeWindow;
struct ANativeWindow_Buffer;

namespace brulion::atrament::droid {

class AndroidWindow;

class AndroidPlatform final : public Platform {
public:
    // On the main thread (its looper takes the platform's file descriptors).
    AndroidPlatform();
    ~AndroidPlatform() override;
    AndroidPlatform(const AndroidPlatform &) = delete;
    AndroidPlatform &operator=(const AndroidPlatform &) = delete;

    // The view's window (one: an AtramentView is one window).
    std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &options) override;
    void post(std::function<void()> task) override;
    TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) override;
    void cancel(TimerId timer) override;
    std::chrono::steady_clock::time_point now() const override { return std::chrono::steady_clock::now(); }
    void writeClipboard(std::u16string_view text) override;
    std::optional<std::u16string> readClipboard() override;
    std::chrono::milliseconds doubleClickInterval() const override { return m_doubleTap; }
    float touchSlop() const override { return m_touchSlop; }
    std::chrono::milliseconds longPressInterval() const override { return m_longPress; }

    // ViewConfiguration's values (in dp and ms), and the system's clipboard (ClipboardManager).
    void setGestureValues(float touchSlopDp, std::chrono::milliseconds doubleTap, std::chrono::milliseconds longPress);
    // ViewConfiguration's scaled fling velocities, in dp/s.
    void setFlingLimits(FlingLimits limits) { m_fling = limits; }
    FlingLimits flingLimits() const override { return m_fling; }
    // Material's minimum interactive size (Android's accessibility guideline): a press is taken
    // within 48 dp, whatever the element draws.
    float minimumHitSize() const override { return 48; }
    // The system's share sheet (AtramentView's chooser); false without one.
    bool share(const ShareRequest &request) override { return sharer && sharer(request); }
    std::function<bool(const ShareRequest &)> sharer;
    // An app for the URL (AtramentView.openUrl: ACTION_VIEW; never a file: URL, which Android
    // refuses to hand to other apps); false without one.
    bool openUrl(const std::string &url) override { return urlOpener && urlOpener(url); }
    std::function<bool(const std::string &)> urlOpener;
    // Android's ImageDecoder through JNI (AtramentImages.decode), from any thread.
    std::optional<DecodedImage> decodeImage(std::span<const std::uint8_t> bytes, int maxSide) override;
    // ImageDecoder's formats (Android 9+; AVIF from 12, which the app's minimum is not).
    bool decodesImageFormat(std::string_view format) const override
    {
        for (std::string_view f : {"png", "jpeg", "jpg", "gif", "webp", "bmp", "heic", "heif", "ico"})
            if (format == f)
                return true;
        return false;
    }
    // Android's MediaPlayer (AtramentMedia), its frames through an ImageReader; the card's
    // information from MediaMetadataRetriever on a worker thread.
    std::unique_ptr<MediaPlayer> openMedia(const std::string &source) override;
    bool probeMedia(const std::string &source, std::function<void(std::optional<MediaInfo>)> done) override;
    // The Storage Access Framework's picker through the view (AtramentView.pickFiles); the choice
    // comes back by pickAnswered (content:// URIs, empty when cancelled).
    bool pickFiles(const FilePickRequest &request, std::function<void(std::vector<std::string>)> done) override;
    void pickAnswered(int request, std::vector<std::string> chosen);
    std::function<bool(int, const FilePickRequest &)> picker;
    std::function<void(std::u16string_view)> clipboardWriter;
    std::function<std::optional<std::u16string>()> clipboardReader;

private:
    Looper m_loop; // the platform's tasks and timers (its own: they end with it)
    std::optional<std::u16string> m_ownClipboard;
    std::map<int, std::function<void(std::vector<std::string>)>> m_picks; // by request
    int m_nextPick = 1; // without a system clipboard (tests)
    float m_touchSlop = 8;
    FlingLimits m_fling;
    std::chrono::milliseconds m_doubleTap{300};
    std::chrono::milliseconds m_longPress{400};
};

class AndroidWindow final : public PlatformWindow {
public:
    AndroidWindow() = default;
    ~AndroidWindow() override;

    Size contentSize() const override { return m_size; }
    float scaleFactor() const override { return m_density; }
    Point mousePosition() const override { return m_pointer; }
    Modifiers modifiers() const override { return m_modifiers; }
    bool isActive() const override { return m_active; }
    void requestFrame() override;
    void present(const Scene &scene, Atlas &atlas) override;
    void setCursor(CursorStyle) override { }
    void inputStateChanged() override
    {
        if (onInputStateChanged)
            onInputStateChanged();
    }
    void accessibilityChanged(const std::vector<AccessibilityEvent> &events) override
    {
        if (onAccessibilityChanged)
            onAccessibilityChanged(events);
    }

    // The view's surface (null: gone — frames wait for the next), its size in device px and the
    // display's density (device px per dp).
    void setSurface(ANativeWindow *surface);
    void setSize(int widthPx, int heightPx, float density);
    void setActive(bool active);
    // The system's look and motion (night mode, animations off, the font size); a change tells the
    // window.
    void setAppearance(const Appearance &appearance);
    Appearance appearance() const override { return m_appearance; }
    // The view's input, already Atrament's; whether something took it.
    bool deliver(const PlatformInput &input);
    // Gives back what a redraw makes again (a real memory signal: onTrimMemory).
    void trimMemory();

    std::function<void()> onInputStateChanged;
    std::function<void(const std::vector<AccessibilityEvent> &)> onAccessibilityChanged;
    int framesPresented() const { return m_frames; }

private:
    struct VsyncPending;
    static void onVsync(long frameTimeNanos, void *data);
    bool drawIntoWindow(const Scene &scene, Atlas &atlas);
    void drawAndCopy(const Scene &scene, Atlas &atlas, const ANativeWindow_Buffer &buffer);
    void frameNow();

    ANativeWindow *m_surface = nullptr;
    Size m_size{1, 1};
    float m_density = 1;
    int m_widthPx = 1;
    int m_heightPx = 1;
    bool m_active = true;
    Appearance m_appearance;
    bool m_wantFrame = false;
    bool m_vsyncPending = false;
    std::shared_ptr<bool> m_alive = std::make_shared<bool>(true);
    Point m_pointer;
    Modifiers m_modifiers;
    GpuPresenter m_gpu; // the GPU renderer when asked for and there; else the CPU one below
    RasterRenderer m_renderer;
    RasterTarget m_target;
    int m_frames = 0;
};

} // namespace brulion::atrament::droid
