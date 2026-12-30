//! Tasks, calendar ranges, reminders snoozing/completion, and runtime notifications.

use brulion_dates::{clock_time, iso_date};
use brulion_markdown::{BlockKind, TaskStatus, set_task_status};
use brulion_notebook::dialect_config;
use brulion_reminders::ScheduledNotification;
use brulion_vault::ChangeSource;
use jiff::tz::TimeZone;
use serde_json::Value as JsonValue;

use crate::methods::rpc_method;
use crate::planning::{
    PlanningContext, add_task_item, build_calendar_range, build_tasks_list,
    build_tasks_time_summary, delete_task_query, list_saved_task_queries, next_upcoming_reminder,
    save_task_query, toggle_task_item, update_task_item,
};
use crate::protocol::{
    CalendarRangeParams, DestinationKind, MAX_SNOOZE_MINUTES, MIN_SNOOZE_MINUTES, NavigateTarget,
    NotificationItem, NotificationKind, NotificationsListResult, NotificationsMarkAllReadResult,
    RemindersDismissMissedParams, RemindersDismissMissedResult, RemindersSnoozeParams,
    RemindersSnoozeResult, RpcError, ShellEvent, TasksAddParams, TasksDeleteQueryParams,
    TasksListParams, TasksSaveQueryParams, TasksTimeSummaryParams, TasksToggleParams,
    TasksUpdateParams, UpcomingReminder, VaultChangeReason,
};
use crate::workspace_tools::{NotificationFeedContext, build_notifications_list};

use super::*;

/// Where the reminder of a fired notification stands now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FoundReminder {
    /// 0-based line of the reminder token.
    line: usize,
    /// 0-based first line of the task the reminder belongs to (`None`: not on a task).
    task_line: Option<usize>,
}

/// Finds again, in the current `content` of its note, the reminder a fired `notification` stands
/// for. The notification remembers the line it had when it fired, but notes change before the
/// user taps "Done" or "Snooze" (typing, sync, quick capture, an agent): a line added above makes
/// the remembered line hold a neighbour.
///
/// A reminder is the one when the notification id — a hash of the note's path, the time and the
/// block text, exactly as the scheduler made it — comes out the same, and (a recurring series
/// has many times) a one-off reminder is at the notification's time. Of several such reminders
/// the one still on the remembered line wins, else the nearest one; two equally near are
/// ambiguous. `None`: no such reminder (the task was deleted, rewritten or moved), so nothing
/// may be changed.
pub(super) fn locate_fired_reminder(
    path: &str,
    content: &str,
    config: &brulion_markdown::VaultConfig,
    time_zone: &TimeZone,
    notification: &ScheduledNotification,
) -> Option<FoundReminder> {
    let note = brulion_markdown::parse::parse_note(path, content, config, time_zone);
    let at = &notification.at;
    let mut found: Vec<FoundReminder> = Vec::new();
    for (i, block) in note.blocks.iter().enumerate() {
        for r in &block.reminders {
            // The text the scheduler hashed: a bare "- ⏰" bullet belongs to its parent item.
            let mut text = r.text.clone();
            let mut task = block.task.clone();
            let mut b = i;
            while task.is_none() && text.trim().is_empty() {
                let current = &note.blocks[b];
                let Some(p) = current.parent else { break };
                if current.kind != BlockKind::ListItem || p >= b {
                    break;
                }
                let parent = &note.blocks[p];
                if parent.kind != BlockKind::ListItem {
                    break;
                }
                text = parent.text.to_string();
                task = parent.task.clone();
                b = p;
            }
            if brulion_reminders::notification_id(path, at, &text, time_zone) != notification.id {
                continue;
            }
            let at_time =
                r.at.time
                    .is_none_or(|t| t.hour() == at.hour() && t.minute() == at.minute());
            if r.recurrence.is_empty() && !(r.at.date == at.date() && at_time) {
                continue;
            }
            found.push(FoundReminder {
                line: r.line,
                task_line: task.map(|t| t.line),
            });
        }
    }
    if let Some(same) = found.iter().find(|f| f.line == notification.line) {
        return Some(*same);
    }
    let distance = |f: &FoundReminder| f.line.abs_diff(notification.line);
    found.sort_by_key(distance);
    match found.as_slice() {
        [] => None,
        [only] => Some(*only),
        [first, second, ..] => (distance(first) < distance(second)).then_some(*first),
    }
}

impl AppShell {
    /// Compute the next upcoming reminder/alarm in the open vault (if any).
    pub fn current_upcoming_reminder(&mut self) -> Option<UpcomingReminder> {
        let ctx = self.planning_context();
        let open = self.open.as_mut()?;
        next_upcoming_reminder(&mut open.vault, &open.index, &mut self.sessions, &ctx)
    }

    /// Snooze the reminder at `line` (0-based) of vault-relative `path` by `minutes` from now
    /// (local wall-clock time, clamped to `1..=120`), persisting the pure Markdown edit, refreshing
    /// the index & any open editor session, and emitting [`ShellEvent::VaultChanged`].
    pub fn snooze_reminder_at(
        &mut self,
        path: &str,
        line: usize,
        minutes: i32,
    ) -> Result<bool, RpcError> {
        self.snooze_reminder_checked(path, line, minutes, None)
    }

    /// Snooze the reminder a fired `notification` stands for (its note, its line when it fired),
    /// as [`AppShell::snooze_reminder_at`] does — but only after finding that reminder again by
    /// the notification's identity ([`locate_fired_reminder`]): when lines were added or removed
    /// above it since it fired, its new line is used, and when it is gone (deleted, rewritten,
    /// moved to another time or already snoozed) nothing is written and `Ok(false)` is returned.
    pub fn snooze_reminder_for(
        &mut self,
        notification: &ScheduledNotification,
        minutes: i32,
    ) -> Result<bool, RpcError> {
        self.snooze_reminder_checked(
            &notification.path,
            notification.line,
            minutes,
            Some(notification),
        )
    }

    pub(super) fn snooze_reminder_checked(
        &mut self,
        path: &str,
        line: usize,
        minutes: i32,
        fired: Option<&ScheduledNotification>,
    ) -> Result<bool, RpcError> {
        let norm = normalize_page_id(path)?;
        let clamped = minutes.clamp(MIN_SNOOZE_MINUTES, MAX_SNOOZE_MINUTES);
        let now_zoned = brulion_reminders::local(self.clock.now_local(), &self.time_zone)
            .ok_or_else(|| RpcError::internal("Cannot resolve local wall-clock time"))?;
        let new_at = now_zoned
            .checked_add(jiff::SignedDuration::from_secs(i64::from(clamped) * 60))
            .map_err(|e| RpcError::internal(format!("Cannot compute snoozed time: {e}")))?;
        let tz = self.time_zone.clone();

        let (changed, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let content = read_utf8_for_edit(&mut open.vault, &norm)?;
            let line = match fired {
                None => Some(line),
                Some(n) => {
                    let config = dialect_config(open.vault.config());
                    locate_fired_reminder(&norm, &content, &config, &tz, n).map(|found| found.line)
                }
            };
            let updated = match line {
                Some(line) => brulion_reminders::snooze_reminder(&content, line, &new_at, &tz),
                None => content.clone(),
            };
            if updated == content {
                (false, open.vault.root_path().to_string())
            } else {
                if !open.vault.write_text(&norm, &updated, ChangeSource::User) {
                    return Err(RpcError::io(open.vault.error_string().to_string()));
                }
                open.sync_events();
                if let Some(session) = self.sessions.get_mut(&norm) {
                    session.sync_from_source(&updated);
                }
                (true, open.vault.root_path().to_string())
            }
        };

        if changed {
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Tasks,
            });
        }
        Ok(changed)
    }

    /// Mark the task at `task_line` (0-based) of vault-relative `path` done (recording `✅ day`,
    /// defaulting to local today), persisting the pure Markdown edit, refreshing the index & any
    /// open editor session, and emitting [`ShellEvent::VaultChanged`].
    pub fn complete_task_at(
        &mut self,
        path: &str,
        task_line: usize,
        day: Option<jiff::civil::Date>,
    ) -> Result<bool, RpcError> {
        self.complete_task_checked(path, task_line, day, None)
    }

    /// Mark done the task a fired `notification` belongs to, as [`AppShell::complete_task_at`]
    /// does — but only after finding its reminder again by the notification's identity
    /// ([`locate_fired_reminder`]): when lines were added or removed above the task since the
    /// reminder fired, the task's new line is used, and when it is gone (deleted, rewritten or
    /// moved to another time) nothing is written and `Ok(false)` is returned.
    pub fn complete_task_for_reminder(
        &mut self,
        notification: &ScheduledNotification,
        day: Option<jiff::civil::Date>,
    ) -> Result<bool, RpcError> {
        let line = notification.task_line.unwrap_or(notification.line);
        self.complete_task_checked(&notification.path, line, day, Some(notification))
    }

    pub(super) fn complete_task_checked(
        &mut self,
        path: &str,
        task_line: usize,
        day: Option<jiff::civil::Date>,
        fired: Option<&ScheduledNotification>,
    ) -> Result<bool, RpcError> {
        let norm = normalize_page_id(path)?;
        let effective_day = day.unwrap_or_else(|| self.clock.now_local().date());

        let (changed, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let content = read_utf8_for_edit(&mut open.vault, &norm)?;
            let task_line = match fired {
                None => Some(task_line),
                Some(n) => {
                    let config = dialect_config(open.vault.config());
                    locate_fired_reminder(&norm, &content, &config, &self.time_zone, n)
                        .map(|found| found.task_line.unwrap_or(found.line))
                }
            };
            let updated = match task_line {
                Some(line) => set_task_status(&content, line, TaskStatus::Done, effective_day),
                None => content.clone(),
            };
            if updated == content {
                (false, open.vault.root_path().to_string())
            } else {
                if !open.vault.write_text(&norm, &updated, ChangeSource::User) {
                    return Err(RpcError::io(open.vault.error_string().to_string()));
                }
                open.sync_events();
                if let Some(session) = self.sessions.get_mut(&norm) {
                    session.sync_from_source(&updated);
                }
                (true, open.vault.root_path().to_string())
            }
        };

        if changed {
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Tasks,
            });
        }
        Ok(changed)
    }

    /// Record a native runtime notification (such as a fired desktop reminder or alarm) in the
    /// in-app Notification Center feed.
    pub fn record_runtime_notification(
        &mut self,
        id: String,
        kind: NotificationKind,
        title: String,
        body: String,
        page_id: Option<String>,
    ) {
        let timestamp = format!(
            "{} {}",
            iso_date(self.clock.now_local().date()),
            clock_time(self.clock.now_local().time())
        );
        let target = page_id.map(|pid| NavigateTarget {
            destination: DestinationKind::Page,
            page_id: Some(pid),
            ..NavigateTarget::destination(DestinationKind::Page)
        });
        self.push_runtime_notification(NotificationItem {
            id,
            kind,
            title,
            body,
            timestamp,
            read: false,
            target,
        });
    }

    pub(super) fn notifications_list(&mut self) -> NotificationsListResult {
        let planning = self.planning_context();
        let feed = NotificationFeedContext {
            planning: &planning,
            agent_threads: &self.agent_threads,
            runtime_notifications: &self.runtime_notifications,
            read_ids: &self.read_notification_ids,
        };
        let result = {
            let open_vault = self.open.as_mut().map(|o| (&mut o.vault, &o.index));
            build_notifications_list(open_vault, &feed)
        };
        if let Some(open) = self.open.as_mut() {
            open.sync_events();
        }
        result
    }

    pub(super) fn notifications_mark_all_read(&mut self) -> NotificationsMarkAllReadResult {
        let current = self.notifications_list();
        for item in current.items {
            self.read_notification_ids.insert(item.id);
        }
        for item in &mut self.runtime_notifications {
            item.read = true;
        }
        NotificationsMarkAllReadResult { unread_count: 0 }
    }

    pub(super) fn push_runtime_notification(&mut self, item: NotificationItem) {
        self.runtime_notifications.push(item);
        if self.runtime_notifications.len() > 50 {
            let overflow = self.runtime_notifications.len() - 50;
            self.runtime_notifications.drain(..overflow);
        }
    }

    pub(super) fn planning_context(&self) -> PlanningContext {
        let (waiting_agents_count, _) = self.agent_counts();
        PlanningContext {
            now_local: self.clock.now_local(),
            tz: self.time_zone.clone(),
            language: self.settings.language,
            waiting_agents_count,
        }
    }

    pub(super) fn dispatch_planning_reminders(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "tasks.list" => {
                let p: TasksListParams =
                    parse_optional_params::<rpc_method::TasksList>(method, params)?;
                let now_local = self.clock.now_local();
                let today = now_local.date();
                let language = self.settings.language;
                let tz = self.time_zone.clone();
                let open = self.require_vault()?;
                reply::<rpc_method::TasksList>(
                    method,
                    build_tasks_list(&open.index, &p, today, language, Some((now_local, &tz))),
                )
            }
            "tasks.toggle" => {
                let p: TasksToggleParams = parse_params::<rpc_method::TasksToggle>(method, params)?;
                let ctx = self.planning_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let vault_path = open.vault.root_path().to_string();
                let result = toggle_task_item(
                    &mut open.vault,
                    &mut open.index,
                    &mut self.sessions,
                    &p,
                    &ctx,
                )?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Tasks,
                });
                reply::<rpc_method::TasksToggle>(method, result)
            }
            "tasks.add" => {
                let p: TasksAddParams = parse_params::<rpc_method::TasksAdd>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = add_task_item(&mut notes, &p, &ctx)?;
                let warning = notes.warning;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Tasks,
                });
                self.warn(warning);
                reply::<rpc_method::TasksAdd>(method, result)
            }
            "tasks.update" => {
                let p: TasksUpdateParams = parse_params::<rpc_method::TasksUpdate>(method, params)?;
                let ctx = self.planning_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let vault_path = open.vault.root_path().to_string();
                let result = update_task_item(
                    &mut open.vault,
                    &mut open.index,
                    &mut self.sessions,
                    &p,
                    &ctx,
                )?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Tasks,
                });
                reply::<rpc_method::TasksUpdate>(method, result)
            }
            "tasks.timeSummary" => {
                let p: TasksTimeSummaryParams =
                    parse_optional_params::<rpc_method::TasksTimeSummary>(method, params)?;
                let ctx = self.planning_context();
                let open = self.require_vault()?;
                reply::<rpc_method::TasksTimeSummary>(
                    method,
                    build_tasks_time_summary(&open.index, &p, &ctx),
                )
            }
            "tasks.savedQueries" => {
                let open = self.require_vault()?;
                reply::<rpc_method::TasksSavedQueries>(method, list_saved_task_queries(&open.vault))
            }
            "tasks.saveQuery" => {
                let p: TasksSaveQueryParams =
                    parse_params::<rpc_method::TasksSaveQuery>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::TasksSaveQuery>(method, save_task_query(&mut open.vault, &p)?)
            }
            "tasks.deleteQuery" => {
                let p: TasksDeleteQueryParams =
                    parse_params::<rpc_method::TasksDeleteQuery>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::TasksDeleteQuery>(
                    method,
                    delete_task_query(&mut open.vault, &p)?,
                )
            }
            "calendar.range" => {
                let p: CalendarRangeParams =
                    parse_params::<rpc_method::CalendarRange>(method, params)?;
                let today = self.clock.now_local().date();
                let open = self.require_vault()?;
                reply::<rpc_method::CalendarRange>(
                    method,
                    build_calendar_range(&open.index, &p, today)?,
                )
            }
            "notifications.list" => {
                reply::<rpc_method::NotificationsList>(method, self.notifications_list())
            }
            "notifications.markAllRead" => reply::<rpc_method::NotificationsMarkAllRead>(
                method,
                self.notifications_mark_all_read(),
            ),
            "reminders.snooze" => {
                let p: RemindersSnoozeParams =
                    parse_params::<rpc_method::RemindersSnooze>(method, params)?;
                let snoozed = self.snooze_reminder_at(&p.page_id, p.line, p.minutes)?;
                reply::<rpc_method::RemindersSnooze>(method, RemindersSnoozeResult { snoozed })
            }
            "reminders.dismissMissed" => {
                let p: RemindersDismissMissedParams =
                    parse_optional_params::<rpc_method::RemindersDismissMissed>(method, params)?;
                let now_local = self.clock.now_local();
                let language = self.settings.language;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let dismissed = crate::editor_views_m6b::dismiss_journal_missed_reminders(
                    &mut open.vault,
                    &open.index,
                    now_local,
                    language,
                    p.id.as_deref(),
                    p.ids.as_deref(),
                );
                reply::<rpc_method::RemindersDismissMissed>(
                    method,
                    RemindersDismissMissedResult { dismissed },
                )
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}
