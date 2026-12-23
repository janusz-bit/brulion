//! JSON of notes, tasks, reminders and query results (`json.h`) — what brulion-cli prints and its
//! MCP tools return, with the keys of the app's own maps (`Workspace::runQuery`, search,
//! `calendarItems`, `vaultConfig`) and of the JSON export "brulion-export v1" (the io module uses
//! the names below). Dates are local "YYYY-MM-DD" / "YYYY-MM-DD HH:mm", never UTC; `line` is
//! 0-based. The objects are `brulion_qtjson` values: written as `QJsonDocument` writes them
//! (R8, docs/CLI.md).

use brulion_dataview::{
    InlineKind, InlineValue, QueryResult as DataviewResult, QueryType as DataviewType, Row,
};
use brulion_dates::{clock_time, iso_date};
use brulion_index::query::{QueryItem, QueryResult, QueryType};
use brulion_index::{SearchHit, VaultIndex};
use brulion_markdown::types::{Block, BlockKind, LinkKind, Priority, Reminder, Task, TaskStatus};
use brulion_markdown::{VaultConfig as DialectConfig, journal_date_from_path};
use brulion_markdown::{note_mode_name, priority_name, subtask_progress};
use brulion_qtjson::{Object, Value, qt_double};
use brulion_reminders::{CalendarItem, CalendarKind, ScheduledNotification};
use brulion_text::fold_key;
use brulion_util::paths;
use brulion_vault::config::VaultConfig;

use crate::support::trimmed;

// ---- Names ----------------------------------------------------------------------------------

/// Folded, with spaces and underscores as dashes: "W toku" → "w-toku".
fn word_key(name: &str) -> String {
    fold_key(trimmed(name)).replace([' ', '_'], "-")
}

/// "todo" | "doing" | "done" | "cancelled" | "deferred".
pub fn task_status_name(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Todo => "todo",
        TaskStatus::Doing => "doing",
        TaskStatus::Done => "done",
        TaskStatus::Cancelled => "cancelled",
        TaskStatus::Deferred => "deferred",
    }
}

/// A status from English, Polish or German words, case- and diacritic-insensitive (an umlaut may
/// be written out: "zurueckgestellt"): todo / open / "do zrobienia" / "zu erledigen" / offen,
/// doing / in-progress / "w toku" / "in Arbeit", done / zrobione / wykonane / erledigt / fertig,
/// cancelled / canceled / cancel / anulowane / abgebrochen / abbrechen / storniert, deferred /
/// defer / waiting / odłożone / czeka / zurückgestellt / verschoben / wartet. `None` otherwise.
/// The words of a query's `status:` (`brulion_index::query`) mean the same here.
pub fn task_status_from_name(name: &str) -> Option<TaskStatus> {
    use TaskStatus as S;
    Some(match word_key(name).as_str() {
        "todo" | "open" | "do-zrobienia" | "dozrobienia" | "otwarte" | "zu-erledigen"
        | "zuerledigen" | "offen" => S::Todo,
        "doing" | "in-progress" | "w-toku" | "wtoku" | "in-arbeit" | "inarbeit" => S::Doing,
        "done" | "zrobione" | "wykonane" | "erledigt" | "fertig" => S::Done,
        "cancelled" | "canceled" | "cancel" | "anulowane" | "anuluj" | "abgebrochen"
        | "abbrechen" | "storniert" => S::Cancelled,
        "deferred" | "defer" | "waiting" | "odlozone" | "czeka" | "zuruckgestellt"
        | "zurueckgestellt" | "verschoben" | "wartet" | "wartend" => S::Deferred,
        _ => return None,
    })
}

/// "highest" … "lowest"; "" for none (the token menus' names).
pub fn priority_name_of(priority: Priority) -> &'static str {
    priority_name(priority)
}

/// A priority from English, Polish or German words (highest … lowest; najwyższy, wysoki, średni,
/// niski, najniższy; höchste / hoechste, hoch, mittel, niedrig, niedrigste; none / normal / brak /
/// keine), case- and diacritic-insensitive; `None` otherwise. The words of a query's `priority:`
/// (`brulion_index::query`).
pub fn priority_from_name(name: &str) -> Option<Priority> {
    Some(match word_key(name).as_str() {
        "highest" | "najwyzszy" | "hochste" | "hoechste" => Priority::Highest,
        "high" | "wysoki" | "hoch" => Priority::High,
        "medium" | "sredni" | "mittel" => Priority::Medium,
        "low" | "niski" | "niedrig" => Priority::Low,
        "lowest" | "najnizszy" | "niedrigste" => Priority::Lowest,
        "none" | "normal" | "brak" | "normalny" | "keine" => Priority::None,
        _ => return None,
    })
}

pub fn block_kind_name(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::ListItem => "listItem",
        BlockKind::Paragraph => "paragraph",
        BlockKind::Heading => "heading",
        BlockKind::Code => "code",
        BlockKind::Table => "table",
        BlockKind::Quote => "quote",
        BlockKind::Callout => "callout",
        BlockKind::Rule => "rule",
        BlockKind::Html => "html",
        BlockKind::Frontmatter => "frontmatter",
    }
}

pub fn link_kind_name(kind: LinkKind) -> &'static str {
    match kind {
        LinkKind::Wiki => "wiki",
        LinkKind::Embed => "embed",
        LinkKind::BlockRef => "blockRef",
        LinkKind::BlockEmbed => "blockEmbed",
        LinkKind::Markdown => "markdown",
        LinkKind::Url => "url",
    }
}

pub fn query_type_name(kind: QueryType) -> &'static str {
    match kind {
        QueryType::Tasks => "tasks",
        QueryType::Blocks => "blocks",
        QueryType::Pages => "pages",
        QueryType::Reminders => "reminders",
    }
}

/// "list" | "table" | "tasks" | "calendar".
pub fn dataview_type_name(kind: DataviewType) -> &'static str {
    match kind {
        DataviewType::List => "list",
        DataviewType::Table => "table",
        DataviewType::Task => "tasks",
        DataviewType::Calendar => "calendar",
    }
}

pub fn calendar_kind_name(kind: CalendarKind) -> &'static str {
    match kind {
        CalendarKind::Journal => "journal",
        CalendarKind::Due => "due",
        CalendarKind::Scheduled => "scheduled",
        CalendarKind::Start => "start",
        CalendarKind::Reminder => "reminder",
        CalendarKind::Done => "done",
    }
}

// ---- Values ---------------------------------------------------------------------------------

fn insert_if(o: &mut Object, key: &str, value: &str) {
    if !value.is_empty() {
        o.insert(key, value);
    }
}

fn int(n: usize) -> Value {
    Value::Integer(i64::try_from(n).unwrap_or(i64::MAX))
}

fn strings(list: &[String]) -> Value {
    Value::Array(list.iter().map(|s| Value::from(s.as_str())).collect())
}

/// `{status, marker, text, priority, due?, scheduled?, start?, created?, done?, cancelled?,
/// recurrence?, id?, dependsOn?, clockedSeconds?, clockStart? (local "YYYY-MM-DDTHH:mm:ss")}` —
/// the keys of `Workspace::runQuery`'s `task`.
pub fn task_json(task: &Task) -> Object {
    let mut o = Object::new();
    o.insert("status", task_status_name(task.status));
    o.insert("marker", task.marker.as_str());
    o.insert("text", task.text.as_str());
    o.insert("priority", priority_name(task.priority));
    if let Some(due) = &task.due {
        o.insert("due", due.to_string());
    }
    if let Some(scheduled) = &task.scheduled {
        o.insert("scheduled", scheduled.to_string());
    }
    if let Some(start) = &task.start {
        o.insert("start", start.to_string());
    }
    if let Some(created) = task.created {
        o.insert("created", iso_date(created));
    }
    if let Some(done) = task.done_date {
        o.insert("done", iso_date(done));
    }
    if let Some(cancelled) = task.cancelled_date {
        o.insert("cancelled", iso_date(cancelled));
    }
    insert_if(&mut o, "recurrence", &task.recurrence);
    insert_if(&mut o, "id", &task.id);
    if !task.depends_on.is_empty() {
        o.insert("dependsOn", strings(&task.depends_on));
    }
    if task.clocked_seconds > 0 {
        o.insert("clockedSeconds", task.clocked_seconds);
    }
    if let Some(c) = task.clock_start {
        // Local wall-clock time, no zone.
        o.insert(
            "clockStart",
            format!(
                "{}T{:02}:{:02}:{:02}",
                iso_date(c.date()),
                c.hour(),
                c.minute(),
                c.second()
            ),
        );
    }
    o
}

/// A task item's dependencies (docs/SYNTAX.md §5): blocked?, blocking?, cycle?, blockedBy [{id,
/// path, line, text, status}] (the open tasks it waits for), missingIds, subtasks {done, total}.
fn insert_task_relations(o: &mut Object, index: &VaultIndex, path: &str, block: usize) {
    let Some(note) = index.note(path) else {
        return;
    };
    let Some(task) = note.blocks.get(block).and_then(|b| b.task.as_ref()) else {
        return;
    };
    if !task.depends_on.is_empty() || !task.id.is_empty() {
        let deps = index.task_dependencies(path, block);
        if deps.blocked {
            o.insert("blocked", true);
        }
        if index.is_task_blocking(path, block) {
            o.insert("blocking", true);
        }
        if deps.cycle {
            o.insert("cycle", true);
        }
        let mut blocked_by: Vec<Value> = Vec::new();
        let mut missing: Vec<Value> = Vec::new();
        for d in &deps.depends_on {
            // (`d.tasks` leaves the task itself out: an id only it carries is there.)
            if !index.has_task_id(&d.id) {
                missing.push(Value::from(d.id.as_str()));
            }
            for t in &d.tasks {
                if matches!(t.task.status, TaskStatus::Done | TaskStatus::Cancelled) {
                    continue;
                }
                let line = index
                    .note(&t.path)
                    .and_then(|other| other.blocks.get(t.block))
                    .map_or(t.task.line, |b| b.line);
                let mut entry = Object::new();
                entry.insert("id", d.id.as_str());
                entry.insert("path", &*t.path);
                entry.insert("line", int(line));
                entry.insert("text", t.task.text.as_str());
                entry.insert("status", task_status_name(t.task.status));
                blocked_by.push(Value::Object(entry));
            }
        }
        if !blocked_by.is_empty() {
            o.insert("blockedBy", Value::Array(blocked_by));
        }
        if !missing.is_empty() {
            o.insert("missingIds", Value::Array(missing));
        }
    }
    let progress = subtask_progress(note, block);
    if progress.total > 0 {
        let mut p = Object::new();
        p.insert("done", int(progress.done));
        p.insert("total", int(progress.total));
        o.insert("subtasks", Value::Object(p));
    }
}

/// `{at "YYYY-MM-DD HH:mm", alarm, recurrence?}`.
pub fn reminder_json(reminder: &Reminder) -> Object {
    let mut o = Object::new();
    o.insert("at", reminder.at.to_string());
    o.insert("alarm", reminder.alarm);
    insert_if(&mut o, "recurrence", &reminder.recurrence);
    o
}

/// One block of a note: `{line, endLine, depth, kind, text, raw, blockId?, headingLevel?, task?,
/// reminders?, tags?}`.
pub fn block_json(block: &Block) -> Object {
    let mut o = Object::new();
    o.insert("line", int(block.line));
    o.insert("endLine", int(block.end_line));
    o.insert("depth", int(block.depth));
    o.insert("kind", block_kind_name(block.kind));
    o.insert("text", &*block.text);
    o.insert("raw", &*block.raw);
    insert_if(&mut o, "blockId", &block.id);
    if block.heading_level > 0 {
        o.insert("headingLevel", int(block.heading_level));
    }
    if let Some(task) = &block.task {
        o.insert("task", Value::Object(task_json(task)));
    }
    if !block.reminders.is_empty() {
        let reminders = block
            .reminders
            .iter()
            .map(|r| Value::Object(reminder_json(r)))
            .collect();
        o.insert("reminders", Value::Array(reminders));
    }
    if !block.tags.is_empty() {
        o.insert("tags", strings(&block.tags));
    }
    o
}

/// A query item as `Workspace::runQuery` gives it: `{path, title, folder, line, depth, text, raw,
/// blockId?, task?, reminder?}`; a task also `blocked?, blocking?, cycle?, blockedBy? [{id, path,
/// line, text, status}], missingIds?, subtasks? {done, total}` (docs/SYNTAX.md §5).
pub fn query_item_json(index: &VaultIndex, item: &QueryItem) -> Object {
    let note = index.note(&item.path);
    let title = note.map_or_else(
        || paths::page_title(&item.path).to_owned(),
        |n| n.title.clone(),
    );
    let mut o = Object::new();
    o.insert("path", &*item.path);
    o.insert("title", title.as_str());
    o.insert("folder", paths::dirname(&item.path));
    o.insert("line", 0);
    o.insert("depth", 0);
    let block = note.and_then(|n| item.block.and_then(|b| n.blocks.get(b)));
    if let Some(block) = block {
        o.insert("line", int(block.line));
        o.insert("text", &*block.text);
        o.insert("raw", &*block.raw);
        o.insert("depth", int(block.depth));
        insert_if(&mut o, "blockId", &block.id);
    } else {
        o.insert("text", title.as_str());
        o.insert("raw", "");
    }
    if let Some(task) = &item.task {
        o.insert("task", Value::Object(task_json(task)));
        match item.block {
            None => o.insert("line", int(task.line)),
            Some(b) => insert_task_relations(&mut o, index, &item.path, b),
        }
    }
    if let Some(reminder) = &item.reminder {
        o.insert("reminder", Value::Object(reminder_json(reminder)));
        o.insert("line", int(reminder.line));
    }
    o
}

/// `{type, total, items, groups: [{key, label, items}]}`.
pub fn query_result_json(index: &VaultIndex, result: &QueryResult) -> Object {
    let items: Vec<Value> = result
        .items
        .iter()
        .map(|i| Value::Object(query_item_json(index, i)))
        .collect();
    let groups: Vec<Value> = result
        .groups
        .iter()
        .map(|g| {
            let mut o = Object::new();
            o.insert("key", g.key.as_str());
            o.insert("label", g.label.as_str());
            o.insert(
                "items",
                Value::Array(
                    g.items
                        .iter()
                        .map(|i| Value::Object(query_item_json(index, i)))
                        .collect(),
                ),
            );
            Value::Object(o)
        })
        .collect();
    let mut o = Object::new();
    o.insert("type", query_type_name(result.kind));
    o.insert("total", int(result.total));
    o.insert("items", Value::Array(items));
    o.insert("groups", Value::Array(groups));
    o
}

fn dataview_row_json(index: &VaultIndex, row: &Row) -> Object {
    if let Some(block) = row.block {
        let item = QueryItem {
            path: row.path.as_str().into(),
            block: Some(block),
            task: row.task.clone(),
            reminder: None,
        };
        return query_item_json(index, &item);
    }
    let note = if row.path.is_empty() {
        None
    } else {
        index.note(&row.path)
    };
    let title = match note {
        Some(n) => n.title.clone(),
        None if row.path.is_empty() => String::new(),
        None => paths::page_title(&row.path).to_owned(),
    };
    let mut out = Object::new();
    out.insert("path", row.path.as_str());
    out.insert("title", title.as_str());
    out.insert("folder", paths::dirname(&row.path));
    out.insert("line", 0);
    out.insert("cells", strings(&row.cells));
    if let Some(date) = row.date {
        // (CALENDAR)
        out.insert("date", iso_date(date));
    }
    out
}

/// A ```dataview block's result as `Workspace::runDataview` gives it (`QueryHost`): `{type,
/// total, columns (TABLE headers), items (all of them, also those of the groups), groups: [{key,
/// label, items}]}`; a TASK item is [`query_item_json`]'s, a LIST / TABLE item `{path ("" for a
/// group of a grouped TABLE), title, folder, line 0, cells: [Markdown]}`, a CALENDAR item also
/// its date ("YYYY-MM-DD").
pub fn dataview_result_json(index: &VaultIndex, result: &DataviewResult) -> Object {
    let mut items: Vec<Value> = result
        .rows
        .iter()
        .map(|r| Value::Object(dataview_row_json(index, r)))
        .collect();
    let mut groups: Vec<Value> = Vec::new();
    for group in &result.groups {
        let mut group_items: Vec<Value> = Vec::new();
        for row in &group.rows {
            let json = Value::Object(dataview_row_json(index, row));
            group_items.push(json.clone());
            items.push(json); // every item, as runQuery gives them with its groups
        }
        let mut g = Object::new();
        g.insert("key", group.key.as_str());
        g.insert("label", group.label.as_str());
        g.insert("items", Value::Array(group_items));
        groups.push(Value::Object(g));
    }
    let mut o = Object::new();
    o.insert("type", dataview_type_name(result.kind));
    o.insert("total", i64::from(result.total));
    o.insert("columns", strings(&result.headers));
    o.insert("items", Value::Array(items));
    o.insert("groups", Value::Array(groups));
    o
}

/// An inline query's value (`evaluate_inline`, `QueryHost::evaluateDataview`): `{kind: "value" |
/// "null" | "error" | "" (no Dataview expression), markdown, text (the value as plain text, or
/// the message)}`.
pub fn dataview_inline_json(value: Option<&InlineValue>) -> Object {
    let mut o = Object::new();
    let Some(value) = value else {
        o.insert("kind", "");
        o.insert("markdown", "");
        o.insert("text", "");
        return o;
    };
    o.insert(
        "kind",
        match value.kind {
            InlineKind::Value => "value",
            InlineKind::Null => "null",
            InlineKind::Error => "error",
        },
    );
    o.insert("markdown", value.markdown.as_str());
    o.insert("text", value.text.as_str());
    o
}

/// `{path, title, folder, line, excerpt, score, journal}` (journal: the daily note's date or "";
/// `line` -1 for a title-only hit).
pub fn search_hit_json(hit: &SearchHit, config: &DialectConfig) -> Object {
    let journal = journal_date_from_path(&hit.path, config);
    let mut o = Object::new();
    o.insert("path", &*hit.path);
    o.insert("title", hit.title.as_str());
    o.insert("folder", paths::dirname(&hit.path));
    o.insert("line", hit.line.map_or(Value::Integer(-1), int));
    o.insert("excerpt", hit.excerpt.as_str());
    o.insert("score", qt_double(hit.score));
    o.insert("journal", journal.map_or_else(String::new, iso_date));
    o
}

/// `{date, time, kind, title, path, line, status, recurring, alarm}` (`Workspace::calendarItems`).
pub fn calendar_item_json(item: &CalendarItem) -> Object {
    let mut o = Object::new();
    o.insert("date", iso_date(item.date));
    o.insert("time", item.time.map_or_else(String::new, clock_time));
    o.insert("kind", calendar_kind_name(item.kind));
    o.insert("title", item.title.as_str());
    o.insert("path", &*item.path);
    o.insert("line", int(item.line));
    o.insert("status", item.status.map_or("", task_status_name));
    o.insert("recurring", item.recurring);
    o.insert("alarm", item.alarm);
    o
}

/// `{id, at, title, body, alarm, path, line}` (`at`: "yyyy-MM-dd HH:mm" in the notification's own
/// local zone).
pub fn notification_json(n: &ScheduledNotification) -> Object {
    let local = n.at.datetime();
    let mut o = Object::new();
    o.insert("id", n.id.as_str());
    o.insert(
        "at",
        format!(
            "{} {:02}:{:02}",
            iso_date(local.date()),
            local.hour(),
            local.minute()
        ),
    );
    o.insert("title", n.title.as_str());
    o.insert("body", n.body.as_str());
    o.insert("alarm", n.alarm);
    o.insert("path", n.path.as_str());
    o.insert("line", int(n.line));
    o
}

/// FSRS's parameters as the settings' text ("0.21, 1.29, …"; "" none): `QString::number(w)`.
fn weights_text(weights: &[f64]) -> String {
    weights
        .iter()
        .map(|w| brulion_qt::number_g(*w, 6))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The keys of `Workspace::vaultConfig()`: journalsFolder, journalFileFormat, newPagesFolder,
/// attachmentsFolder, templatesFolder, journalTemplate, defaultReminderTime, weekStartsOn,
/// journalMode, pageMode, weekly and monthly settings, flashcards {tags ("a, b" or ""), the
/// separators, the end marker, the cloze kinds, foldersAsDecks, reviewTags ("a, b" or ""), the
/// note-review algorithm: baseEase, easyBonus, lapsesIntervalChange, maxNoteInterval, loadBalance;
/// fsrsWeights, FSRS's own parameters as a text "0.21, 1.29, …" ("": the defaults)}.
pub fn vault_config_json(c: &VaultConfig) -> Object {
    let f = &c.flashcards;
    let mut fc = Object::new();
    fc.insert("tags", f.tags.join(", "));
    fc.insert("singleLineSeparator", f.single_line_separator.as_str());
    fc.insert(
        "singleLineReversedSeparator",
        f.single_line_reversed_separator.as_str(),
    );
    fc.insert("multilineSeparator", f.multiline_separator.as_str());
    fc.insert(
        "multilineReversedSeparator",
        f.multiline_reversed_separator.as_str(),
    );
    fc.insert("multilineEndMarker", f.multiline_end_marker.as_str());
    fc.insert("clozeHighlights", f.cloze_highlights);
    fc.insert("clozeBold", f.cloze_bold);
    fc.insert("clozeCurly", f.cloze_curly);
    fc.insert("foldersAsDecks", f.folders_as_decks);
    fc.insert("reviewTags", f.review_tags.join(", "));
    fc.insert("tagsToIgnore", f.tags_to_ignore.join(", "));
    fc.insert("noteTagsToIgnore", f.note_tags_to_ignore.join(", "));
    fc.insert("foldersToIgnore", f.folders_to_ignore.join(", "));
    fc.insert("clozePatterns", f.cloze_patterns.join("\n"));
    fc.insert("clozesAsInputs", f.clozes_as_inputs);
    fc.insert("openRandomNote", f.open_random_note);
    fc.insert("baseEase", f.base_ease);
    fc.insert("easyBonus", qt_double(f.easy_bonus));
    fc.insert("lapsesIntervalChange", qt_double(f.lapses_interval_change));
    fc.insert("maxNoteInterval", f.max_note_interval);
    fc.insert("loadBalance", f.load_balance);
    fc.insert("fsrsWeights", weights_text(&f.fsrs_weights));

    let mut o = Object::new();
    o.insert("journalsFolder", c.journals_folder.as_str());
    o.insert("journalFileFormat", c.journal_file_format.as_str());
    o.insert("newPagesFolder", c.new_pages_folder.as_str());
    o.insert("attachmentsFolder", c.attachments_folder.as_str());
    o.insert("templatesFolder", c.templates_folder.as_str());
    o.insert("journalTemplate", c.journal_template.as_str());
    o.insert("defaultReminderTime", clock_time(c.default_reminder_time));
    o.insert("weekStartsOn", i64::from(c.week_starts_on));
    o.insert("journalMode", note_mode_name(c.journal_mode));
    o.insert("pageMode", note_mode_name(c.page_mode));
    o.insert("weeklyFolder", c.weekly_folder.as_str());
    o.insert("weeklyFileFormat", c.weekly_file_format.as_str());
    o.insert("weeklyTemplate", c.weekly_template.as_str());
    o.insert("monthlyFolder", c.monthly_folder.as_str());
    o.insert("monthlyFileFormat", c.monthly_file_format.as_str());
    o.insert("monthlyTemplate", c.monthly_template.as_str());
    o.insert("flashcards", Value::Object(fc));
    o.insert("themePage", c.theme_page.as_str());
    o
}
