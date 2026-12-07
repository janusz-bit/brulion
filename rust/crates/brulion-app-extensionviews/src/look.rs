//! Theme tokens, look maps, and pure colour/style resolution (`ExtensionPageLook` and friends).
//!
//! Mirrors `ExtensionPageLook` (`extensionpageview.h`/`.cpp`), `buttonInk`, `buttonColors`,
//! `toneColor`, `dayInk` (`extensioncharts.cpp`), `chartColors`, and the QML-twin control palettes
//! (`BSegmented`, `BSwitch`, `BSlider`).

use brulion_diagram::{Palette, ThemeColors, themed_palette};
use brulion_extensions::host::{Variant, VariantExt, VariantMap};
use brulion_extensions::viewtree::{ButtonLook, DayState, Tone};

use crate::color::Color;

/// Task checkbox colours (`views::atr::TaskBoxInk`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TaskBoxInk {
    pub open: Color,
    pub closed: Color,
    pub mark: Color,
}

impl Default for TaskBoxInk {
    fn default() -> Self {
        Self {
            open: Color::rgb(0x8c959f),
            closed: Color::rgb(0x3b5bdb),
            mark: Color::rgb(0xffffff),
        }
    }
}

/// Markdown run palette (`editor::atr::PagePalette`).
#[derive(Debug, Clone, PartialEq)]
pub struct PagePalette {
    pub text: Color,
    pub muted: Color,
    pub link: Color,
    pub chip: Color,
    pub tag: Color,
    pub code: Color,
    pub code_background: Color,
    pub highlight_background: Color,
    pub chip_background: Color,
    pub tag_background: Color,
    pub box_radius: f32,
    pub guide: Color,
    pub rule: Color,
    pub background: Color,
    pub body_family: String,
    pub code_family: String,
}

impl Default for PagePalette {
    fn default() -> Self {
        Self {
            text: Color::rgb(0x1f2328),
            muted: Color::rgb(0x6e7781),
            link: Color::rgb(0x3b5bdb),
            chip: Color::rgb(0x5f3dc4),
            tag: Color::rgb(0x2b8a3e),
            code: Color::rgb(0x1f2328),
            code_background: Color::rgba(0x8c959f26),
            highlight_background: Color::rgba(0xffd43b66),
            chip_background: Color::rgba(0x7048e81f),
            tag_background: Color::rgba(0x2b8a3e1f),
            box_radius: 4.0,
            guide: Color::rgba(0x8c959f59),
            rule: Color::rgba(0x8c959f80),
            background: Color::rgb(0xffffff),
            body_family: "Brulion Inter".into(),
            code_family: "Brulion JetBrains Mono".into(),
        }
    }
}

/// ShellExtensionView's theme look: every colour role, size token, and layout flag
/// (`ExtensionPageLook` in `extensionpageview.h`).
#[derive(Debug, Clone, PartialEq)]
pub struct ExtensionPageLook {
    pub text: PagePalette,
    pub fg: Color,
    pub muted: Color,
    pub faint: Color,
    pub link: Color,
    pub accent: Color,
    pub accent_solid: Color,
    pub accent_bg: Color,
    pub on_accent: Color,
    pub background: Color,
    pub card: Color,
    pub card_border: Color,
    pub border: Color,
    pub focus_ring: Color,
    pub hover: Color,
    pub pressed: Color,
    pub sunken: Color,
    pub segment: Color,
    pub segment_border: Color,
    pub segment_track: Color,
    pub success_text: Color,
    pub success_bg: Color,
    pub danger_text: Color,
    pub danger_bg: Color,
    pub warning_text: Color,
    pub warning_bg: Color,
    pub info_text: Color,
    pub info_bg: Color,
    pub track: Color,
    pub button_border: Color,
    pub button_border_hover: Color,
    pub switch_off: Color,
    pub switch_knob: Color,
    pub skipped_bg: Color,
    pub task_box: TaskBoxInk,
    pub text_size: f32,
    pub small_size: f32,
    pub caption_size: f32,
    pub title_size: f32,
    pub heading_size: f32,
    pub line_height: f32,
    pub tight_line_height: f32,
    pub radius: f32,
    pub small_radius: f32,
    pub card_radius: f32,
    pub control_height: f32,
    pub icon_size: f32,
    pub menu_icon_size: f32,
    pub small_button_height: f32,
    pub spacing: f32,
    pub card_pad: f32,
    pub inset: f32,
    pub maximum_width: f32,
    pub touch: bool,
    pub dark: bool,
    pub reduced_motion: bool,
    pub embedded: bool,
    pub today: String,
    /// First day of the week, `1` (Monday) ..= `7` (Sunday).
    pub week_start: i32,
    pub weekdays: Vec<String>,
    pub label: String,
    pub ui_family: String,
}

impl Default for ExtensionPageLook {
    fn default() -> Self {
        Self {
            text: PagePalette::default(),
            fg: Color::rgb(0x1f2328),
            muted: Color::rgb(0x6e7781),
            faint: Color::rgb(0x8c959f),
            link: Color::rgb(0x3b5bdb),
            accent: Color::rgb(0x3b5bdb),
            accent_solid: Color::rgb(0x3b5bdb),
            accent_bg: Color::rgba(0x3b5bdb1f),
            on_accent: Color::rgb(0xffffff),
            background: Color::rgb(0xffffff),
            card: Color::rgb(0xffffff),
            card_border: Color::rgb(0xeaeef2),
            border: Color::rgb(0xd0d7de),
            focus_ring: Color::rgb(0x3b5bdb),
            hover: Color::rgba(0x8c959f1f),
            pressed: Color::rgba(0x8c959f33),
            sunken: Color::rgb(0xf0f2f4),
            segment: Color::rgb(0xffffff),
            segment_border: Color::rgb(0xd0d7de),
            segment_track: Color::rgb(0xeaeef2),
            success_text: Color::rgb(0x1a7f37),
            success_bg: Color::rgba(0x1a7f3726),
            danger_text: Color::rgb(0xcf222e),
            danger_bg: Color::rgba(0xcf222e1f),
            warning_text: Color::rgb(0x9a6700),
            warning_bg: Color::rgba(0x9a670026),
            info_text: Color::rgb(0x0969da),
            info_bg: Color::rgba(0x0969da1f),
            track: Color::rgba(0x1f232814),
            button_border: Color::rgb(0x8c959f),
            button_border_hover: Color::rgb(0x6e7781),
            switch_off: Color::rgb(0x6e7781),
            switch_knob: Color::rgb(0xffffff),
            skipped_bg: Color::rgba(0x8c959f26),
            task_box: TaskBoxInk::default(),
            text_size: 14.0,
            small_size: 12.0,
            caption_size: 11.0,
            title_size: 16.0,
            heading_size: 18.0,
            line_height: 1.5,
            tight_line_height: 1.25,
            radius: 8.0,
            small_radius: 7.0,
            card_radius: 12.0,
            control_height: 32.0,
            icon_size: 16.0,
            menu_icon_size: 16.0,
            small_button_height: 28.0,
            spacing: 8.0,
            card_pad: 16.0,
            inset: 16.0,
            maximum_width: 720.0,
            touch: false,
            dark: false,
            reduced_motion: false,
            embedded: false,
            today: String::new(),
            week_start: 1,
            weekdays: Vec::new(),
            label: String::new(),
            ui_family: String::new(),
        }
    }
}

fn color_at(map: &VariantMap, key: &str, fallback: Color) -> Color {
    match map.get(key) {
        Some(Variant::String(s)) => Color::parse_css(s, fallback),
        _ => fallback,
    }
}

fn number_at(map: &VariantMap, key: &str, fallback: f32) -> f32 {
    let Some(v) = map.get(key) else {
        return fallback;
    };
    let parsed = match v {
        Variant::Double(d) => Some(*d as f32),
        Variant::Int(n) => Some(*n as f32),
        Variant::String(s) => s.trim().parse::<f32>().ok(),
        _ => None,
    };
    match parsed {
        Some(n) if n.is_finite() => n,
        _ => fallback,
    }
}

fn flag_at(map: &VariantMap, key: &str) -> bool {
    map.get(key).is_some_and(VariantExt::to_bool)
}

fn string_at(map: &VariantMap, key: &str) -> String {
    map.get(key).map(Variant::to_qstring).unwrap_or_default()
}

impl ExtensionPageLook {
    /// Parses a look map by key name (`ExtensionPageLook::fromMap`), keeping defaults for absent
    /// or malformed fields.
    pub fn from_map(map: &VariantMap) -> Self {
        let mut l = Self::default();
        l.fg = color_at(map, "fg", l.fg);
        l.muted = color_at(map, "muted", l.muted);
        l.faint = color_at(map, "faint", l.faint);
        l.link = color_at(map, "link", l.link);
        l.accent = color_at(map, "accent", l.accent);
        l.accent_solid = color_at(map, "accentSolid", l.accent_solid);
        l.accent_bg = color_at(map, "accentBg", l.accent_bg);
        l.on_accent = color_at(map, "onAccent", l.on_accent);
        l.background = color_at(map, "background", l.background);
        l.card = color_at(map, "card", l.card);
        l.card_border = color_at(map, "cardBorder", l.card_border);
        l.border = color_at(map, "border", l.border);
        l.focus_ring = color_at(map, "focusRing", l.focus_ring);
        l.hover = color_at(map, "hover", l.hover);
        l.pressed = color_at(map, "pressed", l.pressed);
        l.sunken = color_at(map, "sunken", l.sunken);
        l.segment = color_at(map, "segment", l.segment);
        l.segment_border = color_at(map, "segmentBorder", l.segment_border);
        l.segment_track = color_at(map, "segmentTrack", l.segment_track);
        l.success_text = color_at(map, "successText", l.success_text);
        l.success_bg = color_at(map, "successBg", l.success_bg);
        l.danger_text = color_at(map, "dangerText", l.danger_text);
        l.danger_bg = color_at(map, "dangerBg", l.danger_bg);
        l.warning_text = color_at(map, "warningText", l.warning_text);
        l.warning_bg = color_at(map, "warningBg", l.warning_bg);
        l.info_text = color_at(map, "infoText", l.info_text);
        l.info_bg = color_at(map, "infoBg", l.info_bg);
        l.track = color_at(map, "track", l.track);
        l.button_border = color_at(map, "buttonBorder", l.button_border);
        l.button_border_hover = color_at(map, "buttonBorderHover", l.button_border_hover);
        l.switch_off = color_at(map, "switchOff", l.switch_off);
        l.switch_knob = color_at(map, "switchKnob", l.switch_knob);
        l.skipped_bg = color_at(map, "skippedBg", l.skipped_bg);

        l.text_size = number_at(map, "textSize", l.text_size);
        l.small_size = number_at(map, "smallSize", l.small_size);
        l.caption_size = number_at(map, "captionSize", l.caption_size);
        l.title_size = number_at(map, "titleSize", l.title_size);
        l.heading_size = number_at(map, "headingSize", l.heading_size);
        l.line_height = number_at(map, "lineHeight", l.line_height);
        l.tight_line_height = number_at(map, "tightLineHeight", l.tight_line_height);
        l.radius = number_at(map, "radius", l.radius);
        l.small_radius = number_at(map, "smallRadius", l.small_radius);
        l.card_radius = number_at(map, "cardRadius", l.card_radius);
        l.control_height = number_at(map, "controlHeight", l.control_height);
        l.icon_size = number_at(map, "iconSize", l.icon_size);
        l.menu_icon_size = number_at(map, "menuIconSize", l.menu_icon_size);
        l.small_button_height = number_at(map, "smallButtonHeight", l.small_button_height);
        l.spacing = number_at(map, "spacing", l.spacing);
        l.card_pad = number_at(map, "cardPad", l.card_pad);
        l.inset = number_at(map, "inset", l.inset);
        l.maximum_width = number_at(map, "maximumWidth", l.maximum_width);

        l.ui_family = string_at(map, "uiFamily");
        l.touch = flag_at(map, "touch");
        l.dark = flag_at(map, "dark");
        l.reduced_motion = flag_at(map, "reducedMotion");
        l.embedded = flag_at(map, "embedded");
        l.today = string_at(map, "today");
        l.week_start = map
            .get("weekStart")
            .map_or(1, |v| (v.to_i64() as i32).clamp(1, 7));
        l.weekdays = map
            .get("weekdays")
            .map(Variant::to_string_list)
            .unwrap_or_default();
        l.label = string_at(map, "label");
        l.task_box = TaskBoxInk {
            open: color_at(map, "boxOpen", l.task_box.open),
            closed: color_at(map, "boxClosed", l.task_box.closed),
            mark: color_at(map, "boxMark", l.task_box.mark),
        };
        l.text.text = l.fg;
        l.text.muted = l.muted;
        l.text.link = l.link;
        l.text.background = l.background;
        let editor = string_at(map, "editorFamily");
        if !editor.is_empty() {
            l.text.body_family = editor;
        } else if !l.ui_family.is_empty() {
            l.text.body_family = l.ui_family.clone();
        }
        l
    }

    /// Resolved font family for charts (`ui_family` or `"Brulion Inter"`).
    pub fn chart_family(&self) -> &str {
        if self.ui_family.is_empty() {
            "Brulion Inter"
        } else {
            &self.ui_family
        }
    }
}

/// A styled button's foreground, fill, and border colours (`extensionpageview.cpp` `ButtonInk`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonInk {
    pub ink: Color,
    pub tint: Color,
    pub frame: Color,
}

/// Resolves a styled button's colours from its `ButtonLook` (`extensionpageview.cpp` `buttonInk`).
pub fn button_ink(look: &ExtensionPageLook, b: &ButtonLook) -> ButtonInk {
    if b.primary {
        return ButtonInk {
            ink: look.on_accent,
            tint: look.accent_solid,
            frame: look.accent_solid,
        };
    }
    let (ink, tint) = match b.tone {
        Tone::None => (look.fg, look.card),
        Tone::Success => (look.success_text, look.success_bg),
        Tone::Danger => (look.danger_text, look.danger_bg),
        Tone::Accent => (look.accent, look.accent_bg),
        Tone::Warning => (look.warning_text, look.warning_bg),
        Tone::Info => (look.info_text, look.info_bg),
    };
    let frame = if b.tone == Tone::None {
        look.border
    } else {
        ink.faded_by(0.35)
    };
    ButtonInk { ink, tint, frame }
}

/// Small button visual variant (`ExtensionPageView::ButtonStyle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonStyle {
    #[default]
    Secondary,
    Primary,
    Ghost,
}

/// Surface and ink colours for a small button (`ExtensionPageView::buttonColors`).
pub fn button_colors(look: &ExtensionPageLook, style: ButtonStyle) -> (Color, Color) {
    match style {
        ButtonStyle::Primary => (look.accent_solid, look.on_accent),
        ButtonStyle::Ghost => (Color::transparent(), look.fg),
        ButtonStyle::Secondary => (look.card, look.fg),
    }
}

/// Hover and active surface colours for a button surface (`over(hover/pressed, surface)`).
pub fn button_state_surfaces(look: &ExtensionPageLook, surface: Color) -> (Color, Color) {
    (look.hover.over(surface), look.pressed.over(surface))
}

/// Text/icon colour for a semantic tone (`ExtensionPageView::toneColor`).
pub fn tone_color(look: &ExtensionPageLook, tone: Tone, muted: bool) -> Color {
    match tone {
        Tone::Success => look.success_text,
        Tone::Danger => look.danger_text,
        Tone::Accent => look.accent,
        Tone::Warning => look.warning_text,
        Tone::Info => look.info_text,
        Tone::None => {
            if muted {
                look.muted
            } else {
                look.fg
            }
        }
    }
}

/// Progress bar fill colour (`ExtensionPageView::progress`).
pub fn progress_fill(look: &ExtensionPageLook, tone: Tone) -> Color {
    match tone {
        Tone::Success => look.success_text,
        Tone::Danger => look.danger_text,
        Tone::Warning => look.warning_text,
        _ => look.accent,
    }
}

/// A month day cell's fill and number colours (`ExtensionPageView::DayInk`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayInk {
    pub fill: Color,
    pub number: Color,
}

/// Resolves a month day cell's fill and number colours (`ExtensionPageView::dayInk`).
pub fn day_ink(look: &ExtensionPageLook, state: DayState, today: bool) -> DayInk {
    let (fill, number) = match state {
        DayState::Rest => (Color::transparent(), look.muted),
        DayState::Outside | DayState::Future => (Color::transparent(), look.faint),
        DayState::Due => (Color::transparent(), look.fg),
        DayState::Done => (look.success_bg, look.success_text),
        DayState::Skipped => (look.skipped_bg, look.muted),
        DayState::Missed => (look.danger_bg, look.danger_text),
    };
    let plain = today && state != DayState::Done && state != DayState::Missed;
    DayInk {
        fill,
        number: if plain { look.fg } else { number },
    }
}

/// Resolved colours for a `brulion.ui.toggle` (`BSwitch` twin, `extensionfields.cpp:407-414`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwitchLook {
    pub text: Color,
    pub muted: Color,
    pub track_off: Color,
    pub track_on: Color,
    pub knob: Color,
    pub text_size: f32,
    pub touch: bool,
}

/// Resolves `BSwitch` colours for a toggle in state `on`.
pub fn switch_look(look: &ExtensionPageLook, on: bool) -> SwitchLook {
    SwitchLook {
        text: look.fg,
        muted: look.muted,
        track_off: look.switch_off,
        track_on: look.link,
        knob: if on && look.dark {
            look.background
        } else {
            look.switch_knob
        },
        text_size: look.text_size,
        touch: look.touch,
    }
}

/// Resolved colours for a `brulion.ui.slider` (`BSlider` twin, `extensionfields.cpp:431-435`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SliderLook {
    pub rail: Color,
    pub fill: Color,
    pub knob: Color,
    pub touch: bool,
}

/// Resolves `BSlider` colours from `look`.
pub fn slider_look(look: &ExtensionPageLook) -> SliderLook {
    SliderLook {
        rail: look.switch_off,
        fill: look.link,
        knob: look.card,
        touch: look.touch,
    }
}

/// Resolved colours for `brulion.ui.tabs` (`BSegmented` twin, `extensionparts.cpp:82-90`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabsLook {
    pub text: Color,
    pub band: Color,
    pub band_border: Color,
    pub raised: Color,
    pub raised_border: Color,
    pub text_size: f32,
    pub radius: f32,
    pub touch: bool,
}

/// Resolves `BSegmented` colours from `look`.
pub fn tabs_look(look: &ExtensionPageLook) -> TabsLook {
    TabsLook {
        text: look.fg,
        band: look.sunken,
        band_border: look.segment_track,
        raised: look.segment,
        raised_border: look.segment_border,
        text_size: look.text_size,
        radius: look.radius,
        touch: look.touch,
    }
}

/// Converts the look's chart tokens into `brulion_diagram::ThemeColors`
/// (`ExtensionPageView::chartColors`).
pub fn chart_theme_colors(look: &ExtensionPageLook) -> ThemeColors {
    ThemeColors::new(
        &look.sunken.to_hex(),
        &look.fg.to_hex(),
        &look.muted.to_hex(),
        &look.border.to_hex(),
        &look.accent.to_hex(),
        look.dark,
    )
}

/// Builds the themed diagram palette for charts drawn in an extension view.
pub fn chart_palette(look: &ExtensionPageLook) -> Palette {
    themed_palette(&chart_theme_colors(look))
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_extensions::vtext;

    #[test]
    fn from_map_reads_colours_sizes_flags_and_fonts() {
        let mut map = VariantMap::new();
        map.insert("card".into(), vtext("#f0f0ff"));
        map.insert("segmentTrack".into(), vtext("transparent"));
        map.insert("dark".into(), Variant::Bool(true));
        map.insert("touch".into(), Variant::Bool(true));
        map.insert("weekStart".into(), Variant::Int(99));
        map.insert("today".into(), vtext("2026-11-30"));
        map.insert("label".into(), vtext("Widok"));
        map.insert("uiFamily".into(), vtext("Inter"));
        map.insert("controlHeight".into(), Variant::Double(44.0));
        map.insert(
            "weekdays".into(),
            Variant::StringList(vec!["pn".into(), "wt".into(), "śr".into()]),
        );

        let look = ExtensionPageLook::from_map(&map);
        assert_eq!(look.card, Color::rgb(0xf0f0ff));
        assert!(look.segment_track.is_transparent());
        assert!(look.dark);
        assert!(look.touch);
        assert_eq!(look.week_start, 7);
        assert_eq!(look.today, "2026-11-30");
        assert_eq!(look.label, "Widok");
        assert_eq!(look.ui_family, "Inter");
        assert_eq!(look.text.body_family, "Inter");
        assert_eq!(look.control_height, 44.0);
        assert_eq!(look.weekdays, vec!["pn", "wt", "śr"]);
    }

    #[test]
    fn dark_qml_twins_colours() {
        let mut map = VariantMap::new();
        map.insert("segment".into(), vtext("#3e3e43"));
        map.insert("segmentBorder".into(), vtext("#7a7a84"));
        map.insert("segmentTrack".into(), vtext("transparent"));
        map.insert("sunken".into(), vtext("#141417"));
        map.insert("card".into(), vtext("#1c1c20"));
        map.insert("link".into(), vtext("#86b7ff"));
        map.insert("background".into(), vtext("#000001"));
        map.insert("switchKnob".into(), vtext("#fffffe"));
        map.insert("switchOff".into(), vtext("#5a5a64"));
        map.insert("dark".into(), Variant::Bool(true));

        let look = ExtensionPageLook::from_map(&map);
        let tabs = tabs_look(&look);
        assert_eq!(tabs.raised, Color::rgb(0x3e3e43));
        assert_eq!(tabs.raised_border, Color::rgb(0x7a7a84));
        assert_eq!(tabs.band, Color::rgb(0x141417));
        assert!(tabs.band_border.is_transparent());

        let slider = slider_look(&look);
        assert_eq!(slider.knob, Color::rgb(0x1c1c20));
        assert_eq!(slider.fill, Color::rgb(0x86b7ff));
        assert_eq!(slider.rail, Color::rgb(0x5a5a64));

        assert_eq!(switch_look(&look, false).knob, Color::rgb(0xfffffe));
        assert_eq!(switch_look(&look, true).knob, Color::rgb(0x000001));
    }
}
