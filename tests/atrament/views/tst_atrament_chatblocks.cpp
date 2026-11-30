// The AI chat's messages as Atrament draws them (docs/ATRAMENT.md "The views in Atrament (M3)", step
// 11; views/atrament/chatblocks.h): a message's Markdown read into blocks — paragraphs, headings,
// list items with their depth and marker (a task's box in its text instead), quotes, code with its language,
// rules, tables — each text its RenderedText (bold, links), a blank line's room after a block.
#include "chatblocks.h"

#include "markdown/inlinerenderer.h"

#include <QTest>

using namespace brulion;
using namespace brulion::views::atr;
using namespace Qt::StringLiterals;

namespace {

std::vector<ChatBlock> blocks(const QString &markdown)
{
    return chatBlocks(markdown, markdown::RenderContext{});
}

} // namespace

class TestAtramentChatBlocks : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void paragraphsAndHeadings();
    void listItems();
    void codeRuleTableQuote();
    void inlineRuns();
    void tableCells();
    void emptyAndMalformed();
};

// Paragraphs and headings, their text as shown; a blank line after one gives it room.
void TestAtramentChatBlocks::paragraphsAndHeadings()
{
    const std::vector<ChatBlock> b = blocks(u"## Zakupy na sobotę\n\nChleb, masło i żółty ser.\nOraz mleko.\n\nKoniec."_s);
    QCOMPARE(int(b.size()), 3);
    QVERIFY(b[0].kind == ChatBlockKind::Heading);
    QCOMPARE(b[0].level, 2);
    QCOMPARE(b[0].text.text, u"Zakupy na sobotę"_s);
    QVERIFY(b[1].kind == ChatBlockKind::Paragraph);
    // (The renderer's typography: a one-letter word bound to the next by a no-break space.)
    QCOMPARE(b[1].text.text, u"Chleb, masło i\u00A0żółty ser.\nOraz mleko."_s);
    QVERIFY(b[1].spaced);
    QVERIFY(!b[2].spaced);
}

// List items: their depth and marker ("•", the number as written), a task's status instead.
void TestAtramentChatBlocks::listItems()
{
    const std::vector<ChatBlock> b = blocks(u"- chleb\n  - razowy\n3. masło\n- [x] mleko\n   1) pierwszy"_s);
    QCOMPARE(int(b.size()), 5);
    for (const ChatBlock &item : b)
        QVERIFY(item.kind == ChatBlockKind::ListItem);
    QCOMPARE(b[0].marker, u"•"_s);
    QCOMPARE(b[0].depth, 0);
    QCOMPARE(b[1].depth, 1);
    QCOMPARE(b[1].text.text, u"razowy"_s);
    QCOMPARE(b[2].marker, u"3."_s);
    QVERIFY(b[3].task && *b[3].task == TaskStatus::Done);
    QCOMPARE(b[3].marker, QString());
    // (Its box drawn by the renderer as the chat's HTML shows it.)
    QCOMPARE(b[3].text.text, u"\u2611\u00A0mleko"_s);
    // (A nested number: as written, without the indentation.)
    QCOMPARE(b[4].marker, u"1)"_s);
}

// A code block's language and lines (no fences), a rule, a table's body, a quote's text.
void TestAtramentChatBlocks::codeRuleTableQuote()
{
    const std::vector<ChatBlock> b =
            blocks(u"```cpp\nint x = 1;\nreturn x;\n```\n\n---\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n> Cytat z „Lalki”"_s);
    QCOMPARE(int(b.size()), 4);
    QVERIFY(b[0].kind == ChatBlockKind::Code);
    QCOMPARE(b[0].lang, u"cpp"_s);
    QCOMPARE(b[0].code, u"int x = 1;\nreturn x;"_s);
    QVERIFY(b[1].kind == ChatBlockKind::Rule);
    QVERIFY(b[2].kind == ChatBlockKind::Table);
    QCOMPARE(int(b[2].table.header.size()), 2);
    QCOMPARE(int(b[2].table.rows.size()), 1);
    QVERIFY(b[3].kind == ChatBlockKind::Quote);
    QCOMPARE(b[3].text.text, u"Cytat z\u00A0„Lalki”"_s);
}

// The text's runs: bold, a link (its href), as the editor draws them.
void TestAtramentChatBlocks::inlineRuns()
{
    const std::vector<ChatBlock> b = blocks(u"Kup **żurek** i zobacz [[Przepisy]]."_s);
    QCOMPARE(int(b.size()), 1);
    QCOMPARE(b[0].text.text, u"Kup żurek i\u00A0zobacz Przepisy."_s);
    const qsizetype bold = b[0].text.text.indexOf(u"żurek"_s);
    const markdown::RenderedRun *run = b[0].text.runAt(bold);
    QVERIFY(run);
    bool hasBold = false, hasLink = false;
    for (const markdown::RenderedElement &e : b[0].text.elements) {
        hasBold = hasBold || e.tag == markdown::RenderedElement::Tag::Bold;
        hasLink = hasLink || !e.href.isEmpty();
    }
    QVERIFY(hasBold);
    QVERIFY(hasLink);
}

// A table's cells, each its rendered text (a link, bold); a short row filled up to the header's
// columns; each column's alignment and its share of the width (its longest cell's characters, 4…40).
void TestAtramentChatBlocks::tableCells()
{
    const std::vector<ChatBlock> b = blocks(u"| Krok | **Wynik** | Uwagi |\n|:---|---:|:-:|\n"
                                            u"| 1. `nixos` | zobacz [[Spis treści]] | x |\n| 2 |\n"_s
                                            + u"| 3 | "_s + QString(60, u'ż') + u" | |"_s);
    QCOMPARE(int(b.size()), 1);
    QVERIFY(b[0].kind == ChatBlockKind::Table);
    const ChatTable &t = b[0].table;
    QCOMPARE(int(t.header.size()), 3);
    QCOMPARE(t.header[0].text, u"Krok"_s);
    QCOMPARE(t.header[1].text, u"Wynik"_s);
    QVERIFY(t.header[1].elements.size() > 0);
    QCOMPARE(int(t.rows.size()), 3);
    QCOMPARE(t.rows[0][0].text, u"1. nixos"_s);
    bool linked = false;
    for (const markdown::RenderedElement &e : t.rows[0][1].elements)
        linked = linked || !e.href.isEmpty();
    QVERIFY(linked);
    QCOMPARE(int(t.rows[1].size()), 3);
    QCOMPARE(t.rows[1][2].text, QString());
    QCOMPARE(int(t.aligns.size()), 3);
    QVERIFY(t.aligns[0] == calc::TableAlign::Left);
    QVERIFY(t.aligns[1] == calc::TableAlign::Right);
    QVERIFY(t.aligns[2] == calc::TableAlign::Center);
    QCOMPARE(int(t.weights.size()), 3);
    QCOMPARE(t.weights[0], 8);  // "1. nixos"
    QCOMPARE(t.weights[1], 40); // 60 characters, at most 40
    QCOMPARE(t.weights[2], 5);  // "Uwagi"
}

// Nothing: no blocks; an unclosed fence: a code block to the end; blank lines only: none.
void TestAtramentChatBlocks::emptyAndMalformed()
{
    QVERIFY(blocks(QString()).empty());
    QVERIFY(blocks(u"\n\n\n"_s).empty());
    // A message's last line with its new line: no empty block after it.
    QCOMPARE(int(blocks(u"Szczegóły w [[Spis treści]].\n"_s).size()), 1);
    QCOMPARE(int(blocks(u"| a |\n|---|\n| 1 |\n\nSzczegóły.\n\n"_s).size()), 2);
    const std::vector<ChatBlock> b = blocks(u"```\nbez końca"_s);
    QCOMPARE(int(b.size()), 1);
    QVERIFY(b[0].kind == ChatBlockKind::Code);
    QCOMPARE(b[0].code, u"bez końca"_s);
}

QTEST_GUILESS_MAIN(TestAtramentChatBlocks)
#include "tst_atrament_chatblocks.moc"
