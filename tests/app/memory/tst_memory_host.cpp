// MemoryPolicy over a host (src/app/ui/memoryhost.h): the policy without Qt Quick (M4's gate) learns
// the app's presence and the user's actions from its host, and has the host give back its caches.
// A fake host here: no window, no QML engine (QtCore only).
#include "memoryhost.h"
#include "memorykeeper.h"
#include "memorypolicy.h"
#include "processmemory.h"

#include <QSignalSpy>
#include <QTest>

#include <memory>

using namespace brulion::ui;
using namespace std::chrono_literals;

namespace {

struct FakeHost : MemoryHost {
    Presence now = Presence::InFront;
    std::vector<bool> releases; // releaseCaches' `hidden`, call by call
    Presence presence() const override { return now; }
    void releaseCaches(bool hidden) override { releases.push_back(hidden); }
};

struct Policy {
    MemoryPolicy policy;
    FakeHost *host = nullptr;
    QSignalSpy letGo{&policy, &MemoryPolicy::letGo};
    QSignalSpy released{&policy, &MemoryPolicy::released};
    Policy()
    {
        policy.setSavesMemory(true);
        policy.setUnfocusedMs(60);
        policy.setHiddenMs(40);
        policy.setStartMs(40);
        policy.setIdleMs(0);
        auto fake = std::make_unique<FakeHost>();
        host = fake.get();
        policy.setHost(std::move(fake));
    }
    void becomes(MemoryHost::Presence presence)
    {
        host->now = presence;
        host->changed();
    }
};

} // namespace

class TestMemoryHost : public QObject {
    Q_OBJECT
private Q_SLOTS:
    // setHost gives the host its callbacks; nobody else does.
    void callbacksSetByThePolicy()
    {
        Policy p;
        QVERIFY(p.host->changed);
        QVERIFY(p.host->used);
    }

    // Without a host the app is in front for good: never away, but letting go on demand works.
    void withoutAHostInFront()
    {
        MemoryPolicy policy;
        policy.setSavesMemory(true);
        policy.setHiddenMs(20);
        policy.setUnfocusedMs(20);
        QSignalSpy released(&policy, &MemoryPolicy::released);
        QTest::qWait(80);
        QVERIFY(policy.inUse());
        policy.letGoNow(true);
        QTRY_COMPARE_WITH_TIMEOUT(released.size(), 1, 5000);
    }

    // No window shown: away after hiddenMs, everything hidden let go, the host's caches released
    // as hidden; back in front: in use again.
    void awayAndBack()
    {
        Policy p;
        p.becomes(MemoryHost::Presence::InFront);
        QVERIFY(p.policy.inUse());
        p.becomes(MemoryHost::Presence::Away);
        QTRY_VERIFY_WITH_TIMEOUT(!p.policy.inUse(), 5000);
        QCOMPARE(p.letGo.size(), 1);
        QCOMPARE(p.letGo.at(0).at(0).toBool(), true);
        QTRY_COMPARE_WITH_TIMEOUT(p.released.size(), 1, 5000);
        QCOMPARE(p.host->releases, std::vector<bool>{true});
        p.becomes(MemoryHost::Presence::InFront);
        QVERIFY(p.policy.inUse());
    }

    // Shown, another program in front: away after unfocusedMs, the caches released as shown.
    void anotherProgramInFront()
    {
        Policy p;
        p.becomes(MemoryHost::Presence::InFront);
        p.becomes(MemoryHost::Presence::Shown);
        QTRY_VERIFY_WITH_TIMEOUT(!p.policy.inUse(), 5000);
        QCOMPARE(p.letGo.at(0).at(0).toBool(), false);
        QTRY_COMPARE_WITH_TIMEOUT(p.released.size(), 1, 5000);
        QCOMPARE(p.host->releases, std::vector<bool>{false});
    }

    // The user's actions come from the host: nothing done for idleMs → idle.
    void usedFromTheHost()
    {
        Policy p;
        p.becomes(MemoryHost::Presence::InFront);
        QSignalSpy idle(&p.policy, &MemoryPolicy::idle);
        p.policy.setIdleMs(40);
        p.host->used();
        QTRY_COMPARE_WITH_TIMEOUT(idle.size(), 1, 5000);
    }

    // The app leaving the front (another program in front, or no window shown): the keeper hands
    // back what is free at once — the system counts it against the app —, once each time it leaves.
    void keeperReleasesWhenTheAppLeavesTheFront()
    {
        if (!brulion::platform::canReleaseFreeMemory())
            QSKIP("This platform cannot hand free memory back");
        MemoryKeeper *keeper = MemoryKeeper::instance();
        QVERIFY(keeper);
        Policy p;
        p.policy.setHiddenMs(600000); // (no "away" meanwhile: its release would run the keeper too)
        p.policy.setUnfocusedMs(600000);
        p.becomes(MemoryHost::Presence::InFront);
        QTRY_VERIFY_WITH_TIMEOUT(!keeper->pending(), 5000);
        const int runs = keeper->runs();
        p.becomes(MemoryHost::Presence::Shown);
        QTRY_COMPARE_WITH_TIMEOUT(keeper->runs(), runs + 1, 5000);
        p.becomes(MemoryHost::Presence::Shown); // (still out of the front: nothing new)
        p.becomes(MemoryHost::Presence::Away);
        QTest::qWait(100);
        QCOMPARE(keeper->runs(), runs + 1);
        p.becomes(MemoryHost::Presence::InFront);
        QTest::qWait(100);
        QCOMPARE(keeper->runs(), runs + 1);
        p.becomes(MemoryHost::Presence::Away);
        QTRY_COMPARE_WITH_TIMEOUT(keeper->runs(), runs + 2, 5000);
    }

    // A host set again: the new one is asked, the old one's callbacks no longer reach the policy.
    void anotherHost()
    {
        Policy p;
        p.becomes(MemoryHost::Presence::InFront);
        auto second = std::make_unique<FakeHost>();
        FakeHost *now = second.get();
        now->now = MemoryHost::Presence::Away;
        p.policy.setHost(std::move(second));
        QTRY_VERIFY_WITH_TIMEOUT(!p.policy.inUse(), 5000);
        QTRY_COMPARE_WITH_TIMEOUT(now->releases.size(), std::size_t(1), 5000);
    }
};

QTEST_GUILESS_MAIN(TestMemoryHost)
#include "tst_memory_host.moc"
