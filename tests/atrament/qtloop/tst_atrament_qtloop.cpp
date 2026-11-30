// Qt's dispatcher (src/atrament/qtloop/qtdispatcher.h) where Qt's loop never runs — Android's main
// thread, whose looper is Java's: only the platform's own rounds run (here freedesktop's EventLoop
// through its QtLoopHost, polling a pipe nobody writes), and QTimers, queued calls from other
// threads, deleteLater and socket notifiers still happen. Qt's loop running over the same
// dispatcher (exec, nested loops): tst_atrament_qtdispatcher.
#include "freedesktop/qtloophost.h"
#include "qtloop/qtdispatcher.h"

#include <QCoreApplication>
#include <QElapsedTimer>
#include <QPointer>
#include <QSocketNotifier>
#include <QTimer>
#include <QtTest>

#include <sys/socket.h>
#include <unistd.h>

#include <atomic>
#include <functional>
#include <thread>

using namespace brulion::atrament;
using namespace std::chrono_literals;

namespace {

struct Looper {
    freedesktop::EventLoop loop;
    int fds[2] = {-1, -1};
    int waits = 0; // Qt's loop waiting in it
    Looper() { (void)!pipe(fds); }
    ~Looper()
    {
        close(fds[0]);
        close(fds[1]);
    }
    void round(std::chrono::milliseconds most)
    {
        loop.round(fds[0], most);
        loop.runDue();
    }
    // The looper's own rounds (Java's on Android) until `done` or `timeout`.
    bool runUntil(const std::function<bool()> &done, std::chrono::milliseconds timeout = 5s)
    {
        QElapsedTimer t;
        t.start();
        while (!done()) {
            if (t.elapsed() > timeout.count())
                return false;
            round(10ms);
        }
        return true;
    }
};

// The host the dispatcher rides, counting the tasks posted to the looper.
struct Counting final : qtloop::LoopHost {
    qtloop::LoopHost &inner;
    std::atomic<int> posts{0};
    explicit Counting(qtloop::LoopHost &i) : inner(i) { }
    void post(std::function<void()> task) override
    {
        ++posts;
        inner.post(std::move(task));
    }
    TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) override
    {
        return inner.postDelayed(delay, std::move(task));
    }
    void cancel(TimerId timer) override { inner.cancel(timer); }
    void watch(int fd, Side side, std::function<void()> ready) override { inner.watch(fd, side, std::move(ready)); }
    void unwatch(int fd, Side side) override { inner.unwatch(fd, side); }
    void waitOnce(std::chrono::milliseconds most) override { inner.waitOnce(most); }
};

Looper *g_looper = nullptr;
Counting *g_host = nullptr;

} // namespace

class TestAtramentQtLoop : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void timerFires()
    {
        QElapsedTimer t;
        t.start();
        qint64 firedAt = -1;
        QTimer::singleShot(60ms, this, [&] { firedAt = t.elapsed(); });
        QVERIFY(g_looper->runUntil([&] { return firedAt >= 0; }));
        QVERIFY2(firedAt >= 55 && firedAt < 2000, qPrintable(QString::number(firedAt)));
    }

    // A queued call from a worker (the notebook's watcher, a sync) runs without Qt's loop; many
    // posts with one wake on its way at a time still run once each.
    void queuedCallFromAnotherThread()
    {
        int called = 0;
        std::thread worker([&] {
            std::this_thread::sleep_for(30ms);
            QMetaObject::invokeMethod(this, [&] { ++called; }, Qt::QueuedConnection);
        });
        QVERIFY(g_looper->runUntil([&] { return called == 1; }));
        worker.join();
        const int posts = g_host->posts;
        for (int i = 0; i < 50; ++i)
            QMetaObject::invokeMethod(this, [&] { ++called; }, Qt::QueuedConnection);
        QCOMPARE(g_host->posts - posts, 1); // (one wake for them all)
        QVERIFY(g_looper->runUntil([&] { return called == 51; }));
        g_looper->round(20ms);
        QCOMPARE(called, 51);
    }

    // deleteLater at Qt's top (a handler run by the looper): gone in the looper's next rounds.
    void deleteLaterDeletes()
    {
        QPointer<QObject> doomed = new QObject;
        doomed->deleteLater();
        QVERIFY(g_looper->runUntil([&] { return doomed.isNull(); }));
    }

    void socketNotifier()
    {
        int s[2];
        QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0, s), 0);
        QByteArray read;
        {
            QSocketNotifier readable(s[0], QSocketNotifier::Read);
            connect(&readable, &QSocketNotifier::activated, this, [&] {
                char in[16];
                for (ssize_t n; (n = ::read(s[0], in, sizeof in)) > 0;)
                    read.append(in, n);
            });
            QVERIFY(write(s[1], "źdźbło", 9) == 9);
            QVERIFY(g_looper->runUntil([&] { return read == QByteArray("źdźbło"); }));
        }
        close(s[0]);
        close(s[1]);
    }

    // The looper's rounds never make Qt wait inside them.
    void neverWaitsInside()
    {
        const int waits = g_looper->waits;
        int ticks = 0;
        QTimer timer;
        timer.setInterval(5ms);
        connect(&timer, &QTimer::timeout, this, [&] { ++ticks; });
        timer.start();
        QVERIFY(g_looper->runUntil([&] { return ticks >= 3; }));
        QCOMPARE(g_looper->waits, waits);
    }

    // A dispatcher gone with its wake on the way: the task finds no one.
    void wakeAfterTheDispatcherIsGone()
    {
        int lost = 0;
        freedesktop::QtLoopHost host(g_looper->loop, [](std::chrono::milliseconds) { return true; }, [&] { ++lost; });
        {
            qtloop::QtDispatcher other(host);
            other.wakeUp();
        }
        g_looper->round(0ms);
        QCOMPARE(lost, 0);
    }
};

int main(int argc, char **argv)
{
    Looper looper;
    g_looper = &looper;
    freedesktop::QtLoopHost host(
            looper.loop,
            [&](std::chrono::milliseconds most) {
                ++looper.waits;
                looper.round(most);
                return true;
            },
            [] {});
    Counting counting(host);
    g_host = &counting;
    QCoreApplication::setEventDispatcher(new qtloop::QtDispatcher(counting));
    QCoreApplication app(argc, argv);
    TestAtramentQtLoop test;
    return QTest::qExec(&test, argc, argv);
}

#include "tst_atrament_qtloop.moc"
