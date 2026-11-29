// A terminal of a project's thread on another computer (acp/remoteterminal.h): the output kept on the
// host as a window of absolute offsets (old bytes dropped past its limit, a reader behind told where
// it starts again), the request that opens one and the size it asks for (malformed ones refused).
#include "acp/remoteterminal.h"

#include <QJsonObject>
#include <QTest>

using namespace brulion;
using namespace brulion::acp;
using namespace Qt::StringLiterals;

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
};

QTEST_GUILESS_MAIN(TestAcpRemoteTerminal)
#include "tst_acp_remoteterminal.moc"
