//! Pure Markdown, tag, task-syntax, template-check, journal-path, and line-ref helpers
//! matching `brulion-markdown` / `brulion-notebook` / `brulion-app-shell` without host round-trips.

use crate::dates::{civil, day_of, weekday_of};
use crate::i18n::simplify;
use crate::model::Mark;

/// Whether a tag name marks a habit check (`#nawyk` or `#habit`, ASCII case-insensitive).
pub fn is_check_tag(tag: &str) -> bool {
    tag.eq_ignore_ascii_case("nawyk") || tag.eq_ignore_ascii_case("habit")
}

/// Cleans a habit block's raw first line (`block["text"]`) into its writeable name:
/// strips a leading ATX heading prefix (`## Name` -> `Name`, keeping `#tag` intact!),
/// strips a trailing block id (` ^abc-123`), and collapses ASCII whitespace.
pub fn clean_block_def_name(raw_text: &str) -> String {
    let mut s = raw_text.trim();
    // ATX heading prefix: 1..=6 '#' followed by space or tab (never a leading `#tag`).
    let hashes = s.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) && matches!(s.as_bytes().get(hashes), Some(b' ' | b'\t')) {
        s = s[hashes..].trim_start_matches([' ', '\t']);
        // Strip optional closing ATX hashes preceded by space/tab.
        let trimmed = s.trim_end_matches([' ', '\t']);
        let without_hashes = trimmed.trim_end_matches('#');
        if without_hashes.len() < trimmed.len()
            && (without_hashes.is_empty()
                || without_hashes.ends_with(' ')
                || without_hashes.ends_with('\t'))
        {
            s = without_hashes.trim_end_matches([' ', '\t']);
        }
    }
    s = strip_trailing_block_id(s);
    simplify(s)
}

/// Strips a trailing ` ^id` block id (`[ \t]+\^[A-Za-z0-9_-]+[ \t]*$`) if present.
pub fn strip_trailing_block_id(s: &str) -> &str {
    let trimmed = s.trim_end_matches([' ', '\t']);
    let Some(caret) = trimmed.rfind('^') else {
        return s;
    };
    let id = &trimmed[caret + 1..];
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return s;
    }
    let before = &trimmed[..caret];
    if before.ends_with(' ') || before.ends_with('\t') {
        before.trim_end_matches([' ', '\t'])
    } else {
        s
    }
}

/// Extracts inline `#tag` and `#[[tag]]` names from a single line (outside inline code spans,
/// wikilinks, and comments), matching `brulion_markdown::find_tags`.
pub fn extract_inline_tags(text: &str) -> Vec<String> {
    let line = text.split(['\n', '\r']).next().unwrap_or("");
    let b = line.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut i = 0;

    while i < n {
        match b[i] {
            b'\\' => {
                i += 2;
            }
            b'`' => {
                let len = run_len(b, i, b'`');
                if let Some(close) = find_closing_backticks(b, i + len, len) {
                    i = close + len;
                } else {
                    i += len;
                }
            }
            b'%' if i + 1 < n && b[i + 1] == b'%' => {
                if let Some(close) = line[i + 2..].find("%%") {
                    i = i + 2 + close + 2;
                } else {
                    i += 2;
                }
            }
            b'<' if line[i..].starts_with("<!--") => {
                if let Some(close) = line[i + 4..].find("-->") {
                    i = i + 4 + close + 3;
                } else {
                    break;
                }
            }
            b'[' if (i == 0 || matches!(b[i - 1], b' ' | b'\t'))
                && is_logseq_priority(&line[i..]) =>
            {
                i += 4;
            }
            b'[' if i + 1 < n && b[i + 1] == b'[' => {
                if let Some(close) = line[i + 2..].find("]]") {
                    i = i + 2 + close + 2;
                } else {
                    i += 2;
                }
            }
            b'#' => {
                let prev_ok = i == 0
                    || line[..i]
                        .chars()
                        .next_back()
                        .is_some_and(|c| !is_tag_prev_blocker(c));
                if !prev_ok {
                    i += 1;
                    continue;
                }
                if line[i + 1..].starts_with("[[")
                    && let Some(close) = line[i + 3..].find("]]")
                {
                    let inner = line[i + 3..i + 3 + close].trim();
                    let inner = inner.trim_end_matches('/').trim();
                    if !inner.is_empty() && !inner.contains(['[', ']', '|']) {
                        out.push(inner.to_string());
                    }
                    i = i + 3 + close + 2;
                    continue;
                }
                let start = i + 1;
                let mut end = start;
                let mut has_non_digit = false;
                for ch in line[start..].chars() {
                    if is_tag_char(ch) {
                        if !ch.is_ascii_digit() {
                            has_non_digit = true;
                        }
                        end += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                let body = line[start..end].trim_end_matches('/');
                if !body.is_empty() && has_non_digit {
                    out.push(body.to_string());
                }
                i = end.max(i + 1);
            }
            _ => {
                i += 1;
            }
        }
    }
    out
}

fn is_tag_prev_blocker(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '/' | '#' | '&')
}

fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

fn run_len(b: &[u8], start: usize, ch: u8) -> usize {
    b[start..].iter().take_while(|&&c| c == ch).count()
}

fn find_closing_backticks(b: &[u8], mut i: usize, len: usize) -> Option<usize> {
    while i < b.len() {
        if b[i] == b'`' {
            let run = run_len(b, i, b'`');
            if run == len {
                return Some(i);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

/// Returns `true` when placing `shown` inside `- [x] {shown} #{tag} ✅ {today}` would trigger
/// Markdown task-token / comment stripping in `brulion_markdown::parse_note`, so the check would
/// NOT read back with the same text (e.g., `Leki ⏫`, `Joga 🔼`, `Bieg 🔁 every day`,
/// `Pigułka 📅 2026-12-10`, `[#A] Ważne`, `Joga %%ukryte%%`, `Siłownia 🆔 abc`).
/// Respects inline code spans (`` `...` ``) so tokens inside inline code are ignored.
pub fn has_stripped_task_syntax(shown: &str) -> bool {
    if shown.contains(['\n', '\r']) {
        return true;
    }
    let b = shown.as_bytes();
    let n = b.len();
    let mut i = 0;

    while i < n {
        // Backslash escape outside code spans.
        if b[i] == b'\\' {
            i += 2;
            continue;
        }
        // Inline code spans protect their content from task-token parsing.
        if b[i] == b'`' {
            let len = run_len(b, i, b'`');
            if let Some(close) = find_closing_backticks(b, i + len, len) {
                i = close + len;
            } else {
                i += len;
            }
            continue;
        }
        let rest = &shown[i..];

        // Obsidian comments `%%...%%` (stripped by `clean_line`).
        if let Some(after_pct) = rest.strip_prefix("%%") {
            if after_pct.contains("%%") {
                return true;
            }
            i += 2;
            continue;
        }
        // HTML comments `<!--...-->` or unclosed `<!--` (hides or swallows `#{tag}`).
        if rest.starts_with("<!--") {
            return true;
        }
        // Logseq priorities `[#A]`, `[#B]`, `[#C]` (at start or after space/tab, followed by space/tab/end).
        if b[i] == b'[' && (i == 0 || matches!(b[i - 1], b' ' | b'\t')) && is_logseq_priority(rest)
        {
            return true;
        }
        // obsidian-reminder `(@YYYY-MM-DD...)`.
        if rest.starts_with("(@") && starts_with_iso_date(&rest[2..]) {
            return true;
        }
        // Logseq planning `SCHEDULED: <...>` / `DEADLINE: <...>`.
        if (rest.starts_with("SCHEDULED:") || rest.starts_with("DEADLINE:"))
            && (i == 0 || matches!(b[i - 1], b' ' | b'\t'))
            && rest.contains('<')
            && rest.contains('>')
        {
            return true;
        }

        // Priority emojis: 🔺 ⏫ 🔼 🔽 ⏬
        if let Some(ch) = rest.chars().next() {
            if matches!(ch, '🔺' | '⏫' | '🔼' | '🔽' | '⏬') {
                return true;
            }
            // Date signifier emojis: 📅 📆 🗓 ⏳ ⌛ 🛫 ➕ ✅ ❌ (optional VS16, spaces, YYYY-MM-DD)
            if matches!(
                ch,
                '📅' | '📆' | '🗓' | '⏳' | '⌛' | '🛫' | '➕' | '✅' | '❌'
            ) {
                let after = skip_vs16_and_spaces(&rest[ch.len_utf8()..]);
                if starts_with_iso_date(after) {
                    return true;
                }
            }
            // Recurrence: 🔁 followed by non-empty rule text
            if ch == '🔁' {
                let after = skip_vs16_and_spaces(&rest[ch.len_utf8()..]);
                if !after.is_empty() {
                    return true;
                }
            }
            // Reminder: ⏰ or ⏰! followed by date or time
            if ch == '⏰' {
                let after = skip_vs16(&rest[ch.len_utf8()..]);
                let after = after.strip_prefix('!').unwrap_or(after);
                let after = after.trim_start_matches([' ', '\t']);
                if starts_with_iso_date(after) || starts_with_clock_time(after) {
                    return true;
                }
            }
            // Task id / depends on / on completion: 🆔 ⛔ 🏁 followed by non-whitespace
            if matches!(ch, '🆔' | '⛔' | '🏁') {
                let after = skip_vs16_and_spaces(&rest[ch.len_utf8()..]);
                if !after.is_empty() {
                    return true;
                }
            }
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    false
}

fn is_logseq_priority(rest: &str) -> bool {
    let rb = rest.as_bytes();
    rb.len() >= 4
        && rb[0] == b'['
        && rb[1] == b'#'
        && matches!(rb[2], b'A' | b'B' | b'C' | b'a' | b'b' | b'c')
        && rb[3] == b']'
        && (rb.len() == 4 || matches!(rb[4], b' ' | b'\t'))
}

fn skip_vs16(s: &str) -> &str {
    s.strip_prefix('\u{FE0F}').unwrap_or(s)
}

fn skip_vs16_and_spaces(s: &str) -> &str {
    skip_vs16(s).trim_start_matches([' ', '\t'])
}

fn starts_with_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
        && day_of(&s[..10]).is_some()
}

fn starts_with_clock_time(s: &str) -> bool {
    let b = s.as_bytes();
    let d1 = b.iter().take_while(|c| c.is_ascii_digit()).count();
    (d1 == 1 || d1 == 2)
        && b.get(d1) == Some(&b':')
        && b.get(d1 + 1).is_some_and(u8::is_ascii_digit)
        && b.get(d1 + 2).is_some_and(u8::is_ascii_digit)
}

/// Checks whether a page title can round-trip inside `[[title]]`.
pub fn page_title_is_valid_link(clean_title: &str) -> bool {
    !clean_title.is_empty()
        && !clean_title.contains(['[', ']', '|', '#', '\n', '\r'])
        && !clean_title.to_ascii_lowercase().ends_with(".md")
}

/// Splits `content` into raw lines (without `\r`/`\n` terminators), preserving empty interior lines
/// and stripping a single trailing empty element produced by a final line break.
pub fn split_raw_lines(content: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = content.as_bytes();
    let n = bytes.len();
    let mut start = 0;
    let mut i = 0;
    while i < n {
        if bytes[i] == b'\r' {
            out.push(&content[start..i]);
            i += 1;
            if i < n && bytes[i] == b'\n' {
                i += 1;
            }
            start = i;
        } else if bytes[i] == b'\n' {
            out.push(&content[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < n {
        out.push(&content[start..n]);
    }
    out
}

/// Skips a closed YAML frontmatter block (`---` ... `---` / `...`) at the start of `lines`,
/// returning the first line index after the frontmatter (or `0` when there is none).
fn skip_closed_frontmatter(lines: &[&str]) -> usize {
    let Some(&first) = lines.first() else {
        return 0;
    };
    let first = first.strip_prefix('\u{FEFF}').unwrap_or(first);
    if first.trim_end_matches([' ', '\t']) != "---" {
        return 0;
    }
    for (idx, &line) in lines.iter().enumerate().skip(1) {
        let t = line.trim_end_matches([' ', '\t']);
        if t == "---" || t == "..." {
            return idx + 1;
        }
    }
    0
}

fn leading_indent_cols(s: &str) -> (usize, usize) {
    let mut col = 0;
    let mut bytes = 0;
    for &c in s.as_bytes() {
        match c {
            b' ' => col += 1,
            b'\t' => col += 4 - (col % 4),
            _ => break,
        }
        bytes += 1;
    }
    (col, bytes)
}

fn parse_top_level_fence_open(line: &str) -> Option<(u8, usize)> {
    let (col, start) = leading_indent_cols(line);
    if col > 3 {
        return None;
    }
    let b = line.as_bytes();
    let ch = *b.get(start)?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = run_len(b, start, ch);
    if len < 3 {
        return None;
    }
    let info = &line[start + len..];
    if ch == b'`' && info.contains('`') {
        return None;
    }
    Some((ch, len))
}

fn is_fence_close(line: &str, ch: u8, min_len: usize) -> bool {
    let (_, start) = leading_indent_cols(line);
    let b = line.as_bytes();
    if b.get(start) != Some(&ch) {
        return false;
    }
    let len = run_len(b, start, ch);
    len >= min_len && line[start + len..].bytes().all(|c| c == b' ' || c == b'\t')
}

fn is_html_raw_open(trimmed: &str) -> Option<&'static str> {
    if !trimmed.starts_with('<') {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    for (tag, close) in [
        ("<pre", "</pre>"),
        ("<script", "</script>"),
        ("<style", "</style>"),
        ("<textarea", "</textarea>"),
    ] {
        if let Some(rest) = lower.strip_prefix(tag)
            && (rest.is_empty() || matches!(rest.as_bytes()[0], b' ' | b'\t' | b'>'))
        {
            return Some(close);
        }
    }
    None
}

/// Returns `true` if appending a top-level block `- [x] ...` at the end of `content` would land
/// inside an unclosed fenced code block (```` ``` ```` / `~~~`), an unclosed HTML comment
/// (`<!--`), or an unclosed raw HTML block (`<pre>`, `<script>`, `<style>`, `<textarea>`).
pub fn ends_in_unclosed_code_or_comment(content: &str) -> bool {
    let content = content.strip_prefix('\u{FEFF}').unwrap_or(content);
    let lines = split_raw_lines(content);
    let start = skip_closed_frontmatter(&lines);

    let mut fence: Option<(u8, usize)> = None;
    let mut in_html_comment = false;
    let mut html_raw_close: Option<&'static str> = None;

    for &line in &lines[start..] {
        if let Some((ch, len)) = fence {
            if is_fence_close(line, ch, len) {
                fence = None;
            }
            continue;
        }
        if in_html_comment {
            if line.contains("-->") {
                in_html_comment = false;
            }
            continue;
        }
        if let Some(close) = html_raw_close {
            if line.to_ascii_lowercase().contains(close) {
                html_raw_close = None;
            }
            continue;
        }

        if let Some(open) = parse_top_level_fence_open(line) {
            fence = Some(open);
            continue;
        }

        let (col, byte_off) = leading_indent_cols(line);
        if col <= 3 {
            let trimmed = &line[byte_off..];
            if let Some(after) = trimmed.strip_prefix("<!--") {
                if !after.contains("-->") {
                    in_html_comment = true;
                }
                continue;
            }
            if let Some(close) = is_html_raw_open(trimmed) {
                if !trimmed.to_ascii_lowercase().contains(close) {
                    html_raw_close = Some(close);
                }
                continue;
            }
        }
    }

    fence.is_some() || in_html_comment || html_raw_close.is_some()
}

/// 8 lower-case hex digits of FNV-1a 64 over UTF-8 bytes of `line_text`, matching
/// `brulion_notebook::itemref::line_hash`.
pub fn line_hash(line_text: &str) -> String {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    for &byte in line_text.as_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    let full = format!("{hash:016x}");
    full[..8].to_string()
}

/// Formats a line reference `"path#L<1-based>@<8-hex-hash>"`, matching `format_line_ref`.
pub fn format_line_ref(path: &str, line_0based: usize, line_text: &str) -> String {
    format!("{path}#L{}@{}", line_0based + 1, line_hash(line_text))
}

const EN_MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const EN_MONTHS_LONG: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const EN_DAYS_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const EN_DAYS_LONG: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// Formats a journal vault path from `journals_folder`, `journal_file_format` (Qt `QDate` C-locale
/// format, defaulting to `"yyyy-MM-dd"`), and ISO date `"YYYY-MM-DD"`.
pub fn format_journal_path(folder: &str, format: &str, date_iso: &str) -> Option<String> {
    let day_num = day_of(date_iso)?;
    let (y, m, d) = civil(day_num);
    let wd = weekday_of(day_num);
    let fmt = if format.trim().is_empty() {
        "yyyy-MM-dd"
    } else {
        format.trim()
    };

    let mut out = String::new();
    let b = fmt.as_bytes();
    let n = b.len();
    let mut i = 0;
    while i < n {
        if b[i] == b'\'' {
            i += 1;
            if i < n && b[i] == b'\'' {
                out.push('\'');
                i += 1;
                continue;
            }
            while i < n {
                if b[i] == b'\'' {
                    if i + 1 < n && b[i + 1] == b'\'' {
                        out.push('\'');
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    let ch = fmt[i..].chars().next()?;
                    out.push(ch);
                    i += ch.len_utf8();
                }
            }
            continue;
        }
        let rest = &fmt[i..];
        if rest.starts_with("yyyy") {
            out.push_str(&format!("{y:04}"));
            i += 4;
        } else if rest.starts_with("yy") {
            out.push_str(&format!("{:02}", y.rem_euclid(100)));
            i += 2;
        } else if rest.starts_with("MMMM") {
            out.push_str(EN_MONTHS_LONG[(m - 1) as usize]);
            i += 4;
        } else if rest.starts_with("MMM") {
            out.push_str(EN_MONTHS_SHORT[(m - 1) as usize]);
            i += 3;
        } else if rest.starts_with("MM") {
            out.push_str(&format!("{m:02}"));
            i += 2;
        } else if rest.starts_with('M') {
            out.push_str(&m.to_string());
            i += 1;
        } else if rest.starts_with("dddd") {
            out.push_str(EN_DAYS_LONG[(wd - 1) as usize]);
            i += 4;
        } else if rest.starts_with("ddd") {
            out.push_str(EN_DAYS_SHORT[(wd - 1) as usize]);
            i += 3;
        } else if rest.starts_with("dd") {
            out.push_str(&format!("{d:02}"));
            i += 2;
        } else if rest.starts_with('d') {
            out.push_str(&d.to_string());
            i += 1;
        } else {
            let ch = rest.chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    let folder = folder.trim().trim_matches('/');
    let rel = format!("{out}.md");
    if folder.is_empty() {
        Some(rel)
    } else {
        Some(format!("{folder}/{rel}"))
    }
}

/// A habit check line found while scanning a journal template before creating the note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateCheck {
    pub line_0based: usize,
    pub raw_line: String,
    pub task_text: String,
    pub mark: Mark,
    pub tags: Vec<String>,
}

/// Parses a list-item task line into `(mark, task_text)` if it is a checkbox or Logseq keyword task.
fn parse_task_line(line: &str) -> Option<(Mark, &str)> {
    let s = line.strip_prefix('\u{FEFF}').unwrap_or(line);
    let trimmed = s.trim_start_matches([' ', '\t']);
    // List marker: `-`, `*`, `+`, or `<digits>.` / `<digits>)` followed by space/tab.
    let rest = if let Some(after) = trimmed.strip_prefix(['-', '*', '+']) {
        if !after.starts_with([' ', '\t']) {
            return None;
        }
        after.trim_start_matches([' ', '\t'])
    } else {
        let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=9).contains(&digits) {
            return None;
        }
        let after = &trimmed[digits..];
        let after = after
            .strip_prefix('.')
            .or_else(|| after.strip_prefix(')'))?;
        if !after.starts_with([' ', '\t']) {
            return None;
        }
        after.trim_start_matches([' ', '\t'])
    };

    // Checkbox: `[c]` followed by space/tab/end.
    if let Some(after_open) = rest.strip_prefix('[')
        && let Some(ch) = after_open.chars().next()
        && ch != ']'
        && ch.len_utf16() == 1
        && let Some(after_close) = after_open[ch.len_utf8()..].strip_prefix(']')
        && (after_close.is_empty() || after_close.starts_with([' ', '\t']))
    {
        let mark = match ch {
            'x' | 'X' => Mark::Done,
            '-' => Mark::Skipped,
            _ => Mark::Open,
        };
        return Some((mark, after_close.trim_start_matches([' ', '\t'])));
    }

    // Logseq keywords.
    const KEYWORDS: [(&str, Mark); 10] = [
        ("IN-PROGRESS", Mark::Open),
        ("CANCELLED", Mark::Skipped),
        ("CANCELED", Mark::Skipped),
        ("WAITING", Mark::Open),
        ("LATER", Mark::Open),
        ("DOING", Mark::Open),
        ("TODO", Mark::Open),
        ("DONE", Mark::Done),
        ("WAIT", Mark::Open),
        ("NOW", Mark::Open),
    ];
    for &(kw, mark) in &KEYWORDS {
        if let Some(after) = rest.strip_prefix(kw)
            && (after.is_empty() || after.starts_with([' ', '\t']))
        {
            return Some((mark, after.trim_start_matches([' ', '\t'])));
        }
    }
    None
}

fn is_defining_habit_prop_line(line: &str) -> bool {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("habit::") || lower.starts_with("nawyk::")
}

/// Scans a journal template for habit check lines (skipping frontmatter, code fences, HTML
/// comments, and blocks that define a habit via `habit::`/`nawyk::`).
pub fn scan_template_checks(template: &str, date_iso: &str) -> Vec<TemplateCheck> {
    let clean_tpl = template.strip_prefix('\u{FEFF}').unwrap_or(template);
    let lines = split_raw_lines(clean_tpl);
    let start = skip_closed_frontmatter(&lines);

    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut in_html_comment = false;

    for (idx, &raw) in lines.iter().enumerate().skip(start) {
        if let Some((ch, len)) = fence {
            if is_fence_close(raw, ch, len) {
                fence = None;
            }
            continue;
        }
        if in_html_comment {
            if raw.contains("-->") {
                in_html_comment = false;
            }
            continue;
        }
        if let Some(open) = parse_top_level_fence_open(raw) {
            fence = Some(open);
            continue;
        }
        let (col, off) = leading_indent_cols(raw);
        if col <= 3
            && let Some(after) = raw[off..].strip_prefix("<!--")
        {
            if !after.contains("-->") {
                in_html_comment = true;
            }
            continue;
        }

        let expanded = raw.replace("{{date}}", date_iso);
        let Some((mark, task_text)) = parse_task_line(&expanded) else {
            continue;
        };
        let tags = extract_inline_tags(task_text);
        if !tags.iter().any(|t| is_check_tag(t)) {
            continue;
        }
        // Skip blocks that define a habit via an indented `habit::`/`nawyk::` property line.
        let own_col = leading_indent_cols(raw).0;
        let mut defines = false;
        for &next in &lines[idx + 1..] {
            if next.trim().is_empty() {
                break;
            }
            let next_col = leading_indent_cols(next).0;
            if next_col <= own_col {
                break;
            }
            if is_defining_habit_prop_line(next) {
                defines = true;
                break;
            }
            if parse_task_line(next).is_some()
                || next.trim_start_matches([' ', '\t']).starts_with("- ")
            {
                break;
            }
        }
        if defines {
            continue;
        }
        out.push(TemplateCheck {
            line_0based: idx,
            raw_line: expanded.clone(),
            task_text: task_text.to_string(),
            mark,
            tags,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unclosed_code_and_comments_detected_for_lf_and_crlf() {
        assert!(ends_in_unclosed_code_or_comment(
            "# Dzień\r\n\r\n```js\r\nlet a = 1;\r\n"
        ));
        assert!(ends_in_unclosed_code_or_comment("~~~\r\nkod żółć\r\n"));
        assert!(ends_in_unclosed_code_or_comment("<!-- otwarty\r\n"));
        assert!(ends_in_unclosed_code_or_comment("```\n"));
        assert!(ends_in_unclosed_code_or_comment("<pre>\nhello\n"));
        assert!(ends_in_unclosed_code_or_comment(
            "\u{FEFF}---\r\ntitle: Dzień\r\n---\r\n```rust\r\nfn x() {}\r\n"
        ));

        assert!(!ends_in_unclosed_code_or_comment(""));
        assert!(!ends_in_unclosed_code_or_comment("- Zażółć gęślą jaźń\r\n"));
        assert!(!ends_in_unclosed_code_or_comment(
            "# Dzień\r\n\r\n```js\r\nlet a = 1;\r\n```\r\n"
        ));
        assert!(!ends_in_unclosed_code_or_comment(
            "<!-- zamknięty -->\r\n- wpis\r\n"
        ));
        assert!(!ends_in_unclosed_code_or_comment("~~~\r\nkod\r\n~~~\r\n"));
    }

    #[test]
    fn stripped_task_syntax_catches_signs_and_allows_plain_polish_names() {
        for bad in [
            "Leki ⏫",
            "Joga 🔼",
            "Bieg 🔁 every day",
            "Pigułka 📅 2026-12-23",
            "Pigułka ✅ 2026-12-01",
            "[#A] Ważne",
            "Joga %%ukryte%%",
            "Bieg ⏳ 2026-12-22",
            "Siłownia 🆔 abc",
            "Bieg ⏰ 2026-12-22 08:00",
            "Bieg (@2026-12-22)",
            "Leki <!-- x -->",
            "Leki ⛔ dep1",
            "Leki 🏁 delete",
        ] {
            assert!(has_stripped_task_syntax(bad), "should reject {bad:?}");
        }

        for good in [
            "Ćwiczenia żółć",
            "Leki #rano",
            "Leki #wieczór",
            "Czytanie książek #źródło",
            "Kod `⏫` w backtickach",
            "Bieg 5 km",
        ] {
            assert!(!has_stripped_task_syntax(good), "should accept {good:?}");
        }
    }

    #[test]
    fn inline_tags_extract_polish_and_ignore_code_and_links() {
        assert_eq!(
            extract_inline_tags("Leki #wieczór #nawyk"),
            vec!["wieczór", "nawyk"]
        );
        assert_eq!(
            extract_inline_tags("Ćwiczenia #źródło/poranne #habit"),
            vec!["źródło/poranne", "habit"]
        );
        assert_eq!(
            extract_inline_tags("Kod `#nie_tag` [[Strona#nagłówek]] #tak"),
            vec!["tak"]
        );
        assert_eq!(
            extract_inline_tags("Leki #[[po kolacji]] #nawyk"),
            vec!["po kolacji", "nawyk"]
        );
        assert!(extract_inline_tags("[#A] Ważne").is_empty());
    }

    #[test]
    fn clean_block_def_name_handles_headings_tags_and_block_ids() {
        assert_eq!(clean_block_def_name("Leki #rano"), "Leki #rano");
        assert_eq!(clean_block_def_name("Leki #wieczór ^id-1"), "Leki #wieczór");
        assert_eq!(
            clean_block_def_name("## Ćwiczenia żółć ##"),
            "Ćwiczenia żółć"
        );
        assert_eq!(clean_block_def_name("#sport"), "#sport");
        assert_eq!(clean_block_def_name("Leki ⏫"), "Leki ⏫");
    }

    #[test]
    fn journal_path_and_template_checks_match_expected() {
        assert_eq!(
            format_journal_path("Dziennik/Dni", "yyyy_MM_dd", "2026-12-22").as_deref(),
            Some("Dziennik/Dni/2026_12_22.md")
        );
        assert_eq!(
            format_journal_path("journals", "", "2026-12-22").as_deref(),
            Some("journals/2026-12-22.md")
        );
        assert_eq!(
            format_journal_path("", "yyyy/MMM/dd", "2026-12-22").as_deref(),
            Some("2026/Dec/22.md")
        );

        let tpl =
            "# Dzień {{date}}\r\n\r\n- [ ] Ćwiczenia żółć #nawyk\r\n- [ ] Bieg #nawyk\r\n- \r\n";
        let checks = scan_template_checks(tpl, "2026-12-22");
        assert_eq!(checks.len(), 2);
        assert_eq!(checks[0].line_0based, 2);
        assert_eq!(checks[0].raw_line, "- [ ] Ćwiczenia żółć #nawyk");
        assert_eq!(checks[0].mark, Mark::Open);
        assert_eq!(checks[1].line_0based, 3);
    }

    #[test]
    fn fnv1a64_line_hash_matches_reference() {
        // FNV-1a 64 of "" is cbf29ce484222325 -> first 8 chars "cbf29ce4".
        assert_eq!(line_hash(""), "cbf29ce4");
        assert_eq!(
            format_line_ref("Dziennik/2026_12_22.md", 2, ""),
            "Dziennik/2026_12_22.md#L3@cbf29ce4"
        );
    }
}
