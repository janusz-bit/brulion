//! A drawing's backdrop (`drawing/backdrop.h`): a picture or a PDF page under the ink — an
//! ordinary Excalidraw image element at index 0, locked, marked by
//! `customData.brulionBackdrop = {"path": "<vault path>", "page": <1-based; 0 a picture>}`, its
//! raster in the scene's `files`.

use std::collections::BTreeSet;

use brulion_qtjson::{Object, Value};
use sha1::{Digest, Sha1};

use crate::edit::{EditStamp, random_of};
use crate::excalidraw::element_json;
use crate::geom::{Point, Rect, Size};
use crate::model::*;
use brulion_qtjson::qt_double;

/// The key of the marker in the element's customData.
pub const BACKDROP_KEY: &str = "brulionBackdrop";
/// The long side of a new backdrop (scene units).
pub const BACKDROP_LONG_SIDE: f64 = 1200.0;
/// The raster's long side (pixels) and the least a large one is shrunk to.
pub const BACKDROP_MAX_PIXELS: i32 = 2400;
pub const BACKDROP_MIN_PIXELS: i32 = 1200;
/// The largest encoded raster a backdrop takes.
pub const MAX_BACKDROP_BYTES: usize = 4 * 1024 * 1024;
/// The most PDF pages inserted at once.
pub const MAX_PAGES_PER_INSERT: i32 = 60;
/// The largest page number a marker may name.
pub const MAX_BACKDROP_PAGE: i32 = 100_000;

/// Where a backdrop came from: the file's vault path and, for a PDF, its page (0: a picture).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackdropSource {
    pub path: String,
    pub page: i32,
}

/// A backdrop's raster as stored: its encoded bytes, mime type and size in pixels.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackdropImage {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub width: i32,
    pub height: i32,
}

const MIME_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

fn marker_of(e: &Element) -> &Value {
    e.element.value("customData").get(BACKDROP_KEY)
}

/// The path as a relative vault path, or "".
fn safe_path(path: &str) -> String {
    if path.is_empty() || utf16_len(path) > 4096 || path.starts_with('/') || path.starts_with('\\')
    {
        return String::new();
    }
    let mut units = path.encode_utf16();
    let _ = units.next();
    if units.next() == Some(u16::from(b':')) {
        return String::new();
    }
    if path.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f) {
        return String::new();
    }
    let slashes = path.replace('\\', "/");
    if slashes.split('/').any(|part| part == "..") {
        String::new()
    } else {
        path.to_owned()
    }
}

fn safe_page(v: &Value) -> i32 {
    if !v.is_double() {
        return 0;
    }
    let page = v.to_double();
    if !page.is_finite()
        || page != page.floor()
        || page < 1.0
        || page > f64::from(MAX_BACKDROP_PAGE)
    {
        return 0;
    }
    page as i32
}

fn marker_json(source: &BackdropSource) -> Object {
    let mut o = Object::new();
    o.insert("path", safe_path(&source.path));
    o.insert(
        "page",
        if (1..=MAX_BACKDROP_PAGE).contains(&source.page) {
            source.page
        } else {
            0
        },
    );
    o
}

/// The index of the drawing's backdrop: 0 when the first element is a locked image whose
/// customData has the marker (an object).
pub fn backdrop_index(d: &Drawing) -> Option<usize> {
    let e = d.strokes.first()?;
    (e.r#type == ElementType::Image && e.locked && marker_of(e).is_object()).then_some(0)
}

/// The backdrop's source (`None`: no backdrop).
pub fn backdrop_source(d: &Drawing) -> Option<BackdropSource> {
    backdrop_index(d)?;
    let marker = marker_of(&d.strokes[0]).to_object();
    Some(BackdropSource {
        path: safe_path(&marker.value("path").to_qstring()),
        page: safe_page(marker.value("page")),
    })
}

/// The scene size of a new backdrop of `width` × `height` pixels (an empty size for an invalid
/// one: `QSizeF()`, −1 × −1).
pub fn backdrop_scene_size(width: i32, height: i32) -> Size {
    if width <= 0 || height <= 0 {
        return Size::new(-1.0, -1.0);
    }
    let k = BACKDROP_LONG_SIDE / f64::from(width.max(height));
    Size::new(round2(f64::from(width) * k), round2(f64::from(height) * k))
}

/// The file id of a raster: the SHA-1 of its bytes in hex.
pub fn file_id_of(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `"data:<mimeType>;base64,<bytes>"`.
pub fn data_url(image: &BackdropImage) -> String {
    format!(
        "data:{};base64,{}",
        image.mime_type,
        crate::base64::encode(&image.bytes)
    )
}

/// The raster is one a backdrop takes.
pub fn valid_backdrop_image(image: &BackdropImage) -> bool {
    !image.bytes.is_empty()
        && image.bytes.len() <= MAX_BACKDROP_BYTES
        && MIME_TYPES.contains(&image.mime_type.as_str())
        && image.width > 0
        && image.height > 0
}

/// Put `image` under everything as the backdrop (or replace the backdrop's picture). False —
/// nothing changed — for an invalid image.
pub fn set_backdrop(
    d: &mut Drawing,
    image: &BackdropImage,
    source: &BackdropSource,
    stamp: &EditStamp,
) -> bool {
    if !valid_backdrop_image(image) {
        return false;
    }
    let size = backdrop_scene_size(image.width, image.height);
    let file_id = file_id_of(&image.bytes);
    let mut file = Object::new();
    file.insert("mimeType", image.mime_type.as_str());
    file.insert("id", file_id.as_str());
    file.insert("dataURL", data_url(image));
    file.insert("created", qt_double(stamp.now as f64));
    file.insert("lastRetrieved", qt_double(stamp.now as f64));
    d.files.insert(file_id.as_str(), file);
    if backdrop_index(d) == Some(0) {
        let e = &mut d.strokes[0];
        e.r#box = Rect::from_size(e.r#box.top_left(), size);
        e.angle = 0.0;
        e.opacity = 100;
        e.flip_x = false;
        e.flip_y = false;
        e.file_id = file_id;
        e.version = if e.version < i32::MAX {
            e.version + 1
        } else {
            2
        };
        e.version_nonce = random_of(stamp);
        e.updated = stamp.now;
        let mut custom = e.element.value("customData").to_object();
        custom.insert(BACKDROP_KEY, marker_json(source));
        e.element.insert("customData", custom);
        e.element.insert("crop", Value::Null);
        e.element.insert(
            "scale",
            Value::Array(vec![Value::Integer(1), Value::Integer(1)]),
        );
        e.element.insert("status", "saved");
        return true;
    }
    let id = match &stamp.new_id {
        Some(f) => f(),
        None => "backdrop".to_owned(),
    };
    let seed = random_of(stamp);
    let version_nonce = random_of(stamp);
    let mut e = Element {
        r#type: ElementType::Image,
        id,
        r#box: Rect::from_size(Point::new(0.0, 0.0), size),
        color: "transparent".into(),
        fill: "transparent".into(),
        width: 1.0,
        roughness: 0,
        locked: true,
        file_id,
        seed,
        version: 1,
        version_nonce,
        updated: stamp.now,
        ..Element::default()
    };
    let mut json = element_json(&e, None);
    json.insert("crop", Value::Null);
    let mut custom = Object::new();
    custom.insert(BACKDROP_KEY, marker_json(source));
    json.insert("customData", custom);
    e.element = json;
    d.strokes.insert(0, e);
    true
}

/// Remove the backdrop. False when there is none.
pub fn remove_backdrop(d: &mut Drawing) -> bool {
    if backdrop_index(d) != Some(0) {
        return false;
    }
    d.strokes.remove(0);
    true
}

/// A new drawing on `image`: the backdrop set and its theme (Light on a picture, Auto on a PDF
/// page).
pub fn new_drawing_on_backdrop(
    image: &BackdropImage,
    source: &BackdropSource,
    stamp: &EditStamp,
) -> Option<Drawing> {
    let mut d = Drawing::default();
    if !set_backdrop(&mut d, image, source, stamp) {
        return None;
    }
    d.theme = if source.page > 0 {
        PaperTheme::Auto
    } else {
        PaperTheme::Light
    };
    Some(d)
}

/// `QStringView::toInt()` of digits only: `None` beyond `int`.
fn digits_to_int(s: &str) -> Option<i32> {
    s.parse::<i32>().ok()
}

/// The pages a user typed out of `count` (see the C++ header).
pub fn parse_page_ranges(text: &str, count: i32, limit: i32) -> Vec<i32> {
    if count <= 0 || limit <= 0 {
        return Vec::new();
    }
    let lower = brulion_util::unicode::to_lower(qt_trimmed(text));
    let mut pages: BTreeSet<i32> = BTreeSet::new();
    let limit = limit as usize;
    let add = |pages: &mut BTreeSet<i32>, p: i32| -> bool {
        if pages.len() >= limit && pages.last().is_some_and(|&last| p > last) {
            return false;
        }
        pages.insert(p);
        if pages.len() > limit {
            pages.pop_last();
        }
        true
    };
    let add_range = |pages: &mut BTreeSet<i32>, a: i32, b: i32| {
        let (a, b) = if a > b { (b, a) } else { (a, b) };
        let a = a.max(1);
        let b = b.min(count);
        let mut p = i64::from(a);
        while p <= i64::from(b) && add(pages, p as i32) {
            p += 1;
        }
    };
    if lower == "wszystkie" || lower == "all" || lower == "*" {
        add_range(&mut pages, 1, count);
        return pages.into_iter().collect();
    }
    let number = |s: &str| -> Option<i32> {
        let s = qt_trimmed(s);
        if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        digits_to_int(s)
    };
    let is_dash = |c: char| c == '-' || c == '\u{2013}' || c == '\u{2014}';
    let lower = lower.replace(';', ",");
    for raw_part in lower.split(',') {
        let part = qt_trimmed(raw_part);
        let dash = part.find(is_dash);
        let a = number(&part[..dash.unwrap_or(part.len())]);
        let b = match dash {
            None => a,
            Some(i) => {
                let len = part[i..].chars().next().map_or(1, char::len_utf8);
                number(&part[i + len..])
            }
        };
        if let (Some(a), Some(b)) = (a, b) {
            add_range(&mut pages, a, b);
        }
    }
    pages.into_iter().collect()
}

/// Sorted unique pages as a user would type them: runs of three or more as ranges.
pub fn format_page_ranges(pages: &[i32]) -> String {
    let mut sorted: Vec<i32> = pages.iter().copied().filter(|&p| p >= 1).collect();
    sorted.sort_unstable();
    sorted.dedup();
    let mut parts = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let mut j = i;
        while j + 1 < sorted.len() && sorted[j + 1] == sorted[j] + 1 {
            j += 1;
        }
        if j - i >= 2 {
            parts.push(format!("{}-{}", sorted[i], sorted[j]));
        } else {
            for p in &sorted[i..=j] {
                parts.push(p.to_string());
            }
        }
        i = j + 1;
    }
    parts.join(", ")
}
