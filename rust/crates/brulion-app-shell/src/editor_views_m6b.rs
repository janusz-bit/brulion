//! Milestone 6B backend services:
//! - Interactive Markdown table mutations & RFC 4180 CSV export (`brulion-calc` + `brulion-app-editor::tableio`)
//! - Journal day context: On This Day / Year Ago, Day Plan timeline, Day Tasks, Missed Reminders
//! - All Pages rich metadata (word counts, link counts, orphan/encrypted flags)
//! - Hierarchical Tags bulk rename across vault & matching block previews
//! - Saved Searches persisted in `.brulion/saved_searches.json`

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, HashSet};

use brulion_app_editor::tableio::table_to_csv;
use brulion_app_ui::diff::{DEFAULT_MAX_COST, DiffKind, diff_sequences};
use brulion_calc::{
    CalcLocale, PageCalc, SortOrder, TableAlign, TableModel, TableSortOptions, TableSpan,
    evaluate_table, find_tables, parse_table, replace_table, sort_table_text,
};
use brulion_dates::{
    Date, DateSpec, clock_time, format_human, iso_date, occurrences_between, parse_iso_date,
    parse_recurrence,
};
use brulion_index::VaultIndex;
use brulion_markdown::{
    BlockKind, ParsedNote, Priority, Reminder, Task, TaskStatus, find_note_tags,
    is_encrypted_note_path, parse::block_at_line, parse_frontmatter, retarget_tags,
    tasks::tasks_ignored,
};
use brulion_qtjson::{Object as QtJsonObject, Value as QtJsonValue};
use brulion_reminders::scheduler::HISTORY_DAYS;
use brulion_util::paths;
use brulion_util::unicode::{nfc, to_lower};
use brulion_vault::{ChangeSource, Vault};
use jiff::ToSpan;
use jiff::civil::{DateTime, Time};

use crate::protocol::{
    JournalDayContextResult, JournalDayPlanItem, JournalDayTaskItem, JournalMissedReminderItem,
    JournalYearAgoItem, PageMetaEntry, PagesListMetaResult, RpcError, SavedSearchDto,
    SearchSaveParams, SearchSavedListResult, TableCells, TableExportCsvResult, TableOp,
    TagBlockPreviewDto, TagsBlocksResult, UiLanguage,
};
use crate::unwritten::read_utf8_for_edit;

const SAVED_SEARCHES_PATH: &str = ".brulion/saved_searches.json";
const JOURNAL_DISMISSED_MISSED_KEY: &str = "reminders/journalDismissedMissed";

fn format_dt_stamp(dt: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute()
    )
}

fn missed_cutoff_dt(now_local: DateTime) -> DateTime {
    now_local
        .checked_sub(HISTORY_DAYS.days())
        .unwrap_or(now_local)
}

fn load_dismissed_missed_ids(vault: &mut Vault, cutoff_stamp: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let QtJsonValue::Object(obj) = vault.store().get(JOURNAL_DISMISSED_MISSED_KEY) else {
        return out;
    };
    for (k, v) in obj.iter() {
        let ts = v.to_qstring();
        if !ts.is_empty() && ts.as_str() >= cutoff_stamp {
            out.insert(k.as_str().to_owned());
        }
    }
    out
}

/// Resolves the text and owning task of a reminder, matching `brulion-reminders::support::source_of`:
/// a bare child reminder bullet (`- ⏰ …`) inherits its enclosing list item's text and task status.
fn resolve_reminder_owner<'a>(note: &'a ParsedNote, rem: &Reminder) -> (String, Option<&'a Task>) {
    let block_idx = block_at_line(note, rem.line);
    let mut text = rem.text.clone();
    let mut task = block_idx.and_then(|i| note.blocks[i].task.as_deref());

    if let Some(mut b) = block_idx {
        while task.is_none() && text.trim().is_empty() && b < note.blocks.len() {
            let block = &note.blocks[b];
            let Some(parent_idx) = block.parent else {
                break;
            };
            if block.kind != BlockKind::ListItem || parent_idx >= b {
                break;
            }
            let parent = &note.blocks[parent_idx];
            if parent.kind != BlockKind::ListItem {
                break;
            }
            task = parent.task.as_deref();
            text = task
                .map(|t| t.text.clone())
                .unwrap_or_else(|| parent.text.to_string());
            b = parent_idx;
        }
    }
    if text.trim().is_empty()
        && let Some(t) = task
    {
        text = t.text.clone();
    }
    (text, task)
}

fn latest_missed_occurrence(
    rem: &Reminder,
    default_time: Time,
    cutoff_dt: DateTime,
    now_local: DateTime,
) -> Option<(DateTime, DateSpec)> {
    let eff_time = rem.at.time.unwrap_or(default_time);
    let make_dt = |d: Date| -> Option<DateTime> {
        DateTime::new(
            d.year(),
            d.month(),
            d.day(),
            eff_time.hour(),
            eff_time.minute(),
            0,
            0,
        )
        .ok()
    };

    if rem.recurrence.trim().is_empty() {
        let dt = make_dt(rem.at.date)?;
        if dt < now_local && dt >= cutoff_dt {
            return Some((dt, rem.at));
        }
        return None;
    }

    let rule = parse_recurrence(&rem.recurrence)?;
    let occs = occurrences_between(&rule, &rem.at, cutoff_dt.date(), now_local.date(), 64);
    let mut best: Option<(DateTime, DateSpec)> = None;
    for spec in occs {
        if let Some(dt) = make_dt(spec.date)
            && dt < now_local
            && dt >= cutoff_dt
            && best.is_none_or(|(prev_dt, _)| dt > prev_dt)
        {
            best = Some((dt, spec));
        }
    }
    best
}

/// Persistently dismisses one, several, or all currently missed reminders in the vault's local
/// device store so the Journal missed-reminders banner stays dismissed across navigation and
/// restarts while still allowing new snoozed or edited occurrences to surface.
pub fn dismiss_journal_missed_reminders(
    vault: &mut Vault,
    index: &VaultIndex,
    now_local: DateTime,
    language: UiLanguage,
    id: Option<&str>,
    ids: Option<&[String]>,
) -> usize {
    let cutoff_dt = missed_cutoff_dt(now_local);
    let cutoff_stamp = format_dt_stamp(cutoff_dt);
    let now_stamp = format_dt_stamp(now_local);

    let mut targets: Vec<String> = Vec::new();
    if let Some(single) = id.map(str::trim).filter(|s| !s.is_empty()) {
        targets.push(single.to_owned());
    }
    if let Some(list) = ids {
        for raw in list {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && !targets.iter().any(|x| x == trimmed) {
                targets.push(trimmed.to_owned());
            }
        }
    }
    if targets.is_empty() {
        let ctx =
            build_journal_day_context_with_options(vault, index, None, now_local, language, true);
        targets = ctx.missed_reminders.into_iter().map(|m| m.id).collect();
    }
    if targets.is_empty() {
        return 0;
    }

    let mut next_obj = QtJsonObject::new();
    if let QtJsonValue::Object(existing) = vault.store().get(JOURNAL_DISMISSED_MISSED_KEY) {
        for (k, v) in existing.iter() {
            let ts = v.to_qstring();
            if !ts.is_empty() && ts.as_str() >= cutoff_stamp.as_str() {
                next_obj.insert(k.clone(), ts.as_str());
            }
        }
    }
    let mut newly_dismissed = 0usize;
    for target in targets {
        if next_obj.get(&target).is_none() {
            newly_dismissed += 1;
        }
        next_obj.insert(target, now_stamp.as_str());
    }
    vault
        .store()
        .set(JOURNAL_DISMISSED_MISSED_KEY, QtJsonValue::Object(next_obj));
    // (Saved by the shell at the end of the request: `crate::device_store`.)
    newly_dismissed
}

/// A note's text after a [`TableOp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableEdit {
    pub content: String,
    /// See [`crate::protocol::TableMutateResult::draft_kept_beside`].
    pub draft_kept_beside: bool,
}

/// Applies a structured [`TableOp`] to the `table_index`-th GFM table in `content` and returns the
/// rewritten Markdown document using the default Polish locale.
#[cfg(test)]
pub fn mutate_markdown_table(
    content: &str,
    table_index: usize,
    op: &TableOp,
) -> Result<String, RpcError> {
    mutate_markdown_table_with_options(content, table_index, op, CalcLocale::Polish, None)
        .map(|edit| edit.content)
}

/// Pads every row, the header and the alignments of `model` to one width, which it returns.
fn square_table(model: &mut TableModel) -> usize {
    let cols = model
        .header
        .len()
        .max(model.aligns.len())
        .max(model.rows.iter().map(Vec::len).max().unwrap_or(0))
        .max(1);
    model.header.resize(cols, String::new());
    model.aligns.resize(cols, TableAlign::None);
    for r in &mut model.rows {
        r.resize(cols, String::new());
    }
    cols
}

fn same_cells(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.trim() == y.trim())
}

/// For each row of `base` the same row of `rows`, where there is one: rows with the same cells,
/// in the same order.
fn matching_rows(base: &[Vec<String>], rows: &[Vec<String>]) -> Vec<Option<usize>> {
    let mut ids: HashMap<Vec<&str>, i32> = HashMap::new();
    let mut numbered = Vec::with_capacity(2);
    for table in [base, rows] {
        let mut seq = Vec::with_capacity(table.len());
        for row in table {
            let next = i32::try_from(ids.len()).unwrap_or(i32::MAX);
            seq.push(
                *ids.entry(row.iter().map(|cell| cell.trim()).collect())
                    .or_insert(next),
            );
        }
        numbered.push(seq);
    }
    let mut out = vec![None; base.len()];
    for op in diff_sequences(&numbered[0], &numbered[1], DEFAULT_MAX_COST) {
        if op.kind == DiffKind::Equal
            && let Some(old) = op.old_index
        {
            out[old] = op.new_index;
        }
    }
    out
}

fn table_changed_error() -> RpcError {
    RpcError::new("conflict", "The table was changed meanwhile")
}

/// Which table of `content` is the one read as `base` (the `table_index`-th one at the time):
/// the one with the most lines in common, since a table may have been added or removed above it.
/// Two tables of a note often have the same heading and empty rows, so those prove nothing: a row
/// with text has to be there as it was. A table without one is only known when it is unchanged.
fn table_read_as(content: &str, table_index: usize, base: &TableCells) -> Option<usize> {
    let lines_in_common = |span: &TableSpan| -> usize {
        let Some(mut model) = content.get(span.from..span.to).and_then(parse_table) else {
            return 0;
        };
        square_table(&mut model);
        let same_heading = same_cells(&model.header, &base.headers);
        let rows = matching_rows(&base.rows, &model.rows);
        let common = rows.iter().flatten().count() + usize::from(same_heading);
        let has_text = |row: &[String]| row.iter().any(|cell| !cell.trim().is_empty());
        let known = if base.rows.iter().any(|row| has_text(row)) {
            rows.iter()
                .zip(&base.rows)
                .any(|(place, row)| place.is_some() && has_text(row))
        } else {
            same_heading && model.rows.len() == base.rows.len() && !rows.contains(&None)
        };
        if known { common } else { 0 }
    };
    find_tables(content)
        .iter()
        .map(lines_in_common)
        .enumerate()
        .filter(|(_, common)| *common > 0)
        .max_by_key(|(index, common)| (*common, *index == table_index))
        .map(|(index, _)| index)
}

/// `SetCell` with a `base`: writes `value` into the row it was typed in, wherever that row is by
/// now, and only while its cell still reads as it did. Otherwise the row as it was shown, with
/// what was typed in it, goes in right below the changed one (or where the missing one was), as
/// the editor does with a block that changed under the typing. Returns whether it did that.
fn set_cell_from_base(
    model: &mut TableModel,
    base: &TableCells,
    row: i32,
    col: usize,
    value: &str,
) -> Result<bool, RpcError> {
    if base.headers.len() != model.header.len() || col >= model.header.len() {
        return Err(table_changed_error());
    }
    let Ok(row) = usize::try_from(row) else {
        // A header has no row beside it to keep the other text in.
        let now = model.header[col].trim();
        if now != base.headers[col].trim() && now != value {
            return Err(table_changed_error());
        }
        value.clone_into(&mut model.header[col]);
        return Ok(false);
    };
    // Another heading: another column took its place, or it means something else now.
    if model.header[col].trim() != base.headers[col].trim() {
        return Err(table_changed_error());
    }
    let typed_in = base
        .rows
        .get(row)
        .filter(|cells| cells.len() == model.header.len())
        .ok_or_else(|| RpcError::invalid_params("The row is not in the table it was read from"))?;

    let places = matching_rows(&base.rows, &model.rows);
    let after_kept = places[..row]
        .iter()
        .rev()
        .find_map(|place| *place)
        .map_or(0, |place| place + 1);
    // The same cells in the same order, else a row moved past others: the only one left with
    // these cells.
    let moved = || {
        let mut left = (0..model.rows.len())
            .filter(|at| !places.contains(&Some(*at)))
            .filter(|&at| same_cells(&model.rows[at], typed_in));
        left.next().filter(|_| left.next().is_none())
    };
    let place = places[row].or_else(moved).or_else(|| {
        // The row itself was changed. It is among the new rows between its unchanged neighbours,
        // and is the one that kept the most of its other cells; a row that shares none, or two
        // that share as many, are not taken for it.
        let until = places[row + 1..]
            .iter()
            .find_map(|place| *place)
            .unwrap_or(model.rows.len());
        let kept = |cells: &[String]| {
            (0..cells.len())
                .filter(|&c| c != col && !cells[c].trim().is_empty())
                .filter(|&c| cells[c].trim() == typed_in[c].trim())
                .count()
        };
        let best = (after_kept..until).max_by_key(|&at| kept(&model.rows[at]))?;
        let most = kept(&model.rows[best]);
        let only = (after_kept..until)
            .filter(|&at| kept(&model.rows[at]) == most)
            .count()
            == 1;
        (most > 0 && only).then_some(best)
    });

    if let Some(at) = place {
        let now = model.rows[at][col].trim();
        if now == typed_in[col].trim() || now == value {
            value.clone_into(&mut model.rows[at][col]);
            return Ok(false);
        }
    }
    let mut own = typed_in.clone();
    value.clone_into(&mut own[col]);
    model
        .rows
        .insert(place.map_or(after_kept, |at| at + 1), own);
    Ok(true)
}

/// Applies a structured [`TableOp`] to the `table_index`-th GFM table in `content` using explicit
/// locale and current date for `SortByColumn` (delegated to [`brulion_calc::sort_table_text`]).
pub fn mutate_markdown_table_with_options(
    content: &str,
    table_index: usize,
    op: &TableOp,
    locale: CalcLocale,
    today: Option<Date>,
) -> Result<TableEdit, RpcError> {
    let table_index = match op {
        TableOp::SetCell {
            base: Some(base), ..
        } => table_read_as(content, table_index, base).ok_or_else(table_changed_error)?,
        _ => table_index,
    };
    let mut draft_kept_beside = false;
    let spans = find_tables(content);
    let span = spans
        .get(table_index)
        .ok_or_else(|| RpcError::not_found(format!("Table #{table_index} not found")))?;
    let raw = content
        .get(span.from..span.to)
        .ok_or_else(|| RpcError::internal("Invalid table byte range"))?;
    let mut model =
        parse_table(raw).ok_or_else(|| RpcError::invalid_params("Failed to parse table"))?;
    let mut cols = square_table(&mut model);

    match op {
        TableOp::SetCell {
            row,
            col,
            value,
            base: Some(base),
        } => {
            draft_kept_beside = set_cell_from_base(&mut model, base, *row, *col, value.trim())?;
        }
        TableOp::SetCell {
            row, col, value, ..
        } => {
            if *col >= cols {
                return Err(RpcError::invalid_params("Column index out of bounds"));
            }
            if *row < 0 {
                model.header[*col] = value.trim().to_owned();
            } else {
                let r_idx = *row as usize;
                while model.rows.len() <= r_idx {
                    model.rows.push(vec![String::new(); cols]);
                }
                model.rows[r_idx][*col] = value.trim().to_owned();
            }
        }
        TableOp::AddRow { at } => {
            let idx = at.unwrap_or(model.rows.len()).min(model.rows.len());
            model.rows.insert(idx, vec![String::new(); cols]);
        }
        TableOp::DeleteRow { row } => {
            if *row < model.rows.len() {
                model.rows.remove(*row);
            }
        }
        TableOp::MoveRow { from, to } => {
            if *from < model.rows.len() && *to < model.rows.len() && from != to {
                let moved = model.rows.remove(*from);
                model.rows.insert(*to, moved);
            }
        }
        TableOp::AddColumn { at, header } => {
            let idx = at.unwrap_or(cols).min(cols);
            let title = header
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("Column {}", cols + 1));
            model.header.insert(idx, title);
            model.aligns.insert(idx, TableAlign::None);
            for r in &mut model.rows {
                r.insert(idx, String::new());
            }
            cols += 1;
            let _ = cols;
        }
        TableOp::DeleteColumn { col } => {
            if cols > 1 && *col < cols {
                model.header.remove(*col);
                model.aligns.remove(*col);
                for r in &mut model.rows {
                    if *col < r.len() {
                        r.remove(*col);
                    }
                }
            }
        }
        TableOp::MoveColumn { from, to } => {
            if *from < cols && *to < cols && from != to {
                let h = model.header.remove(*from);
                model.header.insert(*to, h);
                let a = model.aligns.remove(*from);
                model.aligns.insert(*to, a);
                for r in &mut model.rows {
                    let cell = r.remove(*from);
                    r.insert(*to, cell);
                }
            }
        }
        TableOp::SetAlignment { col, align } => {
            if *col >= cols {
                return Err(RpcError::invalid_params("Column index out of bounds"));
            }
            model.aligns[*col] = match align.trim().to_ascii_lowercase().as_str() {
                "center" => TableAlign::Center,
                "right" => TableAlign::Right,
                "left" => TableAlign::Left,
                _ => TableAlign::None,
            };
        }
        TableOp::SortByColumn { col, ascending } => {
            if *col >= cols {
                return Err(RpcError::invalid_params("Column index out of bounds"));
            }
            let page_calc = PageCalc::new(content, locale);
            let scope = page_calc.scope_at(Some(span.start_line));
            let order = if *ascending {
                SortOrder::Ascending
            } else {
                SortOrder::Descending
            };
            let opts = TableSortOptions { locale, today };
            if let Some(sorted_raw) = sort_table_text(raw, *col, order, opts, &scope) {
                let mut out = String::with_capacity(content.len());
                out.push_str(&content[..span.from]);
                out.push_str(&sorted_raw);
                out.push_str(&content[span.to..]);
                return Ok(TableEdit {
                    content: out,
                    draft_kept_beside,
                });
            }
            return Ok(TableEdit {
                content: content.to_owned(),
                draft_kept_beside,
            });
        }
    }

    Ok(TableEdit {
        content: replace_table(content, span, &model),
        draft_kept_beside,
    })
}

/// Evaluates formulas and exports the `table_index`-th Markdown table in `content` as RFC 4180 CSV.
pub fn export_markdown_table_csv(
    content: &str,
    table_index: usize,
    locale: CalcLocale,
    separator: char,
) -> Result<TableExportCsvResult, RpcError> {
    let spans = find_tables(content);
    let span = spans
        .get(table_index)
        .ok_or_else(|| RpcError::not_found(format!("Table #{table_index} not found")))?;
    let raw = content
        .get(span.from..span.to)
        .ok_or_else(|| RpcError::internal("Invalid table byte range"))?;
    let model =
        parse_table(raw).ok_or_else(|| RpcError::invalid_params("Failed to parse table"))?;
    let page_calc = PageCalc::new(content, locale);
    let scope = page_calc.scope_at(Some(span.start_line));
    let eval = evaluate_table(&model, locale, &scope);
    let csv = table_to_csv(&model, &eval, separator);
    Ok(TableExportCsvResult {
        csv,
        rows: model.rows.len(),
        cols: model.header.len(),
    })
}

/// Builds the full Journal day context: On This Day / Year Ago notes, timed Day Plan items,
/// tasks due/scheduled on `date`, and past-due Missed Reminders.
#[cfg(test)]
pub fn build_journal_day_context(
    vault: &mut Vault,
    index: &VaultIndex,
    requested_date: Option<&str>,
    now_local: DateTime,
    language: UiLanguage,
) -> JournalDayContextResult {
    build_journal_day_context_with_options(vault, index, requested_date, now_local, language, true)
}

/// Builds the Journal day context with explicit control over whether missed reminders are collected
/// (disabled when the user turned off reminders or missed-reminder notifications in settings).
pub fn build_journal_day_context_with_options(
    vault: &mut Vault,
    index: &VaultIndex,
    requested_date: Option<&str>,
    now_local: DateTime,
    language: UiLanguage,
    include_missed: bool,
) -> JournalDayContextResult {
    let today = now_local.date();
    let target_date: Date = requested_date
        .and_then(|s| parse_iso_date(s.trim()))
        .unwrap_or(today);
    let target_iso = iso_date(target_date);
    let locale = language.to_dates_locale();
    let default_time = vault.config().default_reminder_time;
    let cutoff_dt = missed_cutoff_dt(now_local);
    let cutoff_stamp = format_dt_stamp(cutoff_dt);
    let dismissed_ids = if include_missed {
        load_dismissed_missed_ids(vault, &cutoff_stamp)
    } else {
        HashSet::new()
    };

    let mut year_ago = Vec::new();
    let mut day_plan = Vec::new();
    let mut day_tasks = Vec::new();
    let mut missed_entries: Vec<(DateTime, JournalMissedReminderItem)> = Vec::new();

    for path in index.paths().iter() {
        let path_str = path.as_ref();
        let Some(note) = index.note(path_str) else {
            continue;
        };
        let page_title = if note.title.is_empty() {
            paths::page_title(path_str).to_owned()
        } else {
            note.title.clone()
        };

        // 1. On This Day / Year Ago
        if let Some(jdate) = note.journal_date
            && jdate.month() == target_date.month()
            && jdate.day() == target_date.day()
            && jdate.year() < target_date.year()
        {
            let years_ago = i32::from(target_date.year()) - i32::from(jdate.year());
            let mut excerpt_parts = Vec::new();
            let mut block_count = 0usize;
            for blk in &note.blocks {
                if blk.kind == BlockKind::Frontmatter {
                    continue;
                }
                let text = blk.text.trim();
                if !text.is_empty() {
                    block_count += 1;
                    if excerpt_parts.len() < 3 {
                        excerpt_parts.push(text.to_owned());
                    }
                }
            }
            let excerpt = if excerpt_parts.is_empty() {
                vault
                    .read_text(path_str)
                    .unwrap_or_default()
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty() && !l.starts_with("---"))
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                excerpt_parts.join(" · ")
            };
            year_ago.push(JournalYearAgoItem {
                page_id: path_str.to_owned(),
                title: page_title.clone(),
                date: iso_date(jdate),
                years_ago,
                excerpt: excerpt.chars().take(240).collect(),
                block_count,
            });
        }

        // 2. Day Tasks + timed task items for Day Plan
        if !tasks_ignored(note) {
            for (t_idx, task) in note.tasks.iter().enumerate() {
                let done = matches!(task.status, TaskStatus::Done | TaskStatus::Cancelled);
                let due_matches = task.due.is_some_and(|d| d.date == target_date);
                let sched_matches = task.scheduled.is_some_and(|d| d.date == target_date);
                let start_matches = task.start.is_some_and(|d| d.date == target_date);
                let overdue_for_today =
                    target_date == today && !done && task.due.is_some_and(|d| d.date < today);

                if due_matches || sched_matches || start_matches || overdue_for_today {
                    let priority = match task.priority {
                        Priority::Highest | Priority::High => Some("a".to_owned()),
                        Priority::Medium => Some("b".to_owned()),
                        Priority::Low | Priority::Lowest => Some("c".to_owned()),
                        Priority::None => None,
                    };
                    let due = task.due.map(|d| format_human(&d, locale, Some(today)));
                    day_tasks.push(JournalDayTaskItem {
                        id: format!("{path_str}#L{}", task.line),
                        text: task.text.clone(),
                        done,
                        overdue: !done && task.due.is_some_and(|d| d.date < today),
                        priority,
                        due,
                        reminder: None,
                        page_id: path_str.to_owned(),
                        page_title: page_title.clone(),
                    });
                }

                let timed_spec = [task.scheduled, task.due, task.start]
                    .into_iter()
                    .flatten()
                    .find(|s| s.date == target_date && s.time.is_some());
                if let Some(spec) = timed_spec
                    && let Some(tm) = spec.time
                {
                    day_plan.push(JournalDayPlanItem {
                        id: format!("plan-task:{path_str}:L{}:{t_idx}", task.line),
                        time: clock_time(tm),
                        title: task.text.clone(),
                        kind: "task".to_owned(),
                        page_id: path_str.to_owned(),
                        page_title: page_title.clone(),
                        done,
                        alarm: false,
                    });
                }
            }
        }

        // 3. Reminders -> Day Plan & Missed Reminders
        for (r_idx, rem) in note.reminders.iter().enumerate() {
            let (owner_text, owner_task) = resolve_reminder_owner(note, rem);
            let block_done = owner_task
                .is_some_and(|t| matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled));
            let display_text = if owner_text.trim().is_empty() {
                page_title.clone()
            } else {
                owner_text
            };
            let eff_time = rem.at.time.unwrap_or(default_time);

            let occurs_on_target = if rem.at.date == target_date {
                true
            } else if !rem.recurrence.trim().is_empty()
                && let Some(rule) = parse_recurrence(&rem.recurrence)
            {
                !occurrences_between(&rule, &rem.at, target_date, target_date, 1).is_empty()
            } else {
                false
            };

            if occurs_on_target {
                day_plan.push(JournalDayPlanItem {
                    id: format!("plan-rem:{path_str}:L{}:{r_idx}", rem.line),
                    time: clock_time(eff_time),
                    title: display_text.clone(),
                    kind: "reminder".to_owned(),
                    page_id: path_str.to_owned(),
                    page_title: page_title.clone(),
                    done: block_done,
                    alarm: rem.alarm,
                });
            }

            if include_missed
                && !block_done
                && let Some((occ_dt, occ_spec)) =
                    latest_missed_occurrence(rem, default_time, cutoff_dt, now_local)
            {
                let id = format!(
                    "missed:{path_str}:L{}:{}",
                    rem.line,
                    format_dt_stamp(occ_dt)
                );
                if !dismissed_ids.contains(&id) {
                    let task_id = owner_task.map(|t| format!("{path_str}#L{}", t.line));
                    missed_entries.push((
                        occ_dt,
                        JournalMissedReminderItem {
                            id,
                            text: display_text,
                            when: format_human(&occ_spec, locale, Some(today)),
                            alarm: rem.alarm,
                            page_id: path_str.to_owned(),
                            page_title: page_title.clone(),
                            line: Some(rem.line),
                            task_id,
                        },
                    ));
                }
            }
        }
    }

    year_ago.sort_by(|a, b| b.date.cmp(&a.date));
    day_plan.sort_by(|a, b| a.time.cmp(&b.time).then_with(|| a.title.cmp(&b.title)));
    day_tasks.sort_by(|a, b| {
        a.done
            .cmp(&b.done)
            .then_with(|| b.overdue.cmp(&a.overdue))
            .then_with(|| a.text.cmp(&b.text))
    });
    missed_entries.sort_by(|(dt_a, a), (dt_b, b)| {
        b.alarm
            .cmp(&a.alarm)
            .then_with(|| dt_a.cmp(dt_b))
            .then_with(|| a.text.cmp(&b.text))
    });
    let missed_reminders: Vec<JournalMissedReminderItem> =
        missed_entries.into_iter().map(|(_, item)| item).collect();

    JournalDayContextResult {
        date: target_iso,
        year_ago,
        day_plan,
        day_tasks,
        missed_reminders,
    }
}

/// Computes rich per-page metadata for `AllPagesView` (sorting by name/modified/links/words,
/// filtering orphans & encrypted notes, and bulk actions).
pub fn build_pages_list_meta(
    vault: &mut Vault,
    index: &VaultIndex,
    favorites: &HashSet<String>,
    query: Option<&str>,
) -> PagesListMetaResult {
    let q = query.unwrap_or("").trim().to_lowercase();
    let mtime_map: HashMap<String, i64> = vault
        .files()
        .into_iter()
        .map(|f| (paths::normalize(&f.path), f.mtime))
        .collect();
    let mut seen = HashSet::new();
    let mut pages = Vec::new();

    for path in index.paths().iter() {
        let path_str = path.as_ref();
        seen.insert(path_str.to_owned());
        let Some(note) = index.note(path_str) else {
            continue;
        };
        let title = if note.title.is_empty() {
            paths::page_title(path_str).to_owned()
        } else {
            note.title.clone()
        };
        if !q.is_empty()
            && !title.to_lowercase().contains(&q)
            && !path_str.to_lowercase().contains(&q)
            && !note.tags.iter().any(|t| t.to_lowercase().contains(&q))
        {
            continue;
        }

        let folder_name = match path_str.rsplit_once('/') {
            Some((dir, _)) => dir.to_owned(),
            None => String::new(),
        };
        let folder_id = if folder_name.is_empty() {
            "root".to_owned()
        } else {
            folder_name.clone()
        };

        let content = vault.read_text(path_str).unwrap_or_default();
        let word_count = content.split_whitespace().count();
        let backlink_count = index.backlinks(path_str).len();
        let outgoing_link_count = index.outgoing_links(path_str).len();
        let is_orphan = backlink_count == 0 && outgoing_link_count == 0;
        let encrypted = is_encrypted_note_path(path_str);
        let open_tasks = if tasks_ignored(note) {
            0
        } else {
            note.tasks
                .iter()
                .filter(|t| !matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled))
                .count()
        };

        let updated_ms = mtime_map.get(path_str).copied().unwrap_or(0);
        let updated_at = if updated_ms > 0 {
            let secs = updated_ms / 1000;
            jiff::Timestamp::from_second(secs)
                .map(|ts| ts.strftime("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_else(|_| "—".to_owned())
        } else {
            "—".to_owned()
        };

        pages.push(PageMetaEntry {
            id: path_str.to_owned(),
            title,
            folder_id,
            folder_name,
            updated_at,
            updated_ms,
            word_count,
            backlink_count,
            outgoing_link_count,
            is_orphan,
            encrypted,
            favorite: favorites.contains(path_str),
            tags: note.tags.clone(),
            open_tasks,
        });
    }

    // Include locked encrypted notes (which are not in VaultIndex until unlocked)
    for (norm_path, mtime) in mtime_map {
        if seen.contains(&norm_path) || !is_encrypted_note_path(&norm_path) {
            continue;
        }
        let title = crate::security::note_display_title(&norm_path);
        if !q.is_empty()
            && !title.to_lowercase().contains(&q)
            && !norm_path.to_lowercase().contains(&q)
        {
            continue;
        }
        let folder_name = match norm_path.rsplit_once('/') {
            Some((dir, _)) => dir.to_owned(),
            None => String::new(),
        };
        let folder_id = if folder_name.is_empty() {
            "root".to_owned()
        } else {
            folder_name.clone()
        };
        let updated_at = if mtime > 0 {
            jiff::Timestamp::from_second(mtime / 1000)
                .map(|ts| ts.strftime("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_else(|_| "—".to_owned())
        } else {
            "—".to_owned()
        };
        pages.push(PageMetaEntry {
            id: norm_path.clone(),
            title,
            folder_id,
            folder_name,
            updated_at,
            updated_ms: mtime,
            word_count: 0,
            backlink_count: 0,
            outgoing_link_count: 0,
            is_orphan: true,
            encrypted: true,
            favorite: favorites.contains(&norm_path),
            tags: Vec::new(),
            open_tasks: 0,
        });
    }

    pages.sort_by_key(|a| a.title.to_lowercase());
    PagesListMetaResult { pages }
}

/// Renames `#old_tag` (and nested `#old_tag/...` children) across all vault Markdown notes while
/// skipping fenced code blocks and inline backtick spans.
pub fn rename_vault_tag(
    vault: &mut Vault,
    index: &mut VaultIndex,
    raw_old: &str,
    raw_new: &str,
) -> Result<(usize, usize), RpcError> {
    let old_tag = raw_old.trim().trim_start_matches('#').trim();
    let new_tag = raw_new.trim().trim_start_matches('#').trim();
    if old_tag.is_empty() || new_tag.is_empty() {
        return Err(RpcError::invalid_params(
            "Both oldTag and newTag must be non-empty",
        ));
    }
    if old_tag == new_tag {
        return Ok((0, 0));
    }

    let paths: Vec<String> = index
        .paths()
        .iter()
        .map(|p| p.as_ref().to_owned())
        .collect();
    let mut updated_pages = 0usize;
    let mut total_replacements = 0usize;

    for path_str in paths {
        if is_encrypted_note_path(&path_str) {
            continue;
        }
        // A note that is not UTF-8 (or cannot be read) keeps its tag rather than its letters:
        // the lossy text would be written back with U+FFFD in their place.
        let Ok(Some(content)) = read_utf8_for_edit(vault, &path_str) else {
            continue;
        };
        let (rewritten, count) = replace_tag_in_markdown(&content, old_tag, new_tag);
        if count > 0 && rewritten != content {
            if !vault.write_text(&path_str, &rewritten, ChangeSource::User) {
                return Err(RpcError::io(format!(
                    "Failed to write {path_str}: {}",
                    vault.error_string()
                )));
            }
            index.update(&path_str, &rewritten);
            updated_pages += 1;
            total_replacements += count;
        }
    }

    Ok((updated_pages, total_replacements))
}

fn tag_lookup_key(raw: &str) -> String {
    to_lower(nfc(raw).replace('\\', "/").trim())
        .trim_end_matches('/')
        .to_owned()
}

fn remap_hierarchical_tag(written: &str, old_tag: &str, new_tag: &str) -> Option<String> {
    let old_key = tag_lookup_key(old_tag);
    if old_key.is_empty() {
        return None;
    }
    let old_prefix = format!("{old_key}/");
    let written_trimmed = written.trim().trim_start_matches('#').trim_end_matches('/');
    let written_key = tag_lookup_key(written_trimmed);
    if written_key == old_key {
        return Some(new_tag.to_owned());
    }
    if written_key.starts_with(&old_prefix) {
        let old_segments = old_tag
            .trim()
            .trim_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .count();
        let rest: Vec<&str> = written_trimmed.split('/').skip(old_segments).collect();
        if rest.is_empty() {
            return Some(new_tag.to_owned());
        }
        return Some(format!(
            "{}/{}",
            new_tag.trim_end_matches('/'),
            rest.join("/")
        ));
    }
    None
}

fn replace_tag_in_markdown(content: &str, old_tag: &str, new_tag: &str) -> (String, usize) {
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    let mut replacements = 0usize;

    let note_tags = find_note_tags(content);
    for tag in &note_tags {
        if let Some(target) = remap_hierarchical_tag(&tag.name, old_tag, new_tag) {
            let k = tag_lookup_key(&tag.name);
            names.insert(k, target);
            replacements += 1;
        }
    }

    // Also inspect parsed YAML frontmatter `tags`/`tag` items in case any unplaced item matches.
    let fm = parse_frontmatter(content);
    for key in ["tags", "tag"] {
        if let Some(val) = fm.data.get(key) {
            for item in brulion_markdown::names_from(val, true) {
                if let Some(target) = remap_hierarchical_tag(&item, old_tag, new_tag) {
                    let k = tag_lookup_key(&item);
                    let already_placed = note_tags.iter().any(|t| {
                        t.form == brulion_markdown::TagForm::Frontmatter
                            && tag_lookup_key(&t.name) == k
                    });
                    if !already_placed {
                        replacements += 1;
                    }
                    names.insert(k, target);
                }
            }
        }
    }

    if names.is_empty() {
        return (content.to_owned(), 0);
    }

    let rewritten = retarget_tags(content, &names);
    if rewritten == content {
        return (content.to_owned(), 0);
    }
    (rewritten, replacements.max(1))
}

/// Returns matching blocks across the vault containing `#tag` (or a nested child `#tag/...`),
/// paginated by `offset` and `limit`, alongside the total count of matching blocks.
pub fn list_tag_blocks(
    index: &VaultIndex,
    raw_tag: &str,
    limit: usize,
    offset: usize,
) -> TagsBlocksResult {
    let wanted = raw_tag.trim().trim_start_matches('#').to_lowercase();
    let wanted_prefix = format!("{wanted}/");
    let max_items = limit.clamp(1, 200);
    let mut items = Vec::new();
    let mut total = 0usize;

    if wanted.is_empty() {
        return TagsBlocksResult { items, total: 0 };
    }

    for path in index.paths().iter() {
        let path_str = path.as_ref();
        let Some(note) = index.note(path_str) else {
            continue;
        };
        let page_title = if note.title.is_empty() {
            paths::page_title(path_str).to_owned()
        } else {
            note.title.clone()
        };
        for (b_idx, block) in note.blocks.iter().enumerate() {
            if block.kind == BlockKind::Frontmatter {
                continue;
            }
            let matches_tag = block
                .tags
                .iter()
                .any(|t| t == &wanted || t.starts_with(&wanted_prefix));
            if !matches_tag {
                continue;
            }
            if total >= offset && items.len() < max_items {
                items.push(TagBlockPreviewDto {
                    page_id: path_str.to_owned(),
                    page_title: page_title.clone(),
                    block_id: if block.id.is_empty() {
                        format!("line-{}-{b_idx}", block.line)
                    } else {
                        block.id.clone()
                    },
                    line: block.line,
                    text: block.text.trim().chars().take(200).collect(),
                    tags: block.tags.clone(),
                });
            }
            total += 1;
        }
    }

    TagsBlocksResult { items, total }
}

/// Loads persisted saved searches from `.brulion/saved_searches.json`.
pub fn load_saved_searches(vault: &mut Vault) -> SearchSavedListResult {
    let items: Vec<SavedSearchDto> = vault
        .read_text(SAVED_SEARCHES_PATH)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    SearchSavedListResult { items }
}

/// Saves or updates a named search query in `.brulion/saved_searches.json`.
pub fn save_saved_search(
    vault: &mut Vault,
    params: &SearchSaveParams,
    created_at: &str,
) -> Result<SearchSavedListResult, RpcError> {
    let name = params.name.trim();
    let query = params.query.trim();
    if name.is_empty() || query.is_empty() {
        return Err(RpcError::invalid_params(
            "Both name and query must be non-empty",
        ));
    }
    let mut list = load_saved_searches(vault).items;
    let id = format!(
        "ss-{}",
        name.to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .trim_matches('-')
    );
    let entry = SavedSearchDto {
        id: if id == "ss-" {
            format!("ss-{}", list.len() + 1)
        } else {
            id
        },
        name: name.to_owned(),
        query: query.to_owned(),
        semantic: params.semantic,
        created_at: created_at.to_owned(),
    };
    if let Some(existing) = list.iter_mut().find(|item| item.id == entry.id) {
        *existing = entry;
    } else {
        list.insert(0, entry);
    }
    persist_saved_searches(vault, &list)?;
    Ok(SearchSavedListResult { items: list })
}

/// Removes a saved search by ID from `.brulion/saved_searches.json`.
pub fn delete_saved_search(vault: &mut Vault, id: &str) -> Result<SearchSavedListResult, RpcError> {
    let mut list = load_saved_searches(vault).items;
    list.retain(|item| item.id != id);
    persist_saved_searches(vault, &list)?;
    Ok(SearchSavedListResult { items: list })
}

fn persist_saved_searches(vault: &mut Vault, list: &[SavedSearchDto]) -> Result<(), RpcError> {
    let json = serde_json::to_string_pretty(list)
        .map_err(|e| RpcError::internal(format!("Failed to serialize saved searches: {e}")))?;
    if !vault.write_text(SAVED_SEARCHES_PATH, &json, ChangeSource::User) {
        return Err(RpcError::io(format!(
            "Failed to save searches: {}",
            vault.error_string()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use brulion_vault::{MemFs, SystemClock, Vault, VaultFs};

    #[test]
    fn table_mutation_sorting_alignment_and_csv_export_work() {
        let md = "# Budget\n\n| Item | Cost |\n| --- | --- |\n| Coffee | 12 |\n| Tea | 5 |\n| Total | =SUM(B1:B2) |\n";

        let aligned = mutate_markdown_table(
            md,
            0,
            &TableOp::SetAlignment {
                col: 1,
                align: "right".to_owned(),
            },
        )
        .expect("align");
        assert!(aligned.contains("--:"));

        let edited = mutate_markdown_table(
            &aligned,
            0,
            &TableOp::SetCell {
                row: 0,
                col: 1,
                value: "15".to_owned(),
                base: None,
            },
        )
        .expect("set cell");
        assert!(edited.contains("15"));

        let csv = export_markdown_table_csv(&edited, 0, UiLanguage::En.to_dates_locale(), ',')
            .expect("csv");
        assert_eq!(csv.rows, 3);
        assert_eq!(csv.cols, 2);
        assert!(csv.csv.contains("Item,Cost"));
        assert!(csv.csv.contains("Total,20"));
    }

    fn cells(rows: &[&[&str]]) -> TableCells {
        let row = |cells: &[&str]| cells.iter().map(|c| (*c).to_owned()).collect();
        TableCells {
            headers: row(rows[0]),
            rows: rows[1..].iter().map(|r| row(r)).collect(),
        }
    }

    /// A table as text, aligned as `replace_table` writes it once anything is written.
    fn table_md(rows: &[&[&str]]) -> String {
        let table = cells(rows);
        let mut out = format!("| {} |\n", table.headers.join(" | "));
        out.push_str(&"| --- ".repeat(table.headers.len()));
        out.push_str("|\n");
        for row in &table.rows {
            out.push_str(&format!("| {} |\n", row.join(" | ")));
        }
        out
    }

    fn tables_of(content: &str) -> Vec<TableCells> {
        find_tables(content)
            .iter()
            .map(|span| {
                let mut model = parse_table(&content[span.from..span.to]).expect("table");
                square_table(&mut model);
                TableCells {
                    headers: model.header,
                    rows: model.rows,
                }
            })
            .collect()
    }

    /// Types `value` into `row`, `col` of the table shown as `shown`, over a note that holds
    /// `now` by then. Returns the note's table and whether the text went into its own row.
    fn type_over(
        shown: &[&[&str]],
        now: &[&[&str]],
        (row, col): (i32, usize),
        value: &str,
    ) -> (TableCells, bool) {
        let content = format!("# Żółty budżet\n\n{}\nkoniec\n", table_md(now));
        let edit = type_into(&content, 0, cells(shown), (row, col), value).expect("set cell");
        assert!(edit.content.starts_with("# Żółty budżet\n\n"));
        assert!(edit.content.ends_with("\nkoniec\n"));
        let mut tables = tables_of(&edit.content);
        assert_eq!(tables.len(), 1);
        (tables.remove(0), edit.draft_kept_beside)
    }

    fn type_into(
        content: &str,
        table_index: usize,
        base: TableCells,
        (row, col): (i32, usize),
        value: &str,
    ) -> Result<TableEdit, RpcError> {
        let op = TableOp::SetCell {
            row,
            col,
            value: value.to_owned(),
            base: Some(base),
        };
        mutate_markdown_table_with_options(content, table_index, &op, CalcLocale::Polish, None)
    }

    const SHOWN: &[&[&str]] = &[
        &["Rzecz", "Ile"],
        &["Kawa", "12"],
        &["Żółty ser", "5"],
        &["", ""],
    ];

    #[test]
    fn a_cell_follows_its_row_when_rows_above_it_were_added_removed_or_moved() {
        let ok = |now: &[&[&str]], after: &[&[&str]]| {
            assert_eq!(
                type_over(SHOWN, now, (1, 1), "7"),
                (cells(after), false),
                "{now:?}"
            );
        };
        // Nothing changed; a row above added (its cells empty, too), removed; the rows swapped.
        ok(
            SHOWN,
            &[
                &["Rzecz", "Ile"],
                &["Kawa", "12"],
                &["Żółty ser", "7"],
                &["", ""],
            ],
        );
        ok(
            &[
                &["Rzecz", "Ile"],
                &["Źdźbło", "5"],
                &["Kawa", "12"],
                &["Żółty ser", "5"],
            ],
            &[
                &["Rzecz", "Ile"],
                &["Źdźbło", "5"],
                &["Kawa", "12"],
                &["Żółty ser", "7"],
            ],
        );
        ok(
            &[&["Rzecz", "Ile"], &["Żółty ser", "5"], &["", ""]],
            &[&["Rzecz", "Ile"], &["Żółty ser", "7"], &["", ""]],
        );
        ok(
            &[&["Rzecz", "Ile"], &["Żółty ser", "5"], &["Kawa", "12"]],
            &[&["Rzecz", "Ile"], &["Żółty ser", "7"], &["Kawa", "12"]],
        );
    }

    #[test]
    fn an_empty_cell_is_not_taken_for_the_empty_cell_of_another_row() {
        // Typed into the empty row at the end; another program added a row above with the same
        // empty cell in it. The place alone would be that row.
        let now: &[&[&str]] = &[
            &["Rzecz", "Ile"],
            &["Kawa", "12"],
            &["Żółty ser", "5"],
            &["Masło", ""],
            &["", ""],
        ];
        let (table, beside) = type_over(SHOWN, now, (2, 1), "3");
        assert!(!beside);
        assert_eq!(table.rows[2], ["Masło", ""]);
        assert_eq!(table.rows[3], ["", "3"]);

        // The row typed in was replaced by another one: nothing there is it.
        let shown: &[&[&str]] = &[&["Rzecz", "Ile"], &["Kawa", ""], &["Ser", "5"]];
        let now: &[&[&str]] = &[&["Rzecz", "Ile"], &["Masło", ""], &["Ser", "5"]];
        let (table, beside) = type_over(shown, now, (0, 1), "3");
        assert!(beside);
        assert_eq!(table.rows, [["Kawa", "3"], ["Masło", ""], ["Ser", "5"]]);
    }

    #[test]
    fn a_cell_whose_row_changed_elsewhere_is_written_and_a_changed_cell_is_kept_beside() {
        let ser: &[&str] = &["Ser", "5", "Łódź"];
        let shown: &[&[&str]] = &[&["Rzecz", "Ile", "Gdzie"], &["Kawa", "12", "Łódź"], ser];
        // Another cell of the row.
        let now: &[&[&str]] = &[&["Rzecz", "Ile", "Gdzie"], &["Kawa", "12", "Gdańsk"], ser];
        assert_eq!(
            type_over(shown, now, (0, 1), "15"),
            (cells(&[now[0], &["Kawa", "15", "Gdańsk"], ser]), false)
        );
        // The very cell: both stay.
        let now: &[&[&str]] = &[&["Rzecz", "Ile", "Gdzie"], &["Kawa", "20", "Łódź"], ser];
        assert_eq!(
            type_over(shown, now, (0, 1), "15"),
            (cells(&[now[0], now[1], &["Kawa", "15", "Łódź"], ser]), true)
        );
        // The very cell, to what was typed: nothing to keep.
        assert_eq!(type_over(shown, now, (0, 1), " 20 "), (cells(now), false));
    }

    #[test]
    fn a_removed_row_comes_back_with_what_was_typed_in_it() {
        let now: &[&[&str]] = &[&["Rzecz", "Ile"], &["Kawa", "12"], &["", ""]];
        assert_eq!(
            type_over(SHOWN, now, (1, 1), "7"),
            (cells(&[now[0], now[1], &["Żółty ser", "7"], now[2]]), true)
        );
    }

    #[test]
    fn a_cell_stays_in_its_table_when_another_one_came_above_it() {
        let other: &[&[&str]] = &[&["Rzecz", "Ile"], &["Kawa", "1"], &["", ""]];
        let content = format!("{}\n{}", table_md(other), table_md(SHOWN));
        let edit = type_into(&content, 0, cells(SHOWN), (0, 1), "13").expect("set cell");
        let tables = tables_of(&edit.content);
        assert_eq!(tables[0], cells(other));
        assert_eq!(tables[1].rows[0], ["Kawa", "13"]);
        assert!(!edit.draft_kept_beside);

        // Two tables that read the same: the one it was typed in.
        let content = format!("{}\n{}", table_md(SHOWN), table_md(SHOWN));
        let edit = type_into(&content, 1, cells(SHOWN), (0, 1), "13").expect("set cell");
        assert_eq!(tables_of(&edit.content)[0], cells(SHOWN));
        assert_eq!(tables_of(&edit.content)[1].rows[0], ["Kawa", "13"]);
    }

    #[test]
    fn a_cell_never_goes_into_another_table_with_the_same_heading() {
        let other = table_md(&[&["Rzecz", "Ile"], &["Herbata", "3"], &["", ""]]);
        // The table typed in: gone, with a column more, with no row as it was.
        let gone = other.clone();
        let wider = table_md(&[&["Rzecz", "Sklep", "Ile"], &["Kawa", "", "12"]]);
        let changed = table_md(&[&["Rzecz", "Ile"], &["Kawa", "20"]]);
        let shown = &[&["Rzecz", "Ile"][..], &["Kawa", "12"], &["", ""]];
        let blank = &[&["Rzecz", "Ile"][..], &["", ""]];
        for content in [
            gone.clone(),
            format!("{wider}\n{other}"),
            format!("{changed}\n{other}"),
        ] {
            for (base, row) in [(shown, 0), (shown, 1), (shown, -1)] {
                let err =
                    type_into(&content, 0, cells(base), (row, 1), "15").expect_err("conflict");
                assert_eq!(err.code, "conflict", "{row}: {content}");
            }
        }
        // Nothing in it yet, so nothing to know it by once the note's tables changed.
        let err = type_into(&gone, 0, cells(blank), (0, 1), "15").expect_err("conflict");
        assert_eq!(err.code, "conflict");
        let edit = type_into(&table_md(blank), 0, cells(blank), (0, 1), "15").expect("unchanged");
        assert_eq!(tables_of(&edit.content)[0].rows, [["", "15"]]);
    }

    #[test]
    fn a_table_that_is_gone_or_has_other_columns_is_a_conflict() {
        let conflict = |content: &str| {
            let err = type_into(content, 0, cells(SHOWN), (0, 1), "13").expect_err("conflict");
            assert_eq!(err.code, "conflict", "{content}");
        };
        conflict("# Bez tabeli\n");
        conflict(&table_md(&[&["Inna"], &["tabela"]]));
        conflict(&table_md(&[
            &["Rzecz", "Gdzie", "Ile"],
            &["Kawa", "Łódź", "12"],
        ]));
        // The column typed in has another heading.
        conflict(&table_md(&[
            &["Rzecz", "Uwagi"],
            &["Kawa", "12"],
            &["Żółty ser", "5"],
        ]));
        // A header has no row beside it.
        let shown = cells(SHOWN);
        let now = table_md(&[&["Rzecz", "Sztuk"], &["Kawa", "12"]]);
        let err = type_into(&now, 0, shown.clone(), (-1, 1), "Liczba").expect_err("conflict");
        assert_eq!(err.code, "conflict");
        let edit = type_into(&table_md(SHOWN), 0, shown, (-1, 1), "Liczba").expect("header");
        assert_eq!(tables_of(&edit.content)[0].headers, ["Rzecz", "Liczba"]);
    }

    #[test]
    fn journal_day_context_tag_rename_and_saved_searches_work() {
        let fs = Arc::new(MemFs::new());
        assert!(fs.create_dir_all("/vault"));
        let mut vault = Vault::new("/vault", "", fs, Arc::new(SystemClock));
        vault.open().expect("open vault");

        let y2025 = "- Shipped alpha #work/rust\n- `keep #work/rust in code`\n";
        let y2026 = "- [ ] Demo review 📅 2026-12-09 ⏰ 2026-12-09 08:30 #work/rust\n";
        assert!(vault.write_text("journals/2025-12-09.md", y2025, ChangeSource::User));
        assert!(vault.write_text("journals/2026-12-09.md", y2026, ChangeSource::User));

        let mut index = VaultIndex::new(brulion_notebook::dialect_config(vault.config()));
        index.update("journals/2025-12-09.md", y2025);
        index.update("journals/2026-12-09.md", y2026);

        let now = DateTime::new(2026, 12, 9, 12, 0, 0, 0).expect("dt");
        let ctx =
            build_journal_day_context(&mut vault, &index, Some("2026-12-09"), now, UiLanguage::En);
        assert_eq!(ctx.year_ago.len(), 1);
        assert_eq!(ctx.year_ago[0].years_ago, 1);
        assert_eq!(ctx.day_tasks.len(), 1);
        assert_eq!(ctx.day_plan.len(), 1);
        assert_eq!(ctx.missed_reminders.len(), 1);

        let tag_blocks = list_tag_blocks(&index, "work", 20, 0);
        assert_eq!(tag_blocks.items.len(), 2);
        assert_eq!(tag_blocks.total, 2);

        let (updated, reps) =
            rename_vault_tag(&mut vault, &mut index, "work", "eng").expect("rename");
        assert_eq!(updated, 2);
        assert_eq!(reps, 2);
        let rewritten = vault.read_text("journals/2025-12-09.md").unwrap();
        assert!(rewritten.contains("#eng/rust"));
        assert!(rewritten.contains("`keep #work/rust in code`"));

        let saved = save_saved_search(
            &mut vault,
            &SearchSaveParams {
                name: "Rust tasks".to_owned(),
                query: "tag:eng/rust".to_owned(),
                semantic: false,
            },
            "2026-12-09",
        )
        .expect("save search");
        assert_eq!(saved.items.len(), 1);
        let loaded = load_saved_searches(&mut vault);
        assert_eq!(loaded.items[0].query, "tag:eng/rust");
        let after_del = delete_saved_search(&mut vault, &saved.items[0].id).expect("delete");
        assert!(after_del.items.is_empty());
    }

    #[test]
    fn list_tag_blocks_paginates_and_reports_total_past_limit() {
        let fs = Arc::new(MemFs::new());
        assert!(fs.create_dir_all("/vault"));
        let mut vault = Vault::new("/vault", "", fs, Arc::new(SystemClock));
        vault.open().expect("open vault");

        let mut note_body = String::from("# Źródła\n");
        for i in 1..=210 {
            note_body.push_str(&format!("- Wpis {i} o żółwiu na łące #żółw\n"));
        }
        assert!(vault.write_text("Źródła.md", &note_body, ChangeSource::User));

        let mut index = VaultIndex::new(brulion_notebook::dialect_config(vault.config()));
        index.update("Źródła.md", &note_body);

        let mut seen = Vec::new();
        let mut offset = 0;
        loop {
            let page = list_tag_blocks(&index, "żółw", 60, offset);
            assert_eq!(page.total, 210);
            if page.items.is_empty() {
                break;
            }
            offset += page.items.len();
            seen.extend(page.items.into_iter().map(|b| b.text));
            if offset >= page.total {
                break;
            }
        }

        assert_eq!(seen.len(), 210);
        assert!(seen[0].contains("Wpis 1 "));
        assert!(seen[209].contains("Wpis 210 "));

        let past_end = list_tag_blocks(&index, "żółw", 60, 210);
        assert_eq!(past_end.total, 210);
        assert!(past_end.items.is_empty());
    }
}
