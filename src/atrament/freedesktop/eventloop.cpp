#include "freedesktop/eventloop.h"

#include <poll.h>
#include <sys/eventfd.h>
#include <unistd.h>

#include <algorithm>

namespace brulion::atrament::freedesktop {

using Clock = std::chrono::steady_clock;

namespace {

pollfd polled(int fd, short events)
{
    pollfd p{};
    p.fd = fd;
    p.events = events;
    return p;
}

} // namespace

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

void EventLoop::watch(int fd, Side side, std::function<void()> ready)
{
    unwatch(fd, side);
    m_watches.push_back({fd, side, std::move(ready)});
}

void EventLoop::unwatch(int fd, Side side)
{
    std::erase_if(m_watches, [fd, side](const Watch &w) { return w.fd == fd && w.side == side; });
}

void EventLoop::unwatch(int fd)
{
    std::erase_if(m_watches, [fd](const Watch &w) { return w.fd == fd; });
}

short EventLoop::round(int fd, std::chrono::milliseconds wait)
{
    std::vector<pollfd> fds{polled(fd, POLLIN), polled(m_wake, POLLIN)};
    for (const Watch &w : m_watches)
        fds.push_back(polled(w.fd, w.side == Writable ? POLLOUT : POLLIN));
    poll(fds.data(), nfds_t(fds.size()), int(untilNextTimer(wait).count()));
    std::uint64_t woken = 0;
    (void)!read(m_wake, &woken, sizeof woken); // (non-blocking: posted tasks wake the poll once)
    // Ready, or ended (a closed writer, its data read: POLLHUP alone), or failed. A callback may
    // watch or unwatch: each watch's callback looked up when its turn comes (one unwatched by an
    // earlier callback of this round does not run — its fd may be closed already).
    for (std::size_t i = 2; i < fds.size(); ++i) {
        if (!(fds[i].revents & (fds[i].events | POLLHUP | POLLERR)))
            continue;
        const Side side = fds[i].events == POLLOUT ? Writable : Readable;
        const auto w = std::find_if(m_watches.begin(), m_watches.end(),
                                    [fd = fds[i].fd, side](const Watch &x) { return x.fd == fd && x.side == side; });
        if (w != m_watches.end())
            std::function<void()>(w->ready)(); // (a copy: it may unwatch itself)
    }
    return fds[0].revents;
}

} // namespace brulion::atrament::freedesktop
