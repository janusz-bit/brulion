#pragma once
// The loop Qt's dispatcher rides (qtdispatcher.h; docs/ATRAMENT.md "The app's entry"): a
// platform's main loop, its thread's. What Qt asks of it — timers, a file descriptor's readiness,
// a task from another thread, one wait — the loop gives. Android's main looper is one
// (AndroidPlatform), the freedesktop platforms' EventLoop another (freedesktop/qtloophost.h).
// Free of Qt: header only, the Qt-free platforms implement it.
#include "ui/platform.h"

#include <chrono>
#include <functional>

namespace brulion::atrament::qtloop {

class LoopHost {
public:
    virtual ~LoopHost() = default;

    virtual void post(std::function<void()> task) = 0; // (any thread)
    virtual TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) = 0;
    virtual void cancel(TimerId timer) = 0;
    // An fd's side (Writable: has room to write): `ready` runs on the loop's thread while it is
    // ready (or ended, or failed), until unwatched (before the fd is closed). The sides are
    // watched apart.
    enum Side { Readable, Writable };
    virtual void watch(int fd, Side side, std::function<void()> ready) = 0;
    virtual void unwatch(int fd, Side side) = 0;
    // One wait of at most `most` for anything above, whose callbacks it then runs: Qt's loop
    // (exec, a nested QEventLoop, processEvents) waits here.
    virtual void waitOnce(std::chrono::milliseconds most) = 0;
};

} // namespace brulion::atrament::qtloop
