//! Key-value settings persistence (`SettingsStore` trait and in-memory `MemorySettings`).
//!
//! Abstracts `QSettings` (INI format), Tauri v2 store, and browser `IndexedDB` / `localStorage`
//! behind a small synchronous key-value interface so [`crate::AppSettings`] runs identically on
//! desktop, Android, WebAssembly, and in tests (docs/RUST.md R7).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};

/// A typed value kept in a [`SettingsStore`].
///
/// Mirrors the `QVariant` types [`crate::AppSettings`] reads and writes: booleans, integers,
/// floating-point numbers, strings, string lists, lists of values (e.g. `vaults/recent`), and maps
/// (e.g. `app/newNotebookConfig`). INI-backed stores may return stored numbers and booleans as
/// [`SettingValue::String`], and conversion helpers handle both typed and stringified values just
/// like Qt's `QVariant`.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum SettingValue {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    Double(f64),
    String(String),
    StringList(Vec<String>),
    List(Vec<SettingValue>),
    Map(BTreeMap<String, SettingValue>),
}

impl SettingValue {
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_map(&self) -> Option<&BTreeMap<String, SettingValue>> {
        match self {
            Self::Map(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[SettingValue]> {
        match self {
            Self::List(l) => Some(l),
            _ => None,
        }
    }

    /// `QVariant::toString()`: a string as written, booleans `"true"` / `"false"`, numbers in Qt's
    /// format, empty string for null / lists / maps.
    pub fn to_qstring(&self) -> String {
        match self {
            Self::Null | Self::List(_) | Self::Map(_) | Self::StringList(_) => String::new(),
            Self::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
            Self::Int(n) => n.to_string(),
            Self::Double(d) => brulion_markdown::qt_number(*d),
            Self::String(s) => s.clone(),
        }
    }

    /// `QVariant::toBool()`: Qt's lenient conversion used by `m_settings->value(k, default).toBool()`.
    pub fn to_bool_qt(&self, default: bool) -> bool {
        match self {
            Self::Null => default,
            Self::Bool(b) => *b,
            Self::Int(n) => *n != 0,
            Self::Double(d) => *d != 0.0,
            Self::String(s) => !(s.is_empty() || s == "0" || s.eq_ignore_ascii_case("false")),
            Self::StringList(_) | Self::List(_) | Self::Map(_) => false,
        }
    }

    /// `QVariant::toInt(&ok)`: `None` when not convertible or out of `i32` range.
    pub fn to_i32(&self) -> Option<i32> {
        match self {
            Self::Int(n) => i32::try_from(*n).ok(),
            Self::Bool(b) => Some(i32::from(*b)),
            Self::Double(d) if d.is_finite() => {
                let r = d.round();
                if r >= f64::from(i32::MIN) && r <= f64::from(i32::MAX) {
                    Some(r as i32)
                } else {
                    None
                }
            }
            Self::String(s) => brulion_qt::string_to_i32(s),
            _ => None,
        }
    }

    /// `QVariant::toLongLong(&ok)`: `None` when not convertible.
    pub fn to_i64(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            Self::Bool(b) => Some(i64::from(*b)),
            Self::Double(d) if d.is_finite() => {
                let r = d.round();
                const LIMIT: f64 = 9_223_372_036_854_775_808.0; // 2^63
                if (-LIMIT..LIMIT).contains(&r) {
                    Some(r as i64)
                } else {
                    None
                }
            }
            Self::String(s) => brulion_qt::string_to_i64(s),
            _ => None,
        }
    }

    /// `QVariant::toReal(&ok)` / `toDouble(&ok)`: `None` when not convertible.
    pub fn to_f64(&self) -> Option<f64> {
        match self {
            Self::Double(d) => Some(*d),
            Self::Int(n) => Some(*n as f64),
            Self::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Self::String(s) => brulion_qt::to_double(s),
            _ => None,
        }
    }

    /// `QVariant::toStringList()`: string lists directly, lists of scalars converted to text, a
    /// string as a one-element list.
    pub fn to_string_list(&self) -> Vec<String> {
        match self {
            Self::StringList(list) => list.clone(),
            Self::List(items) => items.iter().map(Self::to_qstring).collect(),
            Self::String(s) => vec![s.clone()],
            _ => Vec::new(),
        }
    }

    /// `storedList()` from `appsettings.cpp`: an INI file returns a single-element list as a plain
    /// string, and an empty string means an empty list.
    pub fn to_stored_list(&self) -> Vec<String> {
        match self {
            Self::String(s) => {
                if s.is_empty() {
                    Vec::new()
                } else {
                    vec![s.clone()]
                }
            }
            other => other.to_string_list(),
        }
    }
}

impl From<bool> for SettingValue {
    fn from(b: bool) -> Self {
        Self::Bool(b)
    }
}

impl From<i32> for SettingValue {
    fn from(n: i32) -> Self {
        Self::Int(i64::from(n))
    }
}

impl From<i64> for SettingValue {
    fn from(n: i64) -> Self {
        Self::Int(n)
    }
}

impl From<f64> for SettingValue {
    fn from(d: f64) -> Self {
        Self::Double(d)
    }
}

impl From<&str> for SettingValue {
    fn from(s: &str) -> Self {
        Self::String(s.to_owned())
    }
}

impl From<String> for SettingValue {
    fn from(s: String) -> Self {
        Self::String(s)
    }
}

impl From<Vec<String>> for SettingValue {
    fn from(list: Vec<String>) -> Self {
        Self::StringList(list)
    }
}

impl From<Vec<SettingValue>> for SettingValue {
    fn from(list: Vec<SettingValue>) -> Self {
        Self::List(list)
    }
}

impl From<BTreeMap<String, SettingValue>> for SettingValue {
    fn from(map: BTreeMap<String, SettingValue>) -> Self {
        Self::Map(map)
    }
}

/// Key-value persistence backend lent to [`crate::AppSettings`].
///
/// Keys use forward-slash groups (`"ui/themeMode"`, `"sync/nextcloud/notebooks/<id>/enabled"`),
/// matching `QSettings`. Implementations exist for tests ([`MemorySettings`]) and can be backed by
/// `brulion-qsettings`, Tauri v2's store, or browser storage.
pub trait SettingsStore: fmt::Debug + Send {
    /// Returns whether `key` is stored.
    fn contains(&self, key: &str) -> bool;

    /// Reads `key`, returning `None` when absent.
    fn get(&self, key: &str) -> Option<SettingValue>;

    /// Writes `value` under `key`.
    fn set(&mut self, key: &str, value: SettingValue);

    /// Removes `key` and any nested keys under `"<key>/"` (matching `QSettings::remove`).
    fn remove(&mut self, key: &str);

    /// Direct child keys under `group` (e.g. for `"shortcuts"`, returns `["journal.today", ...]`).
    fn child_keys(&self, group: &str) -> Vec<String>;

    /// Direct child group names under `group` (e.g. for `"sync/nextcloud/notebooks"`, returns the
    /// notebook ids that have at least one key).
    fn child_groups(&self, group: &str) -> Vec<String>;

    /// Flushes pending writes to durable storage.
    fn sync(&mut self);

    /// Display path or identifier of the backing settings file (`""` when purely in memory).
    fn file_name(&self) -> String;
}

/// In-memory [`SettingsStore`] for tests and ephemeral sessions.
#[derive(Debug, Clone, Default)]
pub struct MemorySettings {
    entries: BTreeMap<String, SettingValue>,
    file_name: String,
    sync_count: usize,
}

impl MemorySettings {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_file_name(file_name: impl Into<String>) -> Self {
        Self {
            entries: BTreeMap::new(),
            file_name: file_name.into(),
            sync_count: 0,
        }
    }

    /// Number of times [`SettingsStore::sync`] was called.
    pub fn sync_count(&self) -> usize {
        self.sync_count
    }

    /// Direct access to the underlying map for assertions and fixture setup.
    pub fn entries(&self) -> &BTreeMap<String, SettingValue> {
        &self.entries
    }

    /// Simulates an INI-file reload: collapses scalar booleans, numbers, and single-element string
    /// lists into plain strings, just like `QSettings(IniFormat)` does across restarts.
    pub fn simulate_ini_reload(&self) -> Self {
        let mut entries = BTreeMap::new();
        for (k, v) in &self.entries {
            let reloaded = match v {
                SettingValue::Bool(b) => {
                    SettingValue::String(if *b { "true" } else { "false" }.into())
                }
                SettingValue::Int(n) => SettingValue::String(n.to_string()),
                SettingValue::Double(d) => SettingValue::String(brulion_markdown::qt_number(*d)),
                SettingValue::StringList(list) if list.len() == 1 => {
                    SettingValue::String(list[0].clone())
                }
                other => other.clone(),
            };
            entries.insert(k.clone(), reloaded);
        }
        Self {
            entries,
            file_name: self.file_name.clone(),
            sync_count: 0,
        }
    }
}

impl SettingsStore for MemorySettings {
    fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    fn get(&self, key: &str) -> Option<SettingValue> {
        self.entries.get(key).cloned()
    }

    fn set(&mut self, key: &str, value: SettingValue) {
        self.entries.insert(key.to_owned(), value);
    }

    fn remove(&mut self, key: &str) {
        self.entries.remove(key);
        let prefix = format!("{key}/");
        self.entries.retain(|k, _| !k.starts_with(&prefix));
    }

    fn child_keys(&self, group: &str) -> Vec<String> {
        let prefix = if group.is_empty() {
            String::new()
        } else {
            format!("{}/", group.trim_end_matches('/'))
        };
        let mut out = Vec::new();
        for k in self.entries.keys() {
            let Some(rest) = k.strip_prefix(&prefix) else {
                continue;
            };
            if !rest.is_empty() && !rest.contains('/') {
                out.push(rest.to_owned());
            }
        }
        out
    }

    fn child_groups(&self, group: &str) -> Vec<String> {
        let prefix = if group.is_empty() {
            String::new()
        } else {
            format!("{}/", group.trim_end_matches('/'))
        };
        let mut out = Vec::new();
        for k in self.entries.keys() {
            let Some(rest) = k.strip_prefix(&prefix) else {
                continue;
            };
            if let Some((sub, _)) = rest.split_once('/')
                && !sub.is_empty()
                && !out.iter().any(|existing| existing == sub)
            {
                out.push(sub.to_owned());
            }
        }
        out
    }

    fn sync(&mut self) {
        self.sync_count += 1;
    }

    fn file_name(&self) -> String {
        self.file_name.clone()
    }
}

/// Shareable handle to a [`MemorySettings`] (useful for simulating app restarts and inspecting
/// raw stored keys in tests).
#[derive(Debug, Clone, Default)]
pub struct SharedSettings(Arc<Mutex<MemorySettings>>);

impl SharedSettings {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_file_name(file_name: impl Into<String>) -> Self {
        Self(Arc::new(Mutex::new(MemorySettings::with_file_name(
            file_name,
        ))))
    }

    pub fn from_memory(memory: MemorySettings) -> Self {
        Self(Arc::new(Mutex::new(memory)))
    }

    pub fn with_lock<R>(&self, f: impl FnOnce(&mut MemorySettings) -> R) -> R {
        let mut guard = self.0.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut guard)
    }

    pub fn snapshot(&self) -> MemorySettings {
        self.with_lock(|m| m.clone())
    }

    pub fn simulate_ini_reload(&self) -> Self {
        Self::from_memory(self.with_lock(|m| m.simulate_ini_reload()))
    }
}

impl SettingsStore for SharedSettings {
    fn contains(&self, key: &str) -> bool {
        self.with_lock(|m| m.contains(key))
    }

    fn get(&self, key: &str) -> Option<SettingValue> {
        self.with_lock(|m| m.get(key))
    }

    fn set(&mut self, key: &str, value: SettingValue) {
        self.with_lock(|m| m.set(key, value));
    }

    fn remove(&mut self, key: &str) {
        self.with_lock(|m| m.remove(key));
    }

    fn child_keys(&self, group: &str) -> Vec<String> {
        self.with_lock(|m| m.child_keys(group))
    }

    fn child_groups(&self, group: &str) -> Vec<String> {
        self.with_lock(|m| m.child_groups(group))
    }

    fn sync(&mut self) {
        self.with_lock(SettingsStore::sync);
    }

    fn file_name(&self) -> String {
        self.with_lock(|m| m.file_name())
    }
}
