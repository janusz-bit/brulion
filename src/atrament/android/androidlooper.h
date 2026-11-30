#pragma once
// A thread's ALooper as a loop of tasks, timers and watched fds (qtloop/loophost.h): tasks posted
// from any thread through an eventfd, timers through a timerfd, an fd's sides through one
// ALooper_addFd callback, one wait by ALooper_pollOnce. AndroidPlatform runs its own on the main
// thread; the app's entry another for Qt's dispatcher (qtloop/qtdispatcher.h), which lives as long
// as the process while a platform lives as long as its view. Made and used on the looper's thread
// (but post); what is pending when it ends is dropped.
#include "qtloop/loophost.h"

#include <chrono>
#include <functional>
#include <map>
#include <mutex>
#include <vector>

struct ALooper;

namespace brulion::atrament::droid {

class Looper final : public qtloop::LoopHost {
public:
    Looper(); // (the calling thread's looper; without one, nothing runs)
    ~Looper() override;
    Looper(const Looper &) = delete;
    Looper &operator=(const Looper &) = delete;

    void post(std::function<void()> task) override;
    TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) override;
    void cancel(TimerId timer) override;
    void watch(int fd, Side side, std::function<void()> ready) override;
    void unwatch(int fd, Side side) override;
    // (Its callbacks, not Java's messages.)
    void waitOnce(std::chrono::milliseconds most) override;

private:
    static int onTasks(int fd, int events, void *data);
    static int onTimer(int fd, int events, void *data);
    static int onWatched(int fd, int events, void *data);
    void runTasks();
    void runDueTimers();
    void armTimer();
    void rewatch(int fd);

    struct Timer {
        std::chrono::steady_clock::time_point due;
        std::function<void()> task;
    };
    struct Watched {
        std::function<void()> readable, writable;
    };
    ALooper *m_looper = nullptr;
    int m_taskFd = -1;
    int m_timerFd = -1;
    std::mutex m_tasksLock; // post() comes from any thread
    std::vector<std::function<void()>> m_tasks;
    std::map<TimerId, Timer> m_timers;
    TimerId m_nextTimer = 1;
    std::map<int, Watched> m_watched; // by fd
};

} // namespace brulion::atrament::droid
