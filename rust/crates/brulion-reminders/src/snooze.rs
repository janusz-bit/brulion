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

/// Recurring reminder: a one-off `- ⏰ at` bullet as the first child of the block at `line`, or
/// — after a block that is no list item (a paragraph, a heading, a quote or callout) — a
/// top-level `- label ⏰ at` item: a bullet without a parent item has nothing to take its title
/// from, so it carries the reminder's text (`label`) itself.
fn insert_one_off(content: &str, line: usize, at: &DateSpec, alarm: bool, label: &str) -> String {
    let mut doc = BlockDocument::new(content);
    let Some(i) = doc.index_at_line(line) else {
        return content.to_owned();
    };
    let entry = doc.at(i);
    let child = entry.kind == BlockKind::ListItem;
    let depth = if child { entry.depth + 1 } else { 0 };
    let token = format_reminder_token(at, alarm);
    // A child bullet shows its parent item's text (`source_of`).
    let body = if child || label.is_empty() {
        token
    } else {
        format!("{label} {token}")
    };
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
        // The block's text on one line (a table's or a code block's source is no title).
        let label = match note.blocks[b].kind {
            BlockKind::Table
            | BlockKind::Code
            | BlockKind::Html
            | BlockKind::Frontmatter
            | BlockKind::Rule => String::new(),
            _ => brulion_qt::simplified(&on_line[0].text),
        };
        return insert_one_off(content, line, &at, token.alarm, &label);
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
