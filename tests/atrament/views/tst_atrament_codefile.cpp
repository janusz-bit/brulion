// Code mode's file view drawn by Atrament (src/app/views/atrament/codelinesview.h; docs/ATRAMENT.md
// "The views in Atrament (M3)", step 7): the lines of a model with CodeFileDocument's roles
// (`number`, `text`, `segments`; its `maxColumns`) — each line's number in a gutter that stays at
// the left edge while the lines scroll sideways, its text in its segments' colours, the marked and
// the selected lines tinted; a click, Shift+click and a drag over the numbers asking for lines, a
// right-click's menu, Esc / Ctrl+C / Ctrl+F, a line shown and the top line kept, for screen
// readers a list of lines. The selection is CodeFileView's: the harness answers as it does
// (select(), the menu's line, clear) and gives the state back with the look.
#include "codelinesview.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QStandardItemModel>
#include <QTest>

#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

// A file's lines as CodeFileDocument gives them: their number, text and segments (maps of text,
// colour, matched), the longest line's columns.
class LinesModel : public QStandardItemModel {
    Q_OBJECT
    Q_PROPERTY(int maxColumns MEMBER maxColumns)
public:
    enum { NumberRole = Qt::UserRole + 1, HtmlRole, TextRole, SegmentsRole };
    int maxColumns = 0;
    QHash<int, QByteArray> roleNames() const override
    {
        return {{NumberRole, "number"}, {HtmlRole, "html"}, {TextRole, "text"}, {SegmentsRole, "segments"}};
    }
    void addLine(const QVariantList &segments)
    {
        QString text;
        for (const QVariant &s : segments)
            text += s.toMap().value(u"text"_s).toString();
        auto *item = new QStandardItem;
        item->setData(rowCount() + 1, NumberRole);
        item->setData(text, TextRole);
        item->setData(segments, SegmentsRole);
        appendRow(item);
        maxColumns = std::max(maxColumns, int(text.size()));
    }
};

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf",
                                 "ui/BrulionJetBrainsMono-Regular.ttf", "ui/BrulionJetBrainsMono-Bold.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

QVariantMap segment(const QString &text, const QString &colour = {}, bool matched = false)
{
    return {{u"text"_s, text}, {u"colour"_s, colour}, {u"matched"_s, matched}};
}

// Colours a test tells apart.
CodeLinesLook testLook()
{
    CodeLinesLook look;
    look.background = at::rgb(0xffffff);
    look.text = at::rgb(0x202020);
    look.faint = at::rgb(0x909090);
    look.gutter = at::rgb(0xe0e0ff);
    look.selection = at::rgb(0xa0ffa0);
    look.mark = at::rgb(0xffe080);
    look.textSize = 13;
    look.lineHeight = 20;
    look.charWidth = 8;
    look.padding = 8;
    look.monoFamily = u"Brulion JetBrains Mono";
    return look;
}

struct Harness {
    LinesModel model;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<CodeLinesView> view;
    QStringList actions;

    CodeLinesLook look = testLook();

    explicit Harness(int lines = 40, at::Size size = {400, 300}) : tw(platform->newWindow(size, 1))
    {
        model.addLine({segment(u"int "_s, u"#ff0000"_s), segment(u"main() {"_s)});
        model.addLine({segment(u"    return "_s, u"#ff0000"_s), segment(u"0; // żółw"_s, u"#0000ff"_s)});
        model.addLine({segment(u"}"_s)});
        for (int n = 4; n <= lines; ++n)
            model.addLine({segment(u"linia %1 źdźbła"_s.arg(n))});
        view = app.newEntity<CodeLinesView>(&model);
        view.update(app, [this](CodeLinesView &v, at::Context<CodeLinesView> &cx) {
            v.setLook(testLook(), cx);
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    if (it.key() != u"x" && it.key() != u"y")
                        parts.append(it.key() + u'=' + it.value().toString());
                actions.append(parts.join(u' '));
                answer(action, args);
            };
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    // CodeFileView's answers: select(line, extend), the menu's line selected unless it is, clear.
    void answer(const QString &action, const QVariantMap &args)
    {
        const int line = args.value(u"line"_s).toInt();
        if (action == u"select" || (action == u"menu" && !look.selects(line))) {
            if (!args.value(u"extend"_s).toBool() || look.selFrom <= 0)
                look.selFrom = line;
            look.selTo = line;
        } else if (action == u"clear") {
            look.selFrom = look.selTo = 0;
        } else {
            return;
        }
        // (The view's own entity is being updated: the look given back after it.)
        QMetaObject::invokeMethod(&model, [this] { setState(); }, Qt::QueuedConnection);
    }
    void setState()
    {
        view.update(app, [this](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.setLook(look, cx); });
        tw.settle();
    }
    int first()
    {
        QCoreApplication::processEvents();
        tw.settle();
        return look.selectionFirst();
    }
    int last()
    {
        QCoreApplication::processEvents();
        tw.settle();
        return look.selectionLast();
    }
    const CodeLinesView &lines() { return view.read(app); }
    at::Window &window() { return *app.windows().front(); }
    // A drawn line's part (row from 0).
    at::Rect part(int row, CodeLinesView::Part p) { return lines().partBounds(row, p).value_or(at::Rect{}); }
    at::Rect line(int row) { return part(row, CodeLinesView::Part::Line); }
    at::Rect number(int row) { return part(row, CodeLinesView::Part::Number); }
    at::Rect text(int row) { return part(row, CodeLinesView::Part::Text); }
    QString dump() { return str(window().accessibilityTree().dump()); }
    at::Pixel pixel(at::Point p) { return tw.pixel(int(p.x), int(p.y)); }
    bool near(at::Color c, at::Pixel p, int d = 10)
    {
        return std::abs(int(c.r * 255) - p.r) <= d && std::abs(int(c.g * 255) - p.g) <= d
               && std::abs(int(c.b * 255) - p.b) <= d;
    }
    // A pixel close to `rgb` inside `r`.
    bool inkIn(at::Rect r, int red, int green, int blue)
    {
        for (int y = int(r.top()); y < int(r.bottom()); ++y)
            for (int x = int(r.left()); x < int(r.right()); ++x) {
                const at::Pixel p = tw.pixel(x, y);
                if (std::abs(p.r - red) < 60 && std::abs(p.g - green) < 60 && std::abs(p.b - blue) < 60)
                    return true;
            }
        return false;
    }
};

} // namespace

class TestAtramentCodeFile : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void linesDrawnWithNumbersAndColours();
    void gutterStaysWhileScrolledSideways();
    void clickAndShiftClickSelect();
    void dragOverTheNumbersSelects();
    void rightClickAsksForTheMenu();
    void keys();
    void lineShownAndTopLineKept();
    void modelChangesAreDrawn();
    void lookFromAMap();
    void partsByName();
    void noModel();
    void scrollingAfterAShownLine();
    void sidewaysBarFollowsAndDrives();
    void sidewaysScrollAlone();
    void dragEdges();
    void matchesAndTheMarkedNumber();
    void fingerTapSelects();
    void fingerOnTheNumbersSelectsWithoutScrolling();
    void fingerUpScrolls();
    void fingerAcrossMovesTheLinesSideways();
};

void TestAtramentCodeFile::linesDrawnWithNumbersAndColours()
{
    Harness h;
    const CodeLinesLook look = testLook();
    // Each line as tall as the look's line, its number right in the gutter (digits of "40", at
    // least two), its text after the gutter.
    QCOMPARE(h.line(0).height(), look.lineHeight);
    QCOMPARE(h.line(1).top(), h.line(0).bottom());
    QCOMPARE(h.lines().gutterWidth(), 2 * look.charWidth + 2 * look.padding);
    QCOMPARE(h.number(0).left(), h.line(0).left());
    QCOMPARE(h.number(0).width(), h.lines().gutterWidth());
    QVERIFY(h.text(0).left() >= h.number(0).right());
    QVERIFY(h.near(look.gutter, h.pixel({h.number(0).left() + 2, h.number(0).top() + 2})));
    QVERIFY(h.near(look.background, h.pixel({h.line(0).right() - 30, h.line(0).top() + 2})));
    // The segments' colours: "int " red, "0; // żółw" blue, the rest the text's.
    QVERIFY(h.inkIn(h.text(0), 255, 0, 0));
    QVERIFY(h.inkIn(h.text(1), 0, 0, 255));
    QVERIFY(!h.inkIn(h.text(2), 255, 0, 0));
    // For screen readers: a list of lines, each named by its number and text.
    const QString dump = h.dump();
    QVERIFY2(dump.contains(u"1 int main() {"_s) && dump.contains(u"2     return 0; // żółw"_s), qPrintable(dump));
    // Only the lines in view are drawn.
    QVERIFY(h.lines().drawnRows() < 20);
}

void TestAtramentCodeFile::gutterStaysWhileScrolledSideways()
{
    Harness h(40, {300, 300});
    h.model.addLine({segment(QString(200, u'x'))});
    h.model.maxColumns = 200;
    h.tw.settle();
    const CodeLinesLook look = testLook();
    // The lines as wide as the longest (its columns and two more), wider than the view.
    QCOMPARE(h.lines().contentWidth(), h.lines().gutterWidth() + look.padding + 202 * look.charWidth);
    const at::Rect number = h.number(0);
    const at::Rect text = h.text(0);
    // The wheel sideways: the text moves left, the numbers stay.
    h.tw.simulateScroll({150, 50}, {120, 0});
    h.tw.settle();
    QVERIFY(h.lines().scrollX() > 0);
    QCOMPARE(h.number(0).left(), number.left());
    QCOMPARE(h.number(0).top(), h.line(0).top());
    QCOMPARE(h.text(0).left(), text.left() - h.lines().scrollX());
    // Never past the end, nor before the start.
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.setScrollX(1e6f, cx); });
    h.tw.settle();
    QCOMPARE(h.lines().scrollX(), h.lines().contentWidth() - 300);
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.setScrollX(-5, cx); });
    h.tw.settle();
    QCOMPARE(h.lines().scrollX(), 0.0f);
    // A narrow file does not scroll sideways.
    Harness narrow(5, {600, 300});
    narrow.view.update(narrow.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.setScrollX(40, cx); });
    narrow.tw.settle();
    QCOMPARE(narrow.lines().scrollX(), 0.0f);
}

void TestAtramentCodeFile::clickAndShiftClickSelect()
{
    Harness h;
    const CodeLinesLook look = testLook();
    QCOMPARE(h.first(), 0);
    h.tw.simulateClick(h.text(1).center());
    QCOMPARE(h.actions.last(), u"select extend=false line=2"_s);
    QCOMPARE(h.first(), 2);
    QCOMPARE(h.last(), 2);
    // Shift+click: the selection grows to the line, either way.
    h.tw.simulateClick(h.text(4).center(), at::MouseButton::Left, at::Modifiers{.shift = true});
    QCOMPARE(h.actions.last(), u"select extend=true line=5"_s);
    QCOMPARE(h.first(), 2);
    QCOMPARE(h.last(), 5);
    h.tw.simulateClick(h.text(0).center(), at::MouseButton::Left, at::Modifiers{.shift = true});
    QCOMPARE(h.first(), 1);
    QCOMPARE(h.last(), 2);
    // The selected lines and their numbers in the selection's colour, the others not.
    QVERIFY(h.near(look.selection, h.pixel({h.line(1).right() - 30, h.line(1).top() + 2})));
    QVERIFY(h.near(look.selection, h.pixel({h.number(0).left() + 2, h.number(0).top() + 2})));
    QVERIFY(h.near(look.background, h.pixel({h.line(3).right() - 30, h.line(3).top() + 2})));
    // A click alone: that line only.
    h.tw.simulateClick(h.number(6).center());
    QCOMPARE(h.first(), 7);
    QCOMPARE(h.last(), 7);
}

void TestAtramentCodeFile::dragOverTheNumbersSelects()
{
    Harness h;
    const at::Point from = h.number(2).center();
    const at::Point to = h.number(6).center();
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove(h.number(4).center(), at::MouseButton::Left);
    QCOMPARE(h.last(), 5);
    h.tw.simulateMouseMove(to, at::MouseButton::Left);
    h.tw.simulateMouseUp(to);
    QCOMPARE(h.first(), 3);
    QCOMPARE(h.last(), 7);
    QCOMPARE(h.actions.last(), u"select extend=true line=7"_s);
    // Up again: the range from the line pressed.
    h.tw.simulateMouseDown(h.number(6).center());
    h.tw.simulateMouseMove(h.number(1).center(), at::MouseButton::Left);
    h.tw.simulateMouseUp(h.number(1).center());
    QCOMPARE(h.first(), 2);
    QCOMPARE(h.last(), 7);
    // A move after the release selects nothing more, nor a press on a line's text dragged.
    h.tw.simulateMouseMove(h.number(9).center());
    QCOMPARE(h.last(), 7);
    const qsizetype asked = h.actions.size();
    h.tw.simulateMouseDown(h.text(10).center());
    h.tw.simulateMouseMove(h.text(12).center(), at::MouseButton::Left);
    QCOMPARE(h.actions.size(), asked);
    h.tw.simulateMouseUp(h.text(12).center());
}

void TestAtramentCodeFile::rightClickAsksForTheMenu()
{
    Harness h;
    // On a line out of the selection: that line selected, the menu asked for.
    h.tw.simulateClick(h.text(3).center(), at::MouseButton::Right);
    QCOMPARE(h.first(), 4);
    QCOMPARE(h.actions.last(), u"menu line=4"_s);
    // Inside a selection: it stays.
    h.tw.simulateClick(h.text(5).center(), at::MouseButton::Left, at::Modifiers{.shift = true});
    h.tw.simulateClick(h.text(4).center(), at::MouseButton::Right);
    QCOMPARE(h.first(), 4);
    QCOMPARE(h.last(), 6);
    QCOMPARE(h.actions.last(), u"menu line=5"_s);
}

void TestAtramentCodeFile::keys()
{
    Harness h;
    h.tw.simulateClick(h.text(1).center());
    h.tw.simulateClick(h.text(2).center(), at::MouseButton::Left, at::Modifiers{.shift = true});
    QCOMPARE(h.last(), 3);
    h.tw.simulateKeystrokes(u"ctrl-c");
    QCOMPARE(h.actions.last(), u"copy"_s);
    h.tw.simulateKeystrokes(u"ctrl-f");
    QCOMPARE(h.actions.last(), u"find"_s);
    h.tw.simulateKeystrokes(u"escape");
    QCOMPARE(h.actions.last(), u"clear"_s);
    QCOMPARE(h.first(), 0);
    // Nothing selected: Ctrl+C and Esc ask nothing and go on to what is around the view, as other
    // keys do.
    const qsizetype asked = h.actions.size();
    QVERIFY(!h.tw.simulateKeystrokes(u"ctrl-c"));
    QVERIFY(!h.tw.simulateKeystrokes(u"escape"));
    QVERIFY(!h.tw.simulateKeystrokes(u"a"));
    QCOMPARE(h.actions.size(), asked);
}

void TestAtramentCodeFile::lineShownAndTopLineKept()
{
    Harness h(200);
    const CodeLinesLook look = testLook();
    // Line 120 shown (CodeFileView marks it): in the middle of the view, tinted.
    h.look.marked = 120;
    h.setState();
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.showRow(119, cx); });
    h.tw.settle();
    const at::Rect marked = h.line(119);
    QCOMPARE(marked.top(), (300 - look.lineHeight) / 2);
    QVERIFY(h.near(look.mark, h.pixel({marked.right() - 30, marked.top() + 2})));
    // The first line in view; another one put at the top (a file read again keeps its place).
    QVERIFY(h.lines().currentRow() > 100 && h.lines().currentRow() < 119);
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.revealRow(49, cx); });
    h.tw.settle();
    QCOMPARE(h.lines().currentRow(), 49);
    QCOMPARE(h.line(49).top(), h.window().viewportSize().height - h.window().viewportSize().height); // (at the top)
    // −1: the start, the first line at the very top.
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.showRow(-1, cx); });
    h.tw.settle();
    QCOMPARE(h.lines().currentRow(), 0);
    QCOMPARE(h.line(0).top(), 0.0f);
}

void TestAtramentCodeFile::modelChangesAreDrawn()
{
    Harness h(3);
    QVERIFY(!h.dump().contains(u"nowa linia"_s));
    h.model.addLine({segment(u"nowa linia"_s)});
    h.tw.settle();
    QVERIFY(h.dump().contains(u"4 nowa linia"_s));
    h.model.item(0)->setData(QVariantList{segment(u"zmieniona"_s)}, LinesModel::SegmentsRole);
    h.model.item(0)->setData(u"zmieniona"_s, LinesModel::TextRole);
    h.tw.settle();
    QVERIFY(h.dump().contains(u"1 zmieniona"_s));
    h.model.clear();
    h.tw.settle();
    QCOMPARE(h.lines().drawnRows(), 0);
}

void TestAtramentCodeFile::lookFromAMap()
{
    const CodeLinesLook look = CodeLinesLook::fromMap({{u"background"_s, QColor(u"#101010"_s)},
                                                       {u"selection"_s, QColor(u"#00ff00"_s)},
                                                       {u"lineHeight"_s, 24},
                                                       {u"charWidth"_s, 9.5},
                                                       {u"monoFamily"_s, u"Brulion JetBrains Mono"_s},
                                                       {u"selFrom"_s, 7},
                                                       {u"selTo"_s, 3},
                                                       {u"marked"_s, 12}});
    QCOMPARE(look.selectionFirst(), 3);
    QCOMPARE(look.selectionLast(), 7);
    QVERIFY(look.selects(3) && look.selects(7) && !look.selects(2) && !look.selects(8));
    QCOMPARE(look.marked, 12);
    QVERIFY(!CodeLinesLook{}.selects(0));
    QCOMPARE(look.lineHeight, 24.0f);
    QCOMPARE(look.charWidth, 9.5f);
    QCOMPARE(look.background.r, at::rgb(0x101010).r);
    QCOMPARE(look.selection.g, 1.0f);
    QCOMPARE(str(look.monoFamily), u"Brulion JetBrains Mono"_s);
}

void TestAtramentCodeFile::partsByName()
{
    QCOMPARE(CodeLinesView::partNamed(u"number"_s), CodeLinesView::Part::Number);
    QCOMPARE(CodeLinesView::partNamed(u"text"_s), CodeLinesView::Part::Text);
    QCOMPARE(CodeLinesView::partNamed(u"line"_s), CodeLinesView::Part::Line);
    QCOMPARE(CodeLinesView::partNamed(QString()), CodeLinesView::Part::Line);
}

void TestAtramentCodeFile::noModel()
{
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw = platform->newWindow({300, 200}, 1);
    at::Entity<CodeLinesView> view = app.newEntity<CodeLinesView>(nullptr);
    app.openWindow(tw, view);
    tw.settle();
    QCOMPARE(view.read(app).drawnRows(), 0);
    QCOMPARE(view.read(app).currentRow(), 0);
    // (The gutter still as wide as two digits.)
    QCOMPARE(view.read(app).gutterWidth(), 2 * CodeLinesLook{}.charWidth + 2 * CodeLinesLook{}.padding);
}

void TestAtramentCodeFile::scrollingAfterAShownLine()
{
    Harness h(200);
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.showRow(119, cx); });
    h.tw.settle();
    const int shown = h.lines().currentRow();
    // The wheel goes on from there: the line shown is not put back.
    h.tw.simulateScroll({150, 150}, {0, 200});
    h.tw.settle();
    QCOMPARE(h.lines().currentRow(), shown + 10);
    // Lines out of the file: showRow goes to the start, revealRow does nothing.
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.showRow(500, cx); });
    h.tw.settle();
    QCOMPARE(h.lines().currentRow(), 0);
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.revealRow(30, cx); });
    h.tw.settle();
    h.view.update(h.app,
                  [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.showRow(200, cx); }); // (one past the last)
    h.tw.settle();
    QCOMPARE(h.lines().currentRow(), 0);
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.revealRow(30, cx); });
    h.tw.settle();
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.revealRow(0, cx); });
    h.tw.settle();
    QCOMPARE(h.lines().currentRow(), 0);
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.revealRow(30, cx); });
    h.tw.settle();
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) {
        v.revealRow(-1, cx);
        v.revealRow(200, cx);
    });
    h.tw.settle();
    QCOMPARE(h.lines().currentRow(), 30);
    // A look without a line height: no line in view is counted.
    CodeLinesLook flat = h.look;
    flat.lineHeight = 0;
    h.view.update(h.app, [&flat](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.setLook(flat, cx); });
    QCOMPARE(h.lines().currentRow(), 0);
}

void TestAtramentCodeFile::sidewaysBarFollowsAndDrives()
{
    Harness h(40, {300, 300});
    h.model.addLine({segment(QString(200, u'x'))});
    h.model.maxColumns = 200;
    h.tw.settle();
    // Exactly as wide as the view (32 + 8 + 45 × 8 = 400): no bar.
    Harness exact(41, {400, 300});
    exact.model.maxColumns = 43;
    exact.view.update(exact.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.revealRow(40, cx); });
    exact.tw.settle();
    QCOMPARE(exact.lines().contentWidth(), 400.0f);
    QCOMPARE(exact.lines().currentRow(), 41 - 15); // (the whole 300 px: no bar)
    // The bar under the lines: the lines' viewport ten px shorter (the last line at the end lower).
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.revealRow(40, cx); });
    h.tw.settle();
    QCOMPARE(h.lines().currentRow(), 41 - 14); // (41 lines of 20 px in 290 px: the last at the bottom)
    // Shift and a vertical wheel scroll sideways too; a line shown is read from its start.
    h.tw.simulateScroll({150, 50}, {0, 120}, at::Modifiers{.shift = true});
    h.tw.settle();
    QCOMPARE(h.lines().scrollX(), 120.0f);
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.showRow(5, cx); });
    h.tw.settle();
    QCOMPARE(h.lines().scrollX(), 0.0f);
    // The wheel moves the bar's thumb: at the far right after the lines' end.
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.setScrollX(1e6f, cx); });
    h.tw.settle();
    const at::Color thumb = at::rgba(0x8080808c);
    std::optional<at::Rect> bar;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == thumb && q->bounds.top() > 285)
            bar = q->bounds;
    QString quads;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->bounds.top() > 270)
            quads += u"[%1,%2 %3x%4 a%5] "_s.arg(q->bounds.left())
                             .arg(q->bounds.top())
                             .arg(q->bounds.width())
                             .arg(q->bounds.height())
                             .arg(q->background.color.a);
    QVERIFY2(bar, qPrintable(quads));
    QVERIFY2(bar->right() > 280, qPrintable(QString::number(bar->right())));
    // The thumb dragged left: the lines follow.
    const float before = h.lines().scrollX();
    const at::Point grip{bar->center().x, bar->center().y};
    h.tw.simulateMouseDown(grip);
    h.tw.simulateMouseMove({grip.x - 60, grip.y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({grip.x - 60, grip.y});
    h.tw.settle();
    QVERIFY2(h.lines().scrollX() < before - 100, qPrintable(u"%1 → %2"_s.arg(before).arg(h.lines().scrollX())));
    // (And drawn there: the lines laid out again after the bar moved them.)
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.setScrollX(0, cx); });
    h.tw.settle();
    const float start = h.text(0).left();
    h.tw.simulateMouseDown(grip);
    h.tw.simulateMouseMove({grip.x - 60, grip.y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({grip.x - 60, grip.y});
    h.tw.settle();
    QCOMPARE(h.text(0).left(), start - h.lines().scrollX());
}

// SidewaysScroll itself: clamped to what the content leaves, the wheel's x, Shift's vertical wheel
// (a vertical one alone is the list's), told whether it moved.
void TestAtramentCodeFile::sidewaysScrollAlone()
{
    const auto wheel = [](at::Point delta, bool shift) {
        at::ScrollWheelEvent e;
        e.delta = delta;
        e.modifiers.shift = shift;
        return e;
    };
    SidewaysScroll s;
    s.setWidths(1000, 400);
    QVERIFY(s.overflows());
    QVERIFY(!s.setOffset(0));
    QVERIFY(s.setOffset(700));
    QCOMPARE(s.offset(), 600.0f);
    QVERIFY(!s.setOffset(650));
    QVERIFY(!s.wheel(wheel({0, -50}, false)));
    QVERIFY(s.wheel(wheel({-100, 0}, false)));
    QCOMPARE(s.offset(), 500.0f);
    QVERIFY(s.wheel(wheel({0, -50}, true)));
    QCOMPARE(s.offset(), 450.0f);
    // (Shift with a sideways wheel: its x.)
    QVERIFY(s.wheel(wheel({-50, 30}, true)));
    QCOMPARE(s.offset(), 400.0f);
    s.setWidths(300, 400);
    QVERIFY(!s.overflows());
    QCOMPARE(s.offset(), 0.0f);
}

void TestAtramentCodeFile::dragEdges()
{
    Harness h(200);
    h.view.update(h.app, [](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.revealRow(20, cx); });
    h.tw.settle();
    // Scrolled: the drag's lines are the ones under the pointer, from 21 on.
    const at::Point from = h.number(22).center();
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove({from.x, from.y + 2}, at::MouseButton::Left); // (the same line: nothing asked)
    const qsizetype asked = h.actions.size();
    h.tw.simulateMouseMove({from.x, from.y + 4}, at::MouseButton::Left);
    QCOMPARE(h.actions.size(), asked);
    h.tw.simulateMouseMove(h.number(25).center(), at::MouseButton::Left);
    QCOMPARE(h.last(), 26);
    QCOMPARE(h.first(), 23);
    // Above the view's top: the first line at most.
    h.tw.simulateMouseMove({from.x, -500}, at::MouseButton::Left);
    h.tw.simulateMouseUp({from.x, -500});
    QCOMPARE(h.first(), 1);
    QCOMPARE(h.last(), 23);
    // A look without a line height mid-drag asks for nothing.
    h.tw.simulateMouseDown(h.number(22).center());
    CodeLinesLook flat = h.look;
    flat.lineHeight = 0;
    h.view.update(h.app, [&flat](CodeLinesView &v, at::Context<CodeLinesView> &cx) { v.setLook(flat, cx); });
    const qsizetype before = h.actions.size();
    h.tw.simulateMouseMove({from.x, from.y + 100}, at::MouseButton::Left);
    QCOMPARE(h.actions.size(), before);
}

void TestAtramentCodeFile::matchesAndTheMarkedNumber()
{
    Harness h(5);
    h.model.addLine({segment(u"żółw żółw żółw"_s)});
    h.model.addLine({segment(u"żółw żółw żółw"_s, QString(), true)});
    h.tw.settle();
    // A match bold: more ink than the same text not matched.
    auto ink = [&h](at::Rect r) {
        int n = 0;
        for (int y = int(r.top()); y < int(r.bottom()); ++y)
            for (int x = int(r.left()); x < int(r.left()) + 200; ++x)
                n += h.tw.pixel(x, y).r < 128 ? 1 : 0;
        return n;
    };
    QVERIFY2(ink(h.line(6)) > ink(h.line(5)) * 11 / 10, qPrintable(u"%1 %2"_s.arg(ink(h.line(6))).arg(ink(h.line(5)))));
    // The gutter on the line's top; the marked line's number in the text's colour, another's faint.
    QCOMPARE(h.number(0).top(), h.line(0).top());
    h.look.marked = 2;
    h.setState();
    QVERIFY(h.inkIn(h.number(1), 0x20, 0x20, 0x20));
    QVERIFY(!h.inkIn(h.number(2), 0x20, 0x20, 0x20));
}

// Touch (docs/ATRAMENT.md step 7, "Touch"): a tap on a line selects it alone.
void TestAtramentCodeFile::fingerTapSelects()
{
    Harness h;
    const at::Point at = h.text(4).center();
    h.tw.simulateTouchDown(at);
    h.tw.simulateTouchUp(at);
    QCOMPARE(h.first(), 5);
    QCOMPARE(h.last(), 5);
}

// A finger on the numbers selects from its line to the one it is over, and scrolls nothing.
void TestAtramentCodeFile::fingerOnTheNumbersSelectsWithoutScrolling()
{
    Harness h;
    const at::Point from = h.number(6).center();
    const at::Point to = h.number(2).center();
    h.tw.simulateTouchDown(from);
    h.tw.simulateTouchMove(h.number(4).center());
    QCOMPARE(h.first(), 5);
    QCOMPARE(h.last(), 7);
    h.tw.simulateTouchMove(to);
    h.tw.simulateTouchUp(to);
    QCOMPARE(h.first(), 3);
    QCOMPARE(h.last(), 7);
    QCOMPARE(h.lines().currentRow(), 0);
}

// A finger's drag up over the lines scrolls them, selecting nothing.
void TestAtramentCodeFile::fingerUpScrolls()
{
    Harness h;
    h.tw.simulateTouchDrag(h.text(10).center(), h.text(1).center(), std::chrono::milliseconds(300));
    h.tw.settle();
    QVERIFY2(h.lines().currentRow() >= 5, qPrintable(QString::number(h.lines().currentRow())));
    QCOMPARE(h.first(), 0);
}

// A finger's drag across a wide file moves the lines sideways from the slop on, the numbers staying,
// and selects nothing; a mouse's drag across moves nothing (it has the wheel and the bar).
void TestAtramentCodeFile::fingerAcrossMovesTheLinesSideways()
{
    Harness h(40, {300, 300});
    h.model.addLine({segment(QString(200, u'x'))});
    h.model.maxColumns = 200;
    h.tw.settle();
    const at::Rect number = h.number(2);
    const at::Rect text = h.text(2);
    const float y = text.center().y;
    const float slop = h.platform->touchSlop();
    h.tw.simulateTouchDown({250, y});
    // A finger held (the lines have its press, past the tap's wait) and its jitter within the slop:
    // nothing moves.
    h.tw.advance(std::chrono::milliseconds(200));
    h.tw.simulateTouchMove({250 - slop / 2, y});
    QCOMPARE(h.lines().scrollX(), 0.0f);
    for (float x = 240; x >= 100; x -= 10)
        h.tw.simulateTouchMove({x, y});
    QVERIFY2(std::abs(h.lines().scrollX() - (150 - slop)) < 0.5f, qPrintable(QString::number(h.lines().scrollX())));
    h.tw.settle();
    QCOMPARE(h.text(2).left(), text.left() - h.lines().scrollX()); // (drawn so)
    QCOMPARE(h.number(2).left(), number.left());
    // Back to the right: the lines follow.
    h.tw.simulateTouchMove({150, y});
    QVERIFY2(std::abs(h.lines().scrollX() - (100 - slop)) < 0.5f, qPrintable(QString::number(h.lines().scrollX())));
    h.tw.simulateTouchUp({150, y});
    QCOMPARE(h.first(), 0);
    QVERIFY(h.actions.filter(u"select"_s).isEmpty());
    // A mouse's drag across the text: nothing moves.
    const float before = h.lines().scrollX();
    h.tw.simulateMouseDown({250, y});
    h.tw.simulateMouseMove({100, y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({100, y});
    QCOMPARE(h.lines().scrollX(), before);
}

QTEST_MAIN(TestAtramentCodeFile)
#include "tst_atrament_codefile.moc"
