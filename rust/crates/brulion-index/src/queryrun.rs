//! Query execution (docs/SYNTAX.md §10) over a [`VaultIndex`] (`queryrun.cpp`): [`run_query`] and
//! [`QueryCache`] (`querycache.h`) — one code path: `run_query` is a cache without history.
//!
//! A match keeps its note's record (`Arc<Entry>`) where the C++ keeps a pointer: read while the
//! index is at the version the matches were brought up to, else the note is looked up by path
//! (the C++'s `trustEntries`).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use brulion_dates::{
    DateExpr, DateRange, DateSpec, SpecialDate, compare_date_specs, iso_date, parse_iso_date,
    resolve_date_expr,
};
use brulion_markdown::{
    Block, BlockKind, LinkKind, ParsedNote, Priority, Reminder, Task, TaskStatus, Value,
    names_from, parse_number_input, tasks_ignored,
};
use brulion_text::fold_key;
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use jiff::civil::{Date, Time, Weekday};

use crate::Tr;
use crate::notecache::{IndexFollower, NoteCacheSync};
use crate::query::{
    Query, QueryDateCondition, QueryDateField, QueryDateOp, QueryFilter, QueryFilterKind,
    QueryGroup, QueryGroupKey, QueryItem, QueryOptions, QueryPropertyCondition, QueryPropertyOp,
    QueryResult, QuerySort, QuerySortKey, QueryType, messages, query_priority_label,
    query_property_key, query_status_label,
};
use crate::resolve::{TargetForm, clean_target, link_key};
use crate::textutil::{glob_match, is_this_page_value, lower};
use crate::vaultindex::{Entry, SharedPath, VaultIndex, tag_name};

fn priority_rank(p: Priority) -> i32 {
    match p {
        Priority::Highest => 0,
        Priority::High => 1,
        Priority::Medium => 2,
        Priority::None => 3,
        Priority::Low => 4,
        Priority::Lowest => 5,
    }
}

fn status_rank(s: TaskStatus) -> i32 {
    match s {
        TaskStatus::Doing => 0,
        TaskStatus::Todo => 1,
        TaskStatus::Deferred => 2,
        TaskStatus::Done => 3,
        TaskStatus::Cancelled => 4,
    }
}

fn status_key(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Todo => "todo",
        TaskStatus::Doing => "doing",
        TaskStatus::Done => "done",
        TaskStatus::Cancelled => "cancelled",
        TaskStatus::Deferred => "deferred",
    }
}

fn priority_key(p: Priority) -> &'static str {
    match p {
        Priority::Highest => "highest",
        Priority::High => "high",
        Priority::Medium => "medium",
        Priority::None => "none",
        Priority::Low => "low",
        Priority::Lowest => "lowest",
    }
}

fn date_field_of(key: QuerySortKey) -> QueryDateField {
    match key {
        QuerySortKey::Scheduled => QueryDateField::Scheduled,
        QuerySortKey::Start => QueryDateField::Start,
        QuerySortKey::Done => QueryDateField::Done,
        QuerySortKey::Created => QueryDateField::Created,
        QuerySortKey::Remind => QueryDateField::Remind,
        QuerySortKey::Date => QueryDateField::Date,
        _ => QueryDateField::Due,
    }
}

fn is_closed(s: TaskStatus) -> bool {
    s == TaskStatus::Done || s == TaskStatus::Cancelled
}

// ---- workouts and ignored pages ------------------------------------------------------------------

fn is_workout_tag(tag: &str) -> bool {
    tag == "trening" || tag == "workout"
}

fn names_workout_tag(query: &Query) -> bool {
    query.filters.iter().any(|f| {
        f.kind == QueryFilterKind::Tag && !f.negate && f.values.iter().any(|v| is_workout_tag(v))
    })
}

fn has_workouts(note: &ParsedNote) -> bool {
    note.journal_date.is_some() && note.tags.iter().any(|t| is_workout_tag(t))
}

fn names_pages(query: &Query) -> bool {
    query
        .filters
        .iter()
        .any(|f| (f.kind == QueryFilterKind::Page || f.kind == QueryFilterKind::Path) && !f.negate)
}

fn is_exercise_line(note: &ParsedNote, block: usize) -> bool {
    let mut p = note.blocks[block].parent;
    while let Some(i) = p {
        if note.blocks[i].tags.iter().any(|t| is_workout_tag(t)) {
            return true;
        }
        p = note.blocks[i].parent;
    }
    false
}

/// An item under evaluation.
#[derive(Clone, Copy)]
struct View<'a> {
    entry: Option<&'a Arc<Entry>>,
    block: Option<usize>,
    task: Option<&'a Arc<Task>>,
    reminder: Option<&'a Reminder>,
}

impl<'a> View<'a> {
    fn empty() -> Self {
        View {
            entry: None,
            block: None,
            task: None,
            reminder: None,
        }
    }
    fn entry(&self) -> &'a Arc<Entry> {
        self.entry.expect("a view of a note")
    }
    fn note(&self) -> &'a ParsedNote {
        &self.entry().note
    }
    fn path(&self) -> &'a str {
        &self.entry().path
    }
    fn line(&self) -> usize {
        if let Some(r) = self.reminder {
            return r.line;
        }
        self.block.map_or(0, |b| self.note().blocks[b].line)
    }
}

struct Candidate<'a> {
    view: View<'a>,
    reminder: Option<usize>,
}

#[derive(Debug, Clone, Default)]
struct GroupInfo {
    key: String,
    label: String,
    label_tr: Option<Tr>,
    rank: i32,
    order: String,
    number: f64,
    value: String,
}

fn group_info(key: &str, label: &str, rank: i32, order: &str) -> GroupInfo {
    GroupInfo {
        key: key.to_owned(),
        label: label.to_owned(),
        rank,
        order: order.to_owned(),
        ..Default::default()
    }
}

fn group_tr(label: Tr, rank: i32) -> GroupInfo {
    GroupInfo {
        label: label.english(),
        label_tr: Some(label),
        rank,
        ..Default::default()
    }
}

// ---- property values ----------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct PropertyItem {
    text: String,
    folded: String,
    link: String,
    number: Option<f64>,
    date: Option<DateSpec>,
    boolean: Option<bool>,
}

const PROPERTY_NUMBER_RANK: i32 = 0;
const PROPERTY_DATE_RANK: i32 = 1;
const PROPERTY_BOOL_RANK: i32 = 2;
const PROPERTY_TEXT_RANK: i32 = 3;

fn two_digits(s: &str) -> Option<u8> {
    let b = s.as_bytes();
    (b.len() == 2 && b[0].is_ascii_digit() && b[1].is_ascii_digit())
        .then(|| (b[0] - b'0') * 10 + (b[1] - b'0'))
}

/// `QTime::fromString(s, "HH:mm")`, else `"HH:mm:ss"`.
fn property_time(s: &str) -> Option<Time> {
    let parts: Vec<&str> = s.split(':').collect();
    let (h, m, sec) = match parts.as_slice() {
        [h, m] => (two_digits(h)?, two_digits(m)?, 0),
        [h, m, s] => (two_digits(h)?, two_digits(m)?, two_digits(s)?),
        _ => return None,
    };
    Time::new(h as i8, m as i8, sec as i8, 0).ok()
}

/// "YYYY-MM-DD", "YYYY-MM-DD HH:mm[:ss]" / "…THH:mm[:ss]" (valid) as a date.
fn property_date(t: &str) -> Option<DateSpec> {
    let b = t.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' || !t.is_char_boundary(10) {
        return None;
    }
    let d = parse_iso_date(&t[..10])?;
    if b.len() == 10 {
        return Some(DateSpec::day(d));
    }
    if b[10] != b'T' && b[10] != b' ' {
        return None;
    }
    let tm = property_time(&t[11..])?;
    Some(DateSpec::new(d, Some(tm)))
}

fn number_of(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Double(d) => Some(*d),
        _ => None,
    }
}

/// A text value: a `[[link]]`, a date, a number, true / false, else a text.
fn property_text(written: &str) -> PropertyItem {
    let mut item = PropertyItem {
        text: written.trim().to_owned(),
        ..Default::default()
    };
    let t = item.text.clone();
    if t.starts_with("[[") && t.ends_with("]]") && t.len() > 4 {
        let mut target = &t[2..t.len() - 2];
        if let Some(bar) = target.find('|') {
            target = &target[..bar];
        }
        item.link = target.trim().to_owned();
        item.folded = fold_key(&item.link);
        item.date = property_date(&item.link);
        return item;
    }
    item.folded = fold_key(&t);
    item.date = property_date(&t);
    if item.date.is_some() {
        return item;
    }
    if t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("false") {
        item.boolean = Some(t.eq_ignore_ascii_case("true"));
        return item;
    }
    item.number = parse_number_input(&t).as_ref().and_then(number_of);
    item
}

fn is_names_key(folded: &str) -> bool {
    matches!(folded, "tags" | "tag" | "aliases" | "alias")
}

fn add_property_items(v: &Value, logseq: bool, out: &mut Vec<PropertyItem>, depth: usize) {
    if depth > 4 || v.is_null() {
        return;
    }
    match v {
        Value::Bool(b) => {
            let s = if *b { "true" } else { "false" };
            out.push(PropertyItem {
                boolean: Some(*b),
                text: s.to_owned(),
                folded: s.to_owned(),
                ..Default::default()
            });
        }
        Value::Int(_) | Value::Double(_) => {
            let s = v.to_qstring();
            out.push(PropertyItem {
                number: number_of(v),
                text: s.clone(),
                folded: s,
                ..Default::default()
            });
        }
        Value::String(s) => {
            let t = s.trim();
            if !t.is_empty() {
                out.push(property_text(t));
            }
        }
        Value::StringList(names) => {
            for name in names {
                if name.trim().is_empty() {
                    continue;
                }
                if !logseq {
                    out.push(property_text(name));
                    continue;
                }
                let text = name.trim().to_owned();
                out.push(PropertyItem {
                    link: text.clone(),
                    folded: fold_key(&text),
                    date: property_date(&text),
                    text,
                    ..Default::default()
                });
            }
        }
        Value::List(list) => {
            if list.len() == 1
                && depth > 0
                && let Value::String(s) = &list[0]
            {
                out.push(property_text(&format!("[[{s}]]")));
                return;
            }
            for item in list {
                add_property_items(item, logseq, out, depth + 1);
            }
        }
        _ => {}
    }
}

fn items_of(folded: &str, value: &Value, logseq: bool) -> Vec<PropertyItem> {
    let mut items = Vec::new();
    if is_names_key(folded) {
        for name in names_from(value, folded.starts_with("tag")) {
            items.push(PropertyItem {
                folded: fold_key(&name),
                link: name.clone(),
                text: name,
                ..Default::default()
            });
        }
    } else {
        add_property_items(value, logseq, &mut items, 0);
    }
    items
}

// ---- matches ------------------------------------------------------------------------------------

/// A sort value of an item (`present` false = missing, sorts last).
#[derive(Debug, Clone, Default)]
struct SortValue {
    present: bool,
    number: i32,
    text: String,
    date: Option<DateSpec>,
    name_key: String,
    real: f64,
}

/// A match of a query: where it is and what it sorts by.
#[derive(Debug, Clone)]
struct QueryMatch {
    path: SharedPath,
    entry: Arc<Entry>,
    block: Option<usize>,
    reminder: Option<usize>,
    line: usize,
    keys: Vec<SortValue>,
    title: String,
    title_key: String,
    at: Option<DateSpec>,
}

fn cmp_spec(a: &Option<DateSpec>, b: &Option<DateSpec>) -> i32 {
    match (a, b) {
        (Some(a), Some(b)) => ord_i32(compare_date_specs(a, b)),
        (None, None) => 0,
        (None, Some(_)) => -1,
        (Some(_), None) => 1,
    }
}

fn ord_i32(o: Ordering) -> i32 {
    match o {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

fn name_sort_key(s: &str) -> String {
    brulion_text::name_sort_key(s)
}

fn compare_name_keys(ka: &str, a: &str, kb: &str, b: &str) -> i32 {
    ord_i32(brulion_text::compare_name_keys(ka, a, kb, b))
}

/// The value read once per run of a property condition.
#[derive(Debug, Clone, Default)]
struct ConditionValue {
    folded: String,
    folded_to: String,
    number: Option<f64>,
    number_to: Option<f64>,
    date: Option<DateExpr>,
    boolean: Option<bool>,
    link: String,
}

/// A note's page property: its folded key, its name as written, the value and where.
#[derive(Debug, Clone)]
struct RawProperty {
    key: String,
    value: Value,
    logseq: bool,
}

#[expect(
    clippy::disallowed_types,
    reason = "per-run O(1) memoization caches keyed by entry/AST pointers and folded strings; lookup-only and never iterated for output order"
)]
struct Runner<'q> {
    query: &'q Query,
    index: &'q VaultIndex,
    today: Date,
    week_start: Weekday,
    options: &'q QueryOptions,
    effective_tags: std::collections::HashMap<*const Entry, Vec<Option<Vec<String>>>>,
    exprs: std::collections::HashMap<*const QueryDateCondition, Option<DateExpr>>,
    resolved: std::collections::HashMap<String, Option<SharedPath>>,
    ref_lines: std::collections::HashMap<String, std::collections::HashSet<usize>>,
    ref_tags: std::collections::HashMap<String, std::collections::HashSet<String>>,
    folded: std::collections::HashMap<String, String>,
    page_props: std::collections::HashMap<*const Entry, Vec<RawProperty>>,
    folded_keys: std::collections::HashMap<String, String>,
    conditions: std::collections::HashMap<*const QueryPropertyCondition, ConditionValue>,
    trust_entries: bool,
}

impl<'q> Runner<'q> {
    #[expect(
        clippy::disallowed_types,
        reason = "initializes per-run O(1) memoization caches on Runner; lookup-only"
    )]
    fn new(
        query: &'q Query,
        index: &'q VaultIndex,
        today: Date,
        week_start: Weekday,
        options: &'q QueryOptions,
    ) -> Self {
        Runner {
            query,
            index,
            today,
            week_start,
            options,
            effective_tags: std::collections::HashMap::new(),
            exprs: std::collections::HashMap::new(),
            resolved: std::collections::HashMap::new(),
            ref_lines: std::collections::HashMap::new(),
            ref_tags: std::collections::HashMap::new(),
            folded: std::collections::HashMap::new(),
            page_props: std::collections::HashMap::new(),
            folded_keys: std::collections::HashMap::new(),
            conditions: std::collections::HashMap::new(),
            trust_entries: true,
        }
    }

    fn matches_of(&mut self, e: &Arc<Entry>, out: &mut Vec<QueryMatch>) {
        let mut cands: Vec<Candidate<'_>> = Vec::new();
        let blocks = &e.note.blocks;
        match self.query.kind {
            QueryType::Pages => cands.push(Candidate {
                view: View {
                    entry: Some(e),
                    ..View::empty()
                },
                reminder: None,
            }),
            QueryType::Tasks => {
                if !(tasks_ignored(&e.note) && !names_pages(self.query)) {
                    let workouts = !names_workout_tag(self.query) && has_workouts(&e.note);
                    for &i in e.task_blocks() {
                        if !workouts || !is_exercise_line(&e.note, i) {
                            cands.push(Candidate {
                                view: View {
                                    entry: Some(e),
                                    block: Some(i),
                                    task: blocks[i].task.as_ref(),
                                    reminder: None,
                                },
                                reminder: None,
                            });
                        }
                    }
                }
            }
            QueryType::Blocks => {
                for (i, b) in blocks.iter().enumerate() {
                    if b.kind == BlockKind::Frontmatter
                        || (b.kind == BlockKind::Code && b.lang == "query")
                    {
                        continue;
                    }
                    cands.push(Candidate {
                        view: View {
                            entry: Some(e),
                            block: Some(i),
                            task: b.task.as_ref(),
                            reminder: None,
                        },
                        reminder: None,
                    });
                }
            }
            QueryType::Reminders => {
                for &i in e.reminder_blocks() {
                    let b = &blocks[i];
                    for (r, rem) in b.reminders.iter().enumerate() {
                        cands.push(Candidate {
                            view: View {
                                entry: Some(e),
                                block: Some(i),
                                task: b.task.as_ref(),
                                reminder: Some(rem),
                            },
                            reminder: Some(r),
                        });
                    }
                }
            }
        }
        cands.retain(|c| self.matches_all(&c.view));
        if self.query.kind == QueryType::Blocks {
            collapse_nested(&mut cands);
        }
        if cands.is_empty() {
            return;
        }
        let mut title_key: Option<String> = None;
        for c in &cands {
            let mut keys = Vec::with_capacity(self.query.sort.len());
            for s in &self.query.sort {
                let mut v = self.sort_value(s, &c.view);
                if s.key == QuerySortKey::Page {
                    v.name_key = title_key
                        .get_or_insert_with(|| name_sort_key(&e.note.title))
                        .clone();
                }
                keys.push(v);
            }
            let (title, tkey) = if self.query.kind == QueryType::Pages {
                (
                    e.note.title.clone(),
                    title_key
                        .get_or_insert_with(|| name_sort_key(&e.note.title))
                        .clone(),
                )
            } else {
                (String::new(), String::new())
            };
            out.push(QueryMatch {
                path: e.path.clone(),
                entry: e.clone(),
                block: c.view.block,
                reminder: c.reminder,
                line: c.view.line(),
                keys,
                title,
                title_key: tkey,
                at: c.view.reminder.map(|r| r.at),
            });
        }
    }

    // ---- filters ----------------------------------------------------------------------------------

    fn matches_all(&mut self, view: &View<'_>) -> bool {
        let filters = &self.query.filters;
        filters.iter().all(|f| self.test(f, view) != f.negate)
    }

    fn test(&mut self, f: &QueryFilter, view: &View<'_>) -> bool {
        match f.kind {
            QueryFilterKind::Status => view.task.is_some_and(|t| f.statuses.contains(&t.status)),
            QueryFilterKind::Priority => view
                .task
                .is_some_and(|t| f.priorities.contains(&t.priority)),
            QueryFilterKind::Tag => {
                let tags = self.effective_tags(view);
                f.values.iter().any(|v| {
                    tags.iter().any(|t| {
                        t == v
                            || (t.len() > v.len()
                                && t.starts_with(v.as_str())
                                && t.as_bytes()[v.len()] == b'/')
                    })
                })
            }
            QueryFilterKind::Page => f.values.iter().any(|v| self.page_matches(v, view)),
            QueryFilterKind::Path => f.values.iter().any(|v| self.path_matches(v, view)),
            QueryFilterKind::Ref => f.values.iter().any(|v| self.ref_matches(v, view)),
            QueryFilterKind::Text => f.values.iter().any(|v| self.text_matches(v, view)),
            QueryFilterKind::Date => f.dates.iter().any(|c| self.date_matches(f.field, c, view)),
            QueryFilterKind::Property => {
                let items = self.property_items(view, &f.property).0;
                f.conditions.iter().any(|c| match c.op {
                    QueryPropertyOp::None => items.is_empty(),
                    QueryPropertyOp::Any => !items.is_empty(),
                    _ => items.iter().any(|item| self.property_matches(c, item)),
                })
            }
            QueryFilterKind::Is => {
                let Some(task) = view.task else {
                    return false;
                };
                f.values.iter().any(|v| match v.as_str() {
                    "blocked" => self
                        .index
                        .is_task_blocked(view.path(), view.block.unwrap_or(usize::MAX)),
                    "blocking" => self
                        .index
                        .is_task_blocking(view.path(), view.block.unwrap_or(usize::MAX)),
                    "running" => task.clock_start.is_some(),
                    "tracked" => task.clocked_seconds > 0 || task.clock_start.is_some(),
                    _ => false,
                })
            }
        }
    }

    fn folded(&mut self, value: &str) -> String {
        if let Some(f) = self.folded.get(value) {
            return f.clone();
        }
        let f = fold_key(value);
        self.folded.insert(value.to_owned(), f.clone());
        f
    }

    fn resolve_cached(&mut self, target: &str) -> Option<SharedPath> {
        if let Some(r) = self.resolved.get(target) {
            return r.clone();
        }
        let r = self.index.resolve_link(target, &self.options.current_path);
        self.resolved.insert(target.to_owned(), r.clone());
        r
    }

    fn page_matches(&mut self, value: &str, view: &View<'_>) -> bool {
        let v = value.trim();
        let fv = self.folded(v);
        if is_this_page_value(&fv) {
            return !self.options.current_path.is_empty()
                && self.options.current_path == view.path();
        }
        let e = view.entry();
        if v.contains('*') {
            return glob_match(&e.folded_path, &fv, false)
                || e.names.iter().any(|n| glob_match(&n.folded, &fv, false));
        }
        e.folded_path == fv
            || e.names.iter().any(|n| n.folded == fv)
            || self.resolve_cached(v).as_deref() == Some(view.path())
    }

    fn path_matches(&mut self, value: &str, view: &View<'_>) -> bool {
        let p = self.folded(value.trim());
        let mut prefix = p.as_str();
        while let Some(rest) = prefix.strip_prefix("./") {
            prefix = rest;
        }
        while let Some(rest) = prefix.strip_prefix('/') {
            prefix = rest;
        }
        let fp = fold_key(view.path());
        if prefix.contains('*') {
            glob_match(&fp, prefix, true)
        } else {
            fp.starts_with(prefix)
        }
    }

    fn ref_matches(&mut self, value: &str, view: &View<'_>) -> bool {
        let blocks = &view.note().blocks;
        let lines = self.ref_lines_of(view.path(), value);
        if !lines.is_empty() {
            let Some(start) = view.block else {
                return true;
            };
            let mut b = Some(start);
            while let Some(i) = b {
                if lines
                    .iter()
                    .any(|&l| l >= blocks[i].line && l <= blocks[i].own_end_line)
                {
                    return true;
                }
                b = blocks[i].parent;
            }
        }
        let keys = self.ref_tags_of(value);
        if keys.is_empty() {
            return false;
        }
        let named = |tags: &[String]| tags.iter().any(|t| keys.contains(t));
        let Some(start) = view.block else {
            return named(&view.note().tags);
        };
        let mut b = Some(start);
        while let Some(i) = b {
            if named(&blocks[i].tags) {
                return true;
            }
            b = blocks[i].parent;
        }
        false
    }

    #[expect(
        clippy::disallowed_types,
        reason = "O(1) membership-lookup cache of tag keys naming a target page; never iterated"
    )]
    fn ref_tags_of(&mut self, value: &str) -> std::collections::HashSet<String> {
        if let Some(t) = self.ref_tags.get(value) {
            return t.clone();
        }
        let mut keys: Vec<String> = Vec::new();
        let fv = self.folded(value.trim());
        if is_this_page_value(&fv) {
            if !self.options.current_path.is_empty() {
                keys = self.index.tags_naming(&self.options.current_path);
            }
        } else if let Some(target) = self.resolve_cached(value) {
            keys = self.index.tags_naming(&target);
        } else {
            let name = tag_name(&clean_target(value, TargetForm::Raw));
            if !name.is_empty() {
                keys.push(lower(&name));
            }
        }
        let set: std::collections::HashSet<String> = keys.into_iter().collect();
        self.ref_tags.insert(value.to_owned(), set.clone());
        set
    }

    #[expect(
        clippy::disallowed_types,
        reason = "O(1) membership-lookup cache of matching line numbers per (path, value); never iterated"
    )]
    fn ref_lines_of(&mut self, path: &str, value: &str) -> std::collections::HashSet<usize> {
        let cache_key = format!("{path}\u{0}{value}");
        if let Some(l) = self.ref_lines.get(&cache_key) {
            return l.clone();
        }
        let fv = self.folded(value.trim());
        let target: Option<SharedPath> = if is_this_page_value(&fv) {
            if self.options.current_path.is_empty() {
                self.ref_lines
                    .insert(cache_key, std::collections::HashSet::new());
                return std::collections::HashSet::new();
            }
            Some(SharedPath::from(self.options.current_path.as_str()))
        } else {
            self.resolve_cached(value)
        };
        let mut lines = std::collections::HashSet::new();
        let key = link_key(value, TargetForm::Raw);
        for l in self.index.outgoing_links(path) {
            let by_id = l.link.kind == LinkKind::BlockRef || l.link.kind == LinkKind::BlockEmbed;
            let hit = match &target {
                Some(t) => l.target.as_deref() == Some(&**t),
                None => {
                    !by_id
                        && l.target.is_none()
                        && link_key(&l.link.target, TargetForm::Parsed) == key
                }
            };
            if hit {
                lines.insert(l.link.line);
            }
        }
        self.ref_lines.insert(cache_key, lines.clone());
        lines
    }

    fn text_matches(&mut self, value: &str, view: &View<'_>) -> bool {
        let needle = self.folded(value);
        match view.block {
            Some(b) => view
                .entry()
                .folded_block_texts()
                .get(b)
                .is_some_and(|t| t.contains(&needle)),
            None => view.entry().folded_title_and_content().contains(&needle),
        }
    }

    fn date_values(&self, field: QueryDateField, view: &View<'_>) -> Vec<DateSpec> {
        let t = view.task;
        let mut out = Vec::new();
        match field {
            QueryDateField::Due => out.extend(t.and_then(|t| t.due)),
            QueryDateField::Scheduled => out.extend(t.and_then(|t| t.scheduled)),
            QueryDateField::Start => out.extend(t.and_then(|t| t.start)),
            QueryDateField::Done => out.extend(t.and_then(|t| t.done_date).map(DateSpec::day)),
            QueryDateField::Created => out.extend(t.and_then(|t| t.created).map(DateSpec::day)),
            QueryDateField::Date => out.extend(view.note().journal_date.map(DateSpec::day)),
            QueryDateField::Remind => match view.reminder {
                Some(r) => out.push(r.at),
                None => {
                    let list = match view.block {
                        Some(b) => &view.note().blocks[b].reminders,
                        None => &view.note().reminders,
                    };
                    out.extend(list.iter().map(|r| r.at));
                }
            },
        }
        out
    }

    fn is_overdue(&self, field: QueryDateField, value: &DateSpec, view: &View<'_>) -> bool {
        let open = view.task.is_none_or(|t| !is_closed(t.status));
        match field {
            QueryDateField::Remind => {
                if !open {
                    return false;
                }
                if value.date != self.today {
                    return value.date < self.today;
                }
                value.time.unwrap_or(Time::midnight())
                    < self.options.now.unwrap_or(Time::midnight())
            }
            QueryDateField::Due | QueryDateField::Scheduled | QueryDateField::Start => {
                open && value.date < self.today
            }
            _ => value.date < self.today,
        }
    }

    fn date_matches(
        &mut self,
        field: QueryDateField,
        cond: &QueryDateCondition,
        view: &View<'_>,
    ) -> bool {
        let key = cond as *const QueryDateCondition;
        let expr = match self.exprs.get(&key) {
            Some(e) => *e,
            None => {
                let e = resolve_date_expr(&cond.expr, self.today, self.week_start);
                self.exprs.insert(key, e);
                e
            }
        };
        let Some(expr) = expr else {
            return false;
        };
        let values = self.date_values(field, view);
        match expr {
            DateExpr::Special(SpecialDate::None) => values.is_empty(),
            DateExpr::Special(SpecialDate::Any) => !values.is_empty(),
            DateExpr::Special(SpecialDate::Overdue) => {
                values.iter().any(|v| self.is_overdue(field, v, view))
            }
            DateExpr::Range(range) => values.iter().any(|v| {
                let d = v.date;
                match cond.op {
                    QueryDateOp::Before => d < range.from,
                    QueryDateOp::OnOrBefore => d <= range.to,
                    QueryDateOp::After => d > range.to,
                    QueryDateOp::OnOrAfter => d >= range.from,
                    QueryDateOp::Within => range.contains(d),
                }
            }),
        }
    }

    fn effective_tags(&mut self, view: &View<'_>) -> Vec<String> {
        let Some(block) = view.block else {
            return view.note().tags.clone();
        };
        let e = view.entry();
        let blocks = &e.note.blocks;
        let per_block = self
            .effective_tags
            .entry(Arc::as_ptr(e))
            .or_insert_with(|| vec![None; blocks.len()]);
        if let Some(t) = &per_block[block] {
            return t.clone();
        }
        let mut tags: Vec<String> = e.page_tags().to_vec();
        let mut b = Some(block);
        while let Some(i) = b {
            for t in &blocks[i].tags {
                if !tags.contains(t) {
                    tags.push(t.clone());
                }
            }
            b = blocks[i].parent;
        }
        per_block[block] = Some(tags.clone());
        tags
    }

    // ---- properties -------------------------------------------------------------------------------

    fn folded_key(&mut self, key: &str) -> String {
        if let Some(k) = self.folded_keys.get(key) {
            return k.clone();
        }
        let k = query_property_key(key);
        self.folded_keys.insert(key.to_owned(), k.clone());
        k
    }

    fn page_properties(&mut self, entry: &Arc<Entry>) -> Vec<RawProperty> {
        let ptr = Arc::as_ptr(entry);
        if let Some(p) = self.page_props.get(&ptr) {
            return p.clone();
        }
        let mut out: Vec<RawProperty> = Vec::new();
        let note = &entry.note;
        let mut add = |this: &mut Self, key: &str, value: &Value, logseq: bool| {
            let k = this.folded_key(key);
            if k.is_empty() || out.iter().any(|p| p.key == k) {
                return;
            }
            out.push(RawProperty {
                key: k,
                value: value.clone(),
                logseq,
            });
        };
        for (key, value) in &note.frontmatter {
            add(self, key, value, false);
        }
        for (key, value) in &note.properties {
            add(self, key, value, true);
        }
        self.page_props.insert(ptr, out.clone());
        out
    }

    /// The values of the property `key` (folded) of an item, and whether the key is there.
    fn property_items(&mut self, view: &View<'_>, key: &str) -> (Vec<PropertyItem>, bool) {
        let Some(entry) = view.entry else {
            return (Vec::new(), false);
        };
        let blocks = &entry.note.blocks;
        let mut b = view.block;
        while let Some(i) = b.filter(|&i| i < blocks.len()) {
            for (k, value) in &blocks[i].properties {
                if self.folded_key(k) != key {
                    continue;
                }
                let mut items = Vec::new();
                add_property_items(value, true, &mut items, 0);
                return (items, true);
            }
            b = blocks[i].parent;
        }
        for p in self.page_properties(entry) {
            if p.key == key {
                return (items_of(&p.key, &p.value, p.logseq), true);
            }
        }
        (Vec::new(), false)
    }

    fn condition_value(&mut self, c: &QueryPropertyCondition) -> ConditionValue {
        let ptr = c as *const QueryPropertyCondition;
        if let Some(v) = self.conditions.get(&ptr) {
            return v.clone();
        }
        let mut v = ConditionValue::default();
        let value = c.value.trim();
        v.folded = fold_key(value);
        if !c.quoted {
            if value.starts_with("[[") && value.ends_with("]]") && value.len() > 4 {
                v.link = value[2..value.len() - 2].trim().to_owned();
                v.folded = fold_key(&v.link);
                if let Some(bar) = v.link.find('|') {
                    v.link = v.link[..bar].trim().to_owned();
                }
            }
            let plain = if v.link.is_empty() {
                value.to_owned()
            } else {
                v.link.clone()
            };
            v.number = parse_number_input(&plain).as_ref().and_then(number_of);
            match v.folded.as_str() {
                "true" | "yes" | "tak" | "ja" | "wahr" => v.boolean = Some(true),
                "false" | "no" | "nie" | "nein" | "falsch" => v.boolean = Some(false),
                _ => {}
            }
            if c.op == QueryPropertyOp::Range {
                let to = c.to.trim();
                v.folded_to = fold_key(to);
                v.number_to = parse_number_input(to).as_ref().and_then(number_of);
                v.date = resolve_date_expr(&format!("{plain}..{to}"), self.today, self.week_start);
            } else {
                v.date = resolve_date_expr(&plain, self.today, self.week_start);
            }
        }
        self.conditions.insert(ptr, v.clone());
        v
    }

    fn same_link(&mut self, a: &str, b: &str) -> bool {
        if a.is_empty() || b.is_empty() {
            return false;
        }
        if self.folded(a) == self.folded(b) {
            return true;
        }
        let x = self.resolve_cached(a);
        x.is_some() && x == self.resolve_cached(b)
    }

    fn property_matches(&mut self, c: &QueryPropertyCondition, item: &PropertyItem) -> bool {
        let v = self.condition_value(c);
        let number_compare = |x: f64| -> Option<i32> {
            let y = v.number?;
            Some(if x < y {
                -1
            } else if x > y {
                1
            } else {
                0
            })
        };
        let date_range = || -> Option<DateRange> {
            match v.date {
                Some(DateExpr::Range(r)) => Some(r),
                _ => None,
            }
        };
        match c.op {
            QueryPropertyOp::None | QueryPropertyOp::Any => return false,
            QueryPropertyOp::Glob => {
                return glob_match(&item.folded, &v.folded, false)
                    || (!item.link.is_empty()
                        && glob_match(&self.folded(&item.link), &v.folded, false));
            }
            QueryPropertyOp::Equals => {
                if c.quoted {
                    return item.folded == v.folded
                        || (!item.link.is_empty() && self.folded(&item.link) == v.folded);
                }
                if !v.link.is_empty() {
                    return item.folded == v.folded
                        || (!item.link.is_empty() && self.same_link(&v.link, &item.link));
                }
                if let (Some(a), Some(b)) = (item.boolean, v.boolean) {
                    return a == b;
                }
                if let (Some(x), Some(_)) = (item.number, v.number) {
                    return number_compare(x) == Some(0);
                }
                if let (Some(d), Some(expr)) = (item.date, v.date) {
                    match expr {
                        DateExpr::Special(s) => {
                            return if s == SpecialDate::Overdue {
                                d.date < self.today
                            } else {
                                s == SpecialDate::Any
                            };
                        }
                        DateExpr::Range(r) => return r.contains(d.date),
                    }
                }
                if item.folded == v.folded {
                    return true;
                }
                return !item.link.is_empty() && self.same_link(c.value.trim(), &item.link);
            }
            QueryPropertyOp::Range => {
                if let (Some(x), Some(a), Some(b)) = (item.number, v.number, v.number_to) {
                    return x >= a && x <= b;
                }
                if let Some(d) = item.date {
                    return date_range().is_some_and(|r| r.contains(d.date));
                }
                if item.number.is_some()
                    || v.number.is_some()
                    || v.number_to.is_some()
                    || v.date.is_some()
                {
                    return false;
                }
                return utf16_cmp(&item.folded, &v.folded) != Ordering::Less
                    && utf16_cmp(&item.folded, &v.folded_to) != Ordering::Greater;
            }
            _ => {}
        }
        let cmp;
        if let (Some(x), Some(_)) = (item.number, v.number) {
            cmp = number_compare(x).unwrap_or(0);
        } else if let (Some(d), Some(_)) = (item.date, v.date) {
            let Some(range) = date_range() else {
                return false;
            };
            let d = d.date;
            return match c.op {
                QueryPropertyOp::Less => d < range.from,
                QueryPropertyOp::LessOrEqual => d <= range.to,
                QueryPropertyOp::Greater => d > range.to,
                QueryPropertyOp::GreaterOrEqual => d >= range.from,
                _ => false,
            };
        } else if item.number.is_none()
            && item.date.is_none()
            && item.boolean.is_none()
            && v.number.is_none()
            && v.date.is_none()
        {
            cmp = ord_i32(utf16_cmp(&item.folded, &v.folded));
        } else {
            return false;
        }
        match c.op {
            QueryPropertyOp::Less => cmp < 0,
            QueryPropertyOp::LessOrEqual => cmp <= 0,
            QueryPropertyOp::Greater => cmp > 0,
            QueryPropertyOp::GreaterOrEqual => cmp >= 0,
            _ => false,
        }
    }

    // ---- sorting and grouping ---------------------------------------------------------------------

    fn sort_value(&mut self, sort: &QuerySort, view: &View<'_>) -> SortValue {
        match sort.key {
            QuerySortKey::Property => {
                let items = self.property_items(view, &sort.property).0;
                let Some(first) = items.first() else {
                    return SortValue::default();
                };
                let mut v = SortValue {
                    present: true,
                    ..Default::default()
                };
                if let Some(n) = first.number {
                    v.number = PROPERTY_NUMBER_RANK;
                    v.real = n;
                } else if let Some(d) = first.date {
                    v.number = PROPERTY_DATE_RANK;
                    v.date = Some(d);
                } else if let Some(b) = first.boolean {
                    v.number = PROPERTY_BOOL_RANK;
                    v.real = if b { 1.0 } else { 0.0 };
                } else {
                    v.number = PROPERTY_TEXT_RANK;
                    v.text = if first.link.is_empty() {
                        first.text.clone()
                    } else {
                        first.link.clone()
                    };
                    v.name_key = name_sort_key(&v.text);
                }
                return v;
            }
            QuerySortKey::Priority => {
                return view.task.map_or_else(SortValue::default, |t| SortValue {
                    present: true,
                    number: priority_rank(t.priority),
                    ..Default::default()
                });
            }
            QuerySortKey::Status => {
                return view.task.map_or_else(SortValue::default, |t| SortValue {
                    present: true,
                    number: status_rank(t.status),
                    ..Default::default()
                });
            }
            QuerySortKey::Page => {
                return SortValue {
                    present: true,
                    text: view.note().title.clone(),
                    ..Default::default()
                };
            }
            QuerySortKey::Path => {
                return SortValue {
                    present: true,
                    text: view.path().to_owned(),
                    ..Default::default()
                };
            }
            _ => {}
        }
        let values = self.date_values(date_field_of(sort.key), view);
        let mut earliest: Option<DateSpec> = None;
        for v in values {
            if earliest.is_none_or(|e| compare_date_specs(&v, &e) == Ordering::Less) {
                earliest = Some(v);
            }
        }
        match earliest {
            Some(d) => SortValue {
                present: true,
                date: Some(d),
                ..Default::default()
            },
            None => SortValue::default(),
        }
    }

    fn default_compare(&self, a: &QueryMatch, b: &QueryMatch) -> i32 {
        if self.query.kind == QueryType::Pages {
            let c = compare_name_keys(&a.title_key, &a.title, &b.title_key, &b.title);
            return if c != 0 {
                c
            } else {
                ord_i32(utf16_cmp(&a.path, &b.path))
            };
        }
        if self.query.kind == QueryType::Reminders && a.reminder.is_some() && b.reminder.is_some() {
            let c = cmp_spec(&a.at, &b.at);
            if c != 0 {
                return c;
            }
        }
        let c = ord_i32(utf16_cmp(&a.path, &b.path));
        if c != 0 {
            c
        } else {
            ord_i32(a.line.cmp(&b.line))
        }
    }

    fn compare(&self, a: &QueryMatch, b: &QueryMatch) -> Ordering {
        let compare_key = |key: QuerySortKey, x: &SortValue, y: &SortValue| -> i32 {
            match key {
                QuerySortKey::Priority | QuerySortKey::Status => x.number - y.number,
                QuerySortKey::Page => {
                    if x.text == y.text {
                        0
                    } else {
                        compare_name_keys(&x.name_key, &x.text, &y.name_key, &y.text)
                    }
                }
                QuerySortKey::Path => ord_i32(utf16_cmp(&x.text, &y.text)),
                QuerySortKey::Property => {
                    if x.number != y.number {
                        return x.number - y.number;
                    }
                    match x.number {
                        PROPERTY_NUMBER_RANK | PROPERTY_BOOL_RANK => {
                            if x.real < y.real {
                                -1
                            } else if x.real > y.real {
                                1
                            } else {
                                0
                            }
                        }
                        PROPERTY_DATE_RANK => cmp_spec(&x.date, &y.date),
                        _ => {
                            if x.name_key == y.name_key || fold_key(&x.text) == fold_key(&y.text) {
                                0
                            } else {
                                compare_name_keys(&x.name_key, &x.text, &y.name_key, &y.text)
                            }
                        }
                    }
                }
                _ => cmp_spec(&x.date, &y.date),
            }
        };
        for (k, s) in self.query.sort.iter().enumerate() {
            let (x, y) = (&a.keys[k], &b.keys[k]);
            if !x.present && !y.present {
                continue;
            }
            if x.present != y.present {
                return if x.present {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
            }
            let c = compare_key(s.key, x, y);
            if c != 0 {
                let less = if s.descending { c > 0 } else { c < 0 };
                return if less {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
            }
        }
        let c = self.default_compare(a, b);
        if c != 0 {
            return if c < 0 {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        let block = |m: &QueryMatch| m.block.map_or(-1, |b| b as i64);
        let rem = |m: &QueryMatch| m.reminder.map_or(-1, |r| r as i64);
        block(a).cmp(&block(b)).then(rem(a).cmp(&rem(b)))
    }

    fn sort(&self, matches: &mut [QueryMatch]) {
        matches.sort_by(|a, b| self.compare(a, b));
    }

    fn view_of<'m>(&self, m: &'m QueryMatch, holder: &'m mut Option<Arc<Entry>>) -> View<'m> {
        let entry: &'m Arc<Entry> = if self.trust_entries {
            &m.entry
        } else {
            match self.index.shared_entry(&m.path) {
                Some(e) => holder.insert(e),
                None => return View::empty(),
            }
        };
        if m.block.is_some_and(|b| b >= entry.note.blocks.len()) {
            return View::empty();
        }
        let mut view = View {
            entry: Some(entry),
            block: m.block,
            task: None,
            reminder: None,
        };
        if let Some(b) = m.block {
            let block: &Block = &entry.note.blocks[b];
            view.task = block.task.as_ref();
            view.reminder = m.reminder.and_then(|r| block.reminders.get(r));
        }
        view
    }

    fn item_of(&self, m: &QueryMatch) -> QueryItem {
        let mut holder = None;
        let view = self.view_of(m, &mut holder);
        QueryItem {
            path: m.path.clone(),
            block: m.block,
            task: view.task.cloned(),
            reminder: view.reminder.cloned(),
        }
    }

    fn groups_of(&mut self, view: &View<'_>) -> Vec<GroupInfo> {
        if view.entry.is_none() {
            return Vec::new();
        }
        match self.query.group {
            QueryGroupKey::None => Vec::new(),
            QueryGroupKey::Page => {
                let title = &view.note().title;
                vec![group_info(view.path(), title, 0, title)]
            }
            QueryGroupKey::Due | QueryGroupKey::Scheduled | QueryGroupKey::Date => {
                let field = match self.query.group {
                    QueryGroupKey::Due => QueryDateField::Due,
                    QueryGroupKey::Scheduled => QueryDateField::Scheduled,
                    _ => QueryDateField::Date,
                };
                let values = self.date_values(field, view);
                match values.first() {
                    None => vec![group_tr(messages::no_date(), 1)],
                    Some(v) => {
                        let day = iso_date(v.date);
                        vec![group_info(&day, &day, 0, &day)]
                    }
                }
            }
            QueryGroupKey::Tag => {
                let tags = self.effective_tags(view);
                if tags.is_empty() {
                    return vec![group_tr(messages::no_tag(), 1)];
                }
                tags.iter()
                    .map(|t| group_info(t, &format!("#{t}"), 0, t))
                    .collect()
            }
            QueryGroupKey::Status => match view.task {
                None => vec![group_tr(messages::no_status(), 99)],
                Some(t) => {
                    let label = query_status_label(t.status);
                    vec![GroupInfo {
                        key: status_key(t.status).to_owned(),
                        label: label.english(),
                        label_tr: Some(label),
                        rank: status_rank(t.status),
                        ..Default::default()
                    }]
                }
            },
            QueryGroupKey::Priority => match view.task {
                None => vec![group_tr(messages::no_priority(), 99)],
                Some(t) => {
                    let label = query_priority_label(t.priority);
                    vec![GroupInfo {
                        key: priority_key(t.priority).to_owned(),
                        label: label.english(),
                        label_tr: Some(label),
                        rank: priority_rank(t.priority),
                        ..Default::default()
                    }]
                }
            },
            QueryGroupKey::Property => {
                let property = self.query.group_property.clone();
                let items = self.property_items(view, &property).0;
                let mut out: Vec<GroupInfo> = Vec::new();
                let mut keys: BTreeSet<String> = BTreeSet::new();
                for item in &items {
                    let mut g = GroupInfo {
                        value: item.text.clone(),
                        ..Default::default()
                    };
                    if !item.link.is_empty() {
                        let target = self.resolve_cached(&item.link);
                        g.key = match &target {
                            Some(t) => t.to_string(),
                            None => format!("link:{}", self.folded(&item.link)),
                        };
                        g.label = match &target {
                            Some(t) => paths::page_title(t).to_owned(),
                            None => item.link.clone(),
                        };
                        g.rank = PROPERTY_TEXT_RANK;
                        g.order = g.label.clone();
                    } else if let Some(n) = item.number {
                        g.key = format!("n:{}", brulion_qt::number_g(n, 15));
                        g.label = item.text.clone();
                        g.rank = PROPERTY_NUMBER_RANK;
                        g.number = n;
                    } else if let Some(d) = item.date {
                        g.key = d.to_string();
                        g.label = item.text.clone();
                        g.rank = PROPERTY_DATE_RANK;
                        g.order = g.key.clone();
                    } else if let Some(b) = item.boolean {
                        g.key = item.folded.clone();
                        g.label = item.text.clone();
                        g.rank = PROPERTY_BOOL_RANK;
                        g.number = if b { 1.0 } else { 0.0 };
                    } else {
                        g.key = item.folded.clone();
                        g.label = item.text.clone();
                        g.rank = PROPERTY_TEXT_RANK;
                        g.order = item.text.clone();
                    }
                    if keys.insert(g.key.clone()) {
                        out.push(g);
                    }
                }
                if out.is_empty() {
                    out.push(group_tr(messages::no_value(), 99));
                }
                out
            }
        }
    }

    fn build_groups(&mut self, items: &[QueryItem], matches: &[QueryMatch]) -> Vec<QueryGroup> {
        let mut groups: Vec<QueryGroup> = Vec::new();
        let mut infos: Vec<GroupInfo> = Vec::new();
        let mut by_key: BTreeMap<String, usize> = BTreeMap::new();
        for (i, item) in items.iter().enumerate() {
            let mut holder = None;
            let view = self.view_of(&matches[i], &mut holder);
            for g in self.groups_of(&view) {
                let at = *by_key.entry(g.key.clone()).or_insert_with(|| {
                    groups.push(QueryGroup {
                        key: g.key.clone(),
                        label: g.label.clone(),
                        label_tr: g.label_tr.clone(),
                        items: Vec::new(),
                        value: g.value.clone(),
                    });
                    infos.push(g.clone());
                    groups.len() - 1
                });
                groups[at].items.push(item.clone());
            }
        }
        let property = self.query.group == QueryGroupKey::Property;
        let by_name = self.query.group == QueryGroupKey::Page || property;
        let name_keys: Vec<String> = if by_name {
            infos.iter().map(|g| name_sort_key(&g.order)).collect()
        } else {
            Vec::new()
        };
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by(|&a, &b| {
            let (x, y) = (&infos[a], &infos[b]);
            if x.rank != y.rank {
                return x.rank.cmp(&y.rank);
            }
            if property
                && (x.rank == PROPERTY_NUMBER_RANK || x.rank == PROPERTY_BOOL_RANK)
                && x.number != y.number
            {
                return x.number.partial_cmp(&y.number).unwrap_or(Ordering::Equal);
            }
            let c = if by_name && !(property && x.rank == PROPERTY_DATE_RANK) {
                compare_name_keys(&name_keys[a], &x.order, &name_keys[b], &y.order)
            } else {
                ord_i32(utf16_cmp(&x.order, &y.order))
            };
            if c != 0 {
                return if c < 0 {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
            }
            utf16_cmp(&x.key, &y.key)
        });
        let mut slots: Vec<Option<QueryGroup>> = groups.into_iter().map(Some).collect();
        order
            .into_iter()
            .map(|i| slots[i].take().expect("each once"))
            .collect()
    }

    fn finish(&mut self, sorted: &[QueryMatch]) -> QueryResult {
        let limit = self.query.limit.unwrap_or(self.options.default_limit);
        let count = limit.min(sorted.len());
        let items: Vec<QueryItem> = sorted[..count].iter().map(|m| self.item_of(m)).collect();
        let groups = if self.query.group != QueryGroupKey::None {
            self.build_groups(&items, &sorted[..count])
        } else {
            Vec::new()
        };
        QueryResult {
            kind: self.query.kind,
            items,
            groups,
            total: sorted.len(),
        }
    }
}

/// Drops the candidates (of one note) inside the block of another one (type:blocks).
fn collapse_nested(cands: &mut Vec<Candidate<'_>>) {
    let matched: BTreeSet<usize> = cands.iter().filter_map(|c| c.view.block).collect();
    cands.retain(|c| {
        let blocks = &c.view.note().blocks;
        let Some(b) = c.view.block else {
            return true;
        };
        let mut p = blocks[b].parent;
        while let Some(i) = p {
            if matched.contains(&i) {
                return false;
            }
            p = blocks[i].parent;
        }
        true
    });
}

fn same_query(a: &Query, b: &Query) -> bool {
    a.source == b.source
        && a.kind == b.kind
        && a.explicit_type == b.explicit_type
        && a.filters == b.filters
        && a.sort == b.sort
        && a.group == b.group
        && a.group_property == b.group_property
        && a.limit == b.limit
        && a.view == b.view
        && a.columns == b.columns
        && a.summaries == b.summaries
}

fn has_remind_filter(query: &Query) -> bool {
    query
        .filters
        .iter()
        .any(|f| f.kind == QueryFilterKind::Date && f.field == QueryDateField::Remind)
}

/// The query has filters that resolve names (`page:`, `ref:`, properties, a property group): a
/// name change anywhere may change their matches in any note.
pub fn query_resolves_names(query: &Query) -> bool {
    query.group == QueryGroupKey::Property
        || query.filters.iter().any(|f| {
            matches!(
                f.kind,
                QueryFilterKind::Page | QueryFilterKind::Ref | QueryFilterKind::Property
            )
        })
}

/// Runs a parsed query against the index (see `query.h`): `today` defines `today`, `overdue` etc.;
/// `week_start` defines `this-week`.
pub fn run_query(
    query: &Query,
    index: &VaultIndex,
    today: Date,
    week_start: Weekday,
    options: &QueryOptions,
) -> QueryResult {
    let mut runner = Runner::new(query, index, today, week_start, options);
    let mut matches = Vec::new();
    let entries = index.sorted_entries();
    for e in entries.iter() {
        runner.matches_of(e, &mut matches);
    }
    runner.sort(&mut matches);
    runner.finish(&matches)
}

/// Keeps the matches of one query over the whole vault in result order (see `querycache.h`):
/// [`QueryCache::update`] evaluates only the notes changed since; the result equals
/// [`run_query`]'s.
#[derive(Debug, Default)]
pub struct QueryCache {
    follower: IndexFollower,
    used: bool,
    query: Query,
    today: Option<Date>,
    week_start: Option<Weekday>,
    options: QueryOptions,
    sorted: Vec<QueryMatch>,
    last: NoteCacheSync,
    serial: u64,
    version: Option<i64>,
}

impl QueryCache {
    pub fn new() -> Self {
        Self::default()
    }

    fn current(&self, index: &VaultIndex) -> bool {
        index.serial() == self.serial && Some(index.version()) == self.version
    }

    /// Brings the matches up to date with `index` (no result built); returns what was evaluated.
    pub fn update(
        &mut self,
        query: &Query,
        index: &VaultIndex,
        today: Date,
        week_start: Weekday,
        options: &QueryOptions,
    ) -> &NoteCacheSync {
        if !self.used || !same_query(&self.query, query) {
            self.follower.reset();
        }
        let key = format!(
            "{}\u{1f}{}\u{1f}{}",
            iso_date(today),
            week_start.to_monday_one_offset(),
            options.current_path
        );
        let mut sync = self
            .follower
            .follow(index, &key, query_resolves_names(query));
        if has_remind_filter(query) {
            sync = NoteCacheSync {
                full: true,
                changed: Vec::new(),
            };
        }
        self.used = true;
        self.query = query.clone();
        self.today = Some(today);
        self.week_start = Some(week_start);
        self.options = options.clone();
        let mut runner = Runner::new(&self.query, index, today, week_start, &self.options);
        if sync.full {
            let mut sorted = Vec::new();
            let entries = index.sorted_entries();
            for e in entries.iter() {
                runner.matches_of(e, &mut sorted);
            }
            runner.sort(&mut sorted);
            self.sorted = sorted;
        } else if !sync.changed.is_empty() {
            let changed: BTreeSet<&str> = sync.changed.iter().map(|p| &**p).collect();
            self.sorted.retain(|m| !changed.contains(&*m.path));
            let mut fresh = Vec::new();
            for p in &sync.changed {
                if let Some(e) = index.shared_entry(p) {
                    runner.matches_of(&e, &mut fresh);
                }
            }
            if !fresh.is_empty() {
                runner.sort(&mut fresh);
                let old = std::mem::take(&mut self.sorted);
                let mut merged = Vec::with_capacity(old.len() + fresh.len());
                let mut a = old.into_iter().peekable();
                let mut b = fresh.into_iter().peekable();
                loop {
                    match (a.peek(), b.peek()) {
                        (Some(x), Some(y)) => {
                            // std::merge: from the second range only when it is less.
                            if runner.compare(y, x) == Ordering::Less {
                                merged.push(b.next().expect("peeked"));
                            } else {
                                merged.push(a.next().expect("peeked"));
                            }
                        }
                        (Some(_), None) => merged.push(a.next().expect("peeked")),
                        (None, Some(_)) => merged.push(b.next().expect("peeked")),
                        (None, None) => break,
                    }
                }
                self.sorted = merged;
            }
        }
        self.last = sync;
        self.serial = index.serial();
        self.version = Some(index.version());
        &self.last
    }

    /// The result of the last update, exactly as [`run_query`] gives it. Empty before the first.
    pub fn result(&self, index: &VaultIndex) -> QueryResult {
        let (Some(today), Some(week_start)) = (self.today, self.week_start) else {
            return QueryResult::default();
        };
        let mut runner = Runner::new(&self.query, index, today, week_start, &self.options);
        runner.trust_entries = self.current(index);
        runner.finish(&self.sorted)
    }

    /// update() + result().
    pub fn run(
        &mut self,
        query: &Query,
        index: &VaultIndex,
        today: Date,
        week_start: Weekday,
        options: &QueryOptions,
    ) -> QueryResult {
        self.update(query, index, today, week_start, options);
        self.result(index)
    }

    /// The matches of the notes `paths` in result order (all of them: no limit).
    #[expect(
        clippy::disallowed_types,
        reason = "public membership-filter parameter used by brulion-app-planning; items are filtered in pre-sorted self.sorted order"
    )]
    pub fn items_of(
        &self,
        paths: &std::collections::HashSet<&str>,
        index: &VaultIndex,
    ) -> Vec<QueryItem> {
        let (Some(today), Some(week_start)) = (self.today, self.week_start) else {
            return Vec::new();
        };
        if paths.is_empty() {
            return Vec::new();
        }
        let mut runner = Runner::new(&self.query, index, today, week_start, &self.options);
        runner.trust_entries = self.current(index);
        self.sorted
            .iter()
            .filter(|m| paths.contains(&*m.path))
            .map(|m| runner.item_of(m))
            .collect()
    }

    /// The matches of note `path` in result order.
    #[expect(
        clippy::disallowed_types,
        reason = "forwards single path to public items_of(&HashSet<&str>) membership-filter API"
    )]
    pub fn items_of_path(&self, path: &str, index: &VaultIndex) -> Vec<QueryItem> {
        self.items_of(&std::collections::HashSet::from([path]), index)
    }

    /// Matches in all.
    pub fn total(&self) -> usize {
        self.sorted.len()
    }

    /// What the last update evaluated again.
    pub fn last_sync(&self) -> &NoteCacheSync {
        &self.last
    }

    /// Forgets everything (the next update evaluates every note).
    pub fn clear(&mut self) {
        *self = QueryCache::default();
    }
}
