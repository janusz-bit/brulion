//! Pure image and path helpers for the scan area (`src/app/scan/scanimage.h`): pixel conversions
//! between RGBA8888 and [`brulion_docscan::Rgb`], gray detection, aspect-preserving downscaling,
//! 90-degree rotations, perspective-projected sample sheet rendering, and `file://` URL handling.

use brulion_docscan::{
    Point, Quad, Rgb, Size, SizeF, blue, full_quad, green, homography, red, rgb,
};

/// The longest side a photo is worked on at (pixels): about 220 dpi on an A4 page, ~20 MB a copy.
pub const MAX_PHOTO_SIDE: i32 = 2600;

/// The JPEG quality of a scanned page.
pub const PAGE_QUALITY: i32 = 85;

/// True when every pixel in `raster` has equal red, green, and blue channels (`QImage::allGray`).
pub fn is_all_gray(raster: &Rgb) -> bool {
    raster
        .pixels
        .iter()
        .all(|&p| red(p) == green(p) && green(p) == blue(p))
}

/// Converts straight RGBA8888 bytes (`width * height * 4`) to [`Rgb`], compositing transparency
/// onto opaque white (`scan::rasterOf`). Returns a null [`Rgb`] for empty/mismatched input.
pub fn rgba_over_white(width: i32, height: i32, rgba: &[u8]) -> Rgb {
    if width <= 0 || height <= 0 {
        return Rgb::default();
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4));
    if expected != Some(rgba.len()) {
        return Rgb::default();
    }
    let mut pixels = Vec::with_capacity((width as usize) * (height as usize));
    for chunk in rgba.as_chunks::<4>().0 {
        let r = i32::from(chunk[0]);
        let g = i32::from(chunk[1]);
        let b = i32::from(chunk[2]);
        let a = i32::from(chunk[3]);
        let px = if a == 255 {
            rgb(r, g, b)
        } else if a == 0 {
            rgb(255, 255, 255)
        } else {
            let inv = 255 - a;
            let blend = |c: i32| (c * a + 255 * inv + 127) / 255;
            rgb(blend(r), blend(g), blend(b))
        };
        pixels.push(px);
    }
    Rgb {
        width,
        height,
        pixels,
    }
}

/// Converts [`Rgb`] to opaque RGBA8888 bytes (`scan::imageOf`). Returns empty for a null raster.
pub fn rgb_to_rgba(raster: &Rgb) -> Vec<u8> {
    if raster.is_null() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(raster.pixels.len() * 4);
    for &p in &raster.pixels {
        out.push(red(p) as u8);
        out.push(green(p) as u8);
        out.push(blue(p) as u8);
        out.push(255);
    }
    out
}

/// Downscales `image` preserving aspect ratio so its longer side is at most `max_side` (area
/// averaging per channel). Returns `image` unchanged if it already fits or is null.
pub fn shrink_rgb(image: &Rgb, max_side: i32) -> Rgb {
    if image.is_null() || max_side < 1 {
        return image.clone();
    }
    let longer = image.width.max(image.height);
    if longer <= max_side {
        return image.clone();
    }
    let scale = f64::from(longer) / f64::from(max_side);
    let w = (f64::from(image.width) / scale).round().max(1.0) as i32;
    let h = (f64::from(image.height) / scale).round().max(1.0) as i32;
    let mut out = Rgb::filled(w, h, 0);
    for y in 0..h {
        let y0 = y * image.height / h;
        let y1 = (y0 + 1).max((y + 1) * image.height / h);
        for x in 0..w {
            let x0 = x * image.width / w;
            let x1 = (x0 + 1).max((x + 1) * image.width / w);
            let mut sr = 0i64;
            let mut sg = 0i64;
            let mut sb = 0i64;
            let count = i64::from((y1 - y0) * (x1 - x0));
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let p = image.at(sx, sy);
                    sr += i64::from(red(p));
                    sg += i64::from(green(p));
                    sb += i64::from(blue(p));
                }
            }
            out.set(
                x,
                y,
                rgb(
                    (sr / count) as i32,
                    (sg / count) as i32,
                    (sb / count) as i32,
                ),
            );
        }
    }
    out
}

/// Rotates `image` 90 degrees counter-clockwise (equivalent to `QTransform().rotate(-90)`).
pub fn rotate_ccw_90(image: &Rgb) -> Rgb {
    if image.is_null() {
        return Rgb::default();
    }
    let mut out = Rgb::filled(image.height, image.width, 0);
    for y in 0..image.height {
        for x in 0..image.width {
            out.set(y, image.width - 1 - x, image.at(x, y));
        }
    }
    out
}

/// Rotates `image` 90 degrees clockwise (equivalent to EXIF `TransformationRotate90`).
pub fn rotate_cw_90(image: &Rgb) -> Rgb {
    if image.is_null() {
        return Rgb::default();
    }
    let mut out = Rgb::filled(image.height, image.width, 0);
    for y in 0..image.height {
        for x in 0..image.width {
            out.set(image.height - 1 - y, x, image.at(x, y));
        }
    }
    out
}

const SHEET_W: f64 = 210.0;
const SHEET_H: f64 = 297.0;

fn sample_sheet_color(q: Point) -> (i32, i32, i32) {
    // Four dark corner marks (20 × 20, inset 10 from each edge).
    let marks = [
        (10.0, 10.0, 30.0, 30.0),
        (180.0, 10.0, 200.0, 30.0),
        (180.0, 267.0, 200.0, 287.0),
        (10.0, 267.0, 30.0, 287.0),
    ];
    for (x0, y0, x1, y1) in marks {
        if q.x >= x0 && q.x <= x1 && q.y >= y0 && q.y <= y1 {
            return (15, 15, 20);
        }
    }
    // Simulated lines of "text".
    if q.y >= 54.0 && q.y < 250.0 && q.x >= 26.0 && q.x < 180.0 {
        let dy = (q.y - 54.0) % 12.0;
        let dx = (q.x - 26.0) % 36.0;
        if dy < 3.0 && dx < 30.0 {
            return (40, 40, 50);
        }
    }
    // Subtle 20-unit grid.
    let on_x_grid = q.x >= 19.7 && {
        let m = q.x % 20.0;
        m < 0.3 || m > 19.7
    };
    let on_y_grid = q.y >= 19.7 && {
        let m = q.y % 20.0;
        m < 0.3 || m > 19.7
    };
    if on_x_grid || on_y_grid {
        return (190, 200, 215);
    }
    (240, 238, 230)
}

/// Renders a synthetic photo of an A4 sheet (lines of "text", grid, four dark corner marks) lying
/// in perspective at `corners` on a grained dark desk (`scan::writeSamplePhoto`'s image).
/// Returns `None` if `size` is empty or `corners` is degenerate.
pub fn render_sample_photo(size: Size, corners: &Quad) -> Option<Rgb> {
    if size.is_empty() {
        return None;
    }
    let to_sheet = homography(corners, &full_quad(SizeF::new(SHEET_W, SHEET_H), 0.0))?;
    let mut out = Rgb::filled(size.width, size.height, 0);
    for y in 0..size.height {
        let desk = if y % 7 < 2 {
            (62, 46, 35)
        } else {
            (70, 52, 40)
        };
        for x in 0..size.width {
            let mut sr = 0i32;
            let mut sg = 0i32;
            let mut sb = 0i32;
            for s in 0..9 {
                let at = Point::new(
                    f64::from(x) + (f64::from(s % 3) + 0.5) / 3.0,
                    f64::from(y) + (f64::from(s / 3) + 0.5) / 3.0,
                );
                let q = to_sheet.map(at);
                let (r, g, b) = if q.x >= 0.0 && q.y >= 0.0 && q.x < SHEET_W && q.y < SHEET_H {
                    sample_sheet_color(q)
                } else {
                    desk
                };
                sr += r;
                sg += g;
                sb += b;
            }
            out.set(x, y, rgb(sr / 9, sg / 9, sb / 9));
        }
    }
    Some(out)
}

/// Decodes a `file:` URL to its local path; returns plain paths and Android `content:` URLs as is.
pub fn local_path(file: &str) -> String {
    if file.starts_with("file:") {
        brulion_qurl::Url::new(file).to_local_file()
    } else {
        file.to_owned()
    }
}

/// Formats a local path as a `file://` URL (`QUrl::fromLocalFile`), or `""` if `path` is empty.
pub fn local_file_url(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    format!(
        "file://{}",
        brulion_qt::to_percent_encoding(path.as_bytes(), b"/", b"")
    )
}
