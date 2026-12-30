//! Reminders, journal, tasks, calendar, natural-language dates, and Android home-screen widget payloads.

use serde::{Deserialize, Serialize};

use super::{EditorBlock, UiLanguage};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UpcomingReminder {
    pub id: String,
    pub title: String,
    pub time: String,
    pub countdown: String,
    pub is_alarm: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersSnoozeParams {
    pub page_id: String,
    pub line: usize,
    pub minutes: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersSnoozeResult {
    pub snoozed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersDismissMissedParams {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersDismissMissedResult {
    pub dismissed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TodaySummary {
    pub date: String,
    pub next_alarm: Option<UpcomingReminder>,
    pub overdue_count: usize,
    pub waiting_agents_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDay {
    pub date: String,
    pub page_id: String,
    pub heading: String,
    pub short_date: String,
    pub is_today: bool,
    pub blocks: Vec<EditorBlock>,
    /// The day's page is encrypted: `blocks` is empty, also while the page is unlocked, and the
    /// text is shown and changed on the page `page_id` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalListParams {
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub before_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalListResult {
    pub days: Vec<JournalDay>,
    pub total_days_with_notes: usize,
    pub today_summary: TodaySummary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayPageParams {
    /// The day, `YYYY-MM-DD`.
    pub date: String,
}

/// Where a day's note is, or will be once the day is written in (`journal.dayPage`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayPageResult {
    pub date: String,
    /// The day's page: its note's path (also under another name the journal folder accepts), or
    /// for a day without a note the path its first change will write.
    pub page_id: String,
    /// The day has a note.
    pub exists: bool,
}

// ---- Tasks --------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TaskPriority {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum TaskSectionKey {
    Overdue,
    Today,
    Tomorrow,
    ThisWeek,
    Later,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TaskFilter {
    #[default]
    All,
    Overdue,
    Today,
    Reminder,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TaskStatusKind {
    #[default]
    Todo,
    Doing,
    Waiting,
    Done,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum TaskGroupBy {
    #[default]
    Date,
    Page,
    Priority,
    Tag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum TaskSortBy {
    #[default]
    Due,
    Priority,
    Page,
    Status,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskItem {
    pub id: String,
    pub text: String,
    pub done: bool,
    #[serde(default)]
    pub status: TaskStatusKind,
    pub section: TaskSectionKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overdue: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_alarm: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<TaskPriority>,
    pub tags: Vec<String>,
    pub page_id: String,
    pub page_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clocked_seconds: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_running: Option<bool>,
    /// The task's `🆔` (docs/SYNTAX.md "Dependencies"), when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_id: Option<String>,
    /// The tasks it waits for, one per `⛔ id`, in the order written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<TaskDependencyRef>,
    /// Open, and waiting for a task that is not done or cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    /// How many open tasks wait for this one (absent when none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocking_count: Option<usize>,
    /// Open, and waiting for an id no task carries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_missing: Option<bool>,
    /// On a cycle of `⛔` ids through tasks that are not done or cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_cycle: Option<bool>,
}

/// How one `⛔ id` of a task stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TaskDependencyState {
    /// A task carrying the `🆔` is not done or cancelled: it blocks.
    Open,
    /// The tasks carrying it are done or cancelled.
    Closed,
    /// No task carries the `🆔`.
    Missing,
}

/// One `⛔ id` of a task and the task it waits for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskDependencyRef {
    pub id: String,
    pub state: TaskDependencyState,
    /// The text of the task shown for the id (the first other open one, else the first other
    /// one), as the note writes it. Absent for a missing id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Its `TaskItem::id`, to select or open it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskSection {
    pub key: TaskSectionKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_range: Option<String>,
    pub items: Vec<TaskItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskPageOption {
    pub id: String,
    pub title: String,
    pub count: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskCounts {
    pub all: usize,
    pub open: usize,
    pub overdue: usize,
    pub today: usize,
    pub reminder: usize,
    pub done: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksListParams {
    #[serde(default)]
    pub filter: Option<TaskFilter>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub statuses: Vec<TaskStatusKind>,
    #[serde(default)]
    pub priorities: Vec<TaskPriority>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pages: Vec<String>,
    #[serde(default)]
    pub group_by: Option<TaskGroupBy>,
    #[serde(default)]
    pub sort_by: Option<TaskSortBy>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksListResult {
    pub sections: Vec<TaskSection>,
    pub counts: TaskCounts,
    #[serde(default)]
    pub available_tags: Vec<String>,
    #[serde(default)]
    pub available_pages: Vec<TaskPageOption>,
    #[serde(default)]
    pub query_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TaskClockAction {
    Start,
    Stop,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksUpdateParams {
    pub task_id: String,
    /// `Some("")` clears the due date; `Some("today"|"tomorrow"|"YYYY-MM-DD")` sets it.
    #[serde(default)]
    pub due: Option<String>,
    /// `Some("")` clears the scheduled date; `Some("YYYY-MM-DD")` sets it.
    #[serde(default)]
    pub scheduled: Option<String>,
    /// `Some("")` clears the reminder/alarm; `Some("HH:MM"|"YYYY-MM-DD HH:MM")` sets it.
    #[serde(default)]
    pub reminder: Option<String>,
    #[serde(default)]
    pub alarm: Option<bool>,
    #[serde(default)]
    pub status: Option<TaskStatusKind>,
    /// `"high" | "medium" | "low" | "none"`
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub clock_action: Option<TaskClockAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TasksTimeRange {
    Today,
    #[default]
    Week,
    Month,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TasksTimeGroup {
    #[default]
    Day,
    Page,
    Tag,
    Task,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksTimeSummaryParams {
    #[serde(default)]
    pub range: TasksTimeRange,
    #[serde(default)]
    pub group: TasksTimeGroup,
    #[serde(default)]
    pub filter: Option<TaskFilter>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub statuses: Vec<TaskStatusKind>,
    #[serde(default)]
    pub priorities: Vec<TaskPriority>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksTimeRow {
    pub key: String,
    pub label: String,
    pub seconds: i64,
    pub duration: String,
    pub tasks: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksTimeSummaryResult {
    pub rows: Vec<TasksTimeRow>,
    pub total_seconds: i64,
    pub total_label: String,
    pub tasks: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SavedTaskQuery {
    pub id: String,
    pub name: String,
    pub query_text: String,
    #[serde(default)]
    pub filter: TaskFilter,
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub statuses: Vec<TaskStatusKind>,
    #[serde(default)]
    pub priorities: Vec<TaskPriority>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pages: Vec<String>,
    #[serde(default)]
    pub group_by: TaskGroupBy,
    #[serde(default)]
    pub sort_by: TaskSortBy,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksSavedQueriesResult {
    pub queries: Vec<SavedTaskQuery>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksSaveQueryParams {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub query_text: String,
    #[serde(default)]
    pub filter: TaskFilter,
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub statuses: Vec<TaskStatusKind>,
    #[serde(default)]
    pub priorities: Vec<TaskPriority>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pages: Vec<String>,
    #[serde(default)]
    pub group_by: TaskGroupBy,
    #[serde(default)]
    pub sort_by: TaskSortBy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksDeleteQueryParams {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksDeleteQueryResult {
    pub deleted: bool,
    pub queries: Vec<SavedTaskQuery>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksToggleParams {
    pub task_id: String,
    #[serde(default)]
    pub done: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksAddParams {
    pub text: String,
    #[serde(default)]
    pub due: Option<String>,
    #[serde(default)]
    pub reminder: Option<String>,
    #[serde(default)]
    pub alarm: bool,
    #[serde(default)]
    pub priority: Option<TaskPriority>,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub journal_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskMutationResult {
    pub task: TaskItem,
    pub counts: TaskCounts,
}

// ---- Calendar -----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum CalendarViewMode {
    #[default]
    Month,
    Week,
    Day,
    Agenda,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum CalendarItemKind {
    Event,
    Task,
    Reminder,
    Alarm,
    Overdue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarItem {
    pub id: String,
    pub date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    pub title: String,
    pub kind: CalendarItemKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_reminder: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_alarm: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarRangeParams {
    pub start: String,
    pub end: String,
    #[serde(default)]
    pub view: Option<CalendarViewMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarRangeResult {
    pub start: String,
    pub end: String,
    pub today: String,
    pub items: Vec<CalendarItem>,
}

// ---- Wave 9: Natural-Language Dates, Vim Mode, Comments, Theme Pages & Interactive SVG Drawings -

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DatesParseParams {
    pub phrase: String,
    #[serde(default)]
    pub locale: Option<UiLanguage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DatesParseResult {
    pub matched: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iso_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    pub label: String,
    pub markdown_token: String,
    pub reminder_token: String,
    pub alarm_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalCaptureParams {
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayContextParams {
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalYearAgoItem {
    pub page_id: String,
    pub title: String,
    pub date: String,
    pub years_ago: i32,
    pub excerpt: String,
    pub block_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayPlanItem {
    pub id: String,
    pub time: String,
    pub title: String,
    /// `"event"` | `"reminder"` | `"task"`
    pub kind: String,
    pub page_id: String,
    pub page_title: String,
    pub done: bool,
    pub alarm: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayTaskItem {
    pub id: String,
    pub text: String,
    pub done: bool,
    pub overdue: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder: Option<String>,
    pub page_id: String,
    pub page_title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalMissedReminderItem {
    pub id: String,
    pub text: String,
    pub when: String,
    pub alarm: bool,
    pub page_id: String,
    pub page_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayContextResult {
    pub date: String,
    pub year_ago: Vec<JournalYearAgoItem>,
    pub day_plan: Vec<JournalDayPlanItem>,
    pub day_tasks: Vec<JournalDayTaskItem>,
    pub missed_reminders: Vec<JournalMissedReminderItem>,
}

// ---- Milestone 8: Android Home-Screen Widgets (`brulion-app-widgets`) ----------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetsSnapshotParams {
    #[serde(default)]
    pub locked: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetsSnapshotResult {
    /// Byte-exact v1 snapshot JSON consumed by Android `WidgetSnapshot.kt` / `WidgetStore.kt`.
    pub snapshot_json: String,
    pub version: i32,
    pub built_at: String,
    pub locked: bool,
    pub task_count: usize,
    pub overdue_count: i32,
    pub today_count: i32,
    pub calendar_day_count: usize,
    pub favorites_count: usize,
    pub recent_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetsApplyInboxParams {
    /// JSON array of queued widget entries (`WidgetInbox.kt` / `QuickAddActivity` format).
    #[serde(default)]
    pub actions_json: String,
    /// Task keys (`path:line`, the line 0-based) of tasks to check off, without the tasks' text:
    /// whatever open task stands on the line is completed. `done_items` is what the app sends.
    #[serde(default)]
    pub done_keys: Vec<String>,
    /// Tasks checked off in `TasksWidget` (`DoneQueue.kt`).
    #[serde(default)]
    pub done_items: Vec<WidgetDoneItem>,
    /// Root path of the notebook the entries were queued for (the snapshot's `vault.id`). When
    /// another notebook is open, nothing is applied and the call fails.
    #[serde(default)]
    pub vault: Option<String>,
}

/// A task checked off in the Tasks widget: where the widget's snapshot had it, and its text — the
/// note may have changed since, so the task is found again by it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetDoneItem {
    /// Names the entry in `applied_ids` and `failed_ids`.
    pub id: String,
    pub path: String,
    /// 0-based, as in the snapshot.
    pub line: usize,
    /// The task's text as the widget showed it; empty when unknown (then only `line` counts).
    #[serde(default)]
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetsApplyInboxResult {
    pub applied: usize,
    pub failed: usize,
    pub done_toggled: usize,
    pub message: String,
    pub modified_paths: Vec<String>,
    /// Entries that are settled and can leave the device's queue: written to the notebook, or a
    /// task that was already closed.
    pub applied_ids: Vec<String>,
    /// Entries that were not applied; they stay queued.
    pub failed_ids: Vec<String>,
    /// Which encrypted pages some of the failed entries wait for, and what to do about it. (`message`
    /// says it only when nothing was applied.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked_message: Option<String>,
}
