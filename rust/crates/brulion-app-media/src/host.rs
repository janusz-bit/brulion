//! Narrow host traits and shared value helpers for `brulion-app-media` (docs/RUST.md R7).
//!
//! File I/O, settings storage, and system clocks are injected through traits so the logic stays
//! free of Qt and runs identically under Tauri v2, WebAssembly, Qt facades, and in-memory tests.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::UNIX_EPOCH;

/// File metadata needed to cache a video's poster (size and modification time).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileStat {
    pub size: u64,
    pub modified_ms: i64,
}

/// Narrow file-system host trait for media logic (R7): posters, recordings, dictation leftovers,
/// and WAV decoding.
pub trait MediaFs {
    fn exists(&self, path: &str) -> bool;
    fn is_file(&self, path: &str) -> bool;
    fn file_stat(&self, path: &str) -> Option<FileStat>;
    fn read_file(&self, path: &str) -> Result<Vec<u8>, String>;
    fn create_dir_all(&self, path: &str) -> Result<(), String>;
    fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), String>;
    fn remove_file(&self, path: &str) -> Result<(), String>;
    /// Lists regular files (including hidden files) directly inside `dir`, returning their full
    /// paths. Returns an empty list when `dir` does not exist.
    fn list_files(&self, dir: &str) -> Vec<String>;
}

/// An I/O error formatted without the platform's `(os error N)` suffix.
fn io_why(error: &std::io::Error) -> String {
    let text = error.to_string();
    text.split(" (os error").next().unwrap_or("").to_owned()
}

/// Standard-library filesystem implementation of [`MediaFs`].
#[derive(Debug, Default, Clone, Copy)]
pub struct StdMediaFs;

impl MediaFs for StdMediaFs {
    fn exists(&self, path: &str) -> bool {
        !path.is_empty() && Path::new(path).exists()
    }

    fn is_file(&self, path: &str) -> bool {
        !path.is_empty() && Path::new(path).is_file()
    }

    fn file_stat(&self, path: &str) -> Option<FileStat> {
        let meta = std::fs::metadata(path).ok()?;
        let modified_ms = meta
            .modified()
            .ok()
            .map_or(0, |t| match t.duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_millis() as i64,
                Err(e) => -(e.duration().as_millis() as i64),
            });
        Some(FileStat {
            size: meta.len(),
            modified_ms,
        })
    }

    fn read_file(&self, path: &str) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|e| io_why(&e))
    }

    fn create_dir_all(&self, path: &str) -> Result<(), String> {
        if path.is_empty() {
            return Ok(());
        }
        std::fs::create_dir_all(path).map_err(|e| io_why(&e))
    }

    fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        std::fs::write(path, bytes).map_err(|e| io_why(&e))
    }

    fn remove_file(&self, path: &str) -> Result<(), String> {
        std::fs::remove_file(path).map_err(|e| io_why(&e))
    }

    fn list_files(&self, dir: &str) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && let Some(s) = path.to_str()
            {
                out.push(s.to_owned());
            }
        }
        out.sort();
        out
    }
}

/// Narrow settings store for speech preferences (`speech/model`, `speech/language`,
/// `speech/automatic`, `speech/live`, `speech/liveSlow`).
pub trait SpeechSettings {
    fn get_string(&self, key: &str, fallback: &str) -> String;
    fn set_string(&mut self, key: &str, value: &str);
    fn get_bool(&self, key: &str, fallback: bool) -> bool;
    fn set_bool(&mut self, key: &str, value: bool);
    fn get_string_list(&self, key: &str) -> Vec<String>;
    fn set_string_list(&mut self, key: &str, value: &[String]);
}

/// Stored value inside [`InMemorySettings`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingValue {
    String(String),
    Bool(bool),
    StringList(Vec<String>),
}

/// Plain in-memory settings store implementing [`SpeechSettings`].
#[derive(Debug, Default, Clone)]
pub struct InMemorySettings {
    values: HashMap<String, SettingValue>,
}

impl InMemorySettings {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.values.clear();
    }

    pub fn get(&self, key: &str) -> Option<&SettingValue> {
        self.values.get(key)
    }
}

impl SpeechSettings for InMemorySettings {
    fn get_string(&self, key: &str, fallback: &str) -> String {
        match self.values.get(key) {
            Some(SettingValue::String(s)) => s.clone(),
            _ => fallback.to_owned(),
        }
    }

    fn set_string(&mut self, key: &str, value: &str) {
        self.values
            .insert(key.to_owned(), SettingValue::String(value.to_owned()));
    }

    fn get_bool(&self, key: &str, fallback: bool) -> bool {
        match self.values.get(key) {
            Some(SettingValue::Bool(b)) => *b,
            _ => fallback,
        }
    }

    fn set_bool(&mut self, key: &str, value: bool) {
        self.values
            .insert(key.to_owned(), SettingValue::Bool(value));
    }

    fn get_string_list(&self, key: &str) -> Vec<String> {
        match self.values.get(key) {
            Some(SettingValue::StringList(list)) => list.clone(),
            _ => Vec::new(),
        }
    }

    fn set_string_list(&mut self, key: &str, value: &[String]) {
        self.values
            .insert(key.to_owned(), SettingValue::StringList(value.to_vec()));
    }
}

/// Shared handle to [`InMemorySettings`] so a host or test can inspect and share settings across
/// multiple controllers.
#[derive(Debug, Default, Clone)]
pub struct SharedSettings(Rc<RefCell<InMemorySettings>>);

impl SharedSettings {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    pub fn get_string(&self, key: &str, fallback: &str) -> String {
        self.0.borrow().get_string(key, fallback)
    }

    pub fn set_string(&self, key: &str, value: &str) {
        self.0.borrow_mut().set_string(key, value);
    }

    pub fn get_bool(&self, key: &str, fallback: bool) -> bool {
        self.0.borrow().get_bool(key, fallback)
    }

    pub fn set_bool(&self, key: &str, value: bool) {
        self.0.borrow_mut().set_bool(key, value);
    }

    pub fn get_string_list(&self, key: &str) -> Vec<String> {
        self.0.borrow().get_string_list(key)
    }

    pub fn set_string_list(&self, key: &str, value: &[String]) {
        self.0.borrow_mut().set_string_list(key, value);
    }
}

impl SpeechSettings for SharedSettings {
    fn get_string(&self, key: &str, fallback: &str) -> String {
        self.0.borrow().get_string(key, fallback)
    }

    fn set_string(&mut self, key: &str, value: &str) {
        self.0.borrow_mut().set_string(key, value);
    }

    fn get_bool(&self, key: &str, fallback: bool) -> bool {
        self.0.borrow().get_bool(key, fallback)
    }

    fn set_bool(&mut self, key: &str, value: bool) {
        self.0.borrow_mut().set_bool(key, value);
    }

    fn get_string_list(&self, key: &str) -> Vec<String> {
        self.0.borrow().get_string_list(key)
    }

    fn set_string_list(&mut self, key: &str, value: &[String]) {
        self.0.borrow_mut().set_string_list(key, value);
    }
}

/// `QLocale::c().formattedDataSize(bytes, 1, DataSizeTraditionalFormat)`: "3 bytes", "2.0 kB",
/// "1.5 MB" (base 1024, one decimal).
pub fn format_data_size(bytes: i64) -> String {
    let magnitude = bytes.unsigned_abs();
    let power = if magnitude == 0 {
        0
    } else {
        (63 - magnitude.leading_zeros() as usize) / 10
    };
    if power == 0 {
        return format!("{bytes} bytes");
    }
    let units = ["kB", "MB", "GB", "TB", "PB", "EB"];
    let unit = units[(power - 1).min(units.len() - 1)];
    format!("{:.1} {unit}", bytes as f64 / 1024f64.powi(power as i32))
}

/// `QUrl::fromLocalFile(path)` as text: `file://` and the path percent-encoded.
pub fn local_file_url(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let encoded = brulion_qt::to_percent_encoding(path.as_bytes(), b"/", b"");
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

/// File name component of `path` (`QFileInfo(path).fileName()`).
pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Parent directory component of `path` (`""` when there is no directory separator).
pub fn parent_dir(path: &str) -> &str {
    match path.rfind(['/', '\\']) {
        Some(0) => &path[..1],
        Some(i) => &path[..i],
        None => "",
    }
}
