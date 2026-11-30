#include "freedesktop/qtloophost.h"

namespace brulion::atrament::freedesktop {

namespace {

EventLoop::Side sideOf(qtloop::LoopHost::Side side)
{
    return side == qtloop::LoopHost::Writable ? EventLoop::Writable : EventLoop::Readable;
}

} // namespace

QtLoopHost::QtLoopHost(EventLoop &loop, std::function<bool(std::chrono::milliseconds)> round,
                       std::function<void()> lost)
    : m_loop(loop), m_round(std::move(round)), m_lost(std::move(lost))
{ }

void QtLoopHost::post(std::function<void()> task)
{
    m_loop.post(std::move(task)); // (any thread: the poll's eventfd)
}

TimerId QtLoopHost::postDelayed(std::chrono::milliseconds delay, std::function<void()> task)
{
    return m_loop.postDelayed(delay, std::move(task));
}

void QtLoopHost::cancel(TimerId timer)
{
    m_loop.cancel(timer);
}

void QtLoopHost::watch(int fd, Side side, std::function<void()> ready)
{
    m_loop.watch(fd, sideOf(side), std::move(ready));
}

void QtLoopHost::unwatch(int fd, Side side)
{
    m_loop.unwatch(fd, sideOf(side));
}

void QtLoopHost::waitOnce(std::chrono::milliseconds most)
{
    if (!m_round(most))
        m_lost();
}

} // namespace brulion::atrament::freedesktop
