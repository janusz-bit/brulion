//! Terminal colours, palettes, WCAG contrast lifting, and UI-free frame snapshot data
//! (`src/app/terminal/terminalpicture.h` and colour helpers from `terminalview.cpp`).

use brulion_term::{Cell, CellPos, Color, ColorKind, TextRange, attr};

/// An 8-bit sRGB colour with alpha (matches Qt's `QColor` / `QRgb` 0xAARRGGBB).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Default for RgbColor {
    fn default() -> Self {
        Self::BLACK
    }
}

impl RgbColor {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(0xff, 0xff, 0xff);
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 0xff }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_argb(argb: u32) -> Self {
        Self {
            a: ((argb >> 24) & 0xff) as u8,
            r: ((argb >> 16) & 0xff) as u8,
            g: ((argb >> 8) & 0xff) as u8,
            b: (argb & 0xff) as u8,
        }
    }

    pub const fn to_argb(self) -> u32 {
        ((self.a as u32) << 24) | ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    /// 0xRRGGBB without alpha.
    pub const fn to_rgb24(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    pub fn with_alpha_f(self, alpha: f32) -> Self {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        Self { a, ..self }
    }
}

/// Default foreground colour for dark or light mode.
pub const fn default_foreground(dark: bool) -> RgbColor {
    if dark {
        RgbColor::rgb(0xd3, 0xd8, 0xe2)
    } else {
        RgbColor::rgb(0x1f, 0x24, 0x30)
    }
}

/// Default background colour for dark or light mode.
pub const fn default_background(dark: bool) -> RgbColor {
    if dark {
        RgbColor::rgb(0x16, 0x17, 0x1b)
    } else {
        RgbColor::rgb(0xfb, 0xf7, 0xee)
    }
}

/// Default cursor colour for dark or light mode.
pub const fn default_cursor(dark: bool) -> RgbColor {
    if dark {
        RgbColor::rgb(0xff, 0x7a, 0x66)
    } else {
        RgbColor::rgb(0xc4, 0x42, 0x2f)
    }
}

/// Default selection overlay colour for dark or light mode.
pub fn default_selection(dark: bool) -> RgbColor {
    RgbColor::rgb(0x9f, 0xc3, 0xe6).with_alpha_f(if dark { 0.30 } else { 0.55 })
}

/// Highlight colour for find matches.
pub fn match_color(dark: bool) -> RgbColor {
    RgbColor::rgb(0xf2, 0xc9, 0x4c).with_alpha_f(if dark { 0.32 } else { 0.45 })
}

/// Highlight colour for the active find match.
pub fn current_match_color(dark: bool) -> RgbColor {
    RgbColor::rgb(0xff, 0x8c, 0x42).with_alpha_f(if dark { 0.70 } else { 0.60 })
}

/// The 16 default ANSI colours of the dark or light palette.
///
/// Every hue (1–6, 9–14) has at least 4.5:1 WCAG contrast on the corresponding default background.
pub const fn default_ansi_colors(dark: bool) -> [RgbColor; 16] {
    if dark {
        [
            RgbColor::rgb(0x2a, 0x2c, 0x33),
            RgbColor::rgb(0xff, 0x7b, 0x84),
            RgbColor::rgb(0x98, 0xc3, 0x79),
            RgbColor::rgb(0xe5, 0xc0, 0x7b),
            RgbColor::rgb(0x6c, 0xb0, 0xf0),
            RgbColor::rgb(0xc8, 0x8a, 0xe0),
            RgbColor::rgb(0x5f, 0xc0, 0xcb),
            RgbColor::rgb(0xc9, 0xce, 0xd8),
            RgbColor::rgb(0x80, 0x86, 0x9a),
            RgbColor::rgb(0xff, 0x9e, 0x9e),
            RgbColor::rgb(0xb5, 0xe0, 0x8f),
            RgbColor::rgb(0xf2, 0xd4, 0x9a),
            RgbColor::rgb(0x8f, 0xc5, 0xf7),
            RgbColor::rgb(0xdb, 0xa8, 0xef),
            RgbColor::rgb(0x85, 0xd6, 0xdf),
            RgbColor::rgb(0xf2, 0xf4, 0xf8),
        ]
    } else {
        [
            RgbColor::rgb(0x2a, 0x2c, 0x33),
            RgbColor::rgb(0xb8, 0x33, 0x2a),
            RgbColor::rgb(0x2a, 0x73, 0x30),
            RgbColor::rgb(0x85, 0x5a, 0x00),
            RgbColor::rgb(0x1f, 0x5f, 0xbf),
            RgbColor::rgb(0x8a, 0x3f, 0xab),
            RgbColor::rgb(0x00, 0x71, 0x7c),
            RgbColor::rgb(0x6c, 0x70, 0x7a),
            RgbColor::rgb(0x55, 0x5b, 0x68),
            RgbColor::rgb(0xc2, 0x3d, 0x2f),
            RgbColor::rgb(0x2f, 0x7a, 0x35),
            RgbColor::rgb(0x7d, 0x54, 0x00),
            RgbColor::rgb(0x1d, 0x58, 0xb3),
            RgbColor::rgb(0x82, 0x37, 0xa5),
            RgbColor::rgb(0x00, 0x6a, 0x74),
            RgbColor::rgb(0x7b, 0x7f, 0x89),
        ]
    }
}

/// Colour of xterm's palette entry 16–255 (6×6×6 cube and greyscale ramp); `None` for 0–15.
pub const fn xterm_color(index: u8) -> Option<RgbColor> {
    const fn level(v: u8) -> u8 {
        if v == 0 { 0 } else { 55 + v * 40 }
    }
    match index {
        16..=231 => {
            let i = index - 16;
            Some(RgbColor::rgb(
                level(i / 36),
                level((i / 6) % 6),
                level(i % 6),
            ))
        }
        232..=255 => {
            let grey = 8 + (index - 232) * 10;
            Some(RgbColor::rgb(grey, grey, grey))
        }
        _ => None,
    }
}

/// Linearly interpolates `a` towards `b` by `t` (`0.0 ..= 1.0`), matching Qt's `QColor::fromRgbF`.
pub fn mix_color(a: RgbColor, b: RgbColor, t: f64) -> RgbColor {
    let ch = |x: u8, y: u8| {
        let xf = f64::from(x) / 255.0;
        let yf = f64::from(y) / 255.0;
        let mixed = (xf + (yf - xf) * t).clamp(0.0, 1.0);
        (mixed * 255.0).round() as u8
    };
    RgbColor::rgb(ch(a.r, b.r), ch(a.g, b.g), ch(a.b, b.b))
}

/// WCAG relative luminance of an opaque sRGB colour.
pub fn luminance(c: RgbColor) -> f64 {
    let channel = |byte: u8| {
        let v = f64::from(byte) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
}

/// WCAG contrast ratio of two opaque colours (`1.0 ..= 21.0`).
pub fn contrast_ratio(a: RgbColor, b: RgbColor) -> f64 {
    let la = luminance(a);
    let lb = luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Adjusts `fg` for readability on `bg` to at least `ratio` (VS Code's minimum contrast ratio).
///
/// Unchanged if `contrast_ratio(fg, bg) >= ratio`; otherwise moves `fg` towards white (on a dark
/// background) or black (on a light one) via a 12-step binary search.
pub fn readable_on(fg: RgbColor, bg: RgbColor, ratio: f64) -> RgbColor {
    if contrast_ratio(fg, bg) >= ratio {
        return fg;
    }
    let target = if luminance(bg) < 0.18 {
        RgbColor::WHITE
    } else {
        RgbColor::BLACK
    };
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..12 {
        let t = (low + high) / 2.0;
        if contrast_ratio(mix_color(fg, target, t), bg) >= ratio {
            high = t;
        } else {
            low = t;
        }
    }
    mix_color(fg, target, high)
}

/// Resolves a terminal [`Color`] against the current palette and default colours.
pub fn resolve_color(
    color: Color,
    is_foreground: bool,
    reverse_video: bool,
    foreground: RgbColor,
    background: RgbColor,
    palette: &[RgbColor; 16],
) -> RgbColor {
    match color.kind() {
        ColorKind::Indexed => {
            let idx = color.index();
            if idx < 16 {
                palette[usize::from(idx)]
            } else {
                xterm_color(idx).unwrap_or(RgbColor::BLACK)
            }
        }
        ColorKind::Rgb => RgbColor::from_argb(0xff00_0000 | color.rgb_value()),
        ColorKind::Default => {
            if is_foreground != reverse_video {
                foreground
            } else {
                background
            }
        }
    }
}

/// Resolves a cell's foreground and background colours, applying inverse, dim, invisible and
/// minimum contrast lifting (4.5:1 normal, 3.0:1 dim).
pub fn resolve_cell_colors(
    cell: &Cell,
    reverse_video: bool,
    foreground: RgbColor,
    background: RgbColor,
    palette: &[RgbColor; 16],
    enforce_contrast: bool,
) -> (RgbColor, RgbColor) {
    let mut fg = resolve_color(
        cell.fg,
        true,
        reverse_video,
        foreground,
        background,
        palette,
    );
    let mut bg = resolve_color(
        cell.bg,
        false,
        reverse_video,
        foreground,
        background,
        palette,
    );
    if cell.attrs & attr::INVERSE != 0 {
        std::mem::swap(&mut fg, &mut bg);
    }
    let dim = cell.attrs & attr::DIM != 0;
    if dim {
        fg = mix_color(fg, bg, 0.45);
    }
    if cell.attrs & attr::INVISIBLE != 0 {
        return (bg, bg);
    }
    if enforce_contrast {
        fg = readable_on(fg, bg, if dim { 3.0 } else { 4.5 });
    }
    (fg, bg)
}

/// The grid's size and baseline metrics in logical pixels (`TerminalCellMetrics` in
/// `terminalpicture.h`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerminalCellMetrics {
    pub cell_width: f64,
    pub cell_height: f64,
    /// From a row's top to the baseline.
    pub ascent: f64,
    /// Below the baseline (positive down).
    pub underline_pos: f64,
    pub line_width: f64,
    /// Above the baseline (positive up).
    pub strike_pos: f64,
}

impl Default for TerminalCellMetrics {
    fn default() -> Self {
        Self {
            cell_width: 8.0,
            cell_height: 16.0,
            ascent: 12.0,
            underline_pos: 1.0,
            line_width: 1.0,
            strike_pos: 4.0,
        }
    }
}

/// Everything one frame of a terminal view shows (`TerminalPicture` in `terminalpicture.h`),
/// without any pointer into the screen or UI framework.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalPicture {
    /// Lines scrolled back into the scrollback (`0`: live screen).
    pub scroll_offset: usize,
    pub padding: f64,
    pub metrics: TerminalCellMetrics,
    pub foreground: RgbColor,
    pub background: RgbColor,
    pub cursor: RgbColor,
    pub selection: RgbColor,
    pub match_color: RgbColor,
    pub current_match_color: RgbColor,
    pub palette: [RgbColor; 16],
    /// The selection in `Screen::line_at()` lines; stop column is exclusive.
    pub selection_range: Option<(CellPos, CellPos)>,
    /// The find bar's matches (in order, disjoint), and the active match index.
    pub matches: Vec<TextRange>,
    pub current_match: Option<usize>,
    /// The link under the pointer while Ctrl is held, underlined.
    pub hovered_link: Option<TextRange>,
    /// The input method's preedit text shown at the cursor.
    pub preedit: String,
    /// Whether the view has keyboard focus (filled cursor vs outline).
    pub focused: bool,
    /// Blink phase (`true`: visible).
    pub blink_on: bool,
    /// Whether the program is currently running (no cursor before start or after exit).
    pub running: bool,
}

impl Default for TerminalPicture {
    fn default() -> Self {
        Self {
            scroll_offset: 0,
            padding: 4.0,
            metrics: TerminalCellMetrics::default(),
            foreground: default_foreground(true),
            background: default_background(true),
            cursor: default_cursor(true),
            selection: default_selection(true),
            match_color: match_color(true),
            current_match_color: current_match_color(true),
            palette: default_ansi_colors(true),
            selection_range: None,
            matches: Vec::new(),
            current_match: None,
            hovered_link: None,
            preedit: String::new(),
            focused: false,
            blink_on: true,
            running: false,
        }
    }
}
