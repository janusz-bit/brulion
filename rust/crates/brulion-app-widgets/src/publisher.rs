//! `WidgetPublisher` (`src/app/widgets/widgetpublisher.h`): coordinates debounced and
//! lifecycle-driven widget snapshot publishing, midnight refreshes, app-lock redaction, and
//! draining/requeuing queued quick-add actions from Android widgets.

use std::rc::Rc;

use brulion_dates::{Weekday, ui_locale_or, weekday_of};
use brulion_qtjson::Value;

use crate::actions::{
    widget_action_block, widget_action_failed_message, widget_action_to_json, widget_actions,
    widget_actions_added_message,
};
use crate::host::WidgetHost;
use crate::snapshot::{
    SnapshotCaches, SnapshotOptions, build_snapshot, capture_days, empty_snapshot, locked_snapshot,
};

/// Debounce delay in milliseconds after workspace changes (`widgetpublisher.cpp`: 2000 ms).
pub const DEBOUNCE_MS: u64 = 2_000;

/// Number of upcoming daily notes precomputed for quick add (`widgetpublisher.cpp`: 7 days).
pub const CAPTURE_DAYS: i32 = 7;

/// Events emitted by [`WidgetPublisher`] for the host to drive timers and observe publishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublisherEvent {
    /// Start (or restart) the single-shot debounce timer for `delay_ms` ms, then call
    /// [`WidgetPublisher::fire_debounce`].
    DebounceStarted { delay_ms: u64 },
    /// Cancel any running debounce timer.
    DebounceStopped,
    /// Arm the single-shot midnight timer for `delay_ms` ms, then call
    /// [`WidgetPublisher::fire_midnight`].
    MidnightArmed { delay_ms: u64 },
    /// A notebook snapshot (possibly app-lock redacted) was handed to `host.update_widgets`.
    SnapshotPublished { placed: i32, locked: bool },
    /// An empty snapshot (`"vault": null`) was handed to `host.update_widgets`.
    EmptySnapshotPublished,
    /// Queued quick-add actions were processed.
    ActionsProcessed { added: usize, failed: usize },
    /// Upcoming reminders were re-sent after quick add wrote directly to `path`.
    RemindersResent { path: String },
}

/// Controller coordinating home-screen widget snapshots and quick-add inbox draining
/// (`brulion::widgets::WidgetPublisher`).
pub struct WidgetPublisher {
    host: Rc<dyn WidgetHost>,
    debounce_active: bool,
    midnight_delay_ms: u64,
    caches: Option<Rc<SnapshotCaches>>,
    events: Vec<PublisherEvent>,
}

impl std::fmt::Debug for WidgetPublisher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WidgetPublisher")
            .field("debounce_active", &self.debounce_active)
            .field("midnight_delay_ms", &self.midnight_delay_ms)
            .field("has_caches", &self.caches.is_some())
            .finish()
    }
}

impl WidgetPublisher {
    /// Creates a publisher over `host` and arms its initial midnight timer.
    pub fn new(host: Rc<dyn WidgetHost>) -> Self {
        let mut p = Self {
            host,
            debounce_active: false,
            midnight_delay_ms: 0,
            caches: None,
            events: Vec::new(),
        };
        p.arm_midnight();
        p
    }

    /// Drains all events emitted since the last call, in order.
    pub fn take_events(&mut self) -> Vec<PublisherEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn debounce_active(&self) -> bool {
        self.debounce_active
    }

    pub fn midnight_delay_ms(&self) -> u64 {
        self.midnight_delay_ms
    }

    /// Shared caches currently retained across publishes (`None` before first publish or after
    /// [`Self::publish_empty`]).
    pub fn caches(&self) -> Option<&Rc<SnapshotCaches>> {
        self.caches.as_ref()
    }

    // ---- host signal inputs ---------------------------------------------------------------------

    pub fn on_files_changed(&mut self) {
        self.schedule();
    }

    pub fn on_favorites_changed(&mut self) {
        self.schedule();
    }

    pub fn on_recent_pages_changed(&mut self) {
        self.schedule();
    }

    pub fn on_config_changed(&mut self) {
        self.schedule();
    }

    pub fn on_language_changed(&mut self) {
        self.schedule();
    }

    pub fn on_app_lock_changed(&mut self) {
        self.schedule();
    }

    pub fn on_reminders_settings_changed(&mut self) {
        self.schedule();
    }

    /// Called when `WorkspaceReminders::doneTarget` changes: publishes immediately and drains
    /// queued quick-add actions if a target notebook is ready.
    pub fn on_done_target_changed(&mut self) {
        if self.host.done_target().is_empty() {
            return;
        }
        self.publish();
        self.take_actions();
    }

    /// Called when `AppController::status` changes: publishes an empty snapshot on `"onboarding"`.
    pub fn on_app_status_changed(&mut self, status: &str) {
        if status == "onboarding" {
            self.publish_empty();
        }
    }

    /// Called when the application leaves the active foreground state: flushes any pending
    /// debounced publish immediately so the home screen sees fresh data.
    pub fn on_application_inactive(&mut self) {
        if self.debounce_active {
            self.publish();
        }
    }

    /// Called when the platform bridge reports newly queued quick-add actions.
    pub fn on_widget_actions_queued(&mut self) {
        self.take_actions();
    }

    /// Called when quick add wrote a note directly on disk: re-hands upcoming reminders to the OS
    /// so any provisional reminder yields to the app's authoritative set.
    pub fn on_widget_note_written(&mut self, path: &str) {
        self.host.resend_upcoming_reminders();
        self.events.push(PublisherEvent::RemindersResent {
            path: path.to_owned(),
        });
    }

    // ---- timer callbacks ------------------------------------------------------------------------

    /// Called by the host when the debounce timer expires.
    pub fn fire_debounce(&mut self) {
        self.publish();
    }

    /// Called by the host when the midnight timer expires: publishes for the new day and re-arms
    /// the midnight timer.
    pub fn fire_midnight(&mut self) {
        self.publish();
        self.arm_midnight();
    }

    // ---- core operations ------------------------------------------------------------------------

    /// Schedules a debounced publish (`DEBOUNCE_MS`) if a target notebook is active.
    pub fn schedule(&mut self) {
        if !self.host.done_target().is_empty() {
            self.debounce_active = true;
            self.events.push(PublisherEvent::DebounceStarted {
                delay_ms: DEBOUNCE_MS,
            });
        }
    }

    /// Builds and publishes a snapshot for the active target notebook (no-op if none is ready).
    pub fn publish(&mut self) {
        self.stop_debounce();
        if self.host.done_target().is_empty() {
            return;
        }
        let Some(planning_host) = self.host.planning_host() else {
            return;
        };
        let language = self.host.language();
        let now = self.host.now();
        let mut options = SnapshotOptions::new(now.datetime);
        options.locale = language.clone();
        options.vault_name = self.host.vault_name();
        options.favorites = self.host.favorites();
        options.recent = self.host.recent_pages();
        options.reminders = self.host.reminders_enabled();

        let ui_locale = ui_locale_or(&language);
        let has_vault = self.host.with_vault_mut(&mut |vault| {
            options.week_start =
                weekday_of(i32::from(vault.config().week_starts_on)).unwrap_or(Weekday::Monday);
            options.vault_id = vault.id().to_owned();
            options.vault_root = brulion_qt::clean_path(vault.root_path());
            options.capture_days = capture_days(vault, now.date(), CAPTURE_DAYS, &now, ui_locale);
        });
        if !has_vault {
            return;
        }

        let caches = self
            .caches
            .get_or_insert_with(SnapshotCaches::create)
            .clone();
        options.caches = Some(caches);

        let snapshot = build_snapshot(planning_host, &options);
        let locked = self.host.hides_widgets();
        let payload = if locked {
            locked_snapshot(&snapshot)
        } else {
            snapshot
        };
        let placed = self.host.update_widgets(payload);
        self.events
            .push(PublisherEvent::SnapshotPublished { placed, locked });
    }

    /// Publishes an empty snapshot (`"vault": null`) and drops retained incremental caches.
    pub fn publish_empty(&mut self) {
        self.stop_debounce();
        self.caches = None;
        let language = self.host.language();
        let snap = empty_snapshot(self.host.system_now(), &language);
        self.host.update_widgets(snap);
        self.events.push(PublisherEvent::EmptySnapshotPublished);
    }

    /// Drains queued quick-add actions for the active notebook, appends each non-blank block to
    /// today's journal, requeues any failed writes, and shows translated toasts.
    pub fn take_actions(&mut self) {
        let vault = self.host.done_target();
        if vault.is_empty() {
            return;
        }
        let raw = self.host.take_widget_actions(&vault);
        let actions = widget_actions(&raw);
        if actions.is_empty() {
            return;
        }
        let mut added: usize = 0;
        let mut failed: Vec<Value> = Vec::new();
        for action in &actions {
            let block = widget_action_block(action);
            if block.is_empty() {
                continue;
            }
            if self.host.append_journal_blocks(&block).is_empty() {
                failed.push(Value::Object(widget_action_to_json(action)));
                self.host
                    .toast(&widget_action_failed_message(&action.text), "error");
            } else {
                added += 1;
            }
        }
        let failed_count = failed.len();
        self.host.requeue_widget_actions(failed);
        if added > 0 {
            self.host
                .toast(&widget_actions_added_message(added as i32), "success");
        }
        self.events.push(PublisherEvent::ActionsProcessed {
            added,
            failed: failed_count,
        });
    }

    fn stop_debounce(&mut self) {
        if self.debounce_active {
            self.debounce_active = false;
            self.events.push(PublisherEvent::DebounceStopped);
        }
    }

    fn arm_midnight(&mut self) {
        let now = self.host.system_now();
        let elapsed_today_ms = i64::from(now.hour()) * 3_600_000
            + i64::from(now.minute()) * 60_000
            + i64::from(now.second()) * 1_000
            + i64::from(now.subsec_nanosecond() / 1_000_000);
        // Target is 00:00:05 of the next day, clamped to [1 s, 24 h].
        let target_ms = 24 * 3_600_000 + 5_000;
        let delay = (target_ms - elapsed_today_ms).clamp(1_000, 24 * 3_600_000) as u64;
        self.midnight_delay_ms = delay;
        self.events
            .push(PublisherEvent::MidnightArmed { delay_ms: delay });
    }
}
