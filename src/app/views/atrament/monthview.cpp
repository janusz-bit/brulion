#include "monthview.h"

#include "calendarkeys.h"
#include "calendarmodel.h" // (its roles)
#include "pageicons.h"
#include "renderedspans.h"
#include "text/fonts.h"
#include "text/textsystem.h"

#include <QColor>
#include <QCoreApplication>
#include <QDate>
#include <QHash>

#include <algorithm>
#include <cmath>
#include <span>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using editor::atr::u16View;
using planning::CalendarModel;
using namespace Qt::StringLiterals;

namespace {

// CalendarMonthGrid's words (its translations; not lupdate's).
QString gridWords(const char *text, int n = -1)
{
    return QCoreApplication::translate("CalendarMonthGrid", text, nullptr, n);
}

constexpr ColorField<MonthLook> kColors[] = {
        {"background", &MonthLook::background}, {"text", &MonthLook::text},         {"muted", &MonthLook::muted},
        {"faint", &MonthLook::faint},           {"grid", &MonthLook::grid},         {"today", &MonthLook::today},
        {"onToday", &MonthLook::onToday},       {"selected", &MonthLook::selected}, {"onSelected", &MonthLook::onSelected},
        {"focus", &MonthLook::focus},           {"weekNote", &MonthLook::weekNote}};
constexpr SizeField<MonthLook> kSizes[] = {{"smallSize", &MonthLook::smallSize},
                                           {"tinySize", &MonthLook::tinySize},
                                           {"headerHeight", &MonthLook::headerHeight},
                                           {"weekColumn", &MonthLook::weekColumn},
                                           {"pillHeight", &MonthLook::pillHeight},
                                           {"pillsTop", &MonthLook::pillsTop},
                                           {"disc", &MonthLook::disc},
                                           {"radiusSm", &MonthLook::radiusSm},
                                           {"dotsBelow", &MonthLook::dotsBelow},
                                           {"timesFrom", &MonthLook::timesFrom},
                                           {"swipeLength", &MonthLook::swipeLength},
                                           {"swipeShare", &MonthLook::swipeShare},
                                           {"metaSize", &MonthLook::metaSize},
                                           {"chipTimeSize", &MonthLook::chipTimeSize},
                                           {"chipLine", &MonthLook::chipLine},
                                           {"chipIcon", &MonthLook::chipIcon},
                                           {"dot", &MonthLook::dot}};
constexpr FlagField<MonthLook> kFlags[] = {{"newLook", &MonthLook::newLook}};

// A narrow cell's icon of a kind of open entry (CalendarMonthGrid.markIcon).
QString markIcon(const QString &kind)
{
    static const QHash<QString, QString> icons{{u"overdue"_s, u"circle-alert"_s},
                                               {u"reminder"_s, u"bell"_s},
                                               {u"scheduled"_s, u"hourglass"_s},
                                               {u"event"_s, u"calendar-clock"_s}};
    return icons.value(kind, u"calendar"_s);
}

QString text(const QVariantMap &m, const char *key)
{
    return m.value(QString::fromLatin1(key)).toString();
}

} // namespace

at::Color MonthLook::mark(const QString &kind) const
{
    const auto it = marks.find(kind);
    return it != marks.end() ? it->second : muted;
}

MonthLook MonthLook::fromMap(const QVariantMap &look)
{
    MonthLook t = lookFrom(look, kColors, kSizes, kFlags);
    t.monoFamily = look.value(u"monoFamily"_s).toString().toStdU16String();
    t.chips = chipsFrom(look.value(u"chips"_s));
    const QVariantMap marks = look.value(u"marks"_s).toMap();
    for (auto it = marks.cbegin(); it != marks.cend(); ++it)
        t.marks[it.key()] = colorAt(marks, it.key(), t.muted);
    t.weekdays = look.value(u"weekdays"_s).toStringList();
    for (const QString &monday : look.value(u"weekNotes"_s).toStringList())
        t.weekNotes.push_back(monday);
    return t;
}

MonthView::Part MonthView::partNamed(const QString &name)
{
    static const QHash<QString, Part::Kind> kinds{{u"pill"_s, Part::Pill}, {u"more"_s, Part::More}, {u"week"_s, Part::Week}};
    return partFromName<Part>(name, kinds, Part::Cell);
}

MonthView::MonthView(at::Context<MonthView> &cx, QAbstractItemModel *model)
    : m_model(model)
    , m_rows(0)
{
    m_rows.followFor(model, cx, [](MonthView &) {});
}

MonthView::~MonthView() = default;

void MonthView::setLook(MonthLook look, at::Context<MonthView> &cx)
{
    m_rows.restyle(m_look, std::move(look), cx);
}

MonthView::DayData MonthView::dayData(int row) const
{
    DayData d;
    if (!m_model || row < 0 || row >= m_model->rowCount())
        return d;
    const QModelIndex i = m_model->index(row, 0);
    d.date = i.data(CalendarModel::DateRole).toString();
    d.longLabel = i.data(CalendarModel::LongLabelRole).toString();
    d.day = i.data(CalendarModel::DayRole).toInt();
    d.dayOfWeek = i.data(CalendarModel::DayOfWeekRole).toInt();
    d.weekNumber = i.data(CalendarModel::WeekNumberRole).toInt();
    d.itemCount = i.data(CalendarModel::ItemCountRole).toInt();
    d.inMonth = i.data(CalendarModel::InMonthRole).toBool();
    d.isToday = i.data(CalendarModel::IsTodayRole).toBool();
    d.isSelected = i.data(CalendarModel::IsSelectedRole).toBool();
    d.hasJournal = i.data(CalendarModel::HasJournalRole).toBool();
    for (const QVariant &e : i.data(CalendarModel::OrderedItemsRole).toList())
        d.entries.push_back(e.toMap());
    d.openKinds = i.data(CalendarModel::OpenKindsRole).toStringList();
    return d;
}

int MonthView::selectedRow() const
{
    return rowWhere(m_model, CalendarModel::IsSelectedRole, true);
}

QString MonthView::cellName(const DayData &d)
{
    QString out = d.longLabel;
    if (d.isToday)
        out += u", "_s + gridWords("today");
    if (d.itemCount > 0)
        out += u", "_s + gridWords("%n entries", d.itemCount);
    if (d.hasJournal)
        out += u", "_s + gridWords("journal");
    return out;
}

QString MonthView::pillName(const QVariantMap &entry)
{
    const bool closed = entry.value(u"closed"_s).toBool();
    const QString state = !closed ? QString() : text(entry, "status") == u"cancelled" ? gridWords("cancelled") : gridWords("done");
    QStringList parts;
    for (const QString &p : {text(entry, "time"), text(entry, "title"), state})
        if (!p.isEmpty())
            parts.append(p);
    return parts.join(u", "_s);
}

int MonthView::pillsFitting(float height) const
{
    return std::max(0, int(std::floor((height - m_look.pillsTop - 2) / (m_look.pillHeight + 2))));
}

at::AnyElement MonthView::render(at::Window &window, at::Context<MonthView> &cx)
{
    m_parts.clear();
    m_id = cx.entityId();
    m_app = &window.app();
    if (!m_focus)
        m_focus = cx.newFocusHandle();
    m_focused = m_focus.isFocused(window);
    const at::Size size = window.viewportSize();
    m_cellWidth = (size.width - m_look.weekColumn) / 7;
    const float cellHeight = std::max(1.0f, (size.height - m_look.headerHeight) / 6);
    const at::EntityId id = cx.entityId();
    const std::u16string family = m_look.uiFamily;
    at::Div grid = at::div()
                           .id(u"month")
                           .sizeFull()
                           .flexCol()
                           .bg(m_look.background)
                           .textColor(m_look.text)
                           .when(!family.empty(), [family](at::Div &&d) { return std::move(d).fontFamily(family); })
                           .trackFocus(m_focus)
                           .role(at::Role::Table)
                           .ariaLabel(u"Month")
                           .onKeyDown([id](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                               a.updateEntity<MonthView>(id, [&](MonthView &v, at::Context<MonthView> &) {
                                   if (v.keyDown(e))
                                       w.stopPropagation();
                               });
                           })
                           .child(m_look.newLook ? newHeader() : header());
    // (The weeks under the weekday names, moved with a finger's swipe.)
    at::Div weeks = at::div().ml(m_swipe.dx).mr(-m_swipe.dx).flex1().flexCol();
    for (int w = 0; w < 6; ++w)
        std::move(weeks).child(week(w, cellHeight));
    return withSwipe<MonthView>(std::move(grid), id)
            .child(at::div().flex1().flexCol().overflowHidden().child(std::move(weeks)));
}

// The weekday names over the columns (a weekend's faint), from the first week's days.
at::AnyElement MonthView::header()
{
    const bool dots = m_cellWidth < m_look.dotsBelow;
    at::Div row = at::div()
                          .flexRow()
                          .flexShrink0()
                          .h(m_look.headerHeight)
                          .pl(m_look.weekColumn)
                          .textSize(m_look.tinySize)
                          .fontSemibold()
                          .ariaHidden();
    for (int c = 0; c < 7; ++c) {
        const int dow = dayData(c).dayOfWeek;
        const QString name = (weekdayName ? weekdayName(dow) : m_look.weekdays.value(dow - 1)).toUpper();
        std::move(row).child(at::div()
                                     .flex1()
                                     .flexRow()
                                     .itemsCenter()
                                     .when(dots, [](at::Div &&d) { return std::move(d).justifyCenter(); })
                                     .when(!dots, [](at::Div &&d) { return std::move(d).pl(8); })
                                     .textColor(dow >= 6 ? m_look.faint : m_look.muted)
                                     .child(at::text(u16View(name))));
    }
    return std::move(row);
}

// A week: its number, its seven days.
at::AnyElement MonthView::week(int week, float cellHeight)
{
    at::Div row = at::div().flexRow().h(cellHeight).flexShrink0();
    if (m_look.weekColumn > 0)
        std::move(row).child(m_look.newLook ? newWeekNumber(week) : weekNumber(week));
    for (int c = 0; c < 7; ++c)
        std::move(row).child(m_look.newLook ? newCell(week * 7 + c, cellHeight) : cell(week * 7 + c, cellHeight));
    return std::move(row);
}

// The ISO week of the row's middle day; a click opens its note (its Monday's).
at::AnyElement MonthView::weekNumber(int week)
{
    return weekNumberShell(week, m_look.faint).pt(8).borderR(1).borderColor(m_look.grid).textSize(m_look.tinySize);
}

// A week's number as both looks have it: its words (`ink`; with a weekly note the accent's, semi-bold),
// a click opening its note (its Monday's).
at::Div MonthView::weekNumberShell(int week, at::Color ink)
{
    const DayData middle = dayData(week * 7 + 3);
    const DayData first = dayData(week * 7);
    // (The week's Monday: the first day's date moved to its Monday.)
    const QDate start = QDate::fromString(first.date, Qt::ISODate);
    const QString monday = start.isValid() ? start.addDays(1 - first.dayOfWeek).toString(Qt::ISODate) : QString();
    const bool note = std::find(m_look.weekNotes.begin(), m_look.weekNotes.end(), monday) != m_look.weekNotes.end();
    const MonthView *self = this;
    const QString words = QString::number(middle.weekNumber);
    return at::div()
            .id(at::ElementId(u"week", quint64(week)))
            .relative()
            .w(m_look.weekColumn)
            .flexShrink0()
            .flexRow()
            .justifyCenter()
            .textColor(note ? m_look.weekNote : ink)
            .when(note, [](at::Div &&d) { return std::move(d).fontSemibold(); })
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(QCoreApplication::translate("CalendarWeekNumber",
                                                           note ? "Week %1: open its note" : "Week %1: write its note")
                                       .arg(middle.weekNumber)))
            .onClick([self, monday, id = m_id](const at::ClickEvent &click, at::Window &w, at::App &a) {
                if (!endsSwipe<MonthView>(click, w, a, id))
                    self->act(u"week"_s, {{u"monday"_s, monday}});
            })
            .child(at::text(u16View(words)))
            .child(tracker(week, {Part::Week}));
}

// A day: its number, its daily note's book, its pills and "+N more" (or a narrow cell's icons); a
// click selects it (on a pill: opens that entry), a double click opens its daily note.
at::AnyElement MonthView::cell(int row, float cellHeight)
{
    const DayData d = dayData(row);
    at::Div column = at::div().absolute().inset(0).flexCol().gap(2).px(4).child(cellTop(d));
    if (m_cellWidth < m_look.dotsBelow)
        std::move(column).child(marks(d));
    else
        pills(column, row, d, pillsFitting(cellHeight));
    return withRing(cellShell(d).borderR(row % 7 < 6 ? 1.0f : 0.0f).borderB(1).borderColor(m_look.grid).child(std::move(column)), d)
            .child(tracker(row, {Part::Cell}));
}

// A day's cell as both looks have it (its lines and content theirs): a screen reader's cell named by
// cellName; a click selects it, a double click opens its daily note.
at::Div MonthView::cellShell(const DayData &d)
{
    const MonthView *self = this;
    const QString date = d.date;
    return at::div()
            .id(at::ElementId::number(qHash(d.date)))
            .relative()
            .flex1()
            .minW0()
            .overflowHidden()
            .cursorPointer()
            .role(at::Role::Cell)
            .ariaLabel(u16View(cellName(d)))
            .selected(d.isSelected)
            .onClick([self, date, id = m_id](const at::ClickEvent &click, at::Window &w, at::App &a) {
                if (!endsSwipe<MonthView>(click, w, a, id))
                    self->act(click.clickCount() >= 2 ? u"open"_s : u"day"_s, {{u"date"_s, date}});
            });
}

// The selected day's ring (the focus colour) over its cell while the grid has the keys.
at::Div MonthView::withRing(at::Div cell, const DayData &d) const
{
    if (!d.isSelected || !m_focused)
        return cell;
    return std::move(cell).child(at::div().absolute().inset(1).border(2).borderColor(m_look.focus).rounded(2));
}

// A cell's top line: the day's number, a daily note's book (a narrow cell: the number centred).
at::AnyElement MonthView::cellTop(const DayData &d)
{
    const bool dots = m_cellWidth < m_look.dotsBelow;
    at::Div top = at::div().flexRow().itemsCenter().gap(4).h(m_look.pillsTop - 2).pl(dots ? 0 : 2).child(number(d));
    if (dots)
        std::move(top).justifyCenter();
    if (d.hasJournal && !dots)
        std::move(top).child(editor::atr::iconElement(u"book-open"_s, 12, m_look.faint));
    return std::move(top);
}

// The day's pills that fit (`fitting`), the last place "+N more" when they do not all.
void MonthView::pills(at::Div &column, int row, const DayData &d, int fitting)
{
    const int count = int(d.entries.size());
    const bool overflow = count > fitting;
    const int shown = overflow ? std::max(0, fitting - 1) : count;
    for (int k = 0; k < shown; ++k)
        std::move(column).child(pill(row, k, d, d.entries[std::size_t(k)]));
    const QString more = gridWords("+%n more", count - shown);
    if (overflow)
        std::move(column).child(at::div()
                                        .relative()
                                        .h(m_look.pillHeight)
                                        .pl(5)
                                        .flexRow()
                                        .itemsCenter()
                                        .textSize(m_look.tinySize)
                                        .textColor(m_look.faint)
                                        .role(at::Role::Text)
                                        .ariaLabel(u16View(more))
                                        .child(at::text(u16View(more)))
                                        .child(tracker(row, {Part::More})));
}

// The day's number on its disc (calendarkeys.h).
at::AnyElement MonthView::number(const DayData &d)
{
    const DayDisc look{m_look.today, m_look.onToday, m_look.selected, m_look.onSelected, m_look.text, m_look.faint,
                       m_look.disc, m_look.smallSize, {}, false};
    return dayDisc(look, d.day, d.isToday, d.isSelected, d.inMonth);
}

// An entry's pill: its variant's colours (an alarm in the reminder's, an event in its calendar's),
// a check / a cross / an alarm clock / a repeat icon, its time in wide cells and its title.
at::AnyElement MonthView::pill(int row, int index, const DayData &d, const QVariantMap &entry)
{
    const QString variant = text(entry, "variant");
    const bool event = variant == u"event";
    const ChipColors colors = m_look.chip(variant == u"alarm" ? u"reminder"_s : variant);
    const QColor eventColor(text(entry, "color"));
    const at::Color calendar = eventColor.isValid()
                                       ? at::Color{float(eventColor.redF()), float(eventColor.greenF()), float(eventColor.blueF()), 1}
                                       : m_look.muted;
    const at::Color ink = event ? m_look.text : colors.text;
    const QString icon = pillIcon(entry);
    std::vector<at::TextSpan> spans;
    const QString words = pillWords(entry, spans);
    const MonthView *self = this;
    const QString date = d.date;
    at::Div p =
            at::div()
                    .id(at::ElementId(u"pill", quint64(index)))
                    .relative()
                    .h(m_look.pillHeight)
                    .flexShrink0()
                    .flexRow()
                    .itemsCenter()
                    .gap(3)
                    .pl(5)
                    .pr(3)
                    .rounded(m_look.radiusSm)
                    .bg(event ? at::Color{calendar.r, calendar.g, calendar.b, 0.2f} : colors.background)
                    .textSize(m_look.tinySize)
                    .textColor(ink)
                    .overflowHidden()
                    .role(at::Role::Button)
                    .ariaLabel(u16View(pillName(entry)))
                    .onClick([self, date, entry, id = m_id](const at::ClickEvent &click, at::Window &w, at::App &a) {
                        if (!endsSwipe<MonthView>(click, w, a, id))
                            self->act(u"entry"_s, {{u"date"_s, date}, {u"entry"_s, entry}});
                        w.stopPropagation();
                    });
    if (event)
        std::move(p).child(at::div().absolute().left(0).top(0).bottom(0).w(3).rounded(1.5f).bg(calendar));
    if (!icon.isEmpty())
        std::move(p).child(editor::atr::iconElement(icon, 10, ink));
    return std::move(p)
            .child(at::div().flex1().minW0().child(at::text(u16View(words)).spans(spans).maxLines(1)))
            .child(tracker(row, {Part::Pill, index}));
}

// A pill's icon: a done entry's check, a cancelled one's cross, an alarm's clock, a series' repeat.
QString MonthView::pillIcon(const QVariantMap &entry)
{
    if (entry.value(u"closed"_s).toBool())
        return text(entry, "status") == u"cancelled" ? u"x"_s : u"check"_s;
    if (text(entry, "variant") == u"alarm")
        return u"alarm-clock"_s;
    return entry.value(u"recurring"_s).toBool() ? u"repeat"_s : QString();
}

// A pill's words: its title, after its time in bold in cells wide enough.
QString MonthView::pillWords(const QVariantMap &entry, std::vector<at::TextSpan> &spans) const
{
    const QString time = text(entry, "time");
    const QString title = text(entry, "title");
    if (m_cellWidth < m_look.timesFrom || time.isEmpty())
        return title;
    at::TextStyleRefinement bold;
    bold.fontWeight = at::FontWeight{at::FontWeight::Bold};
    spans.push_back({at::Range{0, int(time.size())}, bold});
    return time + u' ' + title;
}

// A narrow cell's icons: one per kind of open entry, in its colour.
at::AnyElement MonthView::marks(const DayData &d)
{
    at::Div row = at::div().flexRow().justifyCenter().gap(2);
    for (const QString &kind : d.openKinds)
        std::move(row).child(editor::atr::iconElement(markIcon(kind), 14, m_look.mark(kind)));
    return std::move(row);
}

void MonthView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

// The month's keys (calendarkeys.h).
bool MonthView::keyDown(const at::KeyDownEvent &e)
{
    const int selected = selectedRow();
    // (The grid's columns start the week.)
    const std::optional<GridKey> asked = gridKey(e.keystroke, selected < 0 ? 0 : selected % 7, dayData(selected).date);
    if (!asked)
        return false;
    act(asked->action, asked->args);
    return true;
}


// ---- The new look (DESIGN.md "Nocny 2", docs/REDESIGN.md "Screens → Calendar", the mockup's month) ----

namespace {

// The face a text of `family` (empty: the window's) and `weight` is set in (as Atrament's text).
at::FaceId faceOf(at::App &app, const std::u16string &family, std::uint16_t weight)
{
    at::TextStyle style;
    if (!family.empty())
        style.fontFamily = family;
    style.fontWeight = at::FontWeight{weight};
    return at::resolveFace(app, style);
}

} // namespace

// The weekday names over the columns as the locale writes them (faint, Label), "Wk" over the week
// numbers in meta.
at::AnyElement MonthView::newHeader()
{
    const bool dots = m_cellWidth < m_look.dotsBelow;
    at::Div row = at::div()
                          .flexRow()
                          .flexShrink0()
                          .h(m_look.headerHeight)
                          .textSize(m_look.smallSize)
                          .fontMedium()
                          .textColor(m_look.faint)
                          .ariaHidden();
    if (m_look.weekColumn > 0)
        std::move(row).child(monoText(at::div()
                                              .w(m_look.weekColumn)
                                              .flexShrink0()
                                              .flexRow()
                                              .itemsCenter()
                                              .justifyCenter()
                                              .textSize(m_look.chipTimeSize) // (as small as the chips' times: "Tydz." fits)
                                              .whitespaceNowrap()
                                              .fontWeight(at::FontWeight::Normal))
                                     .child(at::text(u16View(QCoreApplication::translate("CalendarMonthGrid", "Wk")))));
    for (int c = 0; c < 7; ++c) {
        const int dow = dayData(c).dayOfWeek;
        const QString name = weekdayName ? weekdayName(dow) : m_look.weekdays.value(dow - 1);
        std::move(row).child(at::div()
                                     .flex1()
                                     .minW0()
                                     .flexRow()
                                     .itemsCenter()
                                     .when(dots, [](at::Div &&d) { return std::move(d).justifyCenter(); })
                                     .when(!dots, [](at::Div &&d) { return std::move(d).pl(8); })
                                     .child(at::text(u16View(name))));
    }
    return std::move(row);
}

// `e` in the mono font (Theme.fontMono; none given: as it is), tabular figures.
at::Div MonthView::monoText(at::Div e) const
{
    std::move(e).fontFeatures(u"tnum");
    if (!m_look.monoFamily.empty())
        std::move(e).fontFamily(m_look.monoFamily);
    return e;
}

// A week's number in meta: faint, the current week's in ink, one with a weekly note in the accent.
at::AnyElement MonthView::newWeekNumber(int week)
{
    bool current = false;
    for (int c = 0; c < 7; ++c)
        current = current || dayData(week * 7 + c).isToday;
    const at::Color ink = current ? m_look.text : m_look.faint;
    return monoText(weekNumberShell(week, ink).pt(10).borderT(1).borderColor(m_look.grid).textSize(m_look.metaSize));
}

// A day: its number, the journal's mark, "+N" when not all of its entries fit; its entries as chips
// whose words wrap (never cut), as many as fit whole — or, in a narrow cell, a dot per kind of open
// entry and their count. A click selects it, a double click opens its daily note.
at::AnyElement MonthView::newCell(int row, float cellHeight)
{
    const DayData d = dayData(row);
    const bool dots = m_cellWidth < m_look.dotsBelow;
    const int fitting = dots ? 0 : chipsFitting(d, cellHeight);
    const int hidden = dots ? 0 : int(d.entries.size()) - fitting;
    at::Div column = at::div().absolute().inset(0).flexCol().gap(3).pt(5).pr(3).pb(4).pl(4).child(newCellTop(row, d, hidden));
    if (dots)
        std::move(column).child(newMarks(d));
    for (int k = 0; k < fitting; ++k)
        std::move(column).child(newChip(row, k, d, d.entries[std::size_t(k)]));
    const float left = row % 7 > 0 || m_look.weekColumn > 0 ? 1.0f : 0.0f;
    return withRing(cellShell(d).borderT(1).borderL(left).borderColor(m_look.grid).child(std::move(column)), d)
            .child(tracker(row, {Part::Cell}));
}

// A cell's top line: the day's number on its disc in the mono font (today coral, the selected day
// ink, another month's faint), the journal's mark under it, "+N" at the end (a narrow cell: the
// number centred).
at::AnyElement MonthView::newCellTop(int row, const DayData &d, int hidden)
{
    const bool dots = m_cellWidth < m_look.dotsBelow;
    DayDisc look{m_look.today, m_look.onToday, m_look.selected, m_look.onSelected, m_look.text, m_look.faint,
                 m_look.disc, m_look.smallSize, {}, false};
    look.family = m_look.monoFamily;
    look.quiet = true;
    at::Div top = at::div().relative().flexRow().itemsCenter().gap(6).h(m_look.disc).mb(4).flexShrink0().child(
            dayDisc(look, d.day, d.isToday, d.isSelected, d.inMonth));
    if (dots)
        std::move(top).justifyCenter();
    if (d.hasJournal)
        std::move(top).child(at::div()
                                     .absolute()
                                     .left(dots ? m_cellWidth / 2 - 10 : 6)
                                     .top(m_look.disc + 2)
                                     .w(12)
                                     .h(2)
                                     .rounded(1)
                                     .bg(m_look.faint.fadedBy(0.6f))
                                     .ariaHidden());
    if (hidden <= 0)
        return std::move(top);
    const QString more = gridWords("+%n more", hidden);
    return std::move(top)
            .child(at::div().flex1())
            .child(monoText(at::div()
                                    .relative()
                                    .h(m_look.pillHeight + 2)
                                    .px(7)
                                    .flexRow()
                                    .itemsCenter()
                                    .roundedFull()
                                    .bg(m_look.chip(u"neutral"_s).background)
                                    .textSize(m_look.metaSize)
                                    .fontMedium()
                                    .textColor(m_look.muted))
                           .role(at::Role::Text)
                           .ariaLabel(u16View(more))
                           .child(at::text(u16View(u"+"_s + QString::number(hidden))))
                           .child(tracker(row, {Part::More})));
}

// The chips' room in a cell `height` px tall: as many of the day's entries, in order, as fit whole
// under its top line (each its words' lines, measured at the cell's width).
int MonthView::chipsFitting(const DayData &d, float height) const
{
    float room = height - 1 - 5 - 4 - m_look.disc - 4;
    int fitting = 0;
    for (const QVariantMap &entry : d.entries) {
        room -= 3 + chipHeight(entry);
        if (room < 0)
            break;
        ++fitting;
    }
    return fitting;
}

// A chip's height: its words (its time in bold mono, its title) wrapped at the cell's width — the
// icon's room taken —, a line each, and its padding.
float MonthView::chipHeight(const QVariantMap &entry) const
{
    if (!m_app)
        return m_look.chipLine + 6;
    const QString time = newChipTime(entry);
    const QString words = time.isEmpty() ? text(entry, "title") : time + u' ' + text(entry, "title");
    at::FontRun runs[2];
    runs[0].length = int(time.size());
    runs[0].face = faceOf(*m_app, m_look.monoFamily, at::FontWeight::Bold);
    runs[0].fontSize = m_look.chipTimeSize;
    runs[1].length = int(words.size() - time.size());
    runs[1].face = faceOf(*m_app, m_look.uiFamily, at::FontWeight::Medium);
    runs[1].fontSize = m_look.tinySize;
    at::ParagraphStyle style;
    const bool icon = !chipIconOf(entry).isEmpty() || text(entry, "variant") == u"event";
    style.wrapWidth = std::max(1.0f, m_cellWidth - 1 - 7 - 9 - (icon ? m_look.chipIcon + 4 : 0));
    style.lineHeight = m_look.chipLine;
    const std::span<const at::FontRun> used(time.isEmpty() ? runs + 1 : runs, time.isEmpty() ? 1 : 2);
    const auto layout = m_app->textSystem().layout(u16View(words), used, style);
    return float(std::max<std::size_t>(1, layout->lines().size())) * m_look.chipLine + 6;
}

// A chip's time: a timed reminder's, alarm's or event's ("" for the others: their kind's icon).
QString MonthView::newChipTime(const QVariantMap &entry)
{
    const QString variant = text(entry, "variant");
    const bool timed = variant == u"reminder" || variant == u"alarm" || variant == u"event";
    return timed && !entry.value(u"closed"_s).toBool() ? text(entry, "time") : QString();
}

// A chip's icon: done's check, cancelled's cross, overdue's alert, an alarm's bell, a reminder
// without a time its alarm clock, scheduled's hourglass, a series' repeat, a due date's calendar.
QString MonthView::chipIconOf(const QVariantMap &entry)
{
    const QString variant = text(entry, "variant");
    if (entry.value(u"closed"_s).toBool())
        return text(entry, "status") == u"cancelled" ? u"x"_s : u"check"_s;
    if (variant == u"reminder")
        return text(entry, "time").isEmpty() ? u"alarm-clock"_s : QString();
    if (variant == u"event")
        return {};
    if (entry.value(u"recurring"_s).toBool())
        return u"repeat"_s;
    static const QHash<QString, QString> icons{{u"overdue"_s, u"circle-alert"_s},
                                               {u"alarm"_s, u"bell"_s},
                                               {u"scheduled"_s, u"hourglass"_s}};
    return icons.value(variant, u"calendar"_s);
}

// An entry's chip: its variant's colours (a reminder's and an alarm's amber, overdue crimson, done
// faint and regular, an event in its calendar's tint with its dot), its icon, its words wrapping at
// the cell's width — never cut; a click opens it.
at::AnyElement MonthView::newChip(int row, int index, const DayData &d, const QVariantMap &entry)
{
    const ChipColors colors = newChipColors(entry);
    const bool closed = entry.value(u"closed"_s).toBool();
    const QString time = newChipTime(entry);
    std::vector<at::TextSpan> spans;
    if (!time.isEmpty())
        spans.push_back({at::Range{0, int(time.size())}, timeStyle()});
    const QString words = time.isEmpty() ? text(entry, "title") : time + u' ' + text(entry, "title");
    const MonthView *self = this;
    const QString date = d.date;
    return at::div()
            .id(at::ElementId(u"pill", quint64(index)))
            .relative()
            .flexShrink0()
            .flexRow()
            .itemsStart()
            .gap(4)
            .pl(5)
            .pr(4)
            .py(3)
            .rounded(m_look.radiusSm)
            .bg(colors.background)
            .textSize(m_look.tinySize)
            .lineHeight(m_look.chipLine)
            .fontWeight(closed ? at::FontWeight::Normal : at::FontWeight::Medium)
            .textColor(colors.text)
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(pillName(entry)))
            .onClick([self, date, entry, id = m_id](const at::ClickEvent &click, at::Window &w, at::App &a) {
                if (!endsSwipe<MonthView>(click, w, a, id))
                    self->act(u"entry"_s, {{u"date"_s, date}, {u"entry"_s, entry}});
                w.stopPropagation();
            })
            .child(chipMarker(entry, colors.text))
            .child(at::div().flex1().minW0().child(at::text(u16View(words)).spans(spans)))
            .child(tracker(row, {Part::Pill, index}));
}

// A chip's colours: its variant's (done's when closed, an alarm's the reminder's amber); an event's
// its calendar's at a fifth under the ink.
ChipColors MonthView::newChipColors(const QVariantMap &entry) const
{
    const QString variant = text(entry, "variant");
    if (variant == u"event") {
        const at::Color c = calendarColor(entry);
        return {at::Color{c.r, c.g, c.b, 0.2f}, m_look.text};
    }
    const bool closed = entry.value(u"closed"_s).toBool();
    return m_look.chip(closed ? u"done"_s : variant == u"alarm" ? u"reminder"_s : variant);
}

// An event's calendar's colour (none valid: muted).
at::Color MonthView::calendarColor(const QVariantMap &entry) const
{
    const QColor c(text(entry, "color"));
    return c.isValid() ? at::Color{float(c.redF()), float(c.greenF()), float(c.blueF()), 1} : m_look.muted;
}

// A chip's time: bold, smaller, in the mono font.
at::TextStyleRefinement MonthView::timeStyle() const
{
    at::TextStyleRefinement bold;
    bold.fontWeight = at::FontWeight{at::FontWeight::Bold};
    bold.fontSize = m_look.chipTimeSize;
    if (!m_look.monoFamily.empty())
        bold.fontFamily = m_look.monoFamily;
    return bold;
}

// A chip's marker on its first line: an event's dot in its calendar's colour, else its icon — faint
// for an open due date, scheduled one or series, else in the chip's ink —; none: an empty element.
at::AnyElement MonthView::chipMarker(const QVariantMap &entry, at::Color ink) const
{
    const QString variant = text(entry, "variant");
    const QString icon = chipIconOf(entry);
    if (variant != u"event" && icon.isEmpty())
        return at::div();
    at::Div marker = at::div().h(m_look.chipLine).flexShrink0().flexRow().itemsCenter();
    if (variant == u"event")
        return std::move(marker).child(at::div().size(m_look.chipIcon / 2 + 1).roundedFull().bg(calendarColor(entry)));
    const bool closed = entry.value(u"closed"_s).toBool();
    const bool quiet = !closed && (variant == u"due" || variant == u"scheduled" || entry.value(u"recurring"_s).toBool());
    return std::move(marker).child(editor::atr::iconElement(icon, m_look.chipIcon, quiet ? m_look.faint : ink));
}

// A narrow cell's dots: one per kind of open entry in its colour, then how many entries the day
// has when that says more than the dots.
at::AnyElement MonthView::newMarks(const DayData &d)
{
    at::Div row = at::div().flexRow().itemsCenter().justifyCenter().gap(3).ariaHidden();
    for (const QString &kind : d.openKinds)
        std::move(row).child(at::div().size(m_look.dot).flexShrink0().roundedFull().bg(m_look.mark(kind)));
    if (d.itemCount > int(d.openKinds.size()))
        std::move(row).child(monoText(at::div().textSize(m_look.metaSize).textColor(m_look.faint))
                                     .child(at::text(u16View(QString::number(d.itemCount)))));
    return std::move(row);
}

} // namespace brulion::views::atr
