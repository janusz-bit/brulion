//! In-memory test doubles for `brulion-app-entry`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use brulion_qt::clean_path;
use brulion_util::pixels::Pixels;

use crate::bridges::{ImagePlatform, SystemClipboard, UrlOpener};
use crate::session::EntryHost;
use crate::start::{DesktopEnv, EntryFs};

/// In-memory [`EntryFs`] for font folder resolution and discovery tests.
#[derive(Debug, Default)]
pub struct FakeEntryFs {
    dirs: RefCell<HashSet<String>>,
    files: RefCell<HashMap<String, Vec<String>>>,
}

impl FakeEntryFs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_dir(&self, path: &str) {
        self.dirs.borrow_mut().insert(clean_path(path));
    }

    pub fn add_file(&self, dir: &str, name: &str) {
        let dir = clean_path(dir);
        self.dirs.borrow_mut().insert(dir.clone());
        self.files
            .borrow_mut()
            .entry(dir)
            .or_default()
            .push(name.to_owned());
    }
}

impl EntryFs for FakeEntryFs {
    fn dir_exists(&self, path: &str) -> bool {
        self.dirs.borrow().contains(&clean_path(path))
    }

    fn list_files(&self, dir: &str) -> Vec<String> {
        self.files
            .borrow()
            .get(&clean_path(dir))
            .cloned()
            .unwrap_or_default()
    }
}

/// Fixed [`DesktopEnv`] double.
#[derive(Debug, Clone)]
pub struct FakeDesktopEnv {
    pub app_data_dir: String,
    pub app_config_dir: String,
    pub system_locale: String,
}

impl Default for FakeDesktopEnv {
    fn default() -> Self {
        Self {
            app_data_dir: "/home/user/.local/share/Brulion".to_owned(),
            app_config_dir: "/home/user/.config/Brulion".to_owned(),
            system_locale: "pl-PL".to_owned(),
        }
    }
}

impl DesktopEnv for FakeDesktopEnv {
    fn app_data_dir(&self) -> String {
        self.app_data_dir.clone()
    }

    fn app_config_dir(&self) -> String {
        self.app_config_dir.clone()
    }

    fn system_locale(&self) -> String {
        self.system_locale.clone()
    }
}

/// In-memory [`SystemClipboard`] double.
#[derive(Debug, Default)]
pub struct FakeSystemClipboard {
    pub clipboard: RefCell<Option<String>>,
    pub primary_selection: RefCell<Option<String>>,
}

impl FakeSystemClipboard {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SystemClipboard for FakeSystemClipboard {
    fn read_clipboard(&self) -> Option<String> {
        self.clipboard.borrow().clone()
    }

    fn write_clipboard(&self, text: &str) {
        *self.clipboard.borrow_mut() = Some(text.to_owned());
    }

    fn read_primary_selection(&self) -> Option<String> {
        self.primary_selection.borrow().clone()
    }

    fn write_primary_selection(&self, text: &str) {
        *self.primary_selection.borrow_mut() = Some(text.to_owned());
    }
}

/// In-memory [`UrlOpener`] double.
#[derive(Debug)]
pub struct FakeUrlOpener {
    pub opens_urls: Cell<bool>,
    pub opened_urls: RefCell<Vec<String>>,
}

impl Default for FakeUrlOpener {
    fn default() -> Self {
        Self {
            opens_urls: Cell::new(true),
            opened_urls: RefCell::new(Vec::new()),
        }
    }
}

impl FakeUrlOpener {
    pub fn new() -> Self {
        Self::default()
    }
}

impl UrlOpener for FakeUrlOpener {
    fn open_url(&self, encoded_url: &str) -> bool {
        self.opened_urls.borrow_mut().push(encoded_url.to_owned());
        self.opens_urls.get()
    }
}

type DecoderFn = Box<dyn Fn(&[u8], u32) -> Option<Pixels>>;

/// In-memory [`ImagePlatform`] double with a customizable decoder closure.
pub struct FakeImagePlatform {
    pub formats: RefCell<Vec<String>>,
    decoder: RefCell<DecoderFn>,
}

impl std::fmt::Debug for FakeImagePlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeImagePlatform")
            .field("formats", &self.formats)
            .finish()
    }
}

impl Default for FakeImagePlatform {
    fn default() -> Self {
        Self {
            formats: RefCell::new(Vec::new()),
            decoder: RefCell::new(Box::new(|_, _| None)),
        }
    }
}

impl FakeImagePlatform {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_decoder(&self, f: impl Fn(&[u8], u32) -> Option<Pixels> + 'static) {
        *self.decoder.borrow_mut() = Box::new(f);
    }
}

impl ImagePlatform for FakeImagePlatform {
    fn decode_image(&self, bytes: &[u8], max_side: u32) -> Option<Pixels> {
        (self.decoder.borrow())(bytes, max_side)
    }

    fn decodes_image_format(&self, format_lower: &str) -> bool {
        self.formats
            .borrow()
            .iter()
            .any(|f| f.eq_ignore_ascii_case(format_lower))
    }
}

/// In-memory [`EntryHost`] double recording every lifecycle step in order.
#[derive(Debug, Default)]
pub struct FakeEntryHost {
    pub open_error: RefCell<Option<String>>,
    pub opened: RefCell<Option<(String, String)>>,
    pub font_loads: Cell<usize>,
    pub fallback_families: RefCell<Vec<String>>,
    pub bridges_installed: Cell<bool>,
    pub active_history: RefCell<Vec<bool>>,
    pub display_scale: Cell<Option<f64>>,
    pub lifecycle_log: RefCell<Vec<String>>,
}

impl FakeEntryHost {
    pub fn new() -> Self {
        Self::default()
    }
}

impl EntryHost for FakeEntryHost {
    fn open_notebook(&self, notebook_path: &str, state_dir: &str) -> Result<(), String> {
        self.lifecycle_log
            .borrow_mut()
            .push(format!("open_notebook:{notebook_path}"));
        if let Some(err) = self.open_error.borrow().clone() {
            return Err(err);
        }
        *self.opened.borrow_mut() = Some((notebook_path.to_owned(), state_dir.to_owned()));
        Ok(())
    }

    fn load_fonts(&self, fallback_families: &[&str]) {
        self.font_loads.set(self.font_loads.get() + 1);
        *self.fallback_families.borrow_mut() =
            fallback_families.iter().map(|s| (*s).to_owned()).collect();
        self.lifecycle_log
            .borrow_mut()
            .push("load_fonts".to_owned());
    }

    fn install_bridges(&self) {
        self.bridges_installed.set(true);
        self.lifecycle_log
            .borrow_mut()
            .push("install_bridges".to_owned());
    }

    fn uninstall_bridges(&self) {
        self.bridges_installed.set(false);
        self.lifecycle_log
            .borrow_mut()
            .push("uninstall_bridges".to_owned());
    }

    fn set_app_active(&self, active: bool) {
        self.active_history.borrow_mut().push(active);
    }

    fn set_display_scale(&self, scale: Option<f64>) {
        self.display_scale.set(scale);
        self.lifecycle_log
            .borrow_mut()
            .push(format!("set_display_scale:{scale:?}"));
    }

    fn close_notebook(&self) {
        self.lifecycle_log
            .borrow_mut()
            .push("close_notebook".to_owned());
    }
}
