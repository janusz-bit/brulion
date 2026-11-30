#pragma once
// The main loop of Atrament's own Linux platforms (Wayland, X11): ui's TaskQueue on the steady
// clock (tasks posted from any thread wake the poll through an eventfd, timers cancelled by id),
// and a display connection's file descriptor polled with them — the platform reads its events when it is
// readable. One loop per platform; everything but post() runs on the thread that runs it.
#include "ui/platform.h"
#include "ui/taskqueue.h"

#include <chrono>
#include <functional>
#include <utility>
#include <vector>

namespace brulion::atrament::freedesktop {

class EventLoop {
public:
    EventLoop();
    ~EventLoop();
    EventLoop(const EventLoop &) = delete;
    EventLoop &operator=(const EventLoop &) = delete;

    void post(std::function<void()> task); // (any thread)
    TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task);
    void cancel(TimerId timer);

    // Waits at most `wait` (less when a timer is due sooner) for `fd` to be readable or a task to
    // be posted; returns `fd`'s poll events (0: not ready; POLLERR / POLLHUP: lost). The platform
    // then reads and dispatches its events, and runDue() runs the posted tasks and due timers.
    short round(int fd, std::chrono::milliseconds wait);
    // Another fd polled with the display's (a D-Bus connection's, a pipe's): `ready` runs in the
    // round it is readable (Writable: has room to write), or ended or failed; unwatch before
    // closing it. An fd's two sides are watched apart; unwatch(fd) takes both.
    enum Side { Readable, Writable };
    void watch(int fd, std::function<void()> readable) { watch(fd, Readable, std::move(readable)); }
    void watch(int fd, Side side, std::function<void()> ready);
    void unwatch(int fd, Side side);
    void unwatch(int fd);

    // How long until the nearest timer, at most `most`.
    std::chrono::milliseconds untilNextTimer(std::chrono::milliseconds most) const;
    void runDue();

    // Rounds of `round` (one wait of at most its argument, false: the connection is lost) until
    // `done()` holds or `timeout` passes: whether it held. A platform's runUntil and run.
    static bool runUntil(const std::function<bool(std::chrono::milliseconds)> &round, const std::function<bool()> &done,
                         std::chrono::milliseconds timeout);
    // Until every window is closed (0) or the connection is lost (1).
    static int runWhileOpen(const std::function<bool(std::chrono::milliseconds)> &round,
                            const std::function<bool()> &allClosed);

private:
    int m_wake = -1;
    struct Watch {
        int fd;
        Side side;
        std::function<void()> ready;
    };
    std::vector<Watch> m_watches;
    TaskQueue m_queue; // (the tasks and timers: ui/taskqueue.h)
};

} // namespace brulion::atrament::freedesktop
