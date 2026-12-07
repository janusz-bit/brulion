//! Quick-add actions queued by Android widgets (`src/app/widgets/widgetactions.h`): JSON codec
//! matching `WidgetInbox.kt`, Markdown block generation matching `JournalAppend.kt` (verified
//! against `tests/data/widgets/journal-cases.json`), and translated toast messages.

use std::collections::HashSet;

use brulion_app_planning::util::{clock_time, iso_date, parse_iso_date, task_line};
use brulion_dates::DateSpec;
use brulion_notebook::journals::block_from_text;
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use jiff::civil::{Date, Time};

/// Entry kind queued by the quick-add widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WidgetActionKind {
    #[default]
    Task,
    Note,
}

impl WidgetActionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            WidgetActionKind::Task => "task",
            WidgetActionKind::Note => "note",
        }
    }
}

/// One quick-add entry queued from a home-screen widget (`brulion::widgets::WidgetAction`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WidgetAction {
    pub id: String,
    pub kind: WidgetActionKind,
    pub text: String,
    /// Chosen day ("Today", "Tomorrow", "Date…"); `None` = no date.
    pub date: Option<Date>,
    /// Optional reminder time on `date`.
    pub time: Option<Time>,
    /// Whether the reminder is an alarm (`⏰!`).
    pub alarm: bool,
    /// Target notebook id (`""` = any).
    pub vault: String,
    /// Local wall-clock timestamp `"YYYY-MM-DDTHH:mm"`, as given.
    pub added: String,
}

/// Parses one JSON entry (`WidgetInbox.kt` format). Returns `None` if `id` is missing/empty or
/// `kind` is unknown. A `time` without a valid `date` is dropped; `alarm` without a valid `time`
/// becomes `false`.
pub fn widget_action_from_json(json: &Object) -> Option<WidgetAction> {
    let id = json.value("id").to_qstring();
    if id.is_empty() {
        return None;
    }
    let kind_str = json.value("kind").as_str().unwrap_or("task");
    let kind = match kind_str {
        "task" => WidgetActionKind::Task,
        "note" => WidgetActionKind::Note,
        _ => return None,
    };
    let text = json.value("text").to_qstring();
    let date = parse_iso_date(&json.value("date").to_qstring());
    let parsed_time = brulion_qt::time_from_hh_mm(&json.value("time").to_qstring())
        .map(|(h, m)| jiff::civil::time(h as i8, m as i8, 0, 0));
    let time = if date.is_some() { parsed_time } else { None };
    let alarm = json.value("alarm").to_bool() && time.is_some();
    let vault = json.value("vault").to_qstring();
    let added = json.value("added").to_qstring();

    Some(WidgetAction {
        id,
        kind,
        text,
        date,
        time,
        alarm,
        vault,
        added,
    })
}

/// Serializes `action` back into `WidgetInbox.kt`'s JSON object shape (round-trips through
/// [`widget_action_from_json`]).
pub fn widget_action_to_json(action: &WidgetAction) -> Object {
    let mut obj = Object::new();
    obj.insert("id", action.id.as_str());
    obj.insert("kind", action.kind.as_str());
    obj.insert("text", action.text.as_str());
    obj.insert("date", iso_date(action.date));
    obj.insert("time", clock_time(action.time));
    obj.insert("alarm", action.alarm);
    obj.insert("vault", action.vault.as_str());
    obj.insert("added", action.added.as_str());
    obj
}

/// Parses an array of queued widget entries in order, skipping malformed elements and duplicate
/// ids.
pub fn widget_actions(array: &[Value]) -> Vec<WidgetAction> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for value in array {
        let Some(obj) = value.as_object() else {
            continue;
        };
        let Some(action) = widget_action_from_json(obj) else {
            continue;
        };
        if seen.insert(action.id.clone()) {
            out.push(action);
        }
    }
    out
}

/// Renders the Markdown block that `action` appends to today's journal (`""` for blank text):
/// * `Note`: [`block_from_text`] (`"- text"`, further lines indented by two spaces).
/// * `Task`: [`task_line`] (`"- [ ] text"`, plus `" 📅 YYYY-MM-DD"` for a date without time, or
///   `" ⏰ YYYY-MM-DD HH:mm"` / `" ⏰! YYYY-MM-DD HH:mm"` with time).
pub fn widget_action_block(action: &WidgetAction) -> String {
    if action
        .text
        .trim_matches(brulion_util::unicode::is_space)
        .is_empty()
    {
        return String::new();
    }
    if action.kind == WidgetActionKind::Note {
        return block_from_text(&action.text);
    }
    let Some(date) = action.date else {
        return task_line(&action.text, None, None, false);
    };
    if let Some(time) = action.time {
        let spec = DateSpec {
            date,
            time: Some(time),
        };
        return task_line(&action.text, None, Some(&spec), action.alarm);
    }
    let spec = DateSpec { date, time: None };
    task_line(&action.text, Some(&spec), None, false)
}

/// Translated toast shown after writing `count` queued widget entries.
pub fn widget_actions_added_message(count: i32) -> String {
    tr!(
        "brulion::widgets::WidgetActions",
        "%n entry(ies) added from the widget to today's journal."
    )
    .replace("%n", &count.to_string())
}

/// Translated toast shown when an entry with `text` could not be written and was requeued.
pub fn widget_action_failed_message(text: &str) -> String {
    tr!(
        "brulion::widgets::WidgetActions",
        "Could not add “%1” from the widget to today's journal; it is kept and tried again later.",
        brulion_qt::simplified(text)
    )
}
