// Qt's loop run as the rounds of Atrament's own Linux loop (src/atrament/qtloop/qtdispatcher.h over
// src/atrament/freedesktop/qtloophost.h):
// QTimers fire on time and stop, a socket notifier's side fires when ready, an event posted from
// another thread wakes a waiting loop at once, deleteLater deletes, the platform's own tasks run
// while Qt's loop waits, and a lost display ends the app's loop. The dispatcher is the
// application's (main below), as in the app's entry; the display here is a pipe nobody writes.
#include "freedesktop/qtloophost.h"
#include "qtloop/qtdispatcher.h"

#include <QCoreApplication>
#include <QElapsedTimer>
#include <QEventLoop>
#include <QPointer>
#include <QSocketNotifier>
#include <QTimer>
#include <QtTest>

#include <sys/socket.h>
#include <unistd.h>

#include <memory>
#include <thread>
#include <utility>

using namespace brulion::atrament;
using namespace brulion::atrament::freedesktop;
using namespace std::chrono_literals;

namespace {

struct Display {
    EventLoop loop;
    int fds[2] = {-1, -1};
    bool lostNow = false; // the next round says the display is lost
    int lostCalls = 0;
    int rounds = 0;
    Display() { (void)!pipe(fds); }
    ~Display()
    {
        close(fds[0]);
        close(fds[1]);
    }
    bool round(std::chrono::milliseconds wait)
    {
        ++rounds;
        loop.round(fds[0], wait);
        loop.runDue();
        return !std::exchange(lostNow, false);
    }
};

Display *g_display = nullptr;

} // namespace

class TestAtramentQtDispatcher : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void installed() { QVERIFY(qobject_cast<qtloop::QtDispatcher *>(QAbstractEventDispatcher::instance())); }

    void singleShotOnTime()
    {
        QElapsedTimer t;
        t.start();
        qint64 firedAt = -1;
        QTimer::singleShot(60ms, this, [&] { firedAt = t.elapsed(); });
        QTRY_VERIFY_WITH_TIMEOUT(firedAt >= 0, 5000);
        QVERIFY2(firedAt >= 55 && firedAt < 2000, qPrintable(QString::number(firedAt)));
        QTest::qWait(150);
        QVERIFY(firedAt < 1000); // (once)
    }

    // A repeating timer keeps firing until stopped; its remaining time and the object's timers.
    void repeatingTimerStops()
    {
        QTimer timer;
        timer.setInterval(15ms);
        int ticks = 0;
        connect(&timer, &QTimer::timeout, this, [&] {
            if (++ticks == 4)
                timer.stop();
        });
        timer.start();
        auto *dispatcher = QAbstractEventDispatcher::instance();
        const QList<QAbstractEventDispatcher::TimerInfoV2> timers = dispatcher->timersForObject(&timer);
        QCOMPARE(timers.size(), 1);
        QCOMPARE(timers.first().interval, 15ms);
        QVERIFY(timer.remainingTimeAsDuration() <= 15ms);
        QVERIFY(timer.remainingTimeAsDuration() > 0ms);
        QTRY_COMPARE_WITH_TIMEOUT(ticks, 4, 5000);
        QTest::qWait(100);
        QCOMPARE(ticks, 4);
        QVERIFY(dispatcher->timersForObject(&timer).isEmpty());
        // An object deleted with timers running (startTimer: its own events): they go with it, and
        // another's stay.
        struct Ticking : QObject {
            int *ticks;
            explicit Ticking(int *t) : ticks(t) { }
            void timerEvent(QTimerEvent *) override { ++*ticks; }
        };
        int goneTicks = 0, keptTicks = 0;
        auto *gone = new Ticking(&goneTicks);
        gone->startTimer(10ms);
        gone->startTimer(15ms);
        Ticking kept(&keptTicks);
        kept.startTimer(10ms);
        QCOMPARE(dispatcher->timersForObject(gone).size(), 2);
        delete gone;
        QTRY_VERIFY_WITH_TIMEOUT(keptTicks >= 3, 5000);
        QCOMPARE(goneTicks, 0);
        QCOMPARE(dispatcher->timersForObject(&kept).size(), 1);
    }

    // A timer started again (its id reused) or an object's timers gone and another's started with
    // their ids: none fires at the old time.
    void timersStartedAgainKeepTheirNewTime()
    {
        QElapsedTimer t;
        t.start();
        qint64 firedAt = -1;
        QTimer timer;
        timer.setSingleShot(true);
        connect(&timer, &QTimer::timeout, this, [&] { firedAt = t.elapsed(); });
        timer.start(30ms);
        timer.start(250ms);
        QTRY_VERIFY_WITH_TIMEOUT(firedAt >= 0, 5000);
        QVERIFY2(firedAt >= 240, qPrintable(QString::number(firedAt)));

        struct Ticking : QObject {
            QElapsedTimer *clock;
            qint64 first = -1;
            explicit Ticking(QElapsedTimer *c) : clock(c) { }
            void timerEvent(QTimerEvent *) override
            {
                if (first < 0)
                    first = clock->elapsed();
            }
        };
        auto *gone = new Ticking(&t);
        gone->startTimer(20ms);
        gone->startTimer(25ms);
        delete gone;
        Ticking later(&t);
        t.restart();
        later.startTimer(250ms);
        later.startTimer(260ms);
        QTRY_VERIFY_WITH_TIMEOUT(later.first >= 0, 5000);
        QVERIFY2(later.first >= 240, qPrintable(QString::number(later.first)));
    }

    // The dispatcher's own calls, as Qt makes them: an id unregistered and registered again with a
    // longer interval keeps only the new time (its old firing cancelled), for one timer and for an
    // object's; unregistering says whether there was anything.
    void unregisteredTimersAreCancelled()
    {
        struct Ticking : QObject {
            QElapsedTimer clock;
            qint64 first = -1;
            void timerEvent(QTimerEvent *) override
            {
                if (first < 0)
                    first = clock.elapsed();
            }
        };
        auto *dispatcher = QAbstractEventDispatcher::instance();
        const auto id = Qt::TimerId(987654);
        Ticking one;
        one.clock.start();
        dispatcher->registerTimer(id, 30ms, Qt::PreciseTimer, &one);
        QVERIFY(dispatcher->unregisterTimer(id));
        QVERIFY(!dispatcher->unregisterTimer(id));
        dispatcher->registerTimer(id, 250ms, Qt::PreciseTimer, &one);
        QTRY_VERIFY_WITH_TIMEOUT(one.first >= 0, 5000);
        QVERIFY2(one.first >= 240, qPrintable(QString::number(one.first)));
        QVERIFY(dispatcher->unregisterTimer(id));

        Ticking all;
        all.clock.start();
        dispatcher->registerTimer(id, 30ms, Qt::PreciseTimer, &all);
        QVERIFY(dispatcher->unregisterTimers(&all));
        QVERIFY(!dispatcher->unregisterTimers(&all));
        dispatcher->registerTimer(id, 250ms, Qt::PreciseTimer, &all);
        QTRY_VERIFY_WITH_TIMEOUT(all.first >= 0, 5000);
        QVERIFY2(all.first >= 240, qPrintable(QString::number(all.first)));
        QVERIFY(dispatcher->unregisterTimers(&all));
    }

    // Each side of a socket fires when it is ready; a disabled notifier does not.
    void socketNotifiers()
    {
        int s[2];
        QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0, s), 0);
        QSocketNotifier readable(s[0], QSocketNotifier::Read);
        QSocketNotifier writable(s[0], QSocketNotifier::Write);
        QByteArray read;
        int writes = 0;
        connect(&readable, &QSocketNotifier::activated, this, [&] {
            char in[16];
            for (ssize_t n; (n = ::read(s[0], in, sizeof in)) > 0;)
                read.append(in, n);
        });
        connect(&writable, &QSocketNotifier::activated, this, [&] {
            ++writes;
            writable.setEnabled(false); // (room to write: once is enough)
        });
        QTRY_COMPARE_WITH_TIMEOUT(writes, 1, 5000);
        QVERIFY(write(s[1], "żółw", 7) == 7);
        QTRY_COMPARE_WITH_TIMEOUT(read, QByteArray("żółw"), 5000);
        QTest::qWait(50);
        QCOMPARE(writes, 1);
        readable.setEnabled(false);
        QVERIFY(write(s[1], "ł", 2) == 2);
        QTest::qWait(50);
        QCOMPARE(read, QByteArray("żółw"));
        close(s[0]);
        close(s[1]);
    }

    // A queued call from another thread wakes a loop that waits with nothing due.
    void postedFromAnotherThreadWakes()
    {
        QEventLoop wait;
        QElapsedTimer t;
        t.start();
        std::thread poster([&] {
            std::this_thread::sleep_for(50ms);
            QMetaObject::invokeMethod(&wait, &QEventLoop::quit, Qt::QueuedConnection);
        });
        QTimer::singleShot(10s, &wait, [&] { wait.exit(1); }); // (a guard)
        const int code = wait.exec();
        poster.join();
        QCOMPARE(code, 0);
        QVERIFY2(t.elapsed() < 2000, qPrintable(QString::number(t.elapsed())));
    }

    // QEventLoop::exit from another thread (no event posted: the dispatcher's interrupt) ends a
    // loop waiting with nothing due at once.
    void exitFromAnotherThreadWakes()
    {
        QEventLoop wait;
        QElapsedTimer t;
        t.start();
        std::thread quitter([&] {
            std::this_thread::sleep_for(50ms);
            wait.exit(3);
        });
        QTimer::singleShot(10s, &wait, [&] { wait.exit(1); }); // (a guard)
        const int code = wait.exec();
        quitter.join();
        QCOMPARE(code, 3);
        QVERIFY2(t.elapsed() < 2000, qPrintable(QString::number(t.elapsed())));
    }

    // A loop with nothing to do waits in its rounds, not spinning; a display not lost calls no `lost`.
    void waitsWithoutSpinning()
    {
        const int rounds = g_display->rounds;
        const int lost = g_display->lostCalls;
        QEventLoop wait;
        QTimer::singleShot(200ms, &wait, &QEventLoop::quit);
        wait.exec();
        QVERIFY2(g_display->rounds - rounds < 20, qPrintable(QString::number(g_display->rounds - rounds)));
        QCOMPARE(g_display->lostCalls, lost);
    }

    // An object that asked deleteLater in a handler of Qt's loop, then entered a nested loop (a
    // dialog, a wait): it lives until that loop returns — Qt's levels decide, the dispatcher's
    // wakes send nothing by name — and goes after.
    void deleteLaterWaitsForANestedLoop()
    {
        QPointer<QObject> doomed = new QObject;
        bool aliveAfterNested = false;
        QEventLoop outer;
        QTimer::singleShot(0ms, &outer, [&] {
            doomed->deleteLater();
            QEventLoop nested;
            QTimer::singleShot(80ms, &nested, &QEventLoop::quit);
            std::thread poster([&] { // (wakes while the nested loop waits)
                for (int i = 0; i < 5; ++i) {
                    std::this_thread::sleep_for(10ms);
                    QMetaObject::invokeMethod(&nested, [] { }, Qt::QueuedConnection);
                }
            });
            nested.exec();
            poster.join();
            aliveAfterNested = !doomed.isNull();
            QTimer::singleShot(30ms, &outer, &QEventLoop::quit);
        });
        outer.exec();
        QVERIFY(aliveAfterNested);
        QVERIFY(doomed.isNull());
    }

    void deleteLaterDeletes()
    {
        QPointer<QObject> doomed = new QObject;
        doomed->deleteLater();
        QEventLoop wait;
        QTimer::singleShot(30ms, &wait, &QEventLoop::quit);
        wait.exec();
        QVERIFY(doomed.isNull());
    }

    // The platform's own tasks (its timers, a task posted from a worker) run while Qt's loop
    // waits in it.
    void platformTasksRunInQtsLoop()
    {
        int platformTimer = 0;
        int posted = 0;
        g_display->loop.postDelayed(20ms, [&] { ++platformTimer; });
        std::thread worker([&] {
            std::this_thread::sleep_for(30ms);
            g_display->loop.post([&] { ++posted; });
        });
        QTRY_VERIFY_WITH_TIMEOUT(platformTimer == 1 && posted == 1, 5000);
        worker.join();
    }

    // A round that says the display is lost: the dispatcher calls `lost` (the app's exit).
    void lostDisplay()
    {
        const int before = g_display->lostCalls;
        g_display->lostNow = true;
        QTRY_COMPARE_WITH_TIMEOUT(g_display->lostCalls, before + 1, 5000);
    }

    // processEvents without waiting does one round that does not block.
    void processEventsWithoutWaiting()
    {
        const int before = g_display->rounds;
        QElapsedTimer t;
        t.start();
        QCoreApplication::processEvents();
        QVERIFY(t.elapsed() < 500);
        QCOMPARE(g_display->rounds, before + 1);
    }
};

int main(int argc, char **argv)
{
    Display display;
    g_display = &display;
    QtLoopHost loop(
            display.loop, [&](std::chrono::milliseconds wait) { return display.round(wait); },
            [&] { ++display.lostCalls; });
    QCoreApplication::setEventDispatcher(new qtloop::QtDispatcher(loop));
    QCoreApplication app(argc, argv);
    TestAtramentQtDispatcher test;
    return QTest::qExec(&test, argc, argv);
}

#include "tst_atrament_qtdispatcher.moc"
