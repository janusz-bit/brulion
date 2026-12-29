//! Everything but Android: the commands exist so the frontend can call them unconditionally,
//! and answer with neutral values (nothing to grant, nothing scheduled natively).

use tauri::{plugin::PluginApi, AppHandle, Runtime};

use crate::models::{
    AckWidgetInboxResult, Activation, AgentServiceArgs, AgentServiceResult,
    AndroidExtensionNotification, AndroidReminder, AndroidReminderSettings, AndroidTimerAlarm,
    AutomationUriResult, BackgroundCheckArgs, BackgroundCheckRunResult,
    BackgroundCheckStatusResult, BiometricAuthArgs, BiometricAuthResult, CaptureCameraPhotoArgs,
    CaptureCameraPhotoResult, CopyImageClipboardArgs, CopyImageClipboardResult, EncodeWavToM4aArgs,
    EncodeWavToM4aResult, Granted, NativeSpellCheckArgs, NativeSpellCheckResult, OpenWithFileArgs,
    OpenWithFileResult, PickRingtoneArgs, PickRingtoneResult, PrintPdfArgs, PrintPdfResult,
    PublishWidgetSnapshotResult, RefreshShortcutsArgs, RefreshShortcutsResult, SafListTreeArgs,
    SafListTreeResult, SafSyncFolderArgs, SafSyncFolderResult, SafTreeResult, ScheduleResult,
    SecureWindowArgs, ShareFileArgs, ShareFileResult, SharePayloadResult,
    ShowExtensionNotificationResult, WidgetInboxPayload, WidgetStatusResult,
};

pub(crate) fn setup<R: Runtime, C: serde::de::DeserializeOwned>(
    _app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> Result<(), Box<dyn std::error::Error>> {
    Ok(())
}

const GRANTED: Granted = Granted { granted: true };
const NOT_GRANTED: Granted = Granted { granted: false };

pub(crate) async fn has_all_files_access<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<Granted, String> {
    Ok(GRANTED)
}

pub(crate) async fn request_all_files_access<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<(), String> {
    Ok(())
}

pub(crate) async fn notification_permission<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<Granted, String> {
    Ok(GRANTED)
}

pub(crate) async fn request_notification_permission<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<Granted, String> {
    Ok(GRANTED)
}

pub(crate) async fn can_schedule_exact<R: Runtime>(_app: &AppHandle<R>) -> Result<Granted, String> {
    Ok(GRANTED)
}

pub(crate) async fn request_exact_alarms<R: Runtime>(_app: &AppHandle<R>) -> Result<(), String> {
    Ok(())
}

pub(crate) async fn can_use_full_screen_intent<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<Granted, String> {
    Ok(GRANTED)
}

pub(crate) async fn request_full_screen_intent<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<(), String> {
    Ok(())
}

pub(crate) async fn is_ignoring_battery_optimizations<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<Granted, String> {
    Ok(GRANTED)
}

pub(crate) async fn open_battery_optimization_settings<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<(), String> {
    Ok(())
}

pub(crate) async fn schedule_reminders<R: Runtime>(
    _app: &AppHandle<R>,
    _items: Vec<AndroidReminder>,
    _settings: Option<AndroidReminderSettings>,
) -> Result<ScheduleResult, String> {
    Ok(ScheduleResult {
        scheduled: 0,
        exact: true,
    })
}

pub(crate) async fn schedule_timer<R: Runtime>(
    _app: &AppHandle<R>,
    _alarm: AndroidTimerAlarm,
) -> Result<ScheduleResult, String> {
    Ok(ScheduleResult {
        scheduled: 0,
        exact: false,
    })
}

pub(crate) async fn cancel_timer<R: Runtime>(_app: &AppHandle<R>, _id: i32) -> Result<(), String> {
    Ok(())
}

pub(crate) async fn show_extension_notification<R: Runtime>(
    _app: &AppHandle<R>,
    _notification: AndroidExtensionNotification,
) -> Result<ShowExtensionNotificationResult, String> {
    Ok(ShowExtensionNotificationResult { shown: false })
}

pub(crate) async fn take_activation<R: Runtime>(_app: &AppHandle<R>) -> Result<Activation, String> {
    Ok(Activation::default())
}

pub(crate) async fn open_notification_channel<R: Runtime>(
    _app: &AppHandle<R>,
    _channel: String,
) -> Result<(), String> {
    Ok(())
}

pub(crate) async fn set_system_bars<R: Runtime>(
    _app: &AppHandle<R>,
    _light: bool,
    _background: Option<String>,
) -> Result<(), String> {
    Ok(())
}

pub(crate) async fn set_back_handler_enabled<R: Runtime>(
    _app: &AppHandle<R>,
    _enabled: bool,
) -> Result<(), String> {
    Ok(())
}

pub(crate) async fn publish_widget_snapshot<R: Runtime>(
    _app: &AppHandle<R>,
    _json: String,
) -> Result<PublishWidgetSnapshotResult, String> {
    Ok(PublishWidgetSnapshotResult::default())
}

pub(crate) async fn take_widget_inbox<R: Runtime>(
    _app: &AppHandle<R>,
    _vault: Option<String>,
) -> Result<WidgetInboxPayload, String> {
    Ok(WidgetInboxPayload {
        actions_json: "[]".into(),
        done_items: Vec::new(),
        pending_count: 0,
    })
}

pub(crate) async fn ack_widget_inbox<R: Runtime>(
    _app: &AppHandle<R>,
    _ids: Vec<String>,
) -> Result<AckWidgetInboxResult, String> {
    Ok(AckWidgetInboxResult::default())
}

pub(crate) async fn widget_status<R: Runtime>(
    _app: &AppHandle<R>,
    _vault: Option<String>,
) -> Result<WidgetStatusResult, String> {
    Ok(WidgetStatusResult::default())
}

pub(crate) async fn take_share_payload<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<SharePayloadResult, String> {
    Ok(SharePayloadResult::default())
}

pub(crate) async fn take_automation_uri<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<AutomationUriResult, String> {
    Ok(AutomationUriResult::default())
}

pub(crate) async fn refresh_shortcuts<R: Runtime>(
    _app: &AppHandle<R>,
    _args: RefreshShortcutsArgs,
) -> Result<RefreshShortcutsResult, String> {
    Ok(RefreshShortcutsResult { count: 0 })
}

pub(crate) async fn set_secure_window<R: Runtime>(
    _app: &AppHandle<R>,
    _args: SecureWindowArgs,
) -> Result<(), String> {
    Ok(())
}

pub(crate) async fn is_device_secure<R: Runtime>(_app: &AppHandle<R>) -> Result<Granted, String> {
    Ok(NOT_GRANTED)
}

pub(crate) async fn authenticate_biometric<R: Runtime>(
    _app: &AppHandle<R>,
    _args: BiometricAuthArgs,
) -> Result<BiometricAuthResult, String> {
    Ok(BiometricAuthResult {
        ok: false,
        error: Some("Biometrics unavailable on desktop".into()),
        code: Some("unavailable".into()),
    })
}

pub(crate) async fn copy_sensitive_clipboard<R: Runtime>(
    _app: &AppHandle<R>,
    _text: String,
) -> Result<(), String> {
    Ok(())
}

pub(crate) async fn schedule_background_check<R: Runtime>(
    _app: &AppHandle<R>,
    _args: BackgroundCheckArgs,
) -> Result<BackgroundCheckStatusResult, String> {
    Ok(BackgroundCheckStatusResult::default())
}

pub(crate) async fn run_background_check_now<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<BackgroundCheckRunResult, String> {
    Ok(BackgroundCheckRunResult {
        ok: true,
        ran_at: String::new(),
        summary: "desktop".into(),
    })
}

pub(crate) async fn set_agent_service<R: Runtime>(
    _app: &AppHandle<R>,
    _args: AgentServiceArgs,
) -> Result<AgentServiceResult, String> {
    Ok(AgentServiceResult { running: false })
}

pub(crate) async fn pick_saf_tree<R: Runtime>(
    _app: &AppHandle<R>,
) -> Result<SafTreeResult, String> {
    Ok(SafTreeResult {
        uri: None,
        display_name: None,
        cancelled: true,
    })
}

pub(crate) async fn saf_list_tree<R: Runtime>(
    _app: &AppHandle<R>,
    _args: SafListTreeArgs,
) -> Result<SafListTreeResult, String> {
    Ok(SafListTreeResult {
        json: r#"{"documents":[]}"#.into(),
    })
}

pub(crate) async fn saf_sync_folder<R: Runtime>(
    _app: &AppHandle<R>,
    _args: SafSyncFolderArgs,
) -> Result<SafSyncFolderResult, String> {
    Ok(SafSyncFolderResult::default())
}

pub(crate) async fn pick_ringtone<R: Runtime>(
    _app: &AppHandle<R>,
    args: PickRingtoneArgs,
) -> Result<PickRingtoneResult, String> {
    Ok(PickRingtoneResult {
        mode: "default".into(),
        uri: String::new(),
        title: String::new(),
        cancelled: !args.reset,
    })
}

pub(crate) async fn open_with_file<R: Runtime>(
    _app: &AppHandle<R>,
    _args: OpenWithFileArgs,
) -> Result<OpenWithFileResult, String> {
    Ok(OpenWithFileResult {
        status: "failed".into(),
    })
}

pub(crate) async fn copy_image_clipboard<R: Runtime>(
    _app: &AppHandle<R>,
    _args: CopyImageClipboardArgs,
) -> Result<CopyImageClipboardResult, String> {
    Ok(CopyImageClipboardResult {
        ok: false,
        status: "failed".into(),
        error: Some("Android image clipboard unavailable on desktop".into()),
    })
}

pub(crate) async fn share_file<R: Runtime>(
    _app: &AppHandle<R>,
    _args: ShareFileArgs,
) -> Result<ShareFileResult, String> {
    Ok(ShareFileResult {
        status: "failed".into(),
    })
}

pub(crate) async fn print_pdf<R: Runtime>(
    _app: &AppHandle<R>,
    _args: PrintPdfArgs,
) -> Result<PrintPdfResult, String> {
    Ok(PrintPdfResult { started: false })
}

pub(crate) async fn capture_camera_photo<R: Runtime>(
    _app: &AppHandle<R>,
    _args: CaptureCameraPhotoArgs,
) -> Result<CaptureCameraPhotoResult, String> {
    Ok(CaptureCameraPhotoResult {
        path: None,
        cancelled: true,
    })
}

pub(crate) async fn encode_wav_to_m4a<R: Runtime>(
    _app: &AppHandle<R>,
    _args: EncodeWavToM4aArgs,
) -> Result<EncodeWavToM4aResult, String> {
    Ok(EncodeWavToM4aResult {
        ok: false,
        error: Some("Android audio encoder unavailable on desktop".into()),
    })
}

pub(crate) async fn native_spell_check<R: Runtime>(
    _app: &AppHandle<R>,
    _args: NativeSpellCheckArgs,
) -> Result<NativeSpellCheckResult, String> {
    Ok(NativeSpellCheckResult {
        suggestions_json: "[]".into(),
    })
}

pub(crate) async fn is_play_build<R: Runtime>(_app: &AppHandle<R>) -> Result<Granted, String> {
    Ok(NOT_GRANTED)
}
