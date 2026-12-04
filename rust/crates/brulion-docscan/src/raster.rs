//! The pixels the module works on: its own two kinds of image, plain buffers (the app turns its
//! images into one and back): [`Rgb`] (0xAARRGGBB, as `QImage`'s ARGB32) and [`Gray`] (one byte a
//! pixel). Pure, any thread.

use crate::lround;

/// Colour pixels row by row from the top left, 0xAARRGGBB each (alpha ignored).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Rgb {
    pub width: i32,
    pub height: i32,
    /// width × height.
    pub pixels: Vec<u32>,
}

impl Rgb {
    /// A width × height image of `fill` (null for no size).
    pub fn filled(width: i32, height: i32, fill: u32) -> Self {
        if width > 0 && height > 0 {
            Self {
                width,
                height,
                pixels: vec![fill; width as usize * height as usize],
            }
        } else {
            Self::default()
        }
    }

    pub fn is_null(&self) -> bool {
        self.width <= 0
            || self.height <= 0
            || self.pixels.len() != self.width as usize * self.height as usize
    }

    pub fn at(&self, x: i32, y: i32) -> u32 {
        self.pixels[y as usize * self.width as usize + x as usize]
    }

    pub fn set(&mut self, x: i32, y: i32, v: u32) {
        let w = self.width as usize;
        self.pixels[y as usize * w + x as usize] = v;
    }
}

/// Gray pixels row by row from the top left, 0 black … 255 white.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Gray {
    pub width: i32,
    pub height: i32,
    /// width × height.
    pub pixels: Vec<u8>,
}

impl Gray {
    /// A width × height image of `fill` (null for no size).
    pub fn filled(width: i32, height: i32, fill: u8) -> Self {
        if width > 0 && height > 0 {
            Self {
                width,
                height,
                pixels: vec![fill; width as usize * height as usize],
            }
        } else {
            Self::default()
        }
    }

    pub fn is_null(&self) -> bool {
        self.width <= 0
            || self.height <= 0
            || self.pixels.len() != self.width as usize * self.height as usize
    }

    pub fn at(&self, x: i32, y: i32) -> u8 {
        self.pixels[y as usize * self.width as usize + x as usize]
    }

    pub fn set(&mut self, x: i32, y: i32, v: u8) {
        let w = self.width as usize;
        self.pixels[y as usize * w + x as usize] = v;
    }
}

/// 0xFFRRGGBB of three channels (each clamped to 0 … 255).
pub fn rgb(r: i32, g: i32, b: i32) -> u32 {
    let c = |v: i32| v.clamp(0, 255) as u32;
    0xff00_0000 | (c(r) << 16) | (c(g) << 8) | c(b)
}

pub fn red(p: u32) -> i32 {
    ((p >> 16) & 0xff) as i32
}

pub fn green(p: u32) -> i32 {
    ((p >> 8) & 0xff) as i32
}

pub fn blue(p: u32) -> i32 {
    (p & 0xff) as i32
}

/// The pixel's brightness (`qGray()`'s weights 11, 16, 5 over 32), 0 … 255.
pub fn luma(p: u32) -> i32 {
    (red(p) * 11 + green(p) * 16 + blue(p) * 5) / 32
}

/// `image` in gray ([`luma`]).
pub fn to_gray(image: &Rgb) -> Gray {
    if image.is_null() {
        return Gray::default();
    }
    Gray {
        width: image.width,
        height: image.height,
        pixels: image.pixels.iter().map(|&p| luma(p) as u8).collect(),
    }
}

/// `image` as colour again (each gray pixel in all three channels).
pub fn to_rgb(image: &Gray) -> Rgb {
    if image.is_null() {
        return Rgb::default();
    }
    Rgb {
        width: image.width,
        height: image.height,
        pixels: image
            .pixels
            .iter()
            .map(|&v| rgb(i32::from(v), i32::from(v), i32::from(v)))
            .collect(),
    }
}

/// `image` made smaller, its longer side at most `max_side` (≥ 1): each pixel the mean of the
/// pixels it covers. The image itself when it is that small already; a null image stays null.
pub fn shrunk(image: &Gray, max_side: i32) -> Gray {
    let longer = image.width.max(image.height);
    if image.is_null() || longer <= max_side.max(1) {
        return image.clone();
    }
    let scale = f64::from(longer) / f64::from(max_side.max(1));
    let w = lround(f64::from(image.width) / scale).max(1);
    let h = lround(f64::from(image.height) / scale).max(1);
    let mut out = Gray::filled(w, h, 0);
    for y in 0..h {
        let y0 = y * image.height / h;
        let y1 = (y0 + 1).max((y + 1) * image.height / h);
        for x in 0..w {
            let x0 = x * image.width / w;
            let x1 = (x0 + 1).max((x + 1) * image.width / w);
            let mut sum = 0;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    sum += i32::from(image.at(sx, sy));
                }
            }
            out.set(x, y, (sum / ((y1 - y0) * (x1 - x0))) as u8);
        }
    }
    out
}

/// `image` blurred by a 3 × 3 box (the edge pixels repeated).
pub fn blurred(image: &Gray) -> Gray {
    let mut out = image.clone();
    let (w, h) = (image.width, image.height);
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    sum += i32::from(image.at((x + dx).clamp(0, w - 1), (y + dy).clamp(0, h - 1)));
                }
            }
            out.set(x, y, (sum / 9) as u8);
        }
    }
    out
}

/// The four pixels around (x, y) (pixel centres at +0.5) and the weights of the right and lower
/// ones, clamped to the image.
struct Neighbours {
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
    fx: f64,
    fy: f64,
}

fn neighbours(width: i32, height: i32, x: f64, y: f64) -> Neighbours {
    let px = (x - 0.5).clamp(0.0, f64::from(width - 1));
    let py = (y - 0.5).clamp(0.0, f64::from(height - 1));
    let x0 = px as i32;
    let y0 = py as i32;
    Neighbours {
        x0,
        x1: (x0 + 1).min(width - 1),
        y0,
        y1: (y0 + 1).min(height - 1),
        fx: px - f64::from(x0),
        fy: py - f64::from(y0),
    }
}

fn mix(a: f64, b: f64, c: f64, d: f64, n: &Neighbours) -> f64 {
    (a * (1.0 - n.fx) + b * n.fx) * (1.0 - n.fy) + (c * (1.0 - n.fx) + d * n.fx) * n.fy
}

/// The image's brightness at (x, y) between its pixels' centres (bilinear; outside it the
/// nearest edge pixel's).
pub fn sample_gray(image: &Gray, x: f64, y: f64) -> f64 {
    let n = neighbours(image.width, image.height, x, y);
    let at = |x, y| f64::from(image.at(x, y));
    mix(
        at(n.x0, n.y0),
        at(n.x1, n.y0),
        at(n.x0, n.y1),
        at(n.x1, n.y1),
        &n,
    )
}

/// The colour at (x, y) between the pixels' centres (bilinear per channel; outside it the nearest
/// edge pixel's).
pub fn sample_rgb(image: &Rgb, x: f64, y: f64) -> u32 {
    let n = neighbours(image.width, image.height, x, y);
    let a = image.at(n.x0, n.y0);
    let b = image.at(n.x1, n.y0);
    let c = image.at(n.x0, n.y1);
    let d = image.at(n.x1, n.y1);
    let channel = |of: fn(u32) -> i32| {
        lround(mix(
            f64::from(of(a)),
            f64::from(of(b)),
            f64::from(of(c)),
            f64::from(of(d)),
            &n,
        ))
    };
    rgb(channel(red), channel(green), channel(blue))
}
