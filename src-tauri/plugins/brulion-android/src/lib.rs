//! `brulion-android` — Brulion's local Tauri plugin for Android.
//!
//! * all-files access (MANAGE_EXTERNAL_STORAGE) so a Syncthing folder on shared storage can be
//!   the vault,
//! * notification, exact-alarm and (Android 14+) full-screen-intent permissions,
//! * native reminders: AlarmManager alarms persisted in SharedPreferences and re-armed after a
//!   reboot / app update / clock or time-zone change, notification channels `reminders`,
//!   `alarms` and `missed-alarms`, actions "Drzemka 10 min" (re-armed natively) and "OK", a
//!   full-screen alarm screen; an alarm nobody reacts to stops ringing after `ringMinutes`
//!   (default [`DEFAULT_RING_MINUTES`]) and turns into a silent "Przegapiony alarm",
//! * the notification tap that opened the app (`take_activation`, event
//!   `notification-activated`).
//!
//! The IPC contract lives in `docs/TAURI.md` (section "Android plugin `brulion-android`"). JS calls
//! `invoke('plugin:brulion-android|<cmd>', args)`. On other platforms the commands exist and
//! return neutral values (`granted: true`, `scheduled: 0`, empty activation).

#![forbid(unsafe_code)]

use tauri::{
    plugin::{Builder, TauriPlugin},
    Runtime,
};

mod command_names;
mod commands;
mod models;

#[cfg(target_os = "android")]
mod mobile;
#[cfg(target_os = "android")]
use mobile as platform;

#[cfg(not(target_os = "android"))]
mod desktop;
#[cfg(not(target_os = "android"))]
use desktop as platform;

pub use command_names::COMMANDS;
pub use models::{
    normalize_channel_id, normalize_reminders, normalize_sound_kind, AckWidgetInboxArgs,
    AckWidgetInboxResult, Activation, AgentServiceArgs, AgentServiceResult,
    AndroidExtensionNotification, AndroidReminder, AndroidReminderSettings, AndroidTimerAlarm,
    AutomationUriResult, BackHandlerArgs, BackgroundCheckArgs, BackgroundCheckRunResult,
    BackgroundCheckStatusResult, BiometricAuthArgs, BiometricAuthResult, CancelTimerArgs,
    CaptureCameraPhotoArgs, CaptureCameraPhotoResult, CopyImageClipboardArgs,
    CopyImageClipboardResult, EncodeWavToM4aArgs, EncodeWavToM4aResult, Granted,
    NativeSpellCheckArgs, NativeSpellCheckResult, NotificationChannelArgs, OpenWithFileArgs,
    OpenWithFileResult, PickRingtoneArgs, PickRingtoneResult, PrintPdfArgs, PrintPdfResult,
    PublishWidgetSnapshotArgs, PublishWidgetSnapshotResult, RefreshShortcutsArgs,
    RefreshShortcutsResult, SafListTreeArgs, SafListTreeResult, SafSyncFolderArgs,
    SafSyncFolderResult, SafTreeResult, ScheduleArgs, ScheduleResult, SecureWindowArgs,
    SensitiveClipboardArgs, ShareFileArgs, ShareFileResult, SharePayloadResult,
    ShowExtensionNotificationResult, SystemBarsArgs, TakeWidgetInboxArgs, WidgetDoneItem,
    WidgetInboxPayload, WidgetStatusArgs, WidgetStatusResult, DEFAULT_RING_MINUTES, MAX_REMINDERS,
    MAX_RING_MINUTES, MAX_SNOOZE_MINUTES,
};

/// Plugin name (`plugin:brulion-android|...`, capability `brulion-android:default`).
pub const PLUGIN_NAME: &str = "brulion-android";

/// Event emitted by the Kotlin plugin when a reminder notification is tapped while the app
/// runs (`addPluginListener('brulion-android', 'notification-activated', cb)`).
pub const ACTIVATION_EVENT: &str = "notification-activated";

/// Event emitted when another Android app shares text, links, images or PDFs into Brulion.
pub const SHARE_RECEIVED_EVENT: &str = "share-received";

/// Event emitted when a `brulion://` deep link or Tasker `RUN` intent reaches the running app.
pub const AUTOMATION_URI_EVENT: &str = "automation-uri";

/// Event emitted when home-screen widgets enqueue new quick-add items or task completions.
pub const WIDGET_INBOX_EVENT: &str = "widget-inbox-updated";

/// Initializes the plugin.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    let builder = Builder::new(PLUGIN_NAME);

    // `register_listener` / `remove_listener` are not handled in Rust on Android: they fall
    // through to the Kotlin plugin (base class `app.tauri.plugin.Plugin`), which owns the
    // channels its `trigger()` sends events to.
    #[cfg(target_os = "android")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::has_all_files_access,
        commands::request_all_files_access,
        commands::notification_permission,
        commands::request_notification_permission,
        commands::can_schedule_exact,
        commands::request_exact_alarms,
        commands::can_use_full_screen_intent,
        commands::request_full_screen_intent,
        commands::is_ignoring_battery_optimizations,
        commands::open_battery_optimization_settings,
        commands::schedule_reminders,
        commands::open_notification_channel,
        commands::take_activation,
        commands::set_system_bars,
        commands::set_back_handler_enabled,
        commands::publish_widget_snapshot,
        commands::take_widget_inbox,
        commands::ack_widget_inbox,
        commands::widget_status,
        commands::take_share_payload,
        commands::take_automation_uri,
        commands::refresh_shortcuts,
        commands::set_secure_window,
        commands::is_device_secure,
        commands::authenticate_biometric,
        commands::copy_sensitive_clipboard,
        commands::schedule_background_check,
        commands::run_background_check_now,
        commands::set_agent_service,
        commands::pick_saf_tree,
        commands::saf_list_tree,
        commands::saf_sync_folder,
        commands::pick_ringtone,
        commands::open_with_file,
        commands::copy_image_clipboard,
        commands::share_file,
        commands::print_pdf,
        commands::capture_camera_photo,
        commands::encode_wav_to_m4a,
        commands::native_spell_check,
        commands::is_play_build,
    ]);

    #[cfg(not(target_os = "android"))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::has_all_files_access,
        commands::request_all_files_access,
        commands::notification_permission,
        commands::request_notification_permission,
        commands::can_schedule_exact,
        commands::request_exact_alarms,
        commands::can_use_full_screen_intent,
        commands::request_full_screen_intent,
        commands::is_ignoring_battery_optimizations,
        commands::open_battery_optimization_settings,
        commands::schedule_reminders,
        commands::open_notification_channel,
        commands::take_activation,
        commands::set_system_bars,
        commands::set_back_handler_enabled,
        commands::publish_widget_snapshot,
        commands::take_widget_inbox,
        commands::ack_widget_inbox,
        commands::widget_status,
        commands::take_share_payload,
        commands::take_automation_uri,
        commands::refresh_shortcuts,
        commands::set_secure_window,
        commands::is_device_secure,
        commands::authenticate_biometric,
        commands::copy_sensitive_clipboard,
        commands::schedule_background_check,
        commands::run_background_check_now,
        commands::set_agent_service,
        commands::pick_saf_tree,
        commands::saf_list_tree,
        commands::saf_sync_folder,
        commands::pick_ringtone,
        commands::open_with_file,
        commands::copy_image_clipboard,
        commands::share_file,
        commands::print_pdf,
        commands::capture_camera_photo,
        commands::encode_wav_to_m4a,
        commands::native_spell_check,
        commands::is_play_build,
        commands::register_listener,
        commands::remove_listener,
    ]);

    builder.setup(platform::setup).build()
}

/// Schedules Android reminders/alarms directly from Rust through the `brulion-android` plugin
/// (`AlarmScheduler` + `ReminderNotifier`), returning a neutral zero result on desktop.
/// `settings` (the app's reminder settings) are applied natively first; `None` keeps what the
/// phone has.
pub async fn schedule_reminders<R: Runtime>(
    app: &tauri::AppHandle<R>,
    items: Vec<AndroidReminder>,
    settings: Option<AndroidReminderSettings>,
) -> Result<ScheduleResult, String> {
    platform::schedule_reminders(app, items, settings).await
}

/// Arms an isolated extension timer alarm on Android (`TimerAlarms.kt`), returning
/// `{ scheduled: 0, exact: false }` on desktop.
pub async fn schedule_timer<R: Runtime>(
    app: &tauri::AppHandle<R>,
    alarm: AndroidTimerAlarm,
) -> Result<ScheduleResult, String> {
    platform::schedule_timer(app, alarm).await
}

/// Cancels an Android extension timer alarm and dismisses its notification.
pub async fn cancel_timer<R: Runtime>(app: &tauri::AppHandle<R>, id: i32) -> Result<(), String> {
    platform::cancel_timer(app, id).await
}

/// Posts an immediate `brulion.notify` notification on Android (`TimerAlarms.kt`).
/// Returns `false` honestly when disallowed, locked, or on desktop.
pub async fn show_extension_notification<R: Runtime>(
    app: &tauri::AppHandle<R>,
    notification: AndroidExtensionNotification,
) -> Result<bool, String> {
    platform::show_extension_notification(app, notification)
        .await
        .map(|res| res.shown)
}

/// Places a vault image file on the Android clipboard via `BrulionFileProvider` (`MediaShare.kt`),
/// returning a neutral failure on desktop (where the desktop shell copies directly).
pub async fn copy_image_clipboard<R: Runtime>(
    app: &tauri::AppHandle<R>,
    args: CopyImageClipboardArgs,
) -> Result<CopyImageClipboardResult, String> {
    platform::copy_image_clipboard(app, args).await
}

/// Opens the Android Sharesheet (`ACTION_SEND`) for a vault file via `BrulionFileProvider`,
/// returning a neutral failure on desktop.
pub async fn share_file<R: Runtime>(
    app: &tauri::AppHandle<R>,
    args: ShareFileArgs,
) -> Result<ShareFileResult, String> {
    platform::share_file(app, args).await
}

/// The plugin's three faces (Rust commands, ACL permissions, Kotlin methods) and the
/// documented contract must name the same commands.
#[cfg(test)]
mod contract_tests {
    use super::COMMANDS;

    const TAURI_DOC: &str = include_str!("../../../../docs/TAURI.md");
    const DEFAULT_PERMISSIONS: &str = include_str!("../permissions/default.toml");
    const KOTLIN_PLUGIN: &str = include_str!(
        "../android/src/main/java/io/github/januszbit/brulion/android/BrulionAndroidPlugin.kt"
    );
    const KOTLIN_REMINDER: &str =
        include_str!("../android/src/main/java/io/github/januszbit/brulion/android/Reminder.kt");
    const KOTLIN_REMINDER_SETTINGS: &str = include_str!(
        "../android/src/main/java/io/github/januszbit/brulion/android/ReminderSettings.kt"
    );
    const KOTLIN_DONE_QUEUE: &str =
        include_str!("../android/src/main/java/io/github/januszbit/brulion/android/DoneQueue.kt");
    const KOTLIN_RING_TIMEOUT: &str =
        include_str!("../android/src/main/java/io/github/januszbit/brulion/android/RingTimeout.kt");
    const KOTLIN_BATTERY_OPT: &str = include_str!(
        "../android/src/main/java/io/github/januszbit/brulion/android/BatteryOptimization.kt"
    );
    const MANIFEST: &str = include_str!("../android/src/main/AndroidManifest.xml");
    const PRIVACY_DOC: &str = include_str!("../../../../docs/PRIVACY.md");
    /// Where the app keeps secrets, downloaded models, and per-notebook device state
    /// (`brulion-app-host`, `src-tauri/src`, and `brulion-notebook`): the backup rules must name
    /// the folders this code writes to.
    const KEYCHAIN_RS: &str =
        include_str!("../../../../rust/crates/brulion-app-host/src/keychain.rs");
    const LOCAL_AI_RS: &str = include_str!("../../../src/local_ai.rs");
    const BACKEND_RS: &str = include_str!("../../../src/backend.rs");
    const SHELL_LIB_RS: &str = include_str!("../../../src/lib.rs");
    const NOTEBOOK_SESSION_RS: &str =
        include_str!("../../../../rust/crates/brulion-notebook/src/session.rs");

    const LISTENER_COMMANDS: &[&str] = &["register_listener", "remove_listener"];

    /// Commands that accept absolute OS paths and must ONLY be invoked from Rust after active-vault
    /// jail validation (`src-tauri/src/image_actions.rs`), never directly from the WebView.
    const RUST_ONLY_COMMANDS: &[&str] = &["copy_image_clipboard", "share_file"];

    const CAPABILITY_DEFAULT: &str = include_str!("../../../capabilities/default.json");
    const CAPABILITY_DESKTOP: &str = include_str!("../../../capabilities/desktop.json");
    const CAPABILITY_MOBILE: &str = include_str!("../../../capabilities/mobile.json");
    const PERMISSIONS_REFERENCE: &str = include_str!("../permissions/autogenerated/reference.md");
    const PERMISSIONS_SCHEMA: &str = include_str!("../permissions/schemas/schema.json");

    fn contract_commands() -> impl Iterator<Item = &'static str> {
        COMMANDS
            .iter()
            .copied()
            .filter(|c| !LISTENER_COMMANDS.contains(c))
    }

    /// `heck::AsLowerCamelCase`, as Tauri converts plugin command names for Kotlin.
    fn lower_camel(snake: &str) -> String {
        let mut out = String::new();
        for (i, part) in snake.split('_').enumerate() {
            let mut chars = part.chars();
            if let Some(first) = chars.next() {
                if i == 0 {
                    out.push(first);
                } else {
                    out.extend(first.to_uppercase());
                }
                out.push_str(chars.as_str());
            }
        }
        out
    }

    #[test]
    fn every_command_is_in_the_documented_contract() {
        for cmd in contract_commands() {
            assert!(
                TAURI_DOC.contains(&format!("| `{cmd}` |")),
                "{cmd} is missing from the brulion-android table of docs/TAURI.md"
            );
        }
        assert!(TAURI_DOC.contains(&format!("`{}`", super::ACTIVATION_EVENT)));
        assert!(TAURI_DOC.contains(&format!("`{}`", super::PLUGIN_NAME)));
    }

    #[test]
    fn default_permission_allows_every_command() {
        for cmd in COMMANDS {
            let perm = format!("\"allow-{}\"", cmd.replace('_', "-"));
            if RUST_ONLY_COMMANDS.contains(cmd) {
                assert!(
                    !DEFAULT_PERMISSIONS.contains(&perm),
                    "permissions/default.toml must not grant Rust-only command {perm} to WebView"
                );
            } else {
                assert!(
                    DEFAULT_PERMISSIONS.contains(&perm),
                    "permissions/default.toml lacks {perm}"
                );
            }
        }
    }

    #[test]
    fn rust_only_commands_are_not_exposed_to_webview() {
        let default_ref_section = PERMISSIONS_REFERENCE
            .split("## Permission Table")
            .next()
            .expect("Default Permission section in permissions/autogenerated/reference.md");
        let schema: serde_json::Value = serde_json::from_str(PERMISSIONS_SCHEMA)
            .expect("parse permissions/schemas/schema.json");
        let default_schema = schema["definitions"]["PermissionKind"]["oneOf"]
            .as_array()
            .expect("PermissionKind.oneOf array in schema.json")
            .iter()
            .find(|entry| entry.get("const").and_then(|v| v.as_str()) == Some("default"))
            .expect("default entry in schema.json");
        let schema_desc = default_schema["description"].as_str().unwrap_or_default();
        let schema_md_desc = default_schema["markdownDescription"]
            .as_str()
            .unwrap_or_default();

        for cmd in RUST_ONLY_COMMANDS {
            assert!(
                COMMANDS.contains(cmd),
                "RUST_ONLY_COMMANDS entry {cmd} is no longer in COMMANDS"
            );
            let kebab = cmd.replace('_', "-");
            let allow = format!("allow-{kebab}");
            assert!(
                !DEFAULT_PERMISSIONS.contains(&format!("\"{allow}\"")),
                "permissions/default.toml must not expose Rust-only {allow} to WebView"
            );
            assert!(
                !default_ref_section.contains(&format!("`{allow}`")),
                "permissions/autogenerated/reference.md Default Permission must not list {allow}"
            );
            assert!(
                !schema_desc.contains(&allow) && !schema_md_desc.contains(&allow),
                "permissions/schemas/schema.json default description must not list {allow}"
            );
            for (name, cap) in [
                ("capabilities/default.json", CAPABILITY_DEFAULT),
                ("capabilities/desktop.json", CAPABILITY_DESKTOP),
                ("capabilities/mobile.json", CAPABILITY_MOBILE),
            ] {
                assert!(
                    !cap.contains(&allow),
                    "{name} must not grant Rust-only {allow} to WebView"
                );
            }
        }
    }

    #[test]
    fn kotlin_implements_every_command() {
        for cmd in contract_commands() {
            let method = format!("fun {}(invoke: Invoke)", lower_camel(cmd));
            assert!(
                KOTLIN_PLUGIN.contains(&method),
                "BrulionAndroidPlugin.kt lacks `{method}` for {cmd}"
            );
        }
        assert!(KOTLIN_PLUGIN.contains(&format!("\"{}\"", super::ACTIVATION_EVENT)));
        assert_eq!(
            lower_camel("request_notification_permission"),
            "requestNotificationPermission"
        );
    }

    /// Every field of `AndroidReminder` is documented, parsed by Kotlin's `ReminderArg` and
    /// persisted by Kotlin's `Reminder`.
    #[test]
    fn reminder_fields_match_kotlin_and_docs() {
        let full = crate::AndroidReminder {
            id: 1,
            title: "t".into(),
            body: "b".into(),
            at: 2,
            alarm: true,
            path: "p.md".into(),
            line: 3,
            ring_minutes: Some(5),
        };
        let value = serde_json::to_value(full).unwrap();
        let fields = value.as_object().unwrap();
        assert_eq!(fields.len(), 8, "a new field needs a check here");
        let doc_line = TAURI_DOC
            .lines()
            .find(|l| l.starts_with("`AndroidReminder = {"))
            .expect("AndroidReminder type in docs/TAURI.md");
        for name in fields.keys() {
            assert!(
                doc_line.contains(&format!(" {name}: "))
                    || doc_line.contains(&format!(" {name}?: ")),
                "docs/TAURI.md AndroidReminder lacks {name}"
            );
            assert!(
                KOTLIN_PLUGIN.contains(&format!("var {name}: ")),
                "ReminderArg (BrulionAndroidPlugin.kt) lacks `var {name}`"
            );
            assert!(
                KOTLIN_REMINDER.contains(&format!("json.put(\"{name}\"")),
                "Reminder.toJson (Reminder.kt) does not persist {name}"
            );
        }
    }

    /// Every field of `AndroidReminderSettings` is documented and parsed by Kotlin's
    /// `ReminderSettingsArg`, which `ScheduleRemindersArgs` carries as `settings`: a field Kotlin
    /// did not read would leave the phone on its old setting without a word.
    #[test]
    fn reminder_settings_fields_match_kotlin_and_docs() {
        let full = crate::AndroidReminderSettings {
            snooze_minutes: Some(30),
            notify_missed: Some(false),
            reminder_sound: Some("silent".into()),
            alarm_sound: Some("vibrate".into()),
        };
        let value = serde_json::to_value(full).unwrap();
        let fields = value.as_object().unwrap();
        assert_eq!(fields.len(), 4, "a new field needs a check here");
        let doc_line = TAURI_DOC
            .lines()
            .find(|l| l.starts_with("`AndroidReminderSettings = {"))
            .expect("AndroidReminderSettings type in docs/TAURI.md");
        let (_, settings_arg) = KOTLIN_PLUGIN
            .split_once("class ReminderSettingsArg {")
            .expect("ReminderSettingsArg in BrulionAndroidPlugin.kt");
        let settings_arg = settings_arg.split("\n}\n").next().unwrap();
        for name in fields.keys() {
            assert!(
                doc_line.contains(&format!(" {name}?: ")),
                "docs/TAURI.md AndroidReminderSettings lacks {name}"
            );
            assert!(
                settings_arg.contains(&format!("var {name}: ")),
                "ReminderSettingsArg (BrulionAndroidPlugin.kt) lacks `var {name}`"
            );
        }
        let (_, schedule_args) = KOTLIN_PLUGIN
            .split_once("class ScheduleRemindersArgs {")
            .expect("ScheduleRemindersArgs in BrulionAndroidPlugin.kt");
        assert!(
            schedule_args
                .split("\n}\n")
                .next()
                .unwrap()
                .contains("var settings: ReminderSettingsArg?"),
            "ScheduleRemindersArgs lacks `var settings`"
        );
        assert!(TAURI_DOC.contains("settings?: AndroidReminderSettings"));
        assert_eq!(
            crate::MAX_SNOOZE_MINUTES,
            120,
            "ReminderSettings.MAX_SNOOZE_MINUTES (Kotlin) and the docs say 120"
        );
        assert!(KOTLIN_REMINDER_SETTINGS.contains("const val MAX_SNOOZE_MINUTES = 120"));
        assert!(doc_line.contains("1–120"));
    }

    /// Every field of the widget inbox comes from Kotlin under the name Rust reads it by: a field
    /// missing on the way would be read as empty, and the entry silently not applied.
    #[test]
    fn widget_inbox_fields_match_kotlin() {
        let names = |value: serde_json::Value| -> Vec<String> {
            value.as_object().unwrap().keys().cloned().collect()
        };
        for name in names(serde_json::to_value(crate::WidgetInboxPayload::default()).unwrap()) {
            assert!(
                KOTLIN_PLUGIN.contains(&format!("answer.put(\"{name}\"")),
                "takeWidgetInbox (BrulionAndroidPlugin.kt) does not answer {name}"
            );
        }
        let (_, done_item) = KOTLIN_DONE_QUEUE
            .split_once("fun toDoneItem()")
            .expect("DoneRequest.toDoneItem");
        let done_item = done_item.split("\n\n").next().unwrap();
        for name in names(serde_json::to_value(crate::WidgetDoneItem::default()).unwrap()) {
            assert!(
                done_item.contains(&format!(".put(\"{name}\"")),
                "DoneRequest.toDoneItem (DoneQueue.kt) lacks {name}"
            );
        }
        let args = names(serde_json::to_value(crate::AckWidgetInboxArgs::default()).unwrap());
        assert_eq!(args, ["ids"]);
        assert!(KOTLIN_PLUGIN.contains("var ids: Array<String>"));
    }

    /// Rust documents the ring-time defaults, Kotlin applies them: they must agree.
    #[test]
    fn ring_time_limits_match_kotlin() {
        assert!(KOTLIN_RING_TIMEOUT.contains(&format!(
            "const val DEFAULT_MINUTES = {}",
            crate::DEFAULT_RING_MINUTES
        )));
        assert!(KOTLIN_RING_TIMEOUT.contains(&format!(
            "const val MAX_MINUTES = {}",
            crate::MAX_RING_MINUTES
        )));
        assert!(TAURI_DOC.contains(&format!(
            "default {}, clamped to 1–{}",
            crate::DEFAULT_RING_MINUTES,
            crate::MAX_RING_MINUTES
        )));
    }

    /// `build.rs` writes one permission file per command; none may be left over from a
    /// removed command.
    #[test]
    fn autogenerated_permissions_match_the_commands() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("permissions/autogenerated/commands");
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        files.sort();
        let mut expected: Vec<String> = COMMANDS.iter().map(|c| format!("{c}.toml")).collect();
        expected.sort();
        assert_eq!(files, expected);
        let reference = std::fs::read_to_string(dir.join("../reference.md")).unwrap();
        for cmd in COMMANDS {
            assert!(
                reference.contains(&format!(
                    "`brulion-android:allow-{}`",
                    cmd.replace('_', "-")
                )),
                "permissions/autogenerated/reference.md lacks {cmd}"
            );
        }
    }

    #[test]
    fn manifest_declares_the_contract_permissions_and_components() {
        for perm in [
            "MANAGE_EXTERNAL_STORAGE",
            "READ_EXTERNAL_STORAGE",
            "WRITE_EXTERNAL_STORAGE",
            "POST_NOTIFICATIONS",
            "SCHEDULE_EXACT_ALARM",
            "USE_EXACT_ALARM",
            "RECEIVE_BOOT_COMPLETED",
            "VIBRATE",
            "WAKE_LOCK",
            "USE_FULL_SCREEN_INTENT",
            "FOREGROUND_SERVICE",
            "FOREGROUND_SERVICE_DATA_SYNC",
            "USE_BIOMETRIC",
        ] {
            assert!(
                MANIFEST.contains(&format!("android.permission.{perm}\"")),
                "AndroidManifest.xml lacks {perm}"
            );
        }
        for component in [
            "ReminderReceiver",
            "ActionReceiver",
            "RingTimeoutReceiver",
            "BootReceiver",
            "AlarmActivity",
            "TasksWidget",
            "CalendarWidget",
            "NotesWidget",
            "WidgetListService",
            "WidgetReceiver",
            "QuickAddActivity",
            "ShareActivity",
            "AutomationActivity",
            "AutomationReceiver",
            "QuickNoteTileService",
            "QuickTaskTileService",
            "BackgroundCheckJob",
            "AgentService",
            "AgentStopReceiver",
            "BrulionFileProvider",
        ] {
            assert!(
                MANIFEST.contains(&format!(
                    "android:name=\"io.github.januszbit.brulion.android.{component}\""
                )),
                "AndroidManifest.xml lacks {component}"
            );
        }
    }

    /// A file under `android/src/main/res/xml/`, read when the test runs (a missing file fails the
    /// test instead of the build).
    fn res_xml(name: &str) -> String {
        let path = format!(
            "{}/android/src/main/res/xml/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("cannot read {path}: {err}"))
    }

    /// Folders of the app's data directory (`Context.getDataDir()`, the backup domain `root`)
    /// that Android's own backup and the transfer to a new phone leave out: the secrets
    /// (`keychain.rs`), downloaded models (`local_ai.rs`, over the cloud backup's 25 MB quota),
    /// and per-notebook device state (`backend.rs` / `brulion_notebook::device_state_path`:
    /// App Lock state, local store, version history, and index cache).
    const LEFT_OUT_OF_BACKUP: &[&str] = &[".brulion-keystore", "models", "vaults"];

    #[test]
    fn backup_rules_leave_out_keychain_models_and_vaults() {
        // The merged application element takes these from this library manifest (Tauri's
        // generated app manifest sets none of them); both rule files are needed: Android 12+
        // ignores fullBackupContent and still transfers data between devices with allowBackup=false.
        for attr in [
            r#"android:allowBackup="true""#,
            r#"android:fullBackupContent="@xml/brulion_backup_rules""#,
            r#"android:dataExtractionRules="@xml/brulion_data_extraction_rules""#,
        ] {
            assert_eq!(
                MANIFEST.matches(attr).count(),
                1,
                "AndroidManifest.xml <application> lacks {attr}"
            );
        }
        let full = res_xml("brulion_backup_rules.xml");
        let extraction = res_xml("brulion_data_extraction_rules.xml");
        assert_eq!(full.matches("<full-backup-content>").count(), 1);
        let cloud_tag = r#"<cloud-backup disableIfNoEncryptionCapabilities="true">"#;
        assert_eq!(
            extraction.matches(cloud_tag).count(),
            1,
            "the cloud backup must only run when it is end-to-end encrypted"
        );
        assert_eq!(extraction.matches("<device-transfer>").count(), 1);
        let cloud_start = extraction.find(cloud_tag).expect("cloud-backup block");
        let cloud_end = extraction[cloud_start..]
            .find("</cloud-backup>")
            .expect("closing cloud-backup")
            + cloud_start;
        let cloud_block = &extraction[cloud_start..cloud_end];
        let transfer_start = extraction
            .find("<device-transfer>")
            .expect("device-transfer block");
        let transfer_end = extraction[transfer_start..]
            .find("</device-transfer>")
            .expect("closing device-transfer")
            + transfer_start;
        let transfer_block = &extraction[transfer_start..transfer_end];
        for dir in LEFT_OUT_OF_BACKUP {
            let rule = format!(r#"<exclude domain="root" path="{dir}" />"#);
            assert_eq!(
                full.matches(&rule).count(),
                1,
                "brulion_backup_rules.xml does not leave out {dir}"
            );
            assert_eq!(
                cloud_block.matches(&rule).count(),
                1,
                "brulion_data_extraction_rules.xml <cloud-backup> does not leave out {dir}"
            );
            assert_eq!(
                transfer_block.matches(&rule).count(),
                1,
                "brulion_data_extraction_rules.xml <device-transfer> does not leave out {dir}"
            );
        }
        // An <include> would turn every exclusion into an exception to it.
        for (name, rules) in [("full", &full), ("extraction", &extraction)] {
            assert!(
                !rules.contains("<include"),
                "{name} backup rules include paths"
            );
        }
    }

    #[test]
    fn backup_rules_name_the_folders_the_code_writes() {
        // keychain.rs keeps Android secrets in <app_data_dir>/.brulion-keystore, and app_data_dir
        // is Tauri's PathPlugin.getDataDir (activity.dataDir): the backup domain `root`.
        assert!(KEYCHAIN_RS.contains(r#"base.join(".brulion-keystore")"#));
        assert!(SHELL_LIB_RS.contains("keychain::set_android_data_dir(data_dir)"));
        assert!(SHELL_LIB_RS.contains("if let Ok(data_dir) = app.path().app_data_dir() {"));
        // local_ai.rs downloads models into <app_data_dir>/models/<kind>.
        assert!(LOCAL_AI_RS.contains(r#"let dir = base.join("models").join(kind.subdir());"#));
        // backend.rs keeps per-notebook device state on Android in <app_data_dir>/vaults/<id>.
        assert!(SHELL_LIB_RS.contains("let app_data_dir = app.path().app_data_dir().ok();"));
        assert!(SHELL_LIB_RS
            .contains("backend::device_state_config(&ipc_data_dir, app_data_dir.as_deref())"));
        assert!(BACKEND_RS.contains("PlatformKind::Android => android_app_data_dir?.to_str()?"));
        assert!(NOTEBOOK_SESSION_RS.contains(r#""{app_data_dir}/vaults/{}""#));
    }

    /// The permissions `tauri android init` puts into the generated app manifest itself.
    const TAURI_TEMPLATE_PERMISSIONS: &[&str] = &["INTERNET"];

    /// docs/PRIVACY.md's "Android permissions" table, row by row (English, Polish) with the
    /// permissions each row explains.
    const PRIVACY_TABLE: &[(&str, &str, &[&str])] = &[
        ("Internet", "Internet", &["INTERNET"]),
        ("Notifications", "Powiadomienia", &["POST_NOTIFICATIONS"]),
        (
            "Alarms & reminders (exact alarms)",
            "Alarmy i przypomnienia (dokładne alarmy)",
            &["SCHEDULE_EXACT_ALARM"],
        ),
        (
            "Full-screen notifications",
            "Powiadomienia pełnoekranowe",
            &["USE_FULL_SCREEN_INTENT"],
        ),
        (
            "Run at startup",
            "Uruchamianie przy starcie",
            &["RECEIVE_BOOT_COMPLETED"],
        ),
        ("Vibration", "Wibracje", &["VIBRATE"]),
        (
            "Keep the device awake, foreground service (data sync)",
            "Zapobieganie uśpieniu, usługa na pierwszym planie (synchronizacja danych)",
            &[
                "WAKE_LOCK",
                "FOREGROUND_SERVICE",
                "FOREGROUND_SERVICE_DATA_SYNC",
            ],
        ),
        ("Biometrics", "Biometria", &["USE_BIOMETRIC"]),
    ];

    /// Permissions only the app from GitHub and F-Droid has (android/play/AndroidManifest.xml
    /// removes them), explained in the paragraph under the table.
    const PRIVACY_NON_PLAY: &[&str] = &[
        "MANAGE_EXTERNAL_STORAGE",
        "READ_EXTERNAL_STORAGE",
        "WRITE_EXTERNAL_STORAGE",
        "USE_EXACT_ALARM",
    ];

    fn manifest_permissions(manifest: &str) -> std::collections::BTreeSet<String> {
        let mut perms = std::collections::BTreeSet::new();
        for chunk in manifest.split("<uses-permission").skip(1) {
            let element = &chunk[..chunk.find('>').expect("unterminated <uses-permission")];
            let name = element
                .split("android:name=\"android.permission.")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .expect("<uses-permission> without android:name");
            perms.insert(name.to_string());
        }
        perms
    }

    /// The first cells of the table rows under `heading` (up to the next heading).
    fn privacy_table_rows(heading: &str) -> Vec<String> {
        let start = PRIVACY_DOC
            .find(heading)
            .unwrap_or_else(|| panic!("docs/PRIVACY.md lacks {heading}"));
        let section = &PRIVACY_DOC[start + heading.len()..];
        let section = &section[..section.find("\n#").unwrap_or(section.len())];
        section
            .lines()
            .filter(|l| l.starts_with("| ") && !l.starts_with("|---"))
            .skip(1) // the header row
            .map(|l| l.split('|').nth(1).unwrap_or("").trim().to_string())
            .collect()
    }

    #[test]
    fn privacy_policy_lists_exactly_the_manifest_permissions() {
        let declared = manifest_permissions(MANIFEST);
        let shipped: std::collections::BTreeSet<String> = declared
            .iter()
            .cloned()
            .chain(TAURI_TEMPLATE_PERMISSIONS.iter().map(|p| p.to_string()))
            .collect();

        let explained: std::collections::BTreeSet<String> = PRIVACY_TABLE
            .iter()
            .flat_map(|(_, _, perms)| perms.iter())
            .chain(PRIVACY_NON_PLAY.iter())
            .map(|p| p.to_string())
            .collect();
        assert_eq!(
            explained, shipped,
            "docs/PRIVACY.md explains other permissions than the Android app asks for"
        );

        let english: Vec<&str> = PRIVACY_TABLE.iter().map(|(en, _, _)| *en).collect();
        let polish: Vec<&str> = PRIVACY_TABLE.iter().map(|(_, pl, _)| *pl).collect();
        assert_eq!(privacy_table_rows("## Android permissions"), english);
        assert_eq!(privacy_table_rows("## Uprawnienia na Androidzie"), polish);

        for absent in [
            "RECORD_AUDIO",
            "MODIFY_AUDIO_SETTINGS",
            "CAMERA",
            "ACCESS_NETWORK_STATE",
            "REQUEST_IGNORE_BATTERY_OPTIMIZATIONS",
        ] {
            assert!(
                !shipped.contains(absent),
                "the manifest now asks for {absent}"
            );
        }
        for text in ["All files access", "Dostęp do wszystkich plików"] {
            assert!(PRIVACY_DOC.contains(text), "docs/PRIVACY.md lacks {text}");
        }
    }

    #[test]
    fn battery_optimization_helper_opens_system_list_without_restricted_action() {
        assert!(
            KOTLIN_BATTERY_OPT.contains("android.settings.IGNORE_BATTERY_OPTIMIZATION_SETTINGS")
        );
        assert!(KOTLIN_BATTERY_OPT.contains("isIgnoringBatteryOptimizations"));
        assert!(
            !KOTLIN_BATTERY_OPT.contains("ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS"),
            "BatteryOptimization.kt must not use ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS"
        );
        assert!(
            !KOTLIN_PLUGIN.contains("ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS"),
            "BrulionAndroidPlugin.kt must not use ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS"
        );
    }
}
