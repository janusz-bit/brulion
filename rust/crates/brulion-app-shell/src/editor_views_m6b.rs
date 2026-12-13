//! Milestone 6B backend services:
//! - Interactive Markdown table mutations & RFC 4180 CSV export (`brulion-calc` + `brulion-app-editor::tableio`)
//! - Journal day context: On This Day / Year Ago, Day Plan timeline, Day Tasks, Missed Reminders
//! - All Pages rich metadata (word counts, link counts, orphan/encrypted flags)
//! - Hierarchical Tags bulk rename across vault & matching block previews
//! - Saved Searches persisted in `.brulion/saved_searches.json`

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};

use brulion_app_editor::tableio::table_to_csv;
use brulion_calc::{
    CalcLocale, PageCalc, SortOrder, TableAlign, TableSortOptions, evaluate_table, find_tables,
    parse_table, replace_table, sort_table_text,
};
use brulion_dates::{Date, clock_time, format_human, iso_date, parse_iso_date};
use brulion_index::VaultIndex;
use brulion_markdown::{
    BlockKind, Priority, TaskStatus, find_note_tags, is_encrypted_note_path, parse_frontmatter,
    retarget_tags, tasks::tasks_ignored,
};
use brulion_util::paths;
use brulion_util::unicode::{nfc, to_lower};
use brulion_vault::{ChangeSource, Vault};
use jiff::civil::DateTime;

use crate::protocol::{
    JournalDayContextResult, JournalDayPlanItem, JournalDayTaskItem, JournalMissedReminderItem,
    JournalYearAgoItem, PageMetaEntry, PagesListMetaResult, RpcError, SavedSearchDto,
    SearchSaveParams, SearchSavedListResult, TableExportCsvResult, TableOp, TagBlockPreviewDto,
    TagsBlocksResult, UiLanguage,
};

const SAVED_SEARCHES_PATH: &str = ".brulion/saved_searches.json";

/// Applies a structured [`TableOp`] to the `table_index`-th GFM table in `content` and returns the
/// rewritten Markdown document using the default Polish locale.
#[cfg(test)]
pub fn mutate_markdown_table(
    content: &str,
    table_index: usize,
    op: &TableOp,
) -> Result<String, RpcError> {
    mutate_markdown_table_with_options(content, table_index, op, CalcLocale::Polish, None)
}

/// Applies a structured [`TableOp`] to the `table_index`-th GFM table in `content` using explicit
/// locale and current date for `SortByColumn` (delegated to [`brulion_calc::sort_table_text`]).
pub fn mutate_markdown_table_with_options(
    content: &str,
    table_index: usize,
    op: &TableOp,
    locale: CalcLocale,
    today: Option<Date>,
) -> Result<String, RpcError> {
    let spans = find_tables(content);
    let span = spans
        .get(table_index)
        .ok_or_else(|| RpcError::not_found(format!("Table #{table_index} not found")))?;
    let raw = content
        .get(span.from..span.to)
        .ok_or_else(|| RpcError::internal("Invalid table byte range"))?;
    let mut model =
        parse_table(raw).ok_or_else(|| RpcError::invalid_params("Failed to parse table"))?;

    let mut cols = model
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

    match op {
        TableOp::SetCell { row, col, value } => {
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
                return Ok(out);
            }
            return Ok(content.to_owned());
        }
    }

    Ok(replace_table(content, span, &model))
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
pub fn build_journal_day_context(
    vault: &mut Vault,
    index: &VaultIndex,
    requested_date: Option<&str>,
    now_local: DateTime,
    language: UiLanguage,
) -> JournalDayContextResult {
    let today = now_local.date();
    let target_date: Date = requested_date
        .and_then(|s| parse_iso_date(s.trim()))
        .unwrap_or(today);
    let target_iso = iso_date(target_date);
    let locale = language.to_dates_locale();

    let mut year_ago = Vec::new();
    let mut day_plan = Vec::new();
    let mut day_tasks = Vec::new();
    let mut missed_reminders = Vec::new();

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
                        id: format!("{path_str}:L{}:{t_idx}", task.line),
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
            let block_done = note
                .blocks
                .iter()
                .find(|b| b.line == rem.line)
                .and_then(|b| b.task.as_ref())
                .is_some_and(|t| matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled));

            if rem.at.date == target_date {
                let time_str = rem
                    .at
                    .time
                    .map(clock_time)
                    .unwrap_or_else(|| "09:00".to_owned());
                day_plan.push(JournalDayPlanItem {
                    id: format!("plan-rem:{path_str}:L{}:{r_idx}", rem.line),
                    time: time_str,
                    title: if rem.text.is_empty() {
                        page_title.clone()
                    } else {
                        rem.text.clone()
                    },
                    kind: "reminder".to_owned(),
                    page_id: path_str.to_owned(),
                    page_title: page_title.clone(),
                    done: block_done,
                    alarm: rem.alarm,
                });
            }

            if !block_done {
                let rem_dt = DateTime::new(
                    rem.at.date.year(),
                    rem.at.date.month(),
                    rem.at.date.day(),
                    rem.at.time.map_or(9, |t| t.hour()),
                    rem.at.time.map_or(0, |t| t.minute()),
                    0,
                    0,
                )
                .unwrap_or(now_local);
                if rem_dt < now_local {
                    missed_reminders.push(JournalMissedReminderItem {
                        id: format!("missed:{path_str}:L{}:{r_idx}", rem.line),
                        text: if rem.text.is_empty() {
                            page_title.clone()
                        } else {
                            rem.text.clone()
                        },
                        when: format_human(&rem.at, locale, Some(today)),
                        alarm: rem.alarm,
                        page_id: path_str.to_owned(),
                        page_title: page_title.clone(),
                    });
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
    missed_reminders.sort_by(|a, b| b.alarm.cmp(&a.alarm).then_with(|| a.when.cmp(&b.when)));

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
        let Some(content) = vault.read_text(&path_str) else {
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
    let mut names: HashMap<String, String> = HashMap::new();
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

/// Returns matching blocks across the vault containing `#tag` (or a nested child `#tag/...`).
pub fn list_tag_blocks(index: &VaultIndex, raw_tag: &str, limit: usize) -> TagsBlocksResult {
    let wanted = raw_tag.trim().trim_start_matches('#').to_lowercase();
    let wanted_prefix = format!("{wanted}/");
    let max_items = limit.clamp(1, 200);
    let mut items = Vec::new();

    if wanted.is_empty() {
        return TagsBlocksResult { items };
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
            if items.len() >= max_items {
                return TagsBlocksResult { items };
            }
        }
    }

    TagsBlocksResult { items }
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

        let tag_blocks = list_tag_blocks(&index, "work", 20);
        assert_eq!(tag_blocks.items.len(), 2);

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
}
