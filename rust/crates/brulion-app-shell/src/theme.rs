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
/// Matches [`compute_css_variables_full`]'s surface resolution directly (never remapping
/// `"nocny2"` / `"papier2"` when `new_look == false`) so the native OS window and WebView
/// backing store always match `--brulion-bg-rail` from the very first frame.
pub fn shell_background_rgb(
    dark: bool,
    _new_look: bool,
    light_surface: &str,
    dark_surface: &str,
) -> (u8, u8, u8) {
    let surface_name = if dark {
        normalize_dark_surface(dark_surface)
    } else {
        normalize_light_surface(light_surface)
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
    fn shell_background_rgb_matches_compute_css_variables_full_for_every_combination() {
        let light_surfaces = ["papier2", "paper", "white", "unknown"];
        let dark_surfaces = ["nocny2", "graphite", "ink", "black", "slate", "unknown"];
        for dark in [false, true] {
            for new_look in [false, true] {
                for light_surface in light_surfaces {
                    for dark_surface in dark_surfaces {
                        let (r, g, b) =
                            shell_background_rgb(dark, new_look, light_surface, dark_surface);
                        let actual_hex = format!("#{r:02x}{g:02x}{b:02x}");
                        let vars = compute_css_variables_full(
                            dark,
                            new_look,
                            light_surface,
                            dark_surface,
                            AccentName::Coral,
                            "",
                            None,
                        );
                        let expected_hex = vars
                            .get("--brulion-bg-rail")
                            .expect("--brulion-bg-rail must be emitted");
                        assert_eq!(
                            &actual_hex, expected_hex,
                            "mismatch for dark={dark}, new_look={new_look}, light={light_surface}, dark={dark_surface}"
                        );
                    }
                }
            }
        }
        // Spot-check canonical Nocny 2 & Papier 2 grounds (including when new_look == false).
        assert_eq!(
            shell_background_rgb(true, true, "papier2", "nocny2"),
            (0x08, 0x08, 0x0a)
        );
        assert_eq!(
            shell_background_rgb(true, false, "paper", "nocny2"),
            (0x08, 0x08, 0x0a)
        );
        assert_eq!(
            shell_background_rgb(false, true, "papier2", "nocny2"),
            (0xe9, 0xec, 0xf0)
        );
        assert_eq!(
            shell_background_rgb(false, false, "papier2", "graphite"),
            (0xe9, 0xec, 0xf0)
        );
    }
}
