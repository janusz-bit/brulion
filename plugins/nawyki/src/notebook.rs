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
use crate::syntax::{
    clean_block_def_name, ends_in_unclosed_code_or_comment, extract_inline_tags,
    format_journal_path, format_line_ref, has_stripped_task_syntax, is_check_tag,
    page_title_is_valid_link, scan_template_checks,
};

const MAX_BLOCKS: usize = 20_000;
const CHECK_TAGS: [&str; 2] = ["nawyk", "habit"];
const DEFINING_PROPS: [&str; 2] = ["habit", "nawyk"];
const CACHE_LIMIT: usize = 4096;

static EMPTY_MARKS: Marks = Marks {
    days: BTreeMap::new(),
};

/// Unique identity of a habit: `(folded plain name, sorted lower-cased non-check tags)`.
pub type HabitIdentity = (String, BTreeSet<String>);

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

    /// Lower-cased non-check tags (excluding `nawyk` / `habit`) from a slice of tag names.
    pub fn non_check_tags<S: AsRef<str>>(&mut self, tags: &[S]) -> ApiResult<BTreeSet<String>> {
        let mut out = BTreeSet::new();
        for tag in tags {
            let t = tag.as_ref();
            if !t.is_empty() && !is_check_tag(t) {
                let folded = self.key_of(t)?;
                if !folded.is_empty() {
                    out.insert(folded);
                }
            }
        }
        Ok(out)
    }

    /// Lower-cased non-check tags extracted from inline `#tag` tokens in `text`.
    pub fn non_check_tags_in(&mut self, text: &str) -> ApiResult<BTreeSet<String>> {
        let raw = extract_inline_tags(text);
        self.non_check_tags(&raw)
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
    /// Index of the primary (non-duplicate) habit for each `(plain_key, non_check_tags)`.
    pub by_identity: BTreeMap<HabitIdentity, usize>,
    /// Non-duplicate habit indices grouped by `plain_key`, in definition order.
    pub by_plain_key: BTreeMap<String, Vec<usize>>,
}

/// The habits with every day checked for them. Reading those takes long after years of checks:
/// what needs the definitions alone asks for [`Habits`].
#[derive(Debug)]
pub struct NotebookCache {
    pub defined: Rc<Habits>,
    /// Marks parallel to `defined.habits` (indexed by habit index).
    pub marks: Vec<Marks>,
    /// Plain keys of daily-note checks that do not belong to any defined habit.
    pub undefined: BTreeSet<String>,
}

impl Deref for NotebookCache {
    type Target = Habits;

    fn deref(&self) -> &Habits {
        &self.defined
    }
}

impl NotebookCache {
    pub fn marks_of(&self, idx: usize) -> &Marks {
        self.marks.get(idx).unwrap_or(&EMPTY_MARKS)
    }
}

impl Habits {
    pub fn has_identity(&self, key: &str, tags: &BTreeSet<String>) -> bool {
        self.by_identity
            .contains_key(&(key.to_string(), tags.clone()))
    }

    /// Resolves which habit owns a daily-note check with `(plain_key, non_check_tags)`:
    /// matches the habit with the exact same tags first, else the first habit of that plain key
    /// (matching `study.rs::HabitChecks::owner`).
    pub fn owner_of(&self, plain_key: &str, tags: &BTreeSet<String>) -> Option<usize> {
        let candidates = self.by_plain_key.get(plain_key)?;
        if let Some(&idx) = candidates
            .iter()
            .find(|&&idx| self.habits[idx].tags == *tags)
        {
            return Some(idx);
        }
        candidates.first().copied()
    }

    /// Looks up a non-duplicate habit from a user-supplied name (e.g. `brulion-cli habit set` or
    /// `{{ext:nawyki/seria ...}}`): matches exact `(plain_key, tags)` first, then unique displayed
    /// `name` or unique `plain_key` when no tags were given.
    pub fn find_habit(&self, lower: &mut LowerCache, raw_name: &str) -> ApiResult<Option<usize>> {
        let plain_key = lower.key_of(&brulion::plain(raw_name)?)?;
        if plain_key.is_empty() {
            return Ok(None);
        }
        let tags = lower.non_check_tags_in(raw_name)?;
        if let Some(&idx) = self.by_identity.get(&(plain_key.clone(), tags.clone())) {
            return Ok(Some(idx));
        }
        if tags.is_empty() {
            // Match a habit displayed under `raw_name` (e.g. sole tagged habit `Medytacja #rano`
            // displayed as `Medytacja`, or task-sign habit `Leki ⏫` displayed as `Leki`).
            let folded_raw = lower.key_of(raw_name)?;
            let mut shown_matches = Vec::new();
            for (idx, h) in self.habits.iter().enumerate() {
                if !h.duplicate && lower.key_of(&h.name)? == folded_raw {
                    shown_matches.push(idx);
                }
            }
            if shown_matches.len() == 1 {
                return Ok(Some(shown_matches[0]));
            }
            if let Some(list) = self.by_plain_key.get(&plain_key)
                && list.len() == 1
            {
                return Ok(Some(list[0]));
            }
        }
        Ok(None)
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

fn block_tags_vec(block: &Value) -> Vec<String> {
    block
        .get("tags")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn make_habit(
    lower: &mut LowerCache,
    shown_plain: String,
    write_name: String,
    key: String,
    tags: BTreeSet<String>,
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
    let schedule = lower.parse_schedule_cached(&schedule_text)?;
    let start = start_of(props);
    Ok(Habit {
        name: shown_plain,
        write_name,
        key,
        tags,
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
    tags: Vec<Cow<'a, str>>,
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
    let raw_tags = block_tags_vec(block);
    let tags = lower.non_check_tags(&raw_tags)?;
    Ok(Some(Check {
        reference: block
            .get("ref")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        key,
        tags,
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
                let key = lower.key_of(&brulion::plain(&name)?)?;
                if !key.is_empty() {
                    let tags = lower.non_check_tags_in(&name)?;
                    let h = make_habit(
                        lower,
                        name.clone(),
                        name,
                        key,
                        tags,
                        props,
                        path.clone(),
                        0,
                        path,
                        true,
                    )?;
                    habits.push(h);
                }
            }
        }
    }

    for block in blocks_owned(json!({ "prop": DEFINING_PROPS }))? {
        let shown_plain = block.get("plain").and_then(Value::as_str).unwrap_or("");
        if !shown_plain.is_empty() {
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
            let raw_text = block
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or(shown_plain);
            let cleaned = clean_block_def_name(raw_text);
            let write_name = if cleaned.is_empty() {
                shown_plain.to_string()
            } else {
                cleaned
            };
            let raw_tags = block_tags_vec(&block);
            let tags = lower.non_check_tags(&raw_tags)?;
            // Compute the check-matching key from `write_name` (so task signifiers like `Leki ⏫`
            // keep their signifier in `key`, matching `study.rs::habit_check_key`).
            let write_plain = brulion::plain(&write_name)?;
            let key = lower.key_of(if write_plain.is_empty() {
                shown_plain
            } else {
                &write_plain
            })?;
            // If the definition block only had `#nawyk`/`#habit` (no other tags) and no task
            // syntax, write the plain name so we never emit duplicate `#nawyk #nawyk`.
            let write_name = if tags.is_empty()
                && !has_stripped_task_syntax(&write_name)
                && extract_inline_tags(&write_name)
                    .iter()
                    .any(|t| is_check_tag(t))
            {
                shown_plain.to_string()
            } else {
                write_name
            };
            if !key.is_empty() {
                habits.push(make_habit(
                    lower,
                    shown_plain.to_string(),
                    write_name,
                    key,
                    tags,
                    props,
                    path,
                    line,
                    reference,
                    false,
                )?);
            }
        }
    }

    // Notes by path, then document order (a page's own definition first).
    habits.sort_by(|a, b| {
        a.path
            .cmp(&b.path)
            .then_with(|| b.is_page.cmp(&a.is_page))
            .then_with(|| a.line.cmp(&b.line))
    });

    // Deduplicate by `(plain_key, non_check_tags)` so two habits differing only by tags
    // (e.g. `Leki #rano` and `Leki #wieczór`) are distinct habits, never duplicates.
    let mut by_identity: BTreeMap<HabitIdentity, usize> = BTreeMap::new();
    let mut by_plain_key: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, h) in habits.iter_mut().enumerate() {
        let id = (h.key.clone(), h.tags.clone());
        if let std::collections::btree_map::Entry::Vacant(e) = by_identity.entry(id) {
            e.insert(idx);
            by_plain_key.entry(h.key.clone()).or_default().push(idx);
        } else {
            h.duplicate = true;
        }
    }

    // Match `study.rs::shown_names`: when multiple non-duplicate habits share the same `plain_key`,
    // show each with its full `write_name` (including its distinguishing tags).
    for h in &mut habits {
        let siblings = by_plain_key.get(&h.key).map_or(0, Vec::len);
        if siblings > 1 {
            h.name = h.write_name.clone();
        }
    }

    Ok(Habits {
        revision,
        habits,
        by_identity,
        by_plain_key,
    })
}

/// The marks of every defined habit checked in a daily note, plus undefined check keys.
pub fn scan_marks(
    lower: &mut LowerCache,
    habits: &Habits,
) -> ApiResult<(Vec<Marks>, BTreeSet<String>)> {
    let mut marks = vec![Marks::default(); habits.habits.len()];
    let mut undefined: BTreeSet<String> = BTreeSet::new();
    // Memoize `(plain, sorted raw tags)` -> `Result<owner_idx, undefined_key>` across years of checks.
    type CacheKey = (String, Vec<String>);
    let mut resolved: BTreeMap<CacheKey, Result<usize, Option<String>>> = BTreeMap::new();

    for tag in CHECK_TAGS {
        tagged_blocks(tag, |block| {
            if block.task.is_empty() || block.props.habit.is_some() || block.props.nawyk.is_some() {
                return Ok(());
            }
            let Some(day) = day_of(&block.date) else {
                return Ok(());
            };
            let raw_non_check: Vec<String> = block
                .tags
                .iter()
                .filter(|t| !t.is_empty() && !is_check_tag(t))
                .map(|t| t.to_string())
                .collect();
            let cache_key = (block.plain.to_string(), raw_non_check);
            let target = if let Some(cached) = resolved.get(&cache_key) {
                cached.clone()
            } else {
                let key = lower.key_of(&cache_key.0)?;
                let outcome = if key.is_empty() {
                    Err(None)
                } else {
                    let tags = lower.non_check_tags(&cache_key.1)?;
                    match habits.owner_of(&key, &tags) {
                        Some(owner) => Ok(owner),
                        None => Err(Some(key)),
                    }
                };
                resolved.insert(cache_key, outcome.clone());
                outcome
            };
            match target {
                Ok(owner) => marks[owner].record(day, Mark::from_task(&block.task)),
                Err(Some(undef_key)) => {
                    undefined.insert(undef_key);
                }
                Err(None) => {}
            }
            Ok(())
        })?;
    }
    Ok((marks, undefined))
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

/// The mark of every defined habit checked on day `date`, indexed by habit index.
pub fn marks_on(
    lower: &mut LowerCache,
    habits: &Habits,
    date: &str,
) -> ApiResult<BTreeMap<usize, Mark>> {
    let mut marks: BTreeMap<usize, Mark> = BTreeMap::new();
    for check in checks_on(lower, date)? {
        if let Some(owner) = habits.owner_of(&check.key, &check.tags) {
            let mark = Mark::stronger(marks.get(&owner).copied(), check.mark);
            marks.insert(owner, mark);
        }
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

fn app_get_str(key: &str) -> Option<String> {
    match brulion::app::get(key) {
        Ok(Value::String(s)) => Some(s),
        _ => None,
    }
}

/// Existing daily-note paths for `date`, preferred `journalsFolder` first (matching
/// `brulion_notebook::existing_journal` / `study.rs::journal_paths_for_date`).
fn existing_journal_paths(date: &str) -> ApiResult<Vec<String>> {
    let mut paths: BTreeSet<String> = BTreeSet::new();
    if let Ok(resp) = brulion::query(&format!("type:pages date:{date}"), Some(20), None)
        && let Some(items) = resp.get("items").and_then(Value::as_array)
    {
        for item in items {
            if let Some(title) = item.get("page").and_then(Value::as_str)
                && let Some(page) = brulion::page(title)?
                && let Some(path) = page.get("path").and_then(Value::as_str)
                && !path.is_empty()
            {
                paths.insert(path.to_string());
            }
        }
    }
    for block in blocks_owned(json!({ "from": date, "to": date }))? {
        if let Some(path) = block.get("path").and_then(Value::as_str)
            && !path.is_empty()
        {
            paths.insert(path.to_string());
        }
    }
    let folder = app_get_str("journalsFolder").unwrap_or_else(|| "journals".to_string());
    let preferred = if folder.trim().is_empty() {
        String::new()
    } else {
        format!("{}/", folder.trim().trim_matches('/'))
    };
    let mut out: Vec<String> = paths.into_iter().collect();
    out.sort_by(|a, b| {
        let a_pref = !preferred.is_empty() && a.starts_with(&preferred);
        let b_pref = !preferred.is_empty() && b.starts_with(&preferred);
        (!a_pref, a).cmp(&(!b_pref, b))
    });
    Ok(out)
}

fn check_belongs_to(
    habits: Option<&Habits>,
    target_idx: Option<usize>,
    key: &str,
    tags: &BTreeSet<String>,
    check_key: &str,
    check_tags: &BTreeSet<String>,
) -> bool {
    if let (Some(h), Some(idx)) = (habits, target_idx) {
        h.owner_of(check_key, check_tags) == Some(idx)
    } else {
        check_key == key && check_tags == tags
    }
}

fn find_own_check_line(
    lower: &mut LowerCache,
    habits: Option<&Habits>,
    target_idx: Option<usize>,
    key: &str,
    tags: &BTreeSet<String>,
    date: &str,
) -> ApiResult<Option<i64>> {
    for c in checks_on(lower, date)? {
        if check_belongs_to(habits, target_idx, key, tags, &c.key, &c.tags) {
            return Ok(Some(c.line - 1));
        }
    }
    Ok(None)
}

/// Applies `state` to an existing list of `all` checks on a day (either indexed checks or
/// synthesized template checks after creating the note from a journal template).
#[allow(clippy::too_many_arguments)]
fn apply_to_checks(
    habits: Option<&Habits>,
    target_idx: Option<usize>,
    key: &str,
    tags: &BTreeSet<String>,
    state: Mark,
    line_md: &str,
    all: &[Check],
    mut result: SetCheckResult,
) -> ApiResult<Option<SetCheckResult>> {
    let mut mine: Vec<&Check> = Vec::new();
    let mut before: Option<Mark> = None;
    for c in all {
        if check_belongs_to(habits, target_idx, key, tags, &c.key, &c.tags) {
            mine.push(c);
            before = Some(Mark::stronger(before, c.mark));
        }
    }
    if result.before.is_none() {
        result.before = before;
    }
    if result.line.is_none() {
        result.line = mine.first().map(|c| c.line - 1);
    }

    // Done wins over skipped, skipped over open: every check stronger than `state` must be lowered.
    let mut to_set: Vec<&Check> = mine.iter().copied().filter(|c| c.mark > state).collect();
    let is_so_already = mine.iter().any(|c| c.mark == state);
    if to_set.is_empty()
        && !is_so_already
        && state != Mark::Open
        && let Some(first) = mine.first().copied()
    {
        to_set.push(first);
    }

    if !to_set.is_empty() {
        // Reverse order so multi-line edits in one note never shift earlier line indices.
        for c in to_set.iter().rev() {
            brulion::set_task(&c.reference, state.status_char())?;
        }
        result.changed = true;
        result.line = to_set.first().map(|c| c.line - 1);
        return Ok(Some(result));
    }

    if is_so_already || state == Mark::Open {
        if let Some(c) = mine.iter().find(|c| c.mark == state) {
            result.line = Some(c.line - 1);
        }
        return Ok(Some(result));
    }

    // No check of this habit yet, but another habit has a check on this day: insert after the last
    // check in the first note that has one.
    let last_other_ref = all.first().and_then(|first| {
        all.iter()
            .rfind(|c| c.path == first.path)
            .map(|c| c.reference.as_str())
    });
    if let Some(anchor_ref) = last_other_ref {
        let new_ref = brulion::insert_block(anchor_ref, line_md, Some("after"))?;
        result.line = parse_ref_line(&new_ref);
        result.changed = true;
        result.created = true;
        return Ok(Some(result));
    }

    Ok(None)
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
/// Returns `Ok(None)` when refused (empty name, invalid date, unclosed code/comment, or name
/// cannot round-trip as a check).
/// Returns `Err(msg)` if a host write operation fails.
pub fn set_check(
    lower: &mut LowerCache,
    habits: Option<&Habits>,
    target_idx: Option<usize>,
    name: &str,
    is_page: bool,
    date: &str,
    state: Mark,
) -> ApiResult<Option<SetCheckResult>> {
    let key = lower.key_of(&brulion::plain(name)?)?;
    if key.is_empty() || day_of(date).is_none() {
        return Ok(None);
    }
    let tags = lower.non_check_tags_in(name)?;
    let all = checks_on(lower, date)?;
    let mut mine: Vec<&Check> = Vec::new();
    let mut before: Option<Mark> = None;
    for c in &all {
        if check_belongs_to(habits, target_idx, &key, &tags, &c.key, &c.tags) {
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

    // Existing checks on this day: update in place (handles Open, Skipped lowering all Done
    // checks, and Done ticking an existing Open/Skipped check).
    if state == Mark::Open || !mine.is_empty() {
        return apply_to_checks(habits, target_idx, &key, &tags, state, "", &all, result);
    }

    // Creating a new check line: validate that the line will round-trip cleanly as this habit's
    // check (no stripped task signifiers/comments, valid page link, identical key and tags).
    let clean = simplify(name);
    if is_page && !page_title_is_valid_link(&clean) {
        return Ok(None);
    }
    let shown = if is_page {
        format!("[[{clean}]]")
    } else {
        clean
    };
    if has_stripped_task_syntax(&shown) {
        return Ok(None);
    }
    let tag = written().tag;
    let candidate = format!("{shown} #{tag}");
    let read_back_key = lower.key_of(&brulion::plain(&candidate)?)?;
    if read_back_key != key {
        return Ok(None);
    }
    if is_page {
        if read_back_key != lower.key_of(name)? {
            return Ok(None);
        }
    } else {
        let read_back_tags = lower.non_check_tags_in(&candidate)?;
        if read_back_tags != tags {
            return Ok(None);
        }
    }

    let mark_emoji = if state == Mark::Done { "✅" } else { "❌" };
    let today = brulion::today()?;
    let line_md = format!(
        "- [{}] {shown} #{tag} {mark_emoji} {today}",
        state.status_char()
    );

    // If another habit already has a check on this day, insert right after the last one.
    if !all.is_empty() {
        return apply_to_checks(
            habits, target_idx, &key, &tags, state, &line_md, &all, result,
        );
    }

    // No habit checks exist yet on `date`. Check whether the daily note already exists.
    let existing = existing_journal_paths(date)?;
    if let Some(target_path) = existing.first() {
        if let Some(content) = brulion::read(target_path)?
            && ends_in_unclosed_code_or_comment(&content)
        {
            return Ok(None);
        }
        brulion::append_to_journal(date, &line_md)?;
        result.line = find_own_check_line(lower, habits, target_idx, &key, &tags, date)?;
        result.changed = true;
        result.created = true;
        return Ok(Some(result));
    }

    // The day has no note yet: inspect the journal template before creating it so we tick the
    // template's own line (or insert after another habit's template line) and never create a note
    // whose template ends inside an unclosed code block or comment.
    let tpl_setting = brulion::app::get("journalTemplate");
    let tpl_content = match &tpl_setting {
        Ok(Value::String(path)) if !path.trim().is_empty() => brulion::read(path.trim())?,
        _ => None,
    };

    if let Some(tpl) = tpl_content {
        let raw_tpl_checks = scan_template_checks(&tpl, date);
        let mut tpl_checks: Vec<(usize, String, String, BTreeSet<String>, Mark)> = Vec::new();
        for c in raw_tpl_checks {
            let ck = lower.key_of(&brulion::plain(&c.task_text)?)?;
            if ck.is_empty() {
                continue;
            }
            let ct = lower.non_check_tags(&c.tags)?;
            tpl_checks.push((c.line_0based, c.raw_line, ck, ct, c.mark));
        }

        if !tpl_checks.is_empty() {
            // Materialize the day's note from the template via host (expands all {{variables}}).
            brulion::append_to_journal(date, "")?;
            // Live host (`update_index: true`): index already sees the new note and its checks.
            let live_all = checks_on(lower, date)?;
            if !live_all.is_empty() {
                return apply_to_checks(
                    habits, target_idx, &key, &tags, state, &line_md, &live_all, result,
                );
            }
            // Dry-run CLI host: index is unchanged, so address the template's lines via exact
            // `path#L<n>@<fnv1a8>` references.
            let folder = app_get_str("journalsFolder").unwrap_or_else(|| "journals".to_string());
            let format = app_get_str("journalFileFormat").unwrap_or_default();
            if let Some(journal_path) = format_journal_path(&folder, &format, date) {
                let synthetic: Vec<Check> = tpl_checks
                    .into_iter()
                    .map(|(line_0based, raw_line, ck, ct, mark)| Check {
                        reference: format_line_ref(&journal_path, line_0based, &raw_line),
                        key: ck,
                        tags: ct,
                        mark,
                        path: journal_path.clone(),
                        line: line_0based as i64 + 1,
                    })
                    .collect();
                if let Some(applied) = apply_to_checks(
                    habits,
                    target_idx,
                    &key,
                    &tags,
                    state,
                    &line_md,
                    &synthetic,
                    result.clone(),
                )? {
                    return Ok(Some(applied));
                }
            }
        } else if ends_in_unclosed_code_or_comment(&tpl) {
            return Ok(None);
        }
    } else if !matches!(&tpl_setting, Ok(Value::String(s)) if s.trim().is_empty()) {
        // Host did not expose `journalTemplate` (non-dry-run host with no `on_app`): materialize
        // the day first so we can tick a template's own line if one appeared in the index.
        brulion::append_to_journal(date, "")?;
        let live_all = checks_on(lower, date)?;
        if !live_all.is_empty() {
            return apply_to_checks(
                habits, target_idx, &key, &tags, state, &line_md, &live_all, result,
            );
        }
        let created_notes = existing_journal_paths(date)?;
        if let Some(target_path) = created_notes.first()
            && let Some(content) = brulion::read(target_path)?
            && ends_in_unclosed_code_or_comment(&content)
        {
            return Ok(None);
        }
    }

    brulion::append_to_journal(date, &line_md)?;
    result.line = find_own_check_line(lower, habits, target_idx, &key, &tags, date)?;
    result.changed = true;
    result.created = true;
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_habit(name: &str, write_name: &str, key: &str, tags: &[&str]) -> Habit {
        Habit {
            name: name.to_string(),
            write_name: write_name.to_string(),
            key: key.to_string(),
            tags: tags.iter().map(|s| (*s).to_string()).collect(),
            schedule_text: "codziennie".to_string(),
            schedule: None,
            start: None,
            path: "Nawyki.md".to_string(),
            line: 0,
            reference: "Nawyki.md#L1@00000000".to_string(),
            is_page: false,
            duplicate: false,
        }
    }

    #[test]
    fn owner_of_distinguishes_tags_and_falls_back_to_first() {
        let h0 = test_habit("Leki #rano", "Leki #rano", "leki", &["rano"]);
        let h1 = test_habit("Leki #wieczór", "Leki #wieczór", "leki", &["wieczór"]);
        let h2 = test_habit("Bieg #sport", "Bieg #sport", "bieg", &["sport"]);
        let h3 = test_habit("Bieg", "Bieg", "bieg", &[]);

        let mut by_identity = BTreeMap::new();
        by_identity.insert(("leki".into(), h0.tags.clone()), 0);
        by_identity.insert(("leki".into(), h1.tags.clone()), 1);
        by_identity.insert(("bieg".into(), h2.tags.clone()), 2);
        by_identity.insert(("bieg".into(), h3.tags.clone()), 3);

        let mut by_plain_key = BTreeMap::new();
        by_plain_key.insert("leki".into(), vec![0, 1]);
        by_plain_key.insert("bieg".into(), vec![2, 3]);

        let habits = Habits {
            revision: 1,
            habits: vec![h0, h1, h2, h3],
            by_identity,
            by_plain_key,
        };

        let rano = BTreeSet::from(["rano".to_string()]);
        let wieczor = BTreeSet::from(["wieczór".to_string()]);
        let sport = BTreeSet::from(["sport".to_string()]);
        let empty = BTreeSet::new();

        assert_eq!(habits.owner_of("leki", &rano), Some(0));
        assert_eq!(habits.owner_of("leki", &wieczor), Some(1));
        assert_eq!(habits.owner_of("leki", &empty), Some(0));
        assert_eq!(habits.owner_of("bieg", &sport), Some(2));
        assert_eq!(habits.owner_of("bieg", &empty), Some(3));
        assert_eq!(habits.owner_of("nieznany", &empty), None);
    }
}
