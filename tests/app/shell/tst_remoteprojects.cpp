// RemoteProjects (shell/remoteprojects.h) over a fake transport: two computers paired with this
// device that both have a project of the same id — both listed (the second's id here with its
// computer's name), and each one's requests going to its own computer with the id it has there.
#include "remoteprojects.h"

#include "sync/http.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSignalSpy>
#include <QTest>

using namespace Qt::StringLiterals;
using brulion::shell::RemoteProjects;

namespace {

/// Each computer's acp serve: GET projects answered, every request kept.
class Computers : public brulion::sync::HttpTransport {
public:
    QList<brulion::sync::HttpRequest> sent;
    void send(const brulion::sync::HttpRequest &request, brulion::sync::HttpCallback done) override
    {
        sent.append(request);
        brulion::sync::HttpResponse r;
        r.status = 200;
        r.headers.insert("content-type"_ba, "application/json"_ba);
        const QString host = request.url.host();
        if (request.url.path().endsWith(u"/projects"_s)) {
            const QJsonArray list{QJsonObject{{u"id"_s, u"brulion"_s},
                                              {u"name"_s, u"Brulion"_s},
                                              {u"path"_s, QString(u"/home/" + host + u"/brulion"_s)}},
                                  QJsonObject{{u"id"_s, QString(host + u"-tylko"_s)},
                                              {u"name"_s, u"Tylko tu"_s},
                                              {u"path"_s, QString(u"/home/" + host + u"/tylko"_s)}}};
            r.body = QJsonDocument(QJsonObject{{u"projects"_s, list}}).toJson();
        } else {
            r.body = R"({"branches":[{"name":"main","isDefault":true}]})";
        }
        done(r);
    }
};

} // namespace

class TestRemoteProjects : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void sameIdOnTwoComputers()
    {
        Computers computers;
        RemoteProjects projects;
        projects.setTransport([&computers] { return &computers; });
        projects.setComputers({{u"http://nixos:8790"_s, u"bat_a"_s, u"nixos"_s},
                               {u"http://laptop:8790"_s, u"bat_b"_s, u"Laptop Ali"_s}});
        projects.refresh();
        QTRY_COMPARE(projects.projects().size(), 4);
        // The first computer's keeps its id; the second's gets its computer's name.
        const std::optional<RemoteProjects::Project> first = projects.find(u"brulion"_s);
        QVERIFY(first);
        QCOMPARE(first->host, u"nixos"_s);
        QCOMPARE(first->remoteId, u"brulion"_s);
        const std::optional<RemoteProjects::Project> second = projects.find(u"brulion~laptop-ali"_s);
        QVERIFY2(second, qPrintable(projects.projects().last().id));
        QCOMPARE(second->host, u"Laptop Ali"_s);
        QCOMPARE(second->remoteId, u"brulion"_s);
        QCOMPARE(second->path, u"/home/laptop/brulion"_s);
        QCOMPARE(projects.find(u"laptop-tylko"_s)->remoteId, u"laptop-tylko"_s); // (no clash: as it is)
        QCOMPARE(projects.computerOf(u"brulion~laptop-ali"_s)->url, u"http://laptop:8790"_s);
        // A request about the second one goes to its computer, with the id it has there.
        computers.sent.clear();
        QVERIFY(projects.listBranches(u"brulion~laptop-ali"_s, second->path));
        QCOMPARE(computers.sent.size(), 1);
        QCOMPARE(computers.sent.first().url.host(), u"laptop"_s);
        QVERIFY2(computers.sent.first().url.path().endsWith(u"/projects/brulion/branches"_s),
                 qPrintable(computers.sent.first().url.path()));
        QVERIFY(projects.createWorktree(u"brulion~laptop-ali"_s, u"Nowy wątek"_s));
        QVERIFY(computers.sent.last().url.path().endsWith(u"/projects/brulion/worktrees"_s));
        QCOMPARE(computers.sent.last().url.host(), u"laptop"_s);
        // A thread page a computer wrote names its own id and the computer (`computer:`): here, the id
        // this device lists it by.
        QCOMPARE(projects.idOn(u"Laptop Ali"_s, u"brulion"_s), u"brulion~laptop-ali"_s);
        QCOMPARE(projects.idOn(u"nixos"_s, u"brulion"_s), u"brulion"_s);
        QCOMPARE(projects.idOn(u"Laptop Ali"_s, u"laptop-tylko"_s), u"laptop-tylko"_s);
        QCOMPARE(projects.idOn(u"nieznany"_s, u"brulion"_s), QString());
        QCOMPARE(projects.idOn(u"Laptop Ali"_s, u"brak"_s), QString());
        // This device has a project of that id itself: every computer's is listed with its name.
        projects.setTakenHere([](const QString &id) { return id == u"brulion"; });
        QCOMPARE(projects.idOn(u"nixos"_s, u"brulion"_s), u"brulion~nixos"_s);
        QCOMPARE(projects.idOn(u"Laptop Ali"_s, u"brulion"_s), u"brulion~laptop-ali"_s);
        QCOMPARE(projects.find(u"brulion~nixos"_s)->remoteId, u"brulion"_s);
        QVERIFY(!projects.find(u"brulion"_s));
    }
};

QTEST_GUILESS_MAIN(TestRemoteProjects)
#include "tst_remoteprojects.moc"
