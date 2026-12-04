//! The colours a drawing is shown with in the light and the dark theme (`drawing/palette.h`): a
//! drawing stores its colours as drawn, in light-theme terms; the dark theme maps them exactly as
//! Excalidraw's dark mode does (`applyDarkModeFilter`: `invert(93%) hue-rotate(180deg)` on each
//! colour) — the default ink #1f2430 shows as #caced8, white paper as #121212. Highlighter
//! strokes keep their colour in the dark and show a little stronger.

pub use crate::xml::dark_svg;

/// A colour: 0–255 a channel, `a` the alpha (255 opaque).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    pub r: i32,
    pub g: i32,
    pub b: i32,
    pub a: i32,
}

impl Rgba {
    pub const fn new(r: i32, g: i32, b: i32, a: i32) -> Self {
        Rgba { r, g, b, a }
    }
}

/// How much the dark theme inverts a colour (Excalidraw's invert(93 %)).
pub const DARK_INVERT: f64 = 0.93;
/// A highlighter stroke's opacity in the dark theme: × 1.25, at most 100.
pub const HIGHLIGHTER_DARK_OPACITY_FACTOR: f64 = 1.25;
/// What ink with an unreadable colour is drawn with (Excalidraw's default stroke colour).
pub const FALLBACK_INK: &str = "#1e1e1e";
/// The paper's colour when the scene names none (Excalidraw's white).
pub const DEFAULT_PAPER: &str = "#ffffff";
/// The colour of the lines and the grid on the paper.
pub const RULE_COLOR: &str = "#c9d3e0";

/// What drew a stroke: a pen or a highlighter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Pen,
    Highlighter,
}

/// How the drawing is shown: as the app, light or dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaperTheme {
    #[default]
    Auto,
    Light,
    Dark,
}

fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

fn hex_digit(c: char) -> Option<i32> {
    c.to_digit(16).filter(|_| c.is_ascii()).map(|d| d as i32)
}

/// "#rgb", "#rrggbb" or "#rrggbbaa" (the alpha last; case and white space around do not
/// matter); anything else: `None`.
pub fn parse_color(hex: &str) -> Option<Rgba> {
    let c = hex.trim();
    let digits: Vec<i32> = c
        .strip_prefix('#')?
        .chars()
        .map(hex_digit)
        .collect::<Option<_>>()?;
    match digits.len() {
        3 => Some(Rgba::new(
            digits[0] * 17,
            digits[1] * 17,
            digits[2] * 17,
            255,
        )),
        6 | 8 => {
            let byte = |i: usize| digits[2 * i] * 16 + digits[2 * i + 1];
            Some(Rgba::new(
                byte(0),
                byte(1),
                byte(2),
                if digits.len() == 8 { byte(3) } else { 255 },
            ))
        }
        _ => None,
    }
}

/// "#rrggbb", or "#rrggbbaa" when the colour is not opaque (lower case).
pub fn color_name(c: Rgba) -> String {
    let two = |v: i32| format!("{:02x}", v.clamp(0, 255));
    let mut out = format!("#{}{}{}", two(c.r), two(c.g), two(c.b));
    if c.a < 255 {
        out += &two(c.a);
    }
    out
}

/// A channel inverted (93 %, rounded as JavaScript's Math.round).
pub fn dark_invert_channel(v: i32) -> i32 {
    js_round(f64::from(v) * (1.0 - DARK_INVERT) + f64::from(255 - v) * DARK_INVERT)
        .clamp(0.0, 255.0) as i32
}

/// The hue-rotate(180°) matrix of the CSS filter (row-major).
pub fn dark_hue_matrix() -> [f64; 9] {
    let a = 180.0 * std::f64::consts::PI / 180.0;
    let (cs, sn) = (a.cos(), a.sin());
    [
        0.213 + cs * 0.787 - sn * 0.213,
        0.715 - cs * 0.715 - sn * 0.715,
        0.072 - cs * 0.072 + sn * 0.928,
        0.213 - cs * 0.213 + sn * 0.143,
        0.715 + cs * 0.285 + sn * 0.14,
        0.072 - cs * 0.072 - sn * 0.283,
        0.213 - cs * 0.213 - sn * 0.787,
        0.715 - cs * 0.715 + sn * 0.715,
        0.072 + cs * 0.928 + sn * 0.072,
    ]
}

/// Excalidraw's applyDarkModeFilter: invert(93 %), then hue-rotate(180°), every channel rounded
/// as JavaScript's Math.round and clamped; the alpha kept.
pub fn dark_rgba(c: Rgba) -> Rgba {
    let m = dark_hue_matrix();
    let r = f64::from(dark_invert_channel(c.r.clamp(0, 255))) / 255.0;
    let g = f64::from(dark_invert_channel(c.g.clamp(0, 255))) / 255.0;
    let b = f64::from(dark_invert_channel(c.b.clamp(0, 255))) / 255.0;
    let channel = |v: f64| js_round(v.clamp(0.0, 1.0) * 255.0) as i32;
    Rgba::new(
        channel(r * m[0] + g * m[1] + b * m[2]),
        channel(r * m[3] + g * m[4] + b * m[5]),
        channel(r * m[6] + g * m[7] + b * m[8]),
        c.a,
    )
}

/// `hex` as the dark theme shows it; a malformed colour gives `fallback` as it is.
pub fn dark_color(hex: &str, fallback: &str) -> String {
    parse_color(hex).map_or_else(|| fallback.to_owned(), |c| color_name(dark_rgba(c)))
}

/// The drawing is shown dark: its theme is Dark, or Auto while the app is dark.
pub fn renders_dark(theme: PaperTheme, app_dark: bool) -> bool {
    match theme {
        PaperTheme::Light => false,
        PaperTheme::Dark => true,
        PaperTheme::Auto => app_dark,
    }
}

/// What a stroke is drawn with: a colour and an opacity (0–100).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ink {
    pub color: String,
    pub opacity: i32,
}

/// The highlighter's opacity in the dark theme (0–100).
pub fn highlighter_dark_opacity(opacity: i32) -> i32 {
    (js_round(f64::from(opacity.clamp(0, 100)) * HIGHLIGHTER_DARK_OPACITY_FACTOR) as i32)
        .clamp(0, 100)
}

/// A stroke's ink as shown (its colour, opacity and tool): light — its colour (FALLBACK_INK
/// when unreadable) and opacity; dark — a pen's colour dark_color()'d, a highlighter's colour as
/// stored with its opacity × 1.25.
pub fn display_ink(color: &str, opacity: i32, tool: Tool, dark: bool) -> Ink {
    let stored = parse_color(color).unwrap_or(Rgba::new(0x1e, 0x1e, 0x1e, 255));
    let opacity = opacity.clamp(0, 100);
    if !dark {
        return Ink {
            color: color_name(stored),
            opacity,
        };
    }
    if tool == Tool::Highlighter {
        return Ink {
            color: color_name(stored),
            opacity: highlighter_dark_opacity(opacity),
        };
    }
    Ink {
        color: color_name(dark_rgba(stored)),
        opacity,
    }
}

/// The paper's colour as shown, always opaque "#rrggbb" (malformed: white; see-through: as it
/// shows over white; dark: dark_color() of that).
pub fn display_paper(paper: &str, dark: bool) -> String {
    let white = Rgba::new(255, 255, 255, 255);
    let c = over(parse_color(paper).unwrap_or(white), 100, white);
    color_name(if dark { dark_rgba(c) } else { c })
}

/// The colour of the lines and the grid as shown on `paper`: RULE_COLOR multiplied into a light
/// paper, its mirror image on a dark one.
pub fn display_rule(dark: bool, paper: &str) -> String {
    let p = parse_color(&display_paper(paper, false)).unwrap_or(Rgba::new(255, 255, 255, 255));
    let rule = Rgba::new(0xc9, 0xd3, 0xe0, 255);
    let mirrored = is_dark_shade(p);
    let channel = |paper_value: i32, rule_value: i32| {
        let base = if mirrored {
            255 - paper_value
        } else {
            paper_value
        };
        let kept = f64::from(base) * f64::from(rule_value) / 255.0;
        js_round(if mirrored { 255.0 - kept } else { kept }) as i32
    };
    let shown = Rgba::new(
        channel(p.r, rule.r),
        channel(p.g, rule.g),
        channel(p.b, rule.b),
        255,
    );
    color_name(if dark { dark_rgba(shown) } else { shown })
}

/// WCAG 2 relative luminance (0–1) of an opaque colour.
pub fn luminance(c: Rgba) -> f64 {
    let linear = |v: i32| {
        let s = f64::from(v.clamp(0, 255)) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

/// The contrast ratio of two colours (1–21).
pub fn contrast(a: Rgba, b: Rgba) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Light marks show better on this opaque colour than dark ones.
pub fn is_dark_shade(c: Rgba) -> bool {
    contrast(c, Rgba::new(255, 255, 255, 255)) > contrast(c, Rgba::new(0, 0, 0, 255))
}

/// `fg` (its alpha too) at `opacity` (0–100) over the opaque `bg`: the opaque colour seen.
pub fn over(fg: Rgba, opacity: i32, bg: Rgba) -> Rgba {
    let k = f64::from(opacity.clamp(0, 100)) / 100.0 * f64::from(fg.a.clamp(0, 255)) / 255.0;
    let mix = |f: i32, b: i32| js_round(f64::from(f) * k + f64::from(b) * (1.0 - k)) as i32;
    Rgba::new(mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b), 255)
}
