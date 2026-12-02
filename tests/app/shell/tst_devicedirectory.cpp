// What fills the list of the user's devices (shell/devicedirectory.h): from what the hosts said —
// this device first with its own conversations, each host (online, its app closed, not reached)
// with its app's conversations, the devices it relays with theirs (this device's own id there left
// out, one relayed by two hosts once), the notebook's offers not paired —, and the asking: GET
// devices of each host while active, each relayed device's conversations, an older host (404) left
// alone.
#include "../../core/acp/fakehost.h"
#include "devicedirectory.h"

#include <QSignalSpy>
#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::shell;
using acp::test::FakeHost;

namespace {

const QDateTime Now = QDateTime(QDate(2026, 11, 30), QTime(22, 30), QTimeZone::UTC);
const QString Nixos = u"http://nixos.tail1ea20e.ts.net:8790"_s;
const QString Stary = u"http://stary.tail1ea20e.ts.net:8790"_s;

acp::RemoteChat chat(const QString &name, const QString &state)
{
    acp::RemoteChat c;
    c.path = u"AI/2026-11-30 "_s + name + u".md"_s;
    c.name = name;
    c.state = state;
    return c;
}

acp::RemoteDevice relayed(const QString &id, const QString &name, int secondsAgo)
{
    acp::RemoteDevice d;
    d.id = id;
    d.name = name;
    d.kind = acp::DeviceKind::Phone;
    d.lastSeen = Now.addSecs(-secondsAgo);
    d.lastActive = Now.addSecs(-secondsAgo);
    d.scopes = acp::Scope::See | acp::Scope::Steer;
    return d;
}

DeviceSnapshot self()
{
    DeviceSnapshot d;
    d.id = u"this"_s;
    d.name = u"Laptop"_s;
    d.thisDevice = true;
    d.chats = {chat(u"Plan"_s, u"running"_s)};
    return d;
}

QStringList ids(const QList<DeviceSnapshot> &list)
{
    QStringList out;
    for (const DeviceSnapshot &d : list)
        out << d.id + u' ' + d.connection;
    return out;
}

} // namespace

class TestDeviceDirectory : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void fromWhatWasHeard()
    {
        const QList<DeviceDirectory::Host> hosts{{Nixos, u"t1"_s, u"nixos"_s}, {Stary, u"t2"_s, u"stary"_s}};
        DeviceDirectory::Heard nixos;
        nixos.reached = true;
        nixos.devices = true;
        nixos.appRuns = true;
        nixos.heardAt = Now;
        nixos.list.devices = {relayed(u"dev_7"_s, u"Pixel Jadwigi"_s, 60), relayed(u"dev_9"_s, u"Laptop"_s, 10)};
        nixos.list.you = u"dev_9"_s; // (this device: it publishes there)
        nixos.chats.insert(u"dev_7"_s, {chat(u"Żółw"_s, u"asking"_s)});
        const QHash<QString, DeviceDirectory::Heard> heard{{Nixos, nixos}};
        const QList<ComputerChats::Chat> hostChats{{chat(u"Popraw testy"_s, u"running"_s), Nixos, u"nixos"_s}};
        const QList<DeviceDirectory::Offer> offers{{u"http://nowy:8790"_s, u"nowy"_s},
                                                   {Nixos + u"/"_s, u"nixos"_s}}; // (paired already)
        const QList<DeviceSnapshot> list = DeviceDirectory::snapshots(self(), hosts, heard, hostChats, offers, Now);
        // (In no order: DeviceThreads orders them.)
        QCOMPARE(ids(list), (QStringList{u"this online"_s, Nixos + u"#host online"_s, Stary + u"#host offline"_s,
                                         Nixos + u"#dev_7 online"_s, u"http://nowy:8790#offer notPaired"_s}));
        QCOMPARE(list.at(1).chats.first().name, u"Popraw testy"_s); // (the host's app's)
        QCOMPARE(list.at(3).name, u"Pixel Jadwigi"_s);
        QCOMPARE(list.at(3).kind, acp::DeviceKind::Phone);
        QCOMPARE(list.at(3).chats.first().name, u"Żółw"_s);
        QCOMPARE(list.at(3).scopes, acp::Scope::See | acp::Scope::Steer);
        QCOMPARE(list.at(0).chats.first().name, u"Plan"_s);

        // Its app closed there; a relayed device not heard of lately asleep.
        nixos.appRuns = false;
        nixos.list.devices[0].lastSeen = Now.addSecs(-600);
        const QList<DeviceSnapshot> later = DeviceDirectory::snapshots(self(), hosts, {{Nixos, nixos}}, {}, {}, Now);
        QCOMPARE(later.at(1).connection, u"appClosed"_s);
        QCOMPARE(later.at(3).connection, u"asleep"_s);
    }

    void aDeviceTwoHostsRelayListedOnce()
    {
        const QList<DeviceDirectory::Host> hosts{{Nixos, u"t1"_s, u"nixos"_s}, {Stary, u"t2"_s, u"stary"_s}};
        DeviceDirectory::Heard a, b;
        a.reached = b.reached = a.devices = b.devices = true;
        a.list.devices = {relayed(u"dev_1"_s, u"Pixel Jadwigi"_s, 300)};
        a.chats.insert(u"dev_1"_s, {chat(u"Stara wersja"_s, u"running"_s)});
        b.list.devices = {relayed(u"dev_5"_s, u"Pixel Jadwigi"_s, 20)};
        b.chats.insert(u"dev_5"_s, {chat(u"Nowa wersja"_s, u"running"_s)});
        const QList<DeviceSnapshot> list =
                DeviceDirectory::snapshots(self(), hosts, {{Nixos, a}, {Stary, b}}, {}, {}, Now);
        int phones = 0;
        for (const DeviceSnapshot &d : list)
            if (d.name == u"Pixel Jadwigi") {
                ++phones;
                QCOMPARE(d.id, Stary + u"#dev_5"_s); // (heard of last)
                QCOMPARE(d.chats.first().name, u"Nowa wersja"_s);
            }
        QCOMPARE(phones, 1);
    }

    void thisAppsOwnServer()
    {
        // The server this app runs (AgentShare): not a device of its own (it is this one), the
        // devices that publish through it listed and followed.
        const QList<DeviceDirectory::Host> hosts{{Nixos, u"own"_s, u"nixos"_s, true}};
        DeviceDirectory::Heard heard;
        heard.reached = heard.devices = true;
        acp::RemoteDevice host;
        host.id = u"host"_s;
        heard.list.devices = {host, relayed(u"dev_7"_s, u"Pixel Jadwigi"_s, 30)};
        heard.list.you = u"host"_s;
        const QList<DeviceSnapshot> list = DeviceDirectory::snapshots(self(), hosts, {{Nixos, heard}}, {}, {}, Now);
        QCOMPARE(ids(list), (QStringList{u"this online"_s, Nixos + u"#dev_7 online"_s}));
        DeviceDirectory dir;
        dir.setHosts(hosts);
        dir.setHeard(Nixos, heard);
        QCOMPARE(dir.relayed().size(), 1);
        QCOMPARE(acp::deviceOf(QUrl(dir.relayed().first().url)), u"dev_7"_s);
        QCOMPARE(dir.relayed().first().token, u"own"_s);
    }

    void eachDevicesPartners()
    {
        // Who a new conversation may be with, by the address each device is followed at: a host's
        // app at its url, a device it relays at its own (acp::deviceAddress()); addressOf() goes back
        // from a row's id to it.
        const QList<DeviceDirectory::Host> hosts{{Nixos, u"t"_s, u"nixos"_s}};
        DeviceDirectory::Heard heard;
        heard.reached = heard.devices = heard.appRuns = true;
        acp::RemoteDevice host;
        host.id = u"host"_s;
        host.app = true;
        heard.list.devices = {host, relayed(u"dev_7"_s, u"Pixel Jadwigi"_s, 30)};
        const QString phoneAt = acp::deviceAddress(QUrl(Nixos), u"dev_7"_s).toString();
        const QHash<QString, QList<acp::RemoteChatPartner>> agents{
                {Nixos, {{u"acp:claude"_s, u"Claude Code"_s, 2}}},
                {phoneAt, {{QString(), u"Asystent"_s, 0}, {u"acp:codex"_s, u"Codex"_s, 0}}}};
        const QList<DeviceSnapshot> list =
                DeviceDirectory::snapshots(self(), hosts, {{Nixos, heard}}, {}, {}, Now, agents);
        QCOMPARE(ids(list), (QStringList{u"this online"_s, Nixos + u"#host online"_s, Nixos + u"#dev_7 online"_s}));
        QCOMPARE(list.at(1).agents, agents.value(Nixos));
        QCOMPARE(list.at(2).agents, agents.value(phoneAt));
        QVERIFY(list.at(0).agents.isEmpty());
        QCOMPARE(DeviceDirectory::addressOf(list.at(1).id), Nixos);
        QCOMPARE(DeviceDirectory::addressOf(list.at(2).id), phoneAt);
        QCOMPARE(DeviceDirectory::addressOf(u"this"_s), QString());
        QCOMPARE(DeviceDirectory::addressOf(Nixos + u"#offer"_s), QString());
    }

    void aSampleForScreenshots()
    {
        // BRULION_TEST_SAMPLE_DEVICES (tst_newlook_goldens): a computer working, a phone asking, a
        // browser not heard of for days (offline), an offer — no host asked, and the real hosts change nothing.
        FakeHost host;
        DeviceDirectory dir;
        dir.setTransport([&host] { return &host; });
        dir.setClock([] { return Now; });
        dir.setThisDevice(u"Laptop"_s, acp::DeviceKind::Computer);
        dir.showSample(Now);
        dir.setActive(true);
        dir.setHosts({{Stary, u"t2"_s, u"stary"_s}});
        dir.setOffers({});
        QVERIFY(host.pending.isEmpty());
        const QList<DeviceSnapshot> &list = dir.threads()->devices();
        QStringList shown;
        for (const DeviceSnapshot &d : list)
            shown << d.name + u' ' + d.connection;
        QCOMPARE(shown, (QStringList{u"Laptop online"_s, u"nixos online"_s, u"Pixel online"_s, u"Chrome offline"_s,
                                     u"stary notPaired"_s}));
        QCOMPARE(dir.threads()->runningCount(), 1);
        QCOMPARE(dir.threads()->waitingCount(), 1);
    }

    void theTailnetsComputersOffered()
    {
        // The user's own computers in the tailnet (tailscaled's peers): one that answers as Brulion
        // does (acp serve: GET info wants a token) is listed as not paired; one paired already, or
        // that answers nothing, is not; asked once.
        FakeHost host;
        DeviceDirectory dir;
        dir.setTransport([&host] { return &host; });
        dir.setClock([] { return Now; });
        dir.setThisDevice(u"Laptop"_s, acp::DeviceKind::Computer);
        dir.setHosts({{Nixos, u"t1"_s, u"nixos"_s}});
        const QString laptop = u"http://laptop-lucji.tail1ea20e.ts.net:8790"_s;
        const QString printer = u"http://drukarka.tail1ea20e.ts.net:8790"_s;
        dir.setTailnetPeers({{Nixos, u"nixos"_s}, {laptop, u"Laptop Łucji"_s}, {printer, u"drukarka"_s}});
        QCOMPARE(host.pending.size(), 2); // (not nixos: paired)
        for (FakeHost::Pending &p : host.pending)
            QCOMPARE(p.endpoint(), u"info"_s);
        FakeHost::Pending laptopInfo = host.take();
        FakeHost::Pending printerInfo = host.take();
        if (laptopInfo.request.url.host() != QUrl(laptop).host())
            std::swap(laptopInfo, printerInfo);
        laptopInfo.done(FakeHost::error(401, u"unauthorized"_s, u"A token is needed"_s));
        printerInfo.done(FakeHost::error(404, u"not_found"_s, u"Not found"_s));
        QStringList shown;
        for (const DeviceSnapshot &d : dir.threads()->devices())
            shown << d.name + u' ' + d.connection;
        QCOMPARE(shown, (QStringList{u"Laptop online"_s, u"nixos offline"_s, u"Laptop Łucji notPaired"_s}));
        // Told again: not asked again.
        dir.setTailnetPeers({{laptop, u"Laptop Łucji"_s}, {printer, u"drukarka"_s}});
        QVERIFY(host.pending.isEmpty());
    }

    void whatWasHeardIsKept()
    {
        // The last answer of each host is kept in the notebook's device state (devices/known): the
        // app started again with that host out of reach still lists its devices — by when they were
        // last heard of — and their last conversations; a host unpaired meanwhile is not.
        QByteArray stored;
        const auto storage = [&stored](DeviceDirectory &dir) {
            dir.setStorage([&stored] { return stored; }, [&stored](const QByteArray &json) { stored = json; });
        };
        {
            FakeHost host;
            DeviceDirectory dir;
            storage(dir);
            dir.setTransport([&host] { return &host; });
            dir.setClock([] { return Now; });
            dir.setHosts({{Nixos, u"t1"_s, u"nixos"_s}});
            dir.setActive(true);
            acp::RemoteDevices answer;
            acp::RemoteDevice me;
            me.id = u"host"_s;
            answer.devices = {me, relayed(u"dev_7"_s, u"Pixel Jadwigi"_s, 30)};
            dir.setHostChats([&dir] {
                return dir.relayed().isEmpty()
                               ? QList<ComputerChats::Chat>()
                               : QList<ComputerChats::Chat>{{chat(u"Żółw"_s, u"asking"_s), dir.relayed().first().url,
                                                             u"Pixel"_s}};
            });
            host.take().done(FakeHost::json(200, answer.toJson()));
            QVERIFY(!stored.isEmpty());
        }
        // Started again an hour later, nixos not reached: its phone asleep, with its question.
        FakeHost gone;
        DeviceDirectory again;
        storage(again);
        again.setTransport([&gone] { return &gone; });
        again.setClock([] { return Now.addSecs(3600); });
        again.setThisDevice(u"Laptop"_s, acp::DeviceKind::Computer);
        again.setHosts({{Nixos, u"t1"_s, u"nixos"_s}});
        QStringList shown;
        for (const DeviceSnapshot &d : again.threads()->devices())
            shown << d.name + u' ' + d.connection;
        QCOMPARE(shown, (QStringList{u"Laptop online"_s, u"nixos offline"_s, u"Pixel Jadwigi asleep"_s}));
        QCOMPARE(again.threads()->waitingCount(), 1);
        QCOMPARE(again.relayed().size(), 1); // (followed again once nixos answers)
        // A host no longer paired: none of it.
        DeviceDirectory other;
        storage(other);
        other.setClock([] { return Now; });
        other.setHosts({{Stary, u"t2"_s, u"stary"_s}});
        for (const DeviceSnapshot &d : other.threads()->devices())
            QVERIFY2(d.name != u"Pixel Jadwigi", qPrintable(d.id));
    }

    void askingTheHosts()
    {
        FakeHost host;
        DeviceDirectory dir;
        dir.setTransport([&host] { return &host; });
        dir.setClock([] { return Now; });
        dir.setThisDevice(u"Laptop"_s, acp::DeviceKind::Computer);
        dir.setHosts({{Nixos, u"t1"_s, u"nixos"_s}});
        QVERIFY(host.pending.isEmpty()); // (not active: nothing asked)
        dir.setActive(true);
        FakeHost::Pending list = host.take();
        QCOMPARE(list.endpoint(), u"devices"_s);
        acp::RemoteDevices answer;
        acp::RemoteDevice me;
        me.id = u"host"_s;
        me.name = u"nixos"_s;
        answer.devices = {me, relayed(u"dev_7"_s, u"Pixel Jadwigi"_s, 30), relayed(u"dev_2"_s, u"Laptop"_s, 0)};
        answer.you = u"dev_2"_s; // (this device, publishing there: not followed)
        QSignalSpy relayed(&dir, &DeviceDirectory::relayedChanged);
        list.done(FakeHost::json(200, answer.toJson()));
        // The relayed device: followed by ComputerChats as an address of its own (its host's).
        QCOMPARE(relayed.count(), 1);
        QCOMPARE(dir.relayed().size(), 1);
        QCOMPARE(acp::deviceOf(QUrl(dir.relayed().first().url)), u"dev_7"_s);
        QCOMPARE(dir.relayed().first().token, u"t1"_s);
        QCOMPARE(dir.relayed().first().host, u"Pixel Jadwigi"_s);
        QVERIFY(host.pending.isEmpty()); // (no polls of its own)
        // Its conversations, as ComputerChats has them, under it.
        dir.setHostChats([&dir] {
            return QList<ComputerChats::Chat>{{chat(u"Żółw"_s, u"asking"_s), dir.relayed().first().url, u"Pixel"_s}};
        });
        dir.refresh();
        QCOMPARE(dir.threads()->waitingCount(), 1);

        // An older host: GET devices 404 — one device, not asked again soon.
        FakeHost old;
        DeviceDirectory dirOld;
        dirOld.setTransport([&old] { return &old; });
        dirOld.setClock([] { return Now; });
        dirOld.setHosts({{Stary, u"t2"_s, u"stary"_s}});
        dirOld.setActive(true);
        old.take().done(FakeHost::error(404, u"not_found"_s, u"Not found"_s));
        dirOld.setActive(false);
        dirOld.setActive(true);
        QVERIFY(old.pending.isEmpty());
    }
};

QTEST_GUILESS_MAIN(TestDeviceDirectory)
#include "tst_devicedirectory.moc"
