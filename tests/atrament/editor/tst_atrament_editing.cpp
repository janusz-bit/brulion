// Editing text rows in the block editor drawn by Atrament (src/app/editor/atrament/pageediting.cpp;
// docs/ATRAMENT.md "The block editor in Atrament (M2)", step 2): a page of a PageController over
// FakeEditorHost drawn headless on Atrament's test platform — a click edits a block at the
// character under it (through the rendered text's display ↔ source map), typing reaches the
// controller (its undo, its normalisation coming back), Enter splits, Backspace at the start
// merges, Delete at the end joins, Tab / Shift+Tab, Alt+↑/↓, ↑/↓ across blocks at the caret's x,
// Ctrl+Z / Ctrl+Y through the page's undo, Esc, an input method's line break and composition, a
// task's marker, the highlighter's spans in the field.
#include "blocklistmodel.h"
#include "editstyles.h"
#include "fakeeditorhost.h"
#include "pagecontroller.h"
#include "pageview.h"
#include "qtclipboard.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QClipboard>
#include <QGuiApplication>
#include <QTest>

#include <memory>

using namespace brulion;
using namespace brulion::editor;
using namespace brulion::editor::atr;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

const QString PagePath = u"Notatki/Edycja.md"_s;

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf", "BrulionEmoji.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Emoji", u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

struct Harness {
    FakeEditorHost host;
    PageController controller;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<PageView> page;

    explicit Harness(const QString &content, at::Size size = {600, 400}) : tw(platform->newWindow(size, 1))
    {
        host.setFile(PagePath, content);
        controller.setNow(u"2026-11-27 10:00"_s);
        controller.setSaveDelay(1000000); // saved by the tests only
        controller.setHost(&host);
        controller.setPath(PagePath);
        page = app.newEntity<PageView>(controller.blocks());
        page.update(app, [this](PageView &v, at::Context<PageView> &cx) { v.setController(&controller, cx); });
        app.openWindow(tw, page);
        tw.settle();
    }
    BlockListModel *model() const { return controller.blocks(); }
    const PageView &view() { return page.read(app); }
    QString editText(int row) const { return model()->editTextAt(row); }
    // The field's text and caret.
    QString inputText() { return view().input() ? str(view().input()->read(app).text()) : QString(); }
    int inputCaret() { return view().input() ? view().input()->read(app).selection().focus : -1; }
    // The middle of the caret before display offset `offset` of drawn row `row`.
    at::Point pointOf(int row, int offset)
    {
        const at::TextLayoutHandle *t = view().rowText(row);
        if (!t || !t->layout())
            return {-1, -1};
        const at::Rect caret = t->layout()->caretRect(offset).translated(t->bounds().origin);
        return {caret.left() + 0.5f, caret.top() + caret.height() / 2};
    }
    // The middle of the caret before offset `offset` of the edited field.
    at::Point editPoint(int offset)
    {
        const at::Rect caret = view().input()->read(app).boundsForRange(at::Range{offset, offset}).value_or(at::Rect{});
        return {caret.left() + 0.5f, caret.top() + caret.height() / 2};
    }
    at::Range inputSelection() { return view().input() ? view().input()->read(app).selection().range() : at::Range{-1, -1}; }
    bool textCommand(PageView::TextCommand command, QVariantMap *result = nullptr)
    {
        bool done = false;
        page.update(app, [&](PageView &v, at::Context<PageView> &cx) { done = v.textCommand(command, cx, result); });
        tw.settle();
        return done;
    }
    // Starts editing row `row` by a click before its display offset `offset`.
    void clickInto(int row, int offset)
    {
        const at::Point p = pointOf(row, offset);
        QVERIFY2(p.x >= 0, "the row is drawn");
        tw.simulateClick(p);
        tw.settle();
    }
};

} // namespace

class TestAtramentEditing : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase()
    {
        // The system's clipboard as the app's (platform/clipboard.h): what main.cpp installs.
        brulion::platform::installQtClipboard();
    }
    void clickEditsAtTheCharacter();
    void clickMapsThroughMarkup();
    void typingReachesTheController();
    void enterSplits();
    void backspaceAtStartMerges();
    void deleteAtEndJoins();
    void tabIndentsAndOutdents();
    void altArrowsMoveTheBlock();
    void arrowsGoAcrossBlocks();
    void undoIsThePages();
    void escapeStopsEditing();
    void inputMethodLineBreakSplits();
    void compositionCommittedBeforeEnter();
    void shiftEnterIsALineBreak();
    void taskMarkerRemovedByBackspace();
    void controllerEditingFromOutside();
    void stylerColoursTheField();
    void readOnlyPageDoesNotEdit();
    void foldArrowFolds();
    void selectedBlocksOnABand();
    void shiftArrowsSelectBlocks();
    void bulletAndMenu();
    void calloutDrawnAndEdited();
    void editedBlockForScreenReaders();
    void findMatchesTintedAndSelected();
    void longPressSelects();
    void mouseDragSelectsBlocks();
    void linkClickWithItsPlace();
    void toolbarInsertsAtTheCaret();
    void revealScrollsTheLeast();
    void highlighterRulesColourTheField();
    void codeBlocksDrawnAndEdited();
    void calculationsDrawnAndEdited();
    void rulesDrawnAndEdited();
    void zoomOutKeepsEditedInView();
    void anotherPageOpensAtItsTop();
    void pointsOfLinksAndTaskBoxes();
    void chipAndTagMenus();
    void revealPastEstimatedRows();
    void sourcesAreNoProse();
    void pointsInTheEditedText();
    void taskBoxMenu();
    void taskMenuAtTheCaret();
    void textMenuOnARightClick();
    void textCommandsActOnTheSelection();
};

void TestAtramentEditing::clickEditsAtTheCharacter()
{
    Harness h(u"- Zażółć gęślą jaźń\n- Drugi punkt\n"_s);
    QCOMPARE(h.controller.editingRow(), -1);
    QVERIFY(h.view().editsRow(0));
    // Before "gęślą" (display offset 7: the text is shown as written).
    h.clickInto(0, 7);
    QCOMPARE(h.controller.editingRow(), 0);
    QCOMPARE(h.view().editedRow(), 0);
    QCOMPARE(h.inputText(), u"Zażółć gęślą jaźń"_s);
    QCOMPARE(h.inputCaret(), 7);
    QCOMPARE(h.controller.cursorPosition(), 7);
    // Another row's click moves the field there.
    h.clickInto(1, 5);
    QCOMPARE(h.controller.editingRow(), 1);
    QCOMPARE(h.inputText(), u"Drugi punkt"_s);
    QCOMPARE(h.inputCaret(), 5);
}

void TestAtramentEditing::clickMapsThroughMarkup()
{
    // Shown "Zażółć gęślą i Strona", written with emphasis markers and a wiki link.
    Harness h(u"- Zażółć **gęślą** i [[Strona]] koniec\n"_s);
    const auto *t = h.view().rowText(0);
    QVERIFY(t && t->layout());
    const QString shown = str(t->layout()->text());
    const int g = int(shown.indexOf(u"ęślą"_s)); // inside the bold word
    QVERIFY(g > 0);
    h.clickInto(0, g);
    QCOMPARE(h.controller.editingRow(), 0);
    const QString edit = h.inputText();
    QCOMPARE(edit, u"Zażółć **gęślą** i [[Strona]] koniec"_s);
    QCOMPARE(h.inputCaret(), int(edit.indexOf(u"ęślą"_s)));
    // After the link (its text a construct: its end maps to the link's end in the source).
    h.controller.stopEditing();
    h.tw.settle();
    const int k = int(shown.indexOf(u" koniec"_s));
    h.clickInto(0, k);
    QCOMPARE(h.inputCaret(), int(edit.indexOf(u" koniec"_s)));
}

void TestAtramentEditing::typingReachesTheController()
{
    Harness h(u"- Zażółć\n- Drugi\n"_s);
    h.clickInto(0, 6);
    h.tw.simulateTyping(u" gęślą");
    QCOMPARE(h.editText(0), u"Zażółć gęślą"_s);
    QCOMPARE(h.inputText(), u"Zażółć gęślą"_s);
    QCOMPARE(h.controller.cursorPosition(), 12);
    QVERIFY(h.controller.dirty());
    h.tw.simulateKeystrokes(u"left left");
    QCOMPARE(h.controller.cursorPosition(), 10);
}

void TestAtramentEditing::enterSplits()
{
    Harness h(u"- Zażółć gęślą jaźń\n- Drugi\n"_s);
    h.clickInto(0, 7);
    h.tw.simulateKeystrokes(u"enter");
    QCOMPARE(h.model()->rowCount(), 3);
    QVERIFY(h.editText(0).startsWith(u"Zażółć"_s));
    QCOMPARE(h.editText(1), u"gęślą jaźń"_s);
    QCOMPARE(h.controller.editingRow(), 1);
    QCOMPARE(h.view().editedRow(), 1);
    QCOMPARE(h.inputText(), u"gęślą jaźń"_s);
    QCOMPARE(h.inputCaret(), 0);
    // Typing goes on in the new block.
    h.tw.simulateTyping(u"ą");
    QCOMPARE(h.editText(1), u"ągęślą jaźń"_s);
}

void TestAtramentEditing::backspaceAtStartMerges()
{
    Harness h(u"- Pierwszy\n- drugi blok\n"_s);
    h.clickInto(1, 0);
    QCOMPARE(h.inputCaret(), 0);
    h.tw.simulateKeystrokes(u"backspace");
    QCOMPARE(h.model()->rowCount(), 1);
    QCOMPARE(h.editText(0), u"Pierwszydrugi blok"_s);
    QCOMPARE(h.controller.editingRow(), 0);
    QCOMPARE(h.inputText(), u"Pierwszydrugi blok"_s);
    QCOMPARE(h.inputCaret(), 8);
    // Inside the text Backspace is the field's.
    h.tw.simulateKeystrokes(u"backspace");
    QCOMPARE(h.editText(0), u"Pierwszdrugi blok"_s);
}

void TestAtramentEditing::deleteAtEndJoins()
{
    Harness h(u"- Pierwszy\n- drugi\n"_s);
    h.clickInto(0, 8);
    QCOMPARE(h.inputCaret(), 8);
    h.tw.simulateKeystrokes(u"delete");
    QCOMPARE(h.model()->rowCount(), 1);
    QCOMPARE(h.editText(0), u"Pierwszydrugi"_s);
    QCOMPARE(h.inputText(), u"Pierwszydrugi"_s);
}

void TestAtramentEditing::tabIndentsAndOutdents()
{
    Harness h(u"- Pierwszy\n- drugi\n"_s);
    h.clickInto(1, 2);
    h.tw.simulateKeystrokes(u"tab");
    QCOMPARE(h.model()->index(1).data(BlockListModel::DepthRole).toInt(), 1);
    QCOMPARE(h.controller.editingRow(), 1);
    QCOMPARE(h.inputCaret(), 2); // the caret stays
    h.tw.simulateKeystrokes(u"shift-tab");
    QCOMPARE(h.model()->index(1).data(BlockListModel::DepthRole).toInt(), 0);
    QCOMPARE(h.view().editedRow(), 1);
}

void TestAtramentEditing::altArrowsMoveTheBlock()
{
    Harness h(u"- jeden\n- dwa\n- trzy\n"_s);
    h.clickInto(2, 1);
    h.tw.simulateKeystrokes(u"alt-up");
    QCOMPARE(h.editText(1), u"trzy"_s);
    QCOMPARE(h.controller.editingRow(), 1);
    QCOMPARE(h.view().editedRow(), 1);
    h.tw.simulateKeystrokes(u"alt-down");
    QCOMPARE(h.editText(2), u"trzy"_s);
    QCOMPARE(h.view().editedRow(), 2);
}

void TestAtramentEditing::arrowsGoAcrossBlocks()
{
    Harness h(u"- Zażółć gęślą jaźń\n- Pchnąć w tę łódź\n- koniec\n"_s);
    h.clickInto(1, 4);
    QCOMPARE(h.inputCaret(), 4);
    // ↑ on the first line: the block above, the caret at about the same x.
    h.tw.simulateKeystrokes(u"up");
    QCOMPARE(h.controller.editingRow(), 0);
    QVERIFY2(std::abs(h.inputCaret() - 4) <= 1, qPrintable(QString::number(h.inputCaret())));
    // ↓ on the last line: the block below.
    h.tw.simulateKeystrokes(u"down");
    QCOMPARE(h.controller.editingRow(), 1);
    h.tw.simulateKeystrokes(u"down");
    QCOMPARE(h.controller.editingRow(), 2);
    // The page's last block: ↓ is the field's (the caret goes to the end).
    h.tw.simulateKeystrokes(u"down");
    QCOMPARE(h.controller.editingRow(), 2);
}

void TestAtramentEditing::undoIsThePages()
{
    Harness h(u"- Zażółć\n- Drugi\n"_s);
    h.clickInto(0, 6);
    h.tw.simulateTyping(u" ąę");
    QCOMPARE(h.editText(0), u"Zażółć ąę"_s);
    h.tw.simulateKeystrokes(u"ctrl-z");
    QCOMPARE(h.editText(0), u"Zażółć"_s);
    QCOMPARE(h.inputText(), u"Zażółć"_s);
    h.tw.simulateKeystrokes(u"ctrl-y");
    QCOMPARE(h.editText(0), u"Zażółć ąę"_s);
    QCOMPARE(h.inputText(), u"Zażółć ąę"_s);
    // A split undone: one step.
    h.tw.simulateKeystrokes(u"enter");
    QCOMPARE(h.model()->rowCount(), 3);
    h.tw.simulateKeystrokes(u"ctrl-z");
    QCOMPARE(h.model()->rowCount(), 2);
    QCOMPARE(h.editText(0), u"Zażółć ąę"_s);
    h.tw.simulateKeystrokes(u"ctrl-shift-z");
    QCOMPARE(h.model()->rowCount(), 3);
}

void TestAtramentEditing::escapeStopsEditing()
{
    Harness h(u"- Zażółć\n"_s);
    h.clickInto(0, 2);
    QCOMPARE(h.view().editedRow(), 0);
    h.tw.simulateKeystrokes(u"escape");
    QCOMPARE(h.controller.editingRow(), -1);
    QCOMPARE(h.view().editedRow(), -1);
    // The row is drawn as rendered text again.
    QVERIFY(h.view().rowText(0));
}

void TestAtramentEditing::inputMethodLineBreakSplits()
{
    Harness h(u"- Zażółćgęślą\n"_s);
    h.clickInto(0, 6);
    // Android's keyboards commit Enter as "\n" text.
    h.tw.simulateCommit(u"\n");
    h.tw.settle();
    QCOMPARE(h.model()->rowCount(), 2);
    QCOMPARE(h.editText(0), u"Zażółć"_s);
    QCOMPARE(h.editText(1), u"gęślą"_s);
    QCOMPARE(h.controller.editingRow(), 1);
    QCOMPARE(h.inputCaret(), 0);
}

void TestAtramentEditing::compositionCommittedBeforeEnter()
{
    Harness h(u"- Zażółć \n"_s);
    h.clickInto(0, 7);
    h.tw.simulateComposition(u"gęś");
    QCOMPARE(h.inputText(), u"Zażółć gęś"_s);
    h.tw.simulateKeystrokes(u"enter");
    QCOMPARE(h.model()->rowCount(), 2);
    QCOMPARE(h.editText(0), u"Zażółć gęś"_s);
    QCOMPARE(h.editText(1), QString());
    QCOMPARE(h.controller.editingRow(), 1);
    QVERIFY(!h.view().input()->read(h.app).markedRange());
}

void TestAtramentEditing::shiftEnterIsALineBreak()
{
    Harness h(u"- Zażółć gęślą\n"_s);
    h.clickInto(0, 6);
    h.tw.simulateKeystrokes(u"shift-enter");
    QCOMPARE(h.model()->rowCount(), 1);
    QCOMPARE(h.editText(0), u"Zażółć\n gęślą"_s);
    QCOMPARE(h.inputCaret(), 7);
}

void TestAtramentEditing::taskMarkerRemovedByBackspace()
{
    Harness h(u"- [ ] Zadanie do zrobienia\n"_s);
    QCOMPARE(h.model()->index(0).data(BlockListModel::TaskStatusRole).toString(), u"todo"_s);
    h.clickInto(0, 0);
    QCOMPARE(h.inputText(), u"Zadanie do zrobienia"_s); // the marker is the box, not the text
    h.tw.simulateKeystrokes(u"backspace");
    QCOMPARE(h.model()->index(0).data(BlockListModel::TaskStatusRole).toString(), QString());
    QCOMPARE(h.model()->rowCount(), 1);
    h.tw.simulateKeystrokes(u"ctrl-enter");
    QCOMPARE(h.model()->index(0).data(BlockListModel::TaskStatusRole).toString(), u"todo"_s);
}

void TestAtramentEditing::controllerEditingFromOutside()
{
    // The QML editor (a new block, the find bar) starts editing through the controller.
    Harness h(u"- jeden\n- dwa\n"_s);
    bool started = false;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) { v.onEditingStarted = [&] { started = true; }; });
    h.controller.startEditing(1, 2);
    h.tw.settle();
    QVERIFY(started);
    QCOMPARE(h.view().editedRow(), 1);
    QCOMPARE(h.inputText(), u"dwa"_s);
    QCOMPARE(h.inputCaret(), 2);
    h.tw.simulateTyping(u"ż");
    QCOMPARE(h.editText(1), u"dwża"_s);
}

void TestAtramentEditing::stylerColoursTheField()
{
    Harness h(u"- **gruby** tekst\n"_s);
    int asked = 0;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        v.setEditStyler(
                [&asked](std::u16string_view text) {
                    ++asked;
                    std::vector<at::TextSpan> spans;
                    const std::u16string_view marks = u"**";
                    for (std::size_t at = text.find(marks); at != std::u16string_view::npos; at = text.find(marks, at + 2)) {
                        at::TextStyleRefinement dim;
                        dim.color = at::rgb(0xff0000);
                        spans.push_back({{int(at), int(at) + 2}, dim});
                    }
                    return spans;
                },
                cx);
    });
    h.clickInto(0, 0);
    QVERIFY(asked > 0);
    const int before = asked;
    h.tw.settle();
    QCOMPARE(asked, before); // once per text
    // The markers are red where the field draws them.
    const auto *input = h.view().input();
    QVERIFY(input);
    const at::Rect b = input->read(h.app).bounds().value_or(at::Rect{});
    bool red = false;
    for (int y = int(b.top()); y < int(b.bottom()) && !red; ++y)
        for (int x = int(b.left()); x < int(b.left()) + 16 && !red; ++x) {
            const auto p = h.tw.pixel(x, y);
            red = p.r > 180 && p.g < 120 && p.b < 120;
        }
    QVERIFY(red);
    h.tw.simulateTyping(u"x");
    QVERIFY(asked > before);
}

void TestAtramentEditing::readOnlyPageDoesNotEdit()
{
    Harness h(u"- jeden\n"_s);
    h.controller.setReadOnly(true);
    h.tw.settle();
    const at::Point p = h.pointOf(0, 2);
    h.tw.simulateClick(p);
    h.tw.settle();
    QCOMPARE(h.controller.editingRow(), -1);
    QCOMPARE(h.view().editedRow(), -1);
    // The editor around is asked (BlockEditor.startEditing refuses with the reading mode's toast
    // and its "Edit"); whatever it answers, the page edits nothing by itself.
    int asked = -1;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onEditRequest = [&](int row, int, at::Modifiers) {
            asked = row;
            return false;
        };
    });
    h.tw.simulateClick(p);
    h.tw.settle();
    QCOMPARE(asked, 0);
    QCOMPARE(h.controller.editingRow(), -1);
}

void TestAtramentEditing::foldArrowFolds()
{
    Harness h(u"- rodzic z dziećmi\n  - dziecko pierwsze\n  - dziecko drugie\n- sąsiad\n"_s);
    // The app's outline gutter: the arrow's column left of the bullet's.
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) {
        PageMetrics m = v.metrics();
        m.gutter = m.arrowColumn + m.bulletColumn;
        v.setStyle(m, v.palette());
        cx.notify();
    });
    h.tw.settle();
    QVERIFY(h.model()->isRowVisible(1));
    // The arrow's middle: its column left of the bullet, on the first line.
    const at::Point arrow{2 + 16 / 2.0f - 2 + 0.0f, 3 + 12};
    auto inkAt = [&](at::Point p) {
        for (int y = int(p.y) - 4; y <= int(p.y) + 4; ++y)
            for (int x = int(p.x) - 4; x <= int(p.x) + 4; ++x)
                if (h.tw.pixel(x, y).r < 200)
                    return true;
        return false;
    };
    // Hidden until the mouse is over the row.
    QVERIFY(!inkAt(arrow));
    h.tw.simulateMouseMove({200, 15});
    h.tw.settle();
    QVERIFY(inkAt(arrow));
    h.tw.simulateClick(arrow);
    h.tw.settle();
    QVERIFY(!h.model()->isRowVisible(1));
    QVERIFY(!h.model()->isRowVisible(2));
    QCOMPARE(h.controller.editingRow(), -1); // the arrow's click edits nothing
    // Folded: shown without the mouse.
    h.tw.simulateMouseMove({200, 300});
    h.tw.settle();
    QVERIFY(inkAt(arrow));
    h.tw.simulateClick(arrow);
    h.tw.settle();
    QVERIFY(h.model()->isRowVisible(1));
}

void TestAtramentEditing::selectedBlocksOnABand()
{
    Harness h(u"- jeden\n- dwa\n- trzy\n"_s);
    const at::Pixel before = h.tw.pixel(590, 14);
    h.controller.selectRange(0, 1);
    h.tw.settle();
    QCOMPARE(h.model()->index(0).data(BlockListModel::SelectionEdgeRole).toString(), u"first"_s);
    // The band under the selected rows, none under the third.
    const at::Pixel band = h.tw.pixel(590, 14);
    QVERIFY(band.r != before.r || band.g != before.g || band.b != before.b);
    const auto *third = h.view().rowText(2);
    QVERIFY(third);
    const at::Pixel free = h.tw.pixel(590, int(third->bounds().top() + 4));
    QCOMPARE(free.r, before.r);
}

void TestAtramentEditing::shiftArrowsSelectBlocks()
{
    Harness h(u"- jeden\n- dwa trzy\n- cztery\n"_s);
    h.clickInto(1, 4);
    // Shift+↑ on the first line: the text to the block's start first…
    h.tw.simulateKeystrokes(u"shift-up");
    QCOMPARE(h.view().input()->read(h.app).selection().focus, 0);
    QCOMPARE(h.controller.editingRow(), 1);
    // … then the blocks: this one and the one above.
    h.tw.simulateKeystrokes(u"shift-up");
    QCOMPARE(h.controller.editingRow(), -1);
    QCOMPARE(h.controller.selectionCount(), 2);
    // Ctrl+A twice: the block's text, then every block.
    h.clickInto(2, 2);
    h.tw.simulateKeystrokes(u"ctrl-a");
    QCOMPARE(h.controller.editingRow(), 2);
    QCOMPARE(h.view().input()->read(h.app).selection().range().end, 6);
    h.tw.simulateKeystrokes(u"ctrl-a");
    QCOMPARE(h.controller.selectionCount(), 3);
}

void TestAtramentEditing::bulletAndMenu()
{
    Harness h(u"- rodzic\n  - dziecko\n- sąsiad\n"_s);
    int zoomed = -1;
    int menuRow = -1;
    at::Point menuAt;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        PageMetrics m = v.metrics();
        m.gutter = m.arrowColumn + m.bulletColumn;
        v.setStyle(m, v.palette());
        v.onBulletClick = [&](int row) { zoomed = row; };
        v.onBlockMenu = [&](int row, at::Point p) {
            menuRow = row;
            menuAt = p;
        };
        cx.notify();
    });
    h.tw.settle();
    // The bullet's middle: its column right of the arrow's, on the first line.
    const float bulletX = 16 + 20 / 2.0f;
    h.tw.simulateClick({bulletX, 15});
    QCOMPARE(zoomed, 0);
    QCOMPARE(h.controller.editingRow(), -1);
    // A right-click on the third row: its menu there, no editing.
    const auto *third = h.view().rowText(2);
    QVERIFY(third);
    const at::Point p{third->bounds().left() + 10, third->bounds().top() + 5};
    h.tw.simulateClick(p, at::MouseButton::Right);
    QCOMPARE(menuRow, 2);
    QCOMPARE(menuAt.x, p.x);
    QCOMPARE(h.controller.editingRow(), -1);
}

void TestAtramentEditing::calloutDrawnAndEdited()
{
    Harness h(u"> [!tip] Wskazówka\n> Zażółć gęślą jaźń\n\n- punkt\n"_s);
    QCOMPARE(h.model()->index(0).data(BlockListModel::ViewRole).toString(), u"callout"_s);
    QVERIFY(h.view().drawsRow(0));
    QVERIFY(h.view().editsRow(0));
    // The frame: the success colour's tint behind the text.
    const auto *t = h.view().rowText(0);
    QVERIFY(t);
    const at::Pixel fill = h.tw.pixel(int(t->bounds().right()) + 4, int(t->bounds().top()) + 2);
    QVERIFY2(fill.g > fill.r && fill.g > fill.b, qPrintable(u"%1 %2 %3"_s.arg(fill.r).arg(fill.g).arg(fill.b)));
    // The frame spans the text column (BlockPartCallout's width), not just its short text.
    const at::Pixel far = h.tw.pixel(560, int(t->bounds().top()) + 2);
    QVERIFY2(far.g > far.r && far.g > far.b, qPrintable(u"%1 %2 %3"_s.arg(far.r).arg(far.g).arg(far.b)));
    // Edited: Enter is a line break carrying its "> ".
    h.clickInto(0, 3);
    QCOMPARE(h.controller.editingRow(), 0);
    h.tw.simulateKeystrokes(u"ctrl-end");
    h.tw.simulateKeystrokes(u"enter");
    h.tw.simulateTyping(u"dalej");
    QCOMPARE(h.model()->rowCount(), 2);
    QVERIFY2(h.editText(0).endsWith(u"\n> dalej"_s), qPrintable(h.editText(0)));
}

void TestAtramentEditing::editedBlockForScreenReaders()
{
    Harness h(u"- Zażółć **gęślą**\n- drugi\n"_s);
    h.tw.simulateTyping(u""); // (nothing focused yet)
    for (at::Window *w : {&*h.app.windows().front()})
        w->setAccessibilityEnabled(true);
    h.tw.settle();
    h.clickInto(0, 2);
    const QString tree = str(h.app.windows().front()->accessibilityTree().dump());
    // The edited block: a text input named like InlineEditor, its value the block's Markdown.
    QVERIFY2(tree.contains(u"textInput \"Block text\""_s), qPrintable(tree));
    QVERIFY2(tree.contains(u"Zażółć **gęślą**"_s), qPrintable(tree));
    // A row being read: its text, no button per row.
    QVERIFY2(tree.contains(u"drugi"_s), qPrintable(tree));
    QVERIFY2(!tree.contains(u"button \"drugi"_s), qPrintable(tree));
}

void TestAtramentEditing::findMatchesTintedAndSelected()
{
    Harness h(u"- Zażółć gęślą jaźń\n- bez trafienia\n- znów GESLA tutaj\n"_s);
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) {
        v.setFind(u"gęślą"_s, false, false, false, at::rgb(0x00ff00), cx);
    });
    h.tw.settle();
    auto greenIn = [&](int row) {
        const auto *t = h.view().rowText(row);
        if (!t)
            return false;
        const at::Rect b = t->bounds();
        for (int y = int(b.top()); y < int(b.bottom()); ++y)
            for (int x = int(b.left()); x < int(b.right()); ++x) {
                const auto p = h.tw.pixel(x, y);
                if (p.g > 200 && p.r < 100 && p.b < 100)
                    return true;
            }
        return false;
    };
    QVERIFY(greenIn(0));
    QVERIFY(!greenIn(1));
    QVERIFY(greenIn(2)); // without case or diacritics
    // Edited: the match tinted in the field too, and selected as the find bar's current one.
    h.controller.startEditing(2, 5);
    h.tw.settle();
    bool tinted = false;
    for (const at::TextSpan &sp : h.view().input()->read(h.app).spans())
        tinted = tinted || (sp.style.background && sp.style.background->has_value() && sp.range.start == 5);
    QVERIFY(tinted);
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) { QVERIFY(v.selectInEdited(2, 5, 10, cx)); });
    QCOMPARE(h.view().input()->read(h.app).selection().range().start, 5);
    QCOMPARE(h.view().input()->read(h.app).selection().range().end, 10);
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) { QVERIFY(!v.selectInEdited(1, 0, 2, cx)); });
}

void TestAtramentEditing::longPressSelects()
{
    Harness h(u"- jeden\n- dwa\n"_s);
    int pressed = -1;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        v.onLongPressRow = [&](int row) { pressed = row; };
        cx.notify();
    });
    h.tw.settle();
    // A finger held still: the row's long press, no editing when it lifts.
    const at::Point p = h.pointOf(1, 1);
    h.tw.simulateTouchDown(p);
    h.tw.advance(std::chrono::milliseconds(600));
    QCOMPARE(pressed, 1);
    h.tw.simulateTouchUp(p);
    h.tw.settle();
    QCOMPARE(h.controller.editingRow(), -1);
    // A quick tap edits.
    pressed = -1;
    h.tw.simulateTap(p);
    h.tw.settle();
    QCOMPARE(pressed, -1);
    QCOMPARE(h.controller.editingRow(), 1);
}

void TestAtramentEditing::mouseDragSelectsBlocks()
{
    Harness h(u"- jeden\n- dwa\n- trzy\n- cztery\n"_s);
    const at::Point from = h.pointOf(0, 2);
    const at::Point to = h.pointOf(2, 2);
    // Pressed on the first block, dragged into the third: three blocks selected, nothing edited.
    h.tw.simulateMouseMove(from);
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove(h.pointOf(0, 4), at::MouseButton::Left); // inside the block: nothing yet
    QCOMPARE(h.controller.selectionCount(), 0);
    h.tw.simulateMouseMove(to, at::MouseButton::Left);
    QCOMPARE(h.controller.selectionCount(), 3);
    QCOMPARE(h.controller.selectionFirstRow(), 0);
    QCOMPARE(h.controller.selectionLastRow(), 2);
    // Back to the second one: two.
    h.tw.simulateMouseMove(h.pointOf(1, 1), at::MouseButton::Left);
    QCOMPARE(h.controller.selectionCount(), 2);
    h.tw.simulateMouseUp(h.pointOf(1, 1));
    h.tw.settle();
    QCOMPARE(h.controller.editingRow(), -1);
    QCOMPARE(h.controller.selectionCount(), 2);
    // A plain click afterwards edits again.
    h.tw.simulateClick(h.pointOf(3, 2));
    h.tw.settle();
    QCOMPARE(h.controller.editingRow(), 3);
}

void TestAtramentEditing::linkClickWithItsPlace()
{
    Harness h(u"- idź do [[Strona docelowa]] teraz\n"_s);
    QString href;
    at::Point at;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onLinkAt = [&](int, const QString &link, at::Point p) {
            href = link;
            at = p;
        };
    });
    const auto *t = h.view().rowText(0);
    QVERIFY(t);
    const int k = int(str(t->layout()->text()).indexOf(u"docelowa"_s));
    const at::Point p = h.pointOf(0, k + 2);
    h.tw.simulateClick(p);
    QVERIFY2(href.startsWith(u"page:"_s), qPrintable(href));
    QCOMPARE(at.x, p.x);
    QCOMPARE(h.controller.editingRow(), -1); // a link's click edits nothing
}

void TestAtramentEditing::toolbarInsertsAtTheCaret()
{
    Harness h(u"- Zażółć gęślą\n"_s);
    h.clickInto(0, 6);
    // The touch toolbar's "#": a word of its own (a space before it after a letter).
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) { QVERIFY(v.insertAtCaret(u"#", true, cx)); });
    h.tw.settle();
    QCOMPARE(h.editText(0), u"Zażółć # gęślą"_s);
    QCOMPARE(h.inputCaret(), 8);
    // "[[" as it is.
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) { QVERIFY(v.insertAtCaret(u"[[", false, cx)); });
    h.tw.settle();
    QCOMPARE(h.editText(0), u"Zażółć #[[ gęślą"_s);
    h.controller.stopEditing();
    h.tw.settle();
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) { QVERIFY(!v.insertAtCaret(u"x", false, cx)); });
}

void TestAtramentEditing::revealScrollsTheLeast()
{
    QString content;
    for (int k = 0; k < 60; ++k)
        content += u"- punkt %1 źdźbło\n"_s.arg(k);
    Harness h(content);
    QCOMPARE(h.view().handle().scroll().offset.y, 0.0f);
    // Below the view (400 px tall): scrolled until its bottom and the margin show.
    bool moved = false;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        moved = v.reveal(at::Rect::fromXYWH(20, 600, 100, 20), 24, 400, cx);
    });
    h.tw.settle();
    QVERIFY(moved);
    QVERIFY2(std::abs(h.view().handle().scroll().offset.y - (620 - 376)) < 1,
             qPrintable(QString::number(h.view().handle().scroll().offset.y)));
    // In view: nothing moves.
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        moved = v.reveal(at::Rect::fromXYWH(20, 200, 100, 20), 24, 400, cx);
    });
    QVERIFY(!moved);
}

void TestAtramentEditing::highlighterRulesColourTheField()
{
    QVariantMap palette;
    palette.insert(u"link"_s, u"#0000ff"_s);
    palette.insert(u"tag"_s, u"#00aa00"_s);
    palette.insert(u"marker"_s, u"#999999"_s);
    const EditStyler styler(palette, u"Brulion JetBrains Mono");
    const std::u16string text = u"**gęś** `kod` [[Strona]]\n#tag i ==ważne==";
    const std::vector<at::TextSpan> spans = styler.spans(text, MarkdownMode::Inline);
    auto at = [&](std::u16string_view word) -> std::vector<const at::TextSpan *> {
        const int from = int(text.find(word));
        std::vector<const at::TextSpan *> found;
        for (const at::TextSpan &sp : spans)
            if (sp.range.start <= from && sp.range.end >= from + int(word.size()))
                found.push_back(&sp);
        return found;
    };
    auto any = [&](std::u16string_view word, auto pred) {
        for (const at::TextSpan *sp : at(word))
            if (pred(*sp))
                return true;
        return false;
    };
    // Bold between its markers, the markers dimmed.
    QVERIFY(any(u"gęś", [](const at::TextSpan &sp) { return sp.style.fontWeight && sp.style.fontWeight->value >= 600; }));
    QVERIFY(any(u"**", [](const at::TextSpan &sp) { return sp.style.color && sp.style.color->r > 0.5f; }));
    // Inline code in the code face on a box.
    QVERIFY(any(u"kod", [](const at::TextSpan &sp) {
        return sp.style.fontFamily == std::u16string(u"Brulion JetBrains Mono") && sp.style.background
               && sp.style.background->has_value();
    }));
    // The link and, on the second line, the tag in the palette's colours.
    QVERIFY(any(u"Strona", [](const at::TextSpan &sp) { return sp.style.color && sp.style.color->b > 0.9f && sp.style.color->r < 0.1f; }));
    QVERIFY(any(u"#tag", [](const at::TextSpan &sp) { return sp.style.color && sp.style.color->g > 0.6f && sp.style.color->r < 0.1f; }));
    QVERIFY(any(u"ważne", [](const at::TextSpan &sp) { return sp.style.background && sp.style.background->has_value(); }));
    // In the field: the page's styler colours the edited block.
    Harness h(u"- **gruby** tekst\n"_s);
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) { v.setEditStyler(styler.styler(MarkdownMode::Inline), cx); });
    h.clickInto(0, 2);
    QVERIFY(!h.view().input()->read(h.app).spans().empty());
}

void TestAtramentEditing::codeBlocksDrawnAndEdited()
{
    Harness h(u"Akapit.\n\n```luau\nlocal gęś = 1\nreturn gęś\n```\n\nKoniec.\n"_s);
    QCOMPARE(h.model()->index(1).data(BlockListModel::ViewRole).toString(), u"code"_s);
    QVERIFY(!h.view().drawsRow(1)); // a foreign row until the page draws code
    QVariantMap palette;
    palette.insert(u"keyword"_s, u"#ff0000"_s);
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        v.setEditStyles(std::make_shared<const EditStyler>(palette, u"Brulion JetBrains Mono"), cx);
        v.setDrawsCode(true, PageView::CodeLook{}, cx);
    });
    h.tw.settle();
    QVERIFY(h.view().drawsRow(1));
    QVERIFY(h.view().editsRow(1));
    const auto *t = h.view().rowText(1);
    QVERIFY(t && t->layout());
    QCOMPARE(str(t->layout()->text()), u"local gęś = 1\nreturn gęś"_s);
    // Luau's keyword in the keyword colour.
    bool red = false;
    const at::Rect b = t->bounds();
    for (int y = int(b.top()); y < int(b.top()) + 18 && !red; ++y)
        for (int x = int(b.left()); x < int(b.left()) + 30 && !red; ++x) {
            const auto p = h.tw.pixel(x, y);
            red = p.r > 180 && p.g < 110 && p.b < 110;
        }
    QVERIFY(red);
    // A click edits at the character under it (the code is shown as written).
    h.clickInto(1, 6);
    QCOMPARE(h.controller.editingRow(), 1);
    QCOMPARE(h.inputText(), u"local gęś = 1\nreturn gęś"_s);
    QCOMPARE(h.inputCaret(), 6);
    QVERIFY(!h.view().input()->read(h.app).spans().empty());
    // Enter is a line break, Tab a tab: the block stays one.
    h.tw.simulateKeystrokes(u"ctrl-end enter tab");
    h.tw.simulateTyping(u"x");
    QCOMPARE(h.model()->rowCount(), 3);
    QCOMPARE(h.editText(1), u"local gęś = 1\nreturn gęś\n\tx"_s);
    // ↑ from the first line goes to the paragraph above.
    h.tw.simulateKeystrokes(u"ctrl-home up");
    QCOMPARE(h.controller.editingRow(), 0);
}

// A calculation drawn by Atrament (CalcBlockView): its lines as written, each result on its line
// right of them (also below a line the width wraps), an error in place of a result, a click
// editing the lines at the character, Enter a line break with no "> ".
void TestAtramentEditing::calculationsDrawnAndEdited()
{
    Harness h(u"Akapit.\n\n```calc\nopis = 1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + 10 + 11 + 12 + 13 + 14 + 15 + 16 + 17 + 18\n"
              "cena = 89\nilość = 2\ncena * ilość\nnieznane + 1\n```\n\nKoniec.\n"_s);
    QCOMPARE(h.model()->index(1).data(BlockListModel::ViewRole).toString(), u"calc"_s);
    QVERIFY(!h.view().drawsRow(1)); // a foreign row until the page draws calculations
    h.app.windows().front()->setAccessibilityEnabled(true);
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) { v.setDrawsCalc(true, PageView::CalcLook{}, cx); });
    h.tw.settle();
    QVERIFY(h.view().drawsRow(1));
    QVERIFY(h.view().editsRow(1));
    const auto *t = h.view().rowText(1);
    QVERIFY(t && t->layout());
    const QString source = h.editText(1);
    QCOMPARE(str(t->layout()->text()), source);
    // The first line wraps at this width: the results below it are on their own lines' tops.
    QVERIFY(t->layout()->lines().size() > 5);
    // (The tree of the window's last frame: read again after each.)
    const QString dump = str(h.app.windows().front()->accessibilityTree().dump());
    auto node = [&](const QString &name) -> const at::AccessibilityNode * {
        for (const at::AccessibilityNode *n : h.app.windows().front()->accessibilityTree().nodes())
            if (str(std::u16string(n->name)) == name)
                return n;
        return nullptr;
    };
    auto lineTop = [&](int line) {
        int offset = 0;
        for (int k = 0; k < line; ++k)
            offset = int(source.indexOf(u'\n', offset)) + 1;
        return t->bounds().top() + t->layout()->caretRect(offset).top();
    };
    const at::AccessibilityNode *product = node(u"Result: 178"_s);
    QVERIFY2(product, qPrintable(dump));
    QCOMPARE(product->bounds.top(), lineTop(3));
    QVERIFY(product->bounds.left() > t->bounds().right());
    const at::AccessibilityNode *price = node(u"Result: 89"_s);
    QVERIFY2(price, qPrintable(dump));
    QCOMPARE(price->bounds.top(), lineTop(1));
    QVERIFY2(dump.contains(u"Error: "_s), qPrintable(dump));
    // A click edits at the character under it (the lines are shown as written).
    h.clickInto(1, source.indexOf(u"cena") + 2);
    QCOMPARE(h.controller.editingRow(), 1);
    QCOMPARE(h.inputText(), source);
    QCOMPARE(h.inputCaret(), int(source.indexOf(u"cena")) + 2);
    // Enter is a line break (no quote's "> "): the block stays one, its results follow.
    h.tw.simulateKeystrokes(u"ctrl-end enter");
    h.tw.simulateTyping(u"ilość * 3");
    QCOMPARE(h.model()->rowCount(), 3);
    QCOMPARE(h.editText(1), source + u"\nilość * 3"_s);
    h.tw.settle();
    QVERIFY2(node(u"Result: 6"_s), qPrintable(str(h.app.windows().front()->accessibilityTree().dump())));
}

// A thematic break (`---`, BlockPartRule): a line across the text column at the row's middle, a
// line's height tall; a click edits its Markdown, Esc draws the line again.
void TestAtramentEditing::rulesDrawnAndEdited()
{
    Harness h(u"Nad linią.\n\n---\n\nPod linią.\n"_s);
    QCOMPARE(h.model()->index(1).data(BlockListModel::ViewRole).toString(), u"rule"_s);
    QVERIFY(h.view().drawsRow(1));
    const std::optional<at::Rect> b = h.view().rowBounds(1);
    QVERIFY(b);
    const PageMetrics &m = h.view().metrics();
    QVERIFY2(b->height() <= m.lineHeight + 2 * m.rowPad + 0.5f, qPrintable(QString::number(b->height())));
    const int y = int(b->top() + b->height() / 2);
    const float x = m.contentX + m.gutter + 40;
    const auto line = h.tw.pixel(int(x), y);
    const auto paper = h.tw.pixel(int(x), int(b->top()) + 1);
    QVERIFY2(line.r < paper.r - 20, qPrintable(u"%1 vs %2"_s.arg(line.r).arg(paper.r)));
    h.tw.simulateClick({x, float(y)});
    h.tw.settle();
    QCOMPARE(h.controller.editingRow(), 1);
    QCOMPARE(h.inputText(), u"---"_s);
    h.tw.simulateKeystrokes(u"escape");
    h.tw.settle();
    QCOMPARE(h.controller.editingRow(), -1);
    QVERIFY(h.view().drawsRow(1));
    QVERIFY(h.tw.pixel(int(x), y).r < paper.r - 20);
}

// Zooming out while a block far down the page is edited: the rows above it come back and the
// edited block stays in view (selftest's "zooming out keeps the edited block in view").
void TestAtramentEditing::zoomOutKeepsEditedInView()
{
    QString md;
    for (int k = 0; k < 150; ++k)
        md += u"- Wiersz %1 źdźbło\n"_s.arg(k);
    Harness h(md);
    const int row = 140;
    h.controller.zoomInto(row);
    h.controller.startEditing(row, -1);
    h.tw.settle();
    auto inView = [&](int r) {
        const std::optional<at::Rect> b = h.view().rowBounds(r);
        return b && b->top() >= -0.5f && b->bottom() <= 400.5f;
    };
    QVERIFY(inView(row));
    h.controller.zoomOut();
    h.tw.settle();
    QCOMPARE(h.controller.editingRow(), row);
    QVERIFY2(inView(row), qPrintable(QString::number(h.view().rowBounds(row) ? h.view().rowBounds(row)->top() : -1)));
    h.tw.simulateTyping(u"ż");
    QCOMPARE(h.editText(row), u"Wiersz 140 źdźbłoż"_s);
}

// Another page opened in the view starts at its top, wherever the last one was scrolled.
void TestAtramentEditing::anotherPageOpensAtItsTop()
{
    QString md;
    for (int k = 0; k < 150; ++k)
        md += u"- Wiersz %1 źdźbło\n"_s.arg(k);
    Harness h(md);
    h.tw.simulateScroll({300, 200}, {0, 1e7f});
    QVERIFY(h.view().handle().scroll().offset.y > 1000);
    QString second;
    for (int k = 0; k < 60; ++k)
        second += u"- Druga strona, żółw %1\n"_s.arg(k);
    h.host.setFile(u"Druga.md"_s, second);
    h.controller.setPath(u"Druga.md"_s);
    h.tw.settle();
    QCOMPARE(h.model()->rowCount(), 60);
    QCOMPARE(h.view().handle().scroll().offset.y, 0.0f);
    const std::optional<at::Rect> first = h.view().rowBounds(0);
    QVERIFY(first && first->top() >= 0 && first->top() < 20);
}

// Where a row's link (by its href) and its task's box are, as the self-tests in the app find
// them (AtramentView.linkPoint / taskBoxPoint): a click there opens the link, toggles the task.
void TestAtramentEditing::pointsOfLinksAndTaskBoxes()
{
    Harness h(u"- [ ] Zadzwonić do [[Ani Żółtej]] w sprawie #pilne\n- zwykły\n"_s);
    QString opened;
    int toggled = -1;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onLink = [&](int, const QString &href) { opened = href; };
        v.onToggleTask = [&](int row) { toggled = row; };
    });
    const std::optional<at::Point> link = h.view().linkPoint(0, u"page:"_s);
    QVERIFY(link);
    h.tw.simulateClick(*link);
    h.tw.settle();
    QVERIFY2(opened.startsWith(u"page:"_s) && opened.contains(u"Ani"_s), qPrintable(opened));
    const std::optional<at::Point> tag = h.view().linkPoint(0, u"tag:"_s);
    QVERIFY(tag && tag->x > link->x);
    QVERIFY(!h.view().linkPoint(1, u"page:"_s));
    const std::optional<at::Point> box = h.view().taskBoxPoint(0);
    QVERIFY(box);
    h.tw.simulateClick(*box);
    h.tw.settle();
    QCOMPARE(toggled, 0);
    QVERIFY(!h.view().taskBoxPoint(1));
}

// A right-click or a finger held on a chip or a tag asks for its own menu (DateChipMenu, the
// link menu), never the block's menu or the touch selection mode.
void TestAtramentEditing::chipAndTagMenus()
{
    using namespace std::chrono_literals;
    Harness h(u"- [ ] Kupić płytki 📅 2026-10-16 #zakupy\n"_s);
    QString menuFor;
    int blockMenus = 0;
    int held = 0;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        v.onLinkMenu = [&](int, const QString &href, at::Point) { menuFor = href; };
        v.onBlockMenu = [&](int, at::Point) { ++blockMenus; };
        v.onLongPressRow = [&](int) { ++held; };
        cx.notify();
    });
    h.tw.settle();
    const std::optional<at::Point> date = h.view().linkPoint(0, u"date:"_s);
    QVERIFY(date);
    h.tw.simulateClick(*date, at::MouseButton::Right);
    QVERIFY2(menuFor.startsWith(u"date:"_s), qPrintable(menuFor));
    QCOMPARE(blockMenus, 0);
    const std::optional<at::Point> tag = h.view().linkPoint(0, u"tag:"_s);
    QVERIFY(tag);
    h.tw.simulateTouchDown(*tag);
    h.tw.advance(600ms);
    h.tw.simulateTouchUp(*tag);
    QVERIFY2(menuFor.startsWith(u"tag:"_s), qPrintable(menuFor));
    QCOMPARE(held, 0);
    // Beside them: the block's menu.
    const std::optional<at::Point> box = h.view().taskBoxPoint(0);
    QVERIFY(box);
    h.tw.simulateClick({box->x + 40, box->y}, at::MouseButton::Right);
    QCOMPARE(blockMenus, 1);
}

// Revealing an area near the end of a page whose rows below the view are not measured yet (their
// estimates one line, the rows wrapping to several): the area ends in view, not where the last
// frame's estimated height let the scroll go.
void TestAtramentEditing::revealPastEstimatedRows()
{
    QString md;
    for (int k = 0; k < 12; ++k)
        md += u"- krótki %1\n"_s.arg(k);
    for (int k = 0; k < 12; ++k)
        md += u"- długi %1: zażółć gęślą jaźń, pchnąć w tę łódź jeża lub ośm skrzyń fig, a potem jeszcze raz to samo, "
              "bo tak się pisze notatki, które zawijają się na kilka linii w wąskim oknie\n"_s.arg(k);
    Harness h(md);
    const int row = 22;
    const std::optional<at::Rect> before = h.view().rowBounds(row);
    QVERIFY(before && before->top() > 400);
    // A caret's area at the row's top (BlockEditor.ensureVisible): it ends in view.
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        v.reveal(at::Rect::fromXYWH(40, before->top(), 2, 24), 24, 400, cx);
    });
    h.tw.settle();
    const std::optional<at::Rect> after = h.view().rowBounds(row);
    QVERIFY(after);
    QVERIFY2(after->top() >= 0 && after->top() + 24 <= 400.5f,
             qPrintable(u"%1 + %2"_s.arg(after->top()).arg(after->height())));
    // A whole row (BlockEditor.ensureRowVisible): measured first, shown whole.
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) { QVERIFY(v.revealRow(23, cx)); });
    h.tw.settle();
    const std::optional<at::Rect> last = h.view().rowBounds(23);
    QVERIFY(last);
    QVERIFY2(last->top() >= 0 && last->bottom() <= 400.5f, qPrintable(u"%1 + %2"_s.arg(last->top()).arg(last->height())));
}

// The edited field holds prose (the suggestions follow it) only in a text block: not in code, a
// calculation, a diagram's or a formula's source (CodeBlockView's InlineEditor offers none).
void TestAtramentEditing::sourcesAreNoProse()
{
    Harness h(u"Akapit z [[linkiem]].\n\n```luau\nlocal x = 1\n```\n\n```calc\na = 2\n```\n"_s);
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        v.setDrawsCode(true, PageView::CodeLook{}, cx);
        v.setDrawsCalc(true, PageView::CalcLook{}, cx);
    });
    h.tw.settle();
    h.controller.startEditing(0, -1);
    h.tw.settle();
    QVERIFY(h.view().editState().prose);
    h.controller.startEditing(1, -1);
    h.tw.settle();
    QCOMPARE(h.view().editState().row, 1);
    QVERIFY(!h.view().editState().prose);
    h.controller.startEditing(2, -1);
    h.tw.settle();
    QCOMPARE(h.view().editState().row, 2);
    QVERIFY(!h.view().editState().prose);
}

// Where a character of the edited text is (AtramentView.editPoint: the self-tests' clicks on a
// word of the field): a click there puts the caret before it.
void TestAtramentEditing::pointsInTheEditedText()
{
    Harness h(u"- Ala ma kotta i psa\n- drugi\n"_s);
    QVERIFY(!h.view().editPoint(3));
    h.controller.startEditing(0, -1);
    h.tw.settle();
    const std::optional<at::Point> p = h.view().editPoint(9);
    QVERIFY(p);
    h.tw.simulateClick(*p);
    h.tw.settle();
    QCOMPARE(h.controller.editingRow(), 0);
    QCOMPARE(h.inputCaret(), 9);
    QVERIFY(!h.view().editPoint(400));
}

// A right-click or a finger held on a task's box asks for its status menu (BlockPartTaskBox's
// menuRequested: TaskStatusMenu), never the block's menu or the selection mode, and toggles
// nothing; a plain click still toggles.
void TestAtramentEditing::taskBoxMenu()
{
    using namespace std::chrono_literals;
    Harness h(u"- [ ] Kupić płytki 📅 2026-10-16\n- zwykły\n"_s);
    int menuFor = -1;
    int blockMenus = 0;
    int held = 0;
    int toggled = 0;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        v.onTaskMenu = [&](int row, at::Point) { menuFor = row; };
        v.onBlockMenu = [&](int, at::Point) { ++blockMenus; };
        v.onLongPressRow = [&](int) { ++held; };
        v.onToggleTask = [&](int) { ++toggled; };
        cx.notify();
    });
    h.tw.settle();
    const std::optional<at::Point> box = h.view().taskBoxPoint(0);
    QVERIFY(box);
    h.tw.simulateClick(*box, at::MouseButton::Right);
    QCOMPARE(menuFor, 0);
    QCOMPARE(blockMenus, 0);
    QCOMPARE(toggled, 0);
    menuFor = -1;
    h.tw.simulateTouchDown(*box);
    h.tw.advance(600ms);
    h.tw.simulateTouchUp(*box);
    QCOMPARE(menuFor, 0);
    QCOMPARE(held, 0);
    QCOMPARE(toggled, 0);
    h.tw.advance(400ms);
    h.tw.simulateClick(*box);
    QCOMPARE(toggled, 1);
}

// Ctrl+Shift+Enter in the edited block asks for its status menu at the caret (BlockEditor decides
// whether the block can have one): the status does not cycle, the text and the caret stay.
void TestAtramentEditing::taskMenuAtTheCaret()
{
    Harness h(u"- [ ] Wywieźć gruz\n- zwykły\n"_s);
    int menuFor = -1;
    at::Point at;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onTaskMenuAtCaret = [&](int row, at::Point p) {
            menuFor = row;
            at = p;
        };
    });
    h.clickInto(0, 3);
    QCOMPARE(h.controller.editingRow(), 0);
    const int caret = h.inputCaret();
    h.tw.simulateKeystrokes(u"ctrl-shift-enter");
    QCOMPARE(menuFor, 0);
    QCOMPARE(h.model()->index(0).data(BlockListModel::TaskStatusRole).toString(), u"todo"_s);
    QCOMPARE(h.inputText(), u"Wywieźć gruz"_s);
    QCOMPARE(h.inputCaret(), caret);
    const std::optional<at::Point> p = h.view().editPoint(caret);
    QVERIFY(p && std::abs(at.x - p->x) < 2 && at.y > p->y);
}

void TestAtramentEditing::textMenuOnARightClick()
{
    // InlineEditor's text menu (BlockEditor.openTextMenu): a right-click in the edited text, the
    // caret moved there unless the click is in the selection; beside the text the block's menu.
    Harness h(u"- Jadę w\u00a0góry z\u00a0Anią\n- Drugi punkt\n"_s);
    int blockMenus = 0;
    QList<int> menuRows;
    QList<bool> spelled;
    at::Point menuAt;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onBlockMenu = [&](int, at::Point) { ++blockMenus; };
        v.onTextMenu = [&](int row, const std::optional<PageView::Misspelling> &spelling, at::Point at) {
            menuRows.append(row);
            spelled.append(bool(spelling));
            menuAt = at;
        };
    });
    h.clickInto(0, 1);
    QCOMPARE(h.view().editedRow(), 0);
    const at::Point inWord = h.editPoint(8);
    h.tw.simulateClick(inWord, at::MouseButton::Right);
    h.tw.settle();
    QCOMPARE(menuRows, QList<int>{0});
    QCOMPARE(spelled, QList<bool>{false});
    QCOMPARE(menuAt.x, inWord.x);
    QCOMPARE(blockMenus, 0);
    QCOMPARE(h.inputCaret(), 8);
    QCOMPARE(h.controller.editingRow(), 0);
    // A selection: a right-click inside it keeps it (the menu acts on it), outside it the caret moves.
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) { v.selectInEdited(0, 5, 12, cx); });
    h.tw.settle();
    h.tw.simulateClick(h.editPoint(9), at::MouseButton::Right);
    h.tw.settle();
    QCOMPARE(menuRows.size(), 2);
    QCOMPARE(h.inputSelection().start, 5);
    QCOMPARE(h.inputSelection().end, 12);
    h.tw.simulateClick(h.editPoint(2), at::MouseButton::Right);
    h.tw.settle();
    QCOMPARE(menuRows.size(), 3);
    QVERIFY(h.inputSelection().isEmpty());
    QCOMPARE(h.inputCaret(), 2);
    // Beside the text (the bullet's column): the block's menu; a drawn row's text: the block's too.
    const at::Rect field = *h.view().input()->read(h.app).bounds();
    h.tw.simulateClick({field.left() - 8, inWord.y}, at::MouseButton::Right);
    QCOMPARE(blockMenus, 1);
    h.tw.simulateClick(h.pointOf(1, 3), at::MouseButton::Right);
    QCOMPARE(blockMenus, 2);
    QCOMPARE(menuRows.size(), 3);
}

void TestAtramentEditing::textCommandsActOnTheSelection()
{
    // The menu's Cut, Copy, Paste and Select all: what the field's keys do — the controller's exact
    // copy (no-break spaces kept), its paste (Markdown into blocks), the whole text selected.
    Harness h(u"- Jadę w\u00a0góry z\u00a0Anią\n- Drugi punkt\n"_s);
    h.clickInto(0, 1);
    QVERIFY(!h.textCommand(PageView::TextCommand::Copy)); // nothing selected
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) { v.selectInEdited(0, 5, 13, cx); });
    h.tw.settle();
    QVERIFY(h.textCommand(PageView::TextCommand::Copy));
    QCOMPARE(h.controller.clipboardText(), u"w\u00a0góry z"_s);
    QCOMPARE(h.editText(0), u"Jadę w\u00a0góry z\u00a0Anią"_s);
    QVERIFY(h.textCommand(PageView::TextCommand::Cut));
    QCOMPARE(h.editText(0), u"Jadę \u00a0Anią"_s);
    QCOMPARE(h.inputText(), u"Jadę \u00a0Anią"_s);
    QCOMPARE(h.inputCaret(), 5);
    QVERIFY(h.textCommand(PageView::TextCommand::Paste));
    QCOMPARE(h.editText(0), u"Jadę w\u00a0góry z\u00a0Anią"_s);
    QVERIFY(h.textCommand(PageView::TextCommand::SelectAll));
    QCOMPARE(h.inputSelection().start, 0);
    QCOMPARE(h.inputSelection().end, int(h.inputText().size()));
    // A pasted list becomes blocks (PageController::pasteClipboard), its answer for the host.
    QGuiApplication::clipboard()->setText(u"- pierwszy\n- drugi"_s);
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) { v.selectInEdited(0, 0, 0, cx); });
    h.tw.settle();
    const int count = h.model()->rowCount();
    QVariantMap pasted;
    QVERIFY(h.textCommand(PageView::TextCommand::Paste, &pasted));
    QCOMPARE(h.model()->rowCount(), count + 1);
    QVERIFY(pasted.value(u"row"_s, -1).toInt() >= 0);
}

QTEST_MAIN(TestAtramentEditing)
#include "tst_atrament_editing.moc"
