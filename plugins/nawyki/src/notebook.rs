//! Scanning habits & daily-note checks from the notebook, revision caching, and writing checks.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::rc::Rc;

use brulion_plugin_sdk::brulion::{self, ApiResult};
use brulion_plugin_sdk::ffi::{call_host, call_host_text};
use brulion_plugin_sdk::{Map, Value, json, serde_json};
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::dates::day_of;
use crate::i18n::{simplify, trim_ascii_ws, written};
use crate::model::{Check, Habit, Mark, Marks};
use crate::schedule::{Schedule, parse_schedule};

const MAX_BLOCKS: usize = 20_000;
const CHECK_TAGS: [&str; 2] = ["nawyk", "habit"];
const DEFINING_PROPS: [&str; 2] = ["habit", "nawyk"];
const CACHE_LIMIT: usize = 4096;

static EMPTY_MARKS: Marks = Marks {
    days: BTreeMap::new(),
};

/// Memoizes pure host text/schedule helpers (`brulion::lower` and `parse_schedule`)
/// with an ASCII fast path to minimize WASM <-> host boundary crossings.
#[derive(Default)]
pub struct LowerCache {
    lower_map: BTreeMap<String, String>,
    schedule_map: BTreeMap<String, Option<Schedule>>,
}

/// Calls `brulion.blocks` directly via `ffi::call_host` without cloning the returned `Vec<Value>`.
fn blocks_owned(query: Value) -> ApiResult<Vec<Value>> {
    match call_host("blocks", &query)? {
        Value::Array(arr) => Ok(arr),
        _ => Ok(Vec::new()),
    }
}

impl LowerCache {
    pub fn lower(&mut self, text: &str) -> ApiResult<String> {
        if text.is_ascii() {
            return Ok(text.to_ascii_lowercase());
        }
        if let Some(cached) = self.lower_map.get(text) {
            return Ok(cached.clone());
        }
        let lowered = brulion::lower(text)?;
        if self.lower_map.len() < CACHE_LIMIT {
            self.lower_map.insert(text.to_string(), lowered.clone());
        }
        Ok(lowered)
    }

    pub fn parse_schedule_cached(&mut self, text: &str) -> ApiResult<Option<Schedule>> {
        if let Some(cached) = self.schedule_map.get(text) {
            return Ok(cached.clone());
        }
        let parsed = parse_schedule(text)?;
        if self.schedule_map.len() < CACHE_LIMIT {
            self.schedule_map.insert(text.to_string(), parsed.clone());
        }
        Ok(parsed)
    }

    /// What habit names are compared by: NFC, case folded, white space single.
    pub fn key_of(&mut self, name: &str) -> ApiResult<String> {
        Ok(simplify(&self.lower(name)?))
    }

    /// Parses a check state word (`done`, `zrobione`, `erledigt`, `skipped`, `pominięte`,
    /// `übersprungen`, `open`, `brak`, `offen`, ...).
    pub fn state_of(&mut self, value: Option<&Value>) -> ApiResult<Option<Mark>> {
        let Some(word) = value.and_then(Value::as_str) else {
            return Ok(None);
        };
        let lowered = self.lower(word)?;
        Ok(Mark::from_word(trim_ascii_ws(&lowered)))
    }
}

/// The habits the notebook defines, as of `revision` (`brulion.revision()`).
#[derive(Debug)]
pub struct Habits {
    pub revision: i64,
    pub habits: Vec<Habit>,
    pub by_key: BTreeMap<String, usize>,
}

/// The habits with every day checked for them. Reading those takes long after years of checks:
/// what needs the definitions alone asks for [`Habits`].
#[derive(Debug)]
pub struct NotebookCache {
    pub defined: Rc<Habits>,
    pub marks: BTreeMap<String, Marks>,
}

impl Deref for NotebookCache {
    type Target = Habits;

    fn deref(&self) -> &Habits {
        &self.defined
    }
}

impl NotebookCache {
    pub fn marks_of(&self, h: &Habit) -> &Marks {
        self.marks.get(&h.key).unwrap_or(&EMPTY_MARKS)
    }
}

impl Habits {
    pub fn habit_by_key(&self, key: &str) -> Option<&Habit> {
        self.by_key.get(key).and_then(|&idx| self.habits.get(idx))
    }
}

fn defines_habit(props: Option<&Map<String, Value>>) -> bool {
    props.is_some_and(|p| {
        p.get("habit").is_some_and(|v| !v.is_null()) || p.get("nawyk").is_some_and(|v| !v.is_null())
    })
}

fn prop_str<'a>(props: Option<&'a Map<String, Value>>, key: &str) -> Option<&'a str> {
    props.and_then(|p| p.get(key)).and_then(Value::as_str)
}

/// `start::` as written: `2026-10-01`, `[[2026-10-01]]`, a YAML date.
fn start_of(props: Option<&Map<String, Value>>) -> Option<i64> {
    let value = prop_str(props, "start").or_else(|| prop_str(props, "od"))?;
    let mut s = simplify(value);
    if let Some(inner) = s
        .strip_prefix("[[")
        .and_then(|rest| rest.strip_suffix("]]"))
    {
        s = simplify(inner);
    }
    day_of(&s)
}

fn make_habit(
    lower: &mut LowerCache,
    name: String,
    props: Option<&Map<String, Value>>,
    path: String,
    line: i64,
    reference: String,
    is_page: bool,
) -> ApiResult<Habit> {
    let raw_sched = prop_str(props, "habit")
        .or_else(|| prop_str(props, "nawyk"))
        .unwrap_or("");
    let schedule_text = trim_ascii_ws(raw_sched).to_string();
    let key = lower.key_of(&name)?;
    let schedule = lower.parse_schedule_cached(&schedule_text)?;
    let start = start_of(props);
    Ok(Habit {
        name,
        key,
        schedule_text,
        schedule,
        start,
        path,
        line,
        reference,
        is_page,
        duplicate: false,
    })
}

/// What a check says of its habit and day ("": it says nothing), borrowed from the host's answer:
/// of the many blocks of a long history nothing else is read.
#[derive(Deserialize)]
struct MarkBlock<'a> {
    #[serde(default, borrow)]
    plain: Cow<'a, str>,
    #[serde(default, borrow)]
    date: Cow<'a, str>,
    #[serde(default, borrow)]
    task: Cow<'a, str>,
    #[serde(default)]
    props: DefiningProps,
}

#[derive(Default, Deserialize)]
struct DefiningProps {
    habit: Option<IgnoredAny>,
    nawyk: Option<IgnoredAny>,
}

/// Every block of daily notes carrying `tag` itself, also past `brulion.blocks`' 20 000 limit
/// (read again from the last day read, oldest first).
/// Note: callers that only record marks via `Marks::record` are idempotent, so no `seen` set is
/// required here.
fn tagged_blocks(tag: &str, mut visit: impl FnMut(&MarkBlock) -> ApiResult<()>) -> ApiResult<()> {
    let mut from: Option<String> = None;
    loop {
        let mut query = Map::new();
        query.insert("tag".into(), json!(tag));
        query.insert("journal".into(), json!(true));
        if let Some(ref f) = from {
            query.insert("from".into(), json!(f));
        }
        let answer = call_host_text("blocks", &Value::Object(query))?;
        let blocks: Option<Vec<MarkBlock>> =
            serde_json::from_str(&answer).map_err(|e| format!("decode host response: {e}"))?;
        let blocks = blocks.unwrap_or_default();
        let count = blocks.len();
        for block in &blocks {
            visit(block)?;
        }
        if count < MAX_BLOCKS {
            return Ok(());
        }
        let last = blocks.last().map_or("", |b| &b.date);
        if last.is_empty() {
            return Ok(());
        }
        from = if from.as_deref() == Some(last) {
            Some(brulion::add_days(last, 1)?)
        } else {
            Some(last.to_string())
        };
    }
}

/// A check of a daily note's block, or `None`: a task tagged `#nawyk` / `#habit` that defines
/// no habit, with a non-empty name.
fn check_of(lower: &mut LowerCache, block: &Value) -> ApiResult<Option<Check>> {
    let Some(task) = block.get("task").and_then(Value::as_str) else {
        return Ok(None);
    };
    let props = block.get("props").and_then(Value::as_object);
    if defines_habit(props) {
        return Ok(None);
    }
    let plain = block.get("plain").and_then(Value::as_str).unwrap_or("");
    let key = lower.key_of(plain)?;
    if key.is_empty() {
        return Ok(None);
    }
    Ok(Some(Check {
        reference: block
            .get("ref")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        key,
        mark: Mark::from_task(task),
        path: block
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        line: block.get("line").and_then(Value::as_i64).unwrap_or(1),
    }))
}

pub fn scan_habits(lower: &mut LowerCache, revision: i64) -> ApiResult<Habits> {
    let mut habits: Vec<Habit> = Vec::new();
    for path in brulion::pages(Some(json!({ "prop": DEFINING_PROPS, "paths": true })))? {
        if let Some(page) = brulion::page(&path)? {
            let name = simplify(page.get("name").and_then(Value::as_str).unwrap_or(""));
            let props = page.get("props").and_then(Value::as_object);
            if !name.is_empty() && defines_habit(props) {
                let h = make_habit(lower, name, props, path.clone(), 0, path, true)?;
                if !h.key.is_empty() {
                    habits.push(h);
                }
            }
        }
    }

    for block in blocks_owned(json!({ "prop": DEFINING_PROPS }))? {
        let name = block.get("plain").and_then(Value::as_str).unwrap_or("");
        if !name.is_empty() {
            // Leading `habit::` lines of a page have empty plain text: the page itself is the habit.
            let path = block
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let line = block.get("line").and_then(Value::as_i64).unwrap_or(1) - 1;
            let reference = block
                .get("ref")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let props = block.get("props").and_then(Value::as_object);
            habits.push(make_habit(
                lower,
                name.to_string(),
                props,
                path,
                line,
                reference,
                false,
            )?);
        }
    }

    // Notes by path, then document order (a page's own definition first).
    habits.sort_by(|a, b| {
        a.path
            .cmp(&b.path)
            .then_with(|| b.is_page.cmp(&a.is_page))
            .then_with(|| a.line.cmp(&b.line))
    });

    let mut by_key: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, h) in habits.iter_mut().enumerate() {
        if by_key.contains_key(&h.key) {
            h.duplicate = true;
        } else {
            by_key.insert(h.key.clone(), idx);
        }
    }

    Ok(Habits {
        revision,
        habits,
        by_key,
    })
}

/// The marks of every habit checked in a daily note, by its key.
pub fn scan_marks(lower: &mut LowerCache) -> ApiResult<BTreeMap<String, Marks>> {
    // A habit's checks have the same text for years: its key is made once.
    let mut of_text: BTreeMap<String, Option<usize>> = BTreeMap::new();
    let mut of_key: BTreeMap<String, usize> = BTreeMap::new();
    let mut marks: Vec<Marks> = Vec::new();
    for tag in CHECK_TAGS {
        tagged_blocks(tag, |block| {
            if block.task.is_empty() || block.props.habit.is_some() || block.props.nawyk.is_some() {
                return Ok(());
            }
            let Some(day) = day_of(&block.date) else {
                return Ok(());
            };
            let known = of_text.get(&*block.plain).copied();
            let at = match known {
                Some(at) => at,
                None => {
                    let key = lower.key_of(&block.plain)?;
                    let at = (!key.is_empty()).then(|| {
                        *of_key.entry(key).or_insert_with(|| {
                            marks.push(Marks::default());
                            marks.len() - 1
                        })
                    });
                    of_text.insert(block.plain.to_string(), at);
                    at
                }
            };
            if let Some(at) = at {
                marks[at].record(day, Mark::from_task(&block.task));
            }
            Ok(())
        })?;
    }
    let marks_of = |(key, at): (String, usize)| (key, std::mem::take(&mut marks[at]));
    Ok(of_key.into_iter().map(marks_of).collect())
}

/// The checks of day `date` (every daily note of it), by path and line.
fn checks_on(lower: &mut LowerCache, date: &str) -> ApiResult<Vec<Check>> {
    let mut out: Vec<Check> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for tag in CHECK_TAGS {
        let blocks = blocks_owned(json!({ "tag": tag, "from": date, "to": date }))?;
        for block in &blocks {
            let reference = block.get("ref").and_then(Value::as_str).unwrap_or("");
            if seen.insert(reference.to_string())
                && let Some(c) = check_of(lower, block)?
            {
                out.push(c);
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.line.cmp(&b.line)));
    Ok(out)
}

/// The mark of every habit checked on day `date`, by its key.
pub fn marks_on(lower: &mut LowerCache, date: &str) -> ApiResult<BTreeMap<String, Mark>> {
    let mut marks: BTreeMap<String, Mark> = BTreeMap::new();
    for check in checks_on(lower, date)? {
        let mark = Mark::stronger(marks.get(&check.key).copied(), check.mark);
        marks.insert(check.key, mark);
    }
    Ok(marks)
}

fn parse_ref_line(reference: &str) -> Option<i64> {
    let mut search = reference;
    while let Some(idx) = search.find("#L") {
        let after = &search[idx + 2..];
        let digit_len = after.bytes().take_while(u8::is_ascii_digit).count();
        if digit_len > 0 && after.as_bytes().get(digit_len) == Some(&b'@') {
            return after[..digit_len].parse::<i64>().ok().map(|n| n - 1);
        }
        search = after;
    }
    None
}

#[derive(Debug, Clone)]
pub struct SetCheckResult {
    pub changed: bool,
    pub created: bool,
    pub before: Option<Mark>,
    /// 0-based line number in the daily note, if known.
    pub line: Option<i64>,
}

/// Sets habit `name`'s mark on day `date`.
/// Returns `Ok(None)` when refused (empty name, invalid date, or name cannot round-trip as check).
/// Returns `Err(msg)` if a host write operation fails.
pub fn set_check(
    lower: &mut LowerCache,
    name: &str,
    is_page: bool,
    date: &str,
    state: Mark,
) -> ApiResult<Option<SetCheckResult>> {
    let key = lower.key_of(&brulion::plain(name)?)?;
    if key.is_empty() || day_of(date).is_none() {
        return Ok(None);
    }
    let all = checks_on(lower, date)?;
    let mut mine: Vec<&Check> = Vec::new();
    let mut before: Option<Mark> = None;
    for c in &all {
        if c.key == key {
            mine.push(c);
            before = Some(Mark::stronger(before, c.mark));
        }
    }
    let mut result = SetCheckResult {
        changed: false,
        created: false,
        before,
        line: mine.first().map(|c| c.line - 1),
    };

    if state == Mark::Open {
        for c in &mine {
            if c.mark != Mark::Open {
                brulion::set_task(&c.reference, " ")?;
                result.changed = true;
            }
        }
        return Ok(Some(result));
    }

    for c in &mine {
        if c.mark == state {
            result.line = Some(c.line - 1);
            return Ok(Some(result)); // already so
        }
    }

    if let Some(first) = mine.first() {
        brulion::set_task(&first.reference, state.status_char())?;
        result.changed = true;
        return Ok(Some(result));
    }

    // A new line: the name as written (white space single), a page habit's as a link.
    let clean = simplify(name);
    let shown = if is_page {
        format!("[[{clean}]]")
    } else {
        clean
    };
    let tag = written().tag;
    // It must read back as this habit's check (a name with a link's alias reads as its label).
    if lower.key_of(&brulion::plain(&format!("{shown} #{tag}"))?)? != key {
        return Ok(None);
    }

    let mark_emoji = if state == Mark::Done { "✅" } else { "❌" };
    let today = brulion::today()?;
    let line_md = format!(
        "- [{}] {shown} #{tag} {mark_emoji} {today}",
        state.status_char()
    );

    let last_other_ref = all.first().and_then(|first| {
        all.iter()
            .rfind(|c| c.path == first.path)
            .map(|c| c.reference.as_str())
    });

    if let Some(anchor_ref) = last_other_ref {
        let new_ref = brulion::insert_block(anchor_ref, &line_md, Some("after"))?;
        result.line = parse_ref_line(&new_ref);
    } else {
        brulion::append_to_journal(date, &line_md)?;
        result.line = None;
        for c in checks_on(lower, date)? {
            if c.key == key {
                result.line = Some(c.line - 1);
                break;
            }
        }
    }

    result.changed = true;
    result.created = true;
    Ok(Some(result))
}
