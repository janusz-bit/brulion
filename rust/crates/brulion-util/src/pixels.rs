//! A picture's pixels without an image library (`util/pixels.h`; docs/ATRAMENT.md, E5's cut 3,
//! step 2): RGBA8, rows from the top, alpha premultiplied — Atrament's decoded image's contract,
//! what the platforms' decoders give. Scaling, turning by EXIF orientation, flattening, grey and
//! PNG, each as the C++ computes it (bit for bit: the same float operations in the same order),
//! which its tests hold to QtGui's results.

use std::io::Write;

/// RGBA8 pixels, rows from the top, alpha premultiplied.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// width × height × 4 bytes.
    pub rgba: Vec<u8>,
}

impl Pixels {
    /// No pixels, or a buffer of another size than the sides say.
    pub fn is_null(&self) -> bool {
        self.width == 0
            || self.height == 0
            || self.rgba.len() != self.width as usize * self.height as usize * 4
    }

    /// The byte offset of pixel (`x`, `y`) in [`Pixels::rgba`].
    pub fn offset(&self, x: u32, y: u32) -> usize {
        (y as usize * self.width as usize + x as usize) * 4
    }

    /// Pixel (`x`, `y`): its four bytes.
    pub fn at(&self, x: u32, y: u32) -> &[u8] {
        let i = self.offset(x, y);
        &self.rgba[i..i + 4]
    }
}

/// Pixels of `width` × `height` (each side at least 1), transparent.
pub fn make_pixels(width: u32, height: u32) -> Pixels {
    let (width, height) = (width.max(1), height.max(1));
    Pixels {
        width,
        height,
        rgba: vec![0; width as usize * height as usize * 4],
    }
}

/// One output pixel's taps along an axis: the first source index and the weights from it on.
struct Tap {
    first: usize,
    weights: Vec<f32>,
}

/// The taps that take `from` samples to `to`: area averaging when making smaller (or the same),
/// the two nearest centres' bilinear weights when making larger.
fn taps_of(from: u32, to: u32) -> Vec<Tap> {
    let k = f64::from(from) / f64::from(to);
    (0..to)
        .map(|i| {
            if to <= from {
                let (a, b) = (f64::from(i) * k, f64::from(i + 1) * k);
                let first = a.floor() as i64;
                let last = (i64::from(from) - 1).min(b.ceil() as i64 - 1);
                let weights = (first..=last)
                    .map(|j| {
                        let overlap = b.min(j as f64 + 1.0) - a.max(j as f64);
                        (overlap.max(0.0) / k) as f32
                    })
                    .collect();
                Tap {
                    first: first as usize,
                    weights,
                }
            } else {
                let c = (f64::from(i) + 0.5) * k - 0.5;
                let j0 = c.floor() as i64;
                let f = (c - j0 as f64) as f32;
                if j0 < 0 {
                    Tap {
                        first: 0,
                        weights: vec![1.0],
                    }
                } else if j0 >= i64::from(from) - 1 {
                    Tap {
                        first: from as usize - 1,
                        weights: vec![1.0],
                    }
                } else {
                    Tap {
                        first: j0 as usize,
                        weights: vec![1.0 - f, f],
                    }
                }
            }
        })
        .collect()
}

/// Resamples rows (`horizontal`) or columns of `src` (`w` × `h`, 4 channels) by `taps` into floats.
fn pass<T: Copy + Into<f32>>(
    src: &[T],
    w: usize,
    h: usize,
    horizontal: bool,
    taps: &[Tap],
) -> Vec<f32> {
    let (out_w, out_h) = if horizontal {
        (taps.len(), h)
    } else {
        (w, taps.len())
    };
    let mut out = vec![0.0f32; out_w * out_h * 4];
    for y in 0..out_h {
        for x in 0..out_w {
            let tap = &taps[if horizontal { x } else { y }];
            let mut acc = [0.0f32; 4];
            for (t, &weight) in tap.weights.iter().enumerate() {
                let (sx, sy) = if horizontal {
                    (tap.first + t, y)
                } else {
                    (x, tap.first + t)
                };
                let p = &src[(sy * w + sx) * 4..][..4];
                for c in 0..4 {
                    acc[c] += p[c].into() * weight;
                }
            }
            out[(y * out_w + x) * 4..][..4].copy_from_slice(&acc);
        }
    }
    out
}

/// `std::lround` of a float, clamped to a byte.
fn to_byte(v: f32) -> u8 {
    (v.round() as i64).clamp(0, 255) as u8
}

/// Qt's `qPremultiply` for one channel.
fn premultiply(c: u32, a: u32) -> u8 {
    let t = c * a;
    ((t + (t >> 8) + 0x80) >> 8) as u8
}

/// `pixels` at `width` × `height`: a side made smaller by area averaging (each pixel the mean of
/// the area it covers — QImage's smooth scaling), a side made larger by bilinear filtering of the
/// pixels' centres. Null for null pixels or a side of 0.
pub fn scaled(pixels: &Pixels, width: u32, height: u32) -> Pixels {
    if pixels.is_null() || width < 1 || height < 1 {
        return Pixels::default();
    }
    if width == pixels.width && height == pixels.height {
        return pixels.clone();
    }
    let across = taps_of(pixels.width, width);
    let down = taps_of(pixels.height, height);
    let (pw, ph) = (pixels.width as usize, pixels.height as usize);
    // The pass that leaves fewer pixels first (a photo fitted: the smaller buffer in between).
    let rows_first = width as usize * ph <= pw * height as usize;
    let done = if rows_first {
        let mid = pass(&pixels.rgba, pw, ph, true, &across);
        pass(&mid, width as usize, ph, false, &down)
    } else {
        let mid = pass(&pixels.rgba, pw, ph, false, &down);
        pass(&mid, pw, height as usize, true, &across)
    };
    let mut out = make_pixels(width, height);
    for (o, d) in out
        .rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(done.as_chunks::<4>().0)
    {
        let a = to_byte(d[3]);
        o[3] = a;
        for c in 0..3 {
            o[c] = a.min(to_byte(d[c])); // (premultiplied: no channel above the alpha)
        }
    }
    out
}

/// The sides `width` × `height` fit into a `max_side` square at: both sides alike, the longer at
/// most `max_side` (0: as they are), never enlarged, never below 1 px — as
/// `QSize::scaled(KeepAspectRatio)`.
pub fn fitted_sides(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    if max_side == 0 || width == 0 || height == 0 || width.max(height) <= max_side {
        return (width, height);
    }
    // QSize::scaled(KeepAspectRatio): the side that fits exactly, the other rounded down.
    let (w, h, m) = (u64::from(width), u64::from(height), u64::from(max_side));
    if width >= height {
        (max_side, (h * m / w).max(1) as u32)
    } else {
        ((w * m / h).max(1) as u32, max_side)
    }
}

/// [`scaled`] to [`fitted_sides`] (a copy when it is the same).
pub fn fitted(pixels: &Pixels, max_side: u32) -> Pixels {
    let (w, h) = fitted_sides(pixels.width, pixels.height, max_side);
    scaled(pixels, w, h)
}

/// Turned upright from an EXIF orientation (1–8; anything else: as they are), as Qt's readers
/// with autoTransform: 2 mirrored, 3 half a turn, 4 flipped, 5 flipped then a quarter turn
/// clockwise, 6 a quarter turn, 7 mirrored then a quarter turn, 8 three quarters.
pub fn oriented(pixels: &Pixels, orientation: u8) -> Pixels {
    if pixels.is_null() || !(2..=8).contains(&orientation) {
        return pixels.clone();
    }
    let (w, h) = (pixels.width, pixels.height);
    let sideways = orientation >= 5;
    let mut out = if sideways {
        make_pixels(h, w)
    } else {
        make_pixels(w, h)
    };
    for y in 0..out.height {
        for x in 0..out.width {
            let (sx, sy) = match orientation {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let (from, to) = (pixels.offset(sx, sy), out.offset(x, y));
            out.rgba[to..to + 4].copy_from_slice(&pixels.rgba[from..from + 4]);
        }
    }
    out
}

/// Drawn over an opaque colour: every pixel opaque (a JPEG has no transparency — a page shows a
/// picture on white).
pub fn flattened(pixels: &Pixels, red: u8, green: u8, blue: u8) -> Pixels {
    if pixels.is_null() {
        return pixels.clone();
    }
    let mut out = pixels.clone();
    let ground = [red, green, blue];
    for p in out.rgba.as_chunks_mut::<4>().0 {
        let rest = 255 - u32::from(p[3]);
        for c in 0..3 {
            p[c] = (u32::from(p[c]) + (u32::from(ground[c]) * rest + 127) / 255).min(255) as u8;
        }
        p[3] = 255;
    }
    out
}

/// sRGB's transfer both ways: a byte to linear light, and linear light (4096 steps) to a byte.
struct GreyTables {
    linear: [f32; 256],
    encoded: [u8; 4097],
}

fn grey_tables() -> &'static GreyTables {
    static TABLES: std::sync::OnceLock<GreyTables> = std::sync::OnceLock::new();
    TABLES.get_or_init(|| {
        let mut t = GreyTables {
            linear: [0.0; 256],
            encoded: [0; 4097],
        };
        for (v, linear) in t.linear.iter_mut().enumerate() {
            let c = v as f64 / 255.0;
            *linear = (if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }) as f32;
        }
        for (k, encoded) in t.encoded.iter_mut().enumerate() {
            let l = k as f64 / 4096.0;
            let c = if l <= 0.0031308 {
                l * 12.92
            } else {
                1.055 * l.powf(1.0 / 2.4) - 0.055
            };
            *encoded = ((c * 255.0).round() as i64).clamp(0, 255) as u8;
        }
        t
    })
}

/// One byte of grey per pixel, rows from the top, as Qt 6's conversion to Grayscale8 gives it: the
/// colour's luminance in linear light (sRGB's primaries), back in sRGB; alpha left out.
pub fn grey(pixels: &Pixels) -> Vec<u8> {
    if pixels.is_null() {
        return Vec::new();
    }
    let tables = grey_tables();
    straight_rgba(pixels)
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let y = 0.2126f32 * tables.linear[usize::from(p[0])]
                + 0.7152f32 * tables.linear[usize::from(p[1])]
                + 0.0722f32 * tables.linear[usize::from(p[2])];
            tables.encoded[((y * 4096.0).round() as i64).clamp(0, 4096) as usize]
        })
        .collect()
}

/// The pixels with straight (not premultiplied) alpha, for an encoder (PNG keeps it so).
pub fn straight_rgba(pixels: &Pixels) -> Vec<u8> {
    if pixels.is_null() {
        return Vec::new();
    }
    let mut out = pixels.rgba.clone();
    for p in out.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a == 255 {
            continue;
        }
        for c in &mut p[..3] {
            *c = (u32::from(*c) * 255 + a / 2)
                .checked_div(a)
                .map_or(0, |v| v.min(255) as u8);
        }
    }
    out
}

/// The CRC-32 of PNG's chunks (ISO 3309, as zlib's).
fn crc32(parts: &[&[u8]]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (n, entry) in t.iter_mut().enumerate() {
            let mut c = n as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *entry = c;
        }
        t
    });
    let mut c = 0xffff_ffffu32;
    for b in parts.iter().flat_map(|p| p.iter()) {
        c = table[((c ^ u32::from(*b)) & 0xff) as usize] ^ (c >> 8);
    }
    c ^ 0xffff_ffff
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32(&[kind, data]).to_be_bytes());
}

/// The pixels as a PNG file (RGB when every pixel is opaque, else RGBA with straight alpha; rows
/// unfiltered, deflated at zlib's default level, as miniz's writer writes them); empty for null
/// pixels.
pub fn encoded_png(pixels: &Pixels) -> Vec<u8> {
    if pixels.is_null() {
        return Vec::new();
    }
    let straight = straight_rgba(pixels);
    let opaque = straight.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let channels = if opaque { 3 } else { 4 };
    let row = pixels.width as usize * channels;
    let mut raw = Vec::with_capacity((row + 1) * pixels.height as usize);
    for line in straight.chunks_exact(pixels.width as usize * 4) {
        raw.push(0); // filter: none
        if opaque {
            line.as_chunks::<4>()
                .0
                .iter()
                .for_each(|p| raw.extend_from_slice(&p[..3]));
        } else {
            raw.extend_from_slice(line);
        }
    }
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
    if encoder.write_all(&raw).is_err() {
        return Vec::new();
    }
    let Ok(deflated) = encoder.finish() else {
        return Vec::new();
    };
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&pixels.width.to_be_bytes());
    ihdr.extend_from_slice(&pixels.height.to_be_bytes());
    ihdr.extend_from_slice(&[8, if opaque { 2 } else { 6 }, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &deflated);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Pixels from straight RGBA8 (a decoder's or PNG's), alpha premultiplied; null when `rgba` is
/// not width × height × 4 bytes.
pub fn from_straight_rgba(width: u32, height: u32, mut rgba: Vec<u8>) -> Pixels {
    if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
        return Pixels::default();
    }
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a == 255 {
            continue;
        }
        for c in &mut p[..3] {
            *c = premultiply(u32::from(*c), a);
        }
    }
    Pixels {
        width,
        height,
        rgba,
    }
}
