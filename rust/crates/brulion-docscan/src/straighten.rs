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

/// The paper's brightness and how far its grain goes below it, from the histogram of a page in an
/// even light: the highest peak and its width.
fn paper_and_grain(histogram: &[usize; 256]) -> (usize, usize) {
    // (Evening out leaves some values out: the mean of five.)
    let count = |v: usize| {
        histogram[v.saturating_sub(2)..(v + 3).min(256)]
            .iter()
            .sum::<usize>()
    };
    let paper = (128..256).max_by_key(|&v| count(v)).unwrap_or(255);
    let below = (0..paper).rev().find(|&v| count(v) * 20 < count(paper));
    (paper, below.map_or(0, |edge| paper - edge))
}

/// The value that becomes black: the darkest percent of the page, but at most the darker half of its
/// ink (the soft edges of the letters are the other half). With less ink than a percent (a
/// signature, a short letter) also no more than leaves the grain of the paper nearly white.
fn black_point(histogram: &[usize; 256]) -> usize {
    let pixels: usize = histogram.iter().sum();
    let (paper, grain) = paper_and_grain(histogram);
    let ceiling = paper.saturating_sub((grain * 5 / 2).max(12));
    let ink: usize = histogram[..=ceiling].iter().sum();
    let (share, most) = if ink > pixels / 100 {
        ((pixels / 100).min(ink / 2), ceiling)
    } else if ink > pixels / 2000 {
        // Where paper − grain becomes 200 of 255.
        let most = (paper.saturating_sub(grain + 200) * 255) / 55;
        (ink / 2, ceiling.min(most))
    } else {
        return 0; // (specks)
    };
    let mut seen = 0;
    let darkest = histogram.iter().position(|&n| {
        seen += n;
        seen > share
    });
    darkest.unwrap_or(0).min(most)
}

/// `page` with the light evened out (each pixel against [`paper_light`]), its ink darkened until
/// its darkest percent is black.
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
    let dark = black_point(&histogram) as i32;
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
