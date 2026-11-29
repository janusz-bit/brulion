// A database view's table edited by Atrament (docs/ATRAMENT.md "Database views", step (e);
// databasecells.cpp): a ```query with `view:table` over a notebook's pages with properties — a
// cell's value typed and written, Esc, Tab and the arrows, a checkbox, a status handed to QML, the
// cursor's keys, the rectangle and its TSV, a typed character, Ctrl+A, the answers told.
#include "blocklistmodel.h"
#include "databasecells.h"
#include "fakeeditorhost.h"
#include "pagecontroller.h"
#include "pageview.h"
#include "text/fonts.h"
#include "ui/testplatform.h"
#include "viewresultmodel.h"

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

const QString PagePath = u"Projekty.md"_s;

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

QString project(const QString &title, int cost, const QString &stage, bool done)
{
    return u"---\ntags: projekt\nkoszt: %1\netap: %2\ngotowe: %3\n---\n# %4\n"_s.arg(cost).arg(
            stage, done ? u"true"_s : u"false"_s, title);
}

const QString Query = u"Projekty\n\n```query\ntype:pages tag:projekt view:table sort:title\n"
                      "columns:title,koszt,etap,gotowe\n```\n\nPod widokiem.\n"_s;
const QString Board = u"Projekty\n\n```query\ntype:pages tag:projekt view:board group:etap sort:title\n"
                      "columns:title,koszt\n```\n\nPod widokiem.\n"_s;
constexpr int Koszt = 1;
constexpr int Etap = 2;
constexpr int Gotowe = 3;

struct Harness {
    FakeEditorHost host;
    PageController controller;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<PageView> page;
    int row = -1;        // the view's block
    QStringList answers; // "row: ok undo title error" of each edit told
    QStringList handed;  // "row viewRow column" handed to QML
    QStringList notices; // "level: text"
    QStringList opened;  // the rows opened (onQueryAnswer's answers' actions)

    explicit Harness(const QString &content = Query, bool tables = false) : tw(platform->newWindow({800, 700}, 1))
    {
        host.setFile(u"Dom.md"_s, project(u"Dom"_s, 100, u"plan"_s, false));
        host.setFile(u"Ogród.md"_s, project(u"Ogród"_s, 50, u"zakupy"_s, true));
        host.setFile(u"Łazienka.md"_s, project(u"Łazienka"_s, 70, u"płytki"_s, false));
        host.setFile(PagePath, content);
        controller.setNow(u"2026-11-28 10:00"_s);
        controller.setSaveDelay(1000000); // saved by the tests only
        controller.setHost(&host);
        controller.setPath(PagePath);
        page = app.newEntity<PageView>(controller.blocks());
        page.update(app, [this, tables](PageView &v, at::Context<PageView> &cx) {
            v.setController(&controller, cx);
            v.setDrawsMedia(PageView::Queries | PageView::Databases, PageView::MediaLook{}, cx);
            if (tables)
                v.setDrawsTables(true, PageView::TableLook{}, cx);
            v.onNotice = [this](const QString &text, const QString &level) { notices.append(level + u": "_s + text); };
            v.onQueryAnswer = [this](int, const QVariantMap &a) { opened.append(a.value(u"action"_s).toString()); };
            v.onDatabaseEdited = [this](int r, const QVariantMap &a) {
                answers.append(u"%1: %2 %3 %4 %5"_s.arg(r)
                                       .arg(a.value(u"ok"_s).toBool())
                                       .arg(a.value(u"undo"_s).toBool())
                                       .arg(a.value(u"title"_s).toString(), a.value(u"error"_s).toString()));
            };
            v.onDatabaseCell = [this](int r, int vr, int c) { handed.append(u"%1 %2 %3"_s.arg(r).arg(vr).arg(c)); };
        });
        app.openWindow(tw, page);
        window().setAccessibilityEnabled(true);
        tw.settle();
        for (int r = 0; r < model()->rowCount(); ++r)
            if (model()->index(r).data(BlockListModel::ViewRole).toString() == u"query")
                row = r;
        waitDrawn();
    }
    BlockListModel *model() const { return controller.blocks(); }
    const PageView &view() { return page.read(app); }
    at::Window &window() { return *app.windows().front(); }
    ViewResultModel *results() { return view().databaseModel(row); }
    // The view's results in and drawn by Atrament.
    bool waitDrawn()
    {
        for (int i = 0; i < 300 && !(view().drawsRow(std::size_t(row)) && cellAt(0, 0)); ++i) {
            QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
            tw.settle();
        }
        return view().drawsRow(std::size_t(row)) && cellAt(0, 0);
    }
    // Waits until the view's cards are drawn (a board, a calendar: no cells).
    bool waitCards()
    {
        for (int i = 0; i < 300 && !(view().drawsRow(std::size_t(row)) && view().databaseCardBounds(row, 0)); ++i) {
            QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
            tw.settle();
        }
        return view().drawsRow(std::size_t(row)) && view().databaseCardBounds(row, 0);
    }
    int groupOf(const QString &label)
    {
        for (int g = 0; results() && g < results()->groupCount(); ++g)
            if (results()->groupLabel(g) == label)
                return g;
        return -1;
    }
    // The model run again after an edit (its refresh timer) and drawn.
    void waitRefreshed(const std::function<bool()> &done)
    {
        for (int i = 0; i < 300 && !done(); ++i) {
            QTest::qWait(10);
            tw.settle();
        }
    }
    // The view's row of page `title` (sort:title: Dom, Łazienka, Ogród).
    int rowOf(const QString &title)
    {
        ViewResultModel *m = results();
        for (int r = 0; m && r < m->rowCount(); ++r)
            if (m->rowTitle(r) == title)
                return r;
        return -1;
    }
    std::optional<at::Rect> cellAt(int viewRow, int column) { return view().databaseCellBounds(row, viewRow, column); }
    void click(int viewRow, int column, at::Modifiers modifiers = {})
    {
        const std::optional<at::Rect> b = cellAt(viewRow, column);
        QVERIFY2(b, "the cell is drawn");
        tw.simulateClick(b->center(), at::MouseButton::Left, modifiers);
        tw.settle();
    }
    void keys(std::u16string_view k)
    {
        tw.simulateKeystrokes(k);
        tw.settle();
    }
    PageView::ViewCells cells() { return view().viewState().cells; }
    // The cursor on (viewRow, column), the anchor there too, edited or not.
    bool cursorOn(int viewRow, int column, bool edited)
    {
        const PageView::ViewCells c = cells();
        return c.row == row && c.cursorRow == viewRow && c.cursorColumn == column && c.anchorRow == viewRow
               && c.anchorColumn == column && c.editing == edited;
    }
    QString state()
    {
        const PageView::ViewCells c = cells();
        return u"row %1: (%2,%3)…(%4,%5) editing %6, field \"%7\""_s.arg(c.row)
                .arg(c.anchorRow)
                .arg(c.anchorColumn)
                .arg(c.cursorRow)
                .arg(c.cursorColumn)
                .arg(c.editing)
                .arg(fieldText());
    }
    QString fieldText()
    {
        const auto *input = view().viewCellInput();
        return input ? str(input->read(app).text()) : QString();
    }
    QString file(const QString &path) { return host.file(path); }
    QString clipboard() { return QGuiApplication::clipboard()->text(); }
};

// A view's grid for fieldBeside: `columns` columns, rows 0…rows−1, the cells that open a field.
struct Grid {
    int rows = 3;
    int columns = 4;
    std::function<bool(int, int)> opens = [](int, int c) { return c != 0 && c != 3; };
    ViewGrid grid() const
    {
        ViewGrid g;
        g.columns = columns;
        const int n = rows;
        g.neighbour = [n](int r, int step) {
            const int to = r + step;
            return to >= 0 && to < n ? to : -1;
        };
        g.opensField = opens;
        return g;
    }
};

} // namespace

class TestAtramentDatabases : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void fieldBesideSteps_data();
    void fieldBesideSteps();
    void cellBesideSteps_data();
    void cellBesideSteps();
    void valueTypedAndWritten();
    void escapeLeavesItUnwritten();
    void tabAndArrowsMoveTheEdit();
    void checkboxToggled();
    void statusHandedToQml();
    void cursorKeys();
    void rectangleCopiedAsTsv();
    void typedCharacterEdits();
    void cursorEnds();
    void cursorTakesOverFromThePage();
    void composedWordWritten();
    void cursorClampedWhenRowsGo();
    void otherKeysAndKinds();
    void cellsAndSummariesDrawn();
    void cursorAndRectangleDrawn();
    void cardDraggedToAnotherColumn();
    void cardDragCancelled();
    void pillDraggedToAnotherDay();
    void cardDraggedWithAFinger();
    void boardScrolledAtItsEdge();
    void cardDragTakesItsEvents();
    void cardDragEndsAnEdit();
    void calendarDayShowsThreePills();
};

void TestAtramentDatabases::fieldBesideSteps_data()
{
    QTest::addColumn<int>("row");
    QTest::addColumn<int>("column");
    QTest::addColumn<QString>("dir");
    QTest::addColumn<int>("toRow");
    QTest::addColumn<int>("toColumn");
    // Columns 1 and 2 open a field, 0 and 3 do not (a title, a checkbox).
    QTest::newRow("next in the row") << 0 << 1 << u"next"_s << 0 << 2;
    QTest::newRow("next wraps past the checkbox and the title") << 0 << 2 << u"next"_s << 1 << 1;
    QTest::newRow("next at the end: none") << 2 << 2 << u"next"_s << -1 << -1;
    QTest::newRow("previous wraps") << 1 << 1 << u"previous"_s << 0 << 2;
    QTest::newRow("previous at the start: none") << 0 << 1 << u"previous"_s << -1 << -1;
    QTest::newRow("right in the row") << 1 << 1 << u"right"_s << 1 << 2;
    QTest::newRow("right at the row's last field: none") << 1 << 2 << u"right"_s << -1 << -1;
    QTest::newRow("left in the row") << 1 << 2 << u"left"_s << 1 << 1;
    QTest::newRow("left at the row's first field: none") << 1 << 1 << u"left"_s << -1 << -1;
    QTest::newRow("down") << 0 << 2 << u"down"_s << 1 << 2;
    QTest::newRow("down at the last row: none") << 2 << 2 << u"down"_s << -1 << -1;
    QTest::newRow("up") << 2 << 1 << u"up"_s << 1 << 1;
    QTest::newRow("up at the first row: none") << 0 << 1 << u"up"_s << -1 << -1;
    QTest::newRow("an unknown way: none") << 0 << 1 << u"sideways"_s << -1 << -1;
}

void TestAtramentDatabases::fieldBesideSteps()
{
    QFETCH(int, row);
    QFETCH(int, column);
    QFETCH(QString, dir);
    QFETCH(int, toRow);
    QFETCH(int, toColumn);
    const std::optional<ViewCell> to = fieldBeside(Grid{}.grid(), {row, column}, dir);
    QCOMPARE(to ? to->row : -1, toRow);
    QCOMPARE(to ? to->column : -1, toColumn);
}

void TestAtramentDatabases::cellBesideSteps_data()
{
    QTest::addColumn<int>("row");
    QTest::addColumn<int>("column");
    QTest::addColumn<QString>("key");
    QTest::addColumn<int>("toRow");
    QTest::addColumn<int>("toColumn");
    // Any cell, 3 rows of 4 columns; at an edge the cursor stays.
    QTest::newRow("right") << 0 << 0 << u"right"_s << 0 << 1;
    QTest::newRow("right at the edge") << 0 << 3 << u"right"_s << 0 << 3;
    QTest::newRow("left") << 1 << 2 << u"left"_s << 1 << 1;
    QTest::newRow("left at the edge") << 1 << 0 << u"left"_s << 1 << 0;
    QTest::newRow("left to the first column") << 0 << 1 << u"left"_s << 0 << 0;
    QTest::newRow("shift-tab within the row") << 2 << 1 << u"shift-tab"_s << 2 << 0;
    QTest::newRow("down") << 0 << 2 << u"down"_s << 1 << 2;
    QTest::newRow("down at the last row") << 2 << 2 << u"down"_s << 2 << 2;
    QTest::newRow("up") << 1 << 3 << u"up"_s << 0 << 3;
    QTest::newRow("up at the first row") << 0 << 3 << u"up"_s << 0 << 3;
    QTest::newRow("tab") << 0 << 1 << u"tab"_s << 0 << 2;
    QTest::newRow("tab wraps to the next row") << 0 << 3 << u"tab"_s << 1 << 0;
    QTest::newRow("tab at the last cell") << 2 << 3 << u"tab"_s << 2 << 3;
    QTest::newRow("shift-tab wraps back") << 1 << 0 << u"shift-tab"_s << 0 << 3;
    QTest::newRow("shift-tab at the first cell") << 0 << 0 << u"shift-tab"_s << 0 << 0;
    QTest::newRow("home") << 1 << 2 << u"home"_s << 1 << 0;
    QTest::newRow("end") << 1 << 1 << u"end"_s << 1 << 3;
    QTest::newRow("ctrl-home") << 2 << 2 << u"ctrl-home"_s << 0 << 0;
    QTest::newRow("ctrl-end") << 0 << 1 << u"ctrl-end"_s << 2 << 3;
}

void TestAtramentDatabases::cellBesideSteps()
{
    QFETCH(int, row);
    QFETCH(int, column);
    QFETCH(QString, key);
    QFETCH(int, toRow);
    QFETCH(int, toColumn);
    const std::optional<ViewCell> to = cellBeside(Grid{}.grid(), {row, column}, key);
    QVERIFY(to);
    QCOMPARE(to->row, toRow);
    QCOMPARE(to->column, toColumn);
    QVERIFY(!cellBeside(Grid{}.grid(), {row, column}, u"pageup"_s)); // (not a cursor's key)
}

// A click on a cell that opens a field edits it in place, its text all selected; what is typed
// is written into the row's page with Enter, the cursor staying on the cell — the view Atrament's.
void TestAtramentDatabases::valueTypedAndWritten()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    const int dom = h.rowOf(u"Dom"_s);
    QVERIFY2(dom >= 0, "Dom's row");
    QCOMPARE(h.results()->columnType(Etap), u"text"_s);
    h.click(dom, Etap);
    QVERIFY2(h.cursorOn(dom, Etap, true), qPrintable(h.state()));
    QCOMPARE(h.fieldText(), u"plan"_s);
    const auto *input = h.view().viewCellInput();
    QVERIFY(input);
    QCOMPARE(input->read(h.app).selection().anchor, 0);
    QCOMPARE(input->read(h.app).selection().focus, 4);
    QVERIFY(h.handed.isEmpty());
    QVERIFY(h.view().drawsRow(std::size_t(h.row)));
    // (The field named by its column, for screen readers.)
    const at::AccessibilityNode *field = nullptr;
    for (const at::AccessibilityNode *n : h.window().accessibilityTree().nodes())
        if (n->role == at::Role::TextInput)
            field = n;
    QVERIFY(field);
    QCOMPARE(str(field->name), u"etap"_s);
    h.tw.simulateTyping(u"budowa ścian");
    h.tw.settle();
    QCOMPARE(h.fieldText(), u"budowa ścian"_s);
    QVERIFY(h.file(u"Dom.md"_s).contains(u"etap: plan"_s)); // (not yet)
    h.keys(u"enter");
    QVERIFY2(h.file(u"Dom.md"_s).contains(u"etap: budowa ścian"_s), qPrintable(h.file(u"Dom.md"_s)));
    QVERIFY2(h.cursorOn(dom, Etap, false), qPrintable(h.state()));
    QCOMPARE(h.answers, (QStringList{u"%1: 1 1 Dom "_s.arg(h.row)}));
    QVERIFY(h.handed.isEmpty());
    // The model runs again: the new value drawn by Atrament, the cursor where it was.
    h.waitRefreshed([&h, dom] { return h.results()->cellText(dom, Etap) == u"budowa ścian"_s; });
    QCOMPARE(h.results()->cellText(dom, Etap), u"budowa ścian"_s);
    QVERIFY(h.view().drawsRow(std::size_t(h.row)));
    QVERIFY2(h.cursorOn(dom, Etap, false), qPrintable(h.state()));
    // Enter on the cursor edits it again; the same text written back: nothing written, nothing told.
    h.keys(u"enter");
    QVERIFY2(h.cursorOn(dom, Etap, true), qPrintable(h.state()));
    QCOMPARE(h.fieldText(), u"budowa ścian"_s);
    h.keys(u"enter");
    QCOMPARE(h.answers.size(), 1);
    // F2 edits too.
    h.keys(u"f2");
    QVERIFY2(h.cursorOn(dom, Etap, true), qPrintable(h.state()));
}

// Esc leaves the field unwritten, the cursor on its cell; Esc again ends the cursor.
void TestAtramentDatabases::escapeLeavesItUnwritten()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    const int ogrod = h.rowOf(u"Ogród"_s);
    h.click(ogrod, Koszt);
    QVERIFY2(h.cursorOn(ogrod, Koszt, true), qPrintable(h.state()));
    QCOMPARE(h.fieldText(), u"50"_s);
    h.tw.simulateTyping(u"999");
    h.keys(u"escape");
    QVERIFY2(h.cursorOn(ogrod, Koszt, false), qPrintable(h.state()));
    QVERIFY(h.file(u"Ogród.md"_s).contains(u"koszt: 50"_s));
    QVERIFY(h.answers.isEmpty());
    h.keys(u"escape");
    QCOMPARE(h.cells().row, -1);
    QVERIFY(h.file(u"Ogród.md"_s).contains(u"koszt: 50"_s)); // (the field's last text not written now either)
    QVERIFY(!h.view().viewCellInput() || !h.view().viewCellInput()->read(h.app).focusHandle().isFocused(h.window()));
}

// Tab, Shift+Tab and the arrows write the edited cell and edit the next one that opens a field;
// Tab with none left ends the edit as Enter does.
void TestAtramentDatabases::tabAndArrowsMoveTheEdit()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    const int dom = h.rowOf(u"Dom"_s), lazienka = h.rowOf(u"Łazienka"_s), ogrod = h.rowOf(u"Ogród"_s);
    QVERIFY(dom >= 0 && lazienka >= 0 && ogrod >= 0);
    h.click(dom, Koszt);
    h.tw.simulateTyping(u"120");
    h.keys(u"tab");
    QVERIFY2(h.cursorOn(dom, Etap, true), qPrintable(h.state()));
    QVERIFY2(h.file(u"Dom.md"_s).contains(u"koszt: 120"_s), qPrintable(h.file(u"Dom.md"_s)));
    QCOMPARE(h.fieldText(), u"plan"_s);
    // (Past the checkbox and the title: the next row's first field.)
    h.keys(u"tab");
    QVERIFY2(h.cursorOn(lazienka, Koszt, true), qPrintable(h.state()));
    h.keys(u"shift-tab");
    QVERIFY2(h.cursorOn(dom, Etap, true), qPrintable(h.state()));
    h.keys(u"down");
    QVERIFY2(h.cursorOn(lazienka, Etap, true), qPrintable(h.state()));
    h.keys(u"up");
    QVERIFY2(h.cursorOn(dom, Etap, true), qPrintable(h.state()));
    // ← moves only from the text's start, → from its end.
    h.keys(u"end left");
    QVERIFY2(h.cursorOn(dom, Etap, true), qPrintable(h.state()));
    h.keys(u"home left");
    QVERIFY2(h.cursorOn(dom, Koszt, true), qPrintable(h.state()));
    h.keys(u"end right");
    QVERIFY2(h.cursorOn(dom, Etap, true), qPrintable(h.state()));
    // The last field and Tab: written, the edit ended.
    h.keys(u"down down");
    QVERIFY2(h.cursorOn(ogrod, Etap, true), qPrintable(h.state()));
    h.keys(u"ctrl-a");
    h.tw.simulateTyping(u"gotowy");
    h.keys(u"tab");
    QVERIFY2(h.cursorOn(ogrod, Etap, false), qPrintable(h.state()));
    QVERIFY2(h.file(u"Ogród.md"_s).contains(u"etap: gotowy"_s), qPrintable(h.file(u"Ogród.md"_s)));
    // Shift+Tab at the first field: written, the edit ended; ↑ at the first row stays in the field.
    h.click(dom, Koszt);
    h.keys(u"up");
    QVERIFY2(h.cursorOn(dom, Koszt, true), qPrintable(h.state()));
    h.tw.simulateTyping(u"130");
    h.keys(u"shift-tab");
    QVERIFY2(h.cursorOn(dom, Koszt, false), qPrintable(h.state()));
    QVERIFY2(h.file(u"Dom.md"_s).contains(u"koszt: 130"_s), qPrintable(h.file(u"Dom.md"_s)));
}

// A checkbox's click toggles it at once (no field); Enter and Space on its cursor too.
void TestAtramentDatabases::checkboxToggled()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    const int dom = h.rowOf(u"Dom"_s);
    QCOMPARE(h.results()->columnType(Gotowe), u"checkbox"_s);
    h.click(dom, Gotowe);
    QVERIFY2(h.file(u"Dom.md"_s).contains(u"gotowe: true"_s), qPrintable(h.file(u"Dom.md"_s)));
    QVERIFY2(h.cursorOn(dom, Gotowe, false), qPrintable(h.state()));
    QCOMPARE(h.answers.size(), 1);
    QVERIFY(h.handed.isEmpty());
    h.waitRefreshed([&h, dom] { return h.results()->cellValue(dom, Gotowe) == QVariant(true); });
    QCOMPARE(h.results()->cellValue(dom, Gotowe), QVariant(true));
    h.keys(u"space");
    QVERIFY2(h.file(u"Dom.md"_s).contains(u"gotowe: false"_s), qPrintable(h.state() + u" "_s + h.answers.join(u"|"_s)));
    QVERIFY2(h.cursorOn(dom, Gotowe, false), qPrintable(h.state()));
}

// A task's status (its menu): the view handed to QML with the cell.
void TestAtramentDatabases::statusHandedToQml()
{
    Harness h(u"```query\ntype:tasks tag:zakupy view:table columns:text,status\n```\n"_s);
    h.host.setFile(u"Lista.md"_s, u"- [ ] Mleko #zakupy\n"_s);
    h.results()->refresh();
    h.waitRefreshed([&h] { return h.results() && h.results()->rowCount() == 1; });
    QVERIFY(h.waitDrawn());
    QCOMPARE(h.results()->columnType(1), u"status"_s);
    // (The view in the page's first row: its cursor there, and its keys.)
    h.click(0, 0);
    QCOMPARE(h.cells().row, 0);
    QCOMPARE(h.row, 0);
    h.keys(u"right");
    QCOMPARE(h.cells().cursorColumn, 1);
    h.click(0, 1);
    QCOMPARE(h.handed, (QStringList{u"%1 0 1"_s.arg(h.row)}));
    QVERIFY(!h.view().drawsRow(std::size_t(h.row)));
    QCOMPARE(h.cells().row, -1);
}

// The cursor without an edit: the arrows, Tab, Home / End move it to any cell, the keys the page's
// (no field focused); its cell selected for screen readers.
void TestAtramentDatabases::cursorKeys()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    const int dom = h.rowOf(u"Dom"_s), lazienka = h.rowOf(u"Łazienka"_s);
    QCOMPARE(dom, 0);
    QCOMPARE(lazienka, 1);
    h.click(dom, Koszt);
    h.keys(u"escape");
    QVERIFY2(h.cursorOn(dom, Koszt, false), qPrintable(h.state()));
    QCOMPARE(h.window().focusedId(), 0u);
    h.keys(u"right");
    QVERIFY2(h.cursorOn(dom, Etap, false), qPrintable(h.state()));
    h.keys(u"down");
    QVERIFY2(h.cursorOn(lazienka, Etap, false), qPrintable(h.state()));
    h.keys(u"home");
    QVERIFY2(h.cursorOn(lazienka, 0, false), qPrintable(h.state()));
    h.keys(u"end");
    QVERIFY2(h.cursorOn(lazienka, Gotowe, false), qPrintable(h.state()));
    h.keys(u"tab");
    QVERIFY2(h.cursorOn(2, 0, false), qPrintable(h.state()));
    h.keys(u"shift-tab");
    QVERIFY2(h.cursorOn(lazienka, Gotowe, false), qPrintable(h.state()));
    // (Its cell selected for screen readers, the others not.)
    int selected = 0;
    for (const at::AccessibilityNode *n : h.window().accessibilityTree().nodes())
        if (n->role == at::Role::Cell && n->states.selected)
            ++selected;
    QCOMPARE(selected, 1);
    // The page's text untouched by the keys.
    QCOMPARE(h.controller.text(), Query);
}

// Shift with an arrow and Shift+click stretch a rectangle from the anchor; Ctrl+C copies it as
// TSV, Ctrl+A takes every cell.
void TestAtramentDatabases::rectangleCopiedAsTsv()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    h.click(0, Koszt);
    h.keys(u"escape");
    h.keys(u"shift-right shift-down");
    PageView::ViewCells c = h.cells();
    QCOMPARE(c.anchorRow, 0);
    QCOMPARE(c.anchorColumn, Koszt);
    QCOMPARE(c.cursorRow, 1);
    QCOMPARE(c.cursorColumn, Etap);
    QVERIFY(!c.editing);
    h.keys(u"ctrl-c");
    QCOMPARE(h.clipboard(), u"100\tplan\n70\tpłytki"_s);
    QCOMPARE(h.notices, (QStringList{u"success: Copied 4 cell(s)"_s}));
    // Shift+click moves the rectangle's end.
    at::Modifiers shift;
    shift.shift = true;
    h.click(2, Gotowe, shift);
    c = h.cells();
    QCOMPARE(c.anchorRow, 0);
    QCOMPARE(c.anchorColumn, Koszt);
    QCOMPARE(c.cursorRow, 2);
    QCOMPARE(c.cursorColumn, Gotowe);
    QVERIFY2(h.file(u"Ogród.md"_s).contains(u"gotowe: true"_s), "a Shift+click toggles nothing");
    h.keys(u"ctrl-a ctrl-c");
    QCOMPARE(h.clipboard(), u"Dom\t100\tplan\tfalse\nŁazienka\t70\tpłytki\tfalse\nOgród\t50\tzakupy\ttrue"_s);
    // A plain arrow ends the rectangle at the cursor's step.
    h.keys(u"left");
    QVERIFY2(h.cursorOn(2, Etap, false), qPrintable(h.state()));
    // One cell: its text alone.
    h.keys(u"ctrl-c");
    QCOMPARE(h.clipboard(), u"zakupy"_s);
}

// A character typed on the cursor edits its cell from that character.
void TestAtramentDatabases::typedCharacterEdits()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    h.click(1, Etap);
    h.keys(u"escape");
    h.tw.simulateTyping(u"ś");
    QVERIFY2(h.cursorOn(1, Etap, true), qPrintable(h.state()));
    QCOMPARE(h.fieldText(), u"ś"_s);
    h.tw.simulateTyping(u"ciany");
    h.keys(u"enter");
    QVERIFY2(h.file(u"Łazienka.md"_s).contains(u"etap: ściany"_s), qPrintable(h.file(u"Łazienka.md"_s)));
    // A space starts the edit too.
    h.tw.simulateTyping(u" ");
    QVERIFY2(h.cursorOn(1, Etap, true), qPrintable(h.state()));
    QCOMPARE(h.fieldText(), u" "_s);
    h.keys(u"escape");
    // On a title (no field): nothing edited, nothing typed into the page.
    h.keys(u"home");
    h.tw.simulateTyping(u"x");
    QVERIFY2(h.cursorOn(1, 0, false), qPrintable(h.state()));
    QCOMPARE(h.controller.text(), Query);
}

// The cursor ends when a block is edited, and when the view goes to QML; an edit's field losing the
// keys writes it.
void TestAtramentDatabases::cursorEnds()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    h.click(0, Etap);
    h.tw.simulateTyping(u"projekt");
    // A click on the paragraph under the view: the field's text written, the cursor gone.
    const int below = h.model()->rowCount() - 1;
    h.controller.startEditing(below, 0);
    h.tw.settle();
    QVERIFY2(h.file(u"Dom.md"_s).contains(u"etap: projekt"_s), qPrintable(h.file(u"Dom.md"_s)));
    QCOMPARE(h.cells().row, -1);
    // A cursor, then the block edited: gone.
    h.click(0, Koszt);
    h.keys(u"escape");
    QCOMPARE(h.cells().row, h.row);
    h.controller.startEditing(below, 0);
    h.tw.settle();
    QCOMPARE(h.cells().row, -1);
}

// Clicking a database cell ends what the page had: a Markdown table's edited cell, its cell
// selection, an edited block; Shift+click while a cell is edited writes it, then stretches the
// rectangle; blocks selected end the cursor.
void TestAtramentDatabases::cursorTakesOverFromThePage()
{
    Harness h(u"| A | B |\n| --- | --- |\n| 1 | 2 |\n\n"_s + Query, true);
    QVERIFY(h.waitDrawn());
    QVERIFY(h.row > 0);
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) { QVERIFY(v.editCell(0, 0, 0, -1, cx)); });
    h.tw.settle();
    QCOMPARE(h.view().editedCell().row, 0);
    h.click(0, Etap);
    QCOMPARE(h.view().editedCell().row, -1);
    QVERIFY2(h.cursorOn(0, Etap, true), qPrintable(h.state()));
    QCOMPARE(h.controller.selectionCount(), 0);
    h.keys(u"escape escape");
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) { QVERIFY(v.selectCells(0, 0, 0, 0, 1, cx)); });
    h.tw.settle();
    QCOMPARE(h.view().cellSelection().row, 0);
    h.click(1, Koszt);
    QCOMPARE(h.view().cellSelection().row, -1);
    h.keys(u"escape escape");
    const int below = h.model()->rowCount() - 1;
    h.controller.startEditing(below, 0);
    h.tw.settle();
    QCOMPARE(h.controller.editingRow(), below);
    h.click(0, Etap);
    QCOMPARE(h.controller.editingRow(), -1);
    // Shift+click while editing: written, then the rectangle.
    h.tw.simulateTyping(u"x");
    at::Modifiers shift;
    shift.shift = true;
    h.click(1, Etap, shift);
    QVERIFY2(h.file(u"Dom.md"_s).contains(u"etap: x"_s), qPrintable(h.file(u"Dom.md"_s)));
    const PageView::ViewCells c = h.cells();
    QCOMPARE(c.anchorRow, 0);
    QCOMPARE(c.cursorRow, 1);
    QVERIFY(!c.editing);
    // Blocks selected: the cursor ends.
    h.controller.setSelectedRow(below);
    h.tw.settle();
    QCOMPARE(h.cells().row, -1);
}

// A word being composed: its Enter the input method's (the field's own Submitted writes it), and
// the field closed by the page commits it first.
void TestAtramentDatabases::composedWordWritten()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    h.click(0, Etap);
    h.tw.simulateComposition(u"bud");
    QCOMPARE(h.fieldText(), u"bud"_s);
    h.keys(u"enter");
    QVERIFY2(h.file(u"Dom.md"_s).contains(u"etap: bud"_s), qPrintable(h.file(u"Dom.md"_s) + h.state()));
    h.click(1, Etap);
    h.tw.simulateComposition(u"ście");
    h.controller.startEditing(h.model()->rowCount() - 1, 0);
    h.tw.settle();
    QVERIFY2(h.file(u"Łazienka.md"_s).contains(u"etap: ście"_s), qPrintable(h.file(u"Łazienka.md"_s)));
}

// The results run again with fewer rows: the cursor kept on the last; none left: it ends.
void TestAtramentDatabases::cursorClampedWhenRowsGo()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    h.click(2, Gotowe);
    QVERIFY(h.cursorOn(2, Gotowe, false));
    h.host.setFile(u"Ogród.md"_s, u"# Ogród\n"_s);
    h.host.setFile(u"Łazienka.md"_s, u"# Łazienka\n"_s);
    h.results()->refresh();
    h.waitRefreshed([&h] { return h.results()->rowCount() == 1; });
    h.tw.settle();
    QVERIFY2(h.cursorOn(0, Gotowe, false), qPrintable(h.state()));
    h.host.setFile(u"Dom.md"_s, u"# Dom\n"_s);
    h.results()->refresh();
    h.waitRefreshed([&h] { return h.results()->rowCount() == 0; });
    h.tw.settle();
    QCOMPARE(h.cells().row, -1);
}

// Keys that are not the cursor's go on to the page; an Enter and the next key in one go; the views
// no longer drawn by Atrament: the cursor's keys are not taken.
void TestAtramentDatabases::otherKeysAndKinds()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    h.click(0, Koszt);
    h.keys(u"escape");
    QVERIFY(!h.tw.simulateKeystrokes(u"f5"));
    QVERIFY(h.cursorOn(0, Koszt, false));
    h.keys(u"enter");
    QVERIFY(h.cursorOn(0, Koszt, true));
    h.tw.simulateKeystrokes(u"enter right");
    h.tw.settle();
    QVERIFY2(h.cursorOn(0, Etap, false), qPrintable(h.state()));
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) {
        v.setDrawsMedia(PageView::Queries, PageView::MediaLook{}, cx);
    });
    h.tw.settle();
    h.tw.simulateKeystrokes(u"right");
    QCOMPARE(h.cells().row, -1);
}

// The cells' text drawn (not only named for screen readers) and the columns' summaries under them.
void TestAtramentDatabases::cellsAndSummariesDrawn()
{
    Harness h(u"Projekty\n\n```query\ntype:pages tag:projekt view:table sort:title\n"
              "columns:title,koszt,etap\nsummary:koszt=sum\n```\n"_s);
    QVERIFY(h.waitDrawn());
    // (Dark pixels inside the cell: its text.)
    const std::optional<at::Rect> cell = h.cellAt(1, Etap);
    QVERIFY(cell);
    int inked = 0;
    for (int y = int(cell->top()) + 3; y < int(cell->bottom()) - 3; ++y)
        for (int x = int(cell->left()) + 3; x < int(cell->right()) - 3; ++x) {
            const at::Pixel p = h.tw.pixel(x, y);
            inked += p.r < 160 && p.g < 160 && p.b < 160;
        }
    QVERIFY2(inked > 10, qPrintable(QString::number(inked)));
    const QString tree = str(h.window().accessibilityTree().dump());
    QVERIFY2(tree.contains(u"text \"Sum 220\""_s), qPrintable(tree));
    Harness none;
    QVERIFY(none.waitDrawn());
    QVERIFY(!str(none.window().accessibilityTree().dump()).contains(u"220"_s));
    // (No summaries: no line under the rows.)
    const auto under = [](Harness &k) {
        const at::AccessibilityNode *table = nullptr;
        for (const at::AccessibilityNode *n : k.window().accessibilityTree().nodes())
            if (n->role == at::Role::Table)
                table = n;
        return table ? table->bounds.bottom() - k.cellAt(2, 0)->bottom() : -1.0f;
    };
    QVERIFY2(under(none) < 4, qPrintable(QString::number(under(none))));
    QVERIFY2(under(h) > 10, qPrintable(QString::number(under(h))));
}

// What the cursor looks like: a ring around its cell (gone with it), the rectangle tinted, the
// field shown while editing and the cell's text again after Esc.
void TestAtramentDatabases::cursorAndRectangleDrawn()
{
    Harness h;
    QVERIFY(h.waitDrawn());
    const auto near = [](at::Pixel p, at::Color c, int tolerance) {
        auto ch = [](float v) { return int(std::lround(v * 255)); };
        return std::abs(ch(c.r) - p.r) <= tolerance && std::abs(ch(c.g) - p.g) <= tolerance
               && std::abs(ch(c.b) - p.b) <= tolerance;
    };
    const PageView::MediaLook look;
    const PageView::TableLook tables;
    // (Inside the left edge of a cell: the ring; its right side: the tint.)
    const auto edge = [&h](int r, int c) {
        const at::Rect b = *h.cellAt(r, c);
        return h.tw.pixel(int(b.left()) + 1, int(b.center().y));
    };
    const auto side = [&h](int r, int c) {
        const at::Rect b = *h.cellAt(r, c);
        return h.tw.pixel(int(b.right()) - 6, int(b.top()) + 3);
    };
    QVERIFY(!near(edge(0, 0), look.focusRing, 40));
    h.click(0, 0); // (a title: the cursor only)
    QVERIFY2(near(edge(0, 0), look.focusRing, 40), "the ring on a cell that opens no field");
    h.keys(u"escape");
    QVERIFY2(!near(edge(0, 0), look.focusRing, 40), "and gone with the cursor");
    h.click(0, Koszt);
    h.keys(u"escape");
    QVERIFY(near(edge(0, Koszt), look.focusRing, 40));
    const at::Pixel before = side(1, Etap);
    at::Modifiers shift;
    shift.shift = true;
    h.click(1, Etap, shift);
    const at::Color p = tables.picked; // (over the white backing)
    const at::Color tint{1 - p.a + p.r * p.a, 1 - p.a + p.g * p.a, 1 - p.a + p.b * p.a, 1};
    QVERIFY2(near(side(1, Etap), tint, 12) && !(side(1, Etap) == before), "the rectangle tinted");
    h.keys(u"escape");
    QVERIFY(!near(side(1, Etap), tint, 4) || side(1, Etap) == before);
    // The field while editing, the text again after Esc.
    h.click(1, Etap);
    QVERIFY(h.view().viewCellInput());
    h.keys(u"escape");
    bool field = false;
    for (const at::AccessibilityNode *n : h.window().accessibilityTree().nodes())
        field = field || n->role == at::Role::TextInput;
    QVERIFY2(!field, "no field once the edit ended");
}

// A card dragged to another column: the page's property written and told as an edit; while it
// moves, the ghost follows and the column under it is the target; the model held (rows stay).
void TestAtramentDatabases::cardDraggedToAnotherColumn()
{
    Harness h(Board);
    QVERIFY(h.waitCards());
    const int dom = h.rowOf(u"Dom"_s);
    const int plan = h.groupOf(u"plan"_s), zakupy = h.groupOf(u"zakupy"_s);
    QVERIFY(dom >= 0 && plan >= 0 && zakupy >= 0);
    const std::optional<at::Rect> card = h.view().databaseCardBounds(h.row, dom);
    const std::optional<at::Rect> target = h.view().databaseGroupBounds(h.row, zakupy);
    QVERIFY(card && target);
    const at::Point from = card->center();
    h.tw.simulateMouseDown(from);
    // (A short move: still a press.)
    h.tw.simulateMouseMove({from.x + 2, from.y + 1}, at::MouseButton::Left);
    QVERIFY(!h.view().viewState().drag.moving);
    const at::Point to{target->center().x, target->top() + 40};
    h.tw.simulateMouseMove(to, at::MouseButton::Left);
    PageView::ViewDrag d = h.view().viewState().drag;
    QVERIFY(d.moving);
    QCOMPARE(d.viewRow, dom);
    QCOMPARE(d.from, plan);
    QCOMPARE(d.target, zakupy);
    QVERIFY(h.results()->held());
    QVERIFY(h.view().drawsRow(std::size_t(h.row)));
    h.tw.simulateMouseUp(to);
    h.tw.settle();
    QVERIFY2(h.file(u"Dom.md"_s).contains(u"etap: zakupy"_s), qPrintable(h.file(u"Dom.md"_s)));
    QCOMPARE(h.answers, (QStringList{u"%1: 1 1 Dom "_s.arg(h.row)}));
    QVERIFY(!h.view().viewState().drag.moving);
    QCOMPARE(h.view().viewState().drag.row, -1);
    QVERIFY(!h.results()->held());
    QVERIFY(h.opened.isEmpty()); // (no click)
    QVERIFY(h.handed.isEmpty()); // (not the QML view's)
}

// Esc, a drop outside the columns and on the card's own column cancel it; a press without a move
// is the card's click (its row opened).
void TestAtramentDatabases::cardDragCancelled()
{
    Harness h(Board);
    QVERIFY(h.waitCards());
    const QString before = h.file(u"Ogród.md"_s);
    const int ogrod = h.rowOf(u"Ogród"_s);
    const int plan = h.groupOf(u"plan"_s), zakupy = h.groupOf(u"zakupy"_s);
    const at::Point from = h.view().databaseCardBounds(h.row, ogrod)->center();
    const at::Point to = h.view().databaseGroupBounds(h.row, plan)->center();
    // Esc.
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove(to, at::MouseButton::Left);
    QCOMPARE(h.view().viewState().drag.target, plan);
    h.keys(u"escape");
    QCOMPARE(h.view().viewState().drag.row, -1);
    h.tw.simulateMouseUp(to);
    QCOMPARE(h.file(u"Ogród.md"_s), before);
    // Outside the columns (under the board).
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove({to.x, 690}, at::MouseButton::Left);
    QCOMPARE(h.view().viewState().drag.target, -1);
    h.tw.simulateMouseUp({to.x, 690});
    QCOMPARE(h.file(u"Ogród.md"_s), before);
    // Its own column.
    const at::Point own = h.view().databaseGroupBounds(h.row, zakupy)->center();
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove({own.x + 30, own.y + 30}, at::MouseButton::Left);
    h.tw.simulateMouseUp({own.x + 30, own.y + 30});
    QCOMPARE(h.file(u"Ogród.md"_s), before);
    QVERIFY(h.answers.isEmpty());
    QVERIFY(!h.results()->held());
    // A click: the row opened.
    h.tw.simulateClick(from);
    QCOMPARE(h.opened.size(), 1);
}

// A calendar's pill dragged to another day: the task's date written.
void TestAtramentDatabases::pillDraggedToAnotherDay()
{
    Harness h(u"```query\ntype:tasks tag:zakupy view:calendar\n```\n"_s);
    h.host.setFile(u"Lista.md"_s, u"- [ ] Mleko #zakupy 📅 2026-11-10\n"_s);
    h.results()->refresh();
    QVERIFY(h.waitCards());
    int to = -1;
    for (int d = 0; d < 42; ++d)
        if (h.results()->dayDate(d) == u"2026-11-12"_s)
            to = d;
    QVERIFY(to >= 0);
    const at::Point from = h.view().databaseCardBounds(h.row, 0)->center();
    const at::Point day = h.view().databaseDayBounds(h.row, to)->center();
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove(day, at::MouseButton::Left);
    QCOMPARE(h.view().viewState().drag.target, to);
    h.tw.simulateMouseUp(day);
    QVERIFY2(h.file(u"Lista.md"_s).contains(u"2026-11-12"_s), qPrintable(h.file(u"Lista.md"_s)));
}

// A finger: a long press starts the drag (before it the finger scrolls the page), the finger's
// moves carry the card.
void TestAtramentDatabases::cardDraggedWithAFinger()
{
    Harness h(Board);
    QVERIFY(h.waitCards());
    const int dom = h.rowOf(u"Dom"_s);
    const int zakupy = h.groupOf(u"zakupy"_s);
    const at::Point from = h.view().databaseCardBounds(h.row, dom)->center();
    const at::Point to = h.view().databaseGroupBounds(h.row, zakupy)->center();
    h.tw.simulateTouchDown(from);
    h.tw.advance(std::chrono::milliseconds(600));
    QVERIFY(h.view().viewState().drag.moving);
    h.tw.simulateTouchMove(to);
    QCOMPARE(h.view().viewState().drag.target, zakupy);
    h.tw.simulateTouchUp(to);
    QVERIFY2(h.file(u"Dom.md"_s).contains(u"etap: zakupy"_s), qPrintable(h.file(u"Dom.md"_s)));
}

// A card held at the board's right edge scrolls the board sideways (wider than the page: a column
// per stage), the column under the pointer then a further one.
void TestAtramentDatabases::boardScrolledAtItsEdge()
{
    Harness h(Board);
    for (const QString &stage : {u"projekt"_s, u"odbiór"_s, u"rozliczenie"_s, u"archiwum"_s})
        h.host.setFile(stage + u".md"_s, project(stage, 10, stage, false));
    h.results()->refresh();
    h.waitRefreshed([&h] { return h.results()->groupCount() >= 6; });
    QVERIFY(h.waitCards());
    const int dom = h.rowOf(u"Dom"_s);
    const at::Point from = h.view().databaseCardBounds(h.row, dom)->center();
    const at::AccessibilityNode *board = nullptr;
    for (const at::AccessibilityNode *n : h.window().accessibilityTree().nodes())
        if (n->role == at::Role::List && n->name == u"Board")
            board = n;
    QVERIFY(board);
    const at::Point edge{board->bounds.right() - 6, from.y};
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove(edge, at::MouseButton::Left);
    const int before = h.view().viewState().drag.target;
    const float left = h.view().databaseGroupBounds(h.row, 0)->left();
    h.tw.advance(std::chrono::milliseconds(800));
    h.tw.settle();
    QVERIFY2(h.view().databaseGroupBounds(h.row, 0)->left() < left - 100, "the board scrolled");
    h.tw.simulateMouseMove({edge.x - 20, edge.y}, at::MouseButton::Left); // (in the last column, not its padding)
    QVERIFY2(h.view().viewState().drag.target > before,
             qPrintable(u"%1 → %2"_s.arg(before).arg(h.view().viewState().drag.target)));
    // Away from the edge: it stops.
    h.tw.simulateMouseMove(from, at::MouseButton::Left);
    const float stopped = h.view().databaseGroupBounds(h.row, 0)->left();
    h.tw.advance(std::chrono::milliseconds(300));
    h.tw.settle();
    QCOMPARE(h.view().databaseGroupBounds(h.row, 0)->left(), stopped);
    h.keys(u"escape");
}

// A drag follows only its own pointer past the threshold: a short move is still a press, another
// pointer's move changes nothing, a release the window did not see ends it; Esc is taken while it
// moves. The probes find the parts where they are drawn.
void TestAtramentDatabases::cardDragTakesItsEvents()
{
    Harness h(Board);
    QVERIFY(h.waitCards());
    const int dom = h.rowOf(u"Dom"_s);
    const int zakupy = h.groupOf(u"zakupy"_s);
    const at::Point from = h.view().databaseCardBounds(h.row, dom)->center();
    const at::Point to = h.view().databaseGroupBounds(h.row, zakupy)->center();
    QCOMPARE(h.view().databasePartPoint(h.row, u"card", dom), std::optional<at::Point>(from));
    QCOMPARE(h.view().databasePartPoint(h.row, u"group", zakupy), std::optional<at::Point>(to));
    QVERIFY(!h.view().databasePartPoint(h.row, u"day", 0)); // (a board has no days)
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove({from.x + 1, from.y + 1}, at::MouseButton::Left);
    QVERIFY(!h.view().viewState().drag.moving);
    h.tw.simulateMouseMove(to, at::MouseButton::Left);
    // (Another pointer's move: not the drag's.)
    at::MouseMoveEvent finger;
    finger.position = {from.x, from.y};
    finger.pointer = at::PointerKind::Touch;
    h.tw.simulateInput(finger);
    QVERIFY(h.view().viewState().drag.moving);
    QCOMPARE(h.view().viewState().drag.target, zakupy);
    QVERIFY(h.tw.simulateKeystrokes(u"escape"));
    QCOMPARE(h.view().viewState().drag.row, -1);
    h.tw.simulateMouseUp(to);
    // A release the window did not see: the next move without the button ends the drag.
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove(to, at::MouseButton::Left);
    QVERIFY(h.view().viewState().drag.moving);
    h.tw.simulateMouseMove({to.x, to.y + 2});
    QCOMPARE(h.view().viewState().drag.row, -1);
    QVERIFY(!h.results()->held());
    QVERIFY(h.answers.isEmpty());
}

// A card dragged while a cell of another view is edited: the edit is written first.
void TestAtramentDatabases::cardDragEndsAnEdit()
{
    Harness h(Query + u"\n```query\ntype:pages tag:projekt view:board group:etap sort:title\ncolumns:title\n```\n"_s);
    QList<int> views; // (the table's block, then the board's)
    for (int r = 0; r < h.model()->rowCount(); ++r)
        if (h.model()->index(r).data(BlockListModel::ViewRole).toString() == u"query")
            views.append(r);
    QCOMPARE(views.size(), 2);
    const int board = views.at(1);
    h.row = views.at(0);
    QVERIFY(h.waitDrawn());
    h.click(0, Etap);
    h.tw.simulateTyping(u"przed");
    h.row = board;
    QVERIFY(h.waitCards());
    const at::Point from = h.view().databaseCardBounds(board, 1)->center();
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove({from.x + 30, from.y + 10}, at::MouseButton::Left);
    QVERIFY(h.view().viewState().drag.moving);
    QVERIFY2(h.file(u"Dom.md"_s).contains(u"etap: przed"_s), qPrintable(h.file(u"Dom.md"_s)));
    QCOMPARE(h.view().viewState().cells.row, -1);
    h.keys(u"escape");
    h.tw.simulateMouseUp({from.x + 30, from.y + 10});
}

// A calendar's day shows its first three rows as pills and "+N" for the rest — none for three.
void TestAtramentDatabases::calendarDayShowsThreePills()
{
    Harness h(u"```query\ntype:tasks tag:zakupy view:calendar\n```\n"_s);
    h.host.setFile(u"Lista.md"_s, u"- [ ] Mleko #zakupy 📅 2026-11-10\n- [ ] Chleb #zakupy 📅 2026-11-10\n"
                                  "- [ ] Masło #zakupy 📅 2026-11-10\n- [ ] Jajka #zakupy 📅 2026-11-10\n"
                                  "- [ ] Sól #zakupy 📅 2026-11-18\n- [ ] Pieprz #zakupy 📅 2026-11-18\n"
                                  "- [ ] Cukier #zakupy 📅 2026-11-18\n"_s);
    h.results()->refresh();
    QVERIFY(h.waitCards());
    const QString tree = str(h.window().accessibilityTree().dump());
    // (The day's name says how many more: "+1"; three are all shown.)
    QVERIFY2(tree.contains(u"cell \"2026-11-10, +1\""_s), qPrintable(tree));
    QVERIFY2(tree.contains(u"cell \"2026-11-18\""_s), qPrintable(tree));
    QVERIFY(!tree.contains(u"+0"_s));
    // (Its "+1" drawn under the pills: that week a line taller than the one whose day shows three.)
    int tenth = -1, eighteenth = -1;
    for (int d = 0; d < 42; ++d) {
        tenth = h.results()->dayDate(d) == u"2026-11-10"_s ? d : tenth;
        eighteenth = h.results()->dayDate(d) == u"2026-11-18"_s ? d : eighteenth;
    }
    QVERIFY(tenth >= 0 && eighteenth >= 0);
    const float taller = h.view().databaseDayBounds(h.row, tenth)->height();
    const float three = h.view().databaseDayBounds(h.row, eighteenth)->height();
    QVERIFY2(taller > three + 6, qPrintable(u"%1 vs %2"_s.arg(taller).arg(three)));
    for (const QString &title : {u"Mleko"_s, u"Chleb"_s, u"Masło"_s, u"Sól"_s, u"Pieprz"_s, u"Cukier"_s})
        QVERIFY2(h.window().accessibilityTree().dump().find(title.toStdU16String()) != std::u16string::npos,
                 qPrintable(title));
}

QTEST_MAIN(TestAtramentDatabases)
#include "tst_atrament_databases.moc"
