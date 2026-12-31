//! App settings snapshot/mutation, appearance/theme overrides, extension overlays, layout, media, and widgets RPC handlers.

use std::collections::HashSet;
use std::sync::Arc;

use brulion_extensions::appapi::ThemeLayer;
use serde_json::Value as JsonValue;

use crate::editor_extras::{list_theme_pages, load_theme_page_layer};
use crate::ext_registry::filter_layout_for_extensions;
use crate::methods::rpc_method;
use crate::protocol::{
    AppSettingsSnapshot, AppearanceParams, ExtensionAppOverlayDto, MAX_ALARM_RING_MINUTES,
    MAX_SIDEBAR_WIDTH, MAX_SNOOZE_MINUTES, MIN_ALARM_RING_MINUTES, MIN_SIDEBAR_WIDTH,
    MIN_SNOOZE_MINUTES, MediaModelActionParams, RpcError, SettingsSetParams, ShellEvent,
    ThemeGetCssVariablesParams, ThemeMode, ThemeResponse, ThemesApplyParams, ThemesApplyResult,
    UiDensity, UiLanguage, UiLayoutPatch, VaultChangeReason, VaultConfigPatch,
    WidgetsApplyInboxParams, WidgetsSnapshotParams, normalize_background_check_minutes,
};
use crate::settings_parity_m7::{
    get_ui_layout, get_vault_config, media_model_action, media_models_status,
    normalize_background_lock_minutes, normalize_editor_font_size, normalize_editor_line_spacing,
    normalize_editor_width, normalize_encryption_key_timeout_minutes, normalize_interface_scale,
    normalize_ocr_formats, reset_ui_layout, sanitize_font_name, set_ui_layout, set_vault_config,
};
use crate::theme::{
    build_theme_response, compute_css_variables_full, normalize_dark_surface,
    normalize_light_surface, theme_changed_event,
};
use crate::widgets_bridge::{
    apply_widget_inbox, build_widget_snapshot, normalize_android_bg_minutes,
    normalize_android_share_mode,
};

use super::*;

/// The language's tag, as plugins and `brulion-tr`'s catalog take it: `pl`, `en` or `de`.
pub(super) fn ui_language_tag(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "pl",
        UiLanguage::En => "en",
        UiLanguage::De => "de",
    }
}

impl AppShell {
    /// Push or clear an external host extension overlay (for example declarative `brulion.app.*`
    /// contributions collected by the desktop Luau VM thread) and emit reactive events.
    pub fn set_host_extension_overlay(&mut self, overlay: Option<ExtensionAppOverlayDto>) {
        let rev = self.ext_runtime.set_host_overlay(overlay);
        self.emit(ShellEvent::ExtensionsChanged { revision: rev });
        self.emit_theme_changed();
    }

    /// [`Self::set_host_extension_overlay`] for a host that tells its overlay again and again: the
    /// same one as before changes nothing and emits nothing, so a window that asks the host on
    /// every `extensions.changed` does not go round in circles.
    pub fn update_host_extension_overlay(&mut self, overlay: Option<ExtensionAppOverlayDto>) {
        if !self.ext_runtime.has_host_overlay(overlay.as_ref()) {
            self.set_host_extension_overlay(overlay);
        }
    }

    pub(super) fn current_extension_overlay(&mut self, dark: bool) -> ExtensionAppOverlayDto {
        if self.security.is_locked() {
            return ExtensionAppOverlayDto::default();
        }
        let fs = Arc::clone(&self.fs);
        let root_owned = self.open.as_ref().map(|o| o.vault.root_path().to_string());
        let lang = self.settings.language;
        match self.open.as_mut() {
            Some(open) => self.ext_runtime.collect_overlay(
                fs.as_ref(),
                root_owned.as_deref(),
                Some(&mut open.vault),
                Some(&open.index),
                &self.extension_enabled,
                lang,
                dark,
            ),
            None => self.ext_runtime.collect_overlay(
                fs.as_ref(),
                None,
                None,
                None,
                &self.extension_enabled,
                lang,
                dark,
            ),
        }
    }

    pub(super) fn effective_theme_response(
        &mut self,
        query: Option<&ThemeGetCssVariablesParams>,
    ) -> ThemeResponse {
        let mut resp =
            build_theme_response(&self.settings, query, self.active_theme_layer.as_ref());
        let overlay = self.current_extension_overlay(resp.dark);
        for (k, v) in overlay.theme_vars {
            resp.css_vars.insert(k, v);
        }
        resp
    }

    pub(super) fn emit_theme_changed(&mut self) {
        let mut event = theme_changed_event(&self.settings, self.active_theme_layer.as_ref());
        let overlay = self.current_extension_overlay(self.settings.dark);
        if let ShellEvent::ThemeChanged {
            ref mut css_vars, ..
        } = event
        {
            for (k, v) in overlay.theme_vars {
                css_vars.insert(k, v);
            }
        }
        self.emit(event);
    }

    /// Current persisted application settings snapshot (for host schedulers and native adapters).
    pub fn settings_snapshot(&self) -> AppSettingsSnapshot {
        self.settings.clone()
    }

    /// Brings the settings a host saved back at the start (the desktop's and Android's
    /// `shell-state.json`, a browser snapshot), with the values checked as `settings.set` checks
    /// them and without its events. Also while the app is locked, unlike `settings.set`: these are
    /// the device's own, and without them the lock screen has another language and look, and the
    /// first setting changed after the unlock is saved with the defaults of all the others.
    ///
    /// # Errors
    /// The snapshot does not read as a patch of `settings.set`; nothing is changed then.
    pub fn restore_settings_snapshot(
        &mut self,
        settings: AppSettingsSnapshot,
    ) -> Result<(), RpcError> {
        let patch = serde_json::json!({ "patch": settings });
        let params = parse_params::<rpc_method::SettingsSet>("settings.set", patch)?;
        let before = self.events.len();
        self.settings_set(params);
        self.events.truncate(before);
        self.relocalize_tabs();
        Ok(())
    }

    /// Whether device-local rich link preview auto-loading is enabled.
    pub fn auto_load_link_previews(&self) -> bool {
        self.settings.auto_load_link_previews
    }

    /// Whether device-local automatic offline archiving of pasted/shared links is enabled.
    pub fn auto_save_links_offline(&self) -> bool {
        self.settings.auto_save_links_offline
    }

    /// Active live/page theme override layer, if any.
    pub fn active_theme_layer(&self) -> Option<&ThemeLayer> {
        self.active_theme_layer.as_ref()
    }

    /// Replaces the live theme token override layer and emits [`ShellEvent::ThemeChanged`].
    pub fn set_live_theme_layer(&mut self, layer: Option<ThemeLayer>) -> ThemeResponse {
        self.active_theme_layer = layer;
        if self.active_theme_layer.is_none() {
            self.active_theme_path = None;
        }
        self.bump_state_revision();
        self.emit_theme_changed();
        self.effective_theme_response(None)
    }

    pub(super) fn set_appearance(
        &mut self,
        params: &AppearanceParams,
    ) -> crate::protocol::ThemeResponse {
        if let Some(mode) = params.theme_mode {
            self.settings.theme_mode = mode;
            match mode {
                ThemeMode::Light => self.settings.dark = false,
                ThemeMode::Dark => self.settings.dark = true,
                ThemeMode::System => {
                    if let Some(dark) = params.dark {
                        self.settings.dark = dark;
                    }
                }
            }
        } else if let Some(dark) = params.dark {
            self.settings.dark = dark;
            self.settings.theme_mode = if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
        }
        if let Some(light_surface) = params.light_surface.as_deref() {
            self.settings.light_surface = normalize_light_surface(light_surface);
            if !self.settings.dark {
                self.settings.new_look = self.settings.light_surface == "papier2";
            }
        }
        if let Some(dark_surface) = params.dark_surface.as_deref() {
            self.settings.dark_surface = normalize_dark_surface(dark_surface);
            if self.settings.dark {
                self.settings.new_look = self.settings.dark_surface == "nocny2";
            }
        }
        if let Some(new_look) = params.new_look {
            self.settings.new_look = new_look;
            if params.light_surface.is_none() && params.dark_surface.is_none() {
                if new_look {
                    self.settings.light_surface = "papier2".to_string();
                    self.settings.dark_surface = "nocny2".to_string();
                } else {
                    if self.settings.light_surface == "papier2" {
                        self.settings.light_surface = "paper".to_string();
                    }
                    if self.settings.dark_surface == "nocny2" {
                        self.settings.dark_surface = "graphite".to_string();
                    }
                }
            }
        }
        if let Some(accent) = params.accent {
            self.settings.accent = accent;
        }
        if let Some(custom_accent) = params.custom_accent.as_deref() {
            let norm = brulion_app_ui::palette::normalize_color(custom_accent);
            self.settings.custom_accent = norm;
        }
        if let Some(outline_style) = params.outline_style {
            self.settings.outline_style = outline_style;
        }
        if let Some(reduce_motion) = params.reduce_motion {
            self.settings.reduce_motion = reduce_motion;
        }
        if let Some(scale) = params.interface_scale {
            self.settings.interface_scale = normalize_interface_scale(scale);
        }
        if let Some(density) = params.density {
            self.settings.density = density;
        }
        if let Some(font) = params.ui_font.as_deref() {
            self.settings.ui_font = sanitize_font_name(font);
        }
        if let Some(font) = params.reading_font.as_deref() {
            self.settings.reading_font = sanitize_font_name(font);
        }
        if let Some(font) = params.mono_font.as_deref() {
            self.settings.mono_font = sanitize_font_name(font);
        }
        self.bump_state_revision();
        self.emit_theme_changed();
        self.effective_theme_response(None)
    }

    pub(super) fn reset_look(&mut self) -> crate::protocol::ThemeResponse {
        let defaults = AppSettingsSnapshot::default();
        self.settings.dark = defaults.dark;
        self.settings.theme_mode = defaults.theme_mode;
        self.settings.new_look = defaults.new_look;
        self.settings.accent = defaults.accent;
        self.settings.custom_accent = defaults.custom_accent;
        self.settings.light_surface = defaults.light_surface;
        self.settings.dark_surface = defaults.dark_surface;
        self.settings.outline_style = defaults.outline_style;
        self.settings.reduce_motion = defaults.reduce_motion;
        self.settings.interface_scale = defaults.interface_scale;
        self.settings.density = UiDensity::Comfortable;
        self.settings.ui_font = defaults.ui_font;
        self.settings.reading_font = defaults.reading_font;
        self.settings.mono_font = defaults.mono_font;
        self.active_theme_path = None;
        self.active_theme_layer = None;
        self.bump_state_revision();
        self.emit_theme_changed();
        self.effective_theme_response(None)
    }

    pub(super) fn themes_apply(
        &mut self,
        params: &ThemesApplyParams,
    ) -> Result<ThemesApplyResult, RpcError> {
        let requested = params
            .theme_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let applied_tokens = if let Some(raw_path) = requested {
            let (norm, layer, count) = {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                load_theme_page_layer(&mut open.vault, raw_path)?
            };
            self.active_theme_path = Some(norm);
            self.active_theme_layer = Some(layer);
            count
        } else {
            self.active_theme_path = None;
            self.active_theme_layer = None;
            0
        };

        let mut css_variables = compute_css_variables_full(
            self.settings.dark,
            self.settings.new_look,
            &self.settings.light_surface,
            &self.settings.dark_surface,
            self.settings.accent,
            &self.settings.custom_accent,
            self.active_theme_layer.as_ref(),
        );
        let overlay = self.current_extension_overlay(self.settings.dark);
        for (k, v) in overlay.theme_vars {
            css_variables.insert(k, v);
        }
        self.bump_state_revision();
        self.emit_theme_changed();

        Ok(ThemesApplyResult {
            active_theme_path: self.active_theme_path.clone(),
            applied_tokens,
            css_variables,
        })
    }

    pub(super) fn settings_set(&mut self, params: SettingsSetParams) -> AppSettingsSnapshot {
        let prev_language = self.settings.language;
        let prev_dark = self.settings.dark;
        let prev_new_look = self.settings.new_look;
        let prev_accent = self.settings.accent;
        let prev_custom_accent = self.settings.custom_accent.clone();
        let prev_light_surface = self.settings.light_surface.clone();
        let prev_dark_surface = self.settings.dark_surface.clone();
        let prev_outline = self.settings.outline_style;
        let prev_reduce = self.settings.reduce_motion;
        let prev_scale = self.settings.interface_scale;
        let prev_density = self.settings.density;
        let prev_ui_font = self.settings.ui_font.clone();
        let prev_reading_font = self.settings.reading_font.clone();
        let prev_mono_font = self.settings.mono_font.clone();

        let patch = params.patch;
        if let Some(language) = patch.language {
            self.settings.language = language;
            self.sync_translator();
            self.spell.sync_ui_language(language);
            if language != prev_language {
                self.relocalize_tabs();
            }
        }
        if let Some(mode) = patch.theme_mode {
            self.settings.theme_mode = mode;
            match mode {
                ThemeMode::Light => self.settings.dark = false,
                ThemeMode::Dark => self.settings.dark = true,
                ThemeMode::System => {
                    if let Some(dark) = patch.dark {
                        self.settings.dark = dark;
                    }
                }
            }
        } else if let Some(dark) = patch.dark {
            self.settings.dark = dark;
            self.settings.theme_mode = if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
        }
        if let Some(light_surface) = patch.light_surface.as_deref() {
            self.settings.light_surface = normalize_light_surface(light_surface);
            if !self.settings.dark && patch.new_look.is_none() {
                self.settings.new_look = self.settings.light_surface == "papier2";
            }
        }
        if let Some(dark_surface) = patch.dark_surface.as_deref() {
            self.settings.dark_surface = normalize_dark_surface(dark_surface);
            if self.settings.dark && patch.new_look.is_none() {
                self.settings.new_look = self.settings.dark_surface == "nocny2";
            }
        }
        if let Some(new_look) = patch.new_look {
            self.settings.new_look = new_look;
        }
        if let Some(accent) = patch.accent {
            self.settings.accent = accent;
        }
        if let Some(custom_accent) = patch.custom_accent.as_deref() {
            self.settings.custom_accent = brulion_app_ui::palette::normalize_color(custom_accent);
        }
        if let Some(outline_style) = patch.outline_style {
            self.settings.outline_style = outline_style;
        }
        if let Some(reduce_motion) = patch.reduce_motion {
            self.settings.reduce_motion = reduce_motion;
        }
        if let Some(scale) = patch.interface_scale {
            self.settings.interface_scale = normalize_interface_scale(scale);
        }
        if let Some(width) = patch.sidebar_width {
            self.settings.sidebar_width = width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
        }
        if let Some(show_all) = patch.show_all_file_types {
            self.settings.show_all_file_types = show_all;
        }
        if let Some(density) = patch.density {
            self.settings.density = density;
        }
        if let Some(font) = patch.ui_font.as_deref() {
            self.settings.ui_font = sanitize_font_name(font);
        }
        if let Some(font) = patch.reading_font.as_deref() {
            self.settings.reading_font = sanitize_font_name(font);
        }
        if let Some(font) = patch.mono_font.as_deref() {
            self.settings.mono_font = sanitize_font_name(font);
        }
        if let Some(default_note_mode) = patch.default_note_mode {
            self.settings.default_note_mode = default_note_mode;
        }
        if let Some(reminders_enabled) = patch.reminders_enabled {
            self.settings.reminders_enabled = reminders_enabled;
        }
        if let Some(snooze_minutes) = patch.snooze_minutes {
            self.settings.snooze_minutes =
                snooze_minutes.clamp(MIN_SNOOZE_MINUTES, MAX_SNOOZE_MINUTES);
        }
        if let Some(alarm_ring_minutes) = patch.alarm_ring_minutes {
            self.settings.alarm_ring_minutes =
                alarm_ring_minutes.clamp(MIN_ALARM_RING_MINUTES, MAX_ALARM_RING_MINUTES);
        }
        if let Some(notify_missed) = patch.notify_missed {
            self.settings.notify_missed = notify_missed;
        }
        if let Some(background_check_minutes) = patch.background_check_minutes {
            self.settings.background_check_minutes =
                normalize_background_check_minutes(background_check_minutes);
        }
        if let Some(reminder_sound) = patch.reminder_sound {
            self.settings.reminder_sound = reminder_sound.normalized();
        }
        if let Some(alarm_sound) = patch.alarm_sound {
            self.settings.alarm_sound = alarm_sound.normalized();
        }
        // Milestone 7: Editor settings
        if let Some(v) = patch.editor_source_mode {
            self.settings.editor_source_mode = v;
        }
        if let Some(font) = patch.editor_font.as_deref() {
            self.settings.editor_font = sanitize_font_name(font);
        }
        if let Some(size) = patch.editor_font_size {
            self.settings.editor_font_size = normalize_editor_font_size(size);
        }
        if let Some(spacing) = patch.editor_line_spacing {
            self.settings.editor_line_spacing = normalize_editor_line_spacing(spacing);
        }
        if let Some(width) = patch.editor_width.as_deref() {
            self.settings.editor_width = normalize_editor_width(width);
        }
        if let Some(v) = patch.task_status_history {
            self.settings.task_status_history = v;
        }
        if let Some(v) = patch.word_count_shown {
            self.settings.word_count_shown = v;
        }
        if let Some(v) = patch.typewriter_scrolling {
            self.settings.typewriter_scrolling = v;
        }
        if let Some(v) = patch.picture_frames {
            self.settings.picture_frames = v;
        }
        if let Some(v) = patch.light_picture_backing {
            self.settings.light_picture_backing = v;
        }
        if let Some(v) = patch.code_line_numbers {
            self.settings.code_line_numbers = v;
        }
        if let Some(v) = patch.web_pictures_shown {
            self.settings.web_pictures_shown = v;
        }
        if let Some(v) = patch.auto_load_x_embeds {
            self.settings.auto_load_x_embeds = v;
        }
        if let Some(v) = patch.auto_load_youtube_embeds {
            self.settings.auto_load_youtube_embeds = v;
        }
        if let Some(v) = patch.auto_load_media_embeds {
            self.settings.auto_load_media_embeds = v;
        }
        if let Some(v) = patch.auto_load_social_embeds {
            self.settings.auto_load_social_embeds = v;
        }
        if let Some(v) = patch.auto_load_link_previews {
            self.settings.auto_load_link_previews = v;
        }
        if let Some(v) = patch.auto_save_links_offline {
            self.settings.auto_save_links_offline = v;
        }
        if let Some(v) = patch.properties_expanded {
            self.settings.properties_expanded = v;
        }
        if let Some(v) = patch.vim_mode {
            self.settings.vim_mode = v;
        }
        // Milestone 7: Media OCR / Semantic / Whisper
        if let Some(v) = patch.ocr_enabled {
            self.settings.ocr_enabled = v;
        }
        if let Some(formats) = patch.ocr_formats.as_deref() {
            self.settings.ocr_formats = normalize_ocr_formats(formats);
        }
        if let Some(langs) = patch.ocr_languages.as_deref() {
            self.settings.ocr_languages = langs.trim().to_string();
        }
        if let Some(model) = patch.semantic_model.as_deref() {
            self.settings.semantic_model = model.trim().to_string();
        }
        if let Some(v) = patch.semantic_auto_index {
            self.settings.semantic_auto_index = v;
        }
        if let Some(model) = patch.whisper_model.as_deref() {
            self.settings.whisper_model = model.trim().to_string();
        }
        if let Some(lang) = patch.whisper_language.as_deref() {
            self.settings.whisper_language = lang.trim().to_string();
        }
        if let Some(v) = patch.whisper_auto_transcribe {
            self.settings.whisper_auto_transcribe = v;
        }
        if let Some(v) = patch.whisper_live_dictation {
            self.settings.whisper_live_dictation = v;
        }
        // Milestone 7: Extensions notifications
        if let Some(v) = patch.extension_notifications {
            self.settings.extension_notifications = v;
        }
        // Milestone 7: App Lock & Privacy
        if let Some(v) = patch.biometric_unlock {
            self.settings.biometric_unlock = v;
        }
        if let Some(sec) = patch.screen_security {
            self.settings.screen_security = sec;
        }
        if let Some(bg_mins) = patch.background_lock_minutes {
            let norm = normalize_background_lock_minutes(bg_mins);
            self.settings.background_lock_minutes = norm;
            self.security.set_background_lock_minutes(norm);
        }
        if let Some(key_mins) = patch.encryption_key_timeout_minutes {
            let norm = normalize_encryption_key_timeout_minutes(key_mins);
            self.settings.encryption_key_timeout_minutes = norm;
            let now = self.moment();
            if self.security.set_secrets_timeout_minutes(norm, now) {
                self.encrypted_notes_time_over();
            }
        }
        if let Some(mode) = &patch.android_share_target_mode {
            self.settings.android_share_target_mode = normalize_android_share_mode(mode);
        }
        if let Some(immediate) = patch.android_share_immediate {
            self.settings.android_share_immediate = immediate;
        }
        if let Some(enabled) = patch.android_background_check_enabled {
            self.settings.android_background_check_enabled = enabled;
        }
        if let Some(mins) = patch.android_background_check_minutes {
            self.settings.android_background_check_minutes = normalize_android_bg_minutes(mins);
        }
        if let Some(enabled) = patch.android_agent_service_enabled {
            self.settings.android_agent_service_enabled = enabled;
        }
        if let Some(enabled) = patch.android_native_spellcheck {
            self.settings.android_native_spellcheck = enabled;
        }
        if let Some(uri) = &patch.android_reminder_ringtone_uri {
            self.settings.android_reminder_ringtone_uri = uri.trim().to_owned();
        }
        if let Some(title) = &patch.android_reminder_ringtone_title {
            self.settings.android_reminder_ringtone_title = title.trim().to_owned();
        }
        if let Some(uri) = &patch.android_alarm_ringtone_uri {
            self.settings.android_alarm_ringtone_uri = uri.trim().to_owned();
        }
        if let Some(title) = &patch.android_alarm_ringtone_title {
            self.settings.android_alarm_ringtone_title = title.trim().to_owned();
        }
        if let Some(uri) = &patch.android_saf_tree_uri {
            self.settings.android_saf_tree_uri = uri.trim().to_owned();
        }
        if let Some(name) = &patch.android_saf_folder_name {
            self.settings.android_saf_folder_name = name.trim().to_owned();
        }

        if self.settings.dark != prev_dark
            || self.settings.new_look != prev_new_look
            || self.settings.accent != prev_accent
            || self.settings.custom_accent != prev_custom_accent
            || self.settings.light_surface != prev_light_surface
            || self.settings.dark_surface != prev_dark_surface
            || self.settings.outline_style != prev_outline
            || self.settings.reduce_motion != prev_reduce
            || self.settings.interface_scale != prev_scale
            || self.settings.density != prev_density
            || self.settings.ui_font != prev_ui_font
            || self.settings.reading_font != prev_reading_font
            || self.settings.mono_font != prev_mono_font
        {
            self.emit_theme_changed();
        }

        self.bump_state_revision();
        self.emit(ShellEvent::SettingsChanged {
            settings: Box::new(self.settings.clone()),
        });

        self.settings.clone()
    }

    pub(super) fn dispatch_settings_theme(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "theme.getCssVariables" => {
                let p: ThemeGetCssVariablesParams =
                    parse_optional_params::<rpc_method::ThemeGetCssVariables>(method, params)?;
                reply::<rpc_method::ThemeGetCssVariables>(
                    method,
                    self.effective_theme_response(Some(&p)),
                )
            }
            "theme.setAppearance" => {
                let p: AppearanceParams =
                    parse_optional_params::<rpc_method::ThemeSetAppearance>(method, params)?;
                reply::<rpc_method::ThemeSetAppearance>(method, self.set_appearance(&p))
            }
            "theme.resetLook" => reply::<rpc_method::ThemeResetLook>(method, self.reset_look()),
            "settings.get" => reply::<rpc_method::SettingsGet>(method, self.settings.clone()),
            "settings.set" => {
                let p: SettingsSetParams = parse_params::<rpc_method::SettingsSet>(method, params)?;
                reply::<rpc_method::SettingsSet>(method, self.settings_set(p))
            }
            "themes.list" => {
                let dark = self.settings.dark;
                let tz = self.time_zone.clone();
                let active_path = self.active_theme_path.clone();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::ThemesList>(
                    method,
                    list_theme_pages(
                        &mut open.vault,
                        &open.index,
                        active_path.as_deref(),
                        dark,
                        &tz,
                    ),
                )
            }
            "themes.apply" => {
                let p: ThemesApplyParams =
                    parse_optional_params::<rpc_method::ThemesApply>(method, params)?;
                reply::<rpc_method::ThemesApply>(method, self.themes_apply(&p)?)
            }
            "vault.getConfig" => {
                let fs = Arc::clone(&self.fs);
                let today = self.clock.now_local().date();
                let open = self.require_vault()?;
                reply::<rpc_method::VaultGetConfig>(
                    method,
                    get_vault_config(fs.as_ref(), &open.vault, today),
                )
            }
            "vault.setConfig" => {
                let p: VaultConfigPatch =
                    parse_params::<rpc_method::VaultSetConfig>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let today = self.clock.now_local().date();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let dto = set_vault_config(fs.as_ref(), &mut open.vault, &p, today)?;
                    open.sync_events();
                    (dto, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::VaultSetConfig>(method, result)
            }
            "layout.get" => {
                let fs = Arc::clone(&self.fs);
                let vault = self.open.as_ref().map(|o| &o.vault);
                let vault_root = vault.map(|v| v.root_path());
                let mut layout = get_ui_layout(fs.as_ref(), vault);
                filter_layout_for_extensions(
                    &mut layout,
                    &self.extension_enabled,
                    vault_root,
                    self.platform,
                );
                reply::<rpc_method::LayoutGet>(method, layout)
            }
            "layout.set" => {
                let p: UiLayoutPatch = parse_params::<rpc_method::LayoutSet>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let vault = self.open.as_ref().map(|o| &o.vault);
                let vault_root = vault.map(|v| v.root_path());
                let mut layout = set_ui_layout(fs.as_ref(), vault, &p)?;
                filter_layout_for_extensions(
                    &mut layout,
                    &self.extension_enabled,
                    vault_root,
                    self.platform,
                );
                reply::<rpc_method::LayoutSet>(method, layout)
            }
            "layout.reset" => {
                let fs = Arc::clone(&self.fs);
                let vault = self.open.as_ref().map(|o| &o.vault);
                let vault_root = vault.map(|v| v.root_path());
                let mut layout = reset_ui_layout(fs.as_ref(), vault)?;
                filter_layout_for_extensions(
                    &mut layout,
                    &self.extension_enabled,
                    vault_root,
                    self.platform,
                );
                reply::<rpc_method::LayoutReset>(method, layout)
            }
            "media.modelsStatus" => {
                let fs = Arc::clone(&self.fs);
                let vault = self.open.as_ref().map(|o| &o.vault);
                let index = self.open.as_ref().map(|o| &o.index);
                reply::<rpc_method::MediaModelsStatus>(
                    method,
                    media_models_status(fs.as_ref(), vault, index, &self.settings),
                )
            }
            "media.modelAction" => {
                let p: MediaModelActionParams =
                    parse_params::<rpc_method::MediaModelAction>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let vault = self.open.as_ref().map(|o| &o.vault);
                let index = self.open.as_ref().map(|o| &o.index);
                reply::<rpc_method::MediaModelAction>(
                    method,
                    media_model_action(fs.as_ref(), vault, index, &self.settings, &p)?,
                )
            }
            "widgets.snapshot" => {
                let p: WidgetsSnapshotParams =
                    parse_optional_params::<rpc_method::WidgetsSnapshot>(method, params)?;
                let now = self.clock.now_local();
                let is_locked = self.lock_status().locked;
                if is_locked && p.locked != Some(true) {
                    return Err(locked_error());
                }
                let settings = self.settings.clone();
                let res = if let Some(open) = self.open.as_mut() {
                    build_widget_snapshot(
                        Some(&mut open.vault),
                        Some(&mut open.index),
                        &open.name,
                        &open.favorites,
                        is_locked,
                        &settings,
                        now,
                        &p,
                    )
                } else {
                    let empty_favs = HashSet::new();
                    build_widget_snapshot(
                        None,
                        None,
                        "",
                        &empty_favs,
                        is_locked,
                        &settings,
                        now,
                        &p,
                    )
                };
                reply::<rpc_method::WidgetsSnapshot>(method, res)
            }
            "widgets.applyInbox" => {
                let p: WidgetsApplyInboxParams =
                    parse_optional_params::<rpc_method::WidgetsApplyInbox>(method, params)?;
                let ctx = self.planning_context();
                let (res, vault_path, warning) = {
                    let mut notes = self.open_notes()?;
                    let r = apply_widget_inbox(&mut notes, &ctx, &p)?;
                    notes.sync_events();
                    (r, notes.vault.root_path().to_string(), notes.warning)
                };
                self.warn(warning);
                if !res.modified_paths.is_empty() {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::WidgetsApplyInbox>(method, res)
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}
