#pragma once

// The main thread's queue of an own platform (Wayland, Win32…; ui/platform.h post / postDelayed /
// cancel): tasks posted from any thread, run in order by the loop and never inside post(), and
// timers run when due, in order of their time. The loop asks how long it may wait (untilNext)
// and runs what is due (runDue); the clock is the caller's, so tests move it themselves.
#include "ui/platform.h"

#include <chrono>
#include <deque>
#include <functional>
#include <map>
#include <mutex>

namespace brulion::atrament {

class TaskQueue {
public:
    using Clock = std::chrono::steady_clock;

    // Any thread. True when the queue had no task: the loop must be woken (once).
    bool post(std::function<void()> task);
    // The main thread, as the rest.
    TimerId schedule(Clock::time_point now, std::chrono::milliseconds delay, std::function<void()> task);
    void cancel(TimerId timer);
    // How long the loop may sleep: until the nearest timer (rounded up), zero with a task posted,
    // at most `most`.
    std::chrono::milliseconds untilNext(std::chrono::milliseconds most, Clock::time_point now) const;
    // The tasks posted before the call, then the timers due at `now`. Tasks posted while they run
    // wait for the next call; a timer cancelled by an earlier one does not run.
    void runDue(Clock::time_point now);

private:
    struct Timer {
        Clock::time_point due;
        std::function<void()> task;
    };
    mutable std::mutex m_mutex;
    std::deque<std::function<void()>> m_posted;
    std::multimap<Clock::time_point, TimerId> m_order;
    std::map<TimerId, Timer> m_timers;
    TimerId m_next = 1;
};

} // namespace brulion::atrament
