//! `WorkspaceIntegration` (`src/app/shell/workspaceintegration.{h,cpp}`): app-level wiring of
//! reminders, Android background checks, Nextcloud/device-folder/Syncthing sync, GitHub,
//! calendars, toasts, and Syncthing's owner-only API key secret file.

use std::fmt;

use brulion_markdown::Value;
use brulion_qtjson::{JsonFormat, Object, Value as JsonValue, to_json};
use brulion_reminders::{MAX_TITLE_LENGTH, ScheduledNotification, native_id_for};
use brulion_tr::tr;
use jiff::civil::DateTime;

use crate::host::{DeviceFolderConfig, NextcloudConfig, SyncthingConfig};

/// Legacy QSettings key where older versions stored the Syncthing API key.
pub const SYNCTHING_KEY_LEGACY: &str = "sync/syncthingApiKey";
/// Revision key bumped whenever the Syncthing API key changes.
pub const SYNCTHING_KEY_REVISION: &str = "sync/syncthingApiKeyRevision";
/// Notification message id prefix (`notify::MessageIdPrefix`).
pub const MESSAGE_ID_PREFIX: &str = "msg:";
/// Default Android background-check interval in minutes (`background::DefaultIntervalMinutes`).
pub const DEFAULT_BACKGROUND_INTERVAL_MINUTES: i32 = 30;
/// Settings key for the background-check interval (`background::IntervalSettingKey`).
pub const BACKGROUND_INTERVAL_KEY: &str = "reminders/backgroundCheckMinutes";

/// Narrow access to app-wide settings (`AppSettings`).
pub trait AppSettingsStore: fmt::Debug {
    fn value(&self, key: &str) -> Option<Value>;
    fn set_value(&mut self, key: &str, value: Value);
    /// Path of the Nextcloud app password secret file (its parent directory holds sibling secrets).
    fn password_file(&self) -> String;
}

/// Owner-only secret file storage (`readSecretFile` / `writeSecretFile`).
pub trait SecretFileStore: fmt::Debug {
    fn read_secret(&self, path: &str) -> String;
    fn write_secret(&mut self, path: &str, value: &str) -> bool;
}

/// Compute `<secrets_dir>/syncthing-api-key` from the password file path.
pub fn syncthing_key_file(password_file: &str) -> String {
    let normalized = password_file.replace('\\', "/");
    match normalized.rfind('/') {
        Some(slash) => format!("{}/syncthing-api-key", &normalized[..slash]),
        None => "syncthing-api-key".to_owned(),
    }
}

/// Read this device's Syncthing REST API key from its owner-only secret file, migrating any
/// legacy key still present in `AppSettings` (`sync/syncthingApiKey`).
pub fn syncthing_api_key(
    settings: &mut dyn AppSettingsStore,
    secrets: &mut dyn SecretFileStore,
) -> String {
    let file = syncthing_key_file(&settings.password_file());
    let legacy = settings
        .value(SYNCTHING_KEY_LEGACY)
        .map(|v| v.to_qstring().trim().to_owned())
        .unwrap_or_default();
    if !legacy.is_empty() {
        if secrets.write_secret(&file, &legacy) {
            settings.set_value(SYNCTHING_KEY_LEGACY, Value::String(String::new()));
        }
        return legacy;
    }
    secrets.read_secret(&file)
}

/// Store the Syncthing REST API key ("" forgets it) in the owner-only secret file and bump
/// `sync/syncthingApiKeyRevision`. Returns `false` on I/O error.
pub fn set_syncthing_api_key(
    settings: &mut dyn AppSettingsStore,
    secrets: &mut dyn SecretFileStore,
    key: &str,
) -> bool {
    let clean = key.trim();
    if clean == syncthing_api_key(settings, secrets) {
        return true;
    }
    let file = syncthing_key_file(&settings.password_file());
    if !secrets.write_secret(&file, clean) {
        return false;
    }
    let has_legacy = settings
        .value(SYNCTHING_KEY_LEGACY)
        .is_some_and(|v| !v.to_qstring().is_empty());
    if has_legacy {
        settings.set_value(SYNCTHING_KEY_LEGACY, Value::String(String::new()));
    }
    let rev = match settings.value(SYNCTHING_KEY_REVISION) {
        Some(Value::Int(n)) => n,
        Some(v) => v.to_qstring().parse::<i64>().unwrap_or(0),
        None => 0,
    };
    settings.set_value(SYNCTHING_KEY_REVISION, Value::Int(rev + 1));
    true
}

/// Normalize the Android background-check interval (0 = off, else clamped to >= 15 minutes).
pub fn normalized_background_interval(minutes: i32) -> i32 {
    if minutes <= 0 { 0 } else { minutes.max(15) }
}

/// Snapshot of app settings relevant to [`WorkspaceIntegration`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IntegrationSettings {
    pub reminders_enabled: bool,
    pub alarm_ring_minutes: i32,
    pub snooze_minutes: i32,
    pub notify_missed: bool,
    pub background_interval_minutes: i32,
    pub language: String,
    pub follows_outside_links: bool,
    pub hides_notification_text: bool,
    pub ai_chat_notify: String,
    pub ai_question_alarm: bool,
    pub task_status_history: bool,
    pub web_pictures_shown: bool,
    pub nextcloud: NextcloudConfig,
    pub device_folder: DeviceFolderConfig,
    pub device_name: String,
    pub syncthing: SyncthingConfig,
}

/// Android background-check target configuration serialized to JSON (`background::Target`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BackgroundCheckTarget {
    pub root: String,
    pub state_dir: String,
    pub vault: String,
    pub ring_minutes: i32,
    pub language: String,
    pub interval_minutes: i32,
    pub follow_outside_links: bool,
    pub hide_text: bool,
    pub folder_sync: Option<(String, String)>,
    pub nextcloud_sync: Option<(String, String, String)>,
}

impl BackgroundCheckTarget {
    pub fn to_json(&self) -> Object {
        let mut obj = Object::new();
        obj.insert("root", self.root.as_str());
        obj.insert("stateDir", self.state_dir.as_str());
        obj.insert("vault", self.vault.as_str());
        obj.insert("ringMinutes", i64::from(self.ring_minutes));
        obj.insert("language", self.language.as_str());
        obj.insert("intervalMinutes", i64::from(self.interval_minutes));
        obj.insert("followOutsideLinks", self.follow_outside_links);
        obj.insert("hideText", self.hide_text);
        if let Some((address, device)) = &self.folder_sync {
            let mut f = Object::new();
            f.insert("address", address.as_str());
            f.insert("device", device.as_str());
            obj.insert("folder", JsonValue::Object(f));
        } else if let Some((url, user, device)) = &self.nextcloud_sync {
            let mut n = Object::new();
            n.insert("url", url.as_str());
            n.insert("user", user.as_str());
            n.insert("device", device.as_str());
            obj.insert("nextcloud", JsonValue::Object(n));
        }
        obj
    }
}

/// Toast / notification actions produced by [`WorkspaceIntegration`].
#[derive(Debug, Clone, PartialEq)]
pub enum IntegrationAction {
    Toast {
        message: String,
        tone: String,
    },
    ToastOpen {
        message: String,
        tone: String,
        open_path: String,
    },
    ShowMessage(ScheduledNotification),
    SendTestNotification {
        title: String,
        body: String,
    },
    PublishSync {
        available: bool,
        status: String,
    },
    SetBackgroundCheck(Object),
    CancelAllReminders,
}

fn counted(text: String, n: usize) -> String {
    text.replace("%n", &n.to_string())
}

fn truncated_title(title: &str) -> String {
    brulion_qt::left(title, MAX_TITLE_LENGTH).to_owned()
}

fn utc_zoned(now: DateTime) -> jiff::ZonedDateTime {
    brulion_reminders::local(now, &jiff::tz::TimeZone::UTC)
        .expect("UTC wall-clock time is unambiguous")
}

/// Pure, UI-free wiring helpers corresponding to `src/app/shell/workspaceintegration.cpp`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WorkspaceIntegration;

impl WorkspaceIntegration {
    /// Translated toast when a task is completed from a notification or missed banner.
    pub fn task_completed_toast(title: &str) -> IntegrationAction {
        IntegrationAction::Toast {
            message: tr!(
                "brulion::shell::WorkspaceIntegration",
                "“%1” marked done",
                title
            ),
            tone: "success".to_owned(),
        }
    }

    /// Build the notification for an AI chat event (`WorkspaceChats::notificationWanted`).
    #[allow(clippy::too_many_arguments)]
    pub fn chat_notification(
        can_show: bool,
        hide_text: bool,
        path: &str,
        title: &str,
        text: &str,
        question: bool,
        ai_question_alarm: bool,
        alarm_ring_minutes: i32,
        now: DateTime,
        vault_id: &str,
    ) -> Option<IntegrationAction> {
        if !can_show {
            return None;
        }
        let id = format!("{MESSAGE_ID_PREFIX}{path}");
        let native_id = native_id_for(&id);
        let title_text = if hide_text {
            tr!("brulion::shell::WorkspaceIntegration", "AI chat")
        } else {
            truncated_title(title)
        };
        let body_text = if hide_text {
            tr!(
                "brulion::shell::WorkspaceIntegration",
                "Something new in a conversation"
            )
        } else {
            text.to_owned()
        };
        let mut n = ScheduledNotification::new(id, utc_zoned(now));
        n.native_id = native_id;
        n.title = title_text;
        n.body = body_text;
        n.path = path.to_owned();
        n.vault = vault_id.to_owned();
        n.alarm = question && ai_question_alarm;
        n.ring_minutes = alarm_ring_minutes;
        Some(IntegrationAction::ShowMessage(n))
    }

    /// Build the notification or in-app toast for `NotificationCenter::shown`.
    #[allow(clippy::too_many_arguments)]
    pub fn center_notification(
        can_show: bool,
        hide_text: bool,
        in_app: bool,
        kind: &str,
        open: &str,
        title: &str,
        text: &str,
        now: DateTime,
        vault_id: &str,
    ) -> IntegrationAction {
        if in_app || !can_show {
            return IntegrationAction::ToastOpen {
                message: format!("{title}\n{text}"),
                tone: "info".to_owned(),
                open_path: open.to_owned(),
            };
        }
        let id = format!("{MESSAGE_ID_PREFIX}{kind}:{open}");
        let native_id = native_id_for(&id);
        let title_text = if hide_text {
            "Brulion".to_owned()
        } else {
            truncated_title(title)
        };
        let body_text = if hide_text {
            tr!(
                "brulion::shell::WorkspaceIntegration",
                "Something new: open Brulion to see it"
            )
        } else {
            text.to_owned()
        };
        let mut n = ScheduledNotification::new(id, utc_zoned(now));
        n.native_id = native_id;
        n.title = title_text;
        n.body = body_text;
        n.path = open.to_owned();
        n.vault = vault_id.to_owned();
        IntegrationAction::ShowMessage(n)
    }

    /// Actions for Settings → Reminders → "Test notification".
    pub fn test_notification_actions(
        can_show: bool,
        is_wasm: bool,
        is_android: bool,
        title: &str,
        body: &str,
    ) -> Vec<IntegrationAction> {
        if !can_show {
            let message = if is_wasm {
                tr!(
                    "brulion::shell::WorkspaceIntegration",
                    "The browser does not allow notifications for Brulion."
                )
            } else if is_android {
                tr!(
                    "brulion::shell::WorkspaceIntegration",
                    "Notifications are turned off for Brulion in Android's settings."
                )
            } else {
                tr!(
                    "brulion::shell::WorkspaceIntegration",
                    "No notification service or system tray on this desktop: reminders appear only inside Brulion."
                )
            };
            return vec![IntegrationAction::Toast {
                message,
                tone: "warning".to_owned(),
            }];
        }
        let mut actions = vec![IntegrationAction::SendTestNotification {
            title: title.to_owned(),
            body: body.to_owned(),
        }];
        if is_android {
            actions.push(IntegrationAction::Toast {
                message: tr!(
                    "brulion::shell::WorkspaceIntegration",
                    "A test notification will appear in a few seconds."
                ),
                tone: "info".to_owned(),
            });
        }
        actions
    }

    /// In-app toast fallback when a reminder fires with no system notifier available.
    pub fn reminder_fired_fallback(
        can_show: bool,
        title: &str,
        body: &str,
        alarm: bool,
    ) -> Option<IntegrationAction> {
        if can_show {
            return None;
        }
        let mut text = format!("⏰ {title}");
        if !body.is_empty() {
            text.push_str(" — ");
            text.push_str(body);
        }
        Some(IntegrationAction::Toast {
            message: text,
            tone: if alarm { "warning" } else { "info" }.to_owned(),
        })
    }

    /// Actions when navigating back to onboarding with a notebook open.
    pub fn on_app_status_changed(status: &str, workspace_open: bool) -> Vec<IntegrationAction> {
        if status == "onboarding" && workspace_open {
            vec![
                IntegrationAction::CancelAllReminders,
                IntegrationAction::SetBackgroundCheck(Object::new()),
            ]
        } else {
            Vec::new()
        }
    }

    /// Compute the background-check JSON to push to the platform notifier (`None` = keep existing).
    #[allow(clippy::too_many_arguments)]
    pub fn compute_background_check(
        settings: &IntegrationSettings,
        reminders_running: bool,
        vault_root: Option<&str>,
        state_dir: &str,
        vault_id: &str,
        sync_active: bool,
        uses_device_folder: bool,
        device_folder_address: &str,
        current_dav_url: &str,
        device_name: &str,
    ) -> Option<Object> {
        let interval = normalized_background_interval(settings.background_interval_minutes);
        if !settings.reminders_enabled || interval <= 0 {
            return Some(Object::new());
        }
        let root = vault_root?;
        if !reminders_running || root.is_empty() {
            return None;
        }
        let mut target = BackgroundCheckTarget {
            root: root.to_owned(),
            state_dir: state_dir.to_owned(),
            vault: vault_id.to_owned(),
            ring_minutes: settings.alarm_ring_minutes,
            language: settings.language.clone(),
            interval_minutes: interval,
            follow_outside_links: settings.follows_outside_links,
            hide_text: settings.hides_notification_text,
            folder_sync: None,
            nextcloud_sync: None,
        };
        if sync_active && uses_device_folder {
            target.folder_sync = Some((device_folder_address.to_owned(), device_name.to_owned()));
        } else if sync_active {
            target.nextcloud_sync = Some((
                current_dav_url.to_owned(),
                settings.nextcloud.user.trim().to_owned(),
                device_name.to_owned(),
            ));
        }
        Some(target.to_json())
    }

    /// Publish sync status to the shell (Nextcloud/device-folder wins over GitHub).
    pub fn publish_sync_status(
        sync_active: bool,
        sync_status: &str,
        github_linked: bool,
        github_status: &str,
    ) -> IntegrationAction {
        if !sync_active && github_linked {
            IntegrationAction::PublishSync {
                available: true,
                status: github_status.to_owned(),
            }
        } else {
            IntegrationAction::PublishSync {
                available: sync_active,
                status: sync_status.to_owned(),
            }
        }
    }

    /// Toast for sync conflicts (`WorkspaceSync::conflictsFound`).
    pub fn sync_conflicts_toast(count: usize) -> IntegrationAction {
        IntegrationAction::Toast {
            message: counted(
                tr!(
                    "brulion::shell::WorkspaceIntegration",
                    "%n note(s) changed on two devices at once. Both versions are kept: merge them in the sync center."
                ),
                count,
            ),
            tone: "warning".to_owned(),
        }
    }

    /// Toast for CalDAV task conflicts (`WorkspaceCalendars::conflictsFound`).
    pub fn calendar_conflicts_toast(count: usize) -> IntegrationAction {
        IntegrationAction::Toast {
            message: counted(
                tr!(
                    "brulion::shell::WorkspaceCalendars",
                    "%n task(s) changed both here and on the server — see the sync center"
                ),
                count,
            ),
            tone: "warning".to_owned(),
        }
    }

    /// Toast for held CalDAV task deletions (`WorkspaceCalendars::deletionsHeld`).
    pub fn calendar_deletions_held_toast(count: usize) -> IntegrationAction {
        IntegrationAction::Toast {
            message: counted(
                tr!(
                    "brulion::shell::WorkspaceCalendars",
                    "%n deletion(s) of synced tasks wait for a confirmation in the sync center"
                ),
                count,
            ),
            tone: "warning".to_owned(),
        }
    }

    /// Format the last background-check status for the event log (if `at > 0`).
    pub fn format_background_check_log(last: &Object) -> Option<String> {
        let at = last.value("at").to_integer();
        if at <= 0 {
            return None;
        }
        let compact = to_json(&JsonValue::Object(last.clone()), JsonFormat::Compact);
        let stamp = brulion_vault::fs::local_time(at, &jiff::tz::TimeZone::UTC)
            .map(|dt| {
                format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}",
                    dt.year(),
                    dt.month(),
                    dt.day(),
                    dt.hour(),
                    dt.minute(),
                )
            })
            .unwrap_or_default();
        Some(format!("Last background check {stamp}: {compact}"))
    }
}
