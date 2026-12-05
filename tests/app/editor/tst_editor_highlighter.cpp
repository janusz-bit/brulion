// MarkdownHighlighter (src/app/editor/markdownhighlighter.h) on a QTextDocument in an offscreen
// QGuiApplication: which formats land on which characters, multi-line states in source mode,
// palette colours and the fixed line height.
#include "markdownhighlighter.h"

#include <QAbstractTextDocumentLayout>
#include <QCoreApplication>
#include <QFont>
#include <QFontMetricsF>
#include <QSignalSpy>
#include <QTest>
#include <QTextBlock>
#include <QTextCursor>
#include <QTextDocument>
#include <QTextLayout>

using namespace brulion::editor;
using namespace Qt::StringLiterals;

namespace {

constexpr int NameProperty = QTextFormat::UserProperty + 1;

/// Format name at character `pos` of block `blockNumber` ("" when unformatted).
QString nameAt(const QTextDocument &doc, int blockNumber, int pos)
{
    const QTextBlock block = doc.findBlockByNumber(blockNumber);
    QString name;
    for (const QTextLayout::FormatRange &r : block.layout()->formats()) {
        if (pos >= r.start && pos < r.start + r.length)
            name = r.format.property(NameProperty).toString();
    }
    return name;
}

QTextCharFormat formatAt(const QTextDocument &doc, int blockNumber, int pos)
{
    const QTextBlock block = doc.findBlockByNumber(blockNumber);
    QTextCharFormat f;
    for (const QTextLayout::FormatRange &r : block.layout()->formats()) {
        if (pos >= r.start && pos < r.start + r.length)
            f = r.format;
    }
    return f;
}

/// Index of `needle` in block `blockNumber`.
int at(const QTextDocument &doc, int blockNumber, const QString &needle)
{
    return int(doc.findBlockByNumber(blockNumber).text().indexOf(needle));
}

} // namespace

class TestHighlighter : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void inlineFormats_data()
    {
        QTest::addColumn<QString>("text");
        QTest::addColumn<QString>("needle");
        QTest::addColumn<QString>("format");
        QTest::newRow("heading") << u"## Koszty remontu"_s << u"Koszty"_s << u"heading"_s;
        QTest::newRow("heading marker") << u"## Koszty"_s << u"##"_s << u"marker"_s;
        QTest::newRow("bold") << u"to **ważne** słowo"_s << u"ważne"_s << u"bold"_s;
        QTest::newRow("bold marker") << u"to **ważne**"_s << u"**"_s << u"marker"_s;
        QTest::newRow("italic") << u"bardzo *pochyłe* słowo"_s << u"pochyłe"_s << u"italic"_s;
        QTest::newRow("italic underscore") << u"bardzo _pochyłe_ słowo"_s << u"pochyłe"_s << u"italic"_s;
        QTest::newRow("snake_case is not italic") << u"zmienna_nazwa_tu"_s << u"nazwa"_s << QString();
        QTest::newRow("strike") << u"~~stare~~ nowe"_s << u"stare"_s << u"strike"_s;
        QTest::newRow("highlight") << u"==zaznacz=="_s << u"zaznacz"_s << u"highlight"_s;
        QTest::newRow("code") << u"kod `x = 1` tu"_s << u"x = 1"_s << u"code"_s;
        QTest::newRow("no syntax in code") << u"`#tag [[a]]`"_s << u"tag"_s << u"code"_s;
        QTest::newRow("wiki link") << u"zobacz [[Remont łazienki]]"_s << u"Remont"_s << u"link"_s;
        QTest::newRow("wiki brackets") << u"zobacz [[Remont]]"_s << u"[["_s << u"marker"_s;
        QTest::newRow("embed") << u"![[szkic.png]]"_s << u"szkic"_s << u"link"_s;
        QTest::newRow("block ref") << u"((abc123))"_s << u"abc"_s << u"blockRef"_s;
        QTest::newRow("md link text") << u"[strona](https://example.com)"_s << u"strona"_s << u"link"_s;
        QTest::newRow("md link url") << u"[strona](https://example.com)"_s << u"example"_s << u"faint"_s;
        QTest::newRow("url") << u"wejdź na https://example.com/żółw dziś"_s << u"example"_s << u"url"_s;
        QTest::newRow("tag") << u"Kupić #zakupy dziś"_s << u"zakupy"_s << u"tag"_s;
        QTest::newRow("polish tag") << u"x #żółw"_s << u"żółw"_s << u"tag"_s;
        QTest::newRow("number is no tag") << u"pozycja #1"_s << u"1"_s << QString();
        QTest::newRow("due") << u"[ ] x 📅 2026-10-16"_s << u"2026"_s << u"due"_s;
        QTest::newRow("scheduled") << u"x ⏳ 2026-10-16"_s << u"2026"_s << u"scheduled"_s;
        QTest::newRow("reminder") << u"x ⏰ 2026-10-16 09:00"_s << u"09:00"_s << u"reminder"_s;
        QTest::newRow("alarm") << u"x ⏰! 2026-10-16 07:00"_s << u"07:00"_s << u"alarm"_s;
        QTest::newRow("recurrence") << u"x 🔁 every week on Monday"_s << u"Monday"_s << u"recurrence"_s;
        QTest::newRow("done") << u"x ✅ 2026-10-14"_s << u"2026"_s << u"done"_s;
        QTest::newRow("priority") << u"x ⏫"_s << u"⏫"_s << u"priority"_s;
        QTest::newRow("block id") << u"zdanie ^abc-1"_s << u"abc"_s << u"blockId"_s;
        QTest::newRow("property") << u"status:: w toku"_s << u"status"_s << u"property"_s;
        QTest::newRow("quote marker") << u"> cytat"_s << u">"_s << u"marker"_s;
        QTest::newRow("checkbox typed") << u"[ ] zadanie"_s << u"[ ]"_s << u"marker"_s;
        QTest::newRow("comment") << u"widać %%ukryte%% dalej"_s << u"ukryte"_s << u"comment"_s;
        QTest::newRow("plain") << u"zwykły tekst ąćęłńóśźż"_s << u"tekst"_s << QString();
    }

    void inlineFormats()
    {
        QFETCH(QString, text);
        QFETCH(QString, needle);
        QFETCH(QString, format);
        QTextDocument doc;
        doc.setPlainText(text);
        MarkdownHighlighter h;
        h.attach(&doc);
        const int pos = at(doc, 0, needle);
        QVERIFY(pos >= 0);
        QCOMPARE(nameAt(doc, 0, pos), format);
    }

    void blockIdIsSmall()
    {
        // The id at the end of the edited text is a small faint mark (UX benchmark round 5: the
        // raw "^budget1" while editing); the text before it keeps its size, the characters stay.
        QTextDocument doc;
        doc.setPlainText(u"Całkowity budżet: 12 000 zł ^budget1"_s);
        MarkdownHighlighter h;
        h.attach(&doc);
        const QTextBlock block = doc.findBlockByNumber(0);
        const int id = at(doc, 0, u"^budget1"_s);
        bool small = false;
        bool textSmall = false;
        for (const QTextLayout::FormatRange &r : block.layout()->formats()) {
            const bool adjusted = r.format.property(QTextFormat::FontSizeAdjustment).toInt() == -1;
            if (id >= r.start && id < r.start + r.length)
                small = adjusted && r.format.property(NameProperty).toString() == u"blockId"_s;
            else if (r.start < id && adjusted)
                textSmall = true;
        }
        QVERIFY(small);
        QVERIFY(!textSmall);
        QCOMPARE(doc.toPlainText(), u"Całkowity budżet: 12 000 zł ^budget1"_s);
    }

    void listMarkersOnlyInSource()
    {
        QTextDocument doc;
        doc.setPlainText(u"- [ ] zadanie\n\t- dziecko"_s);
        MarkdownHighlighter h;
        h.attach(&doc);
        QCOMPARE(nameAt(doc, 0, 0), QString()); // inline mode: "- " is text
        h.setMode(u"source"_s);
        QCOMPARE(nameAt(doc, 0, 0), u"marker"_s);
        QCOMPARE(nameAt(doc, 0, 3), u"marker"_s); // checkbox
        QCOMPARE(nameAt(doc, 1, 1), u"marker"_s);
    }

    void sourceModeStates()
    {
        QTextDocument doc;
        doc.setPlainText(u"---\ntytuł: Remont\n---\n# Nagłówek\n```calc\n# nie nagłówek\n```\nPo %%komentarz\nna dwie linie%% #tag"_s);
        MarkdownHighlighter h;
        h.setMode(u"source"_s);
        h.setMonoFamily(u"monospace"_s);
        h.attach(&doc);
        QCOMPARE(nameAt(doc, 0, 0), u"fence"_s);           // ---
        QCOMPARE(nameAt(doc, 1, 0), u"property"_s);        // tytuł:
        QCOMPARE(nameAt(doc, 1, at(doc, 1, u"Remont"_s)), u"muted"_s);
        QCOMPARE(nameAt(doc, 2, 0), u"fence"_s);           // closing ---
        QCOMPARE(nameAt(doc, 3, 2), u"heading"_s);
        QCOMPARE(nameAt(doc, 4, 0), u"fence"_s);           // ```calc
        QCOMPARE(nameAt(doc, 5, 2), u"code"_s);            // not a heading inside the fence
        QVERIFY(formatAt(doc, 5, 2).fontFamilies().toStringList().contains(u"monospace"_s));
        QCOMPARE(nameAt(doc, 6, 0), u"fence"_s);
        QCOMPARE(nameAt(doc, 7, at(doc, 7, u"komentarz"_s)), u"comment"_s);
        QCOMPARE(nameAt(doc, 8, 0), u"comment"_s);
        QCOMPARE(nameAt(doc, 8, at(doc, 8, u"tag"_s)), u"tag"_s);
        // Inline mode: no frontmatter state.
        h.setMode(u"inline"_s);
        QCOMPARE(nameAt(doc, 1, 0), QString()); // "tytuł:" is plain text outside frontmatter
        QCOMPARE(nameAt(doc, 3, 2), u"heading"_s);
    }

    void codeMode()
    {
        QTextDocument doc;
        doc.setPlainText(u"a = 1 # nie komentarz\n# komentarz\n// też\nb = a * 2"_s);
        MarkdownHighlighter h;
        h.setMode(u"code"_s);
        h.attach(&doc);
        QCOMPARE(nameAt(doc, 0, 0), QString());
        QCOMPARE(nameAt(doc, 1, 2), u"comment"_s);
        QCOMPARE(nameAt(doc, 2, 0), u"comment"_s);
        QCOMPARE(nameAt(doc, 3, 0), QString());
    }

    void luauCodeMode()
    {
        // A ```luau block (CodeBlockView: "code" mode, the block's language): Luau's colours, a
        // long comment carried across lines; another language keeps the plain code colours.
        QTextDocument doc;
        doc.setPlainText(u"local n = 0 -- licznik\n--[[ długi\nkomentarz ]] brulion.command(\"x\", f)\n# not a comment"_s);
        MarkdownHighlighter h;
        h.setMode(u"code"_s);
        h.setLanguage(u"luau"_s);
        h.setPalette({{u"keyword"_s, QColor(u"#112233"_s)}, {u"string"_s, QColor(u"#445566"_s)}});
        h.attach(&doc);
        QCOMPARE(nameAt(doc, 0, 0), u"luau.keyword"_s);
        QCOMPARE(formatAt(doc, 0, 0).foreground().color(), QColor(u"#112233"_s));
        QCOMPARE(nameAt(doc, 0, at(doc, 0, u"0"_s)), u"luau.number"_s);
        QCOMPARE(nameAt(doc, 0, at(doc, 0, u"licznik"_s)), u"luau.comment"_s);
        QCOMPARE(nameAt(doc, 1, 0), u"luau.comment"_s);
        QCOMPARE(nameAt(doc, 2, 0), u"luau.comment"_s); // still inside --[[ … ]]
        QCOMPARE(nameAt(doc, 2, at(doc, 2, u"brulion.command"_s)), u"luau.builtin"_s);
        QCOMPARE(nameAt(doc, 2, at(doc, 2, u"command"_s)), u"luau.api"_s);
        QCOMPARE(nameAt(doc, 2, at(doc, 2, u"\"x\""_s)), u"luau.string"_s);
        QCOMPARE(formatAt(doc, 2, at(doc, 2, u"\"x\""_s)).foreground().color(), QColor(u"#445566"_s));
        QCOMPARE(nameAt(doc, 3, 0), QString()); // `#` is no comment in Luau
        h.setLanguage(u"python"_s);
        QCOMPARE(nameAt(doc, 0, 0), QString());
        QCOMPARE(nameAt(doc, 3, 0), u"comment"_s);
    }

    void luauFenceInSource()
    {
        // Source mode: a ```luau fence's lines are Luau, a long string spanning them included; a
        // ```js fence stays code.
        QTextDocument doc;
        doc.setPlainText(u"# Tytuł\n```luau\nlocal s = [[\nif\n]] return s\n```\n```js\nlocal x\n```\nlocal po"_s);
        MarkdownHighlighter h;
        h.setMode(u"source"_s);
        h.attach(&doc);
        QCOMPARE(nameAt(doc, 1, 0), u"fence"_s);
        QCOMPARE(nameAt(doc, 2, 0), u"luau.keyword"_s);
        QCOMPARE(nameAt(doc, 3, 0), u"luau.string"_s); // "if" inside the long string
        QCOMPARE(nameAt(doc, 4, at(doc, 4, u"return"_s)), u"luau.keyword"_s);
        QCOMPARE(nameAt(doc, 5, 0), u"fence"_s);
        QCOMPARE(nameAt(doc, 7, 0), u"code"_s);
        QCOMPARE(nameAt(doc, 9, 0), QString()); // after the fences: Markdown again
        // A ```luau fence never closed by a longer marker run: the fence's length still counts.
        doc.setPlainText(u"````lua\n-- ```\nlocal y\n````"_s);
        QCOMPARE(nameAt(doc, 1, 0), u"luau.comment"_s);
        QCOMPARE(nameAt(doc, 2, 0), u"luau.keyword"_s);
        QCOMPARE(nameAt(doc, 3, 0), u"fence"_s);
    }

    void paletteColours()
    {
        QTextDocument doc;
        doc.setPlainText(u"#tag [[link]] ⏰ 2026-10-16 09:00"_s);
        MarkdownHighlighter h;
        QSignalSpy spy(&h, &MarkdownHighlighter::paletteChanged);
        h.attach(&doc);
        h.setPalette({{u"tag"_s, QColor(u"#010203"_s)}, {u"link"_s, u"#0a0b0c"_s}, {u"reminder"_s, u"#aabbcc"_s}});
        QCOMPARE(spy.size(), 1);
        QCOMPARE(formatAt(doc, 0, 1).foreground().color(), QColor(u"#010203"_s));
        QCOMPARE(formatAt(doc, 0, at(doc, 0, u"link"_s)).foreground().color(), QColor(u"#0a0b0c"_s));
        QCOMPARE(formatAt(doc, 0, at(doc, 0, u"09:00"_s)).foreground().color(), QColor(u"#aabbcc"_s));
        QCOMPARE(formatAt(doc, 0, at(doc, 0, u"#tag"_s)).fontWeight(), int(QFont::Normal));
    }

    void lineHeight()
    {
        QTextDocument doc;
        doc.setPlainText(u"pierwsza\ndruga"_s);
        MarkdownHighlighter h;
        h.attach(&doc);
        QCOMPARE(doc.firstBlock().blockFormat().lineHeightType(), int(QTextBlockFormat::SingleHeight));
        h.setLineHeight(26);
        for (QTextBlock b = doc.begin(); b.isValid(); b = b.next()) {
            QCOMPARE(b.blockFormat().lineHeightType(), int(QTextBlockFormat::FixedHeight));
            QCOMPARE(b.blockFormat().lineHeight(), 26.0);
        }
        QVERIFY(!doc.isUndoRedoEnabled());
        // New text (TextEdit sets it with setPlainText) gets the line height too.
        doc.setPlainText(u"nowa\nzawartość\ni trzecia"_s);
        for (QTextBlock b = doc.begin(); b.isValid(); b = b.next())
            QCOMPARE(b.blockFormat().lineHeight(), 26.0);
        // Typing a line break: the new paragraph too.
        QTextCursor c(&doc);
        c.movePosition(QTextCursor::End);
        c.insertText(u"\nczwarta"_s);
        QCOMPARE(doc.lastBlock().blockFormat().lineHeight(), 26.0);
        QCOMPARE(doc.toPlainText(), u"nowa\nzawartość\ni trzecia\nczwarta"_s);
    }

    void rehighlightsWhileTyping()
    {
        QTextDocument doc;
        doc.setPlainText(u"Kupić "_s);
        MarkdownHighlighter h;
        h.attach(&doc);
        QTextCursor c(&doc);
        c.movePosition(QTextCursor::End);
        c.insertText(u"#zakupy"_s);
        QCOMPARE(nameAt(doc, 0, 7), u"tag"_s);
        h.attach(nullptr);
        QVERIFY(!h.document());
    }

    void findMatchesAreTinted()
    {
        QTextDocument document(u"plik żółw i ZOLW"_s);
        MarkdownHighlighter highlighter;
        highlighter.setDocument(&document);
        const auto tinted = [&](int at) {
            const QList<QTextLayout::FormatRange> formats = document.begin().layout()->formats();
            return std::any_of(formats.cbegin(), formats.cend(), [&](const QTextLayout::FormatRange &r) {
                return r.start <= at && at < r.start + r.length && r.format.background().style() != Qt::NoBrush;
            });
        };
        QVERIFY(!tinted(5));
        highlighter.setFindQuery(u"zolw"_s);
        QVERIFY(tinted(5));
        QVERIFY(tinted(12));
        QVERIFY(!tinted(0));
        highlighter.setFindMatchCase(true); // "ZOLW" no more, "żółw" still: diacritics are off
        QVERIFY(tinted(5));
        QVERIFY(!tinted(12));
        highlighter.setFindQuery(QString());
        QVERIFY(!tinted(5));
    }

    /// reminderChips: one shape per ⏰ / ⏰! token (none in code, other dates or with the mode off),
    /// with the token's document positions and the palette's colours; following typing and the
    /// lines before it, and gone when the token is.
    void reminderChips()
    {
        QTextDocument doc;
        doc.setTextWidth(2000);
        doc.setPlainText(
                u"Zadzwonić do mamy ⏰ 2026-11-11 18:00 📅 2026-11-12\n`⏰ 2026-11-11 09:00` w kodzie\nPobudka ⏰! 2026-11-16 05:45"_s);
        MarkdownHighlighter h;
        h.setPalette({{u"reminderBackground"_s, u"#112233"_s},
                      {u"alarmBackground"_s, u"#445566"_s},
                      {u"reminderChip"_s, u"#778899"_s},
                      {u"reminder"_s, u"#aabbcc"_s}});
        h.attach(&doc);
        QVERIFY(h.chipShapes().isEmpty()); // off by default (source mode, other editors)
        QCOMPARE(formatAt(doc, 0, at(doc, 0, u"18:00"_s)).foreground().color(), QColor(u"#aabbcc"_s));
        QSignalSpy spy(&h, &MarkdownHighlighter::chipShapesChanged);
        h.setReminderChips(true);
        QVERIFY(spy.size() >= 1);
        QList<RichTextPill> shapes = h.chipShapes();
        QCOMPARE(shapes.size(), 2);
        const int reminderFrom = at(doc, 0, u"⏰"_s);
        QCOMPARE(shapes[0].from, reminderFrom);
        QCOMPARE(shapes[0].to, reminderFrom + int(u"⏰ 2026-11-11 18:00"_s.size()));
        QCOMPARE(shapes[0].color, QColor(u"#112233"_s));
        QCOMPARE(shapes[0].kind, u"pill"_s);
        QVERIFY(shapes[0].width > 10 && shapes[0].height > 5);
        // The chip shows words in its colour; the token's own characters are invisible.
        QVERIFY(shapes[0].label.startsWith(u"⏰ "_s));
        QVERIFY(shapes[1].label.startsWith(u"🔔 "_s));
        QCOMPARE(shapes[0].textColor, QColor(u"#778899"_s));
        QCOMPARE(formatAt(doc, 0, at(doc, 0, u"18:00"_s)).foreground().color().alpha(), 0);
        QCOMPARE(nameAt(doc, 0, at(doc, 0, u"18:00"_s)), u"chip"_s);
        QCOMPARE(nameAt(doc, 0, at(doc, 0, u"📅"_s)), u"due"_s); // the other dates stay text
        const int alarmFrom = doc.findBlockByNumber(2).position() + at(doc, 2, u"⏰!"_s);
        QCOMPARE(shapes[1].from, alarmFrom);
        QCOMPARE(shapes[1].to, alarmFrom + int(u"⏰! 2026-11-16 05:45"_s.size()));
        QCOMPARE(shapes[1].color, QColor(u"#445566"_s));
        QVERIFY(shapes[1].y > shapes[0].y);

        // Typing before the token moves its chip; a line added before it moves the alarm's.
        QTextCursor c(&doc);
        c.insertText(u"Pilne: "_s);
        QCoreApplication::processEvents();
        shapes = h.chipShapes();
        QCOMPARE(shapes.size(), 2);
        QCOMPARE(shapes[0].from, reminderFrom + 7);
        QCOMPARE(shapes[1].from, alarmFrom + 7);
        c.movePosition(QTextCursor::Start);
        c.insertText(u"Nowa linia\n"_s);
        QCoreApplication::processEvents();
        shapes = h.chipShapes();
        QCOMPARE(shapes.size(), 2);
        QCOMPARE(shapes[0].from, reminderFrom + 7 + 11);
        QCOMPARE(shapes[1].from, alarmFrom + 7 + 11);

        // The reminder's time deleted: no token, no chip (the alarm's stays).
        c.setPosition(shapes[0].from);
        c.setPosition(shapes[0].to, QTextCursor::KeepAnchor);
        c.removeSelectedText();
        QCoreApplication::processEvents();
        shapes = h.chipShapes();
        QCOMPARE(shapes.size(), 1);
        QCOMPARE(shapes[0].color, QColor(u"#445566"_s));

        // Off again: none, the plain colours back.
        h.setReminderChips(false);
        QVERIFY(h.chipShapes().isEmpty());
    }

    // Where a chip is: on its token's glyphs — from the font's ascent above the baseline to its
    // descent below, less `chipInset` on each side, never less than a pixel high —, its words on
    // the baseline; the default colours without a palette.
    void reminderChipGeometry()
    {
        QTextDocument doc;
        doc.setDocumentMargin(0);
        doc.setTextWidth(2000);
        doc.setPlainText(u"Lekarz ⏰ 2026-11-11 18:00"_s);
        MarkdownHighlighter h;
        h.attach(&doc);
        h.setChipInset(2);
        h.setReminderChips(true);
        const QList<RichTextPill> shapes = h.chipShapes();
        QCOMPARE(shapes.size(), 1);
        const QTextLine line = doc.begin().layout()->lineAt(0);
        const QFontMetricsF metrics(doc.defaultFont());
        const qreal baseline = line.y() + line.ascent();
        QCOMPARE(shapes[0].x, line.cursorToX(at(doc, 0, u"⏰"_s)));
        QCOMPARE(shapes[0].y, baseline - metrics.ascent() + 2);
        QCOMPARE(shapes[0].height, metrics.ascent() + metrics.descent() - 4);
        QCOMPARE(shapes[0].baseline, baseline);
        QCOMPARE(shapes[0].color, QColor(242, 179, 61, 56));
        // An inset larger than the glyphs: still a pixel high.
        h.setChipInset(100);
        QCOMPARE(h.chipShapes().value(0).height, 1.0);
    }

    /// Source mode's text has the chips too (a line with a list's marker and task box), not in a
    /// code fence.
    void reminderChipsInSourceMode()
    {
        QTextDocument doc;
        doc.setTextWidth(2000);
        doc.setPlainText(u"---\ntags: [dom]\nnote: ⏰ 2026-11-12 07:00\n---\n- [ ] Zadzwonić ⏰ 2026-11-11 18:00 `⏰ 2026-11-11 10:00`\n```\n⏰ 2026-11-11 09:00\n```\n"_s);
        MarkdownHighlighter h;
        h.setMode(u"source"_s);
        h.attach(&doc);
        h.setReminderChips(true);
        QCoreApplication::processEvents();
        const QList<RichTextPill> shapes = h.chipShapes();
        QCOMPARE(shapes.size(), 1);
        const int from = doc.findBlockByNumber(4).position() + at(doc, 4, u"⏰"_s);
        QCOMPARE(shapes[0].from, from);
        QCOMPARE(shapes[0].to, from + int(u"⏰ 2026-11-11 18:00"_s.size()));
        QCOMPARE(h.chipStartingAt(from), shapes[0].to);
    }

    /// A chip's words: relative to chipToday in the language chipLocale, following both; the
    /// document's text stays the token's, byte for byte.
    void reminderChipLabels_data()
    {
        QTest::addColumn<QString>("line");
        QTest::addColumn<QString>("today");
        QTest::addColumn<QString>("locale");
        QTest::addColumn<QString>("label");
        QTest::newRow("jutro") << u"Zadzwonić do mamy ⏰ 2026-11-11 18:00"_s << u"2026-11-10"_s << u"pl"_s
                               << u"⏰ jutro 18:00"_s;
        QTest::newRow("dziś, budzik") << u"Pobudka ⏰! 2026-11-10 05:45 ąę"_s << u"2026-11-10"_s << u"pl"_s
                                      << u"🔔 dziś 05:45"_s;
        QTest::newRow("piątek bez godziny") << u"⏰ 2026-11-13 na początku"_s << u"2026-11-10"_s << u"pl"_s
                                            << u"⏰ pt 13 lis"_s;
        QTest::newRow("tomorrow") << u"Call mum ⏰ 2026-11-11 18:00"_s << u"2026-11-10"_s << u"en"_s
                                  << u"⏰ tomorrow 18:00"_s;
        QTest::newRow("obsidian-reminder") << u"Spotkanie (@2026-11-11 09:30)"_s << u"2026-11-10"_s << u"pl"_s
                                           << u"⏰ jutro 09:30"_s;
        QTest::newRow("no day") << u"Call ⏰ 2026-11-11 18:00"_s << QString() << u"en"_s
                                << u"⏰ Nov 11, 2026 18:00"_s;
    }
    void reminderChipLabels()
    {
        QFETCH(QString, line);
        QFETCH(QString, today);
        QFETCH(QString, locale);
        QFETCH(QString, label);
        QTextDocument doc;
        doc.setTextWidth(2000);
        doc.setPlainText(line);
        MarkdownHighlighter h;
        h.setChipToday(today);
        h.setChipLocale(locale);
        h.setReminderChips(true);
        h.attach(&doc);
        QCoreApplication::processEvents();
        const QList<RichTextPill> shapes = h.chipShapes();
        QCOMPARE(shapes.size(), 1);
        QCOMPARE(shapes[0].label, label);
        QCOMPARE(doc.toPlainText(), line);
        // As wide as its words (the layout's own widths: a pixel either way).
        const qreal words = QFontMetricsF(doc.defaultFont()).horizontalAdvance(label);
        QVERIFY2(std::abs(shapes[0].width - words) <= 2,
                 qPrintable(u"%1 vs %2"_s.arg(shapes[0].width).arg(words)));
        // Its baseline is the line's: the words stand where the text would.
        const QTextLine first = doc.firstBlock().layout()->lineAt(0);
        QCOMPARE(shapes[0].baseline, doc.firstBlock().layout()->position().y() + first.y() + first.ascent());
    }

    /// A new day or language: new words, the same text.
    void reminderChipFollowsDayAndLanguage()
    {
        QTextDocument doc;
        doc.setTextWidth(2000);
        const QString line = u"Zadzwonić ⏰ 2026-11-11 18:00 #telefon"_s;
        doc.setPlainText(line);
        MarkdownHighlighter h;
        h.setChipToday(u"2026-11-10"_s);
        h.setReminderChips(true);
        h.attach(&doc);
        QCoreApplication::processEvents();
        QCOMPARE(h.chipShapes().value(0).label, u"⏰ jutro 18:00"_s);
        h.setChipToday(u"2026-11-11"_s); // midnight
        QCoreApplication::processEvents();
        QCOMPARE(h.chipShapes().value(0).label, u"⏰ dziś 18:00"_s);
        h.setChipLocale(u"en"_s);
        QCoreApplication::processEvents();
        QCOMPARE(h.chipShapes().value(0).label, u"⏰ today 18:00"_s);
        QCOMPARE(doc.toPlainText(), line);
        // A larger font lays the chip out again for its words' new width.
        QFont big = doc.defaultFont();
        big.setPointSizeF(big.pointSizeF() * 2);
        doc.setDefaultFont(big);
        QCoreApplication::processEvents();
        QCoreApplication::processEvents();
        const qreal words = QFontMetricsF(big).horizontalAdvance(u"⏰ today 18:00"_s);
        QVERIFY2(std::abs(h.chipShapes().value(0).width - words) <= 3,
                 qPrintable(u"%1 vs %2"_s.arg(h.chipShapes().value(0).width).arg(words)));
    }

    /// The token never wraps inside: a line too narrow for it moves the whole chip to the next one.
    void reminderChipNeverWraps()
    {
        QTextDocument doc;
        doc.setPlainText(u"Zadzwonić do mamy ⏰ 2026-11-11 18:00 i do taty"_s);
        MarkdownHighlighter h;
        h.setChipToday(u"2026-11-10"_s);
        h.setReminderChips(true);
        h.attach(&doc);
        const QFontMetricsF metrics(doc.defaultFont());
        // Room for the text and half of the chip's words: they go on the next line, whole.
        doc.setTextWidth(metrics.horizontalAdvance(u"Zadzwonić do mamy ⏰ jutro"_s));
        QCoreApplication::processEvents();
        const QList<RichTextPill> shapes = h.chipShapes();
        QCOMPARE(shapes.size(), 1);
        const QTextLayout *layout = doc.firstBlock().layout();
        QVERIFY(layout->lineCount() >= 2);
        QCOMPARE(layout->lineForTextPosition(shapes[0].from).lineNumber(),
                 layout->lineForTextPosition(shapes[0].to - 1).lineNumber());
        QVERIFY(shapes[0].y > layout->lineAt(0).y());
    }

    /// The caret over a chip as one unit: the chip ending / starting at a position, the one a
    /// position is inside of; none with the chips off, at other positions, on other lines.
    void reminderChipUnits()
    {
        QTextDocument doc;
        doc.setTextWidth(2000);
        doc.setPlainText(u"Żółw ⏰ 2026-11-11 18:00 i ⏰! 2026-11-12 06:00\nDruga linia ⏰ 2026-11-13"_s);
        MarkdownHighlighter h;
        h.attach(&doc);
        const int from = at(doc, 0, u"⏰"_s);
        const int to = from + int(u"⏰ 2026-11-11 18:00"_s.size());
        QCOMPARE(h.chipEndingAt(to), -1); // off
        h.setReminderChips(true);
        QCOMPARE(h.chipEndingAt(to), from);
        QCOMPARE(h.chipStartingAt(from), to);
        QCOMPARE(h.chipFromAround(from + 1), from);
        QCOMPARE(h.chipToAround(to - 1), to);
        QCOMPARE(h.chipFromAround(from), -1);
        QCOMPARE(h.chipFromAround(to), -1);
        QCOMPARE(h.chipStartingAt(from + 1), -1);
        QCOMPARE(h.chipEndingAt(to + 1), -1);
        const int alarm = at(doc, 0, u"⏰!"_s);
        QCOMPARE(h.chipStartingAt(alarm), alarm + int(u"⏰! 2026-11-12 06:00"_s.size()));
        const QTextBlock second = doc.findBlockByNumber(1);
        const int third = second.position() + at(doc, 1, u"⏰"_s);
        QCOMPARE(h.chipStartingAt(third), third + int(u"⏰ 2026-11-13"_s.size()));
        QCOMPARE(h.chipEndingAt(second.position()), -1);
        QCOMPARE(h.chipFromAround(-1), -1);
        QCOMPARE(h.chipFromAround(100000), -1);
    }
};

QTEST_MAIN(TestHighlighter)
#include "tst_editor_highlighter.moc"
