// Vim's patterns (src/core/vim/pattern.h): what `/` `?` `:s` `:g` find — Vim's "magic" syntax,
// matched by a Pike VM in time linear in the line, so a pattern from anywhere never hangs the
// editor; the groups `:s` puts back; what is refused.
#include "vim/pattern.h"

#include <QElapsedTimer>
#include <QTest>

using namespace Qt::StringLiterals;
using brulion::vim::Pattern;

class TestVimPattern : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void find_data()
    {
        QTest::addColumn<QString>("pattern");
        QTest::addColumn<QString>("text");
        QTest::addColumn<int>("from");
        QTest::addColumn<int>("start"); // -1: no match
        QTest::addColumn<int>("end");

        QTest::newRow("plain") << u"żółw"_s << u"Mały żółw je"_s << 0 << 5 << 9;
        QTest::newRow("from after") << u"a"_s << u"abca"_s << 1 << 3 << 4;
        QTest::newRow("none") << u"x"_s << u"abc"_s << 0 << -1 << -1;
        QTest::newRow("dot") << u"ż.w"_s << u"żółw żaw"_s << 0 << 5 << 8;
        QTest::newRow("star greedy") << u"ab*"_s << u"abbbc"_s << 0 << 0 << 4;
        QTest::newRow("star none") << u"ab*"_s << u"ac"_s << 0 << 0 << 1;
        QTest::newRow("plus") << u"b\\+"_s << u"abbbc"_s << 0 << 1 << 4;
        QTest::newRow("plus needs one") << u"x\\+"_s << u"abc"_s << 0 << -1 << -1;
        QTest::newRow("optional =") << u"colou\\=r"_s << u"color"_s << 0 << 0 << 5;
        QTest::newRow("optional ?") << u"colou\\?r"_s << u"colour"_s << 0 << 0 << 6;
        QTest::newRow("count exact") << u"a\\{3}"_s << u"aaaa"_s << 0 << 0 << 3;
        QTest::newRow("count range") << u"a\\{2,3}"_s << u"aaaaa"_s << 0 << 0 << 3;
        QTest::newRow("count at least") << u"a\\{2,}"_s << u"aaaaa"_s << 0 << 0 << 5;
        QTest::newRow("count at most") << u"ba\\{,2}"_s << u"baaa"_s << 0 << 0 << 3;
        QTest::newRow("count lazy") << u"a\\{-1,}"_s << u"aaaa"_s << 0 << 0 << 1;
        QTest::newRow("star lazy") << u"a.\\{-}c"_s << u"abcbc"_s << 0 << 0 << 3;
        QTest::newRow("bol") << u"^ab"_s << u"abab"_s << 1 << -1 << -1;
        QTest::newRow("bol at start") << u"^ab"_s << u"abab"_s << 0 << 0 << 2;
        QTest::newRow("eol") << u"ab$"_s << u"abab"_s << 0 << 2 << 4;
        QTest::newRow("caret inside is text") << u"a^b"_s << u"xa^b"_s << 0 << 1 << 4;
        QTest::newRow("dollar inside is text") << u"a$b"_s << u"a$b"_s << 0 << 0 << 3;
        QTest::newRow("class") << u"[żź]a"_s << u"za źa"_s << 0 << 3 << 5;
        QTest::newRow("class range") << u"[0-9]\\+"_s << u"rok 2026!"_s << 0 << 4 << 8;
        QTest::newRow("class negated") << u"[^ ]\\+"_s << u"  słowo "_s << 0 << 2 << 7;
        QTest::newRow("class bracket first") << u"[]a]\\+"_s << u"x]a]"_s << 0 << 1 << 4;
        QTest::newRow("class escaped") << u"[\\]x]"_s << u"a]"_s << 0 << 1 << 2;
        QTest::newRow("range from ]") << u"[]-a]"_s << u"x^"_s << 0 << 1 << 2;
        QTest::newRow("digit") << u"\\d\\+"_s << u"strona 42"_s << 0 << 7 << 9;
        QTest::newRow("not digit") << u"\\D\\+"_s << u"12ab3"_s << 0 << 2 << 4;
        QTest::newRow("space") << u"a\\sb"_s << u"a\tb"_s << 0 << 0 << 3;
        QTest::newRow("word chars") << u"\\w\\+"_s << u"--żółw_2--"_s << 0 << 2 << 8;
        QTest::newRow("not word") << u"\\W\\+"_s << u"ab, cd"_s << 0 << 2 << 4;
        QTest::newRow("word start") << u"\\<je"_s << u"jeże je"_s << 1 << 5 << 7;
        QTest::newRow("word end") << u"że\\>"_s << u"jeże może"_s << 0 << 2 << 4;
        QTest::newRow("whole word") << u"\\<je\\>"_s << u"jeże je"_s << 0 << 5 << 7;
        QTest::newRow("alternation") << u"kot\\|pies"_s << u"mam psa i kota"_s << 0 << 10 << 13;
        QTest::newRow("alternation first wins") << u"a\\|ab"_s << u"ab"_s << 0 << 0 << 1;
        QTest::newRow("group repeated") << u"\\(ab\\)\\+"_s << u"xababa"_s << 0 << 1 << 5;
        QTest::newRow("non-capturing group") << u"\\%(ab\\)\\{2}"_s << u"abab"_s << 0 << 0 << 4;
        QTest::newRow("\\v classes stay") << u"\\v[(]+"_s << u"a((b"_s << 0 << 1 << 3;
        QTest::newRow("\\v a class with ]") << u"\\v[]a]+x"_s << u"b]ax"_s << 0 << 1 << 4;
        QTest::newRow("\\V a negated class") << u"\\V\\[^a]"_s << u"ab"_s << 0 << 1 << 2; // (^ stays the class's)
        QTest::newRow("\\V a class by \\[") << u"\\V\\[ab]\\+"_s << u"xaab"_s << 0 << 1 << 4;
        QTest::newRow("\\M star literal") << u"\\Ma*"_s << u"aa a*"_s << 0 << 3 << 5;
        QTest::newRow("\\v Polish") << u"\\v(ż|ź)+"_s << u"aźżb"_s << 0 << 1 << 3;
        QTest::newRow("\\%[ all") << u"fu\\%[nc]"_s << u"x func"_s << 0 << 2 << 6;
        QTest::newRow("\\%[ part") << u"fu\\%[nc]x"_s << u"funx"_s << 0 << 0 << 4;
        QTest::newRow("\\@= ahead") << u"a\\(b\\)\\@="_s << u"ac ab"_s << 0 << 3 << 4;
        QTest::newRow("\\@! not ahead") << u"a\\(b\\)\\@!"_s << u"ab ac"_s << 0 << 3 << 4;
        QTest::newRow("\\@<= behind") << u"\\(x\\)\\@<=a"_s << u"ya xa"_s << 0 << 4 << 5;
        QTest::newRow("\\@<! not behind") << u"\\(x\\)\\@<!a"_s << u"xa ya"_s << 0 << 4 << 5;
        QTest::newRow("\\& both") << u"\\w*b\\&a\\w"_s << u"ac ab"_s << 0 << 3 << 5;
        QTest::newRow("\\@= at the end") << u"a\\($\\)\\@="_s << u"ab a"_s << 0 << 3 << 4;
        QTest::newRow("two lookarounds") << u"\\(a\\)\\@<=b\\(c\\)\\@="_s << u"bc abd abc"_s << 0 << 8 << 9;
        QTest::newRow("\\@<= Polish") << u"\\(ż\\)\\@<=ółw"_s << u"ółw żółw"_s << 0 << 5 << 8;
        QTest::newRow("\\{n\\}") << u"a\\{2\\}"_s << u"aaa"_s << 0 << 0 << 2;
        QTest::newRow("nine groups") << u"\\(a\\)\\(b\\)\\(c\\)\\(d\\)\\(e\\)\\(f\\)\\(g\\)\\(h\\)\\(i\\)"_s << u"xabcdefghi"_s << 0 << 1
                                     << 10;
        QTest::newRow("\\zs") << u"foo\\zsbar"_s << u"foobar"_s << 0 << 3 << 6;
        QTest::newRow("\\ze") << u"foo\\zebar"_s << u"xfoobar"_s << 0 << 1 << 4;
        QTest::newRow("\\zs in a repeat: the last") << u"\\(a\\zs\\)\\+b"_s << u"aaab"_s << 0 << 3 << 4;
        QTest::newRow("escaped dot") << u"a\\.b"_s << u"axb a.b"_s << 0 << 4 << 7;
        QTest::newRow("escaped star") << u"a\\*"_s << u"aa*"_s << 0 << 1 << 3;
        QTest::newRow("escaped bracket") << u"\\[x\\]"_s << u"a[x]"_s << 0 << 1 << 4;
        QTest::newRow("escaped backslash") << u"a\\\\b"_s << u"a\\b"_s << 0 << 0 << 3;
        QTest::newRow("slash") << u"a\\/b"_s << u"a/b"_s << 0 << 0 << 3;
        QTest::newRow("tab") << u"a\\tb"_s << u"a\tb"_s << 0 << 0 << 3;
        QTest::newRow("smartcase lower") << u"żółw"_s << u"ŻÓŁW"_s << 0 << 0 << 4;
        QTest::newRow("smartcase upper") << u"Żółw"_s << u"żółw Żółw"_s << 0 << 5 << 9;
        QTest::newRow("\\c ignores case") << u"\\cŻÓŁW"_s << u"żółw"_s << 0 << 0 << 4;
        QTest::newRow("\\C keeps case") << u"\\Cżółw"_s << u"ŻÓŁW żółw"_s << 0 << 5 << 9;
        QTest::newRow("escape not uppercase") << u"\\S\\+"_s << u"  Ab"_s << 0 << 2 << 4;
        QTest::newRow("\\u keeps its case") << u"\\c\\u"_s << u"aB"_s << 0 << 1 << 2;
        QTest::newRow("\\l keeps its case") << u"\\l"_s << u"Ab"_s << 0 << 1 << 2;
        QTest::newRow("a range ignores case") << u"\\c[A-Z]"_s << u"1b"_s << 0 << 1 << 2;
        QTest::newRow("[\\u] keeps its case") << u"\\c[\\u]"_s << u"aB"_s << 0 << 1 << 2;
        QTest::newRow("empty match") << u"x*"_s << u"abc"_s << 1 << 1 << 1;
        QTest::newRow("surrogate pair") << u"😀."_s << u"a😀b"_s << 0 << 1 << 4;
        QTest::newRow("lone high surrogate at the end") << u"."_s << (u"a"_s + QChar(0xD83D)) << 1 << 1 << 2;
        QTest::newRow("a class is no character") << u"[\\d]"_s << (QString(QChar(0)) + u"7"_s) << 0 << 1 << 2;
        QTest::newRow("word start after a letter beyond the BMP") << u"\\<x"_s << u"𝐀x x"_s << 0 << 4 << 5;
        QTest::newRow("word end not inside a word") << u"ż\\>"_s << u"żółw ż"_s << 0 << 5 << 6;
    }
    void find()
    {
        QFETCH(QString, pattern);
        QFETCH(QString, text);
        QFETCH(int, from);
        QFETCH(int, start);
        QFETCH(int, end);
        QString error;
        const std::optional<Pattern> p = Pattern::compile(pattern, &error);
        QVERIFY2(p, qPrintable(error));
        const std::optional<Pattern::Match> m = p->find(text, from);
        if (start < 0) {
            QVERIFY2(!m, qPrintable(u"%1..%2"_s.arg(m ? m->start : -1).arg(m ? m->end : -1)));
            return;
        }
        QVERIFY(m);
        QCOMPARE(m->start, start);
        QCOMPARE(m->end, end);
    }

    void findLast_data()
    {
        QTest::addColumn<QString>("pattern");
        QTest::addColumn<QString>("text");
        QTest::addColumn<int>("before");
        QTest::addColumn<int>("start");
        QTest::addColumn<int>("end");
        QTest::newRow("last before") << u"ab"_s << u"ab ab ab"_s << 6 << 3 << 5;
        QTest::newRow("one after another") << u"aa"_s << u"aaa"_s << 3 << 0 << 2; // (Vim's: not 1)
        QTest::newRow("none before") << u"b"_s << u"ab"_s << 1 << -1 << -1;
        QTest::newRow("from the end") << u"\\d\\+"_s << u"1 22 333"_s << 9 << 5 << 8;
        QTest::newRow("bol only at 0") << u"^a"_s << u"aaa"_s << 3 << 0 << 1;
    }
    void findLast()
    {
        QFETCH(QString, pattern);
        QFETCH(QString, text);
        QFETCH(int, before);
        QFETCH(int, start);
        QFETCH(int, end);
        const std::optional<Pattern> p = Pattern::compile(pattern);
        QVERIFY(p);
        const std::optional<Pattern::Match> m = p->findLast(text, before);
        if (start < 0) {
            QVERIFY(!m);
            return;
        }
        QVERIFY(m);
        QCOMPARE(m->start, start);
        QCOMPARE(m->end, end);
    }

    void findAfter_data()
    {
        QTest::addColumn<QString>("pattern");
        QTest::addColumn<QString>("text");
        QTest::addColumn<int>("after");
        QTest::addColumn<int>("start");
        QTest::addColumn<int>("end");
        QTest::newRow("past the match it is in") << u"\\d\\+"_s << u"ab 12 cd 345"_s << 3 << 9 << 12;
        QTest::newRow("the next one") << u"ab"_s << u"ab ab"_s << 0 << 3 << 5;
        QTest::newRow("one after another") << u"aa"_s << u"aaaa"_s << 0 << 2 << 4; // (Vim's: not 1)
        QTest::newRow("before the first") << u"b"_s << u"ab"_s << -1 << 1 << 2;
        QTest::newRow("none after") << u"a"_s << u"ab"_s << 0 << -1 << -1;
        QTest::newRow("an empty one at the end") << u"$"_s << u"abc"_s << 2 << 3 << 3;
        QTest::newRow("empty ones a character on") << u"x*"_s << u"abc"_s << 0 << 1 << 1;
    }
    void findAfter()
    {
        QFETCH(QString, pattern);
        QFETCH(QString, text);
        QFETCH(int, after);
        QFETCH(int, start);
        QFETCH(int, end);
        const std::optional<Pattern> p = Pattern::compile(pattern);
        QVERIFY(p);
        const std::optional<Pattern::Match> m = p->findAfter(text, after);
        if (start < 0) {
            QVERIFY(!m);
            return;
        }
        QVERIFY(m);
        QCOMPARE(m->start, start);
        QCOMPARE(m->end, end);
    }

    // The groups `:s` puts back: \0 (the whole match) to \9, an unmatched one empty.
    void groups()
    {
        const std::optional<Pattern> p = Pattern::compile(u"\\(\\w\\+\\) \\(\\w\\+\\)\\( !\\)\\="_s);
        QVERIFY(p);
        const QString text = u"> żółty ser"_s;
        const std::optional<Pattern::Match> m = p->find(text, 0);
        QVERIFY(m);
        QCOMPARE(m->text(text, 0), u"żółty ser"_s);
        QCOMPARE(m->text(text, 1), u"żółty"_s);
        QCOMPARE(m->text(text, 2), u"ser"_s);
        QCOMPARE(m->text(text, 3), QString());
        QCOMPARE(m->text(text, 9), QString());
        // A repeated group keeps its last round.
        const std::optional<Pattern> r = Pattern::compile(u"\\(\\d\\)\\+"_s);
        const std::optional<Pattern::Match> last = r->find(u"x123"_s, 0);
        QCOMPARE(last->text(u"x123"_s, 1), u"3"_s);
    }

    void refused_data()
    {
        QTest::addColumn<QString>("pattern");
        QTest::addColumn<QString>("error");
        QTest::newRow("unclosed group") << u"\\(ab"_s << u"\\( without \\)"_s;
        QTest::newRow("stray close") << u"ab\\)"_s << u"\\) without \\("_s;
        QTest::newRow("unclosed class") << u"[ab"_s << u"[ without ]"_s;
        QTest::newRow("bad count") << u"a\\{3,1}"_s << u"\\{3,1}"_s;
        QTest::newRow("count above 1000") << u"a\\{1001}"_s << u"\\{1001}"_s;
        QTest::newRow("ends in a backslash") << u"ab\\"_s << u"ends in \\"_s;
        QTest::newRow("class ends in a dash") << u"[a-"_s << u"[ without ]"_s;
        QTest::newRow("class ends in a backslash") << u"[\\"_s << u"[ without ]"_s;
        QTest::newRow("range backwards") << u"[z-a]"_s << u"goes back"_s;
        QTest::newRow("unclosed count") << u"a\\{3"_s << u"\\{ without }"_s;
        QTest::newRow("too many groups") << QString(u"\\(a\\)"_s).repeated(10) << u"more than 9 groups"_s;
        QTest::newRow("nothing to repeat") << u"\\+a"_s << u"nothing to repeat"_s;
        QTest::newRow("\\z of another letter") << u"a\\zxb"_s << u"not supported: \\zx"_s;
        QTest::newRow("\\zs repeated") << u"a\\zs*"_s << u"nothing to repeat"_s;
        QTest::newRow("unknown escape") << u"\\%d123"_s << u"not supported: \\%d"_s;
        QTest::newRow("a repeat of a repeat") << u"a\\+\\+"_s << u"a repeat of a repeat"_s;
        QTest::newRow("an unknown letter") << u"a\\qb"_s << u"not supported: \\q"_s;
        QTest::newRow("a line break") << u"a\\nb"_s << u"not supported: \\n"_s;
        QTest::newRow("\\_ items") << u"a\\_sb"_s << u"not supported: \\_"_s;
        QTest::newRow("\\@> atomic") << u"a\\(b\\)\\@>"_s << u"not supported: \\@>"_s;
        QTest::newRow("\\@ alone") << u"\\@=a"_s << u"nothing to repeat"_s;
        QTest::newRow("a look in a look") << u"a\\(b\\(c\\)\\@=\\)\\@="_s << u"not supported: a look inside a look"_s;
        QTest::newRow("\\%[ empty") << u"a\\%[]"_s << u"\\%[] is empty"_s;
        QTest::newRow("\\%[ without ]") << u"a\\%[bc"_s << u"\\%[ without ]"_s;
        QTest::newRow("\\v a class not closed") << u"\\va["_s << u"[ without ]"_s;
        QTest::newRow("too long") << QString(u"a"_s).repeated(1001) << u"longer than 1000"_s;
        QTest::newRow("too large") << u"\\(\\(a\\{255}\\)\\{255}\\)"_s << u"too large"_s;
    }
    void refused()
    {
        QFETCH(QString, pattern);
        QFETCH(QString, error);
        QString why;
        QVERIFY(!Pattern::compile(pattern, &why));
        QVERIFY2(why.contains(error), qPrintable(why));
    }

    // A pattern from anywhere never hangs the editor: what makes backtracking engines take
    // exponential time takes the Pike VM a time linear in the line.
    void hostilePatternsAreLinear_data()
    {
        QTest::addColumn<QString>("pattern");
        QTest::newRow("nested stars") << u"\\(a*\\)*b"_s;
        QTest::newRow("alternation overlap") << u"\\(a\\|aa\\)*b"_s;
        QTest::newRow("counted nested") << u"\\(a\\{1,10}\\)\\{1,10}b"_s;
        QTest::newRow("a lookahead at every place") << u"\\(a*b\\)\\@=a"_s;
        QTest::newRow("a lookbehind at every place") << u"\\(a*b\\)\\@<=a"_s;
        QTest::newRow("\\& at every place") << u"a*b\\&a"_s;
    }
    void hostilePatternsAreLinear()
    {
        QFETCH(QString, pattern);
        const std::optional<Pattern> p = Pattern::compile(pattern);
        QVERIFY(p);
        const QString text = QString(u"a"_s).repeated(20000);
        QElapsedTimer timer;
        timer.start();
        QVERIFY(!p->find(text, 0));
        QVERIFY2(timer.elapsed() < 2000 * BRULION_TEST_SLOWDOWN, qPrintable(QString::number(timer.elapsed())));
    }
};

QTEST_GUILESS_MAIN(TestVimPattern)
#include "tst_vim_pattern.moc"
