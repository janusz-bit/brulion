//! Colours (`src/atrament/base/color.h`): sRGB components in [0, 1], straight (not
//! premultiplied) alpha — what a theme writes down. Renderers blend premultiplied colours in sRGB
//! space, as browsers and Qt do.

use crate::geometry::fclamp;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Color {
        Color { r, g, b, a }
    }
    pub fn is_transparent(&self) -> bool {
        self.a <= 0.0
    }
    pub fn is_opaque(&self) -> bool {
        self.a >= 1.0
    }
    pub fn with_alpha(&self, alpha: f32) -> Color {
        Color::new(self.r, self.g, self.b, alpha)
    }
    pub fn faded_by(&self, opacity: f32) -> Color {
        Color::new(self.r, self.g, self.b, self.a * opacity)
    }
    /// Linear interpolation of straight components (t in [0, 1]).
    pub fn mix(x: Color, y: Color, t: f32) -> Color {
        Color::new(
            x.r + (y.r - x.r) * t,
            x.g + (y.g - x.g) * t,
            x.b + (y.b - x.b) * t,
            x.a + (y.a - x.a) * t,
        )
    }

    /// Hue in degrees, saturation and lightness in [0, 1].
    pub fn hsla(hue: f32, saturation: f32, lightness: f32, alpha: f32) -> Color {
        let h = ((hue % 360.0) + 360.0) % 360.0 / 360.0;
        let s = fclamp(saturation, 0.0, 1.0);
        let l = fclamp(lightness, 0.0, 1.0);
        if s == 0.0 {
            return Color::new(l, l, l, alpha);
        }
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        Color::new(
            hue_to_rgb(p, q, h + 1.0 / 3.0),
            hue_to_rgb(p, q, h),
            hue_to_rgb(p, q, h - 1.0 / 3.0),
            alpha,
        )
    }

    #[allow(clippy::excessive_precision)]
    /// OKLCH (lightness [0, 1], chroma ~[0, 0.4], hue in degrees) mapped into sRGB, clipped
    /// (Björn Ottosson's OKLab → linear sRGB).
    pub fn oklch(lightness: f32, chroma: f32, hue: f32, alpha: f32) -> Color {
        let hr = hue * std::f32::consts::PI / 180.0;
        let l0 = lightness;
        let a = chroma * hr.cos();
        let b = chroma * hr.sin();
        let l_ = l0 + 0.3963377774 * a + 0.2158037573 * b;
        let m_ = l0 - 0.1055613458 * a - 0.0638541728 * b;
        let s_ = l0 - 0.0894841775 * a - 1.2914855480 * b;
        let l = l_ * l_ * l_;
        let m = m_ * m_ * m_;
        let s = s_ * s_ * s_;
        let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
        let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
        let bl = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;
        Color::new(
            linear_to_srgb(r),
            linear_to_srgb(g),
            linear_to_srgb(bl),
            alpha,
        )
    }
}

fn hue_to_rgb(p: f32, q: f32, mut t: f32) -> f32 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 1.0 / 2.0 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = fclamp(c, 0.0, 1.0);
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// An opaque colour from 0xRRGGBB.
pub const fn rgb(hex: u32) -> Color {
    Color::new(
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
        1.0,
    )
}

/// A colour from 0xRRGGBBAA.
pub const fn rgba(hex: u32) -> Color {
    Color::new(
        ((hex >> 24) & 0xff) as f32 / 255.0,
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
    )
}

pub const TRANSPARENT: Color = Color::new(0.0, 0.0, 0.0, 0.0);
pub const BLACK: Color = Color::new(0.0, 0.0, 0.0, 1.0);
pub const WHITE: Color = Color::new(1.0, 1.0, 1.0, 1.0);

/// A premultiplied 8-bit pixel, stored R, G, B, A in memory (as Qt's
/// `Format_RGBA8888_Premultiplied`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Pixel {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Pixel {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Pixel {
        Pixel { r, g, b, a }
    }
}

/// Premultiplied components in [0, 1].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PremulColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl PremulColor {
    pub fn from_color(c: Color) -> PremulColor {
        PremulColor {
            r: c.r * c.a,
            g: c.g * c.a,
            b: c.b * c.a,
            a: c.a,
        }
    }
}
