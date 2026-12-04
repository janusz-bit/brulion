//! A secret the user gives an AI agent of this computer, handed over as a file only its owner
//! can read (docs/UI.md "AI chat" → "A secret the agent asks for") — the port of the C++ core
//! module `secretdrop` (`src/core/secretdrop`): the value never goes into the conversation, the
//! event log or the agent's context; the agent reads it only inside the command that uses it
//! (`--token "$(cat <file>)"`).
//!
//! ```text
//! <base>/                     0700 (the app's runtime folder, else its cache)
//!   run-3f9a…/                0700, this run's: removed when the app ends
//!     secret-7c1e…            0600, the value as UTF-8 (no line end)
//!   run-3f9a….lock            a lock file: held while this run lives
//! ```
//!
//! A file lives until [`SecretDrop::discard`] of its owner (the conversation) or its lifetime is
//! up (at most [`MAX_LIFETIME_MS`]), whichever comes first; dropping the [`SecretDrop`] removes
//! this run's folder. [`sweep`] — at the next start — removes what a run that crashed left: every
//! run folder whose lock no live process holds. While a value lives (written, or held without a
//! file) it is registered with the event log's redaction ([`brulion_log::ScopedSecret`]).
//!
//! No I/O of its own (R7): the folders, files and lock files are lent through [`SecretFs`]; the
//! time comes as `now` (ms of a monotonic clock) and the host runs the timer for
//! [`SecretDrop::next_deadline`], then calls [`SecretDrop::tick`] and reports what
//! [`SecretDrop::take_expired`] gives.
//!
//! # Where it matches Qt on purpose
//!
//! * The base is `QDir::cleanPath`ed; names are `run-` and 16 lower-case hex digits, `secret-`
//!   and 24 (8 and 12 random bytes); a lifetime is clamped to 0 … 15 minutes, and one of 0 has
//!   expired at once (`QDeadlineTimer(0)`).
//! * The messages of a refusal are the C++'s.
//!
//! # Differences
//!
//! * The randomness is the thread's cryptographically seeded generator (`brulion-util`), not
//!   `QRandomGenerator::system()`.
//! * `QLockFile`'s stale detection (a lock of a process that is gone is free) is the host's
//!   [`SecretFs::try_lock`].

#![forbid(unsafe_code)]

use brulion_log::{ScopedSecret, SecretRegistry};

/// The longest a value lives.
pub const MAX_LIFETIME_MS: i64 = 15 * 60 * 1000;

/// The folders, files and lock files, lent by the host (`QDir`, `QFile`, `QLockFile` today).
pub trait SecretFs {
    fn exists(&self, path: &str) -> bool;
    fn is_dir(&self, path: &str) -> bool;
    fn is_symlink(&self, path: &str) -> bool;
    /// `QDir().mkpath(path)`.
    fn make_path(&mut self, path: &str) -> bool;
    /// `QDir().mkdir(path)` (its parent there).
    fn make_dir(&mut self, path: &str) -> bool;
    /// Make a real folder (no link) only its owner may enter: 0700 — true when that worked, or
    /// where permissions are no POSIX bits (Windows) when others cannot read it.
    fn make_private(&mut self, path: &str) -> bool;
    /// Create `path` owner-only (0600 from its first moment, never over an existing file) and
    /// write `bytes` to it, flushed. `Err(message)` when it cannot be created
    /// (`QFile::errorString`); `Ok(false)` when it was created but not fully written.
    fn write_new_private_file(&mut self, path: &str, bytes: &[u8]) -> Result<bool, String>;
    fn remove_file(&mut self, path: &str) -> bool;
    /// `QDir(path).removeRecursively()`.
    fn remove_recursively(&mut self, path: &str) -> bool;
    /// Take the lock file `path` for this process without waiting (a lock its process no
    /// longer holds is free): true when taken.
    fn try_lock(&mut self, path: &str) -> bool;
    /// Release a lock this process holds and remove its file.
    fn unlock(&mut self, path: &str);
    /// The names in folder `base` matching `run-*` that are folders, hidden ones too.
    fn run_folders(&self, base: &str) -> Vec<String>;
    /// The names in folder `base` matching `run-*.lock` that are files, hidden ones too.
    fn run_locks(&self, base: &str) -> Vec<String>;
}

/// `QDir::cleanPath`: `/` separators, no empty or `.` segments, `..` resolved where it can be.
pub fn clean_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|p| *p != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            p => parts.push(p),
        }
    }
    let joined = parts.join("/");
    match (absolute, joined.is_empty()) {
        (true, _) => format!("/{joined}"),
        (false, true) => ".".to_owned(),
        (false, false) => joined,
    }
}

fn random_hex(bytes: usize) -> String {
    brulion_util::strings::random_text("0123456789abcdef", bytes * 2)
}

#[derive(Debug)]
struct Entry {
    owner: String,
    /// "" a held value.
    path: String,
    _secret: ScopedSecret<'static>,
    /// When it ends (ms of the host's monotonic clock).
    deadline: i64,
}

/// The secrets of this run.
#[derive(Debug)]
pub struct SecretDrop<F: SecretFs> {
    fs: F,
    registry: &'static SecretRegistry,
    base: String,
    folder: String,
    locked: bool,
    entries: Vec<Entry>,
    expired: Vec<(String, String)>,
}

impl<F: SecretFs> SecretDrop<F> {
    /// `base`: the folder of every run's folder (made 0700 when first written; "" none: write
    /// fails). Values are registered with the process's redaction.
    pub fn new(fs: F, base: &str) -> Self {
        Self::with_registry(fs, base, brulion_log::secrets())
    }

    /// As [`SecretDrop::new`], with another registry of secrets (tests).
    pub fn with_registry(fs: F, base: &str, registry: &'static SecretRegistry) -> Self {
        SecretDrop {
            fs,
            registry,
            base: clean_path(base),
            folder: String::new(),
            locked: false,
            entries: Vec::new(),
            expired: Vec::new(),
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// This run's folder ("" before the first write).
    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn fs(&self) -> &F {
        &self.fs
    }

    pub fn fs_mut(&mut self) -> &mut F {
        &mut self.fs
    }

    fn prepare(&mut self) -> Result<(), String> {
        if !self.folder.is_empty() && self.fs.is_dir(&self.folder) {
            return Ok(());
        }
        if self.base.is_empty() {
            return Err("no private folder for secrets".into());
        }
        if self.fs.is_symlink(&self.base) {
            return Err(format!(
                "{} is a link: secrets are kept only in a real folder",
                self.base
            ));
        }
        if !self.fs.make_path(&self.base) || !self.fs.make_private(&self.base) {
            return Err(format!("cannot make {} private", self.base));
        }
        let folder = format!("{}/run-{}", self.base, random_hex(8));
        let lock = format!("{folder}.lock");
        if !self.fs.try_lock(&lock) {
            return Err(format!("cannot lock {folder}"));
        }
        if !self.fs.make_dir(&folder) || !self.fs.make_private(&folder) {
            self.fs.unlock(&lock);
            return Err(format!("cannot make {folder} private"));
        }
        if self.locked {
            let old = format!("{}.lock", self.folder);
            self.fs.unlock(&old);
        }
        self.locked = true;
        self.folder = folder;
        Ok(())
    }

    /// A new owner-only file holding `value` for `owner` (a conversation's path), deleted after
    /// `lifetime_ms` (clamped to 0 … [`MAX_LIFETIME_MS`]) from `now` or by
    /// [`SecretDrop::discard`]: its absolute path; `Err` for no base, a base that is a link or
    /// not this user's to keep private, a disk that refuses.
    pub fn write(
        &mut self,
        owner: &str,
        value: &str,
        lifetime_ms: i64,
        now: i64,
    ) -> Result<String, String> {
        self.prepare()?;
        let path = format!("{}/secret-{}", self.folder, random_hex(12));
        match self.fs.write_new_private_file(&path, value.as_bytes()) {
            Err(e) => return Err(e),
            Ok(false) => {
                self.fs.remove_file(&path);
                return Err(format!("cannot write {path}"));
            }
            Ok(true) => {}
        }
        self.add(owner, &path, value, lifetime_ms, now);
        Ok(path)
    }

    /// `value` registered with the log's redaction for `owner` without a file (it went to the
    /// agent itself), for `lifetime_ms` or until [`SecretDrop::discard`].
    pub fn hold(&mut self, owner: &str, value: &str, lifetime_ms: i64, now: i64) {
        self.add(owner, "", value, lifetime_ms, now);
    }

    fn add(&mut self, owner: &str, path: &str, value: &str, lifetime_ms: i64, now: i64) {
        self.entries.push(Entry {
            owner: owner.to_owned(),
            path: path.to_owned(),
            _secret: ScopedSecret::in_registry(self.registry, value),
            deadline: now.saturating_add(lifetime_ms.clamp(0, MAX_LIFETIME_MS)),
        });
        self.tick(now);
    }

    fn remove(&mut self, index: usize) -> Entry {
        let entry = self.entries.remove(index);
        if !entry.path.is_empty() {
            self.fs.remove_file(&entry.path);
        }
        // (Its redaction ends with it.)
        entry
    }

    /// Drops what is due at `now`: (owner, path — "" for a held value) of each comes out of
    /// [`SecretDrop::take_expired`] in the order they were added.
    pub fn tick(&mut self, now: i64) {
        let mut due = Vec::new();
        let mut i = self.entries.len();
        while i > 0 {
            i -= 1;
            if now >= self.entries[i].deadline {
                let e = self.remove(i);
                due.push((e.owner.clone(), e.path.clone()));
            }
        }
        due.reverse();
        self.expired.extend(due);
    }

    /// When the next value ends (for the host's timer); `None` when nothing lives.
    pub fn next_deadline(&self) -> Option<i64> {
        self.entries.iter().map(|e| e.deadline).min()
    }

    /// The values whose time was up since the last call: (owner, path).
    pub fn take_expired(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.expired)
    }

    /// Deletes the files of `owner` and ends its values' redaction: how many there were.
    pub fn discard(&mut self, owner: &str) -> usize {
        let mut gone = 0;
        let mut i = self.entries.len();
        while i > 0 {
            i -= 1;
            if self.entries[i].owner == owner {
                self.remove(i);
                gone += 1;
            }
        }
        gone
    }

    pub fn discard_all(&mut self) {
        while !self.entries.is_empty() {
            self.remove(self.entries.len() - 1);
        }
    }

    /// The files `owner` has now.
    pub fn files(&self, owner: &str) -> Vec<String> {
        self.entries
            .iter()
            .filter(|e| e.owner == owner && !e.path.is_empty())
            .map(|e| e.path.clone())
            .collect()
    }

    /// `owner` has a file or a held value.
    pub fn holds(&self, owner: &str) -> bool {
        self.entries.iter().any(|e| e.owner == owner)
    }

    /// The owners with anything now.
    pub fn owners(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for e in &self.entries {
            if !out.contains(&e.owner) {
                out.push(e.owner.clone());
            }
        }
        out
    }
}

impl<F: SecretFs> Drop for SecretDrop<F> {
    fn drop(&mut self) {
        self.discard_all();
        if !self.folder.is_empty() {
            let folder = self.folder.clone();
            self.fs.remove_recursively(&folder);
        }
        if self.locked {
            let lock = format!("{}.lock", self.folder);
            self.fs.unlock(&lock); // (unlocks and removes the lock file)
        }
    }
}

/// Removes the folders that runs which ended left in `base` (their lock held by no live process;
/// a live run's own never): how many. A lock whose folder is gone is removed when it is free.
pub fn sweep<F: SecretFs>(fs: &mut F, base: &str) -> usize {
    if base.is_empty() || fs.is_symlink(base) || !fs.is_dir(base) {
        return 0;
    }
    let base = base.trim_end_matches('/');
    let mut removed = 0;
    for name in fs.run_folders(base) {
        let folder = format!("{base}/{name}");
        if fs.is_symlink(&folder) {
            continue;
        }
        let lock = format!("{folder}.lock");
        // Held by a live run (this one too): kept. Free, or left by a run that ended: removed.
        if !fs.try_lock(&lock) {
            continue;
        }
        if fs.remove_recursively(&folder) {
            removed += 1;
        }
        fs.unlock(&lock);
    }
    for name in fs.run_locks(base) {
        let folder = format!("{base}/{}", name.strip_suffix(".lock").unwrap_or(&name));
        if fs.exists(&folder) {
            continue;
        }
        let lock = format!("{base}/{name}");
        if fs.try_lock(&lock) {
            fs.unlock(&lock);
        }
    }
    removed
}
