//! Platform-neutral export of Brulion's Nocny 2 / Papier 2 design tokens.
//!
//! Colour values are computed exclusively by [`brulion_app_ui::palette`] so native frontends
//! (SwiftUI, Jetpack Compose, GTK4/Libadwaita, WinUI 3, or C ABI / Blood clients) consume the
//! exact same WCAG-checked surfaces, accents, semantic roles, syntax colours, and scrims as
//! `web/src/styles/tokens.css` and `DESIGN.md`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use brulion_app_ui::palette;
use serde::{Deserialize, Serialize};

/// Schema version of `contracts/design-tokens.v1.json`.
pub const DESIGN_TOKENS_SCHEMA_VERSION: u32 = 1;

/// Complete, deterministic, platform-neutral design token document exported to
/// `contracts/design-tokens.v1.json` and exposed over C ABI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignTokensDocument {
    pub schema_version: u32,
    pub name: String,
    pub default_dark_surface: String,
    pub default_light_surface: String,
    pub default_accent: String,
    /// Complete default Nocny 2 (dark) and Papier 2 (light) colour maps.
    pub themes: DesignThemes,
    /// All named surfaces supported by [`brulion_app_ui::palette`] for each mode.
    pub surfaces: SurfaceCatalog,
    /// All named accent presets resolved against the default Nocny 2 / Papier 2 surfaces.
    pub accents: BTreeMap<String, AccentPresetTokens>,
    pub typography: BTreeMap<String, TypographyToken>,
    pub radii_px: BTreeMap<String, u32>,
    pub spacing_px: BTreeMap<String, u32>,
    pub layout: LayoutMetrics,
    pub breakpoints: LayoutBreakpoints,
    pub touch_targets_px: TouchTargets,
    pub z_index: BTreeMap<String, u32>,
    pub motion: MotionTokens,
}

/// Default dark (`nocny2`) and light (`papier2`) resolved palettes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignThemes {
    pub dark: ResolvedThemePalette,
    pub light: ResolvedThemePalette,
}

/// Colour tokens for a resolved theme surface and accent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedThemePalette {
    pub surface: String,
    pub accent: String,
    pub dark: bool,
    /// Canonical colour tokens in CSS `#rrggbb` / `#rrggbbaa` hex form.
    pub colors: BTreeMap<String, String>,
    /// Matching `--brulion-*` CSS custom property names and values.
    pub css_vars: BTreeMap<String, String>,
}

/// Available surface palettes in dark and light modes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceCatalog {
    pub dark: BTreeMap<String, SurfaceTokenSet>,
    pub light: BTreeMap<String, SurfaceTokenSet>,
}

/// Surface-only colours for one named surface (`nocny2`, `papier2`, `graphite`, `paper`, …).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceTokenSet {
    pub bg: String,
    pub bg_rail: String,
    pub bg_pane: String,
    pub bg_elevated: String,
    pub bg_elevated2: String,
    pub bg_sunken: String,
    pub border: String,
    pub border_subtle: String,
    pub border_strong: String,
    pub border_control: String,
}

/// Resolved accent tokens in both dark (`nocny2`) and light (`papier2`) modes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccentPresetTokens {
    pub dark: AccentModeTokens,
    pub light: AccentModeTokens,
}

/// Resolved WCAG-verified accent shades for a single mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccentModeTokens {
    pub accent: String,
    pub accent_hover: String,
    pub accent_text: String,
    pub accent_solid: String,
    pub on_accent: String,
    pub accent_bg: String,
}

/// Normative typography style token from `DESIGN.md`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypographyToken {
    pub font_family: String,
    pub font_size_px: f64,
    pub font_weight: u16,
    pub line_height: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub letter_spacing_em: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_feature: Option<String>,
}

/// Structural layout dimensions from `DESIGN.md` / `tokens.css`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutMetrics {
    pub rail_width_px: u32,
    pub rail_expanded_width_px: u32,
    pub tree_width_px: u32,
    pub inspector_width_px: u32,
    pub tabs_height_px: u32,
    pub statusbar_height_px: u32,
    pub measure_px: u32,
}

/// The three responsive layout bands (`DESIGN.md` "Layout" / `useViewport.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutBreakpoints {
    /// Viewports strictly narrower than this use the `phone` band (`< 600px`).
    pub phone_max_exclusive_px: u32,
    /// Viewports narrower than this (and >= phone) use the `tablet` band (`< 900px`).
    pub tablet_max_exclusive_px: u32,
    /// Viewports narrower than this show the floating bottom pill bar (`< 720px`).
    pub pill_max_exclusive_px: u32,
    pub landscape_phone_min_width_px: u32,
    pub landscape_phone_max_height_exclusive_px: u32,
    pub landscape_phone_max_width_exclusive_px: u32,
}

/// Minimum and comfortable touch targets (`DESIGN.md` "Touch targets").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TouchTargets {
    pub minimum_px: u32,
    pub comfortable_px: u32,
}

/// Motion timing and easing tokens (`DESIGN.md` / `tokens.css`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionTokens {
    pub duration_instant_ms: u32,
    pub duration_fast_ms: u32,
    pub duration_ms: u32,
    pub duration_slow_ms: u32,
    pub ease_enter: [f64; 4],
    pub ease_exit: [f64; 4],
    pub press_scale: f64,
}

fn resolve_theme(dark: bool, surface_name: &str, accent_name: &str) -> ResolvedThemePalette {
    let mut raw = palette::palette_map(
        dark,
        palette::new_look_surface(false),
        palette::new_look_surface(true),
        accent_name,
        "",
        true,
    );
    for (token, argb_hex) in palette::new_look_tokens(dark) {
        raw.insert(token, argb_hex);
    }
    let mut colors = BTreeMap::new();
    let mut css_vars = BTreeMap::new();
    for (token, argb_hex) in raw {
        let css_hex = palette::argb_to_css_color(&argb_hex);
        css_vars.insert(palette::css_var_name(&token), css_hex.clone());
        colors.insert(token, css_hex);
    }
    ResolvedThemePalette {
        surface: surface_name.to_owned(),
        accent: accent_name.to_owned(),
        dark,
        colors,
        css_vars,
    }
}

fn surface_tokens(name: &str, dark: bool) -> SurfaceTokenSet {
    let s = palette::surface(name, dark);
    SurfaceTokenSet {
        bg: palette::to_hex(s.bg),
        bg_rail: palette::to_hex(s.bg_rail),
        bg_pane: palette::to_hex(s.bg_pane),
        bg_elevated: palette::to_hex(s.bg_elevated),
        bg_elevated2: palette::to_hex(s.bg_elevated2),
        bg_sunken: palette::to_hex(s.bg_sunken),
        border: palette::to_hex(s.border),
        border_subtle: palette::to_hex(s.border_subtle),
        border_strong: palette::to_hex(s.border_strong),
        border_control: palette::to_hex(s.border_control),
    }
}

fn resolve_accent_mode(name: &str, dark: bool) -> AccentModeTokens {
    let surf = palette::surface(palette::new_look_surface(dark), dark);
    let a = palette::accent(name, "", dark, &surf, true);
    let accent_bg_argb = palette::to_hex_argb(a.accent, palette::accent_bg_alpha(dark));
    AccentModeTokens {
        accent: palette::to_hex(a.accent),
        accent_hover: palette::to_hex(a.accent_hover),
        accent_text: palette::to_hex(a.accent_text),
        accent_solid: palette::to_hex(a.accent_solid),
        on_accent: palette::to_hex(a.on_accent),
        accent_bg: palette::argb_to_css_color(&accent_bg_argb),
    }
}

/// Builds the complete deterministic design-token document from [`brulion_app_ui::palette`] and
/// the normative `DESIGN.md` metrics.
pub fn export_design_tokens() -> DesignTokensDocument {
    let default_dark_surface = palette::new_look_surface(true);
    let default_light_surface = palette::new_look_surface(false);
    let default_accent = palette::accent_names().first().copied().unwrap_or("coral");

    let mut dark_surfaces = BTreeMap::new();
    dark_surfaces.insert(
        default_dark_surface.to_owned(),
        surface_tokens(default_dark_surface, true),
    );
    for &name in palette::surface_names(true) {
        dark_surfaces.insert(name.to_owned(), surface_tokens(name, true));
    }

    let mut light_surfaces = BTreeMap::new();
    light_surfaces.insert(
        default_light_surface.to_owned(),
        surface_tokens(default_light_surface, false),
    );
    for &name in palette::surface_names(false) {
        light_surfaces.insert(name.to_owned(), surface_tokens(name, false));
    }

    let mut accents = BTreeMap::new();
    for &name in palette::accent_names() {
        accents.insert(
            name.to_owned(),
            AccentPresetTokens {
                dark: resolve_accent_mode(name, true),
                light: resolve_accent_mode(name, false),
            },
        );
    }

    let sans = "Brulion Inter, Inter, system-ui, -apple-system, sans-serif";
    let serif = "Brulion Literata, Literata, Georgia, serif";
    let mono = "Brulion JetBrains Mono, JetBrains Mono, ui-monospace, monospace";

    let typography = BTreeMap::from([
        (
            "body".to_owned(),
            TypographyToken {
                font_family: sans.to_owned(),
                font_size_px: 14.0,
                font_weight: 400,
                line_height: 1.5,
                letter_spacing_em: None,
                font_feature: None,
            },
        ),
        (
            "day-heading".to_owned(),
            TypographyToken {
                font_family: sans.to_owned(),
                font_size_px: 25.0,
                font_weight: 600,
                line_height: 1.25,
                letter_spacing_em: Some(-0.01),
                font_feature: None,
            },
        ),
        (
            "label".to_owned(),
            TypographyToken {
                font_family: sans.to_owned(),
                font_size_px: 12.0,
                font_weight: 500,
                line_height: 1.4,
                letter_spacing_em: None,
                font_feature: None,
            },
        ),
        (
            "meta".to_owned(),
            TypographyToken {
                font_family: mono.to_owned(),
                font_size_px: 11.0,
                font_weight: 400,
                line_height: 1.4,
                letter_spacing_em: None,
                font_feature: Some("tnum".to_owned()),
            },
        ),
        (
            "page-title".to_owned(),
            TypographyToken {
                font_family: serif.to_owned(),
                font_size_px: 30.0,
                font_weight: 700,
                line_height: 1.25,
                letter_spacing_em: Some(-0.01),
                font_feature: None,
            },
        ),
        (
            "reading".to_owned(),
            TypographyToken {
                font_family: serif.to_owned(),
                font_size_px: 16.0,
                font_weight: 400,
                line_height: 1.65,
                letter_spacing_em: None,
                font_feature: None,
            },
        ),
        (
            "title".to_owned(),
            TypographyToken {
                font_family: sans.to_owned(),
                font_size_px: 17.0,
                font_weight: 600,
                line_height: 1.25,
                letter_spacing_em: None,
                font_feature: None,
            },
        ),
    ]);

    let radii_px = BTreeMap::from([
        ("full".to_owned(), 999),
        ("lg".to_owned(), 14),
        ("md".to_owned(), 10),
        ("sheet".to_owned(), 28),
        ("sm".to_owned(), 7),
        ("xl".to_owned(), 22),
        ("xs".to_owned(), 4),
    ]);

    let spacing_px = BTreeMap::from([
        ("1".to_owned(), 4),
        ("10".to_owned(), 40),
        ("12".to_owned(), 48),
        ("2".to_owned(), 8),
        ("3".to_owned(), 12),
        ("4".to_owned(), 16),
        ("5".to_owned(), 20),
        ("6".to_owned(), 24),
        ("8".to_owned(), 32),
    ]);

    let z_index = BTreeMap::from([
        ("floating".to_owned(), 40),
        ("lock".to_owned(), 120),
        ("modal".to_owned(), 90),
        ("overlay".to_owned(), 85),
        ("popover".to_owned(), 60),
        ("raised".to_owned(), 1),
        ("sticky".to_owned(), 20),
        ("system".to_owned(), 2000),
        ("toast".to_owned(), 95),
    ]);

    DesignTokensDocument {
        schema_version: DESIGN_TOKENS_SCHEMA_VERSION,
        name: "Brulion — Nocny 2".to_owned(),
        default_dark_surface: default_dark_surface.to_owned(),
        default_light_surface: default_light_surface.to_owned(),
        default_accent: default_accent.to_owned(),
        themes: DesignThemes {
            dark: resolve_theme(true, default_dark_surface, default_accent),
            light: resolve_theme(false, default_light_surface, default_accent),
        },
        surfaces: SurfaceCatalog {
            dark: dark_surfaces,
            light: light_surfaces,
        },
        accents,
        typography,
        radii_px,
        spacing_px,
        layout: LayoutMetrics {
            rail_width_px: 56,
            rail_expanded_width_px: 212,
            tree_width_px: 248,
            inspector_width_px: 300,
            tabs_height_px: 36,
            statusbar_height_px: 26,
            measure_px: 680,
        },
        breakpoints: LayoutBreakpoints {
            phone_max_exclusive_px: 600,
            tablet_max_exclusive_px: 900,
            pill_max_exclusive_px: 720,
            landscape_phone_min_width_px: 560,
            landscape_phone_max_height_exclusive_px: 520,
            landscape_phone_max_width_exclusive_px: 1024,
        },
        touch_targets_px: TouchTargets {
            minimum_px: 44,
            comfortable_px: 48,
        },
        z_index,
        motion: MotionTokens {
            duration_instant_ms: 70,
            duration_fast_ms: 120,
            duration_ms: 200,
            duration_slow_ms: 320,
            ease_enter: [0.16, 1.0, 0.3, 1.0],
            ease_exit: [0.4, 0.0, 1.0, 1.0],
            press_scale: 0.96,
        },
    }
}

/// Renders [`export_design_tokens`] as pretty-printed, newline-terminated deterministic JSON.
pub fn export_design_tokens_json() -> String {
    let doc = export_design_tokens();
    let mut json =
        serde_json::to_string_pretty(&doc).expect("DesignTokensDocument serialization cannot fail");
    json.push('\n');
    json
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_tokens_match_nocny2_and_papier2_canonical_values() {
        let doc = export_design_tokens();
        assert_eq!(doc.schema_version, DESIGN_TOKENS_SCHEMA_VERSION);
        assert_eq!(doc.default_dark_surface, "nocny2");
        assert_eq!(doc.default_light_surface, "papier2");
        assert_eq!(doc.default_accent, "coral");

        assert_eq!(
            doc.themes.dark.colors.get("bg").map(String::as_str),
            Some("#000000")
        );
        assert_eq!(
            doc.themes.dark.colors.get("bgRail").map(String::as_str),
            Some("#08080a")
        );
        assert_eq!(
            doc.themes.dark.colors.get("bgPane").map(String::as_str),
            Some("#0e0e11")
        );
        assert_eq!(
            doc.themes.dark.colors.get("accent").map(String::as_str),
            Some("#ff7a66")
        );
        assert_eq!(
            doc.themes.dark.colors.get("accentOn").map(String::as_str),
            Some("#1a0703")
        );
        assert_eq!(
            doc.themes.dark.colors.get("focusRing").map(String::as_str),
            Some("#9fc3e6")
        );

        assert_eq!(
            doc.themes.light.colors.get("bg").map(String::as_str),
            Some("#fbfcfd")
        );
        assert_eq!(
            doc.themes.light.colors.get("bgRail").map(String::as_str),
            Some("#e9ecf0")
        );
        assert_eq!(
            doc.themes.light.colors.get("bgSunken").map(String::as_str),
            Some("#f0f2f5")
        );
        assert_eq!(
            doc.themes.light.colors.get("accent").map(String::as_str),
            Some("#b8461c")
        );
        assert_eq!(
            doc.themes.light.colors.get("focusRing").map(String::as_str),
            Some("#2f6fd0")
        );

        assert_eq!(doc.typography["day-heading"].font_size_px, 25.0);
        assert_eq!(doc.touch_targets_px.minimum_px, 44);
        assert_eq!(doc.touch_targets_px.comfortable_px, 48);
        assert_eq!(doc.breakpoints.phone_max_exclusive_px, 600);
        assert_eq!(doc.breakpoints.tablet_max_exclusive_px, 900);
        assert!(doc.accents.contains_key("coral"));
        assert!(doc.surfaces.dark.contains_key("nocny2"));
        assert!(doc.surfaces.light.contains_key("papier2"));
    }

    #[test]
    fn exported_tokens_json_is_deterministic() {
        let first = export_design_tokens_json();
        let second = export_design_tokens_json();
        assert_eq!(first, second);
        assert!(first.ends_with('\n'));
    }
}
