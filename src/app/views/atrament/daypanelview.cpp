#include "daypanelview.h"

#include "calendarmodel.h" // (its roles)
#include "lookmap.h"
#include "pageicons.h"
#include "planningrow.h"
#include "renderedspans.h"

#include <QCoreApplication>
#include <QDate>
#include <QHash>

#include <algorithm>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using editor::atr::u16View;
using planning::CalendarModel;
using namespace Qt::StringLiterals;

namespace {

// CalendarDayPanel's words (its translations; not lupdate's).
QString panelWords(const char *text, int n = -1)
{
    return QCoreApplication::translate("CalendarDayPanel", text, nullptr, n);
}

QString capitalized(const QString &s)
{
    return s.isEmpty() ? s : s.left(1).toUpper() + s.mid(1);
}

} // namespace

DayPanelView::Part DayPanelView::partNamed(const QString &name)
{
    static const QHash<QString, Part::Kind> kinds{{u"action"_s, Part::Action},   {u"overdueHeader"_s, Part::OverdueHeader},
                                                  {u"overdue"_s, Part::Overdue}, {u"overdueBox"_s, Part::OverdueBox},
                                                  {u"allOverdue"_s, Part::AllOverdue}, {u"plan"_s, Part::PlanHeader},
                                                  {u"entry"_s, Part::Entry},
                                                  {u"box"_s, Part::Box}};
    return partFromName<Part>(name, kinds, Part::Panel);
}

DayPanelView::DayPanelView(at::Context<DayPanelView> &cx, QAbstractItemModel *model)
    : m_model(model)
    , m_rows(0)
{
    // (The selected day and its entries change the days' data: the panel follows the rows.)
    m_rows.followFor(model, cx, [](DayPanelView &) {});
}

DayPanelView::~DayPanelView() = default;

void DayPanelView::setLook(AgendaLook look, at::Context<DayPanelView> &cx)
{
    m_rows.restyle(m_look, std::move(look), cx);
}

DayPanelView::DayData DayPanelView::dayData() const
{
    DayData d;
    if (!m_model)
        return d;
    d.date = m_model->property("anchorDate").toString();
    const int row = rowWhere(m_model, CalendarModel::DateRole, d.date);
    d.isToday = row >= 0 && m_model->index(row, 0).data(CalendarModel::IsTodayRole).toBool();
    QVariantList entries;
    QMetaObject::invokeMethod(m_model.data(), "dayEntries", Q_RETURN_ARG(QVariantList, entries), Q_ARG(QString, d.date));
    QMetaObject::invokeMethod(m_model.data(), "dayHasJournal", Q_RETURN_ARG(bool, d.hasJournal), Q_ARG(QString, d.date));
    d.entries = mapsAs(entries, &AgendaEntry::from);
    if (d.isToday) {
        d.overdue = mapsAs(m_model->property("overdue").toList(), &AgendaEntry::from);
        d.overdueCount = m_model->property("overdueCount").toInt();
    }
    return d;
}

QString DayPanelView::subtitle(const AgendaEntry &e, bool withDate) const
{
    if (e.isEvent())
        return e.eventDetails();
    const QString day = e.isJournalPage && journalDay ? journalDay(e.path) : QString();
    const QString where = day.isEmpty() ? e.pageTitle : entryWords("Journal · %1").arg(day);
    const QString due = withDate ? e.map.value(u"dueLabel"_s).toString() : QString();
    return joined({due, where}, u" · "_s);
}

at::AnyElement DayPanelView::render(at::Window &window, at::Context<DayPanelView> &)
{
    m_parts.clear();
    m_width = window.viewportSize().width;
    const DayData d = dayData();
    const std::u16string family = m_look.uiFamily;
    at::Div panel = at::div()
                            .id(u"daypanel")
                            .sizeFull()
                            .overflowYScroll()
                            .trackScroll(m_scroll)
                            .bg(m_look.background)
                            .textColor(m_look.text)
                            .when(!family.empty(), [family](at::Div &&p) { return std::move(p).fontFamily(family); })
                            .ariaLabel(u"Day");
    if (m_look.newLook)
        return std::move(panel).child(newBody(d, window.viewportSize().height));
    return std::move(panel)
            .child(at::div()
                           .relative()
                           .wFull()
                           .flexCol()
                           .gap(8)
                           .pb(16)
                           .child(heading(d))
                           .child(at::div()
                                          .flexCol()
                                          .child(action(0, u"book-open"_s,
                                                        d.hasJournal ? panelWords("Open journal") : panelWords("Write in journal"),
                                                        u"journal"_s, d.date))
                                          .child(action(1, u"plus"_s, panelWords("Add task"), u"addTask"_s, d.date))
                                          .child(action(2, u"bell"_s, panelWords("Add reminder"), u"addReminder"_s, d.date)))
                           .child(overdue(d))
                           .child(plan(d))
                           .child(tracker({Part::Panel})));
}

// The day's relative word (today's in the accent) and its date in words.
at::AnyElement DayPanelView::heading(const DayData &d)
{
    const QString human = formatHuman ? formatHuman(d.date) : QString();
    const QString relative = human.contains(u' ') ? QString() : capitalized(human);
    at::Div column = at::div().flexCol().px(8);
    if (!relative.isEmpty())
        std::move(column).child(at::div()
                                        .textSize(m_look.smallSize)
                                        .textColor(d.isToday ? m_look.todayText : m_look.muted)
                                        .child(at::text(u16View(relative))));
    const QString date = capitalized(formatLong ? formatLong(d.date) : d.date);
    return std::move(column).child(at::div()
                                           .textSize(m_look.dayTextSize)
                                           .fontSemibold()
                                           .role(at::Role::Heading)
                                           .ariaLabel(u16View(date))
                                           .child(at::text(u16View(date))));
}

// An action of the day: a full-width row, its icon and its words (BListItem, dense).
at::AnyElement DayPanelView::action(int index, const QString &icon, const QString &words, const QString &asked, const QString &date)
{
    const DayPanelView *self = this;
    return at::div()
            .id(at::ElementId(u"action", quint64(index)))
            .relative()
            .flexRow()
            .itemsCenter()
            .gap(10)
            .h(m_look.rowHeight)
            .px(8)
            .rounded(m_look.radius)
            .hover([hover = m_look.hover](at::Style &s) { s.background = at::Background::solid(hover); })
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(words))
            .onClick([self, asked, date](const at::ClickEvent &, at::Window &, at::App &) { self->act(asked, {{u"date"_s, date}}); })
            .child(editor::atr::iconElement(icon, 16, m_look.muted))
            .child(at::text(u16View(words)))
            .child(tracker({Part::Action, index}));
}

// A section's header (BSectionHeader): its words, its count; a folding one's chevron.
at::AnyElement DayPanelView::sectionHeader(const QString &words, int count, std::optional<bool> expanded, Part part)
{
    at::Div line = at::div()
                           .relative()
                           .flexRow()
                           .itemsCenter()
                           .gap(6)
                           .mt(8)
                           .px(8)
                           .textSize(m_look.chipSize)
                           .fontSemibold()
                           .textColor(m_look.muted)
                           .role(at::Role::Heading)
                           .ariaLabel(u16View(words + u"  "_s + QString::number(count)));
    if (expanded) {
        DayPanelView *self = this;
        std::move(line)
                .cursorPointer()
                .expanded(*expanded)
                .onClick([self](const at::ClickEvent &, at::Window &w, at::App &) {
                    self->m_overdueOpen = !self->m_overdueOpen;
                    w.refresh();
                })
                .child(editor::atr::iconElement(*expanded ? u"chevron-down"_s : u"chevron-right"_s, 14, m_look.muted));
    }
    return std::move(line)
            .child(at::text(u16View(words.toUpper())))
            .child(at::text(u16View(QString::number(count))))
            .child(tracker(part));
}

// Today's overdue tasks (five at most) under their folding header, then "All N overdue in Tasks".
at::AnyElement DayPanelView::overdue(const DayData &d)
{
    at::Div column = at::div().flexCol();
    if (d.overdueCount <= 0)
        return std::move(column);
    std::move(column).child(sectionHeader(panelWords("Overdue"), d.overdueCount, m_overdueOpen, {Part::OverdueHeader}));
    if (!m_overdueOpen)
        return std::move(column);
    const EntryRows rows = rowsOf(Part::Overdue, Part::OverdueBox, true);
    const int shown = std::min(int(d.overdue.size()), overdueLimit);
    for (int k = 0; k < shown; ++k)
        std::move(column).child(rows.row(k, d.overdue[std::size_t(k)], false));
    return std::move(column).child(allOverdue(d));
}

// "All N overdue in Tasks" under the overdue tasks shown, when there are more.
at::AnyElement DayPanelView::allOverdue(const DayData &d)
{
    DayPanelView *self = this;
    if (d.overdueCount <= overdueLimit)
        return at::div();
    return at::div()
                                        .id(u"allOverdue")
                                        .relative()
                                        .flexRow()
                                        .itemsCenter()
                                        .gap(6)
                                        .h(28)
                                        .px(8)
                                        .rounded(m_look.radius)
                                        .textSize(m_look.smallSize)
                                        .fontMedium()
                                        .cursorPointer()
                                        .role(at::Role::Button)
                                        .ariaLabel(u16View(panelWords("All %n overdue in Tasks", d.overdueCount)))
                                        .onClick([self](const at::ClickEvent &, at::Window &, at::App &) { self->act(u"allOverdue"_s, {}); })
                                        .child(editor::atr::iconElement(u"list-todo"_s, 14, m_look.muted))
                                        .child(at::text(u16View(panelWords("All %n overdue in Tasks", d.overdueCount))))
                                        .child(tracker({Part::AllOverdue}));
}

// The day's entries under "Plan of the day", or "Nothing planned" and why.
at::AnyElement DayPanelView::plan(const DayData &d)
{
    at::Div column = at::div().flexCol().child(sectionHeader(panelWords("Plan of the day"), int(d.entries.size()), std::nullopt, {Part::PlanHeader}));
    if (d.entries.empty())
        return std::move(column).child(
                at::div()
                        .flexCol()
                        .gap(2)
                        .px(8)
                        .pt(4)
                        .child(at::div().fontMedium().child(at::text(u16View(panelWords("Nothing planned")))))
                        .child(at::div()
                                       .textSize(m_look.smallSize)
                                       .textColor(m_look.muted)
                                       .child(at::text(u16View(d.hasJournal
                                                                       ? panelWords("This day has a journal entry, but no dates or reminders.")
                                                                       : panelWords("Tasks and reminders you add here go into this day's journal."))))));
    const EntryRows rows = rowsOf(Part::Entry, Part::Box, false);
    for (std::size_t k = 0; k < d.entries.size(); ++k)
        std::move(column).child(rows.row(int(k), d.entries[k], false));
    return std::move(column);
}

void DayPanelView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}


// The rows of a list of the panel (planningrow.h), their parts `entry` and `box`; with their due
// date's words (the overdue ones).
EntryRows DayPanelView::rowsOf(Part::Kind entry, Part::Kind box, bool withDate)
{
    DayPanelView *self = this;
    return EntryRows{m_look,
                     m_width,
                     [self](const QString &a, const QVariantMap &args) { self->act(a, args); },
                     [self, entry, box](bool isBox, int k) { return self->tracker({isBox ? box : entry, k}); },
                     [self, withDate](const AgendaEntry &e) { return self->subtitle(e, withDate); },
                     {}}; // (no Tab through its entries yet)
}

// ---- The new look (DESIGN.md "Nocny 2", docs/REDESIGN.md "Screens → Calendar") -------------------

// The panel's column, at least as tall as the panel: the heading, Overdue (today's), the plan, the
// journal, then — at the foot — "Reminder" and "Task".
at::AnyElement DayPanelView::newBody(const DayData &d, float height)
{
    at::Div column = at::div().relative().wFull().minH(height).flexCol().gap(4).pb(m_look.sideMargin).child(newHeading(d));
    if (d.overdueCount > 0) {
        std::move(column).child(newLabel(panelWords("Overdue"), d.overdueCount, m_overdueOpen, {Part::OverdueHeader},
                                         m_look.chip(u"overdue"_s).text));
        // (Its rows in a column of their own: their ids apart from the plan's.)
        if (m_overdueOpen) {
            const EntryRows rows = rowsOf(Part::Overdue, Part::OverdueBox, true);
            at::Div tasks = at::div().flexCol().gap(4);
            for (int k = 0; k < std::min(int(d.overdue.size()), overdueLimit); ++k)
                std::move(tasks).child(rows.row(k, d.overdue[std::size_t(k)], false));
            std::move(column).child(std::move(tasks).child(allOverdue(d)));
        }
    }
    std::move(column).child(newLabel(panelWords("Plan of the day"), int(d.entries.size()), std::nullopt, {Part::PlanHeader},
                                     m_look.muted));
    const EntryRows rows = rowsOf(Part::Entry, Part::Box, false);
    at::Div plan = at::div().flexCol().gap(4);
    for (std::size_t k = 0; k < d.entries.size(); ++k)
        std::move(plan).child(rows.row(int(k), d.entries[k], false));
    std::move(column).child(std::move(plan));
    if (d.entries.empty())
        std::move(column).child(at::div()
                                        .px(8)
                                        .textSize(m_look.smallSize)
                                        .textColor(m_look.faint)
                                        .child(at::text(u16View(panelWords("Nothing planned")))));
    return std::move(column)
            .child(newJournal(d))
            .child(at::div().flex1())
            .child(at::div()
                           .flexRow()
                           .gap(8)
                           .pt(8)
                           .child(newButton(2, QCoreApplication::translate("CalendarDayPanel", "Reminder"), u"addReminder"_s, d.date, false))
                           .child(newButton(1, QCoreApplication::translate("CalendarDayPanel", "Task"), u"addTask"_s, d.date, true)))
            .child(tracker({Part::Panel}));
}

// The date (Title) with its words relative to today at its end in meta (today's coral), its week
// under it.
at::AnyElement DayPanelView::newHeading(const DayData &d)
{
    const QString date = capitalized(formatLong ? formatLong(d.date) : d.date);
    const QString relative = formatHuman ? formatHuman(d.date) : QString();
    const QDate day = QDate::fromString(d.date, Qt::ISODate);
    at::Div meta = at::div()
                           .flexShrink0()
                           .textSize(m_look.metaSize)
                           .fontFeatures(u"tnum")
                           .textColor(d.isToday ? m_look.todayText : m_look.faint)
                           .child(at::text(u16View(relative)));
    if (!m_look.monoFamily.empty())
        std::move(meta).fontFamily(m_look.monoFamily);
    return at::div()
            .flexCol()
            .gap(2)
            .px(2)
            .pt(6)
            .pb(10)
            .child(at::div()
                           .flexRow()
                           .itemsCenter()
                           .gap(8)
                           .child(at::div()
                                          .flex1()
                                          .minW0()
                                          .textSize(m_look.titleSize)
                                          .fontSemibold()
                                          .role(at::Role::Heading)
                                          .ariaLabel(u16View(date))
                                          .child(at::text(u16View(date))))
                           .child(std::move(meta)))
            .child(at::div()
                           .textSize(m_look.smallSize)
                           .textColor(m_look.faint)
                           .child(at::text(u16View(day.isValid() ? QCoreApplication::translate("CalendarDayPanel", "Week %1").arg(day.weekNumber()) : QString()))));
}

// A section's label in sentence case (DESIGN.md "Label") with its count (≥ 0) in meta at its end;
// a folding one's chevron first. Overdue's all crimson.
at::AnyElement DayPanelView::newLabel(const QString &words, int count, std::optional<bool> expanded, Part part,
                                      at::Color color)
{
    at::Div count_ = at::div().textSize(m_look.metaSize).fontFeatures(u"tnum").child(at::text(u16View(QString::number(count))));
    if (!m_look.monoFamily.empty())
        std::move(count_).fontFamily(m_look.monoFamily);
    at::Div line = at::div()
                           .relative()
                           .flexRow()
                           .itemsCenter()
                           .gap(6)
                           .mt(12)
                           .mb(2)
                           .px(2)
                           .textSize(m_look.labelSize)
                           .fontMedium()
                           .textColor(color)
                           .role(at::Role::Heading)
                           .ariaLabel(u16View(count >= 0 ? words + u"  "_s + QString::number(count) : words));
    if (expanded) {
        DayPanelView *self = this;
        std::move(line)
                .cursorPointer()
                .expanded(*expanded)
                .onClick([self](const at::ClickEvent &, at::Window &w, at::App &) {
                    self->m_overdueOpen = !self->m_overdueOpen;
                    w.refresh();
                })
                .child(editor::atr::iconElement(*expanded ? u"chevron-down"_s : u"chevron-right"_s, m_look.labelSize + 2, color));
    }
    std::move(line).child(at::div().flex1().child(at::text(u16View(words))));
    if (count >= 0)
        std::move(line).child(std::move(count_));
    return std::move(line).child(tracker(part));
}

// The day's journal: its label, "No entry for this day yet." without one, the row that opens it or
// starts it (the action 0).
at::AnyElement DayPanelView::newJournal(const DayData &d)
{
    const DayPanelView *self = this;
    const QString words = d.hasJournal ? panelWords("Open journal") : panelWords("Write in journal");
    const QString date = d.date;
    at::Div column = at::div().flexCol().gap(4).child(
            newLabel(QCoreApplication::translate("CalendarDayPanel", "Journal"), -1, std::nullopt, {Part::PlanHeader, 1}, m_look.muted));
    if (!d.hasJournal)
        std::move(column).child(at::div()
                                        .px(8)
                                        .textSize(m_look.smallSize)
                                        .textColor(m_look.faint)
                                        .child(at::text(u16View(QCoreApplication::translate("CalendarDayPanel", "No entry for this day yet.")))));
    return std::move(column).child(
            at::div()
                    .id(at::ElementId(u"action", quint64(0)))
                    .relative()
                    .flexRow()
                    .itemsCenter()
                    .gap(10)
                    .h(m_look.rowHeight)
                    .px(6)
                    .rounded(m_look.radius)
                    .hover([hover = m_look.hover](at::Style &s) { s.background = at::Background::solid(hover); })
                    .cursorPointer()
                    .role(at::Role::Button)
                    .ariaLabel(u16View(words))
                    .onClick([self, date](const at::ClickEvent &, at::Window &, at::App &) {
                        self->act(u"journal"_s, {{u"date"_s, date}});
                    })
                    .child(editor::atr::iconElement(u"square-pen"_s, m_look.boxSize, m_look.faint))
                    .child(at::div().flex1().child(at::text(u16View(words))))
                    .child(editor::atr::iconElement(u"chevron-right"_s, m_look.boxSize - 2, m_look.faint))
                    .child(tracker({Part::Action, 0})));
}

// One of the day's two actions at the foot: "Reminder" a secondary button (Layer 3), "Task" the
// view's one primary (coral; DESIGN.md "Buttons").
at::AnyElement DayPanelView::newButton(int index, const QString &words, const QString &asked, const QString &date,
                                       bool primary)
{
    const DayPanelView *self = this;
    const ChipColors secondary = m_look.chip(u"neutral"_s);
    const at::Color ink = primary ? m_look.onToday : m_look.text;
    return at::div()
            .id(at::ElementId(u"action", quint64(index)))
            .relative()
            .when(primary, [](at::Div &&e) { return std::move(e).flex1(); })
            .when(!primary, [](at::Div &&e) { return std::move(e).flexShrink0(); })
            .whitespaceNowrap()
            .h(m_look.buttonHeight)
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .gap(6)
            .px(12)
            .rounded(m_look.radius)
            .bg(primary ? m_look.today : secondary.background)
            .textColor(ink)
            .fontMedium()
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(words))
            .onClick([self, asked, date](const at::ClickEvent &, at::Window &, at::App &) { self->act(asked, {{u"date"_s, date}}); })
            .child(editor::atr::iconElement(u"plus"_s, m_look.boxSize - 1, ink))
            .child(at::text(u16View(words)))
            .child(tracker({Part::Action, index}));
}

} // namespace brulion::views::atr
