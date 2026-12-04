//! Pictures decoded in safe Rust (`src/atrament/freedesktop/imagedecode.cpp`, ported; docs/RUST.md
//! Phase 8): PNG by the `png` crate, JPEG by `zune-jpeg`, WebP by `image-webp` — one decoder for every
//! platform, so untrusted notes meet memory-safe code on each. The platform's contract
//! (`atrament_ui::ImageDecoder`): turned by a JPEG's EXIF orientation, premultiplied RGBA8, the
//! longer side at most `max_side` (0: as it is; never enlarged), none for anything else or broken
//! bytes, safe from any thread.
//!
//! The C++ took these from the system's libraries (libpng, libjpeg-turbo, libwebp) where they
//! were found; the tests (`tests/decode.rs`) hold the Rust decoders to what those libraries give
//! (Pillow's decoding through them, `tests/data/make-fixtures.py`).
#![forbid(unsafe_code)]

use std::io::Cursor;

use atrament_ui::{DecodedImage, ImageDecoder};

/// The most pixels a picture decodes to (Qt's default allocation limit, 256 MB of RGBA8): a larger
/// one is not decoded at all — a header that claims huge sides costs nothing.
pub const MAX_DECODED_PIXELS: u64 = 256 * 1024 * 1024 / 4;

/// The decoders as a platform's (`Platform::image_decoder`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Decoder;

impl ImageDecoder for Decoder {
    fn decode(&self, bytes: &[u8], max_side: i32) -> Option<DecodedImage> {
        decode(bytes, max_side)
    }
    fn decodes_format(&self, format: &str) -> bool {
        decodes_format(format)
    }
}

/// Whether `decode` reads pictures of `format` (a file's suffix in lower case).
pub fn decodes_format(format: &str) -> bool {
    matches!(format, "png" | "jpeg" | "jpg" | "jpe" | "webp")
}

/// The picture in `bytes` (PNG, JPEG or WebP by its signature), upright, premultiplied, fitted to
/// `max_side`.
pub fn decode(bytes: &[u8], max_side: i32) -> Option<DecodedImage> {
    if bytes.len() < 12 {
        return None;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        decode_png(bytes, max_side)
    } else if bytes[0] == 0xff && bytes[1] == 0xd8 {
        decode_jpeg(bytes, max_side)
    } else if &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        decode_webp(bytes, max_side)
    } else {
        None
    }
}

fn fits_limit(width: u64, height: u64) -> bool {
    width > 0
        && height > 0
        && width * height <= MAX_DECODED_PIXELS
        && width <= 0x7fff_ffff
        && height <= 0x7fff_ffff
}

/// qPremultiply's rounding.
fn premultiply(rgba: &mut [u8]) {
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        if a == 255 {
            continue;
        }
        for c in &mut p[..3] {
            let t = *c as u32 * a;
            *c = ((t + (t >> 8) + 0x80) >> 8) as u8;
        }
    }
}

/// The decoded pixels scaled to the stored sides wanted and turned upright.
fn finished(
    image: DecodedImage,
    stored_width: i32,
    stored_height: i32,
    orientation: i32,
) -> DecodedImage {
    let image = if image.width != stored_width || image.height != stored_height {
        scaled_down(&image, stored_width, stored_height)
    } else {
        image
    };
    turned_upright(image, orientation)
}

/// The stored sides that show as the shown sides fitted to `max_side` (a quarter turn swaps
/// them).
fn fitted_stored(width: i32, height: i32, orientation: i32, max_side: i32) -> (i32, i32) {
    let sideways = (5..=8).contains(&orientation);
    let (w, h) = fit_sides(
        if sideways { height } else { width },
        if sideways { width } else { height },
        max_side,
    );
    if sideways { (h, w) } else { (w, h) }
}

fn decode_png(bytes: &[u8], max_side: i32) -> Option<DecodedImage> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    // Palettes and grey to RGB, tRNS to alpha; 16 bits kept (taken to 8 below, rounded).
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if !fits_limit(width as u64, height as u64) {
        return None;
    }
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buffer).ok()?;
    let data = &buffer[..frame.buffer_size()];
    let n = width as usize * height as usize;
    let mut rgba = Vec::with_capacity(n * 4);
    // (A 16-bit value to 8 bits as Qt's reader and libpng's simplified API take it: ÷257, rounded.)
    let sample = |i: usize| -> u8 {
        match frame.bit_depth {
            png::BitDepth::Sixteen => {
                let v = u16::from_be_bytes([data[2 * i], data[2 * i + 1]]) as u32;
                ((v * 255 + 32767) / 65535) as u8
            }
            _ => data[i],
        }
    };
    let channels = match frame.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None, // (expanded above)
    };
    for p in 0..n {
        let at = p * channels;
        match channels {
            1 => {
                let g = sample(at);
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
            2 => {
                let g = sample(at);
                rgba.extend_from_slice(&[g, g, g, sample(at + 1)]);
            }
            3 => rgba.extend_from_slice(&[sample(at), sample(at + 1), sample(at + 2), 255]),
            _ => rgba.extend_from_slice(&[
                sample(at),
                sample(at + 1),
                sample(at + 2),
                sample(at + 3),
            ]),
        }
    }
    premultiply(&mut rgba);
    let image = DecodedImage {
        width: width as i32,
        height: height as i32,
        pixels: rgba,
    };
    let (w, h) = fitted_stored(image.width, image.height, 1, max_side);
    Some(finished(image, w, h, 1))
}

/// The orientation (1–8) in a JPEG's EXIF data from its TIFF header on; 1 when none.
fn tiff_orientation(tiff: &[u8]) -> i32 {
    if tiff.len() < 8 {
        return 1;
    }
    let little = tiff[0] == b'I' && tiff[1] == b'I';
    if !little && !(tiff[0] == b'M' && tiff[1] == b'M') {
        return 1;
    }
    let u16_at = |at: usize| -> u32 {
        let b = [tiff[at], tiff[at + 1]];
        (if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }) as u32
    };
    let u32_at = |at: usize| -> u32 {
        if little {
            u16_at(at) | (u16_at(at + 2) << 16)
        } else {
            (u16_at(at) << 16) | u16_at(at + 2)
        }
    };
    if u16_at(2) != 42 {
        return 1;
    }
    let ifd = u32_at(4) as usize;
    if ifd < 8 || ifd + 2 > tiff.len() {
        return 1;
    }
    let count = u16_at(ifd) as usize;
    for k in 0..count {
        let entry = ifd + 2 + k * 12;
        if entry + 12 > tiff.len() {
            return 1;
        }
        if u16_at(entry) == 0x0112 {
            let value = u16_at(entry + 8);
            return if (1..=8).contains(&value) {
                value as i32
            } else {
                1
            };
        }
    }
    1
}

/// A JPEG's EXIF orientation from its APP1 segment's payload ("Exif\0\0" and TIFF): 1 when none.
pub fn exif_orientation(app1: &[u8]) -> i32 {
    if app1.len() < 6 + 8 || &app1[..6] != b"Exif\0\0" {
        return 1;
    }
    tiff_orientation(&app1[6..])
}

fn decode_jpeg(bytes: &[u8], max_side: i32) -> Option<DecodedImage> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;
    use zune_jpeg::JpegDecoder;

    let limits = DecoderOptions::default()
        .set_max_width(0x7fff_ffff)
        .set_max_height(0x7fff_ffff)
        .set_strict_mode(false);
    let mut header = JpegDecoder::new_with_options(ZCursor::new(bytes), limits);
    header.decode_headers().ok()?;
    let info = header.info()?;
    let (width, height) = (info.width as i32, info.height as i32);
    if !fits_limit(width as u64, height as u64) {
        return None;
    }
    let orientation = header.exif().map_or(1, |tiff| tiff_orientation(tiff));
    let (w, h) = fitted_stored(width, height, orientation, max_side);
    // (Decoded whole and averaged down: zune-jpeg 0.5 has no scaled IDCT yet — libjpeg's
    // eighths — so a fitted JPEG is Qt's smooth scaling of the whole rather than the C++'s.)
    let cmyk = matches!(
        header.input_colorspace(),
        Some(ColorSpace::CMYK | ColorSpace::YCCK)
    );
    let options = limits.jpeg_set_out_colorspace(if cmyk {
        ColorSpace::CMYK
    } else {
        ColorSpace::RGBA
    });
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let mut pixels = decoder.decode().ok()?;
    let (dw, dh) = decoder.dimensions()?;
    if cmyk {
        // Adobe's inverted CMYK (what Photoshop writes), as Qt's reader takes it.
        for p in pixels.as_chunks_mut::<4>().0 {
            let k = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * k + 127) / 255) as u8;
            }
            p[3] = 255;
        }
    }
    if pixels.len() != dw * dh * 4 || dw == 0 || dh == 0 {
        return None;
    }
    let image = DecodedImage {
        width: dw as i32,
        height: dh as i32,
        pixels,
    };
    Some(finished(image, w, h, orientation))
}

fn decode_webp(bytes: &[u8], max_side: i32) -> Option<DecodedImage> {
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    // (An animation: the caller's own decoder plays it.)
    if !fits_limit(width as u64, height as u64) || decoder.is_animated() {
        return None;
    }
    let size = decoder.output_buffer_size()?;
    let mut data = vec![0; size];
    decoder.read_image(&mut data).ok()?;
    let n = width as usize * height as usize;
    let mut rgba = if decoder.has_alpha() {
        data
    } else {
        let mut v = Vec::with_capacity(n * 4);
        for p in data.as_chunks::<3>().0 {
            v.extend_from_slice(&[p[0], p[1], p[2], 255]);
        }
        v
    };
    if rgba.len() != n * 4 {
        return None;
    }
    premultiply(&mut rgba);
    let image = DecodedImage {
        width: width as i32,
        height: height as i32,
        pixels: rgba,
    };
    let (w, h) = fit_sides(image.width, image.height, max_side);
    Some(finished(image, w, h, 1))
}

// --- the pure parts

/// The sides fitted so the longer is at most `max_side` (0: as they are), alike, never enlarged,
/// at least 1 — as QSize::scaled(KeepAspectRatio).
pub fn fit_sides(width: i32, height: i32, max_side: i32) -> (i32, i32) {
    if max_side > 0 && width > 0 && height > 0 && width.max(height) > max_side {
        if width >= height {
            (
                max_side,
                ((height as i64 * max_side as i64 / width as i64) as i32).max(1),
            )
        } else {
            (
                ((width as i64 * max_side as i64 / height as i64) as i32).max(1),
                max_side,
            )
        }
    } else {
        (width, height)
    }
}

/// Premultiplied RGBA8 scaled down to `width` × `height` by area averaging (each pixel the mean of
/// the area it covers); the same sides: as it is; larger or empty: an empty picture.
pub fn scaled_down(image: &DecodedImage, width: i32, height: i32) -> DecodedImage {
    if width == image.width && height == image.height {
        return image.clone();
    }
    if width < 1
        || height < 1
        || width > image.width
        || height > image.height
        || image.pixels.len() != image.width as usize * image.height as usize * 4
    {
        return DecodedImage::default();
    }
    // Each axis's taps: the source pixels an output pixel covers and how much of each.
    struct Tap {
        first: usize,
        weights: Vec<f32>,
    }
    let taps_of = |from: i32, to: i32| -> Vec<Tap> {
        let k = from as f64 / to as f64;
        (0..to)
            .map(|i| {
                let (a, b) = (i as f64 * k, (i + 1) as f64 * k);
                let first = a.floor() as i32;
                let last = (from - 1).min(b.ceil() as i32 - 1);
                Tap {
                    first: first as usize,
                    weights: (first..=last)
                        .map(|j| ((b.min(j as f64 + 1.0) - a.max(j as f64)).max(0.0) / k) as f32)
                        .collect(),
                }
            })
            .collect()
    };
    let across = taps_of(image.width, width);
    let down = taps_of(image.height, height);
    let (sw, w, h) = (image.width as usize, width as usize, height as usize);
    // Rows first (the narrower buffer between: width × the source's height floats).
    let mut mid = vec![0f32; w * image.height as usize * 4];
    for y in 0..image.height as usize {
        let row = &image.pixels[y * sw * 4..(y + 1) * sw * 4];
        for (x, t) in across.iter().enumerate() {
            let mut acc = [0f32; 4];
            for (k, weight) in t.weights.iter().enumerate() {
                for (c, a) in acc.iter_mut().enumerate() {
                    *a += row[(t.first + k) * 4 + c] as f32 * weight;
                }
            }
            mid[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&acc);
        }
    }
    let mut out = vec![0u8; w * h * 4];
    for (y, t) in down.iter().enumerate() {
        for x in 0..w {
            let mut acc = [0f32; 4];
            for (k, weight) in t.weights.iter().enumerate() {
                let p = ((t.first + k) * w + x) * 4;
                for (c, a) in acc.iter_mut().enumerate() {
                    *a += mid[p + c] * weight;
                }
            }
            let o = &mut out[(y * w + x) * 4..(y * w + x) * 4 + 4];
            o[3] = (acc[3].round() as i32).clamp(0, 255) as u8;
            for c in 0..3 {
                // (Premultiplied: no channel above the alpha.)
                o[c] = o[3].min((acc[c].round() as i32).clamp(0, 255) as u8);
            }
        }
    }
    DecodedImage {
        width,
        height,
        pixels: out,
    }
}

/// Turned upright by an EXIF orientation (1–8; anything else: as it is), as Qt's readers turn it.
pub fn turned_upright(image: DecodedImage, orientation: i32) -> DecodedImage {
    if !(2..=8).contains(&orientation)
        || image.pixels.len() != image.width as usize * image.height as usize * 4
    {
        return image;
    }
    let (sw, sh) = (image.width as usize, image.height as usize);
    let sideways = orientation >= 5;
    let (ow, oh) = if sideways { (sh, sw) } else { (sw, sh) };
    let mut out = vec![0u8; image.pixels.len()];
    for y in 0..oh {
        for x in 0..ow {
            let (sx, sy) = match orientation {
                2 => (sw - 1 - x, y),
                3 => (sw - 1 - x, sh - 1 - y),
                4 => (x, sh - 1 - y),
                5 => (y, x),
                6 => (y, sh - 1 - x),
                7 => (sw - 1 - y, sh - 1 - x),
                _ => (sw - 1 - y, x),
            };
            let from = (sy * sw + sx) * 4;
            out[(y * ow + x) * 4..(y * ow + x) * 4 + 4]
                .copy_from_slice(&image.pixels[from..from + 4]);
        }
    }
    DecodedImage {
        width: ow as i32,
        height: oh as i32,
        pixels: out,
    }
}
