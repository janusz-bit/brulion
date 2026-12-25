//! Journal stream, tasks aggregation/mutation, reminders, and calendar range views backed by
//! `brulion-index`, `brulion-reminders`, `brulion-dates`, `brulion-markdown`, and
//! `brulion-notebook`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use brulion_dates::{
    Date, DateSpec, Now, Weekday, add_days, clock_time, days_to, format_date_short,
    format_date_with_weekday, format_human, format_recurrence, iso_date, long_date,
    parse_clock_time, parse_date_spec, parse_iso_date, parse_natural_date, parse_recurrence,
};
use brulion_index::tasktime::{TimeGroup, summarize_time, task_spent_seconds};
use brulion_index::{DependencyState, TaskDependencyInfo, TaskRef, VaultIndex};
use brulion_markdown::{
    BlockKind, Priority, TaskStatus, TokenKind, VaultConfig, format_spent_time,
    is_encrypted_note_path,
    lines::mask_inline_code,
    parse::block_at_line,
    set_task_status, start_task_clock, stop_task_clock, toggle_task,
    tokenedit::replace_token_range,
    tokens::{self, find_tokens, format_reminder_token},
};
use brulion_notebook::{DayNote, append_block, day_note};
use brulion_qtjson::{JsonString, Value as QtJsonValue};
use brulion_reminders::{CalendarKind, calendar_items, local, upcoming_notifications};
use brulion_text::{fnv1a64_hex, fold_key, split_lines};
use brulion_util::paths;
use brulion_vault::{ChangeSource, Vault};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::editor::PageEditorSession;
use crate::open_notes::OpenNotes;
use crate::protocol::{
    CalendarItem, CalendarItemKind, CalendarRangeParams, CalendarRangeResult, JournalDay,
    JournalListParams, JournalListResult, RpcError, SavedTaskQuery, TaskClockAction, TaskCounts,
    TaskDependencyRef, TaskDependencyState, TaskFilter, TaskGroupBy, TaskItem, TaskMutationResult,
    TaskPageOption, TaskPriority, TaskSection, TaskSectionKey, TaskSortBy, TaskStatusKind,
    TasksAddParams, TasksDeleteQueryParams, TasksDeleteQueryResult, TasksListParams,
    TasksListResult, TasksSaveQueryParams, TasksSavedQueriesResult, TasksTimeGroup, TasksTimeRange,
    TasksTimeRow, TasksTimeSummaryParams, TasksTimeSummaryResult, TasksToggleParams,
    TasksUpdateParams, TodaySummary, UiLanguage, UpcomingReminder,
};
use crate::security::strip_encrypted_extension;
use crate::unwritten::UnwrittenNotes;
use crate::unwritten::read_utf8_for_edit;
use crate::vault_ops::sync_vault_events;

const SAVED_TASK_QUERIES_KEY: &str = "shell/tasks/saved_queries";

/// Context for planning queries tied to the host clock and UI language.
#[derive(Debug, Clone)]
pub struct PlanningContext {
    pub now_local: DateTime,
    pub tz: TimeZone,
    pub language: UiLanguage,
    pub waiting_agents_count: usize,
}

/// Compute the next upcoming reminder/alarm from `brulion-reminders`, if any within 7 days.
pub fn next_upcoming_reminder(
    vault: &mut Vault,
    index: &VaultIndex,
    sessions: &mut HashMap<String, PageEditorSession>,
    ctx: &PlanningContext,
) -> Option<UpcomingReminder> {
    let now_zoned = local(ctx.now_local, &ctx.tz)?;
    let upcoming = upcoming_notifications(index, &now_zoned, 7, 16, ctx.language.to_dates_locale());
    // `upcoming.notifications` is sorted chronologically; pick the soonest upcoming reminder or
    // alarm, breaking exact timestamp ties in favour of an alarm (`⏰!`).
    let first = upcoming.notifications.first()?;
    let picked = upcoming
        .notifications
        .iter()
        .take_while(|n| n.at.timestamp() == first.at.timestamp())
        .find(|n| n.alarm)
        .unwrap_or(first);

    let diff_secs = picked.at.timestamp().as_second() - now_zoned.timestamp().as_second();
    let block_id = vault.read_text(&picked.path).and_then(|content| {
        let session = sessions
            .entry(picked.path.clone())
            .or_insert_with(|| PageEditorSession::from_source(&content));
        session.sync_from_source(&content);
        session.block_id_at_line(picked.line)
    });

    Some(UpcomingReminder {
        id: picked.id.clone(),
        title: picked.title.clone(),
        time: clock_time(picked.at.time()),
        countdown: format_countdown(diff_secs, ctx.language),
        is_alarm: picked.alarm,
        page_id: Some(picked.path.clone()),
        block_id,
    })
}

/// Build the `journal.list` response with real journal pages and live [`TodaySummary`].
pub fn build_journal_list(
    vault: &mut Vault,
    index: &VaultIndex,
    sessions: &mut HashMap<String, PageEditorSession>,
    unwritten: &mut UnwrittenNotes,
    params: &JournalListParams,
    ctx: &PlanningContext,
) -> Result<JournalListResult, RpcError> {
    let today = ctx.now_local.date();
    let locale = ctx.language.to_dates_locale();
    let limit = params.limit.unwrap_or(14);
    let before = match params.before_date.as_deref() {
        Some(raw) if !raw.trim().is_empty() => Some(
            parse_iso_date(raw.trim())
                .ok_or_else(|| RpcError::invalid_params(format!("Invalid beforeDate: {raw}")))?,
        ),
        _ => None,
    };

    let journals = index.journals();
    let total_days_with_notes = journals.len();

    // `VaultIndex::journals()` is sorted newest-first (`journal_cmp`). Only read and parse at most
    // `limit` eligible days from disk, interleaving unwritten synthetic `today` at its exact
    // chronological slot (after any future-dated notes and before past notes).
    let mut days: Vec<JournalDay> = Vec::with_capacity(limit.min(journals.len() + 1));

    if limit > 0 {
        let mut need_synthetic_today =
            before.is_none_or(|cutoff| today < cutoff) && !journals.iter().any(|j| j.date == today);

        let push_synthetic_today =
            |days: &mut Vec<JournalDay>,
             vault: &mut Vault,
             sessions: &mut HashMap<String, PageEditorSession>,
             unwritten: &mut UnwrittenNotes| {
                // Always expose today's entry in the unfiltered journal stream even before its first
                // edit writes the daily note file to disk: the day shows what it starts with (the
                // journal template, or nothing), and that first edit writes it (`crate::unwritten`).
                let note = day_note(vault, today);
                let encrypted = matches!(note, DayNote::Encrypted(_));
                let today_path = note.to_open().to_owned();
                let now = Now::new(ctx.now_local, ctx.tz.clone());
                let blocks = match unwritten.start_text(vault, &today_path, &now, locale) {
                    Some(start) => {
                        let session = sessions
                            .entry(today_path.clone())
                            .or_insert_with(|| PageEditorSession::from_source(&start));
                        session.sync_from_source(&start);
                        session.to_editor_blocks(None, today, ctx.language)
                    }
                    // The note is there and the index has not listed it yet: shown once it has.
                    // The index never lists an encrypted one: its text is on its page only.
                    None => Vec::new(),
                };
                days.push(JournalDay {
                    date: iso_date(today),
                    page_id: today_path,
                    heading: long_date(today, locale),
                    short_date: format_date_short(today, locale, Some(i32::from(today.year()))),
                    is_today: true,
                    blocks,
                    encrypted: encrypted.then_some(true),
                });
            };

        for j in journals.iter() {
            if days.len() >= limit {
                break;
            }
            if let Some(cutoff) = before
                && j.date >= cutoff
            {
                continue;
            }
            if need_synthetic_today && j.date < today {
                push_synthetic_today(&mut days, vault, sessions, unwritten);
                need_synthetic_today = false;
                if days.len() >= limit {
                    break;
                }
            }
            let path = j.path.as_ref();
            let content = vault.read_text(path).unwrap_or_default();
            let session = sessions
                .entry(path.to_string())
                .or_insert_with(|| PageEditorSession::from_source(&content));
            session.sync_from_source(&content);
            let blocks = session.to_editor_blocks(index.note(path), today, ctx.language);
            days.push(JournalDay {
                date: iso_date(j.date),
                page_id: path.to_string(),
                heading: long_date(j.date, locale),
                short_date: format_date_short(j.date, locale, Some(i32::from(today.year()))),
                is_today: j.date == today,
                blocks,
                encrypted: None,
            });
        }

        if need_synthetic_today && days.len() < limit {
            push_synthetic_today(&mut days, vault, sessions, unwritten);
        }
    }

    let all_tasks = collect_task_items(index, today, ctx.language, Some((ctx.now_local, &ctx.tz)));
    let counts = compute_task_counts(&all_tasks);
    let next_alarm = next_upcoming_reminder(vault, index, sessions, ctx);

    Ok(JournalListResult {
        days,
        total_days_with_notes,
        today_summary: TodaySummary {
            date: iso_date(today),
            next_alarm,
            overdue_count: counts.overdue,
            waiting_agents_count: ctx.waiting_agents_count,
        },
    })
}

/// Build the `tasks.list` response with base filter tabs, advanced filters (statuses, priorities,
/// tags, pages), grouping (`date | page | priority | tag`), sorting (`due | priority | page |
/// status`), facets (`availableTags`, `availablePages`), and live ```query text.
pub fn build_tasks_list(
    index: &VaultIndex,
    params: &TasksListParams,
    today: Date,
    language: UiLanguage,
    clock_ctx: Option<(DateTime, &TimeZone)>,
) -> TasksListResult {
    let all_tasks = collect_task_items(index, today, language, clock_ctx);
    let counts = compute_task_counts(&all_tasks);

    // Collect facet choices across all vault tasks so dropdowns/chips stay stable.
    let mut tag_set: BTreeSet<String> = BTreeSet::new();
    let mut page_counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for item in &all_tasks {
        for tag in &item.tags {
            if !tag.trim().is_empty() {
                tag_set.insert(tag.clone());
            }
        }
        let entry = page_counts
            .entry(item.page_id.clone())
            .or_insert_with(|| (item.page_title.clone(), 0));
        entry.1 += 1;
    }
    let available_tags: Vec<String> = tag_set.into_iter().collect();
    let mut available_pages: Vec<TaskPageOption> = page_counts
        .into_iter()
        .map(|(id, (title, count))| TaskPageOption { id, title, count })
        .collect();
    available_pages.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });

    let mut filtered = filter_task_items(&all_tasks, params);

    let sort_by = params.sort_by.unwrap_or(TaskSortBy::Due);
    sort_task_items(&mut filtered, sort_by);

    let group_by = params.group_by.unwrap_or(TaskGroupBy::Date);
    let sections = group_task_items(&filtered, group_by, today, language);
    let query_text = build_task_query_text(params, &available_pages);

    TasksListResult {
        sections,
        counts,
        available_tags,
        available_pages,
        query_text,
    }
}

/// Update a task's due date, scheduled date, reminder/alarm, status, priority, or `:LOGBOOK:`
/// clock directly in its owning Markdown file on disk, re-index, and return the updated task +
/// fresh counts.
pub fn update_task_item(
    vault: &mut Vault,
    index: &mut VaultIndex,
    sessions: &mut HashMap<String, PageEditorSession>,
    params: &TasksUpdateParams,
    ctx: &PlanningContext,
) -> Result<TaskMutationResult, RpcError> {
    let today = ctx.now_local.date();
    let now = Now::new(ctx.now_local, ctx.tz.clone());
    let locale = ctx.language.to_dates_locale();

    let (path, line) = parse_task_id(&params.task_id)
        .ok_or_else(|| RpcError::not_found(format!("Task not found: {}", params.task_id)))?;
    let original = read_utf8_for_edit(vault, &path)?
        .ok_or_else(|| RpcError::not_found(format!("Page not found: {path}")))?;

    let existing_task = index
        .tasks_of(&path)
        .iter()
        .find(|t| t.task.line == line)
        .map(|t| t.task.clone())
        .ok_or_else(|| RpcError::not_found(format!("Task not found: {}", params.task_id)))?;

    let mut updated = original.clone();

    // 1. Due / Scheduled / Reminder / Alarm / Priority inline token rewrites on the task line.
    if params.due.is_some()
        || params.scheduled.is_some()
        || params.reminder.is_some()
        || params.alarm.is_some()
        || params.priority.is_some()
    {
        let mut anchor_due = existing_task.due.map(|d| d.date);
        let mut anchor_sched = existing_task.scheduled.map(|d| d.date);
        let anchor_start = existing_task.start.map(|d| d.date);

        updated = rewrite_task_line(&updated, line, |raw_line| {
            let mut next = raw_line.to_string();

            if let Some(raw_due) = params.due.as_deref() {
                next = strip_tokens_of_kinds(&next, &[TokenKind::Due]);
                let trimmed = raw_due.trim();
                if trimmed.is_empty() {
                    anchor_due = None;
                } else if let Some(spec) = resolve_due_input(trimmed, &now, locale) {
                    anchor_due = Some(spec.date);
                    next = append_inline_token(&next, &format!("{} {}", tokens::DUE, spec));
                }
            }

            if let Some(raw_sched) = params.scheduled.as_deref() {
                next = strip_tokens_of_kinds(&next, &[TokenKind::Scheduled]);
                let trimmed = raw_sched.trim();
                if trimmed.is_empty() {
                    anchor_sched = None;
                } else if let Some(spec) = resolve_due_input(trimmed, &now, locale) {
                    anchor_sched = Some(spec.date);
                    next = append_inline_token(&next, &format!("{} {}", tokens::SCHEDULED, spec));
                }
            }

            let reminder_anchor = anchor_due.or(anchor_sched).or(anchor_start);

            if let Some(raw_rem) = params.reminder.as_deref() {
                let had_alarm = existing_reminder_is_alarm(&next);
                next =
                    strip_tokens_of_kinds(&next, &[TokenKind::Reminder, TokenKind::ReminderCompat]);
                let trimmed = raw_rem.trim();
                if !trimmed.is_empty()
                    && let Some(spec) =
                        resolve_reminder_input(trimmed, &now, reminder_anchor, locale)
                {
                    let is_alarm = params.alarm.unwrap_or(had_alarm);
                    next = append_inline_token(&next, &format_reminder_token(&spec, is_alarm));
                }
            } else if let Some(want_alarm) = params.alarm {
                next = toggle_existing_reminder_alarm(&next, want_alarm);
            }

            if let Some(raw_prio) = params.priority.as_deref() {
                next =
                    strip_tokens_of_kinds(&next, &[TokenKind::Priority, TokenKind::LogseqPriority]);
                let marker = match raw_prio.trim().to_ascii_lowercase().as_str() {
                    "high" => Some(tokens::PRIORITY_HIGH),
                    "medium" => Some(tokens::PRIORITY_MEDIUM),
                    "low" => Some(tokens::PRIORITY_LOW),
                    "none" | "" => None,
                    _ => None,
                };
                if let Some(m) = marker {
                    next = append_inline_token(&next, m);
                }
            }

            next
        });
    }

    // 2. Status update via brulion-markdown (preserves recurrence / done dates / Logseq keywords).
    if let Some(status) = params.status {
        let md_status = match status {
            TaskStatusKind::Todo => TaskStatus::Todo,
            TaskStatusKind::Doing => TaskStatus::Doing,
            TaskStatusKind::Waiting => TaskStatus::Deferred,
            TaskStatusKind::Done => TaskStatus::Done,
            TaskStatusKind::Cancelled => TaskStatus::Cancelled,
        };
        updated = set_task_status(&updated, line, md_status, today);
    }

    // 3. `:LOGBOOK:` clock start / stop.
    if let Some(action) = params.clock_action {
        updated = match action {
            TaskClockAction::Start => start_task_clock(&updated, line, ctx.now_local, &ctx.tz),
            TaskClockAction::Stop => stop_task_clock(&updated, line, ctx.now_local, &ctx.tz),
        };
    }

    if updated != original {
        if !vault.write_text(&path, &updated, ChangeSource::User) {
            return Err(RpcError::io(vault.error_string().to_string()));
        }
        sync_vault_events(vault, index);
        if let Some(session) = sessions.get_mut(&path) {
            session.sync_from_source(&updated);
        }
    }

    let all_tasks = collect_task_items(index, today, ctx.language, Some((ctx.now_local, &ctx.tz)));
    let counts = compute_task_counts(&all_tasks);
    let updated_task = all_tasks
        .iter()
        .find(|t| t.id == format!("{path}#L{line}") || t.id == format!("{path}#L{}", line + 1))
        .cloned()
        .ok_or_else(|| {
            RpcError::internal(format!("Updated task missing after write: {path}#L{line}"))
        })?;

    Ok(TaskMutationResult {
        task: updated_task,
        counts,
    })
}

/// Summarize `:LOGBOOK:` time spent across the matching tasks for `tasks.timeSummary`.
pub fn build_tasks_time_summary(
    index: &VaultIndex,
    params: &TasksTimeSummaryParams,
    ctx: &PlanningContext,
) -> TasksTimeSummaryResult {
    let today = ctx.now_local.date();
    let list_params = TasksListParams {
        filter: params.filter,
        query: params.query.clone(),
        statuses: params.statuses.clone(),
        priorities: params.priorities.clone(),
        tags: params.tags.clone(),
        pages: params.pages.clone(),
        group_by: None,
        sort_by: None,
    };
    let all_items = collect_task_items(index, today, ctx.language, Some((ctx.now_local, &ctx.tz)));
    let matching_ids: BTreeSet<String> = filter_task_items(&all_items, &list_params)
        .into_iter()
        .map(|t| t.id)
        .collect();

    let matching_refs: Vec<TaskRef> = index
        .tasks()
        .iter()
        .filter(|tr| matching_ids.contains(&format!("{}#L{}", tr.path, tr.task.line)))
        .cloned()
        .collect();

    let (from_date, to_date) = match params.range {
        TasksTimeRange::Today => (Some(today), Some(today)),
        TasksTimeRange::Week => (add_days(today, -6), Some(today)),
        TasksTimeRange::Month => (add_days(today, -29), Some(today)),
        TasksTimeRange::All => (None, None),
    };

    let group = match params.group {
        TasksTimeGroup::Day => TimeGroup::Day,
        TasksTimeGroup::Page => TimeGroup::Page,
        TasksTimeGroup::Tag => TimeGroup::Tag,
        TasksTimeGroup::Task => TimeGroup::Task,
    };

    let summary = summarize_time(
        index,
        &matching_refs,
        group,
        from_date,
        to_date,
        Some(ctx.now_local),
        &ctx.tz,
    );

    let rows = summary
        .rows
        .into_iter()
        .map(|row| TasksTimeRow {
            key: row.key,
            label: row.label,
            seconds: row.seconds,
            duration: format_spent_time(row.seconds),
            tasks: row.tasks,
            path: (!row.path.is_empty()).then_some(row.path),
            line: row.line,
        })
        .collect();

    TasksTimeSummaryResult {
        rows,
        total_seconds: summary.total,
        total_label: format_spent_time(summary.total),
        tasks: summary.tasks,
    }
}

/// List saved task queries persisted in `vault.store()`.
pub fn list_saved_task_queries(vault: &Vault) -> TasksSavedQueriesResult {
    TasksSavedQueriesResult {
        queries: load_saved_queries(vault),
    }
}

/// Upsert a named saved task query in `vault.store()`.
pub fn save_task_query(
    vault: &mut Vault,
    params: &TasksSaveQueryParams,
) -> Result<TasksSavedQueriesResult, RpcError> {
    let name = params.name.trim();
    if name.is_empty() {
        return Err(RpcError::invalid_params("Query name cannot be empty"));
    }

    let mut queries = load_saved_queries(vault);
    let id = params
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            let seed = format!("{name}\0{}\0{}", params.query_text, queries.len());
            format!("tq-{}", fnv1a64_hex(seed.as_bytes()))
        });

    let entry = SavedTaskQuery {
        id: id.clone(),
        name: name.to_string(),
        query_text: params.query_text.trim().to_string(),
        filter: params.filter,
        search: params.search.trim().to_string(),
        statuses: params.statuses.clone(),
        priorities: params.priorities.clone(),
        tags: params.tags.clone(),
        pages: params.pages.clone(),
        group_by: params.group_by,
        sort_by: params.sort_by,
    };

    if let Some(existing) = queries.iter_mut().find(|q| q.id == id) {
        *existing = entry;
    } else {
        queries.push(entry);
    }

    persist_saved_queries(vault, &queries)?;
    Ok(TasksSavedQueriesResult { queries })
}

/// Delete a saved task query from `vault.store()`.
pub fn delete_task_query(
    vault: &mut Vault,
    params: &TasksDeleteQueryParams,
) -> Result<TasksDeleteQueryResult, RpcError> {
    let mut queries = load_saved_queries(vault);
    let before = queries.len();
    queries.retain(|q| q.id != params.id);
    let deleted = queries.len() < before;
    if deleted {
        persist_saved_queries(vault, &queries)?;
    }
    Ok(TasksDeleteQueryResult { deleted, queries })
}

fn load_saved_queries(vault: &Vault) -> Vec<SavedTaskQuery> {
    let raw = vault.store_ref().get(SAVED_TASK_QUERIES_KEY);
    raw.as_str()
        .and_then(|json| serde_json::from_str::<Vec<SavedTaskQuery>>(json).ok())
        .unwrap_or_default()
}

fn persist_saved_queries(vault: &mut Vault, queries: &[SavedTaskQuery]) -> Result<(), RpcError> {
    let json = serde_json::to_string(queries)
        .map_err(|e| RpcError::internal(format!("Failed to serialize saved task queries: {e}")))?;
    vault.store().set(
        SAVED_TASK_QUERIES_KEY,
        QtJsonValue::String(JsonString::new(json)),
    );
    Ok(())
}

fn filter_task_items(all_tasks: &[TaskItem], params: &TasksListParams) -> Vec<TaskItem> {
    let filter = params.filter.unwrap_or(TaskFilter::All);
    let folded_query = params
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(fold_key);
    let folded_tags: Vec<String> = params
        .tags
        .iter()
        .map(|t| fold_key(t.trim().trim_start_matches('#')))
        .filter(|t| !t.is_empty())
        .collect();
    let page_set: BTreeSet<String> = params
        .pages
        .iter()
        .map(|p| paths::normalize(p.trim()))
        .filter(|p| !p.is_empty())
        .collect();

    all_tasks
        .iter()
        .filter(|item| {
            let filter_ok = if !params.statuses.is_empty() {
                if !params.statuses.contains(&item.status) {
                    return false;
                }
                match filter {
                    TaskFilter::Overdue => item.overdue.unwrap_or(false),
                    TaskFilter::Today => item.section == TaskSectionKey::Today,
                    TaskFilter::Reminder => item.reminder_label.is_some(),
                    TaskFilter::All | TaskFilter::Done => true,
                }
            } else {
                match filter {
                    TaskFilter::Done => item.done,
                    TaskFilter::All => !item.done,
                    TaskFilter::Overdue => !item.done && item.overdue.unwrap_or(false),
                    TaskFilter::Today => !item.done && item.section == TaskSectionKey::Today,
                    TaskFilter::Reminder => !item.done && item.reminder_label.is_some(),
                }
            };
            if !filter_ok {
                return false;
            }
            if !params.priorities.is_empty()
                && !item
                    .priority
                    .is_some_and(|p| params.priorities.contains(&p))
            {
                return false;
            }
            if !folded_tags.is_empty() {
                let matches_tag = folded_tags.iter().any(|wanted| {
                    item.tags.iter().any(|tag| {
                        let ft = fold_key(tag.trim_start_matches('#'));
                        ft == *wanted || ft.starts_with(&format!("{wanted}/"))
                    })
                });
                if !matches_tag {
                    return false;
                }
            }
            if !page_set.is_empty() && !page_set.contains(&paths::normalize(&item.page_id)) {
                return false;
            }
            if let Some(q) = &folded_query {
                let hay = fold_key(&format!(
                    "{} {} {}",
                    item.text,
                    item.page_title,
                    item.tags.join(" ")
                ));
                return hay.contains(q.as_str());
            }
            true
        })
        .cloned()
        .collect()
}

fn sort_task_items(items: &mut [TaskItem], sort_by: TaskSortBy) {
    let prio_rank = |p: Option<TaskPriority>| -> u8 {
        match p {
            Some(TaskPriority::High) => 0,
            Some(TaskPriority::Medium) => 1,
            None => 2,
            Some(TaskPriority::Low) => 3,
        }
    };
    let status_rank = |s: TaskStatusKind| -> u8 {
        match s {
            TaskStatusKind::Doing => 0,
            TaskStatusKind::Todo => 1,
            TaskStatusKind::Waiting => 2,
            TaskStatusKind::Done => 3,
            TaskStatusKind::Cancelled => 4,
        }
    };
    fn date_key(t: &TaskItem) -> (&str, u8) {
        if let Some(d) = t.due_date.as_deref().or(t.scheduled_date.as_deref()) {
            (d, 0)
        } else {
            ("9999-99-99", 1)
        }
    }

    items.sort_by(|a, b| match sort_by {
        TaskSortBy::Due => date_key(a)
            .cmp(&date_key(b))
            .then_with(|| prio_rank(a.priority).cmp(&prio_rank(b.priority)))
            .then_with(|| a.text.to_lowercase().cmp(&b.text.to_lowercase())),
        TaskSortBy::Priority => prio_rank(a.priority)
            .cmp(&prio_rank(b.priority))
            .then_with(|| date_key(a).cmp(&date_key(b)))
            .then_with(|| a.text.to_lowercase().cmp(&b.text.to_lowercase())),
        TaskSortBy::Page => a
            .page_title
            .to_lowercase()
            .cmp(&b.page_title.to_lowercase())
            .then_with(|| date_key(a).cmp(&date_key(b))),
        TaskSortBy::Status => status_rank(a.status)
            .cmp(&status_rank(b.status))
            .then_with(|| date_key(a).cmp(&date_key(b))),
    });
}

fn group_task_items(
    filtered: &[TaskItem],
    group_by: TaskGroupBy,
    today: Date,
    language: UiLanguage,
) -> Vec<TaskSection> {
    match group_by {
        TaskGroupBy::Date => {
            let section_defs = section_headers(today, language);
            let mut sections = Vec::new();
            for (key, date_range) in section_defs {
                let items: Vec<TaskItem> = filtered
                    .iter()
                    .filter(|t| t.section == key)
                    .cloned()
                    .collect();
                if !items.is_empty() {
                    sections.push(TaskSection {
                        key,
                        label: None,
                        date_range,
                        items,
                    });
                }
            }
            sections
        }
        TaskGroupBy::Page => {
            let mut by_page: BTreeMap<String, Vec<TaskItem>> = BTreeMap::new();
            for item in filtered {
                by_page
                    .entry(item.page_title.clone())
                    .or_default()
                    .push(item.clone());
            }
            by_page
                .into_iter()
                .map(|(title, items)| TaskSection {
                    key: TaskSectionKey::Later,
                    label: Some(title),
                    date_range: None,
                    items,
                })
                .collect()
        }
        TaskGroupBy::Priority => {
            let buckets: [(Option<TaskPriority>, &str); 4] = [
                (
                    Some(TaskPriority::High),
                    match language {
                        UiLanguage::Pl => "Wysoki priorytet",
                        UiLanguage::De => "Hohe Priorität",
                        UiLanguage::En => "High priority",
                    },
                ),
                (
                    Some(TaskPriority::Medium),
                    match language {
                        UiLanguage::Pl => "Średni priorytet",
                        UiLanguage::De => "Mittlere Priorität",
                        UiLanguage::En => "Medium priority",
                    },
                ),
                (
                    Some(TaskPriority::Low),
                    match language {
                        UiLanguage::Pl => "Niski priorytet",
                        UiLanguage::De => "Niedrige Priorität",
                        UiLanguage::En => "Low priority",
                    },
                ),
                (
                    None,
                    match language {
                        UiLanguage::Pl => "Bez priorytetu",
                        UiLanguage::De => "Ohne Priorität",
                        UiLanguage::En => "No priority",
                    },
                ),
            ];
            let mut sections = Vec::new();
            for (prio, label) in buckets {
                let items: Vec<TaskItem> = filtered
                    .iter()
                    .filter(|t| t.priority == prio)
                    .cloned()
                    .collect();
                if !items.is_empty() {
                    sections.push(TaskSection {
                        key: TaskSectionKey::Later,
                        label: Some(label.to_string()),
                        date_range: None,
                        items,
                    });
                }
            }
            sections
        }
        TaskGroupBy::Tag => {
            let untagged = match language {
                UiLanguage::Pl => "Bez tagu",
                UiLanguage::De => "Ohne Tag",
                UiLanguage::En => "Untagged",
            };
            let mut by_tag: BTreeMap<String, Vec<TaskItem>> = BTreeMap::new();
            for item in filtered {
                if item.tags.is_empty() {
                    by_tag
                        .entry(untagged.to_string())
                        .or_default()
                        .push(item.clone());
                } else {
                    for tag in &item.tags {
                        by_tag
                            .entry(format!("#{tag}"))
                            .or_default()
                            .push(item.clone());
                    }
                }
            }
            by_tag
                .into_iter()
                .map(|(label, items)| TaskSection {
                    key: TaskSectionKey::Later,
                    label: Some(label),
                    date_range: None,
                    items,
                })
                .collect()
        }
    }
}

fn build_task_query_text(params: &TasksListParams, pages: &[TaskPageOption]) -> String {
    let mut parts = vec!["type:tasks".to_string()];

    if !params.statuses.is_empty() {
        for st in &params.statuses {
            let val = match st {
                TaskStatusKind::Todo => "todo",
                TaskStatusKind::Doing => "doing",
                TaskStatusKind::Waiting => "deferred",
                TaskStatusKind::Done => "done",
                TaskStatusKind::Cancelled => "cancelled",
            };
            parts.push(format!("status:{val}"));
        }
    } else {
        match params.filter.unwrap_or(TaskFilter::All) {
            TaskFilter::All => parts.push("status:open".to_string()),
            TaskFilter::Overdue => {
                parts.push("status:open".to_string());
                parts.push("due:overdue".to_string());
            }
            TaskFilter::Today => {
                parts.push("status:open".to_string());
                parts.push("due:today".to_string());
            }
            TaskFilter::Reminder => {
                parts.push("status:open".to_string());
                parts.push("has:reminder".to_string());
            }
            TaskFilter::Done => parts.push("status:done".to_string()),
        }
    }

    for prio in &params.priorities {
        let val = match prio {
            TaskPriority::High => "high",
            TaskPriority::Medium => "medium",
            TaskPriority::Low => "low",
        };
        parts.push(format!("priority:{val}"));
    }
    for tag in &params.tags {
        let clean = tag.trim().trim_start_matches('#');
        if !clean.is_empty() {
            parts.push(format!("tag:{clean}"));
        }
    }
    for page_id in &params.pages {
        let title = pages
            .iter()
            .find(|p| p.id == *page_id)
            .map(|p| p.title.as_str())
            .unwrap_or(page_id.as_str());
        if title.contains(' ') {
            parts.push(format!("page:\"{title}\""));
        } else {
            parts.push(format!("page:{title}"));
        }
    }
    if let Some(q) = params
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
    {
        for word in q.split_whitespace() {
            if word.contains(':') || word.starts_with('-') {
                parts.push(format!("\"{}\"", word.replace('"', "'")));
            } else {
                parts.push(word.to_string());
            }
        }
    }
    if let Some(group) = params.group_by
        && group != TaskGroupBy::Date
    {
        let g = match group {
            TaskGroupBy::Date => "date",
            TaskGroupBy::Page => "page",
            TaskGroupBy::Priority => "priority",
            TaskGroupBy::Tag => "tag",
        };
        parts.push(format!("group:{g}"));
    }
    if let Some(sort) = params.sort_by
        && sort != TaskSortBy::Due
    {
        let s = match sort {
            TaskSortBy::Due => "due",
            TaskSortBy::Priority => "priority",
            TaskSortBy::Page => "page",
            TaskSortBy::Status => "status",
        };
        parts.push(format!("sort:{s}"));
    }

    parts.join(" ")
}

fn rewrite_task_line<F: FnOnce(&str) -> String>(content: &str, line: usize, f: F) -> String {
    let lines = split_lines(content);
    let Some(target) = lines.get(line) else {
        return content.to_string();
    };
    let replacement = f(target.text);
    if replacement == target.text {
        return content.to_string();
    }
    let mut out = String::with_capacity(
        content
            .len()
            .saturating_sub(target.text.len())
            .saturating_add(replacement.len()),
    );
    out.push_str(&content[..target.start]);
    out.push_str(&replacement);
    out.push_str(&content[target.start + target.text.len()..]);
    out
}

fn strip_tokens_of_kinds(line: &str, kinds: &[TokenKind]) -> String {
    let mut cur = line.to_string();
    loop {
        let masked = mask_inline_code(&cur);
        let found = find_tokens(&masked)
            .into_iter()
            .rev()
            .find(|t| kinds.contains(&t.kind));
        let Some(tok) = found else {
            break;
        };
        let next = replace_token_range(&cur, tok.from, tok.to, "");
        if next == cur {
            break;
        }
        cur = next;
    }
    cur.trim_end().to_string()
}

fn existing_reminder_is_alarm(line: &str) -> bool {
    let masked = mask_inline_code(line);
    find_tokens(&masked)
        .into_iter()
        .any(|t| t.kind == TokenKind::Reminder && t.alarm)
}

fn toggle_existing_reminder_alarm(line: &str, want_alarm: bool) -> String {
    let masked = mask_inline_code(line);
    let Some(tok) = find_tokens(&masked)
        .into_iter()
        .find(|t| matches!(t.kind, TokenKind::Reminder | TokenKind::ReminderCompat))
    else {
        return line.to_string();
    };
    let Some(date) = tok.date else {
        return line.to_string();
    };
    let spec = DateSpec::new(date, tok.time);
    let replacement = format_reminder_token(&spec, want_alarm);
    replace_token_range(line, tok.from, tok.to, &replacement)
}

fn append_inline_token(line: &str, token: &str) -> String {
    let trimmed = line.trim_end();
    if let Some((head, tail)) = trimmed.rsplit_once(" ^")
        && !tail.is_empty()
        && tail
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return format!("{head} {token} ^{tail}");
    }
    format!("{trimmed} {token}")
}

/// Toggle or explicitly set a task's completion status in its owning Markdown file, re-index, and
/// return the updated [`TaskItem`] + fresh [`TaskCounts`].
pub fn toggle_task_item(
    vault: &mut Vault,
    index: &mut VaultIndex,
    sessions: &mut HashMap<String, PageEditorSession>,
    params: &TasksToggleParams,
    ctx: &PlanningContext,
) -> Result<TaskMutationResult, RpcError> {
    let today = ctx.now_local.date();
    let language = ctx.language;
    let (path, line) = parse_task_id(&params.task_id)
        .ok_or_else(|| RpcError::not_found(format!("Task not found: {}", params.task_id)))?;
    let content = read_utf8_for_edit(vault, &path)?
        .ok_or_else(|| RpcError::not_found(format!("Page not found: {path}")))?;

    // Verify a task exists at that line before modifying the file.
    let had_task = index.tasks_of(&path).iter().any(|t| t.task.line == line);
    if !had_task {
        return Err(RpcError::not_found(format!(
            "Task not found: {}",
            params.task_id
        )));
    }

    let updated = match params.done {
        Some(true) => set_task_status(&content, line, TaskStatus::Done, today),
        Some(false) => set_task_status(&content, line, TaskStatus::Todo, today),
        None => toggle_task(&content, line, today),
    };

    if updated != content {
        if !vault.write_text(&path, &updated, ChangeSource::User) {
            return Err(RpcError::io(vault.error_string().to_string()));
        }
        sync_vault_events(vault, index);
        if let Some(session) = sessions.get_mut(&path) {
            session.sync_from_source(&updated);
        }
    }

    let all_tasks = collect_task_items(index, today, language, Some((ctx.now_local, &ctx.tz)));
    let counts = compute_task_counts(&all_tasks);

    // Completing a recurring task inserts the next occurrence at `line`, pushing the completed
    // instance down to `line + 1`.
    let target_done = params.done;
    let updated_task = all_tasks
        .iter()
        .find(|t| {
            t.page_id == path
                && (t.id == format!("{path}#L{line}") || t.id == format!("{path}#L{}", line + 1))
                && target_done.is_none_or(|want| t.done == want)
        })
        .or_else(|| all_tasks.iter().find(|t| t.id == format!("{path}#L{line}")))
        .cloned()
        .ok_or_else(|| {
            RpcError::internal(format!("Updated task missing after write: {path}#L{line}"))
        })?;

    Ok(TaskMutationResult {
        task: updated_task,
        counts,
    })
}

/// Append a new task block to the target page (or today's journal), re-index, and return the new
/// [`TaskItem`] + updated [`TaskCounts`].
pub fn add_task_item(
    notes: &mut OpenNotes<'_>,
    params: &TasksAddParams,
    ctx: &PlanningContext,
) -> Result<TaskMutationResult, RpcError> {
    let text = params.text.trim();
    if text.is_empty() {
        return Err(RpcError::invalid_params("Task text cannot be empty"));
    }

    let today = ctx.now_local.date();
    let now = Now::new(ctx.now_local, ctx.tz.clone());
    let locale = ctx.language.to_dates_locale();

    let mut line = format!("- [ ] {text}");
    let mut anchor_date: Option<Date> = None;
    if let Some(raw_due) = params
        .due
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(spec) = resolve_due_input(raw_due, &now, locale)
    {
        anchor_date = Some(spec.date);
        line.push(' ');
        line.push_str(tokens::DUE);
        line.push(' ');
        line.push_str(&spec.to_string());
    }
    if let Some(raw_rem) = params
        .reminder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(spec) = resolve_reminder_input(raw_rem, &now, anchor_date, locale)
    {
        line.push(' ');
        line.push_str(&format_reminder_token(&spec, params.alarm));
    }
    if let Some(priority) = params.priority {
        let emoji = match priority {
            TaskPriority::High => tokens::PRIORITY_HIGH,
            TaskPriority::Medium => tokens::PRIORITY_MEDIUM,
            TaskPriority::Low => tokens::PRIORITY_LOW,
        };
        line.push(' ');
        line.push_str(emoji);
    }

    // The new text, and the 0-based line of the task in it.
    let config = notes.index.config().clone();
    let append = |path: &str, existing: &str| {
        let updated = append_block(existing, &line);
        // (Below a code block that is not closed the line would be code, and a page may say that its
        // tasks do not count: a task nobody sees.)
        let tasks = |text: &str| tasks_of_text(&config, path, text, ctx).len();
        if tasks(&updated) <= tasks(existing) {
            return Err(RpcError::invalid_params(format!(
                "The task was not added: at the end of {path} it would not count as one (because of a code block left open there, for example, or of \"tasks: ignore\")"
            )));
        }
        let at = updated.lines().count().saturating_sub(1);
        Ok((updated, at))
    };
    let changed = match params.page_id.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => {
            let norm = paths::normalize(raw);
            if !notes.vault.exists(&norm) {
                return Err(RpcError::not_found(format!("Page not found: {norm}")));
            }
            notes.change_note(&norm, append)?
        }
        _ => {
            let target_day = params
                .journal_date
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(parse_iso_date)
                .unwrap_or(today);
            notes.change_day(target_day, ctx, append)?
        }
    };

    let clock = Some((ctx.now_local, &ctx.tz));
    let all_tasks = collect_task_items(notes.index, today, ctx.language, clock);
    let counts = compute_task_counts(&all_tasks);
    let path = changed.path;
    let task = if is_encrypted_note_path(&path) {
        // The index never has a line of an encrypted page: the task is read here, once.
        encrypted_task_item(
            notes.index.config(),
            &path,
            &changed.text,
            changed.made,
            ctx,
        )
    } else {
        let expected_id = format!("{path}#L{}", changed.made);
        all_tasks
            .iter()
            .find(|t| t.id == expected_id)
            .or_else(|| all_tasks.iter().rev().find(|t| t.page_id == path))
            .cloned()
    };
    Ok(TaskMutationResult {
        task: task.ok_or_else(|| RpcError::internal("Newly added task was not indexed"))?,
        counts,
    })
}

/// The task on `line` of the encrypted page `path`, whose decrypted text is `text`.
fn encrypted_task_item(
    config: &VaultConfig,
    path: &str,
    text: &str,
    line: usize,
    ctx: &PlanningContext,
) -> Option<TaskItem> {
    let mut tasks = tasks_of_text(config, path, text, ctx);
    let id = format!("{path}#L{line}");
    let at = tasks
        .iter()
        .position(|t| t.id == id)
        .or_else(|| tasks.len().checked_sub(1))?;
    Some(tasks.swap_remove(at))
}

/// The tasks of the page `path`, encrypted or not, were `text` its text.
fn tasks_of_text(
    config: &VaultConfig,
    path: &str,
    text: &str,
    ctx: &PlanningContext,
) -> Vec<TaskItem> {
    let mut own = VaultIndex::new(config.clone());
    own.set_time_zone(ctx.tz.clone());
    // (The name of a Markdown page: the index reads no other.)
    let read_as = if is_encrypted_note_path(path) {
        format!("{}.md", strip_encrypted_extension(path))
    } else {
        path.to_owned()
    };
    own.update(&read_as, text);
    let clock = Some((ctx.now_local, &ctx.tz));
    let mut tasks = collect_task_items(&own, ctx.now_local.date(), ctx.language, clock);
    for task in &mut tasks {
        task.id = task.id.replacen(&read_as, path, 1);
        path.clone_into(&mut task.page_id);
    }
    tasks
}

/// Build the `calendar.range` response from `brulion_reminders::calendar_items`.
pub fn build_calendar_range(
    index: &VaultIndex,
    params: &CalendarRangeParams,
    today: Date,
) -> Result<CalendarRangeResult, RpcError> {
    let start_date = parse_iso_date(params.start.trim())
        .ok_or_else(|| RpcError::invalid_params(format!("Invalid start date: {}", params.start)))?;
    let end_date = parse_iso_date(params.end.trim())
        .ok_or_else(|| RpcError::invalid_params(format!("Invalid end date: {}", params.end)))?;
    if end_date < start_date {
        return Err(RpcError::invalid_params(
            "Calendar end date must be on or after start date",
        ));
    }

    let raw_items = calendar_items(index, start_date, end_date);
    // Merge duplicate entries originating from the exact same `(path, line, date)` (for example a
    // single task line carrying both a `📅` due date and a `⏰`/`🔔` reminder on the same day) so
    // it renders once on the calendar while preserving its reminder time and alarm metadata.
    let mut merged: Vec<CalendarItem> = Vec::with_capacity(raw_items.len());
    let mut by_origin: HashMap<(String, usize, String), usize> = HashMap::new();
    for (idx, item) in raw_items.into_iter().enumerate() {
        let done = item
            .status
            .map(|st| matches!(st, TaskStatus::Done | TaskStatus::Cancelled));
        let is_reminder = matches!(item.kind, CalendarKind::Reminder);
        let is_alarm = is_reminder && item.alarm;
        let kind = match item.kind {
            CalendarKind::Journal => CalendarItemKind::Event,
            CalendarKind::Reminder => {
                if item.alarm {
                    CalendarItemKind::Alarm
                } else {
                    CalendarItemKind::Reminder
                }
            }
            CalendarKind::Due | CalendarKind::Scheduled | CalendarKind::Start => {
                if !done.unwrap_or(false) && item.date < today {
                    CalendarItemKind::Overdue
                } else {
                    CalendarItemKind::Task
                }
            }
            CalendarKind::Done => CalendarItemKind::Task,
        };
        let date_str = iso_date(item.date);
        let time_opt = item.time.map(clock_time);
        let has_source_line = item.kind != CalendarKind::Journal;
        let task_id = if has_source_line && item.status.is_some() {
            let resolved_task_line = if is_reminder {
                resolve_owning_task_line(index, &item.path, item.line).unwrap_or(item.line)
            } else {
                item.line
            };
            Some(format!("{}#L{resolved_task_line}", item.path))
        } else {
            None
        };
        let origin_key = (item.path.to_string(), item.line, date_str.clone());
        if has_source_line
            && let Some(&existing_idx) = by_origin.get(&origin_key)
            && !(merged[existing_idx].time.is_some()
                && time_opt.is_some()
                && merged[existing_idx].time != time_opt)
        {
            let existing = &mut merged[existing_idx];
            if existing.task_id.is_none() && task_id.is_some() {
                existing.task_id = task_id;
            }
            if is_reminder {
                existing.has_reminder = Some(true);
                if is_alarm {
                    existing.is_alarm = Some(true);
                    existing.kind = CalendarItemKind::Alarm;
                } else if existing.kind == CalendarItemKind::Task {
                    existing.kind = CalendarItemKind::Reminder;
                }
                if existing.time.is_none() && time_opt.is_some() {
                    existing.time = time_opt;
                }
            } else {
                // Incoming is a Task/Overdue matching an earlier Reminder/Alarm on the same source
                // line: preserve Alarm/Reminder urgency (only promote plain Task -> Overdue) while
                // keeping done status and reminder time metadata.
                existing.done = done.or(existing.done);
                if kind == CalendarItemKind::Overdue && existing.kind == CalendarItemKind::Task {
                    existing.kind = CalendarItemKind::Overdue;
                }
                if existing.time.is_none() && time_opt.is_some() {
                    existing.time = time_opt;
                }
            }
            continue;
        }
        let pos = merged.len();
        if has_source_line {
            by_origin.insert(origin_key, pos);
        }
        merged.push(CalendarItem {
            id: format!("cal-{date_str}-{idx}"),
            date: date_str,
            time: time_opt,
            title: item.title.to_string(),
            kind,
            page_id: Some(item.path.to_string()),
            line: has_source_line.then_some(item.line + 1),
            done,
            has_reminder: is_reminder.then_some(true),
            is_alarm: is_alarm.then_some(true),
            task_id,
        });
    }
    let items = merged;

    Ok(CalendarRangeResult {
        start: params.start.clone(),
        end: params.end.clone(),
        today: iso_date(today),
        items,
    })
}

fn collect_task_items(
    index: &VaultIndex,
    today: Date,
    language: UiLanguage,
    clock_ctx: Option<(DateTime, &TimeZone)>,
) -> Vec<TaskItem> {
    let locale = language.to_dates_locale();
    let tasks = index.tasks();
    // The dependency state of the whole list, once: a notebook has thousands of tasks, and a chain
    // of them may be long.
    let dependencies = index.task_dependency_overview();
    let mut out = Vec::with_capacity(tasks.len());
    for (task_ref, deps) in tasks.iter().zip(dependencies.listed()) {
        let mut item = project_task_ref(index, task_ref, today, locale, clock_ctx);
        apply_dependencies(&mut item, task_ref, deps);
        out.push(item);
    }
    out
}

/// Copies a task's dependency state (`VaultIndex::task_dependency_overview`) into its item.
fn apply_dependencies(item: &mut TaskItem, own: &TaskRef, deps: &TaskDependencyInfo) {
    item.dependency_id = (!own.task.id.is_empty()).then(|| own.task.id.clone());
    item.depends_on = deps
        .depends_on
        .iter()
        .map(|link| {
            let other = link.task.as_ref();
            TaskDependencyRef {
                id: link.id.clone(),
                state: match link.state {
                    DependencyState::Open => TaskDependencyState::Open,
                    DependencyState::Closed => TaskDependencyState::Closed,
                    DependencyState::Missing => TaskDependencyState::Missing,
                },
                text: other.map(|t| t.task.text.clone()),
                task_id: other.map(|t| format!("{}#L{}", t.path, t.task.line)),
            }
        })
        .collect();
    item.blocked = deps.blocked.then_some(true);
    item.blocking_count = (deps.blocking > 0).then_some(deps.blocking);
    item.dependency_missing = deps.missing.then_some(true);
    item.dependency_cycle = deps.cycle.then_some(true);
}

fn project_task_ref(
    index: &VaultIndex,
    task_ref: &TaskRef,
    today: Date,
    locale: brulion_dates::UiLocale,
    clock_ctx: Option<(DateTime, &TimeZone)>,
) -> TaskItem {
    let task = &task_ref.task;
    let done = matches!(task.status, TaskStatus::Done | TaskStatus::Cancelled);
    let status = match task.status {
        TaskStatus::Todo => TaskStatusKind::Todo,
        TaskStatus::Doing => TaskStatusKind::Doing,
        TaskStatus::Deferred => TaskStatusKind::Waiting,
        TaskStatus::Done => TaskStatusKind::Done,
        TaskStatus::Cancelled => TaskStatusKind::Cancelled,
    };
    let ref_date = task.due.or(task.scheduled).or(task.start);
    let is_overdue = !done && ref_date.is_some_and(|d| d.date < today);

    let section = if is_overdue {
        TaskSectionKey::Overdue
    } else if let Some(spec) = ref_date {
        let diff = days_to(today, spec.date);
        if diff <= 0 {
            TaskSectionKey::Today
        } else if diff == 1 {
            TaskSectionKey::Tomorrow
        } else if diff <= 7 {
            TaskSectionKey::ThisWeek
        } else {
            TaskSectionKey::Later
        }
    } else {
        TaskSectionKey::Later
    };

    let due_label = ref_date.map(|spec| format_human(&spec, locale, Some(today)));
    let due_date = task.due.map(|spec| iso_date(spec.date));
    let scheduled_date = task.scheduled.map(|spec| iso_date(spec.date));

    let note = index.note(&task_ref.path);
    let block = note.and_then(|n| n.blocks.get(task_ref.block));
    let primary_reminder = block.and_then(|b| b.reminders.first()).or_else(|| {
        note.and_then(|n| {
            n.blocks.iter().find_map(|child| {
                if child.parent == Some(task_ref.block)
                    && child.kind == BlockKind::ListItem
                    && child.task.is_none()
                    && child.text.trim().is_empty()
                {
                    child.reminders.first()
                } else {
                    None
                }
            })
        })
    });
    let reminder_label = primary_reminder.map(|r| {
        if let Some(t) = r.at.time
            && r.at.date == today
        {
            clock_time(t)
        } else {
            format_human(&r.at, locale, Some(today))
        }
    });
    let reminder_date = primary_reminder.map(|r| iso_date(r.at.date));
    let reminder_time = primary_reminder.and_then(|r| r.at.time.map(clock_time));
    let reminder_alarm = primary_reminder.and_then(|r| r.alarm.then_some(true));

    let recurrence_label = if task.recurrence.is_empty() {
        None
    } else {
        Some(parse_recurrence(&task.recurrence).map_or_else(
            || task.recurrence.clone(),
            |rule| format_recurrence(&rule, locale),
        ))
    };

    let priority = match task.priority {
        Priority::Highest | Priority::High => Some(TaskPriority::High),
        Priority::Medium => Some(TaskPriority::Medium),
        Priority::Low | Priority::Lowest => Some(TaskPriority::Low),
        Priority::None => None,
    };

    let tags = block.map(|b| b.tags.clone()).unwrap_or_default();
    let page_title = note
        .map(|n| n.title.clone())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| paths::page_title(&task_ref.path).to_string());
    let dir = paths::dirname(&task_ref.path);
    let folder = (!dir.is_empty()).then(|| dir.to_string());
    let spent = match clock_ctx {
        Some((now_local, tz)) => task_spent_seconds(task, Some(now_local), tz),
        None => task.clocked_seconds,
    };
    let clocked_seconds = (spent > 0 || task.clock_start.is_some()).then_some(spent);
    let clock_running = task.clock_start.is_some().then_some(true);

    TaskItem {
        id: format!("{}#L{}", task_ref.path, task.line),
        text: task.text.clone(),
        done,
        status,
        section,
        due_label,
        due_date,
        scheduled_date,
        overdue: is_overdue.then_some(true),
        reminder_label,
        reminder_date,
        reminder_time,
        reminder_alarm,
        recurrence_label,
        priority,
        tags,
        page_id: task_ref.path.to_string(),
        page_title,
        folder,
        clocked_seconds,
        clock_running,
        dependency_id: None,
        depends_on: Vec::new(),
        blocked: None,
        blocking_count: None,
        dependency_missing: None,
        dependency_cycle: None,
    }
}

fn compute_task_counts(tasks: &[TaskItem]) -> TaskCounts {
    let mut counts = TaskCounts {
        all: tasks.len(),
        ..TaskCounts::default()
    };
    for t in tasks {
        if t.done {
            counts.done += 1;
        } else {
            counts.open += 1;
            if t.overdue.unwrap_or(false) {
                counts.overdue += 1;
            }
            if t.section == TaskSectionKey::Today {
                counts.today += 1;
            }
            if t.reminder_label.is_some() {
                counts.reminder += 1;
            }
        }
    }
    counts
}

fn parse_task_id(task_id: &str) -> Option<(String, usize)> {
    let (path, line_raw) = task_id.rsplit_once("#L")?;
    let line = line_raw.parse::<usize>().ok()?;
    let norm = paths::normalize(path);
    if norm.is_empty() {
        return None;
    }
    Some((norm, line))
}

fn resolve_due_input(raw: &str, now: &Now, locale: brulion_dates::UiLocale) -> Option<DateSpec> {
    if let Some(spec) = parse_date_spec(raw) {
        return Some(spec);
    }
    if raw.eq_ignore_ascii_case("today") {
        return Some(DateSpec::day(now.date()));
    }
    if raw.eq_ignore_ascii_case("tomorrow") {
        return add_days(now.date(), 1).map(DateSpec::day);
    }
    parse_natural_date(raw, now, Weekday::Monday, locale).map(|n| n.spec)
}

fn resolve_owning_task_line(index: &VaultIndex, path: &str, rem_line: usize) -> Option<usize> {
    let note = index.note(path)?;
    let mut b = block_at_line(note, rem_line)?;
    if let Some(task) = note.blocks[b].task.as_deref() {
        return Some(task.line);
    }
    while b < note.blocks.len() {
        let block = &note.blocks[b];
        if block.kind != BlockKind::ListItem || !block.text.trim().is_empty() {
            break;
        }
        let Some(p) = block.parent else { break };
        if p >= b {
            break;
        }
        let parent = &note.blocks[p];
        if parent.kind != BlockKind::ListItem {
            break;
        }
        if let Some(task) = parent.task.as_deref() {
            return Some(task.line);
        }
        b = p;
    }
    None
}

fn resolve_reminder_input(
    raw: &str,
    now: &Now,
    anchor_date: Option<Date>,
    locale: brulion_dates::UiLocale,
) -> Option<DateSpec> {
    if let Some(spec) = parse_date_spec(raw) {
        return Some(spec);
    }
    if let Some(time) = parse_clock_time(raw) {
        let date = if let Some(d) = anchor_date {
            d
        } else if time <= now.datetime.time() {
            add_days(now.date(), 1).unwrap_or_else(|| now.date())
        } else {
            now.date()
        };
        return Some(DateSpec::new(date, Some(time)));
    }
    parse_natural_date(raw, now, Weekday::Monday, locale).map(|n| n.spec)
}

fn section_headers(today: Date, language: UiLanguage) -> Vec<(TaskSectionKey, Option<String>)> {
    let locale = language.to_dates_locale();
    let year = i32::from(today.year());
    let today_label = Some(format_date_with_weekday(today, locale, year));
    let tomorrow_label = add_days(today, 1).map(|d| format_date_with_weekday(d, locale, year));
    let week_range = add_days(today, 2).zip(add_days(today, 7)).map(|(a, b)| {
        format!(
            "{} – {}",
            format_date_with_weekday(a, locale, year),
            format_date_with_weekday(b, locale, year)
        )
    });
    let later_label = add_days(today, 8).map(|d| {
        let prefix = match language {
            UiLanguage::Pl => "od",
            UiLanguage::En => "from",
            UiLanguage::De => "ab",
        };
        format!("{prefix} {}", format_date_with_weekday(d, locale, year))
    });
    vec![
        (TaskSectionKey::Overdue, None),
        (TaskSectionKey::Today, today_label),
        (TaskSectionKey::Tomorrow, tomorrow_label),
        (TaskSectionKey::ThisWeek, week_range),
        (TaskSectionKey::Later, later_label),
    ]
}

fn format_countdown(diff_secs: i64, language: UiLanguage) -> String {
    if diff_secs <= 60 {
        return match language {
            UiLanguage::Pl => "teraz",
            UiLanguage::En => "now",
            UiLanguage::De => "jetzt",
        }
        .to_string();
    }
    if diff_secs < 3600 {
        let mins = (diff_secs + 30) / 60;
        return match language {
            UiLanguage::Pl => format!("za {mins} min"),
            UiLanguage::En => format!("in {mins} min"),
            UiLanguage::De => format!("in {mins} Min."),
        };
    }
    if diff_secs < 86_400 {
        let hours = (diff_secs + 1800) / 3600;
        return match language {
            UiLanguage::Pl => format!("za {hours} godz."),
            UiLanguage::En => format!("in {hours}h"),
            UiLanguage::De => format!("in {hours} Std."),
        };
    }
    let days = (diff_secs + 43_200) / 86_400;
    match language {
        UiLanguage::Pl => format!("za {days} dni"),
        UiLanguage::En => format!("in {days}d"),
        UiLanguage::De => format!("in {days} Tagen"),
    }
}
