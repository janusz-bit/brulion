//! UI-free RGBA colours and 2D geometry primitives shared across extension view logic.
//!
//! Replaces `atrament::Color`, `atrament::Point`, and `atrament::Rect` in the logic layer so the
//! crate stays free of GUI/rendering dependencies (docs/RUST.md R7).

/// A straight-alpha sRGB colour with channels in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    /// Constructs a colour from straight-alpha channel values in `0.0..=1.0`.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Fully transparent colour (`0, 0, 0, 0`).
    pub const fn transparent() -> Self {
        Self {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }
    }

    /// Opaque colour from `0xRRGGBB` (`atrament::rgb`).
    pub const fn rgb(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xff) as f32 / 255.0,
            g: ((hex >> 8) & 0xff) as f32 / 255.0,
            b: (hex & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    /// Translucent colour from `0xRRGGBBAA` (`atrament::rgba`).
    pub const fn rgba(hex: u32) -> Self {
        Self {
            r: ((hex >> 24) & 0xff) as f32 / 255.0,
            g: ((hex >> 16) & 0xff) as f32 / 255.0,
            b: ((hex >> 8) & 0xff) as f32 / 255.0,
            a: (hex & 0xff) as f32 / 255.0,
        }
    }

    /// Whether the colour has no visible opacity (`a <= 0.0`).
    pub const fn is_transparent(self) -> bool {
        self.a <= 0.0
    }

    /// Whether the colour is fully opaque (`a >= 1.0`).
    pub const fn is_opaque(self) -> bool {
        self.a >= 1.0
    }

    /// Scales alpha by `opacity` (`atrament::Color::fadedBy`).
    pub const fn faded_by(self, opacity: f32) -> Self {
        Self {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a * opacity,
        }
    }

    /// Source-over compositing of straight-alpha `self` (`top`) laid over `below`
    /// (`extensionpageview.cpp` `over`).
    pub fn over(self, below: Self) -> Self {
        let a = self.a + below.a * (1.0 - self.a);
        if a <= 0.0 {
            return Self::transparent();
        }
        let mix = |t: f32, b: f32| (t * self.a + b * below.a * (1.0 - self.a)) / a;
        Self {
            r: mix(self.r, below.r),
            g: mix(self.g, below.g),
            b: mix(self.b, below.b),
            a,
        }
    }

    /// Opaque `#rrggbb` hex string (`extensioncharts.cpp` `hexOf`).
    pub fn to_hex(self) -> String {
        let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", ch(self.r), ch(self.g), ch(self.b))
    }

    /// Parses a CSS/Qt colour (`#rgb`, `#rrggbb`, `#aarrggbb`, SVG names, `transparent`,
    /// `rgb(r, g, b)`, `rgba(r, g, b, a)`), returning `fallback` when empty or malformed
    /// (`renderedspans.cpp` `cssColor` + `util::parseColor`).
    pub fn parse_css(css: &str, fallback: Self) -> Self {
        let t = css.trim();
        if t.is_empty() {
            return fallback;
        }
        if t.starts_with("rgb")
            && t.ends_with(')')
            && let Some(open) = t.find('(')
        {
            let alpha = t.starts_with("rgba");
            let inner = &t[open + 1..t.len() - 1];
            let parts: Vec<&str> = inner.split(',').collect();
            if parts.len() != if alpha { 4 } else { 3 } {
                return fallback;
            }
            let mut v = [0.0f32, 0.0, 0.0, 1.0];
            for (i, part) in parts.iter().enumerate() {
                let Ok(x) = part.trim().parse::<f32>() else {
                    return fallback;
                };
                if !x.is_finite() {
                    return fallback;
                }
                v[i] = if i < 3 {
                    x.clamp(0.0, 255.0) / 255.0
                } else {
                    x.clamp(0.0, 1.0)
                };
            }
            return Self::new(v[0], v[1], v[2], v[3]);
        }
        match brulion_util::colors::parse_color(t) {
            Some(c) => Self::new(c.r as f32, c.g as f32, c.b as f32, c.a as f32),
            None => fallback,
        }
    }
}

/// A 2D point in logical pixels (`atrament::Point`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// An axis-aligned rectangle in logical pixels (`atrament::Rect`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn left(self) -> f32 {
        self.x
    }

    pub const fn top(self) -> f32 {
        self.y
    }

    pub const fn right(self) -> f32 {
        self.x + self.width
    }

    pub const fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub const fn center(self) -> Point {
        Point {
            x: self.x + self.width * 0.5,
            y: self.y + self.height * 0.5,
        }
    }

    pub fn contains(self, p: Point) -> bool {
        p.x >= self.left() && p.x <= self.right() && p.y >= self.top() && p.y <= self.bottom()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_and_rgba_unpack() {
        let c = Color::rgb(0x3b5bdb);
        assert_eq!(c.to_hex(), "#3b5bdb");
        assert!(c.is_opaque());

        let t = Color::rgba(0x3b5bdb1f);
        assert_eq!(t.to_hex(), "#3b5bdb");
        assert!(!t.is_opaque());
        assert!(!t.is_transparent());
        assert!((t.a - 31.0 / 255.0).abs() < 1e-6);

        assert!(Color::transparent().is_transparent());
    }

    #[test]
    fn source_over_blending() {
        let base = Color::rgb(0xffffff);
        let top = Color::rgba(0x00000080);
        let mixed = top.over(base);
        assert!((mixed.a - 1.0).abs() < 1e-6);
        assert!((mixed.r - 0.5).abs() < 0.01);
        assert_eq!(
            Color::transparent().over(Color::transparent()),
            Color::transparent()
        );
    }

    #[test]
    fn parse_css_formats() {
        let fb = Color::rgb(0x112233);
        assert_eq!(Color::parse_css("", fb), fb);
        assert_eq!(Color::parse_css("#f0f0ff", fb), Color::rgb(0xf0f0ff));
        assert_eq!(Color::parse_css("transparent", fb), Color::transparent());
        assert_eq!(Color::parse_css("rgb(255, 0, 128)", fb).to_hex(), "#ff0080");
        let a = Color::parse_css("rgba(10, 20, 30, 0.5)", fb);
        assert!((a.a - 0.5).abs() < 1e-6);
        assert_eq!(Color::parse_css("not-a-color", fb), fb);
        assert_eq!(Color::parse_css("rgba(10, 20)", fb), fb);
    }
}
