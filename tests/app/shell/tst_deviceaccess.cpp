// What each of the user's other devices may do on this one's threads (shell/deviceaccess.h): on a
// computer, the devices paired with its server and their scopes (their kind and connection where the
// directory knows them); on a phone, the other devices of its hosts and what it allows each — one not
// named all —; an allow changed; the allow each host is given; the allow kept as JSON.
#include "deviceaccess.h"

#include <QJsonArray>
#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::shell;

namespace {

const QString Nixos = u"http://nixos.tail1ea20e.ts.net:8790"_s;
const QString Stary = u"http://stary.tail1ea20e.ts.net:8790"_s;

DeviceSnapshot device(const QString &id, const QString &name, acp::DeviceKind kind, const QString &connection)
{
    DeviceSnapshot d;
    d.id = id;
    d.name = name;
    d.kind = kind;
    d.connection = connection;
    return d;
}

QStringList keys(const QList<DeviceAccess> &rows)
{
    QStringList out;
    for (const DeviceAccess &a : rows)
        out << a.key;
    return out;
}

} // namespace

class TestDeviceAccess : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void aComputersPairedDevices()
    {
        // The devices paired with this computer's server: their scopes there, each unpaired from
        // here; a phone that publishes through it known by its kind and connection, a laptop that
        // only asks a computer as any.
        const QVariantList paired{
                QVariantMap{{u"id"_s, u"dev_7"_s}, {u"name"_s, u"Pixel Jadwigi"_s},
                            {u"scopes"_s, QStringList{u"see"_s, u"steer"_s}}},
                QVariantMap{{u"id"_s, u"dev_2"_s}, {u"name"_s, u"Laptop Łucji"_s},
                            {u"scopes"_s, QStringList{u"see"_s, u"steer"_s, u"start"_s}}},
                QVariantMap{{u"name"_s, u"bez id"_s}}};
        DeviceSnapshot self = device(u"this"_s, u"nixos"_s, acp::DeviceKind::Computer, u"online"_s);
        self.thisDevice = true;
        const QList<DeviceSnapshot> known{self, device(Nixos + u"#dev_7"_s, u"Pixel Jadwigi"_s,
                                                       acp::DeviceKind::Phone, u"asleep"_s)};
        const QList<DeviceAccess> rows = pairedAccess(paired, known);
        QCOMPARE(keys(rows), (QStringList{u"dev_7"_s, u"dev_2"_s}));
        QCOMPARE(rows.at(0).kind, acp::DeviceKind::Phone);
        QCOMPARE(rows.at(0).connection, u"asleep"_s);
        QCOMPARE(rows.at(0).scopes, acp::Scope::See | acp::Scope::Steer);
        QVERIFY(rows.at(0).unpairs);
        QCOMPARE(rows.at(1).kind, acp::DeviceKind::Computer);
        QCOMPARE(rows.at(1).connection, QString()); // (not heard of: it does not publish)
        const QVariantMap map = rows.at(0).toMap();
        QCOMPARE(map.value(u"kind"_s).toString(), u"phone"_s);
        QCOMPARE(map.value(u"see"_s).toBool(), true);
        QCOMPARE(map.value(u"start"_s).toBool(), false);
    }

    void aPhonesAllow()
    {
        // The other devices of a phone's hosts (not itself, not an offer), what it allows each: a
        // device not named all, one named what it was given.
        DeviceSnapshot self = device(u"this"_s, u"Pixel"_s, acp::DeviceKind::Phone, u"online"_s);
        self.thisDevice = true;
        const QList<DeviceSnapshot> devices{
                self, device(Nixos + u"#host"_s, u"nixos"_s, acp::DeviceKind::Computer, u"online"_s),
                device(Nixos + u"#dev_2"_s, u"Laptop Łucji"_s, acp::DeviceKind::Computer, u"offline"_s),
                device(u"http://nowy:8790#offer"_s, u"nowy"_s, acp::DeviceKind::Computer, u"notPaired"_s)};
        QHash<QString, acp::Scopes> allow;
        QCOMPARE(keys(allowedAccess(devices, allow)), (QStringList{Nixos + u"#host"_s, Nixos + u"#dev_2"_s}));
        QCOMPARE(allowedAccess(devices, allow).at(1).scopes, acp::AllScopes);
        allow = withScope(allow, Nixos + u"#dev_2"_s, acp::Scope::Steer, false);
        allow = withScope(allow, Nixos + u"#dev_2"_s, acp::Scope::Start, false);
        const QList<DeviceAccess> rows = allowedAccess(devices, allow);
        QCOMPARE(rows.at(1).scopes, acp::Scopes(acp::Scope::See));
        QCOMPARE(rows.at(0).scopes, acp::AllScopes);
        QVERIFY(!rows.at(1).unpairs);
        allow = withScope(allow, Nixos + u"#dev_2"_s, acp::Scope::Start, true);
        QCOMPARE(allow.value(Nixos + u"#dev_2"_s), acp::Scope::See | acp::Scope::Start);
    }

    void eachHostItsOwnAllow()
    {
        // A host is given "*" and its own devices by their ids; another host's are not its.
        const QHash<QString, acp::Scopes> allow{{Nixos + u"#dev_2"_s, acp::Scopes(acp::Scope::See)},
                                                {Nixos + u"#host"_s, acp::Scope::See | acp::Scope::Steer},
                                                {Stary + u"#dev_9"_s, acp::Scopes()},
                                                {Nixos + u"#"_s, acp::Scopes()}};
        const QHash<QString, acp::Scopes> nixos = allowFor(allow, Nixos);
        QCOMPARE(nixos.size(), 3);
        QCOMPARE(nixos.value(u"*"_s), acp::AllScopes);
        QCOMPARE(nixos.value(u"dev_2"_s), acp::Scopes(acp::Scope::See));
        QCOMPARE(nixos.value(u"host"_s), acp::Scope::See | acp::Scope::Steer);
        QCOMPARE(allowFor(allow, Stary).value(u"dev_9"_s), acp::Scopes());
        QVERIFY(allowFor(allow, Stary).contains(u"dev_9"_s));
        QCOMPARE(allowFor({}, Nixos), (QHash<QString, acp::Scopes>{{u"*"_s, acp::AllScopes}}));
    }

    void keptAsJson()
    {
        const QHash<QString, acp::Scopes> allow{{Nixos + u"#dev_2"_s, acp::Scopes(acp::Scope::See)},
                                                {Nixos + u"#host"_s, acp::Scopes()}};
        QCOMPARE(allowFromJson(allowJson(allow)), allow);
        QJsonObject odd = allowJson(allow);
        odd.insert(u"zly"_s, QJsonArray{u"admin"_s});
        odd.insert(QString(), QJsonArray{u"see"_s});
        QCOMPARE(allowFromJson(odd), allow);
    }
};

QTEST_GUILESS_MAIN(TestDeviceAccess)
#include "tst_deviceaccess.moc"
