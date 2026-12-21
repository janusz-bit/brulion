//! `#[tauri::command]`s of the plugin. Each one delegates to the platform module:
//! `mobile` forwards to Kotlin on Android, `desktop` answers with neutral values elsewhere.

use tauri::{command, AppHandle, Runtime};

use crate::models::{
    AckWidgetInboxResult, Activation, AgentServiceArgs, AgentServiceResult, AndroidReminder,
    AndroidReminderSettings, AutomationUriResult, BackgroundCheckArgs, BackgroundCheckRunResult,
    BackgroundCheckStatusResult, BiometricAuthArgs, BiometricAuthResult, CaptureCameraPhotoArgs,
    CaptureCameraPhotoResult, CopyImageClipboardArgs, CopyImageClipboardResult, EncodeWavToM4aArgs,
    EncodeWavToM4aResult, Granted, NativeSpellCheckArgs, NativeSpellCheckResult, OpenWithFileArgs,
    OpenWithFileResult, PickRingtoneArgs, PickRingtoneResult, PrintPdfArgs, PrintPdfResult,
    PublishWidgetSnapshotResult, RefreshShortcutsArgs, RefreshShortcutsResult, SafListTreeArgs,
    SafListTreeResult, SafSyncFolderArgs, SafSyncFolderResult, SafTreeResult, ScheduleResult,
    SecureWindowArgs, ShareFileArgs, ShareFileResult, SharePayloadResult, WidgetInboxPayload,
    WidgetStatusResult,
};
use crate::platform;

#[command]
pub(crate) async fn has_all_files_access<R: Runtime>(app: AppHandle<R>) -> Result<Granted, String> {
    platform::has_all_files_access(&app).await
}

#[command]
pub(crate) async fn request_all_files_access<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    platform::request_all_files_access(&app).await
}

#[command]
pub(crate) async fn notification_permission<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Granted, String> {
    platform::notification_permission(&app).await
}

#[command]
pub(crate) async fn request_notification_permission<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Granted, String> {
    platform::request_notification_permission(&app).await
}

#[command]
pub(crate) async fn can_schedule_exact<R: Runtime>(app: AppHandle<R>) -> Result<Granted, String> {
    platform::can_schedule_exact(&app).await
}

#[command]
pub(crate) async fn request_exact_alarms<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    platform::request_exact_alarms(&app).await
}

#[command]
pub(crate) async fn can_use_full_screen_intent<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Granted, String> {
    platform::can_use_full_screen_intent(&app).await
}

#[command]
pub(crate) async fn request_full_screen_intent<R: Runtime>(
    app: AppHandle<R>,
) -> Result<(), String> {
    platform::request_full_screen_intent(&app).await
}

#[command]
pub(crate) async fn is_ignoring_battery_optimizations<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Granted, String> {
    platform::is_ignoring_battery_optimizations(&app).await
}

#[command]
pub(crate) async fn open_battery_optimization_settings<R: Runtime>(
    app: AppHandle<R>,
) -> Result<(), String> {
    platform::open_battery_optimization_settings(&app).await
}

#[command]
pub(crate) async fn schedule_reminders<R: Runtime>(
    app: AppHandle<R>,
    items: Vec<AndroidReminder>,
    settings: Option<AndroidReminderSettings>,
) -> Result<ScheduleResult, String> {
    platform::schedule_reminders(&app, items, settings).await
}

#[command]
pub(crate) async fn open_notification_channel<R: Runtime>(
    app: AppHandle<R>,
    channel: String,
) -> Result<(), String> {
    platform::open_notification_channel(&app, channel).await
}

#[command]
pub(crate) async fn take_activation<R: Runtime>(app: AppHandle<R>) -> Result<Activation, String> {
    platform::take_activation(&app).await
}

#[command]
pub(crate) async fn set_system_bars<R: Runtime>(
    app: AppHandle<R>,
    light: bool,
    background: Option<String>,
) -> Result<(), String> {
    platform::set_system_bars(&app, light, background).await
}

#[command]
pub(crate) async fn set_back_handler_enabled<R: Runtime>(
    app: AppHandle<R>,
    enabled: bool,
) -> Result<(), String> {
    platform::set_back_handler_enabled(&app, enabled).await
}

#[command]
pub(crate) async fn publish_widget_snapshot<R: Runtime>(
    app: AppHandle<R>,
    json: String,
) -> Result<PublishWidgetSnapshotResult, String> {
    platform::publish_widget_snapshot(&app, json).await
}

#[command]
pub(crate) async fn take_widget_inbox<R: Runtime>(
    app: AppHandle<R>,
    vault: Option<String>,
) -> Result<WidgetInboxPayload, String> {
    platform::take_widget_inbox(&app, vault).await
}

#[command]
pub(crate) async fn ack_widget_inbox<R: Runtime>(
    app: AppHandle<R>,
    ids: Vec<String>,
) -> Result<AckWidgetInboxResult, String> {
    platform::ack_widget_inbox(&app, ids).await
}

#[command]
pub(crate) async fn widget_status<R: Runtime>(
    app: AppHandle<R>,
    vault: Option<String>,
) -> Result<WidgetStatusResult, String> {
    platform::widget_status(&app, vault).await
}

#[command]
pub(crate) async fn take_share_payload<R: Runtime>(
    app: AppHandle<R>,
) -> Result<SharePayloadResult, String> {
    platform::take_share_payload(&app).await
}

#[command]
pub(crate) async fn take_automation_uri<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AutomationUriResult, String> {
    platform::take_automation_uri(&app).await
}

#[command]
pub(crate) async fn refresh_shortcuts<R: Runtime>(
    app: AppHandle<R>,
    today_label: Option<String>,
    note_label: Option<String>,
    task_label: Option<String>,
    search_label: Option<String>,
    language: Option<String>,
) -> Result<RefreshShortcutsResult, String> {
    platform::refresh_shortcuts(
        &app,
        RefreshShortcutsArgs {
            today_label,
            note_label,
            task_label,
            search_label,
            language,
        },
    )
    .await
}

#[command]
pub(crate) async fn set_secure_window<R: Runtime>(
    app: AppHandle<R>,
    secure: bool,
    hide_recents: Option<bool>,
) -> Result<(), String> {
    platform::set_secure_window(
        &app,
        SecureWindowArgs {
            secure,
            hide_recents: hide_recents.unwrap_or(false),
        },
    )
    .await
}

#[command]
pub(crate) async fn is_device_secure<R: Runtime>(app: AppHandle<R>) -> Result<Granted, String> {
    platform::is_device_secure(&app).await
}

#[command]
pub(crate) async fn authenticate_biometric<R: Runtime>(
    app: AppHandle<R>,
    title: String,
    subtitle: Option<String>,
    cancel_label: Option<String>,
) -> Result<BiometricAuthResult, String> {
    platform::authenticate_biometric(
        &app,
        BiometricAuthArgs {
            title,
            subtitle,
            cancel_label,
        },
    )
    .await
}

#[command]
pub(crate) async fn copy_sensitive_clipboard<R: Runtime>(
    app: AppHandle<R>,
    text: String,
) -> Result<(), String> {
    platform::copy_sensitive_clipboard(&app, text).await
}

#[command]
pub(crate) async fn schedule_background_check<R: Runtime>(
    app: AppHandle<R>,
    enabled: bool,
    interval_minutes: Option<u32>,
) -> Result<BackgroundCheckStatusResult, String> {
    platform::schedule_background_check(
        &app,
        BackgroundCheckArgs {
            enabled,
            interval_minutes,
        },
    )
    .await
}

#[command]
pub(crate) async fn run_background_check_now<R: Runtime>(
    app: AppHandle<R>,
) -> Result<BackgroundCheckRunResult, String> {
    platform::run_background_check_now(&app).await
}

#[command]
pub(crate) async fn set_agent_service<R: Runtime>(
    app: AppHandle<R>,
    active: bool,
    title: Option<String>,
    body: Option<String>,
    stop: Option<String>,
    kind: Option<String>,
    count: Option<u32>,
) -> Result<AgentServiceResult, String> {
    platform::set_agent_service(
        &app,
        AgentServiceArgs {
            active,
            title,
            body,
            stop,
            kind,
            count,
        },
    )
    .await
}

#[command]
pub(crate) async fn pick_saf_tree<R: Runtime>(app: AppHandle<R>) -> Result<SafTreeResult, String> {
    platform::pick_saf_tree(&app).await
}

#[command]
pub(crate) async fn saf_list_tree<R: Runtime>(
    app: AppHandle<R>,
    tree_uri: String,
) -> Result<SafListTreeResult, String> {
    platform::saf_list_tree(&app, SafListTreeArgs { tree_uri }).await
}

#[command]
pub(crate) async fn saf_sync_folder<R: Runtime>(
    app: AppHandle<R>,
    tree_uri: String,
    local_dir: String,
    direction: Option<String>,
) -> Result<SafSyncFolderResult, String> {
    platform::saf_sync_folder(
        &app,
        SafSyncFolderArgs {
            tree_uri,
            local_dir,
            direction,
        },
    )
    .await
}

#[command]
pub(crate) async fn pick_ringtone<R: Runtime>(
    app: AppHandle<R>,
    kind: String,
    current_uri: Option<String>,
    reset: Option<bool>,
) -> Result<PickRingtoneResult, String> {
    platform::pick_ringtone(
        &app,
        PickRingtoneArgs {
            kind,
            current_uri,
            reset: reset.unwrap_or(false),
        },
    )
    .await
}

#[command]
pub(crate) async fn open_with_file<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    mime: Option<String>,
) -> Result<OpenWithFileResult, String> {
    platform::open_with_file(&app, OpenWithFileArgs { path, mime }).await
}

#[command]
pub(crate) async fn copy_image_clipboard<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    mime: Option<String>,
    label: Option<String>,
) -> Result<CopyImageClipboardResult, String> {
    platform::copy_image_clipboard(&app, CopyImageClipboardArgs { path, mime, label }).await
}

#[command]
pub(crate) async fn share_file<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    mime: Option<String>,
    title: Option<String>,
    chooser_title: Option<String>,
) -> Result<ShareFileResult, String> {
    platform::share_file(
        &app,
        ShareFileArgs {
            path,
            mime,
            title,
            chooser_title,
        },
    )
    .await
}

#[command]
pub(crate) async fn print_pdf<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    job_name: Option<String>,
) -> Result<PrintPdfResult, String> {
    platform::print_pdf(&app, PrintPdfArgs { path, job_name }).await
}

#[command]
pub(crate) async fn capture_camera_photo<R: Runtime>(
    app: AppHandle<R>,
    dest_dir: String,
) -> Result<CaptureCameraPhotoResult, String> {
    platform::capture_camera_photo(&app, CaptureCameraPhotoArgs { dest_dir }).await
}

#[command]
pub(crate) async fn encode_wav_to_m4a<R: Runtime>(
    app: AppHandle<R>,
    wav_path: String,
    m4a_path: String,
) -> Result<EncodeWavToM4aResult, String> {
    platform::encode_wav_to_m4a(&app, EncodeWavToM4aArgs { wav_path, m4a_path }).await
}

#[command]
pub(crate) async fn native_spell_check<R: Runtime>(
    app: AppHandle<R>,
    language: String,
    text: String,
) -> Result<NativeSpellCheckResult, String> {
    platform::native_spell_check(&app, NativeSpellCheckArgs { language, text }).await
}

#[command]
pub(crate) async fn is_play_build<R: Runtime>(app: AppHandle<R>) -> Result<Granted, String> {
    platform::is_play_build(&app).await
}

/// Desktop stand-in for the Kotlin `registerListener`, so `addPluginListener` resolves there
/// too. Nothing is ever emitted outside Android.
#[cfg(not(target_os = "android"))]
#[command]
pub(crate) fn register_listener(
    event: String,
    handler: tauri::ipc::Channel<serde_json::Value>,
) -> Result<(), String> {
    let _ = (event, handler);
    Ok(())
}

/// Desktop stand-in for the Kotlin `removeListener` (`PluginListener.unregister`).
#[cfg(not(target_os = "android"))]
#[command]
pub(crate) fn remove_listener(event: String, channel_id: u32) -> Result<(), String> {
    let _ = (event, channel_id);
    Ok(())
}
