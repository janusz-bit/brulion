//! Android: every command is forwarded to the Kotlin plugin
//! `io.github.januszbit.brulion.android.BrulionAndroidPlugin` (camelCase method names).

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{de::DeserializeOwned, Serialize};
use tauri::{
    plugin::{PluginApi, PluginHandle},
    AppHandle, Manager, Runtime,
};

use crate::models::{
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
    ShowExtensionNotificationResult, SystemBarsArgs, TakeWidgetInboxArgs, WidgetInboxPayload,
    WidgetStatusArgs, WidgetStatusResult,
};

const PLUGIN_IDENTIFIER: &str = "io.github.januszbit.brulion.android";
const PLUGIN_CLASS: &str = "BrulionAndroidPlugin";

struct BrulionAndroid<R: Runtime>(PluginHandle<R>);

pub(crate) fn setup<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> Result<(), Box<dyn std::error::Error>> {
    let handle = api.register_android_plugin(PLUGIN_IDENTIFIER, PLUGIN_CLASS)?;
    app.manage(BrulionAndroid(handle));
    Ok(())
}

async fn call<R: Runtime, T: DeserializeOwned, P: Serialize + Send>(
    app: &AppHandle<R>,
    command: &str,
    payload: P,
) -> Result<T, String> {
    let handle = app
        .try_state::<BrulionAndroid<R>>()
        .ok_or_else(|| "brulion-android: the plugin is not initialised".to_string())?
        .0
        .clone();
    handle
        .run_mobile_plugin_async(command, payload)
        .await
        .map_err(|e| format!("brulion-android: {command}: {e}"))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

pub(crate) async fn has_all_files_access<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Granted, String> {
    call(app, "hasAllFilesAccess", ()).await
}

pub(crate) async fn request_all_files_access<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    call(app, "requestAllFilesAccess", ()).await
}

pub(crate) async fn notification_permission<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Granted, String> {
    call(app, "notificationPermission", ()).await
}

pub(crate) async fn request_notification_permission<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Granted, String> {
    call(app, "requestNotificationPermission", ()).await
}

pub(crate) async fn can_schedule_exact<R: Runtime>(app: &AppHandle<R>) -> Result<Granted, String> {
    call(app, "canScheduleExact", ()).await
}

pub(crate) async fn request_exact_alarms<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    call(app, "requestExactAlarms", ()).await
}

pub(crate) async fn can_use_full_screen_intent<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Granted, String> {
    call(app, "canUseFullScreenIntent", ()).await
}

pub(crate) async fn request_full_screen_intent<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(), String> {
    call(app, "requestFullScreenIntent", ()).await
}

pub(crate) async fn is_ignoring_battery_optimizations<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Granted, String> {
    call(app, "isIgnoringBatteryOptimizations", ()).await
}

pub(crate) async fn open_battery_optimization_settings<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(), String> {
    call(app, "openBatteryOptimizationSettings", ()).await
}

pub(crate) async fn schedule_reminders<R: Runtime>(
    app: &AppHandle<R>,
    items: Vec<AndroidReminder>,
    settings: Option<AndroidReminderSettings>,
) -> Result<ScheduleResult, String> {
    let items = normalize_reminders(items, now_ms());
    call(app, "scheduleReminders", ScheduleArgs { items, settings }).await
}

pub(crate) async fn schedule_timer<R: Runtime>(
    app: &AppHandle<R>,
    alarm: AndroidTimerAlarm,
) -> Result<ScheduleResult, String> {
    call(app, "scheduleTimer", alarm).await
}

pub(crate) async fn cancel_timer<R: Runtime>(app: &AppHandle<R>, id: i32) -> Result<(), String> {
    call(app, "cancelTimer", CancelTimerArgs { id }).await
}

pub(crate) async fn show_extension_notification<R: Runtime>(
    app: &AppHandle<R>,
    notification: AndroidExtensionNotification,
) -> Result<ShowExtensionNotificationResult, String> {
    call(app, "showExtensionNotification", notification).await
}

pub(crate) async fn take_activation<R: Runtime>(app: &AppHandle<R>) -> Result<Activation, String> {
    call(app, "takeActivation", ()).await
}

pub(crate) async fn open_notification_channel<R: Runtime>(
    app: &AppHandle<R>,
    channel: String,
) -> Result<(), String> {
    let channel = normalize_channel_id(&channel).to_owned();
    call(
        app,
        "openNotificationChannel",
        NotificationChannelArgs { channel },
    )
    .await
}

pub(crate) async fn set_system_bars<R: Runtime>(
    app: &AppHandle<R>,
    light: bool,
    background: Option<String>,
) -> Result<(), String> {
    call(app, "setSystemBars", SystemBarsArgs { light, background }).await
}

pub(crate) async fn set_back_handler_enabled<R: Runtime>(
    app: &AppHandle<R>,
    enabled: bool,
) -> Result<(), String> {
    call(app, "setBackHandlerEnabled", BackHandlerArgs { enabled }).await
}

pub(crate) async fn publish_widget_snapshot<R: Runtime>(
    app: &AppHandle<R>,
    json: String,
) -> Result<PublishWidgetSnapshotResult, String> {
    call(
        app,
        "publishWidgetSnapshot",
        PublishWidgetSnapshotArgs { json },
    )
    .await
}

pub(crate) async fn take_widget_inbox<R: Runtime>(
    app: &AppHandle<R>,
    vault: Option<String>,
) -> Result<WidgetInboxPayload, String> {
    call(app, "takeWidgetInbox", TakeWidgetInboxArgs { vault }).await
}

pub(crate) async fn ack_widget_inbox<R: Runtime>(
    app: &AppHandle<R>,
    ids: Vec<String>,
) -> Result<AckWidgetInboxResult, String> {
    call(app, "ackWidgetInbox", AckWidgetInboxArgs { ids }).await
}

pub(crate) async fn widget_status<R: Runtime>(
    app: &AppHandle<R>,
    vault: Option<String>,
) -> Result<WidgetStatusResult, String> {
    call(app, "widgetStatus", WidgetStatusArgs { vault }).await
}

pub(crate) async fn take_share_payload<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<SharePayloadResult, String> {
    call(app, "takeSharePayload", ()).await
}

pub(crate) async fn take_automation_uri<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<AutomationUriResult, String> {
    call(app, "takeAutomationUri", ()).await
}

pub(crate) async fn refresh_shortcuts<R: Runtime>(
    app: &AppHandle<R>,
    args: RefreshShortcutsArgs,
) -> Result<RefreshShortcutsResult, String> {
    call(app, "refreshShortcuts", args).await
}

pub(crate) async fn set_secure_window<R: Runtime>(
    app: &AppHandle<R>,
    args: SecureWindowArgs,
) -> Result<(), String> {
    call(app, "setSecureWindow", args).await
}

pub(crate) async fn is_device_secure<R: Runtime>(app: &AppHandle<R>) -> Result<Granted, String> {
    call(app, "isDeviceSecure", ()).await
}

pub(crate) async fn authenticate_biometric<R: Runtime>(
    app: &AppHandle<R>,
    args: BiometricAuthArgs,
) -> Result<BiometricAuthResult, String> {
    call(app, "authenticateBiometric", args).await
}

pub(crate) async fn copy_sensitive_clipboard<R: Runtime>(
    app: &AppHandle<R>,
    text: String,
) -> Result<(), String> {
    call(
        app,
        "copySensitiveClipboard",
        SensitiveClipboardArgs { text },
    )
    .await
}

pub(crate) async fn schedule_background_check<R: Runtime>(
    app: &AppHandle<R>,
    args: BackgroundCheckArgs,
) -> Result<BackgroundCheckStatusResult, String> {
    call(app, "scheduleBackgroundCheck", args).await
}

pub(crate) async fn run_background_check_now<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<BackgroundCheckRunResult, String> {
    call(app, "runBackgroundCheckNow", ()).await
}

pub(crate) async fn set_agent_service<R: Runtime>(
    app: &AppHandle<R>,
    args: AgentServiceArgs,
) -> Result<AgentServiceResult, String> {
    call(app, "setAgentService", args).await
}

pub(crate) async fn pick_saf_tree<R: Runtime>(app: &AppHandle<R>) -> Result<SafTreeResult, String> {
    call(app, "pickSafTree", ()).await
}

pub(crate) async fn saf_list_tree<R: Runtime>(
    app: &AppHandle<R>,
    args: SafListTreeArgs,
) -> Result<SafListTreeResult, String> {
    call(app, "safListTree", args).await
}

pub(crate) async fn saf_sync_folder<R: Runtime>(
    app: &AppHandle<R>,
    args: SafSyncFolderArgs,
) -> Result<SafSyncFolderResult, String> {
    call(app, "safSyncFolder", args).await
}

pub(crate) async fn pick_ringtone<R: Runtime>(
    app: &AppHandle<R>,
    mut args: PickRingtoneArgs,
) -> Result<PickRingtoneResult, String> {
    args.kind = normalize_sound_kind(&args.kind).to_owned();
    call(app, "pickRingtone", args).await
}

pub(crate) async fn open_with_file<R: Runtime>(
    app: &AppHandle<R>,
    args: OpenWithFileArgs,
) -> Result<OpenWithFileResult, String> {
    call(app, "openWithFile", args).await
}

pub(crate) async fn copy_image_clipboard<R: Runtime>(
    app: &AppHandle<R>,
    args: CopyImageClipboardArgs,
) -> Result<CopyImageClipboardResult, String> {
    call(app, "copyImageClipboard", args).await
}

pub(crate) async fn share_file<R: Runtime>(
    app: &AppHandle<R>,
    args: ShareFileArgs,
) -> Result<ShareFileResult, String> {
    call(app, "shareFile", args).await
}

pub(crate) async fn print_pdf<R: Runtime>(
    app: &AppHandle<R>,
    args: PrintPdfArgs,
) -> Result<PrintPdfResult, String> {
    call(app, "printPdf", args).await
}

pub(crate) async fn capture_camera_photo<R: Runtime>(
    app: &AppHandle<R>,
    args: CaptureCameraPhotoArgs,
) -> Result<CaptureCameraPhotoResult, String> {
    call(app, "captureCameraPhoto", args).await
}

pub(crate) async fn encode_wav_to_m4a<R: Runtime>(
    app: &AppHandle<R>,
    args: EncodeWavToM4aArgs,
) -> Result<EncodeWavToM4aResult, String> {
    call(app, "encodeWavToM4a", args).await
}

pub(crate) async fn native_spell_check<R: Runtime>(
    app: &AppHandle<R>,
    args: NativeSpellCheckArgs,
) -> Result<NativeSpellCheckResult, String> {
    call(app, "nativeSpellCheck", args).await
}

pub(crate) async fn is_play_build<R: Runtime>(app: &AppHandle<R>) -> Result<Granted, String> {
    call(app, "isPlayBuild", ()).await
}
