// BlockDocument: lossless round trip, block entries and every editing operation (including the
// row changes reported for the UI model).
#include "markdown/blockdocument.h"
#include "markdown/frontmatter.h"
#include "markdown/parse.h"

#include "testtiming.h"

#include <QHash>
#include <QPoint>
#include <QRegularExpression>
#include <QTest>

using namespace brulion;
using namespace brulion::markdown;
using namespace Qt::StringLiterals;

namespace {

const QDate Today(2026, 10, 14);

using Type = BlockChange::Type;

QString describe(const QList<BlockChange> &changes)
{
    QStringList out;
    for (const BlockChange &c : changes) {
        switch (c.type) {
        case Type::Removed: out.append(u"removed %1+%2"_s.arg(c.first).arg(c.count)); break;
        case Type::Inserted: out.append(u"inserted %1+%2"_s.arg(c.first).arg(c.count)); break;
        case Type::Changed: out.append(u"changed %1+%2"_s.arg(c.first).arg(c.count)); break;
        case Type::Moved: out.append(u"moved %1+%2->%3"_s.arg(c.first).arg(c.count).arg(c.destination)); break;
        }
    }
    return out.join(u", ");
}

QString kindName(BlockKind k)
{
    switch (k) {
    case BlockKind::ListItem: return u"li"_s;
    case BlockKind::Paragraph: return u"p"_s;
    case BlockKind::Heading: return u"h"_s;
    case BlockKind::Code: return u"code"_s;
    case BlockKind::Table: return u"table"_s;
    case BlockKind::Quote: return u"quote"_s;
    case BlockKind::Callout: return u"callout"_s;
    case BlockKind::Rule: return u"hr"_s;
    case BlockKind::Html: return u"html"_s;
    case BlockKind::Frontmatter: return u"fm"_s;
    }
    return {};
}

/// "kind:depth:prefix|body" per block (prefix/body with visible tabs and line breaks).
QStringList entries(const BlockDocument &doc)
{
    QStringList out;
    for (int i = 0; i < doc.count(); ++i) {
        const BlockEntry &e = doc.at(i);
        QString prefix = e.prefix;
        QString body = e.body;
        prefix.replace(u'\t', u"→"_s);
        body.replace(u'\n', u"⏎"_s).replace(u'\t', u"→"_s);
        out.append(kindName(e.kind) + u':' + QString::number(e.depth) + u':' + prefix + u'|' + body);
    }
    return out;
}

QList<quint64> uids(const BlockDocument &doc)
{
    QList<quint64> out;
    for (int i = 0; i < doc.count(); ++i)
        out.append(doc.at(i).uid);
    return out;
}

/// Replays `changes` on the old uid list (new rows take their uids from `after`) and checks
/// that the result is the new uid list — i.e. the row changes describe the edit exactly.
bool changesReplay(const QList<quint64> &before, const QList<quint64> &after, const QList<BlockChange> &changes,
                   QString *why)
{
    QList<quint64> rows = before;
    for (const BlockChange &c : changes) {
        switch (c.type) {
        case Type::Removed:
            if (c.first < 0 || c.count <= 0 || c.first + c.count > rows.size()) {
                *why = u"bad removal"_s;
                return false;
            }
            rows.remove(c.first, c.count);
            break;
        case Type::Moved: {
            if (c.first < 0 || c.count <= 0 || c.first + c.count > rows.size() || c.destination < 0
                || (c.destination >= c.first && c.destination <= c.first + c.count)) {
                *why = u"bad move"_s;
                return false;
            }
            const QList<quint64> part = rows.mid(c.first, c.count);
            rows.remove(c.first, c.count);
            const int dest = c.destination > c.first ? c.destination - c.count : c.destination;
            for (int k = 0; k < part.size(); ++k)
                rows.insert(dest + k, part[k]);
            break;
        }
        case Type::Inserted:
            if (c.first < 0 || c.count <= 0 || c.first > rows.size() || c.first + c.count > after.size()) {
                *why = u"bad insertion"_s;
                return false;
            }
            for (int k = 0; k < c.count; ++k)
                rows.insert(c.first + k, after[c.first + k]);
            break;
        case Type::Changed:
            if (c.first < 0 || c.count <= 0 || c.first + c.count > after.size()) {
                *why = u"bad change range"_s;
                return false;
            }
            break;
        }
    }
    if (rows != after) {
        *why = u"replayed rows differ"_s;
        return false;
    }
    return true;
}

/// The first difference between two documents, empty when there is none: their text, every field
/// of every block (uids only with `uids`: two documents read from text never share one), and what
/// the same edit of each block does (it reads the parse results the entries do not show:
/// continuation indentation, list marker columns, open display formulas).
QString difference(const BlockDocument &a, const BlockDocument &b, bool edits = true, bool uids = false)
{
    if (a.toString() != b.toString())
        return u"text: "_s + a.toString() + u" | "_s + b.toString();
    if (a.count() != b.count())
        return u"count %1 != %2"_s.arg(a.count()).arg(b.count());
    for (int i = 0; i < a.count(); ++i) {
        const BlockEntry &x = a.at(i);
        const BlockEntry &y = b.at(i);
        if ((uids && x.uid != y.uid) || x.kind != y.kind || x.prefix != y.prefix || x.body != y.body
            || x.depth != y.depth || x.parent != y.parent || x.headingLevel != y.headingLevel || x.lang != y.lang
            || x.taskStatus != y.taskStatus || x.blockId != y.blockId || x.trailing != y.trailing || x.line != y.line
            || a.hasChildren(i) != b.hasChildren(i) || a.blockSource(i) != b.blockSource(i))
            return u"block %1: "_s.arg(i) + entries(a).value(i) + u" | "_s + entries(b).value(i);
    }
    if (!edits)
        return {};
    for (int i = 0; i < a.count(); ++i) {
        BlockDocument ea = a;
        BlockDocument eb = b;
        ea.setBody(i, a.at(i).body + u"\nciąg dalszy"_s);
        eb.setBody(i, b.at(i).body + u"\nciąg dalszy"_s);
        if (const QString d = difference(ea, eb, false); !d.isEmpty())
            return u"after editing block %1: "_s.arg(i) + d;
    }
    return {};
}

/// Fixtures for the round trip (ported from the archive's markdown tests plus edge cases).
QStringList fixtures()
{
    return {
            QString(),
            u"\n"_s,
            u"\n\n"_s,
            u"   \r\n\t"_s,
            u"a"_s,
            u"a\n"_s,
            u"\uFEFF# Tytuł z BOM\n\nTreść"_s,
            u"---\ntitle: Tydzień 42\ntags: [projekt, \"Dom/Remont\"]\n---\ntype:: plan\nstatus:: [[W toku]]\n\n# Remont łazienki #dom\n\nPlan prac. ^plan\n"_s,
            u"- a\n  - b\n    - c\n  - d\n- e"_s,
            u"- a\n\t- b\n\t\t- c\n- d\n"_s,
            u"- a\n  - b\n\t- c\n - d"_s,
            u"1. a\n2. b\n   1) c\n+ d\n* e\n"_s,
            u"- a\n  more a\n  - b\nlazy b\n  back in a\n- c"_s,
            u"- a\n\n  para\n\n- b\n\n\ntext"_s,
            u"- a\n# H\n- b\n```\ncode\n```\n- c\n> q"_s,
            u"- item\n  ```js\n  - [ ] not a task\n\n  ```\n  after\n- next"_s,
            u"- ```\n  - x\n  ```\n- y"_s,
            u"- - -\n* * *\n- x"_s,
            u"# One\n## Two ##\nSetext\n===\nAlso\n---\n#nottag"_s,
            u"```Calc\nx = 1\n```\n~~~query {.x}\ntype:tasks\n~~~\n```\nopen\n\n"_s,
            u"````md\n```\ninner\n```\n````\n"_s,
            u"| a | b |\n|---|:-:|\n| 1 | 2 |\nafter"_s,
            u"> [!todo]- Zakupy\n> - [ ] mleko\n>   - [ ] chleb\n> \n> > [!note] inner\n> > text\n\nafter"_s,
            u"<div>\n[[x]]\n</div>\n\n<!-- c\n\nstill -->\ntext\n\n<span>inline</span> text"_s,
            u"a\n\n%%\n- [ ] hidden\n%%\n\nb"_s,
            u"%% komentarz na początku %%\n\nAkapit"_s,
            u"| a | b |\n|---|---|\n| 1 | 2 |\n^tbl\n\n```\nx\n```\n\n^code1\n\n- item\n\n^para"_s,
            u"- [ ] Kupić płytki 📅 2026-10-16 ⏫ #zakupy\r\n  - [x] Zmierzyć ✅ 2026-10-13\r\n- TODO [#B] Zadzwonić\r\n  SCHEDULED: <2026-10-15 Thu 09:00 .+1w>\r\n"_s,
            u"line with trailing spaces   \n\t\n  \nnext\n  "_s,
            u"mixed\r\nendings\nhere\r\n"_s,
            u"old\rmac\rendings"_s,
            u"- DONE Zrobione\n  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 10:00]\n  :END:\n  DEADLINE: <2026-10-20 Tue>\n"_s,
            u"Wstęp\n\n> Cytat #ważne\n> - [ ] zadanie\n>   - [x] pod\n> ~~~\n> kod\n> ~~~\n\nPo"_s,
            u"tags:: [[Książki]], fantastyka\nautor:: [[Lem]]\n\n- Solaris\n"_s,
            u"\n\n\n- zaczyna się od pustych linii\n"_s,
            u"10. dziesięć\n11. jedenaście\n"_s,
            u"- \n-\n- [ ] \n"_s,
            u"$$\nf(x) = a\n + b\n - c\n$$\n\n- Wzór:\n  $$\n  a\n  + b\n  $$\n- dalej\n"_s,
    };
}

/// More documents for undo / redo: Polish text and emoji, recurring tasks, a leading `---` rule and
/// an open `$$` formula as loaded (never normalised), callouts, ordered lists, page properties that
/// an edit before them turns into a paragraph.
QStringList deltaFixtures()
{
    return {
            u"- Zażółć gęślą jaźń 😀👍🏽\n\t- dziecko ✅\n- [ ] Kupić żółty ser 📅 2026-10-30\n"_s,
            u"- [ ] Podlać kwiaty 🔁 co tydzień 📅 2026-10-30\n\t- notatka\n- [ ] Kupić żółty ser 📅 2026-10-30\n"_s,
            u"---\nAkapit pod kreską\n\nDrugi akapit\n"_s,
            u"- Wzór:\n  $$\n  a\n- b\n- $$\n- c\n"_s,
            u"> [!note] Notatka ąę\n> - a\n\n- b\n\t- c\n"_s,
            u"1. jeden\n2. dwa\n   1) trzy\n   2) cztery\n3. pięć\n"_s,
            u"- przed\n\nklucz:: wartość\nstatus:: szkic\n\n- po\n"_s,
            u"---\ntytuł: Łódź\n---\nklucz:: wartość\n\n# Nagłówek\n\n- [x] Zrobione ✅ 2026-10-29 ^id1\n"_s,
    };
}

/// The editing operations an undo step can hold, on block `i` (-1 for an empty document).
QList<std::pair<QString, std::function<EditResult(BlockDocument &, int)>>> deltaOperations()
{
    const auto last = [](const BlockDocument &d, int i) { return std::min(i + 1, d.count() - 1); };
    return {
            {u"setBody"_s, [](BlockDocument &d, int i) { return d.setBody(i, u"Zażółć gęślą jaźń 😀\nnowa linia"_s); }},
            {u"typed"_s,
             [](BlockDocument &d, int i) { return i < 0 ? EditResult() : d.setBody(i, d.at(i).body + u"ż"_s); }},
            {u"rule"_s, [](BlockDocument &d, int i) { return d.setBody(i, u"---"_s); }},
            {u"formula"_s, [](BlockDocument &d, int i) { return d.setBody(i, u"$$"_s); }},
            {u"split at 0"_s, [](BlockDocument &d, int i) { return d.split(i, 0); }},
            {u"split middle"_s,
             [](BlockDocument &d, int i) { return i < 0 ? EditResult() : d.split(i, int(d.at(i).body.size() / 2)); }},
            {u"split at end"_s,
             [](BlockDocument &d, int i) { return i < 0 ? EditResult() : d.split(i, int(d.at(i).body.size())); }},
            {u"merge"_s, [](BlockDocument &d, int i) { return d.mergeWithPrevious(i); }},
            {u"remove"_s, [](BlockDocument &d, int i) { return d.remove(i, true); }},
            {u"remove one"_s, [](BlockDocument &d, int i) { return d.remove(i, false); }},
            {u"indent"_s, [](BlockDocument &d, int i) { return d.indent(i); }},
            {u"outdent"_s, [](BlockDocument &d, int i) { return d.outdent(i); }},
            {u"up"_s, [](BlockDocument &d, int i) { return d.moveUp(i); }},
            {u"down"_s, [](BlockDocument &d, int i) { return d.moveDown(i); }},
            {u"toggle task"_s, [](BlockDocument &d, int i) { return d.toggleTask(i, Today); }},
            {u"done"_s, [](BlockDocument &d, int i) { return d.setTaskStatus(i, TaskStatus::Done, Today); }},
            {u"block id"_s, [](BlockDocument &d, int i) { return d.ensureBlockId(i).edit; }},
            {u"to list"_s, [](BlockDocument &d, int i) { return d.convertToList(i); }},
            {u"to paragraph"_s, [](BlockDocument &d, int i) { return d.convertToParagraph(i); }},
            {u"remove range"_s, [last](BlockDocument &d, int i) { return d.removeRange(i, last(d, i)); }},
            {u"indent range"_s, [last](BlockDocument &d, int i) { return d.indentRange(i, last(d, i)); }},
            {u"outdent range"_s, [last](BlockDocument &d, int i) { return d.outdentRange(i, last(d, i)); }},
            {u"range up"_s, [last](BlockDocument &d, int i) { return d.moveRangeUp(i, last(d, i)); }},
            {u"range down"_s, [last](BlockDocument &d, int i) { return d.moveRangeDown(i, last(d, i)); }},
            {u"insert item"_s,
             [](BlockDocument &d, int i) { return d.insertAfter(i, u"wstawiony ą"_s, i < 0 ? 0 : d.at(i).depth + 1); }},
            {u"insert paragraph"_s, [](BlockDocument &d, int i) { return d.insertAfter(i, u"akapit ę"_s, 0, false); }},
            {u"insert at start"_s, [](BlockDocument &d, int) { return d.insertAfter(-1, u"pierwszy ł"_s, 0); }},
    };
}

/// BlockDocument::Locator over `content` and its parseNote() against BlockDocument(content): the same
/// block — kind, prefix, body, heading level, language, task status, id, first line, blank lines
/// after — for every line (and none where indexAtLine() has none). "" or what differed.
QString locatorDifference(const QString &content)
{
    const BlockDocument doc(content);
    const ParsedNote note = parseNote(u"Notatki/Strona.md"_s, content);
    const BlockDocument::Locator blocks(content, note);
    const int lines = int(content.count(u'\n') + content.count(u'\r')) + 3;
    for (int line = -1; line < lines; ++line) {
        const int i = doc.indexAtLine(line);
        const std::optional<BlockEntry> found = blocks.entryAtLine(line);
        const QString where = u"line %1 of %2: "_s.arg(line).arg(content.left(120));
        if ((i >= 0) != found.has_value())
            return where + u"block %1, the locator %2"_s.arg(i).arg(found ? u"found one"_s : u"none"_s);
        if (i < 0)
            continue;
        const BlockEntry &want = doc.at(i);
        const BlockEntry &got = *found;
        if (got.kind != want.kind || got.prefix != want.prefix || got.body != want.body
            || got.headingLevel != want.headingLevel || got.lang != want.lang || got.taskStatus != want.taskStatus
            || got.blockId != want.blockId || got.line != want.line || got.trailing != want.trailing)
            return where
                   + u"%1 %2|%3 (line %4) instead of %5 %6|%7 (line %8)"_s.arg(kindName(got.kind), got.prefix, got.body)
                             .arg(got.line)
                             .arg(kindName(want.kind), want.prefix, want.body)
                             .arg(want.line);
    }
    return {};
}

/// Text, blocks (with their uids) and empty paragraphs of `doc` equal to `want`; the parse of every
/// block too when `edits` (see difference()).
QString versionDifference(const BlockDocument &doc, const BlockDocument &want, bool edits = false)
{
    if (const QString d = difference(doc, want, edits, true); !d.isEmpty())
        return d;
    if (doc.blankBlocks() != want.blankBlocks())
        return u"empty paragraphs differ"_s;
    return {};
}

} // namespace

class TestBlockDocument : public QObject {
    Q_OBJECT

    // typingMatchesTheLongWay(): edits of a body in all its rows, and those that met the shortcut.
    int m_typed = 0;
    int m_shortWays = 0;

private Q_SLOTS:
    // --- round trip ------------------------------------------------------------------------------

    void roundTrip_data()
    {
        QTest::addColumn<QString>("content");
        int k = 0;
        for (const QString &f : fixtures()) {
            QTest::newRow(qPrintable(u"fixture %1"_s.arg(k))) << f;
            QString crlf = f;
            crlf.replace(u"\r\n"_s, u"\n"_s).replace(u"\n"_s, u"\r\n"_s);
            QTest::newRow(qPrintable(u"fixture %1 crlf"_s.arg(k))) << crlf;
            if (f.endsWith(u'\n'))
                QTest::newRow(qPrintable(u"fixture %1 no final newline"_s.arg(k))) << f.chopped(1);
            ++k;
        }
    }

    void roundTrip()
    {
        QFETCH(QString, content);
        const BlockDocument doc(content);
        QCOMPARE(doc.toString(), content);
        QString joined;
        for (int i = 0; i < doc.count(); ++i)
            joined += doc.blockSource(i);
        QVERIFY(joined.size() <= content.size());
    }

    void roundTripFuzz()
    {
        const QStringList pieces{
                u"- "_s,    u"  "_s,      u"\t"_s,   u"[ ]"_s,  u"[x]"_s,     u"#"_s,      u"##"_s,
                u">"_s,     u"[!note]"_s, u"```"_s,  u"~~~"_s,  u"|"_s,       u"---"_s,    u"%%"_s,
                u"`"_s,     u"[["_s,      u"]]"_s,   u"^id"_s,  u"::"_s,      u"TODO "_s,  u"📅 2026-10-15"_s,
                u"<div>"_s, u"\n"_s,      u"\n"_s,   u"\r\n"_s, u"zażółć"_s,  u"x"_s,      u" "_s,
                u"1. "_s,   u"2) "_s,     u"<!--"_s, u"-->"_s,  u"key:: v"_s, u"\uFEFF"_s, u"\r"_s};
        quint32 seed = 1234;
        const auto rnd = [&](quint32 n) {
            seed = (seed * 1103515245u + 12345u) % 2147483648u;
            return seed % n;
        };
        for (int k = 0; k < 500; ++k) {
            QString s;
            const quint32 len = 1 + rnd(80);
            for (quint32 i = 0; i < len; ++i)
                s += pieces[rnd(quint32(pieces.size()))];
            const BlockDocument doc(s);
            QCOMPARE(doc.toString(), s);
        }
    }

    // --- one block found by line (BlockDocument::Locator: the linked references) ------------------

    void locatorMatchesTheDocument_data()
    {
        QTest::addColumn<QString>("content");
        int k = 0;
        QStringList all = fixtures();
        all.append(deltaFixtures());
        all.append({
                u"- [[Strona]] w wierszu\n\t- dziecko z [[Strona]]\n\t\t- wnuk ✅\n- [ ] zadanie [[Strona]] ^blok1\n"_s,
                u"---\naliases: [Łódź]\n---\n\n- po frontmatter i pustej linii\n"_s,
                u"\n---\ntytuł: nie frontmatter\n---\n- dalej\n"_s,
                u"klucz:: wartość\ndrugi:: też\n\nklucz2:: już nie właściwość strony\n- lista\n"_s,
                u"Akapit\nw dwóch liniach\n- lista po akapicie\n  ciąg dalszy\n\n    wcięty kod?\n"_s,
                u"    wcięty kod na początku\n\n- a\n"_s,
                u"* gwiazdka\n  + plus w środku\n    1. numer\n       - minus głęboko\n"_s,
                u"> - [ ] zadanie w cytacie [[Strona]]\n> zwykły tekst\n\n- poza cytatem\n"_s,
        });
        for (const QString &f : std::as_const(all)) {
            QTest::newRow(qPrintable(u"fixture %1"_s.arg(k))) << f;
            QString crlf = f;
            crlf.replace(u"\r\n"_s, u"\n"_s).replace(u"\n"_s, u"\r\n"_s);
            QTest::newRow(qPrintable(u"fixture %1 crlf"_s.arg(k))) << crlf;
            QTest::newRow(qPrintable(u"fixture %1 bom"_s.arg(k))) << QString(QChar::ByteOrderMark) + f;
            if (f.endsWith(u'\n'))
                QTest::newRow(qPrintable(u"fixture %1 no final newline"_s.arg(k))) << f.chopped(1);
            ++k;
        }
    }

    void locatorMatchesTheDocument()
    {
        QFETCH(QString, content);
        const QString d = locatorDifference(content);
        QVERIFY2(d.isEmpty(), qPrintable(d));
    }

    void locatorMatchesTheDocumentFuzz()
    {
        const QStringList pieces{
                u"- "_s,      u"  "_s,     u"\t"_s,  u"[ ]"_s,   u"[x]"_s,           u"#"_s,     u"##"_s,   u">"_s,
                u"[!note]"_s, u"```"_s,    u"~~~"_s, u"|"_s,     u"---"_s,           u"%%"_s,    u"`"_s,    u"[["_s,
                u"]]"_s,      u"^id"_s,    u"::"_s,  u"TODO "_s, u"📅 2026-10-15"_s, u"<div>"_s, u"\n"_s,   u"\n"_s,
                u"\r\n"_s,    u"zażółć"_s, u"x"_s,   u" "_s,     u"1. "_s,           u"2) "_s,   u"<!--"_s, u"-->"_s,
                u"key:: v"_s, u"\uFEFF"_s, u"\r"_s,  u"$$"_s};
        quint32 seed = 4321;
        const auto rnd = [&](quint32 n) {
            seed = (seed * 1103515245u + 12345u) % 2147483648u;
            return seed % n;
        };
        for (int k = 0; k < 800; ++k) {
            QString s;
            const quint32 len = 1 + rnd(90);
            for (quint32 i = 0; i < len; ++i)
                s += pieces[rnd(quint32(pieces.size()))];
            const QString d = locatorDifference(s);
            QVERIFY2(d.isEmpty(), qPrintable(d));
        }
    }

    void operationsFuzz()
    {
        // Random operations never crash, keep the text parseable, and their row changes replay.
        const QStringList docs = fixtures();
        quint32 seed = 99;
        const auto rnd = [&](quint32 n) {
            seed = (seed * 1103515245u + 12345u) % 2147483648u;
            return n ? seed % n : 0;
        };
        for (int round = 0; round < 400; ++round) {
            BlockDocument doc(docs[rnd(quint32(docs.size()))]);
            for (int step = 0; step < 6; ++step) {
                const QList<quint64> before = uids(doc);
                const BlockDocument prior = doc;
                const int n = doc.count();
                const int i = n ? int(rnd(quint32(n))) : -1;
                EditResult r;
                const int j = n ? int(rnd(quint32(n))) : -1;
                switch (rnd(19)) {
                case 0: r = doc.setBody(i, u"nowy **tekst** #tag\ndruga linia"_s); break;
                case 1: r = doc.split(i, int(rnd(20))); break;
                case 2: r = doc.insertAfter(i, u"wstawiony"_s, int(rnd(3))); break;
                case 3: r = doc.mergeWithPrevious(i); break;
                case 4: r = doc.remove(i, rnd(2) == 0); break;
                case 5: r = doc.indent(i); break;
                case 6: r = doc.outdent(i); break;
                case 7: r = doc.moveUp(i); break;
                case 8: r = doc.moveDown(i); break;
                case 9: r = doc.toggleTask(i, Today); break;
                case 10: r = doc.ensureBlockId(i).edit; break;
                case 11: r = doc.convertToList(i); break;
                case 12: r = doc.convertToParagraph(i); break;
                case 13: r = doc.removeRange(std::min(i, j), std::max(i, j)); break;
                case 14: r = doc.indentRange(std::min(i, j), std::max(i, j)); break;
                case 15: r = doc.outdentRange(std::min(i, j), std::max(i, j)); break;
                case 16: r = doc.moveRangeUp(std::min(i, j), std::max(i, j)); break;
                case 17: r = doc.moveRangeDown(std::min(i, j), std::max(i, j)); break;
                default: r = doc.insertAfter(i, u"akapit"_s, 0, false); break;
                }
                QString why;
                QVERIFY2(changesReplay(before, uids(doc), r.changes, &why),
                         qPrintable(why + u": "_s + describe(r.changes)));
                const QString text = doc.toString();
                const BlockDocument fresh(text);
                QCOMPARE(fresh.toString(), text);
                // Read again with the parse of the blocks before and after the edit (it comes from
                // the operations): the same document.
                QString d = difference(BlockDocument(text, &doc), fresh, false);
                QVERIFY2(d.isEmpty(), qPrintable(d));
                d = difference(BlockDocument(text, &prior), fresh, false);
                QVERIFY2(d.isEmpty(), qPrintable(d));
                for (int b = 0; b < doc.count(); ++b) {
                    const BlockEntry &e = doc.at(b);
                    QVERIFY(e.parent < b);
                    QVERIFY(e.parent < 0 || doc.at(e.parent).depth == e.depth - 1);
                }
                if (r.focus >= 0)
                    QVERIFY(r.focus < doc.count());
            }
        }
    }

    // --- reusing the parse of another document ------------------------------------------------------

    void reuse_data()
    {
        QTest::addColumn<QString>("before");
        QTest::addColumn<QString>("after");
        const QString fm = u"---\ntytuł: Zażółć\n---\n"_s;
        const QString rest = u"status:: szkic\n\n- [ ] zadanie ^z1\n"_s;
        // Frontmatter and page properties are only read at the top: the same text elsewhere is a
        // paragraph, a rule or a heading.
        QTest::newRow("frontmatter removed") << fm + rest << rest;
        QTest::newRow("frontmatter added") << rest << fm + rest;
        QTest::newRow("frontmatter moved down") << fm + rest << u"- przed\n\n"_s + fm + rest;
        QTest::newRow("page properties pushed down") << u"tags:: dom\n\n- a\n"_s << u"- nowy\n\ntags:: dom\n\n- a\n"_s;
        QTest::newRow("page properties moved up") << u"- nowy\n\ntags:: dom\n\n- a\n"_s << u"tags:: dom\n\n- a\n"_s;
        QTest::newRow("the same text at the top and below")
                << u"klucz:: wartość\n\n- a\n\nklucz:: wartość\n"_s << u"- a\n\nklucz:: wartość\n\nklucz:: wartość\n"_s;
        QTest::newRow("blank lines before the first block") << fm + rest << u"\n\n"_s + fm + rest;
        QTest::newRow("byte order mark") << u"\uFEFF"_s + fm + rest << fm + rest;
        QTest::newRow("display math") << u"- Wzór:\n  $$\n  a\n- b\n- $$\n- c $$ d\n"_s
                                      << u"- b\n- Wzór:\n  $$\n  a\n- $$\n- c $$ d\n- $$\n"_s;
        QTest::newRow("display math blocks") << u"$$\nf(x) = a\n+ b\n$$\n\n- Wzór:\n  $$\n  a\n  $$\n"_s
                                             << u"- Wzór:\n  $$\n  a\n  $$\n\n$$\nf(x) = a\n+ b\n$$\n"_s;
        QTest::newRow("code fences")
                << u"```calc\nx = 1 zł\n```\n\n- ```\n  - nie lista\n  ```\n- y\n"_s
                << u"- y\n- ```\n  - nie lista\n  ```\n\n```calc\nx = 1 zł\n```\n\n```query\ntype:tasks\n```\n"_s;
        QTest::newRow("tasks, ids and headings")
                << u"# Nagłówek ąę\n\n- [x] Zrobione ✅ 2026-10-14 ^id1\n- TODO Zadzwonić\n  SCHEDULED: <2026-10-15 Thu>\n## Dwa ##\n"_s
                << u"## Dwa ##\n- TODO Zadzwonić\n  SCHEDULED: <2026-10-15 Thu>\n\n# Nagłówek ąę\n\n- [x] Zrobione ✅ 2026-10-14 ^id1\n- [-] Anulowane\n"_s;
        QTest::newRow("nesting changes") << u"- a\n\t- b\n\t  ciąg\n\t\t- c\n- d\n"_s
                                         << u"- d\n\t\t- c\n\t- b\n\t  ciąg\n- a\n"_s;
        QTest::newRow("numbered lists") << u"1. jeden\n2. dwa\n   1) trzy\n"_s << u"2. dwa\n   1) trzy\n1. jeden\n"_s;
        QTest::newRow("callouts and quotes") << u"> [!note] Notatka\n> - a\n\n- b\n\t- c\n"_s
                                             << u"- b\n\t- c\n\n> [!note] Notatka\n> - a\n\n> cytat\n"_s;
        QTest::newRow("line endings") << u"- a\n- b\n  ciąg\n"_s << u"- a\r\n- b\r\n  ciąg\r\n"_s;
        QTest::newRow("comments") << u"%% komentarz %%\n\nAkapit\n"_s << u"Akapit\n\n%% komentarz %%\n"_s;
        QTest::newRow("to empty") << fm + rest << QString();
        QTest::newRow("from empty") << QString() << fm + rest;
        QTest::newRow("malformed") << u"- \n-\n- [ ] \n```\nniezamknięty"_s << u"-\n- \n```\nniezamknięty\n- [ ] "_s;
    }

    void reuse()
    {
        // A document built with the parse of another one (undo / redo re-read a page that is
        // mostly unchanged) is the document built from scratch: blocks with the same text whose
        // position changes the parse options (frontmatter, page properties) are parsed again.
        QFETCH(QString, before);
        QFETCH(QString, after);
        const BlockDocument fresh(after);
        const BlockDocument old(before);
        QString d = difference(BlockDocument(after, &old), fresh);
        QVERIFY2(d.isEmpty(), qPrintable(d));
        // Reusing itself.
        BlockDocument self(before);
        self.setContent(after, &self);
        BlockDocument freshSelf(before);
        freshSelf.setContent(after);
        d = difference(self, freshSelf);
        QVERIFY2(d.isEmpty(), qPrintable(d));
        // And back, from a document whose blocks came from the reuse.
        const BlockDocument reused(after, &old);
        d = difference(BlockDocument(before, &reused), BlockDocument(before));
        QVERIFY2(d.isEmpty(), qPrintable(d));
    }

    // --- versions and undo (deltas) ----------------------------------------------------------------

    void deltaRoundTrip_data()
    {
        QTest::addColumn<QString>("content");
        QTest::addColumn<bool>("blank"); // an empty paragraph first (Enter at the start of one)
        int k = 0;
        for (const QString &f : fixtures() + deltaFixtures()) {
            QStringList variants{f};
            QString crlf = f;
            crlf.replace(u"\r\n"_s, u"\n"_s).replace(u"\n"_s, u"\r\n"_s);
            if (crlf != f)
                variants.append(crlf);
            if (f.endsWith(u'\n'))
                variants.append(f.chopped(1));
            if (!f.startsWith(u'\uFEFF') && k % 3 == 0)
                variants.append(u"\uFEFF"_s + f);
            for (qsizetype v = 0; v < variants.size(); ++v) {
                QTest::newRow(qPrintable(u"fixture %1/%2"_s.arg(k).arg(v))) << variants[v] << false;
                QTest::newRow(qPrintable(u"fixture %1/%2 empty paragraph"_s.arg(k).arg(v))) << variants[v] << true;
            }
            ++k;
        }
    }

    void deltaRoundTrip()
    {
        // Every operation, on every block: the delta of the edit turns the document back into the
        // version before it and forward again exactly — text, empty paragraphs, uids, every entry
        // field — and its row changes replay.
        QFETCH(QString, content);
        QFETCH(bool, blank);
        BlockDocument base(content);
        if (blank) {
            int p = 0;
            while (p < base.count() && (base.at(p).kind != BlockKind::Paragraph || base.at(p).body.isEmpty()))
                ++p;
            if (p == base.count())
                QSKIP("no paragraph");
            base.split(p, 0);
            QVERIFY(!base.blankBlocks().isEmpty());
        }
        int checks = 0;
        for (const auto &[name, op] : deltaOperations()) {
            for (int i = base.isEmpty() ? -1 : 0; i < base.count(); ++i) {
                BlockDocument doc = base;
                const BlockDocument before = doc;
                const BlockDocument::Version v = doc.version();
                op(doc, i);
                const BlockDocument after = doc;
                const BlockDocument::Delta delta = doc.diffFrom(v);
                const QString where = u"%1 at %2: "_s.arg(name).arg(i);
                QCOMPARE(delta.isEmpty(), versionDifference(after, before).isEmpty());
                QString why;
                for (int round = 0; round < 2; ++round) {
                    bool ok = false;
                    EditResult r = doc.revert(delta, &ok);
                    QVERIFY2(ok, qPrintable(where + u"revert refused"_s));
                    QString d = versionDifference(doc, before, round == 1);
                    QVERIFY2(d.isEmpty(), qPrintable(where + u"revert: "_s + d));
                    QVERIFY2(changesReplay(uids(after), uids(doc), r.changes, &why),
                             qPrintable(where + why + u": "_s + describe(r.changes)));
                    QCOMPARE(r.focus, -1);
                    r = doc.reapply(delta, &ok);
                    QVERIFY2(ok, qPrintable(where + u"reapply refused"_s));
                    d = versionDifference(doc, after, round == 1);
                    QVERIFY2(d.isEmpty(), qPrintable(where + u"reapply: "_s + d));
                    QVERIFY2(changesReplay(uids(before), uids(doc), r.changes, &why),
                             qPrintable(where + why + u": "_s + describe(r.changes)));
                }
                ++checks;
            }
        }
        QVERIFY(checks > 0);
    }

    void deltaFuzz()
    {
        // Random edits recorded as deltas: undone all in reverse and redone all, the document is
        // each version again; two steps joined (composed) and all steps joined undo and redo as one.
        const QStringList docs = fixtures() + deltaFixtures();
        quint32 seed = 2026;
        const auto rnd = [&](quint32 n) {
            seed = (seed * 1103515245u + 12345u) % 2147483648u;
            return n ? seed % n : 0;
        };
        const auto check = [](const BlockDocument &doc, const BlockDocument &want, const char *what, int step) {
            const QString d = versionDifference(doc, want);
            if (!d.isEmpty())
                qWarning("%s of step %d: %s", what, step, qPrintable(d));
            return d.isEmpty();
        };
        for (int round = 0; round < 300; ++round) {
            BlockDocument doc(docs[rnd(quint32(docs.size()))]);
            QList<BlockDocument> states{doc};
            QList<BlockDocument::Delta> deltas;
            std::optional<BlockDocument::Delta> all = BlockDocument::Delta();
            const auto ops = deltaOperations();
            for (int step = 0; step < 6; ++step) {
                const BlockDocument::Version v = doc.version();
                const int i = doc.count() ? int(rnd(quint32(doc.count()))) : -1;
                ops[rnd(quint32(ops.size()))].second(doc, i);
                deltas.append(doc.diffFrom(v));
                states.append(doc);
                all = doc.composed(*all, deltas.last());
                QVERIFY(all); // small documents: the runs are never far apart
            }
            BlockDocument whole = doc;
            bool ok = false;
            whole.revert(*all, &ok);
            QVERIFY(ok);
            QVERIFY(check(whole, states.first(), "all undone", 0));
            whole.reapply(*all, &ok);
            QVERIFY(ok);
            QVERIFY(check(whole, states.last(), "all redone", 0));

            for (int k = int(deltas.size()) - 1; k >= 0; --k) {
                if (k >= 1) {
                    const std::optional<BlockDocument::Delta> two = doc.composed(deltas[k - 1], deltas[k]);
                    QVERIFY(two);
                    BlockDocument copy = doc;
                    copy.revert(*two, &ok);
                    QVERIFY(ok);
                    QVERIFY(check(copy, states[k - 1], "two undone", k));
                    copy.reapply(*two, &ok);
                    QVERIFY(ok);
                    QVERIFY(check(copy, states[k + 1], "two redone", k));
                }
                const QList<quint64> rows = uids(doc);
                const EditResult r = doc.revert(deltas[k], &ok);
                QVERIFY(ok);
                QVERIFY(check(doc, states[k], "undo", k));
                QString why;
                QVERIFY2(changesReplay(rows, uids(doc), r.changes, &why), qPrintable(why));
            }
            for (qsizetype k = 0; k < deltas.size(); ++k) {
                doc.reapply(deltas[k], &ok);
                QVERIFY(ok);
                QVERIFY(check(doc, states[k + 1], "redo", int(k)));
            }
        }
    }

    void deltaRefusesOtherVersions_data()
    {
        QTest::addColumn<QString>("how");
        for (const char *how : {"undone twice", "redone twice", "text of the block", "same text, other blocks",
                                "a block more", "byte order mark", "final newline", "empty document"})
            QTest::newRow(how) << QString::fromLatin1(how);
    }

    void deltaRefusesOtherVersions()
    {
        // A delta applies only to its own version: anything else is left as it is, never patched.
        QFETCH(QString, how);
        const QString content = u"- a\n- Zażółć gęślą\n\t- dziecko\n- c 😀\n"_s;
        BlockDocument doc(content);
        const BlockDocument::Version v = doc.version();
        doc.indent(3); // "c" becomes a child of "Zażółć": the run is that block
        const BlockDocument::Delta delta = doc.diffFrom(v);
        QVERIFY(!delta.isEmpty());
        bool ok = true;
        BlockDocument other;
        bool redo = false;
        if (how == u"undone twice") {
            doc.revert(delta, &ok);
            QVERIFY(ok);
            other = doc;
        } else if (how == u"redone twice") {
            other = doc;
            redo = true;
        } else if (how == u"text of the block") {
            other = doc;
            other.setBody(3, u"c zmienione"_s);
        } else if (how == u"same text, other blocks") {
            other = BlockDocument(doc.toString());
        } else if (how == u"a block more") {
            other = doc;
            other.insertAfter(other.count() - 1, u"nowy"_s, 0);
        } else if (how == u"byte order mark" || how == u"final newline") {
            // The same blocks (uids) in a document with other edges.
            other = BlockDocument(how == u"final newline" ? doc.toString().chopped(1) : u"\uFEFF"_s + doc.toString());
            QList<std::pair<int, quint64>> same;
            for (int i = 0; i < doc.count(); ++i)
                same.append({i, doc.at(i).uid});
            other.adoptUids(same);
            QCOMPARE(uids(other), uids(doc));
        }
        const QString text = other.toString();
        const QList<quint64> rows = uids(other);
        const EditResult r = redo ? other.reapply(delta, &ok) : other.revert(delta, &ok);
        QVERIFY(!ok);
        QVERIFY(!r.changed());
        QCOMPARE(other.toString(), text);
        QCOMPARE(uids(other), rows);
    }

    void deltaHoldsChangesOnly()
    {
        // One character typed into a 100 000-character code block: the step holds a few characters.
        QString code = u"```\n"_s;
        while (code.size() < 100'000)
            code += u"linia kodu zażółć gęślą jaźń\n"_s;
        code += u"```"_s;
        const QString content = u"- przed\n\n"_s + code + u"\n\n- po\n"_s;
        BlockDocument doc(content);
        QCOMPARE(doc.at(1).kind, BlockKind::Code);
        BlockDocument::Version v = doc.version();
        const QString body = doc.at(1).body;
        doc.setBody(1, body.left(5000) + u"ż"_s + body.mid(5000));
        BlockDocument::Delta delta = doc.diffFrom(v);
        QVERIFY2(delta.size() < 50, qPrintable(QString::number(delta.size())));
        bool ok = false;
        doc.revert(delta, &ok);
        QVERIFY(ok);
        QCOMPARE(doc.toString(), content);

        // A removed subtree: the step holds its text.
        const QString removed = u"- rodzic ąę\n\t- dziecko 1\n\t- dziecko 2\n"_s;
        BlockDocument tree(u"- a\n"_s + removed + u"- b\n"_s);
        v = tree.version();
        tree.remove(1, true);
        QCOMPARE(tree.toString(), u"- a\n- b\n"_s);
        delta = tree.diffFrom(v);
        QVERIFY2(delta.size() >= removed.size() && delta.size() <= removed.size() + 4,
                 qPrintable(QString::number(delta.size())));
        // Nothing changed: an empty delta.
        QVERIFY(tree.diffFrom(tree.version()).isEmpty());
        QCOMPARE(tree.diffFrom(tree.version()).size(), 0);
    }

    void deltaKeepsUidsOfChangedBlocks()
    {
        // Undo and redo report a block in both versions as changed, never removed and inserted.
        BlockDocument doc(u"- a\n- bęben\n\t- c\n- d\n"_s);
        const QList<quint64> rows = uids(doc);
        BlockDocument::Version v = doc.version();
        doc.setBody(1, u"bęben i trąbka"_s);
        BlockDocument::Delta delta = doc.diffFrom(v);
        bool ok = false;
        QCOMPARE(describe(doc.revert(delta, &ok).changes), u"changed 1+1"_s);
        QVERIFY(ok);
        QCOMPARE(uids(doc), rows);
        QCOMPARE(describe(doc.reapply(delta, &ok).changes), u"changed 1+1"_s);
        // A move: rows moved (and changed where the indentation follows), nothing removed.
        v = doc.version();
        doc.moveDown(1);
        delta = doc.diffFrom(v);
        const QString moved = describe(doc.revert(delta, &ok).changes);
        QVERIFY(ok);
        QVERIFY2(moved.startsWith(u"moved"_s) && !moved.contains(u"removed"_s) && !moved.contains(u"inserted"_s),
                 qPrintable(moved));
        QCOMPARE(uids(doc), rows);
        // Enter at the end: only the new block comes and goes.
        v = doc.version();
        doc.split(3, 1);
        delta = doc.diffFrom(v);
        QCOMPARE(describe(doc.revert(delta, &ok).changes), u"removed 4+1"_s);
        QCOMPARE(describe(doc.reapply(delta, &ok).changes), u"inserted 4+1"_s);
    }

    void deltaRestoresTheVersionExactly_data()
    {
        QTest::addColumn<QString>("content");
        QTest::addColumn<int>("block");
        QTest::addColumn<QString>("body");
        QTest::addColumn<QString>("edited");
        // Normalisations of an edit are undone with it (the version comes back as it was loaded).
        QTest::newRow("leading rule") << u"---\nAkapit\n\nDrugi\n"_s << 2 << u"---"_s << u"\n---\nAkapit\n\n---\n"_s;
        QTest::newRow("open formula") << u"- Wzór:\n  $$\n  a\n  $$\n- b\n- c\n  $$\n  d\n  $$\n"_s << 0
                                      << u"Wzór ąę:\n$$\na"_s
                                      << u"- Wzór ąę:\n  $$\n  a\n\n- b\n- c\n  $$\n  d\n  $$\n"_s;
        QTest::newRow("no final newline") << u"Ala\n\nOla"_s << 1 << u"Ola ma kota"_s << u"Ala\n\nOla ma kota"_s;
        QTest::newRow("crlf") << u"- a\r\n- b\r\n"_s << 1 << u"b\nżółw"_s << u"- a\r\n- b\r\n  żółw\r\n"_s;
        // Page properties are only read at the top: what is before them decides.
        QTest::newRow("properties") << u"- przed\n\nklucz:: wartość\n"_s << 0 << QString() << u"klucz:: wartość\n"_s;
    }

    void deltaRestoresTheVersionExactly()
    {
        QFETCH(QString, content);
        QFETCH(int, block);
        QFETCH(QString, body);
        QFETCH(QString, edited);
        BlockDocument doc(content);
        const QStringList before = entries(doc);
        const BlockDocument::Version v = doc.version();
        if (body.isEmpty())
            doc.remove(block);
        else
            doc.setBody(block, body);
        QCOMPARE(doc.toString(), edited);
        const QStringList after = entries(doc);
        const BlockDocument::Delta delta = doc.diffFrom(v);
        bool ok = false;
        doc.revert(delta, &ok);
        QVERIFY(ok);
        QCOMPARE(doc.toString(), content);
        QCOMPARE(entries(doc), before);
        QCOMPARE(entries(doc), entries(BlockDocument(content)));
        doc.reapply(delta, &ok);
        QVERIFY(ok);
        QCOMPARE(doc.toString(), edited);
        QCOMPARE(entries(doc), after);
    }

    void deltaComposeKeepsDistantStepsApart()
    {
        QString content;
        for (int i = 0; i < 200; ++i)
            content += u"- wpis %1 źdźbło\n"_s.arg(i);
        BlockDocument doc(content);
        // Typing in one block, one character at a time: one small step.
        BlockDocument::Version v = doc.version();
        std::optional<BlockDocument::Delta> typing = BlockDocument::Delta();
        for (const QString &c : u"ą ć ę ł ń ó ś ź ż 😀 👍🏽"_s.split(u' ')) {
            v = doc.version();
            doc.setBody(10, doc.at(10).body + c);
            typing = doc.composed(*typing, doc.diffFrom(v));
            QVERIFY(typing);
        }
        QVERIFY2(typing->size() < 20, qPrintable(QString::number(typing->size())));
        bool ok = false;
        BlockDocument copy = doc;
        copy.revert(*typing, &ok);
        QVERIFY(ok);
        QCOMPARE(copy.toString(), content);
        // Typing merges (bounded): edits far apart (more than MaxComposeGap untouched blocks
        // between them) stay two steps; near ones join. Unbounded (a step amended once) they join
        // at any distance and undo and redo as one.
        v = doc.version();
        doc.setBody(20, u"blisko"_s);
        const BlockDocument::Delta near = doc.diffFrom(v);
        QVERIFY(doc.composed(*typing, near, true));
        const QString beforeFar = doc.toString();
        v = doc.version();
        doc.setBody(20 + BlockDocument::MaxComposeGap + 2, u"daleko"_s);
        const BlockDocument::Delta distant = doc.diffFrom(v);
        QVERIFY(!doc.composed(near, distant, true));
        const std::optional<BlockDocument::Delta> amended = doc.composed(near, distant);
        QVERIFY(amended);
        const QString afterFar = doc.toString();
        copy = doc;
        copy.revert(*amended, &ok);
        QVERIFY(ok);
        QCOMPARE(copy.toString(), QString(beforeFar).replace(u"- blisko\n"_s, u"- wpis 20 źdźbło\n"_s));
        copy.reapply(*amended, &ok);
        QVERIFY(ok);
        QCOMPARE(copy.toString(), afterFar);
        QCOMPARE(uids(copy), uids(doc));
        // Deltas that do not chain: the same step twice.
        QVERIFY(!doc.composed(near, near));
        QVERIFY(!doc.composed(near, near, true));

        // A step that changed blocks far apart, then typing: bounded (typing merges) the joined
        // run may not pass MaxComposeRun blocks; unbounded it joins and undoes as one.
        QString many;
        for (int i = 0; i < 400; ++i)
            many += u"- wpis %1 gęślą\n"_s.arg(i);
        BlockDocument far(many);
        v = far.version();
        far.setBody(10, u"zmieniony ą"_s);
        far.setBody(10 + BlockDocument::MaxComposeRun + 5, u"daleko ę"_s);
        const BlockDocument::Delta wide = far.diffFrom(v);
        v = far.version();
        far.setBody(10, u"zmieniony ąż"_s);
        const BlockDocument::Delta typed = far.diffFrom(v);
        QVERIFY(!far.composed(wide, typed, true));
        const std::optional<BlockDocument::Delta> joined = far.composed(wide, typed);
        QVERIFY(joined);
        far.revert(*joined, &ok);
        QVERIFY(ok);
        QCOMPARE(far.toString(), many);
    }

    void uidsAreUniqueAcrossDocuments()
    {
        // Two documents of the same text share no uid; adoptUids() makes one the other's blocks,
        // so a delta of one applies to the other.
        const QString text = u"---\ntytuł: Zażółć\n---\n- a\n\t- b ąę\n- c\n"_s;
        BlockDocument a(text);
        BlockDocument b(text);
        const QList<quint64> ua = uids(a);
        for (const quint64 uid : uids(b))
            QVERIFY(!ua.contains(uid));
        QList<std::pair<int, quint64>> same;
        for (int i = 0; i < a.count(); ++i)
            same.append({i, a.at(i).uid});
        b.adoptUids(same);
        QCOMPARE(uids(b), ua);
        const BlockDocument::Version v = a.version();
        a.indent(3);
        bool ok = false;
        b.reapply(a.diffFrom(v), &ok);
        QVERIFY(ok);
        const QString d = difference(a, b, true, true);
        QVERIFY2(d.isEmpty(), qPrintable(d));
        // New blocks never take a uid that exists.
        const QList<quint64> before = uids(b);
        b.insertAfter(1, u"nowy"_s, 1);
        for (int i = 0; i < b.count(); ++i)
            QCOMPARE(before.count(b.at(i).uid), b.at(i).body == u"nowy" ? 0 : 1);
    }

    // --- entries ---------------------------------------------------------------------------------

    void entriesOfAMixedNote()
    {
        const QString src =
                u"---\ntitle: x\n---\n\n# Tytuł\n\nAkapit\ndruga linia\n\n- [ ] zadanie ^abc\n\t- dziecko\n\t  kontynuacja\n1. jeden\n\n```js\ncode\n```\n"_s;
        const BlockDocument doc(src);
        QCOMPARE(entries(doc),
                 QStringList({u"fm:0:|---⏎title: x⏎---"_s, u"h:0:|# Tytuł"_s, u"p:0:|Akapit⏎druga linia"_s,
                              u"li:0:- |[ ] zadanie ^abc"_s, u"li:1:→- |dziecko⏎kontynuacja"_s, u"li:0:1. |jeden"_s,
                              u"code:0:|```js⏎code⏎```"_s}));
        QCOMPARE(doc.at(1).headingLevel, 1);
        QCOMPARE(doc.at(3).taskStatus, TaskStatus::Todo);
        QCOMPARE(doc.at(3).blockId, u"abc"_s);
        QVERIFY(!doc.at(4).taskStatus);
        QCOMPARE(doc.at(4).parent, 3);
        QCOMPARE(doc.at(6).lang, u"js"_s);
        QCOMPARE(doc.at(0).trailing, u"\n"_s);
        QCOMPARE(doc.at(3).trailing, QString());
        QList<int> lines;
        for (int i = 0; i < doc.count(); ++i)
            lines.append(doc.at(i).line);
        QCOMPARE(lines, QList<int>({0, 4, 6, 9, 10, 12, 14}));
        QCOMPARE(doc.indexAtLine(5), 1);
        QCOMPARE(doc.indexAtLine(11), 4);
        QCOMPARE(doc.indexAtLine(16), 6);
        QCOMPARE(doc.indexAtLine(17), 6); // the empty line after the final newline
        QCOMPARE(doc.indexAtLine(18), -1);
        QVERIFY(doc.hasChildren(3));
        QVERIFY(!doc.hasChildren(4));
        QCOMPARE(doc.subtreeRange(3), RowRange({3, 2}));
        QCOMPARE(doc.subtreeRange(1), RowRange({1, 1}));
        QCOMPARE(doc.blockSource(4), u"\t- dziecko\n\t  kontynuacja"_s);
    }

    void calloutsAndQuotesAreOneBlock()
    {
        const BlockDocument doc(u"> [!todo] Lista\n> - [ ] a\n>   - [ ] b\n\n> cytat\n> - x\n"_s);
        QCOMPARE(entries(doc),
                 QStringList({u"callout:0:|> [!todo] Lista⏎> - [ ] a⏎>   - [ ] b"_s, u"quote:0:|> cytat⏎> - x"_s}));
    }

    // A display formula between `$$` lines is one block, also when its lines look like list items
    // or quotes (SYNTAX §11): the editor's blocks and the parser's agree, also after an edit.
    void displayMathIsOneBlock()
    {
        BlockDocument doc(u"$$\nf(x) = a\n+ b\n- c\n$$\n\n- Wzór:\n  $$\n  a\n  > b\n  1. c\n  $$\n- dalej\n"_s);
        QCOMPARE(entries(doc), QStringList({u"p:0:|$$⏎f(x) = a⏎+ b⏎- c⏎$$"_s, u"li:0:- |Wzór:⏎$$⏎a⏎> b⏎1. c⏎$$"_s,
                                            u"li:0:- |dalej"_s}));
        QVERIFY(doc.setBody(1, u"Wzór:\n$$\nx\n+ y\n- z\n$$"_s).changed());
        QCOMPARE(doc.toString(), u"$$\nf(x) = a\n+ b\n- c\n$$\n\n- Wzór:\n  $$\n  x\n  + y\n  - z\n  $$\n- dalej\n"_s);
        QCOMPARE(entries(BlockDocument(doc.toString())), entries(doc));
        // Without a closing `$$` line the lines are blocks of their own.
        QCOMPARE(entries(BlockDocument(u"$$\na\n- b\n"_s)), QStringList({u"p:0:|$$⏎a"_s, u"li:0:- |b"_s}));
    }

    // Review regression: a `$$` line an edit leaves without its closing line reached the `$$` line
    // of a later list item (no blank line between them), and the saved file read every block in
    // between as part of that formula — their tasks and reminders gone from the index.
    void displayMathNeverSwallowsLaterBlocks()
    {
        // The closing `$$` of the first of two formulas deleted.
        BlockDocument doc(u"- Wzór:\n  $$\n  a\n  $$\n- [ ] Zadanie ⏰ 2026-10-20 9:00\n- Drugi:\n  $$\n  b\n  $$\n"_s);
        QCOMPARE(doc.count(), 3);
        QVERIFY(doc.setBody(0, u"Wzór:\n$$\na"_s).changed());
        QCOMPARE(entries(BlockDocument(doc.toString())), entries(doc));
        QCOMPARE(parseNote(u"a.md"_s, doc.toString()).tasks.size(), 1);
        // Typed back, the formula is whole again.
        QVERIFY(doc.setBody(0, u"Wzór:\n$$\na\n$$"_s).changed());
        QCOMPARE(entries(BlockDocument(doc.toString())), entries(doc));
        QCOMPARE(doc.count(), 3);
        // The blank line uses the note's line ends; the other blocks keep their bytes.
        BlockDocument crlf(u"- Wzór:\r\n  $$\r\n  a\r\n  $$\r\n- [ ] b\r\n- c\r\n  $$\r\n  d\r\n  $$\r\n"_s);
        QVERIFY(crlf.setBody(0, u"Wzór:\n$$\na"_s).changed());
        QCOMPARE(crlf.toString(), u"- Wzór:\r\n  $$\r\n  a\r\n\r\n- [ ] b\r\n- c\r\n  $$\r\n  d\r\n  $$\r\n"_s);
        QCOMPARE(entries(BlockDocument(crlf.toString())), entries(crlf));
        // A closing `$$` line typed in a later item, an opening one above it.
        BlockDocument later(u"- $$\n- b\n"_s);
        QCOMPARE(later.count(), 2);
        QVERIFY(later.setBody(1, u"b\n$$"_s).changed());
        QCOMPARE(entries(BlockDocument(later.toString())), entries(later));
        // Enter inside a formula of an outline: two items, neither a formula.
        BlockDocument split(u"- $$\n  a\n  b\n  $$\n- c\n"_s);
        QCOMPARE(split.count(), 2);
        QVERIFY(split.split(0, 5).changed());
        QCOMPARE(split.count(), 3);
        QCOMPARE(entries(BlockDocument(split.toString())), entries(split));
        // A move that puts an item with an unclosed `$$` above one that has a `$$` line.
        BlockDocument moved(u"- x\n  $$\n  y\n  $$\n- $$\n\n- z\n"_s);
        QCOMPARE(moved.count(), 3);
        QVERIFY(moved.moveUp(1).changed());
        QCOMPARE(entries(BlockDocument(moved.toString())), entries(moved));
        // Untouched: an unclosed `$$` that reaches no `$$` line gets no blank line.
        BlockDocument plain(u"- $$\n- b\n"_s);
        QVERIFY(plain.setBody(1, u"c"_s).changed());
        QCOMPARE(plain.toString(), u"- $$\n- c\n"_s);
        // Nor when the later `$$` is no line of its own (a formula in the text, a comment beside it).
        BlockDocument inText(u"- $$\n- b\n- wzór $$x$$ %%uwaga%%\n  $$ %%a%%x\n"_s);
        QCOMPARE(inText.count(), 3);
        QVERIFY(inText.setBody(1, u"c"_s).changed());
        QCOMPARE(inText.toString(), u"- $$\n- c\n- wzór $$x$$ %%uwaga%%\n  $$ %%a%%x\n"_s);
        QCOMPARE(entries(BlockDocument(inText.toString())), entries(inText));
        // A comment beside the closing `$$` line: it closes the formula.
        BlockDocument comment(u"- $$\n- b\n- c\n  $$ %%koniec%%\n"_s);
        QCOMPARE(comment.count(), 1);
        BlockDocument split2(u"- $$\n  a\n  b\n  $$ %%koniec%%\n"_s);
        QVERIFY(split2.split(0, 5).changed());
        QCOMPARE(entries(BlockDocument(split2.toString())), entries(split2));
    }

    // Review regression: a task status for a block that is a display formula (the status menu,
    // Ctrl+Enter, "/zadanie") wrote "- [ ] $$", which opens no formula: its lines that look like
    // list items became blocks of their own when the page was read again.
    void displayMathGetsNoTaskStatus()
    {
        const QString src = u"- Zadanie\n- $$\n  a\n  + b\n  $$\n\n$$\nf(x)\n- c\n$$\n"_s;
        BlockDocument doc(src);
        QCOMPARE(doc.count(), 3);
        for (const TaskStatus status : {TaskStatus::Todo, TaskStatus::Done, TaskStatus::Cancelled}) {
            QVERIFY(!doc.setTaskStatus(1, status, Today).changed());
            QVERIFY(!doc.setTaskStatus(2, status, Today).changed());
        }
        QVERIFY(!doc.toggleTask(1, Today).changed());
        QVERIFY(!doc.toggleTask(2, Today).changed());
        QCOMPARE(doc.toString(), src);
        QVERIFY(doc.setTaskStatus(0, TaskStatus::Todo, Today).changed());
        QCOMPARE(doc.toString(), u"- [ ] Zadanie\n"_s + src.sliced(10));
        QCOMPARE(entries(BlockDocument(doc.toString())), entries(doc));
        // A "- [ ] $$" written elsewhere is a task: it opens no formula, its status changes.
        BlockDocument task(u"- [ ] $$\n- b\n"_s);
        QVERIFY(task.setTaskStatus(0, TaskStatus::Done, Today).changed());
        QCOMPARE(task.toString(), u"- [x] $$ ✅ 2026-10-14\n- b\n"_s);
    }

    void propertiesOnlyAtTheTop()
    {
        const BlockDocument top(u"title:: X\ntags:: a\n\n- a\n\nkey:: value\n"_s);
        QCOMPARE(entries(top), QStringList({u"fm:0:|title:: X⏎tags:: a"_s, u"li:0:- |a"_s, u"p:0:|key:: value"_s}));
        const BlockDocument bom(u"\uFEFF---\na: 1\n---\nprop:: 1\n- x\n"_s);
        QCOMPARE(entries(bom), QStringList({u"fm:0:|---⏎a: 1⏎---"_s, u"fm:0:|prop:: 1"_s, u"li:0:- |x"_s}));
        QCOMPARE(bom.toString(), u"\uFEFF---\na: 1\n---\nprop:: 1\n- x\n"_s);
        const BlockDocument notTop(u"Akapit\n\n---\na: 1\n---\n"_s);
        QCOMPARE(entries(notTop), QStringList({u"p:0:|Akapit"_s, u"hr:0:|---"_s, u"h:0:|a: 1⏎---"_s}));
    }

    void crlfInsertions()
    {
        BlockDocument doc(u"- a\r\n"_s);
        doc.insertAfter(0, u"b\nc"_s, 0);
        QCOMPARE(doc.toString(), u"- a\r\n- b\r\n  c\r\n"_s);
        doc.split(1, 1); // the line break at the split point is dropped
        QCOMPARE(doc.toString(), u"- a\r\n- b\r\n- c\r\n"_s);
    }

    void leadingCommentBecomesABlock()
    {
        const BlockDocument doc(u"\n%% ukryty %%\n\nTekst\n"_s);
        QCOMPARE(entries(doc), QStringList({u"p:0:|%% ukryty %%"_s, u"p:0:|Tekst"_s}));
        QCOMPARE(doc.at(0).line, 1);
    }

    void emptyDocument()
    {
        BlockDocument doc;
        QVERIFY(doc.isEmpty());
        QCOMPARE(doc.toString(), QString());
        const EditResult r = doc.insertAfter(-1, u"pierwszy"_s, 0);
        QCOMPARE(doc.toString(), u"- pierwszy\n"_s);
        QCOMPARE(describe(r.changes), u"inserted 0+1"_s);
        QCOMPARE(r.focus, 0);
        QCOMPARE(r.cursor, 8);
        BlockDocument blank(u"\n\n"_s);
        blank.insertAfter(-1, u"x"_s, 0);
        QCOMPARE(blank.toString(), u"\n\n- x\n"_s);
    }

    // --- setBody ---------------------------------------------------------------------------------

    void setBodyReindentsContinuationLines()
    {
        BlockDocument doc(u"- a\n\t- b\n\t  c\n- d\n"_s);
        const EditResult r = doc.setBody(1, u"x\ny\n\nz"_s);
        QCOMPARE(doc.toString(), u"- a\n\t- x\n\t  y\n\n\t  z\n- d\n"_s);
        QCOMPARE(describe(r.changes), u"changed 1+1"_s);
        QCOMPARE(doc.at(1).body, u"x\ny\n\nz"_s);
        QVERIFY(!doc.setBody(1, u"x\ny\n\nz"_s).changed());
    }

    void setBodyKeepsLineEndingsAndOthers()
    {
        BlockDocument doc(u"Wstęp  \r\n\r\n- a\r\n- b\r\n\r\n```\r\nkod\r\n```"_s);
        doc.setBody(1, u"x\r\ny"_s);
        QCOMPARE(doc.toString(), u"Wstęp  \r\n\r\n- x\r\n  y\r\n- b\r\n\r\n```\r\nkod\r\n```"_s);
    }

    void setBodyChangesKind()
    {
        BlockDocument doc(u"Akapit\n\nKoniec\n"_s);
        doc.setBody(0, u"# Nagłówek"_s);
        QCOMPARE(doc.at(0).kind, BlockKind::Heading);
        QCOMPARE(doc.at(0).headingLevel, 1);
        doc.setBody(0, u"- punkt"_s);
        QCOMPARE(entries(doc), QStringList({u"li:0:- |punkt"_s, u"p:0:|Koniec"_s}));
        QCOMPARE(doc.toString(), u"- punkt\n\nKoniec\n"_s);
        // A list item typed into a paragraph that was glued to the next one gets a blank line.
        BlockDocument glued(u"# T\nAkapit\n"_s);
        glued.setBody(0, u"- x"_s);
        QCOMPARE(glued.toString(), u"- x\n\nAkapit\n"_s);
    }

    void setBodyOnEmptyItem()
    {
        BlockDocument doc(u"-\n- b\n"_s);
        doc.setBody(0, u"tekst"_s);
        QCOMPARE(doc.toString(), u"- tekst\n- b\n"_s);
    }

    // --- typing: setBody of the same block again -----------------------------------------------------

    void typingChangesTheBlockOnly()
    {
        BlockDocument doc(u"- pierwszy\n\t- drugi\n\t- trzeci\n- czwarty\n\nAkapit\n"_s);
        QVERIFY(!doc.isTypingIn(1)); // nothing typed yet
        EditResult r = doc.setBody(1, u"drugi ż"_s);
        QCOMPARE(describe(r.changes), u"changed 1+1"_s);
        QVERIFY(doc.isTypingIn(1));
        QVERIFY(!doc.isTypingIn(2));
        // The same block again: the row and the text change, the lines below move with a line break.
        r = doc.setBody(1, u"drugi żó"_s);
        QCOMPARE(describe(r.changes), u"changed 1+1"_s);
        QCOMPARE(r.focus, -1);
        QCOMPARE(r.cursor, -1);
        QVERIFY(doc.isTypingIn(1));
        QCOMPARE(doc.toString(), u"- pierwszy\n\t- drugi żó\n\t- trzeci\n- czwarty\n\nAkapit\n"_s);
        r = doc.setBody(1, u"drugi żó\nłąka"_s);
        QCOMPARE(describe(r.changes), u"changed 1+1"_s);
        QCOMPARE(doc.toString(), u"- pierwszy\n\t- drugi żó\n\t  łąka\n\t- trzeci\n- czwarty\n\nAkapit\n"_s);
        QCOMPARE(doc.at(2).line, 3);
        QCOMPARE(doc.at(4).line, 6);
        QCOMPARE(doc.indexAtLine(3), 2);
        QVERIFY(doc.isTypingIn(1));
        // Nothing changed: nothing reported, and typing goes on.
        QVERIFY(!doc.setBody(1, u"drugi żó\nłąka"_s).changed());
        QVERIFY(doc.isTypingIn(1));
        // A text that makes the block something else goes the long way (a heading in a list ends it).
        r = doc.setBody(1, u"# nagłówek"_s);
        QCOMPARE(doc.at(1).kind, BlockKind::ListItem); // "- # nagłówek" stays an item
        r = doc.setBody(4, u"Akapit."_s);
        QVERIFY(doc.isTypingIn(4));
        QVERIFY(!doc.isTypingIn(1));
        r = doc.setBody(4, u"- punkt"_s); // the paragraph becomes a list item
        QCOMPARE(doc.at(4).kind, BlockKind::ListItem);
        QCOMPARE(BlockDocument(doc.toString()).toString(), doc.toString());
        // Any other operation ends the typing.
        doc.setBody(0, u"pierwszy!"_s);
        QVERIFY(doc.isTypingIn(0));
        doc.toggleTask(3, Today);
        QVERIFY(!doc.isTypingIn(0));
        doc.setBody(0, u"pierwszy!!"_s);
        QVERIFY(doc.isTypingIn(0));
        // Switched off: always the long way.
        doc.setTypingShortcut(false);
        QVERIFY(!doc.isTypingIn(0));
        doc.setBody(0, u"pierwszy!!!"_s);
        QVERIFY(!doc.isTypingIn(0));
    }

    void typingWaitsForWhatTheDocumentStillNeeds()
    {
        // A loose ordered list is renumbered by the first edit; typing starts after it.
        BlockDocument loose(u"1. a\n5. b\n9. c\n"_s);
        loose.setBody(0, u"ax"_s);
        QCOMPARE(loose.toString(), u"1. ax\n2. b\n3. c\n"_s);
        QVERIFY(loose.isTypingIn(0));
        // A formula left open by a block: every edit looks at the whole document (the line that
        // closes it may be typed into any block after it).
        BlockDocument open(u"- $$\n- b\n- c\n"_s);
        open.setBody(1, u"bx"_s);
        QVERIFY(!open.isTypingIn(1));
        open.setBody(1, u"bxy"_s);
        QVERIFY(!open.isTypingIn(1));
        open.setBody(1, u"bxy\n$$"_s); // its last line would close it: a blank line keeps the blocks apart
        QCOMPARE(open.toString(), u"- $$\n\n- bxy\n  $$\n- c\n"_s);
        QCOMPARE(entries(BlockDocument(open.toString())), entries(open));
        // A rule on the first line that a `---` typed below would make frontmatter of.
        BlockDocument rule(u"---\n\nAkapit\n"_s);
        QCOMPARE(rule.at(0).kind, BlockKind::Rule);
        rule.setBody(1, u"Akapit."_s);
        QVERIFY(rule.isTypingIn(1));
        rule.setBody(1, u"---"_s);
        QVERIFY(!markdown::findFrontmatter(rule.toString()));
        QCOMPARE(BlockDocument(rule.toString()).at(0).kind, BlockKind::Rule);
        // A paragraph after a list item: indented, it would continue the item, so it never is.
        BlockDocument glued(u"- a\n\nb\n"_s);
        glued.setBody(1, u"bc"_s);
        QVERIFY(glued.isTypingIn(1));
        glued.setBody(1, u"  bcd"_s);
        QCOMPARE(glued.toString(), u"- a\n\nbcd\n"_s);
    }

    void typedTextsMatchTheLongWay_data()
    {
        QTest::addColumn<QString>("content");
        QTest::addColumn<int>("block");
        QTest::addColumn<QStringList>("bodies");
        // What the rest of the document reads of the block being typed in, one case each: the
        // texts are typed in turn into the one block.
        QTest::newRow("plain typing") << u"- a\n- b\n- c\n"_s << 1
                                      << QStringList{u"bx"_s, u"bxy"_s, u"bx"_s, u""_s, u"z"_s};
        QTest::newRow("line breaks move the lines below")
                << u"- a\n\t- b\n- c\n\nAkapit\n"_s << 1 << QStringList{u"bx"_s, u"bx\ny"_s, u"bx\ny\n\nz"_s, u"bx"_s};
        QTest::newRow("the kind changes: heading, list, quote, code, table")
                << u"Akapit\n\nKoniec\n"_s << 0
                << QStringList{u"Akapit."_s,      u"# Akapit."_s,    u"Akapit."_s, u"- Akapit."_s,
                               u"Akapit."_s,      u"> Akapit."_s,    u"```"_s,     u"1. Akapit."_s,
                               u"Akapit.\n==="_s, u"| a |\n|---|"_s, u"Akapit."_s};
        QTest::newRow("a list item stops being one")
                << u"- a\n- b\n- c\n"_s << 1 << QStringList{u"bx"_s, u"# b"_s, u"bx"_s, u"```\nkod"_s, u"bx"_s};
        QTest::newRow("a paragraph glued to the block after it")
                << u"# T\nAkapit\nDalej\n"_s << 0 << QStringList{u"Tytuł"_s, u"Tytuł!"_s, u"- x"_s, u"- xy"_s};
        QTest::newRow("an indented paragraph after a list item")
                << u"- a\n\nb\n"_s << 1 << QStringList{u"bc"_s, u"  bcd"_s, u"\tbcd"_s, u"bcd"_s, u"    bcd"_s};
        QTest::newRow("the block opens a formula that a later line closes")
                << u"- a\n- b\n  $$\n- c\n"_s << 0
                << QStringList{u"ax"_s, u"ax\n$$"_s, u"ax\n$$ "_s, u"ax\n$$\nb"_s, u"ax"_s};
        QTest::newRow("the block opens a formula above a block with a whole one")
                << u"- a\n- b\n  $$\n  x\n  $$\n- c\n"_s << 0
                << QStringList{u"ax"_s, u"ax\n$$"_s, u"ax\n$$\ny"_s, u"ax\n$$\ny\n$$"_s, u"ax"_s};
        QTest::newRow("an ordered list that the first edit brings to the top level")
                << u"- a\n\n    5. x\n6. y\n8. z\n"_s << 0 << QStringList{u"ax"_s, u"axy"_s, u"axyz"_s, u"a"_s};
        QTest::newRow("a formula left open above: the closing line typed below")
                << u"- $$\n- b\n- c\n"_s << 1 << QStringList{u"bx"_s, u"bxy"_s, u"bxy\n$$"_s, u"bxy"_s};
        QTest::newRow("a formula left open above, a blank line typed in between")
                << u"- $$\n- b\n- c\n  $$\n- d\n"_s << 1 << QStringList{u"bx"_s, u"bx\n\ny"_s, u"bx"_s, u"bxy"_s};
        QTest::newRow("a rule on the first line: a closing line typed below")
                << u"---\n\nAkapit\n"_s << 1
                << QStringList{u"Akapit."_s, u".."_s, u"..."_s, u"...."_s, u"..."_s, u"---"_s, u"Akapit"_s};
        QTest::newRow("a rule on the first line: another rule below becomes a closing line")
                << u"---\n\n***\n\nKoniec\n"_s << 1 << QStringList{u"****"_s, u"---"_s, u"***"_s, u"---"_s};
        QTest::newRow("the first line becomes a rule")
                << u"Akapit\n\n---\n\nKoniec\n"_s << 0 << QStringList{u"Akapit."_s, u"---"_s, u"Akapit"_s};
        // The first block becoming a page property (or no longer one) changes what the block
        // after it is: `key:: value` lines are properties only below properties.
        QTest::newRow("a page property typed at the top")
                << u"tytul\n\nklucz:: wartość\n\n- a\n"_s << 0
                << QStringList{u"tytul:"_s, u"tytul:: x"_s, u"tytul:: xy"_s, u"tytul"_s};
        QTest::newRow("frontmatter typed at the top")
                << u"Akapit\n\nklucz:: wartość\n\n- a\n"_s << 0
                << QStringList{u"Akapit."_s, u"---\ntitle: x\n---"_s, u"---\ntitle: xy\n---"_s, u"Akapit"_s};
        QTest::newRow("a page property that stops being one")
                << u"status:: szkic\n\nklucz:: wartość\n\n- a\n"_s << 0
                << QStringList{u"status:: szkic."_s, u"status: szkic"_s, u"status:: szkic"_s};
        QTest::newRow("page properties edited")
                << u"klucz:: wartość\nstatus:: szkic\n\n- a\n"_s << 0
                << QStringList{u"klucz:: wartość\nstatus:: gotowe"_s, u"klucz:: wartość\nstatus:: gotowe!"_s,
                               u"klucz: wartość"_s, u"klucz:: wartość"_s};
        QTest::newRow("a loose ordered list")
                << u"1. a\n5. b\n9. c\n"_s << 1 << QStringList{u"bx"_s, u"bxy"_s, u"2. bxy"_s, u"bxy"_s};
        QTest::newRow("an ordered list: a nested one typed")
                << u"1. a\n2. b\n   1. c\n   2. d\n3. e\n"_s << 2 << QStringList{u"cx"_s, u"cxy"_s, u""_s, u"c"_s};
        QTest::newRow("no final newline: the last block")
                << u"- a\n- b"_s << 1 << QStringList{u"bx"_s, u"bxy"_s, u""_s, u"b\n"_s, u"b"_s};
        QTest::newRow("no final newline: a paragraph cleared and typed again")
                << u"a\n\nb"_s << 1 << QStringList{u"bx"_s, u""_s, u"x"_s, u"x\n"_s, u"x\ny"_s};
        QTest::newRow("CRLF") << u"- a\r\n- b\r\n\r\nc\r\n"_s << 1
                              << QStringList{u"bx"_s, u"bx\r\ny"_s, u"bx\ny\nz"_s, u"bx"_s};
        QTest::newRow("a callout typed in")
                << u"> [!note] Uwaga\n> tekst\n\n- a\n"_s << 0
                << QStringList{u"[!note] Uwaga\ntekst."_s, u"[!note] Uwaga\ntekst.\n\ndalej"_s, u"Uwaga"_s,
                               u"[!todo] Uwaga"_s};
        QTest::newRow("a task typed and ticked in the text")
                << u"- [ ] a\n- b\n"_s << 0
                << QStringList{u"[ ] ax"_s, u"[x] ax"_s, u"[x] ax ✅ 2026-10-14"_s, u"ax"_s};
        QTest::newRow("a block id typed")
                << u"- a\n- b\n"_s << 0 << QStringList{u"ax"_s, u"ax ^id1"_s, u"ax ^id12"_s, u"ax"_s};
    }
    void typedTextsMatchTheLongWay()
    {
        QFETCH(QString, content);
        QFETCH(int, block);
        QFETCH(QStringList, bodies);
        BlockDocument fast(content);
        BlockDocument slow = fast;
        slow.setTypingShortcut(false);
        QVERIFY(block < fast.count());
        for (const QString &body : std::as_const(bodies)) {
            const EditResult a = fast.setBody(block, body);
            const EditResult b = slow.setBody(block, body);
            const QString what = u"body '%1'"_s.arg(body);
            QVERIFY2(a.changes == b.changes,
                     qPrintable(what + u": "_s + describe(a.changes) + u" | "_s + describe(b.changes)));
            QVERIFY2(a.focus == b.focus && a.cursor == b.cursor, qPrintable(what));
            const QString d = difference(fast, slow, true, true);
            QVERIFY2(d.isEmpty(), qPrintable(what + u": "_s + d));
            // ...and it is the document its text gives when read again.
            QCOMPARE(BlockDocument(fast.toString()).toString(), fast.toString());
            if (block >= fast.count())
                break; // (no case removes blocks; stay in range all the same)
        }
    }

    void typingMatchesTheLongWay_data()
    {
        QTest::addColumn<QString>("content");
        QTest::addColumn<quint32>("seed");
        quint32 seed = 7;
        int k = 0;
        for (const QString &f : fixtures() + deltaFixtures()) {
            if (f.trimmed().isEmpty())
                continue;
            QTest::newRow(qPrintable(u"document %1"_s.arg(k))) << f << seed;
            QString crlf = f;
            crlf.replace(u"\r\n"_s, u"\n"_s).replace(u"\n"_s, u"\r\n"_s);
            QTest::newRow(qPrintable(u"document %1 crlf"_s.arg(k))) << crlf << seed + 1;
            if (f.endsWith(u'\n'))
                QTest::newRow(qPrintable(u"document %1 no final newline"_s.arg(k))) << f.chopped(1) << seed + 2;
            seed += 3;
            ++k;
        }
    }
    void typingMatchesTheLongWay()
    {
        // Two copies of a document, one with the typing shortcut and one without, get the same
        // edits — mostly text typed into one block, with everything that changes what a block is —
        // and must stay the same document, with the same row changes, after every one of them.
        QFETCH(QString, content);
        QFETCH(quint32, seed);
        const auto rnd = [&](quint32 n) {
            seed = (seed * 1103515245u + 12345u) % 2147483648u;
            return n ? (seed >> 8) % n : 0;
        };
        const QStringList pieces{u"x"_s,     u" "_s,    u"ż"_s,     u"\n"_s,    u"$$"_s,  u"$$\n"_s,  u"- "_s,
                                 u"1. "_s,   u"2) "_s,  u"# "_s,    u"> "_s,    u"---"_s, u"```"_s,   u"| a |"_s,
                                 u"k:: v"_s, u"[ ] "_s, u"TODO "_s, u"  "_s,    u"\t"_s,  u" ^id1"_s, u"%%"_s,
                                 u"<div>"_s, u"\n\n"_s, u"==="_s,   u"12. "_s,  u"* "_s,  u"\r\n"_s,  u"[[a]]"_s,
                                 u"😀"_s,    u"\n- "_s, u"\n  "_s,  u"...\n"_s, u"+ "_s,  u"    "_s};
        // (Not "block id": each copy would draw an id of its own.)
        auto ops = deltaOperations();
        ops.removeIf([](const auto &op) { return op.first == u"block id"; });
        BlockDocument fast(content);
        BlockDocument slow = fast;
        slow.setTypingShortcut(false);
        int typed = 0;
        int shortWays = 0;
        int at = -1;
        for (int step = 0; step < 120; ++step) {
            const int n = fast.count();
            QCOMPARE(slow.count(), n);
            QString what;
            EditResult a;
            EditResult b;
            if (n > 0 && rnd(100) < 80) {
                if (at < 0 || at >= n || rnd(100) < 12)
                    at = int(rnd(quint32(n)));
                QString body = fast.at(at).body;
                const QString piece = pieces[rnd(quint32(pieces.size()))];
                switch (rnd(8)) {
                case 0: body.prepend(piece); break;
                case 1: body.insert(int(rnd(quint32(body.size() + 1))), piece); break;
                case 2: body.chop(1); break;
                case 3: body.remove(0, 1); break;
                case 4: body = piece; break;
                case 5: body.clear(); break;
                default: body.append(piece); break;
                }
                what = u"step %1: body of block %2 = '%3'"_s.arg(step).arg(at).arg(body);
                ++typed;
                if (fast.isTypingIn(at))
                    ++shortWays;
                QVERIFY(!slow.isTypingIn(at));
                a = fast.setBody(at, body);
                b = slow.setBody(at, body);
            } else {
                const int i = n ? int(rnd(quint32(n))) : -1;
                const auto &[name, op] = ops[rnd(quint32(ops.size()))];
                what = u"step %1: %2 of block %3"_s.arg(step).arg(name).arg(i);
                a = op(fast, i);
                b = op(slow, i);
                // New blocks have other uids in each copy: the reference takes the first one's.
                QCOMPARE(slow.count(), fast.count());
                QList<std::pair<int, quint64>> adopt;
                for (int k = 0; k < fast.count(); ++k) {
                    if (slow.at(k).uid != fast.at(k).uid)
                        adopt.append({k, fast.at(k).uid});
                }
                slow.adoptUids(adopt);
            }
            QVERIFY2(a.changes == b.changes,
                     qPrintable(what + u": "_s + describe(a.changes) + u" | "_s + describe(b.changes)));
            QVERIFY2(a.focus == b.focus && a.cursor == b.cursor, qPrintable(what));
            const QString d = difference(fast, slow, false, true);
            QVERIFY2(d.isEmpty(), qPrintable(what + u": "_s + d));
            QVERIFY2(fast.blankBlocks() == slow.blankBlocks(), qPrintable(what));
        }
        // ...and what the entries do not show (the parse each block keeps) is the same too.
        const QString d = difference(fast, slow, true, true);
        QVERIFY2(d.isEmpty(), qPrintable(d));
        m_typed += typed;
        m_shortWays += shortWays;
    }
    void typingMatchesTheLongWay_tookTheShortWay()
    {
        // The comparison above had something to compare: a fair share of the typing met the
        // shortcut (a document with a formula left open never does).
        QVERIFY2(m_typed > 1000 && m_shortWays * 3 >= m_typed,
                 qPrintable(u"%1 of %2 edits met the typing shortcut"_s.arg(m_shortWays).arg(m_typed)));
    }

    // --- split -----------------------------------------------------------------------------------

    void splitContinuesTasks()
    {
        BlockDocument doc(u"- [ ] Kup mleko\n- inne\n"_s);
        const EditResult r = doc.split(0, 13);
        QCOMPARE(doc.toString(), u"- [ ] Kup mleko\n- [ ] \n- inne\n"_s);
        QCOMPARE(describe(r.changes), u"inserted 1+1"_s);
        QCOMPARE(r.focus, 1);
        QCOMPARE(r.cursor, 4);
        BlockDocument logseq(u"- TODO x\n"_s);
        logseq.split(0, 6);
        QCOMPARE(logseq.toString(), u"- TODO x\n- TODO \n"_s);
        BlockDocument done(u"- [x] zrobione ✅ 2026-10-14\n"_s);
        done.split(0, 7);
        QCOMPARE(done.toString(), u"- [x] zro\n- [ ] bione ✅ 2026-10-14\n"_s);
    }

    void splitInTheMiddle()
    {
        BlockDocument doc(u"- abc\n"_s);
        const EditResult r = doc.split(0, 1);
        QCOMPARE(doc.toString(), u"- a\n- bc\n"_s);
        QCOMPARE(describe(r.changes), u"inserted 1+1, changed 0+1"_s);
        QCOMPARE(r.focus, 1);
        QCOMPARE(r.cursor, 0);
    }

    void splitNumberedLists()
    {
        BlockDocument doc(u"1. a\n2. b\n"_s);
        const EditResult r = doc.split(0, 1);
        QCOMPARE(doc.toString(), u"1. a\n2. \n3. b\n"_s);
        QCOMPARE(describe(r.changes), u"inserted 1+1, changed 2+1"_s);
        BlockDocument lazy(u"1. a\n1. b\n"_s);
        lazy.split(0, 1);
        QCOMPARE(lazy.toString(), u"1. a\n1. \n1. b\n"_s);
        BlockDocument paren(u"  9) dziewięć\n"_s);
        paren.split(0, 9);
        QCOMPARE(paren.toString(), u"  9) dziewięć\n  10) \n"_s);
    }

    void splitWithChildren()
    {
        BlockDocument doc(u"- a\n\t- b\n"_s);
        doc.split(0, 1);
        QCOMPARE(doc.toString(), u"- a\n\t- \n\t- b\n"_s);
        QCOMPARE(doc.at(1).depth, 1);
        BlockDocument collapsed(u"- a\n\t- b\n"_s);
        const EditResult r = collapsed.split(0, 1, true);
        QCOMPARE(collapsed.toString(), u"- a\n\t- b\n- \n"_s);
        QCOMPARE(r.focus, 2);
    }

    void splitAtStartInsertsAbove()
    {
        BlockDocument doc(u"- [x] zrobione\n"_s);
        const EditResult r = doc.split(0, 0);
        QCOMPARE(doc.toString(), u"- [ ] \n- [x] zrobione\n"_s);
        QCOMPARE(describe(r.changes), u"inserted 0+1"_s);
        QCOMPARE(r.focus, 1);
        QCOMPARE(r.cursor, 4);
        BlockDocument numbered(u"1. a\n2. b\n"_s);
        numbered.split(1, 0);
        QCOMPARE(numbered.toString(), u"1. a\n2. \n3. b\n"_s);
    }

    // The editor hides a task's marker, so Enter at the start of its text is a cursor right after
    // the marker: an empty task above, the text keeps its status, children and uid.
    void splitAtTaskTextStart_data()
    {
        QTest::addColumn<QString>("content");
        QTest::addColumn<int>("row");
        QTest::addColumn<int>("cursor");
        QTest::addColumn<bool>("collapsed");
        QTest::addColumn<QString>("expected");
        QTest::addColumn<int>("focus");
        QTest::addColumn<int>("caret");
        QTest::addColumn<bool>("sameBlock"); // the focus is the original block (its uid)

        QTest::newRow("done") << u"- [x] zrobione ✅ 2026-10-14\n"_s << 0 << 4 << false
                              << u"- [ ] \n- [x] zrobione ✅ 2026-10-14\n"_s << 1 << 4 << true;
        QTest::newRow("inside-marker") << u"- [x] źdźbło\n"_s << 0 << 2 << false
                                       << u"- [ ] \n- [x] źdźbło\n"_s << 1 << 4 << true;
        QTest::newRow("children") << u"- [ ] Kupić ćwikłę\n\t- dziecko\n"_s << 0 << 4 << false
                                  << u"- [ ] \n- [ ] Kupić ćwikłę\n\t- dziecko\n"_s << 1 << 4 << true;
        QTest::newRow("children-collapsed") << u"- [x] Kupić ćwikłę\n\t- dziecko\n"_s << 0 << 4 << true
                                            << u"- [ ] \n- [x] Kupić ćwikłę\n\t- dziecko\n"_s << 1 << 4 << true;
        QTest::newRow("nested") << u"- rodzic\n\t- [x] żółw\n"_s << 1 << 4 << false
                                << u"- rodzic\n\t- [ ] \n\t- [x] żółw\n"_s << 2 << 4 << true;
        QTest::newRow("logseq-done") << u"- DONE łódź\n"_s << 0 << 5 << false << u"- TODO \n- DONE łódź\n"_s
                                     << 1 << 5 << true;
        QTest::newRow("logseq-now") << u"- NOW ćma\n"_s << 0 << 4 << false << u"- LATER \n- NOW ćma\n"_s
                                    << 1 << 4 << true;
        QTest::newRow("logseq-later") << u"- LATER ćma\n"_s << 0 << 6 << false
                                      << u"- LATER \n- LATER ćma\n"_s << 1 << 6 << true;
        QTest::newRow("logseq-two-spaces") << u"- DONE  łódź\n"_s << 0 << 5 << false
                                           << u"- TODO \n- DONE  łódź\n"_s << 1 << 6 << true;
        QTest::newRow("doing") << u"- [/] w toku\n"_s << 0 << 4 << false << u"- [ ] \n- [/] w toku\n"_s
                               << 1 << 4 << true;
        QTest::newRow("cancelled") << u"- [-] porzucone\n"_s << 0 << 4 << false
                                   << u"- [ ] \n- [-] porzucone\n"_s << 1 << 4 << true;
        QTest::newRow("numbered") << u"1. [x] ąę\n2. b\n"_s << 0 << 4 << false
                                  << u"1. [ ] \n2. [x] ąę\n3. b\n"_s << 1 << 4 << true;
        QTest::newRow("crlf") << u"- [x] źdźbło\r\n- b\r\n"_s << 0 << 4 << false
                              << u"- [ ] \r\n- [x] źdźbło\r\n- b\r\n"_s << 1 << 4 << true;
        QTest::newRow("block-id") << u"- [ ] zadanie ^abc123\n"_s << 0 << 4 << false
                                  << u"- [ ] \n- [ ] zadanie ^abc123\n"_s << 1 << 4 << true;
        QTest::newRow("multi-line") << u"- [x] pierwsza\n  druga\n"_s << 0 << 4 << false
                                    << u"- [ ] \n- [x] pierwsza\n  druga\n"_s << 1 << 4 << true;
        // In the text: an ordinary split (a done task continues as "[ ] ").
        QTest::newRow("after-first-char") << u"- [x] zrobione\n"_s << 0 << 5 << false
                                          << u"- [x] z\n- [ ] robione\n"_s << 1 << 4 << false;
        // An empty task keeps its Enter: a new task below.
        QTest::newRow("empty-task") << u"- [ ] \n"_s << 0 << 4 << false << u"- [ ] \n- [ ] \n"_s << 1 << 4
                                    << false;
        QTest::newRow("empty-done-task") << u"- [x]\n"_s << 0 << 3 << false << u"- [x]\n- [ ] \n"_s << 1 << 4
                                         << false;
        // Not a task: brackets without a space are text.
        QTest::newRow("not-a-task") << u"- [x]tekst\n"_s << 0 << 3 << false << u"- [x]\n- tekst\n"_s << 1 << 0
                                    << false;
    }

    void splitAtTaskTextStart()
    {
        QFETCH(QString, content);
        QFETCH(int, row);
        QFETCH(int, cursor);
        QFETCH(bool, collapsed);
        QFETCH(QString, expected);
        QFETCH(int, focus);
        QFETCH(int, caret);
        QFETCH(bool, sameBlock);
        BlockDocument doc(content);
        const quint64 uid = doc.at(row).uid;
        const EditResult r = doc.split(row, cursor, collapsed);
        QCOMPARE(doc.toString(), expected);
        QCOMPARE(r.focus, focus);
        QCOMPARE(r.cursor, caret);
        QCOMPARE(doc.at(r.focus).uid == uid, sameBlock);
        if (sameBlock) {
            QVERIFY(!r.changes.isEmpty());
            QCOMPARE(r.changes.first().type, BlockChange::Type::Inserted);
            QCOMPARE(r.changes.first().first, row);
            QCOMPARE(r.changes.first().count, 1);
        }
        QCOMPARE(entries(BlockDocument(doc.toString())), entries(doc));
    }

    void splitParagraphsAndHeadings()
    {
        BlockDocument doc(u"Ala ma kota\n\nDalej\n"_s);
        const EditResult r = doc.split(0, 4);
        QCOMPARE(doc.toString(), u"Ala \n\nma kota\n\nDalej\n"_s);
        QCOMPARE(r.focus, 1);
        QCOMPARE(r.cursor, 0);
        BlockDocument heading(u"# Tytuł\n"_s);
        heading.split(0, 4);
        QCOMPARE(heading.toString(), u"# Ty\ntuł\n"_s);
        QCOMPARE(entries(heading), QStringList({u"h:0:|# Ty"_s, u"p:0:|tuł"_s}));
        QVERIFY(!BlockDocument(u"```\nx\n```"_s).split(0, 2).changed());
    }

    // --- blank blocks across a re-read (undo/redo) -----------------------------------------------

    // Operations that leave empty paragraphs ("split row cursor", "insert after", "clear row",
    // "spaces row"): a document read again from its text gets them back from their lines.
    void restoreBlankBlocks_data()
    {
        QTest::addColumn<QString>("content");
        QTest::addColumn<QStringList>("ops");

        QTest::newRow("first-paragraph") << u"Pierwszy akapit źdźbła\n\nDrugi\n"_s << QStringList{u"split 0 0"_s};
        QTest::newRow("heading") << u"# Tytuł\n- treść\n"_s << QStringList{u"split 0 0"_s};
        QTest::newRow("after-frontmatter") << u"---\nbrulion: document\n---\nPierwszy akapit\n"_s
                                           << QStringList{u"split 1 0"_s};
        QTest::newRow("after-page-properties") << u"tags:: dom\n\nŁąka\n"_s << QStringList{u"split 1 0"_s};
        QTest::newRow("between-paragraphs") << u"Ala\n\nOla\n"_s << QStringList{u"split 1 0"_s};
        QTest::newRow("two-in-a-row") << u"Ala\n\nOla\n"_s << QStringList{u"split 1 0"_s, u"split 2 0"_s};
        QTest::newRow("between-list-items") << u"- a\n\nĄ\n\n- b\n"_s << QStringList{u"clear 1"_s};
        QTest::newRow("before-a-list") << u"Akapit\n- a\n"_s << QStringList{u"split 0 0"_s};
        QTest::newRow("end") << u"Ala ma kota\n"_s << QStringList{u"split 0 11"_s};
        QTest::newRow("end-no-final-newline") << u"Ala ma kota"_s << QStringList{u"split 0 11"_s};
        QTest::newRow("heading-end-no-final-newline") << u"# Tytuł"_s << QStringList{u"split 0 7"_s};
        QTest::newRow("crlf") << u"Żółw\r\n\r\nDrugi\r\n"_s << QStringList{u"split 0 0"_s, u"split 2 5"_s};
        QTest::newRow("bom") << u"\uFEFFZażółć\n"_s << QStringList{u"split 0 0"_s};
        QTest::newRow("document-append") << u"---\nbrulion: document\n---\nTekst"_s << QStringList{u"insert 1"_s};
        QTest::newRow("empty-page") << QString() << QStringList{u"insert -1"_s};
        QTest::newRow("cleared-only-block") << u"a"_s << QStringList{u"clear 0"_s};
        QTest::newRow("spaces") << u"Ala\n\nŁ\n\nOla\n"_s << QStringList{u"spaces 1"_s};
        QTest::newRow("many") << u"# Tytuł\n\nAla\n\n- a\n\t- b\n\nKoniec"_s
                              << QStringList{u"split 0 0"_s, u"split 2 0"_s, u"insert 5"_s, u"split 7 6"_s};
        // Line breaks typed into an empty paragraph (Shift+Enter): one block of several lines.
        QTest::newRow("soft-break") << u"Pierwszy akapit źdźbła\n\nDrugi\n"_s
                                    << QStringList{u"split 0 0"_s, u"lines 0 2"_s};
        QTest::newRow("three-lines-between") << u"Ala\n\nOla\n"_s << QStringList{u"split 1 0"_s, u"lines 1 3"_s};
        QTest::newRow("multi-line-then-single") << u"Ala\n\nOla\n"_s
                                                << QStringList{u"split 1 0"_s, u"split 2 0"_s, u"lines 1 2"_s};
        QTest::newRow("single-then-multi-line") << u"Ala\n\nOla\n"_s
                                                << QStringList{u"split 1 0"_s, u"split 2 0"_s, u"lines 2 2"_s};
        QTest::newRow("multi-line-crlf") << u"Żółw\r\n\r\nDrugi\r\n"_s << QStringList{u"split 0 0"_s, u"lines 0 3"_s};
        QTest::newRow("multi-line-spaces") << u"Ala\n\nŁ\n\nOla\n"_s << QStringList{u"spaces 1"_s, u"lines 1 2"_s};
        QTest::newRow("multi-line-end-no-final-newline") << u"Ala ma kota"_s
                                                         << QStringList{u"split 0 11"_s, u"lines 1 2"_s};
        QTest::newRow("multi-line-end") << u"Ala ma kota\n"_s << QStringList{u"split 0 11"_s, u"lines 1 3"_s};
        QTest::newRow("multi-line-empty-page") << QString() << QStringList{u"insert -1"_s, u"lines 0 2"_s};
    }

    void restoreBlankBlocks()
    {
        QFETCH(QString, content);
        QFETCH(QStringList, ops);
        const auto run = [](BlockDocument &d, const QString &op) {
            const QStringList w = op.split(u' ');
            const int a = w.value(1).toInt();
            if (w[0] == u"split"_s)
                return d.split(a, w.value(2).toInt()).changed();
            if (w[0] == u"insert"_s)
                return d.insertAfter(a, QString(), 0, false).changed();
            if (w[0] == u"lines"_s) { // "lines row n": a blank body of n lines ("spaces" kept)
                const QString first = d.at(a).body.section(u'\n', 0, 0);
                return d.setBody(a, first + QString(w.value(2).toInt() - 1, u'\n')).changed();
            }
            return d.setBody(a, w[0] == u"spaces"_s ? u"   "_s : QString()).changed();
        };
        BlockDocument doc(content);
        for (const QString &op : ops)
            QVERIFY2(run(doc, op), qPrintable(op));
        const QList<BlankBlock> blank = doc.blankBlocks();
        QVERIFY(!blank.isEmpty());
        if (QTest::currentDataTag() == QByteArrayView("soft-break")
            || QByteArrayView(QTest::currentDataTag()).startsWith("multi-line"))
            QVERIFY(std::any_of(blank.begin(), blank.end(), [](const BlankBlock &b) { return b.lines > 1; }));
        const auto lines = [](const BlockDocument &d) {
            QList<int> out;
            for (int i = 0; i < d.count(); ++i)
                out.append(d.at(i).line);
            return out;
        };

        BlockDocument re(doc.toString());
        QCOMPARE(re.blankBlocks(), QList<BlankBlock>());
        QCOMPARE(re.restoreBlankBlocks(blank), int(blank.size()));
        QCOMPARE(re.toString(), doc.toString());
        QCOMPARE(entries(re), entries(doc));
        QCOMPARE(lines(re), lines(doc));
        QVERIFY(re.blankBlocks() == blank);
        // The same edits give the same text (line breaks, separators and the final newline).
        for (BlockDocument *d : {&doc, &re}) {
            const int last = d->blankBlocks().isEmpty() ? -1 : d->indexAtLine(d->blankBlocks().last().line);
            QVERIFY(last >= 0);
            d->setBody(last, u"żółć"_s);
            d->insertAfter(d->count() - 1, QString(), 0, false);
            d->split(0, 0);
        }
        QCOMPARE(re.toString(), doc.toString());
        QCOMPARE(entries(re), entries(doc));
        QVERIFY(re.blankBlocks() == doc.blankBlocks());
    }

    void restoreBlankBlocksIgnoresMalformed_data()
    {
        QTest::addColumn<QString>("content");
        QTest::addColumn<QList<QPoint>>("blocks"); // (line, line count)
        QTest::addColumn<int>("made");
        QTest::addColumn<QStringList>("expected"); // entries() after

        const QString text = u"Ala\n\n\n\nOla\n"_s;
        const QStringList plain{u"p:0:|Ala"_s, u"p:0:|Ola"_s};
        QTest::newRow("none") << text << QList<QPoint>{} << 0 << plain;
        QTest::newRow("negative") << text << QList<QPoint>{{-1, 1}, {-5, 1}} << 0 << plain;
        QTest::newRow("own-text") << text << QList<QPoint>{{0, 1}, {4, 1}} << 0 << plain;
        QTest::newRow("past-the-end") << text << QList<QPoint>{{6, 1}, {100, 1}} << 0 << plain;
        QTest::newRow("unsorted-duplicates") << text << QList<QPoint>{{3, 1}, {1, 1}, {3, 1}, {2, 1}, {1, 1}} << 3
                                             << QStringList{u"p:0:|Ala"_s, u"p:0:|"_s, u"p:0:|"_s, u"p:0:|"_s, u"p:0:|Ola"_s};
        QTest::newRow("multi-line-block") << u"- a\n  b\n\n- c\n"_s << QList<QPoint>{{1, 1}, {2, 1}} << 1
                                          << QStringList{u"li:0:- |a⏎b"_s, u"p:0:|"_s, u"li:0:- |c"_s};
        QTest::newRow("code-block-blank-line") << u"```\nx\n\ny\n```\n"_s << QList<QPoint>{{2, 1}} << 0
                                               << QStringList{u"code:0:|```⏎x⏎⏎y⏎```"_s};
        QTest::newRow("zero-lines") << text << QList<QPoint>{{1, 0}, {2, -3}} << 0 << plain;
        QTest::newRow("span-into-own-text") << text << QList<QPoint>{{1, 4}} << 0 << plain;
        QTest::newRow("span-past-the-end") << u"Ala\n\n"_s << QList<QPoint>{{1, 3}} << 0 << QStringList{u"p:0:|Ala"_s};
        QTest::newRow("overlapping-spans") << text << QList<QPoint>{{2, 2}, {1, 2}} << 1
                                           << QStringList{u"p:0:|Ala"_s, u"p:0:|⏎"_s, u"p:0:|Ola"_s};
        QTest::newRow("multi-line-and-single") << text << QList<QPoint>{{1, 2}, {3, 1}} << 2
                                               << QStringList{u"p:0:|Ala"_s, u"p:0:|⏎"_s, u"p:0:|"_s, u"p:0:|Ola"_s};
        QTest::newRow("no-final-newline") << u"Ala\n\nOla"_s << QList<QPoint>{{3, 1}} << 0
                                          << QStringList{u"p:0:|Ala"_s, u"p:0:|Ola"_s};
    }

    void restoreBlankBlocksIgnoresMalformed()
    {
        QFETCH(QString, content);
        QFETCH(QList<QPoint>, blocks);
        QFETCH(int, made);
        QFETCH(QStringList, expected);
        QList<BlankBlock> wanted;
        for (const QPoint &b : std::as_const(blocks))
            wanted.append({b.x(), b.y()});
        BlockDocument doc(content);
        QCOMPARE(doc.blankBlocks(), QList<BlankBlock>());
        QCOMPARE(doc.restoreBlankBlocks(wanted), made);
        QCOMPARE(doc.toString(), content);
        QCOMPARE(entries(doc), expected);
    }

    // --- insertAfter -----------------------------------------------------------------------------

    void insertAfterSiblingsAndChildren()
    {
        const QString src = u"- a\n\t- a1\n- b\n"_s;
        BlockDocument doc(src);
        EditResult r = doc.insertAfter(0, u"nowy"_s, 0);
        QCOMPARE(doc.toString(), u"- a\n\t- a1\n- nowy\n- b\n"_s);
        QCOMPARE(describe(r.changes), u"inserted 2+1"_s);
        QCOMPARE(r.focus, 2);
        QCOMPARE(r.cursor, 4);
        BlockDocument child(src);
        child.insertAfter(0, u"pierwsze dziecko"_s, 1);
        QCOMPARE(child.toString(), u"- a\n\t- pierwsze dziecko\n\t- a1\n- b\n"_s);
        BlockDocument up(src);
        up.insertAfter(1, u"x"_s, 0);
        QCOMPARE(up.toString(), u"- a\n\t- a1\n- x\n- b\n"_s);
        BlockDocument first(src);
        first.insertAfter(-1, u"start"_s, 0);
        QCOMPARE(first.toString(), u"- start\n- a\n\t- a1\n- b\n"_s);
        BlockDocument deep(src);
        deep.insertAfter(2, u"dziecko b"_s, 5);
        QCOMPARE(deep.toString(), u"- a\n\t- a1\n- b\n\t- dziecko b\n"_s);
    }

    void insertAfterNumbered()
    {
        BlockDocument doc(u"1. a\n2. b\n"_s);
        doc.insertAfter(0, u"x"_s, 0);
        QCOMPARE(doc.toString(), u"1. a\n2. x\n3. b\n"_s);
        BlockDocument child(u"1. a\n"_s);
        child.insertAfter(0, u"x"_s, 1);
        QCOMPARE(child.toString(), u"1. a\n\t1. x\n"_s);
    }

    void insertParagraphs()
    {
        BlockDocument doc(u"- a\n\t- a1\n- b\n"_s);
        doc.insertAfter(1, u"akapit"_s, 0, false);
        QCOMPARE(doc.toString(), u"- a\n\t- a1\n\nakapit\n\n- b\n"_s);
        QCOMPARE(entries(doc).at(2), u"p:0:|akapit"_s);
        BlockDocument end(u"Tekst"_s);
        end.insertAfter(0, u"## Sekcja"_s, 0, false);
        QCOMPARE(end.toString(), u"Tekst\n\n## Sekcja"_s);
        QCOMPARE(end.at(1).kind, BlockKind::Heading);
    }

    void insertKeepsMissingFinalNewline()
    {
        BlockDocument doc(u"- a"_s);
        doc.insertAfter(0, u"b"_s, 0);
        QCOMPARE(doc.toString(), u"- a\n- b"_s);
    }

    // --- merge / remove --------------------------------------------------------------------------

    void mergeWithPrevious()
    {
        BlockDocument doc(u"- ab\n- cd\n"_s);
        const EditResult r = doc.mergeWithPrevious(1);
        QCOMPARE(doc.toString(), u"- abcd\n"_s);
        QCOMPARE(describe(r.changes), u"removed 1+1, changed 0+1"_s);
        QCOMPARE(r.focus, 0);
        QCOMPARE(r.cursor, 2);
        BlockDocument empty(u"- a\n- \n- c\n"_s);
        const EditResult e = empty.mergeWithPrevious(1);
        QCOMPARE(empty.toString(), u"- a\n- c\n"_s);
        QCOMPARE(describe(e.changes), u"removed 1+1"_s);
        QCOMPARE(e.cursor, 1);
        BlockDocument paras(u"Ala\n\nma kota\n"_s);
        paras.mergeWithPrevious(1);
        QCOMPARE(paras.toString(), u"Alama kota\n"_s);
        BlockDocument code(u"```\nx\n```\n- a\n"_s);
        const EditResult none = code.mergeWithPrevious(1);
        QVERIFY(!none.changed());
        QCOMPARE(none.focus, 0);
        QVERIFY(!code.mergeWithPrevious(0).changed());
    }

    void mergeKeepsChildren()
    {
        BlockDocument doc(u"- a\n- b\n\t- b1\n"_s);
        doc.mergeWithPrevious(1);
        QCOMPARE(doc.toString(), u"- ab\n\t- b1\n"_s);
        QCOMPARE(doc.at(1).parent, 0);
    }

    void removeBlocks()
    {
        BlockDocument doc(u"- a\n\t- b\n- c\n"_s);
        const EditResult r = doc.remove(0);
        QCOMPARE(doc.toString(), u"- c\n"_s);
        QCOMPARE(describe(r.changes), u"removed 0+2"_s);
        QCOMPARE(r.focus, 0);
        BlockDocument keep(u"- a\n\t- b\n- c\n"_s);
        keep.remove(0, false);
        QCOMPARE(keep.toString(), u"\t- b\n- c\n"_s);
        QCOMPARE(keep.at(0).depth, 0);
        BlockDocument paras(u"Akapit\n- lista\n\nKoniec\n"_s);
        const EditResult p = paras.remove(1);
        QCOMPARE(paras.toString(), u"Akapit\n\nKoniec\n"_s);
        QCOMPARE(describe(p.changes), u"removed 1+1, changed 0+1"_s);
        BlockDocument last(u"- a\n- b"_s);
        last.remove(1);
        QCOMPARE(last.toString(), u"- a"_s);
        BlockDocument numbered(u"1. a\n2. b\n3. c\n"_s);
        numbered.remove(0);
        QCOMPARE(numbered.toString(), u"2. b\n3. c\n"_s);
        numbered.remove(1);
        QCOMPARE(numbered.toString(), u"2. b\n"_s);
        BlockDocument middle(u"1. a\n2. b\n3. c\n"_s);
        middle.remove(1);
        QCOMPARE(middle.toString(), u"1. a\n2. c\n"_s);
    }

    // --- indent / outdent ------------------------------------------------------------------------

    void indentWithTabs()
    {
        BlockDocument doc(u"- a\n- b\n- c\n"_s);
        const EditResult r = doc.indent(1);
        QCOMPARE(doc.toString(), u"- a\n\t- b\n- c\n"_s);
        QCOMPARE(describe(r.changes), u"changed 0+2"_s);
        QCOMPARE(doc.at(1).depth, 1);
        QCOMPARE(doc.at(1).parent, 0);
        doc.indent(2);
        QCOMPARE(doc.toString(), u"- a\n\t- b\n\t- c\n"_s);
        QVERIFY(!doc.indent(0).changed());
        QVERIFY(!doc.indent(1).changed()); // no previous sibling
    }

    void indentFollowsSpaceStyle()
    {
        BlockDocument doc(u"- a\n  - x\n- b\n"_s);
        doc.indent(2);
        QCOMPARE(doc.toString(), u"- a\n  - x\n  - b\n"_s);
        BlockDocument fresh(u"- a\n  - x\n- b\n- c\n"_s);
        fresh.indent(3);
        QCOMPARE(fresh.toString(), u"- a\n  - x\n- b\n  - c\n"_s);
    }

    void indentWholeSubtree()
    {
        BlockDocument doc(u"- a\n- b\n\t- b1\n\t  ciąg\n"_s);
        doc.indent(1);
        QCOMPARE(doc.toString(), u"- a\n\t- b\n\t\t- b1\n\t\t  ciąg\n"_s);
        QCOMPARE(doc.at(2).depth, 2);
    }

    void indentRenumbers()
    {
        BlockDocument doc(u"1. a\n2. b\n3. c\n"_s);
        doc.indent(1);
        QCOMPARE(doc.toString(), u"1. a\n\t1. b\n2. c\n"_s);
        doc.indent(2);
        QCOMPARE(doc.toString(), u"1. a\n\t1. b\n\t2. c\n"_s);
    }

    void indentConvertsParagraphs()
    {
        BlockDocument doc(u"- a\n\nAkapit\n"_s);
        const EditResult r = doc.indent(1);
        QCOMPARE(doc.toString(), u"- a\n\n\t- Akapit\n"_s);
        QCOMPARE(describe(r.changes), u"changed 0+2"_s);
        BlockDocument alone(u"Akapit\ndruga linia\n"_s);
        alone.indent(0);
        QCOMPARE(alone.toString(), u"- Akapit\n  druga linia\n"_s);
        QVERIFY(!BlockDocument(u"---\n"_s).indent(0).changed());
    }

    void outdentInPlace()
    {
        BlockDocument doc(u"- a\n\t- b\n\t- c\n"_s);
        const EditResult r = doc.outdent(1);
        QCOMPARE(doc.toString(), u"- a\n- b\n\t- c\n"_s);
        QCOMPARE(describe(r.changes), u"changed 0+3"_s);
        QCOMPARE(doc.at(1).depth, 0);
        QCOMPARE(doc.at(2).parent, 1);
        QVERIFY(!doc.outdent(1).changed());
    }

    void outdentSubtreeAndNumbering()
    {
        BlockDocument doc(u"- p\n  - x\n    - x1\n  - y\n"_s);
        doc.outdent(1);
        QCOMPARE(doc.toString(), u"- p\n- x\n  - x1\n  - y\n"_s);
        BlockDocument numbered(u"1. a\n\t1. x\n\t2. y\n\t3. z\n"_s);
        numbered.outdent(2);
        QCOMPARE(numbered.toString(), u"1. a\n\t1. x\n2. y\n\t1. z\n"_s);
    }

    // --- move ------------------------------------------------------------------------------------

    void moveSubtrees()
    {
        BlockDocument doc(u"- a\n\t- a1\n- b\n- c\n"_s);
        EditResult r = doc.moveUp(2);
        QCOMPARE(doc.toString(), u"- b\n- a\n\t- a1\n- c\n"_s);
        QCOMPARE(describe(r.changes), u"moved 2+1->0"_s);
        QCOMPARE(r.focus, 0);
        r = doc.moveDown(0);
        QCOMPARE(doc.toString(), u"- a\n\t- a1\n- b\n- c\n"_s);
        QCOMPARE(describe(r.changes), u"moved 1+2->0"_s);
        QCOMPARE(r.focus, 2);
        QVERIFY(!doc.moveUp(0).changed());
        QVERIFY(!doc.moveUp(1).changed()); // first child
        QVERIFY(!doc.moveDown(3).changed());
    }

    void moveKeepsSeparatorsInPlace()
    {
        BlockDocument doc(u"Akapit 1\n\nAkapit 2\n"_s);
        doc.moveDown(0);
        QCOMPARE(doc.toString(), u"Akapit 2\n\nAkapit 1\n"_s);
        BlockDocument noFinal(u"- a\n- b"_s);
        noFinal.moveUp(1);
        QCOMPARE(noFinal.toString(), u"- b\n- a"_s);
        BlockDocument crlf(u"# T\r\n\r\n- x\r\n- y\r\n"_s);
        crlf.moveUp(2);
        QCOMPARE(crlf.toString(), u"# T\r\n\r\n- y\r\n- x\r\n"_s);
    }

    void moveNormalisesSiblingIndentation()
    {
        BlockDocument doc(u"- p\n   - x\n  - y\n"_s);
        doc.moveUp(2);
        QCOMPARE(doc.toString(), u"- p\n   - y\n  - x\n"_s);
        QCOMPARE(doc.at(1).parent, 0);
        QCOMPARE(doc.at(2).parent, 0);
    }

    void moveRenumbers()
    {
        BlockDocument doc(u"1. pierwszy\n2. drugi\n"_s);
        doc.moveUp(1);
        QCOMPARE(doc.toString(), u"1. drugi\n2. pierwszy\n"_s);
    }

    void moveMixedTopLevelBlocks()
    {
        BlockDocument doc(u"# Tytuł\n\n- a\n- b\n\nAkapit\n"_s);
        doc.moveUp(3);
        QCOMPARE(doc.toString(), u"# Tytuł\n\n- a\n\nAkapit\n\n- b\n"_s);
        QCOMPARE(entries(doc), QStringList({u"h:0:|# Tytuł"_s, u"li:0:- |a"_s, u"p:0:|Akapit"_s, u"li:0:- |b"_s}));
    }

    // --- ranges (a block selection) ----------------------------------------------------------------

    void rangeTops()
    {
        const BlockDocument doc(u"---\na: 1\n---\n- a\n\t- b\n\t\t- c\n\t- d\n- e\n"_s);
        QCOMPARE(doc.rangeTops(1, 5), QList<int>({1, 5}));
        QCOMPARE(doc.rangeTops(3, 5), QList<int>({3, 4, 5}));
        QCOMPARE(doc.rangeTops(0, 1), QList<int>({1}));
        QCOMPARE(doc.rangeTops(2, 1), QList<int>());
        QCOMPARE(doc.rangeTops(-1, 3), QList<int>());
        QCOMPARE(doc.rangeTops(4, 99), QList<int>());
    }

    void removeRanges()
    {
        BlockDocument doc(u"- a\n\t- a1\n- b\n- c\n"_s);
        const QList<quint64> before = uids(doc);
        EditResult r = doc.removeRange(1, 2);
        QCOMPARE(doc.toString(), u"- a\n- c\n"_s);
        QCOMPARE(describe(r.changes), u"removed 1+2, changed 0+1"_s);
        QString why;
        QVERIFY2(changesReplay(before, uids(doc), r.changes, &why), qPrintable(why));
        QCOMPARE(r.focus, 0);
        // A parent goes with its whole subtree, also when only it is in the range.
        BlockDocument tree(u"- a\n\t- a1\n\t- a2\n- b\n"_s);
        tree.removeRange(0, 0);
        QCOMPARE(tree.toString(), u"- b\n"_s);
        BlockDocument numbered(u"1. a\n2. b\n3. c\n4. d\n"_s);
        numbered.removeRange(1, 2);
        QCOMPARE(numbered.toString(), u"1. a\n2. d\n"_s);
        BlockDocument nested(u"1. a\n\t1. x\n\t2. y\n\t3. z\n2. b\n"_s);
        nested.removeRange(2, 4);
        QCOMPARE(nested.toString(), u"1. a\n\t1. x\n"_s);
        BlockDocument paras(u"Akapit 1\n\nAkapit 2\n\nAkapit 3\n"_s);
        r = paras.removeRange(1, 1);
        QCOMPARE(paras.toString(), u"Akapit 1\n\nAkapit 3\n"_s);
        BlockDocument all(u"Akapit 1\n\n- a\n"_s);
        r = all.removeRange(0, 1);
        QCOMPARE(all.toString(), QString());
        QCOMPARE(r.focus, -1);
        BlockDocument noFinal(u"- a\n- b\n- c"_s);
        noFinal.removeRange(1, 2);
        QCOMPARE(noFinal.toString(), u"- a"_s);
        BlockDocument crlf(u"Zażółć\r\n\r\n- gęślą\r\n- jaźń\r\n"_s);
        crlf.removeRange(1, 1);
        QCOMPARE(crlf.toString(), u"Zażółć\r\n\r\n- jaźń\r\n"_s);
        // A paragraph that would join the list before it gets its blank line.
        BlockDocument join(u"- a\n- b\n\nAkapit\n"_s);
        join.removeRange(1, 1);
        QCOMPARE(join.toString(), u"- a\n\nAkapit\n"_s);
        QVERIFY(!join.removeRange(1, 0).changed());
        QVERIFY(!join.removeRange(0, 5).changed());
    }

    void indentRanges()
    {
        BlockDocument doc(u"- a\n- b\n- c\n- d\n"_s);
        const QList<quint64> before = uids(doc);
        const EditResult r = doc.indentRange(1, 2);
        QCOMPARE(doc.toString(), u"- a\n\t- b\n\t- c\n- d\n"_s);
        QString why;
        QVERIFY2(changesReplay(before, uids(doc), r.changes, &why), qPrintable(why));
        QCOMPARE(r.focus, 1);
        // All or nothing: the first item of a list has no previous sibling.
        BlockDocument first(u"- a\n- b\n- c\n"_s);
        QVERIFY(!first.indentRange(0, 1).changed());
        QCOMPARE(first.toString(), u"- a\n- b\n- c\n"_s);
        BlockDocument nestedFirst(u"- a\n\t- b\n\t- c\n- d\n"_s);
        QVERIFY(!nestedFirst.indentRange(1, 3).changed());
        QCOMPARE(nestedFirst.toString(), u"- a\n\t- b\n\t- c\n- d\n"_s);
        // Each top item one level deeper, also in a range rising through levels.
        BlockDocument rising(u"- a\n\t- b\n\t- c\n- d\n- e\n"_s);
        QVERIFY(rising.indentRange(2, 3).changed());
        QCOMPARE(rising.toString(), u"- a\n\t- b\n\t\t- c\n\t- d\n- e\n"_s);
        // Children come along; numbering follows.
        BlockDocument subtree(u"- a\n- b\n  - b1\n- c\n"_s);
        subtree.indentRange(1, 3);
        QCOMPARE(subtree.toString(), u"- a\n  - b\n    - b1\n  - c\n"_s);
        BlockDocument numbered(u"1. a\n2. b\n3. c\n4. d\n"_s);
        numbered.indentRange(1, 2);
        QCOMPARE(numbered.toString(), u"1. a\n\t1. b\n\t2. c\n2. d\n"_s);
        // A paragraph after a non-list block cannot go deeper: nothing changes.
        BlockDocument para(u"# H\n\nAkapit\n"_s);
        QVERIFY(!para.indentRange(1, 1).changed());
        QCOMPARE(para.toString(), u"# H\n\nAkapit\n"_s);
        // A paragraph after a list item becomes its child (the outline's Tab).
        BlockDocument outline(u"- a\n\nAkapit\n"_s);
        QVERIFY(outline.indentRange(1, 1).changed());
        QCOMPARE(outline.toString(), u"- a\n\n\t- Akapit\n"_s);
    }

    void outdentRanges()
    {
        BlockDocument doc(u"- a\n\t- b\n\t- c\n\t- d\n"_s);
        const QList<quint64> before = uids(doc);
        const EditResult r = doc.outdentRange(1, 2);
        QCOMPARE(doc.toString(), u"- a\n- b\n- c\n\t- d\n"_s);
        QString why;
        QVERIFY2(changesReplay(before, uids(doc), r.changes, &why), qPrintable(why));
        QCOMPARE(entries(doc), QStringList({u"li:0:- |a"_s, u"li:0:- |b"_s, u"li:0:- |c"_s, u"li:1:→- |d"_s}));
        BlockDocument top(u"- a\n- b\n"_s);
        QVERIFY(!top.outdentRange(0, 1).changed());
        // Items that cannot move out stay; the others do, in order.
        BlockDocument mixed(u"- a\n\t- b\n- c\n"_s);
        QVERIFY(mixed.outdentRange(1, 2).changed());
        QCOMPARE(mixed.toString(), u"- a\n- b\n- c\n"_s);
        BlockDocument numbered(u"1. a\n\t1. x\n\t2. y\n"_s);
        numbered.outdentRange(1, 2);
        QCOMPARE(numbered.toString(), u"1. a\n2. x\n3. y\n"_s);
    }

    void moveRanges()
    {
        BlockDocument doc(u"- a\n- b\n- c\n- d\n"_s);
        QList<quint64> before = uids(doc);
        EditResult r = doc.moveRangeUp(2, 3);
        QCOMPARE(doc.toString(), u"- a\n- c\n- d\n- b\n"_s);
        QCOMPARE(describe(r.changes), u"moved 2+2->1"_s);
        QCOMPARE(r.focus, 1);
        QString why;
        QVERIFY2(changesReplay(before, uids(doc), r.changes, &why), qPrintable(why));
        before = uids(doc);
        r = doc.moveRangeDown(1, 2);
        QCOMPARE(doc.toString(), u"- a\n- b\n- c\n- d\n"_s);
        QVERIFY2(changesReplay(before, uids(doc), r.changes, &why), qPrintable(why));
        QCOMPARE(r.focus, 2);
        QVERIFY(!doc.moveRangeUp(0, 1).changed());
        QVERIFY(!doc.moveRangeDown(2, 3).changed());
        // With subtrees.
        BlockDocument tree(u"- a\n- b\n\t- b1\n- c\n- d\n"_s);
        tree.moveRangeDown(1, 3);
        QCOMPARE(tree.toString(), u"- a\n- d\n- b\n\t- b1\n- c\n"_s);
        // Not consecutive siblings (rising through levels): nothing.
        BlockDocument rising(u"- a\n\t- b\n- c\n- d\n"_s);
        QVERIFY(!rising.moveRangeUp(1, 2).changed());
        QVERIFY(!rising.moveRangeDown(1, 2).changed());
        // Ordered lists are renumbered, separators stay in place.
        BlockDocument numbered(u"1. a\n2. b\n3. c\n"_s);
        numbered.moveRangeUp(1, 2);
        QCOMPARE(numbered.toString(), u"1. b\n2. c\n3. a\n"_s);
        BlockDocument paras(u"Akapit 1\n\nAkapit 2\n\nAkapit 3\n"_s);
        paras.moveRangeDown(0, 1);
        QCOMPARE(paras.toString(), u"Akapit 3\n\nAkapit 1\n\nAkapit 2\n"_s);
        BlockDocument crlf(u"# T\r\n\r\n- x\r\n- y\r\n- z\r\n"_s);
        crlf.moveRangeUp(2, 3);
        QCOMPARE(crlf.toString(), u"# T\r\n\r\n- y\r\n- z\r\n- x\r\n"_s);
        // The frontmatter never moves and nothing goes above it.
        BlockDocument pinned(u"---\na: 1\n---\n- x\n- y\n"_s);
        QVERIFY(!pinned.moveRangeUp(1, 2).changed());
        QVERIFY(!pinned.moveRangeUp(0, 2).changed());
        QVERIFY(pinned.moveRangeDown(0, 1).changed());
        QCOMPARE(pinned.toString(), u"---\na: 1\n---\n- y\n- x\n"_s);
    }

    void rangesKeepUntouchedBytes()
    {
        // Blocks outside the range keep their exact bytes (mixed indentation, trailing spaces).
        const QString head = u"Wstęp  \n\n"_s;
        const QString tail = u"\n\nKoniec z\u00a0twardą spacją \t\n"_s;
        BlockDocument doc(head + u"- a\n  - b\n- c\n- d"_s + tail);
        doc.moveRangeDown(1, 2);
        QVERIFY(doc.toString().startsWith(head));
        QVERIFY(doc.toString().endsWith(tail));
        doc.indentRange(3, 3);
        QVERIFY(doc.toString().startsWith(head));
        QVERIFY(doc.toString().endsWith(tail));
        doc.removeRange(1, 1);
        QVERIFY(doc.toString().startsWith(head));
        QVERIFY(doc.toString().endsWith(tail));
    }

    void frontmatterStaysAtTheTop()
    {
        // Review regression: the YAML frontmatter and Logseq page properties only work at the very
        // top, so nothing may move above them and they never move down.
        const QString src = u"---\na: 1\n---\ntype:: plan\n\n- x\n- y\n"_s;
        BlockDocument up(src);
        QVERIFY(!up.moveUp(2).changed());
        QVERIFY(!up.moveUp(1).changed());
        QVERIFY(!up.moveDown(0).changed());
        QVERIFY(!up.moveDown(1).changed());
        QCOMPARE(up.toString(), src);
        BlockDocument first(src);
        const EditResult r = first.insertAfter(-1, u"nowy"_s, 0);
        QCOMPARE(first.toString(), u"---\na: 1\n---\ntype:: plan\n\n- nowy\n- x\n- y\n"_s);
        QCOMPARE(r.focus, 2);
        BlockDocument between(src);
        between.insertAfter(0, u"akapit"_s, 0, false);
        QCOMPARE(between.toString(), u"---\na: 1\n---\ntype:: plan\n\nakapit\n\n- x\n- y\n"_s);
        BlockDocument item(src);
        item.insertAfter(0, u"punkt"_s, 0);
        QCOMPARE(item.toString(), u"---\na: 1\n---\ntype:: plan\n\n- punkt\n- x\n- y\n"_s);
        // Moves below the frontmatter still work.
        BlockDocument below(src);
        QVERIFY(below.moveUp(3).changed());
        QCOMPARE(below.toString(), u"---\na: 1\n---\ntype:: plan\n\n- y\n- x\n"_s);
    }

    void positionalKindsFollowEdits()
    {
        // Page properties are only page properties at the top: the model follows the text when an
        // edit changes what comes before them.
        BlockDocument doc(u"---\na: 1\n---\ntype:: plan\n\nTekst\n"_s);
        QCOMPARE(doc.at(1).kind, BlockKind::Frontmatter);
        doc.setBody(0, u"Wstęp"_s);
        QCOMPARE(doc.toString(), u"Wstęp\n\ntype:: plan\n\nTekst\n"_s);
        QCOMPARE(entries(doc), entries(BlockDocument(doc.toString())));
        BlockDocument removed(u"Wstęp\n\nkey:: value\n\n- a\n"_s);
        QCOMPARE(removed.at(1).kind, BlockKind::Paragraph);
        const EditResult r = removed.remove(0);
        QCOMPARE(removed.toString(), u"key:: value\n\n- a\n"_s);
        QCOMPARE(removed.at(0).kind, BlockKind::Frontmatter);
        QCOMPARE(describe(r.changes), u"removed 0+1, changed 0+1"_s);
        QCOMPARE(entries(removed), entries(BlockDocument(removed.toString())));
    }

    void ruleNeverOpensFrontmatter()
    {
        // Review regression: a `---` rule that becomes the first line, with another `---` line
        // below it, would turn everything between them into YAML frontmatter on reload.
        BlockDocument moved(u"Wstęp\n\n---\n\nTytuł\n---\n"_s);
        QCOMPARE(moved.at(1).kind, BlockKind::Rule);
        QVERIFY(moved.moveUp(1).changed());
        QCOMPARE(moved.toString(), u"\n---\n\nWstęp\n\nTytuł\n---\n"_s);
        QCOMPARE(entries(moved), entries(BlockDocument(moved.toString())));
        QCOMPARE(moved.at(0).line, 1);
        BlockDocument typed(u"Akapit\n\n- a\n\n***\n"_s);
        typed.setBody(2, u"---"_s);
        typed.setBody(0, u"---"_s);
        QCOMPARE(typed.toString(), u"\n---\n\n- a\n\n---\n"_s);
        QCOMPARE(entries(typed), entries(BlockDocument(typed.toString())));
        BlockDocument removed(u"Wstęp\n\n---\n\nTekst\n\n---\n"_s);
        removed.remove(0);
        QCOMPARE(removed.toString(), u"\n---\n\nTekst\n\n---\n"_s);
        QCOMPARE(entries(removed), entries(BlockDocument(removed.toString())));
        // A real frontmatter stays one.
        BlockDocument fm(u"---\na: 1\n---\n\nTekst\n"_s);
        fm.setBody(1, u"Inny tekst"_s);
        QCOMPARE(fm.toString(), u"---\na: 1\n---\n\nInny tekst\n"_s);
    }

    void indentedBlocksAfterListsStayTopLevel()
    {
        // Review regression: an indented paragraph after a list item (e.g. the text after the
        // cursor when splitting "# H" before the space) would continue that item on reload.
        BlockDocument doc(u"# H\n"_s);
        doc.split(0, 1);
        QCOMPARE(doc.toString(), u"#\n H\n"_s);
        doc.convertToList(0);
        QCOMPARE(doc.toString(), u"- #\n\nH\n"_s);
        QCOMPARE(entries(doc), entries(BlockDocument(doc.toString())));
        BlockDocument moved(u"  Wcięty akapit\n  druga linia\n\n- a\n"_s);
        moved.moveDown(0);
        QCOMPARE(moved.toString(), u"- a\n\nWcięty akapit\ndruga linia\n"_s);
        QCOMPARE(entries(moved), entries(BlockDocument(moved.toString())));
    }

    void splitDropsEmptyEdgeLines()
    {
        // Enter on an empty line of a multi-line block starts the new block there instead of
        // leaving blank lines at the edges of both blocks.
        BlockDocument doc(u"- a\n\n  b\n"_s);
        QCOMPARE(doc.at(0).body, u"a\n\nb"_s);
        doc.split(0, 2);
        QCOMPARE(doc.toString(), u"- a\n- b\n"_s);
        QCOMPARE(entries(doc), entries(BlockDocument(doc.toString())));
        BlockDocument para(u"Setext\n===\n"_s);
        para.split(0, 6);
        QCOMPARE(para.toString(), u"Setext\n\n===\n"_s);
        QCOMPARE(entries(para), entries(BlockDocument(para.toString())));
    }

    // --- tasks -----------------------------------------------------------------------------------

    void toggleTasks()
    {
        BlockDocument doc(u"- [ ] a\n- b\n"_s);
        EditResult r = doc.toggleTask(0, Today);
        QCOMPARE(doc.toString(), u"- [x] a ✅ 2026-10-14\n- b\n"_s);
        QCOMPARE(describe(r.changes), u"changed 0+1"_s);
        QCOMPARE(doc.at(0).taskStatus, TaskStatus::Done);
        doc.toggleTask(1, Today);
        QCOMPARE(doc.toString(), u"- [x] a ✅ 2026-10-14\n- [ ] b\n"_s);
        doc.setTaskStatus(1, TaskStatus::Doing, Today);
        QCOMPARE(doc.at(1).taskStatus, TaskStatus::Doing);
        BlockDocument para(u"Zrób to\n"_s);
        para.setTaskStatus(0, TaskStatus::Doing, Today);
        QCOMPARE(para.toString(), u"- [/] Zrób to\n"_s);
        QCOMPARE(para.at(0).kind, BlockKind::ListItem);
        QVERIFY(!BlockDocument(u"```\n- [ ] x\n```"_s).toggleTask(0, Today).changed());
    }

    void recurringTaskInsertsBlock()
    {
        BlockDocument doc(u"- [ ] Podlać 🔁 every day 📅 2026-10-14\n- inne\n"_s);
        const EditResult r = doc.toggleTask(0, Today);
        QCOMPARE(
                doc.toString(),
                u"- [ ] Podlać 🔁 every day 📅 2026-10-15\n- [x] Podlać 🔁 every day 📅 2026-10-14 ✅ 2026-10-14\n- inne\n"_s);
        QCOMPARE(describe(r.changes), u"inserted 0+1, changed 1+1"_s);
        QCOMPARE(r.focus, 1);
        QCOMPARE(doc.at(0).taskStatus, TaskStatus::Todo);
        QCOMPARE(doc.at(1).taskStatus, TaskStatus::Done);
    }

    void recurringTaskInQuoteStaysOneBlock()
    {
        BlockDocument doc(u"> - [ ] x 🔁 every day 📅 2026-10-14\n"_s);
        QCOMPARE(doc.at(0).kind, BlockKind::Quote);
        doc.toggleTask(0, Today);
        QCOMPARE(doc.toString(),
                 u"> - [ ] x 🔁 every day 📅 2026-10-15\n> - [x] x 🔁 every day 📅 2026-10-14 ✅ 2026-10-14\n"_s);
        QCOMPARE(doc.count(), 1);
    }

    void tasksInsideCallouts()
    {
        BlockDocument doc(u"> [!todo] Dziś\n> - [ ] a\n"_s);
        QVERIFY(!doc.toggleTask(0, Today).changed());
        doc.toggleTask(0, Today, 1);
        QCOMPARE(doc.toString(), u"> [!todo] Dziś\n> - [x] a ✅ 2026-10-14\n"_s);
    }

    // --- block ids / conversion ------------------------------------------------------------------

    void ensureBlockIds()
    {
        BlockDocument doc(u"- a\n- b ^istn\n"_s);
        QCOMPARE(doc.ensureBlockId(1).id, u"istn"_s);
        const BlockIdResult r = doc.ensureBlockId(0);
        QVERIFY(QRegularExpression(u"^[a-z0-9]{6}$"_s).match(r.id).hasMatch());
        QCOMPARE(doc.toString(), u"- a ^"_s + r.id + u"\n- b ^istn\n"_s);
        QCOMPARE(describe(r.edit.changes), u"changed 0+1"_s);
        QCOMPARE(doc.at(0).blockId, r.id);
        QCOMPARE(doc.ensureBlockId(0).id, r.id);
        BlockDocument code(u"```\nx\n```\nPo\n"_s);
        const BlockIdResult c = code.ensureBlockId(0);
        QCOMPARE(code.toString(), u"```\nx\n```\n^"_s + c.id + u"\nPo\n"_s);
        const ParsedNote n = parseNote(u"a.md"_s, code.toString());
        QCOMPARE(n.blocks[n.blockIds.value(c.id)].kind, BlockKind::Code);
        QCOMPARE(n.blocks.last().text, u"Po"_s);
        QVERIFY(BlockDocument(u"---\na: 1\n---\n"_s).ensureBlockId(0).id.isEmpty());
        // Ids used elsewhere in the vault are avoided too.
        BlockDocument other(u"- x\n"_s);
        int asked = 0;
        const BlockIdResult avoided = other.ensureBlockId(0, [&](const QString &) { return ++asked < 4; });
        QCOMPARE(asked, 4);
        QVERIFY(!avoided.id.isEmpty());
    }

    void convertToList()
    {
        BlockDocument doc(u"Akapit\ndruga\n"_s);
        const EditResult r = doc.convertToList(0);
        QCOMPARE(doc.toString(), u"- Akapit\n  druga\n"_s);
        QCOMPARE(describe(r.changes), u"changed 0+1"_s);
        BlockDocument code(u"```\nx\n\ny\n```\n"_s);
        code.convertToList(0);
        QCOMPARE(code.toString(), u"- ```\n  x\n\n  y\n  ```\n"_s);
        QCOMPARE(code.at(0).kind, BlockKind::ListItem);
        BlockDocument heading(u"# T\n\nPo\n"_s);
        heading.convertToList(0);
        QCOMPARE(heading.toString(), u"- # T\n\nPo\n"_s);
        QVERIFY(!BlockDocument(u"***\n"_s).convertToList(0).changed());
        QVERIFY(!BlockDocument(u"- x\n"_s).convertToList(0).changed());
    }

    void convertToParagraph_data()
    {
        QTest::addColumn<QString>("content");
        QTest::addColumn<int>("block");
        QTest::addColumn<QString>("expected");
        QTest::addColumn<QStringList>("kinds");
        QTest::newRow("middle of a list")
                << u"- jabłka\n- gruszki\n- śliwki\n"_s << 1 << u"- jabłka\n\ngruszki\n\n- śliwki\n"_s
                << QStringList{u"li:0:- |jabłka"_s, u"p:0:|gruszki"_s, u"li:0:- |śliwki"_s};
        QTest::newRow("first item") << u"- Zażółć\n- gęślą\n"_s << 0 << u"Zażółć\n\n- gęślą\n"_s
                                    << QStringList{u"p:0:|Zażółć"_s, u"li:0:- |gęślą"_s};
        QTest::newRow("last item, no final newline")
                << u"- a\n- ostatni"_s << 1 << u"- a\n\nostatni"_s << QStringList{u"li:0:- |a"_s, u"p:0:|ostatni"_s};
        QTest::newRow("task checkbox goes too")
                << u"- [ ] Kupić mleko 📅 2026-10-16\n"_s << 0 << u"Kupić mleko 📅 2026-10-16\n"_s
                << QStringList{u"p:0:|Kupić mleko 📅 2026-10-16"_s};
        QTest::newRow("logseq task") << u"- TODO zadzwonić\n"_s << 0 << u"zadzwonić\n"_s
                                     << QStringList{u"p:0:|zadzwonić"_s};
        QTest::newRow("empty item") << u"- a\n- \n"_s << 1 << u"- a\n\n\n"_s << QStringList{u"li:0:- |a"_s, u"p:0:|"_s};
        QTest::newRow("children move out")
                << u"- rodzic\n\t- dziecko\n\t\t- wnuk\n- dalej\n"_s << 0
                << u"rodzic\n\n- dziecko\n\t- wnuk\n- dalej\n"_s
                << QStringList{u"p:0:|rodzic"_s, u"li:0:- |dziecko"_s, u"li:1:→- |wnuk"_s, u"li:0:- |dalej"_s};
        QTest::newRow("children with spaces") << u"- a\n  - b\n    - c\n"_s << 0 << u"a\n\n- b\n  - c\n"_s
                                              << QStringList{u"p:0:|a"_s, u"li:0:- |b"_s, u"li:1:  - |c"_s};
        QTest::newRow("continuation lines, crlf")
                << u"- pierwsza\r\n  druga\r\n- b\r\n"_s << 0 << u"pierwsza\r\ndruga\r\n\r\n- b\r\n"_s
                << QStringList{u"p:0:|pierwsza⏎druga"_s, u"li:0:- |b"_s};
        QTest::newRow("numbered list keeps its numbers") << u"1. a\n2. b\n3. c\n"_s << 1 << u"1. a\n\nb\n\n3. c\n"_s
                                                         << QStringList{u"li:0:1. |a"_s, u"p:0:|b"_s, u"li:0:3. |c"_s};
        QTest::newRow("numbered children join the list")
                << u"1. a\n   1. x\n   2. y\n2. b\n"_s << 0 << u"a\n\n1. x\n2. y\n3. b\n"_s
                << QStringList{u"p:0:|a"_s, u"li:0:1. |x"_s, u"li:0:2. |y"_s, u"li:0:3. |b"_s};
        QTest::newRow("heading text") << u"- # Tytuł\n- b\n"_s << 0 << u"# Tytuł\n- b\n"_s
                                      << QStringList{u"h:0:|# Tytuł"_s, u"li:0:- |b"_s};
        QTest::newRow("after frontmatter")
                << u"---\nbrulion: document\n---\n- punkt\n"_s << 1 << u"---\nbrulion: document\n---\npunkt\n"_s
                << QStringList{u"fm:0:|---⏎brulion: document⏎---"_s, u"p:0:|punkt"_s};
        QTest::newRow("after a nested item") << u"- a\n\t- a1\n- b\n"_s << 2 << u"- a\n\t- a1\n\nb\n"_s
                                             << QStringList{u"li:0:- |a"_s, u"li:1:→- |a1"_s, u"p:0:|b"_s};
    }

    void convertToParagraph()
    {
        QFETCH(QString, content);
        QFETCH(int, block);
        QFETCH(QString, expected);
        QFETCH(QStringList, kinds);
        BlockDocument doc(content);
        const QList<quint64> before = uids(doc);
        const quint64 uid = doc.at(block).uid;
        const EditResult r = doc.convertToParagraph(block);
        QVERIFY(r.changed());
        QCOMPARE(doc.toString(), expected);
        QCOMPARE(entries(doc), kinds);
        QCOMPARE(r.focus, doc.indexOfUid(uid));
        QCOMPARE(r.cursor, 0);
        QString why;
        QVERIFY2(changesReplay(before, uids(doc), r.changes, &why), qPrintable(why + u": "_s + describe(r.changes)));
        // The text parses back to the same blocks (only empty paragraphs are an in-memory state).
        if (!expected.contains(u"\n\n\n"_s))
            QCOMPARE(entries(BlockDocument(doc.toString())), kinds);
    }

    void convertToParagraphLeavesOthers()
    {
        // Nested items, paragraphs and other blocks are not list items to leave.
        for (const auto &[content, block] :
             {std::pair{u"- a\n\t- b\n"_s, 1}, std::pair{u"Akapit\n"_s, 0}, std::pair{u"# H\n"_s, 0},
              std::pair{u"---\na: 1\n---\n"_s, 0}, std::pair{u"- a\n"_s, 5}, std::pair{u"- a\n"_s, -1}}) {
            BlockDocument doc(content);
            QVERIFY2(!doc.convertToParagraph(block).changed(), qPrintable(content));
            QCOMPARE(doc.toString(), content);
        }
        // Untouched blocks keep their bytes.
        const QString src = u"*   odstępy   \r\n\r\n+ inny\r\n+ trzeci  \r\n\r\nKoniec  "_s;
        BlockDocument doc(src);
        doc.convertToParagraph(1);
        QCOMPARE(doc.toString(), u"*   odstępy   \r\n\r\ninny\r\n\r\n+ trzeci  \r\n\r\nKoniec  "_s);
        // Undo-like round trip: the paragraph made a list again is the original list item.
        BlockDocument again(u"- jeden\n- dwa\n"_s);
        again.convertToParagraph(1);
        again.convertToList(1);
        QCOMPARE(again.toString(), u"- jeden\n\n- dwa\n"_s);
    }

    void convertToParagraphNeverMakesFrontmatter()
    {
        // "+ ---" is a list item holding a rule (not a rule itself, unlike "- ---"): as the first
        // block it would become a `---` line that, with another one below, reads as YAML
        // frontmatter on reload — everything between them would turn into properties.
        for (const QString &content : {u"+ ---\n\nŻółta łódź\n\n---\n"_s, u"+ ---\r\n- b\r\n\r\n---\r\n"_s}) {
            BlockDocument doc(content);
            QCOMPARE(doc.at(0).kind, BlockKind::ListItem);
            QVERIFY(doc.convertToParagraph(0).changed());
            const QString out = doc.toString();
            QVERIFY2(!findFrontmatter(out), qPrintable(out));
            const BlockDocument reloaded(out);
            QCOMPARE(reloaded.count(), doc.count());
            for (int i = 0; i < reloaded.count(); ++i)
                QCOMPARE(reloaded.at(i).kind, doc.at(i).kind);
            QVERIFY(reloaded.at(0).kind != BlockKind::Frontmatter);
        }
    }

    // --- performance ---------------------------------------------------------------------------

    void largeDocument()
    {
        QString src;
        for (int n = 0; n < 1000; ++n) {
            src += u"## Sekcja %1\n\n- [ ] Zadanie [[Strona]] #tag 📅 2026-10-15 ^id%1\n\t- podpunkt `kod`\n\t  ciąg\n\n"_s
                           .arg(n);
            src += u"Akapit z ((abc123)) i [link](Strona%20B.md)\n\n"_s;
        }
        brulion::test::CpuTimer t;
        t.start();
        BlockDocument doc(src);
        QCOMPARE(doc.toString(), src);
        QCOMPARE(doc.count(), 4000);
        for (int k = 0; k < 20; ++k) {
            doc.setBody(1 + 4 * k, u"zmienione"_s);
            doc.split(2 + 4 * k, 3);
            doc.indent(5 + 4 * k);
        }
        QVERIFY2(t.elapsed() < 10000 * BRULION_TEST_SLOWDOWN, qPrintable(QString::number(t.elapsed())));
    }

    // --- untouched blocks stay byte-identical ----------------------------------------------------

    void untouchedBlocksKeepBytes()
    {
        const QString src =
                u"---\r\na:   1\r\n---\r\n\r\n#   Tytuł   \r\n\r\n*   odstępy\r\n\t\t*  głęboko\r\n+ inny\r\n\r\n| a |b|\r\n|-|-|\r\n\r\nKoniec  "_s;
        BlockDocument doc(src);
        QCOMPARE(doc.toString(), src);
        doc.setBody(4, u"inny tekst"_s);
        QCOMPARE(
                doc.toString(),
                u"---\r\na:   1\r\n---\r\n\r\n#   Tytuł   \r\n\r\n*   odstępy\r\n\t\t*  głęboko\r\n+ inny tekst\r\n\r\n| a |b|\r\n|-|-|\r\n\r\nKoniec  "_s);
        doc.moveUp(4);
        QCOMPARE(
                doc.toString(),
                u"---\r\na:   1\r\n---\r\n\r\n#   Tytuł   \r\n\r\n+ inny tekst\r\n*   odstępy\r\n\t\t*  głęboko\r\n\r\n| a |b|\r\n|-|-|\r\n\r\nKoniec  "_s);
    }

    // A fenced code block's lines without its fences: an unclosed one to its end, tildes too, a
    // body without fences as it is.
    void fencedCode_data()
    {
        QTest::addColumn<QString>("body");
        QTest::addColumn<QString>("code");
        QTest::newRow("closed") << u"```cpp\nint x;\nreturn x;\n```"_s << u"int x;\nreturn x;"_s;
        QTest::newRow("unclosed") << u"```\nbez końca"_s << u"bez końca"_s;
        QTest::newRow("tildes") << u"~~~\nżółw\n~~~"_s << u"żółw"_s;
        QTest::newRow("indented fences") << u"  ```\nx\n  ```"_s << u"x"_s;
        QTest::newRow("no fences") << u"zwykły tekst"_s << u"zwykły tekst"_s;
        QTest::newRow("empty") << QString() << QString();
    }
    void fencedCode()
    {
        QFETCH(QString, body);
        QFETCH(QString, code);
        QCOMPARE(markdown::fencedCode(body), code);
    }
};

QTEST_GUILESS_MAIN(TestBlockDocument)
#include "tst_markdown_blockdoc.moc"
