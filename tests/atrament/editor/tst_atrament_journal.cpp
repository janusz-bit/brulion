// The journal stream drawn by Atrament as one list (src/app/editor/atrament/journalview.h;
// docs/ATRAMENT.md "The journal stream as one list"): days of a days' model (JournalListModel's
// roles) over FakeEditorHost, drawn headless on Atrament's test platform — the days laid out in
// order with their headings, the view anchored by its day while days above are measured, editing in
// one day and ↑/↓ into the next, Enter and Backspace at a day's edges staying in it, a new day's
// file made by its first edit (from the journal template), the selection over several days
// (StreamSelection), the find bar's matches in every day, only the days near the view made, the
// view's state saved and restored, a date scrolled to, a new day inserted above at midnight.
#include "blocklistmodel.h"
#include "fakeeditorhost.h"
#include "journalview.h"
#include "pagecontroller.h"
#include "pageview.h"
#include "streamselection.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QDate>
#include <QStandardItemModel>
#include <QTest>

#include <chrono>
#include <memory>

using namespace brulion;
using namespace brulion::editor;
using namespace brulion::editor::atr;
using namespace Qt::StringLiterals;
using namespace std::chrono_literals;
namespace at = brulion::atrament;

namespace {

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

enum DayRole { DateRole = Qt::UserRole + 1, PathRole, ExistsRole, IsTodayRole };

const QDate Today(2026, 11, 27);

QString dayDate(int daysAgo)
{
    return Today.addDays(-daysAgo).toString(Qt::ISODate);
}

QString dayPath(int daysAgo)
{
    return u"Dziennik/"_s + dayDate(daysAgo) + u".md"_s;
}

// The days of the stream: today (without a note unless `todayWritten`), then `count` earlier days
// with notes, newest first — JournalListModel's rows.
struct Days {
    QStandardItemModel model;
    Days() { model.setItemRoleNames({{DateRole, "date"}, {PathRole, "path"}, {ExistsRole, "exists"}, {IsTodayRole, "isToday"}}); }
    void append(int daysAgo, bool exists) { insert(model.rowCount(), daysAgo, exists); }
    void insert(int row, int daysAgo, bool exists)
    {
        auto *item = new QStandardItem;
        item->setData(dayDate(daysAgo), DateRole);
        item->setData(dayPath(daysAgo), PathRole);
        item->setData(exists, ExistsRole);
        item->setData(daysAgo == 0, IsTodayRole);
        model.insertRow(row, item);
    }
};

// A day's note: `blocks` list items, the first naming the day.
QString note(int daysAgo, int blocks)
{
    QString s;
    for (int b = 0; b < blocks; ++b)
        s += b == 0 ? u"- Dzień %1: zakupy, mleko i chleb\n"_s.arg(daysAgo) : u"- Blok %1 — zażółć gęślą jaźń\n"_s.arg(b);
    return s;
}

// A long day: `blocks` list items, every seventh three lines tall (its estimate is one line).
QString longNote(int blocks)
{
    QString s;
    for (int b = 0; b < blocks; ++b)
        s += b % 7 == 3 ? u"- Blok %1 — zażółć gęślą jaźń\n  ciąg dalszy, źdźbło\n  i jeszcze łódź\n"_s.arg(b)
                        : u"- Blok %1 — zażółć gęślą jaźń\n"_s.arg(b);
    return s;
}

struct Harness {
    FakeEditorHost host;
    Days days;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<JournalView> journal;
    StreamSelection stream;
    std::vector<QString> opened; // onOpenAsPage's dates
    bool openedSource = false;   // and whether the last one asked for source mode
    int made = 0;

    // Today without a note, then `count` days with notes of `blocks` blocks each (every fifth day a
    // longer one).
    explicit Harness(int count = 8, int blocks = 3, at::Size size = {600, 700}, bool todayWritten = false,
                     int longDay = 0)
        : tw(platform->newWindow(size, 1))
    {
        host.setNow(u"2026-11-27 10:00"_s);
        days.append(0, todayWritten);
        if (todayWritten)
            host.setFile(dayPath(0), note(0, blocks));
        for (int d = 1; d <= count; ++d) {
            host.setFile(dayPath(d), d == 1 && longDay > 0 ? longNote(longDay) : note(d, d % 5 == 0 ? blocks * 3 : blocks));
            days.append(d, true);
        }
        host.setFile(u"Szablony/Dziennik.md"_s, u"## Plan dnia\n- \n"_s);
        stream.setHost(&host);
        stream.setModel(&days.model);
        journal = app.newEntity<JournalView>(&days.model);
        journal.update(app, [this](JournalView &j, at::Context<JournalView> &cx) {
            j.makeController = [this](const JournalView::DayInfo &info) {
                auto c = std::make_unique<PageController>();
                c->setNow(u"2026-11-27 10:00"_s);
                c->setSaveDelay(1000000); // saved by the tests only
                c->setHost(&host);
                c->setPath(info.path);
                ++made;
                return c;
            };
            j.formatDate = [](const QString &date) {
                return QDate::fromString(date, Qt::ISODate).toString(u"dddd, d MMMM yyyy"_s);
            };
            j.onOpenAsPage = [this](const QString &date, bool source) {
                opened.push_back(date);
                openedSource = source;
            };
            j.setJournalTemplate(u"Szablony/Dziennik.md"_s);
            j.setStreamSelection(&stream);
            PageMetrics m;
            m.contentX = 20;
            m.contentWidth = 560;
            j.setPageStyle(m, PagePalette{}, m.gutter, cx);
        });
        tw.setRasterize(false);
        app.openWindow(tw, journal);
        tw.settle();
    }
    const JournalView &view() { return journal.read(app); }
    PageController *day(int d) { return view().controller(d); }
    const PageView *page(int d)
    {
        const at::Entity<PageView> *p = view().page(d);
        return p ? &p->read(app) : nullptr;
    }
    std::optional<at::Rect> dayBounds(int d) { return view().dayBounds(d); }
    // The middle of the caret before display offset `offset` of drawn row `row` of day `d`.
    at::Point pointOf(int d, int row, int offset)
    {
        const PageView *p = page(d);
        const at::TextLayoutHandle *t = p ? p->rowText(row) : nullptr;
        if (!t || !t->layout())
            return {-1, -1};
        const at::Rect caret = t->layout()->caretRect(offset).translated(t->bounds().origin);
        return {caret.left() + 0.5f, caret.top() + caret.height() / 2};
    }
    void clickInto(int d, int row, int offset)
    {
        const at::Point p = pointOf(d, row, offset);
        QVERIFY2(p.x >= 0, "the row is drawn");
        tw.simulateClick(p);
        tw.settle();
    }
    void scrollToDay(int d)
    {
        journal.update(app, [d](JournalView &j, at::Context<JournalView> &cx) {
            j.scrollToDay(d, at::ListPosition::Start, cx);
        });
        tw.settle();
    }
    // The bullet of an outline's list item `row` of day `d` (left of its text, in the gutter).
    at::Point bulletOf(int d, int row)
    {
        const PageView *p = page(d);
        const std::optional<at::Rect> b = view().rowBounds(d, row);
        if (!p || !b)
            return {-1, -1};
        const PageMetrics &m = p->metrics();
        const int depth = day(d)->blocks()->index(row).data(BlockListModel::DepthRole).toInt();
        const float textX = m.contentX + m.gutter + float(depth) * m.indentStep;
        return {textX - m.bulletColumn / 2, b->top() + m.rowPad + m.lineHeight / 2};
    }
    // The day showing blocks dragged from another day (−1: none).
    int incomingDropDay()
    {
        for (int d : view().madeDays())
            if (page(d)->dragKind() == PageView::DragKind::None && page(d)->dropTarget())
                return d;
        return -1;
    }
    float scrollY()
    {
        float y = 0;
        journal.update(app, [&](JournalView &j, at::Context<JournalView> &) { y = j.handle().scroll().offset.y; });
        return y;
    }
    // The day the stream selection's focus end is in (−1: none).
    int focusDay()
    {
        for (int d = 0; d < view().dayCount(); ++d)
            if (view().dayInfo(d).path == stream.focusPath())
                return d;
        return -1;
    }
    // No day drags anything, none edits a block.
    bool settledAfterDrag()
    {
        for (int d : view().madeDays()) {
            if (page(d)->dragKind() != PageView::DragKind::None || day(d)->editingRow() >= 0)
                return false;
        }
        return true;
    }
    QString inputText(int d)
    {
        const PageView *p = page(d);
        return p && p->input() ? str(p->input()->read(app).text()) : QString();
    }
};

} // namespace

class TestAtramentJournal : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void restoredPlaceWaitsForItsDay();
    void oldPlaceRestoresByOffset();
    void oldPlaceWaitsForItsDay();
    void blockKeptAtTheListsEnd();
    void blockBelowAShortDaysLast();
    void restoredIntoTheBlockNotItsTop();
    void placeAtABlocksTop();
    void landedRestoreAsksNoMoreFrames_data();
    void landedRestoreAsksNoMoreFrames();
    void jumpEndsTheWait();
    void blockGoneFallsBackToOffset();
    void promptForTheDevice_data();
    void promptForTheDevice();
    void textColumnOfAWidth_data();
    void textColumnOfAWidth();
    void columnFollowsTheWindowsWidth();
    void daysLaidOutInOrder();
    void headingAndOpenAsPage();
    void dayAboveMeasuredLaterMovesNothing();
    void arrowsCrossIntoTheNextDay();
    void enterAndBackspaceStayInTheDay();
    void newDayFileMadeByTheFirstEdit();
    void selectionAcrossDays();
    void findInEveryDay();
    void onlyDaysNearTheViewAreMade();
    void viewStateRoundTrip();
    void dateScrolledTo();
    void newDayAtMidnightMovesNothing();
    void anotherDayEditedStopsTheFirst();
    void enterAtTheBottomKeepsTheBlockInView();
    void tapUnderTheBlocksAddsOne();
    void composedWordKeptWhenAnotherDayIsActivated();
    void mouseDragAcrossDaysScrollsTheStream();
    void fingerSelectionAcrossDaysScrolls();
    void zoomShowsTheDaysTop();
    void blockMovedIntoAnotherDay();
    void blockDraggedPastTheEdgeLandsInADayScrolledIn();
    void longDayLaidOutWhereItShows();
    void longDayRowsMeasuredLateMoveNothing();
    void longDayRevealsADeepBlock();
    void activatingADayKeepsAnothersSelection();
    void shiftArrowsBackAcrossADaysEdge();
    void spanDaysScrolledAwayGoAndComeBack();
    void spanDayWrittenInGoesFarAway();
    void sourceModeOpensTheDayAsAPage();
    void undoAndRedoInADay();
};

void TestAtramentJournal::daysLaidOutInOrder()
{
    Harness h(4);
    // Today without a note shows its prompt; the earlier days their blocks, one after another.
    QVERIFY(h.view().promptPoint(0).has_value());
    QVERIFY(!h.view().promptPoint(1).has_value());
    float last = -1;
    for (int d = 0; d <= 4; ++d) {
        const std::optional<at::Rect> b = h.dayBounds(d);
        if (!b)
            break; // below the view
        QVERIFY2(b->top() > last, qPrintable(u"day %1 below the one before"_s.arg(d)));
        last = b->top();
        if (d > 0) {
            QVERIFY(h.day(d) && h.day(d)->loaded());
            const std::optional<at::Rect> row = h.view().rowBounds(d, 0);
            QVERIFY2(row && row->top() >= b->top() && row->bottom() <= b->bottom() + 0.5f,
                     qPrintable(u"day %1's first block inside its section"_s.arg(d)));
            QVERIFY(h.page(d)->drawnRows() >= 1);
        }
    }
    QVERIFY2(h.dayBounds(2).has_value(), "at least three days on a 700 px window");
    // Today is the day written in (none was before).
    QCOMPARE(h.view().activeDay(), 0);
}

void TestAtramentJournal::headingAndOpenAsPage()
{
    Harness h(3);
    const std::optional<at::Point> date = h.view().datePoint(1);
    QVERIFY(date.has_value());
    h.tw.simulateClick(*date);
    h.tw.settle();
    QCOMPARE(h.opened.size(), std::size_t(1));
    QCOMPARE(h.opened.back(), dayDate(1));
    const std::optional<at::Point> open = h.view().openAsPagePoint(2);
    QVERIFY(open.has_value());
    h.tw.simulateClick(*open);
    h.tw.settle();
    QCOMPARE(h.opened.back(), dayDate(2));
    // The heading for screen readers: a heading named by the long date in a group of the day.
    h.app.windows().front()->setAccessibilityEnabled(true);
    h.tw.settle();
    h.tw.draw();
    const QString tree = str(h.app.windows().front()->accessibilityTree().dump());
    const QString longDate = QDate::fromString(dayDate(1), Qt::ISODate).toString(u"dddd, d MMMM yyyy"_s);
    QVERIFY2(tree.contains(u"heading 1 \""_s + longDate), qPrintable(tree));
    QVERIFY2(tree.contains(u"group \""_s + longDate) && tree.contains(u"button \"Open as page\""_s), qPrintable(tree));
}

void TestAtramentJournal::dayAboveMeasuredLaterMovesNothing()
{
    Harness h(30);
    // Day 12 at the top: the days above it were never laid out (estimates).
    h.scrollToDay(12);
    const std::optional<at::Rect> before = h.dayBounds(12);
    QVERIFY(before.has_value());
    QVERIFY(std::abs(before->top()) < 1);
    // 40 px up: day 11 comes into view and is measured; day 12 moved by the 40 px only.
    h.tw.simulateScroll({300, 300}, {0, -40});
    h.tw.settle();
    const std::optional<at::Rect> after = h.dayBounds(12);
    QVERIFY(after.has_value());
    QVERIFY2(std::abs(after->top() - before->top() - 40) < 1,
             qPrintable(u"day 12 at %1, was %2"_s.arg(after->top()).arg(before->top())));
    QVERIFY(h.dayBounds(11).has_value());
}

void TestAtramentJournal::arrowsCrossIntoTheNextDay()
{
    Harness h(4);
    PageController *first = h.day(1);
    PageController *second = h.day(2);
    QVERIFY(first && second);
    const int last = first->lastVisibleRow();
    h.clickInto(1, last, 3);
    QCOMPARE(first->editingRow(), last);
    QCOMPARE(h.view().activeDay(), 1);
    // ↓ on the last line of the day's last block: the next day's first block, the first stops.
    h.tw.simulateKeystrokes(u"down");
    h.tw.settle();
    QCOMPARE(second->editingRow(), 0);
    QCOMPARE(first->editingRow(), -1);
    QCOMPARE(h.view().activeDay(), 2);
    QVERIFY(h.inputText(2).startsWith(u"Dzień 2"_s));
    // ↑ on its first line: back to the day above's last block.
    h.tw.simulateKeystrokes(u"up");
    h.tw.settle();
    QCOMPARE(first->editingRow(), last);
    QCOMPARE(second->editingRow(), -1);
    QCOMPARE(h.view().activeDay(), 1);
    // Typing goes to that day.
    h.tw.simulateTyping(u" ąę");
    h.tw.settle();
    QVERIFY2(first->blocks()->editTextAt(last).contains(u"ąę"_s), qPrintable(first->blocks()->editTextAt(last)));
}

void TestAtramentJournal::enterAndBackspaceStayInTheDay()
{
    Harness h(4);
    PageController *first = h.day(1);
    PageController *second = h.day(2);
    const int blocksFirst = first->blocks()->rowCount();
    const int blocksSecond = second->blocks()->rowCount();
    const int last = first->lastVisibleRow();
    const QString lastText = first->blocks()->editTextAt(last);
    h.clickInto(1, last, int(h.page(1)->rowText(last)->layout()->text().size()));
    QCOMPARE(first->editingRow(), last);
    // Enter at the end of a day's last block: a new block in that day, edited, shown.
    h.tw.simulateKeystrokes(u"enter");
    h.tw.settle();
    QCOMPARE(first->blocks()->rowCount(), blocksFirst + 1);
    QCOMPARE(second->blocks()->rowCount(), blocksSecond);
    QCOMPARE(first->editingRow(), last + 1);
    const std::optional<at::Rect> row = h.view().rowBounds(1, last + 1);
    QVERIFY(row && row->top() >= 0 && row->bottom() <= 700);
    // Backspace at the start of the next day's first block merges nothing into the day above.
    h.clickInto(2, 0, 0);
    QCOMPARE(second->editingRow(), 0);
    h.tw.simulateKeystrokes(u"home backspace");
    h.tw.settle();
    QCOMPARE(second->blocks()->rowCount(), blocksSecond);
    QCOMPARE(first->blocks()->rowCount(), blocksFirst + 1);
    QCOMPARE(first->blocks()->editTextAt(last), lastText);
    QCOMPARE(second->editingRow(), 0);
}

void TestAtramentJournal::newDayFileMadeByTheFirstEdit()
{
    Harness h(3);
    const QString path = dayPath(0);
    bool ok = true;
    h.host.read(path, &ok);
    QVERIFY(!ok); // today has no note
    const std::optional<at::Point> prompt = h.view().promptPoint(0);
    QVERIFY(prompt.has_value());
    h.tw.simulateClick(*prompt);
    h.tw.settle();
    PageController *today = h.day(0);
    QVERIFY(today);
    QVERIFY(today->editingRow() >= 0);
    // Starting to write makes no file; the first change does, from the journal template.
    today->save();
    h.host.read(path, &ok);
    QVERIFY(!ok);
    h.tw.simulateTyping(u"Kupić mleko");
    h.tw.settle();
    today->save();
    const QString content = h.host.read(path, &ok);
    QVERIFY(ok);
    QVERIFY2(content.contains(u"Kupić mleko"_s), qPrintable(content));
    QVERIFY2(content.contains(u"Plan dnia"_s), qPrintable(content));
    QVERIFY(!h.view().promptPoint(0).has_value());
}

void TestAtramentJournal::selectionAcrossDays()
{
    Harness h(4);
    PageController *first = h.day(1);
    PageController *second = h.day(2);
    const int last = first->lastVisibleRow();
    // Shift+↓ from the end of a day's last block: the blocks, and past the day into the next one.
    h.clickInto(1, last, 1);
    h.tw.simulateKeystrokes(u"end shift-down");
    h.tw.settle();
    QVERIFY2(h.stream.active(), "a selection over two days");
    QVERIFY(h.stream.count() >= 2);
    QVERIFY(second->selectionCount() >= 1);
    QVERIFY(first->selectionCount() >= 1);
    QCOMPARE(first->editingRow(), -1);
    // Copying takes both days' blocks.
    const QString markdown = h.stream.markdown();
    QVERIFY2(markdown.contains(u"Dzień 2"_s) && markdown.contains(u"Blok"_s), qPrintable(markdown));
    h.stream.clear();
    h.tw.settle();
    QVERIFY(!h.stream.active());
    // A block selected in the day (the selection's keys, no block edited): Shift+↓ at the day's last
    // block goes on into the next day.
    first->setSelectedRow(last);
    h.tw.settle();
    QCOMPARE(h.view().activeDay(), 1);
    h.tw.simulateKeystrokes(u"shift-down");
    h.tw.settle();
    QVERIFY2(h.stream.active(), "the selection's keys past the day's end");
    QVERIFY(second->selectionCount() >= 1);
}

void TestAtramentJournal::findInEveryDay()
{
    Harness h(12);
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &cx) {
        j.setFind(u"mleko"_s, false, false, false, at::rgba(0xffd43b66), cx);
    });
    h.tw.settle();
    for (int d : h.view().madeDays())
        QCOMPARE(h.page(d)->findQuery(), u"mleko"_s);
    // A day made later (scrolled to) tints the matches too.
    h.scrollToDay(11);
    QVERIFY(h.page(11));
    QCOMPARE(h.page(11)->findQuery(), u"mleko"_s);
}

void TestAtramentJournal::onlyDaysNearTheViewAreMade()
{
    Harness h(60);
    const std::size_t atTop = h.view().madeDays().size();
    QVERIFY2(atTop >= 3 && atTop <= 16, qPrintable(QString::number(atTop)));
    QVERIFY(!h.day(50));
    // Far down: the days at the top go (saved: their controllers flush), those near 50 come.
    h.scrollToDay(50);
    h.tw.settle();
    QVERIFY(h.day(50));
    QVERIFY(!h.day(1));
    const std::vector<int> made = h.view().madeDays();
    QVERIFY2(made.size() <= 18, qPrintable(QString::number(made.size())));
    for (int d : made)
        QVERIFY2(d == 0 || std::abs(d - 50) <= 15, qPrintable(u"day %1 made far from the view"_s.arg(d)));
    // An edited day is kept wherever it goes.
    h.clickInto(50, 0, 2);
    QVERIFY(h.day(50)->editingRow() >= 0);
    h.scrollToDay(2);
    h.tw.settle();
    QVERIFY2(h.day(50), "the edited day stays");
    QVERIFY(h.day(2));
}

void TestAtramentJournal::viewStateRoundTrip()
{
    Harness h(30);
    h.scrollToDay(9);
    h.tw.simulateScroll({300, 300}, {0, 25});
    h.tw.settle();
    const JournalView::ViewState state = h.view().viewState();
    QCOMPARE(state.date, dayDate(9));
    QVERIFY2(std::abs(state.offset - 25) < 1, qPrintable(QString::number(state.offset)));
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState({}, cx); });
    h.tw.settle();
    QVERIFY(h.view().viewState().date.isEmpty());
    h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState(state, cx); });
    h.tw.settle();
    const std::optional<at::Rect> b = h.dayBounds(9);
    QVERIFY(b.has_value());
    QVERIFY2(std::abs(b->top() + 25) < 1, qPrintable(QString::number(b->top())));
}

void TestAtramentJournal::dateScrolledTo()
{
    Harness h(30);
    // A date without a note: the nearest earlier day.
    h.days.model.removeRow(20); // the day 20 days ago
    h.tw.settle();
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &cx) { j.scrollToDate(dayDate(20), cx); });
    h.tw.settle();
    const int row = h.view().exactRowOfDate(dayDate(21));
    QCOMPARE(row, 20);
    const std::optional<at::Rect> b = h.dayBounds(row);
    QVERIFY(b.has_value());
    QVERIFY(std::abs(b->top()) < 1);
}

void TestAtramentJournal::newDayAtMidnightMovesNothing()
{
    Harness h(20);
    h.scrollToDay(6);
    h.tw.simulateScroll({300, 300}, {0, 10});
    h.tw.settle();
    const std::optional<at::Rect> before = h.dayBounds(6);
    QVERIFY(before.has_value());
    // A new day listed first (midnight): every row moves down one; day 6 stays where it was.
    h.days.insert(0, -1, false);
    h.tw.settle();
    const std::optional<at::Rect> after = h.dayBounds(7);
    QVERIFY(after.has_value());
    QVERIFY2(std::abs(after->top() - before->top()) < 1,
             qPrintable(u"%1 → %2"_s.arg(before->top()).arg(after->top())));
    QCOMPARE(h.view().dayInfo(7).date, dayDate(6));
}

void TestAtramentJournal::anotherDayEditedStopsTheFirst()
{
    Harness h(4);
    PageController *first = h.day(1);
    PageController *second = h.day(2);
    h.clickInto(1, 0, 2);
    QVERIFY(first->editingRow() >= 0);
    h.clickInto(2, 1, 2);
    QCOMPARE(second->editingRow(), 1);
    QCOMPARE(first->editingRow(), -1);
    QCOMPARE(h.view().activeDay(), 2);
}

void TestAtramentJournal::enterAtTheBottomKeepsTheBlockInView()
{
    Harness h(12);
    // A day whose last block is just above the view's bottom (the toolbar's 100 px covering it).
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &) { j.setBottomInset(100); });
    h.scrollToDay(4);
    int day = -1;
    int row = -1;
    for (int d = 4; d < 12 && day < 0; ++d) {
        PageController *c = h.day(d);
        if (!c)
            continue;
        const int last = c->lastVisibleRow();
        const std::optional<at::Rect> b = h.view().rowBounds(d, last);
        if (b && b->bottom() > 450 && b->bottom() < 600) {
            day = d;
            row = last;
        }
    }
    QVERIFY2(day >= 0, "a day's last block near the bottom");
    h.clickInto(day, row, 1);
    h.tw.simulateKeystrokes(u"end enter");
    h.tw.settle();
    h.tw.simulateTyping(u"pierwszy");
    h.tw.simulateKeystrokes(u"enter");
    h.tw.settle();
    h.tw.simulateTyping(u"drugi");
    h.tw.simulateKeystrokes(u"enter");
    h.tw.settle();
    PageController *c = h.day(day);
    QCOMPARE(c->editingRow(), row + 3);
    // Each new block shown above the toolbar, by its real height.
    const std::optional<at::Rect> b = h.view().rowBounds(day, row + 3);
    QVERIFY(b.has_value());
    QVERIFY2(b->top() >= 0 && b->bottom() <= 600 + 0.5f, qPrintable(u"%1..%2"_s.arg(b->top()).arg(b->bottom())));
}

void TestAtramentJournal::tapUnderTheBlocksAddsOne()
{
    Harness h(4);
    PageController *first = h.day(1);
    const int count = first->blocks()->rowCount();
    const std::optional<at::Rect> last = h.view().rowBounds(1, first->lastVisibleRow());
    QVERIFY(last.has_value());
    // The strip under the day's last block: an empty block appended and edited.
    h.tw.simulateClick({last->left() + 200, last->bottom() + 4});
    h.tw.settle();
    QCOMPARE(first->blocks()->rowCount(), count + 1);
    QCOMPARE(first->editingRow(), count);
    QCOMPARE(h.view().activeDay(), 1);
}

void TestAtramentJournal::composedWordKeptWhenAnotherDayIsActivated()
{
    Harness h(4);
    PageController *first = h.day(1);
    h.clickInto(1, 0, 2);
    QCOMPARE(first->editingRow(), 0);
    h.tw.simulateKeystrokes(u"end");
    h.tw.simulateComposition(u" zażółć");
    h.tw.settle();
    QVERIFY(!first->blocks()->editTextAt(0).contains(u"zażółć"_s)); // (the input method's still)
    // Another day becomes the one written in (the find bar's next match there): the word being
    // composed is the day's text before it stops editing.
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &cx) { j.activateDay(2, cx); });
    h.tw.settle();
    QCOMPARE(first->editingRow(), -1);
    QVERIFY2(first->blocks()->editTextAt(0).contains(u"zażółć"_s), qPrintable(first->blocks()->editTextAt(0)));
}

void TestAtramentJournal::zoomShowsTheDaysTop()
{
    // A long day scrolled to its end, zoomed into its last block: the day gets short; its heading
    // and the block come into view (where the view was is past the day's end now).
    Harness h(4, 30);
    PageController *first = h.day(1);
    const int last = first->lastVisibleRow();
    h.scrollToDay(1);
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &cx) {
        j.handle().scrollBy(600);
        cx.notify();
    });
    h.tw.settle();
    QVERIFY(h.dayBounds(1) && h.dayBounds(1)->top() < -400);
    QVERIFY(h.view().rowBounds(1, last)->bottom() > 0);
    first->zoomInto(last);
    h.tw.settle();
    QCOMPARE(first->zoomBlock(), last);
    const std::optional<at::Rect> day = h.dayBounds(1);
    const std::optional<at::Rect> row = h.view().rowBounds(1, last);
    QVERIFY(day && row);
    QVERIFY2(day->top() >= -0.5f && row->bottom() <= 700.5f, qPrintable(u"%1, %2"_s.arg(day->top()).arg(row->bottom())));
}

void TestAtramentJournal::mouseDragAcrossDaysScrollsTheStream()
{
    Harness h(14);
    PageController *first = h.day(1);
    // A press on day 1's first block dragged to its second one, then into the next day.
    const at::Point from = h.pointOf(1, 0, 2);
    h.tw.simulateMouseMove(from);
    h.tw.simulateMouseDown(from);
    h.tw.simulateMouseMove(h.pointOf(1, 1, 2), at::MouseButton::Left);
    QCOMPARE(first->selectionCount(), 2);
    h.tw.settle();
    h.tw.simulateMouseMove(h.pointOf(2, 1, 2), at::MouseButton::Left);
    h.tw.settle();
    QVERIFY(h.stream.active());
    QCOMPARE(h.focusDay(), 2);
    // Held at the view's bottom edge (and past it, out of the window): the stream scrolls, the
    // selection's end follows into the days that come in.
    const float before = h.scrollY();
    h.tw.simulateMouseMove({300, 720}, at::MouseButton::Left);
    h.tw.advance(800ms);
    h.tw.settle();
    QVERIFY2(h.scrollY() > before + 300, qPrintable(QString::number(h.scrollY() - before)));
    QVERIFY2(h.focusDay() > 3, qPrintable(QString::number(h.focusDay())));
    QVERIFY(h.stream.active());
    QVERIFY(!h.dayBounds(1) || h.dayBounds(1)->bottom() < 0); // the day it began in scrolled away
    // Let go there: the drag ends, nothing is edited, the span stays; nothing scrolls any more.
    h.tw.simulateMouseUp({300, 720});
    h.tw.settle();
    QVERIFY(h.settledAfterDrag());
    QVERIFY(h.stream.active());
    const float after = h.scrollY();
    h.tw.advance(200ms);
    QCOMPARE(h.scrollY(), after);
}

void TestAtramentJournal::fingerSelectionAcrossDaysScrolls()
{
    Harness h(14);
    PageController *first = h.day(1);
    // A finger held on a block: the touch selection mode with it selected (BlockEditor.longPressText).
    h.view().page(1)->update(h.app, [first](PageView &v, at::Context<PageView> &) {
        v.onLongPressRow = [first](int row) { first->selectRange(row, row); };
    });
    h.tw.simulateTouchDown(h.pointOf(1, 1, 2));
    h.tw.advance(600ms);
    QCOMPARE(first->selectedRow(), 1);
    QCOMPARE(h.page(1)->dragKind(), PageView::DragKind::Extend);
    // The finger on into the next day, then held at the bottom edge.
    h.tw.simulateTouchMove(h.pointOf(2, 0, 2));
    h.tw.settle();
    QVERIFY(h.stream.active());
    QCOMPARE(h.focusDay(), 2);
    const float before = h.scrollY();
    h.tw.simulateTouchMove({300, 698});
    h.tw.advance(800ms);
    h.tw.settle();
    QVERIFY2(h.scrollY() > before + 300, qPrintable(QString::number(h.scrollY() - before)));
    QVERIFY2(h.focusDay() > 3, qPrintable(QString::number(h.focusDay())));
    h.tw.simulateTouchUp({300, 698});
    h.tw.settle();
    QVERIFY(h.settledAfterDrag());
    QVERIFY(h.stream.active());
}

void TestAtramentJournal::blockMovedIntoAnotherDay()
{
    Harness h(4);
    PageController *first = h.day(1);
    PageController *second = h.day(2);
    const QString firstBefore = first->sourceText();
    const QString secondBefore = second->sourceText();
    // Day 1's first block by its bullet into day 2, between its first and second blocks: the drop
    // line shows there, not in the day it comes from.
    const at::Point bullet = h.bulletOf(1, 0);
    h.tw.simulateMouseMove(bullet);
    h.tw.simulateMouseDown(bullet);
    h.tw.simulateMouseMove({bullet.x, bullet.y + 10}, at::MouseButton::Left);
    QCOMPARE(h.page(1)->dragKind(), PageView::DragKind::Move);
    const at::Point there{bullet.x, h.view().rowBounds(2, 1)->top() + 2};
    h.tw.simulateMouseMove(there, at::MouseButton::Left);
    h.tw.settle();
    QVERIFY(!h.page(1)->dropTarget());
    QCOMPARE(h.incomingDropDay(), 2);
    QCOMPARE(h.page(2)->dropTarget()->place, (BlockPlace{1, 0}));
    QVERIFY(h.page(2)->dropTarget()->line.width() > 0); // drawn there
    // Let go: the Markdown moves from day 1's file to day 2's, the block selected where it went.
    h.tw.simulateMouseUp(there);
    h.tw.settle();
    QCOMPARE(first->sourceText(), firstBefore.mid(firstBefore.indexOf(u'\n') + 1));
    QCOMPARE(second->sourceText(), secondBefore.left(secondBefore.indexOf(u'\n') + 1)
                                           + firstBefore.left(firstBefore.indexOf(u'\n') + 1)
                                           + secondBefore.mid(secondBefore.indexOf(u'\n') + 1));
    QCOMPARE(second->selectedRow(), 1);
    QCOMPARE(first->selectionCount(), 0);
    QCOMPARE(h.view().activeDay(), 2);
    QCOMPARE(h.incomingDropDay(), -1);
    QVERIFY(h.settledAfterDrag());
    // One Ctrl+Z takes it back to where it was in both days, Ctrl+Y moves it again.
    QVERIFY(h.tw.simulateKeystrokes(u"ctrl-z"));
    h.tw.settle();
    QCOMPARE(first->sourceText(), firstBefore);
    QCOMPARE(second->sourceText(), secondBefore);
    QVERIFY(h.tw.simulateKeystrokes(u"ctrl-y"));
    h.tw.settle();
    QVERIFY(!first->sourceText().contains(u"Dzień 1"_s));
    QVERIFY(second->sourceText().contains(u"Dzień 1"_s));
}

void TestAtramentJournal::blockDraggedPastTheEdgeLandsInADayScrolledIn()
{
    Harness h(14);
    PageController *first = h.day(1);
    const at::Point bullet = h.bulletOf(1, 0);
    h.tw.simulateMouseMove(bullet);
    h.tw.simulateMouseDown(bullet);
    h.tw.simulateMouseMove({bullet.x, bullet.y + 10}, at::MouseButton::Left);
    // Held at the stream's bottom edge: it scrolls, the drop line goes on into the days coming in.
    const float before = h.scrollY();
    h.tw.simulateMouseMove({bullet.x, 698}, at::MouseButton::Left);
    h.tw.advance(700ms);
    h.tw.settle();
    QVERIFY2(h.scrollY() > before + 300, qPrintable(QString::number(h.scrollY() - before)));
    const int target = h.incomingDropDay();
    QVERIFY2(target > 3, qPrintable(QString::number(target)));
    PageController *to = h.day(target);
    h.tw.simulateMouseUp({bullet.x, 698});
    h.tw.settle();
    QVERIFY(!first->sourceText().contains(u"Dzień 1:"_s));
    QVERIFY(to->sourceText().contains(u"Dzień 1: zakupy, mleko i chleb"_s));
    QVERIFY(h.settledAfterDrag());
}

void TestAtramentJournal::longDayLaidOutWhereItShows()
{
    // A day of 1 000 blocks: a frame lays out the part of it in and near the view, not all of it.
    Harness h(4, 3, {600, 700}, false, 1000);
    h.scrollToDay(1);
    const PageView *p = h.page(1);
    QVERIFY(p && p->model()->rowCount() == 1000);
    QVERIFY2(p->drawnRows() > 10 && p->drawnRows() < 200, qPrintable(QString::number(p->drawnRows())));
    // Deep inside it: the rows in view are laid out (a click there edits at the character).
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &cx) {
        j.handle().scrollBy(15000);
        cx.notify();
    });
    h.tw.settle();
    QVERIFY2(p->drawnRows() > 10 && p->drawnRows() < 200, qPrintable(QString::number(p->drawnRows())));
    const int row = p->rowAtY(350);
    QVERIFY2(row > 300, qPrintable(QString::number(row)));
    QVERIFY(p->rowText(row));
    h.clickInto(1, row, 2);
    QCOMPARE(h.day(1)->editingRow(), row);
}

void TestAtramentJournal::longDayRowsMeasuredLateMoveNothing()
{
    // Far into a long day by its anchor (the rows above never laid out, their estimates wrong):
    // scrolling up into them moves a row in view by the scroll alone.
    Harness h(4, 3, {600, 700}, false, 1000);
    h.scrollToDay(1);
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &cx) {
        j.handle().scrollToAnchor(1, 20000);
        cx.notify();
    });
    h.tw.settle();
    const PageView *p = h.page(1);
    const int row = p->rowAtY(300);
    QVERIFY(row > 400);
    float top = h.view().rowBounds(1, row)->top();
    for (int step = 0; step < 15; ++step) {
        h.tw.simulateScroll({300, 350}, {0, -40});
        h.tw.settle();
        const float now = h.view().rowBounds(1, row)->top();
        QVERIFY2(std::abs(now - (top + 40)) < 0.5f, qPrintable(u"step %1: %2 → %3"_s.arg(step).arg(top).arg(now)));
        top = now;
    }
}

void TestAtramentJournal::longDayRevealsADeepBlock()
{
    // A block far down a long day edited (a find's match there, ↓ from the block above): it is laid
    // out and shown with its field.
    Harness h(4, 3, {600, 700}, false, 1000);
    h.scrollToDay(1);
    h.day(1)->startEditing(900, 0);
    h.tw.settle();
    const std::optional<at::Rect> b = h.view().rowBounds(1, 900);
    QVERIFY(b);
    QVERIFY2(b->top() >= 0 && b->bottom() <= 700.5f, qPrintable(u"%1..%2"_s.arg(b->top()).arg(b->bottom())));
    QCOMPARE(h.page(1)->editedRow(), 900);
    QVERIFY(h.page(1)->drawnRows() < 400);
}

void TestAtramentJournal::activatingADayKeepsAnothersSelection()
{
    // A tap or a click in another day makes it the one written in before the editor handles it: a
    // block selected in the day before stays until the new day selects or edits on its own — a
    // Shift+click (a tap in the selection mode) extends it there (StreamSelection.extendTo).
    Harness h(4);
    PageController *first = h.day(1);
    PageController *second = h.day(2);
    first->setSelectedRow(1);
    h.tw.settle();
    QCOMPARE(h.view().activeDay(), 1);
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &cx) { j.activateDay(2, cx); });
    QCOMPARE(h.view().activeDay(), 2);
    QCOMPARE(first->selectionCount(), 1);
    QVERIFY(h.stream.extendTo(second, 2));
    h.tw.settle();
    QVERIFY(h.stream.active());
    QCOMPARE(first->selectionFirstRow(), 1);
    QCOMPARE(second->selectionLastRow(), 2);
    h.stream.clear();
    // Its own selection there ends the other day's.
    first->setSelectedRow(1);
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &cx) { j.activateDay(2, cx); });
    second->setSelectedRow(0);
    h.tw.settle();
    QCOMPARE(first->selectionCount(), 0);
    QCOMPARE(second->selectionCount(), 1);
    // And so does editing there.
    first->setSelectedRow(1);
    h.tw.settle();
    QCOMPARE(h.view().activeDay(), 1);
    QCOMPARE(second->selectionCount(), 0);
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &cx) { j.activateDay(2, cx); });
    second->startEditing(0, 0);
    h.tw.settle();
    QCOMPARE(first->selectionCount(), 0);
    QCOMPARE(second->editingRow(), 0);
}

void TestAtramentJournal::shiftArrowsBackAcrossADaysEdge()
{
    // A span from day 1's second block to day 2's last one; Shift+↓ goes on into day 3, Shift+↑
    // comes back to day 2's end and on up in it.
    Harness h(4);
    PageController *first = h.day(1);
    PageController *second = h.day(2);
    PageController *third = h.day(3);
    first->setSelectedRow(1);
    h.tw.settle();
    QVERIFY(h.stream.extendTo(second, second->lastVisibleRow()));
    h.tw.settle();
    QVERIFY(h.stream.active());
    QVERIFY(h.tw.simulateKeystrokes(u"shift-down"));
    h.tw.settle();
    QCOMPARE(h.focusDay(), 3);
    QCOMPARE(third->selectionCount(), 1);
    QCOMPARE(h.view().activeDay(), 3);
    QVERIFY(h.tw.simulateKeystrokes(u"shift-up"));
    h.tw.settle();
    QCOMPARE(h.focusDay(), 2);
    QCOMPARE(third->selectionCount(), 0);
    QCOMPARE(second->selectedRow(), second->lastVisibleRow());
    QVERIFY(h.tw.simulateKeystrokes(u"shift-up"));
    h.tw.settle();
    QCOMPARE(h.focusDay(), 2);
    QCOMPARE(second->selectedRow(), second->lastVisibleRow() - 1);
    QCOMPARE(first->selectionFirstRow(), 1);
}

void TestAtramentJournal::spanDaysScrolledAwayGoAndComeBack()
{
    // A selection over two days scrolled far away: its days go (their parts are the stream
    // selection's, by their paths and rows); scrolled back, the day made again shows its part.
    Harness h(30);
    PageController *first = h.day(1);
    first->setSelectedRow(1);
    h.tw.settle();
    QVERIFY(h.stream.extendTo(h.day(2), 1));
    h.tw.settle();
    QCOMPARE(h.view().activeDay(), 2);
    h.scrollToDay(28);
    QVERIFY(!h.day(1));
    QVERIFY(h.stream.active());
    // (Day 1's part read from its file meanwhile.)
    QVERIFY2(h.stream.markdown().startsWith(u"[["_s + dayDate(1) + u"]]\n\n- Blok 1"_s), qPrintable(h.stream.markdown()));
    h.scrollToDay(1);
    QVERIFY(h.day(1));
    QCOMPARE(h.day(1)->selectionFirstRow(), 1);
    QVERIFY(h.stream.active());
}

void TestAtramentJournal::spanDayWrittenInGoesFarAway()
{
    // Every day of a span far from the view, the day written in too: it goes (no tools of the span
    // left anywhere — a tap there edits and ends it), the stream told it has none.
    Harness h(40);
    std::vector<int> active;
    h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &) {
        j.onActiveDayChanged = [&](int day) { active.push_back(day); };
    });
    h.day(1)->setSelectedRow(1);
    h.tw.settle();
    QVERIFY(h.stream.extendTo(h.day(2), 1));
    h.tw.settle();
    QCOMPARE(h.view().activeDay(), 2);
    h.scrollToDay(38);
    h.tw.settle();
    QVERIFY(!h.day(1) && !h.day(2));
    QCOMPARE(h.view().activeDay(), -1);
    QVERIFY(!active.empty() && active.back() == -1);
    QVERIFY(h.stream.active());
    QVERIFY(!h.stream.toolsController());
    // A day with its own selection (no span) stays while it is the one written in.
    h.stream.clear();
    h.scrollToDay(1);
    h.day(1)->setSelectedRow(0);
    h.tw.settle();
    h.scrollToDay(38);
    h.tw.settle();
    QVERIFY(h.day(1));
}

void TestAtramentJournal::sourceModeOpensTheDayAsAPage()
{
    // Ctrl+E in a day (its controller asked for source mode): the day opens as a page in source
    // mode; in the stream it stays as it is.
    Harness h(3);
    PageController *first = h.day(1);
    first->setSourceMode(true);
    h.tw.settle();
    QVERIFY(!first->sourceMode());
    QVERIFY(!h.opened.empty());
    QCOMPARE(h.opened.back(), dayDate(1));
    QVERIFY(h.openedSource);
}

void TestAtramentJournal::undoAndRedoInADay()
{
    // Ctrl+Z / Ctrl+Y in a day with no move across days to pair: the day's own undo.
    Harness h(3);
    PageController *first = h.day(1);
    const QString before = first->sourceText();
    h.clickInto(1, 0, 2);
    h.tw.simulateKeystrokes(u"end");
    h.tw.simulateTyping(u" źdźbło");
    h.tw.settle();
    QVERIFY(first->sourceText().contains(u"źdźbło"_s));
    QVERIFY(h.tw.simulateKeystrokes(u"ctrl-z"));
    h.tw.settle();
    QCOMPARE(first->sourceText(), before);
    QVERIFY(h.tw.simulateKeystrokes(u"ctrl-y"));
    h.tw.settle();
    QVERIFY(first->sourceText().contains(u"źdźbło"_s));
}

// The place kept by block: the day, the block at the view's top (its index in the day: it outlives
// the process) and how far into it. Restored into a day whose note is readable only later (an index
// still reading the notebook), the view waits for the day and lands on that block — not the day
// below, whatever the estimates of the blocks above it (the Android emulator's report); the user's
// scroll meanwhile ends the wait.
void TestAtramentJournal::restoredPlaceWaitsForItsDay()
{
    // Where the place is: day 1 scrolled into, its blocks wrapped on a phone's width.
    JournalView::ViewState place;
    {
        Harness h(4, 3, {360, 640});
        h.host.setFile(dayPath(1), longNote(60));
        Q_EMIT h.host.fileChanged(dayPath(1));
        h.tw.settle();
        h.scrollToDay(1);
        for (int i = 0; i < 12; ++i)
            h.tw.simulateScroll({180, 320}, {0, 60});
        h.tw.settle();
        place = h.view().viewState();
        QCOMPARE(place.date, dayDate(1));
        QVERIFY2(place.block > 5, qPrintable(QString::number(place.block)));
    }
    Harness h(4, 3, {360, 640});
    // Yesterday's note: listed, not readable yet (the host has no file for it).
    h.host.removeFile(dayPath(1));
    h.tw.settle();
    h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState(place, cx); });
    h.tw.settle();
    h.host.setFile(dayPath(1), longNote(60));
    Q_EMIT h.host.fileChanged(dayPath(1));
    for (int i = 0; i < 4; ++i)
        h.tw.advance(100ms);
    h.tw.settle();
    const JournalView::ViewState back = h.view().viewState();
    QCOMPARE(back.date, place.date);
    QCOMPARE(back.block, place.block);
    QVERIFY2(std::abs(back.intoBlock - place.intoBlock) < 1, qPrintable(QString::number(back.intoBlock)));
    // A restore again, the note gone again; the user scrolls before it comes: nothing pulled back.
    h.host.removeFile(dayPath(1));
    h.tw.settle();
    h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState(place, cx); });
    h.tw.settle();
    h.tw.simulateScroll({180, 320}, {0, -200});
    h.tw.settle();
    const JournalView::ViewState mine = h.view().viewState();
    h.host.setFile(dayPath(1), longNote(60));
    Q_EMIT h.host.fileChanged(dayPath(1));
    for (int i = 0; i < 4; ++i)
        h.tw.advance(100ms);
    h.tw.settle();
    QVERIFY(h.view().viewState().block != place.block || h.view().viewState().date != place.date);
    QCOMPARE(h.view().viewState().date, mine.date);
}

// A place saved before blocks were kept (the day and px into it only): restored by the offset, as
// before.
void TestAtramentJournal::oldPlaceRestoresByOffset()
{
    Harness h(30);
    JournalView::ViewState old;
    old.date = dayDate(9);
    old.offset = 25;
    h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState(old, cx); });
    h.tw.settle();
    const std::optional<at::Rect> b = h.dayBounds(9);
    QVERIFY(b.has_value());
    QVERIFY2(std::abs(b->top() + 25) < 1, qPrintable(QString::number(b->top())));
}

// A place without a block (saved before blocks were kept, or with the view's top in a day's
// heading) restored into a day not readable yet — the Workspace still listing the notebook (the
// release's sanitizer job: tst_app_entry landed a day below) —: once the day's note is read, the
// day and px into it, not the day below.
void TestAtramentJournal::oldPlaceWaitsForItsDay()
{
    Harness h(6, 3, {600, 700});
    h.host.removeFile(dayPath(1));
    h.tw.settle();
    const JournalView::ViewState old{dayDate(1), 215};
    h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState(old, cx); });
    h.tw.settle();
    h.host.setFile(dayPath(1), longNote(30));
    Q_EMIT h.host.fileChanged(dayPath(1));
    for (int i = 0; i < 4; ++i)
        h.tw.advance(100ms);
    h.tw.settle();
    QCOMPARE(h.view().viewState().date, old.date);
    QCOMPARE(h.view().viewState().offset, old.offset);
}

// A short notebook scrolled to its end (the list keeps the end): the block at the top is known
// too — the Android emulator saved a place without it there.
void TestAtramentJournal::blockKeptAtTheListsEnd()
{
    Harness h(2, 3, {360, 640});
    h.host.setFile(dayPath(1), longNote(30));
    Q_EMIT h.host.fileChanged(dayPath(1));
    h.tw.settle();
    for (int i = 0; i < 60; ++i)
        h.tw.simulateScroll({180, 320}, {0, 200});
    h.tw.settle();
    QVERIFY(h.journal.read(h.app).viewState().block >= -1); // (scrolled down as far as it goes)
    const JournalView::ViewState state = h.view().viewState();
    QVERIFY(!state.date.isEmpty());
    QVERIFY2(state.block >= 0, qPrintable(state.date));
}

// The view's top below a short day's last block (the air before the next day) — a phone's
// three-block day scrolled into: the place is kept by that last block, px past its top.
void TestAtramentJournal::blockBelowAShortDaysLast()
{
    Harness h(6, 3, {360, 640});
    h.scrollToDay(1);
    h.tw.settle();
    const std::optional<at::Rect> day = h.dayBounds(1);
    QVERIFY(day.has_value());
    const float into = day->height() - 3;
    h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &cx) {
        j.restoreViewState({dayDate(1), into}, cx);
    });
    h.tw.settle();
    h.tw.draw();
    const JournalView::ViewState state = h.view().viewState();
    QCOMPARE(state.date, dayDate(1));
    QCOMPARE(state.block, 2);
    QVERIFY2(state.intoBlock > 0, qPrintable(QString::number(state.intoBlock)));
}

// The block's px are the place, not the day's: a saved offset that no longer matches the block (the
// day's heading wrapped otherwise, a margin changed) lands px into the block all the same — on the
// emulator the view landed ~5 dp low, the block reached counted as the place.
void TestAtramentJournal::restoredIntoTheBlockNotItsTop()
{
    Harness h(6, 3, {360, 640});
    h.host.setFile(dayPath(1), longNote(20));
    Q_EMIT h.host.fileChanged(dayPath(1));
    h.tw.settle();
    // Where block 1 starts in the day (an offset-only restore, read back).
    float blockTop = -1;
    for (float y = 0; y < 400 && blockTop < 0; y += 6) {
        h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState({dayDate(1), y}, cx); });
        h.tw.settle();
        h.tw.draw();
        const JournalView::ViewState s = h.view().viewState();
        if (s.block == 1)
            blockTop = s.offset - s.intoBlock;
    }
    QVERIFY(blockTop > 0);
    // Saved: 14 px into block 1, its offset (stale) 2 px into the block — in the same block.
    const JournalView::ViewState place{dayDate(1), blockTop + 2, 1, 14};
    h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState(place, cx); });
    for (int i = 0; i < 4; ++i)
        h.tw.advance(50ms);
    h.tw.settle();
    const JournalView::ViewState back = h.view().viewState();
    QCOMPARE(back.date, place.date);
    QCOMPARE(back.block, place.block);
    QVERIFY2(std::abs(back.intoBlock - place.intoBlock) < 1, qPrintable(QString::number(back.intoBlock)));
}

namespace {

// Where block `block` of day 1 (a 20-block note) starts in its day: offset-only restores, read back.
float blockTopInDay1(Harness &h, int block)
{
    for (float y = 0; y < 600; y += 6) {
        h.journal.update(
                h.app, [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState({dayDate(1), y}, cx); });
        h.tw.settle();
        h.tw.draw();
        const JournalView::ViewState s = h.view().viewState();
        if (s.block == block)
            return s.offset - s.intoBlock;
    }
    return -1;
}

} // namespace

// The view's top exactly on a block's top: the place is that block, 0 px into it — not the block
// above it, px past its top.
void TestAtramentJournal::placeAtABlocksTop()
{
    Harness h(6, 3, {360, 640});
    h.host.setFile(dayPath(1), longNote(20));
    Q_EMIT h.host.fileChanged(dayPath(1));
    h.tw.settle();
    const float top = blockTopInDay1(h, 2);
    QVERIFY(top > 0);
    h.journal.update(h.app,
                     [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState({dayDate(1), top}, cx); });
    h.tw.settle();
    h.tw.draw();
    const JournalView::ViewState s = h.view().viewState();
    QCOMPARE(s.block, 2);
    QCOMPARE(s.intoBlock, 0.0f);
}

// A restore lands in a frame or two and then asks for none: a place reached, or a block no longer
// in its day (the last one deleted: one past the end; or far past it), never a frame after frame up
// to the landing's bound.
void TestAtramentJournal::landedRestoreAsksNoMoreFrames_data()
{
    QTest::addColumn<int>("block");
    QTest::addColumn<bool>("there");
    QTest::newRow("a block of the day") << 1 << true;
    QTest::newRow("one past its last") << 20 << false;
    QTest::newRow("far past its last") << 999 << false;
}

void TestAtramentJournal::landedRestoreAsksNoMoreFrames()
{
    QFETCH(int, block);
    QFETCH(bool, there);
    Harness h(6, 3, {360, 640});
    h.host.setFile(dayPath(1), longNote(20));
    Q_EMIT h.host.fileChanged(dayPath(1));
    h.tw.settle();
    const float top = blockTopInDay1(h, 1);
    QVERIFY(top > 0);
    h.journal.update(h.app,
                     [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState({dayDate(4), 0}, cx); });
    h.tw.settle();
    const JournalView::ViewState place{dayDate(1), top + 14, block, 14};
    h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState(place, cx); });
    const int frames = h.tw.settle();
    QVERIFY2(frames <= 4, qPrintable(QString::number(frames)));
    h.tw.draw();
    const JournalView::ViewState back = h.view().viewState();
    QCOMPARE(back.date, place.date);
    QVERIFY2(std::abs(back.offset - place.offset) < 1, qPrintable(QString::number(back.offset)));
    if (there)
        QCOMPARE(back.block, block);
}

// Waiting for its day, a restore gives way to a jump to another day (goToDate): the day's text
// coming later pulls nothing back.
void TestAtramentJournal::jumpEndsTheWait()
{
    Harness h(6, 3, {360, 640});
    h.host.removeFile(dayPath(1));
    h.tw.settle();
    JournalView::ViewState place{dayDate(1), 300, 20, 4};
    h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &cx) {
        j.restoreViewState(place, cx);
        QVERIFY(j.scrollToDate(dayDate(4), cx));
    });
    h.tw.settle();
    h.host.setFile(dayPath(1), longNote(60));
    Q_EMIT h.host.fileChanged(dayPath(1));
    for (int i = 0; i < 4; ++i)
        h.tw.advance(100ms);
    h.tw.settle();
    QCOMPARE(h.view().viewState().date, dayDate(4));
}

// A saved block the day no longer has (the note shortened meanwhile): the day and px into it, as
// a state without a block.
void TestAtramentJournal::blockGoneFallsBackToOffset()
{
    Harness h(30);
    JournalView::ViewState gone{dayDate(9), 25, 999, 3};
    h.journal.update(h.app, [&](JournalView &j, at::Context<JournalView> &cx) { j.restoreViewState(gone, cx); });
    h.tw.settle();
    const std::optional<at::Rect> b = h.dayBounds(9);
    QVERIFY(b.has_value());
    QVERIFY2(std::abs(b->top() + 25) < 1, qPrintable(QString::number(b->top())));
}

// A day without blocks prompts as the device is used: the look holds both words, the view takes the
// one of its touch (a finger taps, a mouse clicks) — one decision, here.
void TestAtramentJournal::promptForTheDevice_data()
{
    QTest::addColumn<bool>("touch");
    QTest::addColumn<QString>("prompt");
    QTest::newRow("a mouse") << false << u"Kliknij, aby pisać dziś"_s;
    QTest::newRow("a finger") << true << u"Stuknij, aby pisać dziś"_s;
}

void TestAtramentJournal::promptForTheDevice()
{
    QFETCH(bool, touch);
    QFETCH(QString, prompt);
    Harness h;
    h.journal.update(h.app, [touch](JournalView &j, at::Context<JournalView> &cx) {
        JournalView::Look look;
        look.touch = touch;
        look.promptTodayClick = u"Kliknij, aby pisać dziś"_s;
        look.promptTodayTap = u"Stuknij, aby pisać dziś"_s;
        j.setLook(look, cx);
    });
    h.app.windows().front()->setAccessibilityEnabled(true);
    h.tw.settle();
    h.tw.draw();
    const QString tree = str(h.app.windows().front()->accessibilityTree().dump());
    QVERIFY2(tree.contains(prompt), qPrintable(tree));
    QVERIFY2(!tree.contains(touch ? u"Kliknij"_s : u"Stuknij"_s), qPrintable(tree));
}

// The text column for a view's width (BlockEditor.qml's rule, once in C++): centred at the measure,
// padded from the edges (less on a compact width), never narrower than 120 px; measure 0: the column
// given (contentX, contentWidth) as it is.
void TestAtramentJournal::textColumnOfAWidth_data()
{
    QTest::addColumn<float>("width");
    QTest::addColumn<float>("x");
    QTest::addColumn<float>("columnWidth");
    QTest::newRow("a phone, 360") << 360.0f << 12.0f << 336.0f;
    QTest::newRow("just compact, 599") << 599.0f << 12.0f << 575.0f;
    QTest::newRow("not compact, 600") << 600.0f << 32.0f << 536.0f;
    QTest::newRow("wider than the measure, 900") << 900.0f << 110.0f << 680.0f;
    QTest::newRow("a wide window, 1600") << 1600.0f << 460.0f << 680.0f;
    QTest::newRow("too narrow, 100") << 100.0f << 12.0f << 120.0f;
}

void TestAtramentJournal::textColumnOfAWidth()
{
    QFETCH(float, width);
    QFETCH(float, x);
    QFETCH(float, columnWidth);
    PageMetrics m;
    m.measure = 680;
    m.padding = 32;
    m.compactPadding = 12;
    m.compactBelow = 600;
    const TextColumn c = textColumn(width, m);
    QCOMPARE(c.x, x);
    QCOMPARE(c.width, columnWidth);
    // Measure 0: the column given.
    PageMetrics given;
    given.contentX = 20;
    given.contentWidth = 560;
    QCOMPARE(textColumn(width, given).x, 20.0f);
    QCOMPARE(textColumn(width, given).width, 560.0f);
}

// A journal with a measure: its days' text column follows the window's width — the margin of a
// phone, centred on a wide window, again when the window is resized.
void TestAtramentJournal::columnFollowsTheWindowsWidth()
{
    Harness h(3, 3, {360, 700});
    h.journal.update(h.app, [](JournalView &j, at::Context<JournalView> &cx) {
        PageMetrics m;
        m.measure = 680;
        m.padding = 32;
        m.compactPadding = 12;
        m.compactBelow = 600;
        j.setPageStyle(m, PagePalette{}, m.gutter, cx);
    });
    h.tw.settle();
    QVERIFY(h.page(1));
    QCOMPARE(h.page(1)->metrics().contentX, 12.0f);
    QCOMPARE(h.page(1)->metrics().contentWidth, 336.0f);
    h.tw.resize({1600, 700});
    h.tw.settle();
    QCOMPARE(h.page(1)->metrics().contentX, 460.0f);
    QCOMPARE(h.page(1)->metrics().contentWidth, 680.0f);
    // A day's text where its column is.
    const at::Point first = h.pointOf(1, 0, 0);
    QVERIFY2(first.x >= 460 && first.x < 460 + 100, qPrintable(QString::number(first.x)));
}

QTEST_MAIN(TestAtramentJournal)
#include "tst_atrament_journal.moc"
