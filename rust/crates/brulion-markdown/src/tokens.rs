//! Metadata tokens (`tokens.h`, `tokens_p.h`; docs/SYNTAX.md §4–6): Obsidian Tasks emoji
//! signifiers, Brulion reminders (`⏰`, `⏰!`), obsidian-reminder `(@date)`, Logseq priorities
//! `[#A]` and planning items (`SCHEDULED: <…>`, `DEADLINE: <…>`), block ids (` ^abc123`).
//!
//! Token detection runs on *masked* text (code spans / comments blanked, [`crate::lines::mask_inline`]),
//! so tokens inside inline code are ignored; offsets (UTF-8 bytes) are valid in the original text.
//!
//! # Differences from the C++
//!
//! * `Token::valueFrom` / `valueTo` of `-1` and an invalid `QDate` are `None`.
//! * [`reminder_chip_label`] takes `Option<&DateSpec>` (the C++'s invalid spec is `None`).
//! * [`remove_ranges`] moves a range end that falls inside a character to that character's
//!   boundary (start down, end up); the C++ would cut a surrogate pair. Ranges from
//!   [`find_tokens`] always lie on boundaries, so this never shows there.
//! * `codePointAt` is not needed: Rust walks characters.

use brulion_dates::{
    Date, DateSpec, Time, UiLocale, canonical_recurrence, format_human, parse_clock_time,
    parse_iso_date,
};
use brulion_text::split_lines;
use brulion_util::unicode::is_letter_or_number;

use crate::lines::{
    MaskOptions, Range, byte_at, char_at, indent_of, is_ascii_digit, is_ascii_letter,
    is_line_break, is_space_or_tab, is_task_id_char, mask_inline, trim_end, trim_end_blanks,
};
use crate::types::Priority;

// Emoji signifiers written by Brulion (Obsidian Tasks compatible) — SYNTAX §5-6 (`tokens::`).
pub const DUE: &str = "📅";
pub const SCHEDULED: &str = "⏳";
pub const START: &str = "🛫";
pub const CREATED: &str = "➕";
pub const DONE: &str = "✅";
pub const CANCELLED: &str = "❌";
pub const RECURRENCE: &str = "🔁";
pub const REMINDER: &str = "⏰";
pub const ALARM: &str = "⏰!";
/// Obsidian Tasks task id / dependency / on-completion signifiers (recognised and stripped).
pub const TASK_ID: &str = "🆔";
pub const DEPENDS_ON: &str = "⛔";
pub const ON_COMPLETION: &str = "🏁";
pub const PRIORITY_HIGHEST: &str = "🔺";
pub const PRIORITY_HIGH: &str = "⏫";
pub const PRIORITY_MEDIUM: &str = "🔼";
pub const PRIORITY_LOW: &str = "🔽";
pub const PRIORITY_LOWEST: &str = "⏬";

/// Emoji of a priority (empty for [`Priority::None`]).
pub fn priority_emoji(priority: Priority) -> &'static str {
    match priority {
        Priority::Highest => PRIORITY_HIGHEST,
        Priority::High => PRIORITY_HIGH,
        Priority::Medium => PRIORITY_MEDIUM,
        Priority::Low => PRIORITY_LOW,
        Priority::Lowest => PRIORITY_LOWEST,
        Priority::None => "",
    }
}

/// The kind of a [`Token`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TokenKind {
    /// 📅 (also 📆, 🗓)
    #[default]
    Due,
    /// ⏳ (also ⌛)
    Scheduled,
    /// 🛫
    Start,
    /// ➕
    Created,
    /// ✅
    Done,
    /// ❌
    Cancelled,
    /// 🔁 rule text
    Recurrence,
    /// 🔺 ⏫ 🔼 🔽 ⏬
    Priority,
    /// ⏰ / ⏰!
    Reminder,
    /// (@2026-10-15 09:00)
    ReminderCompat,
    /// 🆔 id
    TaskId,
    /// ⛔ id1,id2
    DependsOn,
    /// 🏁 delete
    OnCompletion,
    /// [#A] [#B] [#C]
    LogseqPriority,
    /// SCHEDULED: <…> / DEADLINE: <…>
    Planning,
}

/// A metadata token. Offsets are byte offsets in the scanned string.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Token {
    pub kind: TokenKind,
    /// Start of the whole token (emoji / bracket).
    pub from: usize,
    /// End of the whole token (exclusive).
    pub to: usize,
    /// Value range inside the token: date(-time), rule, id(s); `None` for priorities.
    pub value_from: Option<usize>,
    pub value_to: Option<usize>,
    /// Date tokens, reminders and planning items.
    pub date: Option<Date>,
    /// Optional wall-clock time after the date.
    pub time: Option<Time>,
    /// Rule text (Recurrence), ids (TaskId, DependsOn), action (OnCompletion), the date's text.
    pub value: String,
    /// Recurrence: canonical English rule; empty when unparseable.
    pub canonical: String,
    /// `⏰!`
    pub alarm: bool,
    /// Priority / LogseqPriority.
    pub priority: Priority,
    /// Planning: Due (DEADLINE) or Scheduled (SCHEDULED).
    pub field: TokenKind,
    /// Planning: Logseq repeater such as "+1w" or ".+1d".
    pub repeater: String,
}

impl Token {
    /// The token's date and time (`None` for tokens without a date).
    pub fn spec(&self) -> Option<DateSpec> {
        self.date.map(|date| DateSpec {
            date,
            time: self.time,
        })
    }

    /// Due, Scheduled, Start, Created, Done, Cancelled, Reminder, ReminderCompat or Planning.
    pub fn has_date(&self) -> bool {
        matches!(
            self.kind,
            TokenKind::Due
                | TokenKind::Scheduled
                | TokenKind::Start
                | TokenKind::Created
                | TokenKind::Done
                | TokenKind::Cancelled
                | TokenKind::Reminder
                | TokenKind::ReminderCompat
                | TokenKind::Planning
        )
    }
}

/// A Logseq timestamp `<2026-10-15 Thu 10:00 .+1w>` (the text between the angle brackets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogseqTimestamp {
    pub date: Date,
    pub time: Option<Time>,
    /// "+1w", "++2d", ".+1m" or empty.
    pub repeater: String,
}

/// A block id (` ^abc-123`) at the end of a single line: the id and the range to remove
/// (including the whitespace before the caret).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockIdMatch {
    pub id: String,
    pub from: usize,
    pub to: usize,
}

// --- internal helpers (tokens_p.h) ---------------------------------------------------------------

/// Internal: remove `[from, to)` ranges from `text`, also dropping the whitespace that separated
/// each removed range from the preceding text (or, at a line start, the whitespace after it), so
/// "a 📅 2026-10-15 b" becomes "a b". Ranges may be unsorted; overlapping ranges are merged.
pub fn remove_ranges(text: &str, mut ranges: Vec<Range>) -> String {
    if ranges.is_empty() {
        return text.to_string();
    }
    ranges.sort_unstable();
    let b = text.as_bytes();
    let n = text.len();
    let mut out = String::with_capacity(n);
    let mut last = 0;
    for &(rf, rt) in &ranges {
        let mut from = floor_boundary(text, rf.clamp(last, n));
        if from < last {
            from = last;
        }
        let mut to = ceil_boundary(text, rt.clamp(from, n));
        if to <= last {
            continue;
        }
        while from > last && is_space_or_tab(b[from - 1]) {
            from -= 1;
        }
        let at_line_start = from == 0 || is_line_break(b[from - 1]);
        if at_line_start {
            while to < n && is_space_or_tab(b[to]) {
                to += 1;
            }
        }
        out.push_str(&text[last..from]);
        last = to;
    }
    out.push_str(&text[last..]);
    out
}

fn floor_boundary(s: &str, mut i: usize) -> usize {
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_boundary(s: &str, mut i: usize) -> usize {
    while !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

// --- the scanner ---------------------------------------------------------------------------------

const VARIATION_SELECTOR_16: char = '\u{FE0F}';

/// The kind of a date token's signifier (reminders included).
fn date_emoji_kind(c: char) -> Option<TokenKind> {
    Some(match c {
        '📅' | '📆' | '🗓' => TokenKind::Due,
        '⏳' | '⌛' => TokenKind::Scheduled,
        '🛫' => TokenKind::Start,
        '➕' => TokenKind::Created,
        '✅' => TokenKind::Done,
        '❌' => TokenKind::Cancelled,
        '⏰' => TokenKind::Reminder,
        _ => return None,
    })
}

fn priority_of_emoji(c: char) -> Priority {
    match c {
        '🔺' => Priority::Highest,
        '⏫' => Priority::High,
        '🔼' => Priority::Medium,
        '🔽' => Priority::Low,
        '⏬' => Priority::Lowest,
        _ => Priority::None,
    }
}

/// Every character that starts a token (used to stop recurrence rules).
fn is_signifier(c: char) -> bool {
    date_emoji_kind(c).is_some()
        || priority_of_emoji(c) != Priority::None
        || matches!(c, '🔁' | '🆔' | '⛔' | '🏁')
}

fn is_block_id_char(c: u8) -> bool {
    is_ascii_letter(c) || is_ascii_digit(c) || c == b'-'
}

/// Can a token start with the character whose first byte is `b`? Every signifier is at U+2000 or
/// above (UTF-8 lead byte 0xE2 or more).
#[inline]
fn may_start_token(b: u8) -> bool {
    b >= 0xE2 || b == b'(' || b == b'[' || b == b'S' || b == b'D'
}

fn skip_blanks(s: &str, mut i: usize) -> usize {
    while is_space_or_tab(byte_at(s, i)) {
        i += 1;
    }
    i
}

/// Position after an optional variation selector at `i`.
fn skip_variation_selector(s: &str, i: usize) -> usize {
    if char_at(s, i) == VARIATION_SELECTOR_16 {
        i + VARIATION_SELECTOR_16.len_utf8()
    } else {
        i
    }
}

/// "YYYY-MM-DD" shape at `p` (digits and dashes only; validity checked separately).
fn is_date_shape_at(s: &str, p: usize) -> bool {
    let Some(d) = s.as_bytes().get(p..p + 10) else {
        return false;
    };
    d.iter().enumerate().all(|(k, &c)| {
        if k == 4 || k == 7 {
            c == b'-'
        } else {
            is_ascii_digit(c)
        }
    })
}

/// `\d{1,2}:\d{2}` at `p`: the end position.
fn clock_end_at(s: &str, p: usize) -> Option<usize> {
    let mut i = p;
    while i - p < 2 && is_ascii_digit(byte_at(s, i)) {
        i += 1;
    }
    if i == p
        || byte_at(s, i) != b':'
        || !is_ascii_digit(byte_at(s, i + 1))
        || !is_ascii_digit(byte_at(s, i + 2))
    {
        return None;
    }
    Some(i + 3)
}

fn is_digit_or_colon(c: u8) -> bool {
    is_ascii_digit(c) || c == b':'
}

/// A date with an optional time at `p`: `DATE(?:(?:[ \t]+|T)(\d{1,2}:\d{2}))?(?![\d:])`.
struct DateTimeMatch {
    end: usize,
    time: Option<Range>,
}

fn match_date_time(s: &str, p: usize) -> Option<DateTimeMatch> {
    if !is_date_shape_at(s, p) {
        return None;
    }
    let date_end = p + 10;
    let t = if byte_at(s, date_end) == b'T' {
        Some(date_end + 1)
    } else if is_space_or_tab(byte_at(s, date_end)) {
        Some(skip_blanks(s, date_end))
    } else {
        None
    };
    if let Some(t) = t
        && let Some(t_end) = clock_end_at(s, t)
        && !is_digit_or_colon(byte_at(s, t_end))
    {
        return Some(DateTimeMatch {
            end: t_end,
            time: Some((t, t_end)),
        });
    }
    if is_digit_or_colon(byte_at(s, date_end)) {
        return None;
    }
    Some(DateTimeMatch {
        end: date_end,
        time: None,
    })
}

/// Fill the date / time fields of a date-like token; false when the date is invalid.
fn fill_date(tok: &mut Token, s: &str, date_from: usize, m: &DateTimeMatch) -> bool {
    let text = &s[date_from..date_from + 10];
    let Some(date) = parse_iso_date(text) else {
        return false;
    };
    tok.date = Some(date);
    tok.value = text.to_string();
    tok.value_from = Some(date_from);
    tok.value_to = Some(m.end);
    tok.to = m.end;
    if let Some((tf, tt)) = m.time {
        if let Some(time) = parse_clock_time(&s[tf..tt]) {
            tok.time = Some(time);
        } else {
            // Invalid time ("25:00"): the token ends after the date, the rest stays text.
            tok.to = date_from + 10;
            tok.value_to = Some(tok.to);
        }
    }
    true
}

/// Where a recurrence rule text ends: the next token, a tag, a trailing block id, a comment,
/// a planning keyword or a line break.
fn recurrence_stop(s: &str, from: usize) -> usize {
    let b = s.as_bytes();
    let n = b.len();
    let mut k = from;
    while k < n {
        let c = b[k];
        if c >= 0x80 {
            let ch = char_at(s, k);
            if is_signifier(ch) {
                return k;
            }
            k += ch.len_utf8();
            continue;
        }
        if is_line_break(c) {
            return k;
        }
        match c {
            b'(' => {
                // \(@\d{4}-
                if byte_at(s, k + 1) == b'@'
                    && (k + 2..k + 6).all(|j| is_ascii_digit(byte_at(s, j)))
                    && byte_at(s, k + 6) == b'-'
                {
                    return k;
                }
            }
            b'[' => {
                if byte_at(s, k + 1) == b'#'
                    && matches!(byte_at(s, k + 2), b'A' | b'B' | b'C')
                    && byte_at(s, k + 3) == b']'
                {
                    return k;
                }
            }
            b' ' | b'\t' => {
                let next = byte_at(s, k + 1);
                if next == b'#' {
                    // A tag: `#` and a letter or number (Letter_* / Number_* categories), `_` or `[`.
                    let ch = char_at(s, k + 2);
                    if is_letter_or_number(ch) || ch == '_' || ch == '[' {
                        return k;
                    }
                } else if next == b'^' {
                    let mut j = k + 2;
                    while is_block_id_char(byte_at(s, j)) {
                        j += 1;
                    }
                    if j > k + 2 {
                        j = skip_blanks(s, j);
                        if j == n || is_line_break(b[j]) {
                            return k;
                        }
                    }
                }
            }
            b'%' if byte_at(s, k + 1) == b'%' => return k,
            b'S' if s[k..].starts_with("SCHEDULED:") => return k,
            b'D' if s[k..].starts_with("DEADLINE:") => return k,
            _ => {}
        }
        k += 1;
    }
    n
}

fn recurrence_token(s: &str, from: usize, emoji_end: usize) -> Token {
    let end = recurrence_stop(s, emoji_end);
    let raw = &s[emoji_end..end];
    let value = raw.trim();
    let lead = if value.is_empty() {
        0
    } else {
        raw.len() - raw.trim_start().len()
    };
    let value_from = emoji_end + lead;
    let value_to = value_from + value.len();
    Token {
        kind: TokenKind::Recurrence,
        from,
        to: if value.is_empty() {
            emoji_end
        } else {
            value_to
        },
        value_from: Some(value_from),
        value_to: Some(value_to),
        value: value.to_string(),
        canonical: if value.is_empty() {
            String::new()
        } else {
            canonical_recurrence(value)
        },
        ..Token::default()
    }
}

/// Positions cached while scanning forward (keeps hostile input linear).
#[derive(Default)]
struct ScanCache {
    /// The next '>' or line break at or after some position.
    planning_close: Option<usize>,
}

/// The first '>' or line break at or after `from` (or the string length), cached.
fn planning_close_at(s: &str, from: usize, cache: &mut ScanCache) -> usize {
    if let Some(c) = cache.planning_close
        && c >= from
    {
        return c;
    }
    let b = s.as_bytes();
    let mut close = from;
    while close < b.len() && b[close] != b'>' && !is_line_break(b[close]) {
        close += 1;
    }
    cache.planning_close = Some(close);
    close
}

/// One token starting at `i` (any kind). `next` receives the position where scanning continues
/// (past a syntactically matched but invalid token, too).
fn token_at(s: &str, i: usize, next: &mut usize, cache: &mut ScanCache) -> Option<Token> {
    let c = char_at(s, i);
    *next = i + c.len_utf8();
    match c {
        '(' => {
            // \(@(\d{4}-\d{2}-\d{2})(?:[ \t]+(\d{1,2}:\d{2}))?\)
            if byte_at(s, i + 1) != b'@' || !is_date_shape_at(s, i + 2) {
                return None;
            }
            let mut j = i + 12;
            let mut time = None;
            if is_space_or_tab(byte_at(s, j)) {
                let t = skip_blanks(s, j);
                if let Some(t_end) = clock_end_at(s, t)
                    && byte_at(s, t_end) == b')'
                {
                    time = Some((t, t_end));
                    j = t_end;
                }
            }
            if byte_at(s, j) != b')' {
                return None;
            }
            *next = j + 1;
            let mut tok = Token {
                kind: TokenKind::ReminderCompat,
                from: i,
                ..Token::default()
            };
            if !fill_date(&mut tok, s, i + 2, &DateTimeMatch { end: j, time }) {
                return None;
            }
            if time.is_some() && tok.time.is_none() {
                return None;
            }
            tok.to = j + 1;
            tok.value_to = Some(j);
            return Some(tok);
        }
        '[' => {
            let p = byte_at(s, i + 2);
            if byte_at(s, i + 1) != b'#'
                || !matches!(p, b'A' | b'B' | b'C')
                || byte_at(s, i + 3) != b']'
            {
                return None;
            }
            *next = i + 4;
            return Some(Token {
                kind: TokenKind::LogseqPriority,
                from: i,
                to: i + 4,
                priority: match p {
                    b'A' => Priority::High,
                    b'B' => Priority::Medium,
                    _ => Priority::Low,
                },
                ..Token::default()
            });
        }
        'S' | 'D' => {
            let rest = &s[i..];
            let scheduled = rest.starts_with("SCHEDULED:");
            if !scheduled && !rest.starts_with("DEADLINE:") {
                return None;
            }
            let open = skip_blanks(s, i + if scheduled { 10 } else { 9 });
            if byte_at(s, open) != b'<' {
                return None;
            }
            let close = planning_close_at(s, open + 1, cache);
            if byte_at(s, close) != b'>' {
                return None;
            }
            *next = close + 1;
            let ts = parse_logseq_timestamp(&s[open + 1..close])?;
            return Some(Token {
                kind: TokenKind::Planning,
                from: i,
                to: close + 1,
                value_from: Some(open + 1),
                value_to: Some(close),
                date: Some(ts.date),
                value: brulion_dates::iso_date(ts.date),
                time: ts.time,
                repeater: ts.repeater,
                field: if scheduled {
                    TokenKind::Scheduled
                } else {
                    TokenKind::Due
                },
                ..Token::default()
            });
        }
        _ => {}
    }

    let after_emoji = skip_variation_selector(s, i + c.len_utf8());
    if let Some(kind) = date_emoji_kind(c) {
        let alarm = kind == TokenKind::Reminder && byte_at(s, after_emoji) == b'!'; // ⏰!
        let date_from = skip_blanks(s, if alarm { after_emoji + 1 } else { after_emoji });
        let m = match_date_time(s, date_from)?;
        *next = m.end;
        let mut tok = Token {
            kind,
            from: i,
            alarm,
            ..Token::default()
        };
        return fill_date(&mut tok, s, date_from, &m).then_some(tok);
    }
    if c == '🔁' {
        let tok = recurrence_token(s, i, after_emoji);
        *next = tok.to.max(after_emoji);
        return Some(tok);
    }
    let p = priority_of_emoji(c);
    if p != Priority::None {
        *next = after_emoji;
        return Some(Token {
            kind: TokenKind::Priority,
            from: i,
            to: after_emoji,
            priority: p,
            ..Token::default()
        });
    }
    if matches!(c, '🆔' | '⛔' | '🏁') {
        let v = skip_blanks(s, after_emoji);
        let mut j = v;
        if c == '🏁' {
            while is_ascii_letter(byte_at(s, j)) {
                j += 1;
            }
        } else {
            while is_task_id_char(byte_at(s, j)) {
                j += 1;
            }
            if c == '⛔' && j > v {
                // (?:[ \t]*,[ \t]*ID)*
                loop {
                    let comma = skip_blanks(s, j);
                    if byte_at(s, comma) != b',' {
                        break;
                    }
                    let id_start = skip_blanks(s, comma + 1);
                    let mut id_end = id_start;
                    while is_task_id_char(byte_at(s, id_end)) {
                        id_end += 1;
                    }
                    if id_end == id_start {
                        break;
                    }
                    j = id_end;
                }
            }
        }
        if j == v {
            return None;
        }
        *next = j;
        return Some(Token {
            kind: match c {
                '🆔' => TokenKind::TaskId,
                '⛔' => TokenKind::DependsOn,
                _ => TokenKind::OnCompletion,
            },
            from: i,
            to: j,
            value_from: Some(v),
            value_to: Some(j),
            value: s[v..j].to_string(),
            ..Token::default()
        });
    }
    None
}

/// All metadata tokens of `masked` (a line or a block's text with code spans and comments
/// masked), in order, never overlapping. Malformed dates (`📅 2026-13-45`) are not tokens; an
/// invalid time ("25:00") is left out of the token.
pub fn find_tokens(masked: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let b = masked.as_bytes();
    if !b.iter().any(|&c| may_start_token(c)) {
        // A cheap pre-check: most text has no token. (Continuation bytes are < 0xC0, so only a
        // lead byte of a character at U+2000 or above passes.)
        return out;
    }
    let mut cache = ScanCache::default();
    let mut i = 0;
    while i < b.len() {
        if !may_start_token(b[i]) {
            i += 1;
            continue;
        }
        let here = i + char_at(masked, i).len_utf8();
        let mut next = here;
        if let Some(tok) = token_at(masked, i, &mut next, &mut cache) {
            out.push(tok);
        }
        i = next.max(here);
    }
    out
}

/// Recurrence rule of a Recurrence token: canonical form when parseable, else the raw text.
pub fn recurrence_of(token: &Token) -> &str {
    if token.canonical.is_empty() {
        &token.value
    } else {
        &token.canonical
    }
}

/// PCRE's `\s` without Unicode properties (as `QRegularExpression` by default): ASCII white space.
fn is_pcre_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// Group starts `g` of `(?:^|\s)X` in `s`, in leftmost order.
fn group_starts(s: &str) -> impl Iterator<Item = usize> + '_ {
    let b = s.as_bytes();
    (0..=b.len()).filter(move |&g| g == 0 || is_pcre_space(b[g - 1]))
}

/// `(?=\s|$)` at `p` (`s` has no trailing line break).
fn followed_by_space_or_end(s: &str, p: usize) -> bool {
    p == s.len() || is_pcre_space(byte_at(s, p))
}

/// A Logseq timestamp `<2026-10-15 Thu 10:00 .+1w>` (the text between the angle brackets).
pub fn parse_logseq_timestamp(inner: &str) -> Option<LogseqTimestamp> {
    // Trimmed: trailing whitespace changes no match below ((?=\s|$) holds either way).
    let s = inner.trim();
    if !is_date_shape_at(s, 0) {
        return None;
    }
    let date = parse_iso_date(&s[..10])?;
    let rest = &s[10..];
    // (?:^|\s)(\d{1,2}:\d{2})(?:-\d{1,2}:\d{2})?(?=\s|$)
    let time = group_starts(rest).find_map(|g| {
        let end = clock_end_at(rest, g)?;
        if byte_at(rest, end) == b'-'
            && let Some(range_end) = clock_end_at(rest, end + 1)
            && followed_by_space_or_end(rest, range_end)
        {
            return Some(&rest[g..end]);
        }
        followed_by_space_or_end(rest, end).then(|| &rest[g..end])
    });
    // (?:^|\s)(\.\+|\+\+|\+)(\d+[hdwmy])(?=\s|$), case-insensitive
    let repeater = group_starts(rest).find_map(|g| {
        let r = &rest.as_bytes()[g..];
        let marks = if r.starts_with(b".+") || r.starts_with(b"++") {
            2
        } else if r.starts_with(b"+") {
            1
        } else {
            return None;
        };
        let mut j = g + marks;
        let digits = j;
        while is_ascii_digit(byte_at(rest, j)) {
            j += 1;
        }
        if j == digits
            || !matches!(
                byte_at(rest, j).to_ascii_lowercase(),
                b'h' | b'd' | b'w' | b'm' | b'y'
            )
        {
            return None;
        }
        followed_by_space_or_end(rest, j + 1).then(|| rest[g..j + 1].to_string())
    });
    Some(LogseqTimestamp {
        date,
        time: time.and_then(parse_clock_time),
        repeater: repeater.unwrap_or_default(),
    })
}

/// A block id (` ^abc-123`) at the end of a single line: the id and the range to remove
/// (including the whitespace before the caret).
pub fn block_id_at_end(line: &str) -> Option<BlockIdMatch> {
    if !line.contains('^') {
        return None;
    }
    let trimmed = trim_end_blanks(line);
    let b = trimmed.as_bytes();
    let mut j = b.len();
    while j > 0 && is_block_id_char(b[j - 1]) {
        j -= 1;
    }
    if j == b.len() || j == 0 || b[j - 1] != b'^' {
        return None;
    }
    let caret = j - 1;
    if caret > 0 && !is_space_or_tab(b[caret - 1]) {
        return None;
    }
    Some(BlockIdMatch {
        id: trimmed[j..].to_string(),
        from: caret.saturating_sub(1),
        to: line.len(),
    })
}

/// The id when the whole line is just a block id (`  ^tbl1  `), else an empty string.
pub fn standalone_block_id(line: &str) -> &str {
    let t = trim_end_blanks(&line[indent_of(line).chars..]);
    match t.strip_prefix('^') {
        Some(id) if is_valid_block_id(id) => id,
        _ => "",
    }
}

/// True for a valid block id: one or more of `[A-Za-z0-9-]`.
pub fn is_valid_block_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(is_block_id_char)
}

/// Remove all metadata tokens (task emoji with their values, reminders, Logseq priorities and
/// planning items, block ids at line ends) from `text`. Tokens inside inline code are kept.
/// Trailing whitespace of each line and of the whole text is trimmed; line breaks are kept.
pub fn strip_tokens(text: &str) -> String {
    let masked = mask_inline(text, MaskOptions::default());
    let mut ranges: Vec<Range> = find_tokens(&masked)
        .iter()
        .map(|t| (t.from, t.to))
        .collect();
    if masked.contains('^') {
        for line in split_lines(&masked) {
            if let Some(id) = block_id_at_end(line.text) {
                ranges.push((line.start + id.from, line.start + id.to));
            }
        }
    }
    let stripped = remove_ranges(text, ranges);
    let mut out = String::with_capacity(stripped.len());
    for line in split_lines(&stripped) {
        out.push_str(trim_end(line.text));
        out.push_str(line.eol.as_str());
    }
    out.trim().to_string()
}

/// `⏰ 2026-10-15 09:00` / `⏰! 2026-10-15 06:30` (a spec without time gives `⏰ 2026-10-15`).
pub fn format_reminder_token(at: &DateSpec, alarm: bool) -> String {
    format!("{} {at}", if alarm { ALARM } else { REMINDER })
}

/// What a reminder's chip shows instead of its token (rendered text, the edited block's chip,
/// docs/UI.md): ⏰ — 🔔 for an alarm — and its local wall-clock time in words of the UI language,
/// relative to `today` ([`format_human`]): "⏰ dziś 18:00", "🔔 jutro 06:30", "⏰ pt 17 paź",
/// "⏰ Fri, Oct 17 18:00". No spec (the C++'s invalid one) gives the bell alone.
pub fn reminder_chip_label(
    at: Option<&DateSpec>,
    alarm: bool,
    locale: UiLocale,
    today: Option<Date>,
) -> String {
    let bell = if alarm { "🔔" } else { "⏰" };
    let when = at
        .map(|at| format_human(at, locale, today))
        .unwrap_or_default();
    if when.is_empty() {
        bell.to_string()
    } else {
        format!("{bell} {when}")
    }
}
