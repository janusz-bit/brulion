// The user's devices and their threads (core acp/devices.h): the scopes by name and the scope each
// request needs, a device's connection by when it was last heard of, the JSON of devices,
// publications and inbox requests both ways (what one side writes read back unchanged; odd ids,
// unknown kinds and scopes, too many devices, a publication without a revision, a request a device
// is not asked through its inbox dropped or refused), and the device's requests: the devices'
// list, a publication, the inbox's long poll (its wait bounded) and a request done or refused.
#include "acp/devices.h"
#include "fakehost.h"

#include <QJsonArray>
#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::acp;
using test::FakeHost;

namespace {

const QUrl Base(u"http://nixos.tail1ea20e.ts.net:8790"_s);
const QDateTime Now = QDateTime(QDate(2026, 11, 30), QTime(21, 30), QTimeZone::UTC);

RemoteDevice phone()
{
    RemoteDevice d;
    d.id = u"dev_7f3a"_s;
    d.name = u"Pixel Jadwigi"_s;
    d.kind = DeviceKind::Phone;
    d.app = true;
    d.active = false;
    d.lastSeen = Now.addSecs(-90);
    d.lastActive = Now.addSecs(-300);
    d.features = {u"chats"_s};
    d.scopes = Scope::See | Scope::Steer;
    return d;
}

DevicePublication publication()
{
    DevicePublication p;
    p.chats.revision = 7;
    RemoteChat chat;
    chat.path = u"AI/2026-11-30 Żółw w ogrodzie.md"_s;
    chat.name = u"Żółw w ogrodzie"_s;
    chat.partner = u"local:assistant"_s;
    chat.state = u"asking"_s;
    chat.question = u"Dodać przypomnienie na jutro?"_s;
    p.chats.chats << chat;
    p.kind = DeviceKind::Browser;
    p.active = true;
    p.lastActive = Now;
    p.allow.insert(u"host"_s, AllScopes);
    p.allow.insert(u"dev_laptop"_s, Scope::See);
    RemoteChatDetail detail;
    detail.path = chat.path;
    detail.state = u"asking"_s;
    detail.question.text = chat.question;
    detail.question.options = {u"Tak"_s, u"Nie"_s};
    p.details << detail;
    return p;
}

RemoteChatDetail detailOf(const QString &path)
{
    RemoteChatDetail d;
    d.path = path;
    d.state = u"running"_s;
    d.partial = u"Piszę…"_s;
    return d;
}

} // namespace

class TestAcpDevices : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void scopesByName()
    {
        QCOMPARE(scopeNames(AllScopes), (QStringList{u"see"_s, u"steer"_s, u"start"_s}));
        QCOMPARE(scopesFrom({u"start"_s, u"see"_s}), std::optional<Scopes>(Scope::See | Scope::Start));
        QCOMPARE(scopesFrom({}), std::optional<Scopes>(Scopes()));
        QString why;
        QVERIFY(!scopesFrom({u"see"_s, u"admin"_s}, &why));
        QCOMPARE(why, u"admin"_s);
    }

    void theScopeARequestNeeds_data()
    {
        QTest::addColumn<QString>("endpoint");
        QTest::addColumn<int>("scope"); // 0: none
        QTest::newRow("its conversations") << u"chats"_s << int(Scope::See);
        QTest::newRow("a page") << u"chats/page"_s << int(Scope::See);
        QTest::newRow("a new thread") << u"chats/start"_s << int(Scope::Start);
        QTest::newRow("an answer") << u"chats/answer"_s << int(Scope::Steer);
        QTest::newRow("a message") << u"chats/send"_s << int(Scope::Steer);
        QTest::newRow("Stop") << u"chats/stop"_s << int(Scope::Steer);
        QTest::newRow("an option") << u"chats/option"_s << int(Scope::Steer);
        QTest::newRow("held messages") << u"chats/resume"_s << int(Scope::Steer);
        QTest::newRow("not a chats request") << u"projects"_s << 0;
        QTest::newRow("a near miss") << u"chats/answers"_s << 0;
    }
    void theScopeARequestNeeds()
    {
        QFETCH(QString, endpoint);
        QFETCH(int, scope);
        const std::optional<Scope> needed = scopeFor(endpoint);
        QCOMPARE(needed ? int(*needed) : 0, scope);
    }

    void connectionByWhenLastHeard_data()
    {
        QTest::addColumn<QDateTime>("lastSeen");
        QTest::addColumn<bool>("active");
        QTest::addColumn<QString>("connection");
        QTest::newRow("never") << QDateTime() << true << u"offline"_s;
        QTest::newRow("a minute ago, in front") << Now.addSecs(-60) << true << u"online"_s;
        QTest::newRow("two minutes ago exactly") << Now.addMSecs(-OnlineMs) << true << u"online"_s;
        QTest::newRow("a minute ago, in the background") << Now.addSecs(-60) << false << u"asleep"_s;
        QTest::newRow("three minutes ago") << Now.addSecs(-180) << true << u"asleep"_s;
        QTest::newRow("a day ago exactly") << Now.addMSecs(-AsleepMs) << false << u"asleep"_s;
        QTest::newRow("a day and a second ago") << Now.addMSecs(-AsleepMs - 1000) << true << u"offline"_s;
        QTest::newRow("a clock ahead") << Now.addSecs(30) << true << u"online"_s;
    }
    void connectionByWhenLastHeard()
    {
        QFETCH(QDateTime, lastSeen);
        QFETCH(bool, active);
        QFETCH(QString, connection);
        QCOMPARE(connectionName(connectionOf(lastSeen, active, Now)), connection);
    }

    void deviceJsonBothWays()
    {
        const RemoteDevice d = phone();
        QCOMPARE(RemoteDevice::fromJson(d.toJson()), std::optional<RemoteDevice>(d));
        RemoteDevice computer;
        computer.id = u"host"_s;
        computer.name = u"nixos"_s;
        computer.app = false;
        QCOMPARE(RemoteDevice::fromJson(computer.toJson()), std::optional<RemoteDevice>(computer));
    }

    void oddDevicesRead_data()
    {
        QTest::addColumn<QJsonObject>("json");
        QTest::addColumn<bool>("read");
        QTest::newRow("no id") << QJsonObject{{u"name"_s, u"x"_s}} << false;
        QTest::newRow("an id with a slash") << QJsonObject{{u"id"_s, u"../dev"_s}} << false;
        QTest::newRow("an id too long") << QJsonObject{{u"id"_s, QString(65, u'a')}} << false;
        QTest::newRow("an id alone") << QJsonObject{{u"id"_s, u"dev_1"_s}} << true;
    }
    void oddDevicesRead()
    {
        QFETCH(QJsonObject, json);
        QFETCH(bool, read);
        QCOMPARE(RemoteDevice::fromJson(json).has_value(), read);
    }

    void aDevicesFieldsBounded()
    {
        const std::optional<RemoteDevice> d =
                RemoteDevice::fromJson({{u"id"_s, u"dev_1"_s},
                                        {u"name"_s, QString(u"  Telefon\nŁucji   "_s + QString(80, u'ż'))},
                                        {u"kind"_s, u"toaster"_s},
                                        {u"scopes"_s, QJsonArray{u"steer"_s, u"admin"_s}},
                                        {u"lastSeen"_s, u"not a date"_s}});
        QVERIFY(d);
        QVERIFY(d->name.startsWith(u"Telefon Łucji żż"_s));
        QCOMPARE(d->name.size(), 64);
        QCOMPARE(d->kind, DeviceKind::Computer);   // (a kind nobody knows)
        QCOMPARE(d->scopes, Scopes(Scope::Steer)); // (the known ones kept)
        QVERIFY(!d->lastSeen.isValid());
        // A device listed before scopes existed may do all it could.
        QCOMPARE(RemoteDevice::fromJson({{u"id"_s, u"dev_1"_s}})->scopes, AllScopes);
    }

    void devicesListed()
    {
        QJsonArray list;
        list << phone().toJson() << phone().toJson() << QJsonObject{{u"name"_s, u"no id"_s}};
        for (int i = 0; i < MaxDevices + 5; ++i)
            list << QJsonObject{{u"id"_s, QString(u"dev_"_s + QString::number(i))}};
        const RemoteDevices read = RemoteDevices::fromJson({{u"devices"_s, list}});
        QCOMPARE(read.devices.size(), MaxDevices);
        QCOMPARE(read.devices.first(), phone()); // (listed twice: once)
        QCOMPARE(read.devices.at(1).id, u"dev_0"_s);
        QCOMPARE(RemoteDevices::fromJson(read.toJson()), read);
    }

    void theAskersOwnIdNamed_data()
    {
        QTest::addColumn<QJsonValue>("you");
        QTest::addColumn<QString>("read");
        QTest::newRow("a device's id") << QJsonValue(u"dev_7"_s) << u"dev_7"_s;
        QTest::newRow("none (the host's app, an older host)") << QJsonValue() << QString();
        QTest::newRow("not an id") << QJsonValue(u"../dev"_s) << QString();
        QTest::newRow("not text") << QJsonValue(7) << QString();
    }
    void theAskersOwnIdNamed()
    {
        // A device that publishes through the host finds itself among the devices by `you`.
        QFETCH(QJsonValue, you);
        QFETCH(QString, read);
        QJsonObject json{{u"devices"_s, QJsonArray{phone().toJson()}}};
        if (!you.isUndefined() && !you.isNull())
            json.insert(u"you"_s, you);
        const RemoteDevices d = RemoteDevices::fromJson(json);
        QCOMPARE(d.you, read);
        QCOMPARE(RemoteDevices::fromJson(d.toJson()), d);
    }

    void publicationsBothWays()
    {
        const DevicePublication p = publication();
        QCOMPARE(DevicePublication::fromJson(p.toJson()), std::optional<DevicePublication>(p));
        QJsonObject noRevision = p.toJson();
        noRevision.remove(u"revision"_s);
        QVERIFY(!DevicePublication::fromJson(noRevision));
        QJsonObject odd = p.toJson();
        odd.insert(u"allow"_s, QJsonObject{{u"dev_ok"_s, QJsonArray{u"see"_s}},
                                           {u"bad id!"_s, QJsonArray{u"see"_s}},
                                           {u"*"_s, QJsonArray{u"see"_s, u"steer"_s}}});
        const std::optional<DevicePublication> read = DevicePublication::fromJson(odd);
        QVERIFY(read);
        QStringList keys = read->allow.keys();
        keys.sort();
        QCOMPARE(keys, (QStringList{u"*"_s, u"dev_ok"_s})); // (every device's rule kept, an odd id dropped)
    }

    void aPublicationsDetailsBounded()
    {
        // The details of the conversations someone follows: MaxWatched at most, one per path, odd
        // ones dropped.
        DevicePublication p = publication();
        p.details.clear();
        for (int i = 0; i < MaxWatched + 3; ++i)
            p.details << detailOf(u"AI/2026-12-01 Wątek "_s + QString::number(i) + u".md"_s);
        QJsonObject json = p.toJson();
        QJsonArray details = json.value(u"details"_s).toArray();
        details.prepend(QJsonObject{{u"path"_s, u"../poza.md"_s}, {u"state"_s, u"running"_s}});
        details.prepend(acp::toJson(detailOf(u"AI/2026-12-01 Wątek 1.md"_s)));
        json.insert(u"details"_s, details);
        const std::optional<DevicePublication> read = DevicePublication::fromJson(json);
        QVERIFY(read);
        QCOMPARE(read->details.size(), MaxWatched);
        QCOMPARE(read->details.at(0).path, u"AI/2026-12-01 Wątek 1.md"_s);
        QCOMPARE(read->details.at(1).path, u"AI/2026-12-01 Wątek 0.md"_s); // (the odd one dropped)
        QCOMPARE(read->details.at(2).path, u"AI/2026-12-01 Wątek 2.md"_s); // (Wątek 1 twice: once)
        // A publication without any (a device before them).
        json.remove(u"details"_s);
        QVERIFY(DevicePublication::fromJson(json)->details.isEmpty());
    }

    void whatOthersFollow_data()
    {
        QTest::addColumn<QJsonValue>("watch");
        QTest::addColumn<QStringList>("read");
        const QString a = u"AI/2026-12-01 Żółw.md"_s;
        const QString b = u"AI/2026-12-01 Plan.md"_s;
        QTest::newRow("two") << QJsonValue(QJsonArray{a, b}) << QStringList{a, b};
        QTest::newRow("none") << QJsonValue() << QStringList();
        QTest::newRow("not a conversation, twice")
                << QJsonValue(QJsonArray{u"../x.md"_s, a, 7, a, u"Notatki/x.md"_s}) << QStringList{a};
        QJsonArray many;
        QStringList first;
        for (int i = 0; i < MaxWatched + 2; ++i) {
            const QString path = u"AI/W "_s + QString::number(i) + u".md"_s;
            many << path;
            if (i < MaxWatched)
                first << path;
        }
        QTest::newRow("too many") << QJsonValue(many) << first;
    }
    void whatOthersFollow()
    {
        // The paths a host wants the details of (someone follows them), with its inbox's answer and
        // a publication's.
        QFETCH(QJsonValue, watch);
        QFETCH(QStringList, read);
        QJsonObject answer{{u"requests"_s, QJsonArray()}};
        if (!watch.isUndefined() && !watch.isNull())
            answer.insert(u"watch"_s, watch);
        FakeHost host;
        QStringList fromInbox{u"stale"_s};
        fetchInbox(&host, Base, u"tok"_s, 1, [&](const QList<InboxRequest> &, const QStringList &w, const RemoteError &) {
            fromInbox = w;
        });
        host.take().done(FakeHost::json(200, answer));
        QCOMPARE(fromInbox, read);
        QStringList fromPublish{u"stale"_s};
        publishDevice(&host, Base, u"tok"_s, publication(), [&](const QStringList &w, const RemoteError &) {
            fromPublish = w;
        });
        answer.remove(u"requests"_s);
        host.take().done(FakeHost::json(200, answer));
        QCOMPARE(fromPublish, read);
    }

    void inboxRequests_data()
    {
        QTest::addColumn<QJsonObject>("json");
        QTest::addColumn<bool>("read");
        const QJsonObject body{{u"path"_s, u"AI/x.md"_s}, {u"option"_s, u"tak"_s}};
        QTest::newRow("an answer") << InboxRequest{u"req_1"_s, u"chats/answer"_s, body}.toJson() << true;
        QTest::newRow("a new thread") << InboxRequest{u"req_2"_s, u"chats/start"_s, body}.toJson() << true;
        QTest::newRow("its list (the host answers it)") << InboxRequest{u"req_3"_s, u"chats"_s, body}.toJson() << false;
        QTest::newRow("not a chats request") << InboxRequest{u"req_4"_s, u"pair"_s, body}.toJson() << false;
        QTest::newRow("no id") << InboxRequest{QString(), u"chats/stop"_s, body}.toJson() << false;
    }
    void inboxRequests()
    {
        QFETCH(QJsonObject, json);
        QFETCH(bool, read);
        const std::optional<InboxRequest> r = InboxRequest::fromJson(json);
        QCOMPARE(r.has_value(), read);
        if (r)
            QCOMPARE(r->toJson(), json);
    }

    void theDevicesRequests()
    {
        FakeHost host;
        RemoteDevices got;
        RemoteError error;
        fetchRemoteDevices(&host, Base, u"tok"_s, [&](const RemoteDevices &d, const RemoteError &e) {
            got = d;
            error = e;
        });
        FakeHost::Pending list = host.take();
        QCOMPARE(list.request.method, "GET"_ba);
        QCOMPARE(list.endpoint(), u"devices"_s);
        RemoteDevices answer;
        answer.devices << phone();
        list.done(FakeHost::json(200, answer.toJson()));
        QVERIFY(!error.failed());
        QCOMPARE(got, answer);

        // A publication.
        publishDevice(&host, Base, u"tok"_s, publication(), [&](const QStringList &, const RemoteError &e) { error = e; });
        FakeHost::Pending publish = host.take();
        QCOMPARE(publish.request.method, "POST"_ba);
        QCOMPARE(publish.endpoint(), u"devices/publish"_s);
        QCOMPARE(DevicePublication::fromJson(publish.body()), std::optional<DevicePublication>(publication()));
        publish.done(FakeHost::error(404, u"not_found"_s, u"no such endpoint"_s)); // (an older host)
        QVERIFY(error.failed());
        QCOMPARE(error.status, 404);
    }

    void aDevicesChats()
    {
        // GET chats of a device that publishes through the host: appchats' long poll, the device named.
        FakeHost host;
        RemoteChats got;
        fetchRemoteChats(
                &host, Base, u"tok"_s, 6, 10, u"AI/x.md"_s, [&](const RemoteChats &c, const RemoteError &) { got = c; },
                u"dev_7f3a"_s);
        FakeHost::Pending poll = host.take();
        QCOMPARE(poll.endpoint(), u"chats"_s);
        QCOMPARE(poll.query().queryItemValue(u"device"_s), u"dev_7f3a"_s);
        QCOMPARE(poll.query().queryItemValue(u"since"_s), u"6"_s);
        poll.done(FakeHost::json(200, publication().chats.toJson()));
        QCOMPARE(got, publication().chats);
    }

    void aDevicesAddress()
    {
        // A relayed device as an address of its own: every request goes to its host, naming it.
        const QUrl phone = deviceAddress(Base, u"dev_7f3a"_s);
        QCOMPARE(deviceOf(phone), u"dev_7f3a"_s);
        QCOMPARE(hostAddressOf(phone), Base);
        QCOMPARE(deviceOf(Base), QString());
        FakeHost host;
        postRemoteChat(&host, phone, u"tok"_s, u"chats/stop"_s, {{u"path"_s, u"AI/x.md"_s}},
                       [](const RemoteError &) { });
        FakeHost::Pending stop = host.take();
        QVERIFY(!stop.request.url.hasFragment());
        QCOMPARE(stop.endpoint(), u"chats/stop"_s);
        QCOMPARE(stop.body(), (QJsonObject{{u"path"_s, u"AI/x.md"_s}, {u"device"_s, u"dev_7f3a"_s}}));
        fetchRemoteChats(&host, phone, u"tok"_s, -1, 0, QString(), [](const RemoteChats &, const RemoteError &) { });
        FakeHost::Pending list = host.take();
        QVERIFY(!list.request.url.hasFragment());
        QCOMPARE(list.query().queryItemValue(u"device"_s), u"dev_7f3a"_s);
        QCOMPARE(list.query().queryItemValue(u"since"_s), u"-1"_s); // (the endpoint's own query kept)
    }

    void theInboxLongPoll()
    {
        FakeHost host;
        QList<InboxRequest> got;
        fetchInbox(&host, Base, u"tok"_s, 600,
                   [&](const QList<InboxRequest> &r, const QStringList &, const RemoteError &) { got = r; });
        FakeHost::Pending poll = host.take();
        QCOMPARE(poll.endpoint(), u"devices/inbox"_s);
        QCOMPARE(poll.query().queryItemValue(u"wait"_s), QString::number(InboxWaitSeconds)); // (bounded)
        QVERIFY(poll.request.timeoutMs >= InboxWaitSeconds * 1000);
        QJsonArray requests;
        for (int i = 0; i < MaxInboxRequests + 3; ++i)
            requests << InboxRequest{QString(u"req_"_s + QString::number(i)), u"chats/stop"_s, {}}.toJson();
        requests.prepend(QJsonObject{{u"id"_s, u"req_x"_s}, {u"endpoint"_s, u"chats"_s}}); // (dropped)
        poll.done(FakeHost::json(200, {{u"requests"_s, requests}}));
        QCOMPARE(got.size(), MaxInboxRequests);
        QCOMPARE(got.first().id, u"req_0"_s);

        // Done, and refused with why.
        RemoteError error{RemoteError::Kind::Refused, 409, u"no_question"_s, u"Nie ma pytania"_s};
        reportInboxDone(&host, Base, u"tok"_s, u"req_0"_s, RemoteError(), [](const RemoteError &) { });
        reportInboxDone(&host, Base, u"tok"_s, u"req_1"_s, error, [](const RemoteError &) { });
        QCOMPARE(host.take().body(), (QJsonObject{{u"id"_s, u"req_0"_s}, {u"ok"_s, true}}));
        QCOMPARE(host.take().body(), (QJsonObject{{u"id"_s, u"req_1"_s},
                                                  {u"ok"_s, false},
                                                  {u"code"_s, u"no_question"_s},
                                                  {u"message"_s, u"Nie ma pytania"_s}}));
        // With what the method answered (a new conversation's row): sent along while it is small,
        // never with a refusal, left out when too large.
        const QJsonObject row{{u"path"_s, u"AI/2026-12-03 Żółw.md"_s}, {u"state"_s, u"running"_s}};
        reportInboxDone(&host, Base, u"tok"_s, u"req_2"_s, RemoteError(), [](const RemoteError &) { }, row);
        reportInboxDone(&host, Base, u"tok"_s, u"req_3"_s, error, [](const RemoteError &) { }, row);
        reportInboxDone(&host, Base, u"tok"_s, u"req_4"_s, RemoteError(), [](const RemoteError &) { },
                        QJsonObject{{u"path"_s, QString(MaxInboxResultBytes, u'ż')}});
        QCOMPARE(host.take().body().value(u"result"_s).toObject(), row);
        QVERIFY(!host.take().body().contains(u"result"_s));
        QCOMPARE(host.take().body(), (QJsonObject{{u"id"_s, u"req_4"_s}, {u"ok"_s, true}}));
    }
};

QTEST_GUILESS_MAIN(TestAcpDevices)
#include "tst_acp_devices.moc"
