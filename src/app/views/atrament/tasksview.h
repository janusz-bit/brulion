// TasksView — the Tasks view's list drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)",
// Tasks, step 1): the rows of a TaskListModel (src/app/planning/tasklistmodel.h) — its sections'
// headers and its tasks — in a measured list, in place of TasksView.qml's ListView of TasksRow
// delegates. A header shows its section and count and folds it; a task its box (its status: a click
// toggles it, a right-click opens its status menu), its text (the model's rich text as rendered
// spans: links and tags clickable, a link's menu, at most four lines), its chips (the due date — an
// overdue one in red —, scheduled, start, the next reminder, the recurrence, the priority, "Waits for",
// the subtasks' fold and progress, the clocked time) and where it is written. A subtask is indented
// by its depth.
//
// The view does nothing itself: what a row asks goes to `onAction(action, args)`, which TasksView.qml
// answers with the functions its delegates call today (toggle with its undo toast, the menus, opening
// a page):
//
//   "toggle"        {path, line, text, status}          the box clicked, Space
//   "open"          {path, line}                        the row clicked, Enter
//   "toggleSection" {section}                           a header clicked
//   "fold"          {key}                               the subtasks' chip clicked
//   "link"          {url, path}                         a link or a #tag of the text clicked
//   "linkMenu"      {url, path, x, y}                   a right-click on one
//   "statusMenu"    {key, path, line, text, status, clockRunning, x, y}  a right-click on the box
//   "menu"          {key, path, line, text, status, clockRunning, x, y}  a right-click on the row
//   "tokenMenu"     {kind, value, alarm, rule, priority, path, line, text, status, x, y}
//                                                       a right-click on a date, reminder,
//                                                       recurrence or priority chip
//
// (x, y: window px.) Keys while it has the focus: ↑ / ↓ move through the tasks (headers skipped),
// Space toggles the current one, Enter opens it. For screen readers the list's rows are its items: a
// header a heading, a task's box a checkbox named by the task's text.
#pragma once

#include "modelrows.h"
#include "partrecorder.h"
#include "renderedspans.h"
#include "ui/atrament.h"

#include <QHash>
#include <QMetaObject>
#include <QPointer>
#include <QString>
#include <QVariantMap>

#include <functional>
#include <optional>
#include <string>
#include <vector>

namespace brulion::planning {
class TaskListModel;
}

namespace brulion::views::atr {

struct ChipColors; // lookmap.h

// TasksView.qml's look (Theme): the text's palette and fonts, the rows' and chips' colours.
struct TasksLook {
    editor::atr::PagePalette text;
    atrament::Color background = atrament::rgb(0xffffff);
    atrament::Color hover = atrament::rgba(0x8c959f1a);    // Theme.bgHover
    atrament::Color current = atrament::rgba(0x3b5bdb1f);  // the current row (Theme.selection)
    atrament::Color header = atrament::rgb(0x6e7781);      // a section's label (Theme.fgMuted)
    atrament::Color faint = atrament::rgb(0x8c959f);       // where it is written (Theme.fgFaint)
    atrament::Color box = atrament::rgb(0x8c959f);         // an open task's box (Theme.borderStrong)
    atrament::Color accent = atrament::rgb(0x3b5bdb);      // a done task's box (Theme.accent)
    atrament::Color danger = atrament::rgb(0xc92a2a);      // overdue (Theme.dangerText)
    atrament::Color chip = atrament::rgba(0x8c959f1f);     // a chip's background
    atrament::Color chipText = atrament::rgb(0x57606a);
    atrament::Color dangerChip = atrament::rgba(0xc92a2a1f);
    float textSize = 14;
    float lineHeight = 20;
    float smallSize = 11;
    float sideMargin = 16;
    float indent = 22; // per level of a subtask
    std::u16string uiFamily;

    // The new look (Theme.newLook; DESIGN.md "Nocny 2", docs/REDESIGN.md "Screens → Tasks"): its
    // layout and the fields below. Off, none of them is read: the rows stay as they were.
    bool newLook = false;
    bool touch = false;                               // Theme.touchUi: the box's target, the swipe
    atrament::Color ink = atrament::rgb(0x1f2430);    // the priority's chip, "Tomorrow" (Theme.fg)
    atrament::Color reminder = atrament::rgb(0x8a5900);         // a reminder's chip (Theme.chipReminderFg)
    atrament::Color reminderChip = atrament::rgba(0xf2b33d38);  // (Theme.chipReminderBg)
    atrament::Color dangerFill = atrament::rgb(0xc01f43);       // "Delete" (Theme.danger)
    atrament::Color onDanger = atrament::rgb(0xffffff);         // its word (Theme.dangerFg)
    atrament::Color swiped = atrament::rgb(0xf3f5f7);           // a row moved aside (Theme.bgElevated)
    float chipSize = 12;     // a chip's words (Theme.textSm)
    float metaSize = 11;     // a header's count and days (Theme.textXs)
    float headerSize = 12;   // a header's label (Theme.textSm)
    float boxSize = 17;      // the box drawn
    float boxTarget = 44;    // its target on touch (Theme.touchTarget's minimum)
    float rowRadius = 7;     // a row's corners (Theme.radiusSm)
    float actionRadius = 14; // a swiped row's actions (Theme.radiusLg)
    float actionWidth = 64;  // each of them
    float whereWidth = 190;  // where it is written, at the row's end (desktop)
    float narrowWidth = 600; // under it: where it is written follows the chips (Theme.compactBreakpoint)
    std::u16string textFamily; // the task's text (Theme.fontEditor)
    std::u16string metaFamily; // counts and days (Theme.fontMono)

    // From AtramentView.viewLook: its fields by name (colours as QColor or names, sizes, uiFamily;
    // text, muted and link: the text's palette); what a map lacks keeps its default.
    static TasksLook fromMap(const QVariantMap &look);
};

class TasksView {
public:
    using Look = TasksLook;
    // The parts of a row the last frame drew (partBounds(); Chip: its chips that show a token, in
    // their order).
    // (Tomorrow, Delete: a swiped row's actions, new look on touch.)
    enum class Part { Row, Box, Text, Chip, AddDate, Where, Tomorrow, Delete };

    TasksView(atrament::Context<TasksView> &cx, planning::TaskListModel *model);
    ~TasksView();
    TasksView(const TasksView &) = delete;
    TasksView &operator=(const TasksView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<TasksView> &cx);

    void setLook(TasksLook look, atrament::Context<TasksView> &cx);
    const TasksLook &look() const { return m_look; }

    // What a row asks (above).
    std::function<void(const QString &action, const QVariantMap &args)> onAction;

    // A part by its name ("box", "text", "chip", "addDate"; anything else: the row).
    static Part partNamed(const QString &name);
    // Where the last frame drew a part of `row` (window px); nothing when it drew no such part.
    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }
    // The rows the last frame drew.
    int drawnRows() const { return m_parts.rows(); }
    // The task ↑ / ↓ / a click made current (−1: none).
    int currentRow() const { return m_current; }
    // Moves the current task by `step` tasks (headers skipped), shown in the view.
    void moveCurrent(int step, atrament::Context<TasksView> &cx);
    atrament::FocusHandle focusHandle() const { return m_focus; }
    // The next frame shows `row` (the least scroll that does).
    void revealRow(int row, atrament::Context<TasksView> &cx);
    int nearestTask(int row) const;
    int taskFrom(int row, int step) const;

    // The row whose actions a swipe left revealed (−1: none; new look on touch).
    int swipedRow() const { return m_swipedRow; }

    // A row as the model's roles give it.
    struct RowData {
        bool header = false;
        QString section, sectionLabel, sectionRange;
        int sectionCount = 0;
        bool collapsed = false;
        QString key, text, html, status, path, pageTitle, folder;
        int line = 0;
        bool isJournal = false;
        QString dueLabel, scheduledLabel, startLabel, recurrenceLabel, reminderLabel, priorityName;
        QString due, scheduled, start, recurrence, reminderSpec; // the tokens' values (their menus)
        bool overdue = false, reminderAlarm = false;
        bool blocked = false;
        QString blockedBy, progress, timeLabel;
        int blockingCount = 0;     // the open tasks waiting for it
        QString dependencyProblem; // "missing", "cycle" or ""
        bool clockRunning = false;
        int depth = 0, subtaskCount = 0;
        bool folded = false;
        bool closed() const { return status == u"done" || status == u"cancelled"; }
    };
    RowData rowData(int row) const;
    // The new look: a chip's icon by the token it shows ("" for none); what a swiped row's
    // "Tomorrow" moves ({field, time}).
    static QString chipIcon(const QString &kind, const RowData &d);
    static QVariantMap tomorrowArgs(const RowData &d);

private:
    template<class V>
    friend atrament::Div keyedList(V *, atrament::EntityId, const atrament::FocusHandle &, ModelRows &,
                                   std::u16string_view, std::u16string_view);
    atrament::AnyElement renderRow(std::size_t row);
    atrament::AnyElement headerRow(int row, const RowData &d);
    atrament::AnyElement taskRow(int row, const RowData &d);
    atrament::AnyElement taskBox(int row, const RowData &d);
    atrament::AnyElement taskText(int row, const RowData &d);
    atrament::AnyElement chips(int row, const RowData &d);
    atrament::AnyElement chip(int row, const QString &text, bool danger, const QString &kind, const RowData &d);
    atrament::AnyElement tracker(int row, Part part) { return m_parts.tracker(row, part, part == Part::Row); }
    // The new look (TasksLook::newLook): its header, its task row and content, its box, its chips,
    // where it is written; a finger's swipe on a row and the actions it reveals.
    atrament::AnyElement newHeaderRow(int row, const RowData &d);
    atrament::Div metaText(const QString &text, atrament::Color color) const;
    static QString headerName(const RowData &d);
    float headerInset() const;
    atrament::Div withUiFont(atrament::Div e) const;
    atrament::AnyElement newTaskRow(int row, const RowData &d);
    atrament::Div withRowSwipe(atrament::Div outer, int row, const RowData &d);
    atrament::Div newRowContent(int row, const RowData &d);
    atrament::Div newFlow(int row, const RowData &d);
    atrament::AnyElement newTaskBox(int row, const RowData &d);
    atrament::AnyElement newChip(int row, const QString &text, bool danger, const QString &kind, const RowData &d);
    ChipColors chipColors(const QString &kind, bool danger) const;
    atrament::AnyElement withChipActions(atrament::Div pill, int row, const QString &text, const QString &kind,
                                         const RowData &d);
    atrament::AnyElement whereElement(int row, const RowData &d);
    atrament::AnyElement swipeActions(int row, const RowData &d);
    atrament::AnyElement swipeAction(int row, Part part, const QString &word, const QVariantMap &args);
    // How far the row is moved aside (≤ 0): a finger on it, or its actions revealed.
    float swipeOffset(int row) const;
    // The actions' room: both and a gap around each.
    static constexpr float kSwipeGap = 6;
    float swipeWidth() const { return 2 * m_look.actionWidth + 3 * kSwipeGap; }
    void swipePressed(int row, const atrament::MouseDownEvent &e);
    bool swipeMoved(const atrament::MouseMoveEvent &e);
    void swipeLifted();
    bool swipeTakesClick(const atrament::ClickEvent &click, float slop);
    void act(const QString &action, const QVariantMap &args) const;
    QVariantMap taskArgs(const RowData &d) const;
    QVariantMap menuArgs(const RowData &d) const;
    // A right-click's menu at the window point `at`.
    void menuAt(const QString &action, QVariantMap args, atrament::Point at) const;
    atrament::AnyElement addDateChip(int row, const RowData &d);
    bool keyDown(const atrament::KeyDownEvent &e, atrament::Window &window, atrament::Context<TasksView> &cx);

    QPointer<planning::TaskListModel> m_model;
    atrament::EntityId m_id;
    TasksLook m_look;
    ModelRows m_rows;
    atrament::FocusHandle m_focus;
    int m_current = -1;
    PartRecorder<Part> m_parts;
    bool m_narrow = false; // the last frame's width under the look's narrowWidth
    // A finger on a row (new look on touch): where it was pressed, how far it moved across.
    struct Swipe {
        int row = -1;
        float startX = 0;
        float dx = 0;
    } m_swipe;
    int m_swipedRow = -1;
};

} // namespace brulion::views::atr
