#include "freedesktop/eventloop.h"

#include <poll.h>
#include <sys/eventfd.h>
#include <unistd.h>

#include <algorithm>

namespace brulion::atrament::freedesktop {

using Clock = std::chrono::steady_clock;

EventLoop::EventLoop() : m_wake(eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK)) { }

EventLoop::~EventLoop()
{
    if (m_wake >= 0)
        close(m_wake);
}

void EventLoop::post(std::function<void()> task)
{
    if (!m_queue.post(std::move(task)))
        return; // (woken already)
    const std::uint64_t one = 1;
    (void)!write(m_wake, &one, sizeof one);
}

TimerId EventLoop::postDelayed(std::chrono::milliseconds delay, std::function<void()> task)
{
    return m_queue.schedule(Clock::now(), delay, std::move(task));
}

void EventLoop::cancel(TimerId timer)
{
    m_queue.cancel(timer);
}

std::chrono::milliseconds EventLoop::untilNextTimer(std::chrono::milliseconds most) const
{
    return m_queue.untilNext(most, Clock::now());
}

void EventLoop::runDue()
{
    m_queue.runDue(Clock::now());
}

bool EventLoop::runUntil(const std::function<bool(std::chrono::milliseconds)> &round, const std::function<bool()> &done,
                         std::chrono::milliseconds timeout)
{
    const auto deadline = Clock::now() + timeout;
    while (!done()) {
        const auto left = std::chrono::ceil<std::chrono::milliseconds>(deadline - Clock::now());
        if (left.count() <= 0 || !round(std::min(left, std::chrono::milliseconds(100))))
            return done();
    }
    return true;
}

int EventLoop::runWhileOpen(const std::function<bool(std::chrono::milliseconds)> &round,
                            const std::function<bool()> &allClosed)
{
    return runUntil(round, allClosed, std::chrono::hours(24 * 365)) ? 0 : 1;
}

short EventLoop::round(int fd, std::chrono::milliseconds wait)
{
    pollfd fds[2] = {{fd, POLLIN, 0}, {m_wake, POLLIN, 0}};
    poll(fds, 2, int(untilNextTimer(wait).count()));
    std::uint64_t woken = 0;
    (void)!read(m_wake, &woken, sizeof woken); // (non-blocking: posted tasks wake the poll once)
    return fds[0].revents;
}

} // namespace brulion::atrament::freedesktop
