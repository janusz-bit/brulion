#pragma once
// Qt's event dispatcher over a platform's own loop (loophost.h; docs/ATRAMENT.md "The app's entry",
// M4's gate): the app's C++ (Workspace, its models) is QtCore's — QTimer, QSocketNotifier, queued
// signals, deleteLater — while the thread's loop is the platform's. One thread, one loop: Qt's
// timers are the loop's timers, its socket notifiers the loop's watched fds, and Qt's loop
// (exec, a QEventLoop, processEvents) waits in the loop once per round.
//
// Two ways to run it, the same dispatcher:
//  - Qt's loop runs it (the freedesktop platforms: QCoreApplication::exec over their rounds);
//  - the platform's loop does, Qt's never (Android: the main thread is Java's looper). An event
//    posted (from any thread) then wakes the loop with a task that sends Qt's posted events —
//    deleteLater's too, as an outer loop would. Qt weighs those by its loops' levels: an object
//    that asked deleteLater in a handler of Qt's loop, then entered a nested loop, lives until
//    that loop returns. Where Qt's loop never runs, a handler (the platform's callback) is at
//    Qt's top: an object it deleteLater'ed is gone inside a nested loop it enters, as Qt does
//    before exec — so no nested loops on Android.
//
//   QCoreApplication::setEventDispatcher(new QtDispatcher(host)); // before QCoreApplication
#include "qtloop/loophost.h"

#include <QAbstractEventDispatcher>
#include <QHash>

#include <atomic>
#include <chrono>
#include <memory>

namespace brulion::atrament::qtloop {

class QtDispatcher : public QAbstractEventDispatcherV2 {
    Q_OBJECT
public:
    // `loop` outlives the dispatcher.
    explicit QtDispatcher(LoopHost &loop);
    ~QtDispatcher() override;

    bool processEvents(QEventLoop::ProcessEventsFlags flags) override;
    void registerSocketNotifier(QSocketNotifier *notifier) override;
    void unregisterSocketNotifier(QSocketNotifier *notifier) override;
    void registerTimer(Qt::TimerId id, Duration interval, Qt::TimerType type, QObject *object) override;
    bool unregisterTimer(Qt::TimerId id) override;
    bool unregisterTimers(QObject *object) override;
    QList<TimerInfoV2> timersForObject(QObject *object) const override;
    Duration remainingTime(Qt::TimerId id) const override;
    void wakeUp() override;
    void interrupt() override;

private:
    struct Timer {
        QObject *object = nullptr;
        Duration interval{};
        Qt::TimerType type = Qt::CoarseTimer;
        std::chrono::steady_clock::time_point due;
        TimerId pending = 0;
    };
    void arm(Qt::TimerId id, Timer &timer);
    void fire(Qt::TimerId id);
    void woken();

    LoopHost &m_loop;
    QHash<Qt::TimerId, Timer> m_timers;
    // A wake task on its way (one at a time, whoever posts); a task left after the dispatcher
    // finds no one.
    struct Wake {
        std::atomic<bool> pending{false};
        QtDispatcher *to = nullptr; // (the loop's thread only)
    };
    std::shared_ptr<Wake> m_wake = std::make_shared<Wake>();
};

} // namespace brulion::atrament::qtloop
