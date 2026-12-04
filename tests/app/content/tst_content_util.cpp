// Pure helpers of the content views (src/app/content/contentutil.h): turning a plain mention
// into a [[link]] (whole words, case- and diacritic-aware, never inside code / links / tags,
// line endings kept), search-term highlight positions, tag keys and page tags, sizes and the
// Polish name order.
#include "contentutil.h"

#include "index/vaultindex.h"
#include "markdown/inlinerenderer.h"
#include "markdown/parse.h"

#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;
using namespace brulion::content;

namespace {

/// The characters of `text` at `positions`, joined (to check highlights readably).
QString marked(const QString &text, const QList<int> &positions)
{
    QString out;
    int last = -2;
    for (const int p : positions) {
        if (p != last + 1 && !out.isEmpty())
            out += u'|';
        out += text.at(p);
        last = p;
    }
    return out;
}

} // namespace

class TestContentUtil : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void linkMention_data()
    {
        QTest::addColumn<QString>("content");
        QTest::addColumn<int>("line");
        QTest::addColumn<QStringList>("names");
        QTest::addColumn<QString>("expected");

        const QStringList remont{ u"Remont mieszkania"_s };
        QTest::newRow("plain, lower case") << u"- Zadzwonić w sprawie remont mieszkania jutro\n"_s << 0 << remont
                                           << u"- Zadzwonić w sprawie [[remont mieszkania]] jutro\n"_s;
        QTest::newRow("only the given line") << u"remont mieszkania\n- remont mieszkania\n"_s << 1 << remont
                                             << u"remont mieszkania\n- [[remont mieszkania]]\n"_s;
        QTest::newRow("whitespace run inside the name") << u"- Remont  mieszkania trwa\n"_s << 0 << remont
                                                        << u"- [[Remont  mieszkania]] trwa\n"_s;
        QTest::newRow("skips links, code and tags")
                << u"- [[Remont mieszkania]] `remont mieszkania` #remont-mieszkania i remont mieszkania\n"_s << 0 << remont
                << u"- [[Remont mieszkania]] `remont mieszkania` #remont-mieszkania i [[remont mieszkania]]\n"_s;
        QTest::newRow("not inside a longer word") << u"- Żółwik i żółw\n"_s << 0 << QStringList{ u"Żółw"_s }
                                                  << u"- Żółwik i [[żółw]]\n"_s;
        QTest::newRow("Polish capitals") << u"Spotkanie ŁÓDŹ\n"_s << 0 << QStringList{ u"Łódź"_s }
                                         << u"Spotkanie [[ŁÓDŹ]]\n"_s;
        QTest::newRow("longest name first") << u"- u Dom Jana na kawie\n"_s << 0 << QStringList{ u"Dom"_s, u"Dom Jana"_s }
                                            << u"- u [[Dom Jana]] na kawie\n"_s;
        QTest::newRow("earliest mention wins") << u"- dom, a potem Dom Jana\n"_s << 0 << QStringList{ u"Dom Jana"_s, u"Dom"_s }
                                               << u"- [[dom]], a potem Dom Jana\n"_s;
        QTest::newRow("CRLF kept") << u"pierwsza\r\n- remont mieszkania\r\nostatnia"_s << 1 << remont
                                   << u"pierwsza\r\n- [[remont mieszkania]]\r\nostatnia"_s;
        QTest::newRow("URL is not a mention") << u"https://example.com/remont mieszkania, remont mieszkania\n"_s << 0 << remont
                                              << u"https://example.com/remont mieszkania, [[remont mieszkania]]\n"_s;
        QTest::newRow("markdown link text") << u"[remont mieszkania](https://x.pl) remont mieszkania\n"_s << 0 << remont
                                            << u"[remont mieszkania](https://x.pl) [[remont mieszkania]]\n"_s;
    }

    void linkMention()
    {
        QFETCH(QString, content);
        QFETCH(int, line);
        QFETCH(QStringList, names);
        QFETCH(QString, expected);
        const MentionEdit edit = content::linkMention(content, line, names);
        QVERIFY(edit.ok());
        QCOMPARE(edit.content, expected);
        QCOMPARE(edit.content.left(edit.from), content.left(edit.from));
        QCOMPARE(edit.content.mid(edit.from + edit.replacement.size()), content.mid(edit.to));
    }

    void linkMentionNotFound()
    {
        const QString content = u"- [[Remont mieszkania]] i `remont mieszkania`\n- nic\n"_s;
        for (int line : { 0, 1, 2, -1, 7 }) {
            const MentionEdit edit = content::linkMention(content, line, { u"Remont mieszkania"_s });
            QVERIFY2(!edit.ok(), qPrintable(QString::number(line)));
            QCOMPARE(edit.content, content);
        }
        // Names shorter than two characters are never looked for.
        QVERIFY(!content::linkMention(u"a b c\n"_s, 0, { u"a"_s }).ok());
        QVERIFY(!content::linkMention(u"tekst\n"_s, 0, {}).ok());
    }

    void linkMentionCustomLink()
    {
        const MentionEdit edit = content::linkMention(u"- kupić farbę do dom\n"_s, 0, { u"Dom"_s }, [](const QString &m) {
            return u"[[Projekty/Dom|"_s + m + u"]]"_s;
        });
        QVERIFY(edit.ok());
        QCOMPARE(edit.mention, u"dom"_s);
        QCOMPARE(edit.content, u"- kupić farbę do [[Projekty/Dom|dom]]\n"_s);
    }

    void searchTerms()
    {
        QCOMPARE(content::searchTerms(u"  Żółw  \"Remont\" -stary tag:Praca remont "_s),
                 (QStringList{ u"remont"_s, u"praca"_s, u"zolw"_s }));
        QCOMPARE(content::searchTerms(u"   "_s), QStringList());
        QCOMPARE(content::searchTerms(u"- !!"_s), QStringList());
    }

    void matchPositions()
    {
        const QString text = u"Żółw i żółtko, Mażółw"_s;
        QCOMPARE(marked(text, content::matchPositions(text, { u"zol"_s })), u"Żół|żół"_s);
        QCOMPARE(marked(text, content::matchPositions(text, { u"zol"_s }, false)), u"Żół|żół|żół"_s);
        QCOMPARE(content::matchPositions(text, {}), QList<int>());
        QCOMPARE(content::matchPositions(QString(), { u"a"_s }), QList<int>());
        // Combining marks (NFD input) are highlighted with their letter.
        const QString nfd = u"Zażółć"_s; // "Zażółć" decomposed
        QCOMPARE(content::matchPositions(nfd, { u"zazolc"_s }).size(), nfd.size());
        QVERIFY(content::containsAll(u"Remont mieszkania — Łódź"_s, { u"lodz"_s, u"remont"_s }));
        QVERIFY(!content::containsAll(u"Remont"_s, { u"lodz"_s }));
    }

    void mentionPositions()
    {
        const QString excerpt = u"…sprawie remont  mieszkania i Remontu…"_s;
        QCOMPARE(marked(excerpt, content::mentionPositions(excerpt, { u"Remont mieszkania"_s })), u"remont  mieszkania"_s);
    }

    void tags()
    {
        QCOMPARE(normalizeTag(u" #Praca/Projekt "_s), u"praca/projekt"_s);
        QCOMPARE(normalizeTag(u"#[[Do przeczytania]]"_s), u"do przeczytania"_s);
        QCOMPARE(normalizeTag(u"ŻÓŁW"_s), u"żółw"_s);

        const ParsedNote note = markdown::parseNote(u"Strona.md"_s,
                                                    u"---\ntags: [Praca, \"#Dom\"]\naliases: [Strona A]\n---\n- blok #inny\n"_s);
        QCOMPARE(pageTags(note), (QStringList{ u"praca"_s, u"dom"_s }));
        const ParsedNote logseq = markdown::parseNote(u"L.md"_s, u"tags:: [[Książki]], #czytanie\n\n- treść\n"_s);
        QCOMPARE(pageTags(logseq), (QStringList{ u"książki"_s, u"czytanie"_s }));
        const ParsedNote none = markdown::parseNote(u"N.md"_s, u"- tylko #blokowy tag\n"_s);
        QCOMPARE(pageTags(none), QStringList());
    }

    void sizesAndNames()
    {
        QCOMPARE(humanSize(512, dates::UiLocale::Polish), u"512 B"_s);
        QCOMPARE(humanSize(1229, dates::UiLocale::Polish), u"1,2 kB"_s);
        QCOMPARE(humanSize(1229, dates::UiLocale::English), u"1.2 kB"_s);
        QCOMPARE(humanSize(3 * 1024 * 1024 + 400 * 1024, dates::UiLocale::Polish), u"3,4 MB"_s);
        QVERIFY(compareNames(u"lody"_s, u"łódź"_s) < 0);
        QVERIFY(compareNames(u"Łódź"_s, u"mak"_s) < 0);
        QVERIFY(compareNames(u"żaba"_s, u"Zebra"_s) > 0);
        QVERIFY(compareNames(u"Strona 2"_s, u"Strona 10"_s) < 0);
        QVERIFY(compareNames(u"a"_s, u"A"_s) != 0); // total order
        QCOMPARE(oneLine(u"  wiele\n  linii\ttekstu  "_s), u"wiele linii tekstu"_s);
        QCOMPARE(oneLine(u"abcdefghij"_s, 5), u"abcd…"_s);
    }

    // A thread row's corner (CodeThreadRow): how long ago, short, in each UI language.
    void shortAges_data()
    {
        QTest::addColumn<qint64>("agoSeconds");
        QTest::addColumn<int>("locale");
        QTest::addColumn<QString>("expected");
        const int en = int(dates::UiLocale::English), pl = int(dates::UiLocale::Polish), de = int(dates::UiLocale::German);
        QTest::newRow("seconds") << qint64(30) << en << u"now"_s;
        QTest::newRow("seconds pl") << qint64(30) << pl << u"teraz"_s;
        QTest::newRow("seconds de") << qint64(30) << de << u"jetzt"_s;
        QTest::newRow("the future") << qint64(-600) << en << u"now"_s;
        QTest::newRow("minutes") << qint64(5 * 60 + 59) << en << u"5 min"_s;
        QTest::newRow("minutes de") << qint64(59 * 60) << de << u"59 Min."_s;
        QTest::newRow("hours") << qint64(3 * 3600 + 10) << en << u"3 h"_s;
        QTest::newRow("hours pl") << qint64(23 * 3600) << pl << u"23 godz."_s;
        QTest::newRow("hours de") << qint64(2 * 3600) << de << u"2 Std."_s;
        QTest::newRow("a day") << qint64(25 * 3600) << en << u"1 d"_s;
        QTest::newRow("a day pl") << qint64(25 * 3600) << pl << u"1 dzień"_s;
        QTest::newRow("days pl") << qint64(6 * 86400) << pl << u"6 dni"_s;
        QTest::newRow("days de") << qint64(3 * 86400) << de << u"3 T."_s;
        // (now: 2026-12-04 12:00 — a week back is 27 November, this year.)
        QTest::newRow("a week") << qint64(7 * 86400) << en << u"Nov 27"_s;
        QTest::newRow("a week pl") << qint64(7 * 86400) << pl << u"27 lis"_s;
        QTest::newRow("a week de") << qint64(7 * 86400) << de << u"27. Nov."_s;
        QTest::newRow("last year") << qint64(340 * 86400) << en << u"Dec 29, 2025"_s;
        QTest::newRow("last year pl") << qint64(340 * 86400) << pl << u"29 gru 2025"_s;
    }
    void shortAges()
    {
        QFETCH(qint64, agoSeconds);
        QFETCH(int, locale);
        QFETCH(QString, expected);
        const QDateTime now(QDate(2026, 12, 4), QTime(12, 0));
        QCOMPARE(shortAge(now.addSecs(-agoSeconds).toMSecsSinceEpoch(), now, dates::UiLocale(locale)), expected);
        QCOMPARE(shortAge(0, now, dates::UiLocale(locale)), QString());
    }

    // Linked references and tag pages split a path link too, its parts coloured by the index as
    // seen from the referencing note (page and folder: link colour; nothing: unresolved).
    void pathPartsInReferences_data()
    {
        QTest::addColumn<QString>("markdown");
        QTest::addColumn<QString>("from");
        QTest::addColumn<QString>("part"); // the part: anchor expected, with its colour
        const QString link = u"<a href=\"part:1:%1\" style=\"color:#2c6aa3;text-decoration:none\">%2</a>"_s;
        const QString missing = u"<a href=\"part:1:%1\" style=\"color:#7a5ea3;text-decoration:none\">%2</a>"_s;
        QTest::newRow("a Polish folder") << u"[[Zażółć/Gęślą]]"_s << u"Notatka.md"_s
                                         << link.arg(u"Za%C5%BC%C3%B3%C5%82%C4%87%2FG%C4%99%C5%9Bl%C4%85"_s,
                                                     u"Zażółć"_s);
        QTest::newRow("an alias") << u"[[Firma/Nowy]]"_s << u"Notatka.md"_s << link.arg(u"Firma%2FNowy"_s, u"Firma"_s);
        QTest::newRow("relative") << u"[[Dział/Nowy]]"_s << u"Klienci/N.md"_s
                                  << link.arg(u"Dzia%C5%82%2FNowy"_s, u"Dział"_s);
        QTest::newRow("nothing there") << u"[[Nowa/Strona]]"_s << u"Notatka.md"_s
                                       << missing.arg(u"Nowa%2FStrona"_s, u"Nowa"_s);
    }
    void pathPartsInReferences()
    {
        QFETCH(QString, markdown);
        QFETCH(QString, from);
        QFETCH(QString, part);
        VaultIndex index;
        index.update(u"Zażółć/Gęślą.md"_s, u"- jaźń\n"_s);
        index.update(u"Spółki/ACME.md"_s, u"---\naliases: [Firma]\n---\n- acme\n"_s);
        index.update(u"Klienci/Dział/Stary.md"_s, u"- stary\n"_s);
        index.update(u"Klienci/N.md"_s, u"- n\n"_s);
        const markdown::RenderContext ctx =
                renderContext(&index, from, QDate(2026, 10, 14), dates::UiLocale::Polish, markdown::Palette());
        const QString html = markdown::InlineRenderer(ctx).render(markdown);
        QVERIFY2(html.contains(part), qPrintable(html));
        // Without an index: one link as before.
        const QString single = markdown::InlineRenderer(renderContext(nullptr, from, QDate(2026, 10, 14),
                                                                      dates::UiLocale::Polish, markdown::Palette()))
                                       .render(markdown);
        QVERIFY2(!single.contains(u"part:"_s), qPrintable(single));
    }
};

QTEST_GUILESS_MAIN(TestContentUtil)
#include "tst_content_util.moc"
