//! STUB (replaced by fork B's port).
use crate::fs::{VaultClock, VaultFs};
use std::sync::Arc;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: String,
    pub time_ms: i64,
    pub size: i64,
    pub reason: String,
}
pub struct History {
    dir: String,
}
impl std::fmt::Debug for History {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("History")
    }
}
impl History {
    pub fn new(_fs: Arc<dyn VaultFs>, _clock: Arc<dyn VaultClock>, dir: &str) -> Self {
        Self { dir: dir.into() }
    }
    pub fn dir(&self) -> String {
        self.dir.clone()
    }
    pub fn set_clock(&self, _clock: Arc<dyn VaultClock>) {}
    pub fn snapshot_bytes(&self, _p: &str, _b: &[u8], _r: &str) -> bool {
        true
    }
    pub fn snapshot_bytes_at(&self, _p: &str, _b: &[u8], _r: &str, _at: i64) -> bool {
        true
    }
    pub fn list(&self, _p: &str) -> Vec<HistoryEntry> {
        Vec::new()
    }
    pub fn read(&self, _id: &str) -> Option<String> {
        None
    }
    pub fn rename(&self, _f: &str, _t: &str) -> bool {
        true
    }
    pub fn remove_leftovers(&self, _now: i64) -> i32 {
        0
    }
    pub fn error_string(&self) -> String {
        String::new()
    }
    pub fn paths(&self) -> Vec<String> {
        Vec::new()
    }
    pub fn read_bytes(&self, _id: &str) -> Option<Vec<u8>> {
        None
    }
}
