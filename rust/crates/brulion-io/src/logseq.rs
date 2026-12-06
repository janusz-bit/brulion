//! Logseq syntax helpers shared by the Logseq / Roam importers and the Obsidian / Logseq
//! exporters: block conversion (markers, priorities, planning, `id::`), page properties, macros,
//! journal page titles ("Oct 14th, 2026"), namespace file names and deterministic UUIDs
//! (`logseq_p.h`, `logseq.cpp`).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use brulion_dates::{
    Date, DateSpec, NameForm, UiLocale, english_ordinal, format_recurrence, repeater_to_rule,
    weekday_name,
};
use brulion_markdown::Priority;
use brulion_markdown::lines::mask_inline_code;
use brulion_markdown::properties::match_property_line;
use brulion_markdown::tasks::{status_char, status_from_keyword};
use brulion_markdown::tokens::{
    DUE, RECURRENCE, SCHEDULED, block_id_at_end, parse_logseq_timestamp, priority_emoji,
};
use brulion_text::split_lines;
use regex::Regex;
use sha1::{Digest, Sha1};

use crate::links::percent_decode;

/// ASCII white space, what PCRE's `\s` is without Unicode properties.
const WS: &str = r"[ \t\n\x0B\x0C\r]";

const MONTHS_LONG: [&str; 12] = [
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
const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn month_from_name(name: &str) -> i8 {
    let n = brulion_util::unicode::to_lower(name);
    let found = (0..12).find(|&m| {
        brulion_util::unicode::to_lower(MONTHS_LONG[m]) == n
            || brulion_util::unicode::to_lower(MONTHS_SHORT[m]) == n
    });
    match found {
        Some(m) => m as i8 + 1,
        None if n == "sept" => 9,
        None => 0,
    }
}

fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

// --- block lines -------------------------------------------------------------------------------

struct Bullet {
    /// End of the indentation.
    indent_end: usize,
    /// After the bullet and the whitespace following it.
    content_start: usize,
    /// Visual column of the bullet (tab = 4).
    column: i32,
}

fn visual_column(line: &str, end: usize) -> i32 {
    let mut col = 0;
    for &b in line.as_bytes().iter().take(end) {
        col = if b == b'\t' {
            col + 4 - (col % 4)
        } else {
            col + 1
        };
    }
    col
}

fn indent_end(line: &str) -> usize {
    line.bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count()
}

fn is_thematic_break(trimmed: &str) -> bool {
    let Some(c) = trimmed.chars().next() else {
        return false;
    };
    if trimmed.chars().count() < 3 || !matches!(c, '-' | '*' | '_') {
        return false;
    }
    let mut count = 0;
    for ch in trimmed.chars() {
        if ch == c {
            count += 1;
        } else if ch != ' ' && ch != '\t' {
            return false;
        }
    }
    count >= 3
}

fn match_bullet(line: &str) -> Option<Bullet> {
    let i = indent_end(line);
    let b = line.as_bytes();
    if i >= b.len() || !matches!(b[i], b'-' | b'*' | b'+') {
        return None;
    }
    if i + 1 < b.len() && b[i + 1] != b' ' && b[i + 1] != b'\t' {
        return None;
    }
    if is_thematic_break(line[i..].trim()) {
        return None;
    }
    let content_start = i + 1 + indent_end(&line[i + 1..]); // after the whitespace following it
    Some(Bullet {
        indent_end: i,
        content_start,
        column: visual_column(line, i),
    })
}

/// A fence opening at the start of `content` ("```js", "~~~"): the fence run, else empty.
fn fence_open(content: &str) -> String {
    let t = content.trim();
    if !t.starts_with("```") && !t.starts_with("~~~") {
        return String::new();
    }
    let first = t.chars().next().unwrap_or('`');
    t.chars().take_while(|&c| c == first).collect()
}

fn is_fence_close(line: &str, fence: &str) -> bool {
    let t = line.trim();
    let first = fence.chars().next().unwrap_or('`');
    t.starts_with(fence) && t.chars().all(|c| c == first)
}

static PAGE_EMBED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)\{{\{{{WS}*embed{WS}+\[\[(.+?)\]\]{WS}*\}}\}}"
    ))
    .expect("valid pattern")
});
static BLOCK_EMBED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)\{{\{{{WS}*embed{WS}+\(\({WS}*([^() \t\n\x0B\x0C\r]+){WS}*\)\){WS}*\}}\}}"
    ))
    .expect("valid pattern")
});
static ALIAS_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\]\[]+)\]\(\[\[([^\]]+)\]\]\)").expect("valid pattern"));

/// Replace Logseq embed macros outside inline code.
fn convert_macros(line: &str) -> String {
    if !line.contains("{{") && !line.contains("]([[") {
        return line.to_owned();
    }
    let masked = mask_inline_code(line);
    // (The mask has the length of the line.)
    let mut hits: Vec<(usize, usize, String)> = Vec::new();
    let cap = |from: usize, to: usize| line.get(from..to).unwrap_or("").to_owned();
    for m in PAGE_EMBED.captures_iter(&masked) {
        let (whole, g) = (m.get(0).expect("whole match"), m.get(1).expect("group 1"));
        hits.push((
            whole.start(),
            whole.end(),
            format!("![[{}]]", cap(g.start(), g.end())),
        ));
    }
    for m in BLOCK_EMBED.captures_iter(&masked) {
        let (whole, g) = (m.get(0).expect("whole match"), m.get(1).expect("group 1"));
        hits.push((
            whole.start(),
            whole.end(),
            format!("!(({}))", cap(g.start(), g.end())),
        ));
    }
    for m in ALIAS_LINK.captures_iter(&masked) {
        let (whole, a, p) = (
            m.get(0).expect("whole match"),
            m.get(1).expect("group 1"),
            m.get(2).expect("group 2"),
        );
        hits.push((
            whole.start(),
            whole.end(),
            format!(
                "[[{}|{}]]",
                cap(p.start(), p.end()),
                cap(a.start(), a.end())
            ),
        ));
    }
    if hits.is_empty() {
        return line.to_owned();
    }
    hits.sort_by_key(|h| h.0);
    let mut out = String::new();
    let mut last = 0;
    for (from, to, text) in &hits {
        if *from < last {
            continue;
        }
        out.push_str(line.get(last..*from).unwrap_or(""));
        out.push_str(text);
        last = *to;
    }
    out.push_str(line.get(last..).unwrap_or(""));
    out
}

fn sanitize_block_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

#[derive(Default)]
struct Planning {
    scheduled: Option<DateSpec>,
    deadline: Option<DateSpec>,
    repeater: String,
}

static PLANNING_ITEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(SCHEDULED|DEADLINE):{WS}*<([^>\r\n]*)>")).expect("valid pattern")
});
static PLANNING_WHOLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^(?:(?:SCHEDULED|DEADLINE):{WS}*<[^>\r\n]*>{WS}*)+$"
    ))
    .expect("valid pattern")
});

/// Parse a planning line ("SCHEDULED: <…>", "DEADLINE: <…>", or both). False — and `planning`
/// untouched — unless the whole line is planning with valid timestamps (the line then stays).
fn parse_planning_line(trimmed: &str, planning: &mut Planning) -> bool {
    if !PLANNING_WHOLE.is_match(trimmed) {
        return false;
    }
    let mut parsed = Planning {
        scheduled: planning.scheduled,
        deadline: planning.deadline,
        repeater: planning.repeater.clone(),
    };
    for m in PLANNING_ITEM.captures_iter(trimmed) {
        let Some(ts) = parse_logseq_timestamp(&m[2]) else {
            return false;
        };
        let spec = DateSpec::new(ts.date, ts.time);
        if &m[1] == "SCHEDULED" {
            if parsed.scheduled.is_none() {
                parsed.scheduled = Some(spec);
            }
        } else if parsed.deadline.is_none() {
            parsed.deadline = Some(spec);
        }
        if parsed.repeater.is_empty() {
            parsed.repeater = ts.repeater;
        }
    }
    *planning = parsed;
    true
}

static ID_PROPERTY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)^{WS}*id::{WS}*([^ \t\n\x0B\x0C\r]+){WS}*$")).expect("valid pattern")
});
static COLLAPSED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"(?i)^{WS}*collapsed::.*$")).expect("valid pattern"));
static PRIORITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"\[#([ABCabc])\]{WS}?")).expect("valid pattern"));

/// A line of paragraph text that a block id can be appended to (not a heading, quote, table, rule,
/// HTML, indented code, property line, or a line that already ends with an id).
fn is_paragraph_text(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() || indent_end(line) >= 4 || is_thematic_break(t) {
        return false;
    }
    let c = t.chars().next().unwrap_or(' ');
    if matches!(c, '#' | '>' | '|' | '<') {
        return false;
    }
    match_property_line(line).is_none() && block_id_at_end(line).is_none()
}

#[derive(Default)]
struct BlockSpan {
    first: Option<usize>,
    /// Continuation lines.
    rest: Vec<usize>,
    /// Continuation line inside a fence.
    rest_is_code: Vec<bool>,
    first_opens_fence: bool,
}

struct OwnedLine {
    text: String,
    eol: &'static str,
    start: usize,
}

/// What to do with a `:LOGBOOK:` drawer (time tracking and status history, read by Brulion as
/// Logseq writes it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogbookDrawers {
    /// Byte for byte (the import).
    Keep,
    /// Gone (an export for apps that do not read it).
    Remove,
}

const KEYWORDS: [&str; 10] = [
    "TODO",
    "LATER",
    "DOING",
    "NOW",
    "IN-PROGRESS",
    "DONE",
    "CANCELED",
    "CANCELLED",
    "WAITING",
    "WAIT",
];

/// `^(KEYWORD)(?=\s|$)\s*`: the keyword and the length of it with the white space after it.
fn task_marker(content: &str) -> Option<(&'static str, usize)> {
    for keyword in KEYWORDS {
        if let Some(rest) = content.strip_prefix(keyword)
            && rest.chars().next().is_none_or(is_ws)
        {
            let spaces = rest
                .chars()
                .take_while(|&c| is_ws(c))
                .map(char::len_utf8)
                .sum::<usize>();
            return Some((keyword, keyword.len() + spaces));
        }
    }
    None
}

fn convert_block(
    lines: &mut [OwnedLine],
    removed: &mut [bool],
    block: &BlockSpan,
    logbook: LogbookDrawers,
) {
    let Some(first_line) = block.first else {
        return;
    };
    if block.first_opens_fence {
        // "- ```lang": the item is a code block; its id:: / planning lines (understood by Brulion as
        // they are) stay.
        for (k, &line) in block.rest.iter().enumerate() {
            if !block.rest_is_code[k] {
                lines[line].text = convert_macros(&lines[line].text);
            }
        }
        return;
    }
    let mut id = String::new();
    let mut planning = Planning::default();
    let mut logbook_start: Option<usize> = None; // index into block.rest of an open :LOGBOOK: drawer
    for (k, &i) in block.rest.iter().enumerate() {
        if block.rest_is_code[k] {
            continue;
        }
        let t = lines[i].text.clone();
        let trimmed = t.trim();
        // Drawer lines are never converted (an `id::` or a macro in them is not the block's).
        if logbook_start.is_some() {
            removed[i] = logbook == LogbookDrawers::Remove;
            if trimmed.eq_ignore_ascii_case(":END:") {
                logbook_start = None;
            }
            continue;
        }
        if trimmed.eq_ignore_ascii_case(":LOGBOOK:") {
            removed[i] = logbook == LogbookDrawers::Remove;
            logbook_start = Some(k);
            continue;
        }
        if let Some(m) = ID_PROPERTY.captures(&t) {
            if id.is_empty() {
                id = sanitize_block_id(&m[1]);
            }
            removed[i] = true;
            continue;
        }
        if COLLAPSED.is_match(&t) {
            removed[i] = true;
            continue;
        }
        if parse_planning_line(trimmed, &mut planning) {
            removed[i] = true;
            continue;
        }
        lines[i].text = convert_macros(&t);
    }
    // A drawer without :END: is not a drawer: its lines stay.
    if let Some(start) = logbook_start {
        for k in start..block.rest.len() {
            if !block.rest_is_code[k] {
                removed[block.rest[k]] = false;
            }
        }
    }

    let Some(bullet) = match_bullet(&lines[first_line].text) else {
        return;
    };
    let first_text = lines[first_line].text.clone();
    let prefix = first_text[..bullet.content_start].to_owned();
    let mut content = convert_macros(&first_text[bullet.content_start..]);
    let mut checkbox = String::new();
    let mut priority = String::new();
    if let Some((keyword, length)) = task_marker(&content)
        && let Some(status) = status_from_keyword(keyword)
    {
        checkbox = format!("[{}] ", status_char(status));
        content.replace_range(..length, "");
        let masked = mask_inline_code(&content);
        if let Some(pm) = PRIORITY.captures(&masked) {
            let whole = pm.get(0).expect("whole match");
            let letter = pm[1].to_ascii_uppercase();
            let p = match letter.as_str() {
                "A" => Priority::High,
                "B" => Priority::Medium,
                _ => Priority::Low,
            };
            priority = priority_emoji(p).to_owned();
            if content.get(whole.start()..whole.end()).is_some() {
                content.replace_range(whole.start()..whole.end(), "");
            }
        }
    }
    // An existing caret id gives way to the Logseq id (references use it).
    if !id.is_empty()
        && let Some(caret) = block_id_at_end(&content)
    {
        content.truncate(caret.from);
    }
    let trimmed_len = content.trim_end().len();
    content.truncate(trimmed_len);
    let mut suffix: Vec<String> = Vec::new();
    if !priority.is_empty() {
        suffix.push(priority);
    }
    if let Some(scheduled) = planning.scheduled {
        suffix.push(format!("{SCHEDULED} {scheduled}"));
    }
    if let Some(deadline) = planning.deadline {
        suffix.push(format!("{DUE} {deadline}"));
    }
    if !planning.repeater.is_empty()
        && let Some(rule) = repeater_to_rule(&planning.repeater)
    {
        suffix.push(format!(
            "{RECURRENCE} {}",
            format_recurrence(&rule, UiLocale::English)
        ));
    }
    let mut first = format!("{prefix}{checkbox}{content}");
    if !suffix.is_empty() {
        if !(content.is_empty() && checkbox.is_empty()) {
            first.push(' ');
        }
        first.push_str(&suffix.join(" "));
    }
    if !id.is_empty() {
        first.push_str(" ^");
        first.push_str(&id);
    }
    lines[first_line].text = first;
}

// --- journal titles ------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Year4,
    Year2,
    MonthLong,
    MonthShort,
    Month2,
    Month1,
    DayOrdinal,
    Day2,
    Day1,
    Weekday,
    Literal,
}

/// Parses journal page titles written with a date-fns format ("MMM do, yyyy" — Logseq's default;
/// "MMMM do, yyyy" — Roam; "yyyy-MM-dd", "EEE, dd.MM.yyyy", …).
#[derive(Debug, Clone)]
pub struct JournalTitleFormat {
    tokens: Vec<(Token, String)>,
    regex: Regex,
}

impl Default for JournalTitleFormat {
    fn default() -> Self {
        JournalTitleFormat::new("MMM do, yyyy")
    }
}

impl JournalTitleFormat {
    pub fn new(date_fns_format: &str) -> JournalTitleFormat {
        const KNOWN: [(&str, Token); 13] = [
            ("yyyy", Token::Year4),
            ("MMMM", Token::MonthLong),
            ("EEEE", Token::Weekday),
            ("MMM", Token::MonthShort),
            ("EEE", Token::Weekday),
            ("yy", Token::Year2),
            ("MM", Token::Month2),
            ("dd", Token::Day2),
            ("do", Token::DayOrdinal),
            ("EE", Token::Weekday),
            ("M", Token::Month1),
            ("d", Token::Day1),
            ("E", Token::Weekday),
        ];
        let f = date_fns_format;
        let mut tokens: Vec<(Token, String)> = Vec::new();
        let mut pattern = String::from("(?i)^");
        let mut i = 0;
        while i < f.len() {
            if f.as_bytes()[i] == b'\'' {
                let close = f[i + 1..].find('\'').map(|c| c + i + 1);
                let end = close.unwrap_or(f.len());
                let literal = &f[i + 1..end];
                tokens.push((Token::Literal, literal.to_owned()));
                pattern.push_str(&regex::escape(literal));
                i = close.map_or(f.len(), |c| c + 1);
                continue;
            }
            let mut matched = false;
            for (text, token) in KNOWN {
                if f[i..].starts_with(text) {
                    tokens.push((token, text.to_owned()));
                    pattern.push_str(match token {
                        Token::Year4 => "([0-9]{4})",
                        Token::Year2 => "([0-9]{2})",
                        Token::MonthLong => "([A-Za-z]{3,9})",
                        Token::MonthShort => "([A-Za-z]{3,4})",
                        Token::Month2 | Token::Day2 => "([0-9]{2})",
                        Token::Month1 | Token::Day1 => "([0-9]{1,2})",
                        Token::DayOrdinal => "([0-9]{1,2})(?:st|nd|rd|th)",
                        Token::Weekday => "(?:[A-Za-z]{2,9})",
                        Token::Literal => "",
                    });
                    i += text.len();
                    matched = true;
                    break;
                }
            }
            if !matched {
                let c = f[i..].chars().next().expect("a character");
                tokens.push((Token::Literal, c.to_string()));
                pattern.push_str(&regex::escape(&c.to_string()));
                i += c.len_utf8();
            }
        }
        pattern.push('$');
        let regex =
            Regex::new(&pattern).unwrap_or_else(|_| Regex::new("^$").expect("valid pattern"));
        JournalTitleFormat { tokens, regex }
    }

    /// The date of a title written in this format (whole string, case-insensitive), or `None`.
    pub fn parse(&self, title: &str) -> Option<Date> {
        let m = self.regex.captures(title.trim())?;
        let (mut year, mut month, mut day) = (0i32, 0i8, 0i32);
        let mut group = 1;
        for (token, _) in &self.tokens {
            match token {
                Token::Year4 => {
                    year = m[group].parse().ok()?;
                    group += 1;
                }
                Token::Year2 => {
                    year = 2000 + m[group].parse::<i32>().ok()?;
                    group += 1;
                }
                Token::MonthLong | Token::MonthShort => {
                    month = month_from_name(&m[group]);
                    group += 1;
                }
                Token::Month2 | Token::Month1 => {
                    month = m[group].parse().ok()?;
                    group += 1;
                }
                Token::DayOrdinal | Token::Day2 | Token::Day1 => {
                    day = m[group].parse().ok()?;
                    group += 1;
                }
                Token::Weekday | Token::Literal => {}
            }
        }
        if year < 1 {
            return None; // QDate has no year 0
        }
        Date::new(i16::try_from(year).ok()?, month, i8::try_from(day).ok()?).ok()
    }

    /// The title of `date` in this format (English names).
    pub fn format(&self, date: Date) -> String {
        let mut out = String::new();
        let month = date.month() as usize;
        for (token, text) in &self.tokens {
            match token {
                Token::Year4 => out.push_str(&format!("{:04}", date.year())),
                Token::Year2 => out.push_str(&format!("{:02}", date.year() % 100)),
                Token::MonthLong => out.push_str(MONTHS_LONG[month - 1]),
                Token::MonthShort => out.push_str(MONTHS_SHORT[month - 1]),
                Token::Month2 => out.push_str(&format!("{:02}", date.month())),
                Token::Month1 => out.push_str(&date.month().to_string()),
                Token::DayOrdinal => out.push_str(&english_ordinal(i64::from(date.day()))),
                Token::Day2 => out.push_str(&format!("{:02}", date.day())),
                Token::Day1 => out.push_str(&date.day().to_string()),
                Token::Weekday => {
                    let form = if text == "EEEE" {
                        NameForm::Nominative
                    } else {
                        NameForm::Short
                    };
                    out.push_str(weekday_name(
                        i64::from(date.weekday().to_monday_one_offset()),
                        UiLocale::English,
                        form,
                    ));
                }
                Token::Literal => out.push_str(text),
            }
        }
        out
    }
}

/// Journal date of a Logseq / Roam title in any of `formats` (or ISO yyyy-MM-dd).
pub fn parse_journal_title(title: &str, formats: &[JournalTitleFormat]) -> Option<Date> {
    for f in formats {
        if let Some(d) = f.parse(title) {
            return Some(d);
        }
    }
    static ISO: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([0-9]{4})-([0-9]{2})-([0-9]{2})$").expect("valid pattern"));
    let m = ISO.captures(title.trim())?;
    let year: i16 = m[1].parse().ok()?;
    if year < 1 {
        return None;
    }
    Date::new(year, m[2].parse().ok()?, m[3].parse().ok()?).ok()
}

// --- page properties -----------------------------------------------------------------------------

/// Leading page properties of a Logseq page (`key:: value` lines before the first block, or a
/// first bullet consisting only of properties). Keys lower-cased in document order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogseqPageProperties {
    /// key → raw value (trimmed).
    pub values: BTreeMap<String, String>,
    pub keys: Vec<String>,
    /// The content without them.
    pub body: String,
}

pub fn take_logseq_page_properties(content: &str) -> LogseqPageProperties {
    let mut out = LogseqPageProperties::default();
    let lines = split_lines(content);
    let add = |line: &str, out: &mut LogseqPageProperties| -> bool {
        let Some(pm) = match_property_line(line) else {
            return false;
        };
        let key = brulion_util::unicode::to_lower(&pm.key);
        if !out.values.contains_key(&key) {
            out.keys.push(key.clone());
        }
        out.values
            .insert(key, line[pm.value_from..pm.value_to].trim().to_owned());
        true
    };
    let mut i = 0;
    while i < lines.len() && add(lines[i].text, &mut out) {
        i += 1;
    }
    if i == 0 {
        // A first bullet made only of properties.
        let unchanged = || LogseqPageProperties {
            values: BTreeMap::new(),
            keys: Vec::new(),
            body: content.to_owned(),
        };
        let Some(bullet) = lines.first().and_then(|l| match_bullet(l.text)) else {
            return unchanged();
        };
        if bullet.indent_end != 0
            || match_property_line(&lines[0].text[bullet.content_start..]).is_none()
        {
            return unchanged();
        }
        let mut j = 1;
        while j < lines.len()
            && !lines[j].text.trim().is_empty()
            && match_bullet(lines[j].text).is_none()
        {
            if match_property_line(lines[j].text.trim()).is_none() {
                return unchanged();
            }
            j += 1;
        }
        add(&lines[0].text[bullet.content_start..], &mut out);
        for line in &lines[1..j] {
            add(line.text.trim(), &mut out);
        }
        i = j;
    }
    while i < lines.len() && lines[i].text.trim().is_empty() {
        i += 1;
    }
    out.body = if i < lines.len() {
        content[lines[i].start..].to_owned()
    } else {
        String::new()
    };
    out
}

// --- blocks --------------------------------------------------------------------------------------

/// Convert Logseq block syntax to Brulion's (content in → content out, untouched lines kept):
/// TODO/LATER → `[ ]`, DOING/NOW/IN-PROGRESS → `[/]`, DONE → `[x]`, CANCELED/CANCELLED → `[-]`,
/// WAITING/WAIT → `[>]`; `[#A]`/`[#B]`/`[#C]` on tasks → ⏫/🔼/🔽; SCHEDULED: / DEADLINE: lines
/// → ⏳ / 📅 (+ 🔁 from a repeater) on the first line; `id::` → ` ^id`; `collapsed::` lines
/// removed; `{{embed [[p]]}}` → `![[p]]`, `{{embed ((id))}}` → `!((id))`, `[alias]([[p]])` →
/// `[[p|alias]]`. Code (fences, inline code) is never changed. A `:LOGBOOK:` drawer stays byte for
/// byte with [`LogbookDrawers::Keep`], or goes with [`LogbookDrawers::Remove`].
pub fn logseq_blocks_to_brulion(content: &str, logbook: LogbookDrawers) -> String {
    let mut lines: Vec<OwnedLine> = split_lines(content)
        .into_iter()
        .map(|l| OwnedLine {
            text: l.text.to_owned(),
            eol: l.eol.as_str(),
            start: l.start,
        })
        .collect();
    let mut removed = vec![false; lines.len()];
    let mut fence = String::new(); // open fence run, empty outside code
    let mut block = BlockSpan::default();
    let mut block_column = -1;
    let mut paragraph_line: Option<usize> = None; // the previous line, when it is text of a top-level paragraph
    fn finish(
        lines: &mut [OwnedLine],
        removed: &mut [bool],
        block: &mut BlockSpan,
        block_column: &mut i32,
        logbook: LogbookDrawers,
    ) {
        if block.first.is_some() {
            convert_block(lines, removed, block, logbook);
        }
        *block = BlockSpan::default();
        *block_column = -1;
    }
    for i in 0..lines.len() {
        let t = lines[i].text.clone();
        if !fence.is_empty() {
            if block.first.is_some() {
                block.rest.push(i);
                block.rest_is_code.push(true);
            }
            if is_fence_close(&t, &fence) {
                fence.clear();
            }
            continue;
        }
        if let Some(bullet) = match_bullet(&t) {
            finish(
                &mut lines,
                &mut removed,
                &mut block,
                &mut block_column,
                logbook,
            );
            paragraph_line = None;
            block.first = Some(i);
            block_column = bullet.column;
            fence = fence_open(&t[bullet.content_start..]);
            block.first_opens_fence = !fence.is_empty();
            continue;
        }
        let blank = t.trim().is_empty();
        let ind = indent_end(&t);
        if block.first.is_some() && !blank && visual_column(&t, ind) > block_column {
            paragraph_line = None;
            fence = fence_open(&t);
            block.rest.push(i);
            block.rest_is_code.push(!fence.is_empty());
            continue;
        }
        finish(
            &mut lines,
            &mut removed,
            &mut block,
            &mut block_column,
            logbook,
        );
        if blank {
            paragraph_line = None;
            continue;
        }
        fence = fence_open(&t);
        if !fence.is_empty() {
            paragraph_line = None;
            continue;
        }
        // `id:: x` right after a paragraph line → " ^x" on that line (the block id syntax of Brulion
        // and Obsidian; Brulion writes paragraph ids at the end of the last line).
        if let Some(m) = ID_PROPERTY.captures(&t)
            && ind == 0
            && let Some(previous) = paragraph_line
        {
            lines[previous].text.push_str(" ^");
            lines[previous].text.push_str(&sanitize_block_id(&m[1]));
            removed[i] = true;
            paragraph_line = None;
            continue;
        }
        lines[i].text = convert_macros(&t);
        paragraph_line = if is_paragraph_text(&lines[i].text) {
            Some(i)
        } else {
            None
        };
    }
    finish(
        &mut lines,
        &mut removed,
        &mut block,
        &mut block_column,
        logbook,
    );
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        if !removed[i] {
            out.push_str(&line.text);
            out.push_str(line.eol);
        }
    }
    out
}

// --- names ---------------------------------------------------------------------------------------

/// Logseq page name of a file name: "a___b" → "a/b" (namespaces), legacy "a%2Fb" → "a/b", other
/// %XX sequences decoded, ".md" removed.
pub fn logseq_page_name_from_file(file_name: &str) -> String {
    let mut name = file_name.to_owned();
    for ext in [".md", ".markdown", ".org"] {
        if brulion_qt::ends_with_ignoring_case(&name, ext) {
            name.truncate(name.len() - ext.len());
            break;
        }
    }
    percent_decode(&name.replace("___", "/"))
}

/// Logseq file name (without extension) of a page name: "a/b" → "a___b"; characters that file
/// systems reject (`<>:"|?*\`, control characters, a leading '.') are %XX-encoded.
pub fn logseq_file_name_for_page(page_name: &str) -> String {
    let mut out = String::new();
    let name = page_name.replace('/', "___");
    for (i, c) in name.chars().enumerate() {
        let reserved = (c as u32) < 0x20 || "<>:\"|?*\\%#".contains(c) || (i == 0 && c == '.');
        if reserved {
            out.push_str(&format!("%{:02X}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// A deterministic UUID (version-4 layout) derived from `seed` (SHA-1): the same id always maps to
/// the same UUID, so references survive an export.
pub fn uuid_from_seed(seed: &str) -> String {
    let digest = Sha1::digest(seed.as_bytes());
    let mut hash = [0u8; 16];
    hash.copy_from_slice(&digest[..16]);
    hash[6] = (hash[6] & 0x0F) | 0x40;
    hash[8] = (hash[8] & 0x3F) | 0x80;
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// "<2026-10-15 Thu 10:00 .+1w>" — a Logseq timestamp for a date(-time) and repeater.
pub fn logseq_timestamp(spec: DateSpec, repeater: &str) -> String {
    let date = spec.date;
    let mut out = format!(
        "<{:04}-{:02}-{:02} {}",
        date.year(),
        date.month(),
        date.day(),
        weekday_name(
            i64::from(date.weekday().to_monday_one_offset()),
            UiLocale::English,
            NameForm::Short
        )
    );
    if let Some(time) = spec.time {
        out.push_str(&format!(" {:02}:{:02}", time.hour(), time.minute()));
    }
    if !repeater.is_empty() {
        out.push(' ');
        out.push_str(repeater);
    }
    out.push('>');
    out
}
