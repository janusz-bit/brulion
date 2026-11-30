#include "tasksview.h"

#include "lookmap.h"
#include "swipe.h"
#include "taskbox.h"

#include "markdown/renderedtext.h"
#include "pageicons.h"
#include "tasklistmodel.h"

#include <QColor>
#include <QCoreApplication>
#include <QHash>
#include <QUrl>

#include <algorithm>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using editor::atr::u16View;
using planning::TaskListModel;
using namespace Qt::StringLiterals;

namespace {

// TasksRow's words (its translations; not lupdate's: no context of its own).
QString rowWords(const char *text, int n = -1)
{
    return QCoreApplication::translate("TasksRow", text, nullptr, n);
}

QString roleText(const QModelIndex &i, int role)
{
    return i.data(role).toString();
}

// A chip of a task: its text, in the danger colours or not, the token it shows (its menu; "": none).
struct Chip {
    QString text;
    bool danger = false;
    QString kind;
};

// The chips of a task's dates and reminder (TasksRow's first ones), each with its token.
void dateChips(const TasksView::RowData &d, std::vector<Chip> &out)
{
    auto add = [&out](const QString &text, bool danger, const QString &kind) {
        if (!text.isEmpty())
            out.push_back({text, danger, kind});
    };
    add(d.overdue ? rowWords("%1, overdue").arg(d.dueLabel) : d.dueLabel, d.overdue && !d.closed(), u"due"_s);
    add(d.scheduledLabel, false, u"scheduled"_s);
    add(d.startLabel.isEmpty() ? QString() : rowWords("from %1").arg(d.startLabel), false, u"start"_s);
    add(d.closed() ? QString() : d.reminderLabel, false, u"reminder"_s);
    add(d.recurrenceLabel, false, u"recurrence"_s);
}

// The chips of a task's dependencies (TasksRow's): what it waits for, a dependency missing or going
// round, how many open tasks wait for it.
void dependencyChips(const TasksView::RowData &d, std::vector<Chip> &out)
{
    if (d.blocked && !d.closed())
        out.push_back({rowWords("Waits for: %1").arg(d.blockedBy), true, {}});
    if (!d.dependencyProblem.isEmpty())
        out.push_back({d.dependencyProblem == u"cycle" ? rowWords("Dependency cycle") : rowWords("Missing dependency"),
                       false,
                       {}});
    if (d.blockingCount > 0 && !d.closed())
        out.push_back({rowWords("Blocks %n task(s)", d.blockingCount), false, {}});
}

// The chips TasksRow shows for the task, in its order: its dates, its dependencies, its subtasks
// (the chip that folds them), its clocked time.
std::vector<Chip> chipsOf(const TasksView::RowData &d)
{
    std::vector<Chip> out;
    dateChips(d, out);
    dependencyChips(d, out);
    const QString progress = !d.progress.isEmpty() ? d.progress : d.subtaskCount > 0 ? rowWords("%n subtask(s)", d.subtaskCount) : QString();
    if (!progress.isEmpty())
        out.push_back({progress, false, d.subtaskCount > 0 ? u"fold"_s : QString()});
    if (!d.timeLabel.isEmpty())
        out.push_back({d.timeLabel, false, {}});
    return out;
}

// The value of the token a chip shows, as TasksView.qml's tokenValue() reads it from the roles.
QString tokenValue(const TasksView::RowData &d, const QString &kind)
{
    const QHash<QString, QString> values{{u"due"_s, d.due},
                                         {u"scheduled"_s, d.scheduled},
                                         {u"start"_s, d.start},
                                         {u"reminder"_s, d.reminderSpec},
                                         {u"recurrence"_s, d.recurrence}};
    return values.value(kind, d.priorityName);
}

// The priority's word (TasksRow's priorityLabel).
QString priorityLabel(const QString &name)
{
    static const QHash<QString, const char *> words{{u"highest"_s, "Highest"},
                                                     {u"high"_s, "High"},
                                                     {u"medium"_s, "Medium"},
                                                     {u"low"_s, "Low"},
                                                     {u"lowest"_s, "Lowest"}};
    const char *word = words.value(name, nullptr);
    return word ? rowWords(word) : QString();
}

// Where the task is written: its page (and folder), a day of the journal.
QString whereLabel(const TasksView::RowData &d)
{
    if (d.isJournal)
        return rowWords("Journal · %1").arg(d.pageTitle);
    return d.folder.isEmpty() ? d.pageTitle : d.pageTitle + u" · "_s + d.folder;
}

// A chip's icon in the new look (DESIGN.md "Chips and tags"): the token it shows — the due date a
// calendar, scheduled an hourglass, a reminder an alarm clock (an alarm a bell), the recurrence its
// arrows, the priority an arrow up or down —; none for the others.
QString chipIcon(const QString &kind, const TasksView::RowData &d)
{
    if (kind == u"reminder")
        return d.reminderAlarm ? u"bell"_s : u"alarm-clock"_s;
    if (kind == u"priority")
        return d.priorityName == u"low" || d.priorityName == u"lowest" ? u"arrow-down"_s : u"arrow-up"_s;
    static const QHash<QString, QString> icons{{u"due"_s, u"calendar"_s},
                                               {u"scheduled"_s, u"hourglass"_s},
                                               {u"start"_s, u"calendar-clock"_s},
                                               {u"recurrence"_s, u"repeat"_s}};
    return icons.value(kind);
}

// The date "Tomorrow" moves (a swiped row's action): the due date, else the scheduled one, else a due
// date it gets; with the time it has (" HH:mm", or "").
QVariantMap tomorrowArgs(const TasksView::RowData &d)
{
    const bool scheduled = d.due.isEmpty() && !d.scheduled.isEmpty();
    const QString value = scheduled ? d.scheduled : d.due;
    return {{u"field"_s, scheduled ? u"scheduled"_s : u"due"_s}, {u"time"_s, value.mid(10)}};
}

} // namespace

TasksView::TasksView(at::Context<TasksView> &cx, TaskListModel *model)
    : m_model(model)
    , m_id(cx.entityId())
    , m_rows(m_look.lineHeight + 30)
{
    // The model's changes: the list follows its rows, the windows draw again (rows gone — the
    // current task ticked off into Done, a filter —: the task now at its place is current, as a
    // ListView's currentIndex stays).
    m_rows.followFor(model, cx, [](TasksView &v) {
        v.m_current = v.nearestTask(v.m_current);
        v.m_swipe = {};
        v.m_swipedRow = -1;
    });
}

TasksView::~TasksView() = default;

void TasksView::setLook(TasksLook look, at::Context<TasksView> &cx)
{
    m_rows.restyle(m_look, std::move(look), cx);
}

TasksView::RowData TasksView::rowData(int row) const
{
    RowData d;
    if (!m_model || row < 0 || row >= m_model->rowCount())
        return d;
    const QModelIndex i = m_model->index(row);
    d.header = roleText(i, TaskListModel::RowTypeRole) == u"header";
    d.section = roleText(i, TaskListModel::SectionRole);
    d.sectionLabel = roleText(i, TaskListModel::SectionLabelRole);
    d.sectionCount = i.data(TaskListModel::SectionCountRole).toInt();
    d.sectionRange = roleText(i, TaskListModel::SectionRangeRole);
    d.collapsed = i.data(TaskListModel::CollapsedRole).toBool();
    d.key = roleText(i, TaskListModel::KeyRole);
    d.text = roleText(i, TaskListModel::TextRole);
    d.html = roleText(i, TaskListModel::HtmlRole);
    d.status = roleText(i, TaskListModel::StatusRole);
    d.path = roleText(i, TaskListModel::PathRole);
    d.line = i.data(TaskListModel::LineRole).toInt();
    d.pageTitle = roleText(i, TaskListModel::PageTitleRole);
    d.folder = roleText(i, TaskListModel::FolderRole);
    d.isJournal = i.data(TaskListModel::IsJournalRole).toBool();
    d.dueLabel = roleText(i, TaskListModel::DueLabelRole);
    d.overdue = i.data(TaskListModel::OverdueRole).toBool();
    d.scheduledLabel = roleText(i, TaskListModel::ScheduledLabelRole);
    d.startLabel = roleText(i, TaskListModel::StartLabelRole);
    d.recurrenceLabel = roleText(i, TaskListModel::RecurrenceLabelRole);
    d.reminderLabel = roleText(i, TaskListModel::ReminderLabelRole);
    d.reminderAlarm = i.data(TaskListModel::ReminderAlarmRole).toBool();
    d.priorityName = roleText(i, TaskListModel::PriorityNameRole);
    d.due = roleText(i, TaskListModel::DueRole);
    d.scheduled = roleText(i, TaskListModel::ScheduledRole);
    d.start = roleText(i, TaskListModel::StartRole);
    d.recurrence = roleText(i, TaskListModel::RecurrenceRole);
    d.reminderSpec = roleText(i, TaskListModel::ReminderSpecRole);
    d.blocked = i.data(TaskListModel::BlockedRole).toBool();
    d.blockedBy = roleText(i, TaskListModel::BlockedByRole);
    d.blockingCount = i.data(TaskListModel::BlockingCountRole).toInt();
    d.dependencyProblem = roleText(i, TaskListModel::DependencyProblemRole);
    d.progress = roleText(i, TaskListModel::ProgressRole);
    d.timeLabel = roleText(i, TaskListModel::TimeLabelRole);
    d.clockRunning = i.data(TaskListModel::ClockRunningRole).toBool();
    d.depth = i.data(TaskListModel::DepthRole).toInt();
    d.subtaskCount = i.data(TaskListModel::SubtaskCountRole).toInt();
    d.folded = i.data(TaskListModel::FoldedRole).toBool();
    return d;
}

at::AnyElement TasksView::render(at::Window &window, at::Context<TasksView> &cx)
{
    m_parts.clear();
    m_narrow = window.viewportSize().width < m_look.narrowWidth;
    if (!m_focus)
        m_focus = cx.newFocusHandle();
    return keyedList(this, cx.entityId(), m_focus, m_rows, u"tasks", u"Tasks").bg(m_look.background);
}

at::AnyElement TasksView::renderRow(std::size_t row)
{
    const RowData d = rowData(int(row));
    if (m_look.newLook)
        return d.header ? newHeaderRow(int(row), d) : newTaskRow(int(row), d);
    return d.header ? headerRow(int(row), d) : taskRow(int(row), d);
}

// A section's header: its label and count (TasksView.qml's sectionHeader); a click folds it.
at::AnyElement TasksView::headerRow(int row, const RowData &d)
{
    const TasksView *self = this;
    const QString section = d.section;
    const QString label = d.sectionLabel + u"  "_s + QString::number(d.sectionCount);
    return at::div()
            .id(at::ElementId::number(qHash(u"header:"_s + d.section)))
            .relative()
            .flexRow()
            .itemsCenter()
            .gap(6)
            .px(m_look.sideMargin)
            .pt(14)
            .pb(4)
            .textSize(m_look.smallSize)
            .fontSemibold()
            .textColor(m_look.header)
            .cursorPointer()
            .role(at::Role::Heading)
            .ariaLevel(2)
            .ariaLabel(u16View(label))
            .expanded(!d.collapsed)
            .onClick([self, section](const at::ClickEvent &, at::Window &, at::App &) {
                self->act(u"toggleSection"_s, {{u"section"_s, section}});
            })
            .child(editor::atr::iconElement(d.collapsed ? u"chevron-right"_s : u"chevron-down"_s, 14, m_look.header))
            .child(at::text(u16View(label)))
            .child(tracker(row, Part::Row));
}

// A task: its box, its text and chips under it, indented by its depth; a click opens it, a
// right-click its menu.
at::AnyElement TasksView::taskRow(int row, const RowData &d)
{
    TasksView *self = this;
    const QVariantMap args = taskArgs(d);
    const bool current = row == m_current;
    at::Div column = at::div().flex1().minW(0).flexCol().gap(4).child(taskText(row, d)).child(chips(row, d));
    return at::div()
            .id(at::ElementId::number(qHash(d.key)))
            .relative()
            .flexRow()
            .itemsStart()
            .gap(10)
            .pl(m_look.sideMargin + float(d.depth) * m_look.indent)
            .pr(m_look.sideMargin)
            .py(8)
            .bg(current ? m_look.current : at::transparent())
            .hover([look = m_look.hover, current](at::Style &s) {
                if (!current)
                    s.background = at::Background::solid(look);
            })
            .cursorPointer()
            .onClick([id = m_id, row, args](const at::ClickEvent &, at::Window &, at::App &a) {
                a.updateEntity<TasksView>(id, [&](TasksView &v, at::Context<TasksView> &c) {
                    v.m_current = row;
                    c.notify();
                    v.act(u"open"_s, {{u"path"_s, args.value(u"path"_s)}, {u"line"_s, args.value(u"line"_s)}});
                });
            })
            .onMouseDown(at::MouseButton::Right,
                         [self, menu = menuArgs(d)](const at::MouseDownEvent &e, at::Window &, at::App &) {
                             self->menuAt(u"menu"_s, menu, e.position);
                         })
            // (A finger's long press: the row's menu, TasksRow's onPressAndHold.)
            .onLongPress([self, menu = menuArgs(d)](at::Point p, at::Window &, at::App &) {
                self->menuAt(u"menu"_s, menu, p);
            })
            .child(taskBox(row, d))
            .child(std::move(column))
            .child(tracker(row, Part::Row));
}

// The task's box (TasksRow's checkbox): filled with a check when it is done, a cross when cancelled.
at::AnyElement TasksView::taskBox(int row, const RowData &d)
{
    const TasksView *self = this;
    const QVariantMap args = taskArgs(d);
    return taskBoxShape(d.status, {m_look.box, m_look.accent, m_look.background})
            .id(u"box")
            .mt((m_look.lineHeight - kTaskBoxSize) / 2)
            .ariaLabel(u16View(d.text))
            .onClick([self, args](const at::ClickEvent &, at::Window &, at::App &) { self->act(u"toggle"_s, args); })
            .onMouseDown(at::MouseButton::Right,
                         [self, menu = menuArgs(d)](const at::MouseDownEvent &e, at::Window &w, at::App &) {
                             self->menuAt(u"statusMenu"_s, menu, e.position);
                             w.stopPropagation();
                         })
            .child(tracker(row, Part::Box));
}

// The task's text: the model's rich text as spans, its links and tags clickable (a #tag filters,
// other links open: "link"), at most four lines.
at::AnyElement TasksView::taskText(int row, const RowData &d)
{
    const TasksView *self = this;
    const markdown::RenderedText rt = markdown::renderedTextFromHtml(d.html.isEmpty() ? d.text.toHtmlEscaped() : d.html);
    at::Text text = at::text(u16View(rt.text)).spans(editor::atr::renderedSpans(rt, m_look.text)).maxLines(4);
    const QString path = d.path;
    for (const editor::atr::RenderedLink &l : editor::atr::renderedLinks(rt)) {
        const QString url = l.href;
        std::move(text).link(
                l.range,
                [self, url, path](const at::ClickEvent &click, at::Window &, at::App &) {
                    // (Ctrl+click on a #tag: its page, TasksRow's tagPageRequested.)
                    const at::Modifiers &m = click.down.modifiers;
                    if ((m.control || m.platform) && url.startsWith(u"tag:"))
                        self->act(u"tagPage"_s, {{u"tag"_s, QUrl::fromPercentEncoding(url.mid(4).toUtf8())}});
                    else
                        self->act(u"link"_s, {{u"url"_s, url}, {u"path"_s, path}});
                },
                [self, url, path](at::Point p, at::Window &, at::App &) {
                    self->menuAt(u"linkMenu"_s, {{u"url"_s, url}, {u"path"_s, path}}, p);
                });
    }
    return at::div()
            .relative()
            .textSize(m_look.textSize)
            .lineHeight(m_look.lineHeight)
            .textColor(d.closed() ? m_look.faint : m_look.text.text)
            .when(d.status == u"cancelled", [](at::Div &&e) { return std::move(e).lineThrough(); })
            .child(std::move(text))
            .child(tracker(row, Part::Text));
}

// The task's chips (TasksRow's Flow): its dates, reminder, recurrence, priority, dependencies,
// progress, time; then where it is written (a subtask's is its task's, shown above).
at::AnyElement TasksView::chips(int row, const RowData &d)
{
    at::Div flow = at::div().flexRow().flexWrap().itemsCenter().gap(4).textSize(m_look.smallSize).fontMedium();
    if (!m_look.uiFamily.empty())
        std::move(flow).fontFamily(m_look.uiFamily);
    std::vector<Chip> all = chipsOf(d);
    if (const QString p = priorityLabel(d.priorityName); !p.isEmpty())
        all.push_back({p, d.priorityName == u"highest" && !d.closed(), u"priority"_s});
    for (const Chip &c : all)
        std::move(flow).child(chip(row, c.text, c.danger, c.kind, d));
    if (!d.closed() && d.due.isEmpty() && d.scheduled.isEmpty())
        std::move(flow).child(addDateChip(row, d));
    if (d.depth == 0)
        std::move(flow).child(at::div()
                                      .h(20)
                                      .flexRow()
                                      .itemsCenter()
                                      .pl(2)
                                      .textColor(m_look.faint)
                                      .whitespaceNowrap()
                                      .overflowHidden()
                                      .child(at::text(u16View(whereLabel(d)))));
    return flow;
}

// A chip (BChip, small); one that shows a token opens its menu on a right-click (PlanningTokenMenu).
at::AnyElement TasksView::chip(int row, const QString &text, bool danger, const QString &kind, const RowData &d)
{
    at::Div pill = at::div()
                           .relative()
                           .h(20)
                           .flexRow()
                           .itemsCenter()
                           .px(7)
                           .roundedFull()
                           .whitespaceNowrap()
                           .bg(danger ? m_look.dangerChip : m_look.chip)
                           .textColor(danger ? m_look.danger : m_look.chipText)
                           .child(at::text(u16View(text)));
    return withChipActions(std::move(pill), row, text, kind, d);
}

// An open task without a date: TasksRow's "Add date" chip (faint), its click the quick date menu
// under it (QuickDateMenu through PlanningTokenMenu.openAddDate).
at::AnyElement TasksView::addDateChip(int row, const RowData &d)
{
    const TasksView *self = this;
    const QString text = QCoreApplication::translate("TasksRow", "Add date");
    return at::div()
            .relative()
            .h(20)
            .flexRow()
            .itemsCenter()
            .px(7)
            .roundedFull()
            .whitespaceNowrap()
            .bg(m_look.chip)
            .textColor(m_look.faint)
            // (The new look: a chip of its size, in the UI font.)
            .when(m_look.newLook,
                  [this](at::Div &&e) {
                      return std::move(e).h(22).px(8).textSize(m_look.chipSize).fontMedium();
                  })
            .when(m_look.newLook && !m_look.uiFamily.empty(),
                  [this](at::Div &&e) { return std::move(e).fontFamily(m_look.uiFamily); })
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(text))
            .child(at::text(u16View(u"+ "_s + text)))
            .child(tracker(row, Part::AddDate))
            .onClick([self, row, args = taskArgs(d)](const at::ClickEvent &, at::Window &, at::App &) {
                const at::Rect b = self->partBounds(row, Part::AddDate).value_or(at::Rect{});
                self->menuAt(u"dateMenu"_s, args, {b.left(), b.bottom()});
            });
}

// ---- The new look (DESIGN.md "Nocny 2", docs/REDESIGN.md "Screens → Tasks") ----------------------

// A section's header: its chevron (after its words on touch), its label, its count and the days it
// covers in meta at its end; Overdue's all crimson (the first section: the model's order). A click
// folds it.
at::AnyElement TasksView::newHeaderRow(int row, const RowData &d)
{
    const TasksView *self = this;
    const QString section = d.section;
    const bool overdue = section == u"overdue";
    const at::Color meta = overdue ? m_look.danger : m_look.faint;
    at::AnyElement chevron =
            editor::atr::iconElement(d.collapsed ? u"chevron-right"_s : u"chevron-down"_s, 14, meta);
    return withUiFont(at::div())
            .id(at::ElementId::number(qHash(u"header:"_s + d.section)))
            .relative()
            .flexRow()
            .itemsCenter()
            .gap(8)
            .h(34)
            .mt(8)
            .px(headerInset())
            .textSize(m_look.headerSize)
            .fontMedium()
            .textColor(overdue ? m_look.danger : m_look.header)
            .cursorPointer()
            .role(at::Role::Heading)
            .ariaLevel(2)
            .ariaLabel(u16View(headerName(d)))
            .expanded(!d.collapsed)
            .onClick([self, section](const at::ClickEvent &, at::Window &, at::App &) {
                self->act(u"toggleSection"_s, {{u"section"_s, section}});
            })
            .when(!m_look.touch, [&chevron](at::Div &&e) { return std::move(e).child(std::move(chevron)); })
            .child(at::text(u16View(d.sectionLabel)))
            .child(metaText(QString::number(d.sectionCount), meta))
            .when(m_look.touch, [&chevron](at::Div &&e) { return std::move(e).child(std::move(chevron)); })
            .when(!d.sectionRange.isEmpty(),
                  [&](at::Div &&e) { return std::move(e).child(metaText(d.sectionRange, meta).mlAuto()); })
            .child(tracker(row, Part::Row));
}

// A header's name for screen readers: its label, count and days.
QString TasksView::headerName(const RowData &d)
{
    const QString name = d.sectionLabel + u"  "_s + QString::number(d.sectionCount);
    return d.sectionRange.isEmpty() ? name : name + u", "_s + d.sectionRange;
}

// A header's inset: the rows' margin, on touch level with the box in its target.
float TasksView::headerInset() const
{
    return m_look.sideMargin + (m_look.touch ? (m_look.boxTarget - m_look.boxSize) / 2 : 0);
}

// `e` in the UI's family (the look's, when it gives one).
at::Div TasksView::withUiFont(at::Div e) const
{
    if (!m_look.uiFamily.empty())
        std::move(e).fontFamily(m_look.uiFamily);
    return e;
}

// Numbers and days in meta (DESIGN.md: the mono face, regular).
at::Div TasksView::metaText(const QString &text, at::Color color) const
{
    return at::div()
            .textSize(m_look.metaSize)
            .fontWeight(at::FontWeight::Normal)
            .textColor(color)
            .whitespaceNowrap()
            .when(!m_look.metaFamily.empty(), [this](at::Div &&e) { return std::move(e).fontFamily(m_look.metaFamily); })
            .child(at::text(u16View(text)));
}

// A task: its row moved aside by a finger (its actions under it, on touch), its content; a click
// opens it (one ending a swipe, or closing revealed actions, does not), a right-click or a long
// press its menu.
at::AnyElement TasksView::newTaskRow(int row, const RowData &d)
{
    const TasksView *self = this;
    const at::EntityId id = m_id;
    const QVariantMap args = taskArgs(d);
    at::Div outer = at::div()
                            .id(at::ElementId::number(qHash(d.key)))
                            .relative()
                            .flexCol()
                            .cursorPointer()
                            .onClick([id, row, args](const at::ClickEvent &click, at::Window &, at::App &a) {
                                a.updateEntity<TasksView>(id, [&](TasksView &v, at::Context<TasksView> &c) {
                                    c.notify();
                                    if (v.swipeTakesClick(click, a.platform().touchSlop()))
                                        return;
                                    v.m_current = row;
                                    v.act(u"open"_s, {{u"path"_s, args.value(u"path"_s)}, {u"line"_s, args.value(u"line"_s)}});
                                });
                            })
                            .onMouseDown(at::MouseButton::Right,
                                         [self, menu = menuArgs(d)](const at::MouseDownEvent &e, at::Window &, at::App &) {
                                             self->menuAt(u"menu"_s, menu, e.position);
                                         })
                            .onLongPress([self, menu = menuArgs(d)](at::Point p, at::Window &, at::App &) {
                                self->menuAt(u"menu"_s, menu, p);
                            });
    if (m_look.touch)
        outer = withRowSwipe(std::move(outer), row, d);
    return std::move(outer).child(newRowContent(row, d)).child(tracker(row, Part::Row));
}

// A row a finger moves aside (new look on touch): its press, moves and release, its actions under it
// while it is moved.
at::Div TasksView::withRowSwipe(at::Div outer, int row, const RowData &d)
{
    const at::EntityId id = m_id;
    return std::move(outer)
            .overflowHidden()
            .onMouseDown(at::MouseButton::Left,
                         [id, row](const at::MouseDownEvent &e, at::Window &, at::App &a) {
                             a.updateEntity<TasksView>(id, [&](TasksView &v, at::Context<TasksView> &) {
                                 v.swipePressed(row, e);
                             });
                         })
            .onMouseMove([id](const at::MouseMoveEvent &e, at::Window &, at::App &a) {
                a.updateEntity<TasksView>(id, [&](TasksView &v, at::Context<TasksView> &c) {
                    if (v.swipeMoved(e))
                        c.notify();
                });
            })
            .onMouseUp(at::MouseButton::Left,
                       [id](const at::MouseUpEvent &, at::Window &, at::App &a) {
                           a.updateEntity<TasksView>(id, [&](TasksView &v, at::Context<TasksView> &c) {
                               v.swipeLifted();
                               c.notify();
                           });
                       })
            .when(swipeOffset(row) < 0, [&](at::Div &&e) { return std::move(e).child(swipeActions(row, d)); });
}

// A task's content: its box, then its text and its chips in one flow — the chips on the text's line
// while they fit, the text wrapping first, a chip never cut (it moves to the next line whole) —, and
// where it is written: at the row's end, or on a narrow view after the chips.
at::Div TasksView::newRowContent(int row, const RowData &d)
{
    const bool current = row == m_current;
    const float offset = swipeOffset(row);
    const bool where = d.depth == 0;
    return at::div()
            .relative()
            .flexRow()
            .itemsStart()
            .gap(12)
            .ml(offset)
            .mr(-offset)
            .pl(m_look.sideMargin + float(d.depth) * m_look.indent)
            .pr(m_look.sideMargin)
            .py(8)
            .rounded(offset < 0 ? m_look.actionRadius : m_look.rowRadius)
            .bg(current ? m_look.current : offset < 0 ? m_look.swiped : at::transparent())
            .hover([look = m_look.hover, still = current || offset < 0](at::Style &s) {
                if (!still)
                    s.background = at::Background::solid(look);
            })
            .child(newTaskBox(row, d))
            .child(newFlow(row, d))
            .when(where && !m_narrow, [&](at::Div &&e) { return std::move(e).child(whereElement(row, d)); });
}

// The text and its chips in one wrapping flow (the text in the look's family: the editor's), and
// "Add date" on an open task without a date; on a narrow view where it is written after them.
at::Div TasksView::newFlow(int row, const RowData &d)
{
    at::Div flow = at::div().flex1().minW(0).flexRow().flexWrap().itemsCenter().gapX(6).gapY(4);
    if (!m_look.textFamily.empty())
        std::move(flow).fontFamily(m_look.textFamily);
    std::move(flow).child(taskText(row, d));
    std::vector<Chip> all = chipsOf(d);
    if (const QString p = priorityLabel(d.priorityName); !p.isEmpty())
        all.push_back({p, false, u"priority"_s});
    for (const Chip &c : all)
        std::move(flow).child(newChip(row, c.text, c.danger, c.kind, d));
    if (!d.closed() && d.due.isEmpty() && d.scheduled.isEmpty())
        std::move(flow).child(addDateChip(row, d));
    if (d.depth == 0 && m_narrow)
        std::move(flow).child(whereElement(row, d));
    return flow;
}

// The task's box: 17 px (DESIGN.md), crimson while it is overdue; on touch inside a 44-px target.
at::AnyElement TasksView::newTaskBox(int row, const RowData &d)
{
    const QVariantMap args = taskArgs(d);
    const bool overdue = d.overdue && !d.closed();
    at::Div box = taskBoxShape(d.status, {overdue ? m_look.danger : m_look.box, m_look.accent, m_look.background})
                          .size(m_look.boxSize);
    at::Div target = m_look.touch ? at::div()
                                            .flexShrink0()
                                            .size(m_look.boxTarget)
                                            .mt(-(m_look.boxTarget - m_look.lineHeight) / 2)
                                            .mb(-(m_look.boxTarget - m_look.lineHeight) / 2)
                                            .flexRow()
                                            .itemsCenter()
                                            .justifyCenter()
                                            .cursorPointer()
                                            .child(std::move(box))
                                  : std::move(box).mt((m_look.lineHeight - m_look.boxSize) / 2);
    return std::move(target)
            .id(u"box")
            .ariaLabel(u16View(d.text))
            .onClick([id = m_id, args](const at::ClickEvent &click, at::Window &w, at::App &a) {
                w.stopPropagation();
                a.updateEntity<TasksView>(id, [&](TasksView &v, at::Context<TasksView> &c) {
                    c.notify();
                    if (!v.swipeTakesClick(click, a.platform().touchSlop()))
                        v.act(u"toggle"_s, args);
                });
            })
            .onMouseDown(at::MouseButton::Right,
                         [self = this, menu = menuArgs(d)](const at::MouseDownEvent &e, at::Window &w, at::App &) {
                             self->menuAt(u"statusMenu"_s, menu, e.position);
                             w.stopPropagation();
                         })
            .child(tracker(row, Part::Box));
}

// A chip of the new look: a capsule with its icon — the due date's neutral (crimson when overdue), a
// reminder's amber, the priority's ink (never red) —; one that shows a token opens its menu on a
// right-click or a long press, the subtasks' folds them.
at::AnyElement TasksView::newChip(int row, const QString &text, bool danger, const QString &kind, const RowData &d)
{
    const ChipColors colours = chipColors(kind, danger);
    const at::Color ink = colours.text;
    const QString icon = chipIcon(kind, d);
    at::Div pill = withUiFont(at::div())
                           .relative()
                           .h(22)
                           .flexRow()
                           .itemsCenter()
                           .gap(4)
                           .pl(icon.isEmpty() ? 8 : 6)
                           .pr(8)
                           .roundedFull()
                           .whitespaceNowrap()
                           .flexShrink0()
                           .textSize(m_look.chipSize)
                           .fontWeight(kind == u"priority" ? at::FontWeight::SemiBold : at::FontWeight::Medium)
                           .bg(colours.background)
                           .textColor(ink)
                           .when(!icon.isEmpty(),
                                 [&](at::Div &&e) { return std::move(e).child(editor::atr::iconElement(icon, 13, ink)); })
                           .child(at::text(u16View(text)));
    return withChipActions(std::move(pill), row, text, kind, d);
}

// A chip's colours in the new look: crimson when it warns (overdue, a wait), a reminder's amber, the
// priority's ink, the others neutral.
ChipColors TasksView::chipColors(const QString &kind, bool danger) const
{
    if (danger)
        return {m_look.dangerChip, m_look.danger};
    if (kind == u"reminder")
        return {m_look.reminderChip, m_look.reminder};
    return {m_look.chip, kind == u"priority" ? m_look.ink : m_look.chipText};
}

// A chip's clicks (both looks): one that shows a token opens its menu on a right-click or a long
// press, the subtasks' folds them; the others none.
at::AnyElement TasksView::withChipActions(at::Div pill, int row, const QString &text, const QString &kind,
                                          const RowData &d)
{
    if (kind.isEmpty())
        return pill;
    const TasksView *self = this;
    if (kind == u"fold")
        return std::move(pill)
                .cursorPointer()
                .role(at::Role::Button)
                .expanded(!d.folded)
                .ariaLabel(u16View(text))
                .onClick([self, key = d.key](const at::ClickEvent &, at::Window &, at::App &) {
                    self->act(u"fold"_s, {{u"key"_s, key}});
                });
    QVariantMap args = taskArgs(d);
    args.insert({{u"kind"_s, kind},
                 {u"value"_s, tokenValue(d, kind)},
                 {u"alarm"_s, d.reminderAlarm},
                 {u"rule"_s, d.recurrence},
                 {u"priority"_s, d.priorityName}});
    return std::move(pill)
            .child(tracker(row, Part::Chip))
            .onMouseDown(at::MouseButton::Right,
                         [self, args](const at::MouseDownEvent &e, at::Window &w, at::App &) {
                             self->menuAt(u"tokenMenu"_s, args, e.position);
                             w.stopPropagation();
                         })
            .onLongPress([self, args](at::Point p, at::Window &, at::App &) { self->menuAt(u"tokenMenu"_s, args, p); });
}

// Where the task is written, in meta: its page's icon (a day's calendar) and name, at the row's end
// on a wide view (right-aligned in its column), after the chips on a narrow one.
at::AnyElement TasksView::whereElement(int row, const RowData &d)
{
    at::Div where = withUiFont(at::div())
                            .relative()
                            .h(22)
                            .flexRow()
                            .itemsCenter()
                            .gap(6)
                            .textSize(m_look.chipSize)
                            .textColor(m_look.faint)
                            .whitespaceNowrap()
                            .overflowHidden()
                            .child(editor::atr::iconElement(d.isJournal ? u"calendar-days"_s : u"file-text"_s, 13, m_look.faint))
                            .child(at::text(u16View(whereLabel(d))).maxLines(1))
                            .child(tracker(row, Part::Where));
    if (m_narrow)
        return where;
    return std::move(where).flexShrink0().w(m_look.whereWidth).justifyEnd().mt((m_look.lineHeight - 22) / 2);
}

// A swiped row's actions at its end (DESIGN.md: crimson only for Delete): "Tomorrow" moves its date
// to tomorrow, "Delete" deletes it (TasksView.qml, each with "Undo").
at::AnyElement TasksView::swipeActions(int row, const RowData &d)
{
    QVariantMap tomorrow = taskArgs(d);
    tomorrow.insert(tomorrowArgs(d));
    return at::div()
            .absolute()
            .top(4)
            .bottom(4)
            .right(kSwipeGap)
            .flexRow()
            .gap(kSwipeGap)
            .child(swipeAction(row, Part::Tomorrow, QCoreApplication::translate("TasksView", "Tomorrow"), tomorrow))
            .child(swipeAction(row, Part::Delete, QCoreApplication::translate("TasksView", "Delete"), taskArgs(d)));
}

// One of them: "Tomorrow" on Layer 3 in ink with a calendar, "Delete" crimson with a bin.
at::AnyElement TasksView::swipeAction(int row, Part part, const QString &word, const QVariantMap &args)
{
    const bool danger = part == Part::Delete;
    const at::Color ink = danger ? m_look.onDanger : m_look.ink;
    const QString action = danger ? u"delete"_s : u"tomorrow"_s;
    return withUiFont(at::div())
            .relative()
            .w(m_look.actionWidth)
            .flexCol()
            .itemsCenter()
            .justifyCenter()
            .gap(4)
            .rounded(m_look.actionRadius)
            .bg(danger ? m_look.dangerFill : m_look.chip)
            .textColor(ink)
            .textSize(m_look.headerSize)
            .fontSemibold()
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(word))
            .onClick([id = m_id, action, args](const at::ClickEvent &, at::Window &w, at::App &a) {
                w.stopPropagation();
                a.updateEntity<TasksView>(id, [&](TasksView &v, at::Context<TasksView> &c) {
                    v.m_swipedRow = -1;
                    v.m_swipe = {};
                    c.notify();
                    v.act(action, args);
                });
            })
            .child(editor::atr::iconElement(danger ? u"trash-2"_s : u"calendar"_s, 20, ink))
            .child(at::text(u16View(word)))
            .child(tracker(row, part));
}

float TasksView::swipeOffset(int row) const
{
    const float base = row == m_swipedRow ? -swipeWidth() : 0.0f;
    if (row != m_swipe.row)
        return base;
    return std::clamp(base + m_swipe.dx, -swipeWidth(), 0.0f);
}

// A finger's press on a row (a mouse never swipes).
void TasksView::swipePressed(int row, const at::MouseDownEvent &e)
{
    m_swipe = e.pointer == at::PointerKind::Mouse ? Swipe{} : Swipe{row, e.position.x, 0};
}

// The finger moved: the row follows it across (true: it moved).
bool TasksView::swipeMoved(const at::MouseMoveEvent &e)
{
    if (m_swipe.row < 0)
        return false;
    m_swipe.dx = e.position.x - m_swipe.startX;
    return true;
}

// The finger lifted: past half the actions' width the row stays aside with its actions revealed,
// else it goes back (a finger that did not move leaves it as it was: a tap on an action).
void TasksView::swipeLifted()
{
    if (m_swipe.row >= 0 && m_swipe.dx != 0)
        m_swipedRow = swipeOffset(m_swipe.row) < -swipeWidth() / 2 ? m_swipe.row : -1;
    m_swipe = {};
}

// A click that ends a finger's swipe does nothing more, nor one that closes revealed actions (a tap
// anywhere on the list's rows does).
bool TasksView::swipeTakesClick(const at::ClickEvent &click, float slop)
{
    if (HorizontalSwipe::isSwipe(click, slop))
        return true;
    if (m_swipedRow < 0)
        return false;
    m_swipedRow = -1;
    return true;
}

QVariantMap TasksView::taskArgs(const RowData &d) const
{
    return {{u"path"_s, d.path}, {u"line"_s, d.line}, {u"text"_s, d.text}, {u"status"_s, d.status}};
}

// A task's menus: its key and its clock's state besides taskArgs().
QVariantMap TasksView::menuArgs(const RowData &d) const
{
    QVariantMap args = taskArgs(d);
    args.insert(u"key"_s, d.key);
    args.insert(u"clockRunning"_s, d.clockRunning);
    return args;
}

void TasksView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

void TasksView::menuAt(const QString &action, QVariantMap args, at::Point at) const
{
    act(action, withPointer(std::move(args), at));
}

TasksView::Part TasksView::partNamed(const QString &name)
{
    return partByName(
            name,
            {{u"box"_s, Part::Box},
             {u"text"_s, Part::Text},
             {u"chip"_s, Part::Chip},
             {u"addDate"_s, Part::AddDate},
             {u"where"_s, Part::Where},
             {u"tomorrow"_s, Part::Tomorrow},
             {u"delete"_s, Part::Delete}},
            Part::Row);
}

namespace {

constexpr ColorField<TasksLook> kColors[] = {
        {"background", &TasksLook::background}, {"hover", &TasksLook::hover},
        {"current", &TasksLook::current},       {"header", &TasksLook::header},
        {"faint", &TasksLook::faint},           {"box", &TasksLook::box},
        {"accent", &TasksLook::accent},         {"danger", &TasksLook::danger},
        {"chip", &TasksLook::chip},             {"chipText", &TasksLook::chipText},
        {"dangerChip", &TasksLook::dangerChip}, {"ink", &TasksLook::ink},
        {"reminder", &TasksLook::reminder},     {"reminderChip", &TasksLook::reminderChip},
        {"dangerFill", &TasksLook::dangerFill}, {"onDanger", &TasksLook::onDanger},
        {"swiped", &TasksLook::swiped}};
constexpr SizeField<TasksLook> kSizes[] = {{"textSize", &TasksLook::textSize},
                                           {"lineHeight", &TasksLook::lineHeight},
                                           {"smallSize", &TasksLook::smallSize},
                                           {"sideMargin", &TasksLook::sideMargin},
                                           {"indent", &TasksLook::indent},
                                           {"chipSize", &TasksLook::chipSize},
                                           {"metaSize", &TasksLook::metaSize},
                                           {"headerSize", &TasksLook::headerSize},
                                           {"boxSize", &TasksLook::boxSize},
                                           {"boxTarget", &TasksLook::boxTarget},
                                           {"rowRadius", &TasksLook::rowRadius},
                                           {"actionRadius", &TasksLook::actionRadius},
                                           {"actionWidth", &TasksLook::actionWidth},
                                           {"whereWidth", &TasksLook::whereWidth},
                                           {"narrowWidth", &TasksLook::narrowWidth}};
constexpr FlagField<TasksLook> kFlags[] = {{"newLook", &TasksLook::newLook}, {"touch", &TasksLook::touch}};
constexpr TextField<TasksLook> kTexts[] = {{"textFamily", &TasksLook::textFamily},
                                           {"metaFamily", &TasksLook::metaFamily}};

} // namespace

TasksLook TasksLook::fromMap(const QVariantMap &look)
{
    TasksLook t = withFieldsFrom(lookFrom(look, kColors, kSizes, kFlags), look, kTexts,
                                 [](const QVariant &v) { return v.toString().toStdU16String(); });
    t.text.text = colorAt(look, u"text"_s, t.text.text);
    t.text.muted = colorAt(look, u"muted"_s, t.text.muted);
    t.text.link = colorAt(look, u"link"_s, t.text.link);
    return t;
}

void TasksView::moveCurrent(int step, at::Context<TasksView> &cx)
{
    const int from = m_current < 0 && step > 0 ? 0 : m_current + step;
    const int r = from < 0 ? -1 : taskFrom(from, step);
    if (r < 0)
        return;
    m_current = r;
    revealRow(r, cx);
}

// The task at `row` or the first after it, else the last before it (−1: none, or `row` was none).
int TasksView::nearestTask(int row) const
{
    const int after = taskFrom(row, 1);
    return after >= 0 ? after : taskFrom(row - 1, -1);
}

// The first task from `row` on in `step`'s direction (rows past the end: from the last); −1: none.
int TasksView::taskFrom(int row, int step) const
{
    const int count = m_model ? m_model->rowCount() : 0;
    for (int r = std::min(row, count - 1); r >= 0 && r < count; r += step)
        if (!rowData(r).header)
            return r;
    return -1;
}

void TasksView::revealRow(int row, at::Context<TasksView> &cx)
{
    if (m_rows.reveal(row))
        cx.notify();
}

// ↑ / ↓ through the tasks, Space toggles the current one, Enter opens it.
bool TasksView::keyDown(const at::KeyDownEvent &e, at::Window &, at::Context<TasksView> &cx)
{
    const at::Keystroke &k = e.keystroke;
    if (k.modifiers.any())
        return false;
    if (k.key == u"down" || k.key == u"up") {
        moveCurrent(k.key == u"down" ? 1 : -1, cx);
        return true;
    }
    if (m_current < 0 || (k.key != u"space" && k.key != u"enter"))
        return false;
    const RowData d = rowData(m_current);
    if (k.key == u"space")
        act(u"toggle"_s, taskArgs(d));
    else
        act(u"open"_s, {{u"path"_s, d.path}, {u"line"_s, d.line}});
    return true;
}

} // namespace brulion::views::atr
