//! The passwords of this session (C++ `encryption/keyring.h`).

use brulion_crypto::SecureBytes;

#[derive(Debug, Clone)]
struct Entry {
    path: String,
    password: SecureBytes,
    used: i64,
}

/// The passwords the user typed in this session, so that opening the next fragment or page of a
/// notebook does not ask again: each kept in wiped memory with the page (vault path) it opened,
/// all forgotten together once the keyring has not been used for `timeout` (an inactivity
/// timeout: every unlock, save or [`touch`](Keyring::touch) restarts it), on
/// [`clear`](Keyring::clear) (the app locked, the notebook closed, "Lock encrypted notes") and
/// never written anywhere. A timeout of 0 remembers nothing. Time is the caller's (milliseconds of
/// a monotonic clock).
#[derive(Debug, Clone)]
pub struct Keyring {
    entries: Vec<Entry>,
    timeout: i64,
    last_use: i64,
}

impl Default for Keyring {
    /// Five minutes.
    fn default() -> Self {
        Self::new(5 * 60 * 1000)
    }
}

impl Keyring {
    pub fn new(timeout_ms: i64) -> Self {
        Self {
            entries: Vec::new(),
            timeout: timeout_ms.max(0),
            last_use: 0,
        }
    }

    pub fn set_timeout(&mut self, timeout_ms: i64) {
        self.timeout = timeout_ms.max(0);
        if self.timeout == 0 {
            self.clear();
        }
    }

    pub fn timeout(&self) -> i64 {
        self.timeout
    }

    fn expired(&self, now: i64) -> bool {
        self.timeout == 0 || now.wrapping_sub(self.last_use) >= self.timeout
    }

    /// Keep `password` as the one that opened something of `path` (replacing the page's
    /// previous).
    pub fn remember(&mut self, path: &str, password: &SecureBytes, now: i64) {
        if self.timeout == 0 || password.is_empty() {
            return;
        }
        if !self.entries.is_empty() && self.expired(now) {
            self.clear();
        }
        self.forget(path);
        self.entries.push(Entry {
            path: path.to_owned(),
            password: password.clone(),
            used: now,
        });
        self.last_use = now;
    }

    /// The passwords worth trying for something of `path`, best first: the one remembered for
    /// that page, then the most recently used other ones — at most `limit`, no password twice.
    /// Expired ones are never given ([`expire`](Keyring::expire) first: nothing is dropped here).
    pub fn candidates(&self, path: &str, now: i64, limit: usize) -> Vec<SecureBytes> {
        let mut out: Vec<SecureBytes> = Vec::new();
        if self.entries.is_empty() || self.expired(now) || limit == 0 {
            return out;
        }
        let mut order: Vec<&Entry> = self.entries.iter().collect();
        // The page's own first, then by last use (stable, as std::ranges::stable_sort).
        order.sort_by(|a, b| {
            (b.path == path)
                .cmp(&(a.path == path))
                .then(b.used.cmp(&a.used))
        });
        for e in order {
            if out.len() >= limit {
                break;
            }
            if !out.contains(&e.password) {
                out.push(e.password.clone());
            }
        }
        out
    }

    /// The password remembered for `path` itself, if any (nothing else tried).
    pub fn password_for(&self, path: &str, now: i64) -> Option<SecureBytes> {
        if self.expired(now) {
            return None;
        }
        self.entries
            .iter()
            .find(|e| e.path == path)
            .map(|e| e.password.clone())
    }

    /// Something was done with a remembered password: the timeout starts again.
    pub fn touch(&mut self, now: i64) {
        if !self.entries.is_empty() && !self.expired(now) {
            self.last_use = now;
        }
    }

    /// A page was renamed or moved: its password follows it (folders too: `old_path` a prefix
    /// with '/').
    pub fn renamed(&mut self, old_path: &str, new_path: &str) {
        let folder = format!("{old_path}/");
        for e in &mut self.entries {
            if e.path == old_path {
                e.path = new_path.to_owned();
            } else if let Some(rest) = e.path.strip_prefix(&folder) {
                e.path = format!("{new_path}/{rest}");
            }
        }
    }

    /// Forget the password of `path`.
    pub fn forget(&mut self, path: &str) {
        self.entries.retain(|e| e.path != path);
    }

    /// Forget every password (wiped).
    pub fn clear(&mut self) {
        self.entries.clear(); // (each SecureBytes wipes itself)
    }

    /// Forget everything when `now` is past the last use + the timeout; true when that happened.
    pub fn expire(&mut self, now: i64) -> bool {
        if self.entries.is_empty() || !self.expired(now) {
            return false;
        }
        self.clear();
        true
    }

    /// When everything will be forgotten without further use: `None` when nothing is remembered
    /// (the C++'s -1).
    pub fn expires_at(&self) -> Option<i64> {
        (!self.entries.is_empty()).then(|| self.last_use.wrapping_add(self.timeout))
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}
