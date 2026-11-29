// Workspace.comments — a page's comments in a shared notebook (docs/UI.md "Comments"): written
// under this device's author name, listed as threads (one's own marked), answered, resolved,
// one's own removed (another's never), following the page's rename, and a comment another device
// wrote (a file that came through the sync) shown after the vault noticed it.
#include "workspace.h"
#include "workspacecomments.h"

#include "comments/comments.h"

#include <QDir>
#include <QFile>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <memory>

using namespace Qt::StringLiterals;
using brulion::shell::Workspace;
using brulion::shell::WorkspaceComments;

class TestWorkspaceComments : public QObject {
    Q_OBJECT

    QTemporaryDir m_tmp;
    QVariantMap m_settings;

    std::unique_ptr<Workspace> open(const QString &name)
    {
        const QString folder = m_tmp.filePath(name);
        QDir().mkpath(folder);
        auto ws = std::make_unique<Workspace>();
        ws->setClock([] { return QDateTime(QDate(2026, 11, 29), QTime(10, 12)); });
        ws->setUiLanguage(u"en"_s);
        ws->comments()->setSettingsAccess(
                [this](const QString &key, const QVariant &fallback) { return m_settings.value(key, fallback); },
                [this](const QString &key, const QVariant &value) { m_settings.insert(key, value); });
        if (!ws->open(folder, folder + u"-state"_s))
            qWarning() << "cannot open" << folder;
        ws->finishIndexing();
        return ws;
    }

private Q_SLOTS:
    void initTestCase() { QVERIFY(m_tmp.isValid()); }

    void commentsOfAPage()
    {
        auto ws = open(u"wspólny"_s);
        WorkspaceComments *c = ws->comments();
        QVERIFY(ws->writeFile(u"Projekty/Dom.md"_s, u"- parter ^k3f9ab\n"_s));
        c->setAuthor(u"Ania"_s);
        QCOMPARE(m_settings.value(u"comments/author"_s).toString(), u"Ania"_s);
        QSignalSpy changed(c, &WorkspaceComments::changed);

        QVERIFY(c->add(u"Projekty/Dom.md"_s, u"Czy parter zostaje?"_s, u"k3f9ab"_s, QString()));
        QVERIFY(!changed.isEmpty());
        QCOMPARE(c->count(u"Projekty/Dom.md"_s), 1);
        QVariantList threads = c->threads(u"Projekty/Dom.md"_s);
        QCOMPARE(threads.size(), 1);
        QVariantMap first = threads.first().toMap();
        QCOMPARE(first.value(u"author"_s).toString(), u"Ania"_s);
        QCOMPARE(first.value(u"text"_s).toString(), u"Czy parter zostaje?"_s);
        QCOMPARE(first.value(u"block"_s).toString(), u"k3f9ab"_s);
        QCOMPARE(first.value(u"when"_s).toString(), u"today 10:12"_s);
        QVERIFY(first.value(u"mine"_s).toBool());
        const QString id = first.value(u"id"_s).toString();

        // Another device's answer, come through the sync: a file in the folder.
        const brulion::comments::Comment theirs{u"20261129-101500-jan-abcd"_s,
                                                u"Projekty/Dom.md"_s,
                                                {},
                                                u"Jan"_s,
                                                QDateTime(QDate(2026, 11, 29), QTime(10, 15)),
                                                id,
                                                false,
                                                u"Tak, zostaje.\n"_s};
        {
            QFile f(m_tmp.filePath(u"wspólny/.brulion/comments/20261129-101500-jan-abcd.md"_s));
            QVERIFY(f.open(QIODevice::WriteOnly));
            f.write(brulion::comments::serializeComment(theirs).toUtf8());
        }
        changed.clear();
        ws->vault()->rescan();
        QTRY_VERIFY(!changed.isEmpty());
        threads = c->threads(u"Projekty/Dom.md"_s);
        const QVariantList replies = threads.first().toMap().value(u"replies"_s).toList();
        QCOMPARE(replies.size(), 1);
        QCOMPARE(replies.first().toMap().value(u"author"_s).toString(), u"Jan"_s);
        QVERIFY(!replies.first().toMap().value(u"mine"_s).toBool());
        QVERIFY(!c->remove(u"20261129-101500-jan-abcd"_s)); // not one's own
        QCOMPARE(c->count(u"Projekty/Dom.md"_s), 2);

        // Resolved by anyone; the page's open threads counted.
        QCOMPARE(c->openCount(u"Projekty/Dom.md"_s), 1);
        QVERIFY(c->setResolved(id, true));
        QCOMPARE(c->openCount(u"Projekty/Dom.md"_s), 0);
        QVERIFY(c->threads(u"Projekty/Dom.md"_s).first().toMap().value(u"resolved"_s).toBool());

        // The page renamed: its comments follow.
        QVERIFY(ws->vault()->rename(u"Projekty/Dom.md"_s, u"Projekty/Dom nad jeziorem.md"_s));
        QTRY_COMPARE(c->count(u"Projekty/Dom nad jeziorem.md"_s), 2);
        QCOMPARE(c->count(u"Projekty/Dom.md"_s), 0);

        // One's own removed.
        QVERIFY(c->remove(id));
        QCOMPARE(c->count(u"Projekty/Dom nad jeziorem.md"_s), 1);
    }

    void withoutANotebook()
    {
        WorkspaceComments c; // nothing open: nothing listed, nothing written
        QCOMPARE(c.count(u"A.md"_s), 0);
        QCOMPARE(c.openCount(u"A.md"_s), 0);
        QVERIFY(c.threads(u"A.md"_s).isEmpty());
        QVERIFY(!c.add(u"A.md"_s, u"x"_s, {}, {}));
        QVERIFY(!c.setResolved(u"a"_s, true));
        QVERIFY(!c.remove(u"a"_s));
    }

    void anAuthorByDefault()
    {
        m_settings.clear();
        auto ws = open(u"drugi"_s);
        QVERIFY(!ws->comments()->author().isEmpty()); // the system's user name, else "Brulion"
        QVERIFY(!ws->comments()->add(u"A.md"_s, u"   "_s, {}, {}));
    }
};

QTEST_MAIN(TestWorkspaceComments)
#include "tst_workspace_comments.moc"
