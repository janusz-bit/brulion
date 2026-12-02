// A device that cannot serve shares its own conversations through its hosts (shell/devicepublisher.h):
// what it runs published to each host (its kind, whether it is in front, who may do what), again
// when it changes (not more often than MinIntervalMs) — and what others ask of it taken from each
// host's inbox, done by the app's chat control and said done or refused there; an older host left
// alone.
#include "../../core/acp/fakehost.h"
#include "devicepublisher.h"

#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::shell;
using acp::test::FakeHost;

namespace {

const QString Nixos = u"http://nixos.tail1ea20e.ts.net:8790"_s;
const QDateTime Now = QDateTime(QDate(2026, 12, 1), QTime(1, 0), QTimeZone::UTC);

const QString Zolw = u"AI/2026-12-01 Żółw.md"_s;

/// chatLive's answer: the conversations, with the detail of `path` when it is one of them.
QJsonObject live(qint64 revision, const QString &state, const QString &path = QString())
{
    acp::RemoteChats chats;
    chats.revision = revision;
    acp::RemoteChat c;
    c.path = Zolw;
    c.name = u"Żółw"_s;
    c.state = state;
    chats.chats << c;
    if (path == Zolw) {
        acp::RemoteChatDetail d;
        d.path = Zolw;
        d.state = state;
        d.question.text = u"Zapisać Zgoda.md?"_s;
        d.question.options = {u"Allow"_s, u"Reject"_s};
        chats.detail = d;
    }
    return chats.toJson();
}

} // namespace

class TestDevicePublisher : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void methodsByEndpoint_data()
    {
        QTest::addColumn<QString>("endpoint");
        QTest::addColumn<QString>("method");
        QTest::newRow("send") << u"chats/send"_s << u"chatSend"_s;
        QTest::newRow("start") << u"chats/start"_s << u"chatStart"_s;
        QTest::newRow("stop") << u"chats/stop"_s << u"chatStop"_s;
        QTest::newRow("answer") << u"chats/answer"_s << u"chatAnswer"_s;
        QTest::newRow("option") << u"chats/option"_s << u"chatOption"_s;
        QTest::newRow("resume") << u"chats/resume"_s << u"chatResume"_s;
        QTest::newRow("not one") << u"chats/page"_s << QString();
    }
    void methodsByEndpoint()
    {
        QFETCH(QString, endpoint);
        QFETCH(QString, method);
        QCOMPARE(DevicePublisher::methodFor(endpoint), method);
    }

    void publishedAndAskedOfIt()
    {
        FakeHost host;
        DevicePublisher p;
        qint64 revision = 3;
        QString state = u"running"_s;
        QList<std::pair<QString, QJsonObject>> done;
        p.setTransport([&host] { return &host; });
        p.setClock([] { return Now; });
        p.setKind(acp::DeviceKind::Phone);
        p.setLive([&](const QString &path) { return live(revision, state, path); });
        p.setAllow({{u"*"_s, acp::Scope::See | acp::Scope::Steer}});
        p.setActive(true, Now);
        p.setDispatch([&](const QString &method, const QJsonObject &params,
                          std::function<void(const DevicePublisher::Answer &)> reply) {
            done.append({method, params});
            if (params.value(u"option"_s).toString() == u"Nie ma"_s)
                reply({false, {}, u"bad_option"_s, u"To nie jest opcja"_s});
            else
                reply({true, {{u"answered"_s, true}}, {}, {}});
        });
        p.setHosts({{Nixos, u"tok"_s}});

        // Published at once: its conversations, its kind, in front, who may do what.
        FakeHost::Pending publish = host.take();
        QCOMPARE(publish.endpoint(), u"devices/publish"_s);
        const std::optional<acp::DevicePublication> pub = acp::DevicePublication::fromJson(publish.body());
        QVERIFY(pub);
        QCOMPARE(pub->chats.revision, 3);
        QCOMPARE(pub->chats.chats.first().state, u"running"_s);
        QCOMPARE(pub->kind, acp::DeviceKind::Phone);
        QVERIFY(pub->active);
        QCOMPARE(pub->allow.value(u"*"_s), acp::Scope::See | acp::Scope::Steer);
        publish.done(FakeHost::json(200, {}));

        // Its inbox asked: a request done by the chat control, said done; a refused one with why.
        FakeHost::Pending inbox = host.take();
        QCOMPARE(inbox.endpoint(), u"devices/inbox"_s);
        QJsonArray requests;
        requests << acp::InboxRequest{u"req_1"_s,
                                      u"chats/answer"_s,
                                      {{u"path"_s, u"AI/2026-12-01 Żółw.md"_s},
                                       {u"option"_s, u"Tak"_s},
                                       {u"from"_s, u"dev_2"_s}}}
                            .toJson()
                 << acp::InboxRequest{u"req_2"_s,
                                      u"chats/answer"_s,
                                      {{u"path"_s, u"AI/x.md"_s}, {u"option"_s, u"Nie ma"_s}}}
                            .toJson();
        inbox.done(FakeHost::json(200, {{u"requests"_s, requests}}));
        QCOMPARE(done.size(), 2);
        QCOMPARE(done.first().first, u"chatAnswer"_s);
        QCOMPARE(done.first().second.value(u"option"_s).toString(), u"Tak"_s);
        QVERIFY(!done.first().second.contains(u"from"_s)); // (the host's word, not the method's)
        QList<QJsonObject> reports;
        for (int i = 0; i < 3 && !host.pending.isEmpty(); ++i) {
            FakeHost::Pending r = host.take();
            if (r.endpoint() == u"devices/done")
                reports << r.body();
            else
                host.pending.append(r); // (the next inbox poll waits)
            if (reports.size() == 2)
                break;
        }
        QCOMPARE(reports.size(), 2);
        // (What the method answered goes back with it: the asking device gets it.)
        QCOMPARE(reports.at(0), (QJsonObject{{u"id"_s, u"req_1"_s}, {u"ok"_s, true}, {u"result"_s, QJsonObject{{u"answered"_s, true}}}}));
        QCOMPARE(reports.at(1).value(u"code"_s).toString(), u"bad_option"_s);

        // A change published again, not more often than MinIntervalMs.
        host.pending.clear();
        revision = 4;
        state = u"asking"_s;
        p.changed();
        p.changed();
        QVERIFY(host.pending.isEmpty()); // (not at once)
        QTRY_VERIFY_WITH_TIMEOUT(!host.pending.isEmpty(), 2000);
        FakeHost::Pending again = host.take();
        QCOMPARE(again.endpoint(), u"devices/publish"_s);
        QCOMPARE(acp::DevicePublication::fromJson(again.body())->chats.revision, 4);
        QVERIFY(host.pending.isEmpty()); // (two changes: one publication)
    }

    void theDetailsOthersFollow()
    {
        // The host says which conversations someone follows (its inbox's answer, a publication's):
        // their details published (the question's options, the answer being written) — of those
        // this device has, none of a conversation gone.
        FakeHost host;
        DevicePublisher p;
        p.setTransport([&host] { return &host; });
        p.setClock([] { return Now; });
        p.setLive([](const QString &path) { return live(5, u"asking"_s, path); });
        p.setHosts({{Nixos, u"tok"_s}});
        FakeHost::Pending first = host.take();
        QVERIFY(acp::DevicePublication::fromJson(first.body())->details.isEmpty()); // (nobody follows)
        first.done(FakeHost::json(200, {}));
        const QString gone = u"AI/2026-11-30 Stary.md"_s;
        host.take().done(FakeHost::json(200, {{u"requests"_s, QJsonArray()}, {u"watch"_s, QJsonArray{Zolw, gone}}}));
        QTRY_VERIFY_WITH_TIMEOUT(std::ranges::any_of(host.pending, [](const FakeHost::Pending &r) {
                                     return r.endpoint() == u"devices/publish";
                                 }),
                                 2000);
        const auto again = std::ranges::find_if(host.pending, [](const FakeHost::Pending &r) {
            return r.endpoint() == u"devices/publish";
        });
        const acp::DevicePublication pub = *acp::DevicePublication::fromJson(again->body());
        QCOMPARE(pub.details.size(), 1);
        QCOMPARE(pub.details.first().path, Zolw);
        QCOMPARE(pub.details.first().question.options, (QStringList{u"Allow"_s, u"Reject"_s}));
        QVERIFY(!pub.chats.detail); // (the details apart)

        // Nobody follows any more (a publication's answer says so): none again.
        FakeHost::Pending answered = *again;
        host.pending.erase(again);
        answered.done(FakeHost::json(200, {{u"watch"_s, QJsonArray()}}));
        p.changed();
        QTRY_VERIFY_WITH_TIMEOUT(std::ranges::any_of(host.pending, [](const FakeHost::Pending &r) {
                                     return r.endpoint() == u"devices/publish";
                                 }),
                                 2000);
        const auto last = std::ranges::find_if(host.pending, [](const FakeHost::Pending &r) {
            return r.endpoint() == u"devices/publish";
        });
        QVERIFY(acp::DevicePublication::fromJson(last->body())->details.isEmpty());
    }

    void eachHostItsOwnAllow()
    {
        // What the phone allows a device of one host goes to that host alone, by the device's id
        // there; "*" to every host.
        const QString stary = u"http://stary.tail1ea20e.ts.net:8790"_s;
        FakeHost host;
        DevicePublisher p;
        p.setTransport([&host] { return &host; });
        p.setClock([] { return Now; });
        p.setLive([](const QString &path) { return live(1, u"running"_s, path); });
        p.setAllow({{Nixos + u"#dev_2"_s, acp::Scopes(acp::Scope::See)}});
        p.setHosts({{Nixos, u"t1"_s}, {stary, u"t2"_s}});
        QHash<QString, QHash<QString, acp::Scopes>> byHost;
        while (!host.pending.isEmpty()) {
            const FakeHost::Pending r = host.take();
            if (r.endpoint() == u"devices/publish")
                byHost.insert(r.request.url.host(), acp::DevicePublication::fromJson(r.body())->allow);
        }
        QCOMPARE(byHost.size(), 2);
        QCOMPARE(byHost.value(QUrl(Nixos).host()),
                 (QHash<QString, acp::Scopes>{{u"*"_s, acp::AllScopes}, {u"dev_2"_s, acp::Scopes(acp::Scope::See)}}));
        QCOMPARE(byHost.value(QUrl(stary).host()), (QHash<QString, acp::Scopes>{{u"*"_s, acp::AllScopes}}));
    }

    void anOlderHostLeftAlone()
    {
        FakeHost host;
        DevicePublisher p;
        p.setTransport([&host] { return &host; });
        p.setClock([] { return Now; });
        p.setLive([](const QString &path) { return live(1, u"running"_s, path); });
        p.setHosts({{Nixos, u"tok"_s}});
        host.take().done(FakeHost::error(404, u"not_found"_s, u"Not found"_s));
        QVERIFY(host.pending.isEmpty()); // (no inbox asked of it)
        p.changed();
        QTest::qWait(DevicePublisher::MinIntervalMs + 200);
        QVERIFY(host.pending.isEmpty()); // (not asked again soon)
    }
};

QTEST_GUILESS_MAIN(TestDevicePublisher)
#include "tst_devicepublisher.moc"
