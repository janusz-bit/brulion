//! Shared helpers of the History and LocalStore tests.
#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use brulion_vault::{MemFs, VaultClock, VaultFs};

/// A settable clock in UTC (the C++ tests' local `QDateTime` clock).
#[derive(Debug)]
pub struct TestClock {
    ms: AtomicI64,
}

impl TestClock {
    /// At `y-m-d h:min` UTC.
    pub fn at(y: i16, m: i8, d: i8, h: i8, min: i8) -> Arc<Self> {
        Arc::new(Self {
            ms: AtomicI64::new(ms_of(y, m, d, h, min)),
        })
    }
    pub fn now(&self) -> i64 {
        self.ms.load(Ordering::SeqCst)
    }
    pub fn advance(&self, ms: i64) {
        self.ms.fetch_add(ms, Ordering::SeqCst);
    }
}

impl VaultClock for TestClock {
    fn now_ms(&self) -> i64 {
        self.now()
    }
    fn time_zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::UTC
    }
}

/// ms since the epoch of `y-m-d h:min` UTC.
pub fn ms_of(y: i16, m: i8, d: i8, h: i8, min: i8) -> i64 {
    jiff::tz::TimeZone::UTC
        .to_ambiguous_zoned_datetime(jiff::civil::date(y, m, d).at(h, min, 0, 0))
        .disambiguate(jiff::tz::Disambiguation::Compatible)
        .unwrap()
        .timestamp()
        .as_millisecond()
}

/// `QDir(dir).entryList(QDir::Files)`: the files in `dir`, no hidden ones, sorted.
pub fn files_in(fs: &dyn VaultFs, dir: &str) -> Vec<String> {
    let mut out: Vec<String> = fs
        .read_dir(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| {
            !n.starts_with('.')
                && fs
                    .metadata(&format!("{dir}/{n}"))
                    .is_some_and(|m| m.is_file())
        })
        .collect();
    out.sort();
    out
}

/// `QDir(dir).entryList(QDir::Files | QDir::Hidden)`.
pub fn all_files_in(fs: &dyn VaultFs, dir: &str) -> Vec<String> {
    let mut out: Vec<String> = fs
        .read_dir(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| {
            fs.metadata(&format!("{dir}/{n}"))
                .is_some_and(|m| m.is_file())
        })
        .collect();
    out.sort();
    out
}

pub fn mem() -> (MemFs, Arc<dyn VaultFs>) {
    let fs = MemFs::new();
    let dynfs: Arc<dyn VaultFs> = Arc::new(fs.clone());
    (fs, dynfs)
}
