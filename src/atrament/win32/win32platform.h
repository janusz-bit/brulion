#pragma once
// Atrament's own Win32 platform (docs/ATRAMENT.md "M4, Win32"): top-level windows drawn by the CPU
// renderer into a DIB (SetDIBitsToDevice), the mouse and the keyboard from the window's messages,
// the loop's tasks and timers (ui/taskqueue.h), the clipboard (CF_UNICODETEXT), per-monitor DPI
// (V2: a window's scale follows the monitor it is on) — no Qt.
//
//   auto platform = std::shared_ptr<Win32Platform>(Win32Platform::create());
//   App app(platform, fonts);
//   auto host = platform->openWindow({u"Galeria", {1100, 800}});
//   app.openWindow(*host, root);
//   return platform->run(); // until the last window is closed
#include "ui/platform.h"
#include "win32/win32input.h"

#include <chrono>
#include <functional>
#include <memory>
#include <optional>
#include <string>

struct IDropTarget;

namespace brulion::atrament::win32 {

class Win32Window;

class Win32Platform final : public Platform {
public:
    // The window class registered, the process per-monitor DPI aware; null when it cannot be.
    static std::unique_ptr<Win32Platform> create();
    ~Win32Platform() override;
    Win32Platform(const Win32Platform &) = delete;
    Win32Platform &operator=(const Win32Platform &) = delete;

    std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &options) override;
    void post(std::function<void()> task) override;
    TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) override;
    void cancel(TimerId timer) override;
    std::chrono::steady_clock::time_point now() const override { return std::chrono::steady_clock::now(); }
    void writeClipboard(std::u16string_view text) override;
    std::optional<std::u16string> readClipboard() override;
    std::chrono::milliseconds doubleClickInterval() const override;
    // The system's file dialog (IFileOpenDialog / IFileSaveDialog), shown by the loop, owned by the
    // active window; `done` gets the choice afterwards.
    bool pickFiles(const FilePickRequest &request, std::function<void(std::vector<std::string>)> done) override;
    // WIC's decoders (win32system.h), any thread.
    std::optional<DecodedImage> decodeImage(std::span<const std::uint8_t> bytes, int maxSide) override;
    // WIC's own codecs (HEIF, WebP and AVIF only with the Store's extensions: not counted on).
    bool decodesImageFormat(std::string_view format) const override
    {
        for (std::string_view f : {"png", "jpeg", "jpg", "gif", "bmp", "tif", "tiff", "ico"})
            if (format == f)
                return true;
        return false;
    }
    // The shell's app for the URL (win32system.h shellOpen).
    bool openUrl(const std::string &url) override;

    // The loop: the windows' messages, posted tasks and due timers, until every window opened is
    // closed (its exit code: 0) or WM_QUIT comes (its code).
    int run();
    // The loop until `done()` holds (checked after each round) or `timeout` passes; false: it did
    // not hold in time, or WM_QUIT came.
    bool runUntil(const std::function<bool()> &done, std::chrono::milliseconds timeout);
    // Under another loop (the app's entry runs Qt's): the last window closed posts WM_QUIT, which
    // ends that loop as it ends run().
    void quitWhenAllClosed();

    // How the user set Windows to look and move (read again when Windows says a setting changed;
    // each window's Callbacks::appearanceChanged is told then). A window's title bar follows its
    // `dark`; PlatformWindow::appearance() gives the same.
    Appearance appearance() const;

    // A window's HWND (for tests and for what Atrament does not wrap).
    static void *handleOf(const PlatformWindow &window);
    // For tests: a window's OLE drop target (its reference the caller's).
    static IDropTarget *dropTargetOf(const PlatformWindow &window);
    // For tests: the frames a window presented through the GPU renderer.
    static int gpuFramesPresented(const PlatformWindow &window);
    // For tests: frames presented by every window.
    int framesPresented() const { return m_frames; }

    struct State;

private:
    friend class Win32Window;
    Win32Platform();
    bool round(std::chrono::milliseconds wait);
    void settingsChanged();

    std::unique_ptr<State> m_state;
    int m_frames = 0;
};

} // namespace brulion::atrament::win32
