//! In-memory test doubles for `brulion-app-diag`: [`MemoryLogFiles`] (`brulion_log::LogFiles` in
//! memory) and [`FakeDiagHost`] ([`DiagHost`] in memory for Desktop, Android, and WebAssembly).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use brulion_log::{LogFileName, LogFiles};

use crate::export::LocalTime;
use crate::host::{DiagHost, DownloadResult, PlatformKind};

/// In-memory [`LogFiles`] implementation for unit and integration tests.
#[derive(Debug, Default, Clone)]
pub struct MemoryLogFiles {
    inner: Arc<Mutex<MemoryLogState>>,
}

#[derive(Debug, Default)]
struct MemoryLogState {
    files: HashMap<&'static str, Vec<u8>>,
    open: bool,
    blocked: bool,
}

impl MemoryLogFiles {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pre-populates `brulion.log` or `brulion.log.1` (e.g. for earlier-session tests).
    pub fn seed(&self, file: LogFileName, content: &[u8]) {
        self.inner
            .lock()
            .unwrap()
            .files
            .insert(file.name(), content.to_vec());
    }

    pub fn text(&self, file: LogFileName) -> String {
        let state = self.inner.lock().unwrap();
        String::from_utf8_lossy(state.files.get(file.name()).map_or(&[][..], Vec::as_slice))
            .into_owned()
    }

    pub fn set_blocked(&self, blocked: bool) {
        self.inner.lock().unwrap().blocked = blocked;
    }
}

impl LogFiles for MemoryLogFiles {
    fn make_folder(&mut self) -> Result<(), String> {
        let state = self.inner.lock().unwrap();
        if state.blocked {
            return Err("cannot create log folder".to_owned());
        }
        Ok(())
    }

    fn open(&mut self, truncate: bool) -> Result<(), String> {
        let mut state = self.inner.lock().unwrap();
        let buf = state.files.entry("brulion.log").or_default();
        if truncate {
            buf.clear();
        }
        state.open = true;
        Ok(())
    }

    fn close(&mut self) {
        self.inner.lock().unwrap().open = false;
    }

    fn is_open(&self) -> bool {
        self.inner.lock().unwrap().open
    }

    fn size(&self) -> u64 {
        self.inner
            .lock()
            .unwrap()
            .files
            .get("brulion.log")
            .map_or(0, |b| b.len() as u64)
    }

    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let mut state = self.inner.lock().unwrap();
        state
            .files
            .entry("brulion.log")
            .or_default()
            .extend_from_slice(data);
        Ok(())
    }

    fn remove(&mut self, file: LogFileName) {
        self.inner.lock().unwrap().files.remove(file.name());
    }

    fn rename_current_to_rotated(&mut self) {
        let mut state = self.inner.lock().unwrap();
        if let Some(current) = state.files.remove("brulion.log") {
            state.files.insert("brulion.log.1", current);
        }
    }

    fn exists(&self, file: LogFileName) -> bool {
        self.inner.lock().unwrap().files.contains_key(file.name())
    }

    fn read(&self, file: LogFileName) -> Option<Vec<u8>> {
        self.inner.lock().unwrap().files.get(file.name()).cloned()
    }
}

/// Recorded Android share invocation inside [`FakeDiagHost`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedShare {
    pub path: String,
    pub mime: String,
    pub subject: String,
    pub chooser_title: String,
}

/// Recorded browser download inside [`FakeDiagHost`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedDownload {
    pub file_name: String,
    pub data: Vec<u8>,
}

/// In-memory [`DiagHost`] double capturing every platform side effect.
#[derive(Debug)]
pub struct FakeDiagHost {
    pub platform: Cell<PlatformKind>,
    pub app_version: RefCell<String>,
    pub device_description: RefCell<String>,
    pub qt_version: RefCell<String>,
    pub now: Cell<LocalTime>,
    pub recent_syncs: RefCell<Vec<String>>,
    pub downloads_dir: RefCell<String>,
    pub documents_dir: RefCell<String>,
    pub home_dir: RefCell<String>,
    pub app_local_data_dir: RefCell<String>,
    pub clipboard_available: Cell<bool>,
    pub clipboard_text: RefCell<Option<String>>,
    pub persisted_verbosity: RefCell<Vec<String>>,
    pub written_urls: RefCell<HashMap<String, Vec<u8>>>,
    pub fail_write_urls: RefCell<HashMap<String, String>>,
    pub fail_prepare_share: Cell<bool>,
    pub share_succeeds: Cell<bool>,
    pub shares: RefCell<Vec<RecordedShare>>,
    pub share_files: RefCell<HashMap<String, Vec<u8>>>,
    pub download_result: RefCell<DownloadResult>,
    pub browser_downloads: RefCell<Vec<RecordedDownload>>,
    pub opened_folders: RefCell<Vec<String>>,
}

impl Default for FakeDiagHost {
    fn default() -> Self {
        Self {
            platform: Cell::new(PlatformKind::Desktop),
            app_version: RefCell::new("0.36.8".to_owned()),
            device_description: RefCell::new("Linux, x86_64".to_owned()),
            qt_version: RefCell::new("6.12.0".to_owned()),
            now: Cell::new(LocalTime::default()),
            recent_syncs: RefCell::new(Vec::new()),
            downloads_dir: RefCell::new("/home/user/Downloads".to_owned()),
            documents_dir: RefCell::new("/home/user/Documents".to_owned()),
            home_dir: RefCell::new("/home/user".to_owned()),
            app_local_data_dir: RefCell::new("/data/user/0/brulion/files".to_owned()),
            clipboard_available: Cell::new(true),
            clipboard_text: RefCell::new(None),
            persisted_verbosity: RefCell::new(Vec::new()),
            written_urls: RefCell::new(HashMap::new()),
            fail_write_urls: RefCell::new(HashMap::new()),
            fail_prepare_share: Cell::new(false),
            share_succeeds: Cell::new(true),
            shares: RefCell::new(Vec::new()),
            share_files: RefCell::new(HashMap::new()),
            download_result: RefCell::new(DownloadResult {
                ok: true,
                unsupported: false,
                name: String::new(),
                error: String::new(),
            }),
            browser_downloads: RefCell::new(Vec::new()),
            opened_folders: RefCell::new(Vec::new()),
        }
    }
}

impl FakeDiagHost {
    pub fn new() -> Self {
        Self::default()
    }
}

impl DiagHost for FakeDiagHost {
    fn platform(&self) -> PlatformKind {
        self.platform.get()
    }

    fn app_version(&self) -> String {
        self.app_version.borrow().clone()
    }

    fn device_description(&self) -> String {
        self.device_description.borrow().clone()
    }

    fn qt_version(&self) -> String {
        self.qt_version.borrow().clone()
    }

    fn now(&self) -> LocalTime {
        self.now.get()
    }

    fn recent_syncs(&self) -> Vec<String> {
        self.recent_syncs.borrow().clone()
    }

    fn persist_verbosity(&self, verbosity: &str) {
        self.persisted_verbosity
            .borrow_mut()
            .push(verbosity.to_owned());
    }

    fn downloads_dir(&self) -> String {
        self.downloads_dir.borrow().clone()
    }

    fn documents_dir(&self) -> String {
        self.documents_dir.borrow().clone()
    }

    fn home_dir(&self) -> String {
        self.home_dir.borrow().clone()
    }

    fn app_local_data_dir(&self) -> String {
        self.app_local_data_dir.borrow().clone()
    }

    fn set_clipboard(&self, text: &str) -> bool {
        if !self.clipboard_available.get() {
            return false;
        }
        *self.clipboard_text.borrow_mut() = Some(text.to_owned());
        true
    }

    fn write_to_url(&self, url: &str, data: &[u8]) -> Result<(), String> {
        if let Some(err) = self.fail_write_urls.borrow().get(url) {
            return Err(err.clone());
        }
        self.written_urls
            .borrow_mut()
            .insert(url.to_owned(), data.to_vec());
        Ok(())
    }

    fn prepare_share_file(
        &self,
        share_dir: &str,
        file_name: &str,
        data: &[u8],
    ) -> Result<String, String> {
        if self.fail_prepare_share.get() {
            return Err("disk full".to_owned());
        }
        let path = format!("{share_dir}/{file_name}");
        let mut files = self.share_files.borrow_mut();
        files.clear();
        files.insert(path.clone(), data.to_vec());
        Ok(path)
    }

    fn share_file(&self, path: &str, mime: &str, subject: &str, chooser_title: &str) -> bool {
        self.shares.borrow_mut().push(RecordedShare {
            path: path.to_owned(),
            mime: mime.to_owned(),
            subject: subject.to_owned(),
            chooser_title: chooser_title.to_owned(),
        });
        self.share_succeeds.get()
    }

    fn save_to_downloads(&self, file_name: &str, _mime: &str, data: &[u8]) -> DownloadResult {
        let mut res = self.download_result.borrow().clone();
        if res.ok && !res.unsupported {
            if res.name.is_empty() {
                res.name = file_name.to_owned();
            }
            self.written_urls.borrow_mut().insert(
                format!("mediastore://downloads/{}", res.name),
                data.to_vec(),
            );
        }
        res
    }

    fn download_file(&self, data: &[u8], file_name: &str) {
        self.browser_downloads.borrow_mut().push(RecordedDownload {
            file_name: file_name.to_owned(),
            data: data.to_vec(),
        });
    }

    fn open_folder(&self, folder_url: &str) {
        self.opened_folders.borrow_mut().push(folder_url.to_owned());
    }
}
