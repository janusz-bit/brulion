//! Theme CSS custom property computation backed directly by `brulion-app-ui`'s
//! Nocny 2 / Papier 2 / classic palette engine (`brulion_app_ui::palette::ThemeColors`), with
//! custom accent WCAG 2 derivation, surface variants, and optional allowlisted token overrides
//! from `brulion-extensions::themepage`.

use std::collections::BTreeMap;

use brulion_app_ui::palette::{
    ThemeColors, argb_to_css_color, contrast_ratio, css_var_name, normalize_color,
};
use brulion_extensions::appapi::ThemeLayer;
use brulion_extensions::host::Variant;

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

/// Normalize a light surface variant (`"papier2"` | `"paper"` | `"white"`).
pub fn normalize_light_surface(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "paper" => "paper".to_string(),
        "white" => "white".to_string(),
        _ => "papier2".to_string(),
    }
}

/// Normalize a dark surface variant (`"nocny2"` | `"graphite"` | `"ink"` | `"black"` | `"slate"`).
pub fn normalize_dark_surface(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "graphite" => "graphite".to_string(),
        "ink" => "ink".to_string(),
        "black" => "black".to_string(),
        "slate" => "slate".to_string(),
        _ => "nocny2".to_string(),
    }
}

/// Returns the sRGB `(r, g, b)` of the shell/window ground (`--brulion-bg-rail`, matching
/// `html, body, #root, .app-shell` in `web/src/styles/app.css`) for the given appearance settings.
///
/// Single source of truth for native desktop shells (`src-tauri/`) so the OS window and WebView
/// backing store use the active theme's ground colour from the very first frame.
pub fn shell_background_rgb(
    dark: bool,
    new_look: bool,
    light_surface: &str,
    dark_surface: &str,
) -> (u8, u8, u8) {
    let surface_name = if dark {
        let s = normalize_dark_surface(dark_surface);
        if new_look && s == "nocny2" {
            "nocny2".to_owned()
        } else if s == "nocny2" {
            "graphite".to_owned()
        } else {
            s
        }
    } else {
        let s = normalize_light_surface(light_surface);
        if new_look && s == "papier2" {
            "papier2".to_owned()
        } else if s == "papier2" {
            "paper".to_owned()
        } else {
            s
        }
    };
    let s = brulion_app_ui::palette::surface(&surface_name, dark);
    (s.bg_rail.r, s.bg_rail.g, s.bg_rail.b)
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
    let light_surface = if new_look { "papier2" } else { "paper" };
    let dark_surface = if new_look { "nocny2" } else { "graphite" };
    compute_css_variables_full(
        dark,
        new_look,
        light_surface,
        dark_surface,
        accent,
        "",
        layer,
    )
}

/// Compute the full `--brulion-*` CSS variable map taking explicit light/dark surface variants,
/// optional custom `#rrggbb` accent, and optional custom theme page [`ThemeLayer`].
pub fn compute_css_variables_full(
    dark: bool,
    new_look: bool,
    light_surface: &str,
    dark_surface: &str,
    accent: AccentName,
    custom_accent: &str,
    layer: Option<&ThemeLayer>,
) -> BTreeMap<String, String> {
    let light_s = normalize_light_surface(light_surface);
    let dark_s = normalize_dark_surface(dark_surface);
    let effective_new_look = if dark {
        new_look && dark_s == "nocny2"
    } else {
        new_look && light_s == "papier2"
    };
    let clean_custom = normalize_color(custom_accent);

    let mut colors = ThemeColors::new();
    colors.set_dark(dark);
    colors.set_new_look(effective_new_look);
    colors.set_light_surface(light_s);
    colors.set_dark_surface(dark_s);
    colors.set_accent_name(accent.as_str());
    if !clean_custom.is_empty() {
        colors.set_custom_accent(clean_custom);
    }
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

/// Compute rounded WCAG 2 contrast ratio between `--brulion-accent-text` (or `--brulion-accent`)
/// and `--brulion-bg` for live accessibility feedback in the Appearance panel.
fn compute_accent_contrast(vars: &BTreeMap<String, String>) -> Option<f64> {
    let fg = vars
        .get("--brulion-accent-text")
        .or_else(|| vars.get("--brulion-accent"))?;
    let bg = vars.get("--brulion-bg")?;
    let ratio = contrast_ratio(fg, bg);
    if ratio > 0.0 {
        Some((ratio * 100.0).round() / 100.0)
    } else {
        None
    }
}

/// Build a [`ThemeResponse`] for `theme.getCssVariables` / `theme.setAppearance` / `theme.resetLook`.
pub fn build_theme_response(
    settings: &AppSettingsSnapshot,
    query: Option<&ThemeGetCssVariablesParams>,
    layer: Option<&ThemeLayer>,
) -> ThemeResponse {
    let dark = query.and_then(|q| q.dark).unwrap_or(settings.dark);
    let light_surface = query
        .and_then(|q| q.light_surface.as_deref())
        .map(normalize_light_surface)
        .unwrap_or_else(|| normalize_light_surface(&settings.light_surface));
    let dark_surface = query
        .and_then(|q| q.dark_surface.as_deref())
        .map(normalize_dark_surface)
        .unwrap_or_else(|| normalize_dark_surface(&settings.dark_surface));
    let new_look = query.and_then(|q| q.new_look).unwrap_or_else(|| {
        if dark {
            settings.new_look && dark_surface == "nocny2"
        } else {
            settings.new_look && light_surface == "papier2"
        }
    });
    let accent = query.and_then(|q| q.accent).unwrap_or(settings.accent);
    let custom_accent = query
        .and_then(|q| q.custom_accent.as_deref())
        .map(normalize_color)
        .unwrap_or_else(|| normalize_color(&settings.custom_accent));
    let css_vars = compute_css_variables_full(
        dark,
        new_look,
        &light_surface,
        &dark_surface,
        accent,
        &custom_accent,
        layer,
    );
    let accent_contrast = compute_accent_contrast(&css_vars);
    ThemeResponse {
        css_vars,
        dark,
        new_look,
        accent,
        outline_style: settings.outline_style,
        reduce_motion: settings.reduce_motion,
        theme_mode: settings.theme_mode,
        custom_accent,
        light_surface,
        dark_surface,
        interface_scale: settings.interface_scale,
        density: settings.density,
        ui_font: settings.ui_font.clone(),
        reading_font: settings.reading_font.clone(),
        mono_font: settings.mono_font.clone(),
        accent_contrast,
    }
}

/// Build the reactive `theme.changed` [`ShellEvent`] for the current appearance settings.
pub fn theme_changed_event(
    settings: &AppSettingsSnapshot,
    layer: Option<&ThemeLayer>,
) -> ShellEvent {
    let light_surface = normalize_light_surface(&settings.light_surface);
    let dark_surface = normalize_dark_surface(&settings.dark_surface);
    let custom_accent = normalize_color(&settings.custom_accent);
    ShellEvent::ThemeChanged {
        css_vars: compute_css_variables_full(
            settings.dark,
            settings.new_look,
            &light_surface,
            &dark_surface,
            settings.accent,
            &custom_accent,
            layer,
        ),
        dark: settings.dark,
        new_look: settings.new_look,
        accent: settings.accent,
        outline_style: settings.outline_style,
        reduce_motion: settings.reduce_motion,
        theme_mode: settings.theme_mode,
        custom_accent,
        light_surface,
        dark_surface,
        interface_scale: settings.interface_scale,
        density: settings.density,
        ui_font: settings.ui_font.clone(),
        reading_font: settings.reading_font.clone(),
        mono_font: settings.mono_font.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_background_rgb_matches_nocny2_and_papier2_rail_grounds() {
        assert_eq!(
            shell_background_rgb(true, true, "papier2", "nocny2"),
            (0x08, 0x08, 0x0a)
        );
        assert_eq!(
            shell_background_rgb(false, true, "papier2", "nocny2"),
            (0xe9, 0xec, 0xf0)
        );
        // Classic surfaces & new_look = false fallback.
        assert_eq!(
            shell_background_rgb(true, false, "papier2", "nocny2"),
            (0x16, 0x17, 0x1b)
        );
        assert_eq!(
            shell_background_rgb(false, false, "papier2", "nocny2"),
            (0xf3, 0xee, 0xe2)
        );
        assert_eq!(
            shell_background_rgb(true, true, "papier2", "slate"),
            (0x17, 0x1b, 0x28)
        );
        assert_eq!(
            shell_background_rgb(false, true, "white", "nocny2"),
            (0xf4, 0xf5, 0xf7)
        );
    }
}
