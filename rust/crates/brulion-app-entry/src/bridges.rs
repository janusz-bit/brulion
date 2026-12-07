//! Platform service bridges from `src/app/entry/appentry.cpp`:
//!
//! * [`PlatformClipboardBridge`] — wraps a plain-text [`SystemClipboard`] while preserving rich
//!   HTML MIME data set by the app until the system clipboard text changes, keeping Clipboard and
//!   primary Selection independent.
//! * [`PlatformUrlBridge`] — encodes URLs (`QUrl::FullyEncoded` via `brulion-qurl`) and local
//!   file paths before forwarding them to a [`UrlOpener`].
//! * [`PlatformPictureCodecBridge`] — delegates image decoding and format capability queries to an
//!   [`ImagePlatform`], parses SVG dimensions ([`parse_svg_size`]), and encodes PNG bytes via
//!   [`brulion_util::pixels::encoded_png`].

use std::cell::RefCell;
use std::rc::Rc;

use brulion_qt::from_utf8;
use brulion_qurl::{ParsingMode, Url};
use brulion_util::pixels::{Pixels, encoded_png};

/// Maximum SVG byte length inspected by [`parse_svg_size`] (`SvgDocument::kMaxSvgBytes`: 4 MiB).
pub const MAX_SVG_BYTES: usize = 4 * 1024 * 1024;

// ---- Clipboard bridge -------------------------------------------------------------------------

/// Which system clipboard buffer is accessed (`platform::Clipboard::Mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ClipboardMode {
    #[default]
    Clipboard,
    Selection,
}

impl ClipboardMode {
    const fn slot(self) -> usize {
        match self {
            ClipboardMode::Clipboard => 0,
            ClipboardMode::Selection => 1,
        }
    }
}

/// Rich clipboard payload held by the app (`QMimeData` subset: plain text + optional HTML).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClipboardData {
    pub text: String,
    pub html: Option<String>,
}

impl ClipboardData {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            html: None,
        }
    }

    pub fn with_html(text: impl Into<String>, html: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            html: Some(html.into()),
        }
    }
}

/// Narrow plain-text system clipboard trait (`atrament::Platform` clipboard methods).
pub trait SystemClipboard: std::fmt::Debug {
    fn read_clipboard(&self) -> Option<String>;
    fn write_clipboard(&self, text: &str);
    fn read_primary_selection(&self) -> Option<String>;
    fn write_primary_selection(&self, text: &str);
}

/// App clipboard bridge (`appentry.cpp:PlatformClipboard`): returns the app's own rich
/// [`ClipboardData`] (keeping HTML) while the system clipboard still holds the same plain text;
/// otherwise reads and caches plain text from the system clipboard.
#[derive(Debug)]
pub struct PlatformClipboardBridge {
    platform: Rc<dyn SystemClipboard>,
    own: RefCell<[Option<ClipboardData>; 2]>,
    read_cache: RefCell<[Option<ClipboardData>; 2]>,
}

impl PlatformClipboardBridge {
    pub fn new(platform: Rc<dyn SystemClipboard>) -> Self {
        Self {
            platform,
            own: RefCell::new([None, None]),
            read_cache: RefCell::new([None, None]),
        }
    }

    pub fn set_mime_data(&self, data: Option<ClipboardData>, mode: ClipboardMode) {
        let slot = mode.slot();
        let text = data.as_ref().map_or("", |d| d.text.as_str()).to_owned();
        self.own.borrow_mut()[slot] = data;
        match mode {
            ClipboardMode::Clipboard => self.platform.write_clipboard(&text),
            ClipboardMode::Selection => self.platform.write_primary_selection(&text),
        }
    }

    pub fn set_text(&self, text: impl Into<String>, mode: ClipboardMode) {
        self.set_mime_data(Some(ClipboardData::plain(text)), mode);
    }

    pub fn mime_data(&self, mode: ClipboardMode) -> Option<ClipboardData> {
        let slot = mode.slot();
        let sys_text = match mode {
            ClipboardMode::Clipboard => self.platform.read_clipboard(),
            ClipboardMode::Selection => self.platform.read_primary_selection(),
        };
        let own_guard = self.own.borrow();
        let Some(now) = sys_text else {
            return own_guard[slot]
                .as_ref()
                .filter(|d| d.text.is_empty())
                .cloned();
        };
        if let Some(own) = &own_guard[slot]
            && own.text == now
        {
            return Some(own.clone());
        }
        drop(own_guard);
        let plain = ClipboardData::plain(now);
        self.read_cache.borrow_mut()[slot] = Some(plain.clone());
        Some(plain)
    }

    pub fn text(&self, mode: ClipboardMode) -> String {
        self.mime_data(mode).map_or_else(String::new, |d| d.text)
    }

    /// Plain-text platform clipboards carry no PNG image (matches `PlatformClipboard` in C++).
    pub fn image_png(&self) -> Vec<u8> {
        Vec::new()
    }
}

// ---- URL opener bridge ------------------------------------------------------------------------

/// Narrow host hook to open an encoded URL in the system browser / file manager.
pub trait UrlOpener: std::fmt::Debug {
    fn open_url(&self, encoded_url: &str) -> bool;
}

/// Encodes an arbitrary URL string using `QUrl::FullyEncoded` semantics via `brulion-qurl`.
pub fn encode_url(raw: &str) -> String {
    Url::parse(raw, ParsingMode::Tolerant).to_encoded()
}

/// Converts a local filesystem path into a fully-encoded `file://` URL (`QUrl::fromLocalFile`).
pub fn encode_local_file_url(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let normalized = path.replace('\\', "/");
    let is_windows_drive = normalized.len() >= 2
        && normalized.as_bytes()[0].is_ascii_alphabetic()
        && normalized.as_bytes()[1] == b':';
    if normalized.starts_with('/') {
        let mut url = Url::new("file://");
        url.set_path_decoded(&normalized);
        url.to_encoded()
    } else if is_windows_drive {
        let mut url = Url::new("file://");
        url.set_path_decoded(&format!("/{normalized}"));
        url.to_encoded()
    } else {
        let mut url = Url::new("file:");
        url.set_path_decoded(&normalized);
        url.to_encoded()
    }
}

/// Bridge forwarding encoded URLs and local file paths to [`UrlOpener`] (`appentry.cpp`
/// `setUrlOpener`).
#[derive(Debug)]
pub struct PlatformUrlBridge {
    opener: Rc<dyn UrlOpener>,
}

impl PlatformUrlBridge {
    pub fn new(opener: Rc<dyn UrlOpener>) -> Self {
        Self { opener }
    }

    pub fn open_url(&self, raw: &str) -> bool {
        let encoded = encode_url(raw);
        if encoded.is_empty() {
            return false;
        }
        self.opener.open_url(&encoded)
    }

    pub fn open_local_file(&self, path: &str) -> bool {
        let encoded = encode_local_file_url(path);
        if encoded.is_empty() {
            return false;
        }
        self.opener.open_url(&encoded)
    }
}

// ---- Picture codec bridge ---------------------------------------------------------------------

/// Narrow host hook for native image decoding (`atrament::Platform::decodeImage` /
/// `decodesImageFormat`).
pub trait ImagePlatform: std::fmt::Debug {
    fn decode_image(&self, bytes: &[u8], max_side: u32) -> Option<Pixels>;
    fn decodes_image_format(&self, format_lower: &str) -> bool;
}

/// Integer dimensions of an SVG document (rounded up via `ceil`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SvgSize {
    pub width: u32,
    pub height: u32,
}

/// Picture codec bridge (`appentry.cpp:PlatformPictureCodec`): decodes images via
/// [`ImagePlatform`], queries capabilities case-insensitively, parses SVG sizes via
/// [`parse_svg_size`], and encodes PNG bytes using [`brulion_util::pixels::encoded_png`] (other
/// formats such as JPEG return empty bytes, matching C++).
#[derive(Debug)]
pub struct PlatformPictureCodecBridge {
    platform: Rc<dyn ImagePlatform>,
}

impl PlatformPictureCodecBridge {
    pub fn new(platform: Rc<dyn ImagePlatform>) -> Self {
        Self { platform }
    }

    pub fn decode(&self, bytes: &[u8], max_side: i32) -> Pixels {
        let clamped = u32::try_from(max_side.max(0)).unwrap_or(0);
        match self.platform.decode_image(bytes, clamped) {
            Some(p) if !p.is_null() => p,
            _ => Pixels::default(),
        }
    }

    pub fn can_decode(&self, format: &str) -> bool {
        self.platform
            .decodes_image_format(&format.to_ascii_lowercase())
    }

    pub fn svg_size(&self, bytes: &[u8], format: &str) -> Option<SvgSize> {
        if !format.eq_ignore_ascii_case("svg") {
            return None;
        }
        parse_svg_size(bytes)
    }

    pub fn encode(&self, pixels: &Pixels, format: &str) -> Vec<u8> {
        if !format.eq_ignore_ascii_case("png") || pixels.is_null() {
            return Vec::new();
        }
        encoded_png(pixels)
    }
}

/// Parses the intrinsic pixel size of an SVG document from its root `<svg>` element's `width` and
/// `height` attributes (falling back to `viewBox`), capped at [`MAX_SVG_BYTES`] and rounded up
/// with `ceil()` as `PlatformPictureCodec::size` does.
pub fn parse_svg_size(bytes: &[u8]) -> Option<SvgSize> {
    if bytes.is_empty() || bytes.len() > MAX_SVG_BYTES {
        return None;
    }
    let text = from_utf8(bytes);
    let tag_body = find_svg_start_tag(&text)?;
    let width = extract_attr(tag_body, "width").and_then(parse_svg_length);
    let height = extract_attr(tag_body, "height").and_then(parse_svg_length);
    if let (Some(w), Some(h)) = (width, height) {
        return make_svg_size(w, h);
    }
    let vb = extract_attr(tag_body, "viewBox")?;
    let nums: Vec<f64> = vb
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<f64>().ok())
        .collect::<Option<Vec<_>>>()?;
    if nums.len() == 4 {
        make_svg_size(nums[2], nums[3])
    } else {
        None
    }
}

fn make_svg_size(w: f64, h: f64) -> Option<SvgSize> {
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return None;
    }
    let width = w.ceil();
    let height = h.ceil();
    if width > f64::from(u32::MAX) || height > f64::from(u32::MAX) {
        return None;
    }
    Some(SvgSize {
        width: width as u32,
        height: height as u32,
    })
}

fn parse_svg_length(raw: &str) -> Option<f64> {
    let s = raw.trim();
    let s = s.strip_suffix("px").unwrap_or(s).trim();
    if s.ends_with('%') {
        return None;
    }
    let v = s.parse::<f64>().ok()?;
    (v.is_finite() && v > 0.0).then_some(v)
}

fn find_svg_start_tag(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let Some(rel) = bytes[i..].iter().position(|&b| b == b'<') else {
            return None;
        };
        let start = i + rel;
        if bytes[start..].starts_with(b"<!--") {
            let end = text[start + 4..].find("-->")?;
            i = start + 4 + end + 3;
            continue;
        }
        if bytes[start..].starts_with(b"<?") {
            let end = text[start + 2..].find("?>")?;
            i = start + 2 + end + 2;
            continue;
        }
        if bytes[start..].starts_with(b"<!") {
            let end = text[start + 2..].find('>')?;
            i = start + 2 + end + 1;
            continue;
        }
        let after = &text[start + 1..];
        let tag_end = find_tag_close(after)?;
        let tag = &after[..tag_end];
        let name_end = tag
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(tag.len());
        let name = &tag[..name_end];
        let local_name = name.rsplit_once(':').map_or(name, |(_, l)| l);
        if local_name.eq_ignore_ascii_case("svg") {
            return Some(&tag[name_end..]);
        }
        return None;
    }
    None
}

fn find_tag_close(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (idx, &b) in s.as_bytes().iter().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(idx),
            None => {}
        }
    }
    None
}

fn extract_attr<'a>(attrs: &'a str, wanted: &str) -> Option<&'a str> {
    let bytes = attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = &attrs[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote != b'"' && quote != b'\'' {
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let val = &attrs[val_start..i];
        i += 1;
        if name == wanted {
            return Some(val);
        }
    }
    None
}
