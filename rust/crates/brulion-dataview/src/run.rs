//! Running a query (run.cpp): the pages of FROM, the rows, the data commands one after another,
//! and the result as Markdown cells; values as Markdown and as plain text.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;

use brulion_index::VaultIndex;
use brulion_markdown::Task;
use brulion_util::paths;
use brulion_util::strings::{utf16_cmp, utf16_len};
use jiff::civil::Date;

use crate::ast::*;
use crate::context::{Context, EvalError, Options};
use crate::eval::*;
use crate::msg::{self, Msg};
use crate::value::*;
use crate::{MAX_GROUPINGS, MAX_ROWS};

/// One result row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    /// The page the row came from ("" for a group of a grouped TABLE).
    pub path: String,
    /// The task's block (TASK), else None.
    pub block: Option<usize>,
    pub task: Option<Arc<Task>>,
    /// TABLE: the cells as Markdown; LIST: one text; CALENDAR: the page link; TASK: empty.
    pub cells: Vec<String>,
    /// CALENDAR: the day of the row's date.
    pub date: Option<Date>,
}

/// Rows under one key.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Group {
    /// The page's path for TASK groups by page, else the key as plain text.
    pub key: String,
    /// The key as plain text.
    pub label: String,
    pub rows: Vec<Row>,
}

/// What a query gives (dataview.h's `Result`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueryResult {
    pub kind: QueryType,
    /// CALENDAR: the date expression as written.
    pub date_field: String,
    /// TABLE: one per cell.
    pub headers: Vec<String>,
    pub rows: Vec<Row>,
    pub groups: Vec<Group>,
    /// Rows (or tasks in the groups) before the default limit.
    pub total: i32,
}

type PathSet = HashSet<String>;

fn all_pages(index: &VaultIndex) -> PathSet {
    index.paths().iter().map(|p| p.to_string()).collect()
}

fn select(s: &Source, ctx: &Context<'_>) -> PathSet {
    let index = ctx.index();
    let mut out = PathSet::new();
    let current = ctx.options().current_path.as_str();
    match s.kind {
        SourceKind::Tag => {
            let prefix = format!("{}/", s.value);
            index.for_each_note(|path, note| {
                if note
                    .tags
                    .iter()
                    .any(|t| *t == s.value || t.starts_with(&prefix))
                {
                    out.insert(path.to_owned());
                }
            });
        }
        SourceKind::Folder => {
            if s.value.is_empty() {
                return all_pages(index);
            }
            let file = if paths::is_markdown(&s.value) {
                s.value.clone()
            } else {
                format!("{}.md", s.value)
            };
            let folder = format!(
                "{}/",
                index
                    .note_folder(&s.value)
                    .unwrap_or_else(|| s.value.clone())
            );
            index.for_each_note(|path, _| {
                if brulion_qt::eq_ignoring_case(path, &file) || path.starts_with(&folder) {
                    out.insert(path.to_owned());
                }
            });
        }
        SourceKind::Link | SourceKind::Current => {
            let target = if s.kind == SourceKind::Current {
                current.to_owned()
            } else {
                index
                    .resolve_link(&s.value, current)
                    .map(|p| p.to_string())
                    .unwrap_or_default()
            };
            if target.is_empty() {
                return out;
            }
            for b in index.backlinks(&target) {
                out.insert(b.path.to_string());
            }
        }
        SourceKind::Outgoing => {
            let Some(target) = index.resolve_link(&s.value, current) else {
                return out;
            };
            for l in index.outgoing_links(&target) {
                if let Some(t) = l.target
                    && !t.is_empty()
                    && index.note(&t).is_some()
                {
                    out.insert(t.to_string());
                }
            }
        }
        SourceKind::And => {
            let a = select(s.a.as_deref().expect("and"), ctx);
            let b = select(s.b.as_deref().expect("and"), ctx);
            return a.intersection(&b).cloned().collect();
        }
        SourceKind::Or => {
            let mut a = select(s.a.as_deref().expect("or"), ctx);
            a.extend(select(s.b.as_deref().expect("or"), ctx));
            return a;
        }
        SourceKind::Not => {
            let a = select(s.a.as_deref().expect("not"), ctx);
            return all_pages(index)
                .into_iter()
                .filter(|p| !a.contains(p))
                .collect();
        }
    }
    out
}

fn check_rows(n: usize) -> Result<(), EvalError> {
    if n > MAX_ROWS as usize {
        return Err(EvalError::Msg(Msg::TooManyRows(MAX_ROWS)));
    }
    Ok(())
}

fn initial_rows(q: &Query, ctx: &mut Context<'_>) -> Result<Vec<RowData>, EvalError> {
    let pages: Vec<String> = match &q.from {
        Some(from) => {
            let mut pages: Vec<String> = select(from, ctx).into_iter().collect();
            pages.sort_by(|a, b| utf16_cmp(a, b));
            pages
        }
        None => ctx.index().paths().iter().map(|p| p.to_string()).collect(),
    };
    let mut rows = Vec::new();
    for path in pages {
        ctx.step(1)?;
        if q.kind != QueryType::Task {
            let base = ctx.page(&path)?;
            rows.push(RowData {
                path,
                base,
                ..RowData::default()
            });
        } else if let Some(note) = ctx.index().shared_note(&path) {
            for (i, b) in note.blocks.iter().enumerate() {
                if b.task.is_none() {
                    continue;
                }
                let base = ctx.item(&path, i)?;
                rows.push(RowData {
                    path: path.clone(),
                    block: Some(i),
                    base,
                    ..RowData::default()
                });
            }
        }
        check_rows(rows.len())?;
    }
    Ok(rows)
}

fn apply(cmd: &Command, rows: &mut Vec<RowData>, ctx: &mut Context<'_>) -> Result<(), EvalError> {
    match cmd.kind {
        CommandKind::Where => {
            let expr = cmd.expr.as_ref().expect("where");
            let mut kept = Vec::with_capacity(rows.len());
            for row in rows.drain(..) {
                let obj = row_object(&row)?;
                if evaluate(expr, ctx, &obj, &Vec::new())?.truthy(ctx)? {
                    kept.push(row);
                }
            }
            *rows = kept;
        }
        CommandKind::Sort => {
            let mut keyed: Vec<(Vec<Value>, usize)> = Vec::with_capacity(rows.len());
            let mut kept = Kept::default();
            for (i, row) in rows.iter().enumerate() {
                let obj = row_object(row)?;
                let mut keys = Vec::new();
                for k in &cmd.sort {
                    let v = evaluate(&k.expr, ctx, &obj, &Vec::new())?;
                    kept.add(&v)?;
                    keys.push(v);
                }
                keyed.push((keys, i));
            }
            ctx.step(rows.len() as i64)?;
            try_sort_by(&mut keyed, |a, b| {
                for (k, key) in cmd.sort.iter().enumerate() {
                    let c = compare(&a.0[k], &b.0[k], ctx)?;
                    if c != Ordering::Equal {
                        return Ok(if key.descending { c.is_gt() } else { c.is_lt() });
                    }
                }
                Ok(false)
            })?;
            let sorted = keyed.iter().map(|(_, i)| rows[*i].clone()).collect();
            *rows = sorted;
        }
        CommandKind::GroupBy => {
            let expr = cmd.expr.as_ref().expect("group by");
            let mut groups: Vec<(Value, Vec<RowData>)> = Vec::new();
            let mut kept = Kept::default();
            for row in rows.iter() {
                let obj = row_object(row)?;
                let key = evaluate(expr, ctx, &obj, &Vec::new())?;
                let mut found = None;
                for (i, g) in groups.iter().enumerate() {
                    if equals(&g.0, &key, ctx)? {
                        found = Some(i);
                        break;
                    }
                }
                ctx.step(groups.len() as i64 / 8 + 1)?;
                match found {
                    None => {
                        kept.add(&key)?;
                        groups.push((key, vec![row.clone()]));
                    }
                    Some(i) => groups[i].1.push(row.clone()),
                }
            }
            try_sort_by(&mut groups, |a, b| Ok(compare(&a.0, &b.0, ctx)?.is_lt()))?;
            let name = canonical_key(&cmd.name);
            let mut out = Vec::with_capacity(groups.len());
            for (key, members) in groups {
                let mut objects = Vec::with_capacity(members.len());
                for m in &members {
                    objects.push(row_object(m)?);
                }
                let mut fields = vec![
                    ("key".to_owned(), key.clone()),
                    ("rows".to_owned(), ctx.list(objects)?),
                ];
                if name != "key" && name != "rows" {
                    fields.push((name.clone(), key.clone()));
                }
                out.push(RowData {
                    path: members.first().map(|m| m.path.clone()).unwrap_or_default(),
                    block: None,
                    base: Value::map(fields)?,
                    extra: Vec::new(),
                    group: true,
                    key,
                    rows: members,
                });
            }
            *rows = out;
        }
        CommandKind::Flatten => {
            let expr = cmd.expr.as_ref().expect("flatten");
            let name = canonical_key(&cmd.name);
            let mut out = Vec::new();
            for row in rows.iter() {
                let obj = row_object(row)?;
                let v = evaluate(expr, ctx, &obj, &Vec::new())?;
                let items: Vec<Value> = match &v {
                    Value::List(l) => l.items.clone(),
                    v => vec![v.clone()],
                };
                for item in items {
                    let mut r = row.clone();
                    r.extra.push((name.clone(), item));
                    out.push(r);
                    check_rows(out.len())?;
                }
            }
            *rows = out;
        }
        CommandKind::Limit => rows.truncate(cmd.limit as usize),
    }
    Ok(())
}

fn page_link(path: &str, ctx: &mut Context<'_>) -> Result<String, EvalError> {
    let link = Value::link(LinkValue {
        path: path.to_owned(),
        resolved: true,
        ..LinkValue::default()
    });
    to_markdown(&link, ctx)
}

fn id_cell(row: &RowData, ctx: &mut Context<'_>) -> Result<String, EvalError> {
    if row.group {
        to_markdown(&row.key, ctx)
    } else {
        page_link(&row.path, ctx)
    }
}

fn group_of(row: &RowData, ctx: &mut Context<'_>) -> Result<Group, EvalError> {
    let key = to_plain_text(&row.key, ctx)?;
    Ok(Group {
        label: key.clone(),
        key,
        rows: Vec::new(),
    })
}

fn task_row(row: &RowData, ctx: &Context<'_>) -> Row {
    let task = ctx.index().note(&row.path).and_then(|n| {
        row.block
            .and_then(|b| n.blocks.get(b))
            .and_then(|b| b.task.clone())
    });
    Row {
        path: row.path.clone(),
        block: row.block,
        task,
        ..Row::default()
    }
}

fn task_rows_of(row: &RowData, ctx: &Context<'_>, out: &mut Vec<Row>) {
    if row.group {
        for m in &row.rows {
            task_rows_of(m, ctx, out);
        }
    } else if row.block.is_some() {
        out.push(task_row(row, ctx));
    }
}

/// What a result shows, counted (`Shown`).
#[derive(Default)]
struct Shown {
    items: i64,
    chars: i64,
}

impl Shown {
    fn add(&mut self, text: &str) -> Result<(), EvalError> {
        self.items += 1;
        self.chars += utf16_len(text) as i64;
        if self.items > MAX_VALUE_ITEMS || self.chars > MAX_TEXT_LENGTH {
            return Err(EvalError::Msg(Msg::ResultTooLarge(
                MAX_VALUE_ITEMS,
                MAX_TEXT_LENGTH,
            )));
        }
        Ok(())
    }
    fn take(&mut self, text: String) -> Result<String, EvalError> {
        self.add(&text)?;
        Ok(text)
    }
}

fn build(
    q: &Query,
    rows: &[RowData],
    ctx: &mut Context<'_>,
    limit: i32,
) -> Result<QueryResult, EvalError> {
    let mut r = QueryResult {
        kind: q.kind,
        ..QueryResult::default()
    };
    let mut shown = Shown::default();
    let grouped = rows.first().is_some_and(|r| r.group);
    let first = rows.len().min(limit.max(0) as usize);
    let tr = ctx.tr();
    let group_name = q
        .commands
        .iter()
        .filter(|c| c.kind == CommandKind::GroupBy)
        .next_back()
        .map(|c| c.name.clone())
        .unwrap_or_default();
    match q.kind {
        QueryType::Table => {
            if !q.without_id {
                r.headers.push(if grouped {
                    if group_name.is_empty() {
                        msg::group_header(&*tr)
                    } else {
                        group_name
                    }
                } else {
                    msg::file_header(&*tr)
                });
            }
            for col in &q.columns {
                r.headers.push(col.1.clone());
            }
            for row in &rows[..first] {
                let mut out = Row {
                    path: if row.group {
                        String::new()
                    } else {
                        row.path.clone()
                    },
                    ..Row::default()
                };
                if !q.without_id {
                    let c = id_cell(row, ctx)?;
                    out.cells.push(shown.take(c)?);
                }
                let obj = row_object(row)?;
                for col in &q.columns {
                    let v = evaluate(&col.0, ctx, &obj, &Vec::new())?;
                    let c = to_markdown(&v, ctx)?;
                    out.cells.push(shown.take(c)?);
                }
                r.rows.push(out);
            }
            r.total = rows.len() as i32;
        }
        QueryType::List => {
            if grouped && q.columns.is_empty() {
                let mut left = limit as i64;
                for row in rows {
                    r.total += row.rows.len() as i32;
                    if left <= 0 {
                        continue;
                    }
                    let mut g = group_of(row, ctx)?;
                    shown.add(&g.label)?;
                    let take = row.rows.len().min(left as usize);
                    for m in &row.rows[..take] {
                        let c = id_cell(m, ctx)?;
                        g.rows.push(Row {
                            path: m.path.clone(),
                            cells: vec![shown.take(c)?],
                            ..Row::default()
                        });
                    }
                    left -= g.rows.len() as i64;
                    r.groups.push(g);
                }
            } else {
                for row in &rows[..first] {
                    let text = if q.columns.is_empty() {
                        id_cell(row, ctx)?
                    } else {
                        let obj = row_object(row)?;
                        let v = evaluate(&q.columns[0].0, ctx, &obj, &Vec::new())?;
                        let value = to_markdown(&v, ctx)?;
                        if q.without_id {
                            value
                        } else {
                            format!("{}: {value}", id_cell(row, ctx)?)
                        }
                    };
                    r.rows.push(Row {
                        path: if row.group {
                            String::new()
                        } else {
                            row.path.clone()
                        },
                        cells: vec![shown.take(text)?],
                        ..Row::default()
                    });
                }
                r.total = rows.len() as i32;
            }
        }
        QueryType::Calendar => {
            r.date_field = q.columns.first().map(|c| c.1.clone()).unwrap_or_default();
            for row in &rows[..first] {
                if row.group || q.columns.is_empty() {
                    continue;
                }
                let obj = row_object(row)?;
                let Value::Date(date) = evaluate(&q.columns[0].0, ctx, &obj, &Vec::new())? else {
                    continue;
                };
                let day = date.date_in(ctx.tz());
                let c = id_cell(row, ctx)?;
                r.rows.push(Row {
                    path: row.path.clone(),
                    date: Some(day),
                    cells: vec![shown.take(c)?],
                    ..Row::default()
                });
            }
            r.total = r.rows.len() as i32;
        }
        QueryType::Task => {
            let mut left = limit as i64;
            let task_text = |row: &Row| {
                row.task
                    .as_ref()
                    .map_or_else(String::new, |t| t.text.clone())
            };
            if grouped {
                for row in rows {
                    let mut members = Vec::new();
                    task_rows_of(row, ctx, &mut members);
                    r.total += members.len() as i32;
                    if left <= 0 {
                        continue;
                    }
                    let mut g = group_of(row, ctx)?;
                    shown.add(&g.label)?;
                    members.truncate(left as usize);
                    for m in &members {
                        shown.add(&task_text(m))?;
                    }
                    left -= members.len() as i64;
                    g.rows = members;
                    r.groups.push(g);
                }
            } else {
                for row in rows {
                    if row.block.is_none() {
                        continue;
                    }
                    r.total += 1;
                    if left <= 0 {
                        continue;
                    }
                    if r.groups.last().is_none_or(|g| g.key != row.path) {
                        let label = match ctx.index().note(&row.path) {
                            Some(n) if !n.title.is_empty() => n.title.clone(),
                            _ => paths::page_title(&row.path).to_owned(),
                        };
                        shown.add(&label)?;
                        r.groups.push(Group {
                            key: row.path.clone(),
                            label,
                            rows: Vec::new(),
                        });
                    }
                    let t = task_row(row, ctx);
                    shown.add(&task_text(&t))?;
                    r.groups.last_mut().expect("pushed").rows.push(t);
                    left -= 1;
                }
            }
        }
    }
    Ok(r)
}

/// Run a parsed query against the index: the result, or the message why it stopped.
pub fn run_query(query: &Query, index: &VaultIndex, options: &Options) -> Result<QueryResult, Msg> {
    let mut ctx = Context::new(index, options.clone());
    let default_limit = options.default_limit;
    let run = |ctx: &mut Context<'_>| -> Result<QueryResult, EvalError> {
        let mut rows = initial_rows(query, ctx)?;
        let mut limited = false;
        let mut groupings = 0;
        for cmd in &query.commands {
            if cmd.kind == CommandKind::GroupBy {
                groupings += 1;
                if groupings > MAX_GROUPINGS {
                    return Err(EvalError::Costly);
                }
            }
            apply(cmd, &mut rows, ctx)?;
            limited = limited || cmd.kind == CommandKind::Limit;
        }
        let every = limited || query.kind == QueryType::Calendar;
        build(
            query,
            &rows,
            ctx,
            if every {
                MAX_ROWS
            } else {
                default_limit.max(1)
            },
        )
    };
    run(&mut ctx).map_err(|e| e.msg())
}

// ---- values as text ----------------------------------------------------------------------------------

fn sanitized_display(s: &str) -> String {
    s.replace("]]", "] ]")
        .replace('|', "/")
        .replace(['\n', '\r'], " ")
}

/// The parts of a list or the `key: value` fields of an object, each as `text` writes it one level
/// deeper, joined with ", "; "…" MaxValueDepth levels inside.
fn joined(
    value: &Value,
    depth: i32,
    ctx: &mut Context<'_>,
    text: fn(&Value, &mut Context<'_>, i32) -> Result<String, EvalError>,
) -> Result<String, EvalError> {
    if depth >= MAX_VALUE_DEPTH {
        return Ok("…".to_owned());
    }
    let mut parts = Vec::new();
    let mut length: i64 = 0;
    let mut add = |part: String, parts: &mut Vec<String>| -> Result<(), EvalError> {
        length += utf16_len(&part) as i64 + 2;
        check_size(1, length)?;
        parts.push(part);
        Ok(())
    };
    match value {
        Value::List(l) => {
            for v in &l.items {
                let part = text(v, ctx, depth + 1)?;
                add(part, &mut parts)?;
            }
        }
        Value::Object(o) => {
            for k in o.keys(ctx)? {
                let v = o.field(&k, ctx)?.unwrap_or_default();
                let part = format!("{k}: {}", text(&v, ctx, depth + 1)?);
                add(part, &mut parts)?;
            }
        }
        _ => {}
    }
    Ok(parts.join(", "))
}

fn markdown(value: &Value, ctx: &mut Context<'_>, depth: i32) -> Result<String, EvalError> {
    match value {
        Value::Null => Ok("–".to_owned()),
        Value::String(s) => Ok(s.replace(['\n', '\r'], " ")),
        Value::Link(l) => {
            let title = paths::page_title(&l.path);
            let mut target = if l.resolved {
                ctx.link_target(&l.path)
            } else {
                l.path.clone()
            };
            target = sanitized_display(&target);
            let mut display = l.display.clone();
            if !l.subpath.is_empty() {
                target.push('#');
                target.push_str(&sanitized_display(&l.subpath));
                if display.is_empty() && !l.subpath.starts_with('^') {
                    display = format!("{title} > {}", l.subpath);
                }
            }
            if display.is_empty() && l.resolved && target != title {
                display = title.to_owned();
            }
            if target.is_empty() {
                return Ok(sanitized_display(&display));
            }
            let display = if display.is_empty() {
                String::new()
            } else {
                format!("|{}", sanitized_display(&display))
            };
            Ok(format!("[[{target}{display}]]"))
        }
        Value::List(_) | Value::Object(_) => joined(value, depth, ctx, markdown),
        v => to_text(v, ctx, 0),
    }
}

fn plain_text(value: &Value, ctx: &mut Context<'_>, depth: i32) -> Result<String, EvalError> {
    Ok(match value {
        Value::Null => "–".to_owned(),
        Value::Boolean(b) => b.to_string(),
        Value::Number(n) => format_number(*n),
        Value::String(s) => s.as_str().to_owned(),
        Value::Date(d) => format_date(d, ctx),
        Value::Duration(d) => format_duration(*d, ctx),
        Value::Link(l) => {
            if !l.display.is_empty() {
                return Ok(l.display.clone());
            }
            let title = if l.resolved {
                paths::page_title(&l.path).to_owned()
            } else {
                l.path.clone()
            };
            if l.subpath.is_empty() {
                title
            } else {
                format!("{title} > {}", l.subpath)
            }
        }
        Value::List(_) | Value::Object(_) => return joined(value, depth, ctx, plain_text),
        Value::Function(_) => "<function>".to_owned(),
    })
}

/// A value as Markdown for a result cell: links as [[links]] (the shortest target), dates ISO,
/// durations in words, lists joined with ", ", null as "–".
pub fn to_markdown(value: &Value, ctx: &mut Context<'_>) -> Result<String, EvalError> {
    markdown(value, ctx, 0)
}

/// A value as plain text (group labels, `display()`): a link as its display text or page title.
pub fn to_plain_text(value: &Value, ctx: &mut Context<'_>) -> Result<String, EvalError> {
    plain_text(value, ctx, 0)
}
