// The new look's margin and Linie in the editor drawn by Atrament (pagemargin.cpp; DESIGN.md "The
// margin", "Outline style \"Linie\""), headless on Atrament's test platform with the looks' colours
// made distinct to read them off the pixels: the rule drawn once on a page and once through the
// journal stream; a tick of each kind in its colour, level with its block's first line; the label
// on the desktop, none on the phone; a click and a finger held on a tick telling its kind and link;
// nothing drawn and nothing moved with the margin off; Linie's rings, stations and guide lines, in
// today's colour in today's day; a tick landing over the look's duration, at once with reduced
// motion; the rows leaving the model forgotten. (The editor drawn by Atrament sets notes in Inter,
// not the new look's Literata: the M2 lead's to change, nothing here depends on the face.)
#include "blocklistmodel.h"
#include "blockmargin.h"
#include "fakeeditorhost.h"
#include "journalview.h"
#include "pagecontroller.h"
#include "pageview.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QStandardItemModel>
#include <QTest>

#include <memory>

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

// The looks' colours, each its own to tell them apart on the pixels (the page is white).
constexpr at::Color kRule = at::rgb(0x0000ff);
constexpr at::Color kOverdue = at::rgb(0xff0000);
constexpr at::Color kReminder = at::rgb(0x00c000);
constexpr at::Color kLabel = at::rgb(0x000000);
constexpr at::Color kLine = at::rgb(0xff00ff);
constexpr at::Color kTodayLine = at::rgb(0x00c0c0);

bool near(at::Pixel p, at::Color c, int tolerance = 40)
{
    return std::abs(int(p.r) - int(c.r * 255)) <= tolerance && std::abs(int(p.g) - int(c.g * 255)) <= tolerance
           && std::abs(int(p.b) - int(c.b * 255)) <= tolerance;
}

PageView::MarginLook marginLook()
{
    PageView::MarginLook l;
    l.shown = true;
    l.rule = kRule;
    l.ruleWidth = 2;
    l.overdue = kOverdue;
    l.reminder = kReminder;
    l.overdueText = kLabel;
    l.reminderText = kLabel;
    return l;
}

PageView::OutlineLook outlineLook()
{
    PageView::OutlineLook o;
    o.lines = true;
    o.line = kLine;
    o.todayLine = kTodayLine;
    return o;
}

// Wednesday, 14 October 2026: an overdue task (due yesterday), a reminder, a plain block.
const QString Ticks = u"- [ ] Zamówić płytki do łazienki 📅 2026-10-13\n"
                      u"- Spotkanie z ekipą remontową ⏰ 2026-10-15 17:30\n"
                      u"- Zwykły blok bez stanu\n"_s;

struct Harness {
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    BlockListModel model;
    at::Entity<PageView> page;
    at::Window *window = nullptr;

    // `look`: the margin set (else the page as it is without one).
    Harness(const QString &content, std::optional<PageView::MarginLook> look,
            std::optional<PageView::OutlineLook> outline = std::nullopt, at::Size size = {600, 300})
        : tw(platform->newWindow(size, 1))
    {
        model.setToday(QDate(2026, 10, 14));
        model.resetContent(content);
        PageMetrics m;
        m.contentX = 100;
        m.contentWidth = 480;
        m.gutter = 36; // (the desktop's: the fold arrow's column and the bullet's)
        page = app.newEntity<PageView>(&model, m);
        page.update(app, [&](PageView &v, at::Context<PageView> &cx) {
            if (look)
                v.setMarginLook(*look, cx);
            if (outline)
                v.setOutlineLook(*outline, cx);
        });
        window = &app.openWindow(tw, page);
        tw.settle();
    }
    const PageView &view() const { return page.read(const_cast<at::App &>(app)); }
    float ruleX() const { return view().marginLook().ruleX(view().metrics().contentX, view().metrics().gutter); }
    // The middle of row `row`'s first line (window px), as the margin puts its tick.
    float lineCentre(int row) const
    {
        const std::optional<at::Rect> b = view().rowBounds(row);
        return b ? b->top() + view().metrics().rowPad + view().metrics().lineHeight / 2 : -1;
    }
    at::Pixel at(float x, float y) const { return tw.pixel(int(x), int(y)); }
    // The columns of scanline `y` whose pixel is near `c`.
    int columnsOf(at::Color c, int y, int x0 = 0, int x1 = 600) const
    {
        int n = 0;
        for (int x = x0; x < x1; ++x)
            n += near(tw.pixel(x, y), c) ? 1 : 0;
        return n;
    }
    // Pixels darker than the page (ink) in the box.
    int inkIn(int x0, int y0, int x1, int y1) const
    {
        int n = 0;
        for (int y = y0; y < y1; ++y)
            for (int x = x0; x < x1; ++x)
                n += tw.pixel(x, y).r < 120 && tw.pixel(x, y).b < 120 ? 1 : 0;
        return n;
    }
    const at::AccessibilityNode *button(std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window->accessibilityTree().nodes())
            if (n->role == at::Role::Button && n->name.find(name) != std::u16string_view::npos)
                return n;
        return nullptr;
    }
};

// The journal stream (journalview.h) over FakeEditorHost: today and three earlier days, each day's
// page given the margin and Linie as the host's setUpPage gives its looks.
enum DayRole { DateRole = Qt::UserRole + 1, PathRole, ExistsRole, IsTodayRole };
const QDate Today(2026, 10, 14);
QString dayPath(int daysAgo)
{
    return u"Dziennik/"_s + Today.addDays(-daysAgo).toString(Qt::ISODate) + u".md"_s;
}

struct Stream {
    FakeEditorHost host;
    QStandardItemModel days;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<JournalView> journal;

    Stream() : tw(platform->newWindow({600, 700}, 1))
    {
        days.setItemRoleNames(
                {{DateRole, "date"}, {PathRole, "path"}, {ExistsRole, "exists"}, {IsTodayRole, "isToday"}});
        for (int d = 0; d < 4; ++d) {
            host.setFile(dayPath(d), u"- Rodzic dnia %1\n  - Dziecko — zażółć gęślą jaźń\n"_s.arg(d));
            auto *item = new QStandardItem;
            item->setData(Today.addDays(-d).toString(Qt::ISODate), DateRole);
            item->setData(dayPath(d), PathRole);
            item->setData(true, ExistsRole);
            item->setData(d == 0, IsTodayRole);
            days.appendRow(item);
        }
        journal = app.newEntity<JournalView>(&days);
        journal.update(app, [this](JournalView &j, at::Context<JournalView> &cx) {
            j.makeController = [this](const JournalView::DayInfo &info) {
                auto c = std::make_unique<PageController>();
                c->setNow(u"2026-10-14 10:00"_s);
                c->setSaveDelay(1000000);
                c->setHost(&host);
                c->setPath(info.path);
                return c;
            };
            j.setUpPage = [this](int, const at::Entity<PageView> &page, PageController *) {
                page.update(app, [](PageView &v, at::Context<PageView> &c) {
                    v.setMarginLook(marginLook(), c);
                    v.setOutlineLook(outlineLook(), c);
                });
            };
            PageMetrics m;
            m.contentX = 100;
            m.contentWidth = 480;
            m.gutter = 36;
            j.setPageStyle(m, PagePalette{}, m.gutter, cx);
            j.setMarginLook(marginLook(), cx);
        });
        app.openWindow(tw, journal);
        tw.settle();
    }
    const JournalView &view() { return journal.read(app); }
};

} // namespace

class TestAtramentEditorMargin : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void ruleOnceOnAPage();
    void ticksInTheirColours();
    void ticksOfEveryKindHaveTheirColour();
    void headingTickLevelWithItsLine();
    void editedBlockShowsItsDot();
    void labelOnTheDesktopNoneOnThePhone();
    void clickAndHoldTellTheTick();
    void offDrawsNothingAndMovesNothing();
    void linieRingsStationsAndLines();
    void aTickLands();
    void reducedMotionLandsAtOnce();
    void rowsLeavingTheModelAreForgotten();
    void ruleOnceThroughTheStream();
};

void TestAtramentEditorMargin::ruleOnceOnAPage()
{
    Harness h(Ticks, marginLook());
    const float x = h.ruleX();
    QCOMPARE(x, 100.0f + h.view().metrics().gutter - h.view().marginLook().ruleGap);
    // Down the whole page (the rows, under them; a tick over it on its block's first line), and one
    // rule only on every scanline.
    const auto onRule = [&](at::Pixel p) { return near(p, kRule) || near(p, kOverdue) || near(p, kReminder); };
    for (int y = 0; y < 300; y += 7) {
        QVERIFY2(onRule(h.at(x, float(y))) || onRule(h.at(x - 1, float(y))), qPrintable(u"y %1"_s.arg(y)));
        QVERIFY2(h.columnsOf(kRule, y) <= 3, qPrintable(u"y %1: %2 columns"_s.arg(y).arg(h.columnsOf(kRule, y))));
    }
    // A phone: at the edge, whatever the text's place.
    PageView::MarginLook phone = marginLook();
    phone.atEdge = true;
    Harness p(Ticks, phone);
    QCOMPARE(p.ruleX(), phone.ruleEdge);
    QVERIFY(near(p.at(phone.ruleEdge, 150), kRule) || near(p.at(phone.ruleEdge - 1, 150), kRule));
}

void TestAtramentEditorMargin::ticksInTheirColours()
{
    Harness h(Ticks, marginLook());
    const float x = h.ruleX();
    // On the rule, level with the first line: crimson for the overdue task, amber for the reminder.
    const float overdue = h.lineCentre(0);
    const float reminder = h.lineCentre(1);
    QVERIFY(overdue > 0 && reminder > overdue);
    QVERIFY(near(h.at(x - 3, overdue), kOverdue));
    QVERIFY(near(h.at(x + 3, overdue), kOverdue));
    QVERIFY(near(h.at(x - 3, reminder), kReminder));
    // As high as the tick: above and below it the rule again.
    QVERIFY(!near(h.at(x - 3, overdue - 4), kOverdue));
    QVERIFY(!near(h.at(x - 3, overdue + 4), kOverdue));
    // The plain block: the rule only.
    QVERIFY(!near(h.at(x - 3, h.lineCentre(2)), kOverdue) && !near(h.at(x - 3, h.lineCentre(2)), kReminder));
    // The place the self-tests click: the tick's middle.
    const std::optional<at::Point> point = h.view().marginTickPoint(0);
    QVERIFY(point && std::abs(point->x - x) < 0.5f && std::abs(point->y - overdue) < 1.5f);
    QVERIFY(!h.view().marginTickPoint(2));
}

void TestAtramentEditorMargin::ticksOfEveryKindHaveTheirColour()
{
    // (The model gives overdue and reminder ticks; agent and conflict have no source yet.)
    PageView::MarginLook l;
    QVERIFY(l.tickColor(u"overdue") == l.overdue);
    QVERIFY(l.tickColor(u"reminder") == l.reminder);
    QVERIFY(l.tickColor(u"agent") == l.agent);
    QVERIFY(l.tickColor(u"conflict") == l.conflict);
    QVERIFY(l.labelColor(u"overdue") == l.overdueText);
    QVERIFY(l.labelColor(u"reminder") == l.reminderText);
    QVERIFY(l.labelColor(u"agent") == l.agentText);
    QVERIFY(l.labelColor(u"conflict") == l.conflictText);
}

void TestAtramentEditorMargin::headingTickLevelWithItsLine()
{
    // A heading's first line is its own (taller): the tick on its middle.
    Harness h(u"## Odbiór mieszkania ⏰ 2026-10-15 12:00\n- Zwykły blok\n"_s, marginLook());
    const PageMetrics &m = h.view().metrics();
    const std::optional<at::Rect> row = h.view().rowBounds(0);
    QVERIFY(row);
    const float centre = row->top() + m.rowPad + std::round(m.headingSizes[2] * 1.3f) / 2;
    QVERIFY(centre > h.lineCentre(0) + 1); // (lower than a paragraph's would be)
    QVERIFY(near(h.at(h.ruleX() - 3, centre), kReminder));
    QVERIFY(!near(h.at(h.ruleX() - 3, h.lineCentre(0)), kReminder));
    const std::optional<at::Point> point = h.view().marginTickPoint(0);
    QVERIFY(point && std::abs(point->y - centre) < 1.5f);
}

void TestAtramentEditorMargin::editedBlockShowsItsDot()
{
    // The block being edited: the coral dot ringed in the page's colour, in its tick's place.
    FakeEditorHost host;
    host.setFile(u"Remont.md"_s, Ticks);
    PageController controller;
    controller.setNow(u"2026-10-14 10:00"_s);
    controller.setSaveDelay(1000000);
    controller.setHost(&host);
    controller.setPath(u"Remont.md"_s);
    auto platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw = platform->newWindow({600, 300}, 1);
    PageMetrics m;
    m.contentX = 100;
    m.gutter = 36;
    PageView::MarginLook look = marginLook();
    look.edit = at::rgb(0xffa000);
    look.ground = at::rgb(0xffffff);
    at::Entity<PageView> page = app.newEntity<PageView>(controller.blocks(), m);
    page.update(app, [&](PageView &v, at::Context<PageView> &cx) {
        v.setController(&controller, cx);
        v.setMarginLook(look, cx);
    });
    app.openWindow(tw, page);
    tw.settle();
    const PageView &view = page.read(app);
    const float x = view.marginLook().ruleX(m.contentX, m.gutter);
    const auto centreOf = [&](int row) {
        const std::optional<at::Rect> b = view.rowBounds(row);
        return b ? b->top() + m.rowPad + m.lineHeight / 2 : -1;
    };
    QVERIFY(near(tw.pixel(int(x), int(centreOf(0))), kOverdue));
    controller.startEditing(0, -1);
    tw.settle();
    QCOMPARE(view.editedRow(), 0);
    // The dot over the rule and the tick; its ring the page's colour, beside it the rule again.
    QVERIFY(near(tw.pixel(int(x), int(centreOf(0))), look.edit));
    QVERIFY(near(tw.pixel(int(x + look.dotSize / 2 + 1), int(centreOf(0))), at::rgb(0xffffff)));
    QVERIFY(!near(tw.pixel(int(x - 5), int(centreOf(0))), kOverdue));
    // The others keep their ticks.
    QVERIFY(near(tw.pixel(int(x) - 3, int(centreOf(1))), kReminder));
}

void TestAtramentEditorMargin::labelOnTheDesktopNoneOnThePhone()
{
    Harness h(Ticks, marginLook());
    const int x = int(h.ruleX());
    const auto labelInk = [&](Harness &k, int row) {
        const int y = int(k.lineCentre(row));
        return k.inkIn(0, y - 6, x - 8, y + 6);
    };
    QVERIFY2(labelInk(h, 0) > 10, "“−1 d” left of the overdue tick");
    QVERIFY2(labelInk(h, 1) > 10, "“jutro 17:30” left of the reminder's");
    QCOMPARE(labelInk(h, 2), 0);
    // A phone: ticks only.
    PageView::MarginLook phone = marginLook();
    phone.atEdge = true;
    phone.labels = false;
    Harness p(Ticks, phone);
    QCOMPARE(p.inkIn(0, 0, int(phone.ruleEdge) - 6, 300), 0);
    QVERIFY(near(p.at(phone.ruleEdge - 3, p.lineCentre(0)), kOverdue));
    // Labels asked for without the room for them (a narrow column): none either.
    PageView::MarginLook narrow = marginLook();
    narrow.ruleGap = 110;
    Harness n(Ticks, narrow);
    QCOMPARE(n.inkIn(0, 0, int(n.ruleX()) - 6, 300), 0);
}

void TestAtramentEditorMargin::clickAndHoldTellTheTick()
{
    Harness h(Ticks, marginLook());
    struct Told {
        int row;
        QString kind;
        QString link;
        bool named;
    };
    std::vector<Told> told;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onMarginTick = [&](int row, const QString &kind, const QString &link, bool named, at::Point) {
            told.push_back({row, kind, link, named});
        };
    });
    h.window->setAccessibilityEnabled(true);
    h.tw.settle();
    // Each tick a button named by its block's states.
    const QString overdueNames = marginTickNames(h.model.marginTicksAt(0));
    const at::AccessibilityNode *overdue = h.button(u"Overdue");
    const at::AccessibilityNode *reminder = h.button(u"Reminder");
    QVERIFY(overdue && reminder);
    QCOMPARE(QString::fromStdU16String(std::u16string(overdue->name)), overdueNames);
    h.tw.simulateClick(overdue->bounds.center());
    QCOMPARE(told.size(), std::size_t(1));
    QCOMPARE(told[0].row, 0);
    QCOMPARE(told[0].kind, u"overdue"_s);
    QCOMPARE(told[0].link, h.model.marginTicksAt(0).first().toMap().value(u"link"_s).toString());
    QVERIFY(told[0].link.startsWith(u"date:"_s));
    QVERIFY(!told[0].named);
    // A finger held: named, not opened.
    const at::Point held = reminder->bounds.center();
    h.tw.simulateTouchDown(held);
    h.tw.advance(600ms);
    h.tw.simulateTouchUp(held);
    QVERIFY(!told.empty());
    QCOMPARE(told.back().row, 1);
    QCOMPARE(told.back().kind, u"reminder"_s);
    QVERIFY(told.back().link.startsWith(u"reminder:"_s));
    QVERIFY(told.back().named);
}

void TestAtramentEditorMargin::offDrawsNothingAndMovesNothing()
{
    const QString content = Ticks + u"  - zagnieżdżony punkt\n- rodzic\n  - dziecko\n"_s;
    Harness plain(content, std::nullopt);
    PageView::MarginLook off = marginLook();
    off.shown = false;
    PageView::OutlineLook noLines = outlineLook();
    noLines.lines = false;
    Harness h(content, off, noLines);
    h.window->setAccessibilityEnabled(true);
    h.tw.settle();
    QVERIFY(!h.button(u"Overdue"));
    for (int row = 0; row < h.model.rowCount(); ++row)
        QVERIFY(h.view().rowBounds(row) == plain.view().rowBounds(row));
    int differ = 0;
    for (int y = 0; y < 300; ++y)
        for (int x = 0; x < 600; ++x)
            differ += plain.tw.pixel(x, y) == h.tw.pixel(x, y) ? 0 : 1;
    QCOMPARE(differ, 0);
    QCOMPARE(h.view().marginRowsKnown(), std::size_t(0));
    // On, the rows stay where they were (the margin takes no room).
    Harness on(content, marginLook(), outlineLook());
    for (int row = 0; row < on.model.rowCount(); ++row)
        QVERIFY(on.view().rowBounds(row) == plain.view().rowBounds(row));
}

void TestAtramentEditorMargin::linieRingsStationsAndLines()
{
    PageView::MarginLook off = marginLook();
    off.shown = false;
    Harness h(u"- Rodzic\n  - Dziecko\n- Liść\n"_s, off, outlineLook());
    const PageMetrics &m = h.view().metrics();
    const PageView::OutlineLook o = outlineLook();
    const float level0 = m.contentX + m.gutter - m.bulletColumn / 2;
    // A leaf: a ring — its stroke in the line's colour, the page's inside.
    const float leaf = h.lineCentre(2);
    QVERIFY(near(h.at(level0 - o.ring / 2 + 1, leaf), kLine));
    QVERIFY(near(h.at(level0, leaf), at::rgb(0xffffff)));
    QVERIFY(!near(h.at(level0, leaf - o.station / 2 + 1), kLine));
    // A block with children: a station, taller than the ring.
    const float parent = h.lineCentre(0);
    QVERIFY(near(h.at(level0, parent - o.station / 2 + 1), kLine));
    QVERIFY(near(h.at(level0, parent), at::rgb(0xffffff)));
    // The guide line through the child's row, at its ancestor's marker, 3 px wide.
    const float child = h.lineCentre(1);
    QVERIFY(near(h.at(level0, child), kLine));
    QCOMPARE(h.columnsOf(kLine, int(child), int(level0) - 4, int(level0) + 5), int(o.lineWidth));
    // In today's day: today's colour.
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) { v.setJournalToday(true, cx); });
    h.tw.settle();
    QVERIFY(near(h.at(level0, child), kTodayLine));
    QVERIFY(near(h.at(level0 - o.ring / 2 + 1, leaf), kTodayLine));
    // Off again: the old look's round dots, no line.
    PageView::OutlineLook offLines = outlineLook();
    offLines.lines = false;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) { v.setOutlineLook(offLines, cx); });
    h.tw.settle();
    QCOMPARE(h.columnsOf(kTodayLine, int(child)), 0);
    QCOMPARE(h.columnsOf(kLine, int(child)), 0);
}

void TestAtramentEditorMargin::aTickLands()
{
    // The task is due today: no tick, until the day after.
    Harness h(u"- [ ] Zamówić płytki 📅 2026-10-14\n- Zwykły blok\n"_s, marginLook());
    const float x = h.ruleX();
    QVERIFY(!near(h.at(x - 3, h.lineCentre(0)), kOverdue));
    h.model.setToday(QDate(2026, 10, 15));
    h.tw.settle();
    // Its first frame: still on its way in (faded).
    QVERIFY(!near(h.at(x - 3, h.lineCentre(0)), kOverdue, 20));
    h.tw.advance(100ms);
    h.tw.advance(200ms);
    QVERIFY(near(h.at(x - 3, h.lineCentre(0)), kOverdue));
    // Landed: no more frames asked for, no timer left.
    h.tw.settle();
    QVERIFY(!h.tw.frameRequested());
    QCOMPARE(h.platform->pendingTimers(), std::size_t(0));
    // A row drawn for the first time with a tick does not land: it is there at once.
    Harness fresh(Ticks, marginLook());
    QVERIFY(near(fresh.at(fresh.ruleX() - 3, fresh.lineCentre(0)), kOverdue));
}

void TestAtramentEditorMargin::reducedMotionLandsAtOnce()
{
    Harness h(u"- [ ] Zamówić płytki 📅 2026-10-14\n"_s, marginLook());
    h.tw.setAppearance({.reducedMotion = true});
    h.model.setToday(QDate(2026, 10, 15));
    h.tw.settle();
    QVERIFY(near(h.at(h.ruleX() - 3, h.lineCentre(0)), kOverdue));
    QCOMPARE(h.platform->pendingTimers(), std::size_t(0));
    // The look's own: a duration of 0 (Theme.duration with "Reduce motion").
    PageView::MarginLook still = marginLook();
    still.duration = 0;
    Harness s(u"- [ ] Zamówić płytki 📅 2026-10-14\n"_s, still);
    s.model.setToday(QDate(2026, 10, 15));
    s.tw.settle();
    QVERIFY(near(s.at(s.ruleX() - 3, s.lineCentre(0)), kOverdue));
    QCOMPARE(s.platform->pendingTimers(), std::size_t(0));
}

void TestAtramentEditorMargin::rowsLeavingTheModelAreForgotten()
{
    Harness h(Ticks, marginLook());
    QCOMPARE(h.view().marginRowsKnown(), std::size_t(3));
    // A block removed: forgotten with it (the others kept).
    h.model.replaceContent(u"- [ ] Zamówić płytki do łazienki 📅 2026-10-13\n- Zwykły blok bez stanu\n"_s);
    QCOMPARE(h.view().marginRowsKnown(), std::size_t(2));
    h.tw.settle();
    QCOMPARE(h.view().marginRowsKnown(), std::size_t(2));
    // A new content: all of them, then the rows drawn again.
    h.model.resetContent(u"- jeden\n"_s);
    QCOMPARE(h.view().marginRowsKnown(), std::size_t(0));
    h.tw.settle();
    QCOMPARE(h.view().marginRowsKnown(), std::size_t(1));
    // The margin turned off: nothing kept.
    PageView::MarginLook off = marginLook();
    off.shown = false;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) { v.setMarginLook(off, cx); });
    QCOMPARE(h.view().marginRowsKnown(), std::size_t(0));
}

void TestAtramentEditorMargin::ruleOnceThroughTheStream()
{
    Stream s;
    QVERIFY(s.view().dayBounds(0) && s.view().dayBounds(1));
    const float x = marginLook().ruleX(100, 36);
    // From the top through the days' headings and blocks, one rule on every scanline (the days'
    // pages draw none of their own).
    for (int y = 0; y < 700; y += 5) {
        int n = 0;
        for (int c = 0; c < 600; ++c)
            n += near(s.tw.pixel(c, y), kRule) ? 1 : 0;
        QVERIFY2(n >= 1 && n <= 3, qPrintable(u"y %1: %2 columns of the rule"_s.arg(y).arg(n)));
        QVERIFY(near(s.tw.pixel(int(x), y), kRule) || near(s.tw.pixel(int(x) - 1, y), kRule));
    }
    // Linie: today's day in today's colour, the day before in the line's.
    const auto guideIn = [&](int day) {
        const std::optional<at::Rect> child = s.view().rowBounds(day, 1);
        const PageMetrics m = s.view().dayMetrics(day);
        return child ? s.tw.pixel(int(m.contentX + m.gutter - m.bulletColumn / 2), int(child->center().y))
                     : at::Pixel{};
    };
    QVERIFY(near(guideIn(0), kTodayLine));
    QVERIFY(near(guideIn(1), kLine));
}

QTEST_MAIN(TestAtramentEditorMargin)
#include "tst_atrament_editor_margin.moc"
