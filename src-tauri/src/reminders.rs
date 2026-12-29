//! Native desktop reminder notifications, alarm ring loop, and background scheduler (`src-tauri`).
//!
//! Wires `brulion-reminders::ReminderScheduler` and `brulion-app-notify::DesktopNotifier` into the
//! Tauri v2 runtime:
//! * **Linux**: real `org.freedesktop.Notifications` D-Bus transport (`zbus` +
//!   `brulion_app_notify::DBusNotificationBus`) supporting action buttons (`Open note`,
//!   `Snooze N min`, `Done`, `OK`), freedesktop sound hints (`sound-name`, `sound-file`,
//!   `suppress-sound`), alarm residency, and Wayland/X11 activation tokens.
//! * **Windows**: real WinRT toast host (`windows` + `windows-registry` +
//!   `brulion_app_notify::WindowsToastBus`) with `HKCU\Software\Classes\AppUserModelId`
//!   registration, `build_toast_xml`, action buttons, and looping alarm sounds.
//! * **macOS**: `NotificationBus` backed by `tauri-plugin-notification`.
//! * **Android**: reports Android notification capabilities & upcoming reminders while Android's
//!   `AlarmManager` (`brulion-android`) handles background delivery and full-screen alarms.
//!
//! Reminders stay strictly in local wall-clock time (`jiff::ZonedDateTime`), never converted
//! through UTC.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
#[cfg(not(target_os = "android"))]
use std::sync::mpsc;
use std::sync::{Arc, Mutex, RwLock};
#[cfg(not(target_os = "android"))]
use std::thread;
use std::time::{Duration, Instant};

#[cfg(not(target_os = "android"))]
use brulion_app_notify::desktop_theme_sounds;
use brulion_app_notify::{
    BusEvent, DesktopNotifier, NotificationBus, Notifier, NotifierEvent, SoundChoice, SoundKind,
    SoundMode, normalized_sound,
};
use brulion_app_shell::{AppSettingsSnapshot, ReminderSoundConfig, ReminderSoundMode, UiLanguage};
#[cfg(not(target_os = "android"))]
use brulion_app_shell::{DestinationKind, NavigateTarget, NotificationKind, ShellEvent, ToastTone};
use brulion_dates::{UiLocale, clock_time, iso_date};
use brulion_index::VaultIndex;
#[cfg(any(target_os = "android", test))]
use brulion_reminders::merge_notifications;
use brulion_reminders::scheduler::{DEFAULT_DEBOUNCE_MS, DEFAULT_HEARTBEAT_MS, REPLAN_INTERVAL_MS};
use brulion_reminders::{
    NotificationSink, ReminderScheduler, ScheduledNotification, SchedulerEnv, SchedulerEvent,
    assign_native_ids, local, upcoming_notifications,
};
#[cfg(any(not(target_os = "android"), test))]
use brulion_vault::StdFs;
use brulion_vault::VaultFs;
use brulion_vault::localstore::LocalStore;
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use serde::{Deserialize, Serialize};
#[cfg(not(target_os = "android"))]
use tauri::Emitter;
use tauri::{AppHandle, Manager, Runtime};

use crate::backend::AppBackend;
#[cfg(not(target_os = "android"))]
use crate::rpc::SHELL_EVENT;

/// Prefix of immediate test notifications sent from *Settings → Reminders*.
pub const TEST_NOTIFICATION_PREFIX: &str = "brulion-test-";

const MAX_UPCOMING_IN_STATUS: usize = 12;

/// How often the reminder thread asks the system for its time zone (a laptop that travelled, a
/// changed system setting).
const TIME_ZONE_CHECK_INTERVAL: Duration = Duration::from_secs(30);

/// Gives the local time zone now (injectable like the clock; [`system_time_zone_provider`] in
/// the app).
pub type TimeZoneProvider = Arc<dyn Fn() -> TimeZone + Send + Sync>;

/// Collects the `VALARM` notifications of the CalDAV store in a folder within [from, to], read in
/// a local zone ([`crate::integrations::collect_caldav_event_alarms`] in the app).
pub type CaldavAlarmCollector = Arc<
    dyn Fn(&Path, &ZonedDateTime, &ZonedDateTime, &TimeZone, UiLocale) -> Vec<ScheduledNotification>
        + Send
        + Sync,
>;

/// The system's time zone now: `jiff` keeps the system zone for minutes, so its cache is reset
/// first and a change is seen at the next check.
pub fn system_time_zone() -> TimeZone {
    jiff::tz::reset_system_time_zone_cache();
    TimeZone::system()
}

/// [`system_time_zone`] as a [`TimeZoneProvider`].
pub fn system_time_zone_provider() -> TimeZoneProvider {
    Arc::new(system_time_zone)
}

/// A zone for the status and the log: its IANA name, else its offset at `now` (an unnamed POSIX
/// or fixed-offset zone).
fn time_zone_label(zone: &TimeZone, now: Timestamp) -> String {
    match zone.iana_name() {
        Some(name) => name.to_owned(),
        None => format!("UTC{}", zone.to_offset(now)),
    }
}

/// Serialized sound selection exchanged with the frontend (`ReminderSoundConfig` mirror).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderSoundChoiceDto {
    #[serde(default)]
    pub mode: ReminderSoundMode,
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub title: String,
}

impl From<ReminderSoundConfig> for ReminderSoundChoiceDto {
    fn from(value: ReminderSoundConfig) -> Self {
        Self {
            mode: value.mode,
            uri: value.uri,
            title: value.title,
        }
    }
}

impl From<ReminderSoundChoiceDto> for SoundChoice {
    fn from(value: ReminderSoundChoiceDto) -> Self {
        let mode = match value.mode {
            ReminderSoundMode::Default => SoundMode::Default,
            ReminderSoundMode::Custom => SoundMode::Custom,
            ReminderSoundMode::Vibrate => SoundMode::VibrateOnly,
            ReminderSoundMode::Silent => SoundMode::Silent,
        };
        normalized_sound(SoundChoice::new(mode, value.uri, value.title))
    }
}

fn sound_config_to_choice(value: ReminderSoundConfig) -> SoundChoice {
    ReminderSoundChoiceDto::from(value).into()
}

fn sound_mode_to_protocol(mode: SoundMode) -> ReminderSoundMode {
    match mode {
        SoundMode::Default => ReminderSoundMode::Default,
        SoundMode::Custom => ReminderSoundMode::Custom,
        SoundMode::VibrateOnly => ReminderSoundMode::Vibrate,
        SoundMode::Silent => ReminderSoundMode::Silent,
    }
}

/// One missed reminder recorded by [`ReminderScheduler`] while the app was closed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissedReminderDto {
    pub id: String,
    pub title: String,
    pub body: String,
    pub at: String,
    pub date: String,
    pub time: String,
    pub alarm: bool,
    pub path: String,
    pub line: usize,
}

/// One upcoming scheduled reminder/alarm surfaced in *Settings → Reminders*.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingReminderItemDto {
    pub id: String,
    pub title: String,
    pub body: String,
    pub date: String,
    pub time: String,
    pub alarm: bool,
    pub path: String,
    pub line: usize,
}

/// Complete live status snapshot returned by `reminders_status` and `reminders_dismiss_missed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemindersStatusDto {
    pub backend: String,
    pub can_show: bool,
    pub reminders_enabled: bool,
    pub snooze_minutes: i32,
    pub alarm_ring_minutes: i32,
    pub notify_missed: bool,
    pub background_check_minutes: i32,
    pub reminder_sound: ReminderSoundChoiceDto,
    pub alarm_sound: ReminderSoundChoiceDto,
    pub offered_sound_modes: Vec<ReminderSoundMode>,
    pub supports_sound_files: bool,
    pub theme_sounds: Vec<String>,
    pub has_system_sound_picker: bool,
    pub has_system_sound_settings: bool,
    pub upcoming_count: usize,
    pub ringing_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_fire_at: Option<String>,
    pub upcoming: Vec<UpcomingReminderItemDto>,
    pub missed: Vec<MissedReminderDto>,
    /// The local zone reminders are read in: its IANA name, else `UTC±hh:mm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
    /// When the scheduler last followed a change of the system time zone (local `yyyy-MM-dd HH:mm`
    /// in the new zone).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone_changed_at: Option<String>,
}

/// Outcome returned by `reminders_preview_sound`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderPreviewResultDto {
    pub ok: bool,
    pub message: String,
}

/// Outcome returned by `reminders_send_test`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderTestResultDto {
    pub ok: bool,
    pub backend: String,
    pub message: String,
}

fn format_local_stamp(at: &ZonedDateTime) -> String {
    format!("{} {}", iso_date(at.date()), clock_time(at.time()))
}

fn missed_to_dto(n: &ScheduledNotification) -> MissedReminderDto {
    MissedReminderDto {
        id: n.id.clone(),
        title: n.title.clone(),
        body: n.body.clone(),
        at: format_local_stamp(&n.at),
        date: iso_date(n.at.date()),
        time: clock_time(n.at.time()),
        alarm: n.alarm,
        path: n.path.clone(),
        line: n.line,
    }
}

fn upcoming_to_dto(n: &ScheduledNotification) -> UpcomingReminderItemDto {
    UpcomingReminderItemDto {
        id: n.id.clone(),
        title: n.title.clone(),
        body: n.body.clone(),
        date: iso_date(n.at.date()),
        time: clock_time(n.at.time()),
        alarm: n.alarm,
        path: n.path.clone(),
        line: n.line,
    }
}

fn store_path_for_vault(store_dir: &Path, vault_path: &str) -> PathBuf {
    let hash = brulion_text::fnv1a64_hex(vault_path.as_bytes());
    store_dir.join("reminders").join(format!("{hash}.json"))
}

fn system_now_zoned(tz: &TimeZone) -> ZonedDateTime {
    ZonedDateTime::new(Timestamp::now(), tz.clone())
}

fn parse_sound_kind(raw: &str) -> Result<SoundKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "reminder" => Ok(SoundKind::Reminder),
        "alarm" => Ok(SoundKind::Alarm),
        other => Err(format!("Unsupported sound kind: {other}")),
    }
}

fn test_notification_payload(
    now: ZonedDateTime,
    alarm: bool,
    ring_minutes: i32,
    language: UiLanguage,
    counter: u64,
) -> ScheduledNotification {
    let id = format!(
        "{TEST_NOTIFICATION_PREFIX}{}-{counter}",
        if alarm { "alarm" } else { "reminder" }
    );
    let mut n = ScheduledNotification::new(id, now);
    n.alarm = alarm;
    n.ring_minutes = ring_minutes.clamp(1, 60);
    n.task_line = Some(0);
    (n.title, n.body) = match (alarm, language) {
        (true, UiLanguage::Pl) => (
            "Testowy alarm".to_owned(),
            "Tak zadzwoni alarm Bruliona — możesz go odłożyć lub wyłączyć.".to_owned(),
        ),
        (true, UiLanguage::De) => (
            "Testalarm".to_owned(),
            "So klingelt ein Brulion-Wecker — du kannst ihn schlummern lassen oder stoppen."
                .to_owned(),
        ),
        (true, UiLanguage::En) => (
            "Test alarm".to_owned(),
            "This is how a Brulion alarm rings — snooze or dismiss it here.".to_owned(),
        ),
        (false, UiLanguage::Pl) => (
            "Testowe przypomnienie".to_owned(),
            "Powiadomienia Bruliona działają na tym urządzeniu.".to_owned(),
        ),
        (false, UiLanguage::De) => (
            "Test-Erinnerung".to_owned(),
            "Brulion-Benachrichtigungen funktionieren auf diesem Gerät.".to_owned(),
        ),
        (false, UiLanguage::En) => (
            "Test reminder".to_owned(),
            "Brulion notifications are working on this device.".to_owned(),
        ),
    };
    n
}

fn localized_locked_notification(language: UiLanguage, alarm: bool) -> (String, String) {
    let body = match (alarm, language) {
        (true, UiLanguage::Pl) => "Alarm — odblokuj Brulion, aby zobaczyć",
        (true, UiLanguage::De) => "Wecker — Brulion entsperren, um anzuzeigen",
        (true, UiLanguage::En) => "Alarm — unlock Brulion to view",
        (false, UiLanguage::Pl) => "Przypomnienie — odblokuj Brulion, aby zobaczyć",
        (false, UiLanguage::De) => "Erinnerung — Brulion entsperren, um anzuzeigen",
        (false, UiLanguage::En) => "Reminder — unlock Brulion to view",
    };
    ("Brulion".to_owned(), body.to_owned())
}

fn ui_language_to_code(language: UiLanguage) -> u8 {
    match language {
        UiLanguage::En => 0,
        UiLanguage::Pl => 1,
        UiLanguage::De => 2,
    }
}

fn ui_language_from_code(code: u8) -> UiLanguage {
    match code {
        1 => UiLanguage::Pl,
        2 => UiLanguage::De,
        _ => UiLanguage::En,
    }
}

#[cfg(not(target_os = "android"))]
fn localized_snooze_toast(language: UiLanguage, minutes: i32) -> String {
    match language {
        UiLanguage::Pl => format!("Przypomnienie odłożone o {minutes} min."),
        UiLanguage::De => format!("Erinnerung um {minutes} Min. verschoben."),
        UiLanguage::En => format!("Reminder snoozed for {minutes} min."),
    }
}

#[cfg(not(target_os = "android"))]
fn localized_done_toast(language: UiLanguage) -> String {
    match language {
        UiLanguage::Pl => "Zadanie oznaczone jako ukończone.".to_owned(),
        UiLanguage::De => "Aufgabe als erledigt markiert.".to_owned(),
        UiLanguage::En => "Task marked as done.".to_owned(),
    }
}

#[cfg(not(target_os = "android"))]
fn localized_missed_toast(language: UiLanguage, count: usize) -> String {
    match language {
        UiLanguage::Pl => format!("Pominięte przypomnienia: {count}."),
        UiLanguage::De => format!("Verpasste Erinnerungen: {count}."),
        UiLanguage::En => format!("Missed reminders: {count}."),
    }
}

fn localized_preview_message(language: UiLanguage, ok: bool, kind: SoundKind) -> String {
    if ok {
        match (kind, language) {
            (SoundKind::Alarm, UiLanguage::Pl) => "Odtworzono próbkę dźwięku alarmu.".to_owned(),
            (SoundKind::Alarm, UiLanguage::De) => "Weckton-Vorschau abgespielt.".to_owned(),
            (SoundKind::Alarm, UiLanguage::En) => "Alarm sound preview played.".to_owned(),
            (SoundKind::Reminder, UiLanguage::Pl) => {
                "Odtworzono próbkę dźwięku przypomnienia.".to_owned()
            }
            (SoundKind::Reminder, UiLanguage::De) => {
                "Erinnerungston-Vorschau abgespielt.".to_owned()
            }
            (SoundKind::Reminder, UiLanguage::En) => "Reminder sound preview played.".to_owned(),
        }
    } else {
        match language {
            UiLanguage::Pl => {
                "Brak aktywnej usługi powiadomień — nie można odtworzyć próbki.".to_owned()
            }
            UiLanguage::De => {
                "Kein Benachrichtigungsdienst aktiv — Vorschau konnte nicht abgespielt werden."
                    .to_owned()
            }
            UiLanguage::En => {
                "No notification service available — could not play sound preview.".to_owned()
            }
        }
    }
}

fn localized_test_result_message(
    language: UiLanguage,
    ok: bool,
    alarm: bool,
    backend: &str,
) -> String {
    if !ok {
        return match language {
            UiLanguage::Pl => {
                "Nie udało się wysłać powiadomienia testowego (brak usługi powiadomień).".to_owned()
            }
            UiLanguage::De => {
                "Testbenachrichtigung fehlgeschlagen (kein Benachrichtigungsdienst verfügbar)."
                    .to_owned()
            }
            UiLanguage::En => {
                "Could not send test notification (no notification service available).".to_owned()
            }
        };
    }
    match (alarm, language) {
        (true, UiLanguage::Pl) => format!("Wysłano testowy alarm ({backend})."),
        (true, UiLanguage::De) => format!("Testalarm gesendet ({backend})."),
        (true, UiLanguage::En) => format!("Test alarm sent ({backend})."),
        (false, UiLanguage::Pl) => format!("Wysłano testowe przypomnienie ({backend})."),
        (false, UiLanguage::De) => format!("Test-Erinnerung gesendet ({backend})."),
        (false, UiLanguage::En) => format!("Test reminder sent ({backend})."),
    }
}

/// Output of one deterministic step of [`ReminderEngine`].
#[derive(Debug, Default)]
pub struct EngineOutcome {
    pub scheduler_events: Vec<SchedulerEvent>,
    pub notifier_events: Vec<NotifierEvent>,
    /// Non-zero when new missed reminders were discovered and `notify_missed` is enabled.
    pub newly_missed_count: usize,
}

impl EngineOutcome {
    /// This step followed by `later`.
    #[cfg(not(target_os = "android"))]
    fn then(mut self, later: EngineOutcome) -> EngineOutcome {
        self.scheduler_events.extend(later.scheduler_events);
        self.notifier_events.extend(later.notifier_events);
        self.newly_missed_count += later.newly_missed_count;
        self
    }
}

/// Pure, deterministic reminder coordinator combining [`ReminderScheduler`], [`DesktopNotifier`],
/// and device-local [`LocalStore`] persistence.
pub struct ReminderEngine {
    scheduler: ReminderScheduler,
    notifier: DesktopNotifier,
    fs: Arc<dyn VaultFs>,
    /// Base directory for device-local reminder delivery persistence (`<store_dir>/reminders/`).
    store_dir: Option<PathBuf>,
    /// Base directory where CalDAV sync stores cached calendars (`<caldav_state_dir>/calendars/`),
    /// resolved via [`crate::integrations::caldav_state_dir`] (`backend.state_dir()` /
    /// `app_config_dir()` on Linux).
    caldav_state_dir: Option<PathBuf>,
    caldav_dir: Option<PathBuf>,
    store: Option<LocalStore>,
    active_vault: Option<String>,
    /// The local zone reminders are read in (the scheduler's, the CalDAV source's).
    tz: TimeZone,
    /// [`Self::tz`] shared with the clock, so "now" is given in the current zone.
    zone_cell: Arc<RwLock<TimeZone>>,
    time_zone_provider: TimeZoneProvider,
    last_zone_check_at: Option<Instant>,
    time_zone_changed_at: Option<String>,
    caldav_alarms: CaldavAlarmCollector,
    settings: AppSettingsSnapshot,
    clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync>,
    test_counter: u64,
    last_heartbeat_at: Instant,
    last_replan_at: Instant,
    last_ring_at: Instant,
    pending_refresh_since: Option<Instant>,
    known_missed_count: usize,
    lock_flag: Arc<AtomicBool>,
    language_code: Arc<AtomicU8>,
}

impl ReminderEngine {
    /// An engine reading reminders in the zone `time_zone_provider` gives now (asked again by
    /// [`Self::follow_time_zone`]); `clock` gives "now" in any zone — the engine reads it in the
    /// current one.
    pub fn new(
        bus: Option<Box<dyn NotificationBus>>,
        fs: Arc<dyn VaultFs>,
        store_dir: Option<PathBuf>,
        caldav_state_dir: Option<PathBuf>,
        time_zone_provider: TimeZoneProvider,
        clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync>,
    ) -> Self {
        let tz = time_zone_provider();
        let zone_cell = Arc::new(RwLock::new(tz.clone()));
        let clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync> = {
            let zone_cell = Arc::clone(&zone_cell);
            Arc::new(move || {
                let zone = zone_cell.read().unwrap_or_else(|e| e.into_inner()).clone();
                clock().with_time_zone(zone)
            })
        };
        let clock_for_sched = Arc::clone(&clock);
        let clock_for_notifier = Arc::clone(&clock);
        let scheduler = ReminderScheduler::new(Box::new(move || (clock_for_sched)()), tz.clone());
        let mut notifier = DesktopNotifier::new(bus, Box::new(move || (clock_for_notifier)()));
        let lock_flag = Arc::new(AtomicBool::new(false));
        let language_code = Arc::new(AtomicU8::new(ui_language_to_code(UiLanguage::En)));
        {
            let lf = Arc::clone(&lock_flag);
            let lc = Arc::clone(&language_code);
            notifier.set_redactor(Some(Box::new(move |n| {
                if !lf.load(Ordering::Acquire) || n.id.starts_with(TEST_NOTIFICATION_PREFIX) {
                    return None;
                }
                Some(localized_locked_notification(
                    ui_language_from_code(lc.load(Ordering::Acquire)),
                    n.alarm,
                ))
            })));
        }
        let now_mono = Instant::now();
        Self {
            scheduler,
            notifier,
            fs,
            store_dir,
            caldav_state_dir,
            caldav_dir: None,
            store: None,
            active_vault: None,
            tz,
            zone_cell,
            time_zone_provider,
            last_zone_check_at: None,
            time_zone_changed_at: None,
            caldav_alarms: Arc::new(crate::integrations::collect_caldav_event_alarms),
            settings: AppSettingsSnapshot::default(),
            clock,
            test_counter: 0,
            last_heartbeat_at: now_mono,
            last_replan_at: now_mono,
            last_ring_at: now_mono,
            pending_refresh_since: None,
            known_missed_count: 0,
            lock_flag,
            language_code,
        }
    }

    /// Updates the live App Lock flag consulted right before dispatching any OS notification,
    /// alarm re-ring, tray fallback, or notification action callback.
    pub fn set_locked(&self, locked: bool) {
        self.lock_flag.store(locked, Ordering::Release);
    }

    /// Returns whether App Lock redaction is currently active in this engine.
    pub fn is_locked(&self) -> bool {
        self.lock_flag.load(Ordering::Acquire)
    }

    pub fn set_tray_available(&mut self, available: bool) {
        self.notifier.set_tray_available(available);
    }

    /// Synchronizes vault attachment, persisted settings, and scheduler running state.
    pub fn sync_state(
        &mut self,
        vault_path: Option<&str>,
        index: Option<&VaultIndex>,
        settings: AppSettingsSnapshot,
        force_refresh: bool,
    ) -> EngineOutcome {
        let mut outcome = EngineOutcome::default();
        let vault_changed = self.active_vault.as_deref() != vault_path;

        if vault_changed {
            self.stop_scheduler();
            self.active_vault = vault_path.map(str::to_owned);
            self.store = match (vault_path, self.store_dir.as_deref()) {
                (Some(vp), Some(dir)) => {
                    let path = store_path_for_vault(dir, vp);
                    if let Some(parent) = path.parent() {
                        let _ = self.fs.create_dir_all(&parent.to_string_lossy());
                    }
                    let mut store = LocalStore::new(Arc::clone(&self.fs), &path.to_string_lossy());
                    store.set_flush_delay(0);
                    Some(store)
                }
                _ => None,
            };
            self.caldav_dir = vault_path.and_then(|vp| {
                crate::integrations::caldav_store_dir_for_vault(
                    self.caldav_state_dir.as_deref(),
                    vp,
                )
            });
            self.known_missed_count = 0;
        }

        self.settings = settings;
        self.language_code.store(
            ui_language_to_code(self.settings.language),
            Ordering::Release,
        );
        self.notifier
            .set_snooze_minutes(self.settings.snooze_minutes);
        self.notifier.set_sounds(
            sound_config_to_choice(self.settings.reminder_sound.clone()),
            sound_config_to_choice(self.settings.alarm_sound.clone()),
        );

        let locale = self.settings.language.to_dates_locale();
        let ring_minutes = self.settings.alarm_ring_minutes;
        self.install_caldav_source();
        {
            let mut env = SchedulerEnv {
                index,
                sink: &mut self.notifier,
                store: self.store.as_mut(),
            };
            self.scheduler.set_locale(&mut env, locale);
            self.scheduler
                .set_alarm_ring_minutes(&mut env, ring_minutes);

            if self.settings.reminders_enabled && index.is_some() {
                if !self.scheduler.is_running() {
                    self.scheduler.start(&mut env);
                    self.last_heartbeat_at = Instant::now();
                    self.last_replan_at = Instant::now();
                } else if force_refresh || vault_changed {
                    self.scheduler.refresh(&mut env);
                    self.last_replan_at = Instant::now();
                }
            } else if self.scheduler.is_running() {
                self.scheduler.stop(&mut env);
            }
        }

        self.flush_store();
        self.collect_outcome(&mut outcome);
        outcome
    }

    /// Hands the scheduler the CalDAV calendars' alarms, read in the current zone.
    fn install_caldav_source(&mut self) {
        let Some(caldav_dir) = self.caldav_dir.clone() else {
            self.scheduler.set_extra_source(None);
            return;
        };
        let locale = self.settings.language.to_dates_locale();
        let tz = self.tz.clone();
        let collect = Arc::clone(&self.caldav_alarms);
        self.scheduler
            .set_extra_source(Some(Box::new(move |from, to| {
                collect(&caldav_dir, from, to, &tz, locale)
            })));
    }

    /// Asks the system for its time zone (at most every [`TIME_ZONE_CHECK_INTERVAL`] unless
    /// `force`) and, when it changed — a laptop that travelled, a changed system setting —, moves
    /// the shell and its index ([`AppBackend::set_time_zone`]) and then the reminders
    /// ([`Self::apply_time_zone`]) to it.
    pub fn follow_time_zone(
        &mut self,
        backend: &mut AppBackend,
        now_mono: Instant,
        force: bool,
    ) -> EngineOutcome {
        let due = force
            || self
                .last_zone_check_at
                .is_none_or(|at| now_mono.duration_since(at) >= TIME_ZONE_CHECK_INTERVAL);
        if !due {
            return EngineOutcome::default();
        }
        self.last_zone_check_at = Some(now_mono);
        let zone = (self.time_zone_provider)();
        // The index first: the scheduler reads the notes' reminders through its zone.
        backend.set_time_zone(zone.clone());
        self.apply_time_zone(zone, backend.active_index())
    }

    /// Reads reminders in `zone` from now on: the clock, the scheduler (its handled and missed
    /// state kept, see `ReminderScheduler::set_time_zone`) and the CalDAV source take it and the
    /// upcoming set is computed again, so reminders fire at their wall-clock time there. `index`
    /// must already be in `zone`. No-op for an equal zone (the same name and rules).
    pub fn apply_time_zone(&mut self, zone: TimeZone, index: Option<&VaultIndex>) -> EngineOutcome {
        let mut outcome = EngineOutcome::default();
        if zone == self.tz {
            return outcome;
        }
        let now = (self.clock)().timestamp();
        log::info!(
            "reminders: the local time zone changed from {} to {}; reading reminders in the new zone",
            time_zone_label(&self.tz, now),
            time_zone_label(&zone, now)
        );
        self.tz = zone.clone();
        *self.zone_cell.write().unwrap_or_else(|e| e.into_inner()) = zone.clone();
        self.install_caldav_source();
        {
            let mut env = SchedulerEnv {
                index,
                sink: &mut self.notifier,
                store: self.store.as_mut(),
            };
            self.scheduler.set_time_zone(&mut env, zone);
        }
        if self.scheduler.is_running() {
            // The swap refreshed everything.
            self.pending_refresh_since = None;
            self.last_replan_at = Instant::now();
        }
        self.time_zone_changed_at = Some(format_local_stamp(&(self.clock)()));
        self.flush_store();
        self.collect_outcome(&mut outcome);
        outcome
    }

    /// Marks the index dirty so the next tick refreshes after [`DEFAULT_DEBOUNCE_MS`].
    pub fn mark_refresh_needed(&mut self, now_mono: Instant) {
        if self.scheduler.is_running() {
            self.scheduler.schedule_refresh();
            self.pending_refresh_since = Some(now_mono);
        }
    }

    /// Runs due debounced refreshes, precise fire checks, 30s heartbeats, periodic re-plans, and
    /// ringing alarm re-notifications.
    pub fn tick(&mut self, index: Option<&VaultIndex>, now_mono: Instant) -> EngineOutcome {
        let mut outcome = EngineOutcome::default();

        if self.scheduler.is_running() && index.is_some() {
            let debounce = Duration::from_millis(u64::try_from(DEFAULT_DEBOUNCE_MS).unwrap_or(500));
            let debounced_due = self
                .pending_refresh_since
                .is_some_and(|since| now_mono.duration_since(since) >= debounce);

            let replan_interval = if self.settings.background_check_minutes > 0 {
                Duration::from_secs(
                    u64::try_from(self.settings.background_check_minutes).unwrap_or(30) * 60,
                )
                .min(Duration::from_millis(
                    u64::try_from(REPLAN_INTERVAL_MS).unwrap_or(3_600_000),
                ))
            } else {
                Duration::from_millis(u64::try_from(REPLAN_INTERVAL_MS).unwrap_or(3_600_000))
            };
            let replan_due = now_mono.duration_since(self.last_replan_at) >= replan_interval;

            let heartbeat_interval =
                Duration::from_millis(u64::try_from(DEFAULT_HEARTBEAT_MS).unwrap_or(30_000));
            let heartbeat_elapsed = now_mono.duration_since(self.last_heartbeat_at);
            let heartbeat_due =
                self.scheduler.heartbeat_wanted() && heartbeat_elapsed >= heartbeat_interval;

            let now_wall = (self.clock)();
            let fire_due = self
                .scheduler
                .next_fire_time()
                .is_some_and(|next| next.timestamp() <= now_wall.timestamp());

            let mut env = SchedulerEnv {
                index,
                sink: &mut self.notifier,
                store: self.store.as_mut(),
            };

            if debounced_due || replan_due {
                self.pending_refresh_since = None;
                self.last_replan_at = now_mono;
                self.scheduler.refresh(&mut env);
            } else if heartbeat_due {
                let mono_ms = i64::try_from(heartbeat_elapsed.as_millis()).unwrap_or(i64::MAX);
                self.last_heartbeat_at = now_mono;
                self.scheduler.heartbeat(&mut env, mono_ms);
            } else if fire_due {
                self.scheduler.check_now(&mut env);
            }
        }

        if self.notifier.ring_timer_active() {
            let ring_interval = Duration::from_millis(u64::from(self.notifier.ring_interval_ms()));
            if now_mono.duration_since(self.last_ring_at) >= ring_interval {
                self.last_ring_at = now_mono;
                self.notifier.fire_ring_timer();
            }
        }

        self.flush_store();
        self.collect_outcome(&mut outcome);
        outcome
    }

    /// Computes how long the background thread should sleep before the next scheduled wake-up.
    pub fn next_wake_delay(&self, now_mono: Instant) -> Duration {
        let mut wait = Duration::from_secs(60);

        if let Some(since) = self.pending_refresh_since {
            let debounce = Duration::from_millis(u64::try_from(DEFAULT_DEBOUNCE_MS).unwrap_or(500));
            let rem = debounce.saturating_sub(now_mono.duration_since(since));
            wait = wait.min(rem);
        }

        if self.scheduler.heartbeat_wanted() {
            let hb = Duration::from_millis(u64::try_from(DEFAULT_HEARTBEAT_MS).unwrap_or(30_000));
            let rem = hb.saturating_sub(now_mono.duration_since(self.last_heartbeat_at));
            wait = wait.min(rem);
        }

        if let Some(next_fire) = self.scheduler.next_fire_time() {
            let now_ms = (self.clock)().timestamp().as_millisecond();
            let fire_ms = next_fire.timestamp().as_millisecond();
            if fire_ms <= now_ms {
                wait = wait.min(Duration::from_millis(50));
            } else {
                let delta_ms = u64::try_from(fire_ms - now_ms).unwrap_or(60_000);
                wait = wait.min(Duration::from_millis(delta_ms));
            }
        }

        if self.notifier.ring_timer_active() {
            let ring = Duration::from_millis(u64::from(self.notifier.ring_interval_ms()));
            let rem = ring.saturating_sub(now_mono.duration_since(self.last_ring_at));
            wait = wait.min(rem);
        }

        wait.clamp(Duration::from_millis(50), Duration::from_secs(60))
    }

    /// Feeds an inbound OS bus event into [`DesktopNotifier`] and drains resulting events.
    pub fn handle_bus_event(&mut self, event: BusEvent) -> Vec<NotifierEvent> {
        let was_ringing = self.notifier.ring_timer_active();
        self.notifier.handle_bus_event(event);
        if !was_ringing && self.notifier.ring_timer_active() {
            self.last_ring_at = Instant::now();
        }
        self.notifier.take_events()
    }

    /// Plays a sound preview for `kind` using `override_choice` (or the current setting).
    pub fn preview_sound(
        &mut self,
        kind: SoundKind,
        override_choice: Option<SoundChoice>,
    ) -> (ReminderPreviewResultDto, Vec<NotifierEvent>) {
        let choice = override_choice.unwrap_or_else(|| self.notifier.sound(kind));
        let ok = self.notifier.preview_sound(kind, &choice);
        let events = self.notifier.take_events();
        let err_msg = events.iter().find_map(|ev| match ev {
            NotifierEvent::ErrorOccurred(m) => Some(m.clone()),
            _ => None,
        });
        let dto = ReminderPreviewResultDto {
            ok: ok && err_msg.is_none(),
            message: err_msg
                .unwrap_or_else(|| localized_preview_message(self.settings.language, ok, kind)),
        };
        (dto, events)
    }

    /// Sends an immediate test reminder or test alarm through the active [`DesktopNotifier`].
    pub fn send_test(&mut self, alarm: bool) -> (ReminderTestResultDto, Vec<NotifierEvent>) {
        self.test_counter = self.test_counter.wrapping_add(1);
        let now = (self.clock)();
        let payload = test_notification_payload(
            now,
            alarm,
            self.settings.alarm_ring_minutes,
            self.settings.language,
            self.test_counter,
        );
        self.notifier.show_now(&payload);
        if self.notifier.ring_timer_active() {
            self.last_ring_at = Instant::now();
        }
        let events = self.notifier.take_events();
        let backend = self.notifier.backend();
        let ok = self.notifier.can_show()
            && !events
                .iter()
                .any(|ev| matches!(ev, NotifierEvent::ErrorOccurred(_)));
        let dto = ReminderTestResultDto {
            ok,
            message: localized_test_result_message(self.settings.language, ok, alarm, &backend),
            backend,
        };
        (dto, events)
    }

    /// Shows an immediate extension message or timer-end notification through the OS notification
    /// bus. Returns `false` honestly when no real OS bus is available (headless / tray-only) or
    /// the bus rejected/fell back to tray, so `brulion.notify` never reports a false positive.
    pub fn show_message(
        &mut self,
        notification: &ScheduledNotification,
    ) -> (bool, Vec<NotifierEvent>) {
        let backend = self.notifier.backend();
        if backend == "none" || backend == "tray" || !self.notifier.can_show() {
            return (false, Vec::new());
        }
        self.notifier.show_message(notification);
        let events = self.notifier.take_events();
        let ok = !events.iter().any(|ev| {
            matches!(
                ev,
                NotifierEvent::ErrorOccurred(_) | NotifierEvent::TrayMessageRequested { .. }
            )
        });
        (ok, events)
    }

    /// Dismisses a single missed reminder by `id`, or clears all missed reminders when `None`.
    pub fn dismiss_missed(&mut self, id: Option<&str>, index: Option<&VaultIndex>) {
        {
            let mut env = SchedulerEnv {
                index,
                sink: &mut self.notifier,
                store: self.store.as_mut(),
            };
            match id {
                Some(target) => self.scheduler.dismiss_missed(&mut env, target),
                None => self.scheduler.clear_missed(&mut env),
            }
        }
        self.known_missed_count = self.scheduler.missed().len();
        self.flush_store();
        let _ = self.scheduler.take_events();
    }

    /// Stops the scheduler and flushes `reminders/lastSeen` to `LocalStore`.
    pub fn stop_scheduler(&mut self) {
        if self.scheduler.is_running() {
            let mut env = SchedulerEnv {
                index: None,
                sink: &mut self.notifier,
                store: self.store.as_mut(),
            };
            self.scheduler.stop(&mut env);
            self.flush_store();
        }
        self.pending_refresh_since = None;
    }

    /// Builds the full status snapshot for *Settings → Reminders*.
    pub fn status(&self) -> RemindersStatusDto {
        let upcoming: Vec<UpcomingReminderItemDto> = self
            .scheduler
            .upcoming()
            .iter()
            .take(MAX_UPCOMING_IN_STATUS)
            .map(upcoming_to_dto)
            .collect();
        let missed: Vec<MissedReminderDto> =
            self.scheduler.missed().iter().map(missed_to_dto).collect();
        RemindersStatusDto {
            backend: self.notifier.backend(),
            can_show: self.notifier.can_show(),
            reminders_enabled: self.settings.reminders_enabled,
            snooze_minutes: self.settings.snooze_minutes,
            alarm_ring_minutes: self.settings.alarm_ring_minutes,
            notify_missed: self.settings.notify_missed,
            background_check_minutes: self.settings.background_check_minutes,
            reminder_sound: self.settings.reminder_sound.clone().into(),
            alarm_sound: self.settings.alarm_sound.clone().into(),
            offered_sound_modes: self
                .notifier
                .sound_modes()
                .into_iter()
                .map(sound_mode_to_protocol)
                .collect(),
            supports_sound_files: self.notifier.supports_sound_files(),
            theme_sounds: self.notifier.theme_sounds(),
            has_system_sound_picker: self.notifier.has_system_sound_picker(),
            has_system_sound_settings: self.notifier.has_system_sound_settings(),
            upcoming_count: self.scheduler.upcoming().len(),
            ringing_count: self.notifier.ringing_count(),
            next_fire_at: self.scheduler.next_fire_time().map(format_local_stamp),
            upcoming,
            missed,
            time_zone: Some(time_zone_label(&self.tz, (self.clock)().timestamp())),
            time_zone_changed_at: self.time_zone_changed_at.clone(),
        }
    }

    fn flush_store(&mut self) {
        if let Some(store) = self.store.as_mut()
            && store.has_pending_changes()
        {
            let _ = store.flush();
        }
    }

    fn collect_outcome(&mut self, outcome: &mut EngineOutcome) {
        let sched_events = self.scheduler.take_events();
        let missed_len = self.scheduler.missed().len();
        if self.settings.notify_missed && missed_len > self.known_missed_count {
            outcome.newly_missed_count = missed_len - self.known_missed_count;
        }
        self.known_missed_count = missed_len;
        outcome.scheduler_events.extend(sched_events);
        outcome.notifier_events.extend(self.notifier.take_events());
    }
}

// =================================================================================================
// Linux D-Bus org.freedesktop.Notifications transport (zbus 6.6 + DBusNotificationBus)
// =================================================================================================

#[cfg(target_os = "linux")]
mod linux_dbus {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::sync::mpsc;

    use brulion_app_notify::{
        BusEvent, DBusNotificationBus, DBusTransport, DesktopNotification, HintValue,
        NotificationBus, NotifyOutcome,
    };
    use futures_lite::StreamExt;
    use zbus::MatchRule;

    const NOTIFY_DEST: &str = "org.freedesktop.Notifications";
    const NOTIFY_PATH: &str = "/org/freedesktop/Notifications";
    const NOTIFY_IFACE: &str = "org.freedesktop.Notifications";

    pub enum DBusOutbound {
        GetCapabilities,
        Notify(u64, DesktopNotification),
        Close(u32),
    }

    pub enum DBusInbound {
        Capabilities(Result<Vec<String>, String>),
        NotifyReply(u64, Result<u32, String>),
        ActionInvoked(u32, String),
        NotificationClosed(u32, u32),
        ActivationToken(u32, String),
    }

    struct ChannelDBusTransport {
        connected: bool,
        tx: tauri::async_runtime::Sender<DBusOutbound>,
    }

    impl DBusTransport for ChannelDBusTransport {
        fn is_connected(&self) -> bool {
            self.connected
        }

        fn get_capabilities(&mut self, _ticket: u64) {
            let _ = self.tx.try_send(DBusOutbound::GetCapabilities);
        }

        fn notify(&mut self, ticket: u64, notification: &DesktopNotification) {
            let _ = self
                .tx
                .try_send(DBusOutbound::Notify(ticket, notification.clone()));
        }

        fn close_notification(&mut self, id: u32) {
            let _ = self.tx.try_send(DBusOutbound::Close(id));
        }
    }

    /// Single-thread handle around [`DBusNotificationBus`] used inside the dedicated
    /// `brulion-reminders` worker thread so both [`DesktopNotifier`] and inbound D-Bus callbacks
    /// drive the same state machine.
    #[derive(Clone)]
    pub struct SharedLinuxDBus {
        inner: Rc<RefCell<DBusNotificationBus>>,
    }

    impl SharedLinuxDBus {
        pub fn start(inbound_tx: mpsc::Sender<super::RuntimeMsg>) -> Self {
            let (out_tx, mut out_rx) = tauri::async_runtime::channel::<DBusOutbound>(64);
            let transport = ChannelDBusTransport {
                connected: true,
                tx: out_tx,
            };
            let bus = DBusNotificationBus::new(Box::new(transport));
            let shared = Self {
                inner: Rc::new(RefCell::new(bus)),
            };

            let inbound_for_worker = inbound_tx;
            tauri::async_runtime::spawn(async move {
                let conn = match zbus::Connection::session().await {
                    Ok(c) => c,
                    Err(err) => {
                        let _ = inbound_for_worker.send(super::RuntimeMsg::DBus(
                            DBusInbound::Capabilities(Err(err.to_string())),
                        ));
                        while let Some(cmd) = out_rx.recv().await {
                            if let DBusOutbound::Notify(ticket, _) = cmd {
                                let _ = inbound_for_worker.send(super::RuntimeMsg::DBus(
                                    DBusInbound::NotifyReply(ticket, Err(err.to_string())),
                                ));
                            }
                        }
                        return;
                    }
                };

                // Subscribe to ActionInvoked, NotificationClosed, and ActivationToken signals.
                let signal_conn = conn.clone();
                let signal_tx = inbound_for_worker.clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(dbus_proxy) = zbus::fdo::DBusProxy::new(&signal_conn).await {
                        for member in ["ActionInvoked", "NotificationClosed", "ActivationToken"] {
                            if let Ok(rule) = MatchRule::builder()
                                .msg_type(zbus::message::Type::Signal)
                                .interface(NOTIFY_IFACE)
                                .member(member)
                                .build()
                            {
                                let _ = dbus_proxy.add_match_rule(rule).await;
                            }
                        }
                    }
                    let mut stream = zbus::MessageStream::from(&signal_conn);
                    while let Some(item) = stream.next().await {
                        let msg = match item {
                            Ok(msg) => msg,
                            Err(err) => {
                                log::debug!(
                                    "ignoring transient D-Bus notification signal error: {err}"
                                );
                                continue;
                            }
                        };
                        let header = msg.header();
                        if header.message_type() != zbus::message::Type::Signal {
                            continue;
                        }
                        if header.interface().map(|i| i.as_str()) != Some(NOTIFY_IFACE) {
                            continue;
                        }
                        let Some(member) = header.member().map(|m| m.as_str()) else {
                            continue;
                        };
                        match member {
                            "ActionInvoked" => {
                                if let Ok((id, action)) = msg.body().deserialize::<(u32, String)>()
                                {
                                    let _ = signal_tx.send(super::RuntimeMsg::DBus(
                                        DBusInbound::ActionInvoked(id, action),
                                    ));
                                }
                            }
                            "NotificationClosed" => {
                                if let Ok((id, reason)) = msg.body().deserialize::<(u32, u32)>() {
                                    let _ = signal_tx.send(super::RuntimeMsg::DBus(
                                        DBusInbound::NotificationClosed(id, reason),
                                    ));
                                }
                            }
                            "ActivationToken" => {
                                if let Ok((id, token)) = msg.body().deserialize::<(u32, String)>() {
                                    let _ = signal_tx.send(super::RuntimeMsg::DBus(
                                        DBusInbound::ActivationToken(id, token),
                                    ));
                                }
                            }
                            _ => {}
                        }
                    }
                });

                while let Some(cmd) = out_rx.recv().await {
                    match cmd {
                        DBusOutbound::GetCapabilities => {
                            let res = match conn
                                .call_method(
                                    Some(NOTIFY_DEST),
                                    NOTIFY_PATH,
                                    Some(NOTIFY_IFACE),
                                    "GetCapabilities",
                                    &(),
                                )
                                .await
                            {
                                Ok(reply) => reply
                                    .body()
                                    .deserialize::<Vec<String>>()
                                    .map_err(|e| e.to_string()),
                                Err(e) => Err(e.to_string()),
                            };
                            let _ = inbound_for_worker
                                .send(super::RuntimeMsg::DBus(DBusInbound::Capabilities(res)));
                        }
                        DBusOutbound::Notify(ticket, n) => {
                            let mut hints: HashMap<&str, zbus::Variant<'_>> =
                                HashMap::with_capacity(n.hints.len());
                            for (k, v) in &n.hints {
                                let val = match v {
                                    HintValue::Byte(b) => zbus::Variant::U8(*b),
                                    HintValue::Bool(b) => zbus::Variant::Bool(*b),
                                    HintValue::String(s) => {
                                        zbus::Variant::Str(zbus::Str::from(s.as_str()))
                                    }
                                };
                                hints.insert(k.as_str(), val);
                            }
                            let res = match conn
                                .call_method(
                                    Some(NOTIFY_DEST),
                                    NOTIFY_PATH,
                                    Some(NOTIFY_IFACE),
                                    "Notify",
                                    &(
                                        n.app_name.as_str(),
                                        n.replaces_id,
                                        n.app_icon.as_str(),
                                        n.summary.as_str(),
                                        n.body.as_str(),
                                        &n.actions,
                                        &hints,
                                        n.expire_timeout,
                                    ),
                                )
                                .await
                            {
                                Ok(reply) => {
                                    reply.body().deserialize::<u32>().map_err(|e| e.to_string())
                                }
                                Err(e) => Err(e.to_string()),
                            };
                            let _ = inbound_for_worker.send(super::RuntimeMsg::DBus(
                                DBusInbound::NotifyReply(ticket, res),
                            ));
                        }
                        DBusOutbound::Close(id) => {
                            let _ = conn
                                .call_method(
                                    Some(NOTIFY_DEST),
                                    NOTIFY_PATH,
                                    Some(NOTIFY_IFACE),
                                    "CloseNotification",
                                    &(id,),
                                )
                                .await;
                        }
                    }
                }
            });

            shared
        }

        pub fn apply_inbound(&self, msg: DBusInbound) -> Vec<BusEvent> {
            let mut guard = self.inner.borrow_mut();
            match msg {
                DBusInbound::Capabilities(Ok(caps)) => {
                    guard.on_capabilities_reply(Ok(caps));
                }
                DBusInbound::Capabilities(Err(err)) => {
                    guard.on_capabilities_reply(Err(&err));
                }
                DBusInbound::NotifyReply(ticket, Ok(id)) => {
                    let _ = guard.on_notify_reply(ticket, Ok(id));
                }
                DBusInbound::NotifyReply(ticket, Err(err)) => {
                    let _ = guard.on_notify_reply(ticket, Err(&err));
                }
                DBusInbound::ActionInvoked(id, action) => {
                    guard.on_action_invoked(id, action);
                }
                DBusInbound::NotificationClosed(id, reason) => {
                    guard.on_notification_closed(id, reason);
                }
                DBusInbound::ActivationToken(id, token) => {
                    guard.on_activation_token(id, token);
                }
            }
            guard.take_events()
        }
    }

    impl NotificationBus for SharedLinuxDBus {
        fn is_available(&self) -> bool {
            self.inner.borrow().is_available()
        }

        fn capabilities(&self) -> Vec<String> {
            self.inner.borrow().capabilities()
        }

        fn notify(&mut self, ticket: u64, notification: &DesktopNotification) -> NotifyOutcome {
            self.inner.borrow_mut().notify(ticket, notification)
        }

        fn close(&mut self, id: u32) {
            self.inner.borrow_mut().close(id);
        }

        fn name(&self) -> String {
            self.inner.borrow().name()
        }

        fn theme_sounds(&self) -> Vec<String> {
            self.inner.borrow().theme_sounds()
        }

        fn supports_sound_files(&self) -> bool {
            self.inner.borrow().supports_sound_files()
        }
    }
}

// =================================================================================================
// Windows WinRT Toast transport (windows 0.62 + windows-registry + WindowsToastBus)
// =================================================================================================

#[cfg(target_os = "windows")]
mod windows_toast {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::mpsc;

    use brulion_app_notify::{
        BusEvent, DESKTOP_APP_ID, DesktopNotification, NotificationBus, NotifyOutcome,
        ToastSetting, WinToastHost, WindowsToastBus,
    };
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{
        NotificationSetting, ToastActivatedEventArgs, ToastDismissalReason,
        ToastDismissedEventArgs, ToastFailedEventArgs, ToastNotification, ToastNotificationManager,
        ToastNotifier,
    };
    use windows::core::{HSTRING, IInspectable, Interface};

    pub enum WinToastInbound {
        Activated(String),
        Dismissed {
            id: u32,
            generation: u64,
            reason: u32,
        },
        Failed {
            id: u32,
            generation: u64,
            error: String,
        },
    }

    fn ensure_aumid_registered(aumid: &str) {
        let subkey = format!(r"Software\Classes\AppUserModelId\{aumid}");
        if let Ok(key) = windows_registry::CURRENT_USER.create(&subkey) {
            let _ = key.set_string("DisplayName", "Brulion");
        }
    }

    struct WinRtToastHost {
        aumid: String,
        notifier: Option<ToastNotifier>,
        inbound_tx: mpsc::Sender<super::RuntimeMsg>,
        next_gen: u64,
    }

    impl WinRtToastHost {
        fn new(aumid: String, inbound_tx: mpsc::Sender<super::RuntimeMsg>) -> Self {
            ensure_aumid_registered(&aumid);
            let notifier =
                ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(&aumid)).ok();
            Self {
                aumid,
                notifier,
                inbound_tx,
                next_gen: 0,
            }
        }
    }

    impl WinToastHost for WinRtToastHost {
        fn has_notifier(&self) -> bool {
            self.notifier.is_some()
        }

        fn is_aumid_registered(&self, app_user_model_id: &str) -> bool {
            let subkey = format!(r"Software\Classes\AppUserModelId\{app_user_model_id}");
            windows_registry::CURRENT_USER.open(&subkey).is_ok()
        }

        fn notifier_setting(&self) -> ToastSetting {
            let Some(notifier) = self.notifier.as_ref() else {
                return ToastSetting::Unknown;
            };
            match notifier.Setting() {
                Ok(NotificationSetting::Enabled) => ToastSetting::Enabled,
                Ok(NotificationSetting::DisabledForApplication) => {
                    ToastSetting::DisabledForApplication
                }
                Ok(NotificationSetting::DisabledForUser) => ToastSetting::DisabledForUser,
                Ok(NotificationSetting::DisabledByGroupPolicy) => {
                    ToastSetting::DisabledByGroupPolicy
                }
                Ok(NotificationSetting::DisabledByManifest) => ToastSetting::DisabledByManifest,
                _ => ToastSetting::Unknown,
            }
        }

        fn show_toast(&mut self, tag: &str, group: &str, xml: &str) -> Result<(), String> {
            let Some(notifier) = self.notifier.as_ref() else {
                return Err("WinRT ToastNotifier unavailable".to_owned());
            };
            let doc = XmlDocument::new().map_err(|e| e.to_string())?;
            doc.LoadXml(&HSTRING::from(xml))
                .map_err(|e| e.to_string())?;
            let toast =
                ToastNotification::CreateToastNotification(&doc).map_err(|e| e.to_string())?;
            toast
                .SetTag(&HSTRING::from(tag))
                .map_err(|e| e.to_string())?;
            toast
                .SetGroup(&HSTRING::from(group))
                .map_err(|e| e.to_string())?;

            let id = tag.parse::<u32>().unwrap_or(0);
            self.next_gen = self.next_gen.wrapping_add(1);
            let generation = self.next_gen;

            let tx_act = self.inbound_tx.clone();
            let _ = toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
                move |_, args| {
                    if let Some(insp) = args.as_ref()
                        && let Ok(act) = insp.cast::<ToastActivatedEventArgs>()
                        && let Ok(raw) = act.Arguments()
                    {
                        let _ = tx_act.send(super::RuntimeMsg::WinToast(
                            WinToastInbound::Activated(raw.to_string_lossy()),
                        ));
                    }
                    Ok(())
                },
            ));

            let tx_dis = self.inbound_tx.clone();
            let _ = toast.Dismissed(&TypedEventHandler::<
                ToastNotification,
                ToastDismissedEventArgs,
            >::new(move |_, args| {
                let reason = args
                    .as_ref()
                    .and_then(|a| a.Reason().ok())
                    .map_or(4, |r| match r {
                        ToastDismissalReason::TimedOut => 1,
                        ToastDismissalReason::UserCanceled => 2,
                        ToastDismissalReason::ApplicationHidden => 3,
                        _ => 4,
                    });
                let _ = tx_dis.send(super::RuntimeMsg::WinToast(WinToastInbound::Dismissed {
                    id,
                    generation,
                    reason,
                }));
                Ok(())
            }));

            let tx_fail = self.inbound_tx.clone();
            let _ = toast.Failed(
                &TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(
                    move |_, args| {
                        let error = args
                            .as_ref()
                            .and_then(|a| a.ErrorCode().ok())
                            .map_or_else(|| "unknown error".to_owned(), |hr| format!("{hr:?}"));
                        let _ =
                            tx_fail.send(super::RuntimeMsg::WinToast(WinToastInbound::Failed {
                                id,
                                generation,
                                error,
                            }));
                        Ok(())
                    },
                ),
            );

            notifier.Show(&toast).map_err(|e| e.to_string())
        }

        fn remove_toast(&mut self, tag: &str, group: &str) -> Result<(), String> {
            let history = ToastNotificationManager::History().map_err(|e| e.to_string())?;
            history
                .RemoveGroupedTagWithId(
                    &HSTRING::from(tag),
                    &HSTRING::from(group),
                    &HSTRING::from(&self.aumid),
                )
                .map_err(|e| e.to_string())
        }

        fn clear_history(&mut self) -> Result<(), String> {
            let history = ToastNotificationManager::History().map_err(|e| e.to_string())?;
            history
                .ClearWithId(&HSTRING::from(&self.aumid))
                .map_err(|e| e.to_string())
        }

        fn history_tags(&self) -> Vec<String> {
            let Ok(history) = ToastNotificationManager::History() else {
                return Vec::new();
            };
            let Ok(list) = history.GetHistoryWithId(&HSTRING::from(&self.aumid)) else {
                return Vec::new();
            };
            let mut tags = Vec::new();
            for item in list {
                if let Ok(tag) = item.Tag() {
                    tags.push(tag.to_string_lossy());
                }
            }
            tags
        }
    }

    #[derive(Clone)]
    pub struct SharedWindowsToastBus {
        inner: Rc<RefCell<WindowsToastBus>>,
    }

    impl SharedWindowsToastBus {
        pub fn new(inbound_tx: mpsc::Sender<super::RuntimeMsg>) -> Self {
            let host = WinRtToastHost::new(DESKTOP_APP_ID.to_owned(), inbound_tx);
            let bus = WindowsToastBus::new(DESKTOP_APP_ID, Box::new(host));
            Self {
                inner: Rc::new(RefCell::new(bus)),
            }
        }

        pub fn apply_inbound(&self, msg: WinToastInbound) -> Vec<BusEvent> {
            let mut guard = self.inner.borrow_mut();
            match msg {
                WinToastInbound::Activated(args) => {
                    let _ = guard.on_activated(&args);
                }
                WinToastInbound::Dismissed {
                    id,
                    generation,
                    reason,
                } => {
                    let _ = guard.on_dismissed(id, generation, reason);
                }
                WinToastInbound::Failed {
                    id,
                    generation,
                    error,
                } => {
                    let _ = guard.on_failed(id, generation, &error);
                }
            }
            guard.take_events()
        }
    }

    impl NotificationBus for SharedWindowsToastBus {
        fn is_available(&self) -> bool {
            self.inner.borrow().is_available()
        }

        fn capabilities(&self) -> Vec<String> {
            self.inner.borrow().capabilities()
        }

        fn notify(&mut self, ticket: u64, notification: &DesktopNotification) -> NotifyOutcome {
            self.inner.borrow_mut().notify(ticket, notification)
        }

        fn close(&mut self, id: u32) {
            self.inner.borrow_mut().close(id);
        }

        fn name(&self) -> String {
            self.inner.borrow().name()
        }

        fn theme_sounds(&self) -> Vec<String> {
            self.inner.borrow().theme_sounds()
        }

        fn supports_sound_files(&self) -> bool {
            self.inner.borrow().supports_sound_files()
        }

        fn rings_itself(&self, notification: &DesktopNotification) -> bool {
            self.inner.borrow().rings_itself(notification)
        }
    }
}

// =================================================================================================
// macOS NotificationBus via tauri-plugin-notification
// =================================================================================================

#[cfg(target_os = "macos")]
mod macos_notify {
    use brulion_app_notify::{DesktopNotification, NotificationBus, NotifyOutcome};
    use tauri::{AppHandle, Runtime};
    use tauri_plugin_notification::NotificationExt;

    pub struct MacOsNotificationBus<R: Runtime> {
        app: AppHandle<R>,
        next_id: u32,
    }

    impl<R: Runtime> MacOsNotificationBus<R> {
        pub fn new(app: AppHandle<R>) -> Self {
            Self { app, next_id: 0 }
        }
    }

    impl<R: Runtime> NotificationBus for MacOsNotificationBus<R> {
        fn is_available(&self) -> bool {
            true
        }

        fn capabilities(&self) -> Vec<String> {
            vec!["body".to_owned(), "sound".to_owned()]
        }

        fn name(&self) -> String {
            "macos".to_owned()
        }

        fn theme_sounds(&self) -> Vec<String> {
            Vec::new()
        }

        fn supports_sound_files(&self) -> bool {
            false
        }

        fn notify(&mut self, _ticket: u64, notification: &DesktopNotification) -> NotifyOutcome {
            let mut builder = self
                .app
                .notification()
                .builder()
                .title(&notification.summary)
                .body(&notification.body);
            if let Some(sound) = notification
                .hints
                .get("sound-name")
                .and_then(|v| v.as_str())
                && !sound.is_empty()
            {
                builder = builder.sound(sound);
            }
            match builder.show() {
                Ok(()) => {
                    self.next_id = self.next_id.wrapping_add(1);
                    if self.next_id == 0 {
                        self.next_id = 1;
                    }
                    NotifyOutcome::Immediate(self.next_id)
                }
                Err(err) => {
                    log::warn!("macOS notification failed: {err}");
                    NotifyOutcome::Immediate(0)
                }
            }
        }

        fn close(&mut self, _id: u32) {}
    }
}

// =================================================================================================
// Managed Tauri Runtime & Commands
// =================================================================================================

#[cfg(not(target_os = "android"))]
pub(crate) enum RuntimeMsg {
    SyncNow {
        force_refresh: bool,
    },
    IndexDirty,
    Status(mpsc::Sender<RemindersStatusDto>),
    PreviewSound {
        kind: SoundKind,
        choice: Option<SoundChoice>,
        reply: mpsc::Sender<ReminderPreviewResultDto>,
    },
    SendTest {
        alarm: bool,
        reply: mpsc::Sender<ReminderTestResultDto>,
    },
    DismissMissed {
        id: Option<String>,
        reply: mpsc::Sender<RemindersStatusDto>,
    },
    ShowMessage {
        notification: ScheduledNotification,
        reply: mpsc::Sender<bool>,
    },
    #[cfg(target_os = "linux")]
    DBus(linux_dbus::DBusInbound),
    #[cfg(target_os = "windows")]
    WinToast(windows_toast::WinToastInbound),
}

/// Managed Tauri state owning the background desktop reminder scheduler thread.
pub struct ReminderRuntime {
    #[cfg(not(target_os = "android"))]
    tx: Option<mpsc::Sender<RuntimeMsg>>,
}

impl ReminderRuntime {
    /// Starts the background reminder scheduler on desktop, or returns a lightweight Android handle.
    ///
    /// `store_dir` holds the reminder scheduler's own delivery/missed `LocalStore`
    /// (`app_data_dir()`), whereas `caldav_state_dir` is the base directory where CalDAV sync
    /// writes cached calendars ([`crate::integrations::caldav_state_dir`], i.e.
    /// `backend.state_dir()` / `app_config_dir()`).
    pub fn start<R: Runtime>(
        app: AppHandle<R>,
        store_dir: Option<PathBuf>,
        caldav_state_dir: Option<PathBuf>,
    ) -> Self {
        #[cfg(target_os = "android")]
        {
            let _ = (app, store_dir, caldav_state_dir);
            Self {}
        }

        #[cfg(not(target_os = "android"))]
        {
            let (tx, rx) = mpsc::channel::<RuntimeMsg>();
            let tx_clone = tx.clone();

            let app_for_thread = app.clone();
            let spawn_res = thread::Builder::new()
                .name("brulion-reminders".to_owned())
                .spawn(move || {
                    #[cfg(target_os = "linux")]
                    let linux_bus = linux_dbus::SharedLinuxDBus::start(tx_clone.clone());
                    #[cfg(target_os = "windows")]
                    let win_bus = windows_toast::SharedWindowsToastBus::new(tx_clone.clone());

                    let bus_box: Option<Box<dyn NotificationBus>> = {
                        #[cfg(target_os = "linux")]
                        {
                            Some(Box::new(linux_bus.clone()))
                        }
                        #[cfg(target_os = "windows")]
                        {
                            Some(Box::new(win_bus.clone()))
                        }
                        #[cfg(target_os = "macos")]
                        {
                            Some(Box::new(macos_notify::MacOsNotificationBus::new(
                                app_for_thread.clone(),
                            )))
                        }
                        #[cfg(not(any(
                            target_os = "linux",
                            target_os = "windows",
                            target_os = "macos"
                        )))]
                        {
                            None
                        }
                    };

                    // The engine gives "now" in the zone it follows (`follow_time_zone`).
                    let clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync> =
                        Arc::new(|| ZonedDateTime::new(Timestamp::now(), TimeZone::UTC));
                    let mut engine = ReminderEngine::new(
                        bus_box,
                        Arc::new(StdFs::new()),
                        store_dir,
                        caldav_state_dir,
                        system_time_zone_provider(),
                        clock,
                    );
                    engine.set_tray_available(true);

                    // Initial sync against the already-initialized AppBackend.
                    {
                        let state = app_for_thread.state::<Mutex<AppBackend>>();
                        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                        engine.set_locked(backend.is_locked());
                        let followed = engine.follow_time_zone(&mut backend, Instant::now(), true);
                        let outcome = followed.then(engine.sync_state(
                            backend.active_vault_path(),
                            backend.active_index(),
                            backend.settings_snapshot(),
                            true,
                        ));
                        drop(backend);
                        dispatch_engine_outcome(&app_for_thread, &engine, outcome);
                    }

                    loop {
                        let wait = engine.next_wake_delay(Instant::now());
                        match rx.recv_timeout(wait) {
                            Ok(msg) => match msg {
                                RuntimeMsg::SyncNow { force_refresh } => {
                                    let outcome = {
                                        let state = app_for_thread.state::<Mutex<AppBackend>>();
                                        let mut backend =
                                            state.lock().unwrap_or_else(|e| e.into_inner());
                                        engine.set_locked(backend.is_locked());
                                        let followed = engine.follow_time_zone(
                                            &mut backend,
                                            Instant::now(),
                                            true,
                                        );
                                        followed.then(engine.sync_state(
                                            backend.active_vault_path(),
                                            backend.active_index(),
                                            backend.settings_snapshot(),
                                            force_refresh,
                                        ))
                                    };
                                    dispatch_engine_outcome(&app_for_thread, &engine, outcome);
                                }
                                RuntimeMsg::IndexDirty => {
                                    engine.mark_refresh_needed(Instant::now());
                                }
                                RuntimeMsg::Status(reply) => {
                                    let _ = reply.send(engine.status());
                                }
                                RuntimeMsg::PreviewSound {
                                    kind,
                                    choice,
                                    reply,
                                } => {
                                    let (dto, events) = engine.preview_sound(kind, choice);
                                    dispatch_notifier_events(
                                        &app_for_thread,
                                        engine.settings.language,
                                        events,
                                        &tx_clone,
                                    );
                                    let _ = reply.send(dto);
                                }
                                RuntimeMsg::SendTest { alarm, reply } => {
                                    engine.set_locked(crate::ipc_server::backend_is_locked(
                                        &app_for_thread,
                                    ));
                                    let (dto, events) = engine.send_test(alarm);
                                    dispatch_notifier_events(
                                        &app_for_thread,
                                        engine.settings.language,
                                        events,
                                        &tx_clone,
                                    );
                                    let _ = reply.send(dto);
                                }
                                RuntimeMsg::DismissMissed { id, reply } => {
                                    {
                                        let state = app_for_thread.state::<Mutex<AppBackend>>();
                                        let backend =
                                            state.lock().unwrap_or_else(|e| e.into_inner());
                                        engine.set_locked(backend.is_locked());
                                        engine
                                            .dismiss_missed(id.as_deref(), backend.active_index());
                                    }
                                    let _ = reply.send(engine.status());
                                }
                                RuntimeMsg::ShowMessage {
                                    notification,
                                    reply,
                                } => {
                                    engine.set_locked(crate::ipc_server::backend_is_locked(
                                        &app_for_thread,
                                    ));
                                    let (ok, events) = engine.show_message(&notification);
                                    dispatch_notifier_events(
                                        &app_for_thread,
                                        engine.settings.language,
                                        events,
                                        &tx_clone,
                                    );
                                    let _ = reply.send(ok);
                                }
                                #[cfg(target_os = "linux")]
                                RuntimeMsg::DBus(dbus_msg) => {
                                    engine.set_locked(crate::ipc_server::backend_is_locked(
                                        &app_for_thread,
                                    ));
                                    let bus_events = linux_bus.apply_inbound(dbus_msg);
                                    for ev in bus_events {
                                        let n_events = engine.handle_bus_event(ev);
                                        dispatch_notifier_events(
                                            &app_for_thread,
                                            engine.settings.language,
                                            n_events,
                                            &tx_clone,
                                        );
                                    }
                                }
                                #[cfg(target_os = "windows")]
                                RuntimeMsg::WinToast(win_msg) => {
                                    engine.set_locked(crate::ipc_server::backend_is_locked(
                                        &app_for_thread,
                                    ));
                                    let bus_events = win_bus.apply_inbound(win_msg);
                                    for ev in bus_events {
                                        let n_events = engine.handle_bus_event(ev);
                                        dispatch_notifier_events(
                                            &app_for_thread,
                                            engine.settings.language,
                                            n_events,
                                            &tx_clone,
                                        );
                                    }
                                }
                            },
                            Err(mpsc::RecvTimeoutError::Timeout) => {
                                let outcome = {
                                    let state = app_for_thread.state::<Mutex<AppBackend>>();
                                    let mut backend =
                                        state.lock().unwrap_or_else(|e| e.into_inner());
                                    engine.set_locked(backend.is_locked());
                                    let now_mono = Instant::now();
                                    let followed =
                                        engine.follow_time_zone(&mut backend, now_mono, false);
                                    followed.then(engine.tick(backend.active_index(), now_mono))
                                };
                                dispatch_engine_outcome(&app_for_thread, &engine, outcome);
                            }
                            Err(mpsc::RecvTimeoutError::Disconnected) => {
                                engine.stop_scheduler();
                                break;
                            }
                        }
                    }
                });

            if let Err(err) = spawn_res {
                log::warn!("cannot spawn reminder scheduler thread: {err}");
                return Self { tx: None };
            }

            Self { tx: Some(tx) }
        }
    }

    /// Schedules a debounced reminder refresh after note/task edits or external filesystem changes.
    pub fn notify_index_changed(&self) {
        #[cfg(not(target_os = "android"))]
        if let Some(tx) = self.tx.as_ref() {
            let _ = tx.send(RuntimeMsg::IndexDirty);
        }
    }

    /// Immediately re-syncs vault attachment and reminder settings into the background scheduler.
    pub fn notify_settings_or_vault_changed(&self, force_refresh: bool) {
        #[cfg(target_os = "android")]
        let _ = force_refresh;
        #[cfg(not(target_os = "android"))]
        if let Some(tx) = self.tx.as_ref() {
            let _ = tx.send(RuntimeMsg::SyncNow { force_refresh });
        }
    }

    /// Dispatches an immediate desktop OS notification for an extension (`brulion.notify` or a
    /// finished extension timer). Returns `true` only when a real OS notification bus accepted it;
    /// returns `false` on headless hosts, tray-only fallback, or Android (Android calls
    /// `brulion-android` directly).
    pub fn show_extension_notification(
        &self,
        id: String,
        title: String,
        body: String,
        path: Option<String>,
    ) -> bool {
        #[cfg(target_os = "android")]
        {
            let _ = (id, title, body, path);
            false
        }
        #[cfg(not(target_os = "android"))]
        {
            let Some(tx) = self.tx.as_ref() else {
                return false;
            };
            let mut n = ScheduledNotification::new(id, system_now_zoned(&TimeZone::system()));
            n.title = title;
            n.body = body;
            n.path = path.unwrap_or_default();
            n.alarm = false;
            n.task_line = None;
            let (reply_tx, reply_rx) = mpsc::channel();
            if tx
                .send(RuntimeMsg::ShowMessage {
                    notification: n,
                    reply: reply_tx,
                })
                .is_err()
            {
                return false;
            }
            reply_rx
                .recv_timeout(Duration::from_secs(2))
                .unwrap_or(false)
        }
    }
}

#[cfg(not(target_os = "android"))]
fn dispatch_engine_outcome<R: Runtime>(
    app: &AppHandle<R>,
    engine: &ReminderEngine,
    outcome: EngineOutcome,
) {
    let mut should_emit_upcoming = false;
    for ev in outcome.scheduler_events {
        match ev {
            SchedulerEvent::Fired(n) => {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                backend.record_runtime_notification(
                    format!("fired:{}", n.id),
                    NotificationKind::Reminder,
                    n.title.clone(),
                    n.body.clone(),
                    if n.path.is_empty() {
                        None
                    } else {
                        Some(n.path.clone())
                    },
                );
                should_emit_upcoming = true;
            }
            SchedulerEvent::UpcomingChanged => {
                should_emit_upcoming = true;
            }
            SchedulerEvent::MissedChanged => {}
        }
    }

    if outcome.newly_missed_count > 0 {
        let _ = app.emit(
            SHELL_EVENT,
            ShellEvent::Toast {
                id: format!("missed-reminders-{}", outcome.newly_missed_count),
                message: localized_missed_toast(
                    engine.settings.language,
                    outcome.newly_missed_count,
                ),
                tone: Some(ToastTone::Warning),
                action_label: None,
                action_command_id: None,
            },
        );
    }

    if should_emit_upcoming && !engine.is_locked() {
        let upcoming = {
            let state = app.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            if backend.is_locked() {
                None
            } else {
                backend.current_upcoming_reminder()
            }
        };
        if let Some(reminder) = upcoming {
            let _ = app.emit(SHELL_EVENT, ShellEvent::ReminderUpcoming { reminder });
        }
    }

    // Outbound notifier events emitted directly during tick/sync (e.g. tray fallback or errors).
    if !outcome.notifier_events.is_empty() {
        let (dummy_tx, _) = mpsc::channel();
        dispatch_notifier_events(
            app,
            engine.settings.language,
            outcome.notifier_events,
            &dummy_tx,
        );
    }
}

#[cfg(not(target_os = "android"))]
fn dispatch_notifier_events<R: Runtime>(
    app: &AppHandle<R>,
    language: UiLanguage,
    events: Vec<NotifierEvent>,
    runtime_tx: &mpsc::Sender<RuntimeMsg>,
) {
    for ev in events {
        match ev {
            NotifierEvent::Activated { path, .. } => {
                #[cfg(desktop)]
                crate::tray::reveal_main_window(app);
                if crate::ipc_server::backend_is_locked(app) {
                    continue;
                }
                if let Some(day) = path.strip_prefix("calendar:") {
                    let target = NavigateTarget {
                        destination: DestinationKind::Calendar,
                        date: (!day.trim().is_empty()).then(|| day.trim().to_owned()),
                        ..NavigateTarget::destination(DestinationKind::Calendar)
                    };
                    let _ = app.emit(SHELL_EVENT, ShellEvent::Navigate { target });
                } else if !path.is_empty() {
                    let target = NavigateTarget {
                        destination: DestinationKind::Page,
                        page_id: Some(path),
                        ..NavigateTarget::destination(DestinationKind::Page)
                    };
                    let _ = app.emit(SHELL_EVENT, ShellEvent::Navigate { target });
                }
            }
            NotifierEvent::SnoozeRequested {
                notification,
                minutes,
            } => {
                if notification.id.starts_with(TEST_NOTIFICATION_PREFIX)
                    || notification.path.is_empty()
                {
                    let _ = app.emit(
                        SHELL_EVENT,
                        ShellEvent::Toast {
                            id: format!("snooze-test-{}", notification.id),
                            message: localized_snooze_toast(language, minutes),
                            tone: Some(ToastTone::Success),
                            action_label: None,
                            action_command_id: None,
                        },
                    );
                    continue;
                }
                if crate::ipc_server::backend_is_locked(app) {
                    continue;
                }
                let res = {
                    let state = app.state::<Mutex<AppBackend>>();
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    if backend.is_locked() {
                        continue;
                    }
                    backend.snooze_reminder(&notification, minutes)
                };
                match res {
                    Ok((changed, shell_events)) => {
                        for shell_ev in shell_events {
                            let _ = app.emit(SHELL_EVENT, shell_ev);
                        }
                        if changed {
                            let _ = runtime_tx.send(RuntimeMsg::SyncNow {
                                force_refresh: true,
                            });
                            let _ = app.emit(
                                SHELL_EVENT,
                                ShellEvent::Toast {
                                    id: format!("snooze-{}", notification.id),
                                    message: localized_snooze_toast(language, minutes),
                                    tone: Some(ToastTone::Success),
                                    action_label: None,
                                    action_command_id: None,
                                },
                            );
                        } else {
                            log::warn!(
                                "snooze of reminder {} left the note unchanged: the reminder is no longer in it",
                                notification.path
                            );
                        }
                    }
                    Err(err) => {
                        log::warn!("failed to snooze reminder {}: {err}", notification.path);
                    }
                }
            }
            NotifierEvent::DoneRequested { notification, day } => {
                if notification.id.starts_with(TEST_NOTIFICATION_PREFIX)
                    || notification.path.is_empty()
                {
                    let _ = app.emit(
                        SHELL_EVENT,
                        ShellEvent::Toast {
                            id: format!("done-test-{}", notification.id),
                            message: localized_done_toast(language),
                            tone: Some(ToastTone::Success),
                            action_label: None,
                            action_command_id: None,
                        },
                    );
                    continue;
                }
                if crate::ipc_server::backend_is_locked(app) {
                    continue;
                }
                let res = {
                    let state = app.state::<Mutex<AppBackend>>();
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    if backend.is_locked() {
                        continue;
                    }
                    backend.complete_task(&notification, day)
                };
                match res {
                    Ok((changed, shell_events)) => {
                        for shell_ev in shell_events {
                            let _ = app.emit(SHELL_EVENT, shell_ev);
                        }
                        if changed {
                            let _ = runtime_tx.send(RuntimeMsg::SyncNow {
                                force_refresh: true,
                            });
                            let _ = app.emit(
                                SHELL_EVENT,
                                ShellEvent::Toast {
                                    id: format!("done-{}", notification.id),
                                    message: localized_done_toast(language),
                                    tone: Some(ToastTone::Success),
                                    action_label: None,
                                    action_command_id: None,
                                },
                            );
                        } else {
                            log::warn!(
                                "done of task {} left the note unchanged: the task is no longer in it",
                                notification.path
                            );
                        }
                    }
                    Err(err) => {
                        log::warn!("failed to complete task {}: {err}", notification.path);
                    }
                }
            }
            NotifierEvent::TrayMessageRequested { title, body } => {
                let message = if body.is_empty() {
                    title
                } else {
                    format!("{title} — {body}")
                };
                let _ = app.emit(
                    SHELL_EVENT,
                    ShellEvent::Toast {
                        id: format!("tray-reminder-{}", Timestamp::now().as_millisecond()),
                        message,
                        tone: Some(ToastTone::Warning),
                        action_label: None,
                        action_command_id: None,
                    },
                );
            }
            NotifierEvent::ErrorOccurred(message) => {
                let _ = app.emit(
                    SHELL_EVENT,
                    ShellEvent::Toast {
                        id: format!("reminder-err-{}", Timestamp::now().as_millisecond()),
                        message,
                        tone: Some(ToastTone::Danger),
                        action_label: None,
                        action_command_id: None,
                    },
                );
            }
            NotifierEvent::SoundPicked { .. } | NotifierEvent::ActivationToken(_) => {}
        }
    }
}

fn fallback_status_from_backend(backend: &AppBackend) -> RemindersStatusDto {
    let settings = backend.settings_snapshot();
    let tz = backend.time_zone().clone();
    let now = local(TimeZone::system().to_datetime(Timestamp::now()), &tz)
        .unwrap_or_else(|| system_now_zoned(&tz));
    let upcoming_list = backend
        .active_index()
        .map(|idx| {
            upcoming_notifications(idx, &now, 14, 64, settings.language.to_dates_locale())
                .notifications
        })
        .unwrap_or_default();
    let next_fire_at = upcoming_list.first().map(|n| format_local_stamp(&n.at));
    let upcoming: Vec<UpcomingReminderItemDto> = upcoming_list
        .iter()
        .take(MAX_UPCOMING_IN_STATUS)
        .map(upcoming_to_dto)
        .collect();

    #[cfg(target_os = "android")]
    let (backend_name, offered_modes, supports_files, theme_sounds, has_sys_settings) = (
        "android".to_owned(),
        vec![
            ReminderSoundMode::Default,
            ReminderSoundMode::Custom,
            ReminderSoundMode::Vibrate,
            ReminderSoundMode::Silent,
        ],
        false,
        Vec::new(),
        true,
    );

    #[cfg(not(target_os = "android"))]
    let (backend_name, offered_modes, supports_files, theme_sounds, has_sys_settings) = (
        "none".to_owned(),
        vec![
            ReminderSoundMode::Default,
            ReminderSoundMode::Custom,
            ReminderSoundMode::Silent,
        ],
        cfg!(target_os = "linux"),
        if cfg!(target_os = "linux") {
            desktop_theme_sounds()
        } else {
            Vec::new()
        },
        false,
    );

    RemindersStatusDto {
        backend: backend_name,
        can_show: cfg!(target_os = "android"),
        reminders_enabled: settings.reminders_enabled,
        snooze_minutes: settings.snooze_minutes,
        alarm_ring_minutes: settings.alarm_ring_minutes,
        notify_missed: settings.notify_missed,
        background_check_minutes: settings.background_check_minutes,
        reminder_sound: settings.reminder_sound.into(),
        alarm_sound: settings.alarm_sound.into(),
        offered_sound_modes: offered_modes,
        supports_sound_files: supports_files,
        theme_sounds,
        has_system_sound_picker: cfg!(target_os = "android"),
        has_system_sound_settings: has_sys_settings,
        upcoming_count: upcoming_list.len(),
        ringing_count: 0,
        time_zone: Some(time_zone_label(&tz, now.timestamp())),
        time_zone_changed_at: None,
        next_fire_at,
        upcoming,
        missed: Vec::new(),
    }
}

#[cfg(any(target_os = "android", test))]
const ANDROID_TEST_ALARM_ID: i32 = -99_001;
#[cfg(any(target_os = "android", test))]
const ANDROID_TEST_REMINDER_ID: i32 = -99_002;

/// How far ahead the Android schedule reads the cached calendars' alarms: the window the page
/// reads the notes' reminders in (`calendar.range` of today + 90 days, `appStore.ts`).
const ANDROID_CALDAV_WINDOW_DAYS: i64 = 90;

/// `n` as the native scheduler's `AndroidReminder`; an alarm with no ring time of its own rings
/// for `default_ring_minutes`.
fn android_reminder_of(
    n: &ScheduledNotification,
    default_ring_minutes: i32,
) -> tauri_plugin_brulion_android::AndroidReminder {
    tauri_plugin_brulion_android::AndroidReminder {
        id: n.native_id,
        title: n.title.clone(),
        body: n.body.clone(),
        at: n.at.timestamp().as_millisecond(),
        alarm: n.alarm,
        path: n.path.clone(),
        line: i32::try_from(n.line).unwrap_or(0),
        ring_minutes: n.alarm.then(|| {
            let mins = if n.ring_minutes > 0 {
                n.ring_minutes
            } else {
                default_ring_minutes
            };
            u32::try_from(mins.clamp(1, 60))
                .unwrap_or(tauri_plugin_brulion_android::DEFAULT_RING_MINUTES)
        }),
    }
}

/// The alarms (`VALARM`) of the notebook's cached CalDAV calendars and subscriptions for the
/// Android scheduler: those ringing after `now` and within [`ANDROID_CALDAV_WINDOW_DAYS`], read
/// in `now`'s zone. None while reminders are off or the notebook has no calendar store;
/// `collect` ([`crate::integrations::collect_caldav_event_alarms`] in the app) leaves out the
/// calendars whose alarms are off. Audio alarms ring for the settings' ring time, as the desktop
/// scheduler's do. Sorted by time, the soonest
/// [`MAX_REMINDERS`](tauri_plugin_brulion_android::MAX_REMINDERS), native ids unique among them.
fn android_caldav_alarms(
    caldav_dir: Option<&Path>,
    settings: &AppSettingsSnapshot,
    now: &ZonedDateTime,
    collect: &CaldavAlarmCollector,
) -> Vec<ScheduledNotification> {
    let Some(dir) = caldav_dir.filter(|_| settings.reminders_enabled) else {
        return Vec::new();
    };
    let Ok(to) = now.checked_add(jiff::Span::new().days(ANDROID_CALDAV_WINDOW_DAYS)) else {
        return Vec::new();
    };
    let mut alarms = collect(
        dir,
        now,
        &to,
        now.time_zone(),
        settings.language.to_dates_locale(),
    );
    alarms.retain(|n| n.at.timestamp() > now.timestamp());
    alarms.truncate(tauri_plugin_brulion_android::MAX_REMINDERS);
    for n in &mut alarms {
        n.ring_minutes = settings.alarm_ring_minutes;
    }
    assign_native_ids(&mut alarms);
    alarms
}

/// [`android_caldav_alarms`] of the notebook that is open, with the settings they were read
/// under: the calendar store the CalDAV sync of this device writes
/// ([`crate::integrations::caldav_store_dir_for_vault`]), read off the async runtime's threads.
/// None with no notebook open.
async fn open_notebook_caldav_alarms<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(AppSettingsSnapshot, Vec<ScheduledNotification>), String> {
    let (settings, vault_root, state_dir, tz) = {
        let state = app
            .try_state::<Mutex<AppBackend>>()
            .ok_or_else(|| "Backend state is not initialized".to_owned())?;
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        // The state folder as `caldav_sync_now`, `caldav_list_events`, and `ReminderEngine` resolve it.
        let state_dir = crate::integrations::caldav_state_dir(app, &backend);
        (
            backend.settings_snapshot(),
            backend.active_vault_path().map(str::to_owned),
            state_dir,
            backend.time_zone().clone(),
        )
    };
    let Some(vault_root) = vault_root.filter(|_| settings.reminders_enabled) else {
        return Ok((settings, Vec::new()));
    };
    let read_under = settings.clone();
    let alarms = tauri::async_runtime::spawn_blocking(move || {
        let dir =
            crate::integrations::caldav_store_dir_for_vault(state_dir.as_deref(), &vault_root);
        let collect: CaldavAlarmCollector =
            Arc::new(crate::integrations::collect_caldav_event_alarms);
        android_caldav_alarms(
            dir.as_deref(),
            &read_under,
            &system_now_zoned(&tz),
            &collect,
        )
    })
    .await
    .map_err(|e| format!("Reading the calendars' alarms failed: {e}"))?;
    Ok((settings, alarms))
}

/// The Android alarm schedule: the notes' upcoming reminders (`notes`, native ids assigned)
/// joined by the cached calendars' alarms (`caldav`, see [`android_caldav_alarms`]) — one entry
/// per notification id, sorted by time, the soonest
/// [`MAX_REMINDERS`](tauri_plugin_brulion_android::MAX_REMINDERS), native ids unique in the whole
/// set (`merge_notifications`, as the desktop scheduler joins its extra source).
#[cfg(any(target_os = "android", test))]
fn android_schedule_notifications(
    notes: &[ScheduledNotification],
    caldav: &[ScheduledNotification],
) -> Vec<ScheduledNotification> {
    let mut list: Vec<ScheduledNotification> =
        notes.iter().filter(|n| n.native_id != 0).cloned().collect();
    let mut known: std::collections::HashSet<&str> = notes.iter().map(|n| n.id.as_str()).collect();
    let extra: Vec<ScheduledNotification> = caldav
        .iter()
        .filter(|n| known.insert(n.id.as_str()))
        .cloned()
        .collect();
    merge_notifications(
        &mut list,
        &extra,
        Some(tauri_plugin_brulion_android::MAX_REMINDERS),
        &mut 0,
    );
    list
}

/// Builds the full `AndroidReminder` batch sent to `brulion-android::schedule_reminders` when
/// firing a test reminder or test alarm on Android.
///
/// `AlarmScheduler.replaceAll` replaces all non-snoozed alarms, so we preserve all currently
/// upcoming reminders (the notes' and the cached calendars', [`android_schedule_notifications`])
/// alongside the near-immediate test item (which uses a dedicated negative ID that never collides
/// with positive 31-bit `native_id`s).
#[cfg(any(target_os = "android", test))]
fn build_android_test_schedule(
    upcoming: &[ScheduledNotification],
    payload: &ScheduledNotification,
    fire_at_ms: i64,
    default_ring_minutes: i32,
) -> Vec<tauri_plugin_brulion_android::AndroidReminder> {
    let mut items: Vec<tauri_plugin_brulion_android::AndroidReminder> = upcoming
        .iter()
        .filter(|n| n.native_id != 0)
        .map(|n| android_reminder_of(n, default_ring_minutes))
        .collect();

    let test_id = if payload.alarm {
        ANDROID_TEST_ALARM_ID
    } else {
        ANDROID_TEST_REMINDER_ID
    };
    items.push(tauri_plugin_brulion_android::AndroidReminder {
        id: test_id,
        title: payload.title.clone(),
        body: payload.body.clone(),
        at: fire_at_ms,
        alarm: payload.alarm,
        path: payload.path.clone(),
        line: i32::try_from(payload.line).unwrap_or(0),
        ring_minutes: payload.alarm.then(|| {
            u32::try_from(payload.ring_minutes.clamp(1, 60))
                .unwrap_or(tauri_plugin_brulion_android::DEFAULT_RING_MINUTES)
        }),
    });
    items
}

#[cfg(any(target_os = "android", test))]
fn android_preview_sound_result(
    language: UiLanguage,
    kind: SoundKind,
    effective_mode: ReminderSoundMode,
) -> ReminderPreviewResultDto {
    if effective_mode == ReminderSoundMode::Silent {
        let message = match language {
            UiLanguage::Pl => {
                "Tryb cichy — powiadomienie zostanie wyświetlone bez dźwięku.".to_owned()
            }
            UiLanguage::De => "Stummmodus — Benachrichtigung wird ohne Ton angezeigt.".to_owned(),
            UiLanguage::En => "Silent mode — notification will be shown without sound.".to_owned(),
        };
        return ReminderPreviewResultDto { ok: true, message };
    }
    let message = match (kind, language) {
        (SoundKind::Alarm, UiLanguage::Pl) => {
            "Na Androidzie odsłuchaj dźwięk alarmu w systemowym wyborze dzwonka lub użyj przycisku „Wyślij testowy alarm”."
                .to_owned()
        }
        (SoundKind::Alarm, UiLanguage::De) => {
            "Auf Android kannst du den Weckton in der System-Klingeltonauswahl anhören oder „Testalarm senden“ verwenden."
                .to_owned()
        }
        (SoundKind::Alarm, UiLanguage::En) => {
            "On Android, preview alarm tones in the system ringtone picker or use Send test alarm."
                .to_owned()
        }
        (SoundKind::Reminder, UiLanguage::Pl) => {
            "Na Androidzie odsłuchaj dźwięk przypomnienia w systemowym wyborze dzwonka lub użyj przycisku „Wyślij testowe przypomnienie”."
                .to_owned()
        }
        (SoundKind::Reminder, UiLanguage::De) => {
            "Auf Android kannst du den Erinnerungston in der System-Klingeltonauswahl anhören oder „Test-Erinnerung senden“ verwenden."
                .to_owned()
        }
        (SoundKind::Reminder, UiLanguage::En) => {
            "On Android, preview reminder tones in the system ringtone picker or use Send test reminder."
                .to_owned()
        }
    };
    ReminderPreviewResultDto { ok: false, message }
}

/// Returns live reminder scheduler status, platform notification capabilities, upcoming reminders,
/// and missed reminders.
#[tauri::command]
pub async fn reminders_status<R: Runtime>(app: AppHandle<R>) -> Result<RemindersStatusDto, String> {
    crate::startup::wait_ready(&app).await?;
    #[cfg(not(target_os = "android"))]
    if let Some(tx) = app
        .try_state::<ReminderRuntime>()
        .and_then(|rt| rt.tx.clone())
    {
        let (reply_tx, reply_rx) = mpsc::channel();
        if tx.send(RuntimeMsg::Status(reply_tx)).is_ok()
            && let Ok(dto) = tauri::async_runtime::spawn_blocking(move || {
                reply_rx.recv_timeout(Duration::from_secs(3))
            })
            .await
            .map_err(|e| e.to_string())?
        {
            return Ok(dto);
        }
    }
    let state = app
        .try_state::<Mutex<AppBackend>>()
        .ok_or_else(|| "Backend state is not initialized".to_owned())?;
    let backend = state.lock().unwrap_or_else(|e| e.into_inner());
    Ok(fallback_status_from_backend(&backend))
}

/// Plays a short sound preview for `"reminder"` or `"alarm"` using the optional candidate sound
/// (or the currently saved setting).
#[tauri::command]
pub async fn reminders_preview_sound<R: Runtime>(
    app: AppHandle<R>,
    kind: String,
    sound: Option<ReminderSoundChoiceDto>,
) -> Result<ReminderPreviewResultDto, String> {
    crate::startup::wait_ready(&app).await?;
    let parsed_kind = parse_sound_kind(&kind)?;
    #[cfg(target_os = "android")]
    {
        let settings = {
            let state = app
                .try_state::<Mutex<AppBackend>>()
                .ok_or_else(|| "Backend state is not initialized".to_owned())?;
            let backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.settings_snapshot()
        };
        let effective_mode = sound.map(|s| s.mode).unwrap_or_else(|| match parsed_kind {
            SoundKind::Alarm => settings.alarm_sound.mode,
            SoundKind::Reminder => settings.reminder_sound.mode,
        });
        Ok(android_preview_sound_result(
            settings.language,
            parsed_kind,
            effective_mode,
        ))
    }
    #[cfg(not(target_os = "android"))]
    {
        let choice = sound.map(SoundChoice::from);
        if let Some(tx) = app
            .try_state::<ReminderRuntime>()
            .and_then(|rt| rt.tx.clone())
        {
            let (reply_tx, reply_rx) = mpsc::channel();
            if tx
                .send(RuntimeMsg::PreviewSound {
                    kind: parsed_kind,
                    choice,
                    reply: reply_tx,
                })
                .is_ok()
                && let Ok(dto) = tauri::async_runtime::spawn_blocking(move || {
                    reply_rx.recv_timeout(Duration::from_secs(5))
                })
                .await
                .map_err(|e| e.to_string())?
            {
                return Ok(dto);
            }
        }
        let language = {
            let state = app
                .try_state::<Mutex<AppBackend>>()
                .ok_or_else(|| "Backend state is not initialized".to_owned())?;
            let backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.settings_snapshot().language
        };
        Ok(ReminderPreviewResultDto {
            ok: false,
            message: localized_preview_message(language, false, parsed_kind),
        })
    }
}

/// Immediately dispatches a test reminder (or test alarm when `alarm: true`) through the active
/// OS notification backend so the user can verify delivery and action buttons.
#[tauri::command]
pub async fn reminders_send_test<R: Runtime>(
    app: AppHandle<R>,
    alarm: Option<bool>,
) -> Result<ReminderTestResultDto, String> {
    crate::startup::wait_ready(&app).await?;
    let is_alarm = alarm.unwrap_or(false);
    #[cfg(not(target_os = "android"))]
    if let Some(tx) = app
        .try_state::<ReminderRuntime>()
        .and_then(|rt| rt.tx.clone())
    {
        let (reply_tx, reply_rx) = mpsc::channel();
        if tx
            .send(RuntimeMsg::SendTest {
                alarm: is_alarm,
                reply: reply_tx,
            })
            .is_ok()
            && let Ok(dto) = tauri::async_runtime::spawn_blocking(move || {
                reply_rx.recv_timeout(Duration::from_secs(5))
            })
            .await
            .map_err(|e| e.to_string())?
        {
            return Ok(dto);
        }
    }
    let settings = {
        let state = app
            .try_state::<Mutex<AppBackend>>()
            .ok_or_else(|| "Backend state is not initialized".to_owned())?;
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.settings_snapshot()
    };

    #[cfg(target_os = "android")]
    {
        let (tz, upcoming_list) = {
            let state = app
                .try_state::<Mutex<AppBackend>>()
                .ok_or_else(|| "Backend state is not initialized".to_owned())?;
            let backend = state.lock().unwrap_or_else(|e| e.into_inner());
            let tz = backend.time_zone().clone();
            let now_z = system_now_zoned(&tz);
            let list = backend
                .active_index()
                .map(|idx| {
                    upcoming_notifications(
                        idx,
                        &now_z,
                        14,
                        i32::try_from(tauri_plugin_brulion_android::MAX_REMINDERS)
                            .unwrap_or(i32::MAX),
                        settings.language.to_dates_locale(),
                    )
                    .notifications
                })
                .unwrap_or_default();
            (tz, list)
        };
        // The set replaces the phone's whole schedule: the calendars' alarms stay in it too.
        let caldav = open_notebook_caldav_alarms(&app)
            .await
            .map(|(_, alarms)| alarms)
            .unwrap_or_default();
        let schedule = android_schedule_notifications(&upcoming_list, &caldav);
        let now = system_now_zoned(&tz);
        let payload = test_notification_payload(
            now.clone(),
            is_alarm,
            settings.alarm_ring_minutes,
            settings.language,
            1,
        );
        let fire_at_ms = now.timestamp().as_millisecond().saturating_add(1_500);
        let items = build_android_test_schedule(
            &schedule,
            &payload,
            fire_at_ms,
            settings.alarm_ring_minutes,
        );
        // No settings: the page sends them with its own schedule, the phone keeps what it has.
        let ok = match tauri_plugin_brulion_android::schedule_reminders(&app, items, None).await {
            Ok(res) if res.scheduled > 0 => true,
            other => {
                match other {
                    Ok(res) => log::warn!(
                        "brulion-android schedule_reminders scheduled 0 items (exact={}); falling back to notification plugin",
                        res.exact
                    ),
                    Err(err) => log::warn!(
                        "brulion-android schedule_reminders test dispatch failed ({err}); falling back to notification plugin"
                    ),
                }
                use tauri_plugin_notification::NotificationExt;
                let channel_id = if is_alarm { "alarms" } else { "reminders" };
                app.notification()
                    .builder()
                    .channel_id(channel_id)
                    .title(&payload.title)
                    .body(&payload.body)
                    .show()
                    .is_ok()
            }
        };
        Ok(ReminderTestResultDto {
            ok,
            backend: "android".to_owned(),
            message: localized_test_result_message(settings.language, ok, is_alarm, "android"),
        })
    }

    #[cfg(not(target_os = "android"))]
    {
        Ok(ReminderTestResultDto {
            ok: false,
            backend: "none".to_owned(),
            message: localized_test_result_message(settings.language, false, is_alarm, "none"),
        })
    }
}

/// The alarms (`VALARM`) of the open notebook's cached CalDAV calendars and ICS subscriptions
/// for the Android scheduler ([`android_caldav_alarms`]): the page joins them to the notes'
/// reminders it hands to `brulion-android`'s `schedule_reminders`, which replaces the whole set.
/// Tapping one opens the calendar on the event's day (`path` is `calendar:<day>`).
#[tauri::command]
pub async fn reminders_android_caldav_alarms<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<tauri_plugin_brulion_android::AndroidReminder>, String> {
    crate::startup::wait_ready(&app).await?;
    let (settings, alarms) = open_notebook_caldav_alarms(&app).await?;
    Ok(alarms
        .iter()
        .map(|n| android_reminder_of(n, settings.alarm_ring_minutes))
        .collect())
}

/// Dismisses one missed reminder by `id`, or clears all missed reminders when `id` is omitted.
#[tauri::command]
pub async fn reminders_dismiss_missed<R: Runtime>(
    app: AppHandle<R>,
    id: Option<String>,
) -> Result<RemindersStatusDto, String> {
    crate::startup::wait_ready(&app).await?;
    #[cfg(target_os = "android")]
    let _ = id;
    #[cfg(not(target_os = "android"))]
    if let Some(tx) = app
        .try_state::<ReminderRuntime>()
        .and_then(|rt| rt.tx.clone())
    {
        let (reply_tx, reply_rx) = mpsc::channel();
        if tx
            .send(RuntimeMsg::DismissMissed {
                id,
                reply: reply_tx,
            })
            .is_ok()
            && let Ok(dto) = tauri::async_runtime::spawn_blocking(move || {
                reply_rx.recv_timeout(Duration::from_secs(3))
            })
            .await
            .map_err(|e| e.to_string())?
        {
            return Ok(dto);
        }
    }
    let state = app
        .try_state::<Mutex<AppBackend>>()
        .ok_or_else(|| "Backend state is not initialized".to_owned())?;
    let backend = state.lock().unwrap_or_else(|e| e.into_inner());
    Ok(fallback_status_from_backend(&backend))
}

#[cfg(test)]
mod tests {
    use brulion_app_notify::testing::FakeBus;
    use brulion_app_notify::{BusEvent, DESKTOP_APP_ID, HintValue, build_toast_xml};
    use brulion_host::testing::FixedClock;
    use brulion_vault::MemFs;
    use serde_json::json;

    use super::*;

    fn zoned(y: i16, m: i8, d: i8, hh: i8, mm: i8) -> ZonedDateTime {
        local(jiff::civil::date(y, m, d).at(hh, mm, 0, 0), &TimeZone::UTC).unwrap()
    }

    #[test]
    fn engine_schedules_fires_snoozes_completes_and_persists_missed_reminders() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::write(
            vault_dir.join("Zadania.md"),
            concat!(
                "- TODO Zażółć gęślą jaźń ⏰ 2026-12-07 14:00\n",
                "- TODO Ważny alarm ⏰! 2026-12-07 14:05\n",
            ),
        )
        .unwrap();

        let clock_state = Arc::new(Mutex::new(zoned(2026, 12, 7, 13, 55)));
        let clock_for_engine = Arc::clone(&clock_state);
        let engine_clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync> =
            Arc::new(move || clock_for_engine.lock().unwrap().clone());

        let fake_bus = FakeBus::new();
        let mut engine = ReminderEngine::new(
            Some(Box::new(fake_bus.clone())),
            Arc::new(StdFs::new()),
            Some(tmp.path().join("state")),
            Some(tmp.path().join("state")),
            Arc::new(|| TimeZone::UTC),
            engine_clock,
        );

        let fixed_host_clock = Arc::new(FixedClock::new(
            jiff::civil::date(2026, 12, 7).at(13, 55, 0, 0),
            1_796_651_700_000,
        ));
        let mut backend = AppBackend::with_shell_config(
            Arc::new(StdFs::new()),
            fixed_host_clock,
            brulion_app_shell::ShellConfig {
                vault_path: Some(vault_dir.to_string_lossy().into_owned()),
                time_zone: TimeZone::UTC,
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );

        // Configure custom reminder sound and snooze duration.
        let settings: AppSettingsSnapshot = serde_json::from_value(
            backend
                .dispatch(
                    "settings.set",
                    json!({
                        "patch": {
                            "snoozeMinutes": 15,
                            "alarmRingMinutes": 5,
                            "reminderSound": { "mode": "custom", "uri": "bell", "title": "Bell" },
                            "alarmSound": { "mode": "custom", "uri": "/usr/share/sounds/alarm.oga", "title": "alarm.oga" }
                        }
                    }),
                )
                .unwrap(),
        )
        .unwrap();

        let initial = engine.sync_state(
            backend.active_vault_path(),
            backend.active_index(),
            settings.clone(),
            true,
        );
        assert!(initial.notifier_events.is_empty());
        let st = engine.status();
        assert_eq!(st.backend, "dbus");
        assert!(st.can_show);
        assert_eq!(st.upcoming_count, 2);
        assert_eq!(st.snooze_minutes, 15);
        assert_eq!(st.alarm_ring_minutes, 5);
        assert_eq!(st.next_fire_at.as_deref(), Some("2026-12-07 14:00"));

        // Advance clock to 14:00: regular reminder fires with custom sound hint & action buttons.
        *clock_state.lock().unwrap() = zoned(2026, 12, 7, 14, 0);
        let fired = engine.tick(backend.active_index(), Instant::now());
        assert_eq!(fired.scheduler_events.len(), 1);
        assert_eq!(fake_bus.borrow().sent.len(), 1);
        let first_notif = fake_bus.borrow().sent[0].clone();
        assert!(first_notif.summary.contains("Zażółć gęślą jaźń"));
        assert_eq!(
            first_notif.hints.get("sound-name"),
            Some(&HintValue::String("bell".to_owned()))
        );
        assert!(first_notif.actions.iter().any(|a| a == "snooze"));
        assert!(first_notif.actions.iter().any(|a| a == "done"));

        // Simulate clicking "Snooze 15 min" on notification id 101 (FakeBus pre-increments from 100).
        let snooze_events = engine.handle_bus_event(BusEvent::ActionInvoked {
            id: 101,
            action: "snooze".to_owned(),
        });
        assert_eq!(snooze_events.len(), 1);
        match &snooze_events[0] {
            NotifierEvent::SnoozeRequested {
                notification,
                minutes,
            } => {
                assert_eq!(*minutes, 15);
                let (changed, _) = backend.snooze_reminder(notification, *minutes).unwrap();
                assert!(changed);
            }
            other => panic!("expected SnoozeRequested, got {other:?}"),
        }

        // Advance clock to 14:05: alarm fires with sound-file hint, urgency=2, resident=true, and rings!
        *clock_state.lock().unwrap() = zoned(2026, 12, 7, 14, 5);
        let _ = engine.tick(backend.active_index(), Instant::now());
        assert_eq!(fake_bus.borrow().sent.len(), 2);
        let alarm_notif = fake_bus.borrow().sent[1].clone();
        assert_eq!(alarm_notif.hints.get("urgency"), Some(&HintValue::Byte(2)));
        assert_eq!(
            alarm_notif.hints.get("resident"),
            Some(&HintValue::Bool(true))
        );
        assert_eq!(
            alarm_notif.hints.get("sound-file"),
            Some(&HintValue::String("/usr/share/sounds/alarm.oga".to_owned()))
        );
        assert_eq!(engine.status().ringing_count, 1);

        // Verify Windows Toast XML generation for the exact same alarm payload.
        let xml = build_toast_xml(&alarm_notif, 102);
        assert!(xml.contains("scenario=\"alarm\""));
        assert!(xml.contains("brulion-toast:id=102&amp;action=snooze"));
        assert!(xml.contains("brulion-toast:id=102&amp;action=done"));

        // Clicking "Done" on the alarm stops ringing and marks the task done on disk.
        let done_events = engine.handle_bus_event(BusEvent::ActionInvoked {
            id: 102,
            action: "done".to_owned(),
        });
        assert_eq!(engine.status().ringing_count, 0);
        match &done_events[0] {
            NotifierEvent::DoneRequested { notification, day } => {
                let (changed, _) = backend.complete_task(notification, *day).unwrap();
                assert!(changed);
            }
            other => panic!("expected DoneRequested, got {other:?}"),
        }
        let disk_text = std::fs::read_to_string(vault_dir.join("Zadania.md")).unwrap();
        assert!(disk_text.contains("DONE Ważny alarm"));

        // Preview sound and test notification both dispatch through the bus.
        let (preview, _) = engine.preview_sound(SoundKind::Reminder, None);
        assert!(preview.ok);
        let (test_res, _) = engine.send_test(false);
        assert!(test_res.ok);
        assert_eq!(test_res.backend, "dbus");
        assert_eq!(DESKTOP_APP_ID, "io.github.januszbit.brulion");
    }

    const STALE_FIRST: &str = "- [ ] Zadanie ąę ⏰ 2026-12-18 09:00";
    const STALE_SECOND: &str = "- [ ] Inne zadanie ąćęłńóśźż ⏰ 2026-12-18 10:00";

    fn crlf(lines: &[&str]) -> String {
        format!("{}\r\n", lines.join("\r\n"))
    }

    /// Fires the 09:00 reminder of a note holding `before`, rewrites the note to `after` (lines
    /// added or removed by an edit, a sync or an agent while the notification stays on screen),
    /// then taps `action` ("done" or "snooze") the way the notification handler does. Returns
    /// whether the note changed, the snooze minutes and the note on disk afterwards.
    fn tap_after_edit(action: &str, before: &str, after: &str) -> (bool, i32, String) {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::write(vault_dir.join("Zadania.md"), before).unwrap();

        let clock_state = Arc::new(Mutex::new(zoned(2026, 12, 18, 8, 55)));
        let clock_for_engine = Arc::clone(&clock_state);
        let engine_clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync> =
            Arc::new(move || clock_for_engine.lock().unwrap().clone());
        let fake_bus = FakeBus::new();
        let mut engine = ReminderEngine::new(
            Some(Box::new(fake_bus.clone())),
            Arc::new(StdFs::new()),
            Some(tmp.path().join("state")),
            Some(tmp.path().join("state")),
            Arc::new(|| TimeZone::UTC),
            engine_clock,
        );
        let mut backend = AppBackend::with_shell_config(
            Arc::new(StdFs::new()),
            Arc::new(FixedClock::new(
                jiff::civil::date(2026, 12, 18).at(9, 0, 0, 0),
                1_797_584_400_000,
            )),
            brulion_app_shell::ShellConfig {
                vault_path: Some(vault_dir.to_string_lossy().into_owned()),
                time_zone: TimeZone::UTC,
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );
        let _ = engine.sync_state(
            backend.active_vault_path(),
            backend.active_index(),
            backend.settings_snapshot(),
            true,
        );
        *clock_state.lock().unwrap() = zoned(2026, 12, 18, 9, 0);
        let _ = engine.tick(backend.active_index(), Instant::now());
        assert_eq!(fake_bus.borrow().sent.len(), 1);
        assert!(fake_bus.borrow().sent[0].summary.contains("Zadanie ąę"));

        std::fs::write(vault_dir.join("Zadania.md"), after).unwrap();

        let events = engine.handle_bus_event(BusEvent::ActionInvoked {
            id: 101,
            action: action.to_owned(),
        });
        assert_eq!(events.len(), 1);
        let (changed, minutes) = match &events[0] {
            NotifierEvent::SnoozeRequested {
                notification,
                minutes,
            } => (
                backend.snooze_reminder(notification, *minutes).unwrap().0,
                *minutes,
            ),
            NotifierEvent::DoneRequested { notification, day } => {
                (backend.complete_task(notification, *day).unwrap().0, 0)
            }
            other => panic!("unexpected {other:?}"),
        };
        let disk = std::fs::read_to_string(vault_dir.join("Zadania.md")).unwrap();
        (changed, minutes, disk)
    }

    #[test]
    fn done_after_a_line_was_inserted_above_completes_the_same_task() {
        let before = crlf(&[STALE_FIRST, STALE_SECOND]);
        let after = crlf(&["# Dziś", STALE_FIRST, STALE_SECOND]);

        let (changed, _, disk) = tap_after_edit("done", &before, &after);

        assert!(changed);
        assert_eq!(
            disk,
            crlf(&[
                "# Dziś",
                "- [x] Zadanie ąę ⏰ 2026-12-18 09:00 ✅ 2026-12-18",
                STALE_SECOND
            ])
        );
    }

    #[test]
    fn done_after_the_task_was_deleted_leaves_its_neighbour_alone() {
        let before = crlf(&[STALE_FIRST, STALE_SECOND]);
        let after = crlf(&[STALE_SECOND]);

        let (changed, _, disk) = tap_after_edit("done", &before, &after);

        assert!(!changed);
        assert_eq!(disk, after);
    }

    #[test]
    fn snooze_after_a_line_was_inserted_above_moves_the_same_reminder() {
        let before = crlf(&[STALE_FIRST, STALE_SECOND]);
        let after = crlf(&["# Dziś", STALE_FIRST, STALE_SECOND]);

        let (changed, minutes, disk) = tap_after_edit("snooze", &before, &after);

        assert!(changed);
        let snoozed = format!("- [ ] Zadanie ąę ⏰ 2026-12-18 09:{minutes:02}");
        assert_eq!(disk, crlf(&["# Dziś", &snoozed, STALE_SECOND]));
    }

    #[test]
    fn snooze_after_the_task_was_deleted_leaves_its_neighbour_alone() {
        let before = crlf(&[STALE_FIRST, STALE_SECOND]);
        let after = crlf(&[STALE_SECOND]);

        let (changed, _, disk) = tap_after_edit("snooze", &before, &after);

        assert!(!changed);
        assert_eq!(disk, after);
    }

    #[test]
    fn engine_records_and_dismisses_missed_reminders_across_restart() {
        let mem = Arc::new(MemFs::new());
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::write(
            vault_dir.join("Missed.md"),
            "- TODO Przegapione spotkanie ⏰ 2026-12-07 08:00\n",
        )
        .unwrap();

        let clock_state = Arc::new(Mutex::new(zoned(2026, 12, 7, 7, 0)));
        let clock_fn = {
            let cs = Arc::clone(&clock_state);
            Arc::new(move || cs.lock().unwrap().clone())
        };

        let backend = AppBackend::with_shell_config(
            Arc::new(StdFs::new()),
            Arc::new(FixedClock::new(
                jiff::civil::date(2026, 12, 7).at(7, 0, 0, 0),
                1_796_626_800_000,
            )),
            brulion_app_shell::ShellConfig {
                vault_path: Some(vault_dir.to_string_lossy().into_owned()),
                time_zone: TimeZone::UTC,
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );

        let store_dir = PathBuf::from("/state");
        let fake_bus1 = FakeBus::new();
        let mut engine1 = ReminderEngine::new(
            Some(Box::new(fake_bus1)),
            Arc::clone(&mem) as Arc<dyn VaultFs>,
            Some(store_dir.clone()),
            Some(store_dir.clone()),
            Arc::new(|| TimeZone::UTC),
            Arc::clone(&clock_fn) as Arc<dyn Fn() -> ZonedDateTime + Send + Sync>,
        );
        let _ = engine1.sync_state(
            backend.active_vault_path(),
            backend.active_index(),
            backend.settings_snapshot(),
            true,
        );
        engine1.stop_scheduler();

        // Simulate app closed for 10 hours: 08:00 reminder is > 6h late -> recorded as missed.
        *clock_state.lock().unwrap() = zoned(2026, 12, 7, 17, 0);
        let fake_bus2 = FakeBus::new();
        let mut engine2 = ReminderEngine::new(
            Some(Box::new(fake_bus2)),
            Arc::clone(&mem) as Arc<dyn VaultFs>,
            Some(store_dir.clone()),
            Some(store_dir),
            Arc::new(|| TimeZone::UTC),
            clock_fn,
        );
        let outcome = engine2.sync_state(
            backend.active_vault_path(),
            backend.active_index(),
            backend.settings_snapshot(),
            true,
        );
        assert_eq!(outcome.newly_missed_count, 1);
        let st = engine2.status();
        assert_eq!(st.missed.len(), 1);
        assert!(st.missed[0].title.contains("Przegapione spotkanie"));

        // Dismiss missed reminder.
        engine2.dismiss_missed(Some(&st.missed[0].id), backend.active_index());
        assert!(engine2.status().missed.is_empty());
    }

    fn warsaw() -> TimeZone {
        TimeZone::get("Europe/Warsaw").expect("zone")
    }

    fn london() -> TimeZone {
        TimeZone::get("Europe/London").expect("zone")
    }

    /// A desktop engine and backend whose system zone the test changes.
    struct Traveller {
        _tmp: tempfile::TempDir,
        zone: Arc<Mutex<TimeZone>>,
        now: Arc<Mutex<Timestamp>>,
        engine: ReminderEngine,
        backend: AppBackend,
        bus: FakeBus,
    }

    impl Traveller {
        fn new(zone: TimeZone, now: Timestamp, notes: &[(&str, &str)]) -> Self {
            Traveller::with_caldav(zone, now, notes, None)
        }

        fn with_caldav(
            zone: TimeZone,
            now: Timestamp,
            notes: &[(&str, &str)],
            caldav: Option<CaldavAlarmCollector>,
        ) -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let vault_dir = tmp.path().join("vault");
            for (path, text) in notes {
                let file = vault_dir.join(path);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, text).unwrap();
            }
            std::fs::create_dir_all(&vault_dir).unwrap();
            let zone_state = Arc::new(Mutex::new(zone.clone()));
            let now_state = Arc::new(Mutex::new(now));
            let provider: TimeZoneProvider = {
                let z = Arc::clone(&zone_state);
                Arc::new(move || z.lock().unwrap().clone())
            };
            let clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync> = {
                let n = Arc::clone(&now_state);
                Arc::new(move || ZonedDateTime::new(*n.lock().unwrap(), TimeZone::UTC))
            };
            let bus = FakeBus::new();
            let mut engine = ReminderEngine::new(
                Some(Box::new(bus.clone())),
                Arc::new(StdFs::new()),
                Some(tmp.path().join("state")),
                Some(tmp.path().join("state")),
                provider,
                clock,
            );
            if let Some(collect) = caldav {
                engine.caldav_alarms = collect;
            }
            let wall = ZonedDateTime::new(now, zone.clone()).datetime();
            let backend = AppBackend::with_shell_config(
                Arc::new(StdFs::new()),
                Arc::new(FixedClock::new(wall, now.as_millisecond())),
                brulion_app_shell::ShellConfig {
                    vault_path: Some(vault_dir.to_string_lossy().into_owned()),
                    time_zone: zone,
                    ..brulion_app_shell::ShellConfig::default()
                },
                None,
            );
            let mut t = Traveller {
                _tmp: tmp,
                zone: zone_state,
                now: now_state,
                engine,
                backend,
                bus,
            };
            let settings = t.backend.settings_snapshot();
            let _ = t.engine.sync_state(
                t.backend.active_vault_path(),
                t.backend.active_index(),
                settings,
                true,
            );
            t
        }

        fn next_fire(&self) -> Option<String> {
            self.engine
                .scheduler
                .next_fire_time()
                .map(|t| t.timestamp().to_string())
        }

        /// What the reminder thread does when it wakes up.
        fn wake(&mut self, after: Duration) -> EngineOutcome {
            let mono = Instant::now() + after;
            let followed = self.engine.follow_time_zone(&mut self.backend, mono, false);
            followed.then(self.engine.tick(self.backend.active_index(), mono))
        }

        fn set_now(&self, at: Timestamp) {
            *self.now.lock().unwrap() = at;
        }

        fn travel_to(&self, zone: TimeZone) {
            *self.zone.lock().unwrap() = zone;
        }
    }

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn reminder_engine_follows_the_system_time_zone_from_warsaw_to_london() {
        let mut t = Traveller::new(
            warsaw(),
            ts("2026-12-16T06:00:00Z"), // 07:00 in Warsaw
            &[(
                "Notatki/Żółw — łąka.md",
                "- [ ] Zadzwonić do Łukasza — ąćęłńóśźż ⏰ 2026-12-16 09:00\n",
            )],
        );
        // 09:00 Warsaw.
        assert_eq!(t.next_fire().as_deref(), Some("2026-12-16T08:00:00Z"));
        assert_eq!(
            t.engine.status().time_zone.as_deref(),
            Some("Europe/Warsaw")
        );

        // The laptop lands in London; the next wake-up sees it.
        t.travel_to(london());
        let _ = t.wake(TIME_ZONE_CHECK_INTERVAL);

        // 09:00 London, not 08:00 London (09:00 Warsaw).
        assert_eq!(t.next_fire().as_deref(), Some("2026-12-16T09:00:00Z"));
        assert_eq!(t.backend.time_zone(), &london());
        assert_eq!(t.backend.active_index().unwrap().time_zone(), &london());
        let st = t.engine.status();
        assert_eq!(st.time_zone.as_deref(), Some("Europe/London"));
        assert_eq!(st.time_zone_changed_at.as_deref(), Some("2026-12-16 06:00"));
        assert_eq!(st.next_fire_at.as_deref(), Some("2026-12-16 09:00"));
        assert_eq!(st.upcoming[0].title, "Zadzwonić do Łukasza — ąćęłńóśźż");

        // 08:00 London (09:00 Warsaw): silent. 09:00 London: it rings, once.
        t.set_now(ts("2026-12-16T08:00:00Z"));
        let _ = t.wake(TIME_ZONE_CHECK_INTERVAL * 2);
        assert!(t.bus.borrow().sent.is_empty());
        t.set_now(ts("2026-12-16T09:00:00Z"));
        let fired = t.wake(TIME_ZONE_CHECK_INTERVAL * 3);
        assert_eq!(fired.scheduler_events.len(), 1);
        assert_eq!(t.bus.borrow().sent.len(), 1);
        assert!(
            t.bus.borrow().sent[0]
                .summary
                .contains("Zadzwonić do Łukasza")
        );
    }

    #[test]
    fn reminder_engine_checks_the_zone_at_most_every_interval_unless_forced() {
        let mut t = Traveller::new(
            warsaw(),
            ts("2026-12-16T06:00:00Z"),
            &[("Łódź.md", "- [ ] Śniadanie ⏰ 2026-12-16 09:00\n")],
        );
        let start = Instant::now();
        let _ = t.engine.follow_time_zone(&mut t.backend, start, true);
        t.travel_to(london());
        let _ = t
            .engine
            .follow_time_zone(&mut t.backend, start + Duration::from_secs(1), false);
        assert_eq!(t.backend.time_zone(), &warsaw(), "not asked again yet");
        let _ = t
            .engine
            .follow_time_zone(&mut t.backend, start + Duration::from_secs(1), true);
        assert_eq!(t.backend.time_zone(), &london(), "SyncNow asks at once");
        assert_eq!(t.next_fire().as_deref(), Some("2026-12-16T09:00:00Z"));
    }

    #[test]
    fn reminder_engine_hands_the_caldav_source_the_new_zone() {
        // A floating-time event alarm at 10:00 local, read in whatever zone the source is given.
        let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let collect: CaldavAlarmCollector = {
            let seen = Arc::clone(&seen);
            Arc::new(move |_dir, from, to, tz, _locale| {
                seen.lock()
                    .unwrap()
                    .push(tz.iana_name().unwrap_or("").to_owned());
                let at = local(jiff::civil::date(2026, 12, 16).at(10, 0, 0, 0), tz).unwrap();
                if at < *from || at > *to {
                    return Vec::new();
                }
                let mut n = ScheduledNotification::new("caldav-źródło".to_owned(), at);
                n.title = "Spotkanie — Gdańsk".to_owned();
                n.path = "calendar:praca".to_owned();
                vec![n]
            })
        };
        let mut t = Traveller::with_caldav(
            warsaw(),
            ts("2026-12-16T06:00:00Z"),
            &[("Pusta — ż.md", "- zwykła notatka\n")],
            Some(collect),
        );
        assert!(
            t.engine.caldav_dir.is_some(),
            "the vault has a CalDAV store dir"
        );
        assert_eq!(t.next_fire().as_deref(), Some("2026-12-16T09:00:00Z"));
        assert!(seen.lock().unwrap().iter().all(|z| z == "Europe/Warsaw"));

        t.travel_to(london());
        seen.lock().unwrap().clear();
        let _ = t.wake(TIME_ZONE_CHECK_INTERVAL);
        assert!(!seen.lock().unwrap().is_empty());
        assert!(seen.lock().unwrap().iter().all(|z| z == "Europe/London"));
        assert_eq!(t.next_fire().as_deref(), Some("2026-12-16T10:00:00Z"));
        assert_eq!(t.engine.status().upcoming[0].title, "Spotkanie — Gdańsk");
    }

    #[test]
    fn reminder_engine_reports_an_unnamed_zone_by_its_offset() {
        let mut t = Traveller::new(
            TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap(),
            ts("2026-12-16T06:00:00Z"),
            &[("Żagle.md", "- [ ] Rejs — ąę ⏰ 2026-12-16 09:00\n")],
        );
        assert_eq!(t.engine.status().time_zone.as_deref(), Some("UTC+01"));
        assert_eq!(t.next_fire().as_deref(), Some("2026-12-16T08:00:00Z"));
        // The same offset now, other rules: still a change.
        t.travel_to(TimeZone::fixed(jiff::tz::offset(1)));
        let _ = t.wake(TIME_ZONE_CHECK_INTERVAL);
        assert!(t.engine.status().time_zone_changed_at.is_some());
        assert_eq!(t.next_fire().as_deref(), Some("2026-12-16T08:00:00Z"));
        t.travel_to(TimeZone::fixed(jiff::tz::offset(-3)));
        let _ = t.wake(TIME_ZONE_CHECK_INTERVAL * 2);
        assert_eq!(t.engine.status().time_zone.as_deref(), Some("UTC-03"));
        assert_eq!(t.next_fire().as_deref(), Some("2026-12-16T12:00:00Z"));
    }

    #[test]
    fn android_test_schedule_preserves_upcoming_and_appends_native_test_alarm() {
        let now = zoned(2026, 12, 7, 14, 0);
        let mut upcoming_item =
            ScheduledNotification::new("note-1".to_owned(), zoned(2026, 12, 7, 15, 30));
        upcoming_item.native_id = 42;
        upcoming_item.title = "Dentist".to_owned();
        upcoming_item.body = "Bring records".to_owned();
        upcoming_item.alarm = false;
        upcoming_item.path = "Tasks.md".to_owned();
        upcoming_item.line = 7;

        let alarm_payload = test_notification_payload(now.clone(), true, 12, UiLanguage::En, 1);
        let fire_at_ms = now.timestamp().as_millisecond() + 1_500;
        let scheduled =
            build_android_test_schedule(&[upcoming_item], &alarm_payload, fire_at_ms, 10);

        assert_eq!(scheduled.len(), 2);
        assert_eq!(scheduled[0].id, 42);
        assert_eq!(scheduled[0].title, "Dentist");
        assert!(!scheduled[0].alarm);
        assert_eq!(scheduled[0].ring_minutes, None);

        assert_eq!(scheduled[1].id, ANDROID_TEST_ALARM_ID);
        assert!(scheduled[1].alarm);
        assert_eq!(scheduled[1].at, fire_at_ms);
        assert_eq!(scheduled[1].ring_minutes, Some(12));

        let rem_payload = test_notification_payload(now, false, 12, UiLanguage::Pl, 2);
        let scheduled_rem = build_android_test_schedule(&[], &rem_payload, fire_at_ms, 10);
        assert_eq!(scheduled_rem.len(), 1);
        assert_eq!(scheduled_rem[0].id, ANDROID_TEST_REMINDER_ID);
        assert!(!scheduled_rem[0].alarm);
        assert_eq!(scheduled_rem[0].ring_minutes, None);
    }

    /// Populates `store_dir` as a cached CalDAV calendar store left by `run_caldav_sync_blocking`:
    /// "Praca" (its alarms `praca_alarms`) with "Wizyta u dentysty ąę" starting at `dentist_start_utc`
    /// and ending at `dentist_end_utc` with a `VALARM` half an hour before (`-PT30M`), and "Cichy"
    /// (alarms off) with an event of its own.
    fn populate_cached_caldav_store_at(
        store_dir: &Path,
        praca_alarms: bool,
        dentist_start_utc: &str,
        dentist_end_utc: &str,
    ) {
        use brulion_caldav::files::StdFiles;
        use brulion_caldav::store::{
            Account, CalendarEntry, CalendarSettings, CalendarState, CalendarStore, Resource,
        };

        fn event(uid: &str, summary: &str, start_utc: &str, end_utc: &str) -> Resource {
            let ics = format!(
                concat!(
                    "BEGIN:VCALENDAR\r\n",
                    "VERSION:2.0\r\n",
                    "PRODID:-//Brulion//test//PL\r\n",
                    "BEGIN:VEVENT\r\n",
                    "UID:{uid}\r\n",
                    "DTSTAMP:20261201T080000Z\r\n",
                    "DTSTART:{start}\r\n",
                    "DTEND:{end}\r\n",
                    "SUMMARY:{summary}\r\n",
                    "LOCATION:Gabinet „Uśmiech”\r\n",
                    "BEGIN:VALARM\r\n",
                    "ACTION:DISPLAY\r\n",
                    "DESCRIPTION:Przypomnienie\r\n",
                    "TRIGGER:-PT30M\r\n",
                    "END:VALARM\r\n",
                    "END:VEVENT\r\n",
                    "END:VCALENDAR\r\n",
                ),
                uid = uid,
                start = start_utc,
                end = end_utc,
                summary = summary,
            );
            Resource {
                etag: format!("\"{uid}-1\""),
                uid: uid.to_owned(),
                kind: "VEVENT".to_owned(),
                data: ics.into_bytes(),
            }
        }
        let entry = |id: &str, name: &str, alarms: bool| CalendarEntry {
            id: id.to_owned(),
            // A calendar of no known account is not read back from the store.
            account: "a-jan".to_owned(),
            url: format!("https://dav.example.org/cal/jan/{id}/"),
            name: name.to_owned(),
            show_events: true,
            alarms,
            visible: true,
            ..CalendarEntry::default()
        };

        let mut store =
            CalendarStore::new(&store_dir.to_string_lossy(), std::rc::Rc::new(StdFiles));
        assert!(store.save_settings(&CalendarSettings {
            accounts: vec![Account {
                id: "a-jan".to_owned(),
                server: "https://dav.example.org".to_owned(),
                user: "jan".to_owned(),
                ..Account::default()
            }],
            calendars: vec![
                entry("c-praca", "Praca", praca_alarms),
                entry("c-cichy", "Cichy", false),
            ],
            subscriptions: Vec::new(),
        }));
        for (calendar, resource) in [
            (
                "c-praca",
                event(
                    "dentysta-1",
                    "Wizyta u dentysty ąę",
                    dentist_start_utc,
                    dentist_end_utc,
                ),
            ),
            (
                "c-cichy",
                event(
                    "cichy-1",
                    "Zebranie w cichym kalendarzu",
                    "20261208T110000Z",
                    "20261208T120000Z",
                ),
            ),
        ] {
            let mut state = CalendarState::default();
            state.resources.insert(
                format!("/cal/jan/{calendar}/{}.ics", resource.uid),
                resource,
            );
            assert!(store.save_state(calendar, &state));
        }
    }

    fn populate_cached_caldav_store(store_dir: &Path, praca_alarms: bool) {
        // 10:00 in Warsaw (CET) is 09:00Z.
        populate_cached_caldav_store_at(
            store_dir,
            praca_alarms,
            "20261208T090000Z",
            "20261208T100000Z",
        );
    }

    /// A calendar store as the last CalDAV sync left it on the phone.
    fn cached_caldav_store(praca_alarms: bool) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let store_dir = dir.path().join("calendars").join("zeszyt-ąę");
        populate_cached_caldav_store(&store_dir, praca_alarms);
        (dir, store_dir)
    }

    fn warsaw_at(y: i16, m: i8, d: i8, hh: i8, mm: i8) -> ZonedDateTime {
        local(jiff::civil::date(y, m, d).at(hh, mm, 0, 0), &warsaw()).unwrap()
    }

    fn polish_settings() -> AppSettingsSnapshot {
        AppSettingsSnapshot {
            language: UiLanguage::Pl,
            reminders_enabled: true,
            alarm_ring_minutes: 25,
            ..AppSettingsSnapshot::default()
        }
    }

    #[test]
    fn android_schedule_includes_cached_caldav_valarms_when_enabled() {
        let collect: CaldavAlarmCollector =
            Arc::new(crate::integrations::collect_caldav_event_alarms);
        let (_dir, store_dir) = cached_caldav_store(true);
        let settings = polish_settings();
        let now = warsaw_at(2026, 12, 7, 14, 0);

        let caldav = android_caldav_alarms(Some(&store_dir), &settings, &now, &collect);
        let items: Vec<_> = caldav
            .iter()
            .map(|n| android_reminder_of(n, settings.alarm_ring_minutes))
            .collect();
        // Only the calendar whose alarms are on: "Cichy" rings nothing.
        assert_eq!(items.len(), 1, "{items:?}");
        let dentist = &items[0];
        assert_eq!(dentist.title, "Wizyta u dentysty ąę");
        // -PT30M: half an hour before 10:00 in Warsaw.
        assert_eq!(
            dentist.at,
            warsaw_at(2026, 12, 8, 9, 30).timestamp().as_millisecond()
        );
        assert!(dentist.body.starts_with("Praca · "), "{}", dentist.body);
        assert!(dentist.body.contains("10:00"), "{}", dentist.body);
        assert!(
            dentist.body.ends_with("Gabinet „Uśmiech”"),
            "{}",
            dentist.body
        );
        // Tapping it opens the calendar on the event's day.
        assert_eq!(dentist.path, "calendar:2026-12-08");
        assert_eq!(dentist.line, 0);
        assert!(dentist.id > 0);
        assert!(!dentist.alarm);
        assert_eq!(dentist.ring_minutes, None);

        // Joined to the notes' reminders: one schedule, sorted by time, every id its own.
        let mut note =
            ScheduledNotification::new("note-1".to_owned(), warsaw_at(2026, 12, 7, 15, 30));
        note.native_id = dentist.id;
        note.title = "Zażółć gęślą jaźń".to_owned();
        note.path = "Zadania.md".to_owned();
        note.line = 7;
        let schedule = android_schedule_notifications(std::slice::from_ref(&note), &caldav);
        let titles: Vec<&str> = schedule.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["Zażółć gęślą jaźń", "Wizyta u dentysty ąę"]);
        assert_ne!(schedule[0].native_id, schedule[1].native_id);
        assert!(schedule.iter().all(|n| n.native_id > 0));
        // The same alarm twice (two reads of the store) is still one entry.
        let twice: Vec<ScheduledNotification> =
            caldav.iter().chain(caldav.iter()).cloned().collect();
        assert_eq!(
            android_schedule_notifications(std::slice::from_ref(&note), &twice).len(),
            2
        );
        // The test alarm keeps them all (`AlarmScheduler.replaceAll` replaces the whole set).
        let payload = test_notification_payload(now.clone(), true, 12, UiLanguage::Pl, 1);
        let with_test = build_android_test_schedule(&schedule, &payload, 1, 10);
        let titles: Vec<&str> = with_test.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles.len(), 3);
        assert!(titles.contains(&"Wizyta u dentysty ąę"), "{titles:?}");
    }

    #[test]
    fn android_schedule_omits_caldav_valarms_when_disabled_or_out_of_the_window() {
        let collect: CaldavAlarmCollector =
            Arc::new(crate::integrations::collect_caldav_event_alarms);
        let (_dir, store_dir) = cached_caldav_store(true);
        let settings = polish_settings();
        let now = warsaw_at(2026, 12, 7, 14, 0);
        let count = |dir: Option<&Path>, settings: &AppSettingsSnapshot, now: &ZonedDateTime| {
            android_caldav_alarms(dir, settings, now, &collect).len()
        };
        assert_eq!(count(Some(&store_dir), &settings, &now), 1);

        // Reminders off in Settings: nothing rings.
        let off = AppSettingsSnapshot {
            reminders_enabled: false,
            ..settings.clone()
        };
        assert_eq!(count(Some(&store_dir), &off, &now), 0);
        // The calendar's own alarms off.
        let (_quiet_dir, quiet_store) = cached_caldav_store(false);
        assert_eq!(count(Some(&quiet_store), &settings, &now), 0);
        // No calendar store: no notebook open, or CalDAV never synced.
        assert_eq!(count(None, &settings, &now), 0);
        let missing = store_dir.join("nie-ma");
        assert_eq!(count(Some(&missing), &settings, &now), 0);

        // The window: the alarm's own minute is already past, 90 days ahead is the last day.
        assert_eq!(
            count(Some(&store_dir), &settings, &warsaw_at(2026, 12, 8, 9, 29)),
            1
        );
        assert_eq!(
            count(Some(&store_dir), &settings, &warsaw_at(2026, 12, 8, 9, 30)),
            0
        );
        assert_eq!(
            count(Some(&store_dir), &settings, &warsaw_at(2026, 9, 10, 9, 0)),
            1
        );
        assert_eq!(
            count(Some(&store_dir), &settings, &warsaw_at(2026, 9, 9, 9, 0)),
            0
        );

        // An audio alarm rings for the ring time of Settings.
        let audio: CaldavAlarmCollector = Arc::new(|_, _, _, _, _| {
            let mut n = ScheduledNotification::new(
                "calendar-źdźbło".to_owned(),
                warsaw_at(2026, 12, 8, 6, 0),
            );
            n.alarm = true;
            n.title = "Pobudka — żółw".to_owned();
            vec![n]
        });
        let rung = android_caldav_alarms(Some(&store_dir), &settings, &now, &audio);
        let reminder = android_reminder_of(&rung[0], 10);
        assert!(reminder.alarm);
        assert_eq!(reminder.ring_minutes, Some(25));
    }

    #[test]
    fn android_preview_sound_returns_informative_localized_guidance() {
        let silent = android_preview_sound_result(
            UiLanguage::En,
            SoundKind::Reminder,
            ReminderSoundMode::Silent,
        );
        assert!(silent.ok);
        assert!(silent.message.to_lowercase().contains("silent"));

        let pl_alarm = android_preview_sound_result(
            UiLanguage::Pl,
            SoundKind::Alarm,
            ReminderSoundMode::Default,
        );
        assert!(!pl_alarm.ok);
        assert!(pl_alarm.message.contains("Android"));
        assert!(
            !pl_alarm
                .message
                .contains("Brak aktywnej usługi powiadomień")
        );

        let de_rem = android_preview_sound_result(
            UiLanguage::De,
            SoundKind::Reminder,
            ReminderSoundMode::Custom,
        );
        assert!(!de_rem.ok);
        assert!(de_rem.message.contains("Android"));
    }

    #[test]
    fn desktop_engine_reads_caldav_valarms_from_state_dir_not_data_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Zeszyt ąę");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::write(vault_dir.join("Notatka.md"), "- zwykła notatka\n").unwrap();

        // Distinct Linux XDG directories: CalDAV sync writes under `config_dir` (`backend.state_dir()`),
        // while reminder delivery `LocalStore` lives under `data_dir` (`reminders_store_dir`).
        let config_dir = tmp.path().join("xdg-config").join("brulion");
        let data_dir = tmp.path().join("xdg-data").join("brulion");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();

        let state_path = crate::paths::vault_state_path(&config_dir);
        let backend = AppBackend::with_shell_config(
            Arc::new(StdFs::new()),
            Arc::new(FixedClock::new(
                jiff::civil::date(2026, 12, 8).at(9, 0, 0, 0),
                warsaw_at(2026, 12, 8, 9, 0).timestamp().as_millisecond(),
            )),
            brulion_app_shell::ShellConfig {
                vault_path: Some(vault_dir.to_string_lossy().into_owned()),
                time_zone: warsaw(),
                language: UiLanguage::Pl,
                ..brulion_app_shell::ShellConfig::default()
            },
            Some(state_path),
        );
        assert_eq!(backend.state_dir().as_deref(), Some(config_dir.as_path()));

        // Write the cached CalDAV store into the exact path `run_caldav_sync_blocking` produces
        // from `backend.state_dir()` (`config_dir/calendars/<vault_id>`), leaving `data_dir` empty.
        let active_vault = backend.active_vault_path().expect("open vault");
        let vault_validated = crate::paths::validate_root(active_vault).unwrap();
        let vault_root_norm = crate::paths::normalize_root_str(&vault_validated.to_string_lossy());
        let mut vault = brulion_vault::Vault::new(
            &vault_root_norm,
            "",
            Arc::new(StdFs::new()),
            Arc::new(brulion_vault::SystemClock),
        );
        vault.open().unwrap();
        let sync_caldav_dir = crate::integrations::caldav_store_dir(
            backend.state_dir().as_deref(),
            &vault_root_norm,
            vault.id(),
        );
        assert!(sync_caldav_dir.starts_with(&config_dir));
        populate_cached_caldav_store(&sync_caldav_dir, true);

        let data_caldav_dir = crate::integrations::caldav_store_dir(
            Some(data_dir.as_path()),
            &vault_root_norm,
            vault.id(),
        );
        assert_ne!(sync_caldav_dir, data_caldav_dir);
        assert!(!data_caldav_dir.exists());

        let clock_state = Arc::new(Mutex::new(warsaw_at(2026, 12, 8, 9, 0)));
        let engine_clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync> = {
            let cs = Arc::clone(&clock_state);
            Arc::new(move || cs.lock().unwrap().clone())
        };
        let fake_bus = FakeBus::new();
        let mut engine = ReminderEngine::new(
            Some(Box::new(fake_bus.clone())),
            Arc::new(StdFs::new()),
            Some(data_dir.clone()),
            backend.state_dir(),
            Arc::new(warsaw),
            engine_clock,
        );

        let _ = engine.sync_state(
            backend.active_vault_path(),
            backend.active_index(),
            polish_settings(),
            true,
        );

        let st = engine.status();
        assert_eq!(st.upcoming_count, 1, "upcoming={:?}", st.upcoming);
        assert_eq!(st.upcoming[0].title, "Wizyta u dentysty ąę");
        assert_eq!(st.upcoming[0].date, "2026-12-08");
        assert_eq!(st.upcoming[0].time, "09:30");
        assert_eq!(st.upcoming[0].path, "calendar:2026-12-08");
        assert_eq!(st.next_fire_at.as_deref(), Some("2026-12-08 09:30"));

        // Advance clock to 09:30 Warsaw (-PT30M before 10:00 event): the CalDAV alarm fires.
        *clock_state.lock().unwrap() = warsaw_at(2026, 12, 8, 9, 30);
        let fired = engine.tick(backend.active_index(), Instant::now());
        assert_eq!(fired.scheduler_events.len(), 1);
        assert_eq!(fake_bus.borrow().sent.len(), 1);
        let sent = &fake_bus.borrow().sent[0];
        assert!(
            sent.summary.contains("Wizyta u dentysty ąę"),
            "{}",
            sent.summary
        );
        assert!(sent.body.contains("Praca"), "{}", sent.body);
        assert!(sent.body.contains("Gabinet „Uśmiech”"), "{}", sent.body);

        // Reminder delivery persistence (`LocalStore`) stays under `data_dir`, not `config_dir`.
        engine.stop_scheduler();
        let data_local_store = store_path_for_vault(&data_dir, active_vault);
        let config_local_store = store_path_for_vault(&config_dir, active_vault);
        assert!(
            data_local_store.is_file(),
            "LocalStore must stay under data_dir: {}",
            data_local_store.display()
        );
        assert!(
            !config_local_store.exists(),
            "LocalStore must not move to config_dir: {}",
            config_local_store.display()
        );
    }

    #[test]
    fn desktop_engine_uses_in_vault_caldav_fallback_when_state_dir_is_none() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Zeszyt źródło");
        let data_dir = tmp.path().join("xdg-data").join("brulion");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(vault_dir.join("Notatka.md"), "- notatka\n").unwrap();

        let backend = AppBackend::with_shell_config(
            Arc::new(StdFs::new()),
            Arc::new(FixedClock::new(
                jiff::civil::date(2026, 12, 8).at(9, 0, 0, 0),
                warsaw_at(2026, 12, 8, 9, 0).timestamp().as_millisecond(),
            )),
            brulion_app_shell::ShellConfig {
                vault_path: Some(vault_dir.to_string_lossy().into_owned()),
                time_zone: warsaw(),
                language: UiLanguage::Pl,
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );
        assert_eq!(backend.state_dir(), None);

        let active_vault = backend.active_vault_path().expect("open vault");
        let fallback_caldav_dir =
            crate::integrations::caldav_store_dir_for_vault(None, active_vault)
                .expect("in-vault fallback caldav dir");
        assert!(fallback_caldav_dir.ends_with(Path::new(".brulion").join("calendars")));
        populate_cached_caldav_store(&fallback_caldav_dir, true);

        let clock_state = Arc::new(Mutex::new(warsaw_at(2026, 12, 8, 9, 0)));
        let engine_clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync> = {
            let cs = Arc::clone(&clock_state);
            Arc::new(move || cs.lock().unwrap().clone())
        };
        let fake_bus = FakeBus::new();
        let mut engine = ReminderEngine::new(
            Some(Box::new(fake_bus.clone())),
            Arc::new(StdFs::new()),
            Some(data_dir.clone()),
            None,
            Arc::new(warsaw),
            engine_clock,
        );

        let _ = engine.sync_state(
            backend.active_vault_path(),
            backend.active_index(),
            polish_settings(),
            true,
        );
        let st = engine.status();
        assert_eq!(st.upcoming_count, 1, "upcoming={:?}", st.upcoming);
        assert_eq!(st.upcoming[0].title, "Wizyta u dentysty ąę");

        *clock_state.lock().unwrap() = warsaw_at(2026, 12, 8, 9, 30);
        let fired = engine.tick(backend.active_index(), Instant::now());
        assert_eq!(fired.scheduler_events.len(), 1);
        assert_eq!(fake_bus.borrow().sent.len(), 1);
        assert!(
            fake_bus.borrow().sent[0]
                .summary
                .contains("Wizyta u dentysty ąę")
        );

        engine.stop_scheduler();
        assert!(store_path_for_vault(&data_dir, active_vault).is_file());
    }

    #[test]
    fn caldav_state_dir_resolver_is_shared_by_desktop_and_android_alarm_readers() {
        let app = tauri::test::mock_app();
        let handle = app.handle().clone();
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Zeszyt współdzielony ąę");
        let config_dir = tmp.path().join("xdg-config").join("brulion");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::write(vault_dir.join("Notatka.md"), "- test\n").unwrap();

        let state_path = crate::paths::vault_state_path(&config_dir);
        let backend = AppBackend::with_paths(
            Some(state_path),
            Some(vault_dir.clone()),
            Some(tmp.path().join("docs")),
        );
        let resolved = crate::integrations::caldav_state_dir(&handle, &backend);
        assert_eq!(resolved.as_deref(), Some(config_dir.as_path()));
        if let Ok(app_data) = handle.path().app_data_dir() {
            assert_ne!(resolved.as_deref(), Some(app_data.as_path()));
        }

        // Fallback when backend has no persisted state_path matches app_data_dir -> app_config_dir.
        let backend_without_state =
            AppBackend::with_paths(None, None, Some(tmp.path().join("docs-none")));
        let expected_fallback = handle
            .path()
            .app_data_dir()
            .or_else(|_| handle.path().app_config_dir())
            .ok();
        assert_eq!(
            crate::integrations::caldav_state_dir(&handle, &backend_without_state),
            expected_fallback
        );

        // Populate a future event (2 hours ahead of wall-clock now) in `config_dir` and verify
        // `open_notebook_caldav_alarms` (used by `reminders_android_caldav_alarms`) reads it from
        // the exact same resolved directory.
        let fmt_ics_utc = |ts: Timestamp| {
            let dt = ZonedDateTime::new(ts, TimeZone::UTC).datetime();
            format!(
                "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
                dt.year(),
                dt.month(),
                dt.day(),
                dt.hour(),
                dt.minute(),
                dt.second()
            )
        };
        let start_ts = Timestamp::now() + jiff::SignedDuration::from_hours(2);
        let end_ts = start_ts + jiff::SignedDuration::from_hours(1);
        let active_vault = backend.active_vault_path().expect("open vault").to_owned();
        let caldav_dir =
            crate::integrations::caldav_store_dir_for_vault(resolved.as_deref(), &active_vault)
                .expect("resolved caldav dir");
        assert!(caldav_dir.starts_with(&config_dir));
        populate_cached_caldav_store_at(
            &caldav_dir,
            true,
            &fmt_ics_utc(start_ts),
            &fmt_ics_utc(end_ts),
        );

        handle.manage(Mutex::new(backend));
        let (_settings, alarms) =
            tauri::async_runtime::block_on(open_notebook_caldav_alarms(&handle))
                .expect("open_notebook_caldav_alarms");
        assert_eq!(alarms.len(), 1, "{alarms:?}");
        assert_eq!(alarms[0].title, "Wizyta u dentysty ąę");
    }

    #[test]
    fn locked_app_redacts_reminder_and_alarm_notifications_in_en_pl_de() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::write(
            vault_dir.join("Sekret.md"),
            concat!(
                "- TODO Tajne spotkanie ąćęłńóśźż ⏰ 2026-12-07 14:00\n",
                "- TODO Prywatny alarm żółw ⏰! 2026-12-07 14:05\n",
            ),
        )
        .unwrap();

        let clock_state = Arc::new(Mutex::new(zoned(2026, 12, 7, 13, 55)));
        let clock_for_engine = Arc::clone(&clock_state);
        let engine_clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync> =
            Arc::new(move || clock_for_engine.lock().unwrap().clone());

        let fake_bus = FakeBus::new();
        let mut engine = ReminderEngine::new(
            Some(Box::new(fake_bus.clone())),
            Arc::new(StdFs::new()),
            Some(tmp.path().join("state")),
            Some(tmp.path().join("state")),
            Arc::new(|| TimeZone::UTC),
            engine_clock,
        );

        let fixed_host_clock = Arc::new(FixedClock::new(
            jiff::civil::date(2026, 12, 7).at(13, 55, 0, 0),
            1_796_651_700_000,
        ));
        let mut backend = AppBackend::with_shell_config(
            Arc::new(StdFs::new()),
            fixed_host_clock,
            brulion_app_shell::ShellConfig {
                vault_path: Some(vault_dir.to_string_lossy().into_owned()),
                time_zone: TimeZone::UTC,
                language: UiLanguage::Pl,
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );
        backend
            .dispatch("lock.configure", json!({ "newPassphrase": "źdźbło" }))
            .unwrap();
        backend.dispatch("lock.lock", json!({})).unwrap();
        assert!(backend.is_locked());
        engine.set_locked(backend.is_locked());

        let settings_pl = backend.settings_snapshot();
        let _ = engine.sync_state(
            backend.active_vault_path(),
            backend.active_index(),
            settings_pl.clone(),
            true,
        );

        // PL locked reminder: no title/body leak, generic Brulion title, safe action set.
        *clock_state.lock().unwrap() = zoned(2026, 12, 7, 14, 0);
        let _ = engine.tick(backend.active_index(), Instant::now());
        assert_eq!(fake_bus.borrow().sent.len(), 1);
        let rem_notif = fake_bus.borrow().sent[0].clone();
        assert!(!rem_notif.summary.contains("Tajne spotkanie"));
        assert!(!rem_notif.summary.contains("ąćęłńóśźż"));
        assert!(!rem_notif.body.contains("Tajne spotkanie"));
        assert!(!rem_notif.body.contains("ąćęłńóśźż"));
        assert_eq!(rem_notif.summary, "Brulion");
        assert_eq!(
            rem_notif.body,
            "Przypomnienie — odblokuj Brulion, aby zobaczyć"
        );
        assert_eq!(rem_notif.actions[0], "ok");
        assert!(!rem_notif.actions.iter().any(|a| a == "snooze"));
        assert!(!rem_notif.actions.iter().any(|a| a == "done"));
        assert!(!rem_notif.actions.iter().any(|a| a == "default"));

        // Action callbacks while locked strip path/line and suppress snooze/done mutations.
        let rem_id = fake_bus.borrow().next_id;
        assert_eq!(
            engine.handle_bus_event(BusEvent::ActionInvoked {
                id: rem_id,
                action: "default".to_owned(),
            }),
            vec![NotifierEvent::Activated {
                path: String::new(),
                line: 0,
            }]
        );

        // DE locked alarm: alarm fires redacted with sound/urgency/resident hints preserved.
        let mut settings_de = settings_pl.clone();
        settings_de.language = UiLanguage::De;
        let _ = engine.sync_state(
            backend.active_vault_path(),
            backend.active_index(),
            settings_de,
            false,
        );
        *clock_state.lock().unwrap() = zoned(2026, 12, 7, 14, 5);
        let _ = engine.tick(backend.active_index(), Instant::now());
        assert_eq!(fake_bus.borrow().sent.len(), 2);
        let alarm_de = fake_bus.borrow().sent[1].clone();
        assert_eq!(alarm_de.summary, "Brulion");
        assert_eq!(alarm_de.body, "Wecker — Brulion entsperren, um anzuzeigen");
        assert!(!alarm_de.summary.contains("Prywatny"));
        assert!(!alarm_de.body.contains("żółw"));
        assert_eq!(alarm_de.hints.get("urgency"), Some(&HintValue::Byte(2)));
        assert_eq!(alarm_de.hints.get("resident"), Some(&HintValue::Bool(true)));
        assert_eq!(alarm_de.expire_timeout, 0);

        // EN locked alarm re-ring: stays redacted after switching language and firing ring timer.
        let mut settings_en = settings_pl.clone();
        settings_en.language = UiLanguage::En;
        let _ = engine.sync_state(
            backend.active_vault_path(),
            backend.active_index(),
            settings_en,
            false,
        );
        engine.notifier.fire_ring_timer();
        assert_eq!(fake_bus.borrow().sent.len(), 3);
        let alarm_en = fake_bus.borrow().sent[2].clone();
        assert_eq!(alarm_en.summary, "Brulion");
        assert_eq!(alarm_en.body, "Alarm — unlock Brulion to view");
        let xml = build_toast_xml(&alarm_en, 102);
        assert!(!xml.contains("Prywatny"));
        assert!(!xml.contains("żółw"));
        assert!(xml.contains("Alarm — unlock Brulion to view"));

        // send_test still works while locked and leaks no note content.
        let (test_res, _) = engine.send_test(false);
        assert!(test_res.ok);
        let test_notif = fake_bus.borrow().sent.last().unwrap().clone();
        assert_eq!(test_notif.summary, "Test reminder");
        assert_eq!(
            test_notif.body,
            "Brulion notifications are working on this device."
        );
        assert!(!test_notif.summary.contains("Tajne"));
        assert!(!test_notif.body.contains("Tajne"));

        // Unlock: full reminder title & actions are restored on subsequent notification.
        backend
            .dispatch("lock.unlock", json!({ "passphrase": "źdźbło" }))
            .unwrap();
        assert!(!backend.is_locked());
        engine.set_locked(backend.is_locked());
        engine.notifier.fire_ring_timer();
        let alarm_unlocked = fake_bus.borrow().sent.last().unwrap().clone();
        assert!(alarm_unlocked.summary.contains("Prywatny alarm żółw"));
        assert!(alarm_unlocked.actions.iter().any(|a| a == "snooze"));
        assert!(alarm_unlocked.actions.iter().any(|a| a == "done"));
    }

    #[test]
    fn locked_app_redacts_tray_fallback_and_mid_alarm_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::write(
            vault_dir.join("Poufne.md"),
            "- TODO Poufne zadanie ąćęłńóśźż ⏰! 2026-12-07 14:00\n",
        )
        .unwrap();

        let clock_state = Arc::new(Mutex::new(zoned(2026, 12, 7, 13, 55)));
        let clock_for_engine = Arc::clone(&clock_state);
        let engine_clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync> =
            Arc::new(move || clock_for_engine.lock().unwrap().clone());

        let mut backend = AppBackend::with_shell_config(
            Arc::new(StdFs::new()),
            Arc::new(FixedClock::new(
                jiff::civil::date(2026, 12, 7).at(13, 55, 0, 0),
                1_796_651_700_000,
            )),
            brulion_app_shell::ShellConfig {
                vault_path: Some(vault_dir.to_string_lossy().into_owned()),
                time_zone: TimeZone::UTC,
                language: UiLanguage::Pl,
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );

        // Start unlocked -> alarm fires with real title -> lock app -> re-ring is redacted.
        let fake_bus = FakeBus::new();
        let mut engine = ReminderEngine::new(
            Some(Box::new(fake_bus.clone())),
            Arc::new(StdFs::new()),
            Some(tmp.path().join("state")),
            Some(tmp.path().join("state")),
            Arc::new(|| TimeZone::UTC),
            Arc::clone(&engine_clock),
        );
        let _ = engine.sync_state(
            backend.active_vault_path(),
            backend.active_index(),
            backend.settings_snapshot(),
            true,
        );
        *clock_state.lock().unwrap() = zoned(2026, 12, 7, 14, 0);
        let _ = engine.tick(backend.active_index(), Instant::now());
        assert!(fake_bus.borrow().sent[0].summary.contains("Poufne zadanie"));

        backend
            .dispatch("lock.configure", json!({ "newPassphrase": "hasło" }))
            .unwrap();
        backend.dispatch("lock.lock", json!({})).unwrap();
        engine.set_locked(true);
        engine.notifier.fire_ring_timer();
        assert_eq!(fake_bus.borrow().sent.len(), 2);
        let rering = &fake_bus.borrow().sent[1];
        assert_eq!(rering.summary, "Brulion");
        assert_eq!(rering.body, "Alarm — odblokuj Brulion, aby zobaczyć");
        assert!(!rering.summary.contains("Poufne"));

        // Tray fallback (no OS bus) while locked emits redacted TrayMessageRequested.
        let mut tray_engine = ReminderEngine::new(
            None,
            Arc::new(StdFs::new()),
            Some(tmp.path().join("tray-state")),
            Some(tmp.path().join("tray-state")),
            Arc::new(|| TimeZone::UTC),
            engine_clock,
        );
        tray_engine.set_tray_available(true);
        tray_engine.set_locked(true);
        *clock_state.lock().unwrap() = zoned(2026, 12, 7, 13, 55);
        let _ = tray_engine.sync_state(
            backend.active_vault_path(),
            backend.active_index(),
            backend.settings_snapshot(),
            true,
        );
        *clock_state.lock().unwrap() = zoned(2026, 12, 7, 14, 0);
        let tray_out = tray_engine.tick(backend.active_index(), Instant::now());
        assert_eq!(
            tray_out.notifier_events,
            vec![NotifierEvent::TrayMessageRequested {
                title: "Brulion".to_owned(),
                body: "Alarm — odblokuj Brulion, aby zobaczyć".to_owned(),
            }]
        );
    }

    #[test]
    fn show_message_returns_true_on_live_bus_and_false_without_bus_and_redacts_when_locked() {
        let tmp = tempfile::tempdir().unwrap();
        let fake_bus = FakeBus::new();
        let clock: Arc<dyn Fn() -> ZonedDateTime + Send + Sync> =
            Arc::new(|| zoned(2026, 12, 29, 16, 0));
        let mut engine = ReminderEngine::new(
            Some(Box::new(fake_bus.clone())),
            Arc::new(StdFs::new()),
            Some(tmp.path().join("state")),
            Some(tmp.path().join("state")),
            Arc::new(|| TimeZone::UTC),
            Arc::clone(&clock),
        );

        let mut msg =
            ScheduledNotification::new("brulion-message:ext:1", zoned(2026, 12, 29, 16, 0));
        msg.title = "Powiadamiacz — Temat żółć".to_owned();
        msg.body = "Treść ąćęłńóśźż".to_owned();
        msg.path = "Żółć/Łódź.md".to_owned();

        let (ok, events) = engine.show_message(&msg);
        assert!(ok, "live bus must return true");
        assert!(events.is_empty());
        assert_eq!(fake_bus.borrow().sent.len(), 1);
        assert_eq!(
            fake_bus.borrow().sent[0].summary,
            "Powiadamiacz — Temat żółć"
        );
        assert_eq!(fake_bus.borrow().sent[0].body, "Treść ąćęłńóśźż");

        // While locked, message content is redacted on the OS bus.
        engine.set_locked(true);
        let (locked_ok, _) = engine.show_message(&msg);
        assert!(locked_ok);
        assert_eq!(fake_bus.borrow().sent[1].summary, "Brulion");
        assert!(!fake_bus.borrow().sent[1].body.contains("ąćęłńóśźż"));

        // When bus fails (returns id 0 / tray fallback), show_message reports false honestly.
        fake_bus.borrow_mut().fail = true;
        engine.set_locked(false);
        let (fail_ok, _) = engine.show_message(&msg);
        assert!(!fail_ok, "failed bus must report false");

        // Headless / tray-only notifier must report false (never a green stub).
        let mut tray_engine = ReminderEngine::new(
            None,
            Arc::new(StdFs::new()),
            Some(tmp.path().join("tray-state")),
            Some(tmp.path().join("tray-state")),
            Arc::new(|| TimeZone::UTC),
            clock,
        );
        tray_engine.set_tray_available(true);
        let (headless_ok, headless_events) = tray_engine.show_message(&msg);
        assert!(!headless_ok);
        assert!(headless_events.is_empty());
    }
}
