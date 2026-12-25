//! Tasks and reminders: task list/add/set (+ done, doing, todo, cancel, defer), task start/stop
//! (the :LOGBOOK: clock), task time (summaries), task depend (🆔 / ⛔), remind add/list/snooze
//! (`commands_tasks.cpp`).

use brulion_dates::{DateSpec, Now, add_days, canonical_recurrence, days_to, iso_date};
use brulion_index::query::{
    MAX_QUERY_LIMIT, Query, QueryFilter, QueryFilterKind, QueryOptions, parse_query,
    query_key_tokens,
};
use brulion_index::tasktime::{TimeGroup, summarize_time};
use brulion_index::{TaskRef, run_query};
use brulion_markdown::tokens::{DUE, RECURRENCE, SCHEDULED, START, priority_emoji};
use brulion_markdown::{
    Priority, StatusLogOptions, TaskStatus, VaultConfig as DialectConfig, add_task_dependency,
    block_at_line, format_clock_duration, format_reminder_token, generate_task_id, parse_note,
    remove_task_dependency, remove_task_marker, set_task_id, set_task_status_logged,
    start_task_clock, stop_task_clock, task_block_line, task_logbook,
};
use brulion_notebook::{
    ItemRef, ResolvedStatus, WriteOptions, WriteStatus, append_block, day_note, dialect_config,
    format_ref, notification_json, priority_from_name, query_result_json, resolve,
    task_status_from_name, task_status_name,
};
use brulion_qtjson::{Object, Value};
use brulion_reminders::{notifications_between, snooze_reminder, upcoming_notifications};
use brulion_text::{fold_key, split_lines};
use brulion_tr::tr;
use brulion_util::unicode::{nfc, to_lower};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

use crate::commands::common::{
    add_refs, appended_line, clean_item_text, creating_journal, int, line_text, note_text, parts,
};
use crate::context::Call;
use crate::notes::{Diag, line_ref, trimmed};
use crate::registry::option_name;
use crate::types::{CommandResult, EXIT_CONFLICT, EXIT_NOT_FOUND, EXIT_PARSE, EXIT_USAGE};

/// The clock, the zone and the dialect an edit of tasks reads notes with.
struct TaskEnv {
    zone: TimeZone,
    dialect: DialectConfig,
    now: Now,
}

fn task_env(call: &mut Call<'_>) -> Option<TaskEnv> {
    let now = call.ctx.now();
    let dialect = dialect_config(call.nb()?.vault().config());
    Some(TaskEnv {
        zone: TimeZone::system(),
        dialect,
        now,
    })
}

/// `QDateTime::secsTo` of two local wall-clock times.
fn secs_to(zone: &TimeZone, from: DateTime, to: DateTime) -> i64 {
    match (zone.to_timestamp(from), zone.to_timestamp(to)) {
        (Ok(a), Ok(b)) => b.as_second() - a.as_second(),
        _ => 0,
    }
}

fn ascii_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

/// Where a new task or reminder goes: --page, else the daily note of --date, else today's.
fn place_for(call: &mut Call<'_>) -> Option<String> {
    call.nb()?;
    let day: Date = if call.has("page") {
        let raw = call.str("page");
        let page = call.page(&raw, false)?;
        if page.journal.is_none() && !page.exists {
            let mut details = Object::new();
            details.insert("path", page.path.as_str());
            call.set_error(
                EXIT_NOT_FOUND,
                "page_not_found",
                &tr!(
                    "brulion::cli",
                    "No page %1 (page create makes one)",
                    page.path
                ),
                details,
            );
            return None;
        }
        if page.exists {
            return Some(page.path);
        }
        page.journal?
    } else {
        let phrase = call.str("date");
        call.date(&phrase)?
    };
    Some(day_note(call.nb()?.vault(), day).to_open().to_owned())
}

/// Append one line to `path` (a missing daily note is created from its template): the write JSON
/// with `{line, ref, written}`.
fn append_line(call: &mut Call<'_>, path: &str, line: &str) -> CommandResult {
    let options = creating_journal(call, path);
    let mut at: i64 = -1;
    let written = call.edit(path, options, &mut |current, _exists, _diag| {
        let next = append_block(current, line);
        at = appended_line(&next, line);
        Some(next)
    });
    let Some(written) = written else {
        return call.failed();
    };
    let mut o = call.write_json(&written);
    o.insert("line", at);
    o.insert("ref", line_ref(path, &written.after, at));
    o.insert("written", line);
    call.ok(o, &format!("{line}  →  {path}"))
}

fn warn_if_past(call: &mut Call<'_>, spec: &DateSpec, arg: &str) {
    let now = call.ctx.now();
    // A reminder without a time rings at the notebook's default reminder time (docs/SYNTAX.md
    // §6): "today" after that time has passed already. A due, scheduled or start day is not past
    // before it ends.
    let mut at = *spec;
    if at.time.is_none() && matches!(arg, "remind" | "alarm" | "at") {
        at.time = call
            .nb()
            .map(|nb| nb.vault().config().default_reminder_time);
    }
    let past = match at.time {
        Some(time) => DateTime::from_parts(at.date, time) < now.datetime,
        None => at.date < now.date(),
    };
    if past {
        let shown = at.to_string();
        let mut details = Object::new();
        details.insert("argument", arg);
        details.insert("date", shown.as_str());
        call.warn(
            "date_in_past",
            &tr!(
                "brulion::cli",
                "%1 is in the past: %2",
                option_name(arg),
                shown
            ),
            details,
        );
    }
}

/// A new task or reminder `line` with --every as 🔁 (in its canonical English form: "co tydzień"
/// → "every week"), appended where `place_for` puts it.
fn add_item(call: &mut Call<'_>, mut line: String) -> CommandResult {
    if call.has("every") {
        let every = call.str("every");
        let rule = canonical_recurrence(&every);
        if rule.is_empty() {
            let examples: Vec<Value> = [
                "co tydzień",
                "codziennie",
                "co miesiąc 15.",
                "every 2 weeks",
                "every weekday",
                "jede Woche",
                "jeden Werktag",
            ]
            .iter()
            .map(|e| Value::from(*e))
            .collect();
            let mut details = Object::new();
            details.insert("examples", examples);
            return call.fail(
                EXIT_PARSE,
                "recurrence_not_understood",
                &tr!("brulion::cli", "Not a recurrence: %1", every),
                details,
            );
        }
        line.push_str(&format!(" {RECURRENCE} {rule}"));
    }
    match place_for(call) {
        Some(path) => append_line(call, &path, &line),
        None => call.failed(),
    }
}

/// A task query: `type:tasks` first unless it names a type of its own — a `type:` key in any of
/// its languages and cases (`type:`, `typ:`, `art:`; negated too), as the query parser reads its
/// keys (not inside a quoted phrase or a comment).
fn task_query(source: &str) -> String {
    if query_key_tokens(source).iter().any(|t| t.key == "type") {
        source.to_owned()
    } else {
        format!("type:tasks {source}")
    }
}

/// The lines of a task list for people.
fn task_list_text(result: &Object) -> String {
    let mut text = String::new();
    for item in result
        .value("items")
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let Some(o) = item.as_object() else {
            continue;
        };
        let mut marks = String::new();
        if o.value("blocked").to_bool() {
            marks.push_str("⛔ ");
        }
        if let Some(sub) = o.value("subtasks").as_object()
            && !sub.is_empty()
        {
            marks.push_str(&format!(
                "{}/{} ",
                sub.value("done").to_int_or(0),
                sub.value("total").to_int_or(0)
            ));
        }
        text.push_str(&format!(
            "[{}] {marks}{}  {}\n",
            o.value("task").get("status").to_qstring(),
            brulion_qt::simplified(&o.value("text").to_qstring()),
            o.value("ref").to_qstring()
        ));
    }
    text
}

/// `task list`.
pub(super) fn task_list(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let mut source;
    let mut extra: Vec<QueryFilter> = Vec::new();
    if call.has("query") {
        source = task_query(&call.str("query"));
    } else {
        source = "type:tasks".to_owned();
        let status = if call.has("status") {
            trimmed(&call.str("status")).to_owned()
        } else {
            "open".to_owned()
        };
        source.push_str(&format!(" status:{}", status.replace(' ', "-")));
        if call.has("due") {
            let due = trimmed(&call.str("due")).to_owned();
            if due.chars().any(ascii_space) {
                return call.fail(
                    EXIT_USAGE,
                    "bad_argument",
                    &tr!(
                        "brulion::cli",
                        "--due takes one expression (today, +7d, overdue, this-week, 2026-10-01..2026-10-31)"
                    ),
                    Object::new(),
                );
            }
            source.push_str(&format!(" due:{due}"));
        }
        if call.has("tag") {
            let mut tag = trimmed(&call.str("tag")).to_owned();
            if tag.starts_with('#') {
                tag.remove(0);
            }
            extra.push(QueryFilter {
                kind: QueryFilterKind::Tag,
                values: vec![to_lower(&nfc(&tag))],
                ..QueryFilter::default()
            });
        }
        if call.flag("blocked") {
            source.push_str(" is:blocked");
        }
        if call.has("limit") {
            let max = i32::try_from(MAX_QUERY_LIMIT).unwrap_or(10_000);
            source.push_str(&format!(
                " limit:{}",
                call.integer("limit", 500).clamp(1, max)
            ));
        }
    }
    if call.has("page") {
        let raw = call.str("page");
        let Some(page) = call.page(&raw, true) else {
            return call.failed();
        };
        extra.push(QueryFilter {
            kind: QueryFilterKind::Path,
            values: vec![page.path],
            ..QueryFilter::default()
        });
    }
    let mut query = match parse_query(&source) {
        Ok(q) => q,
        Err(message) => {
            let mut details = Object::new();
            details.insert("query", source.as_str());
            return call.fail(
                EXIT_PARSE,
                "query_error",
                &super::common::message_text(&message),
                details,
            );
        }
    };
    query.filters.extend(extra);
    let now = call.ctx.now();
    let today = call.ctx.today();
    let week_start = call.ctx.week_start();
    let options = QueryOptions {
        now: Some(now.datetime.time()),
        ..QueryOptions::default()
    };
    let Some((vault, index)) = parts(call) else {
        return call.failed();
    };
    let found = run_query(&query, index, today, week_start, &options);
    let mut result = query_result_json(index, &found);
    add_refs(vault, index, &mut result);
    result.insert("query", source.as_str());
    let text = task_list_text(&result);
    call.ok(result, &text)
}

/// `task add`.
pub(super) fn task_add(call: &mut Call<'_>) -> CommandResult {
    let raw_text = call.text("text");
    let text = clean_item_text(&raw_text);
    if text.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "text_required",
            &tr!("brulion::cli", "The task needs a text"),
            Object::new(),
        );
    }
    let mut line = format!("- [ ] {text}");
    if call.has("priority") {
        let name = call.str("priority");
        let Some(p) = priority_from_name(&name) else {
            return call.fail(
                EXIT_USAGE,
                "bad_argument",
                &tr!(
                    "brulion::cli",
                    "--priority is highest, high, medium, low, lowest (or najwyższy … najniższy, höchste … niedrigste)"
                ),
                Object::new(),
            );
        };
        if p != Priority::None {
            line.push_str(&format!(" {}", priority_emoji(p)));
        }
    }
    for (arg, token) in [("start", START), ("scheduled", SCHEDULED), ("due", DUE)] {
        if !call.has(arg) {
            continue;
        }
        let phrase = call.str(arg);
        let Some(spec) = call.date_spec(&phrase, arg) else {
            return call.failed();
        };
        warn_if_past(call, &spec, arg);
        line.push_str(&format!(" {token} {spec}"));
    }
    if call.has("remind") && call.has("alarm") {
        return call.fail(
            EXIT_USAGE,
            "bad_argument",
            &tr!("brulion::cli", "Give --remind or --alarm, not both"),
            Object::new(),
        );
    }
    for arg in ["remind", "alarm"] {
        if !call.has(arg) {
            continue;
        }
        let phrase = call.str(arg);
        let Some(spec) = call.date_spec(&phrase, arg) else {
            return call.failed();
        };
        warn_if_past(call, &spec, arg);
        line.push(' ');
        line.push_str(&format_reminder_token(&spec, arg == "alarm"));
    }
    add_item(call, line)
}

/// The status a word names: a `TaskStatus`, or none for "no status".
struct StatusWord {
    valid: bool,
    status: Option<TaskStatus>,
}

fn status_word(word: &str) -> StatusWord {
    let key = fold_key(trimmed(word));
    if matches!(
        key.as_str(),
        "none" | "brak" | "no status" | "bez statusu" | "keine" | "kein status" | "ohne status"
    ) {
        return StatusWord {
            valid: true,
            status: None,
        };
    }
    match task_status_from_name(word) {
        Some(status) => StatusWord {
            valid: true,
            status: Some(status),
        },
        None => StatusWord {
            valid: false,
            status: None,
        },
    }
}

/// The line an item ref points at in `content` now, or an error (not found, stale).
fn ref_line(content: &str, item: &ItemRef, env: &TaskEnv, diag: &mut Diag) -> Option<usize> {
    let r = resolve(content, item, &env.dialect, &env.zone);
    let line_number = r.line.map_or(-1, int_of);
    match r.status {
        ResolvedStatus::Ok => return r.line,
        ResolvedStatus::Moved => {
            let mut details = Object::new();
            details.insert("from", item.line.map_or(-1, int_of));
            details.insert("to", line_number);
            diag.warn(
                "moved",
                &tr!(
                    "brulion::cli",
                    "The line moved to %1 (lines were added or removed above it)",
                    line_number + 1
                ),
                details,
            );
            return r.line;
        }
        ResolvedStatus::Stale => {
            let mut details = Object::new();
            details.insert("ref", format_ref(item));
            details.insert("line", line_number);
            details.insert(
                "current",
                if line_number >= 0 {
                    line_text(content, line_number)
                } else {
                    String::new()
                },
            );
            diag.set_error(
                EXIT_CONFLICT,
                "stale_ref",
                &tr!(
                    "brulion::cli",
                    "The line changed since the ref was taken: read the page again"
                ),
                details,
            );
            return None;
        }
        ResolvedStatus::NotFound => {}
    }
    let mut details = Object::new();
    details.insert("ref", format_ref(item));
    diag.set_error(
        EXIT_NOT_FOUND,
        "line_not_found",
        &tr!(
            "brulion::cli",
            "No such line or block: %1",
            format_ref(item)
        ),
        details,
    );
    None
}

fn int_of(n: usize) -> i64 {
    int(n)
}

/// The page of an item ref and the line or block it points at.
struct ItemTarget {
    path: String,
    item: ItemRef,
}

/// A page ref with a line or block part.
fn item_of(call: &mut Call<'_>, raw: &str) -> Option<ItemTarget> {
    let page = call.page(raw, true)?;
    let Some(mut item) = page.item else {
        let mut details = Object::new();
        details.insert("ref", raw);
        call.set_error(
            EXIT_USAGE,
            "item_ref_required",
            &tr!(
                "brulion::cli",
                "Point at a line or block: Dom.md#L12@hash (from task list) or ^id"
            ),
            details,
        );
        return None;
    };
    if item.page.is_empty() {
        item.page = page.path.clone();
    }
    Some(ItemTarget {
        path: page.path,
        item,
    })
}

/// `task set`.
pub(super) fn task_set(call: &mut Call<'_>) -> CommandResult {
    let word = call.str("status");
    let wanted = status_word(&word);
    if !wanted.valid {
        let mut details = Object::new();
        details.insert("status", word.as_str());
        return call.fail(
            EXIT_USAGE,
            "bad_argument",
            &tr!(
                "brulion::cli",
                "Status is todo, doing, done, cancelled, deferred or none (also: zrobione, w toku, anulowane, odłożone, brak; erledigt, in Arbeit, abgebrochen, zurückgestellt, keine)"
            ),
            details,
        );
    }
    let raw = call.str("ref");
    let Some(target) = item_of(call, &raw) else {
        return call.failed();
    };
    let Some(env) = task_env(call) else {
        return call.failed();
    };
    let history = call.flag("history");
    let mut line: usize = 0;
    let mut inserted: i64 = 0;
    let mut was_task = false;
    let written = call.edit(
        &target.path,
        WriteOptions::default(),
        &mut |content, _exists, diag| {
            let at = ref_line(content, &target.item, &env, diag)?;
            line = at;
            let note = parse_note(&target.path, content, &env.dialect, &env.zone);
            was_task = block_at_line(&note, line).is_some_and(|b| note.blocks[b].task.is_some());
            let log = StatusLogOptions {
                history,
                now: env.now.datetime,
            };
            let next = match wanted.status {
                Some(status) => set_task_status_logged(content, line, status, &log, &env.zone),
                None => remove_task_marker(content, line),
            };
            // A heading, a table row, a rule, a line of code or of the frontmatter never becomes
            // a task: nothing changed, so the answer must not say "done" (or "it is one now").
            if !was_task && wanted.status.is_some() && next == content {
                let mut details = Object::new();
                details.insert("ref", format_ref(&target.item));
                diag.set_error(
                    EXIT_USAGE,
                    "not_a_task",
                    &tr!(
                        "brulion::cli",
                        "The line is no task: %1",
                        line_text(content, int(line))
                    ),
                    details,
                );
                return None;
            }
            inserted = int(split_lines(&next).len()) - int(split_lines(content).len());
            Some(next)
        },
    );
    let Some(written) = written else {
        return call.failed();
    };
    if !was_task && wanted.status.is_some() {
        call.warn(
            "became_a_task",
            &tr!("brulion::cli", "The line was no task: it is one now"),
            Object::new(),
        );
    }
    // Completing a recurring task inserts its next occurrence above it.
    let line = int(line);
    let completed = if inserted > 0 { line + inserted } else { line };
    let mut o = call.write_json(&written);
    o.insert("status", wanted.status.map_or("", task_status_name));
    o.insert("line", completed);
    o.insert("ref", line_ref(&target.path, &written.after, completed));
    if inserted > 0 {
        let mut next = Object::new();
        next.insert("line", line);
        next.insert("ref", line_ref(&target.path, &written.after, line));
        next.insert("text", line_text(&written.after, line));
        o.insert("next", next);
    }
    let shown = line_text(&written.after, completed);
    call.ok(o, &shown)
}

/// The first line of the task block `item` points at now, or an error.
fn task_line_of(content: &str, item: &ItemRef, env: &TaskEnv, diag: &mut Diag) -> Option<usize> {
    let at = ref_line(content, item, env, diag)?;
    let line = task_block_line(content, at);
    if line.is_none() {
        let mut details = Object::new();
        details.insert("ref", format_ref(item));
        diag.set_error(
            EXIT_USAGE,
            "not_a_task",
            &tr!(
                "brulion::cli",
                "The line is no task: %1",
                line_text(content, int(at))
            ),
            details,
        );
    }
    line
}

/// Stop the running clocks (all, or all but the one at `keep`: path and line): what was stopped,
/// `[{ref, text, seconds}]`; none after an error.
fn stop_clocks(call: &mut Call<'_>, keep: Option<(&str, Option<usize>)>) -> Option<Vec<Value>> {
    let env = task_env(call)?;
    let (_, index) = parts(call)?;
    let mut running: Vec<(String, usize, String, Option<DateTime>)> = Vec::new();
    for t in index.running_clocks() {
        let Some(note) = index.note(&t.path) else {
            continue;
        };
        let Some(block) = note.blocks.get(t.block) else {
            continue;
        };
        running.push((
            t.path.to_string(),
            block.line,
            t.task.text.clone(),
            t.task.clock_start,
        ));
    }
    let mut stopped = Vec::new();
    for (path, line, text, clock_start) in running {
        if let Some((keep_path, keep_line)) = keep
            && path == keep_path
            && keep_line == Some(line)
        {
            continue;
        }
        let written = call.edit(
            &path,
            WriteOptions::default(),
            &mut |content, _exists, _diag| {
                Some(stop_task_clock(content, line, env.now.datetime, &env.zone))
            },
        )?;
        let seconds = clock_start.map_or(0, |start| secs_to(&env.zone, start, env.now.datetime));
        let mut o = Object::new();
        o.insert("ref", line_ref(&path, &written.after, int(line)));
        o.insert("text", text.as_str());
        o.insert("seconds", seconds.max(0));
        stopped.push(Value::Object(o));
    }
    Some(stopped)
}

/// `task start`.
pub(super) fn task_start(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("ref");
    let Some(target) = item_of(call, &raw) else {
        return call.failed();
    };
    let Some(env) = task_env(call) else {
        return call.failed();
    };
    let mut line: Option<usize> = None;
    {
        // The task's line as the index has it, to keep its clock when it already runs.
        let Some((_, index)) = parts(call) else {
            return call.failed();
        };
        if let Some(current) = index.content(&target.path) {
            let r = resolve(&current, &target.item, &env.dialect, &env.zone);
            if let Some(l) = r.line {
                line = task_block_line(&current, l);
            }
        }
    }
    // One clock at a time: the others stop first.
    let Some(stopped) = stop_clocks(call, Some((target.path.as_str(), line))) else {
        return call.failed();
    };
    let mut running = false;
    let mut started_line: usize = 0;
    let written = call.edit(
        &target.path,
        WriteOptions::default(),
        &mut |content, _exists, diag| {
            let at = task_line_of(content, &target.item, &env, diag)?;
            started_line = at;
            running = task_logbook(content, at, &env.zone).running().is_some();
            Some(start_task_clock(content, at, env.now.datetime, &env.zone))
        },
    );
    let Some(written) = written else {
        return call.failed();
    };
    if running {
        call.warn(
            "already_running",
            &tr!("brulion::cli", "The clock of this task already runs"),
            Object::new(),
        );
    }
    let at = int(started_line);
    let mut o = call.write_json(&written);
    o.insert("line", at);
    o.insert("ref", line_ref(&target.path, &written.after, at));
    o.insert("started", format_timestamp(env.now.datetime));
    o.insert("stopped", stopped);
    let shown = line_text(&written.after, at);
    call.ok(
        o,
        &tr!("brulion::cli", "Clock started: %1", trimmed(&shown)),
    )
}

/// "yyyy-MM-ddTHH:mm:ss".
fn format_timestamp(dt: DateTime) -> String {
    format!(
        "{}T{:02}:{:02}:{:02}",
        iso_date(dt.date()),
        dt.hour(),
        dt.minute(),
        dt.second()
    )
}

/// `task stop`.
pub(super) fn task_stop(call: &mut Call<'_>) -> CommandResult {
    if !call.has("ref") {
        let Some(stopped) = stop_clocks(call, None) else {
            return call.failed();
        };
        let mut text = String::new();
        for v in &stopped {
            text.push_str(&format!(
                "{}  {}  {}\n",
                format_clock_duration(v.get("seconds").to_integer()),
                v.get("text").to_qstring(),
                v.get("ref").to_qstring()
            ));
        }
        if stopped.is_empty() {
            text = tr!("brulion::cli", "No clock runs");
        }
        let mut o = Object::new();
        o.insert("stopped", stopped);
        return call.ok(o, &text);
    }
    let raw = call.str("ref");
    let Some(target) = item_of(call, &raw) else {
        return call.failed();
    };
    let Some(env) = task_env(call) else {
        return call.failed();
    };
    let mut line: usize = 0;
    let mut seconds: Option<i64> = None; // of the clock that ran
    let written = call.edit(
        &target.path,
        WriteOptions::default(),
        &mut |content, _exists, diag| {
            let at = task_line_of(content, &target.item, &env, diag)?;
            line = at;
            let logbook = task_logbook(content, at, &env.zone);
            if let Some(running) = logbook.running() {
                seconds = Some(secs_to(&env.zone, running.start, env.now.datetime).max(0));
            }
            Some(stop_task_clock(content, at, env.now.datetime, &env.zone))
        },
    );
    let Some(written) = written else {
        return call.failed();
    };
    if seconds.is_none() {
        call.warn(
            "not_running",
            &tr!("brulion::cli", "No clock runs on this task"),
            Object::new(),
        );
    }
    let at = int(line);
    let mut o = call.write_json(&written);
    o.insert("line", at);
    o.insert("ref", line_ref(&target.path, &written.after, at));
    o.insert("seconds", seconds.unwrap_or(0));
    let shown = line_text(&written.after, at);
    call.ok(
        o,
        &format!(
            "{}  {}",
            format_clock_duration(seconds.unwrap_or(0)),
            trimmed(&shown)
        ),
    )
}

/// `task time`.
pub(super) fn task_time(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let by = if call.has("by") {
        fold_key(trimmed(&call.str("by")))
    } else {
        "day".to_owned()
    };
    let group = match by.as_str() {
        "day" | "dzien" => TimeGroup::Day,
        "page" | "strona" => TimeGroup::Page,
        "tag" => TimeGroup::Tag,
        "task" | "zadanie" => TimeGroup::Task,
        _ => {
            let mut details = Object::new();
            details.insert("by", by.as_str());
            return call.fail(
                EXIT_USAGE,
                "bad_argument",
                &tr!("brulion::cli", "--by is day, page, tag or task"),
                details,
            );
        }
    };
    let mut from: Option<Date> = None;
    let mut to: Option<Date> = None;
    if call.has("from") {
        let phrase = call.str("from");
        let Some(d) = call.date(&phrase) else {
            return call.failed();
        };
        from = Some(d);
    }
    if call.has("to") {
        let phrase = call.str("to");
        let Some(d) = call.date(&phrase) else {
            return call.failed();
        };
        to = Some(d);
    }
    let now = call.ctx.now();
    let today = call.ctx.today();
    let week_start = call.ctx.week_start();
    let query_arg = call.has("query").then(|| call.str("query"));
    let zone = TimeZone::system();
    let Some((_, index)) = parts(call) else {
        return call.failed();
    };
    let tasks: Vec<TaskRef> = if let Some(query_text) = query_arg {
        let source = format!(
            "{} is:tracked limit:{MAX_QUERY_LIMIT}",
            task_query(&query_text)
        );
        let parsed: Query = match parse_query(&source) {
            Ok(q) => q,
            Err(message) => {
                let mut details = Object::new();
                details.insert("query", source.as_str());
                return call.fail(
                    EXIT_PARSE,
                    "query_error",
                    &super::common::message_text(&message),
                    details,
                );
            }
        };
        let r = run_query(&parsed, index, today, week_start, &QueryOptions::default());
        r.items
            .iter()
            .filter_map(|i| match (&i.task, i.block) {
                (Some(task), Some(block)) => Some(TaskRef {
                    path: i.path.clone(),
                    block,
                    task: task.clone(),
                }),
                _ => None,
            })
            .collect()
    } else {
        index.tasks().to_vec()
    };
    let summary = summarize_time(index, &tasks, group, from, to, Some(now.datetime), &zone);
    let mut rows = Vec::new();
    let mut text = String::new();
    for r in &summary.rows {
        let mut o = Object::new();
        o.insert("key", r.key.as_str());
        o.insert("label", r.label.as_str());
        o.insert("seconds", r.seconds);
        o.insert("duration", format_clock_duration(r.seconds));
        o.insert("tasks", int(r.tasks));
        if !r.path.is_empty() {
            o.insert("path", r.path.as_str());
        }
        if let Some(line) = r.line {
            let content = index
                .content(&r.path)
                .map(|c| c.to_string())
                .unwrap_or_default();
            o.insert("ref", line_ref(&r.path, &content, int(line)));
        }
        rows.push(Value::Object(o));
        let label = if r.label.is_empty() && group == TimeGroup::Tag {
            tr!("brulion::cli", "(no tag)")
        } else {
            r.label.clone()
        };
        text.push_str(&format!("{}  {label}\n", format_clock_duration(r.seconds)));
    }
    text.push_str(&tr!(
        "brulion::cli",
        "Total: %1 (tasks: %2)",
        format_clock_duration(summary.total),
        summary.tasks
    ));
    let mut o = Object::new();
    o.insert("by", by.as_str());
    o.insert("rows", rows);
    o.insert("total", summary.total);
    o.insert("duration", format_clock_duration(summary.total));
    o.insert("tasks", int(summary.tasks));
    if let Some(from) = from {
        o.insert("from", iso_date(from));
    }
    if let Some(to) = to {
        o.insert("to", iso_date(to));
    }
    call.ok(o, &text)
}

/// `task depend`.
pub(super) fn task_depend(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("ref");
    let Some(target) = item_of(call, &raw) else {
        return call.failed();
    };
    let raw_on = call.str("on");
    let Some(on) = item_of(call, &raw_on) else {
        return call.failed();
    };
    let remove = call.flag("remove");
    let Some(env) = task_env(call) else {
        return call.failed();
    };
    // A task never waits for itself (the app's "Add dependency…" refuses it as well): refused
    // before anything is written. (Removing such a dependency someone wrote by hand stays
    // possible; a stale ref or a line that is no task gets its own error below.)
    if !remove && target.path == on.path {
        let Some(page) = call.read_note(&on.path).map(|current| current.text) else {
            return call.failed();
        };
        let task_of = |item: &ItemRef| {
            let found = resolve(&page, item, &env.dialect, &env.zone);
            match found.status {
                ResolvedStatus::Ok | ResolvedStatus::Moved => {
                    found.line.and_then(|line| task_block_line(&page, line))
                }
                ResolvedStatus::Stale | ResolvedStatus::NotFound => None,
            }
        };
        if let (Some(waiting), Some(waited_for)) = (task_of(&target.item), task_of(&on.item))
            && waiting == waited_for
        {
            return call.fail(
                EXIT_USAGE,
                "self_dependency",
                &tr!("brulion::cli", "A task cannot wait for itself"),
                Object::new(),
            );
        }
    }
    // The id a new dependency would write to the task depended on: one the index and the page
    // do not hold (the edit below cannot ask the index: it holds the notebook).
    let fresh_id = {
        // Both pages are written: neither is touched while one of them cannot be read.
        if call.read_note(&target.path).is_none() {
            return call.failed();
        }
        let Some(page) = call.read_note(&on.path).map(|current| current.text) else {
            return call.failed();
        };
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let (_, index) = nb.vault_and_index();
        generate_task_id(|c| index.has_task_id(c) || page.contains(c))
    };
    // The id of the task depended on: its 🆔, else a new one written to it.
    let mut id = String::new();
    let id_written = call.edit(
        &on.path,
        WriteOptions::default(),
        &mut |content, _exists, diag| {
            let line = task_line_of(content, &on.item, &env, diag)?;
            let note = parse_note(&on.path, content, &env.dialect, &env.zone);
            id = block_at_line(&note, line)
                .and_then(|b| note.blocks[b].task.as_ref().map(|t| t.id.clone()))
                .unwrap_or_default();
            if !id.is_empty() || remove {
                return Some(content.to_owned());
            }
            id = if content.contains(&fresh_id) {
                generate_task_id(|c| content.contains(c) || c == fresh_id)
            } else {
                fresh_id.clone()
            };
            Some(set_task_id(content, line, &id))
        },
    );
    let Some(id_written) = id_written else {
        return call.failed();
    };
    if id.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "no_task_id",
            &tr!(
                "brulion::cli",
                "That task has no id (🆔): it has no dependents"
            ),
            Object::new(),
        );
    }
    let mut line: usize = 0;
    let written = call.edit(
        &target.path,
        WriteOptions::default(),
        &mut |content, _exists, diag| {
            let at = task_line_of(content, &target.item, &env, diag)?;
            line = at;
            Some(if remove {
                remove_task_dependency(content, at, &id)
            } else {
                add_task_dependency(content, at, &id)
            })
        },
    );
    let Some(written) = written else {
        return call.failed();
    };
    let at = int(line);
    let mut o = call.write_json(&written);
    o.insert("id", id.as_str());
    o.insert("line", at);
    o.insert("ref", line_ref(&target.path, &written.after, at));
    if id_written.status != WriteStatus::Unchanged {
        o.insert("idWritten", call.write_json(&id_written));
    }
    let shown = line_text(&written.after, at);
    call.ok(o, trimmed(&shown))
}

fn task_status_alias(call: &mut Call<'_>, status: &str) -> CommandResult {
    call.args.insert("status", status);
    task_set(call)
}

/// `task done`.
pub(super) fn task_done(call: &mut Call<'_>) -> CommandResult {
    task_status_alias(call, "done")
}

/// `task doing`.
pub(super) fn task_doing(call: &mut Call<'_>) -> CommandResult {
    task_status_alias(call, "doing")
}

/// `task todo`.
pub(super) fn task_todo(call: &mut Call<'_>) -> CommandResult {
    task_status_alias(call, "todo")
}

/// `task cancel`.
pub(super) fn task_cancel(call: &mut Call<'_>) -> CommandResult {
    task_status_alias(call, "cancelled")
}

/// `task defer`.
pub(super) fn task_defer(call: &mut Call<'_>) -> CommandResult {
    task_status_alias(call, "deferred")
}

/// `remind add`.
pub(super) fn remind_add(call: &mut Call<'_>) -> CommandResult {
    let raw_text = call.text("text");
    let text = clean_item_text(&raw_text);
    if text.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "text_required",
            &tr!("brulion::cli", "The reminder needs a text"),
            Object::new(),
        );
    }
    let phrase = call.str("at");
    let Some(at) = call.date_spec(&phrase, "at") else {
        return call.failed();
    };
    warn_if_past(call, &at, "at");
    let line = format!(
        "{}{text} {}",
        if call.flag("task") { "- [ ] " } else { "- " },
        format_reminder_token(&at, call.flag("alarm"))
    );
    add_item(call, line)
}

/// `remind list`.
pub(super) fn remind_list(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let zone = TimeZone::system();
    let locale = call.ctx.locale();
    let now = call.ctx.now();
    let mut o = Object::new();
    let mut dropped = 0;
    let list;
    if call.has("from") || call.has("to") {
        let phrase = call.str("from");
        let Some(from) = call.date(&phrase) else {
            return call.failed();
        };
        let to = if call.has("to") {
            let phrase = call.str("to");
            call.date(&phrase)
        } else {
            add_days(from, 6)
        };
        let Some(to) = to else {
            return call.failed();
        };
        if to < from || days_to(from, to) > 400 {
            return call.fail(
                EXIT_USAGE,
                "bad_range",
                &tr!(
                    "brulion::cli",
                    "--to must follow --from, at most 400 days later"
                ),
                Object::new(),
            );
        }
        let (Ok(start), Ok(end)) = (
            zone.to_zoned_datetime(from.at(0, 0, 0, 0)),
            zone.to_zoned_datetime(to.at(23, 59, 59, 0)),
        ) else {
            return call.failed();
        };
        let Some((_, index)) = parts(call) else {
            return call.failed();
        };
        list = notifications_between(index, &start, &end, locale);
        o.insert("from", iso_date(from));
        o.insert("to", iso_date(to));
    } else {
        let days = call.integer("upcoming", 7).clamp(0, 3660);
        let max = call.integer("limit", 200).clamp(1, 10_000);
        let Ok(at) = zone.to_zoned_datetime(now.datetime) else {
            return call.failed();
        };
        let Some((_, index)) = parts(call) else {
            return call.failed();
        };
        let upcoming = upcoming_notifications(index, &at, days, max, locale);
        dropped = upcoming.dropped;
        list = upcoming.notifications;
        o.insert(
            "from",
            format!(
                "{} {:02}:{:02}",
                iso_date(now.date()),
                now.datetime.hour(),
                now.datetime.minute()
            ),
        );
        o.insert("days", days);
    }
    let Some((vault, index)) = parts(call) else {
        return call.failed();
    };
    let mut items = Vec::new();
    let mut text = String::new();
    for n in &list {
        let mut item = notification_json(n);
        let content = note_text(vault, index, &n.path);
        item.insert("ref", line_ref(&n.path, &content, int(n.line)));
        text.push_str(&format!(
            "{}{}{}\n",
            item.value("at").to_qstring(),
            if n.alarm { " ⏰! " } else { " ⏰ " },
            n.title
        ));
        items.push(Value::Object(item));
    }
    o.insert("items", items);
    o.insert("dropped", int(dropped));
    call.ok(o, &text)
}

/// `remind snooze`.
pub(super) fn remind_snooze(call: &mut Call<'_>) -> CommandResult {
    if call.has("minutes") == call.has("to") {
        return call.fail(
            EXIT_USAGE,
            "bad_argument",
            &tr!("brulion::cli", "Give --minutes or --to"),
            Object::new(),
        );
    }
    let now = call.ctx.now();
    let new_at: DateTime;
    if call.has("minutes") {
        let minutes = call.integer("minutes", 0);
        if minutes <= 0 {
            return call.fail(
                EXIT_USAGE,
                "bad_argument",
                &tr!("brulion::cli", "--minutes must be positive"),
                Object::new(),
            );
        }
        let Some(moved) = now.add_seconds(i64::from(minutes) * 60) else {
            return call.failed();
        };
        new_at = moved;
    } else {
        let phrase = call.str("to");
        let Some(spec) = call.date_spec(&phrase, "to") else {
            return call.failed();
        };
        let mut at = spec;
        if at.time.is_none()
            && let Some(nb) = call.nb()
        {
            at.time = Some(nb.vault().config().default_reminder_time);
        }
        new_at = DateTime::from_parts(at.date, at.time.unwrap_or(Time::midnight()));
        warn_if_past(call, &at, "to");
    }
    // Seconds are dropped.
    let new_at = new_at.date().at(new_at.hour(), new_at.minute(), 0, 0);
    let raw = call.str("ref");
    let Some(target) = item_of(call, &raw) else {
        return call.failed();
    };
    let Some(env) = task_env(call) else {
        return call.failed();
    };
    let Ok(zoned) = env.zone.to_zoned_datetime(new_at) else {
        return call.failed();
    };
    let mut line: usize = 0;
    let written = call.edit(
        &target.path,
        WriteOptions::default(),
        &mut |content, _exists, diag| {
            let at = ref_line(content, &target.item, &env, diag)?;
            line = at;
            let next = snooze_reminder(content, at, &zoned, &env.zone);
            if next == content {
                let mut details = Object::new();
                details.insert("line", int(at));
                details.insert("text", line_text(content, int(at)));
                diag.set_error(
                    EXIT_CONFLICT,
                    "no_reminder",
                    &tr!("brulion::cli", "There is no reminder on that line"),
                    details,
                );
                return None;
            }
            Some(next)
        },
    );
    let Some(written) = written else {
        return call.failed();
    };
    let at = int(line);
    let mut o = call.write_json(&written);
    o.insert(
        "at",
        format!(
            "{} {:02}:{:02}",
            iso_date(new_at.date()),
            new_at.hour(),
            new_at.minute()
        ),
    );
    o.insert("line", at);
    o.insert("ref", line_ref(&target.path, &written.after, at));
    call.ok(o, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_query_starts_with_its_type() {
        let rows = [
            ("status:open", "type:tasks status:open"),
            ("typ:zadania x", "typ:zadania x"),
            ("-type:pages", "-type:pages"),
            ("x type:blocks", "x type:blocks"),
            ("xtype:tasks", "type:tasks xtype:tasks"),
            ("TYPE:Tasks", "TYPE:Tasks"),
            ("tag:żółw", "type:tasks tag:żółw"),
            ("", "type:tasks "),
            // German: art: (also negated, any case).
            ("art:aufgaben status:offen", "art:aufgaben status:offen"),
            ("Art:Aufgaben x", "Art:Aufgaben x"),
            ("-art:seiten", "-art:seiten"),
            ("x ART:blöcke", "x ART:blöcke"),
            ("kart:x", "type:tasks kart:x"),
            // Quoted phrases and comments name no type.
            ("\"art:aufgaben\"", "type:tasks \"art:aufgaben\""),
            (
                "status:open // type:pages",
                "type:tasks status:open // type:pages",
            ),
        ];
        for (input, want) in rows {
            assert_eq!(task_query(input), want, "{input:?}");
        }
    }

    #[test]
    fn status_words() {
        let rows = [
            ("done", true, Some(TaskStatus::Done)),
            ("Zrobione", true, Some(TaskStatus::Done)),
            ("w toku", true, Some(TaskStatus::Doing)),
            ("odłożone", true, Some(TaskStatus::Deferred)),
            ("brak", true, None),
            ("None", true, None),
            ("bez statusu", true, None),
            ("erledigt", true, Some(TaskStatus::Done)),
            ("Zurückgestellt", true, Some(TaskStatus::Deferred)),
            ("keine", true, None),
            ("Kein Status", true, None),
            ("ohne Status", true, None),
            ("gotowe", false, None),
            ("", false, None),
        ];
        for (word, valid, status) in rows {
            let found = status_word(word);
            assert_eq!((found.valid, found.status), (valid, status), "{word:?}");
        }
    }

    #[test]
    fn seconds_between_local_times() {
        let zone = TimeZone::UTC;
        let from = Date::new(2026, 10, 14).expect("a date").at(10, 0, 0, 0);
        let to = Date::new(2026, 10, 14).expect("a date").at(10, 25, 30, 0);
        assert_eq!(secs_to(&zone, from, to), 25 * 60 + 30);
        assert_eq!(secs_to(&zone, to, from), -(25 * 60 + 30));
        assert_eq!(format_timestamp(to), "2026-10-14T10:25:30");
    }
}
