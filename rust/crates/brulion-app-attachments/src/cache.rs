//! Page LRU cache (`QCache<QString, attachments::Page>{64}`) and device cache pruning helpers.

use std::collections::{HashMap, HashSet};

use brulion_attachments::{Page, record_file_name};
use brulion_qt::dir_file_path;
use brulion_util::strings::utf16_len;

use crate::host::CacheFileInfo;

/// Default total cost budget of [`PageCache`], matching `QCache<QString, Page>{64}`.
pub const PAGE_CACHE_CAPACITY: usize = 64;

/// Cache path of a content record (`<cache_dir>/<sha256>.bat`).
pub fn record_path(cache_dir: &str, hash: &[u8]) -> String {
    dir_file_path(cache_dir, &record_file_name(hash))
}

/// Directory holding all notebooks' manifests inside `cache_dir` (`<cache_dir>/notebooks`).
pub fn notebooks_dir(cache_dir: &str) -> String {
    dir_file_path(cache_dir, "notebooks")
}

/// Cache cost of one [`Page`], matching `1 + page.text.size() / 4096` (UTF-16 units).
pub fn page_cache_cost(page: &Page) -> usize {
    1 + utf16_len(&page.text) / 4096
}

#[derive(Debug, Clone)]
struct CacheSlot {
    page: Page,
    cost: usize,
    tick: u64,
}

/// Cost-weighted LRU cache of recently read attachment pages (replaces `QCache<QString, Page>`).
#[derive(Debug, Clone)]
pub struct PageCache {
    max_cost: usize,
    total_cost: usize,
    tick: u64,
    entries: HashMap<(String, usize), CacheSlot>,
}

impl Default for PageCache {
    fn default() -> Self {
        Self::new(PAGE_CACHE_CAPACITY)
    }
}

impl PageCache {
    pub fn new(max_cost: usize) -> Self {
        PageCache {
            max_cost,
            total_cost: 0,
            tick: 0,
            entries: HashMap::new(),
        }
    }

    pub fn max_cost(&self) -> usize {
        self.max_cost
    }

    pub fn total_cost(&self) -> usize {
        self.total_cost
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Look up `(path, page)` and mark it most-recently used.
    pub fn get(&mut self, path: &str, page: usize) -> Option<Page> {
        let key = (path.to_owned(), page);
        let slot = self.entries.get_mut(&key)?;
        self.tick = self.tick.wrapping_add(1);
        slot.tick = self.tick;
        Some(slot.page.clone())
    }

    /// Insert or replace `(path, page)` with cost [`page_cache_cost`].
    ///
    /// Matches `QCache::insert`: an entry heavier than `max_cost` removes any existing entry and
    /// is not kept; otherwise least-recently-used entries are evicted until the entry fits.
    pub fn insert(&mut self, path: String, page_number: usize, page: Page) {
        let cost = page_cache_cost(&page);
        let key = (path, page_number);
        if let Some(old) = self.entries.remove(&key) {
            self.total_cost -= old.cost;
        }
        if cost > self.max_cost {
            return;
        }
        while self.total_cost + cost > self.max_cost {
            let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, slot)| slot.tick)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(evicted) = self.entries.remove(&oldest_key) {
                self.total_cost -= evicted.cost;
            }
        }
        self.tick = self.tick.wrapping_add(1);
        self.total_cost += cost;
        self.entries.insert(
            key,
            CacheSlot {
                page,
                cost,
                tick: self.tick,
            },
        );
    }

    pub fn remove(&mut self, path: &str, page: usize) {
        if let Some(old) = self.entries.remove(&(path.to_owned(), page)) {
            self.total_cost -= old.cost;
        }
    }

    /// Drop every cached page belonging to `path` (`AttachmentIndexer::recordSaved`).
    pub fn remove_path(&mut self, path: &str) {
        let keys: Vec<(String, usize)> = self
            .entries
            .keys()
            .filter(|(p, _)| p == path)
            .cloned()
            .collect();
        for key in keys {
            if let Some(old) = self.entries.remove(&key) {
                self.total_cost -= old.cost;
            }
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.total_cost = 0;
    }
}

/// Pure pruning plan matching `IndexerWorker::pruneCache`: given all `.bat` files in the cache,
/// the set of record file names referenced by any notebook manifest, and `cap`, returns the file
/// names to delete (oldest first, tie-broken by name) so remaining bytes are `<= cap`.
pub fn select_records_to_prune(
    records: &[CacheFileInfo],
    used: &HashSet<String>,
    cap: i64,
) -> Vec<String> {
    let mut total: i64 = records.iter().map(|r| r.size).sum();
    if total <= cap {
        return Vec::new();
    }
    let mut ordered: Vec<&CacheFileInfo> = records.iter().collect();
    ordered.sort_by(|a, b| {
        a.modified_ms
            .cmp(&b.modified_ms)
            .then_with(|| a.name.cmp(&b.name))
    });
    let mut remove = Vec::new();
    for entry in ordered {
        if total <= cap {
            break;
        }
        if used.contains(&entry.name) {
            continue;
        }
        remove.push(entry.name.clone());
        total -= entry.size;
    }
    remove
}
