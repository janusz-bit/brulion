//! Task dependencies and clocks as the app's views use them (`tasktools.h`, docs/SYNTAX.md §5,
//! docs/UI.md "Tasks: dependencies, subtasks and time"): the dependency picker's candidates, a
//! task's relations for its menu and the running clocks — maps for the interface, over a
//! [`VaultIndex`].

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

use brulion_index::{TaskRef, VaultIndex};
use brulion_markdown::value::Value;
use brulion_markdown::{Task, TaskStatus, block_at_line, subtask_progress};
use brulion_qt::simplified;
use brulion_text::{fold_key, name_sort_key};
use brulion_util::strings::utf16_cmp;

/// A task's place as the index has it.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskPlace {
    pub path: String,
    /// The task block's first line.
    pub line: usize,
    pub block_index: usize,
    pub task: Arc<Task>,
}

fn is_closed(s: TaskStatus) -> bool {
    s == TaskStatus::Done || s == TaskStatus::Cancelled
}

fn status_name(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Todo => "todo",
        TaskStatus::Doing => "doing",
        TaskStatus::Done => "done",
        TaskStatus::Cancelled => "cancelled",
        TaskStatus::Deferred => "deferred",
    }
}

fn place_of(index: &VaultIndex, r: &TaskRef) -> Option<TaskPlace> {
    let note = index.note(&r.path)?;
    let block = note.blocks.get(r.block)?;
    Some(TaskPlace {
        path: r.path.to_string(),
        line: block.line,
        block_index: r.block,
        task: r.task.clone(),
    })
}

fn title_of(index: &VaultIndex, path: &str) -> String {
    index
        .note(path)
        .map_or_else(|| path.to_owned(), |n| n.title.clone())
}

fn map(entries: Vec<(&str, Value)>) -> BTreeMap<String, Value> {
    entries
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect()
}

fn int(n: usize) -> Value {
    Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn place_map(index: &VaultIndex, p: &TaskPlace) -> BTreeMap<String, Value> {
    map(vec![
        ("path", Value::String(p.path.clone())),
        ("line", int(p.line)),
        ("text", Value::String(p.task.text.clone())),
        ("title", Value::String(title_of(index, &p.path))),
        ("id", Value::String(p.task.id.clone())),
        ("status", Value::from(status_name(p.task.status))),
        ("open", Value::Bool(!is_closed(p.task.status))),
    ])
}

/// The first task carrying `🆔 id` (`tasks_with_id`: notes by path), `None` when none.
pub fn first_task_with_id(index: &VaultIndex, id: &str) -> Option<TaskPlace> {
    index
        .tasks_with_id(id)
        .iter()
        .find_map(|t| place_of(index, t))
}

/// The tasks with a running clock (`VaultIndex::running_clocks`).
pub fn running_clock_places(index: &VaultIndex) -> Vec<TaskPlace> {
    index
        .running_clocks()
        .iter()
        .filter_map(|t| place_of(index, t))
        .collect()
}

/// The task block at `line` of `path` (any line of it), `None` when it holds no task.
pub fn task_at(index: &VaultIndex, path: &str, line: usize) -> Option<TaskPlace> {
    let note = index.note(path)?;
    let b = block_at_line(note, line)?;
    let block = &note.blocks[b];
    Some(TaskPlace {
        path: path.to_owned(),
        line: block.line,
        block_index: b,
        task: block.task.clone()?,
    })
}

/// The dependency picker: tasks that are not done or cancelled whose text contains every word of
/// `text` (case- and diacritic-insensitive; "" = all), those starting with it first, then by page
/// title and line; the task at `exclude` (path, line) and the ones it already waits for are left
/// out. `[{path, line, text, title, id, status, open}]`, at most `limit` (the app asks for 30).
pub fn dependency_candidates(
    index: &VaultIndex,
    text: &str,
    exclude: Option<(&str, usize)>,
    limit: usize,
) -> Vec<Value> {
    let query = fold_key(&simplified(text));
    let words: Vec<&str> = query.split(' ').filter(|w| !w.is_empty()).collect();
    let waits_for: Vec<String> = exclude
        .and_then(|(path, line)| task_at(index, path, line))
        .map(|t| t.task.depends_on.clone())
        .unwrap_or_default();
    struct Candidate {
        place: TaskPlace,
        starts: bool,
        title_key: String,
    }
    let mut found: Vec<Candidate> = Vec::new();
    for t in index.tasks().iter() {
        if is_closed(t.task.status) {
            continue;
        }
        let Some(place) = place_of(index, t) else {
            continue;
        };
        if exclude.is_some_and(|(path, line)| place.path == path && place.line == line) {
            continue;
        }
        if !t.task.id.is_empty() && waits_for.contains(&t.task.id) {
            continue;
        }
        let folded = fold_key(&t.task.text);
        if !words.iter().all(|w| folded.contains(w)) {
            continue;
        }
        found.push(Candidate {
            starts: !query.is_empty() && folded.starts_with(&query),
            title_key: name_sort_key(&title_of(index, &t.path)),
            place,
        });
    }
    found.sort_by(|a, b| {
        if a.starts != b.starts {
            return if a.starts {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        utf16_cmp(&a.title_key, &b.title_key)
            .then_with(|| utf16_cmp(&a.place.path, &b.place.path))
            .then_with(|| a.place.line.cmp(&b.place.line))
    });
    found
        .iter()
        .take(limit)
        .map(|c| Value::Map(place_map(index, &c.place)))
        .collect()
}

/// What a task's menu and hint show: `{isTask, id, blocked, blocking, cycle, missing, dependsOn:
/// [{id, path, line, text, title, open, missing}], dependents: [{path, line, text, title}],
/// clockRunning, clockStart ("HH:mm"), clockStartIso, clockedSeconds, progressDone,
/// progressTotal}`; `{isTask: false}` for a line that holds no task.
pub fn task_relations(index: &VaultIndex, path: &str, line: usize) -> BTreeMap<String, Value> {
    let Some(this) = task_at(index, path, line) else {
        return map(vec![("isTask", Value::Bool(false))]);
    };
    let deps = index.task_dependencies(path, this.block_index);
    let mut depends_on: Vec<Value> = Vec::new();
    for d in &deps.depends_on {
        if d.tasks.is_empty() {
            depends_on.push(Value::Map(map(vec![
                ("id", Value::String(d.id.clone())),
                ("missing", Value::Bool(true)),
                ("open", Value::Bool(false)),
            ])));
            continue;
        }
        for t in &d.tasks {
            if let Some(p) = place_of(index, t) {
                let mut m = place_map(index, &p);
                m.insert("id".into(), Value::String(d.id.clone()));
                m.insert("missing".into(), Value::Bool(false));
                depends_on.push(Value::Map(m));
            }
        }
    }
    let dependents: Vec<Value> = deps
        .dependents
        .iter()
        .filter_map(|t| place_of(index, t))
        .map(|p| Value::Map(place_map(index, &p)))
        .collect();
    let progress = index
        .note(path)
        .map(|note| subtask_progress(note, this.block_index))
        .unwrap_or_default();
    let task = &this.task;
    let (clock_start, clock_start_iso) = match task.clock_start {
        Some(c) => (
            format!("{:02}:{:02}", c.hour(), c.minute()),
            format!(
                "{}T{:02}:{:02}:{:02}",
                brulion_dates::iso_date(c.date()),
                c.hour(),
                c.minute(),
                c.second()
            ),
        ),
        None => (String::new(), String::new()),
    };
    map(vec![
        ("isTask", Value::Bool(true)),
        ("path", Value::String(path.to_owned())),
        ("line", int(this.line)),
        ("text", Value::String(task.text.clone())),
        ("id", Value::String(task.id.clone())),
        ("blocked", Value::Bool(deps.blocked)),
        (
            "blocking",
            Value::Bool(index.is_task_blocking(path, this.block_index)),
        ),
        ("cycle", Value::Bool(deps.cycle)),
        ("missing", Value::Bool(deps.missing)),
        ("dependsOn", Value::List(depends_on)),
        ("dependents", Value::List(dependents)),
        ("clockRunning", Value::Bool(task.clock_start.is_some())),
        ("clockStart", Value::String(clock_start)),
        ("clockStartIso", Value::String(clock_start_iso)),
        ("clockedSeconds", Value::Int(task.clocked_seconds)),
        ("progressDone", int(progress.done)),
        ("progressTotal", int(progress.total)),
    ])
}
