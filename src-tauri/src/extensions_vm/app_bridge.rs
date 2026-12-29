//! Live `brulion.app` host bridge (state, commands, settings, UI actions, notifications, alarms).

use std::sync::Mutex;
use std::time::Duration;

use brulion_app_shell::protocol::{ShellEvent, ToastTone};
use brulion_app_shell::{NotificationKind, UiLanguage, note_display_title};
use brulion_extensions::{Variant, VariantMap, vtext};
#[cfg(target_os = "android")]
use brulion_reminders::native_id_for;
use serde_json::Value as JsonValue;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::app_settings::{
    DeviceSettingSource, SAFE_DEVICE_SETTINGS, find_safe_device_setting,
    read_safe_device_setting_value, validate_safe_device_setting_value,
};
use super::convert::{serde_json_to_variant, variant_to_serde_json};
use crate::backend::AppBackend;
use crate::extension_timers::{
    EXTENSION_NOTIFY_EVENT, EXTENSION_TIMERS_EVENT, EndedExtensionTimer, ExtNotificationEventDto,
    ExtTimersEventDto, TimerArmRequest,
};
use crate::ipc_server::{
    IpcRuntime, ParsedNavigate, app_dispatch_back, app_dispatch_backend_rpc, app_dispatch_navigate,
    app_dispatch_open, app_dispatch_run_command, app_dispatch_toast, collect_palette_commands,
    parse_navigate_params,
};
use crate::rpc::SHELL_EVENT;

// ---------------------------------------------------------------------------
// Live `brulion.app` host bridge (state, commands, settings, UI actions)
// ---------------------------------------------------------------------------

/// A UI-moving or deferred `brulion.app` action queued while an extension call runs and executed
/// once the call returns (`docs/EXTENSIONS.md` "The app").
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PendingAppAction {
    Navigate {
        parsed: Box<ParsedNavigate>,
        raw_params: JsonValue,
    },
    Open {
        page: String,
        line: Option<i64>,
        side: bool,
    },
    Back,
    Run {
        raw_id: String,
    },
    Toast {
        extension: String,
        text: String,
        tone: Option<String>,
        button: Option<(String, String)>,
    },
    ToggleBuiltin {
        id: String,
        enabled: bool,
    },
}

#[derive(Debug)]
pub(super) enum DeviceSettingOutcome {
    NotFound,
    Applied,
    Deferred(PendingAppAction),
}

pub(super) trait AppHostBridge: Send + Sync {
    fn app_state(&self, locale: &str) -> Result<VariantMap, String>;
    fn app_commands(&self) -> Result<Vec<VariantMap>, String>;
    fn app_device_settings(&self) -> Result<Vec<Variant>, String>;
    fn app_get_device_setting(&self, key: &str) -> Result<Option<Variant>, String>;
    fn app_set_device_setting(
        &self,
        key: &str,
        value: &Variant,
    ) -> Result<DeviceSettingOutcome, String>;
    fn apply_app_actions(&self, actions: Vec<PendingAppAction>) -> Result<(), String>;
    fn is_locked(&self) -> bool;
    fn extension_notifications_enabled(&self) -> bool;
    fn can_deliver_notifications(&self) -> bool;
    /// Delivers a `brulion.notify` notification. Returns `Ok(delivered_os)` when at least one
    /// real surface accepted it (OS notification or open app window), or `Err(reason)` matching
    /// `docs/EXTENSIONS.md` ("Notifications") when nothing could show it.
    fn deliver_extension_notification(
        &self,
        delivery: &ExtNotificationEventDto,
    ) -> Result<bool, String>;
    fn emit_timers_update(&self, event: &ExtTimersEventDto);
    /// Arms a platform alarm for an extension timer; returns `true` only for an exact OS alarm.
    fn arm_platform_timer(&self, req: &TimerArmRequest) -> bool;
    fn cancel_platform_timer(&self, notification_id: &str);
    fn deliver_timer_ended(&self, ended: &EndedExtensionTimer);
}

pub(super) struct TauriAppHostBridge<R: Runtime>(pub(super) AppHandle<R>);

impl<R: Runtime> AppHostBridge for TauriAppHostBridge<R> {
    fn app_state(&self, locale: &str) -> Result<VariantMap, String> {
        let app = &self.0;
        let (dark, language) = {
            let state = app.state::<Mutex<AppBackend>>();
            let backend = state.lock().unwrap_or_else(|e| e.into_inner());
            let snap = backend.settings_snapshot();
            let lang = match snap.language {
                UiLanguage::Pl => "pl",
                UiLanguage::En => "en",
                UiLanguage::De => "de",
            };
            (snap.dark, lang.to_owned())
        };
        let lang_final = if language.is_empty() {
            locale.to_owned()
        } else {
            language
        };

        let cached_ui = app
            .try_state::<IpcRuntime>()
            .map(|ipc| ipc.snapshot_ui_state())
            .unwrap_or_default();
        let live_window = app.try_state::<IpcRuntime>().and_then(|ipc| {
            ipc.request_ui_blocking(
                app,
                "uiState",
                serde_json::json!({}),
                Duration::from_millis(300),
            )
            .ok()
        });

        let route_val = live_window
            .as_ref()
            .and_then(|w| w.get("currentRoute"))
            .filter(|v| v.is_object());
        let view = route_val
            .and_then(|r| r.get("view"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| (!cached_ui.destination.is_empty()).then(|| cached_ui.destination.clone()))
            .unwrap_or_else(|| "journal".to_owned());

        let path = route_val
            .and_then(|r| r.get("path"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                (view == "page" && !cached_ui.page_id.is_empty()).then(|| cached_ui.page_id.clone())
            });

        let page_title = if view == "page" {
            if !cached_ui.page_title.is_empty()
                && path
                    .as_deref()
                    .is_none_or(|p| p == cached_ui.page_id || cached_ui.page_id.is_empty())
            {
                Some(cached_ui.page_title.clone())
            } else {
                path.as_deref().map(note_display_title)
            }
        } else {
            None
        };

        let date = route_val
            .and_then(|r| r.get("date"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| cached_ui.date.clone().filter(|s| !s.is_empty()));

        let tag = route_val
            .and_then(|r| r.get("tag"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| cached_ui.tag.clone().filter(|s| !s.is_empty()));

        let (mut width, mut height) = live_window
            .as_ref()
            .and_then(|w| w.get("window"))
            .map(|win| {
                (
                    win.get("width").and_then(JsonValue::as_i64).unwrap_or(0),
                    win.get("height").and_then(JsonValue::as_i64).unwrap_or(0),
                )
            })
            .unwrap_or((0, 0));
        if width <= 0 || height <= 0 {
            if let (Some(w), Some(h)) = (cached_ui.width, cached_ui.height)
                && w > 0
                && h > 0
            {
                width = w;
                height = h;
            } else if let Some(win) = app.get_webview_window(crate::tray::MAIN_WINDOW)
                && let Ok(size) = win.inner_size()
            {
                let scale = win.scale_factor().unwrap_or(1.0).max(0.5);
                width = (f64::from(size.width) / scale).round() as i64;
                height = (f64::from(size.height) / scale).round() as i64;
            }
        }

        let touch = live_window
            .as_ref()
            .and_then(|w| w.get("touchUi"))
            .and_then(JsonValue::as_bool)
            .or(cached_ui.touch)
            .unwrap_or(cfg!(any(target_os = "android", target_os = "ios")));
        let side_panel = cached_ui.side_panel.unwrap_or(false);
        let narrow = width > 0 && width < 900;

        let mut route = VariantMap::new();
        route.insert("view".into(), vtext(&view));
        if let Some(p) = &path {
            route.insert("path".into(), vtext(p));
        }
        if let Some(title) = &page_title {
            route.insert("page".into(), vtext(title));
        }
        if let Some(d) = &date {
            route.insert("date".into(), vtext(d));
        }
        if let Some(t) = &tag {
            route.insert("tag".into(), vtext(t));
        }
        if view == "extension" {
            if let Some(ext) = cached_ui.extension_id.as_deref().filter(|s| !s.is_empty()) {
                route.insert("extension".into(), vtext(ext));
            }
            if let Some(name) = cached_ui.view_id.as_deref().filter(|s| !s.is_empty()) {
                route.insert("name".into(), vtext(name));
            }
        }

        let mut out = VariantMap::new();
        out.insert("view".into(), vtext(&view));
        out.insert("route".into(), Variant::Map(route));
        if let Some(title) = page_title {
            out.insert("page".into(), vtext(title));
        }
        if let Some(p) = path {
            out.insert("path".into(), vtext(p));
        }
        if let Some(d) = date {
            out.insert("date".into(), vtext(d));
        }
        out.insert("sidePanel".into(), Variant::Bool(side_panel));
        out.insert("platform".into(), vtext(std::env::consts::OS));
        out.insert("touch".into(), Variant::Bool(touch));
        out.insert("narrow".into(), Variant::Bool(narrow));
        out.insert("dark".into(), Variant::Bool(dark));
        out.insert("width".into(), Variant::Int(width));
        out.insert("height".into(), Variant::Int(height));
        out.insert("language".into(), vtext(&lang_final));
        out.insert("version".into(), vtext(env!("CARGO_PKG_VERSION")));
        Ok(out)
    }

    fn app_commands(&self) -> Result<Vec<VariantMap>, String> {
        let raw = collect_palette_commands(&self.0)?;
        let mut out = Vec::with_capacity(raw.len());
        for entry in raw {
            let mut m = VariantMap::new();
            let s = |k: &str| {
                entry
                    .get(k)
                    .and_then(JsonValue::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            m.insert("id".into(), vtext(s("id")));
            m.insert("title".into(), vtext(s("title")));
            m.insert("subtitle".into(), vtext(s("subtitle")));
            m.insert("shortcut".into(), vtext(s("shortcut")));
            m.insert(
                "enabled".into(),
                Variant::Bool(
                    entry
                        .get("enabled")
                        .and_then(JsonValue::as_bool)
                        .unwrap_or(true),
                ),
            );
            out.push(m);
        }
        Ok(out)
    }

    fn app_device_settings(&self) -> Result<Vec<Variant>, String> {
        let settings_json =
            app_dispatch_backend_rpc(&self.0, "settings.get", serde_json::json!({}))?;
        let layout_json = app_dispatch_backend_rpc(&self.0, "layout.get", serde_json::json!({}))
            .unwrap_or_else(|_| serde_json::json!({}));
        let spell_json =
            app_dispatch_backend_rpc(&self.0, "spell.getConfig", serde_json::json!({}))
                .unwrap_or_else(|_| serde_json::json!({}));
        let ext_list_json =
            app_dispatch_backend_rpc(&self.0, "extensions.list", serde_json::json!({}))
                .unwrap_or_else(|_| serde_json::json!({}));

        let mut rows = Vec::with_capacity(SAFE_DEVICE_SETTINGS.len());
        for spec in SAFE_DEVICE_SETTINGS {
            let mut row = VariantMap::new();
            row.insert("key".into(), vtext(spec.key));
            row.insert("scope".into(), vtext("device"));
            row.insert("group".into(), vtext(spec.group));
            row.insert("kind".into(), vtext(spec.kind));
            row.insert("label".into(), vtext(spec.label));
            row.insert(
                "value".into(),
                read_safe_device_setting_value(
                    spec,
                    &settings_json,
                    &layout_json,
                    &spell_json,
                    &ext_list_json,
                ),
            );
            if !spec.options.is_empty() {
                row.insert(
                    "options".into(),
                    Variant::StringList(spec.options.iter().map(|s| (*s).to_owned()).collect()),
                );
            }
            if let Some(min) = spec.min {
                row.insert("min".into(), Variant::Int(min));
            }
            if let Some(max) = spec.max {
                row.insert("max".into(), Variant::Int(max));
            }
            rows.push(Variant::Map(row));
        }
        Ok(rows)
    }

    fn app_get_device_setting(&self, key: &str) -> Result<Option<Variant>, String> {
        let Some(spec) = find_safe_device_setting(key) else {
            return Ok(None);
        };
        let val = match spec.source {
            DeviceSettingSource::SettingsPatch(field) => {
                let settings_json =
                    app_dispatch_backend_rpc(&self.0, "settings.get", serde_json::json!({}))?;
                settings_json
                    .get(field)
                    .map(serde_json_to_variant)
                    .unwrap_or(Variant::Null)
            }
            DeviceSettingSource::Layout(field) => {
                let layout_json =
                    app_dispatch_backend_rpc(&self.0, "layout.get", serde_json::json!({}))?;
                layout_json
                    .get(field)
                    .map(serde_json_to_variant)
                    .unwrap_or(Variant::Bool(false))
            }
            DeviceSettingSource::SpellEnabled => {
                let spell_json =
                    app_dispatch_backend_rpc(&self.0, "spell.getConfig", serde_json::json!({}))?;
                spell_json
                    .get("enabled")
                    .map(serde_json_to_variant)
                    .unwrap_or(Variant::Bool(false))
            }
            DeviceSettingSource::BuiltinExtension(ext_id) => {
                let ext_list_json =
                    app_dispatch_backend_rpc(&self.0, "extensions.list", serde_json::json!({}))?;
                let enabled = ext_list_json
                    .get("extensions")
                    .and_then(JsonValue::as_array)
                    .and_then(|arr| arr.iter().find(|e| e["id"].as_str() == Some(ext_id)))
                    .and_then(|e| e["enabled"].as_bool())
                    .unwrap_or(true);
                Variant::Bool(enabled)
            }
        };
        Ok(Some(val))
    }

    fn app_set_device_setting(
        &self,
        key: &str,
        value: &Variant,
    ) -> Result<DeviceSettingOutcome, String> {
        let Some(spec) = find_safe_device_setting(key) else {
            return Ok(DeviceSettingOutcome::NotFound);
        };
        let validated = validate_safe_device_setting_value(spec, value)?;
        match spec.source {
            DeviceSettingSource::SettingsPatch(field) => {
                let mut patch = serde_json::Map::new();
                patch.insert(field.to_owned(), validated);
                let _ = app_dispatch_backend_rpc(
                    &self.0,
                    "settings.set",
                    serde_json::json!({ "patch": patch }),
                )?;
                Ok(DeviceSettingOutcome::Applied)
            }
            DeviceSettingSource::Layout(field) => {
                let mut patch = serde_json::Map::new();
                patch.insert(field.to_owned(), validated);
                let _ = app_dispatch_backend_rpc(&self.0, "layout.set", JsonValue::Object(patch))?;
                Ok(DeviceSettingOutcome::Applied)
            }
            DeviceSettingSource::SpellEnabled => {
                let _ = app_dispatch_backend_rpc(
                    &self.0,
                    "spell.setConfig",
                    serde_json::json!({ "enabled": validated }),
                )?;
                Ok(DeviceSettingOutcome::Applied)
            }
            DeviceSettingSource::BuiltinExtension(ext_id) => {
                let enabled = validated.as_bool().unwrap_or(true);
                Ok(DeviceSettingOutcome::Deferred(
                    PendingAppAction::ToggleBuiltin {
                        id: ext_id.to_owned(),
                        enabled,
                    },
                ))
            }
        }
    }

    fn apply_app_actions(&self, actions: Vec<PendingAppAction>) -> Result<(), String> {
        apply_pending_app_actions(&self.0, actions)
    }

    fn is_locked(&self) -> bool {
        self.0
            .try_state::<Mutex<AppBackend>>()
            .is_some_and(|s| s.lock().unwrap_or_else(|e| e.into_inner()).is_locked())
    }

    fn extension_notifications_enabled(&self) -> bool {
        self.0.try_state::<Mutex<AppBackend>>().is_none_or(|s| {
            s.lock()
                .unwrap_or_else(|e| e.into_inner())
                .settings_snapshot()
                .extension_notifications
        })
    }

    fn can_deliver_notifications(&self) -> bool {
        if cfg!(target_os = "android") {
            return true;
        }
        self.0
            .get_webview_window(crate::tray::MAIN_WINDOW)
            .is_some()
            || self
                .0
                .try_state::<crate::reminders::ReminderRuntime>()
                .is_some()
    }

    fn deliver_extension_notification(
        &self,
        delivery: &ExtNotificationEventDto,
    ) -> Result<bool, String> {
        if self.is_locked() {
            return Err("locked".to_owned());
        }
        if !self.extension_notifications_enabled() {
            return Err("turned off".to_owned());
        }
        let os_title = if delivery.title.trim().is_empty() {
            delivery.extension_title.clone()
        } else {
            format!("{} — {}", delivery.extension_title, delivery.title)
        };
        #[cfg(not(target_os = "android"))]
        let delivered_os = self
            .0
            .try_state::<crate::reminders::ReminderRuntime>()
            .is_some_and(|rt| {
                rt.show_extension_notification(
                    delivery.id.clone(),
                    os_title.clone(),
                    delivery.text.clone(),
                    delivery.page_path.clone(),
                )
            });
        #[cfg(target_os = "android")]
        let delivered_os = {
            let payload = tauri_plugin_brulion_android::AndroidExtensionNotification {
                id: native_id_for(&delivery.id),
                title: os_title.clone(),
                body: delivery.text.clone(),
                path: delivery.page_path.clone().unwrap_or_default(),
            };
            tauri::async_runtime::block_on(
                tauri_plugin_brulion_android::show_extension_notification(&self.0, payload),
            )
            .unwrap_or(false)
        };
        let has_window = self
            .0
            .get_webview_window(crate::tray::MAIN_WINDOW)
            .is_some();
        if !delivered_os && !has_window {
            return Err("not available here".to_owned());
        }
        if let Some(state) = self.0.try_state::<Mutex<AppBackend>>() {
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.record_runtime_notification(
                delivery.id.clone(),
                NotificationKind::System,
                os_title,
                delivery.text.clone(),
                delivery.page_path.clone(),
            );
        }
        let mut event_payload = delivery.clone();
        event_payload.delivered_os = delivered_os;
        if let Err(e) = self.0.emit(EXTENSION_NOTIFY_EVENT, &event_payload) {
            log::warn!("cannot emit {EXTENSION_NOTIFY_EVENT}: {e}");
            if !delivered_os {
                return Err("not available here".to_owned());
            }
        }
        Ok(delivered_os)
    }

    fn emit_timers_update(&self, event: &ExtTimersEventDto) {
        if let Err(e) = self.0.emit(EXTENSION_TIMERS_EVENT, event) {
            log::warn!("cannot emit {EXTENSION_TIMERS_EVENT}: {e}");
        }
    }

    fn arm_platform_timer(&self, req: &TimerArmRequest) -> bool {
        #[cfg(not(target_os = "android"))]
        {
            let _ = req;
            false
        }
        #[cfg(target_os = "android")]
        {
            let alarm = tauri_plugin_brulion_android::AndroidTimerAlarm {
                id: req.native_id,
                key: req.notification_id.clone(),
                title: req.title.clone(),
                body: req.body.clone(),
                at: req.end_ms,
                vault: req.vault_id.clone(),
                path: String::new(),
            };
            matches!(
                tauri::async_runtime::block_on(tauri_plugin_brulion_android::schedule_timer(
                    &self.0, alarm
                )),
                Ok(res) if res.scheduled == 1 && res.exact
            )
        }
    }

    fn cancel_platform_timer(&self, notification_id: &str) {
        #[cfg(not(target_os = "android"))]
        {
            let _ = notification_id;
        }
        #[cfg(target_os = "android")]
        {
            let _ = tauri::async_runtime::block_on(tauri_plugin_brulion_android::cancel_timer(
                &self.0,
                native_id_for(notification_id),
            ));
        }
    }

    fn deliver_timer_ended(&self, ended: &EndedExtensionTimer) {
        if ended.late {
            if !ended.native_armed {
                self.cancel_platform_timer(&ended.notification_id);
            }
            return;
        }
        if !ended.native_armed {
            self.cancel_platform_timer(&ended.notification_id);
            #[cfg(not(target_os = "android"))]
            if !self.is_locked()
                && self.extension_notifications_enabled()
                && let Some(rt) = self.0.try_state::<crate::reminders::ReminderRuntime>()
            {
                let _ = rt.show_extension_notification(
                    ended.notification_id.clone(),
                    ended.heading.clone(),
                    ended.body.clone(),
                    None,
                );
            }
        }
        if let Some(state) = self.0.try_state::<Mutex<AppBackend>>() {
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.record_runtime_notification(
                ended.notification_id.clone(),
                NotificationKind::Reminder,
                ended.heading.clone(),
                ended.body.clone(),
                None,
            );
        }
        let toast = ShellEvent::Toast {
            id: ended.id.clone(),
            message: ended.toast_message.clone(),
            tone: Some(ToastTone::Neutral),
            action_label: None,
            action_command_id: None,
        };
        if let Err(e) = self.0.emit(SHELL_EVENT, toast) {
            log::warn!("cannot emit timer end toast: {e}");
        }
    }
}

/// Executes queued `brulion.app` UI/deferred actions in order after a Luau/WASM call returns.
pub(crate) fn apply_pending_app_actions<R: Runtime>(
    app: &AppHandle<R>,
    actions: Vec<PendingAppAction>,
) -> Result<(), String> {
    for action in actions {
        match action {
            PendingAppAction::Navigate { parsed, raw_params } => {
                app_dispatch_navigate(app, *parsed, &raw_params)?;
            }
            PendingAppAction::Open { page, line, side } => {
                app_dispatch_open(app, &page, line, side)?;
            }
            PendingAppAction::Back => {
                app_dispatch_back(app)?;
            }
            PendingAppAction::Run { raw_id } => {
                app_dispatch_run_command(app, &raw_id)?;
            }
            PendingAppAction::Toast {
                extension,
                text,
                tone,
                button,
            } => {
                let btn_ref = button.as_ref().map(|(l, c)| (l.as_str(), c.as_str()));
                app_dispatch_toast(app, &extension, &text, tone.as_deref(), btn_ref)?;
            }
            PendingAppAction::ToggleBuiltin { id, enabled } => {
                let _ = app_dispatch_backend_rpc(
                    app,
                    "extensions.toggle",
                    serde_json::json!({ "id": id, "enabled": enabled }),
                )?;
            }
        }
    }
    Ok(())
}

pub(super) fn validate_app_navigate(
    args: &VariantMap,
) -> Result<(ParsedNavigate, JsonValue), String> {
    let route_variant = args
        .get("route")
        .ok_or_else(|| "navigate requires a view name or route table".to_owned())?;
    let route_json = variant_to_serde_json(route_variant);
    let params_json = serde_json::json!({ "route": route_json });
    let parsed = parse_navigate_params(&params_json).map_err(|(_, msg)| msg)?;
    match parsed.destination {
        "page" if parsed.page_id.as_deref().unwrap_or("").is_empty() => {
            return Err("navigate to \"page\" requires `page` or `path`".to_owned());
        }
        "extension" if parsed.extension_id.as_deref().unwrap_or("").is_empty() => {
            return Err("navigate to \"extension\" requires `extension`".to_owned());
        }
        "pdf" if parsed.file_path.as_deref().unwrap_or("").is_empty() => {
            return Err("navigate to \"pdf\" requires `filePath`".to_owned());
        }
        _ => {}
    }
    Ok((parsed, params_json))
}
