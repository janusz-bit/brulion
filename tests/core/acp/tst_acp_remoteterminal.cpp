// A terminal of a project's thread on another computer (acp/remoteterminal.h): the output kept on the
// host as a window of absolute offsets (old bytes dropped past its limit, a reader behind told where
// it starts again), the request that opens one and the size it asks for (malformed ones refused).
#include "acp/remoteterminal.h"

#include <QJsonDocument>
#include <QJsonObject>
#include <QSignalSpy>
#include <QTest>

using namespace brulion;
using namespace brulion::acp;
using namespace Qt::StringLiterals;

namespace {

/// A host the test answers by hand: each request waits until answered.
struct ScriptedHost : sync::HttpTransport {
    struct Pending {
        sync::HttpRequest request;
        sync::HttpCallback done;
    };
    QList<Pending> pending;
    void send(const sync::HttpRequest &request, sync::HttpCallback done) override
    {
        pending.append({request, std::move(done)});
    }
    /// The oldest request waiting whose path ends with `end` (and its method), else -1.
    int find(const QByteArray &method, const QString &end) const
    {
        for (int i = 0; i < pending.size(); ++i)
            if (pending.at(i).request.method == method && pending.at(i).request.url.path().endsWith(end))
                return i;
        return -1;
    }
    QJsonObject body(int i) const { return QJsonDocument::fromJson(pending.at(i).request.body).object(); }
    void answer(int i, int status, const QJsonObject &body = {})
    {
        const Pending p = pending.takeAt(i);
        sync::HttpResponse r;
        r.status = status;
        if (status != 0 && status != 204) {
            r.headers.insert("content-type"_ba, "application/json"_ba);
            r.body = QJsonDocument(body).toJson();
        }
        p.done(r);
    }
};

QJsonObject output(const QByteArray &data, qint64 next, bool exited = false, int code = 0)
{
    QJsonObject o{{u"from"_s, double(next - data.size())},
                  {u"data"_s, QString::fromLatin1(data.toBase64())},
                  {u"next"_s, double(next)},
                  {u"exited"_s, exited}};
    if (exited)
        o.insert(u"exitCode"_s, code);
    return o;
}

QJsonObject apiError(const QString &code, const QString &message)
{
    return QJsonObject{{u"error"_s, QJsonObject{{u"code"_s, code}, {u"message"_s, message}}}};
}

} // namespace

class TestAcpRemoteTerminal : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void backlogKeepsOffsets()
    {
        TerminalBacklog log(8);
        QCOMPARE(log.end(), 0);
        QCOMPARE(log.since(0, 100).data, QByteArray());
        log.append("zażółć"_ba); // 10 bytes in UTF-8: more than the window
        QCOMPARE(log.end(), 10);
        QCOMPARE(log.start(), 2);
        // A reader from 0 is behind: it gets what is kept, from where it starts.
        TerminalBacklog::Slice s = log.since(0, 100);
        QCOMPARE(s.from, 2);
        QCOMPARE(s.data, "zażółć"_ba.mid(2));
        QCOMPARE(s.next, 10);
        // One from the middle: the rest, at most `max` bytes of it.
        s = log.since(6, 3);
        QCOMPARE(s.from, 6);
        QCOMPARE(s.data, "zażółć"_ba.mid(6, 3));
        QCOMPARE(s.next, 9);
        // Ahead of the end (a reader of an older terminal): nothing, from the end.
        s = log.since(50, 100);
        QCOMPARE(s.from, 10);
        QVERIFY(s.data.isEmpty());
        QCOMPARE(s.next, 10);
        log.append("ab"_ba);
        QCOMPARE(log.since(10, 100).data, "ab"_ba);
        QCOMPARE(log.start(), 4);
        log.append({});
        QCOMPARE(log.end(), 12);
    }

    void openRequest_data()
    {
        QTest::addColumn<QJsonObject>("json");
        QTest::addColumn<bool>("valid");
        QTest::addColumn<int>("columns");
        QTest::addColumn<int>("rows");
        QTest::addColumn<QString>("worktree");
        QTest::newRow("size") << QJsonObject{{u"columns"_s, 100}, {u"rows"_s, 30}} << true << 100 << 30 << QString();
        QTest::newRow("worktree") << QJsonObject{{u"columns"_s, 80}, {u"rows"_s, 24}, {u"worktree"_s, u"/home/ala/drzewa/żółw"_s}}
                                  << true << 80 << 24 << u"/home/ala/drzewa/żółw"_s;
        QTest::newRow("no size: 80×24") << QJsonObject{} << true << 80 << 24 << QString();
        QTest::newRow("too wide") << QJsonObject{{u"columns"_s, 5000}, {u"rows"_s, 30}} << false << 0 << 0 << QString();
        QTest::newRow("no rows") << QJsonObject{{u"columns"_s, 80}, {u"rows"_s, 0}} << false << 0 << 0 << QString();
        QTest::newRow("text size") << QJsonObject{{u"columns"_s, u"80"_s}, {u"rows"_s, 24}} << false << 0 << 0 << QString();
        QTest::newRow("worktree not a string") << QJsonObject{{u"worktree"_s, 5}} << false << 0 << 0 << QString();
    }

    void openRequest()
    {
        QFETCH(QJsonObject, json);
        QFETCH(bool, valid);
        const std::optional<RemoteTerminalOpen> open = RemoteTerminalOpen::fromJson(json);
        QCOMPARE(open.has_value(), valid);
        if (!open)
            return;
        QTEST(open->columns, "columns");
        QTEST(open->rows, "rows");
        QTEST(open->worktree, "worktree");
        QCOMPARE(RemoteTerminalOpen::fromJson(open->toJson()), open);
    }

    void size_data()
    {
        QTest::addColumn<QJsonObject>("json");
        QTest::addColumn<bool>("valid");
        QTest::newRow("fine") << QJsonObject{{u"columns"_s, 120}, {u"rows"_s, 40}} << true;
        QTest::newRow("smallest") << QJsonObject{{u"columns"_s, 1}, {u"rows"_s, 1}} << true;
        QTest::newRow("largest") << QJsonObject{{u"columns"_s, MaxTerminalColumns}, {u"rows"_s, MaxTerminalRows}} << true;
        QTest::newRow("too tall") << QJsonObject{{u"columns"_s, 80}, {u"rows"_s, MaxTerminalRows + 1}} << false;
        QTest::newRow("negative") << QJsonObject{{u"columns"_s, -1}, {u"rows"_s, 24}} << false;
        QTest::newRow("missing") << QJsonObject{{u"rows"_s, 24}} << false;
        QTest::newRow("fraction") << QJsonObject{{u"columns"_s, 80.5}, {u"rows"_s, 24}} << false;
    }

    void size()
    {
        QFETCH(QJsonObject, json);
        QFETCH(bool, valid);
        const std::optional<TerminalSize> size = TerminalSize::fromJson(json);
        QCOMPARE(size.has_value(), valid);
        if (size)
            QCOMPARE(TerminalSize::fromJson(size->toJson()), size);
    }

    void clientRetriesAHostAway()
    {
        // A host that does not answer for a moment: asked again after a while; what it said read
        // from where the last read ended; the end with its code.
        ScriptedHost host;
        RemoteTerminal t(&host, QUrl(u"https://pi.example.ts.net:8790"_s), u"bat_x"_s);
        QByteArray got;
        connect(&t, &RemoteTerminal::dataReceived, this, [&got](const QByteArray &b) { got += b; });
        QSignalSpy finished(&t, &RemoteTerminal::finished);
        QSignalSpy failed(&t, &RemoteTerminal::failed);
        t.start(u"zolw"_s, RemoteTerminalOpen{u"/drzewa/żółw"_s, 90, 30});
        int i = host.find("POST", u"/projects/zolw/terminals"_s);
        QVERIFY(i >= 0);
        QCOMPARE(host.body(i).value(u"worktree"_s).toString(), u"/drzewa/żółw"_s);
        QCOMPARE(host.pending.at(i).request.headers.contains({"Authorization"_ba, "Bearer bat_x"_ba}), true);
        host.answer(i, 201, QJsonObject{{u"terminal"_s, u"t_1"_s}});
        QVERIFY(t.isRunning());
        QCOMPARE(t.id(), u"t_1"_s);
        i = host.find("GET", u"/terminals/t_1/output"_s);
        QVERIFY(i >= 0);
        QVERIFY(host.pending.at(i).request.url.query().contains(u"from=0"_s));
        host.answer(i, 0); // (no answer)
        QCOMPARE(failed.size(), 0);
        QVERIFY(host.find("GET", u"/terminals/t_1/output"_s) < 0);
        QTRY_VERIFY_WITH_TIMEOUT((i = host.find("GET", u"/terminals/t_1/output"_s)) >= 0, 3000);
        host.answer(i, 503, apiError(u"busy"_s, u"Busy"_s)); // (its server's error: again too)
        QTRY_VERIFY_WITH_TIMEOUT((i = host.find("GET", u"/terminals/t_1/output"_s)) >= 0, 4000);
        host.answer(i, 200, output("zażółć"_ba, 10));
        QCOMPARE(got, "zażółć"_ba);
        i = host.find("GET", u"/terminals/t_1/output"_s);
        QVERIFY(host.pending.at(i).request.url.query().contains(u"from=10"_s));
        host.answer(i, 200, output("koniec"_ba, 16, true, 2));
        QCOMPARE(got, "zażółćkoniec"_ba);
        QCOMPARE(finished.size(), 1);
        QCOMPARE(finished.at(0).at(0).toInt(), 2);
        QVERIFY(!t.isRunning());
        QVERIFY(!t.write("x"_ba));
        QCOMPARE(failed.size(), 0);
    }

    void clientLosesAHostAwayTooLong()
    {
        ScriptedHost host;
        RemoteTerminal t(&host, QUrl(u"https://pi.example.ts.net:8790"_s), u"bat_x"_s);
        t.setUnreachableMs(0);
        QSignalSpy failed(&t, &RemoteTerminal::failed);
        t.start(u"zolw"_s, {});
        host.answer(host.find("POST", u"/terminals"_s), 201, QJsonObject{{u"terminal"_s, u"t_2"_s}});
        host.answer(host.find("GET", u"/output"_s), 0);
        int i = -1;
        QTRY_VERIFY_WITH_TIMEOUT((i = host.find("GET", u"/output"_s)) >= 0, 3000);
        QTest::qWait(5);
        host.answer(i, 0);
        QCOMPARE(failed.size(), 1);
        QVERIFY(!t.isRunning());
        QTest::qWait(1200);
        QVERIFY(host.find("GET", u"/output"_s) < 0); // (not asked again)
    }

    void clientEndsUnpairedOrGone()
    {
        ScriptedHost host;
        RemoteTerminal t(&host, QUrl(u"https://pi.example.ts.net:8790"_s), u"bat_x"_s);
        QSignalSpy failed(&t, &RemoteTerminal::failed);
        t.start(u"zolw"_s, {});
        host.answer(host.find("POST", u"/terminals"_s), 201, QJsonObject{{u"terminal"_s, u"t_3"_s}});
        host.answer(host.find("GET", u"/output"_s), 401, apiError(u"unauthorized"_s, u"Not paired"_s));
        QCOMPARE(failed.size(), 1);
        QVERIFY(failed.at(0).at(0).toString().contains(u"not paired"_s));
        QCOMPARE(failed.at(0).at(1).toString(), u"unauthorized"_s);

        // An older host (no terminals): refused at once, its code told.
        RemoteTerminal old(&host, QUrl(u"https://pi.example.ts.net:8790"_s), u"bat_x"_s);
        QSignalSpy refused(&old, &RemoteTerminal::failed);
        old.start(u"zolw"_s, {});
        host.answer(host.find("POST", u"/terminals"_s), 404, apiError(u"not_found"_s, u"Not found"_s));
        QCOMPARE(refused.size(), 1);
        QCOMPARE(refused.at(0).at(1).toString(), u"not_found"_s);
        QVERIFY(!old.isRunning());
        // A host that names no terminal.
        RemoteTerminal odd(&host, QUrl(u"https://pi.example.ts.net:8790"_s), u"bat_x"_s);
        QSignalSpy oddFailed(&odd, &RemoteTerminal::failed);
        odd.start(u"zolw"_s, {});
        host.answer(host.find("POST", u"/terminals"_s), 201, QJsonObject{});
        QCOMPARE(oddFailed.size(), 1);
    }

    void clientInputAndSize()
    {
        // Input in order and in pieces, again after a failure, dropped after the program's end;
        // only the newest size sent once one is on its way.
        ScriptedHost host;
        RemoteTerminal t(&host, QUrl(u"https://pi.example.ts.net:8790"_s), u"bat_x"_s);
        QSignalSpy failed(&t, &RemoteTerminal::failed);
        const QByteArray big(MaxTerminalInputBytes + 10, 'a');
        QVERIFY(t.write(big));
        t.resize(100, 40);
        t.start(u"zolw"_s, {});
        host.answer(host.find("POST", u"/terminals"_s), 201, QJsonObject{{u"terminal"_s, u"t_4"_s}});
        int i = host.find("POST", u"/input"_s);
        QCOMPARE(QByteArray::fromBase64(host.body(i).value(u"data"_s).toString().toLatin1()).size(), MaxTerminalInputBytes);
        QCOMPARE(host.find("POST", u"/input"_s), i); // (one at a time)
        host.answer(i, 500, apiError(u"x"_s, u"x"_s));
        QTRY_VERIFY_WITH_TIMEOUT((i = host.find("POST", u"/input"_s)) >= 0, 3000);
        QCOMPARE(QByteArray::fromBase64(host.body(i).value(u"data"_s).toString().toLatin1()).size(), MaxTerminalInputBytes);
        host.answer(i, 204);
        i = host.find("POST", u"/input"_s);
        QCOMPARE(QByteArray::fromBase64(host.body(i).value(u"data"_s).toString().toLatin1()), QByteArray(10, 'a'));
        QVERIFY(t.write("b"_ba));
        host.answer(i, 409, apiError(u"terminal_ended"_s, u"Ended"_s)); // (the rest dropped)
        QCOMPARE(host.find("POST", u"/input"_s), -1);
        // Sizes.
        i = host.find("POST", u"/resize"_s);
        QCOMPARE(TerminalSize::fromJson(host.body(i)), (TerminalSize{100, 40}));
        t.resize(120, 50);
        t.resize(130, 60);
        t.resize(130, 60);
        QCOMPARE(host.find("POST", u"/resize"_s), i); // (one on its way)
        host.answer(i, 204);
        i = host.find("POST", u"/resize"_s);
        QCOMPARE(TerminalSize::fromJson(host.body(i)), (TerminalSize{130, 60}));
        t.resize(5000, 0); // (clamped)
        host.answer(i, 500, apiError(u"x"_s, u"x"_s));
        QTRY_VERIFY_WITH_TIMEOUT((i = host.find("POST", u"/resize"_s)) >= 0, 3000);
        QCOMPARE(TerminalSize::fromJson(host.body(i)), (TerminalSize{MaxTerminalColumns, 1}));
        host.answer(i, 204);
        QCOMPARE(failed.size(), 0);
        // Stopped: DELETE there, and nothing more is heard.
        t.stop();
        QVERIFY(host.find("DELETE", u"/terminals/t_4"_s) >= 0);
        QVERIFY(!t.write("c"_ba));
        host.answer(host.find("GET", u"/output"_s), 200, output("po"_ba, 2));
        QCOMPARE(failed.size(), 0);
    }
};

QTEST_GUILESS_MAIN(TestAcpRemoteTerminal)
#include "tst_acp_remoteterminal.moc"
