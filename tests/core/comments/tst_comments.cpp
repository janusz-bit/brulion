// A shared notebook's comments (docs/SYNTAX.md "Comments"): one file each, read and written with
// the keys Brulion does not know kept, ids that sort by time and never collide, threads (an
// answer to an answer joins the thread), and the store over a vault — written, listed per page,
// resolved, removed, following a page's rename.
#include "comments/comments.h"

#include "vault/vault.h"
#include "vault/vaultconfig.h"

#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::comments;

class TestComments : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void parsesAFile()
    {
        const QString file = u"---\n"
                             "note: Projekty/Dom.md\n"
                             "block: k3f9ab\n"
                             "author: Ania Żółwińska\n"
                             "created: 2026-11-29T10:12:00\n"
                             "reply-to: 20261129-100500-jan-p2x1\n"
                             "resolved: true\n"
                             "kolor: zielony\n"
                             "---\n"
                             "Czy **parter** zostaje?\n"
                             "Druga linia.\n"_s;
        const std::optional<Comment> c = parseComment(u"20261129-101200-ania-k3f9"_s, file);
        QVERIFY(c);
        QCOMPARE(c->id, u"20261129-101200-ania-k3f9"_s);
        QCOMPARE(c->note, u"Projekty/Dom.md"_s);
        QCOMPARE(c->block, u"k3f9ab"_s);
        QCOMPARE(c->author, u"Ania Żółwińska"_s);
        QCOMPARE(c->created, QDateTime(QDate(2026, 11, 29), QTime(10, 12)));
        QCOMPARE(c->replyTo, u"20261129-100500-jan-p2x1"_s);
        QVERIFY(c->resolved);
        QCOMPARE(c->text, u"Czy **parter** zostaje?\nDruga linia.\n"_s);

        // Written again: the known keys in their order, the unknown one kept, the text as it is.
        Comment changed = *c;
        changed.resolved = false;
        const QString again = serializeComment(changed, file);
        QVERIFY2(again.contains(u"kolor: zielony\n"_s), qPrintable(again));
        QVERIFY(!again.contains(u"resolved"_s));
        QCOMPARE(parseComment(c->id, again)->text, c->text);
        QCOMPARE(parseComment(c->id, again)->author, c->author);
        // A block's "^" and quotes as YAML writes them are read too.
        const std::optional<Comment> quoted =
                parseComment(u"a"_s, u"---\nnote: \"Dziennik/2026-11-29.md\"\nblock: ^abc\n---\nx\n"_s);
        QVERIFY(quoted);
        QCOMPARE(quoted->note, u"Dziennik/2026-11-29.md"_s);
        QCOMPARE(quoted->block, u"abc"_s);
    }

    void keysAsPeopleWriteThem()
    {
        // "tak" / "yes" resolve; a quote on one side is part of the value; a value YAML would read
        // otherwise is quoted when written, and read back the same.
        const std::optional<Comment> c =
                parseComment(u"a"_s, u"---\nnote: Plan.md\nauthor: \"Ania\nresolved: tak\n---\nx\n"_s);
        QVERIFY(c);
        QCOMPARE(c->author, u"\"Ania"_s);
        QVERIFY(c->resolved);
        QVERIFY(parseComment(u"a"_s, u"---\nnote: Plan.md\nresolved: yes\n---\nx\n"_s)->resolved);
        QVERIFY(!parseComment(u"a"_s, u"---\nnote: Plan.md\nresolved: może\n---\nx\n"_s)->resolved);
        for (const QString &author : {u"Ania: szefowa"_s, u"#ania"_s, u"-Jan"_s, u" Ola"_s}) {
            Comment w{u"a"_s, u"Plan.md"_s, {}, author, {}, {}, false, u"x\n"_s};
            const QString file = serializeComment(w);
            QVERIFY2(file.contains(u"author: \""_s), qPrintable(file));
            QCOMPARE(parseComment(u"a"_s, file)->author, author); // read back as written
        }
        Comment plain{u"a"_s, u"Plan.md"_s, {}, u"Ania Żółwińska"_s, {}, {}, false, u"x\n"_s};
        QVERIFY(serializeComment(plain).contains(u"author: Ania Żółwińska\n"_s));
    }

    void refusesWhatIsNoComment_data()
    {
        QTest::addColumn<QString>("text");
        QTest::newRow("no frontmatter") << u"Czy parter?\n"_s;
        QTest::newRow("no note") << u"---\nauthor: Ania\n---\nx\n"_s;
        QTest::newRow("an unfinished frontmatter") << u"---\nnote: a.md\nx\n"_s;
        QTest::newRow("a note outside the notebook") << u"---\nnote: ../a.md\n---\nx\n"_s;
    }
    void refusesWhatIsNoComment()
    {
        QFETCH(QString, text);
        QVERIFY(!parseComment(u"id"_s, text));
    }

    void ids()
    {
        const QDateTime when(QDate(2026, 11, 29), QTime(10, 12, 5));
        QCOMPARE(newCommentId(when, u"Ania Żółwińska"_s, 0), u"20261129-101205-ania-zolwinska-aaaa"_s);
        QCOMPARE(newCommentId(when, QString(), 1), u"20261129-101205-anon-aaab"_s);
        const QString longName = newCommentId(when, QString(60, u'x'), 7);
        QVERIFY(longName.size() <= 15 + 1 + 32 + 1 + 4);
        QVERIFY(newCommentId(when, u"a"_s, 1) != newCommentId(when, u"a"_s, 2));
        QVERIFY(newCommentId(when, u"a"_s, 5 * 26 * 26 * 26).endsWith(u"-faaa"_s)); // every letter of the random
        QVERIFY(isCommentPath(commentFile(newCommentId(when, u"Ania"_s, 9))));
    }

    void threads()
    {
        const auto at = [](int minute) { return QDateTime(QDate(2026, 11, 29), QTime(10, minute)); };
        QList<Comment> list{
                Comment{u"c"_s, u"a.md"_s, {}, u"Jan"_s, at(3), u"b"_s, false, u"odpowiedź na odpowiedź"_s},
                Comment{u"a"_s, u"a.md"_s, {}, u"Ania"_s, at(1), {}, true, u"pierwszy"_s},
                Comment{u"b"_s, u"a.md"_s, {}, u"Jan"_s, at(2), u"a"_s, false, u"odpowiedź"_s},
                Comment{u"d"_s, u"a.md"_s, u"blk"_s, u"Ania"_s, at(4), {}, false, u"drugi wątek"_s},
                Comment{u"e"_s, u"a.md"_s, {}, u"Jan"_s, at(5), u"zgubiony"_s, false, u"bez wątku"_s},
        };
        const QList<Thread> t = threadsOf(list);
        QCOMPARE(t.size(), 3);
        QCOMPARE(t.at(0).first.id, u"a"_s);
        QVERIFY(t.at(0).first.resolved);
        QCOMPARE(t.at(0).replies.size(), 2);
        QCOMPARE(t.at(0).replies.at(0).id, u"b"_s);
        QCOMPARE(t.at(0).replies.at(1).id, u"c"_s);
        QCOMPARE(t.at(1).first.id, u"d"_s);
        // An answer to a comment that is gone: a thread of its own.
        QCOMPARE(t.at(2).first.id, u"e"_s);
    }

    void storeOverAVault()
    {
        QTemporaryDir tmp;
        Vault vault(tmp.filePath(u"notatnik"_s), tmp.filePath(u"stan"_s));
        QVERIFY(vault.open());
        QVERIFY(vault.writeText(u"Projekty/Dom.md"_s, u"- parter ^k3f9ab\n"_s));
        CommentStore store(&vault);
        const QDateTime now(QDate(2026, 11, 29), QTime(10, 12));
        const std::optional<Comment> first =
                store.add(u"Projekty/Dom.md"_s, u"k3f9ab"_s, u"Ania"_s, u"Czy parter zostaje?"_s, {}, now);
        QVERIFY(first);
        QVERIFY(vault.exists(commentFile(first->id)));
        const std::optional<Comment> answer =
                store.add(u"Projekty/Dom.md"_s, {}, u"Jan"_s, u"Tak."_s, first->id, now.addSecs(60));
        QVERIFY(answer);
        QVERIFY(store.add(u"Inna.md"_s, {}, u"Jan"_s, u"Obok."_s, {}, now));
        QVERIFY(!store.add(u"Projekty/Dom.md"_s, {}, u"Jan"_s, u"  "_s, {}, now)); // nothing said

        QList<Thread> threads = store.threads(u"Projekty/Dom.md"_s);
        QCOMPARE(threads.size(), 1);
        QCOMPARE(threads.first().first.text, u"Czy parter zostaje?\n"_s);
        QCOMPARE(threads.first().replies.first().author, u"Jan"_s);
        QCOMPARE(store.count(u"Projekty/Dom.md"_s), 2);
        QCOMPARE(store.openThreads(u"Projekty/Dom.md"_s), 1);

        QVERIFY(store.setResolved(first->id, true));
        QCOMPARE(store.openThreads(u"Projekty/Dom.md"_s), 0);
        QVERIFY(store.threads(u"Projekty/Dom.md"_s).first().first.resolved);

        // A page renamed: its comments follow (each file's note rewritten), others stay.
        QCOMPARE(store.followRename(u"Projekty/Dom.md"_s, u"Projekty/Dom nad jeziorem.md"_s), 2);
        QCOMPARE(store.count(u"Projekty/Dom.md"_s), 0);
        QCOMPARE(store.count(u"Projekty/Dom nad jeziorem.md"_s), 2);
        QCOMPARE(store.count(u"Inna.md"_s), 1);

        QVERIFY(store.remove(answer->id));
        QCOMPARE(store.count(u"Projekty/Dom nad jeziorem.md"_s), 1);
        QVERIFY(!store.remove(u"nie-ma"_s));
        // A file there that is no comment is left alone.
        QFile junk(tmp.filePath(u"notatnik/.brulion/comments/zepsuty.md"_s));
        QVERIFY(junk.open(QIODevice::WriteOnly));
        junk.write("bez frontmatteru\n");
        junk.close();
        QCOMPARE(store.all().size(), 2);
    }
};

QTEST_GUILESS_MAIN(TestComments)
#include "tst_comments.moc"
