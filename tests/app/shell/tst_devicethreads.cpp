// The user's devices and their threads in one list (shell/devicethreads.h): the order — this device
// first, the others by when they were last used, those not paired last, each one's threads under it
// (running, queued, asking first, then ended, newest first), an offline device without threads one
// row —, what each row says (raw: dates and states as they are), the counts of the rail's dot,
// ActiveThreads' rows for the tree's Agents section, opening a thread and pairing a device, and the
// model as Qt's tester checks it.
#include "devicethreads.h"

#include <QAbstractItemModelTester>
#include <QSignalSpy>
#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::shell;

namespace {

const QDateTime Now = QDateTime(QDate(2026, 11, 30), QTime(22, 30), QTimeZone::UTC);

acp::RemoteChat chat(const QString &name, const QString &state, const QString &ended = QString())
{
    acp::RemoteChat c;
    c.path = u"AI/2026-11-30 "_s + name + u".md"_s;
    c.name = name;
    c.state = state;
    c.partnerName = u"Claude Code"_s;
    c.ended = ended;
    return c;
}

DeviceSnapshot device(const QString &id, const QString &name, int minutesSinceUse, QList<acp::RemoteChat> chats = {})
{
    DeviceSnapshot d;
    d.id = id;
    d.name = name;
    d.lastSeen = Now.addSecs(-60);
    d.lastActive = Now.addSecs(-60 * minutesSinceUse);
    d.chats = std::move(chats);
    return d;
}

QList<DeviceSnapshot> sample()
{
    DeviceSnapshot here = device(u"this"_s, u"Laptop"_s, 0, {chat(u"Plan tygodnia"_s, u"running"_s)});
    here.thisDevice = true;
    DeviceSnapshot phone = device(u"http://nixos:8790#dev_7"_s, u"Pixel Jadwigi"_s, 5,
                                  {chat(u"Stary"_s, u"idle"_s, u"2026-11-30T21:00:00Z"_s), chat(u"Żółw"_s, u"asking"_s),
                                   chat(u"Nowszy"_s, u"idle"_s, u"2026-11-30T22:00:00Z"_s)});
    phone.kind = acp::DeviceKind::Phone;
    phone.scopes = acp::Scope::See | acp::Scope::Steer;
    phone.chats[1].question = u"Dodać przypomnienie?"_s;
    phone.chats[2].changed = 2; // ("Nowszy": its last turn changed two files there)
    DeviceSnapshot nixos = device(u"http://nixos:8790#host"_s, u"nixos"_s, 1, {chat(u"Popraw testy"_s, u"queued"_s)});
    nixos.chats[0].project = u"brulion"_s;
    nixos.chats[0].branch = u"popraw-testy"_s;
    DeviceSnapshot old = device(u"http://stary:8790#host"_s, u"stary"_s, 3000);
    old.connection = u"offline"_s;
    DeviceSnapshot offer = device(u"http://nowy:8790#host"_s, u"nowy"_s, 0);
    offer.connection = u"notPaired"_s;
    offer.lastActive = QDateTime();
    return {offer, phone, old, nixos, here};
}

QString rowText(const DeviceThreads &m, int row)
{
    const QModelIndex i = m.index(row);
    if (m.data(i, DeviceThreads::RowKindRole).toString() == u"device")
        return u"# "_s + m.data(i, DeviceThreads::DeviceNameRole).toString();
    return m.data(i, DeviceThreads::TitleRole).toString();
}

} // namespace

class TestDeviceThreads : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void theOrder()
    {
        DeviceThreads m;
        QAbstractItemModelTester tester(&m, QAbstractItemModelTester::FailureReportingMode::QtTest);
        m.setDevices(sample());
        QStringList rows;
        for (int r = 0; r < m.rowCount(); ++r)
            rows << rowText(m, r);
        QCOMPARE(rows, (QStringList{u"# Laptop"_s, u"Plan tygodnia"_s,                        // this device first
                                    u"# nixos"_s, u"Popraw testy"_s,                          // used a minute ago
                                    u"# Pixel Jadwigi"_s, u"Żółw"_s, u"Nowszy"_s, u"Stary"_s, // asking, then ended
                                    u"# stary"_s,                                             // offline, no threads
                                    u"# nowy"_s}));                                           // not paired: last
        // The pure function says the same.
        QCOMPARE(deviceRows(sample()).size(), m.rowCount());
    }

    void whatARowSays()
    {
        DeviceThreads m;
        m.setDevices(sample());
        const auto at = [&m](int row, DeviceThreads::Role role) { return m.data(m.index(row), role); };
        // A device.
        QCOMPARE(at(4, DeviceThreads::RowKindRole).toString(), u"device"_s);
        QCOMPARE(at(4, DeviceThreads::DeviceKindRole).toString(), u"phone"_s);
        QCOMPARE(at(4, DeviceThreads::ConnectionRole).toString(), u"online"_s);
        QCOMPARE(at(4, DeviceThreads::LastSeenRole).toDateTime(), Now.addSecs(-60));
        QCOMPARE(at(0, DeviceThreads::ThisDeviceRole).toBool(), true);
        QCOMPARE(at(4, DeviceThreads::ThisDeviceRole).toBool(), false);
        // A thread: its device's id on it too (sections), its words raw.
        QCOMPARE(at(5, DeviceThreads::RowKindRole).toString(), u"thread"_s);
        QCOMPARE(at(5, DeviceThreads::DeviceIdRole).toString(), u"http://nixos:8790#dev_7"_s);
        QCOMPARE(at(5, DeviceThreads::DeviceNameRole).toString(), u"Pixel Jadwigi"_s);
        QCOMPARE(at(5, DeviceThreads::PathRole).toString(), u"AI/2026-11-30 Żółw.md"_s);
        QCOMPARE(at(5, DeviceThreads::StateRole).toString(), u"asking"_s);
        QCOMPARE(at(5, DeviceThreads::WaitingForYouRole).toBool(), true);
        QCOMPARE(at(5, DeviceThreads::StatusRole).toString(), u"Dodać przypomnienie?"_s); // (its question)
        QCOMPARE(at(5, DeviceThreads::ThreadKindRole).toString(), u"chat"_s);
        QCOMPARE(at(5, DeviceThreads::AgentNameRole).toString(), u"Claude Code"_s);
        QCOMPARE(at(5, DeviceThreads::CanSteerRole).toBool(), true);
        QCOMPARE(at(5, DeviceThreads::CanStartRole).toBool(), false); // (the phone does not let it)
        QCOMPARE(at(6, DeviceThreads::StateRole).toString(), u"ended"_s);
        QCOMPARE(at(6, DeviceThreads::ChangedFilesRole).toInt(), 2);
        QCOMPARE(at(6, DeviceThreads::UpdatedRole).toDateTime(),
                 QDateTime(QDate(2026, 11, 30), QTime(22, 0), QTimeZone::UTC));
        QCOMPARE(at(3, DeviceThreads::ThreadKindRole).toString(), u"code"_s); // (a project's)
        QCOMPARE(at(3, DeviceThreads::ProjectRole).toString(), u"brulion"_s);
        QCOMPARE(at(3, DeviceThreads::BranchRole).toString(), u"popraw-testy"_s);
        QCOMPARE(at(3, DeviceThreads::StateRole).toString(), u"queued"_s);
        QCOMPARE(at(3, DeviceThreads::ChangedFilesRole).toInt(), 0);
        // A device's row has no thread: its thread's roles empty (a delegate's required properties).
        QCOMPARE(at(0, DeviceThreads::PathRole), QVariant(QString()));
        QCOMPARE(at(0, DeviceThreads::WaitingForYouRole), QVariant(false));
        QVERIFY(m.roleNames().values().contains("waitingForYou"));
    }

    void theCounts()
    {
        DeviceThreads m;
        QSignalSpy counts(&m, &DeviceThreads::countsChanged);
        m.setDevices(sample());
        QCOMPARE(m.runningCount(), 2); // (running here, queued on nixos)
        QCOMPARE(m.waitingCount(), 1); // (the phone asks)
        QCOMPARE(m.otherDevices(), 4); // (Agenci's "Urządzenia": all but this one)
        // (Agenci's "Working" / "Waiting for you": the other devices' alone — this one's are its rows.)
        QCOMPARE(m.elsewhereRunning(), 1); // (queued on nixos)
        QCOMPARE(m.elsewhereWaiting(), 1); // (the phone asks)
        QCOMPARE(counts.count(), 1);
        // Each device's own counts, on its row and on its threads' (Agenci's device rows).
        for (int r = 0; r < m.rowCount(); ++r) {
            const QModelIndex i = m.index(r);
            const QString name = m.data(i, DeviceThreads::DeviceNameRole).toString();
            const int running = m.data(i, DeviceThreads::RunningRole).toInt();
            const int waiting = m.data(i, DeviceThreads::WaitingRole).toInt();
            if (name == u"Pixel Jadwigi")
                QVERIFY(running == 0 && waiting == 1);
            else if (name == u"nixos" || name == u"Laptop")
                QVERIFY(running == 1 && waiting == 0);
            else
                QVERIFY(running == 0 && waiting == 0);
        }
        QCOMPARE(m.roleNames().value(DeviceThreads::RunningRole), "running"_ba);
        m.setDevices(sample()); // (the same: no news)
        QCOMPARE(counts.count(), 1);
        m.setDevices({});
        QCOMPARE(m.runningCount() + m.waitingCount(), 0);
        QCOMPARE(m.rowCount(), 0);
    }

    void activeThreadsOfEveryDevice()
    {
        DeviceThreads m;
        ActiveThreads active;
        active.setSourceModel(&m);
        QAbstractItemModelTester tester(&active, QAbstractItemModelTester::FailureReportingMode::QtTest);
        m.setDevices(sample());
        QStringList rows;
        for (int r = 0; r < active.rowCount(); ++r)
            rows << active.data(active.index(r, 0), DeviceThreads::TitleRole).toString();
        QCOMPARE(rows, (QStringList{u"Plan tygodnia"_s, u"Popraw testy"_s, u"Żółw"_s}));
    }

    void openingAndPairing()
    {
        DeviceThreads m;
        m.setDevices(sample());
        QSignalSpy opened(&m, &DeviceThreads::openRequested);
        QSignalSpy paired(&m, &DeviceThreads::pairRequested);
        m.open(5);
        QCOMPARE(opened.count(), 1);
        QCOMPARE(opened.first(), (QVariantList{u"http://nixos:8790#dev_7"_s, u"AI/2026-11-30 Żółw.md"_s}));
        m.open(4);  // (a device's row: nothing to open)
        m.open(99); // (out of range)
        QCOMPARE(opened.count(), 1);
        m.pair(9);
        QCOMPARE(paired.count(), 1);
        QCOMPARE(paired.first().first().toString(), u"http://nowy:8790#host"_s);
        m.pair(0); // (this device is paired)
        QCOMPARE(paired.count(), 1);
    }

    void startingOnADevice()
    {
        // A device's partners as it named them (a row's `agents`); a new conversation asked for
        // with one of them, where this device may start one (its scope) and the device is reached
        // or asleep — never on this device itself, an unknown partner or an empty message.
        QList<DeviceSnapshot> devices = sample();
        devices[3].agents = {{u"acp:claude"_s, u"Claude Code"_s, 1}};  // nixos
        devices[1].agents = {{u"acp:codex"_s, u"Codex"_s, 0}};         // the phone (see and steer only)
        devices[2].agents = {{u"acp:claude"_s, u"Claude Code"_s, 0}};  // stary, offline
        devices[4].agents = {{u"acp:claude"_s, u"Claude Code"_s, 0}};  // this device
        DeviceThreads m;
        m.setDevices(devices);
        const auto at = [&m](int row, DeviceThreads::Role role) { return m.data(m.index(row), role); };
        QCOMPARE(at(2, DeviceThreads::AgentsRole).toList(),
                 (QVariantList{QVariantMap{{u"id"_s, u"acp:claude"_s}, {u"name"_s, u"Claude Code"_s}, {u"running"_s, 1}}}));
        QVERIFY(at(9, DeviceThreads::AgentsRole).toList().isEmpty()); // (an offer: none)
        QVERIFY(m.roleNames().values().contains("agents"));
        QSignalSpy asked(&m, &DeviceThreads::startRequested);
        m.start(2, u"acp:claude"_s, u"  Popraw testy żółwia \n"_s);
        QCOMPARE(asked.count(), 1);
        QCOMPARE(asked.first(), (QVariantList{u"http://nixos:8790#host"_s, u"acp:claude"_s, u"Popraw testy żółwia"_s}));
        m.start(2, u"acp:gemini"_s, u"Cześć"_s); // (no such partner there)
        m.start(2, u"acp:claude"_s, u"   "_s);  // (nothing to send)
        m.start(4, u"acp:codex"_s, u"Cześć"_s);  // (the phone lets it see and steer only)
        m.start(8, u"acp:claude"_s, u"Cześć"_s); // (offline)
        m.start(0, u"acp:claude"_s, u"Cześć"_s); // (this device: its own chat starts it)
        m.start(99, u"acp:claude"_s, u"Cześć"_s);
        QCOMPARE(asked.count(), 1);
    }
};

QTEST_GUILESS_MAIN(TestDeviceThreads)
#include "tst_devicethreads.moc"
