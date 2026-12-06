//! Quick capture (`capture.h`): what a captured line becomes in today's journal. Pure, so the
//! Polish phrases are tested without a vault.
//!
//! ```text
//! "Kupić mleko jutro o 18"      -> "- [ ] Kupić mleko ⏰ 2026-10-15 18:00"   (a reminder)
//! "Oddać książkę w piątek"      -> "- [ ] Oddać książkę 📅 2026-10-16"       (a due date)
//! "Pomysł na prezent"           -> "- Pomysł na prezent"                     (a plain note)
//! ```
//!
//! The first natural-language date of the first line is taken out of the text: with a time it
//! becomes a ⏰ reminder, without one a 📅 due date, and the line becomes a task (an existing
//! checkbox / TODO keyword is kept). Dates before today are left as text: that is a note about
//! the past. A line that already has a ⏰ or 📅 token is not converted. Further lines become the
//! block's continuation lines (indented by two spaces).

use brulion_dates::{
    DateSpec, NaturalDate, Now, UiLocale, Weekday, parse_natural_date, strip_natural_date,
};
use brulion_markdown::tasks::match_task_marker;

use crate::support::trimmed;

/// What kind of line a capture became.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaptureKind {
    #[default]
    Empty,
    Note,
    Reminder,
    Due,
}

/// A captured line (`CaptureLine`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CaptureLine {
    pub kind: CaptureKind,
    /// The block to append, lines joined with "\n" (the caller writes the note's line ending).
    pub block: String,
    /// The text without the date phrase (first line, no list marker / checkbox).
    pub text: String,
    /// Reminder / due date; `None` for notes (the C++'s invalid `DateSpec`).
    pub when: Option<DateSpec>,
}

/// "note" | "reminder" | "due" | "" (empty).
pub fn capture_kind_name(kind: CaptureKind) -> &'static str {
    match kind {
        CaptureKind::Empty => "",
        CaptureKind::Note => "note",
        CaptureKind::Reminder => "reminder",
        CaptureKind::Due => "due",
    }
}

/// `^([-*+]|\d+[.)])[ \t]+`: the length of the list marker (without the blanks after it) and the
/// whole match's length.
fn list_marker(first: &str) -> Option<(usize, usize)> {
    let b = first.as_bytes();
    let marker_len = match b.first()? {
        b'-' | b'*' | b'+' => 1,
        b'0'..=b'9' => {
            let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
            if matches!(b.get(digits), Some(b'.' | b')')) {
                digits + 1
            } else {
                return None;
            }
        }
        _ => return None,
    };
    let blanks = b[marker_len..]
        .iter()
        .take_while(|c| matches!(c, b' ' | b'\t'))
        .count();
    (blanks > 0).then_some((marker_len, marker_len + blanks))
}

/// What `input` becomes in a journal. `now` is the caller's clock (`None`: no clock, nothing is
/// parsed); `week_start` and `locale` are the notebook's.
pub fn build_capture_line(
    input: &str,
    now: Option<&Now>,
    week_start: Weekday,
    locale: UiLocale,
) -> CaptureLine {
    let mut out = CaptureLine::default();
    let cleaned = input.replace('\r', "");
    let mut lines: Vec<&str> = cleaned.split('\n').collect();
    while lines.first().is_some_and(|l| trimmed(l).is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| trimmed(l).is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        return out;
    }

    let first = trimmed(lines[0]);
    // "- ", "* ", "1. " as typed; otherwise a bullet.
    let mut marker = String::from("- ");
    let mut content = first;
    if let Some((marker_len, total)) = list_marker(first) {
        marker = format!("{} ", &first[..marker_len]);
        content = &first[total..];
    }
    // A checkbox or TODO keyword typed by the user stays as it is.
    let mut task = String::new();
    if let Some(t) = match_task_marker(content, 0) {
        task = content[..t.content_start].to_owned();
        if !task.ends_with(' ') {
            task.push(' ');
        }
        content = &content[t.content_start..];
    }
    out.text = trimmed(content).to_owned();
    out.kind = CaptureKind::Note;

    let has_token = content.contains('⏰') || content.contains('📅');
    let mut found: Option<NaturalDate> = None;
    if let (false, Some(now)) = (has_token, now) {
        found = parse_natural_date(content, now, week_start, locale);
        // "wczoraj …": a note about the past, not a task.
        if found.is_some_and(|f| f.spec.date < now.date()) {
            found = None;
        }
    }
    let line = if let Some(found) = found {
        // Only a date ("jutro o 9"): the words stay.
        let stripped = strip_natural_date(content, &found);
        let stripped = trimmed(&stripped);
        if !stripped.is_empty() {
            out.text = stripped.to_owned();
        }
        let reminder = found.spec.has_time();
        out.kind = if reminder {
            CaptureKind::Reminder
        } else {
            CaptureKind::Due
        };
        out.when = Some(found.spec);
        format!(
            "{marker}{}{}{}{}",
            if task.is_empty() { "[ ] " } else { &task },
            out.text,
            if reminder { " ⏰ " } else { " 📅 " },
            found.spec
        )
    } else {
        format!("{marker}{task}{}", out.text)
    };

    out.block = trimmed(&line).to_owned();
    for rest in &lines[1..] {
        let rest = trimmed(rest);
        if rest.is_empty() {
            out.block.push('\n');
        } else {
            out.block.push_str("\n  ");
            out.block.push_str(rest);
        }
    }
    out
}
