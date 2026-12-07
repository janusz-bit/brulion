//! Theme CSS custom property computation backed directly by `brulion-app-ui`'s
//! Nocny 2 / Papier 2 / classic palette engine (`brulion_app_ui::palette::ThemeColors`).

use std::collections::BTreeMap;

use brulion_app_ui::palette::ThemeColors;

use crate::protocol::{
    AccentName, AppSettingsSnapshot, ShellEvent, ThemeGetCssVariablesParams, ThemeResponse,
};

/// Compute the full `--brulion-*` CSS variable map from `brulion_app_ui::palette::ThemeColors`.
pub fn compute_css_variables(
    dark: bool,
    new_look: bool,
    accent: AccentName,
) -> BTreeMap<String, String> {
    let mut colors = ThemeColors::new();
    colors.set_dark(dark);
    colors.set_new_look(new_look);
    colors.set_accent_name(accent.as_str());
    colors.css_variables()
}

/// Build a [`ThemeResponse`] for `theme.getCssVariables` / `theme.setAppearance`.
pub fn build_theme_response(
    settings: &AppSettingsSnapshot,
    query: Option<&ThemeGetCssVariablesParams>,
) -> ThemeResponse {
    let dark = query.and_then(|q| q.dark).unwrap_or(settings.dark);
    let new_look = query.and_then(|q| q.new_look).unwrap_or(settings.new_look);
    let accent = query.and_then(|q| q.accent).unwrap_or(settings.accent);
    ThemeResponse {
        css_vars: compute_css_variables(dark, new_look, accent),
        dark,
        new_look,
        accent,
        outline_style: settings.outline_style,
        reduce_motion: settings.reduce_motion,
    }
}

/// Build the reactive `theme.changed` [`ShellEvent`] for the current appearance settings.
pub fn theme_changed_event(settings: &AppSettingsSnapshot) -> ShellEvent {
    ShellEvent::ThemeChanged {
        css_vars: compute_css_variables(settings.dark, settings.new_look, settings.accent),
        dark: settings.dark,
        new_look: settings.new_look,
        accent: settings.accent,
        outline_style: settings.outline_style,
        reduce_motion: settings.reduce_motion,
    }
}
