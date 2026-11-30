#pragma once
// What Atrament's own Linux platforms (Wayland, X11) share as a Platform: the main loop
// (eventloop.h) behind post / postDelayed / cancel / now, and run / runUntil over the platform's
// own round — one wait for its display's events, which it reads and dispatches.
#include "freedesktop/appearance.h"
#include "freedesktop/eventloop.h"
#include "ui/platform.h"

#include <chrono>
#include <functional>
#include <optional>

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

    // How the desktop is set to look and move (xdg-desktop-portal's settings, read once): for
    // the views to follow — dark, high contrast, no animations.
    const SystemAppearance &appearance()
    {
        if (!m_appearance)
            m_appearance = readPortalAppearance();
        return *m_appearance;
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
    std::optional<SystemAppearance> m_appearance;
};

} // namespace brulion::atrament::freedesktop
