#include "qtloop/qtdispatcher.h"

#include <QCoreApplication>
#include <QSocketNotifier>
#include <QTimerEvent>

namespace brulion::atrament::qtloop {

using Clock = std::chrono::steady_clock;

namespace {

// A notifier's side of its fd (exceptions — out-of-band data — are not watched: nothing uses them).
LoopHost::Side sideOf(const QSocketNotifier *n)
{
    return n->type() == QSocketNotifier::Write ? LoopHost::Writable : LoopHost::Readable;
}

} // namespace

QtDispatcher::QtDispatcher(LoopHost &loop) : m_loop(loop)
{
    m_wake->to = this;
}

QtDispatcher::~QtDispatcher()
{
    m_wake->to = nullptr;
    for (const Timer &t : std::as_const(m_timers))
        m_loop.cancel(t.pending);
}

bool QtDispatcher::processEvents(QEventLoop::ProcessEventsFlags flags)
{
    // A round of Qt's loop: one wait in the loop. Qt's posted events are sent by the wake their
    // post asked for (woken, a task in the loop), an exit asked (interrupt) wakes it too. (Whether
    // anything was processed is not known here: true, as Qt's own mostly answer.)
    Q_EMIT awake();
    const bool wait = flags.testFlag(QEventLoop::WaitForMoreEvents);
    if (wait)
        Q_EMIT aboutToBlock();
    m_loop.waitOnce(wait ? std::chrono::hours(1) : std::chrono::milliseconds::zero());
    return true;
}

void QtDispatcher::woken()
{
    // What an outer loop would send: the posted events, deleteLater's too (sent then only by
    // name). Qt still weighs each by its loop's and scope's levels — an object that asked
    // deleteLater and then entered a nested loop lives until that loop returns (verified in
    // tst_atrament_qtdispatcher) — so this is harmless under Qt's loop as well.
    Q_EMIT awake();
    QCoreApplication::sendPostedEvents();
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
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
    // (Each period from the last due time: a repeating timer keeps its rate; one late by more
    // than a period runs once, then from now.)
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
    // (Any thread. One wake on its way at a time: what is posted before it runs, it sends.)
    if (m_wake->pending.exchange(true))
        return;
    m_loop.post([wake = m_wake] {
        wake->pending = false;
        if (wake->to)
            wake->to->woken();
    });
}

void QtDispatcher::interrupt()
{
    wakeUp(); // (QEventLoop::exit set its flag: the wait only has to end)
}

} // namespace brulion::atrament::qtloop
