// The main loop of Atrament's own Linux platforms (src/atrament/freedesktop/eventloop.h): a task
// posted from another thread wakes a round at once, timers run when due in their order and not
// when cancelled (one cancelling another), the wait is cut to the nearest timer, a readable fd is
// reported.
#include "freedesktop/eventloop.h"

#include <QElapsedTimer>
#include <QtTest>

#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>

#include <thread>
#include <vector>

using namespace brulion::atrament;
using namespace brulion::atrament::freedesktop;
using namespace std::chrono_literals;

class TestAtramentEventLoop : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void postedFromAnotherThreadWakes()
    {
        EventLoop loop;
        int fds[2];
        QCOMPARE(pipe(fds), 0);
        int ran = 0;
        std::thread poster([&] {
            std::this_thread::sleep_for(50ms);
            loop.post([&] { ++ran; });
        });
        QElapsedTimer t;
        t.start();
        QCOMPARE(loop.round(fds[0], 5000ms), short(0)); // (woken by the post, the fd not ready)
        poster.join();
        QVERIFY2(t.elapsed() < 2000, qPrintable(QString::number(t.elapsed())));
        QCOMPARE(ran, 0); // (posted tasks run in runDue)
        loop.runDue();
        QCOMPARE(ran, 1);
        // A readable fd is reported.
        QVERIFY(write(fds[1], "x", 1) == 1);
        QVERIFY(loop.round(fds[0], 1000ms) & POLLIN);
        close(fds[0]);
        close(fds[1]);
    }

    // Another fd watched: its callback runs in the round it is readable in, not after unwatch.
    void watchedFd()
    {
        EventLoop loop;
        int display[2], other[2];
        QCOMPARE(pipe(display), 0);
        QCOMPARE(pipe(other), 0);
        int readable = 0;
        loop.watch(other[0], [&] {
            char c;
            QVERIFY(read(other[0], &c, 1) == 1);
            ++readable;
        });
        QVERIFY(write(other[1], "x", 1) == 1);
        QElapsedTimer t;
        t.start();
        QCOMPARE(loop.round(display[0], 5000ms), short(0));
        QVERIFY(t.elapsed() < 2000);
        QCOMPARE(readable, 1);
        // Watched again: the new callback instead of the old one.
        int again = 0;
        loop.watch(other[0], [&] {
            char c;
            QVERIFY(read(other[0], &c, 1) == 1);
            ++again;
        });
        QVERIFY(write(other[1], "z", 1) == 1);
        loop.round(display[0], 5000ms);
        QCOMPARE(readable, 1);
        QCOMPARE(again, 1);
        loop.unwatch(other[0]);
        QVERIFY(write(other[1], "y", 1) == 1);
        loop.round(display[0], 50ms);
        QCOMPARE(readable, 1);
        for (int fd : {display[0], display[1], other[0], other[1]})
            close(fd);
    }

    // A watched pipe whose writer closes after its data was read: the end alone (POLLHUP, no
    // POLLIN) runs the callback too — a drop's read waits for it.
    void watchedFdsEnd()
    {
        EventLoop loop;
        int display[2], other[2];
        QCOMPARE(pipe(display), 0);
        QCOMPARE(pipe(other), 0);
        int calls = 0;
        loop.watch(other[0], [&] { ++calls; });
        close(other[1]);
        QElapsedTimer t;
        t.start();
        loop.round(display[0], 5000ms);
        QVERIFY(t.elapsed() < 2000);
        QCOMPARE(calls, 1);
        loop.unwatch(other[0]);
        for (int fd : {display[0], display[1], other[0]})
            close(fd);
    }

    // A callback that unwatches another fd readable in the same round: that one's callback does
    // not run (its fd may be closed, and reused).
    void unwatchedInTheRound()
    {
        EventLoop loop;
        int display[2], a[2], b[2];
        QCOMPARE(pipe(display), 0);
        QCOMPARE(pipe(a), 0);
        QCOMPARE(pipe(b), 0);
        int aCalls = 0, bCalls = 0;
        loop.watch(a[0], [&] {
            ++aCalls;
            loop.unwatch(b[0]);
        });
        loop.watch(b[0], [&] {
            ++bCalls;
            loop.unwatch(a[0]);
        });
        QVERIFY(write(a[1], "x", 1) == 1);
        QVERIFY(write(b[1], "y", 1) == 1);
        loop.round(display[0], 5000ms);
        QCOMPARE(aCalls + bCalls, 1); // (whichever ran first took the other's away)
        for (int fd : {display[0], display[1], a[0], a[1], b[0], b[1]})
            close(fd);
    }

    // An fd watched for room to write (a process's stdin, a socket's full buffer: Qt's write
    // notifiers) beside its watch for reading: each runs when its own side is ready, and unwatching
    // one side keeps the other.
    void watchedForWriting()
    {
        EventLoop loop;
        int display[2], s[2];
        QCOMPARE(pipe(display), 0);
        QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0, s), 0);
        int readable = 0, writable = 0;
        loop.watch(s[0], [&] {
            char in[8];
            while (read(s[0], in, sizeof in) > 0) { }
            ++readable;
        });
        loop.watch(s[0], EventLoop::Writable, [&] { ++writable; });
        loop.round(display[0], 5000ms); // (room to write, nothing to read)
        QCOMPARE(writable, 1);
        QCOMPARE(readable, 0);
        // Its buffer full: no room until the other end reads.
        char block[4096] = {};
        while (write(s[0], block, sizeof block) > 0) { }
        loop.round(display[0], 50ms);
        QCOMPARE(writable, 1);
        QVERIFY(write(s[1], "ż", 2) == 2);
        loop.round(display[0], 5000ms);
        QCOMPARE(readable, 1);
        QCOMPARE(writable, 1);
        while (read(s[1], block, sizeof block) > 0) { }
        loop.round(display[0], 5000ms);
        QCOMPARE(writable, 2);
        QCOMPARE(readable, 1);
        // The writing side unwatched, the reading one stays.
        loop.unwatch(s[0], EventLoop::Writable);
        QVERIFY(write(s[1], "ł", 2) == 2);
        loop.round(display[0], 5000ms);
        QCOMPARE(writable, 2);
        QCOMPARE(readable, 2);
        loop.unwatch(s[0]);
        QVERIFY(write(s[1], "ó", 2) == 2);
        loop.round(display[0], 50ms);
        QCOMPARE(readable, 2);
        for (int fd : {display[0], display[1], s[0], s[1]})
            close(fd);
    }

    void timersInOrderAndCancelled()
    {
        EventLoop loop;
        // Nothing posted, no timer: a round waits the time it was given.
        {
            int fds[2];
            QCOMPARE(pipe(fds), 0);
            QElapsedTimer quiet;
            quiet.start();
            loop.round(fds[0], 100ms);
            QVERIFY2(quiet.elapsed() >= 90, qPrintable(QString::number(quiet.elapsed())));
            close(fds[0]);
            close(fds[1]);
        }
        std::vector<int> order;
        loop.postDelayed(30ms, [&] { order.push_back(2); });
        loop.postDelayed(10ms, [&] { order.push_back(1); });
        const TimerId cancelled = loop.postDelayed(5ms, [&] { order.push_back(99); });
        loop.cancel(cancelled);
        // The nearest timer cuts the wait.
        QVERIFY(loop.untilNextTimer(1000ms) <= 10ms);
        QCOMPARE(loop.untilNextTimer(0ms), 0ms);
        std::this_thread::sleep_for(15ms);
        loop.runDue();
        QCOMPARE(order, std::vector<int>{1});
        std::this_thread::sleep_for(25ms);
        loop.runDue();
        QCOMPARE(order, (std::vector<int>{1, 2}));
        QCOMPARE(loop.untilNextTimer(500ms), 500ms); // (none left)
        // Two due in the same round, the first cancelling the second: it does not run.
        TimerId victim = 0;
        loop.postDelayed(0ms, [&] { loop.cancel(victim); });
        victim = loop.postDelayed(0ms, [&] { order.push_back(3); });
        loop.runDue();
        QCOMPARE(order, (std::vector<int>{1, 2}));
    }
};

QTEST_GUILESS_MAIN(TestAtramentEventLoop)
#include "tst_atrament_eventloop.moc"
