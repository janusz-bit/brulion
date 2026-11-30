#pragma once
// Atrament's own X11 platform (docs/ATRAMENT.md "M4: X11"): windows drawn by the CPU renderer and
// put as images, the pointer, the keyboard through xkbcommon's X11 keymaps, cursors from the theme,
// the loop's tasks and timers — no Qt. `connect()` gives null without an X server.
//
//   auto platform = std::shared_ptr<X11Platform>(X11Platform::connect());
//   auto host = platform->openWindow({u"Galeria", {1100, 800}});
//   App app(platform, fonts);
//   app.openWindow(*host, root);
//   return platform->run(); // until the last window is closed
#include "freedesktop/loopplatform.h"
#include "ui/platform.h"

#include <chrono>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <vector>

namespace brulion::atrament::x11 {

class X11Window;

class X11Platform final : public freedesktop::LoopPlatform {
public:
    // The X server's display (`name`; null: DISPLAY), with its XKB keyboard; null without one.
    static std::unique_ptr<X11Platform> connect(const char *name = nullptr);
    ~X11Platform() override;
    X11Platform(const X11Platform &) = delete;
    X11Platform &operator=(const X11Platform &) = delete;

    std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &options) override;
    // The CLIPBOARD selection (x11clipboard.h).
    void writeClipboard(std::u16string_view text) override;
    std::optional<std::u16string> readClipboard() override;
    // The PRIMARY selection (the same, for what is selected and the middle button).
    void writePrimarySelection(std::u16string_view text) override;
    std::optional<std::u16string> readPrimarySelection() override;

    // For tests: frames presented, the X window of a platform window, the cursor last set (its
    // theme name; empty: hidden).
    int framesPresented() const { return m_frames; }
    static std::uint32_t xWindowOf(const PlatformWindow &window);
    std::string cursorShown() const { return m_cursorShown; }
    // For tests: the pointer's buttons held, whether this process's drag goes on, the action its
    // target performed.
    int buttonsDown() const;
    bool dragging() const;
    DropActions dragActionChosen() const;
    // Whether an input method answered (IBus's portal on the session bus).
    bool hasInputMethod() const;

    struct State;

private:
    friend class X11Window;
    X11Platform();
    bool round(std::chrono::milliseconds wait) override;
    bool allClosed() const override;
    void dispatch(void *event);
    void attachInputMethod();

    std::unique_ptr<State> m;
    int m_frames = 0;
    std::string m_cursorShown;
};

} // namespace brulion::atrament::x11
