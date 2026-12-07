//! Workspace reminders controller (`src/app/shell/workspacereminders.h/.cpp`): owns
//! [`brulion_reminders::ReminderScheduler`] over the open vault's index and local store, stamps
//! notifications with the vault id, hides note text when the app lock asks, exposes missed and
//! upcoming lists, snoozes and completes tasks via compare-and-swap writes, and translates
//! countdowns and errors.

use std::sync::Arc;

use brulion_dates::{
    Date, DateSpec, Time, TimeZone, UiLocale, format_human, iso_date, parse_iso_date, ui_language,
    ui_locale_or,
};
use brulion_index::VaultIndex;
use brulion_markdown::{TaskStatus, set_task_status};
use brulion_qt::{left, time_from_hh_mm};
use brulion_qtjson::Object;
use brulion_reminders::{
    DEFAULT_RING_MINUTES, ExtraSource, NotificationSink, ReminderScheduler, ScheduledNotification,
    SchedulerEnv, SchedulerEvent, local, notifications_between, snooze_reminder, without_note_text,
};
use brulion_tr::tr;
use brulion_vault::{ChangeSource, Vault, WriteOutcome};
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

/// Prefix of calendar event VALARM notification paths (`caldav::EventNotificationPrefix`).
pub const EVENT_NOTIFICATION_PREFIX: &str = "calendar:";
/// Prefix of provisional notifications armed by Android widgets while the app is closed.
pub const PROVISIONAL_ID_PREFIX: &str = "widget:";
/// Maximum upcoming reminders exposed to the UI.
pub const MAX_UPCOMING: usize = 20;

const TEST_ID: &str = "brulion-test";
const TEST_NATIVE_ID: i32 = 2_000_000_001;
const REST_NATIVE_ID: i32 = 2_000_000_002;

/// Clock closure returning the current zoned wall-clock time.
pub type RemindersClock = Arc<dyn Fn() -> ZonedDateTime>;

/// One reminder notification row formatted for the UI (`WorkspaceReminders::toMap`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotificationRow {
    pub id: String,
    pub title: String,
    pub body: String,
    /// Local wall-clock time as `"YYYY-MM-DD HH:mm"`.
    pub at: String,
    /// Human-readable relative/short time, e.g. `"today 09:00"`.
    pub when: String,
    pub alarm: bool,
    /// Vault path (`""` for calendar event alarms).
    pub path: String,
    /// 0-based line of the reminder token.
    pub line: usize,
    /// Whether the reminder is attached to an open task ("Done" can complete it).
    pub task: bool,
    /// Whether this notification is a calendar event VALARM.
    pub event: bool,
}

/// Formatted status of Android's last background check (`backgroundCheckStatus`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BackgroundCheckInfo {
    pub at: String,
    pub when: String,
    pub ok: bool,
    pub applied: bool,
    pub reminders: i32,
    pub sync: String,
    pub error: String,
}

/// Navigation target requested when opening a missed reminder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReminderRoute {
    Calendar { date: String },
    Page { path: String, line: usize },
}

/// Signals emitted by [`WorkspaceReminders`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemindersEvent {
    SettingsChanged,
    RunningChanged,
    MissedChanged,
    UpcomingChanged,
    SinkChanged,
    Fired(NotificationRow),
    NavigationRequested(ReminderRoute),
    ErrorOccurred(String),
    TaskCompleted(String),
    DoneTargetChanged,
}

/// Borrowed workspace resources passed into [`WorkspaceReminders`] operations.
pub struct RemindersEnv<'a> {
    pub vault: Option<&'a mut Vault>,
    pub index: Option<&'a mut VaultIndex>,
    pub sink: Option<&'a mut dyn NotificationSink>,
}

impl std::fmt::Debug for RemindersEnv<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemindersEnv")
            .field("has_vault", &self.vault.is_some())
            .field("has_index", &self.index.is_some())
            .field("has_sink", &self.sink.is_some())
            .finish()
    }
}

/// Adapter implementing [`NotificationSink`] that stamps `vault` and optionally hides note text.
struct ProxySink<'a, 's> {
    target: Option<&'a mut (dyn NotificationSink + 's)>,
    vault_id: String,
    hide_text: bool,
    locale: UiLocale,
}

impl ProxySink<'_, '_> {
    fn shown(&self, n: &ScheduledNotification) -> ScheduledNotification {
        let mut out = if self.hide_text {
            without_note_text(n, self.locale)
        } else {
            n.clone()
        };
        out.vault = self.vault_id.clone();
        out
    }
}

impl NotificationSink for ProxySink<'_, '_> {
    fn fires_when_closed(&self) -> bool {
        self.target.as_ref().is_some_and(|t| t.fires_when_closed())
    }

    fn schedule(&mut self, notifications: &[ScheduledNotification]) {
        let stamped: Vec<ScheduledNotification> =
            notifications.iter().map(|n| self.shown(n)).collect();
        if let Some(target) = self.target.as_deref_mut() {
            target.schedule(&stamped);
        }
    }

    fn show_now(&mut self, notification: &ScheduledNotification) {
        let stamped = self.shown(notification);
        if let Some(target) = self.target.as_deref_mut() {
            target.show_now(&stamped);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditResult {
    Written,
    Gone,
    Unchanged,
    Failed,
}

fn with_id(list: &[ScheduledNotification], id: &str) -> Option<ScheduledNotification> {
    list.iter().find(|n| n.id == id).cloned()
}

fn format_yyyy_mm_dd_hh_mm(t: &ZonedDateTime) -> String {
    format!("{} {:02}:{:02}", iso_date(t.date()), t.hour(), t.minute())
}

fn parse_yyyy_mm_dd_hh_mm(text: &str, tz: &TimeZone) -> Option<ZonedDateTime> {
    let (date_part, time_part) = text.split_once(' ')?;
    let date = parse_iso_date(date_part)?;
    let (hour, minute) = time_from_hh_mm(time_part)?;
    let time = Time::new(i8::try_from(hour).ok()?, i8::try_from(minute).ok()?, 0, 0).ok()?;
    local(date.to_datetime(time), tz)
}

/// Workspace reminders coordinator (`brulion::shell::WorkspaceReminders`).
pub struct WorkspaceReminders {
    clock: RemindersClock,
    tz: TimeZone,
    scheduler: Option<ReminderScheduler>,
    extra: Option<ExtraSource>,
    vault_id: String,
    attached: bool,
    backend_name: Option<String>,
    can_show_override: Option<bool>,
    enabled: bool,
    notify_missed: bool,
    want_running: bool,
    ring_minutes: i32,
    snooze_minutes: i32,
    language: String,
    hide_text: bool,
    test_heartbeat_ms: i32,
    test_debounce_ms: i32,
    pending_done: Vec<(ScheduledNotification, Option<Date>)>,
    events: Vec<RemindersEvent>,
}

impl std::fmt::Debug for WorkspaceReminders {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceReminders")
            .field("vault_id", &self.vault_id)
            .field("enabled", &self.enabled)
            .field("want_running", &self.want_running)
            .field("language", &self.language)
            .finish_non_exhaustive()
    }
}

impl WorkspaceReminders {
    pub fn new(clock: RemindersClock, tz: TimeZone) -> Self {
        Self {
            clock,
            tz,
            scheduler: None,
            extra: None,
            vault_id: String::new(),
            attached: false,
            backend_name: None,
            can_show_override: None,
            enabled: true,
            notify_missed: true,
            want_running: false,
            ring_minutes: DEFAULT_RING_MINUTES,
            snooze_minutes: 10,
            language: "pl".to_owned(),
            hide_text: false,
            test_heartbeat_ms: 0,
            test_debounce_ms: 0,
            pending_done: Vec::new(),
            events: Vec::new(),
        }
    }

    fn now(&self) -> ZonedDateTime {
        (self.clock)().with_time_zone(self.tz.clone())
    }

    fn make_proxy<'a, 's>(
        &self,
        sink: Option<&'a mut (dyn NotificationSink + 's)>,
    ) -> ProxySink<'a, 's> {
        ProxySink {
            target: sink,
            vault_id: self.vault_id.clone(),
            hide_text: self.hide_text,
            locale: ui_locale_or(&self.language),
        }
    }

    /// Notifies that the platform sink changed and restarts a running scheduler so
    /// `fires_when_closed` is re-read.
    pub fn on_sink_changed(&mut self, env: &mut RemindersEnv<'_>) {
        self.events.push(RemindersEvent::SinkChanged);
        self.restart(env);
    }

    /// Sets the notifier backend metadata reported to the UI.
    pub fn set_backend_info(&mut self, backend: Option<String>, can_show: Option<bool>) {
        self.backend_name = backend;
        self.can_show_override = can_show;
        self.events.push(RemindersEvent::SinkChanged);
    }

    /// Attaches a notebook by id. Nothing runs until [`Self::start`].
    pub fn attach(&mut self, env: &mut RemindersEnv<'_>, vault_id: &str) {
        self.detach(env);
        self.vault_id = vault_id.to_owned();
        self.attached = !vault_id.is_empty();
    }

    /// Detaches the open notebook, stops the scheduler (persisting state), and drops queued
    /// completion requests.
    pub fn detach(&mut self, env: &mut RemindersEnv<'_>) {
        let was_target = self.want_running && self.attached && !self.vault_id.is_empty();
        self.want_running = false;
        self.stop_scheduler(env);
        self.vault_id.clear();
        self.attached = false;
        self.pending_done.clear();
        if was_target {
            self.events.push(RemindersEvent::DoneTargetChanged);
        }
    }

    /// Starts the scheduler once the index is complete, then applies queued completion requests.
    pub fn start(&mut self, env: &mut RemindersEnv<'_>) {
        self.want_running = true;
        if self.enabled && env.index.is_some() && self.scheduler.is_none() {
            self.start_scheduler(env);
        }
        if env.index.is_some() && !self.pending_done.is_empty() {
            let pending = std::mem::take(&mut self.pending_done);
            for (notification, day) in pending {
                self.apply_completion(env, &notification, day);
            }
        }
        self.events.push(RemindersEvent::DoneTargetChanged);
    }

    pub fn is_running(&self) -> bool {
        self.scheduler
            .as_ref()
            .is_some_and(ReminderScheduler::is_running)
    }

    /// The id of the notebook whose "Done" requests are applied immediately (`""` when not ready).
    pub fn done_target(&self, has_vault: bool, has_index: bool) -> String {
        if self.want_running && has_vault && has_index {
            self.vault_id.clone()
        } else {
            String::new()
        }
    }

    /// Cancels all platform-armed notifications (`sink.schedule(&[])`).
    pub fn cancel_all(&self, sink: Option<&mut (dyn NotificationSink + '_)>) {
        let mut proxy = self.make_proxy(sink);
        proxy.schedule(&[]);
    }

    /// Re-sends the running scheduler's upcoming list to the platform sink.
    pub fn resend_upcoming(&self, sink: Option<&mut (dyn NotificationSink + '_)>) {
        if let Some(scheduler) = &self.scheduler
            && scheduler.is_running()
        {
            let mut proxy = self.make_proxy(sink);
            proxy.schedule(scheduler.upcoming());
        }
    }

    /// Requests a forced re-send on the next debounced refresh when the platform fires while
    /// closed (Android foreground resume).
    pub fn resend_soon(&mut self, sink: Option<&(dyn NotificationSink + '_)>) {
        let fires = sink.is_some_and(NotificationSink::fires_when_closed);
        if let Some(scheduler) = &mut self.scheduler
            && scheduler.is_running()
            && fires
        {
            scheduler.resend_soon();
        }
    }

    /// Sets the extra notification source (e.g. calendar event VALARMs).
    pub fn set_extra_source(&mut self, source: Option<ExtraSource>) {
        if let Some(scheduler) = &mut self.scheduler {
            scheduler.set_extra_source(source);
            self.extra = None;
        } else {
            self.extra = source;
        }
    }

    pub fn extra_changed(&mut self) {
        if let Some(scheduler) = &mut self.scheduler {
            scheduler.extra_changed();
        }
    }

    /// Notifies the scheduler that the vault index changed (schedules a debounced refresh).
    pub fn on_index_changed(&mut self) {
        if let Some(scheduler) = &mut self.scheduler {
            scheduler.schedule_refresh();
        }
    }

    /// Drives the scheduler's debounced/periodic refresh.
    pub fn refresh(&mut self, env: &mut RemindersEnv<'_>) {
        if self.scheduler.is_some() {
            let mut proxy = self.make_proxy(env.sink.as_deref_mut());
            let mut senv = SchedulerEnv {
                index: env.index.as_deref(),
                sink: &mut proxy,
                store: env.vault.as_deref_mut().map(Vault::store),
            };
            if let Some(scheduler) = &mut self.scheduler {
                scheduler.refresh(&mut senv);
            }
            self.drain_scheduler_events(env);
        }
    }

    /// Drives the scheduler's precise fire timer.
    pub fn check_now(&mut self, env: &mut RemindersEnv<'_>) {
        if self.scheduler.is_some() {
            let mut proxy = self.make_proxy(env.sink.as_deref_mut());
            let mut senv = SchedulerEnv {
                index: env.index.as_deref(),
                sink: &mut proxy,
                store: env.vault.as_deref_mut().map(Vault::store),
            };
            if let Some(scheduler) = &mut self.scheduler {
                scheduler.check_now(&mut senv);
            }
            self.drain_scheduler_events(env);
        }
    }

    /// Drives the scheduler's 30 s heartbeat for in-app sinks.
    pub fn heartbeat(&mut self, env: &mut RemindersEnv<'_>, monotonic_ms: i64) {
        if self.scheduler.is_some() {
            let mut proxy = self.make_proxy(env.sink.as_deref_mut());
            let mut senv = SchedulerEnv {
                index: env.index.as_deref(),
                sink: &mut proxy,
                store: env.vault.as_deref_mut().map(Vault::store),
            };
            if let Some(scheduler) = &mut self.scheduler {
                scheduler.heartbeat(&mut senv, monotonic_ms);
            }
            self.drain_scheduler_events(env);
        }
    }

    pub fn next_fire_time(&self) -> Option<&ZonedDateTime> {
        self.scheduler.as_ref()?.next_fire_time()
    }

    pub fn refresh_pending(&self) -> bool {
        self.scheduler
            .as_ref()
            .is_some_and(ReminderScheduler::refresh_pending)
    }

    pub fn heartbeat_wanted(&self) -> bool {
        self.scheduler
            .as_ref()
            .is_some_and(ReminderScheduler::heartbeat_wanted)
    }

    pub fn scheduler(&self) -> Option<&ReminderScheduler> {
        self.scheduler.as_ref()
    }

    // ---- settings -------------------------------------------------------------------------------

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, env: &mut RemindersEnv<'_>, on: bool) {
        if self.enabled == on {
            return;
        }
        self.enabled = on;
        if !on {
            self.stop_scheduler(env);
            self.cancel_all(env.sink.as_deref_mut());
        } else if self.want_running {
            self.start(env);
        }
        self.events.push(RemindersEvent::SettingsChanged);
    }

    pub fn set_alarm_ring_minutes(&mut self, env: &mut RemindersEnv<'_>, minutes: i32) {
        self.ring_minutes = minutes.clamp(1, 60);
        if self.scheduler.is_some() {
            let mut proxy = self.make_proxy(env.sink.as_deref_mut());
            let mut senv = SchedulerEnv {
                index: env.index.as_deref(),
                sink: &mut proxy,
                store: env.vault.as_deref_mut().map(Vault::store),
            };
            if let Some(scheduler) = &mut self.scheduler {
                scheduler.set_alarm_ring_minutes(&mut senv, self.ring_minutes);
            }
            self.drain_scheduler_events(env);
        }
    }

    pub fn snooze_minutes(&self) -> i32 {
        self.snooze_minutes
    }

    pub fn set_snooze_minutes(&mut self, minutes: i32) {
        let m = minutes.clamp(1, 120);
        if m == self.snooze_minutes {
            return;
        }
        self.snooze_minutes = m;
        self.events.push(RemindersEvent::SettingsChanged);
    }

    pub fn set_notify_missed(&mut self, env: &mut RemindersEnv<'_>, on: bool) {
        if self.notify_missed == on {
            return;
        }
        self.notify_missed = on;
        if !on && self.scheduler.is_some() {
            let mut proxy = self.make_proxy(env.sink.as_deref_mut());
            let mut senv = SchedulerEnv {
                index: env.index.as_deref(),
                sink: &mut proxy,
                store: env.vault.as_deref_mut().map(Vault::store),
            };
            if let Some(scheduler) = &mut self.scheduler {
                scheduler.clear_missed(&mut senv);
                let _ = scheduler.take_events();
            }
        }
        self.events.push(RemindersEvent::MissedChanged);
    }

    pub fn set_language(&mut self, env: &mut RemindersEnv<'_>, language: &str) {
        let l = ui_language(language).to_owned();
        if l == self.language {
            return;
        }
        self.language = l;
        if self.scheduler.is_some() {
            let locale = ui_locale_or(&self.language);
            let mut proxy = self.make_proxy(env.sink.as_deref_mut());
            let mut senv = SchedulerEnv {
                index: env.index.as_deref(),
                sink: &mut proxy,
                store: env.vault.as_deref_mut().map(Vault::store),
            };
            if let Some(scheduler) = &mut self.scheduler {
                scheduler.set_locale(&mut senv, locale);
            }
            self.drain_scheduler_events(env);
        }
        self.events.push(RemindersEvent::UpcomingChanged);
        self.events.push(RemindersEvent::MissedChanged);
    }

    pub fn set_hide_note_text(
        &mut self,
        sink: Option<&mut (dyn NotificationSink + '_)>,
        hide: bool,
    ) {
        if self.hide_text == hide {
            return;
        }
        self.hide_text = hide;
        self.resend_upcoming(sink);
    }

    pub fn set_test_intervals(&mut self, heartbeat_ms: i32, debounce_ms: i32) {
        self.test_heartbeat_ms = heartbeat_ms;
        self.test_debounce_ms = debounce_ms;
        if let Some(scheduler) = &mut self.scheduler {
            if heartbeat_ms > 0 {
                scheduler.set_heartbeat_interval(heartbeat_ms);
            }
            if debounce_ms > 0 {
                scheduler.set_debounce_interval(debounce_ms);
            }
        }
    }

    // ---- UI queries -----------------------------------------------------------------------------

    pub fn to_row(&self, n: &ScheduledNotification) -> NotificationRow {
        let at = n.at.with_time_zone(self.tz.clone());
        let spec = DateSpec::new(at.date(), Some(at.time()));
        let event = n.path.starts_with(EVENT_NOTIFICATION_PREFIX);
        NotificationRow {
            id: n.id.clone(),
            title: n.title.clone(),
            body: n.body.clone(),
            at: format_yyyy_mm_dd_hh_mm(&at),
            when: format_human(&spec, ui_locale_or(&self.language), Some(self.now().date())),
            alarm: n.alarm,
            path: if event { String::new() } else { n.path.clone() },
            line: n.line,
            task: n.task_line.is_some(),
            event,
        }
    }

    pub fn missed(&self) -> Vec<NotificationRow> {
        let Some(scheduler) = &self.scheduler else {
            return Vec::new();
        };
        if !self.notify_missed {
            return Vec::new();
        }
        scheduler.missed().iter().map(|n| self.to_row(n)).collect()
    }

    pub fn missed_count(&self) -> usize {
        if !self.notify_missed {
            return 0;
        }
        self.scheduler.as_ref().map_or(0, |s| s.missed().len())
    }

    pub fn upcoming(&self) -> Vec<NotificationRow> {
        let Some(scheduler) = &self.scheduler else {
            return Vec::new();
        };
        let now = self.now();
        let since = now
            .checked_add(SignedDuration::from_secs(-60))
            .unwrap_or(now);
        let mut out = Vec::new();
        for n in scheduler.upcoming() {
            if n.at.timestamp() < since.timestamp() {
                continue;
            }
            out.push(self.to_row(n));
            if out.len() >= MAX_UPCOMING {
                break;
            }
        }
        out
    }

    pub fn next(&self) -> Option<NotificationRow> {
        self.upcoming().into_iter().next()
    }

    /// Formats a countdown to `at` (`"yyyy-MM-dd HH:mm"` in local wall-clock time).
    pub fn countdown_to(&self, at: &str) -> String {
        let Some(when) = parse_yyyy_mm_dd_hh_mm(at, &self.tz) else {
            return String::new();
        };
        let seconds = when.timestamp().as_second() - self.now().timestamp().as_second();
        if seconds <= -60 {
            return String::new();
        }
        Self::countdown_text(((seconds + 59) / 60).max(0))
    }

    /// `"now"`, `"in 25 min"`, `"in 2 h 5 min"`, `"in 3 days"`, or `""` for `< 0`.
    pub fn countdown_text(minutes: i64) -> String {
        const HOUR: i64 = 60;
        const DAY: i64 = 24 * HOUR;
        if minutes < 0 {
            return String::new();
        }
        if minutes == 0 {
            return tr!("brulion::shell::WorkspaceReminders", "now");
        }
        if minutes < HOUR {
            return tr!("brulion::shell::WorkspaceReminders", "in %n min")
                .replace("%n", &minutes.to_string());
        }
        if minutes >= DAY {
            return tr!("brulion::shell::WorkspaceReminders", "in %n day(s)")
                .replace("%n", &(minutes / DAY).to_string());
        }
        if minutes % HOUR == 0 {
            return tr!("brulion::shell::WorkspaceReminders", "in %n h")
                .replace("%n", &(minutes / HOUR).to_string());
        }
        tr!(
            "brulion::shell::WorkspaceReminders",
            "in %1 h %2 min",
            minutes / HOUR,
            minutes % HOUR
        )
    }

    pub fn backend(&self, has_sink: bool) -> String {
        if let Some(name) = &self.backend_name {
            return name.clone();
        }
        if has_sink {
            "custom".to_owned()
        } else {
            String::new()
        }
    }

    pub fn fires_when_closed(&self, sink: Option<&(dyn NotificationSink + '_)>) -> bool {
        sink.is_some_and(NotificationSink::fires_when_closed)
    }

    pub fn can_show(&self, has_sink: bool) -> bool {
        has_sink && self.can_show_override.unwrap_or(true)
    }

    /// Formats the last Android background check status JSON object.
    pub fn background_check_status(&self, status: Option<&Object>) -> Option<BackgroundCheckInfo> {
        let status = status?;
        let at_ms = status.value("at").to_integer();
        if status.is_empty() || at_ms <= 0 {
            return None;
        }
        let ts = Timestamp::from_millisecond(at_ms).ok()?;
        let dt = self.tz.to_datetime(ts);
        let spec = DateSpec::new(dt.date(), Some(dt.time()));
        Some(BackgroundCheckInfo {
            at: format!(
                "{} {:02}:{:02}",
                iso_date(dt.date()),
                dt.hour(),
                dt.minute()
            ),
            when: format_human(&spec, ui_locale_or(&self.language), Some(self.now().date())),
            ok: status.value("ok").to_bool(),
            applied: status.value("applied").to_bool(),
            reminders: status.value("reminders").to_int(),
            sync: status.value("sync").to_qstring(),
            error: status.value("error").to_qstring(),
        })
    }

    // ---- actions --------------------------------------------------------------------------------

    pub fn dismiss_missed(&mut self, env: &mut RemindersEnv<'_>, id: &str) {
        if self.scheduler.is_some() {
            let mut proxy = self.make_proxy(env.sink.as_deref_mut());
            let mut senv = SchedulerEnv {
                index: env.index.as_deref(),
                sink: &mut proxy,
                store: env.vault.as_deref_mut().map(Vault::store),
            };
            if let Some(scheduler) = &mut self.scheduler {
                scheduler.dismiss_missed(&mut senv, id);
            }
            self.drain_scheduler_events(env);
        }
    }

    pub fn clear_missed(&mut self, env: &mut RemindersEnv<'_>) {
        if self.scheduler.is_some() {
            let mut proxy = self.make_proxy(env.sink.as_deref_mut());
            let mut senv = SchedulerEnv {
                index: env.index.as_deref(),
                sink: &mut proxy,
                store: env.vault.as_deref_mut().map(Vault::store),
            };
            if let Some(scheduler) = &mut self.scheduler {
                scheduler.clear_missed(&mut senv);
            }
            self.drain_scheduler_events(env);
        }
    }

    /// Opens the note (or calendar day) of a missed reminder and dismisses it.
    pub fn open_missed(&mut self, env: &mut RemindersEnv<'_>, id: &str) {
        let Some(n) = self.find(id) else {
            return;
        };
        self.dismiss_missed(env, id);
        if let Some(date) = n.path.strip_prefix(EVENT_NOTIFICATION_PREFIX) {
            self.events.push(RemindersEvent::NavigationRequested(
                ReminderRoute::Calendar {
                    date: date.to_owned(),
                },
            ));
        } else {
            self.events
                .push(RemindersEvent::NavigationRequested(ReminderRoute::Page {
                    path: n.path,
                    line: n.line,
                }));
        }
    }

    /// Snoozes a missed or upcoming reminder occurrence by `minutes` (`0` = default snooze length).
    pub fn snooze(&mut self, env: &mut RemindersEnv<'_>, id: &str, minutes: i32) -> bool {
        let Some(n) = self.find(id) else {
            return false;
        };
        self.snooze_notification(env, &n, minutes)
    }

    /// Snoozes a platform-delivered notification by `minutes` (`0` = default snooze length).
    pub fn snooze_notification(
        &mut self,
        env: &mut RemindersEnv<'_>,
        notification: &ScheduledNotification,
        minutes: i32,
    ) -> bool {
        if env.vault.is_none()
            || env.index.is_none()
            || notification.path.is_empty()
            || notification.path.starts_with(EVENT_NOTIFICATION_PREFIX)
        {
            return false;
        }
        if self.foreign(notification) {
            let msg = tr!(
                "brulion::shell::WorkspaceReminders",
                "“%1” is in another notebook and was not snoozed.",
                notification.title
            );
            self.events.push(RemindersEvent::ErrorOccurred(msg));
            return false;
        }
        let length = if minutes > 0 {
            minutes.min(24 * 60)
        } else {
            self.snooze_minutes
        };
        let now = self.now();
        let raw_when = now
            .checked_add(SignedDuration::from_secs(i64::from(length) * 60))
            .unwrap_or(now);
        let when = local(
            raw_when
                .date()
                .to_datetime(Time::constant(raw_when.hour(), raw_when.minute(), 0, 0)),
            &self.tz,
        )
        .unwrap_or(raw_when);
        let tz = self.tz.clone();
        let (result, _target) = self.edit_occurrence(env, notification, |content, n| {
            snooze_reminder(content, n.line, &when, &tz)
        });
        match result {
            EditResult::Written => {
                self.dismiss_missed(env, &notification.id);
                true
            }
            EditResult::Gone => {
                let msg = tr!(
                    "brulion::shell::WorkspaceReminders",
                    "“%1” has changed in the note meanwhile and was not snoozed.",
                    notification.title
                );
                self.events.push(RemindersEvent::ErrorOccurred(msg));
                false
            }
            EditResult::Unchanged => false,
            EditResult::Failed => {
                let err = env
                    .vault
                    .as_deref()
                    .map(Vault::error_string)
                    .unwrap_or_default()
                    .to_owned();
                let msg = tr!(
                    "brulion::shell::WorkspaceReminders",
                    "Could not snooze the reminder: %1",
                    err
                );
                self.events.push(RemindersEvent::ErrorOccurred(msg));
                false
            }
        }
    }

    /// Marks the task of a missed or upcoming reminder done.
    pub fn complete(&mut self, env: &mut RemindersEnv<'_>, id: &str) -> bool {
        let Some(n) = self.find(id) else {
            return false;
        };
        self.apply_completion(env, &n, None)
    }

    /// Marks the task of a platform-delivered notification done (or queues it until `start`).
    pub fn complete_notification(
        &mut self,
        env: &mut RemindersEnv<'_>,
        notification: &ScheduledNotification,
        day: Option<Date>,
    ) -> bool {
        if env.vault.is_none() || env.index.is_none() {
            let msg = tr!(
                "brulion::shell::WorkspaceReminders",
                "“%1” was not marked done: no notebook is open.",
                notification.title
            );
            self.events.push(RemindersEvent::ErrorOccurred(msg));
            return false;
        }
        if !self.want_running {
            self.pending_done.push((notification.clone(), day));
            return true;
        }
        self.apply_completion(env, notification, day)
    }

    /// Shows an immediate notification through the platform sink (e.g. gym rest timer).
    pub fn show_notification(
        &self,
        sink: Option<&mut (dyn NotificationSink + '_)>,
        id: &str,
        title: &str,
        body: &str,
    ) -> bool {
        let Some(target) = sink else {
            return false;
        };
        let mut n = ScheduledNotification::new(id, self.now());
        n.native_id = REST_NATIVE_ID;
        n.title = left(title, 120).to_owned();
        n.body = body.to_owned();
        target.show_now(&n);
        true
    }

    /// Shows a test notification through the platform sink.
    pub fn send_test_notification(
        &self,
        sink: Option<&mut (dyn NotificationSink + '_)>,
        title: &str,
        body: &str,
    ) -> bool {
        let Some(target) = sink else {
            return false;
        };
        let mut n = ScheduledNotification::new(TEST_ID, self.now());
        n.native_id = TEST_NATIVE_ID;
        n.title = title.to_owned();
        n.body = body.to_owned();
        target.show_now(&n);
        true
    }

    /// Drains pending events since the last call.
    pub fn take_events(&mut self) -> Vec<RemindersEvent> {
        std::mem::take(&mut self.events)
    }

    // ---- internals ------------------------------------------------------------------------------

    fn start_scheduler(&mut self, env: &mut RemindersEnv<'_>) {
        let clock = self.clock.clone();
        let mut scheduler = ReminderScheduler::new(Box::new(move || clock()), self.tz.clone());
        let locale = ui_locale_or(&self.language);
        let mut proxy = self.make_proxy(env.sink.as_deref_mut());
        let mut senv = SchedulerEnv {
            index: env.index.as_deref(),
            sink: &mut proxy,
            store: env.vault.as_deref_mut().map(Vault::store),
        };
        scheduler.set_alarm_ring_minutes(&mut senv, self.ring_minutes);
        scheduler.set_locale(&mut senv, locale);
        if let Some(extra) = self.extra.take() {
            scheduler.set_extra_source(Some(extra));
        }
        if self.test_heartbeat_ms > 0 {
            scheduler.set_heartbeat_interval(self.test_heartbeat_ms);
        }
        if self.test_debounce_ms > 0 {
            scheduler.set_debounce_interval(self.test_debounce_ms);
        }
        scheduler.start(&mut senv);
        if !self.notify_missed {
            scheduler.clear_missed(&mut senv);
        }
        self.scheduler = Some(scheduler);
        self.drain_scheduler_events(env);
        self.events.push(RemindersEvent::RunningChanged);
        self.events.push(RemindersEvent::UpcomingChanged);
        self.events.push(RemindersEvent::MissedChanged);
    }

    fn stop_scheduler(&mut self, env: &mut RemindersEnv<'_>) {
        let Some(mut scheduler) = self.scheduler.take() else {
            return;
        };
        let mut proxy = self.make_proxy(env.sink.as_deref_mut());
        let mut senv = SchedulerEnv {
            index: env.index.as_deref(),
            sink: &mut proxy,
            store: env.vault.as_deref_mut().map(Vault::store),
        };
        scheduler.stop(&mut senv);
        self.events.push(RemindersEvent::RunningChanged);
        self.events.push(RemindersEvent::UpcomingChanged);
        self.events.push(RemindersEvent::MissedChanged);
    }

    fn restart(&mut self, env: &mut RemindersEnv<'_>) {
        if self.scheduler.is_none() {
            return;
        }
        self.stop_scheduler(env);
        if self.want_running {
            self.start(env);
        }
    }

    fn drain_scheduler_events(&mut self, env: &mut RemindersEnv<'_>) {
        let raw = match &mut self.scheduler {
            Some(s) => s.take_events(),
            None => return,
        };
        for ev in raw {
            match ev {
                SchedulerEvent::Fired(n) => {
                    let row = self.to_row(&n);
                    self.events.push(RemindersEvent::Fired(row));
                }
                SchedulerEvent::UpcomingChanged => {
                    self.events.push(RemindersEvent::UpcomingChanged);
                }
                SchedulerEvent::MissedChanged => {
                    if !self.notify_missed
                        && self
                            .scheduler
                            .as_ref()
                            .is_some_and(|s| !s.missed().is_empty())
                    {
                        let mut proxy = self.make_proxy(env.sink.as_deref_mut());
                        let mut senv = SchedulerEnv {
                            index: env.index.as_deref(),
                            sink: &mut proxy,
                            store: env.vault.as_deref_mut().map(Vault::store),
                        };
                        if let Some(scheduler) = &mut self.scheduler {
                            scheduler.clear_missed(&mut senv);
                            let _ = scheduler.take_events();
                        }
                        continue;
                    }
                    self.events.push(RemindersEvent::MissedChanged);
                }
            }
        }
    }

    fn find(&self, id: &str) -> Option<ScheduledNotification> {
        let scheduler = self.scheduler.as_ref()?;
        if id.is_empty() {
            return None;
        }
        with_id(scheduler.missed(), id).or_else(|| with_id(scheduler.upcoming(), id))
    }

    fn current(
        &self,
        index: &VaultIndex,
        notification: &ScheduledNotification,
    ) -> Option<ScheduledNotification> {
        let found = notifications_between(
            index,
            &notification.at,
            &notification.at,
            ui_locale_or(&self.language),
        );
        if let Some(n) = with_id(&found, &notification.id) {
            return Some(n);
        }
        if !notification.id.starts_with(PROVISIONAL_ID_PREFIX) {
            return None;
        }
        let mut titled = None;
        let mut count = 0usize;
        for n in found {
            if n.path != notification.path || n.title != notification.title {
                continue;
            }
            if n.line == notification.line {
                return Some(n);
            }
            titled = Some(n);
            count += 1;
        }
        if count == 1 { titled } else { None }
    }

    fn foreign(&self, notification: &ScheduledNotification) -> bool {
        !notification.vault.is_empty()
            && !self.vault_id.is_empty()
            && notification.vault != self.vault_id
    }

    fn edit_occurrence(
        &self,
        env: &mut RemindersEnv<'_>,
        notification: &ScheduledNotification,
        edit: impl Fn(&str, &ScheduledNotification) -> String,
    ) -> (EditResult, Option<ScheduledNotification>) {
        let (Some(vault), Some(index)) = (env.vault.as_deref_mut(), env.index.as_deref_mut())
        else {
            return (EditResult::Failed, None);
        };
        for _round in 0..2 {
            let Some(found) = self.current(index, notification) else {
                return (EditResult::Gone, None);
            };
            if vault.read_text(&found.path).is_none() {
                return (EditResult::Failed, Some(found));
            }
            let indexed = index
                .content(&found.path)
                .map(|s| s.to_string())
                .unwrap_or_default();
            let edited = edit(&indexed, &found);
            if edited == indexed {
                return (EditResult::Unchanged, Some(found));
            }
            match vault.write_text_if_unchanged(&found.path, &edited, &indexed, ChangeSource::User)
            {
                WriteOutcome::Written => {
                    index.update(&found.path, &edited);
                    return (EditResult::Written, Some(found));
                }
                WriteOutcome::Failed => return (EditResult::Failed, Some(found)),
                WriteOutcome::Changed => {
                    if let Some(fresh) = vault.read_text(&found.path) {
                        index.update(&found.path, &fresh);
                    }
                }
            }
        }
        (EditResult::Gone, None)
    }

    fn apply_completion(
        &mut self,
        env: &mut RemindersEnv<'_>,
        notification: &ScheduledNotification,
        day: Option<Date>,
    ) -> bool {
        if env.vault.is_none() || env.index.is_none() {
            let msg = tr!(
                "brulion::shell::WorkspaceReminders",
                "“%1” was not marked done: no notebook is open.",
                notification.title
            );
            self.events.push(RemindersEvent::ErrorOccurred(msg));
            return false;
        }
        if self.foreign(notification) {
            let msg = tr!(
                "brulion::shell::WorkspaceReminders",
                "“%1” is in another notebook and was not marked done.",
                notification.title
            );
            self.events.push(RemindersEvent::ErrorOccurred(msg));
            return false;
        }
        let done_day = day.unwrap_or_else(|| self.now().date());
        let (result, target) =
            self.edit_occurrence(env, notification, |content, n| match n.task_line {
                Some(task_line) => set_task_status(content, task_line, TaskStatus::Done, done_day),
                None => content.to_owned(),
            });
        match result {
            EditResult::Written => {
                self.dismiss_missed(env, &notification.id);
                let title = target.map(|t| t.title).unwrap_or_default();
                self.events.push(RemindersEvent::TaskCompleted(title));
                true
            }
            EditResult::Gone | EditResult::Unchanged => {
                let msg = tr!(
                    "brulion::shell::WorkspaceReminders",
                    "“%1” has changed in the note meanwhile and was not marked done.",
                    notification.title
                );
                self.events.push(RemindersEvent::ErrorOccurred(msg));
                false
            }
            EditResult::Failed => {
                let err = env
                    .vault
                    .as_deref()
                    .map(Vault::error_string)
                    .unwrap_or_default()
                    .to_owned();
                let msg = tr!(
                    "brulion::shell::WorkspaceReminders",
                    "Could not mark the task done: %1",
                    err
                );
                self.events.push(RemindersEvent::ErrorOccurred(msg));
                false
            }
        }
    }
}
