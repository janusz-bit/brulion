//! Raw bytes of text files the vault read or wrote, so content that other programs replace or
//! delete can still be snapshotted into History (`vault_p.h`'s `ContentCache`). Bounded: the
//! least recently stored entries are evicted beyond the limit. Content read or written as text is
//! kept as that text — shared (`Arc<str>`) with whoever keeps it — when it gives the bytes back
//! exactly (valid UTF-8), else as bytes.

use std::collections::HashMap;
use std::sync::Arc;

use crate::types::VaultPath;
use crate::util::UTF8_BOM;

/// One entry.
#[derive(Debug, Clone)]
pub struct Item {
    /// Empty for an entry kept as text.
    bytes: Vec<u8>,
    /// The decoded text (`is_text`).
    text: Option<Arc<str>>,
    /// FNV-1a 64 of the bytes (`is_text`).
    key: u64,
    /// Of the bytes.
    size: i64,
    tick: u64,
    /// The bytes start with a UTF-8 byte order mark (`is_text`).
    bom: bool,
}

/// The cache.
#[derive(Debug)]
pub struct ContentCache {
    items: HashMap<VaultPath, Item>,
    bytes: i64,
    limit: i64,
    tick: u64,
}

impl Default for ContentCache {
    fn default() -> Self {
        Self {
            items: HashMap::new(),
            bytes: 0,
            limit: Self::DEFAULT_LIMIT,
            tick: 0,
        }
    }
}

impl ContentCache {
    pub const DEFAULT_LIMIT: i64 = 64 * 1024 * 1024;
    /// Larger files are never cached — and never read while scanning.
    pub const MAX_ITEM_BYTES: i64 = Self::DEFAULT_LIMIT / 4;

    pub fn get(&self, path: &str) -> Option<Vec<u8>> {
        let item = self.items.get(path)?;
        let Some(text) = &item.text else {
            return Some(item.bytes.clone());
        };
        let mut bytes = Vec::with_capacity(item.size as usize);
        if item.bom {
            bytes.extend_from_slice(UTF8_BOM);
        }
        bytes.extend_from_slice(text.as_bytes());
        if bytes.len() as i64 != item.size || brulion_text::fnv1a64(&bytes) != item.key {
            return None; // (never: valid UTF-8 round-trips)
        }
        Some(bytes)
    }

    /// Does the entry of `path` hold exactly `bytes`?
    pub fn holds(&self, path: &str, bytes: &[u8]) -> bool {
        let Some(item) = self.items.get(path) else {
            return false;
        };
        if item.size != bytes.len() as i64 {
            return false;
        }
        let Some(text) = &item.text else {
            return item.bytes == bytes;
        };
        if bytes.starts_with(UTF8_BOM) != item.bom {
            return false;
        }
        let body = if item.bom {
            &bytes[UTF8_BOM.len()..]
        } else {
            bytes
        };
        text.as_bytes() == body
    }

    pub fn contains(&self, path: &str) -> bool {
        self.items.contains_key(path)
    }

    fn insert(&mut self, path: &str, mut item: Item) {
        self.remove(path);
        if item.size > Self::MAX_ITEM_BYTES {
            return; // huge files are not worth the memory
        }
        self.tick += 1;
        item.tick = self.tick;
        self.bytes += item.size;
        self.items.insert(path.to_string(), item);
        self.evict();
    }

    pub fn put_bytes(&mut self, path: &str, bytes: &[u8]) {
        self.insert(
            path,
            Item {
                bytes: bytes.to_vec(),
                text: None,
                key: 0,
                size: bytes.len() as i64,
                tick: 0,
                bom: false,
            },
        );
    }

    /// Does `text` encode back to `bytes` (a BOM aside)? Then the cache keeps the text alone.
    pub fn encodes_back(bytes: &[u8], text: &str) -> bool {
        let bom = bytes.starts_with(UTF8_BOM);
        let body = if bom { &bytes[3..] } else { bytes };
        // Valid UTF-8 decodes and encodes back to itself — but for a second BOM, which
        // QString::fromUtf8() drops too.
        brulion_util::strings::utf16_len(text) <= body.len()
            && text.is_empty() == body.is_empty()
            && !body.starts_with(UTF8_BOM)
            && std::str::from_utf8(body).is_ok()
    }

    /// `bytes` and the text they decode to: kept as the text when encoding it gives the bytes
    /// back. `key`: FNV-1a 64 of the bytes. `encodes_back`: [`Self::encodes_back`], when known.
    pub fn put_text(
        &mut self,
        path: &str,
        bytes: &[u8],
        text: Arc<str>,
        key: u64,
        encodes_back: Option<bool>,
    ) {
        if bytes.len() as i64 > Self::MAX_ITEM_BYTES
            || !encodes_back.unwrap_or_else(|| Self::encodes_back(bytes, &text))
        {
            self.put_bytes(path, bytes);
            return;
        }
        let bom = bytes.starts_with(UTF8_BOM);
        self.insert(
            path,
            Item {
                bytes: Vec::new(),
                text: Some(text),
                key,
                size: bytes.len() as i64,
                tick: 0,
                bom,
            },
        );
    }

    /// Takes the entry of `path` out (a rename puts it back with [`Self::restore`]).
    pub fn take(&mut self, path: &str) -> Option<Item> {
        let item = self.items.remove(path)?;
        self.bytes -= item.size;
        Some(item)
    }

    pub fn restore(&mut self, path: &str, item: Item) {
        self.insert(path, item);
    }

    pub fn remove(&mut self, path: &str) {
        if let Some(item) = self.items.remove(path) {
            self.bytes -= item.size;
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.bytes = 0;
    }

    /// Is the entry of `path` kept as text (tests)?
    pub fn holds_text(&self, path: &str) -> bool {
        self.items.get(path).is_some_and(|i| i.text.is_some())
    }

    /// The text an entry kept as text shares (tests: the very string the reader got).
    pub fn text(&self, path: &str) -> Option<Arc<str>> {
        self.items.get(path).and_then(|i| i.text.clone())
    }

    /// Bytes held (tests).
    pub fn size_in_bytes(&self) -> i64 {
        self.bytes
    }

    /// Sets the limit (tests; default [`Self::DEFAULT_LIMIT`]).
    pub fn set_limit(&mut self, limit: i64) {
        self.limit = limit;
        self.evict();
    }

    fn evict(&mut self) {
        if self.bytes <= self.limit {
            return;
        }
        let mut order: Vec<(u64, String)> = self
            .items
            .iter()
            .map(|(p, i)| (i.tick, p.clone()))
            .collect();
        order.sort();
        for (_, path) in order {
            if self.bytes <= self.limit / 4 * 3 {
                break;
            }
            self.remove(&path);
        }
    }
}
