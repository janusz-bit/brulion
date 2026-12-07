//! `ScanSession` (`src/app/scan/scansession.h`): manages a multi-page document scan session stored
//! in a cache folder (`<folder_root>/<id>`), so a scan survives process restarts (e.g. Android
//! killing the app while the camera app is active).

use std::rc::Rc;

use brulion_docscan::{
    Look, Point, Quad, Rgb, Size, SizeF, apply_look, area, detect_document, full_quad, is_convex,
    look_named, scan_pdf, straighten, to_gray,
};
use brulion_tr::tr;

use crate::host::ScanHost;
use crate::image::{MAX_PHOTO_SIDE, PAGE_QUALITY, local_file_url, local_path};

/// Upright dimensions of the synthetic sample photo (`scansession.cpp`'s `SampleSize`).
pub const SAMPLE_SIZE: Size = Size::new(1200, 900);

/// Sheet corners on the synthetic sample photo (`scansession.cpp`'s `SampleCorners`).
pub const SAMPLE_CORNERS: Quad = [
    Point::new(380.0, 110.0),
    Point::new(820.0, 140.0),
    Point::new(860.0, 800.0),
    Point::new(330.0, 770.0),
];

/// Signals emitted by [`ScanSession`], drained in order via [`ScanSession::take_events`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScanEvent {
    IdChanged,
    PhotoChanged,
    CornersChanged,
    LookChanged,
    PagesChanged,
    ErrorChanged,
}

/// The folder path of scan `id` under `root`, or `""` for an invalid id (empty, containing path
/// separators, or starting with `.`).
pub fn folder_of(root: &str, id: &str) -> String {
    if id.is_empty() || id.contains('/') || id.contains('\\') || id.starts_with('.') {
        return String::new();
    }
    format!("{root}/{id}")
}

/// The note path scan `id` belongs to (`page.txt`), or `""` when no such scan exists.
pub fn page_of(host: &dyn ScanHost, id: &str) -> String {
    let folder = folder_of(&host.folder_root(), id);
    if folder.is_empty() {
        return String::new();
    }
    let Some(bytes) = host.read_bytes(&format!("{folder}/page.txt")) else {
        return String::new();
    };
    brulion_qt::from_utf8(&bytes)
}

/// The scans for `page` whose folder has a waiting `photo.*` file ready to crop, newest first.
pub fn waiting_for(host: &dyn ScanHost, page: &str) -> Vec<String> {
    let root = host.folder_root();
    let mut folders = host.list_dirs(&root);
    folders.sort();
    let mut ids = Vec::new();
    for id in folders {
        let dir = folder_of(&root, &id);
        if page_of(host, &id) == page && !photo_in(host, &dir).is_empty() {
            ids.insert(0, id); // newest first: the ids are timestamps
        }
    }
    ids
}

fn photo_in(host: &dyn ScanHost, folder: &str) -> String {
    let mut photos: Vec<String> = host
        .list_files(folder)
        .into_iter()
        .filter(|name| name.starts_with("photo."))
        .collect();
    photos.sort();
    match photos.first() {
        Some(first) => format!("{folder}/{first}"),
        None => String::new(),
    }
}

fn fraction_of(c: Point, size: Size) -> Point {
    if size.is_empty() {
        Point::default()
    } else {
        Point::new(c.x / f64::from(size.width), c.y / f64::from(size.height))
    }
}

fn parent_dir(path: &str) -> &str {
    let clean = path.trim_end_matches('/');
    match clean.rfind('/') {
        Some(0) => "/",
        Some(pos) => &clean[..pos],
        None => "",
    }
}

fn file_suffix_lower(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() => {
            brulion_util::unicode::to_lower(&name[dot + 1..])
        }
        _ => String::new(),
    }
}

fn base_name(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.find('.') {
        Some(dot) => &name[..dot],
        None => name,
    }
}

fn is_page_file(name: &str) -> bool {
    name.starts_with("page-") && name.ends_with(".jpg") && name.len() >= 9
}

/// Controller for a multi-page document scan session (`brulion::scan::ScanSession`).
pub struct ScanSession {
    host: Rc<dyn ScanHost>,
    id: String,
    page: String,
    photo_file: String,
    photo: Rgb,
    corners: Quad,
    found_corners: Quad,
    found: bool,
    corners_revision: i32,
    look: String,
    pages: Vec<String>,
    pages_revision: i32,
    error: String,
    events: Vec<ScanEvent>,
}

impl std::fmt::Debug for ScanSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScanSession")
            .field("id", &self.id)
            .field("page", &self.page)
            .field("photo_file", &self.photo_file)
            .field("photo_size", &self.photo_size())
            .field("found", &self.found)
            .field("corners_revision", &self.corners_revision)
            .field("look", &self.look)
            .field("page_count", &self.pages.len())
            .field("pages_revision", &self.pages_revision)
            .field("error", &self.error)
            .finish()
    }
}

impl ScanSession {
    /// Creates an idle scan session backed by `host`.
    pub fn new(host: Rc<dyn ScanHost>) -> Self {
        Self {
            host,
            id: String::new(),
            page: String::new(),
            photo_file: String::new(),
            photo: Rgb::default(),
            corners: [Point::default(); 4],
            found_corners: [Point::default(); 4],
            found: false,
            corners_revision: 0,
            look: "document".to_owned(),
            pages: Vec::new(),
            pages_revision: 0,
            error: String::new(),
            events: Vec::new(),
        }
    }

    /// Drains all events emitted since the last call, in order.
    pub fn take_events(&mut self) -> Vec<ScanEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn page(&self) -> &str {
        &self.page
    }

    /// `file://` URL of the photo currently being cropped (`""` when none).
    pub fn photo(&self) -> String {
        local_file_url(&self.photo_file)
    }

    /// Raw file path of the photo currently being cropped (`""` when none).
    pub fn photo_file(&self) -> &str {
        &self.photo_file
    }

    /// Upright pixel size of the photo being cropped (`0 × 0` when none).
    pub fn photo_size(&self) -> Size {
        if self.photo.is_null() {
            Size::default()
        } else {
            Size::new(self.photo.width, self.photo.height)
        }
    }

    /// Whether document corners were automatically detected on the current photo.
    pub fn found(&self) -> bool {
        self.found
    }

    pub fn corners_revision(&self) -> i32 {
        self.corners_revision
    }

    /// True when a photo is loaded and the four corners form a convex quadrilateral covering at
    /// least 1% of the photo's area.
    pub fn corners_valid(&self) -> bool {
        if self.photo.is_null() || !is_convex(&self.corners) {
            return false;
        }
        area(&self.corners) >= 0.01 * f64::from(self.photo.width) * f64::from(self.photo.height)
    }

    pub fn look(&self) -> &str {
        &self.look
    }

    pub fn set_look(&mut self, look: &str) {
        if look == self.look || look_named(look).is_none() {
            return;
        }
        self.look = look.to_owned();
        self.events.push(ScanEvent::LookChanged);
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn pages_revision(&self) -> i32 {
        self.pages_revision
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    /// Starts a new scan for `page` (any previous scan stays in its folder until `discard()`).
    pub fn start(&mut self, page: &str) -> bool {
        self.clear_photo();
        self.id.clear();
        self.read_pages();
        let root = self.host.folder_root();
        let mut id_num = self.host.now_ms();
        let mut id = id_num.to_string();
        while self.host.exists(&folder_of(&root, &id)) {
            id_num += 1;
            id = id_num.to_string();
        }
        let dir = folder_of(&root, &id);
        if !self.host.mkpath(&dir)
            || !self
                .host
                .write_atomic(&format!("{dir}/page.txt"), page.as_bytes())
        {
            self.set_error(&tr!(
                "brulion::scan::ScanSession",
                "The scan could not be started: the app's cache cannot be written."
            ));
            return false;
        }
        self.id = id;
        self.page = page.to_owned();
        self.set_error("");
        self.events.push(ScanEvent::IdChanged);
        true
    }

    /// Resumes an existing scan `id`: reloads its pages and opens any waiting `photo.*`.
    pub fn resume(&mut self, id: &str) -> bool {
        let folder = folder_of(&self.host.folder_root(), id);
        if folder.is_empty() || !self.host.is_file(&format!("{folder}/page.txt")) {
            return false;
        }
        self.clear_photo();
        self.id = id.to_owned();
        self.page = page_of(&*self.host, id);
        self.read_pages();
        self.events.push(ScanEvent::IdChanged);
        let waiting = photo_in(&*self.host, &folder);
        waiting.is_empty() || self.open_photo(&waiting)
    }

    /// Opens `file` (a path, `file://` URL, or Android `content://` URL) as the photo to crop:
    /// copies it into the scan's folder unless it is already there, decodes it upright, and
    /// detects document corners.
    pub fn open_photo(&mut self, file: &str) -> bool {
        let source = local_path(file);
        if self.id.is_empty() || source.is_empty() {
            return false;
        }
        let folder = self.folder();
        let abs_source = self.host.absolute_path(&source);
        let abs_folder = self.host.absolute_path(&folder);
        let kept = if parent_dir(&abs_source) != abs_folder {
            let old = photo_in(&*self.host, &folder);
            if !old.is_empty() {
                self.host.remove_file(&old);
            }
            let suffix = file_suffix_lower(&source);
            let ext = if suffix.is_empty() { "jpg" } else { &suffix };
            let dest = format!("{folder}/photo.{ext}");
            if !self.host.copy_file(&source, &dest) {
                self.set_error(&tr!(
                    "brulion::scan::ScanSession",
                    "The picture could not be read."
                ));
                return false;
            }
            dest
        } else {
            source
        };

        let image = match self.host.decode_photo(&kept, MAX_PHOTO_SIDE) {
            Ok(img) if !img.is_null() => img,
            Ok(_) => {
                self.host.remove_file(&kept);
                self.set_error(&tr!(
                    "brulion::scan::ScanSession",
                    "The picture could not be read: %1",
                    "empty image"
                ));
                return false;
            }
            Err(why) => {
                self.host.remove_file(&kept);
                self.set_error(&tr!(
                    "brulion::scan::ScanSession",
                    "The picture could not be read: %1",
                    why
                ));
                return false;
            }
        };

        let size = Size::new(image.width, image.height);
        let found = detect_document(&to_gray(&image));
        self.photo_file = kept;
        self.photo = image;
        self.found = found.is_some();
        self.found_corners = found.unwrap_or_else(|| full_quad(SizeF::from(size), 0.0));
        self.set_error("");
        self.events.push(ScanEvent::PhotoChanged);
        self.set_corners(self.found_corners);
        true
    }

    /// Corner `i` (`0` TL, `1` TR, `2` BR, `3` BL) as fractions of the upright photo (`0.0..=1.0`).
    pub fn corner(&self, i: i32) -> Point {
        if !(0..=3).contains(&i) {
            return Point::default();
        }
        fraction_of(self.corners[i as usize], self.photo_size())
    }

    /// Moves corner `i` to `(x, y)` (fractions clamped to `0.0..=1.0`).
    pub fn set_corner(&mut self, i: i32, x: f64, y: f64) {
        if !(0..=3).contains(&i) || self.photo.is_null() {
            return;
        }
        let mut corners = self.corners;
        corners[i as usize] = Point::new(
            x.clamp(0.0, 1.0) * f64::from(self.photo.width),
            y.clamp(0.0, 1.0) * f64::from(self.photo.height),
        );
        self.set_corners(corners);
    }

    /// Resets corners to the detected quad (or full photo if no sheet was found).
    pub fn reset_corners(&mut self) {
        if !self.photo.is_null() {
            self.set_corners(self.found_corners);
        }
    }

    /// Sets corners to the edges of the entire photo.
    pub fn whole_photo(&mut self) {
        if !self.photo.is_null() {
            self.set_corners(full_quad(SizeF::from(self.photo_size()), 0.0));
        }
    }

    /// Straightens the current photo within its corners, applies the chosen look, saves it as the
    /// next `page-NNN.jpg` in the session folder, and removes the raw photo.
    pub fn accept_page(&mut self) -> bool {
        if !self.corners_valid() {
            let msg = if self.photo.is_null() {
                tr!("brulion::scan::ScanSession", "There is no photo to scan.")
            } else {
                tr!(
                    "brulion::scan::ScanSession",
                    "The corners do not make a page."
                )
            };
            self.set_error(&msg);
            return false;
        }
        let max_side = self.photo.width.max(self.photo.height);
        let page = straighten(&self.photo, &self.corners, max_side);
        let look = look_named(&self.look).unwrap_or(Look::Document);
        let styled = apply_look(&page, look);
        let jpeg = self.host.encode_jpeg(&styled, PAGE_QUALITY);

        let mut next: i32 = 1;
        for file in &self.pages {
            let bn = base_name(file);
            if let Some(num_str) = bn.get(5..) {
                let n = brulion_qt::string_to_i32(num_str).unwrap_or(0);
                next = next.max(n + 1);
            }
        }
        let file = format!("{}/page-{next:03}.jpg", self.folder());
        let saved = jpeg
            .as_deref()
            .is_some_and(|bytes| !bytes.is_empty() && self.host.write_atomic(&file, bytes));
        if !saved {
            self.set_error(&tr!(
                "brulion::scan::ScanSession",
                "The page could not be saved: the app's cache cannot be written."
            ));
            return false;
        }
        self.host.remove_file(&self.photo_file);
        self.clear_photo();
        self.read_pages();
        self.set_error("");
        true
    }

    /// Discards the current photo without creating a page (for retakes).
    pub fn drop_photo(&mut self) {
        if !self.photo_file.is_empty() {
            self.host.remove_file(&self.photo_file);
        }
        self.clear_photo();
    }

    /// `file://` URL for page `i`, or `""` if out of range.
    pub fn page_url(&self, i: usize) -> String {
        self.pages
            .get(i)
            .map_or_else(String::new, |path| local_file_url(path))
    }

    /// Raw file path for page `i`, if in range.
    pub fn page_file(&self, i: usize) -> Option<&str> {
        self.pages.get(i).map(String::as_str)
    }

    /// Removes page `i` from the session folder and refreshes the page list.
    pub fn remove_page(&mut self, i: usize) {
        if let Some(path) = self.pages.get(i).cloned() {
            self.host.remove_file(&path);
            self.read_pages();
        }
    }

    /// Combines all accepted pages into a single PDF named
    /// `"<name_prefix> yyyy-MM-dd HH.mm.pdf"` in the session folder. Returns its path, or `""` on
    /// error.
    pub fn write_pdf(&mut self, name_prefix: &str) -> String {
        let mut page_bytes: Vec<Vec<u8>> = Vec::with_capacity(self.pages.len());
        for file in &self.pages {
            if let Some(data) = self.host.read_bytes(file) {
                page_bytes.push(data);
            }
        }
        let pdf = scan_pdf(&page_bytes);
        if pdf.is_empty() {
            let msg = if self.pages.is_empty() {
                tr!("brulion::scan::ScanSession", "There are no pages to save.")
            } else {
                tr!("brulion::scan::ScanSession", "The pages could not be read.")
            };
            self.set_error(&msg);
            return String::new();
        }
        let now = self.host.now();
        let name = format!(
            "{name_prefix} {:04}-{:02}-{:02} {:02}.{:02}.pdf",
            now.year(),
            now.month(),
            now.day(),
            now.hour(),
            now.minute(),
        );
        let path = format!("{}/{name}", self.folder());
        if !self.host.write_atomic(&path, &pdf) {
            self.set_error(&tr!(
                "brulion::scan::ScanSession",
                "The PDF could not be written: the app's cache cannot be written."
            ));
            return String::new();
        }
        self.set_error("");
        path
    }

    /// Removes the session's folder recursively and resets the session to empty.
    pub fn discard(&mut self) {
        if !self.id.is_empty() {
            let folder = self.folder();
            self.host.remove_dir_all(&folder);
        }
        self.clear_photo();
        let had = !self.id.is_empty() || !self.pages.is_empty();
        self.id.clear();
        self.page.clear();
        if had {
            self.pages.clear();
            self.pages_revision += 1;
            self.events.push(ScanEvent::PagesChanged);
            self.events.push(ScanEvent::IdChanged);
        }
    }

    /// Writes the self-test sample photo (1200 × 900, stored sideways with Rotate90 orientation)
    /// to `file`.
    pub fn write_sample(&self, file: &str) -> bool {
        self.host
            .write_sample_photo(&local_path(file), SAMPLE_SIZE, &SAMPLE_CORNERS, true)
    }

    /// Corner `i` of the sample sheet as fractions of the upright photo.
    pub fn sample_corner(&self, i: i32) -> Point {
        if !(0..=3).contains(&i) {
            return Point::default();
        }
        fraction_of(SAMPLE_CORNERS[i as usize], SAMPLE_SIZE)
    }

    /// True when a photo is loaded and corner `i` is within `tolerance` on both axes of `(x, y)`.
    pub fn corner_near(&self, i: i32, x: f64, y: f64, tolerance: f64) -> bool {
        let c = self.corner(i);
        !self.photo.is_null()
            && (0..4).contains(&i)
            && (c.x - x).abs() <= tolerance
            && (c.y - y).abs() <= tolerance
    }

    /// True when all four corners are within `tolerance` of [`SAMPLE_CORNERS`].
    pub fn corners_near_sample(&self, tolerance: f64) -> bool {
        (0..4).all(|i| {
            let s = self.sample_corner(i);
            self.corner_near(i, s.x, s.y, tolerance)
        })
    }

    fn folder(&self) -> String {
        folder_of(&self.host.folder_root(), &self.id)
    }

    fn set_corners(&mut self, corners: Quad) {
        self.corners = corners;
        self.corners_revision += 1;
        self.events.push(ScanEvent::CornersChanged);
    }

    fn clear_photo(&mut self) {
        let had = !self.photo_file.is_empty();
        self.photo_file.clear();
        self.photo = Rgb::default();
        self.found = false;
        self.corners = [Point::default(); 4];
        self.found_corners = [Point::default(); 4];
        if had {
            self.events.push(ScanEvent::PhotoChanged);
            self.corners_revision += 1;
            self.events.push(ScanEvent::CornersChanged);
        }
    }

    fn read_pages(&mut self) {
        self.pages.clear();
        if !self.id.is_empty() {
            let folder = self.folder();
            let mut names: Vec<String> = self
                .host
                .list_files(&folder)
                .into_iter()
                .filter(|name| is_page_file(name))
                .collect();
            names.sort();
            for name in names {
                self.pages.push(format!("{folder}/{name}"));
            }
        }
        self.pages_revision += 1;
        self.events.push(ScanEvent::PagesChanged);
    }

    fn set_error(&mut self, error: &str) {
        if error == self.error {
            return;
        }
        self.error = error.to_owned();
        self.events.push(ScanEvent::ErrorChanged);
    }
}
