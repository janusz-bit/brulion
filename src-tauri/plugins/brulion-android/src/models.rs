//! DTOs of the `brulion-android` IPC contract (docs/TAURI.md) and the pure helpers
//! applied before reminders reach the native scheduler.

use std::collections::HashMap;

use serde::{de::Error as _, Deserialize, Deserializer, Serialize};

/// Most reminders armed at once. Android refuses more than 500 concurrent alarms per app;
/// the rest of the budget is left for native snoozes. The soonest reminders win.
pub const MAX_REMINDERS: usize = 400;

/// Largest timestamp a JS `Date` can hold (±8.64e15 ms).
const MAX_EPOCH_MS: f64 = 8.64e15;

/// How long an alarm rings when the item has no `ringMinutes`: after that it stops by itself
/// and turns into a silent "Przegapiony alarm" notification (applied natively).
pub const DEFAULT_RING_MINUTES: u32 = 10;

/// Longest ring time an item may ask for (`ringMinutes` is clamped to `1..=MAX_RING_MINUTES`).
pub const MAX_RING_MINUTES: u32 = 60;

/// `{ granted }` — answer of the permission commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Granted {
    pub granted: bool,
}

/// `AndroidReminder` of the contract: one notification for the native scheduler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidReminder {
    /// int32 notification id (`ScheduledNotification.nativeId`), unique per reminder. A uint32
    /// (e.g. a hash `>>> 0` in JS) is accepted too and wrapped into the int32 range, which
    /// keeps distinct ids distinct.
    #[serde(deserialize_with = "int32_id")]
    pub id: i32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// When to fire, in ms since the Unix epoch. Accepts any finite JS number (rounded).
    #[serde(deserialize_with = "epoch_ms")]
    pub at: i64,
    /// Alarm: loud, insistent, full-screen; otherwise a regular high-priority reminder.
    #[serde(default)]
    pub alarm: bool,
    /// Note to open when the notification is tapped (VaultPath).
    #[serde(default)]
    pub path: String,
    /// Line of the reminder in that note.
    #[serde(default)]
    pub line: i32,
    /// Alarms only: minutes the alarm rings before it stops by itself and turns into a silent
    /// "Przegapiony alarm" notification. Absent: [`DEFAULT_RING_MINUTES`] (decided natively,
    /// so reminders stored by older versions get it too). Rounded, clamped to
    /// `1..=`[`MAX_RING_MINUTES`].
    #[serde(
        default,
        deserialize_with = "ring_minutes",
        skip_serializing_if = "Option::is_none"
    )]
    pub ring_minutes: Option<u32>,
}

/// Longest "Snooze" the app's settings offer (`snoozeMinutes` is clamped to
/// `1..=MAX_SNOOZE_MINUTES`; Kotlin: `ReminderSettings.MAX_SNOOZE_MINUTES`).
pub const MAX_SNOOZE_MINUTES: u32 = 120;

/// The sound modes of the app's settings the native side knows (`SoundChoice.withMode`).
const SOUND_MODES: [&str; 4] = ["default", "custom", "vibrate", "silent"];

/// `AndroidReminderSettings` of the contract: the reminder settings of the app the native side
/// applies itself — a notification's "Snooze" button, the alarm screen and a reboot work while
/// the page is closed. Every field is optional; one left out keeps what the phone has.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidReminderSettings {
    /// Minutes "Snooze" sleeps, also on the button's label. Rounded, clamped to
    /// `1..=`[`MAX_SNOOZE_MINUTES`].
    #[serde(
        default,
        deserialize_with = "snooze_minutes",
        skip_serializing_if = "Option::is_none"
    )]
    pub snooze_minutes: Option<u32>,
    /// "Show missed reminders": reminders that came due while the phone was off are still shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notify_missed: Option<bool>,
    /// Sound mode of reminders: `default`, `custom`, `vibrate` or `silent` (trimmed, lower-cased;
    /// any other text is left out). Silent and Vibrate take the sound off the notification
    /// channel, Default and Custom bring the user's ringtone back.
    #[serde(
        default,
        deserialize_with = "sound_mode",
        skip_serializing_if = "Option::is_none"
    )]
    pub reminder_sound: Option<String>,
    /// Sound mode of alarms, as `reminder_sound`.
    #[serde(
        default,
        deserialize_with = "sound_mode",
        skip_serializing_if = "Option::is_none"
    )]
    pub alarm_sound: Option<String>,
}

/// Arguments of `schedule_reminders` (also the payload sent to Kotlin's `scheduleReminders`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleArgs {
    pub items: Vec<AndroidReminder>,
    /// The app's reminder settings, applied natively before the set is armed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<AndroidReminderSettings>,
}

/// Result of `schedule_reminders`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleResult {
    /// Reminders armed natively (future ones, snoozes kept by the native side included).
    pub scheduled: u32,
    /// Whether they fire exactly (exact-alarm permission) or may be delayed by the system.
    pub exact: bool,
}

/// Result of `take_activation` and payload of the `notification-activated` event:
/// the note a tapped notification points at. Empty (`{}`) when there is none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i32>,
}

/// Arguments of `set_system_bars`: aligns Android status/navigation bar icon contrast and
/// window/WebView background with Brulion's active dark (`Nocny 2`) or light (`Papier 2`) theme.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemBarsArgs {
    pub light: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
}

/// Arguments of `set_back_handler_enabled`: toggles native Android `OnBackPressedCallback`
/// interception so Back closes overlays/navigates in-app when `enabled` is true and falls
/// through to Android's native predictive-back exit on the root screen when `enabled` is false.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackHandlerArgs {
    pub enabled: bool,
}

/// Arguments of `open_notification_channel`: opens Android's system channel settings screen for
/// `"reminders"`, `"alarms"`, or `"missed-alarms"` (falls back to `"reminders"`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationChannelArgs {
    pub channel: String,
}

/// Normalizes an Android notification channel id to one of the three known channels.
pub fn normalize_channel_id(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "alarms" | "alarm" => "alarms",
        "missed-alarms" | "missed_alarms" | "missed" => "missed-alarms",
        _ => "reminders",
    }
}

/// Normalizes a ringtone sound kind to `"reminder"` or `"alarm"`.
pub fn normalize_sound_kind(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "alarm" | "alarms" => "alarm",
        _ => "reminder",
    }
}

// ---- Milestone 8: Widgets, Share, Automation, Biometrics, Background, SAF & Native Helpers ----

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishWidgetSnapshotArgs {
    pub json: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishWidgetSnapshotResult {
    pub updated: bool,
    #[serde(default)]
    pub tasks_widgets: u32,
    #[serde(default)]
    pub calendar_widgets: u32,
    #[serde(default)]
    pub notes_widgets: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeWidgetInboxArgs {
    #[serde(default)]
    pub vault: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AckWidgetInboxArgs {
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AckWidgetInboxResult {
    #[serde(default)]
    pub removed: u32,
}

/// A task checked off in the Tasks widget (`WidgetDoneItem` of `brulion-app-shell`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetDoneItem {
    pub id: String,
    pub path: String,
    pub line: u32,
    #[serde(default)]
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetInboxPayload {
    #[serde(default)]
    pub actions_json: String,
    #[serde(default)]
    pub done_items: Vec<WidgetDoneItem>,
    #[serde(default)]
    pub pending_count: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetStatusArgs {
    #[serde(default)]
    pub vault: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetStatusResult {
    #[serde(default)]
    pub tasks_count: u32,
    #[serde(default)]
    pub calendar_count: u32,
    #[serde(default)]
    pub notes_count: u32,
    #[serde(default)]
    pub pending_inbox: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_published_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharePayloadResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationUriResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshShortcutsArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub today_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_label: Option<String>,
    /// The app's language (`en`, `pl`, `de`): Kotlin keeps it for the native texts (notifications,
    /// alarms, toasts) shown while the page is not running (`AppLanguage.kt`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshShortcutsResult {
    pub count: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecureWindowArgs {
    pub secure: bool,
    #[serde(default)]
    pub hide_recents: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BiometricAuthArgs {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_label: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BiometricAuthResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Optional structured reason: `"cancelled"` | `"failed"` | `"lockout"` | `"lockout_permanent"` | `"unavailable"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SensitiveClipboardArgs {
    pub text: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundCheckArgs {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_minutes: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundCheckStatusResult {
    pub scheduled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_result: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundCheckRunResult {
    pub ok: bool,
    pub ran_at: String,
    pub summary: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentServiceArgs {
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The label of the notification's Stop button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentServiceResult {
    pub running: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafTreeResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default)]
    pub cancelled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafListTreeArgs {
    pub tree_uri: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafListTreeResult {
    pub json: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafSyncFolderArgs {
    pub tree_uri: String,
    pub local_dir: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafSyncFolderResult {
    #[serde(default)]
    pub copied_to_local: u32,
    #[serde(default)]
    pub copied_to_tree: u32,
    #[serde(default)]
    pub deleted: u32,
    #[serde(default)]
    pub synced_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickRingtoneArgs {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_uri: Option<String>,
    #[serde(default)]
    pub reset: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickRingtoneResult {
    pub mode: String,
    pub uri: String,
    pub title: String,
    #[serde(default)]
    pub cancelled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenWithFileArgs {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenWithFileResult {
    /// `"started"` | `"copying"` | `"no_app"` | `"failed"`
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintPdfArgs {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_name: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintPdfResult {
    pub started: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureCameraPhotoArgs {
    pub dest_dir: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureCameraPhotoResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default)]
    pub cancelled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodeWavToM4aArgs {
    pub wav_path: String,
    pub m4a_path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodeWavToM4aResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeSpellCheckArgs {
    pub language: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeSpellCheckResult {
    pub suggestions_json: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyImageClipboardArgs {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyImageClipboardResult {
    pub ok: bool,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareFileArgs {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chooser_title: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareFileResult {
    pub status: String,
}

/// Rust-only payload for arming an isolated extension timer alarm on Android (`TimerAlarms.kt`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidTimerAlarm {
    pub id: i32,
    pub key: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    pub at: i64,
    #[serde(default)]
    pub vault: String,
    #[serde(default)]
    pub path: String,
}

/// Rust-only arguments for cancelling an Android extension timer alarm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelTimerArgs {
    pub id: i32,
}

/// Rust-only payload for posting an immediate `brulion.notify` notification on Android.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidExtensionNotification {
    pub id: i32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub path: String,
}

/// Result returned by Android's `showExtensionNotification` command.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowExtensionNotificationResult {
    pub shown: bool,
}

fn int32_id<'de, D: Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
    let n = i64::deserialize(d)?;
    if !(i64::from(i32::MIN)..=i64::from(u32::MAX)).contains(&n) {
        return Err(D::Error::custom(
            "`id` must be an int32 (or uint32) integer",
        ));
    }
    // Two's complement wrap: 0x8000_0000..=0xFFFF_FFFF map onto i32::MIN..=-1.
    Ok(n as u32 as i32)
}

fn epoch_ms<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let ms = f64::deserialize(d)?;
    if !ms.is_finite() || ms.abs() > MAX_EPOCH_MS {
        return Err(D::Error::custom(
            "`at` must be a finite time in milliseconds since the Unix epoch",
        ));
    }
    Ok(ms.round() as i64)
}

fn ring_minutes<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    let Some(minutes) = Option::<f64>::deserialize(d)? else {
        return Ok(None);
    };
    if !minutes.is_finite() {
        return Err(D::Error::custom("`ringMinutes` must be a finite number"));
    }
    // In range after the clamp, so the cast is exact.
    Ok(Some(
        minutes.round().clamp(1.0, f64::from(MAX_RING_MINUTES)) as u32,
    ))
}

fn snooze_minutes<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    let Some(minutes) = Option::<f64>::deserialize(d)? else {
        return Ok(None);
    };
    if !minutes.is_finite() {
        return Err(D::Error::custom("`snoozeMinutes` must be a finite number"));
    }
    // In range after the clamp, so the cast is exact.
    Ok(Some(
        minutes.round().clamp(1.0, f64::from(MAX_SNOOZE_MINUTES)) as u32,
    ))
}

fn sound_mode<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let Some(raw) = Option::<String>::deserialize(d)? else {
        return Ok(None);
    };
    let mode = raw.trim().to_lowercase();
    Ok(SOUND_MODES.contains(&mode.as_str()).then_some(mode))
}

/// Prepares the set handed to the native scheduler: drops reminders that are not in the
/// future (`at <= now_ms`), keeps the last entry of a duplicated id, orders by time (then
/// id) and keeps the [`MAX_REMINDERS`] soonest.
pub fn normalize_reminders(items: Vec<AndroidReminder>, now_ms: i64) -> Vec<AndroidReminder> {
    let mut by_id: HashMap<i32, AndroidReminder> = HashMap::with_capacity(items.len());
    for item in items {
        by_id.insert(item.id, item);
    }
    let mut out: Vec<AndroidReminder> = by_id.into_values().filter(|r| r.at > now_ms).collect();
    out.sort_by_key(|r| (r.at, r.id));
    out.truncate(MAX_REMINDERS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reminder(id: i32, at: i64) -> AndroidReminder {
        AndroidReminder {
            id,
            title: format!("r{id}"),
            body: String::new(),
            at,
            alarm: false,
            path: "dzienniki/2026_10_14.md".into(),
            line: 3,
            ring_minutes: None,
        }
    }

    /// The app's language reaches Kotlin's `RefreshShortcutsArgs.language` with the labels.
    #[test]
    fn refresh_shortcuts_args_carry_the_app_language() {
        let args = RefreshShortcutsArgs {
            today_label: Some("Dzisiejszy dziennik".into()),
            note_label: Some("Szybka notatka".into()),
            task_label: None,
            search_label: None,
            language: Some("pl".into()),
        };
        assert_eq!(
            serde_json::to_value(&args).unwrap(),
            json!({
                "todayLabel": "Dzisiejszy dziennik",
                "noteLabel": "Szybka notatka",
                "language": "pl",
            })
        );
        // Without one (an older page) nothing is sent and Kotlin keeps what it has.
        let none: RefreshShortcutsArgs = serde_json::from_value(json!({})).unwrap();
        assert_eq!(none.language, None);
        assert!(serde_json::to_value(&none)
            .unwrap()
            .get("language")
            .is_none());
    }

    /// The notification's Stop button reaches the Kotlin plugin with the page's own label.
    #[test]
    fn agent_service_args_carry_the_stop_label() {
        let args = AgentServiceArgs {
            active: true,
            title: Some("Agent AI odpowiada…".into()),
            body: Some("Analiza żółć".into()),
            stop: Some("Zatrzymaj".into()),
            kind: None,
            count: Some(1),
        };
        assert_eq!(
            serde_json::to_value(&args).unwrap(),
            json!({
                "active": true,
                "title": "Agent AI odpowiada…",
                "body": "Analiza żółć",
                "stop": "Zatrzymaj",
                "count": 1,
            })
        );
    }

    #[test]
    fn parses_the_contract_shape() {
        let r: AndroidReminder = serde_json::from_value(json!({
            "id": -123456,
            "title": "Zadzwoń do mamy — źdźbło ąćęłńóśźż",
            "body": "Zażółć gęślą jaźń",
            "at": 1_792_000_000_000_i64,
            "alarm": true,
            "path": "strony/Łódź.md",
            "line": 7
        }))
        .unwrap();
        assert_eq!(r.id, -123456);
        assert_eq!(r.title, "Zadzwoń do mamy — źdźbło ąćęłńóśźż");
        assert_eq!(r.at, 1_792_000_000_000);
        assert!(r.alarm);
        assert_eq!(r.path, "strony/Łódź.md");
        assert_eq!(r.line, 7);
        // Round trip keeps camelCase field names and an integer `at` for Kotlin's Long.
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["at"], json!(1_792_000_000_000_i64));
        assert!(v["at"].is_i64());
    }

    #[test]
    fn optional_fields_default() {
        let r: AndroidReminder = serde_json::from_value(json!({ "id": 1, "at": 5 })).unwrap();
        assert_eq!(
            (r.title.as_str(), r.body.as_str(), r.path.as_str()),
            ("", "", "")
        );
        assert!(!r.alarm);
        assert_eq!(r.line, 0);
        assert_eq!(r.ring_minutes, None);
        // Absent stays absent on the way to Kotlin, which applies its own default.
        assert!(serde_json::to_value(&r)
            .unwrap()
            .get("ringMinutes")
            .is_none());
    }

    #[test]
    fn ring_minutes_is_optional_rounded_and_clamped() {
        let ring = |v: serde_json::Value| {
            serde_json::from_value::<AndroidReminder>(
                json!({ "id": 1, "at": 1, "alarm": true, "ringMinutes": v }),
            )
            .map(|r| r.ring_minutes)
        };
        assert_eq!(ring(json!(null)).unwrap(), None);
        assert_eq!(ring(json!(1)).unwrap(), Some(1));
        assert_eq!(ring(json!(15)).unwrap(), Some(15));
        assert_eq!(ring(json!(2.4)).unwrap(), Some(2));
        assert_eq!(ring(json!(2.5)).unwrap(), Some(3));
        assert_eq!(
            ring(json!(MAX_RING_MINUTES)).unwrap(),
            Some(MAX_RING_MINUTES)
        );
        // Out of range: clamped rather than failing the whole set.
        assert_eq!(ring(json!(0)).unwrap(), Some(1));
        assert_eq!(ring(json!(-5)).unwrap(), Some(1));
        assert_eq!(ring(json!(0.2)).unwrap(), Some(1));
        assert_eq!(ring(json!(1e12)).unwrap(), Some(MAX_RING_MINUTES));
        for bad in [json!("10"), json!(true), json!([10])] {
            assert!(ring(bad.clone()).is_err(), "{bad}");
        }
        // Sent to Kotlin as an integer under the camelCase name.
        let r: AndroidReminder =
            serde_json::from_value(json!({ "id": 2, "at": 1, "alarm": true, "ringMinutes": 25 }))
                .unwrap();
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["ringMinutes"], json!(25));
        assert!(v["ringMinutes"].is_u64());
        assert_eq!(serde_json::from_value::<AndroidReminder>(v).unwrap(), r);
    }

    #[test]
    fn at_accepts_fractional_ms_and_rejects_nonsense() {
        let r: AndroidReminder =
            serde_json::from_value(json!({ "id": 1, "at": 1_792_000_000_000.6_f64 })).unwrap();
        assert_eq!(r.at, 1_792_000_000_001);
        for bad in [json!(9e15), json!(-9e15), json!("jutro"), json!(null)] {
            assert!(
                serde_json::from_value::<AndroidReminder>(json!({ "id": 1, "at": bad })).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn id_is_int32_and_uint32_wraps() {
        let id = |v: serde_json::Value| {
            serde_json::from_value::<AndroidReminder>(json!({ "id": v, "at": 1 })).map(|r| r.id)
        };
        assert_eq!(id(json!(i32::MIN)).unwrap(), i32::MIN);
        assert_eq!(id(json!(-1)).unwrap(), -1);
        assert_eq!(id(json!(i32::MAX)).unwrap(), i32::MAX);
        // uint32 ids (`hash >>> 0` in JS) wrap around instead of failing the whole set.
        assert_eq!(id(json!(2_147_483_648_i64)).unwrap(), i32::MIN);
        assert_eq!(id(json!(u32::MAX)).unwrap(), -1);
        for bad in [
            json!(4_294_967_296_i64),
            json!(i64::from(i32::MIN) - 1),
            json!(1.5),
            json!("7"),
        ] {
            assert!(id(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn schedule_args_shape() {
        let args: ScheduleArgs = serde_json::from_value(json!({ "items": [] })).unwrap();
        assert!(args.items.is_empty());
        assert_eq!(args.settings, None);
        assert!(serde_json::from_value::<ScheduleArgs>(json!({})).is_err());
        // No settings: Kotlin gets none (`ScheduleRemindersArgs.settings` stays null).
        assert_eq!(serde_json::to_value(&args).unwrap(), json!({ "items": [] }));
    }

    #[test]
    fn reminder_settings_reach_kotlin_under_its_names() {
        let args: ScheduleArgs = serde_json::from_value(json!({
            "items": [],
            "settings": {
                "snoozeMinutes": 30,
                "notifyMissed": false,
                "reminderSound": "silent",
                "alarmSound": "vibrate",
            },
        }))
        .unwrap();
        assert_eq!(
            args.settings,
            Some(AndroidReminderSettings {
                snooze_minutes: Some(30),
                notify_missed: Some(false),
                reminder_sound: Some("silent".to_owned()),
                alarm_sound: Some("vibrate".to_owned()),
            })
        );
        // The payload of Kotlin's `scheduleReminders` (`ReminderSettingsArg`).
        assert_eq!(
            serde_json::to_value(&args).unwrap(),
            json!({
                "items": [],
                "settings": {
                    "snoozeMinutes": 30,
                    "notifyMissed": false,
                    "reminderSound": "silent",
                    "alarmSound": "vibrate",
                },
            })
        );
    }

    #[test]
    fn reminder_settings_left_out_stay_out_and_odd_values_are_tamed() {
        let settings = |v: serde_json::Value| serde_json::from_value::<AndroidReminderSettings>(v);
        // A field left out keeps what the phone has: it is not sent on as a default.
        let only_snooze = settings(json!({ "snoozeMinutes": 45 })).unwrap();
        assert_eq!(
            serde_json::to_value(&only_snooze).unwrap(),
            json!({ "snoozeMinutes": 45 })
        );
        assert_eq!(
            serde_json::to_value(settings(json!({})).unwrap()).unwrap(),
            json!({})
        );
        assert_eq!(
            settings(json!({ "snoozeMinutes": null, "reminderSound": null })).unwrap(),
            AndroidReminderSettings::default()
        );
        // The snooze length: rounded and clamped to 1–120 minutes.
        let snooze = |v: serde_json::Value| {
            settings(json!({ "snoozeMinutes": v }))
                .unwrap()
                .snooze_minutes
        };
        assert_eq!(snooze(json!(29.6)), Some(30));
        assert_eq!(snooze(json!(0)), Some(1));
        assert_eq!(snooze(json!(-7)), Some(1));
        assert_eq!(snooze(json!(121)), Some(MAX_SNOOZE_MINUTES));
        assert_eq!(snooze(json!(1e300)), Some(MAX_SNOOZE_MINUTES));
        assert!(settings(json!({ "snoozeMinutes": "30" })).is_err());
        // The sound modes: the four the native side knows, anything else is left out.
        let mode = |v: &str| settings(json!({ "alarmSound": v })).unwrap().alarm_sound;
        assert_eq!(mode(" Silent "), Some("silent".to_owned()));
        assert_eq!(mode("VIBRATE"), Some("vibrate".to_owned()));
        assert_eq!(mode("default"), Some("default".to_owned()));
        assert_eq!(mode("custom"), Some("custom".to_owned()));
        assert_eq!(mode("głośno"), None);
        assert_eq!(mode(""), None);
    }

    #[test]
    fn results_serialise_like_the_contract() {
        assert_eq!(
            serde_json::to_value(Granted { granted: true }).unwrap(),
            json!({ "granted": true })
        );
        assert_eq!(
            serde_json::to_value(ScheduleResult {
                scheduled: 3,
                exact: false
            })
            .unwrap(),
            json!({ "scheduled": 3, "exact": false })
        );
        assert_eq!(
            serde_json::to_value(Activation::default()).unwrap(),
            json!({})
        );
        let a = Activation {
            path: Some("Książki/Pan Tadeusz.md".into()),
            line: Some(12),
        };
        assert_eq!(
            serde_json::to_value(&a).unwrap(),
            json!({ "path": "Książki/Pan Tadeusz.md", "line": 12 })
        );
        // What Kotlin answers: `{}` or both fields.
        assert_eq!(
            serde_json::from_value::<Activation>(json!({})).unwrap(),
            Activation::default()
        );
        assert_eq!(
            serde_json::from_value::<Activation>(serde_json::to_value(&a).unwrap()).unwrap(),
            a
        );
    }

    #[test]
    fn normalize_drops_past_and_sorts() {
        let now = 1_000;
        let out = normalize_reminders(
            vec![
                reminder(1, 3_000),
                reminder(2, 999),
                reminder(3, 1_000), // exactly now: already due, the JS side reports it as missed
                reminder(4, 2_000),
                reminder(5, 2_000),
            ],
            now,
        );
        let ids: Vec<i32> = out.iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![4, 5, 1]);
    }

    #[test]
    fn normalize_keeps_the_last_duplicate() {
        let mut later = reminder(7, 5_000);
        later.title = "nowsza wersja".into();
        let out = normalize_reminders(vec![reminder(7, 4_000), later.clone()], 0);
        assert_eq!(out, vec![later]);
        // A duplicate that moved into the past removes the reminder.
        let out = normalize_reminders(vec![reminder(8, 4_000), reminder(8, -1)], 0);
        assert!(out.is_empty());
    }

    #[test]
    fn normalize_caps_to_the_soonest() {
        let items: Vec<_> = (0..(MAX_REMINDERS as i32 + 50))
            .rev()
            .map(|i| reminder(i, 10_000 + i64::from(i)))
            .collect();
        let out = normalize_reminders(items, 0);
        assert_eq!(out.len(), MAX_REMINDERS);
        assert_eq!(out.first().unwrap().id, 0);
        assert_eq!(out.last().unwrap().id, MAX_REMINDERS as i32 - 1);
    }

    #[test]
    fn normalize_empty() {
        assert!(normalize_reminders(Vec::new(), 0).is_empty());
    }

    #[test]
    fn system_bars_args_round_trip() {
        let dark = SystemBarsArgs {
            light: false,
            background: Some("#000000".into()),
        };
        assert_eq!(
            serde_json::to_value(&dark).unwrap(),
            json!({ "light": false, "background": "#000000" })
        );
        let minimal: SystemBarsArgs = serde_json::from_value(json!({ "light": true })).unwrap();
        assert_eq!(
            minimal,
            SystemBarsArgs {
                light: true,
                background: None
            }
        );
        assert!(serde_json::to_value(&minimal)
            .unwrap()
            .get("background")
            .is_none());
    }

    #[test]
    fn back_handler_args_round_trip() {
        let on = BackHandlerArgs { enabled: true };
        assert_eq!(
            serde_json::to_value(on).unwrap(),
            json!({ "enabled": true })
        );
        let off: BackHandlerArgs = serde_json::from_value(json!({ "enabled": false })).unwrap();
        assert_eq!(off, BackHandlerArgs { enabled: false });
    }

    #[test]
    fn pick_ringtone_args_reset_defaults_false_and_round_trips() {
        let without_reset: PickRingtoneArgs = serde_json::from_value(json!({
            "kind": "alarm",
            "currentUri": "content://media/internal/audio/media/42"
        }))
        .unwrap();
        assert_eq!(without_reset.kind, "alarm");
        assert_eq!(
            without_reset.current_uri.as_deref(),
            Some("content://media/internal/audio/media/42")
        );
        assert!(!without_reset.reset);

        let with_reset: PickRingtoneArgs = serde_json::from_value(json!({
            "kind": "reminder",
            "reset": true
        }))
        .unwrap();
        assert_eq!(with_reset.kind, "reminder");
        assert_eq!(with_reset.current_uri, None);
        assert!(with_reset.reset);
        assert_eq!(
            serde_json::to_value(&with_reset).unwrap(),
            json!({ "kind": "reminder", "reset": true })
        );
    }

    #[test]
    fn copy_image_clipboard_and_share_file_args_round_trip() {
        let clip_args = CopyImageClipboardArgs {
            path: "/storage/emulated/0/Brulion/assets/zdjęcie żółw.png".into(),
            mime: Some("image/png".into()),
            label: Some("zdjęcie żółw.png".into()),
        };
        let clip_val = serde_json::to_value(&clip_args).unwrap();
        assert_eq!(
            clip_val,
            json!({
                "path": "/storage/emulated/0/Brulion/assets/zdjęcie żółw.png",
                "mime": "image/png",
                "label": "zdjęcie żółw.png"
            })
        );
        assert_eq!(
            serde_json::from_value::<CopyImageClipboardArgs>(clip_val).unwrap(),
            clip_args
        );

        let share_args = ShareFileArgs {
            path: "/storage/emulated/0/Brulion/assets/widok góry.jpg".into(),
            mime: Some("image/jpeg".into()),
            title: Some("widok góry.jpg".into()),
            chooser_title: Some("Udostępnij obraz".into()),
        };
        let share_val = serde_json::to_value(&share_args).unwrap();
        assert_eq!(
            share_val,
            json!({
                "path": "/storage/emulated/0/Brulion/assets/widok góry.jpg",
                "mime": "image/jpeg",
                "title": "widok góry.jpg",
                "chooserTitle": "Udostępnij obraz"
            })
        );
        assert_eq!(
            serde_json::from_value::<ShareFileArgs>(share_val).unwrap(),
            share_args
        );
    }

    #[test]
    fn android_timer_alarm_and_extension_notification_round_trip() {
        let timer = AndroidTimerAlarm {
            id: 42,
            key: "brulion-timer:zeszyt-ąę:herbata".into(),
            title: "Minutnik żółć".into(),
            body: "Gotowe ąćęłńóśźż".into(),
            at: 1_800_000_060_000,
            vault: "zeszyt-ąę".into(),
            path: "Notatki/Łódź.md".into(),
        };
        let encoded = serde_json::to_value(&timer).unwrap();
        assert_eq!(
            serde_json::from_value::<AndroidTimerAlarm>(encoded).unwrap(),
            timer
        );

        let notif = AndroidExtensionNotification {
            id: 99,
            title: "Powiadomienie żółć".into(),
            body: "Treść ąćęłńóśźż".into(),
            path: "Żółć/Łódź.md".into(),
        };
        let notif_val = serde_json::to_value(&notif).unwrap();
        assert_eq!(
            serde_json::from_value::<AndroidExtensionNotification>(notif_val).unwrap(),
            notif
        );

        let shown: ShowExtensionNotificationResult =
            serde_json::from_value(json!({ "shown": true })).unwrap();
        assert!(shown.shown);
    }
}
