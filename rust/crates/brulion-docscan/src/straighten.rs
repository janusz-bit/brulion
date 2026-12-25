//! A photographed page made flat and given a scan's look: [`straighten`] maps the four corners the
//! user confirmed onto a rectangle (the perspective of [`crate::geometry`], each pixel of the
//! result sampled bilinearly from the photo), [`apply_look`] then evens out the light and, for
//! "black and white", keeps only ink and paper.

use crate::detect::otsu_threshold;
use crate::geometry::{Quad, full_quad, homography, straightened_size};
use crate::raster::{Gray, Rgb, blurred, sample_gray, sample_rgb, to_gray, to_rgb};
use crate::{Point, SizeF, lround};

/// The longest side a straightened page gets by default (pixels): about 300 dpi on an A4 page.
pub const MAX_PAGE_SIDE: i32 = 3508;

/// The page within `corners` ([`crate::order_corners`]' order, the photo's pixels) of `photo` as
/// a rectangle ([`straightened_size`]`(corners, max_side)`); a null image for a quad that is not
/// convex or a null photo.
pub fn straighten(photo: &Rgb, corners: &Quad, max_side: i32) -> Rgb {
    let size = straightened_size(corners, max_side);
    if photo.is_null() || size.is_empty() {
        return Rgb::default();
    }
    let Some(to_photo) = homography(&full_quad(SizeF::from(size), 0.0), corners) else {
        return Rgb::default();
    };
    let mut out = Rgb::filled(size.width, size.height, 0);
    for y in 0..size.height {
        for x in 0..size.width {
            let p = to_photo.map(Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5));
            out.set(x, y, sample_rgb(photo, p.x, p.y));
        }
    }
    out
}

/// How a scanned page looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    /// The photo's colours as they are.
    Original,
    /// Gray, the light evened out over the page (shadows, a lamp's falloff), paper white.
    Document,
    /// Document, then black ink on white paper only.
    BlackWhite,
}

/// The look's name ("original", "document", "blackwhite").
pub fn look_name(look: Look) -> &'static str {
    match look {
        Look::Original => "original",
        Look::Document => "document",
        Look::BlackWhite => "blackwhite",
    }
}

/// The look [`look_name`] names, `None` for another.
pub fn look_named(name: &str) -> Option<Look> {
    [Look::Original, Look::Document, Look::BlackWhite]
        .into_iter()
        .find(|&look| look_name(look) == name)
}

/// The light behind the page: its brightest pixels per block (the ink left out), smoothed and
/// grown back to the page's size. The same size as `page`.
pub fn paper_light(page: &Gray) -> Gray {
    if page.is_null() {
        return Gray::default();
    }
    let block = 4.max(page.width.max(page.height) / 40);
    let bw = (page.width + block - 1) / block;
    let bh = (page.height + block - 1) / block;
    let mut blocks = Gray::filled(bw, bh, 0);
    for y in 0..page.height {
        for x in 0..page.width {
            let v = page.at(x, y);
            if v > blocks.at(x / block, y / block) {
                blocks.set(x / block, y / block, v);
            }
        }
    }
    let blocks = blurred(&blurred(&blocks));
    let mut out = Gray::filled(page.width, page.height, 0);
    let b = f64::from(block);
    for y in 0..page.height {
        for x in 0..page.width {
            let v = sample_gray(&blocks, (f64::from(x) + 0.5) / b, (f64::from(y) + 0.5) / b);
            out.set(x, y, lround(v) as u8);
        }
    }
    out
}

/// The brightest value [`evened_out`] makes black. Paper in an even light is far above it.
const MAX_DARK: usize = 100;

/// `page` with the light evened out (each pixel against [`paper_light`]), its darkest percent
/// black: of a page with less ink than that (a signature, a short letter) the ink alone, never the
/// grain of the paper.
pub fn evened_out(page: &Gray) -> Gray {
    let light = paper_light(page);
    if light.is_null() {
        return Gray::default();
    }
    let mut out = page.clone();
    let mut histogram = [0usize; 256];
    for (i, o) in out.pixels.iter_mut().enumerate() {
        let v = 255.min(i32::from(page.pixels[i]) * 255 / i32::from(light.pixels[i]).max(1));
        *o = v as u8;
        histogram[v as usize] += 1;
    }
    // The darkest percent becomes black, the rest spread over the range.
    let percent = page.pixels.len() / 100;
    let mut dark = 0usize;
    let mut seen = histogram[0];
    while seen <= percent && dark < MAX_DARK {
        dark += 1;
        seen += histogram[dark];
    }
    let dark = dark as i32;
    for c in &mut out.pixels {
        *c = ((i32::from(*c) - dark) * 255 / (255 - dark)).clamp(0, 255) as u8;
    }
    out
}

/// The brightest value that is still ink on a page whose light is evened out ([`evened_out`]):
/// Otsu's, but never one among the grain of the paper, where it lies on a page with hardly any ink.
pub fn ink_threshold(even: &Gray) -> i32 {
    let mut histogram = [0i32; 256];
    for &c in &even.pixels {
        histogram[usize::from(c)] += 1;
    }
    otsu_threshold(&histogram).clamp(100, 190)
}

/// `page` in the look `look`.
pub fn apply_look(page: &Rgb, look: Look) -> Rgb {
    if look == Look::Original || page.is_null() {
        return page.clone();
    }
    let mut even = evened_out(&to_gray(page));
    if look == Look::BlackWhite {
        let threshold = ink_threshold(&even);
        for c in &mut even.pixels {
            *c = if i32::from(*c) > threshold { 255 } else { 0 };
        }
    }
    to_rgb(&even)
}
