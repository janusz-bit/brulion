//! Snoozing a reminder (`snooze.h`): a pure content edit (content in → content out; line endings
//! and all other bytes preserved).

use brulion_dates::DateSpec;
use brulion_markdown::tokens::{Token, TokenKind, find_tokens, format_reminder_token};
use brulion_markdown::{BlockDocument, BlockKind, Reminder, VaultConfig};
use jiff::ZonedDateTime;
use jiff::civil::Time;
use jiff::tz::TimeZone;

use crate::support::rule_of;

/// The reminder token of `line` to snooze: its first `⏰`/`⏰!` token the parser read, else its
/// first such `(@…)` token.
fn reminder_token(line: &str, on_line: &[Reminder]) -> Option<Token> {
    let parsed = |t: &Token| {
        on_line.iter().any(|r| {
            r.alarm == t.alarm
                && Some(r.at.date) == t.date
                && (t.time.is_none() || r.at.time == t.time)
        })
    };
    let tokens = find_tokens(&brulion_markdown::lines::mask_inline_code(line));
    let mut compat = None;
    for t in tokens {
        if t.kind == TokenKind::Reminder && parsed(&t) {
            return Some(t);
        }
        if t.kind == TokenKind::ReminderCompat && compat.is_none() && parsed(&t) {
            compat = Some(t);
        }
    }
    compat
}

/// Recurring reminder: a one-off `- ⏰ at` bullet as the first child of the block at `line` (or
/// a top-level item after a non-list block).
fn insert_one_off(content: &str, line: usize, at: &DateSpec, alarm: bool) -> String {
    let mut doc = BlockDocument::new(content);
    let Some(i) = doc.index_at_line(line) else {
        return content.to_owned();
    };
    let entry = doc.at(i);
    let depth = if entry.kind == BlockKind::ListItem {
        entry.depth + 1
    } else {
        0
    };
    let body = format_reminder_token(at, alarm);
    if doc.insert_after(Some(i), &body, depth, true).changed() {
        doc.text()
    } else {
        content.to_owned()
    }
}

/// Move the reminder on `line` (0-based) of `content` to `new_at` (written in the local
/// wall-clock time of `tz`, seconds dropped); see `snooze.h`'s `snoozeReminder`. The note is
/// read with the default [`VaultConfig`], as the C++ does.
pub fn snooze_reminder(
    content: &str,
    line: usize,
    new_at: &ZonedDateTime,
    tz: &TimeZone,
) -> String {
    let lines = brulion_text::split_lines(content);
    let Some(text_line) = lines.get(line) else {
        return content.to_owned();
    };
    let note = brulion_markdown::parse::parse_note("", content, &VaultConfig::default(), tz);
    let Some(b) = brulion_markdown::parse::block_at_line(&note, line) else {
        return content.to_owned();
    };
    let on_line: Vec<Reminder> = note.blocks[b]
        .reminders
        .iter()
        .filter(|r| r.line == line)
        .cloned()
        .collect();
    let Some(token) = reminder_token(text_line.text, &on_line) else {
        return content.to_owned();
    };
    let local = new_at.with_time_zone(tz.clone());
    let at = DateSpec::new(
        local.date(),
        Some(Time::constant(local.hour(), local.minute(), 0, 0)),
    );
    if rule_of(&on_line[0].recurrence).is_some() {
        return insert_one_off(content, line, &at, token.alarm);
    }
    let replacement = if token.kind == TokenKind::Reminder {
        format_reminder_token(&at, token.alarm)
    } else {
        format!("(@{at})")
    };
    let start = text_line.start;
    let mut out = String::with_capacity(content.len() + replacement.len());
    out.push_str(&content[..start + token.from]);
    out.push_str(&replacement);
    out.push_str(&content[start + token.to..]);
    out
}
