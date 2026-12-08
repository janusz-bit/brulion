//! Theme CSS custom property computation backed directly by `brulion-app-ui`'s
//! Nocny 2 / Papier 2 / classic palette engine (`brulion_app_ui::palette::ThemeColors`), with
//! optional allowlisted token overrides from `brulion-extensions::themepage`.

use std::collections::BTreeMap;

use brulion_app_ui::palette::{ThemeColors, argb_to_css_color, css_var_name};
use brulion_extensions::appapi::ThemeLayer;
use brulion_extensions::host::{Variant, VariantExt};

use crate::protocol::{
    AccentName, AppSettingsSnapshot, ShellEvent, ThemeGetCssVariablesParams, ThemeResponse,
};

/// Sanitize a font family or CSS value string before emitting into a CSS custom property.
fn sanitize_css_token_value(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !matches!(c, ';' | '{' | '}' | '<' | '>' | '\r' | '\n' | '\0'))
        .collect::<String>()
        .trim()
        .to_string()
}

/// Convert a single parsed [`ThemeLayer`] into its safe `--brulion-*` CSS custom property map for
/// `dark` or light mode.
pub fn theme_layer_css_variables(layer: &ThemeLayer, dark: bool) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    for (key, value) in layer.for_mode(dark) {
        let css_key = if key == "fgOnAccent" {
            css_var_name("accentOn")
        } else {
            css_var_name(&key)
        };
        let css_val = match value {
            Variant::String(s) => sanitize_css_token_value(&argb_to_css_color(&s)),
            Variant::Int(n) => format!("{n}px"),
            Variant::Double(d) if d.is_finite() => {
                if d == d.floor() {
                    format!("{}px", d as i64)
                } else {
                    format!("{}px", brulion_qt::number_g(d, 6))
                }
            }
            other => sanitize_css_token_value(&other.to_qstring()),
        };
        if !css_val.is_empty() {
            vars.insert(css_key, css_val);
        }
    }
    vars
}

/// Compute the full `--brulion-*` CSS variable map from `brulion_app_ui::palette::ThemeColors`.
pub fn compute_css_variables(
    dark: bool,
    new_look: bool,
    accent: AccentName,
) -> BTreeMap<String, String> {
    compute_css_variables_with_layer(dark, new_look, accent, None)
}

/// Compute the full `--brulion-*` CSS variable map with an optional custom theme page
/// [`ThemeLayer`] layered on top of Nocny 2 / Papier 2.
pub fn compute_css_variables_with_layer(
    dark: bool,
    new_look: bool,
    accent: AccentName,
    layer: Option<&ThemeLayer>,
) -> BTreeMap<String, String> {
    let mut colors = ThemeColors::new();
    colors.set_dark(dark);
    colors.set_new_look(new_look);
    colors.set_accent_name(accent.as_str());
    if let Some(theme_layer) = layer {
        colors.set_override_tokens(theme_layer.for_mode(false), theme_layer.for_mode(true));
    }
    let mut vars = colors.css_variables();
    if let Some(theme_layer) = layer {
        for (k, v) in theme_layer_css_variables(theme_layer, dark) {
            vars.insert(k, v);
        }
    }
    vars
}

/// Build a [`ThemeResponse`] for `theme.getCssVariables` / `theme.setAppearance`.
pub fn build_theme_response(
    settings: &AppSettingsSnapshot,
    query: Option<&ThemeGetCssVariablesParams>,
    layer: Option<&ThemeLayer>,
) -> ThemeResponse {
    let dark = query.and_then(|q| q.dark).unwrap_or(settings.dark);
    let new_look = query.and_then(|q| q.new_look).unwrap_or(settings.new_look);
    let accent = query.and_then(|q| q.accent).unwrap_or(settings.accent);
    ThemeResponse {
        css_vars: compute_css_variables_with_layer(dark, new_look, accent, layer),
        dark,
        new_look,
        accent,
        outline_style: settings.outline_style,
        reduce_motion: settings.reduce_motion,
    }
}

/// Build the reactive `theme.changed` [`ShellEvent`] for the current appearance settings.
pub fn theme_changed_event(
    settings: &AppSettingsSnapshot,
    layer: Option<&ThemeLayer>,
) -> ShellEvent {
    ShellEvent::ThemeChanged {
        css_vars: compute_css_variables_with_layer(
            settings.dark,
            settings.new_look,
            settings.accent,
            layer,
        ),
        dark: settings.dark,
        new_look: settings.new_look,
        accent: settings.accent,
        outline_style: settings.outline_style,
        reduce_motion: settings.reduce_motion,
    }
}
