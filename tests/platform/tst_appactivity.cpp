// AppActivity (src/platform/appactivity.h): the app's state told once per change, "active" only on
// its own changes, inactive until a feeder tells it otherwise.
#include "appactivity.h"

#include <QSignalSpy>
#include <QTest>

using brulion::platform::AppActivity;

class TestAppActivity : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void inactiveUntilTold();
    void changesToldOnce();
    void activeOnlyOnItsOwnChanges();
    void inFrontOrNot();
};

void TestAppActivity::inactiveUntilTold()
{
    QCOMPARE(AppActivity::instance().state(), Qt::ApplicationInactive);
    QVERIFY(!AppActivity::instance().isActive());
}

void TestAppActivity::changesToldOnce()
{
    AppActivity &a = AppActivity::instance();
    QSignalSpy states(&a, &AppActivity::stateChanged);
    a.setState(Qt::ApplicationActive);
    a.setState(Qt::ApplicationActive);
    QCOMPARE(states.size(), 1);
    QCOMPARE(states.at(0).at(0).value<Qt::ApplicationState>(), Qt::ApplicationActive);
    QVERIFY(a.isActive());
}

// In front → behind another window → suspended → in front: every state told, "active" twice.
void TestAppActivity::activeOnlyOnItsOwnChanges()
{
    AppActivity &a = AppActivity::instance();
    a.setState(Qt::ApplicationActive);
    QSignalSpy states(&a, &AppActivity::stateChanged);
    QSignalSpy active(&a, &AppActivity::activeChanged);
    a.setState(Qt::ApplicationInactive);
    a.setState(Qt::ApplicationSuspended);
    a.setState(Qt::ApplicationActive);
    QCOMPARE(states.size(), 3);
    QCOMPARE(active.size(), 2);
    QCOMPARE(active.at(0).at(0).toBool(), false);
    QCOMPARE(active.at(1).at(0).toBool(), true);
}

// A feeder that knows only in front or not (the entry without Qt Quick: its window's activity).
void TestAppActivity::inFrontOrNot()
{
    AppActivity &a = AppActivity::instance();
    a.setActive(false);
    QCOMPARE(a.state(), Qt::ApplicationInactive);
    a.setActive(true);
    QCOMPARE(a.state(), Qt::ApplicationActive);
    QVERIFY(a.isActive());
}

QTEST_GUILESS_MAIN(TestAppActivity)
#include "tst_appactivity.moc"
