#include "freedesktop/qtdispatcher.h"

#include <QCoreApplication>
#include <QSocketNotifier>
#include <QTimerEvent>

namespace brulion::atrament::freedesktop {

using Clock = std::chrono::steady_clock;

namespace {

// A notifier's side of its fd (exceptions — out-of-band data — are not polled: nothing uses them).
EventLoop::Side sideOf(const QSocketNotifier *n)
{
    return n->type() == QSocketNotifier::Write ? EventLoop::Writable : EventLoop::Readable;
}

} // namespace

QtDispatcher::QtDispatcher(EventLoop &loop, std::function<bool(std::chrono::milliseconds)> round,
                           std::function<void()> lost)
    : m_loop(loop), m_round(std::move(round)), m_lost(std::move(lost))
{
}

QtDispatcher::~QtDispatcher()
{
    // (Socket notifiers are unregistered by their own end, before the dispatcher's.)
    for (const Timer &t : std::as_const(m_timers))
        m_loop.cancel(t.pending);
}

bool QtDispatcher::processEvents(QEventLoop::ProcessEventsFlags flags)
{
    Q_EMIT awake();
    QCoreApplication::sendPostedEvents();
    // One round, waiting when asked: an event posted meanwhile (from any thread) or an exit asked
    // (interrupt) wakes its poll, and the next call sends it. (Whether anything was processed is
    // not known here: true, as Qt's own dispatchers mostly answer.)
    const bool wait = flags.testFlag(QEventLoop::WaitForMoreEvents);
    if (wait)
        Q_EMIT aboutToBlock();
    if (!m_round(wait ? std::chrono::hours(1) : std::chrono::milliseconds::zero()))
        m_lost();
    return true;
}

void QtDispatcher::registerSocketNotifier(QSocketNotifier *notifier)
{
    if (notifier->type() == QSocketNotifier::Exception)
        return;
    m_loop.watch(int(notifier->socket()), sideOf(notifier), [notifier] {
        QEvent activated(QEvent::SockAct);
        QCoreApplication::sendEvent(notifier, &activated);
    });
}

void QtDispatcher::unregisterSocketNotifier(QSocketNotifier *notifier)
{
    if (notifier->type() != QSocketNotifier::Exception)
        m_loop.unwatch(int(notifier->socket()), sideOf(notifier));
}

void QtDispatcher::registerTimer(Qt::TimerId id, Duration interval, Qt::TimerType type, QObject *object)
{
    Timer &t = m_timers[id];
    t.object = object;
    t.interval = interval;
    t.type = type;
    t.due = Clock::now();
    arm(id, t);
}

void QtDispatcher::arm(Qt::TimerId id, Timer &timer)
{
    // (Each period from the last due time, not from when it ran: a repeating timer keeps its rate.
    // A timer late by more than a period runs once, then from now.)
    const Clock::time_point now = Clock::now();
    timer.due = std::max(timer.due + std::chrono::duration_cast<Clock::duration>(timer.interval), now);
    const auto delay = std::chrono::ceil<std::chrono::milliseconds>(timer.due - now);
    timer.pending = m_loop.postDelayed(delay, [this, id] { fire(id); });
}

void QtDispatcher::fire(Qt::TimerId id)
{
    const auto it = m_timers.find(id);
    if (it == m_timers.end())
        return;
    QObject *object = it->object;
    arm(id, *it); // (before the event: the object may kill the timer, or start others)
    QTimerEvent event(id);
    QCoreApplication::sendEvent(object, &event);
}

bool QtDispatcher::unregisterTimer(Qt::TimerId id)
{
    const auto it = m_timers.find(id);
    if (it == m_timers.end())
        return false;
    m_loop.cancel(it->pending);
    m_timers.erase(it);
    return true;
}

bool QtDispatcher::unregisterTimers(QObject *object)
{
    bool any = false;
    for (auto it = m_timers.begin(); it != m_timers.end();) {
        if (it->object == object) {
            m_loop.cancel(it->pending);
            it = m_timers.erase(it);
            any = true;
        } else {
            ++it;
        }
    }
    return any;
}

QList<QAbstractEventDispatcher::TimerInfoV2> QtDispatcher::timersForObject(QObject *object) const
{
    QList<TimerInfoV2> out;
    for (auto it = m_timers.cbegin(); it != m_timers.cend(); ++it)
        if (it->object == object)
            out.append({it->interval, it.key(), it->type});
    return out;
}

QAbstractEventDispatcher::Duration QtDispatcher::remainingTime(Qt::TimerId id) const
{
    const auto it = m_timers.constFind(id);
    if (it == m_timers.cend())
        return Duration::min();
    return std::max(std::chrono::duration_cast<Duration>(it->due - Clock::now()), Duration::zero());
}

void QtDispatcher::wakeUp()
{
    m_loop.post([] { }); // (any thread: the poll's eventfd)
}

void QtDispatcher::interrupt()
{
    wakeUp(); // (QEventLoop::exit set its flag: the round only has to end)
}

} // namespace brulion::atrament::freedesktop
