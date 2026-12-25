//! One page of a scan, from the photo to the picture that is shown and saved: straightened by its
//! four corners, in the look chosen, its brightness and contrast set, turned. The thumbnail and the
//! PDF's page both come from [`render_page`], on the desktop, on Android and in the browser: they
//! differ in their size alone.
//!
//! The photo comes as a JPEG the window has drawn: upright as the person saw it (an EXIF turn is
//! the window's to apply, and one left in the file is not read here), cut to about the page and
//! made as small as the result needs. Pure: bytes in, bytes out.

use std::io::Cursor;

use brulion_docscan::{
    Gray, Point, Quad, Rgb, SizeF, blue, detect_document, evened_out, full_quad, green,
    ink_threshold, is_convex, red, rgb, straighten, to_gray,
};
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::{ExtendedColorType, ImageDecoder};

use crate::image::{PAGE_QUALITY, rotate_cw_90};

/// The longest side a photo may have.
pub const MAX_INPUT_SIDE: u32 = 8192;
/// The most pixels a photo may have: a page at [`brulion_docscan::MAX_PAGE_SIDE`] is at most 12.3
/// million. Each one costs eight to ten bytes while the page is made.
pub const MAX_INPUT_PIXELS: u64 = 16_000_000;

/// How far inside the photo's edges the corners start when no page is found.
const UNFOUND_INSET: f64 = 0.06;

/// Four corners in shares of the photo (0 … 1): top left, top right, bottom right, bottom left.
pub type Corners = [Point; 4];

/// How a page looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageLook {
    /// The photo's colours as they are.
    Original,
    /// Colours a little stronger and lighter, as the scanner's stage shows them.
    Color,
    /// Gray, the light evened out, the paper white ([`evened_out`]).
    Document,
    /// Black ink on white paper only.
    BlackWhite,
}

impl PageLook {
    /// The look of that name, `None` for another.
    pub fn named(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "original" => Some(Self::Original),
            "color" => Some(Self::Color),
            "document" | "gray" => Some(Self::Document),
            "bw" | "blackwhite" | "b&w" => Some(Self::BlackWhite),
            _ => None,
        }
    }
}

/// What a person set for a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSettings {
    /// The page's corners; the whole photo without them.
    pub corners: Option<Corners>,
    pub look: PageLook,
    /// Quarter turns clockwise, after the straightening (a negative one the other way).
    pub quarter_turns: i32,
    /// −100 … 100, 0 as it is.
    pub brightness: i32,
    /// −100 … 100, 0 as it is.
    pub contrast: i32,
    /// The longest side of the result.
    pub max_side: i32,
}

/// A finished page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    /// A JPEG: gray (one component) for the gray looks, else colour.
    pub jpeg: Vec<u8>,
}

/// Why a page could not be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageError {
    /// The bytes are no JPEG that can be read.
    Unreadable,
    /// The photo is larger than [`MAX_INPUT_SIDE`] or [`MAX_INPUT_PIXELS`].
    TooLarge,
    /// The corners outline no page: crossed, on a line, or no numbers.
    NoPage,
    /// The result could not be written as a JPEG.
    NotWritten,
}

impl std::fmt::Display for PageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "EINVAL: the photo is no JPEG that can be read",
            Self::TooLarge => "EINVAL: the photo is too large",
            Self::NoPage => "EINVAL: the corners outline no page",
            Self::NotWritten => "the page could not be written as a JPEG",
        })
    }
}

impl std::error::Error for PageError {}

/// The photo's pixels.
fn decoded(jpeg: &[u8]) -> Result<Rgb, PageError> {
    let decoder = JpegDecoder::new(Cursor::new(jpeg)).map_err(|_| PageError::Unreadable)?;
    let (width, height) = decoder.dimensions();
    if width.max(height) > MAX_INPUT_SIDE || u64::from(width) * u64::from(height) > MAX_INPUT_PIXELS
    {
        return Err(PageError::TooLarge);
    }
    let channels = usize::from(decoder.color_type().channel_count());
    let mut bytes = vec![0; decoder.total_bytes() as usize];
    decoder
        .read_image(&mut bytes)
        .map_err(|_| PageError::Unreadable)?;
    let pixel = |c: &[u8]| match c {
        [r, g, b, ..] => rgb(i32::from(*r), i32::from(*g), i32::from(*b)),
        [v, ..] => rgb(i32::from(*v), i32::from(*v), i32::from(*v)),
        [] => 0,
    };
    let photo = Rgb {
        width: width as i32,
        height: height as i32,
        pixels: bytes.chunks_exact(channels).map(pixel).collect(),
    };
    if photo.is_null() {
        return Err(PageError::Unreadable);
    }
    Ok(photo)
}

/// The page's corners on the photo and whether a page was found; without one they stand a little
/// inside the photo's edges.
pub fn find_corners(jpeg: &[u8]) -> Result<(bool, Corners), PageError> {
    let photo = decoded(jpeg)?;
    let (w, h) = (f64::from(photo.width), f64::from(photo.height));
    let gray = to_gray(&photo);
    drop(photo);
    let share = |p: Point| Point::new((p.x / w).clamp(0.0, 1.0), (p.y / h).clamp(0.0, 1.0));
    Ok(match detect_document(&gray) {
        Some(quad) => (true, quad.map(share)),
        None => (false, full_quad(SizeF::new(1.0, 1.0), UNFOUND_INSET)),
    })
}

/// A channel's value for each it had, after CSS's `brightness()` and then `contrast()`, both in
/// percent: the scanner's stage draws the photo with those.
fn toned(brightness: i32, contrast: i32) -> [u8; 256] {
    let b = f64::from(brightness.max(0)) / 100.0;
    let c = f64::from(contrast.max(0)) / 100.0;
    std::array::from_fn(|v| {
        let light = (v as f64 * b).min(255.0);
        ((light - 127.5) * c + 127.5).round().clamp(0.0, 255.0) as u8
    })
}

/// CSS's `saturate()` by `s` (1 leaves the colours).
fn saturated(p: u32, s: f64) -> u32 {
    let (r, g, b) = (f64::from(red(p)), f64::from(green(p)), f64::from(blue(p)));
    let gray = 0.213 * r + 0.715 * g + 0.072 * b;
    let channel = |v: f64| (gray + (v - gray) * s).round() as i32;
    rgb(channel(r), channel(g), channel(b))
}

fn tone_colours(page: &mut Rgb, saturation: f64, tones: &[u8; 256]) {
    let tone = |v: i32| i32::from(tones[v as usize]);
    for p in &mut page.pixels {
        let c = if saturation == 1.0 {
            *p
        } else {
            saturated(*p, saturation)
        };
        *p = rgb(tone(red(c)), tone(green(c)), tone(blue(c)));
    }
}

/// The straightened page in gray, with an even light.
fn document(page: Rgb, tones: &[u8; 256], only_ink: bool) -> Gray {
    let gray = to_gray(&page);
    drop(page);
    let mut even = evened_out(&gray);
    if only_ink {
        // As if the page was toned before the threshold of its own: a lighter one keeps less ink.
        // But some always stays ink, and paper stays paper.
        let own = ink_threshold(&even);
        let ink = (0..=255u8)
            .take_while(|&v| i32::from(tones[usize::from(v)]) <= own)
            .last()
            .unwrap_or(0)
            .clamp(FAINTEST_CUT, PAPER_CUT);
        for v in &mut even.pixels {
            *v = if *v > ink { 255 } else { 0 };
        }
    } else {
        for v in &mut even.pixels {
            *v = tones[usize::from(*v)];
        }
    }
    even
}

/// In black and white what is this dark is ink, and what is lighter than the other is paper,
/// however the brightness and contrast are set.
const FAINTEST_CUT: u8 = 60;
const PAPER_CUT: u8 = 205;

fn encoded(
    bytes: &[u8],
    width: i32,
    height: i32,
    colour: ExtendedColorType,
) -> Result<RenderedPage, PageError> {
    let (width, height) = (width as u32, height as u32);
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, PAGE_QUALITY as u8)
        .encode(bytes, width, height, colour)
        .map_err(|_| PageError::NotWritten)?;
    Ok(RenderedPage {
        width,
        height,
        jpeg,
    })
}

/// The page `settings` describe on the photo `jpeg`.
pub fn render_page(jpeg: &[u8], settings: &PageSettings) -> Result<RenderedPage, PageError> {
    let photo = decoded(jpeg)?;
    let (w, h) = (f64::from(photo.width), f64::from(photo.height));
    let quad: Quad = match settings.corners {
        Some(corners) => {
            corners.map(|p| Point::new(p.x.clamp(0.0, 1.0) * w, p.y.clamp(0.0, 1.0) * h))
        }
        None => full_quad(SizeF::new(w, h), 0.0),
    };
    if !is_convex(&quad) {
        return Err(PageError::NoPage);
    }
    let mut page = straighten(&photo, &quad, settings.max_side);
    drop(photo);
    if page.is_null() {
        return Err(PageError::NoPage);
    }
    for _ in 0..settings.quarter_turns.rem_euclid(4) {
        page = rotate_cw_90(&page);
    }

    let brightness = 100 + settings.brightness.clamp(-100, 100);
    let contrast = 100 + settings.contrast.clamp(-100, 100);
    match settings.look {
        PageLook::Original | PageLook::Color => {
            if settings.look == PageLook::Color {
                // The stage's filter for this look (`lookFilter` in ScanView.tsx).
                tone_colours(&mut page, 1.18, &toned(brightness + 6, contrast + 16));
            } else if (brightness, contrast) != (100, 100) {
                tone_colours(&mut page, 1.0, &toned(brightness, contrast));
            }
            let bytes: Vec<u8> = page
                .pixels
                .iter()
                .flat_map(|&p| [red(p) as u8, green(p) as u8, blue(p) as u8])
                .collect();
            let (width, height) = (page.width, page.height);
            drop(page);
            encoded(&bytes, width, height, ExtendedColorType::Rgb8)
        }
        PageLook::Document | PageLook::BlackWhite => {
            let only_ink = settings.look == PageLook::BlackWhite;
            let gray = document(page, &toned(brightness, contrast), only_ink);
            encoded(&gray.pixels, gray.width, gray.height, ExtendedColorType::L8)
        }
    }
}
