#pragma once
// What Atrament's own Linux platforms (Wayland, X11) share as a Platform: the main loop
// (eventloop.h) behind post / postDelayed / cancel / now, and run / runUntil over the platform's
// own round — one wait for its display's events, which it reads and dispatches.
#include "freedesktop/appearance.h"
#if defined(ATRAMENT_ATSPI)
#include "freedesktop/atspi.h"
#endif
#include "freedesktop/eventloop.h"
#include "freedesktop/imagedecode.h"
#include "freedesktop/launch.h"
#include "ui/platform.h"

#include <chrono>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <vector>

namespace brulion::atrament {
class Window; // (exposeAccessibility's: without AT-SPI, nothing includes it)
}

namespace brulion::atrament::freedesktop {

class LoopPlatform : public Platform {
public:
    void post(std::function<void()> task) override { m_loop.post(std::move(task)); }
    TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) override
    {
        return m_loop.postDelayed(delay, std::move(task));
    }
    void cancel(TimerId timer) override { m_loop.cancel(timer); }
    std::chrono::steady_clock::time_point now() const override { return std::chrono::steady_clock::now(); }
    // xdg-open's app for the URL (launch.h).
    bool openUrl(const std::string &url) override { return openWithXdgOpen(url); }
    // The system's libpng, libjpeg-turbo and libwebp (imagedecode.h), from any thread.
    std::optional<DecodedImage> decodeImage(std::span<const std::uint8_t> bytes, int maxSide) override
    {
        return decodeWithSystemLibraries(bytes, maxSide);
    }
    bool decodesImageFormat(std::string_view format) const override
    {
        return ((format == "png") && decodesPng()) || ((format == "jpeg" || format == "jpg") && decodesJpeg())
               || ((format == "webp") && decodesWebp());
    }

    // The loop: the display's events, posted tasks and due timers, until every window opened is
    // closed (its exit code: 0) or the connection is lost (1).
    int run()
    {
        return EventLoop::runWhileOpen([this](std::chrono::milliseconds wait) { return round(wait); },
                                       [this] { return allClosed(); });
    }
    // The loop until `done()` holds (checked after each round) or `timeout` passes; false: it did
    // not hold in time, or the connection was lost.
    bool runUntil(const std::function<bool()> &done, std::chrono::milliseconds timeout)
    {
        return EventLoop::runUntil([this](std::chrono::milliseconds wait) { return round(wait); }, done, timeout);
    }

    // How the desktop is set to look and move (xdg-desktop-portal's settings, read at the first
    // ask): what the platform's windows give as their appearance().
    const Appearance &systemAppearance() const
    {
        if (!m_appearance)
            m_appearance = readPortalAppearance();
        return *m_appearance;
    }
    // The desktop's title bar buttons (GNOME's button-layout through the portal, read once).
    const TitleBarButtons &systemTitleBarButtons() const
    {
        if (!m_buttons)
            m_buttons = readPortalButtonLayout();
        return *m_buttons;
    }

    // A window's accessibility tree for screen readers (AT-SPI, atspi.h): connected to the
    // accessibility bus at the first window, as `appName`; nothing without a bus or a registry
    // (false). `window` must outlive the host's use of it.
    bool exposeAccessibility(PlatformWindow &host, Window &window, const std::string &appName)
    {
#if defined(ATRAMENT_ATSPI)
        if (!m_atspi && (m_atspi = AtspiBridge::connect(appName)))
            m_loop.watch(m_atspi->fd(), [this] { m_atspi->dispatch(); });
        if (m_atspi)
            m_atspi->expose(host, window);
        return bool(m_atspi);
#else
        (void)host;
        (void)window;
        (void)appName;
        return false;
#endif
    }
    // The platform windows' accessibilityChanged: the frame's changes to the bridge.
    void accessibilityChanged(PlatformWindow &host, const std::vector<AccessibilityEvent> &events)
    {
#if defined(ATRAMENT_ATSPI)
        if (m_atspi)
            m_atspi->changed(host, events);
#else
        (void)host;
        (void)events;
#endif
    }

    // The loop for another to run instead of run() (Qt's: qtloophost.h, the app's entry): the
    // loop itself (its fds, tasks and timers), one round of it, and whether every window opened is
    // closed. Valid while the platform is.
    struct Driver {
        EventLoop &loop;
        std::function<bool(std::chrono::milliseconds)> round; // false: the connection is lost
        std::function<bool()> allClosed;
    };
    Driver driver()
    {
        return {m_loop, [this](std::chrono::milliseconds wait) { return round(wait); }, [this] { return allClosed(); }};
    }

protected:
    EventLoop &loop() { return m_loop; }
    // One wait of at most `wait` for the display's events, read and dispatched, then the loop's
    // due tasks; false: the connection is lost.
    virtual bool round(std::chrono::milliseconds wait) = 0;
    // No window opened is open any more.
    virtual bool allClosed() const = 0;

private:
    EventLoop m_loop;
    mutable std::optional<Appearance> m_appearance;
    mutable std::optional<TitleBarButtons> m_buttons;
#if defined(ATRAMENT_ATSPI)
    std::unique_ptr<AtspiBridge> m_atspi;
#endif
};

} // namespace brulion::atrament::freedesktop
