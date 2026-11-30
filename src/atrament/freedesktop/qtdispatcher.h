#pragma once
// Qt's event dispatcher over the loop of Atrament's own Linux platforms (docs/ATRAMENT.md "M4's
// gate", the app's entry on Linux): one thread, one poll. The app's C++ (Workspace, its models) is
// QtCore's — QTimer, QSocketNotifier, queued signals, deleteLater — while the window is a Wayland or
// X11 platform's, whose EventLoop polls the display. Installed before QCoreApplication is made,
// this dispatcher runs Qt's loop (QCoreApplication::exec, a QEventLoop) as the platform's rounds:
// Qt's timers are the loop's timers, Qt's socket notifiers its watched fds, an event posted to the
// thread (from any thread) wakes its poll, and Qt's posted events are sent after each round.
//
//   auto platform = WaylandPlatform::connect();
//   const LoopPlatform::Driver driver = platform->driver();
//   QCoreApplication::setEventDispatcher(new QtDispatcher(driver.loop, driver.round,
//                                                         [] { QCoreApplication::exit(1); }));
//   QCoreApplication app(argc, argv);
//   …
//   return app.exec();
#include "freedesktop/eventloop.h"

#include <QAbstractEventDispatcher>
#include <QHash>

#include <chrono>
#include <functional>

namespace brulion::atrament::freedesktop {

class QtDispatcher : public QAbstractEventDispatcherV2 {
    Q_OBJECT
public:
    // `round`: one of the platform's rounds (waits at most its argument for the display, a watched
    // fd, a posted task or a timer, then dispatches; false: the display is lost), `lost`: called
    // when one says so (the app's exit; required).
    QtDispatcher(EventLoop &loop, std::function<bool(std::chrono::milliseconds)> round, std::function<void()> lost);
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

    EventLoop &m_loop;
    std::function<bool(std::chrono::milliseconds)> m_round;
    std::function<void()> m_lost;
    QHash<Qt::TimerId, Timer> m_timers;
};

} // namespace brulion::atrament::freedesktop
