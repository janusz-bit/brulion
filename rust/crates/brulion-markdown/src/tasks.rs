//! Task markers (`tasks.h`, SYNTAX §5): Markdown checkboxes `- [ ]` and Logseq keywords (`TODO`,
//! `DOING`, `DONE`, …) with their status mapping in both directions.

use brulion_util::unicode::eq_ignore_case;

use crate::lines::{byte_at, is_line_break, is_space_or_tab};
use crate::types::{ParsedNote, Properties, TaskStatus};
use crate::value::Value;

/// Longer spellings first so that a prefix never shadows a longer keyword.
const KEYWORDS: [(&str, TaskStatus); 10] = [
    ("IN-PROGRESS", TaskStatus::Doing),
    ("CANCELLED", TaskStatus::Cancelled),
    ("CANCELED", TaskStatus::Cancelled),
    ("WAITING", TaskStatus::Deferred),
    ("LATER", TaskStatus::Todo),
    ("DOING", TaskStatus::Doing),
    ("TODO", TaskStatus::Todo),
    ("DONE", TaskStatus::Done),
    ("WAIT", TaskStatus::Deferred),
    ("NOW", TaskStatus::Doing),
];

/// Status of a checkbox character; unknown characters (themes' "custom statuses") count as todo.
pub fn status_from_checkbox(ch: char) -> TaskStatus {
    match ch {
        'x' | 'X' => TaskStatus::Done,
        '/' => TaskStatus::Doing,
        '-' => TaskStatus::Cancelled,
        '>' => TaskStatus::Deferred,
        _ => TaskStatus::Todo,
    }
}

/// Status of a Logseq keyword (TODO/LATER, DOING/NOW/IN-PROGRESS, DONE, CANCELED/CANCELLED,
/// WAITING/WAIT); `None` for anything else.
pub fn status_from_keyword(word: &str) -> Option<TaskStatus> {
    KEYWORDS.iter().find(|(k, _)| *k == word).map(|&(_, s)| s)
}

/// Checkbox character written by Brulion: ' ', '/', 'x', '-', '>'.
pub fn status_char(status: TaskStatus) -> char {
    match status {
        TaskStatus::Todo => ' ',
        TaskStatus::Doing => '/',
        TaskStatus::Done => 'x',
        TaskStatus::Cancelled => '-',
        TaskStatus::Deferred => '>',
    }
}

/// Checkbox character for `status`, keeping the written `X` / custom character when the status
/// does not change.
pub fn checkbox_char_for(status: TaskStatus, previous: Option<char>) -> char {
    match previous {
        Some(p) if status_from_checkbox(p) == status => p,
        _ => status_char(status),
    }
}

/// Logseq keyword for `status`, following the workflow of `previous` (`LATER`/`NOW` vs
/// `TODO`/`DOING`) and its spelling of "cancelled" / "waiting".
pub fn keyword_for(status: TaskStatus, previous: &str) -> String {
    if !previous.is_empty() && status_from_keyword(previous) == Some(status) {
        return previous.to_string();
    }
    let now_later = previous == "LATER" || previous == "NOW";
    match status {
        TaskStatus::Todo => {
            if now_later {
                "LATER"
            } else {
                "TODO"
            }
        }
        TaskStatus::Doing => {
            if now_later {
                "NOW"
            } else {
                "DOING"
            }
        }
        TaskStatus::Done => "DONE",
        TaskStatus::Cancelled => {
            if previous == "CANCELLED" {
                "CANCELLED"
            } else {
                "CANCELED"
            }
        }
        TaskStatus::Deferred => {
            if previous == "WAIT" {
                "WAIT"
            } else {
                "WAITING"
            }
        }
    }
    .to_string()
}

/// The values that mark a page's tasks ignored: "ignore", "ignoruj" (case-insensitive, trimmed).
pub fn is_ignore_tasks_value(value: &str) -> bool {
    let v = value.trim();
    eq_ignore_case(v, "ignore") || eq_ignore_case(v, "ignoruj")
}

/// The page's tasks are left out of the task lists (SYNTAX §5 "Ignoring a page's tasks"): the
/// page property `tasks:: ignore` / `zadania:: ignoruj` (also in the frontmatter; keys and values
/// case-insensitive).
pub fn tasks_ignored(note: &ParsedNote) -> bool {
    tasks_ignored_in(&note.properties)
}

/// [`tasks_ignored`] of a note's properties as `parse_note` keeps them (keys lower case).
pub fn tasks_ignored_in(properties: &Properties) -> bool {
    ["tasks", "zadania"].iter().any(|key| {
        let value = properties.get(*key).cloned().unwrap_or_default();
        // (A list's first value: `tasks: [ignore]` in a frontmatter.)
        let text = match &value {
            Value::List(_) | Value::StringList(_) => value
                .to_string_list()
                .into_iter()
                .next()
                .unwrap_or_default(),
            v => v.to_qstring(),
        };
        is_ignore_tasks_value(&text)
    })
}

/// Open = todo or doing (SYNTAX §10 "open").
pub fn is_open_status(status: TaskStatus) -> bool {
    matches!(status, TaskStatus::Todo | TaskStatus::Doing)
}

/// The kind of a [`TaskMarker`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskMarkerKind {
    #[default]
    Checkbox,
    Keyword,
}

/// A task marker found at the start of a list item's content.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskMarker {
    pub kind: TaskMarkerKind,
    pub status: TaskStatus,
    /// The checkbox character or the keyword.
    pub marker: String,
    /// Byte index of '[' or of the keyword.
    pub from: usize,
    /// Byte index after the marker.
    pub to: usize,
    /// Byte index after the marker and the whitespace following it (in `text`).
    pub content_start: usize,
}

/// Detect a checkbox (`[ ]`, `[x]`, `[?]` …) or a Logseq keyword at `start` of a list item line.
/// `masked` (same length as `text`) is used for detection, `text` for the character. The
/// checkbox's character is one UTF-16 unit, as in the C++ (`[😀]` is no checkbox).
pub fn match_task_marker_masked(text: &str, masked: &str, start: usize) -> Option<TaskMarker> {
    let rest = masked.get(start..)?;
    let rb = rest.as_bytes();
    // A marker ends at a blank or at the end: (?=[ \t]|$).
    let ends_at = |n: usize| n == rb.len() || is_space_or_tab(byte_at(rest, n));
    let mut out = TaskMarker {
        from: start,
        ..TaskMarker::default()
    };
    // \[([^\]\r\n])\]
    let inner = rest.get(1..).and_then(|r| r.chars().next());
    let checkbox = match inner {
        Some(c) if rb[0] == b'[' && c != ']' && c.len_utf16() == 1 => {
            let len = c.len_utf8();
            let ok = !(c.is_ascii() && is_line_break(c as u8))
                && byte_at(rest, 1 + len) == b']'
                && ends_at(2 + len);
            ok.then_some(len)
        }
        _ => None,
    };
    if let Some(len) = checkbox {
        let ch = text
            .get(start + 1..)
            .and_then(|r| r.chars().next())
            .unwrap_or('\0');
        out.kind = TaskMarkerKind::Checkbox;
        out.marker = ch.to_string();
        out.status = status_from_checkbox(ch);
        out.to = start + 2 + len;
    } else {
        let &(word, status) = KEYWORDS
            .iter()
            .find(|(k, _)| rest.starts_with(k) && ends_at(k.len()))?;
        out.kind = TaskMarkerKind::Keyword;
        out.marker = word.to_string();
        out.status = status;
        out.to = start + word.len();
    }
    // The whitespace of the text: in `masked` a code span, formula or comment right after the
    // marker is blanked too, and would be taken for it ("- [ ] `npm i` w katalogu" lost its code
    // in the index, in rendered task lines, in Logseq exports and to "no status").
    let mut content = out.to;
    while is_space_or_tab(byte_at(text, content)) {
        content += 1;
    }
    out.content_start = content;
    Some(out)
}

/// [`match_task_marker_masked`] with `text` used for both.
pub fn match_task_marker(text: &str, start: usize) -> Option<TaskMarker> {
    match_task_marker_masked(text, text, start)
}
