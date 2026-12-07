//! Theme palette, Nocny 2 design tokens, WCAG 2 contrast derivation, overrides, CSS custom
//! properties, and font family filtering (`src/app/ui/themepalette.{h,cpp}`).

use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

use brulion_extensions::{Variant, VariantMap};
use brulion_util::strings::utf16_len;
use brulion_util::unicode::case_fold;
use regex::Regex;

/// An opaque sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// Construct from individual 8-bit channels.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Construct from a 24-bit `0xRRGGBB` value.
    pub const fn from_hex(v: u32) -> Self {
        Self {
            r: ((v >> 16) & 0xff) as u8,
            g: ((v >> 8) & 0xff) as u8,
            b: (v & 0xff) as u8,
        }
    }
}

const WHITE: Rgb = Rgb::from_hex(0xffffff);
const BLACK: Rgb = Rgb::from_hex(0x000000);

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn linear(channel: u8) -> f64 {
    let v = f64::from(channel) / 255.0;
    if v <= 0.03928 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[derive(Clone, Copy)]
struct Hsl {
    h: f64, // 0 … 1
    s: f64,
    l: f64,
}

fn to_hsl(c: Rgb) -> Hsl {
    let r = f64::from(c.r) / 255.0;
    let g = f64::from(c.g) / 255.0;
    let b = f64::from(c.b) / 255.0;
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let l = (mx + mn) / 2.0;
    let d = mx - mn;
    if d <= 0.0 {
        return Hsl { h: 0.0, s: 0.0, l };
    }
    let s = if l > 0.5 {
        d / (2.0 - mx - mn)
    } else {
        d / (mx + mn)
    };
    let mut h = if mx == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;
    Hsl { h, s, l }
}

fn hue_channel(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 0.5 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}

fn round_channel(v: f64) -> u8 {
    if !v.is_finite() {
        return 0;
    }
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

fn from_hsl(c: Hsl) -> Rgb {
    let l = c.l.clamp(0.0, 1.0);
    if c.s <= 0.0 {
        let gray = round_channel(l);
        return Rgb::new(gray, gray, gray);
    }
    let q = if l < 0.5 {
        l * (1.0 + c.s)
    } else {
        l + c.s - l * c.s
    };
    let p = 2.0 * l - q;
    Rgb::new(
        round_channel(hue_channel(p, q, c.h + 1.0 / 3.0)),
        round_channel(hue_channel(p, q, c.h)),
        round_channel(hue_channel(p, q, c.h - 1.0 / 3.0)),
    )
}

fn shifted(c: Rgb, delta: f64) -> Rgb {
    let mut h = to_hsl(c);
    h.l = (h.l + delta).clamp(0.0, 1.0);
    from_hsl(h)
}

fn adjust_until(start: Rgb, darker: bool, mut ok: impl FnMut(Rgb) -> bool) -> Rgb {
    if ok(start) {
        return start;
    }
    let mut h = to_hsl(start);
    let step = if darker { -0.005 } else { 0.005 };
    for _ in 0..200 {
        h.l = (h.l + step).clamp(0.0, 1.0);
        let c = from_hsl(h);
        if ok(c) {
            return c;
        }
        if h.l <= 0.0 || h.l >= 1.0 {
            break;
        }
    }
    if darker { BLACK } else { WHITE }
}

/// Surfaces text must be readable on: the page, cards and dialogs, wells, and the new look's panes.
pub fn text_surfaces(s: &Surface) -> Vec<Rgb> {
    let mut out = vec![s.bg, s.bg_elevated, s.bg_sunken];
    for pane in [s.bg_rail, s.bg_pane] {
        if !out.contains(&pane) {
            out.push(pane);
        }
    }
    out
}

/// `"#rgb"` or `"#rrggbb"` (any case, surrounding spaces allowed); `None` for anything else.
pub fn parse_color(text: &str) -> Option<Rgb> {
    let t = text.trim();
    let bytes = t.as_bytes();
    if !bytes.starts_with(b"#") || (bytes.len() != 4 && bytes.len() != 7) {
        return None;
    }
    let mut v = [0u8; 6];
    for (slot, &b) in v.iter_mut().zip(&bytes[1..]) {
        *slot = hex_digit(b)?;
    }
    if bytes.len() == 4 {
        Some(Rgb::new(v[0] * 17, v[1] * 17, v[2] * 17))
    } else {
        Some(Rgb::new(
            v[0] * 16 + v[1],
            v[2] * 16 + v[3],
            v[4] * 16 + v[5],
        ))
    }
}

/// `"#rrggbb"`, lower case.
pub fn to_hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// `"#aarrggbb"` (QML's colour string with alpha), lower case.
pub fn to_hex_argb(c: Rgb, alpha: f64) -> String {
    let a = round_channel(alpha);
    format!("#{a:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// WCAG 2 relative luminance, `0.0 ..= 1.0`.
pub fn relative_luminance(c: Rgb) -> f64 {
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

/// WCAG 2 contrast ratio, `1.0 ..= 21.0`.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `fg` with opacity `alpha` composited over `bg` (rounded to 8 bits, as drawn).
pub fn over(fg: Rgb, alpha: f64, bg: Rgb) -> Rgb {
    let mix = |f: u8, b: u8| -> u8 {
        let v = f64::from(f) * alpha + f64::from(b) * (1.0 - alpha);
        if !v.is_finite() {
            0
        } else {
            v.round().clamp(0.0, 255.0) as u8
        }
    };
    Rgb::new(mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b))
}

// ---- Surfaces -------------------------------------------------------------------------------

/// The surface colours of one background variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Surface {
    pub bg: Rgb,
    pub bg_elevated: Rgb,
    pub bg_elevated2: Rgb,
    pub bg_sunken: Rgb,
    pub border: Rgb,
    pub border_subtle: Rgb,
    pub border_strong: Rgb,
    pub border_control: Rgb,
    /// The new look's rail / status bar (Layer 0); `bg_sunken` in classic looks.
    pub bg_rail: Rgb,
    /// The new look's page tree / tab strip (Layer 1); `bg_sunken` in classic looks.
    pub bg_pane: Rgb,
}

#[allow(clippy::too_many_arguments)]
const fn layers(
    bg: Rgb,
    bg_elevated: Rgb,
    bg_elevated2: Rgb,
    bg_sunken: Rgb,
    border: Rgb,
    border_subtle: Rgb,
    border_strong: Rgb,
    border_control: Rgb,
) -> Surface {
    Surface {
        bg,
        bg_elevated,
        bg_elevated2,
        bg_sunken,
        border,
        border_subtle,
        border_strong,
        border_control,
        bg_rail: bg_sunken,
        bg_pane: bg_sunken,
    }
}

fn classic_surface(name: &str, dark: bool) -> Surface {
    if dark {
        match name {
            "slate" => layers(
                Rgb::from_hex(0x1c2130),
                Rgb::from_hex(0x232a3b),
                Rgb::from_hex(0x2b3245),
                Rgb::from_hex(0x171b28),
                Rgb::from_hex(0x343c51),
                Rgb::from_hex(0x2b3245),
                Rgb::from_hex(0x48526b),
                Rgb::from_hex(0x6c7793),
            ),
            "ink" => layers(
                Rgb::from_hex(0x1e1d1a),
                Rgb::from_hex(0x282723),
                Rgb::from_hex(0x312f2b),
                Rgb::from_hex(0x151412),
                Rgb::from_hex(0x33312c),
                Rgb::from_hex(0x262521),
                Rgb::from_hex(0x4a473f),
                Rgb::from_hex(0x8a8477),
            ),
            "black" => layers(
                Rgb::from_hex(0x000000),
                Rgb::from_hex(0x0d0f13),
                Rgb::from_hex(0x1c2027),
                Rgb::from_hex(0x08090b),
                Rgb::from_hex(0x262a32),
                Rgb::from_hex(0x1a1d23),
                Rgb::from_hex(0x3a404d),
                Rgb::from_hex(0x6c7793),
            ),
            // "graphite", the default
            _ => layers(
                Rgb::from_hex(0x1e1f24),
                Rgb::from_hex(0x27292f),
                Rgb::from_hex(0x30323a),
                Rgb::from_hex(0x16171b),
                Rgb::from_hex(0x34363e),
                Rgb::from_hex(0x2a2c33),
                Rgb::from_hex(0x474a54),
                Rgb::from_hex(0x6c7793),
            ),
        }
    } else if name == "white" {
        layers(
            Rgb::from_hex(0xffffff),
            Rgb::from_hex(0xffffff),
            Rgb::from_hex(0xffffff),
            Rgb::from_hex(0xf4f5f7),
            Rgb::from_hex(0xe2e4e9),
            Rgb::from_hex(0xeceef2),
            Rgb::from_hex(0xc7cbd3),
            Rgb::from_hex(0x828895),
        )
    } else {
        // "paper", the default
        layers(
            Rgb::from_hex(0xfbf7ee),
            Rgb::from_hex(0xfffdf7),
            Rgb::from_hex(0xfffefb),
            Rgb::from_hex(0xf3eee2),
            Rgb::from_hex(0xe4dccb),
            Rgb::from_hex(0xece6d8),
            Rgb::from_hex(0xcdc2ab),
            Rgb::from_hex(0x928775),
        )
    }
}

/// The new look's surface of a mode: `"nocny2"` (dark) or `"papier2"` (light).
pub const fn new_look_surface(dark: bool) -> &'static str {
    if dark { "nocny2" } else { "papier2" }
}

/// `"paper"` | `"white"` (light) or `"graphite"` | `"ink"` | `"black"` | `"slate"` (dark), and
/// the new look's `"papier2"` / `"nocny2"`; unknown → `"paper"` / `"graphite"`.
pub fn surface(name: &str, dark: bool) -> Surface {
    if dark && name == "nocny2" {
        let mut s = layers(
            Rgb::from_hex(0x000000),
            Rgb::from_hex(0x1c1c20),
            Rgb::from_hex(0x26262b),
            Rgb::from_hex(0x141417),
            Rgb::from_hex(0x26262b),
            Rgb::from_hex(0x1c1c20),
            Rgb::from_hex(0x3a3a42),
            Rgb::from_hex(0x7a7a84),
        );
        s.bg_rail = Rgb::from_hex(0x08080a);
        s.bg_pane = Rgb::from_hex(0x0e0e11);
        return s;
    }
    if !dark && name == "papier2" {
        let mut s = layers(
            Rgb::from_hex(0xfbfcfd),
            Rgb::from_hex(0xffffff),
            Rgb::from_hex(0xffffff),
            Rgb::from_hex(0xf0f2f5),
            Rgb::from_hex(0xd8dde4),
            Rgb::from_hex(0xe3e7ec),
            Rgb::from_hex(0xc3c9d2),
            Rgb::from_hex(0x7b828d),
        );
        s.bg_rail = Rgb::from_hex(0xe9ecf0);
        s.bg_pane = Rgb::from_hex(0xf0f2f5);
        return s;
    }
    classic_surface(name, dark)
}

/// Known names of the light (`dark` false) or dark surfaces, the default first.
pub fn surface_names(dark: bool) -> &'static [&'static str] {
    if dark {
        &["graphite", "ink", "black", "slate"]
    } else {
        &["paper", "white"]
    }
}

// ---- Accent ---------------------------------------------------------------------------------

/// The accent family (`accentBg` is `accent` with [`accent_bg_alpha`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accent {
    /// Marks: today's date, the tab underline, drop targets (≥ 3:1 on `bg`).
    pub accent: Rgb,
    pub accent_hover: Rgb,
    /// Text on any surface and on `accentBg` (≥ 4.5:1).
    pub accent_text: Rgb,
    /// Solid fill under `on_accent` text (≥ 4.5:1).
    pub accent_solid: Rgb,
    /// Text on `accent_solid`: white, or dark ink on dark-mode coral.
    pub on_accent: Rgb,
}

/// Opacity of `accentBg` over the surface.
pub const fn accent_bg_alpha(dark: bool) -> f64 {
    if dark { 0.18 } else { 0.12 }
}

/// The accent presets, the default (`"coral"`) first; `"custom"` is not among them.
pub fn accent_names() -> &'static [&'static str] {
    &[
        "coral", "red", "blue", "green", "teal", "violet", "graphite",
    ]
}

/// The base colour of a preset in a mode (what [`derive_accent`] starts from).
pub fn accent_base(name: &str, dark: bool) -> Rgb {
    match name {
        "coral" => {
            if dark {
                Rgb::from_hex(0xff7a66)
            } else {
                Rgb::from_hex(0xc4422f)
            }
        }
        "blue" => Rgb::from_hex(0x3b7dd8),
        "green" => Rgb::from_hex(0x2e9a5a),
        "teal" => Rgb::from_hex(0x13958b),
        "violet" => Rgb::from_hex(0x8a5cd6),
        "graphite" => Rgb::from_hex(0x5f6675),
        _ => Rgb::from_hex(0xe2574c),
    }
}

/// A readable accent family from any colour on surface `s` of the mode.
pub fn derive_accent(base: Rgb, dark: bool, s: &Surface) -> Accent {
    let surfaces = text_surfaces(s);
    let passes = |c: Rgb, ratio: f64, on: &[Rgb]| on.iter().all(|&bg| contrast(c, bg) >= ratio);
    let accent = adjust_until(base, !dark, |c| passes(c, 3.0, &surfaces));
    let mut tinted = surfaces.clone();
    for &bg in &surfaces {
        tinted.push(over(accent, accent_bg_alpha(dark), bg));
    }
    let accent_text = adjust_until(accent, !dark, |c| passes(c, 4.5, &tinted));
    let accent_solid = adjust_until(accent, true, |c| contrast(WHITE, c) >= 4.5);
    let accent_hover = shifted(accent, if dark { 0.05 } else { -0.05 });
    Accent {
        accent,
        accent_hover,
        accent_text,
        accent_solid,
        on_accent: WHITE,
    }
}

/// The accent family of preset `name` (`"custom"`: `custom`, `"#rrggbb"`; malformed or unknown →
/// `"coral"`, the default).
pub fn accent(name: &str, custom: &str, dark: bool, s: &Surface, new_look: bool) -> Accent {
    let known_non_coral = name != "coral" && accent_names().contains(&name);
    let coral = name != "custom" && name != "red" && !known_non_coral;
    let custom_parsed = if name == "custom" {
        parse_color(custom)
    } else {
        None
    };
    if new_look && (coral || (name == "custom" && custom_parsed.is_none())) {
        if dark {
            return Accent {
                accent: Rgb::from_hex(0xff7a66),
                accent_hover: Rgb::from_hex(0xff8a78),
                accent_text: Rgb::from_hex(0xff8a78),
                accent_solid: Rgb::from_hex(0xff7a66),
                on_accent: Rgb::from_hex(0x1a0703),
            };
        }
        return Accent {
            accent: Rgb::from_hex(0xb8461c),
            accent_hover: Rgb::from_hex(0xa63f19),
            accent_text: Rgb::from_hex(0xa63f19),
            accent_solid: Rgb::from_hex(0xb8461c),
            on_accent: WHITE,
        };
    }
    if let Some(c) = custom_parsed {
        return derive_accent(c, dark, s);
    }
    if name == "red" {
        if dark {
            return Accent {
                accent: Rgb::from_hex(0xe2574c),
                accent_hover: Rgb::from_hex(0xec6a5f),
                accent_text: Rgb::from_hex(0xef7a6f),
                accent_solid: Rgb::from_hex(0xc4463a),
                on_accent: WHITE,
            };
        }
        return Accent {
            accent: Rgb::from_hex(0xe2574c),
            accent_hover: Rgb::from_hex(0xd14b40),
            accent_text: Rgb::from_hex(0xad3e2c),
            accent_solid: Rgb::from_hex(0xc4463a),
            on_accent: WHITE,
        };
    }
    if known_non_coral {
        return derive_accent(accent_base(name, dark), dark, s);
    }
    let mut a = derive_accent(accent_base("coral", dark), dark, s);
    if dark {
        a.accent_solid = a.accent;
        a.on_accent = Rgb::from_hex(0x2b0a05);
    }
    a
}

// ---- Text, Roles, Syntax --------------------------------------------------------------------

/// The text colours of a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextColors {
    pub fg: Rgb,
    pub fg_muted: Rgb,
    pub fg_faint: Rgb,
    pub link: Rgb,
    pub link_missing: Rgb,
    pub tag_fg: Rgb,
    pub danger_text: Rgb,
    pub warning_text: Rgb,
    pub success_text: Rgb,
    pub chip_due_fg: Rgb,
    pub chip_scheduled_fg: Rgb,
    pub chip_reminder_fg: Rgb,
    pub chip_recurrence_fg: Rgb,
}

/// The text colours of the mode; `"ink"` has warm ones of its own, `"nocny2"` / `"papier2"` the
/// new look's.
pub fn text_colors(dark: bool, surface_name: &str) -> TextColors {
    if dark && surface_name == "nocny2" {
        return TextColors {
            fg: Rgb::from_hex(0xededf0),
            fg_muted: Rgb::from_hex(0xa9a9b1),
            fg_faint: Rgb::from_hex(0x94949c),
            link: Rgb::from_hex(0x86b7ff),
            link_missing: Rgb::from_hex(0xa9a9b1),
            tag_fg: Rgb::from_hex(0xb9a2ff),
            danger_text: Rgb::from_hex(0xff6e88),
            warning_text: Rgb::from_hex(0xf2b33d),
            success_text: Rgb::from_hex(0x7fd1a8),
            chip_due_fg: Rgb::from_hex(0xa9a9b1),
            chip_scheduled_fg: Rgb::from_hex(0xa9a9b1),
            chip_reminder_fg: Rgb::from_hex(0xf2b33d),
            chip_recurrence_fg: Rgb::from_hex(0xa9a9b1),
        };
    }
    if !dark && surface_name == "papier2" {
        return TextColors {
            fg: Rgb::from_hex(0x1f2430),
            fg_muted: Rgb::from_hex(0x4c5361),
            fg_faint: Rgb::from_hex(0x5b616e),
            link: Rgb::from_hex(0x2a5fc0),
            link_missing: Rgb::from_hex(0x4c5361),
            tag_fg: Rgb::from_hex(0x6a4bd6),
            danger_text: Rgb::from_hex(0xc01f43),
            warning_text: Rgb::from_hex(0x8a5900),
            success_text: Rgb::from_hex(0x1b7046),
            chip_due_fg: Rgb::from_hex(0x4c5361),
            chip_scheduled_fg: Rgb::from_hex(0x4c5361),
            chip_reminder_fg: Rgb::from_hex(0x8a5900),
            chip_recurrence_fg: Rgb::from_hex(0x4c5361),
        };
    }
    if dark && surface_name == "ink" {
        return TextColors {
            fg: Rgb::from_hex(0xede8de),
            fg_muted: Rgb::from_hex(0xbdb6a8),
            fg_faint: Rgb::from_hex(0xa19a8d),
            link: Rgb::from_hex(0x93bceb),
            link_missing: Rgb::from_hex(0xb9a3d8),
            tag_fg: Rgb::from_hex(0xc9a2f0),
            danger_text: Rgb::from_hex(0xf3877c),
            warning_text: Rgb::from_hex(0xf2b33d),
            success_text: Rgb::from_hex(0x84d0a6),
            chip_due_fg: Rgb::from_hex(0xb9d4ee),
            chip_scheduled_fg: Rgb::from_hex(0xc7b5e2),
            chip_reminder_fg: Rgb::from_hex(0xf2b33d),
            chip_recurrence_fg: Rgb::from_hex(0x8fd3a6),
        };
    }
    if dark {
        return TextColors {
            fg: Rgb::from_hex(0xd3d8e2),
            fg_muted: Rgb::from_hex(0xa9b0bf),
            fg_faint: Rgb::from_hex(0x979eae),
            link: Rgb::from_hex(0x8fb8ea),
            link_missing: Rgb::from_hex(0xb9a3d8),
            tag_fg: Rgb::from_hex(0xc89bf0),
            danger_text: Rgb::from_hex(0xf48b80),
            warning_text: Rgb::from_hex(0xf2b33d),
            success_text: Rgb::from_hex(0x7fd1a8),
            chip_due_fg: Rgb::from_hex(0xb9d4ee),
            chip_scheduled_fg: Rgb::from_hex(0xc7b5e2),
            chip_reminder_fg: Rgb::from_hex(0xf2b33d),
            chip_recurrence_fg: Rgb::from_hex(0x8fd3a6),
        };
    }
    TextColors {
        fg: Rgb::from_hex(0x1f2430),
        fg_muted: Rgb::from_hex(0x535a6a),
        fg_faint: Rgb::from_hex(0x5f6472),
        link: Rgb::from_hex(0x2a62a6),
        link_missing: Rgb::from_hex(0x715798),
        tag_fg: Rgb::from_hex(0x7a4bb0),
        danger_text: Rgb::from_hex(0xa8382d),
        warning_text: Rgb::from_hex(0x835500),
        success_text: Rgb::from_hex(0x2a6e44),
        chip_due_fg: Rgb::from_hex(0x2b5f8f),
        chip_scheduled_fg: Rgb::from_hex(0x6a4f93),
        chip_reminder_fg: Rgb::from_hex(0x8a5900),
        chip_recurrence_fg: Rgb::from_hex(0x2a6e44),
    }
}

/// The margin-tick and agent roles of a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Roles {
    pub tick_reminder: Rgb,
    pub tick_overdue: Rgb,
    pub tick_agent: Rgb,
    pub tick_conflict: Rgb,
    pub tick_edit: Rgb,
    pub agent: Rgb,
}

/// `agentBg`'s opacity in a mode.
pub const fn agent_bg_alpha(dark: bool) -> f64 {
    if dark { 0.13 } else { 0.10 }
}

/// The roles of a look (`surface_name` as [`text_colors`]), with its accent `a`.
pub fn roles(dark: bool, surface_name: &str, a: &Accent, t: &TextColors) -> Roles {
    if surface_name == "nocny2" || surface_name == "papier2" {
        let agent = if dark {
            Rgb::from_hex(0xb9a2ff)
        } else {
            Rgb::from_hex(0x6a4bd6)
        };
        return Roles {
            tick_reminder: if dark {
                Rgb::from_hex(0xf2b33d)
            } else {
                Rgb::from_hex(0x8a5900)
            },
            tick_overdue: if dark {
                Rgb::from_hex(0xff5d7a)
            } else {
                Rgb::from_hex(0xc01f43)
            },
            tick_agent: agent,
            tick_conflict: t.link,
            tick_edit: a.accent,
            agent,
        };
    }
    Roles {
        tick_reminder: t.warning_text,
        tick_overdue: t.danger_text,
        tick_agent: t.tag_fg,
        tick_conflict: t.link,
        tick_edit: a.accent,
        agent: t.tag_fg,
    }
}

/// Syntax colours of code (DESIGN.md "Syntax"): the same in every look of a mode, each ≥ 4.5:1 on
/// every surface text sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxColors {
    pub keyword: Rgb,
    pub r#type: Rgb,
    pub function: Rgb,
    pub string: Rgb,
    pub number: Rgb,
    pub meta: Rgb,
}

/// Code syntax colours for `dark` or light mode.
pub const fn syntax_colors(dark: bool) -> SyntaxColors {
    if dark {
        SyntaxColors {
            keyword: Rgb::from_hex(0xc3a6ff),
            r#type: Rgb::from_hex(0x6fd0dc),
            function: Rgb::from_hex(0x86b7ff),
            string: Rgb::from_hex(0x9bd8a9),
            number: Rgb::from_hex(0xf2b33d),
            meta: Rgb::from_hex(0xff8ea1),
        }
    } else {
        SyntaxColors {
            keyword: Rgb::from_hex(0x6a3fd0),
            r#type: Rgb::from_hex(0x09626e),
            function: Rgb::from_hex(0x2556b0),
            string: Rgb::from_hex(0x17653f),
            number: Rgb::from_hex(0x7a4f00),
            meta: Rgb::from_hex(0xad2340),
        }
    }
}

/// The new look's values of the extra tokens (`danger`, `focusRing`, `selection`, hover/pressed
/// shades, chip/state tints, diff colours…), by Theme.qml names, `"#rrggbb"` / `"#aarrggbb"`.
pub fn new_look_tokens(dark: bool) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    let mut put = |name: &str, c: Rgb, alpha: f64| {
        let value = if alpha >= 1.0 {
            to_hex(c)
        } else {
            to_hex_argb(c, alpha)
        };
        m.insert(name.to_string(), value);
    };
    if dark {
        let ink = Rgb::from_hex(0xededf0);
        let coral = Rgb::from_hex(0xff7a66);
        let crimson = Rgb::from_hex(0xff5d7a);
        let amber = Rgb::from_hex(0xf2b33d);
        let violet = Rgb::from_hex(0xb9a2ff);
        let blue = Rgb::from_hex(0x86b7ff);
        let green = Rgb::from_hex(0x7fd1a8);
        let layer3 = Rgb::from_hex(0x1c1c20);
        put("bgHover", ink, 0.07);
        put("bgPressed", ink, 0.12);
        put("bgSelected", ink, 0.10);
        put("bgInverse", ink, 1.0);
        put("fgInverse", BLACK, 1.0);
        put("primary", ink, 1.0);
        put("primaryHover", WHITE, 1.0);
        put("primaryPressed", Rgb::from_hex(0xd0d0d6), 1.0);
        put("primaryFg", BLACK, 1.0);
        put("linkHover", Rgb::from_hex(0xb3d0ff), 1.0);
        put("tagBg", violet, 0.13);
        put("danger", crimson, 1.0);
        put("dangerHover", Rgb::from_hex(0xff7a91), 1.0);
        put("dangerFg", Rgb::from_hex(0x1a0307), 1.0);
        put("dangerBg", crimson, 0.16);
        put("warningBg", amber, 0.13);
        put("success", green, 1.0);
        put("successBg", green, 0.14);
        put("info", blue, 1.0);
        put("infoText", blue, 1.0);
        put("infoBg", blue, 0.14);
        put("chipDueBg", layer3, 1.0);
        put("chipOverdueBg", crimson, 0.16);
        put("chipScheduledBg", layer3, 1.0);
        put("chipReminderBg", amber, 0.13);
        put("chipRecurrenceBg", layer3, 1.0);
        put("chipDoneBg", layer3, 1.0);
        put("chipDoneFg", Rgb::from_hex(0x94949c), 1.0);
        put("chipNeutralBg", layer3, 1.0);
        put("selection", coral, 0.30);
        put("focusRing", Rgb::from_hex(0x9fc3e6), 1.0);
        put("diffAddBg", green, 0.13);
        put("diffAddStrong", green, 0.32);
        put("diffDelBg", crimson, 0.14);
        put("diffDelStrong", crimson, 0.36);
        put("scrollbar", ink, 0.22);
        put("switchThumb", ink, 1.0);
        put("shadow", BLACK, 0.6);
        return m;
    }
    let ink = Rgb::from_hex(0x1f2430);
    let coral = Rgb::from_hex(0xb8461c);
    let crimson = Rgb::from_hex(0xc01f43);
    let violet = Rgb::from_hex(0x6a4bd6);
    let blue = Rgb::from_hex(0x2a5fc0);
    let green = Rgb::from_hex(0x1b7046);
    let layer3 = Rgb::from_hex(0xe3e7ec);
    put("bgHover", ink, 0.05);
    put("bgPressed", ink, 0.09);
    put("bgSelected", ink, 0.07);
    put("bgInverse", ink, 1.0);
    put("fgInverse", Rgb::from_hex(0xfbfcfd), 1.0);
    put("primary", ink, 1.0);
    put("primaryHover", Rgb::from_hex(0x2d3445), 1.0);
    put("primaryPressed", Rgb::from_hex(0x151923), 1.0);
    put("primaryFg", Rgb::from_hex(0xfbfcfd), 1.0);
    put("linkHover", Rgb::from_hex(0x1f4ea3), 1.0);
    put("tagBg", violet, 0.10);
    put("danger", crimson, 1.0);
    put("dangerHover", Rgb::from_hex(0xa81a3a), 1.0);
    put("dangerFg", WHITE, 1.0);
    put("dangerBg", crimson, 0.10);
    put("success", green, 1.0);
    put("successBg", green, 0.10);
    put("info", blue, 1.0);
    put("infoText", blue, 1.0);
    put("infoBg", blue, 0.12);
    put("chipDueBg", layer3, 1.0);
    put("chipOverdueBg", crimson, 0.10);
    put("chipScheduledBg", layer3, 1.0);
    put("chipRecurrenceBg", layer3, 1.0);
    put("chipDoneBg", layer3, 1.0);
    put("chipDoneFg", Rgb::from_hex(0x5b616e), 1.0);
    put("chipNeutralBg", layer3, 1.0);
    put("selection", coral, 0.20);
    put("focusRing", Rgb::from_hex(0x2f6fd0), 1.0);
    put("diffAddBg", green, 0.13);
    put("diffAddStrong", green, 0.30);
    put("diffDelBg", crimson, 0.11);
    put("diffDelStrong", crimson, 0.28);
    put("shadow", ink, 0.16);
    m
}

/// A translucent colour (a scrim over the page).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrim {
    pub color: Rgb,
    pub alpha: f64,
}

/// The scrim behind centred modal surfaces.
pub fn modal_scrim(dark: bool, s: &Surface, t: &TextColors) -> Scrim {
    if dark {
        Scrim {
            color: Rgb::from_hex(0x080a10),
            alpha: 0.60,
        }
    } else {
        Scrim {
            color: over(t.fg, 0.22, s.bg),
            alpha: 0.54,
        }
    }
}

/// Every palette token by its Theme.qml name, as `"#rrggbb"` (`scrimModal`, `agentBg`:
/// `"#aarrggbb"`; `on_accent` as `"accentOn"`).
pub fn palette_map(
    dark: bool,
    light_surface: &str,
    dark_surface: &str,
    accent_name: &str,
    custom_accent: &str,
    new_look: bool,
) -> BTreeMap<String, String> {
    let look = if new_look {
        new_look_surface(dark)
    } else if dark {
        dark_surface
    } else {
        light_surface
    };
    let s = surface(look, dark);
    let a = accent(accent_name, custom_accent, dark, &s, new_look);
    let t = text_colors(dark, look);
    let r = roles(dark, look, &a, &t);
    let scrim = modal_scrim(dark, &s, &t);
    let syntax = syntax_colors(dark);
    let mut m = BTreeMap::new();
    let mut put = |name: &str, c: Rgb| {
        m.insert(name.to_string(), to_hex(c));
    };
    put("bg", s.bg);
    put("bgElevated", s.bg_elevated);
    put("bgElevated2", s.bg_elevated2);
    put("bgSunken", s.bg_sunken);
    put("border", s.border);
    put("borderSubtle", s.border_subtle);
    put("borderStrong", s.border_strong);
    put("borderControl", s.border_control);
    put("accent", a.accent);
    put("accentHover", a.accent_hover);
    put("accentText", a.accent_text);
    put("accentSolid", a.accent_solid);
    put("accentOn", a.on_accent);
    put("fg", t.fg);
    put("fgMuted", t.fg_muted);
    put("fgFaint", t.fg_faint);
    put("link", t.link);
    put("linkMissing", t.link_missing);
    put("tagFg", t.tag_fg);
    put("dangerText", t.danger_text);
    put("warningText", t.warning_text);
    put("successText", t.success_text);
    put("chipDueFg", t.chip_due_fg);
    put("chipScheduledFg", t.chip_scheduled_fg);
    put("chipReminderFg", t.chip_reminder_fg);
    put("chipRecurrenceFg", t.chip_recurrence_fg);
    m.insert(
        "scrimModal".to_string(),
        to_hex_argb(scrim.color, scrim.alpha),
    );
    put("bgRail", s.bg_rail);
    put("bgPane", s.bg_pane);
    put("marginTickReminder", r.tick_reminder);
    put("marginTickOverdue", r.tick_overdue);
    put("marginTickAgent", r.tick_agent);
    put("marginTickConflict", r.tick_conflict);
    put("marginTickEdit", r.tick_edit);
    put("agent", r.agent);
    m.insert(
        "agentBg".to_string(),
        to_hex_argb(r.agent, agent_bg_alpha(dark)),
    );
    put("syntaxKeyword", syntax.keyword);
    put("syntaxType", syntax.r#type);
    put("syntaxFunction", syntax.function);
    put("syntaxString", syntax.string);
    put("syntaxNumber", syntax.number);
    put("syntaxMeta", syntax.meta);
    m
}

// ---- Facade helpers -------------------------------------------------------------------------

/// The accent mark colour of preset `name` on `surface_name` of the mode (settings swatch).
pub fn accent_swatch(
    name: &str,
    custom_accent: &str,
    dark: bool,
    surface_name: &str,
    new_look: bool,
) -> String {
    let look = if new_look {
        new_look_surface(dark)
    } else {
        surface_name
    };
    to_hex(accent(name, custom_accent, dark, &surface(look, dark), new_look).accent)
}

/// `"#rrggbb"` of a typed colour (`"#ABC"` → `"#aabbcc"`), `""` when invalid.
pub fn normalize_color(text: &str) -> String {
    parse_color(text).map_or_else(String::new, to_hex)
}

/// Contrast ratio of two colours (`"#rrggbb"`); `0.0` when either is malformed.
pub fn contrast_ratio(a: &str, b: &str) -> f64 {
    match (parse_color(a), parse_color(b)) {
        (Some(x), Some(y)) => contrast(x, y),
        _ => 0.0,
    }
}

/// `String(c)` of a QML colour from its channels (`0.0 ..= 1.0`): `"#rrggbb"`, or `"#aarrggbb"`
/// when translucent, matching `QColor`'s 16-bit storage and `qt_div_257`.
pub fn color_text(r: f64, g: f64, b: f64, a: f64) -> String {
    let channel = |v: f64| -> u8 {
        let clamped = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
        let wide = (clamped * 65535.0).round() as i32;
        ((wide - (wide >> 8) + 0x80) >> 8) as u8
    };
    let alpha = channel(a);
    let (rr, gg, bb) = (channel(r), channel(g), channel(b));
    if alpha != 255 {
        format!("#{alpha:02x}{rr:02x}{gg:02x}{bb:02x}")
    } else {
        format!("#{rr:02x}{gg:02x}{bb:02x}")
    }
}

// ---- Fonts ----------------------------------------------------------------------------------

fn no_text_font_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(emoji|symbols?|math|dingbats?|wingdings\d*|webdings|opensymbol)\b|^brulion",
        )
        .expect("valid font filter regex")
    })
}

/// The families a font picker offers: no private ones (`"."` first), none for emoji, symbols or
/// mathematics, no duplicates (case-insensitive), sorted in Polish alphabetical + numeric order.
pub fn filter_font_families(families: &[String]) -> Vec<String> {
    let re = no_text_font_regex();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in families {
        let f = raw.trim();
        if f.is_empty() || f.starts_with('.') || re.is_match(f) {
            continue;
        }
        let key = case_fold(f);
        if seen.insert(key) {
            out.push(f.to_string());
        }
    }
    out.sort_by(|a, b| brulion_text::compare_names(a, b));
    out
}

// ---- ThemeOverrides & ThemeColors -----------------------------------------------------------

/// The theme's overrides in force (from theme pages, extensions, and live clients): tokens by
/// Theme.qml names for each mode — colours as `"#rrggbb"` / `"#aarrggbb"`, sizes as numbers,
/// fonts as family names.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThemeOverrides {
    light: VariantMap,
    dark: VariantMap,
    revision: i32,
}

impl ThemeOverrides {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace both modes' override maps. Returns `true` and bumps [`Self::revision`] when they
    /// differ.
    pub fn set_tokens(&mut self, light: VariantMap, dark: VariantMap) -> bool {
        if self.light == light && self.dark == dark {
            return false;
        }
        self.light = light;
        self.dark = dark;
        self.revision += 1;
        true
    }

    pub fn tokens(&self, dark: bool) -> &VariantMap {
        if dark { &self.dark } else { &self.light }
    }

    pub fn revision(&self) -> i32 {
        self.revision
    }
}

/// Events emitted by [`ThemeColors`] when its inputs or computed palette change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeColorsEvent {
    InputsChanged,
    ColorsChanged,
}

/// A size of `overrides` (a number) when it holds `token`, else `fallback`.
pub fn pick_number(overrides: &VariantMap, token: &str, fallback: i32) -> i32 {
    let Some(v) = overrides.get(token) else {
        return fallback;
    };
    let parsed = match v {
        Variant::Bool(b) => Some(f64::from(u8::from(*b))),
        Variant::Int(n) => Some(*n as f64),
        Variant::Double(d) => Some(*d),
        Variant::String(s) => brulion_qt::to_double(s),
        _ => None,
    };
    match parsed {
        Some(value) if value.is_finite() => value.round() as i32,
        _ => fallback,
    }
}

/// A font family of `overrides` when it holds non-empty text for `token`, else `fallback`.
pub fn pick_text(overrides: &VariantMap, token: &str, fallback: &str) -> String {
    match overrides.get(token) {
        Some(v) => {
            let s = v.to_qstring();
            if s.is_empty() {
                fallback.to_string()
            } else {
                s
            }
        }
        None => fallback.to_string(),
    }
}

/// Computed theme palette with layered overrides (new look tokens + user/extension overrides) and
/// event tracking.
#[derive(Debug, Clone)]
pub struct ThemeColors {
    dark: bool,
    light_surface: String,
    dark_surface: String,
    accent_name: String,
    custom_accent: String,
    new_look: bool,
    theme_overrides: ThemeOverrides,
    map: BTreeMap<String, String>,
    overrides: VariantMap,
    events: Vec<ThemeColorsEvent>,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self::new()
    }
}

impl ThemeColors {
    pub fn new() -> Self {
        let mut this = Self {
            dark: false,
            light_surface: String::new(),
            dark_surface: String::new(),
            accent_name: String::new(),
            custom_accent: String::new(),
            new_look: false,
            theme_overrides: ThemeOverrides::new(),
            map: BTreeMap::new(),
            overrides: VariantMap::new(),
            events: Vec::new(),
        };
        this.update(false);
        this
    }

    pub fn take_events(&mut self) -> Vec<ThemeColorsEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn dark(&self) -> bool {
        self.dark
    }
    pub fn set_dark(&mut self, dark: bool) {
        if self.dark != dark {
            self.dark = dark;
            self.events.push(ThemeColorsEvent::InputsChanged);
            self.update(true);
        }
    }

    pub fn light_surface(&self) -> &str {
        &self.light_surface
    }
    pub fn set_light_surface(&mut self, name: impl Into<String>) {
        let name = name.into();
        if self.light_surface != name {
            self.light_surface = name;
            self.events.push(ThemeColorsEvent::InputsChanged);
            self.update(true);
        }
    }

    pub fn dark_surface(&self) -> &str {
        &self.dark_surface
    }
    pub fn set_dark_surface(&mut self, name: impl Into<String>) {
        let name = name.into();
        if self.dark_surface != name {
            self.dark_surface = name;
            self.events.push(ThemeColorsEvent::InputsChanged);
            self.update(true);
        }
    }

    pub fn accent_name(&self) -> &str {
        &self.accent_name
    }
    pub fn set_accent_name(&mut self, name: impl Into<String>) {
        let name = name.into();
        if self.accent_name != name {
            self.accent_name = name;
            self.events.push(ThemeColorsEvent::InputsChanged);
            self.update(true);
        }
    }

    pub fn custom_accent(&self) -> &str {
        &self.custom_accent
    }
    pub fn set_custom_accent(&mut self, color: impl Into<String>) {
        let color = color.into();
        if self.custom_accent != color {
            self.custom_accent = color;
            self.events.push(ThemeColorsEvent::InputsChanged);
            self.update(true);
        }
    }

    pub fn new_look(&self) -> bool {
        self.new_look
    }
    pub fn set_new_look(&mut self, on: bool) {
        if self.new_look != on {
            self.new_look = on;
            self.events.push(ThemeColorsEvent::InputsChanged);
            self.update(true);
        }
    }

    /// Replace the active [`ThemeOverrides`] (light and dark override maps) and recompute.
    pub fn set_theme_overrides(&mut self, overrides: ThemeOverrides) {
        if self.theme_overrides == overrides {
            return;
        }
        self.theme_overrides = overrides;
        self.update(true);
    }

    /// Convenience for updating the stored overrides directly.
    pub fn set_override_tokens(&mut self, light: VariantMap, dark: VariantMap) {
        if self.theme_overrides.set_tokens(light, dark) {
            self.update(true);
        }
    }

    pub fn map(&self) -> &BTreeMap<String, String> {
        &self.map
    }

    pub fn overrides(&self) -> &VariantMap {
        &self.overrides
    }

    pub fn token(&self, name: &str) -> &str {
        self.map.get(name).map_or("", String::as_str)
    }

    pub fn bg(&self) -> &str {
        self.token("bg")
    }
    pub fn bg_elevated(&self) -> &str {
        self.token("bgElevated")
    }
    pub fn bg_elevated2(&self) -> &str {
        self.token("bgElevated2")
    }
    pub fn bg_sunken(&self) -> &str {
        self.token("bgSunken")
    }
    pub fn border(&self) -> &str {
        self.token("border")
    }
    pub fn border_subtle(&self) -> &str {
        self.token("borderSubtle")
    }
    pub fn border_strong(&self) -> &str {
        self.token("borderStrong")
    }
    pub fn border_control(&self) -> &str {
        self.token("borderControl")
    }
    pub fn accent(&self) -> &str {
        self.token("accent")
    }
    pub fn accent_hover(&self) -> &str {
        self.token("accentHover")
    }
    pub fn accent_text(&self) -> &str {
        self.token("accentText")
    }
    pub fn accent_solid(&self) -> &str {
        self.token("accentSolid")
    }
    pub fn accent_on(&self) -> &str {
        self.token("accentOn")
    }
    pub fn fg(&self) -> &str {
        self.token("fg")
    }
    pub fn fg_muted(&self) -> &str {
        self.token("fgMuted")
    }
    pub fn fg_faint(&self) -> &str {
        self.token("fgFaint")
    }
    pub fn link(&self) -> &str {
        self.token("link")
    }
    pub fn link_missing(&self) -> &str {
        self.token("linkMissing")
    }
    pub fn tag_fg(&self) -> &str {
        self.token("tagFg")
    }
    pub fn danger_text(&self) -> &str {
        self.token("dangerText")
    }
    pub fn warning_text(&self) -> &str {
        self.token("warningText")
    }
    pub fn success_text(&self) -> &str {
        self.token("successText")
    }
    pub fn chip_due_fg(&self) -> &str {
        self.token("chipDueFg")
    }
    pub fn chip_scheduled_fg(&self) -> &str {
        self.token("chipScheduledFg")
    }
    pub fn chip_reminder_fg(&self) -> &str {
        self.token("chipReminderFg")
    }
    pub fn chip_recurrence_fg(&self) -> &str {
        self.token("chipRecurrenceFg")
    }
    pub fn scrim_modal(&self) -> &str {
        self.token("scrimModal")
    }
    pub fn bg_rail(&self) -> &str {
        self.token("bgRail")
    }
    pub fn bg_pane(&self) -> &str {
        self.token("bgPane")
    }
    pub fn margin_tick_reminder(&self) -> &str {
        self.token("marginTickReminder")
    }
    pub fn margin_tick_overdue(&self) -> &str {
        self.token("marginTickOverdue")
    }
    pub fn margin_tick_agent(&self) -> &str {
        self.token("marginTickAgent")
    }
    pub fn margin_tick_conflict(&self) -> &str {
        self.token("marginTickConflict")
    }
    pub fn margin_tick_edit(&self) -> &str {
        self.token("marginTickEdit")
    }
    pub fn agent(&self) -> &str {
        self.token("agent")
    }
    pub fn agent_bg(&self) -> &str {
        self.token("agentBg")
    }
    pub fn syntax_keyword(&self) -> &str {
        self.token("syntaxKeyword")
    }
    pub fn syntax_type(&self) -> &str {
        self.token("syntaxType")
    }
    pub fn syntax_function(&self) -> &str {
        self.token("syntaxFunction")
    }
    pub fn syntax_string(&self) -> &str {
        self.token("syntaxString")
    }
    pub fn syntax_number(&self) -> &str {
        self.token("syntaxNumber")
    }
    pub fn syntax_meta(&self) -> &str {
        self.token("syntaxMeta")
    }

    /// Export all resolved colour and override tokens as CSS custom properties (`--brulion-<kebab>`)
    /// for Tauri v2 / web frontends. Translucent `"#aarrggbb"` values are converted to CSS
    /// `"#rrggbbaa"`.
    pub fn css_variables(&self) -> BTreeMap<String, String> {
        let mut vars = BTreeMap::new();
        for (key, value) in &self.map {
            vars.insert(css_var_name(key), argb_to_css_color(value));
        }
        for (key, value) in &self.overrides {
            if self.map.contains_key(key) {
                continue;
            }
            let css_key = if key == "fgOnAccent" {
                css_var_name("accentOn")
            } else {
                css_var_name(key)
            };
            let css_val = match value {
                Variant::String(s) => argb_to_css_color(s),
                Variant::Int(n) => format!("{n}px"),
                Variant::Double(d) if d.is_finite() => {
                    if *d == d.floor() {
                        format!("{}px", *d as i64)
                    } else {
                        format!("{}px", brulion_qt::number_g(*d, 6))
                    }
                }
                _ => value.to_qstring(),
            };
            if !css_val.is_empty() {
                vars.insert(css_key, css_val);
            }
        }
        vars
    }

    fn update(&mut self, emit: bool) {
        let mut map = palette_map(
            self.dark,
            &self.light_surface,
            &self.dark_surface,
            &self.accent_name,
            &self.custom_accent,
            self.new_look,
        );
        let mut overrides: VariantMap = if self.new_look {
            new_look_tokens(self.dark)
                .into_iter()
                .map(|(k, v)| (k, Variant::String(v)))
                .collect()
        } else {
            VariantMap::new()
        };
        for (k, v) in self.theme_overrides.tokens(self.dark) {
            overrides.insert(k.clone(), v.clone());
        }
        if let Some(accent) = overrides.get("accent").map(Variant::to_qstring)
            && utf16_len(&accent) == 7
        {
            let family = palette_map(
                self.dark,
                &self.light_surface,
                &self.dark_surface,
                "custom",
                &accent,
                self.new_look,
            );
            for key in ["accentHover", "accentText", "accentSolid", "accentOn"] {
                if let Some(val) = family.get(key) {
                    map.insert(key.to_string(), val.clone());
                }
            }
        }
        for (key, value) in &overrides {
            if map.contains_key(key) {
                map.insert(key.clone(), value.to_qstring());
            } else if key == "fgOnAccent" {
                map.insert("accentOn".to_string(), value.to_qstring());
            }
        }
        if map == self.map && overrides == self.overrides {
            return;
        }
        self.map = map;
        self.overrides = overrides;
        if emit {
            self.events.push(ThemeColorsEvent::ColorsChanged);
        }
    }
}

/// Convert camelCase token name (e.g. `"bgElevated2"`) to CSS custom property
/// `"--brulion-bg-elevated2"`.
pub fn css_var_name(token: &str) -> String {
    let mut out = String::with_capacity(token.len() + 14);
    out.push_str("--brulion-");
    for c in token.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Convert Qt/QML `"#aarrggbb"` to CSS `"#rrggbbaa"`; leave `"#rrggbb"` and non-hex strings as is.
pub fn argb_to_css_color(value: &str) -> String {
    let b = value.as_bytes();
    if b.len() == 9 && b[0] == b'#' && b[1..].iter().all(|c| c.is_ascii_hexdigit()) {
        format!("#{}{}", &value[3..9], &value[1..3])
    } else {
        value.to_string()
    }
}
