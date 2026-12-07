//! Narrow host trait [`ScanHost`] (cache filesystem, wall clock, image decoding/encoding) and its
//! in-memory test double [`FakeScanHost`] with a deterministic synthetic JPEG codec.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use brulion_docscan::{Quad, Rgb, Size, blue, green, red, rgb};
use jiff::civil::{DateTime, date};

use crate::image::{is_all_gray, render_sample_photo, rotate_ccw_90, rotate_cw_90, shrink_rgb};

/// What [`crate::ScanSession`] asks of the platform host (R7: no direct OS I/O or Qt inside the
/// crate).
pub trait ScanHost {
    /// Root directory for scan session folders (e.g. `<cache>/scan`).
    fn folder_root(&self) -> String;

    /// Local wall-clock date and time (used for naming exported PDFs).
    fn now(&self) -> DateTime;

    /// Milliseconds since Unix epoch (used for unique chronological scan folder ids).
    fn now_ms(&self) -> i64 {
        civil_to_utc_ms(self.now())
    }

    fn exists(&self, path: &str) -> bool;
    fn is_file(&self, path: &str) -> bool;
    fn mkpath(&self, dir: &str) -> bool;

    /// Immediate child directory names under `dir` (excluding `.` and `..`), sorted by name.
    fn list_dirs(&self, dir: &str) -> Vec<String>;

    /// Immediate child file names under `dir`, sorted by name.
    fn list_files(&self, dir: &str) -> Vec<String>;

    fn read_bytes(&self, path: &str) -> Option<Vec<u8>>;
    fn write_atomic(&self, path: &str, data: &[u8]) -> bool;
    fn copy_file(&self, from: &str, to: &str) -> bool;
    fn remove_file(&self, path: &str) -> bool;
    fn remove_dir_all(&self, dir: &str) -> bool;

    /// Normalized absolute path for directory comparison (`QFileInfo::absoluteFilePath`).
    fn absolute_path(&self, path: &str) -> String {
        brulion_qt::clean_path(path)
    }

    /// Reads the photo at `path` upright (EXIF orientation applied), shrunk to at most `max_side`
    /// on its longer side; `Err(why)` when it cannot be read.
    fn decode_photo(&self, path: &str, max_side: i32) -> Result<Rgb, String>;

    /// Encodes `page` as JPEG of `quality` (grayscale when `is_all_gray(page)`), or `None` on
    /// failure.
    fn encode_jpeg(&self, page: &Rgb, quality: i32) -> Option<Vec<u8>>;

    /// Writes a synthetic sample photo of an A4 sheet at `corners` on a `size` photo to `path`
    /// (stored sideways with an EXIF Rotate90 tag when `sideways` is true).
    fn write_sample_photo(&self, path: &str, size: Size, corners: &Quad, sideways: bool) -> bool;
}

/// Converts a civil `DateTime` to Unix epoch milliseconds (treating it as UTC, matching fixed
/// test clocks without requiring a TZ database).
pub fn civil_to_utc_ms(dt: DateTime) -> i64 {
    let days = brulion_dates::days_to(date(1970, 1, 1), dt.date());
    let secs = days * 86_400
        + i64::from(dt.hour()) * 3_600
        + i64::from(dt.minute()) * 60
        + i64::from(dt.second());
    secs * 1_000 + i64::from(dt.subsec_nanosecond() / 1_000_000)
}

// ---- synthetic JPEG codec for FakeScanHost ------------------------------------------------------
// Emits a real JPEG SOI + APP0 (JFIF) + SOF0 frame header so `brulion_docscan::jpeg_info` and
// `brulion_docscan::scan_pdf` read exact width, height, and component count (1 gray / 3 RGB),
// followed by a compact test-only pixel payload (with optional EXIF-style orientation flag and
// quality-dependent bit packing) terminated by EOI (0xFF 0xD9).

const FAKE_MAGIC: &[u8; 4] = b"BFJK";
const ORIENT_NONE: u8 = 1;
const ORIENT_ROTATE_90: u8 = 6;

/// Encodes `page` into a valid JPEG header + synthetic pixel payload for tests.
pub fn fake_encode_jpeg(page: &Rgb, quality: i32, sideways: bool) -> Option<Vec<u8>> {
    if page.is_null() {
        return None;
    }
    let stored = if sideways {
        rotate_ccw_90(page)
    } else {
        page.clone()
    };
    let w = u16::try_from(stored.width).ok()?;
    let h = u16::try_from(stored.height).ok()?;
    let gray = is_all_gray(&stored);
    let components: u8 = if gray { 1 } else { 3 };
    let q = quality.clamp(1, 100);
    // Low quality uses 4-bit packing (half the payload size) so quality-vs-size tests hold even
    // on incompressible noise; quality >= 60 keeps full 8-bit fidelity.
    let bits: u8 = if q < 60 { 4 } else { 8 };

    let mut out = Vec::new();
    // SOI
    out.extend_from_slice(&[0xff, 0xd8]);
    // APP0 JFIF
    out.extend_from_slice(b"\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00");
    // SOF0
    let sof_len = 8u16 + 3 * u16::from(components);
    out.extend_from_slice(&[0xff, 0xc0]);
    out.extend_from_slice(&sof_len.to_be_bytes());
    out.push(8); // sample precision
    out.extend_from_slice(&h.to_be_bytes());
    out.extend_from_slice(&w.to_be_bytes());
    out.push(components);
    for c in 1..=components {
        out.extend_from_slice(&[c, 0x11, 0x00]);
    }
    // Synthetic payload header
    out.extend_from_slice(FAKE_MAGIC);
    out.push(if sideways {
        ORIENT_ROTATE_90
    } else {
        ORIENT_NONE
    });
    out.push(bits);

    if bits == 8 {
        if gray {
            out.reserve(stored.pixels.len());
            for &p in &stored.pixels {
                out.push(red(p) as u8);
            }
        } else {
            out.reserve(stored.pixels.len() * 3);
            for &p in &stored.pixels {
                out.push(red(p) as u8);
                out.push(green(p) as u8);
                out.push(blue(p) as u8);
            }
        }
    } else {
        // 4 bits per channel, two nibbles per byte.
        let mut nibbles = Vec::with_capacity(stored.pixels.len() * usize::from(components));
        for &p in &stored.pixels {
            nibbles.push((red(p) as u8) >> 4);
            if !gray {
                nibbles.push((green(p) as u8) >> 4);
                nibbles.push((blue(p) as u8) >> 4);
            }
        }
        out.reserve(nibbles.len().div_ceil(2));
        for pair in nibbles.chunks(2) {
            let hi = pair[0];
            let lo = pair.get(1).copied().unwrap_or(0);
            out.push((hi << 4) | lo);
        }
    }
    // EOI
    out.extend_from_slice(&[0xff, 0xd9]);
    Some(out)
}

/// Decodes a synthetic JPEG produced by [`fake_encode_jpeg`]. Returns `(raster, was_rotated)` where
/// `was_rotated` is true if the file carried a Rotate90 orientation tag.
pub fn fake_decode_jpeg(data: &[u8], auto_transform: bool) -> Result<(Rgb, bool), String> {
    let info = brulion_docscan::jpeg_info(data)
        .ok_or_else(|| "Unsupported or corrupted image format".to_owned())?;
    let magic_pos = data
        .windows(FAKE_MAGIC.len())
        .position(|w| w == FAKE_MAGIC)
        .ok_or_else(|| "Missing pixel payload".to_owned())?;
    let header_end = magic_pos + FAKE_MAGIC.len() + 2;
    if data.len() < header_end + 2 {
        return Err("Truncated image data".to_owned());
    }
    let orient = data[magic_pos + 4];
    let bits = data[magic_pos + 5];
    let payload = &data[header_end..data.len() - 2];
    let pixel_count = (info.width as usize) * (info.height as usize);
    let gray = info.components == 1;
    let channels = if gray { 1 } else { 3 };

    let mut pixels = Vec::with_capacity(pixel_count);
    if bits == 8 {
        if payload.len() != pixel_count * channels {
            return Err("Unexpected image payload length".to_owned());
        }
        if gray {
            for &v in payload {
                let c = i32::from(v);
                pixels.push(rgb(c, c, c));
            }
        } else {
            for ch in payload.as_chunks::<3>().0 {
                pixels.push(rgb(i32::from(ch[0]), i32::from(ch[1]), i32::from(ch[2])));
            }
        }
    } else if bits == 4 {
        let total_nibbles = pixel_count * channels;
        if payload.len() != total_nibbles.div_ceil(2) {
            return Err("Unexpected packed image payload length".to_owned());
        }
        let nibble = |idx: usize| -> i32 {
            let byte = payload[idx / 2];
            let n = if idx.is_multiple_of(2) {
                byte >> 4
            } else {
                byte & 0x0f
            };
            i32::from((n << 4) | n)
        };
        for i in 0..pixel_count {
            if gray {
                let v = nibble(i);
                pixels.push(rgb(v, v, v));
            } else {
                pixels.push(rgb(nibble(i * 3), nibble(i * 3 + 1), nibble(i * 3 + 2)));
            }
        }
    } else {
        return Err("Unsupported bit depth".to_owned());
    }

    let raw = Rgb {
        width: info.width,
        height: info.height,
        pixels,
    };
    let rotated = orient == ORIENT_ROTATE_90;
    let out = if auto_transform && rotated {
        rotate_cw_90(&raw)
    } else {
        raw
    };
    Ok((out, rotated))
}

/// In-memory [`ScanHost`] for tests: virtual filesystem, controllable clock, fault injection, and
/// synthetic JPEG codec.
#[derive(Debug)]
pub struct FakeScanHost {
    default_root: String,
    root_override: RefCell<String>,
    now: Cell<DateTime>,
    files: RefCell<BTreeMap<String, Vec<u8>>>,
    dirs: RefCell<BTreeSet<String>>,
    fail_writes: Cell<bool>,
    fail_mkpath: Cell<bool>,
}

impl Default for FakeScanHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeScanHost {
    pub fn new() -> Self {
        let mut dirs = BTreeSet::new();
        dirs.insert("/".to_owned());
        dirs.insert("/cache".to_owned());
        dirs.insert("/cache/scan".to_owned());
        Self {
            default_root: "/cache/scan".to_owned(),
            root_override: RefCell::new(String::new()),
            now: Cell::new(date(2026, 11, 28).at(10, 15, 0, 0)),
            files: RefCell::new(BTreeMap::new()),
            dirs: RefCell::new(dirs),
            fail_writes: Cell::new(false),
            fail_mkpath: Cell::new(false),
        }
    }

    pub fn set_folder_root(&self, root: &str) {
        *self.root_override.borrow_mut() = if root.is_empty() {
            String::new()
        } else {
            brulion_qt::clean_path(root)
        };
    }

    pub fn set_now(&self, dt: DateTime) {
        self.now.set(dt);
    }

    pub fn set_fail_writes(&self, fail: bool) {
        self.fail_writes.set(fail);
    }

    pub fn set_fail_mkpath(&self, fail: bool) {
        self.fail_mkpath.set(fail);
    }

    /// Writes a file directly (creating parent directories), bypassing fault flags.
    pub fn seed_file(&self, path: &str, data: &[u8]) {
        let clean = brulion_qt::clean_path(path);
        if let Some(parent) = parent_of(&clean) {
            self.ensure_parents(parent);
        }
        self.files.borrow_mut().insert(clean, data.to_vec());
    }

    /// Writes a synthetic image directly to `path` (e.g. a plain PNG/JPEG for tests).
    pub fn seed_image(&self, path: &str, image: &Rgb) {
        let bytes = fake_encode_jpeg(image, 90, false).expect("valid raster");
        self.seed_file(path, &bytes);
    }

    /// Reads raw (untransformed) image dimensions and rotation flag for EXIF tests.
    pub fn inspect_raw_photo(&self, path: &str) -> Result<(Size, bool), String> {
        let bytes = self
            .read_bytes(path)
            .ok_or_else(|| "File not found".to_owned())?;
        let (raw, rotated) = fake_decode_jpeg(&bytes, false)?;
        Ok((Size::new(raw.width, raw.height), rotated))
    }

    fn ensure_parents(&self, dir: &str) {
        let clean = brulion_qt::clean_path(dir);
        let mut dirs = self.dirs.borrow_mut();
        let mut cur = String::new();
        for part in clean.split('/') {
            if part.is_empty() {
                if cur.is_empty() {
                    cur.push('/');
                    dirs.insert(cur.clone());
                }
                continue;
            }
            if !cur.is_empty() && cur != "/" {
                cur.push('/');
            }
            cur.push_str(part);
            dirs.insert(cur.clone());
        }
    }
}

fn parent_of(clean_path: &str) -> Option<&str> {
    let slash = clean_path.rfind('/')?;
    if slash == 0 {
        Some("/")
    } else {
        Some(&clean_path[..slash])
    }
}

impl ScanHost for FakeScanHost {
    fn folder_root(&self) -> String {
        let ov = self.root_override.borrow();
        if ov.is_empty() {
            self.default_root.clone()
        } else {
            ov.clone()
        }
    }

    fn now(&self) -> DateTime {
        self.now.get()
    }

    fn exists(&self, path: &str) -> bool {
        let clean = brulion_qt::clean_path(path);
        self.files.borrow().contains_key(&clean) || self.dirs.borrow().contains(&clean)
    }

    fn is_file(&self, path: &str) -> bool {
        let clean = brulion_qt::clean_path(path);
        self.files.borrow().contains_key(&clean)
    }

    fn mkpath(&self, dir: &str) -> bool {
        if self.fail_mkpath.get() || dir.is_empty() {
            return false;
        }
        self.ensure_parents(dir);
        true
    }

    fn list_dirs(&self, dir: &str) -> Vec<String> {
        let clean = brulion_qt::clean_path(dir);
        let prefix = if clean == "/" {
            "/".to_owned()
        } else {
            format!("{clean}/")
        };
        let mut out = BTreeSet::new();
        for d in self.dirs.borrow().iter() {
            if let Some(rest) = d.strip_prefix(&prefix)
                && !rest.is_empty()
                && !rest.contains('/')
            {
                out.insert(rest.to_owned());
            }
        }
        out.into_iter().collect()
    }

    fn list_files(&self, dir: &str) -> Vec<String> {
        let clean = brulion_qt::clean_path(dir);
        let prefix = if clean == "/" {
            "/".to_owned()
        } else {
            format!("{clean}/")
        };
        let mut out = BTreeSet::new();
        for f in self.files.borrow().keys() {
            if let Some(rest) = f.strip_prefix(&prefix)
                && !rest.is_empty()
                && !rest.contains('/')
            {
                out.insert(rest.to_owned());
            }
        }
        out.into_iter().collect()
    }

    fn read_bytes(&self, path: &str) -> Option<Vec<u8>> {
        let clean = brulion_qt::clean_path(path);
        self.files.borrow().get(&clean).cloned()
    }

    fn write_atomic(&self, path: &str, data: &[u8]) -> bool {
        if self.fail_writes.get() {
            return false;
        }
        let clean = brulion_qt::clean_path(path);
        let Some(parent) = parent_of(&clean) else {
            return false;
        };
        if !self.dirs.borrow().contains(parent) {
            return false;
        }
        self.files.borrow_mut().insert(clean, data.to_vec());
        true
    }

    fn copy_file(&self, from: &str, to: &str) -> bool {
        let src = brulion_qt::clean_path(from);
        let dst = brulion_qt::clean_path(to);
        if self.files.borrow().contains_key(&dst) {
            return false;
        }
        let Some(bytes) = self.files.borrow().get(&src).cloned() else {
            return false;
        };
        let Some(parent) = parent_of(&dst) else {
            return false;
        };
        if !self.dirs.borrow().contains(parent) {
            return false;
        }
        self.files.borrow_mut().insert(dst, bytes);
        true
    }

    fn remove_file(&self, path: &str) -> bool {
        let clean = brulion_qt::clean_path(path);
        self.files.borrow_mut().remove(&clean).is_some()
    }

    fn remove_dir_all(&self, dir: &str) -> bool {
        let clean = brulion_qt::clean_path(dir);
        let prefix = format!("{clean}/");
        self.files
            .borrow_mut()
            .retain(|k, _| k.as_str() != clean && !k.starts_with(&prefix));
        self.dirs
            .borrow_mut()
            .retain(|k| k.as_str() != clean && !k.starts_with(&prefix));
        true
    }

    fn decode_photo(&self, path: &str, max_side: i32) -> Result<Rgb, String> {
        let bytes = self
            .read_bytes(path)
            .ok_or_else(|| "File does not exist".to_owned())?;
        let (upright, _) = fake_decode_jpeg(&bytes, true)?;
        Ok(shrink_rgb(&upright, max_side))
    }

    fn encode_jpeg(&self, page: &Rgb, quality: i32) -> Option<Vec<u8>> {
        fake_encode_jpeg(page, quality, false)
    }

    fn write_sample_photo(&self, path: &str, size: Size, corners: &Quad, sideways: bool) -> bool {
        let Some(photo) = render_sample_photo(size, corners) else {
            return false;
        };
        let Some(bytes) = fake_encode_jpeg(&photo, 90, sideways) else {
            return false;
        };
        let clean = brulion_qt::clean_path(path);
        if let Some(parent) = parent_of(&clean) {
            self.ensure_parents(parent);
        }
        self.write_atomic(&clean, &bytes)
    }
}
