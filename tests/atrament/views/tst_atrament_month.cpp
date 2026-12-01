// The Calendar view's month grid drawn by Atrament (src/app/views/atrament/monthview.h; docs/ATRAMENT.md
// "The views in Atrament (M3)", Calendar): 42 days of CalendarModel's roles (a QStandardItemModel
// with them here) drawn headless on Atrament's test platform — the weekday names, the week numbers,
// the days' discs, the pills with their times in wide cells and "+N more", the icons of narrow
// cells; every click's and key's request.
#include "calendarmodel.h"
#include "monthview.h"
#include "pageicons.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QDate>
#include <QStandardItemModel>
#include <QTest>

#include <memory>
#include <optional>

using namespace brulion;
using namespace brulion::views::atr;
using brulion::planning::CalendarModel;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf"})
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

QVariantMap entry(const QString &title, const QVariantMap &more = {})
{
    QVariantMap e{{u"title"_s, title}, {u"variant"_s, u"due"_s}};
    for (auto it = more.cbegin(); it != more.cend(); ++it)
        e.insert(it.key(), it.value());
    return e;
}

// October 2026's grid from Monday 28 September; today the 14th, selected; entries on some days.
void fill(QStandardItemModel &model, const QDate &selected = QDate(2026, 10, 14))
{
    model.clear();
    const QDate first(2026, 9, 28);
    for (int k = 0; k < 42; ++k) {
        const QDate d = first.addDays(k);
        auto *item = new QStandardItem;
        item->setData(d.toString(Qt::ISODate), CalendarModel::DateRole);
        item->setData(QLocale(QLocale::Polish).toString(d, u"dddd, d MMMM"_s), CalendarModel::LongLabelRole);
        item->setData(d.day(), CalendarModel::DayRole);
        item->setData(d.dayOfWeek(), CalendarModel::DayOfWeekRole);
        item->setData(d.weekNumber(), CalendarModel::WeekNumberRole);
        item->setData(d.month() == 10, CalendarModel::InMonthRole);
        item->setData(d == QDate(2026, 10, 14), CalendarModel::IsTodayRole);
        item->setData(d == selected, CalendarModel::IsSelectedRole);
        item->setData(d == QDate(2026, 10, 14) || d == QDate(2026, 10, 2), CalendarModel::HasJournalRole);
        QVariantList items;
        QStringList kinds;
        if (d == QDate(2026, 10, 14)) {
            items = {entry(u"Spotkanie"_s, {{u"time"_s, u"09:00"_s}, {u"variant"_s, u"alarm"_s}}),
                     entry(u"Kupić fugę"_s, {{u"recurring"_s, true}}), entry(u"Wymienić żarówkę"_s, {{u"closed"_s, true}, {u"variant"_s, u"done"_s}})};
            kinds = {u"reminder"_s, u"due"_s};
        } else if (d == QDate(2026, 10, 20)) {
            for (int n = 0; n < 6; ++n)
                items.append(entry(u"Zadanie %1"_s.arg(n)));
            kinds = {u"due"_s};
        } else if (d == QDate(2026, 10, 22)) {
            items = {entry(u"Odwołane"_s, {{u"closed"_s, true}, {u"status"_s, u"cancelled"_s}, {u"variant"_s, u"done"_s}}),
                     entry(u"Konferencja"_s, {{u"variant"_s, u"event"_s}, {u"color"_s, u"#2f9e44"_s}})};
        }
        item->setData(items, CalendarModel::OrderedItemsRole);
        item->setData(int(items.size()), CalendarModel::ItemCountRole);
        item->setData(kinds, CalendarModel::OpenKindsRole);
        model.appendRow(item);
    }
}

struct Harness {
    QStandardItemModel model;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<MonthView> view;
    QStringList actions;
    QList<int> named;

    explicit Harness(at::Size size = {900, 700}) : tw(platform->newWindow(size, 1))
    {
        fill(model);
        view = app.newEntity<MonthView>(&model);
        view.update(app, [this](MonthView &v, at::Context<MonthView> &) {
            v.weekdayName = [this](int dow) {
                named.append(dow);
                return QStringList{u"pon"_s, u"wt"_s, u"śr"_s, u"czw"_s, u"pt"_s, u"sob"_s, u"nie"_s}.value(dow - 1);
            };
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    parts.append(it.key() + u'='
                                 + (it.key() == u"entry" ? it.value().toMap().value(u"title"_s).toString() : it.value().toString()));
                actions.append(parts.join(u' '));
            };
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    const MonthView &month() { return view.read(app); }
    at::Window &window() { return *app.windows().front(); }
    at::Rect part(int row, MonthView::Part::Kind k, int index = 0)
    {
        return month().partBounds(row, MonthView::Part{k, index}).value_or(at::Rect{});
    }
    QString dump() { return str(window().accessibilityTree().dump()); }
    int quads(at::Color c)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == c)
                ++n;
        return n;
    }
    void focus()
    {
        view.update(app, [&](MonthView &v, at::Context<MonthView> &) { window().focus(v.focusHandle()); });
        tw.settle();
    }
};

constexpr int kToday = 16;  // 2026-10-14's row
constexpr int kBusy = 22;   // 2026-10-20's: six entries
constexpr int kMixed = 24;  // 2026-10-22's: a cancelled one and an event

} // namespace

class TestAtramentMonth : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void gridDrawn();
    void pillsAndMore();
    void narrowCellsShowIcons();
    void clicks();
    void keys();
    void pillsFitting();
    void laidOutAsTheQmlGrid();
    void lookFromItsMap();
    void partsByName();
    void swipeTurnsTheMonth();
    void gridFollowsTheFinger();
    void newLookChipsWrapWhole();
    void newLookDiscsWeeksAndJournal();
    void newLookNarrowCellsShowDots();
    void newLookChipIcons_data();
    void newLookChipIcons();
    void newLookFromItsMap();
};

// 42 cells in 6 rows of 7, each named for screen readers by its date, "today", its entries and
// its journal; the weekday names from the first week's days; the ISO week numbers (a weekly note's
// named "open its note"); today's red disc, the selected day's dark one.
void TestAtramentMonth::gridDrawn()
{
    Harness h;
    QCOMPARE(h.month().drawnRows(), 42);
    QCOMPARE(h.named.mid(0, 7), (QList<int>{1, 2, 3, 4, 5, 6, 7}));
    const QString dump = h.dump();
    for (const QString &text : {u"środa, 14 października, today, 3 entries, journal"_s, u"piątek, 2 października, journal"_s,
                                u"Week 40: write its note"_s, u"Week 45: write its note"_s})
        QVERIFY2(dump.contains(text), qPrintable(text + u" in "_s + dump));
    for (int r = 1; r < 42; ++r) {
        const at::Rect a = h.part(r - 1, MonthView::Part::Cell), b = h.part(r, MonthView::Part::Cell);
        if (r % 7)
            QVERIFY(std::abs(b.left() - a.right()) < 1.6f && b.top() == a.top()); // (a cell's part: inside its line)
        else
            QVERIFY(b.top() >= a.bottom() - 0.6f);
    }
    QCOMPARE(h.part(0, MonthView::Part::Cell).left(), h.month().look().weekColumn);
    QCOMPARE(h.part(0, MonthView::Part::Week).width(), h.month().look().weekColumn - 1); // (its line)
    QCOMPARE(h.quads(h.month().look().today), 1);
    QCOMPARE(h.quads(h.month().look().selected), 0);
    fill(h.model, QDate(2026, 10, 15));
    h.view.update(h.app, [](MonthView &v, at::Context<MonthView> &cx) {
        MonthLook look = v.look();
        look.weekNotes = {u"2026-10-12"_s};
        v.setLook(look, cx);
    });
    h.tw.settle();
    QCOMPARE(h.quads(h.month().look().selected), 1);
    QVERIFY2(h.dump().contains(u"Week 42: open its note"_s), qPrintable(h.dump()));
}

// Wide cells: pills with their times; a cell of more entries than fit: "+N more"; a done entry's
// and a cancelled one's names; an event in its calendar's colour.
void TestAtramentMonth::pillsAndMore()
{
    Harness h;
    const QString dump = h.dump();
    for (const QString &text : {u"09:00, Spotkanie"_s, u"Wymienić żarówkę, done"_s, u"Odwołane, cancelled"_s, u"Konferencja"_s})
        QVERIFY2(dump.contains(text), qPrintable(text + u" in "_s + dump));
    const int fitting = h.month().pillsFitting((700 - h.month().look().headerHeight) / 6); // (a row of cells' height)
    QVERIFY(fitting >= 2 && fitting < 6);
    QVERIFY(h.month().partBounds(kBusy, {MonthView::Part::Pill, fitting - 2}));
    QVERIFY(!h.month().partBounds(kBusy, {MonthView::Part::Pill, fitting - 1}));
    QVERIFY(h.month().partBounds(kBusy, {MonthView::Part::More}));
    QVERIFY(!h.month().partBounds(kToday, {MonthView::Part::More}));
    for (int k = 0; k < 3; ++k) {
        const at::Rect p = h.part(kToday, MonthView::Part::Pill, k);
        QVERIFY(p.height() == h.month().look().pillHeight && h.part(kToday, MonthView::Part::Cell).contains(p.center()));
    }
    int event = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == at::rgb(0x2f9e44))
            event += h.part(kMixed, MonthView::Part::Cell).contains(q->bounds.center()) ? 1 : 100;
    QCOMPARE(event, 1); // (its stripe)
}

// Cells under 72 px: no pills, an icon per kind of open entry in its colour.
void TestAtramentMonth::narrowCellsShowIcons()
{
    Harness h({400, 600});
    QVERIFY(!h.month().partBounds(kToday, {MonthView::Part::Pill, 0}));
    MonthLook look = h.month().look();
    look.marks[u"reminder"_s] = at::rgb(0xc98a12);
    h.view.update(h.app, [&look](MonthView &v, at::Context<MonthView> &cx) { v.setLook(look, cx); });
    h.tw.settle();
    int marked = 0;
    const at::Rect cell = h.part(kToday, MonthView::Part::Cell);
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *path = std::get_if<at::PathPrimitive>(&p); path && path->color == at::rgb(0xc98a12) && cell.contains(path->bounds.center()))
            ++marked;
    QVERIFY(marked > 0);
}

// A cell's click selects its day, a double click opens its note, a pill's click its entry (only
// that), a week number its week's note.
void TestAtramentMonth::clicks()
{
    Harness h;
    const at::Rect cell = h.part(3, MonthView::Part::Cell);
    h.tw.simulateClick({cell.center().x, cell.bottom() - 4});
    h.tw.simulateClick({cell.center().x, cell.bottom() - 4}, at::MouseButton::Left, {}, 2);
    h.tw.simulateClick(h.part(kToday, MonthView::Part::Pill, 1).center());
    h.tw.simulateClick(h.part(2, MonthView::Part::Week).center());
    QCOMPARE(h.actions, (QStringList{u"day date=2026-10-01"_s, u"open date=2026-10-01"_s,
                                     u"entry date=2026-10-14 entry=Kupić fugę"_s, u"week monday=2026-10-12"_s}));
}

// ← → ↑ ↓ move the selected day by 1 and 7, Home / End to its week's ends, PageUp / PageDown
// another month, Enter selects it, Ctrl+Enter opens its note; other keys are not the grid's.
void TestAtramentMonth::keys()
{
    Harness h;
    h.focus();
    for (const char16_t *k : {u"left", u"right", u"up", u"down", u"home", u"end", u"pageup", u"pagedown", u"enter", u"ctrl-enter"})
        QVERIFY(h.tw.simulateKeystrokes(k));
    QCOMPARE(h.actions, (QStringList{u"move days=-1"_s, u"move days=1"_s, u"move days=-7"_s, u"move days=7"_s, u"move days=-2"_s,
                                     u"move days=4"_s, u"previous"_s, u"next"_s, u"day date=2026-10-14"_s,
                                     u"open date=2026-10-14"_s}));
    h.actions.clear();
    QVERIFY(!h.tw.simulateKeystrokes(u"ctrl-left"));
    QVERIFY(!h.tw.simulateKeystrokes(u"a"));
    QVERIFY(h.actions.isEmpty());
    // The selected day ringed while the grid has the focus.
    int ring = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->borderColor == h.month().look().focus && q->borderWidths.left > 1)
            ring += h.part(kToday, MonthView::Part::Cell).contains(q->bounds.center()) ? 1 : 100;
    QCOMPARE(ring, 1);
    // No selected day: Enter selects nothing.
    fill(h.model, QDate());
    h.tw.settle();
    QVERIFY(!h.tw.simulateKeystrokes(u"enter"));
    QVERIFY(h.tw.simulateKeystrokes(u"home"));
    QCOMPARE(h.actions, QStringList{u"move days=0"_s});
}

// The grid fills the window (its last row's bottom at the window's), the last column without a
// right line; the weekday names 8 px into their columns; a resized window drawn anew; a daily
// note's book in wide cells; the time of a pill from 104 px cells on; an alarm's pill in the
// reminder's tint; "+N more" naming the entries left; a cell holding one pill shows "+N more" alone.
void TestAtramentMonth::laidOutAsTheQmlGrid()
{
    Harness h;
    const MonthLook &look = h.month().look();
    QVERIFY(std::abs(h.part(41, MonthView::Part::Cell).bottom() - (700 - 1)) < 1.1f);
    QCOMPARE(h.part(6, MonthView::Part::Cell).right(), 900.0f);
    float firstGlyph = 900;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && g->bounds.bottom() <= look.headerHeight)
            firstGlyph = std::min(firstGlyph, g->bounds.left());
    QVERIFY2(firstGlyph >= look.weekColumn + 6, qPrintable(QString::number(firstGlyph)));
    const auto paths = [&h](at::Rect in, at::Color c) {
        int n = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *path = std::get_if<at::PathPrimitive>(&p); path && path->color == c && in.contains(path->bounds.center()))
                ++n;
        return n;
    };
    QVERIFY(paths(h.part(4, MonthView::Part::Cell), look.faint) > 0); // 2 October's book
    QCOMPARE(paths(h.part(5, MonthView::Part::Cell), look.faint), 0);
    const QString dump = h.dump();
    const int fitting = h.month().pillsFitting((700 - look.headerHeight) / 6);
    QVERIFY2(dump.contains(u"+%1 more"_s.arg(6 - (fitting - 1))), qPrintable(dump));
    // An alarm in the reminder's tint.
    MonthLook tinted = look;
    tinted.chips[u"reminder"_s] = {at::rgb(0xfff3bf), at::rgb(0x8f5f00)};
    h.view.update(h.app, [&tinted](MonthView &v, at::Context<MonthView> &cx) { v.setLook(tinted, cx); });
    h.tw.settle();
    QCOMPARE(h.quads(at::rgb(0xfff3bf)), 1);
    // Resized: drawn anew.
    h.tw.resize({700, 700});
    h.tw.settle();
    QCOMPARE(h.part(6, MonthView::Part::Cell).right(), 700.0f);
    // Times from 104 px cells on: "09:00 " five glyphs more.
    const auto glyphsIn = [](Harness &w) {
        const at::Rect r = w.part(kToday, MonthView::Part::Pill, 0);
        int n = 0;
        for (const at::Primitive &p : w.tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && r.contains(g->bounds.center()))
                ++n;
        return n;
    };
    // (1428 px: cells of 200 px; times from 200 px on, and from 200.5.)
    Harness wide({1428, 700}), narrower({1428, 700});
    for (const auto &[w, from] : {std::pair{&wide, 200.0f}, std::pair{&narrower, 200.5f}})
        w->view.update(w->app, [from](MonthView &v, at::Context<MonthView> &cx) {
            MonthLook l = v.look();
            l.timesFrom = from;
            v.setLook(l, cx);
        });
    wide.tw.settle();
    narrower.tw.settle();
    QCOMPARE(glyphsIn(wide) - glyphsIn(narrower), 5);
    // A cell holding one pill: "+6 more" alone.
    Harness low({900, 26 + 6 * 52});
    QVERIFY(!low.month().partBounds(kBusy, {MonthView::Part::Pill, 0}));
    QVERIFY(low.month().partBounds(kBusy, {MonthView::Part::More}));
}

void TestAtramentMonth::pillsFitting()
{
    Harness h;
    const MonthLook &look = h.month().look();
    QCOMPARE(h.month().pillsFitting(look.pillsTop + 2 + 3 * (look.pillHeight + 2)), 3);
    QCOMPARE(h.month().pillsFitting(look.pillsTop + 2 + 3 * (look.pillHeight + 2) - 1), 2);
    QCOMPARE(h.month().pillsFitting(10), 0);
}

void TestAtramentMonth::lookFromItsMap()
{
    const MonthLook look = MonthLook::fromMap({{u"today"_s, QColor(u"#ff0000"_s)},
                                               {u"weekColumn"_s, 0},
                                               {u"chips"_s, QVariantMap{{u"due"_s, QVariantMap{{u"background"_s, QColor(u"#ffe3e3"_s)}}}}},
                                               {u"marks"_s, QVariantMap{{u"overdue"_s, QColor(u"#c92a2a"_s)}}}});
    QCOMPARE(look.today, at::rgb(0xff0000));
    QCOMPARE(look.weekColumn, 0.0f);
    QCOMPARE(look.chip(u"due"_s).background, at::rgb(0xffe3e3));
    QCOMPARE(look.mark(u"overdue"_s), at::rgb(0xc92a2a));
    QCOMPARE(look.mark(u"due"_s), look.muted);
    QCOMPARE(look.text, MonthLook{}.text);
    const MonthLook named = MonthLook::fromMap({{u"weekdays"_s, QStringList{u"pon"_s, u"wt"_s}}, {u"weekNotes"_s, QStringList{u"2026-10-12"_s}}});
    QCOMPARE(named.weekdays, (QStringList{u"pon"_s, u"wt"_s}));
    QCOMPARE(named.weekNotes, std::vector<QString>{u"2026-10-12"_s});
    // Without the hook, the look's names (uppercase) over the columns.
    Harness h;
    h.view.update(h.app, [](MonthView &v, at::Context<MonthView> &cx) {
        v.weekdayName = nullptr;
        MonthLook l = v.look();
        l.weekdays = {u"pon"_s, u"wt"_s, u"śr"_s, u"czw"_s, u"pt"_s, u"sob"_s, u"nie"_s};
        v.setLook(l, cx);
    });
    h.tw.settle();
    int glyphs = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && g->bounds.bottom() <= h.month().look().headerHeight)
            ++glyphs;
    QCOMPARE(glyphs, 3 + 2 + 2 + 3 + 2 + 3 + 3);
}

void TestAtramentMonth::partsByName()
{
    using P = MonthView::Part;
    QVERIFY((MonthView::partNamed(u"pill 2"_s) == P{P::Pill, 2}));
    QVERIFY((MonthView::partNamed(u"more"_s) == P{P::More, 0}));
    QVERIFY((MonthView::partNamed(u"week"_s) == P{P::Week, 0}));
    QVERIFY((MonthView::partNamed(u"cell"_s) == P{P::Cell, 0}));
}

// A finger swiped across the grid turns the month (CalendarMonthGrid's swipe on touch UIs): to the
// left the next, to the right the previous, once it went past min(120 px, 18 % of the width);
// a shorter swipe, an upward one or a mouse's drag turns nothing.
void TestAtramentMonth::swipeTurnsTheMonth()
{
    Harness h;
    using namespace std::chrono_literals;
    h.tw.simulateTouchDrag({600, 400}, {400, 400}, 200ms);
    QCOMPARE(h.actions.value(h.actions.size() - 1), u"next"_s);
    h.tw.simulateTouchDrag({300, 400}, {500, 400}, 200ms);
    QCOMPARE(h.actions.value(h.actions.size() - 1), u"previous"_s);
    // (A tap or a mouse's click on the way picks a day or an entry: only the turns counted.)
    const auto turns = [](const Harness &x) { return x.actions.count(u"next"_s) + x.actions.count(u"previous"_s); };
    const qsizetype turned = turns(h);
    h.tw.simulateTouchDrag({500, 400}, {420, 400}, 200ms); // 80 px: under the swipe's length
    h.tw.simulateTouchDrag({500, 600}, {500, 200}, 200ms); // up, not across
    h.tw.simulateMouseDown({600, 400});
    h.tw.simulateMouseMove({300, 400}, at::MouseButton::Left);
    h.tw.simulateMouseUp({300, 400});
    QCOMPARE(turns(h), turned);
    h.tw.simulateTouchDrag({500, 400}, {380, 400}, 200ms); // 120 px: the length itself, not past it
    QCOMPARE(turns(h), turned);
    // Taps are no swipes: a finger's tap, a finger's 8 px (the slop), a mouse's click across a cell.
    const at::Rect cell = h.part(kToday, MonthView::Part::Cell);
    h.actions.clear();
    h.tw.simulateTap({cell.left() + 30, cell.bottom() - 6});
    h.tw.simulateTouchDrag({cell.left() + 30, cell.bottom() - 6}, {cell.left() + 38, cell.bottom() - 6}, 100ms);
    h.tw.simulateMouseMove({cell.left() + 4, cell.bottom() - 6});
    h.tw.simulateMouseDown({cell.left() + 4, cell.bottom() - 6});
    h.tw.simulateMouseMove({cell.right() - 4, cell.bottom() - 6}, at::MouseButton::Left);
    h.tw.simulateMouseUp({cell.right() - 4, cell.bottom() - 6});
    QCOMPARE(h.actions, (QStringList{u"day date=2026-10-14"_s, u"day date=2026-10-14"_s, u"day date=2026-10-14"_s}));
    // A narrow grid's swipe: 18 % of its width.
    Harness narrow({400, 700});
    narrow.tw.simulateTouchDrag({300, 400}, {220, 400}, 200ms); // 80 px > 72
    QCOMPARE(narrow.actions.value(narrow.actions.size() - 1), u"next"_s);
}

// While the finger is down the weeks move with it, and come back when it lifts short of a turn.
void TestAtramentMonth::gridFollowsTheFinger()
{
    Harness h;
    using namespace std::chrono_literals;
    const at::Rect before = h.part(kToday, MonthView::Part::Cell);
    h.tw.simulateTouchDrag({500, 400}, {440, 400}, 200ms, 8, false);
    QVERIFY2(std::abs(h.part(kToday, MonthView::Part::Cell).left() - (before.left() - 60)) < 1,
             qPrintable(QString::number(h.part(kToday, MonthView::Part::Cell).left())));
    h.tw.simulateTouchUp({440, 400});
    QCOMPARE(h.part(kToday, MonthView::Part::Cell).left(), before.left());
    QVERIFY(!h.actions.contains(u"next"_s));
}


// ---- The new look (MonthLook::newLook; DESIGN.md "Nocny 2", docs/REDESIGN.md "Screens → Calendar") ----

namespace {

// The new look on, with a colour per chip's variant and per kind of entry to find them by.
void newLook(Harness &h)
{
    h.view.update(h.app, [](MonthView &v, at::Context<MonthView> &cx) {
        MonthLook look = v.look();
        look.newLook = true;
        look.chips[u"neutral"_s] = {at::rgb(0xe3e7ec), at::rgb(0x4c5361)};
        look.chips[u"due"_s] = {at::rgb(0xe3e7ed), at::rgb(0x4c5362)};
        look.chips[u"reminder"_s] = {at::rgb(0xf6e7c8), at::rgb(0x8f5c00)};
        look.chips[u"overdue"_s] = {at::rgb(0xf6dde3), at::rgb(0xc01f43)};
        look.chips[u"done"_s] = {at::rgb(0xe3e7ee), at::rgb(0x5f6673)};
        look.marks[u"reminder"_s] = at::rgb(0xc98a12);
        look.marks[u"due"_s] = at::rgb(0x2a5fc0);
        v.setLook(look, cx);
    });
    h.tw.settle();
}

int spritesIn(Harness &h, at::Rect in, std::optional<at::Color> color = std::nullopt)
{
    int n = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && in.contains(g->bounds.center()) && (!color || g->color == *color))
            ++n;
    return n;
}

constexpr int kTomorrow = 17; // 2026-10-15's row

} // namespace

// The new look's chips show an entry's whole title, wrapping at the cell's width — a long one on
// two lines, never cut —, as many as fit whole; the others counted in "+N" at the top. Each inside
// its cell; a timed reminder's and an alarm's amber.
void TestAtramentMonth::newLookChipsWrapWhole()
{
    Harness h({900, 800});
    const QVariantList items{entry(u"Zamówić farbę do salonu"_s),
                             entry(u"Wymienić"_s),
                             entry(u"Mama"_s, {{u"variant"_s, u"reminder"_s}, {u"time"_s, u"18:00"_s}})};
    h.model.item(kTomorrow)->setData(items, CalendarModel::OrderedItemsRole);
    h.model.item(kTomorrow)->setData(3, CalendarModel::ItemCountRole);
    newLook(h);
    const MonthView &m = h.month();
    const MonthLook &look = m.look();
    const at::Rect cell = h.part(kTomorrow, MonthView::Part::Cell);
    const at::Rect wrapped = h.part(kTomorrow, MonthView::Part::Pill, 0);
    QVERIFY2(wrapped.height() >= 2 * look.chipLine + 6, qPrintable(QString::number(wrapped.height())));
    QCOMPARE(wrapped.height(), m.chipHeight(items[0].toMap()));
    QCOMPARE(h.part(kTomorrow, MonthView::Part::Pill, 1).height(), look.chipLine + 6);
    for (int k = 0; k < 3; ++k) {
        const at::Rect p = h.part(kTomorrow, MonthView::Part::Pill, k);
        QVERIFY2(cell.contains(p.center()), qPrintable(u"%1: %2 %3 %4 %5 in %6 %7"_s.arg(k).arg(p.left()).arg(p.top()).arg(p.width()).arg(p.height()).arg(cell.top()).arg(cell.bottom())));
        QVERIFY(cell.contains(p.center()) && p.bottom() <= cell.bottom() && p.left() >= cell.left());
    }
    // (Its words whole: one glyph per letter but the spaces, no "…".)
    const at::Rect words = wrapped;
    QCOMPARE(spritesIn(h, words, look.chip(u"due"_s).text), int(u"Zamówićfarbędosalonu"_s.size()));
    QCOMPARE(h.quads(look.chip(u"reminder"_s).background), 2); // (and today's alarm)
    QVERIFY(h.dump().contains(u"18:00, Mama"_s));
    // Six entries: those that fit, the rest "+N" (its count in meta), every one inside the cell.
    const float height = h.part(kBusy, MonthView::Part::Cell).height();
    const int fitting = m.chipsFitting(m.dayData(kBusy), height);
    QVERIFY2(fitting >= 1 && fitting < 6, qPrintable(QString::number(fitting)));
    QVERIFY(h.month().partBounds(kBusy, {MonthView::Part::Pill, fitting - 1}));
    QVERIFY(!h.month().partBounds(kBusy, {MonthView::Part::Pill, fitting}));
    const at::Rect more = h.part(kBusy, MonthView::Part::More);
    QVERIFY(more.bottom() <= h.part(kBusy, MonthView::Part::Pill, 0).top());
    QVERIFY(more.right() <= h.part(kBusy, MonthView::Part::Cell).right());
    QVERIFY2(h.dump().contains(u"+%1 more"_s.arg(6 - fitting)), qPrintable(h.dump()));
    QVERIFY(h.part(kBusy, MonthView::Part::Pill, fitting - 1).bottom() <= h.part(kBusy, MonthView::Part::Cell).bottom());
    QVERIFY(!h.month().partBounds(kToday, {MonthView::Part::More}));
    // A cell too low for any: none, all of them counted.
    QCOMPARE(m.chipsFitting(m.dayData(kBusy), look.disc + 10), 0);
    // A due date's icon faint, an untimed reminder's in its amber.
    int faint = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *path = std::get_if<at::PathPrimitive>(&p); path && h.part(kTomorrow, MonthView::Part::Pill, 1).contains(path->bounds.center()))
            faint += path->color == look.faint ? 1 : 100;
    QVERIFY2(faint > 0 && faint < 100, qPrintable(QString::number(faint)));
    // Clicks as the old look's: a chip opens its entry, a cell selects its day.
    h.tw.simulateClick(h.part(kTomorrow, MonthView::Part::Pill, 1).center());
    const at::Rect third = h.part(3, MonthView::Part::Cell);
    h.tw.simulateClick({third.center().x, third.bottom() - 4});
    QCOMPARE(h.actions, (QStringList{u"entry date=2026-10-15 entry=Wymienić"_s, u"day date=2026-10-01"_s}));
}

// Today's disc coral (the look's today), the selected day's ink (its selected), one each; the week
// numbers in meta — the current week's in ink, the others faint —, "Wk" over them; the weekday
// names as the locale writes them; a daily note's mark under its number.
void TestAtramentMonth::newLookDiscsWeeksAndJournal()
{
    Harness h;
    newLook(h);
    const MonthLook &look = h.month().look();
    QCOMPARE(h.quads(look.today), 1);
    QCOMPARE(h.quads(look.selected), 0);
    QVERIFY(h.quads(look.faint.fadedBy(0.6f)) == 2); // (the 2nd's and the 14th's journals)
    QVERIFY(spritesIn(h, h.part(2, MonthView::Part::Week), look.text) == 2);  // 42, today's week
    QVERIFY(spritesIn(h, h.part(1, MonthView::Part::Week), look.faint) == 2); // 41
    QCOMPARE(spritesIn(h, at::Rect::fromXYWH(0, 0, look.weekColumn, look.headerHeight)), 2); // "Wk"
    QCOMPARE(h.named.size() >= 7, true);
    fill(h.model, QDate(2026, 10, 15));
    h.tw.settle();
    QCOMPARE(h.quads(look.today), 1);
    QCOMPARE(h.quads(look.selected), 1);
    // The cells' lines: over and left of each (the No Hairline rule keeps them inside the grid).
    const at::Rect first = h.part(0, MonthView::Part::Cell);
    QCOMPARE(first.left(), look.weekColumn + 1); // (inside its line)
}

// Narrow cells in the new look: no chips, a dot per kind of open entry in its colour and the day's
// count when it says more than the dots.
void TestAtramentMonth::newLookNarrowCellsShowDots()
{
    Harness h({400, 600});
    newLook(h);
    const MonthLook &look = h.month().look();
    QVERIFY(!h.month().partBounds(kToday, {MonthView::Part::Pill, 0}));
    QVERIFY(!h.month().partBounds(kBusy, {MonthView::Part::More}));
    const at::Rect cell = h.part(kToday, MonthView::Part::Cell);
    int dots = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p);
            q && cell.contains(q->bounds.center()) && q->bounds.width() == look.dot
            && (q->background.color == look.mark(u"reminder"_s) || q->background.color == look.mark(u"due"_s)))
            ++dots;
    QCOMPARE(dots, 2);
    QCOMPARE(spritesIn(h, cell, look.faint), 1); // "3": three entries, two kinds
    QCOMPARE(spritesIn(h, h.part(kBusy, MonthView::Part::Cell), look.faint), 1); // "6"
}

// A chip's icon and time by its entry: done's check, cancelled's cross, overdue's alert, an alarm's
// bell, a reminder's time (without one its alarm clock), scheduled's hourglass, a series' repeat, a
// due date's calendar, an event's none; a closed entry shows no time.
void TestAtramentMonth::newLookChipIcons_data()
{
    QTest::addColumn<QVariantMap>("entry");
    QTest::addColumn<QString>("icon");
    QTest::addColumn<QString>("time");
    const QString t = u"09:00"_s;
    QTest::newRow("done") << entry(u"a"_s, {{u"closed"_s, true}, {u"variant"_s, u"done"_s}, {u"time"_s, t}}) << u"check"_s << QString();
    QTest::newRow("cancelled") << entry(u"a"_s, {{u"closed"_s, true}, {u"status"_s, u"cancelled"_s}}) << u"x"_s << QString();
    QTest::newRow("overdue") << entry(u"a"_s, {{u"variant"_s, u"overdue"_s}}) << u"circle-alert"_s << QString();
    QTest::newRow("alarm") << entry(u"a"_s, {{u"variant"_s, u"alarm"_s}, {u"time"_s, t}}) << u"bell"_s << t;
    QTest::newRow("reminder") << entry(u"a"_s, {{u"variant"_s, u"reminder"_s}, {u"time"_s, t}}) << QString() << t;
    QTest::newRow("reminder, no time") << entry(u"a"_s, {{u"variant"_s, u"reminder"_s}}) << u"alarm-clock"_s << QString();
    QTest::newRow("scheduled") << entry(u"a"_s, {{u"variant"_s, u"scheduled"_s}}) << u"hourglass"_s << QString();
    QTest::newRow("recurring") << entry(u"a"_s, {{u"recurring"_s, true}}) << u"repeat"_s << QString();
    QTest::newRow("due") << entry(u"a"_s, {{u"time"_s, t}}) << u"calendar"_s << QString();
    QTest::newRow("event") << entry(u"a"_s, {{u"variant"_s, u"event"_s}, {u"time"_s, t}}) << QString() << t;
}

void TestAtramentMonth::newLookChipIcons()
{
    QFETCH(QVariantMap, entry);
    QFETCH(QString, icon);
    QFETCH(QString, time);
    QCOMPARE(MonthView::chipIconOf(entry), icon);
    QCOMPARE(MonthView::newChipTime(entry), time);
}

// The look's new fields from its map; none given: the old look.
void TestAtramentMonth::newLookFromItsMap()
{
    QVERIFY(!MonthLook::fromMap({}).newLook);
    const MonthLook look = MonthLook::fromMap({{u"newLook"_s, true},
                                               {u"monoFamily"_s, u"Brulion JetBrains Mono"_s},
                                               {u"metaSize"_s, 12},
                                               {u"chipTimeSize"_s, 9},
                                               {u"chipLine"_s, 15},
                                               {u"chipIcon"_s, 12},
                                               {u"dot"_s, 6}});
    QVERIFY(look.newLook);
    QCOMPARE(look.monoFamily, std::u16string(u"Brulion JetBrains Mono"));
    QCOMPARE(look.metaSize, 12.0f);
    QCOMPARE(look.chipTimeSize, 9.0f);
    QCOMPARE(look.chipLine, 15.0f);
    QCOMPARE(look.chipIcon, 12.0f);
    QCOMPARE(look.dot, 6.0f);
}

QTEST_GUILESS_MAIN(TestAtramentMonth)
#include "tst_atrament_month.moc"
