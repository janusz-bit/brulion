//! The colours of a diagram from a few theme colours, as Obsidian draws Mermaid: nodes tinted
//! with the accent on the page's background, lines in the muted text colour, notes amber, pie
//! slices from a fixed set (light pastels with dark text; deep tones with light text in the
//! dark).

use crate::common::{mix, parse_hex, text_on, to_hex};
use crate::{Paint, Palette, Role, SLICE_COUNT, series_role, slice_role};

/// The few theme colours a palette is derived from ("#rgb"/"#rrggbb"; malformed: the defaults).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeColors {
    /// What the diagram is drawn on.
    pub background: String,
    pub text: String,
    pub muted_text: String,
    pub border: String,
    pub accent: String,
    pub dark: bool,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self::new("#fbf7ee", "#1f2430", "#535a6a", "#ddd6c6", "#2c6aa3", false)
    }
}

impl ThemeColors {
    pub fn new(
        background: &str,
        text: &str,
        muted_text: &str,
        border: &str,
        accent: &str,
        dark: bool,
    ) -> Self {
        Self {
            background: background.to_owned(),
            text: text.to_owned(),
            muted_text: muted_text.to_owned(),
            border: border.to_owned(),
            accent: accent.to_owned(),
            dark,
        }
    }
}

fn valid(c: &str, fallback: &str) -> String {
    parse_hex(c.trim()).map_or_else(|| fallback.to_owned(), |rgba| to_hex(&rgba, false))
}

/// Brulion's dark look (the HTML export's dark colours), also what a dark theme falls back to.
fn dark_theme() -> ThemeColors {
    ThemeColors::new("#1b1d22", "#e6e3dc", "#a8a395", "#3a3d45", "#8ab8e6", true)
}

/// The palette of `theme`.
pub fn themed_palette(theme: &ThemeColors) -> Palette {
    let dark = theme.dark;
    let defaults = if dark {
        dark_theme()
    } else {
        ThemeColors::default()
    };
    let bg = valid(&theme.background, &defaults.background);
    let fg = valid(&theme.text, &defaults.text);
    let muted = valid(&theme.muted_text, &defaults.muted_text);
    let border = valid(&theme.border, &defaults.border);
    let accent = valid(&theme.accent, &defaults.accent);
    let amber = "#f2b33d";
    let pick = |d: f64, l: f64| if dark { d } else { l };
    let mut p = Palette::default();
    p[Role::Background] = bg.clone();
    p[Role::Title] = fg.clone();
    p[Role::NodeFill] = mix(&bg, &accent, pick(0.22, 0.13));
    p[Role::NodeStroke] = mix(&accent, &fg, pick(0.15, 0.3));
    p[Role::NodeText] = fg.clone();
    p[Role::Line] = mix(&muted, &fg, 0.25);
    p[Role::LineText] = fg.clone();
    p[Role::LabelBackground] = bg.clone();
    p[Role::ClusterFill] = mix(&bg, &fg, pick(0.05, 0.035));
    p[Role::ClusterStroke] = mix(&border, &fg, 0.15);
    p[Role::ClusterText] = muted.clone();
    p[Role::NoteFill] = mix(&bg, amber, pick(0.2, 0.3));
    p[Role::NoteStroke] = if dark {
        mix(amber, &bg, 0.35)
    } else {
        mix(amber, &fg, 0.3)
    };
    p[Role::NoteText] = fg.clone();
    p[Role::ActorFill] = p[Role::NodeFill].clone();
    p[Role::ActorStroke] = p[Role::NodeStroke].clone();
    p[Role::ActorText] = fg.clone();
    p[Role::Lifeline] = mix(&border, &muted, 0.5);
    p[Role::ActivationFill] = mix(&bg, &accent, pick(0.35, 0.24));
    p[Role::ActivationStroke] = p[Role::NodeStroke].clone();
    p[Role::FrameStroke] = mix(&muted, &bg, 0.2);
    p[Role::FrameText] = fg.clone();
    p[Role::FrameLabelFill] = mix(&bg, &fg, pick(0.1, 0.07));
    p[Role::NumberFill] = mix(&accent, &fg, 0.15);
    p[Role::NumberText] = text_on(&p[Role::NumberFill], "#1f2430", "#ffffff");
    p[Role::SliceStroke] = bg.clone();
    p[Role::SliceText] = if dark { "#f3f1ec" } else { "#1f2430" }.to_owned();
    p[Role::LegendText] = fg;
    const LIGHT: [&str; SLICE_COUNT] = [
        "#9fc3e6", "#f5c66a", "#eda59e", "#95d3a9", "#c9b6e4", "#8fd0d0", "#f2a96b", "#c3cd94",
        "#e6a4c8", "#b3bccd", "#dcc795", "#a8c9aa",
    ];
    const DEEP: [&str; SLICE_COUNT] = [
        "#3b6e9e", "#8f6a1c", "#a1483e", "#2f7a52", "#6a5296", "#2a7676", "#9a5a26", "#66733a",
        "#8f4a6e", "#4c566b", "#7d6a3f", "#4a6e4d",
    ];
    // Chart series: lines and bar outlines, readable on the background (light: deeper than the
    // pastel fills; dark: lighter than the deep ones).
    const LIGHT_LINE: [&str; SLICE_COUNT] = [
        "#2f6ea8", "#a8740f", "#b2493d", "#2c8350", "#7253a6", "#1f7f80", "#b0601f", "#6a7a2a",
        "#a8467b", "#55617a", "#8a7232", "#4a7d4e",
    ];
    const DARK_LINE: [&str; SLICE_COUNT] = [
        "#8fbce8", "#f0c060", "#f0968b", "#86d3a2", "#c2aaeb", "#7fd0d0", "#f2a76b", "#c6d48c",
        "#eda0c9", "#b3bdd2", "#ddc78f", "#a6cfa8",
    ];
    for i in 0..SLICE_COUNT {
        p[slice_role(i as i32)] = if dark { DEEP[i] } else { LIGHT[i] }.to_owned();
        p[series_role(i as i32)] = if dark { DARK_LINE[i] } else { LIGHT_LINE[i] }.to_owned();
    }
    p[Role::Grid] = mix(&border, &bg, 0.2);
    p
}

/// Brulion's light look (the HTML export's light colours).
pub fn light_palette() -> Palette {
    themed_palette(&ThemeColors::new(
        "#fbf9f4", "#1f2430", "#535a6a", "#e4dfd3", "#2c6aa3", false,
    ))
}

/// Brulion's dark look.
pub fn dark_palette() -> Palette {
    themed_palette(&dark_theme())
}

/// The resolved colour of `paint` ("" for None).
pub fn color_of(paint: &Paint, palette: &Palette) -> String {
    if !paint.color.is_empty() {
        return paint.color.clone();
    }
    if paint.role == Role::None {
        String::new()
    } else {
        palette[paint.role].clone()
    }
}
