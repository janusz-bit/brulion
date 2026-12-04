//! The page-level calc scope (`pagescope.cpp`): the variables of all calc blocks of a page plus
//! numeric page and block properties, used by inline calculations and table formulas. Fence and
//! property detection is deliberately simple and self-contained (no markdown dependency).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use brulion_text::split_lines;
use brulion_util::unicode::{is_letter_or_number, is_mark, to_lower};

use crate::CalcLocale;
use crate::blocks::{FenceOpen, dedent, is_fence_close, list_item_prefix_length, parse_fence_open};
use crate::calc::evaluate_calc_into;
use crate::evaluator::WorkBudget;
use crate::numbers::parse_locale_number;
use crate::util::{is_identifier, sanitize_identifier, to_nfc};
use crate::value::{Scope, Value};

/// A fenced calc block in a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalcBlock {
    /// The 0-based line of the opening fence.
    pub start_line: usize,
    /// The line of the closing fence (the last line when unclosed).
    pub end_line: usize,
    /// The first content line (start_line + 1).
    pub content_start_line: usize,
    /// The content with the fence's indentation removed, joined by '\n'.
    pub source: String,
    pub closed: bool,
}

struct OpenBlock {
    fence: FenceOpen,
    start: usize,
    lines: Vec<String>,
}

impl OpenBlock {
    fn is_calc(&self) -> bool {
        self.fence.lang == "calc"
    }
}

fn line_texts(content: &str) -> Vec<&str> {
    split_lines(content).iter().map(|l| l.text).collect()
}

/// Walks `lines` from `from` through code fences: `calc_block(start, end, source, closed)` for
/// every calc fence (an unclosed one ends at the last line), `outside(line, text)` for each line
/// outside fences.
fn scan_fences(
    lines: &[&str],
    from: usize,
    mut calc_block: impl FnMut(usize, usize, String, bool),
    mut outside: impl FnMut(usize, &str),
) {
    let mut open: Option<OpenBlock> = None;
    for (i, line) in lines.iter().enumerate().skip(from) {
        match &mut open {
            None => match parse_fence_open(line) {
                Some(fence) => {
                    open = Some(OpenBlock {
                        fence,
                        start: i,
                        lines: Vec::new(),
                    })
                }
                None => outside(i, line),
            },
            Some(block) if is_fence_close(line, &block.fence) => {
                if block.is_calc() {
                    calc_block(block.start, i, block.lines.join("\n"), true);
                }
                open = None;
            }
            Some(block) => {
                if block.is_calc() {
                    block
                        .lines
                        .push(dedent(line, block.fence.indent).to_string());
                }
            }
        }
    }
    if let Some(block) = open
        && block.is_calc()
    {
        calc_block(
            block.start,
            lines.len().saturating_sub(1),
            block.lines.join("\n"),
            false,
        );
    }
}

/// A numeric variable from a property (`12,50 zł`, `23%`, `"7"`).
fn property_variable(key: &str, raw: &str, locale: CalcLocale) -> Option<(String, Value)> {
    let name = if is_identifier(key) {
        to_nfc(key).into_owned()
    } else {
        sanitize_identifier(key)
    };
    if name.is_empty() {
        return None;
    }
    let mut text = raw.trim();
    if let Some(q) = text.chars().next()
        && (q == '"' || q == '\'')
        && text.len() >= 2
        && text.ends_with(q)
    {
        text = &text[1..text.len() - 1];
    }
    let parsed = parse_locale_number(text, locale)?;
    let mut v = if parsed.percent {
        Value::percent(parsed.value)
    } else {
        Value::number(parsed.value)
    };
    if parsed.currency.is_valid() {
        v.set_currency(parsed.currency);
    }
    Some((name, v))
}

/// `key: value` of a YAML frontmatter line: `^([^\s:#][^:]*):\s+(.+)$`.
fn frontmatter_entry(line: &str) -> Option<(&str, &str)> {
    let first = line.chars().next()?;
    if first.is_whitespace() || first == ':' || first == '#' {
        return None;
    }
    let colon = line.find(':')?;
    if !line[colon + 1..].starts_with(char::is_whitespace) {
        return None;
    }
    let value = line[colon + 1..].trim();
    if value.is_empty() {
        return None;
    }
    Some((line[..colon].trim(), value))
}

/// `^(---|\.\.\.)\s*$`
fn is_frontmatter_end(line: &str) -> bool {
    (line.starts_with("---") || line.starts_with("...")) && line[3..].trim().is_empty()
}

/// `key:: value` (optionally after a list marker).
fn property_line(line: &str) -> Option<(&str, &str)> {
    let start = match list_item_prefix_length(line) {
        Some(item) if item > 0 => item,
        _ => line.len() - line.trim_start().len(),
    };
    let key_len: usize = line[start..]
        .chars()
        .take_while(|&c| is_letter_or_number(c) || is_mark(c) || c == '_' || c == '-')
        .map(char::len_utf8)
        .sum();
    let end = start + key_len;
    if end == start || !line[end..].starts_with("::") {
        return None;
    }
    let value = line[end + 2..].trim();
    if value.is_empty() {
        return None;
    }
    Some((&line[start..end], value))
}

/// The ```calc and ~~~calc blocks of a page (the info string case-insensitive; fences may be
/// indented or start a list item, Logseq style). Other fences are skipped.
pub fn find_calc_blocks(content: &str) -> Vec<CalcBlock> {
    let mut blocks = Vec::new();
    scan_fences(
        &line_texts(content),
        0,
        |start, end, source, closed| {
            blocks.push(CalcBlock {
                start_line: start,
                end_line: end,
                content_start_line: start + 1,
                source,
                closed,
            })
        },
        |_, _| {},
    );
    blocks
}

#[derive(Debug, Default)]
struct PageState {
    scope: Scope,
    recorded: HashMap<String, Value>,
    /// The lower-case aliases of property keys and their values.
    aliases: HashMap<String, Value>,
    events: Vec<Event>,
}

impl PageState {
    fn record(&mut self, line: i64, names: Vec<String>) {
        let mut event = Event {
            line,
            changes: Vec::new(),
        };
        for name in names {
            let Some(v) = self.scope.find(&name) else {
                continue;
            };
            if self.recorded.get(&name) == Some(v) {
                continue;
            }
            self.recorded.insert(name.clone(), v.clone());
            event.changes.push((name, v.clone()));
        }
        if !event.changes.is_empty() {
            self.events.push(event);
        }
    }

    fn set_property(&mut self, key: &str, raw: &str, locale: CalcLocale) -> Vec<String> {
        let Some((name, value)) = property_variable(key, raw, locale) else {
            return Vec::new();
        };
        // Property keys are lower-cased by the dialect (SYNTAX §4): "Cena:: 5" also defines
        // "cena" unless something else does.
        self.scope.set(&name, value.clone());
        self.aliases.remove(&name);
        let lower = to_lower(&name);
        if lower == name {
            return vec![name];
        }
        let alias_holds = self
            .aliases
            .get(&lower)
            .is_some_and(|a| self.scope.value(&lower) == *a);
        if !self.scope.contains(&lower) || alias_holds {
            self.scope.set(&lower, value.clone());
            self.aliases.insert(lower.clone(), value);
            return vec![name, lower];
        }
        vec![name]
    }
}

#[derive(Debug, Clone)]
struct Event {
    /// The line the changes take effect after (-1: the frontmatter, i64::MAX: an unclosed block).
    line: i64,
    changes: Vec<(String, Value)>,
}

/// The calc variables of a page, evaluated once and queryable for any line: numeric frontmatter
/// values, numeric `key:: value` properties (keys become identifiers: due-date → due_date; "Cena"
/// is also available as "cena") and every calc block, in document order.
#[derive(Debug, Clone)]
pub struct PageCalc {
    events: Vec<Event>,
}

impl PageCalc {
    pub fn new(content: &str, locale: CalcLocale) -> Self {
        let lines = line_texts(content);
        let budget = WorkBudget::default();
        let state = std::cell::RefCell::new(PageState::default());
        // The frontmatter (only when terminated).
        let mut body_start = 0;
        if lines.first().is_some_and(|l| l.trim() == "---") {
            let end = (1..lines.len())
                .find(|&i| is_frontmatter_end(lines[i]))
                .unwrap_or(lines.len());
            if end < lines.len() {
                let mut st = state.borrow_mut();
                for line in &lines[1..end] {
                    if let Some((key, value)) = frontmatter_entry(line)
                        && let Some((name, v)) = property_variable(key, value, locale)
                    {
                        st.scope.set(&name, v);
                    }
                }
                body_start = end + 1;
                let names = st.scope.names();
                st.record(-1, names);
            }
        }
        scan_fences(
            &lines,
            body_start,
            |_, end, source, closed| {
                let mut st = state.borrow_mut();
                // A calc block's changes: only the names it assigned.
                let mut assigned = HashSet::new();
                evaluate_calc_into(&source, &mut st.scope, locale, &budget, Some(&mut assigned));
                st.record(
                    if closed { end as i64 } else { i64::MAX },
                    assigned.into_iter().collect(),
                );
            },
            |i, line| {
                if let Some((key, value)) = property_line(line) {
                    let mut st = state.borrow_mut();
                    let names = st.set_property(key, value, locale);
                    st.record(i as i64, names);
                }
            },
        );
        PageCalc {
            events: state.into_inner().events,
        }
    }

    /// The variables defined by lines before `upto_line` (0-based): properties above it and calc
    /// blocks whose closing fence is above it. None: the whole page, a calc block left unclosed
    /// at the end included.
    pub fn scope_at(&self, upto_line: Option<usize>) -> Scope {
        let mut scope = Scope::default();
        for event in &self.events {
            if let Some(upto) = upto_line
                && event.line >= upto as i64
            {
                break;
            }
            for (name, value) in &event.changes {
                scope.set(name, value.clone());
            }
        }
        scope
    }
}

const PAGE_CACHE_SIZE: usize = 16;

type CacheEntry = (CalcLocale, String, Arc<PageCalc>);

/// `PageCalc::new(content, locale).scope_at(upto_line)` with a small thread-safe cache of recently
/// evaluated pages, so many inline calculations on one page stay cheap.
pub fn page_scope(content: &str, upto_line: Option<usize>, locale: CalcLocale) -> Scope {
    static CACHE: Mutex<Vec<CacheEntry>> = Mutex::new(Vec::new()); // most recently used first
    let cached = {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let found = cache
            .iter()
            .position(|(l, c, _)| *l == locale && c == content);
        found.map(|i| {
            let entry = cache.remove(i);
            let calc = entry.2.clone();
            cache.insert(0, entry);
            calc
        })
    };
    let calc = match cached {
        Some(calc) => calc,
        None => {
            let calc = Arc::new(PageCalc::new(content, locale));
            let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
            cache.insert(0, (locale, content.to_string(), calc.clone()));
            cache.truncate(PAGE_CACHE_SIZE);
            calc
        }
    };
    calc.scope_at(upto_line)
}
