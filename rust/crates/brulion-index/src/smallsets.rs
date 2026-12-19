//! Compact sets and counters of vault paths for the index's lookup maps (`smallsets_p.h`).
//!
//! Nearly every key of the index's maps (a link key, a block id, a tag, a page name) names one or
//! two files: up to [`SMALL_LIMIT`] paths live in a sorted `Vec`, more in a `HashSet`/`HashMap`
//! (a page linked from thousands of notes), where a bulk insert in random order stays O(1) per
//! path. Sorted means by UTF-16 code units (`QString`'s order, `brulion_util::strings::utf16_cmp`). A big set shrinks back at `SMALL_LIMIT / 2` (no flapping at the border).
//!
//! Paths are `Arc<str>`: one allocation per note path shared by every map that files it (the
//! C++'s implicitly shared `QString`).

#![expect(
    clippy::disallowed_types,
    reason = "O(1) hash overflow tables for PathSet/PathCounts above SMALL_LIMIT; callers always sort results deterministically"
)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use brulion_util::strings::utf16_cmp;

/// A vault path as the index's maps keep it (shared).
pub type PathRc = Arc<str>;

pub const SMALL_LIMIT: usize = 32;

/// The vault paths filed under one key of an index map.
#[derive(Debug, Clone, Default)]
pub struct PathSet {
    small: Vec<PathRc>,
    big: HashSet<PathRc>,
}

impl PathSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `path`; true when it was not there.
    pub fn insert(&mut self, path: &PathRc) -> bool {
        if !self.big.is_empty() {
            return self.big.insert(path.clone());
        }
        match self.small.binary_search_by(|p| utf16_cmp(p, path)) {
            Ok(_) => false,
            Err(pos) => {
                if self.small.len() < SMALL_LIMIT {
                    self.small.insert(pos, path.clone());
                } else {
                    self.big.reserve(self.small.len() * 2);
                    self.big.extend(self.small.drain(..));
                    self.big.insert(path.clone());
                    self.small = Vec::new();
                }
                true
            }
        }
    }

    /// Removes `path`; true when it was there.
    pub fn remove(&mut self, path: &str) -> bool {
        if !self.big.is_empty() {
            if !self.big.remove(path) {
                return false;
            }
            if self.big.len() <= SMALL_LIMIT / 2 {
                let mut small: Vec<PathRc> = self.big.drain().collect();
                small.sort_unstable_by(|a, b| utf16_cmp(a, b));
                self.small = small;
                self.big = HashSet::new();
            }
            return true;
        }
        match self.small.binary_search_by(|p| utf16_cmp(p, path)) {
            Ok(pos) => {
                self.small.remove(pos);
                if self.small.is_empty() {
                    self.small = Vec::new();
                }
                true
            }
            Err(_) => false,
        }
    }

    pub fn contains(&self, path: &str) -> bool {
        if self.big.is_empty() {
            self.small.binary_search_by(|p| utf16_cmp(p, path)).is_ok()
        } else {
            self.big.contains(path)
        }
    }

    pub fn len(&self) -> usize {
        if self.big.is_empty() {
            self.small.len()
        } else {
            self.big.len()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.small.is_empty() && self.big.is_empty()
    }

    /// The paths sorted (by UTF-16 code units, as `QString`'s `<`).
    pub fn sorted(&self) -> Vec<PathRc> {
        if self.big.is_empty() {
            return self.small.clone();
        }
        let mut out: Vec<PathRc> = self.big.iter().cloned().collect();
        out.sort_unstable_by(|a, b| utf16_cmp(a, b));
        out
    }

    /// The paths in any order.
    pub fn iter(&self) -> Box<dyn Iterator<Item = &PathRc> + '_> {
        if self.big.is_empty() {
            Box::new(self.small.iter())
        } else {
            Box::new(self.big.iter())
        }
    }

    /// Calls `f` for every path (any order).
    pub fn for_each<'a>(&'a self, mut f: impl FnMut(&'a PathRc)) {
        if self.big.is_empty() {
            self.small.iter().for_each(&mut f);
        } else {
            self.big.iter().for_each(&mut f);
        }
    }

    /// The least path by `less` (`None` when empty).
    pub fn min_by(&self, mut less: impl FnMut(&PathRc, &PathRc) -> bool) -> Option<PathRc> {
        let mut best: Option<&PathRc> = None;
        self.for_each(|p| {
            if best.is_none_or(|b| less(p, b)) {
                best = Some(p);
            }
        });
        best.cloned()
    }
}

impl PartialEq for PathSet {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.sorted() == other.sorted()
    }
}

/// Paths with a count each (links of a source to a target, tag occurrences).
#[derive(Debug, Clone, Default)]
pub struct PathCounts {
    small: Vec<(PathRc, i32)>,
    big: HashMap<PathRc, i32>,
}

impl PathCounts {
    pub fn new() -> Self {
        Self::default()
    }

    fn search(&self, path: &str) -> Result<usize, usize> {
        self.small.binary_search_by(|(p, _)| utf16_cmp(p, path))
    }

    /// Adds one to `path`'s count.
    pub fn add(&mut self, path: &PathRc) {
        self.adjust(path, 1, false);
    }

    /// Sets `path`'s count (removes it at 0 or below).
    pub fn set(&mut self, path: &PathRc, count: i32) {
        if count <= 0 {
            self.remove(path);
        } else {
            self.adjust(path, count, true);
        }
    }

    /// Subtracts one; true when the path is gone.
    pub fn subtract(&mut self, path: &str) -> bool {
        if !self.big.is_empty() {
            let Some(v) = self.big.get_mut(path) else {
                return false;
            };
            *v -= 1;
            if *v > 0 {
                return false;
            }
            self.big.remove(path);
            self.shrink();
            return true;
        }
        let Ok(pos) = self.search(path) else {
            return false;
        };
        self.small[pos].1 -= 1;
        if self.small[pos].1 > 0 {
            return false;
        }
        self.small.remove(pos);
        if self.small.is_empty() {
            self.small = Vec::new();
        }
        true
    }

    /// Removes `path` whatever its count; true when it was there.
    pub fn remove(&mut self, path: &str) -> bool {
        if !self.big.is_empty() {
            if self.big.remove(path).is_none() {
                return false;
            }
            self.shrink();
            return true;
        }
        let Ok(pos) = self.search(path) else {
            return false;
        };
        self.small.remove(pos);
        if self.small.is_empty() {
            self.small = Vec::new();
        }
        true
    }

    pub fn value(&self, path: &str) -> i32 {
        if !self.big.is_empty() {
            return self.big.get(path).copied().unwrap_or(0);
        }
        self.search(path).map_or(0, |pos| self.small[pos].1)
    }

    pub fn contains(&self, path: &str) -> bool {
        self.value(path) > 0
    }

    pub fn len(&self) -> usize {
        if self.big.is_empty() {
            self.small.len()
        } else {
            self.big.len()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.small.is_empty() && self.big.is_empty()
    }

    /// The paths, sorted.
    pub fn keys(&self) -> Vec<PathRc> {
        if self.big.is_empty() {
            return self.small.iter().map(|(p, _)| p.clone()).collect();
        }
        let mut out: Vec<PathRc> = self.big.keys().cloned().collect();
        out.sort_unstable_by(|a, b| utf16_cmp(a, b));
        out
    }

    /// Calls `f(path, count)` for each path (any order).
    pub fn for_each<'a>(&'a self, mut f: impl FnMut(&'a PathRc, i32)) {
        if self.big.is_empty() {
            for (p, c) in &self.small {
                f(p, *c);
            }
        } else {
            for (p, c) in &self.big {
                f(p, *c);
            }
        }
    }

    fn adjust(&mut self, path: &PathRc, count: i32, replace: bool) {
        if !self.big.is_empty() {
            let v = self.big.entry(path.clone()).or_insert(0);
            *v = if replace { count } else { *v + count };
            return;
        }
        match self.search(path) {
            Ok(pos) => {
                let v = &mut self.small[pos].1;
                *v = if replace { count } else { *v + count };
            }
            Err(pos) => {
                if self.small.len() < SMALL_LIMIT {
                    self.small.insert(pos, (path.clone(), count));
                } else {
                    self.big.reserve(self.small.len() * 2);
                    self.big.extend(self.small.drain(..));
                    self.big.insert(path.clone(), count);
                    self.small = Vec::new();
                }
            }
        }
    }

    fn shrink(&mut self) {
        if self.big.len() <= SMALL_LIMIT / 2 {
            let mut small: Vec<(PathRc, i32)> = self.big.drain().collect();
            small.sort_unstable_by(|a, b| utf16_cmp(&a.0, &b.0));
            self.small = small;
            self.big = HashMap::new();
        }
    }
}

impl PartialEq for PathCounts {
    fn eq(&self, other: &Self) -> bool {
        if self.len() != other.len() {
            return false;
        }
        let mut same = true;
        self.for_each(|p, c| same = same && other.value(p) == c);
        same
    }
}

/// `map[key].insert(path)`.
pub fn multi_add<K: std::hash::Hash + Eq>(map: &mut HashMap<K, PathSet>, key: K, path: &PathRc) {
    map.entry(key).or_default().insert(path);
}

/// `map[key].remove(path)`, the key dropped when its set empties.
pub fn multi_remove<Q, K>(map: &mut HashMap<K, PathSet>, key: &Q, path: &str)
where
    K: std::hash::Hash + Eq + std::borrow::Borrow<Q>,
    Q: std::hash::Hash + Eq + ?Sized,
{
    if let Some(set) = map.get_mut(key) {
        set.remove(path);
        if set.is_empty() {
            map.remove(key);
        }
    }
}

/// `map[key].add(path)`.
pub fn count_add<K: std::hash::Hash + Eq>(map: &mut HashMap<K, PathCounts>, key: K, path: &PathRc) {
    map.entry(key).or_default().add(path);
}

/// `map[key].subtract(path)`, the key dropped when it empties.
pub fn count_remove<Q, K>(map: &mut HashMap<K, PathCounts>, key: &Q, path: &str)
where
    K: std::hash::Hash + Eq + std::borrow::Borrow<Q>,
    Q: std::hash::Hash + Eq + ?Sized,
{
    if let Some(c) = map.get_mut(key) {
        c.subtract(path);
        if c.is_empty() {
            map.remove(key);
        }
    }
}
