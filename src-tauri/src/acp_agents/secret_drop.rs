//! OS `SecretFs` adapter and ephemeral Secret Drop manager (`brulion-secretdrop`).

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use brulion_secretdrop::{MAX_LIFETIME_MS, SecretDrop, SecretFs, sweep as sweep_secret_drops};

use super::dto::{SecretDropInfoDto, SecretDropListDto};
use super::{DEFAULT_SECRET_LIFETIME_SECONDS, current_utc_ms, next_id, truncate_str};

#[derive(Default)]
pub(super) struct OsSecretFs {
    pub(super) locks: HashMap<String, File>,
}

impl fmt::Debug for OsSecretFs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OsSecretFs")
            .field("held_locks", &self.locks.len())
            .finish()
    }
}

impl Drop for OsSecretFs {
    fn drop(&mut self) {
        // Explicitly release every held lock without removing its file: on Unix, a concurrent
        // `fork()` before `execve()` duplicates open fds referencing the same open file
        // description, so closing only this handle's fd would not release `flock` until the child
        // runs `execve()`. Leaving the lock file on disk preserves the invariant that a dropped
        // holder's run is still discovered and cleaned up by `sweep_secret_drops`.
        for (_, file) in self.locks.drain() {
            let _ = file.unlock();
        }
    }
}

/// `FILE_SHARE_READ | FILE_SHARE_WRITE` and no `FILE_SHARE_DELETE`: while any handle of a lock
/// file is open, nobody removes or renames it, so the file a handle locked is the one at its path.
#[cfg(windows)]
const LOCK_FILE_SHARE_MODE: u32 = 0x1 | 0x2;

impl OsSecretFs {
    /// Opens (creating it owner-only when missing) the lock file `path`, a link never.
    pub(super) fn open_lock_file(path: &str) -> io::Result<File> {
        if fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_file()) {
            return Err(io::Error::other("not a plain file"));
        }
        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create(true);
        #[cfg(unix)]
        opts.mode(0o600);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;
            opts.share_mode(LOCK_FILE_SHARE_MODE);
        }
        opts.open(path)
    }

    /// Whether the lock file `file` (locked) is still the file at `path`: a holder removes its
    /// lock file while it still holds it (Unix), so a handle opened before that removal locks a
    /// file no longer there; a link put in its place is never one.
    #[cfg(unix)]
    pub(super) fn is_still_at(file: &File, path: &str) -> bool {
        use std::os::unix::fs::MetadataExt as _;
        match (file.metadata(), fs::symlink_metadata(path)) {
            (Ok(held), Ok(at_path)) => {
                at_path.file_type().is_file()
                    && held.dev() == at_path.dev()
                    && held.ino() == at_path.ino()
            }
            _ => false,
        }
    }

    /// Windows: no handle opened with [`LOCK_FILE_SHARE_MODE`] lets its file be removed or
    /// renamed, so the locked file is the one at `path` while it is open.
    #[cfg(not(unix))]
    pub(super) fn is_still_at(_file: &File, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
    }
}

impl SecretFs for OsSecretFs {
    fn exists(&self, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok()
    }

    fn is_dir(&self, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
    }

    fn is_symlink(&self, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
    }

    fn make_path(&mut self, path: &str) -> bool {
        fs::create_dir_all(path).is_ok()
    }

    fn make_dir(&mut self, path: &str) -> bool {
        fs::create_dir(path).is_ok()
    }

    fn make_private(&mut self, path: &str) -> bool {
        if self.is_symlink(path) {
            return false;
        }
        #[cfg(unix)]
        {
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).is_ok()
        }
        #[cfg(not(unix))]
        {
            self.is_dir(path)
        }
    }

    fn write_new_private_file(&mut self, path: &str, bytes: &[u8]) -> Result<bool, String> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        let mut file = opts.open(path).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if let Err(e) = file.set_permissions(fs::Permissions::from_mode(0o600)) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(e.to_string());
        }
        Ok(file.write_all(bytes).is_ok() && file.flush().is_ok())
    }

    fn remove_file(&mut self, path: &str) -> bool {
        fs::remove_file(path).is_ok()
    }

    fn remove_recursively(&mut self, path: &str) -> bool {
        fs::remove_dir_all(path).is_ok()
    }

    /// The system's own lock (`flock` on Unix, `LockFileEx` on Windows) on a handle of the lock
    /// file: the system lets go of it when its process ends however it ends (a crash, a kill, a
    /// power cut), so a lock file nobody holds — this version's, an earlier version's PID file —
    /// is free, with no PID to read or reuse. It is held per handle: another [`OsSecretFs`]
    /// of this process does not get a lock this one holds either.
    fn try_lock(&mut self, path: &str) -> bool {
        if self.locks.contains_key(path) {
            return false;
        }
        let Ok(file) = Self::open_lock_file(path) else {
            return false;
        };
        if file.try_lock().is_err() {
            return false;
        }
        if !Self::is_still_at(&file, path) {
            let _ = file.unlock();
            return false;
        }
        // Who holds it, for a person looking at the folder; nothing reads it back.
        if file.set_len(0).is_ok() {
            let _ = write!(&file, "{}", std::process::id());
        }
        self.locks.insert(path.to_owned(), file);
        true
    }

    fn unlock(&mut self, path: &str) {
        let held = self.locks.remove(path);
        // Unix: removed while still held, so whoever locks the file next finds it gone from its
        // path (`is_still_at`), then explicitly unlocked before closing the fd so a duplicate fd
        // inherited across a concurrent `fork()` before `execve()` cannot keep `flock` held.
        // Windows: unlock and close the handle before removing, since an open handle keeps the
        // file from being deleted.
        #[cfg(unix)]
        {
            let _ = fs::remove_file(path);
            if let Some(ref file) = held {
                let _ = file.unlock();
            }
            drop(held);
        }
        #[cfg(not(unix))]
        {
            if let Some(ref file) = held {
                let _ = file.unlock();
            }
            drop(held);
            let _ = fs::remove_file(path);
        }
    }

    fn run_folders(&self, base: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(base) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("run-")
                && !name.ends_with(".lock")
                && entry.file_type().is_ok_and(|ft| ft.is_dir())
            {
                out.push(name);
            }
        }
        out.sort();
        out
    }

    fn run_locks(&self, base: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(base) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("run-")
                && name.ends_with(".lock")
                && entry.file_type().is_ok_and(|ft| ft.is_file())
            {
                out.push(name);
            }
        }
        out.sort();
        out
    }
}

/// Manages ephemeral Secret Drop files for this process run without ever storing plaintext values.
pub(super) struct SecretDropManager {
    drop: SecretDrop<OsSecretFs>,
    started: Instant,
    metas: Vec<SecretDropInfoDto>,
    /// The sweeper thread of [`SecretDropStore`] runs.
    sweeping: bool,
    /// The app ends: what is written from now on nobody would wipe.
    closed: bool,
}

impl fmt::Debug for SecretDropManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretDropManager")
            .field("base", &self.drop.base())
            .field("active_count", &self.metas.len())
            .finish()
    }
}

pub(super) fn redact_secret_preview(secret_value: &str) -> String {
    let char_count = secret_value.chars().count();
    if char_count < 8 {
        "••••••".to_owned()
    } else {
        let prefix: String = secret_value.chars().take(2).collect();
        format!("{prefix}•••••• ({char_count} chars)")
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct DropClock {
    pub(super) mono_ms: i64,
    pub(super) wall_ms: i64,
}

impl SecretDropManager {
    pub(super) fn new(base_dir: &str) -> Self {
        let mut sweeper = OsSecretFs::default();
        let _ = sweep_secret_drops(&mut sweeper, base_dir);
        Self {
            drop: SecretDrop::new(OsSecretFs::default(), base_dir),
            started: Instant::now(),
            metas: Vec::new(),
            sweeping: false,
            closed: false,
        }
    }

    pub(super) fn mono_now_ms(&self) -> i64 {
        i64::try_from(self.started.elapsed().as_millis()).unwrap_or(i64::MAX)
    }

    pub(super) fn tick_at(&mut self, mono_now: i64) -> usize {
        self.drop.tick(mono_now);
        let expired = self.drop.take_expired();
        let count = expired.len();
        if count > 0 {
            self.metas.retain(|meta| {
                !expired
                    .iter()
                    .any(|(owner, path)| owner == &meta.owner && path == &meta.file_path)
            });
        }
        self.metas
            .retain(|meta| self.drop.files(&meta.owner).contains(&meta.file_path));
        count
    }

    pub(super) fn create_at(
        &mut self,
        owner: &str,
        label: &str,
        secret_value: &str,
        lifetime_seconds: Option<u64>,
        clock: DropClock,
    ) -> Result<SecretDropInfoDto, String> {
        let _ = self.tick_at(clock.mono_ms);
        let owner = owner.trim();
        let label = label.trim();
        if owner.is_empty() {
            return Err("Secret drop owner must not be empty".to_owned());
        }
        if secret_value.is_empty() {
            return Err("Secret value must not be empty".to_owned());
        }
        let secs = lifetime_seconds.unwrap_or(DEFAULT_SECRET_LIFETIME_SECONDS);
        let requested_ms = i64::try_from(secs.saturating_mul(1000)).unwrap_or(MAX_LIFETIME_MS);
        let lifetime_ms = requested_ms.clamp(1_000, MAX_LIFETIME_MS);
        let file_path = self
            .drop
            .write(owner, secret_value, lifetime_ms, clock.mono_ms)?;
        let info = SecretDropInfoDto {
            id: next_id("drop"),
            owner: owner.to_owned(),
            label: if label.is_empty() {
                "Secret".to_owned()
            } else {
                truncate_str(label, 80)
            },
            file_path,
            created_at_ms: clock.wall_ms,
            expires_at_ms: clock.wall_ms.saturating_add(lifetime_ms),
            masked_preview: redact_secret_preview(secret_value),
        };
        self.metas.push(info.clone());
        Ok(info)
    }

    pub(super) fn list_at(
        &mut self,
        owner_filter: Option<&str>,
        mono_now: i64,
    ) -> SecretDropListDto {
        let expired = self.tick_at(mono_now);
        let filter = owner_filter.map(str::trim).filter(|s| !s.is_empty());
        let drops = self
            .metas
            .iter()
            .filter(|m| filter.is_none_or(|o| m.owner == o))
            .cloned()
            .collect();
        SecretDropListDto {
            drops,
            discarded_count: expired,
        }
    }

    pub(super) fn discard_owner_at(&mut self, owner: &str, mono_now: i64) -> SecretDropListDto {
        let expired = self.tick_at(mono_now);
        let owner = owner.trim();
        let gone = self.drop.discard(owner);
        self.metas.retain(|m| m.owner != owner);
        SecretDropListDto {
            drops: self.metas.clone(),
            discarded_count: expired + gone,
        }
    }

    pub(super) fn discard_all_at(&mut self, mono_now: i64) -> SecretDropListDto {
        let expired = self.tick_at(mono_now);
        let active = self.metas.len();
        self.drop.discard_all();
        self.metas.clear();
        SecretDropListDto {
            drops: Vec::new(),
            discarded_count: expired + active,
        }
    }

    /// Wipes every file of this run with the run's folder and lock, and takes no more secrets.
    pub(super) fn close(&mut self) {
        self.closed = true;
        self.metas.clear();
        let base = self.drop.base().to_owned();
        // (The old one removes its files, its folder and its lock as it is dropped.)
        self.drop = SecretDrop::new(OsSecretFs::default(), &base);
    }
}

/// The Secret Drops of this run, with the thread that deletes each when its time is up. The
/// thread lives only while a secret does: it is started by the first one, sleeps until the
/// nearest deadline and ends with the last one.
#[derive(Debug)]
pub(super) struct SecretDropStore {
    manager: Mutex<SecretDropManager>,
    /// A secret came (perhaps with a nearer deadline) or the store was closed.
    changed: Condvar,
}

impl SecretDropStore {
    pub(super) fn new(base_dir: &str) -> Self {
        Self {
            manager: Mutex::new(SecretDropManager::new(base_dir)),
            changed: Condvar::new(),
        }
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, SecretDropManager> {
        self.manager.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn create(
        self: &Arc<Self>,
        owner: &str,
        label: &str,
        secret_value: &str,
        lifetime_seconds: Option<u64>,
    ) -> Result<SecretDropInfoDto, String> {
        let mut manager = self.lock();
        if manager.closed {
            return Err("Brulion is closing: the secret was not written".to_owned());
        }
        // Before the file: a secret nobody would delete in time is not written at all.
        if !manager.sweeping {
            let store = Arc::clone(self);
            thread::Builder::new()
                .name("brulion-secret-sweeper".to_owned())
                .spawn(move || store.sweep_until_empty())
                .map_err(|e| format!("Cannot start the Secret Drop sweeper: {e}"))?;
            manager.sweeping = true;
        }
        let clock = DropClock {
            mono_ms: manager.mono_now_ms(),
            wall_ms: current_utc_ms(),
        };
        let created = manager.create_at(owner, label, secret_value, lifetime_seconds, clock);
        self.changed.notify_all();
        created
    }

    fn sweep_until_empty(&self) {
        let mut manager = self.lock();
        loop {
            let now = manager.mono_now_ms();
            manager.tick_at(now);
            let Some(deadline) = manager.drop.next_deadline() else {
                manager.sweeping = false;
                return;
            };
            let wait = u64::try_from(deadline.saturating_sub(now)).unwrap_or(0);
            manager = self
                .changed
                .wait_timeout(manager, Duration::from_millis(wait.max(1)))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    pub(super) fn close(&self) {
        self.lock().close();
        self.changed.notify_all();
    }
}
