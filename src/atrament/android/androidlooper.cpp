#include "android/androidlooper.h"

#include <android/looper.h>
#include <sys/eventfd.h>
#include <sys/timerfd.h>
#include <unistd.h>

#include <algorithm>
#include <cstdint>

namespace brulion::atrament::droid {

Looper::Looper() : m_looper(ALooper_forThread())
{
    m_taskFd = eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC);
    m_timerFd = timerfd_create(CLOCK_MONOTONIC, TFD_NONBLOCK | TFD_CLOEXEC);
    if (m_looper) {
        ALooper_acquire(m_looper);
        ALooper_addFd(m_looper, m_taskFd, ALOOPER_POLL_CALLBACK, ALOOPER_EVENT_INPUT, &Looper::onTasks, this);
        ALooper_addFd(m_looper, m_timerFd, ALOOPER_POLL_CALLBACK, ALOOPER_EVENT_INPUT, &Looper::onTimer, this);
    }
}

Looper::~Looper()
{
    if (m_looper) {
        for (const auto &[fd, watched] : m_watched)
            ALooper_removeFd(m_looper, fd);
        ALooper_removeFd(m_looper, m_taskFd);
        ALooper_removeFd(m_looper, m_timerFd);
        ALooper_release(m_looper);
    }
    close(m_taskFd);
    close(m_timerFd);
}

void Looper::post(std::function<void()> task)
{
    // (From any thread: a media player's frames, a probe's answer.)
    {
        const std::lock_guard lock(m_tasksLock);
        m_tasks.push_back(std::move(task));
    }
    const std::uint64_t one = 1;
    [[maybe_unused]] const ssize_t written = write(m_taskFd, &one, sizeof one);
}

int Looper::onTasks(int fd, int, void *data)
{
    std::uint64_t count = 0;
    [[maybe_unused]] const ssize_t got = read(fd, &count, sizeof count);
    static_cast<Looper *>(data)->runTasks();
    return 1; // keep watching
}

void Looper::runTasks()
{
    // Tasks posted while these run wait for the next round (never inside the call).
    std::vector<std::function<void()>> tasks;
    {
        const std::lock_guard lock(m_tasksLock);
        tasks.swap(m_tasks);
    }
    for (auto &task : tasks)
        task();
}

TimerId Looper::postDelayed(std::chrono::milliseconds delay, std::function<void()> task)
{
    const TimerId id = m_nextTimer++;
    m_timers.emplace(id, Timer{std::chrono::steady_clock::now() + std::max(delay, std::chrono::milliseconds(0)), std::move(task)});
    armTimer();
    return id;
}

void Looper::cancel(TimerId timer)
{
    m_timers.erase(timer);
    armTimer();
}

void Looper::armTimer()
{
    itimerspec spec{};
    if (!m_timers.empty()) {
        const auto nearest = std::ranges::min_element(m_timers, {}, [](const auto &t) { return t.second.due; });
        const auto wait = std::max(std::chrono::nanoseconds(1), std::chrono::nanoseconds(nearest->second.due - std::chrono::steady_clock::now()));
        spec.it_value.tv_sec = time_t(wait.count() / 1'000'000'000);
        spec.it_value.tv_nsec = long(wait.count() % 1'000'000'000);
    }
    timerfd_settime(m_timerFd, 0, &spec, nullptr); // (all zero: disarmed)
}

int Looper::onTimer(int fd, int, void *data)
{
    std::uint64_t expirations = 0;
    [[maybe_unused]] const ssize_t got = read(fd, &expirations, sizeof expirations);
    static_cast<Looper *>(data)->runDueTimers();
    return 1;
}

void Looper::runDueTimers()
{
    const auto t = std::chrono::steady_clock::now();
    std::vector<std::function<void()>> due;
    for (auto it = m_timers.begin(); it != m_timers.end();) {
        if (it->second.due <= t) {
            due.push_back(std::move(it->second.task));
            it = m_timers.erase(it);
        } else {
            ++it;
        }
    }
    armTimer();
    for (auto &task : due)
        task();
}

void Looper::watch(int fd, Side side, std::function<void()> ready)
{
    Watched &w = m_watched[fd];
    (side == Writable ? w.writable : w.readable) = std::move(ready);
    rewatch(fd);
}

void Looper::unwatch(int fd, Side side)
{
    const auto it = m_watched.find(fd);
    if (it == m_watched.end())
        return;
    (side == Writable ? it->second.writable : it->second.readable) = nullptr;
    rewatch(fd);
}

// The looper's registration of `fd` for the sides watched (none: removed).
void Looper::rewatch(int fd)
{
    const auto it = m_watched.find(fd);
    const int events =
            (it->second.readable ? ALOOPER_EVENT_INPUT : 0) | (it->second.writable ? ALOOPER_EVENT_OUTPUT : 0);
    if (events == 0)
        m_watched.erase(it);
    if (!m_looper)
        return;
    if (events == 0)
        ALooper_removeFd(m_looper, fd);
    else
        ALooper_addFd(m_looper, fd, ALOOPER_POLL_CALLBACK, events, &Looper::onWatched, this);
}

int Looper::onWatched(int fd, int events, void *data)
{
    auto *self = static_cast<Looper *>(data);
    // (Each side's callback looked up again: the other's may unwatch it, or both.)
    const bool ended = events & (ALOOPER_EVENT_ERROR | ALOOPER_EVENT_HANGUP);
    const auto side = [&](std::function<void()> Watched::*which, int event) {
        const auto it = self->m_watched.find(fd);
        if (it == self->m_watched.end() || !(it->second.*which) || !(ended || (events & event)))
            return;
        const std::function<void()> ready = it->second.*which; // (a copy: it may unwatch itself)
        ready();
    };
    side(&Watched::readable, ALOOPER_EVENT_INPUT);
    side(&Watched::writable, ALOOPER_EVENT_OUTPUT);
    return self->m_watched.contains(fd) ? 1 : 0;
}

void Looper::waitOnce(std::chrono::milliseconds most)
{
    if (m_looper)
        ALooper_pollOnce(int(std::min<std::chrono::milliseconds::rep>(most.count(), 24 * 3600 * 1000)), nullptr,
                         nullptr, nullptr);
}

} // namespace brulion::atrament::droid
