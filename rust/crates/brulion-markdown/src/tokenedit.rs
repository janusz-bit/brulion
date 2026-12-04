//! Edits of single metadata tokens and journal links of a block body (`tokenedit.h`;
//! docs/SYNTAX.md §2, §5-6): what the token menus of the editor, query results, embeds, table
//! cells, Tasks and the calendar write (docs/UI.md "Token and link menus").
//!
//! Everything is "text in → text out": only the bytes of the edited token change (its value, or
//! the token with one adjacent space when it is removed — with its whole line when it stood alone
//! on a line below the block's first one); a token that is not where it was any more leaves the
//! text unchanged. A body is `BlockEntry::body` (lines joined by "\n"); ranges are `[from, to)`
//! byte offsets of the body — a chip's range as the renderer's `date:`, `reminder:`, `recur:`,
//! `prio:` and `day:` links name it.
//!
//! Across copies of a block (an item of a query result, a task of the Tasks view, a calendar
//! entry: the block is in another file, its offsets there may differ) a token is named by a
//! [`TokenRef`] — its kind, its value and which of the equal ones it is — and [`edit_block_token`]
//! makes the edit in the file's text at the block's line, byte for byte everywhere else (CRLF
//! too); [`set_block_token`] sets a block's first-line token there the same way.
//!
//! # Differences from the C++
//!
//! * Ranges are byte offsets; a range whose ends are not on character boundaries holds no token
//!   (the C++'s UTF-16 range could split a surrogate pair) — the body stays unchanged.
//! * A `QVariant` argument is a [`Value`] (converted as `QVariant::toInt` / `toBool` /
//!   `toString` / `toMap` convert); `QDate` / `QTime` are jiff's, an invalid one `None`.
//! * A shift or move to a day outside the years 1…9999 (the dates a token can hold) leaves the
//!   body unchanged; the C++ writes what `QDate` gives: "-0001-12-29" (it has no year 0, jiff
//!   has), "+10000-01-02", "-3543475-10-08" (a day count that overflowed `int`).

use std::collections::BTreeMap;

use brulion_dates::{
    Date, DateSpec, QtLocale, RecurrenceRule, Time, UiLocale, add_days, canonical_recurrence,
    format_recurrence, is_supported_date, make_time, parse_date_spec, parse_recurrence, qt_format,
};
use brulion_util::paths;
use brulion_util::unicode::eq_ignore_case;

use crate::blockdocument::BlockDocument;
use crate::inlines::extract_inline;
use crate::journal::{journal_date_from_link_target, journal_path_for_date};
use crate::lines::{is_space_or_tab, mask_inline_code};
use crate::tokens::{
    Token, TokenKind, block_id_at_end, find_tokens, format_reminder_token, priority_emoji,
    recurrence_of,
};
use crate::types::{BlockKind, LinkKind, Priority, VaultConfig};
use crate::value::Value;

// ---- helpers ------------------------------------------------------------------------------------

fn first_line_of(body: &str) -> &str {
    body.find('\n').map_or(body, |nl| &body[..nl])
}

fn valid_range(body: &str, from: usize, to: usize) -> bool {
    to > from && to <= body.len() && body.is_char_boundary(from) && body.is_char_boundary(to)
}

fn is_reminder_kind(kind: TokenKind) -> bool {
    matches!(kind, TokenKind::Reminder | TokenKind::ReminderCompat)
}

fn is_priority_kind(kind: TokenKind) -> bool {
    matches!(kind, TokenKind::Priority | TokenKind::LogseqPriority)
}

/// A date token with a menu (the dates of Logseq planning lines have none).
fn is_menu_date(t: &Token) -> bool {
    t.has_date() && t.kind != TokenKind::Planning && t.value_from.is_some()
}

/// The kind a [`TokenRef`] names: reminders and priorities in all their spellings as one.
fn ref_kind(kind: TokenKind) -> TokenKind {
    if is_reminder_kind(kind) {
        TokenKind::Reminder
    } else if is_priority_kind(kind) {
        TokenKind::Priority
    } else {
        kind
    }
}

/// `t` (found in a slice of the body) with its positions moved by `by`.
fn moved_by(mut t: Token, by: usize) -> Token {
    t.from += by;
    t.to += by;
    if let (Some(vf), Some(vt)) = (t.value_from, t.value_to) {
        t.value_from = Some(vf + by);
        t.value_to = Some(vt + by);
    }
    t
}

/// The first token on the body's first line whose kind `accept` takes (tokens inside inline code
/// are ignored), or `None`.
fn first_line_token(body: &str, accept: impl Fn(TokenKind) -> bool) -> Option<Token> {
    find_tokens(&mask_inline_code(first_line_of(body)))
        .into_iter()
        .find(|t| accept(t.kind))
}

/// A token with a menu and its chip range.
struct MenuToken {
    /// As `find_tokens` reads it in the whole body.
    token: Token,
    from: usize,
    /// A 🔁 rule's chip ends with the rule.
    to: usize,
    /// What a [`TokenRef`] names it by.
    value: String,
}

/// A 🔁 token's rule as [`recurrence_of`] gives it, its text (no canonical rule) read as the C++
/// reads it from its masked text: a masked character (in code or a comment) is a space per UTF-16
/// unit there, a space per byte in `masked`.
fn rule_text(body: &str, masked: &str, t: &Token) -> String {
    let (Some(vf), Some(vt)) = (t.value_from, t.value_to) else {
        return recurrence_of(t).to_string();
    };
    if !t.canonical.is_empty() || body.get(vf..vt).is_none() || masked.get(vf..vt).is_none() {
        return recurrence_of(t).to_string();
    }
    let mut out = String::with_capacity(vt - vf);
    for (i, c) in body[vf..vt].char_indices() {
        let at = vf + i;
        let len = c.len_utf8();
        if masked.as_bytes()[at..at + len] == body.as_bytes()[at..at + len] {
            out.push(c);
        } else {
            out.extend(std::iter::repeat_n(' ', c.len_utf16()));
        }
    }
    out
}

/// The tokens of `body` that have a menu, in order (masked: none inside inline code).
fn menu_tokens(body: &str) -> Vec<MenuToken> {
    let masked = mask_inline_code(body);
    let mut out = Vec::new();
    for t in find_tokens(&masked) {
        if is_menu_date(&t) || is_priority_kind(t.kind) {
            let (from, to) = (t.from, t.to);
            let value = ref_value(&t);
            out.push(MenuToken {
                token: t,
                from,
                to,
                value,
            });
        } else if t.kind == TokenKind::Recurrence
            && let Some((_, end)) = recurrence_prefix(&masked, &t)
        {
            let (from, value) = (t.from, rule_text(body, &masked, &t));
            out.push(MenuToken {
                token: t,
                from,
                to: end,
                value,
            });
        }
    }
    out
}

/// A date's or priority's [`TokenRef::value`] (a rule's is [`rule_text`]).
fn ref_value(t: &Token) -> String {
    if t.has_date() {
        return t.spec().map(|s| s.to_string()).unwrap_or_default();
    }
    priority_name(t.priority).to_string()
}

fn ref_matches(r: &TokenRef, m: &MenuToken) -> bool {
    let t = &m.token;
    if ref_kind(t.kind) != r.kind {
        return false;
    }
    if m.value == r.value {
        return true;
    }
    // The index gives a reminder without a time the default reminder time.
    is_reminder_kind(t.kind)
        && t.time.is_none()
        && match (t.date, r.default_time) {
            (Some(date), Some(time)) => DateSpec::new(date, Some(time)).to_string() == r.value,
            _ => false,
        }
}

/// `date` + `days` when that is a day a token can hold (years 1…9999).
fn day_after(date: Date, days: i64) -> Option<Date> {
    add_days(date, days).filter(|d| is_supported_date(*d))
}

/// `QVariant::toString()`, trimmed, as a date (and time).
fn spec_from(value: &Value) -> Option<DateSpec> {
    parse_date_spec(value.to_qstring().trim())
}

/// `QVariant::toInt()`: a number (a double rounded), a string of one, a bool; else 0.
fn to_int(value: &Value) -> i32 {
    match value {
        Value::Bool(b) => i32::from(*b),
        Value::Int(n) => *n as i32,
        Value::Double(d) => d.round() as i32,
        Value::String(s) => s.trim().parse().unwrap_or(0),
        Value::StringList(l) if l.len() == 1 => l[0].trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// `QVariant::toBool()`: a bool, a non-zero number, a string other than "", "0" and "false".
fn to_bool(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        Value::Int(n) => *n != 0,
        Value::Double(d) => *d != 0.0,
        Value::String(s) => !(s.is_empty() || s == "0" || eq_ignore_case(s, "false")),
        _ => false,
    }
}

/// `QVariant::toMap()`: a map, else an empty one.
fn to_map(value: &Value) -> &BTreeMap<String, Value> {
    static EMPTY: BTreeMap<String, Value> = BTreeMap::new();
    match value {
        Value::Map(m) => m,
        _ => &EMPTY,
    }
}

/// The rule as written into a note: canonical English when it parses, else as given.
fn written_rule(rule: &str) -> String {
    let canonical = canonical_recurrence(rule);
    if canonical.is_empty() {
        rule.trim().to_string()
    } else {
        canonical
    }
}

/// `s` without its last `suffix_chars` characters when they equal `suffix` case-insensitively.
fn strip_suffix_ignore_case<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let count = suffix.chars().count();
    let start = if count == 0 {
        s.len()
    } else {
        s.char_indices().rev().nth(count - 1)?.0
    };
    eq_ignore_case(&s[start..], suffix).then(|| &s[..start])
}

/// `target` (a link target naming the daily note of `from`) naming `to` instead, in the format it
/// was written in; `None` when that format is not recognised.
fn retargeted_day(target: &str, from: Date, to: Date, config: &VaultConfig) -> Option<String> {
    let (stem, ext) = match strip_suffix_ignore_case(target, ".md") {
        Some(stem) => (stem, &target[stem.len()..]),
        None => (target, ""),
    };
    let own = if config.journal_file_format.is_empty() {
        "yyyy-MM-dd"
    } else {
        config.journal_file_format.as_str()
    };
    let mut formats = vec![own];
    if own.contains('/') {
        formats.extend(own.rsplit('/').next());
    }
    formats.extend(["yyyy-MM-dd", "yyyy_MM_dd"]);
    for format in formats {
        let written = qt_format::format_date(from, format, QtLocale::C);
        if written.is_empty() {
            continue;
        }
        let Some(head) = strip_suffix_ignore_case(stem, &written) else {
            continue;
        };
        let next = qt_format::format_date(to, format, QtLocale::C);
        if qt_format::parse_date(&next, format, QtLocale::C, 1900) != Some(to) {
            continue; // a format that does not round-trip
        }
        return Some(format!("{head}{next}{ext}"));
    }
    None
}

// ---- public API ---------------------------------------------------------------------------------

/// Replace the token at `[from, to)` of `body` with `token`; an empty `token` removes it together
/// with one adjacent space, and with its line when nothing but whitespace is left on a line below
/// the first one (no blank line inside the block). Out-of-range ranges (or ends inside a
/// character) leave the body unchanged.
pub fn replace_token_range(body: &str, from: usize, to: usize, token: &str) -> String {
    if to < from || to > body.len() || !body.is_char_boundary(from) || !body.is_char_boundary(to) {
        return body.to_string();
    }
    if !token.is_empty() {
        return format!("{}{token}{}", &body[..from], &body[to..]);
    }
    // Remove with one adjacent space.
    let b = body.as_bytes();
    let (mut start, mut end) = (from, to);
    if start > 0 && is_space_or_tab(b[start - 1]) {
        start -= 1;
    } else if end < b.len() && is_space_or_tab(b[end]) {
        end += 1;
    }
    let mut out = format!("{}{}", &body[..start], &body[end..]);
    // Alone on a line below the first one: the line goes too — a whitespace-only line left behind
    // would be a blank line (a paragraph break in the item, a loose list in CommonMark and Obsidian).
    let line_start = out[..start].rfind('\n').map_or(0, |nl| nl + 1);
    if line_start > 0 {
        let line_end = out[start..].find('\n').map_or(out.len(), |nl| start + nl);
        if out[line_start..line_end].trim().is_empty() {
            out.replace_range(line_start - 1..line_end, "");
        }
    }
    out
}

/// Range `[from, to)` of the first token of `kind` on the first line, or `None` (tokens inside
/// inline code are ignored).
pub fn find_first_line_token(body: &str, kind: TokenKind) -> Option<(usize, usize)> {
    first_line_token(body, |k| k == kind).map(|t| (t.from, t.to))
}

/// Set the token of `kind` on the body's first line: the first existing token of that kind is
/// replaced (removed when `token` is empty); without one, `token` is appended to the first line
/// (before a trailing block id) — always appended when `append` is true (reminders: a block may
/// carry several). Tokens inside inline code are ignored.
pub fn set_first_line_token(body: &str, kind: TokenKind, token: &str, append: bool) -> String {
    if !append && let Some((from, to)) = find_first_line_token(body, kind) {
        return replace_token_range(body, from, to, token);
    }
    if token.is_empty() {
        return body.to_string();
    }
    let first = first_line_of(body);
    let fb = first.as_bytes();
    // Before a trailing block id (" ^abc").
    let mut at = block_id_at_end(first).map_or(first.len(), |id| id.from);
    // Before trailing whitespace: no blank before `at`, so the token gets a space before it (not
    // at the line's start) and after it when the text after `at` does not start with a blank.
    while at > 0 && is_space_or_tab(fb[at - 1]) {
        at -= 1;
    }
    let mut out = String::with_capacity(body.len() + token.len() + 2);
    out.push_str(&body[..at]);
    if at > 0 {
        out.push(' ');
    }
    out.push_str(token);
    if at < fb.len() && !is_space_or_tab(fb[at]) {
        out.push(' ');
    }
    out.push_str(&body[at..]);
    out
}

/// The date token at body range `[from, to)` — a chip's range: 📅 ⏳ 🛫 ➕ ✅ ❌ or a reminder (⏰,
/// ⏰!, `(@…)`), not a Logseq planning line —, its positions in `body`; `None` when the range holds
/// none (the text changed since the chip was drawn).
pub fn date_token_at(body: &str, from: usize, to: usize) -> Option<Token> {
    if !valid_range(body, from, to) {
        return None;
    }
    find_tokens(&body[from..to])
        .into_iter()
        .find(is_menu_date)
        .map(|t| moved_by(t, from))
}

/// Any token with a menu at `[from, to)`: a date token as [`date_token_at`] finds it, a 🔁 rule
/// (its range ends where the rule does: "🔁 co tydzień" of "🔁 co tydzień kupić mleko" — the value
/// is the rule's text, `canonical` its canonical form), a priority (🔺 ⏫ 🔼 🔽 ⏬ or Logseq `[#A]`).
/// Positions are the body's; `None` when the range holds none of them.
pub fn token_at(body: &str, from: usize, to: usize) -> Option<Token> {
    if let Some(t) = date_token_at(body, from, to) {
        return Some(t);
    }
    if !valid_range(body, from, to) {
        return None;
    }
    let slice = &body[from..to];
    for mut t in find_tokens(slice) {
        if t.kind == TokenKind::Recurrence {
            let Some((rule, end)) = recurrence_prefix(slice, &t) else {
                continue;
            };
            t.to = end;
            t.value_to = Some(end);
            t.value = slice[t.value_from.unwrap_or(end)..end].to_string();
            t.canonical = format_recurrence(&rule, UiLocale::English);
        } else if !is_priority_kind(t.kind) {
            continue;
        }
        return Some(moved_by(t, from));
    }
    None
}

/// Give the date token at `[from, to)` another date (and time, or none): only its value is
/// rewritten — the emoji and everything around it stay byte for byte. No token there: unchanged.
pub fn set_token_date(body: &str, from: usize, to: usize, spec: &DateSpec) -> String {
    match date_token_at(body, from, to) {
        Some(Token {
            value_from: Some(vf),
            value_to: Some(vt),
            ..
        }) => format!("{}{spec}{}", &body[..vf], &body[vt..]),
        _ => body.to_string(),
    }
}

/// Turn the reminder at `[from, to)` into an alarm (`⏰!`) or back into a plain reminder (`⏰`); a
/// `(@…)` reminder is written as `⏰` / `⏰!`. No reminder there: unchanged.
pub fn set_reminder_alarm(body: &str, from: usize, to: usize, alarm: bool) -> String {
    let Some(t) = date_token_at(body, from, to) else {
        return body.to_string();
    };
    if !is_reminder_kind(t.kind) || (t.kind == TokenKind::Reminder && t.alarm == alarm) {
        return body.to_string();
    }
    let Some(spec) = t.spec() else {
        return body.to_string();
    };
    replace_token_range(body, t.from, t.to, &format_reminder_token(&spec, alarm))
}

/// `spec` moved by `days` and `minutes` (wall-clock time, never through UTC): a date without a
/// time moves by whole days only, unless `minutes` is non-zero — then it gets `default_time`
/// first. `None` when the day is outside the years 1…9999 (the dates a token can hold).
pub fn shifted_spec(
    spec: &DateSpec,
    days: i32,
    minutes: i32,
    default_time: Time,
) -> Option<DateSpec> {
    let mut out = *spec;
    out.date = day_after(spec.date, i64::from(days))?;
    if minutes != 0 {
        const MINUTES_PER_DAY: i64 = 24 * 60;
        let time = spec.time.unwrap_or(default_time);
        // In 64 bits (no overflow for any `minutes`): the time wraps into the day, whole days carry.
        let total = i64::from(time.hour()) * 60 + i64::from(time.minute()) + i64::from(minutes);
        let in_day = total.rem_euclid(MINUTES_PER_DAY);
        out.date = day_after(out.date, (total - in_day) / MINUTES_PER_DAY)?;
        out.time = make_time(in_day / 60, in_day % 60);
    }
    Some(out)
}

/// The recurrence rule of a 🔁 token (`tok` found in `masked`) and where its text ends: the whole
/// value when it parses, else the longest run of leading words that does ("co tydzień" of
/// "co tydzień kupić mleko"); `None` when no rule starts there (the token is text).
pub fn recurrence_prefix(masked: &str, tok: &Token) -> Option<(RecurrenceRule, usize)> {
    let (vf, vt) = (tok.value_from?, tok.value_to?);
    if vt <= vf {
        return None;
    }
    let value = masked.get(vf..vt)?;
    if let Some(rule) = parse_recurrence(value) {
        return Some((rule, vt));
    }
    // Ends of the leading words (at most a dozen: no rule is longer).
    const MAX_RULE_WORDS: usize = 12;
    let mut ends: Vec<usize> = Vec::new();
    let mut in_word = false;
    for (i, c) in value.char_indices() {
        if c.is_whitespace() {
            if in_word {
                ends.push(i);
                if ends.len() >= MAX_RULE_WORDS {
                    break;
                }
            }
            in_word = false;
        } else {
            in_word = true;
        }
    }
    if in_word && ends.len() < MAX_RULE_WORDS {
        ends.push(value.len());
    }
    for &end in ends.iter().rev() {
        // "co tydzień, kupić" → "co tydzień": punctuation glued to the last word is not rule text.
        let candidate = value[..end].trim_end_matches([',', ';', ':']);
        if let Some(rule) = parse_recurrence(candidate) {
            return Some((rule, vf + candidate.len()));
        }
    }
    None
}

/// The 🔁 rule at `[from, to)` becomes `rule` (any phrasing, written canonical — "co tydzień" →
/// "every week"; text that is no rule is written as given); "" removes the rule (with one adjacent
/// space; text after the rule stays). No rule there: unchanged.
pub fn set_recurrence_at(body: &str, from: usize, to: usize, rule: &str) -> String {
    let Some(t) = token_at(body, from, to).filter(|t| t.kind == TokenKind::Recurrence) else {
        return body.to_string();
    };
    if rule.trim().is_empty() {
        return replace_token_range(body, t.from, t.to, "");
    }
    let (Some(vf), Some(vt)) = (t.value_from, t.value_to) else {
        return body.to_string();
    };
    // The emoji (and its spacing) stay as written; only the rule's text changes.
    format!("{}{}{}", &body[..vf], written_rule(rule), &body[vt..])
}

/// The block's 🔁 rule (on its first line) becomes `rule` as [`set_recurrence_at`] writes it,
/// added at the end of the first line when the block has none; "" removes it. The same rule in
/// another phrasing ("co tydzień" for "every week") leaves the body unchanged.
pub fn set_block_recurrence(body: &str, rule: &str) -> String {
    if let Some((from, to)) = find_first_line_token(body, TokenKind::Recurrence) {
        // The rule at the start of the token's text (text after it stays), else the whole token.
        if let Some(t) = token_at(body, from, to) {
            // The same rule (in any phrasing: "co tydzień" is "every week"): written as it was.
            let canonical = canonical_recurrence(rule);
            if !canonical.is_empty() && canonical == t.canonical {
                return body.to_string();
            }
            return set_recurrence_at(body, t.from, t.to, rule);
        }
        let token = if rule.trim().is_empty() {
            String::new()
        } else {
            format!("🔁 {}", written_rule(rule))
        };
        return replace_token_range(body, from, to, &token);
    }
    if rule.trim().is_empty() {
        return body.to_string();
    }
    set_first_line_token(
        body,
        TokenKind::Recurrence,
        &format!("🔁 {}", written_rule(rule)),
        false,
    )
}

/// The block's 🔁 rule (the first on its first line) as the menus show it: the canonical rule at
/// the start of the token's text ("every week" of "🔁 co tydzień kupić mleko"), else the token's
/// text as written; "" when the block has none.
pub fn block_recurrence(body: &str) -> String {
    let Some(token) = first_line_token(body, |k| k == TokenKind::Recurrence) else {
        return String::new();
    };
    if let Some(t) = token_at(body, token.from, token.to) {
        return t.canonical;
    }
    rule_text(body, &mask_inline_code(first_line_of(body)), &token)
}

/// The block's priority (the first on its first line, emoji or Logseq `[#A]`) and whether it is a
/// Logseq one; `(None, false)` when it has none.
pub fn block_priority(body: &str) -> (Priority, bool) {
    first_line_token(body, is_priority_kind).map_or((Priority::None, false), |t| {
        (t.priority, t.kind == TokenKind::LogseqPriority)
    })
}

/// "highest", "high", "medium", "low", "lowest"; "" for none.
pub fn priority_name(priority: Priority) -> &'static str {
    match priority {
        Priority::Highest => "highest",
        Priority::High => "high",
        Priority::Medium => "medium",
        Priority::Low => "low",
        Priority::Lowest => "lowest",
        Priority::None => "",
    }
}

/// The priority named `name` ([`priority_name`]); unknown: None.
pub fn priority_from_name(name: &str) -> Priority {
    [
        Priority::Highest,
        Priority::High,
        Priority::Medium,
        Priority::Low,
        Priority::Lowest,
    ]
    .into_iter()
    .find(|&p| priority_name(p) == name)
    .unwrap_or(Priority::None)
}

/// The priority at `[from, to)` becomes `priority`: an emoji token gets the emoji of the new one,
/// a Logseq `[#A]` / `[#B]` / `[#C]` stays Logseq (highest and high → A, medium → B, low and
/// lowest → C); None removes the token. No priority there: unchanged.
pub fn set_priority_at(body: &str, from: usize, to: usize, priority: Priority) -> String {
    let Some(t) = token_at(body, from, to).filter(|t| is_priority_kind(t.kind)) else {
        return body.to_string();
    };
    if priority == Priority::None {
        return replace_token_range(body, t.from, t.to, "");
    }
    if t.kind == TokenKind::LogseqPriority {
        let letter = if priority >= Priority::High {
            'A'
        } else if priority == Priority::Medium {
            'B'
        } else {
            'C'
        };
        return format!("{}[#{letter}]{}", &body[..t.from], &body[t.to..]);
    }
    format!(
        "{}{}{}",
        &body[..t.from],
        priority_emoji(priority),
        &body[t.to..]
    )
}

/// The block's priority (the first one on its first line, emoji or Logseq) set as
/// [`set_priority_at`] does; a block without one gets the emoji appended to its first line.
pub fn set_block_priority(body: &str, priority: Priority) -> String {
    if let Some(t) = first_line_token(body, is_priority_kind) {
        return set_priority_at(body, t.from, t.to, priority);
    }
    if priority == Priority::None {
        return body.to_string();
    }
    set_first_line_token(body, TokenKind::Priority, priority_emoji(priority), false)
}

/// A wiki link to a daily note (`[[2026-10-20]]`, `[[20.10.2026|wtorek]]`, `![[2026-10-20]]`;
/// [`journal_date_from_link_target`] decides): its day, range and target as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalLinkMatch {
    pub date: Date,
    pub from: usize,
    pub to: usize,
    pub target: String,
}

/// The journal link at `[from, to)` of `body`, or `None`.
pub fn journal_link_at(
    body: &str,
    from: usize,
    to: usize,
    config: &VaultConfig,
) -> Option<JournalLinkMatch> {
    if !valid_range(body, from, to) {
        return None;
    }
    extract_inline(body, 0, 0)
        .links
        .into_iter()
        .find_map(|link| {
            if !matches!(link.kind, LinkKind::Wiki | LinkKind::Embed)
                || link.from < from
                || link.to > to
            {
                return None;
            }
            let date = journal_date_from_link_target(&link.target, config)?;
            Some(JournalLinkMatch {
                date,
                from: link.from,
                to: link.to,
                target: link.target,
            })
        })
}

/// The journal link at `[from, to)` names `date` instead: only the date part of its target changes
/// (written in the format it was written in: the vault's `journal_file_format`, "yyyy-MM-dd" or
/// "yyyy_MM_dd"; a folder or ".md" kept) — `|alias`, `#heading`, `#^id` and a leading `!` stay.
/// No journal link there: unchanged.
pub fn set_journal_link_date(
    body: &str,
    from: usize,
    to: usize,
    date: Date,
    config: &VaultConfig,
) -> String {
    let Some(link) = journal_link_at(body, from, to, config) else {
        return body.to_string();
    };
    if link.target.is_empty() {
        return body.to_string();
    }
    let Some(open) = body[link.from..].find("[[").map(|p| link.from + p) else {
        return body.to_string();
    };
    if open >= link.to {
        return body.to_string();
    }
    let Some(at) = body[open + 2..].find(&link.target).map(|p| open + 2 + p) else {
        return body.to_string();
    };
    if at + link.target.len() > link.to {
        return body.to_string();
    }
    let target = retargeted_day(&link.target, link.date, date, config).unwrap_or_else(|| {
        paths::page_title(&journal_path_for_date(date, config, QtLocale::C)).to_string()
    });
    format!("{}{target}{}", &body[..at], &body[at + link.target.len()..])
}

/// What the token edits need besides the text (they never read the clock).
#[derive(Debug, Clone, PartialEq)]
pub struct TokenEditContext {
    pub today: Date,
    pub default_reminder_time: Time,
    pub config: VaultConfig,
}

impl TokenEditContext {
    /// `today`, the default reminder time 09:00 and the default vault configuration.
    pub fn new(today: Date) -> Self {
        TokenEditContext {
            today,
            default_reminder_time: Time::constant(9, 0, 0, 0),
            config: VaultConfig::default(),
        }
    }
}

/// One edit of a token menu on the token (or journal link) at `[from, to)` of `body`; `a` and `b`
/// are the action's arguments:
///
/// | action | |
/// |---|---|
/// | `set` | a: "YYYY-MM-DD[ HH:mm]" — a date token's or reminder's value, a journal link's day; "" removes a date token |
/// | `move` | to today + a days (the time kept) |
/// | `shift` | a days and b minutes later ([`shifted_spec`]; a reminder without a time starts from the default reminder time) |
/// | `alarm` | a reminder becomes an alarm (a: true) or a plain reminder |
/// | `reminder` | a reminder gets a ("YYYY-MM-DD HH:mm") and b { alarm, recurrence? }: the reminder dialog — `recurrence` (when present) is the block's 🔁 rule; any other date token (📅 ⏳ …) is replaced by that reminder |
/// | `addReminder` | a reminder at a, an alarm with b { alarm: true }, written right after a date token or reminder, which stays |
/// | `remove` | the token goes (with one adjacent space) |
/// | `recurrence` | a 🔁 rule becomes a ([`set_recurrence_at`]; "" removes it) |
/// | `priority` | a priority becomes a (a priority name, "" removes it) |
/// | `blockRecurrence` | the block's 🔁 rule becomes a |
/// | `blockPriority` | the block's priority becomes a |
///
/// Unknown actions, invalid arguments or a range that holds no such token: `body` unchanged.
pub fn apply_token_action(
    body: &str,
    from: usize,
    to: usize,
    action: &str,
    a: &Value,
    b: &Value,
    context: &TokenEditContext,
) -> String {
    if action == "blockRecurrence" {
        return set_block_recurrence(body, &a.to_qstring());
    }
    if action == "blockPriority" {
        return set_block_priority(body, priority_from_name(&a.to_qstring()));
    }
    let Some(t) = token_at(body, from, to) else {
        // A link to a daily note: the date menu of `[[2026-10-20]]`.
        let Some(link) = journal_link_at(body, from, to, &context.config) else {
            return body.to_string();
        };
        let day = match action {
            "set" => spec_from(a).map(|s| s.date),
            "move" => day_after(context.today, i64::from(to_int(a))),
            "shift" => day_after(link.date, i64::from(to_int(a))),
            _ => None,
        };
        return day.map_or_else(
            || body.to_string(),
            |day| set_journal_link_date(body, from, to, day, &context.config),
        );
    };
    if t.has_date() {
        let reminder = is_reminder_kind(t.kind);
        if action == "remove" || (action == "set" && a.to_qstring().trim().is_empty()) {
            return replace_token_range(body, t.from, t.to, "");
        }
        let with_spec = |spec: Option<DateSpec>| {
            spec.map_or_else(
                || body.to_string(),
                |spec| set_token_date(body, from, to, &spec),
            )
        };
        let Some(spec) = t.spec() else {
            return body.to_string();
        };
        return match action {
            "set" => with_spec(spec_from(a)),
            "move" => with_spec(
                day_after(context.today, i64::from(to_int(a))).map(|d| DateSpec::new(d, t.time)),
            ),
            "shift" => with_spec(shifted_spec(
                &spec,
                to_int(a),
                to_int(b),
                context.default_reminder_time,
            )),
            "alarm" if reminder => set_reminder_alarm(body, from, to, to_bool(a)),
            // The date dialog's "+": a separate reminder right after the token, which stays.
            "addReminder" => {
                let Some(at) = spec_from(a) else {
                    return body.to_string();
                };
                let alarm = to_map(b).get("alarm").is_some_and(to_bool);
                format!(
                    "{} {}{}",
                    &body[..t.to],
                    format_reminder_token(&at, alarm),
                    &body[t.to..]
                )
            }
            // (A date token too: it becomes the reminder — the date dialog's "Reminder" / "Alarm".)
            "reminder" => {
                let Some(at) = spec_from(a) else {
                    return body.to_string();
                };
                let options = to_map(b);
                let alarm = options.get("alarm").is_some_and(to_bool);
                let mut out =
                    replace_token_range(body, t.from, t.to, &format_reminder_token(&at, alarm));
                if let Some(rule) = options.get("recurrence") {
                    out = set_block_recurrence(&out, &rule.to_qstring());
                }
                out
            }
            _ => body.to_string(),
        };
    }
    if t.kind == TokenKind::Recurrence {
        return match action {
            "recurrence" => set_recurrence_at(body, from, to, &a.to_qstring()),
            "remove" => set_recurrence_at(body, from, to, ""),
            _ => body.to_string(),
        };
    }
    match action {
        "priority" => set_priority_at(body, from, to, priority_from_name(&a.to_qstring())),
        "remove" => set_priority_at(body, from, to, Priority::None),
        _ => body.to_string(),
    }
}

/// A token named across copies of its block (see the module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenRef {
    /// Reminder for `⏰`, `⏰!` and `(@…)` alike, Priority for emoji and Logseq priorities.
    pub kind: TokenKind,
    /// Dates and reminders: the written value as `DateSpec` writes it ("2026-10-20 09:00"); 🔁:
    /// `recurrence_of` the whole token; priorities: [`priority_name`].
    pub value: String,
    /// Which of the block's tokens of that kind and value it is (0 = the first).
    pub ordinal: usize,
    /// Reminders written without a time also match `value` with this time (the index fills in the
    /// default reminder time); `None`: only the written value matches.
    pub default_time: Option<Time>,
}

/// The [`TokenRef`] of the token [`token_at`] finds at `[from, to)`; `None` when there is none.
pub fn token_ref_at(body: &str, from: usize, to: usize) -> Option<TokenRef> {
    let t = token_at(body, from, to)?;
    let all = menu_tokens(body);
    let at = all.iter().position(|m| m.from == t.from)?;
    let kind = ref_kind(all[at].token.kind);
    let value = all[at].value.clone();
    // Which of the equal ones it is: the menu tokens are in order.
    let ordinal = all[..at]
        .iter()
        .filter(|before| ref_kind(before.token.kind) == kind && before.value == value)
        .count();
    Some(TokenRef {
        kind,
        value,
        ordinal,
        default_time: None,
    })
}

/// Where the token `r` names is in `body` now: its chip range (a 🔁 rule's ends with the rule);
/// `None` when the body has no such token.
pub fn find_token_ref(body: &str, r: &TokenRef) -> Option<(usize, usize)> {
    menu_tokens(body)
        .into_iter()
        .filter(|m| ref_matches(r, m))
        .nth(r.ordinal)
        .map(|m| (m.from, m.to))
}

// ---- edits of a block in a whole file's text ----------------------------------------------------

/// The file's line `line` (lines split at '\n', a '\r' before it not part of the line) when it
/// ends with `tail`: its range `[from, to)`.
fn line_ending_with(content: &str, line: usize, tail: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    for _ in 0..line {
        from += content[from..].find('\n')? + 1;
    }
    let mut to = content[from..]
        .find('\n')
        .map_or(content.len(), |p| from + p);
    if to > from && content.as_bytes()[to - 1] == b'\r' {
        to -= 1;
    }
    content[from..to].ends_with(tail).then_some((from, to))
}

/// The block on `line` of `doc` when tokens are its text (list items, paragraphs, headings,
/// quotes and callouts — not code, tables, HTML, frontmatter or a fence inside a list item).
fn token_block_at(doc: &BlockDocument, line: usize) -> Option<usize> {
    let i = doc.index_at_line(line)?;
    let e = doc.at(i);
    let text = matches!(
        e.kind,
        BlockKind::ListItem
            | BlockKind::Paragraph
            | BlockKind::Heading
            | BlockKind::Quote
            | BlockKind::Callout
    );
    (text && e.lang.is_empty()).then_some(i)
}

/// `content` with block `i` of `doc` (parsed from it) given the body `edited`, written into the
/// file line by line as it stands — indentation, markers and line endings untouched: one changed
/// line of the body (only its changed run replaced), or one line below the first removed (a token
/// alone on it, [`replace_token_range`]) — the file's line goes with its line ending.
fn with_edited_body(content: &str, doc: &mut BlockDocument, i: usize, edited: &str) -> String {
    let body = doc.at(i).body.clone();
    if edited == body {
        return content.to_string();
    }
    let old_lines: Vec<&str> = body.split('\n').collect();
    let new_lines: Vec<&str> = edited.split('\n').collect();
    // The body's first changed line.
    let mut k = 0;
    while k < old_lines.len() && k < new_lines.len() && old_lines[k] == new_lines[k] {
        k += 1;
    }
    let line_changed = old_lines.len() == new_lines.len()
        && k < old_lines.len()
        && old_lines[k + 1..] == new_lines[k + 1..];
    let line_removed =
        new_lines.len() + 1 == old_lines.len() && k > 0 && old_lines[k + 1..] == new_lines[k..];
    // The file's line of that body line: it ends with it (cannot fail for tokens; kept safe).
    let span = if line_changed || line_removed {
        line_ending_with(content, doc.at(i).line + k, old_lines[k])
    } else {
        None
    };
    if let Some((_, end)) = span
        && line_changed
    {
        let (before, after) = (old_lines[k].as_bytes(), new_lines[k].as_bytes());
        let mut p = 0;
        while p < before.len() && p < after.len() && before[p] == after[p] {
            p += 1;
        }
        // (Equal bytes before `p`: a boundary of one line is one of the other.)
        while !old_lines[k].is_char_boundary(p) {
            p -= 1;
        }
        let mut q = 0;
        while q < before.len() - p
            && q < after.len() - p
            && before[before.len() - 1 - q] == after[after.len() - 1 - q]
        {
            q += 1;
        }
        while !old_lines[k].is_char_boundary(before.len() - q) {
            q -= 1;
        }
        let at = end - before.len() + p;
        return format!(
            "{}{}{}",
            &content[..at],
            &new_lines[k][p..after.len() - q],
            &content[at + before.len() - p - q..]
        );
    }
    if let Some((start, end)) = span {
        // A line removed.
        if let Some(nl) = content[end..].find('\n') {
            return format!("{}{}", &content[..start], &content[end + nl + 1..]);
        }
        // The file's last line, without a line ending: the one before it goes instead.
        let mut prev = start.saturating_sub(1); // the previous line's '\n'
        if prev > 0 && content.as_bytes()[prev - 1] == b'\r' {
            prev -= 1;
        }
        return content[..prev].to_string();
    }
    // Not one line of the file as it stands (cannot happen for tokens; kept safe): the block's
    // body as the editor writes it.
    doc.set_body(i, edited);
    doc.text()
}

/// [`apply_token_action`] on the token `r` names in the block on `line` (0-based) of a whole
/// file's `content`. Only the edited line changes, byte for byte apart from the token (its line
/// ending, indentation and every other line kept); a line the token stood alone on goes as a
/// whole. `content` unchanged when the line holds no block, the block has no such token or the
/// action changes nothing.
pub fn edit_block_token(
    content: &str,
    line: usize,
    r: &TokenRef,
    action: &str,
    a: &Value,
    b: &Value,
    context: &TokenEditContext,
) -> String {
    let mut doc = BlockDocument::new(content);
    let Some(i) = token_block_at(&doc, line) else {
        return content.to_string();
    };
    let body = doc.at(i).body.clone();
    let Some((from, to)) = find_token_ref(&body, r) else {
        return content.to_string();
    };
    let edited = apply_token_action(&body, from, to, action, a, b, context);
    with_edited_body(content, &mut doc, i, &edited)
}

/// [`set_first_line_token`] on the block on `line` (0-based) of a whole file's `content`: the
/// first token of `kind` on the block's first line replaced by `token` (removed when it is empty),
/// or `token` appended to that line (before a trailing block id) — always appended with `append`
/// (another reminder). Written like [`edit_block_token`]: only that line's changed run, everything
/// else byte for byte. `content` unchanged when the line holds no block whose text has tokens
/// (code, a table, …) or nothing changes.
pub fn set_block_token(
    content: &str,
    line: usize,
    kind: TokenKind,
    token: &str,
    append: bool,
) -> String {
    let mut doc = BlockDocument::new(content);
    let Some(i) = token_block_at(&doc, line) else {
        return content.to_string();
    };
    let edited = set_first_line_token(&doc.at(i).body, kind, token, append);
    with_edited_body(content, &mut doc, i, &edited)
}
