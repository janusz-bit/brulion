//! Journal stream, tasks aggregation/mutation, reminders, and calendar range views backed by
//! `brulion-index`, `brulion-reminders`, `brulion-dates`, `brulion-markdown`, and
//! `brulion-notebook`.

use std::collections::HashMap;

use brulion_dates::{
    Date, DateSpec, Now, Weekday, add_days, clock_time, days_to, format_date_short,
    format_date_with_weekday, format_human, format_recurrence, iso_date, long_date,
    parse_clock_time, parse_date_spec, parse_iso_date, parse_natural_date, parse_recurrence,
};
use brulion_index::{TaskRef, VaultIndex};
use brulion_markdown::{Priority, TaskStatus, set_task_status, toggle_task, tokens};
use brulion_notebook::{append_block, ensure_journal, journal_file_for};
use brulion_reminders::{CalendarKind, calendar_items, local, upcoming_notifications};
use brulion_text::fold_key;
use brulion_util::paths;
use brulion_vault::{ChangeSource, Vault};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::editor::PageEditorSession;
use crate::protocol::{
    CalendarItem, CalendarItemKind, CalendarRangeParams, CalendarRangeResult, JournalDay,
    JournalListParams, JournalListResult, RpcError, TaskCounts, TaskFilter, TaskItem,
    TaskMutationResult, TaskPriority, TaskSection, TaskSectionKey, TasksAddParams, TasksListParams,
    TasksListResult, TasksToggleParams, TodaySummary, UiLanguage, UpcomingReminder,
};
use crate::vault_ops::sync_vault_events;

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
    let picked = upcoming
        .notifications
        .iter()
        .find(|n| n.alarm)
        .or_else(|| upcoming.notifications.first())?;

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

    // `VaultIndex::journals()` is sorted newest-first (`journal_cmp`).
    let mut days: Vec<JournalDay> = Vec::new();
    let mut has_today = false;

    for j in journals.iter() {
        if let Some(cutoff) = before
            && j.date >= cutoff
        {
            continue;
        }
        if j.date == today {
            has_today = true;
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
        });
    }

    // Always expose today's entry at the top of the unfiltered journal stream even before its first
    // edit writes the daily note file to disk.
    if !has_today && before.is_none_or(|cutoff| today < cutoff) {
        let today_path = journal_file_for(vault, today);
        days.insert(
            0,
            JournalDay {
                date: iso_date(today),
                page_id: today_path,
                heading: long_date(today, locale),
                short_date: format_date_short(today, locale, Some(i32::from(today.year()))),
                is_today: true,
                blocks: Vec::new(),
            },
        );
    }

    days.sort_by(|a, b| b.date.cmp(&a.date));
    days.truncate(limit);

    let all_tasks = collect_task_items(index, today, ctx.language);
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

/// Build the `tasks.list` response grouped into `overdue`, `today`, `tomorrow`, `thisWeek`,
/// `later` relative to `ctx.now_local.date()`.
pub fn build_tasks_list(
    index: &VaultIndex,
    params: &TasksListParams,
    today: Date,
    language: UiLanguage,
) -> TasksListResult {
    let all_tasks = collect_task_items(index, today, language);
    let counts = compute_task_counts(&all_tasks);

    let filter = params.filter.unwrap_or(TaskFilter::All);
    let folded_query = params
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(fold_key);

    let filtered: Vec<TaskItem> = all_tasks
        .into_iter()
        .filter(|item| {
            let filter_ok = match filter {
                TaskFilter::Done => item.done,
                TaskFilter::All => !item.done,
                TaskFilter::Overdue => !item.done && item.overdue.unwrap_or(false),
                TaskFilter::Today => !item.done && item.section == TaskSectionKey::Today,
                TaskFilter::Reminder => !item.done && item.reminder_label.is_some(),
            };
            if !filter_ok {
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
        .collect();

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
                date_range,
                items,
            });
        }
    }

    TasksListResult { sections, counts }
}

/// Toggle or explicitly set a task's completion status in its owning Markdown file, re-index, and
/// return the updated [`TaskItem`] + fresh [`TaskCounts`].
pub fn toggle_task_item(
    vault: &mut Vault,
    index: &mut VaultIndex,
    sessions: &mut HashMap<String, PageEditorSession>,
    params: &TasksToggleParams,
    today: Date,
    language: UiLanguage,
) -> Result<TaskMutationResult, RpcError> {
    let (path, line) = parse_task_id(&params.task_id)
        .ok_or_else(|| RpcError::not_found(format!("Task not found: {}", params.task_id)))?;
    let content = vault
        .read_text(&path)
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

    let all_tasks = collect_task_items(index, today, language);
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
    vault: &mut Vault,
    index: &mut VaultIndex,
    sessions: &mut HashMap<String, PageEditorSession>,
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

    let target_path = match params.page_id.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => {
            let norm = paths::normalize(raw);
            if !vault.exists(&norm) {
                return Err(RpcError::not_found(format!("Page not found: {norm}")));
            }
            norm
        }
        _ => {
            let target_day = params
                .journal_date
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(parse_iso_date)
                .unwrap_or(today);
            let ensured = ensure_journal(vault, target_day, &now, locale, ChangeSource::User);
            if ensured.path.is_empty() {
                return Err(RpcError::io(if ensured.error.is_empty() {
                    "Unable to ensure target journal".to_string()
                } else {
                    ensured.error
                }));
            }
            sync_vault_events(vault, index);
            ensured.path
        }
    };

    let mut line = format!("- [ ] {text}");
    if let Some(raw_due) = params
        .due
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(spec) = resolve_due_input(raw_due, &now, locale)
    {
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
        && let Some(spec) = resolve_reminder_input(raw_rem, &now, locale)
    {
        line.push(' ');
        line.push_str(if params.alarm {
            tokens::ALARM
        } else {
            tokens::REMINDER
        });
        line.push(' ');
        line.push_str(&spec.to_string());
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

    let existing = vault.read_text(&target_path).unwrap_or_default();
    let updated = append_block(&existing, &line);
    if !vault.write_text(&target_path, &updated, ChangeSource::User) {
        return Err(RpcError::io(vault.error_string().to_string()));
    }
    sync_vault_events(vault, index);
    if let Some(session) = sessions.get_mut(&target_path) {
        session.sync_from_source(&updated);
    }

    let all_tasks = collect_task_items(index, today, ctx.language);
    let counts = compute_task_counts(&all_tasks);
    let added = all_tasks
        .iter()
        .rev()
        .find(|t| t.page_id == target_path)
        .cloned()
        .ok_or_else(|| RpcError::internal("Newly added task was not indexed"))?;

    Ok(TaskMutationResult {
        task: added,
        counts,
    })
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
    let items: Vec<CalendarItem> = raw_items
        .into_iter()
        .enumerate()
        .map(|(idx, item)| {
            let done = item
                .status
                .map(|st| matches!(st, TaskStatus::Done | TaskStatus::Cancelled));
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
            CalendarItem {
                id: format!("cal-{date_str}-{idx}"),
                date: date_str,
                time: item.time.map(clock_time),
                title: item.title.to_string(),
                kind,
                page_id: Some(item.path.to_string()),
                done,
            }
        })
        .collect();

    Ok(CalendarRangeResult {
        start: params.start.clone(),
        end: params.end.clone(),
        today: iso_date(today),
        items,
    })
}

fn collect_task_items(index: &VaultIndex, today: Date, language: UiLanguage) -> Vec<TaskItem> {
    let locale = language.to_dates_locale();
    let tasks = index.tasks();
    let mut out = Vec::with_capacity(tasks.len());
    for task_ref in tasks.iter() {
        out.push(project_task_ref(index, task_ref, today, locale));
    }
    out
}

fn project_task_ref(
    index: &VaultIndex,
    task_ref: &TaskRef,
    today: Date,
    locale: brulion_dates::UiLocale,
) -> TaskItem {
    let task = &task_ref.task;
    let done = matches!(task.status, TaskStatus::Done | TaskStatus::Cancelled);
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

    let note = index.note(&task_ref.path);
    let block = note.and_then(|n| n.blocks.get(task_ref.block));
    let reminder_label = block.and_then(|b| b.reminders.first()).map(|r| {
        if let Some(t) = r.at.time
            && r.at.date == today
        {
            clock_time(t)
        } else {
            format_human(&r.at, locale, Some(today))
        }
    });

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

    TaskItem {
        id: format!("{}#L{}", task_ref.path, task.line),
        text: task.text.clone(),
        done,
        section,
        due_label,
        overdue: is_overdue.then_some(true),
        reminder_label,
        recurrence_label,
        priority,
        tags,
        page_id: task_ref.path.to_string(),
        page_title,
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

fn resolve_reminder_input(
    raw: &str,
    now: &Now,
    locale: brulion_dates::UiLocale,
) -> Option<DateSpec> {
    if let Some(spec) = parse_date_spec(raw) {
        return Some(spec);
    }
    if let Some(time) = parse_clock_time(raw) {
        return Some(DateSpec::new(now.date(), Some(time)));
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
