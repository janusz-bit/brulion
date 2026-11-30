// The platforms' own queue of posted tasks and timers (ui/taskqueue.h), on a clock the test moves:
// tasks in order and never inside post(), timers when due and in order of their time, a cancelled
// one never, the wait until the next, and post() from another thread.
#include "ui/taskqueue.h"

#include <QtTest>

#include <thread>
#include <vector>

using namespace brulion::atrament;
using namespace std::chrono_literals;

class TestTaskQueue : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void postedInOrder();
    void postedDuringARunWaitsForTheNext();
    void timersWhenDue();
    void cancelled();
    void cancelledByAnEarlierOne();
    void waitUntilTheNext();
    void postWakesOnce();
    void postFromAnotherThread();
};

using Clock = std::chrono::steady_clock;
const Clock::time_point t0{};

void TestTaskQueue::postedInOrder()
{
    TaskQueue q;
    std::vector<int> ran;
    q.post([&] { ran.push_back(1); });
    q.post([&] { ran.push_back(2); });
    QVERIFY(ran.empty());
    q.runDue(t0);
    QCOMPARE(ran, (std::vector<int>{1, 2}));
    q.runDue(t0);
    QCOMPARE(ran.size(), 2u);
}

void TestTaskQueue::postedDuringARunWaitsForTheNext()
{
    TaskQueue q;
    int inner = 0;
    q.post([&] { q.post([&] { ++inner; }); });
    q.runDue(t0);
    QCOMPARE(inner, 0);
    QCOMPARE(q.untilNext(1s, t0), 0ms);
    q.runDue(t0);
    QCOMPARE(inner, 1);
}

void TestTaskQueue::timersWhenDue()
{
    TaskQueue q;
    std::vector<int> ran;
    q.schedule(t0, 30ms, [&] { ran.push_back(30); });
    q.schedule(t0, 10ms, [&] { ran.push_back(10); });
    q.runDue(t0 + 9ms);
    QVERIFY(ran.empty());
    q.runDue(t0 + 10ms); // (due: exactly then)
    QCOMPARE(ran, (std::vector<int>{10}));
    q.runDue(t0 + 40ms);
    QCOMPARE(ran, (std::vector<int>{10, 30}));
    q.runDue(t0 + 100ms);
    QCOMPARE(ran.size(), 2u);
}

void TestTaskQueue::cancelled()
{
    TaskQueue q;
    int ran = 0;
    const TimerId id = q.schedule(t0, 10ms, [&] { ++ran; });
    QVERIFY(id != 0);
    q.cancel(id);
    q.cancel(id); // (twice: nothing)
    q.runDue(t0 + 1s);
    QCOMPARE(ran, 0);
    QCOMPARE(q.untilNext(500ms, t0), 500ms);
}

void TestTaskQueue::cancelledByAnEarlierOne()
{
    TaskQueue q;
    int second = 0;
    TimerId later = 0;
    q.schedule(t0, 5ms, [&] { q.cancel(later); });
    later = q.schedule(t0, 6ms, [&] { ++second; });
    q.runDue(t0 + 10ms);
    QCOMPARE(second, 0);
}

void TestTaskQueue::waitUntilTheNext()
{
    TaskQueue q;
    QCOMPARE(q.untilNext(100ms, t0), 100ms);
    q.schedule(t0, 40ms, [] { });
    QCOMPARE(q.untilNext(100ms, t0), 40ms);
    QCOMPARE(q.untilNext(100ms, t0 + 39'500us), 1ms); // (rounded up: never woken early)
    QCOMPARE(q.untilNext(100ms, t0 + 50ms), 0ms);
    QCOMPARE(q.untilNext(20ms, t0), 20ms);
}

void TestTaskQueue::postWakesOnce()
{
    // post() says when the queue was empty: the platform wakes its loop only then.
    TaskQueue q;
    QVERIFY(q.post([] { }));
    QVERIFY(!q.post([] { }));
    q.runDue(t0);
    QVERIFY(q.post([] { }));
}

void TestTaskQueue::postFromAnotherThread()
{
    TaskQueue q;
    int ran = 0;
    std::thread other([&] {
        for (int i = 0; i < 1000; ++i)
            q.post([&] { ++ran; });
    });
    int rounds = 0;
    while (ran < 1000 && rounds++ < 100000)
        q.runDue(t0);
    other.join();
    q.runDue(t0);
    QCOMPARE(ran, 1000);
}

QTEST_GUILESS_MAIN(TestTaskQueue)
#include "tst_atrament_taskqueue.moc"
