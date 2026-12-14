//! `Notebook` (`session.h`) — a vault opened for headless use (brulion-cli, its MCP server): the
//! vault without the app around it, a [`VaultIndex`] built on first use and kept up to date with
//! the vault's changes, a lock that serialises the writers of the device, and edits written
//! safely next to the app, Syncthing and Nextcloud. It never creates a reminder scheduler, a sync
//! or the app's settings: reminder state ("handled", "missed") and the app's settings stay the
//! app's.
//!
//! Writing ([`Notebook::edit`]): the edit is an intent applied to the file's current text
//! (append a block, set a task's status), never a stale copy of the whole file:
//!
//! 1. read the bytes and hash them (FNV-1a 64, hex — the `hash` brulion-cli shows);
//! 2. apply the edit (pure functions: line endings, a BOM and every other byte stay);
//! 3. write with `Vault::write_text_if_unchanged`: if another program changed the file since step
//!    1, start again at 1 (at most `attempts` times), else report a conflict;
//! 4. the replaced text goes to the device's History first, with the reason given (brulion-cli:
//!    "cli", not throttled, so every agent edit can be undone in the app's version history).
//!
//! A dry run stops after step 2. [`Notebook::lock`] (a lock file in the device state folder,
//! stale locks of dead processes taken over) keeps two command-line processes from interleaving
//! their steps.
//!
//! # The host's part (R7)
//!
//! The file system and the clock are lent (`VaultFs`, `VaultClock`); the vault's events (the
//! watcher's batch timer, the periodic rescan) are the host's: [`Notebook::take_host_events`].
//! The index reads local wall-clock times (reminders, task clocks) in the clock's zone
//! (`VaultClock::time_zone`), as the app's own index does.
//! The index follows the vault's `Changed` events whenever the notebook is used
//! ([`Notebook::sync`], called by [`Notebook::index`] and [`Notebook::edit`]). The index loader's
//! and the cache keeper's threads come from [`NotebookOptions::workers`]; a watch-mode host also
//! drives the keeper's timers ([`Notebook::keeper`]).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_dates::{UiLocale, language_code, ui_locale_or, ui_locales};
use brulion_index::VaultIndex;
use brulion_text::fnv1a64_hex;
use brulion_util::paths;
use brulion_vault::{
    ChangeSource, Vault, VaultClock, VaultEvent, VaultFs, WatcherFactory, WriteOutcome,
};

use crate::follow::apply_changes;
use crate::indexcachekeeper::{IndexCacheKeeper, KeeperPolicy};
use crate::indexloader::{IndexLoader, LoaderOptions, LoaderStats, index_cache_app_identity};
use crate::pool::WorkerPool;
use crate::support::{dialect_config, trimmed};

/// The device-local state folder of a vault (History, LocalStore, the index cache, the command
/// line's lock): "<appDataDir>/vaults/<Vault::id_for_path(vaultRoot)>" — shared by the app
/// (`brulion-app-shell`'s `device_state`) and brulion-cli, which both call this.
pub fn device_state_path(fs: &dyn VaultFs, app_data_dir: &str, vault_root: &str) -> String {
    brulion_qt::clean_path(&format!(
        "{app_data_dir}/vaults/{}",
        Vault::id_for_path(fs, vault_root)
    ))
}

/// Makes the device state folder (when it is missing) and closes it to the device's other users
/// (owner-only), also one an older version left open: the history of every note, the texts a sync
/// merges with and the search index hold the notes, whatever the notebook's own folder allows (one
/// shared with others, a home directory others may read). For the folder Brulion chose
/// ([`device_state_path`]); one the user names (brulion-cli --state-dir) keeps the permissions
/// they gave it. No-op for "". On Windows the profile's access list does it.
pub fn keep_device_state_private(state_dir: &str) {
    if state_dir.is_empty() || std::fs::create_dir_all(state_dir).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(state_dir, std::fs::Permissions::from_mode(0o700));
    }
}

/// The folder name (in the app's data folder) of the documentation notebook the app writes in
/// `language`: "Dokumentacja Brulionu" for "pl", "Brulion-Dokumentation" for "de", "Brulion
/// Documentation" for anything else.
pub fn docs_notebook_folder(language: &str) -> &'static str {
    match ui_locale_or(language) {
        UiLocale::Polish => "Dokumentacja Brulionu",
        UiLocale::German => "Brulion-Dokumentation",
        UiLocale::English => "Brulion Documentation",
    }
}

/// The language (a `ui_locales()` code) of the documentation notebook at `path` — any language's
/// folder in `app_data_dir`, whatever the UI language is now —, "" when `path` is not one of
/// them. The app never starts in it, quick capture never writes to it (brulion-cli neither).
pub fn docs_notebook_language(app_data_dir: &str, path: &str) -> String {
    if app_data_dir.is_empty() || trimmed(path).is_empty() {
        return String::new();
    }
    let clean = brulion_qt::clean_path(trimmed(path));
    for locale in ui_locales() {
        let language = language_code(locale);
        if clean
            == brulion_qt::clean_path(&format!(
                "{app_data_dir}/{}",
                docs_notebook_folder(language)
            ))
        {
            return language.to_owned();
        }
    }
    String::new()
}

/// FNV-1a 64 of a file's bytes as 16 hex digits: the `hash` of `page read`, `--expect-hash`.
pub fn content_hash(bytes: &[u8]) -> String {
    fnv1a64_hex(bytes)
}

/// Text of a note's bytes as the vault reads it (UTF-8, a leading BOM dropped).
pub fn decode_text(bytes: &[u8]) -> String {
    brulion_qt::from_utf8(bytes)
}

/// Why [`Notebook::open`] refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    None,
    Missing,
    NotAFolder,
    Failed,
}

/// How a notebook is opened (`Notebook::Options`).
pub struct NotebookOptions {
    /// Device state folder (History, LocalStore, lock); "" = none (no History).
    pub state_dir: String,
    /// Watch the folder and rescan it every 2 minutes (a long-running process: MCP). The
    /// watcher is the host's: give it in `watcher`.
    pub watch: bool,
    pub watcher: Option<WatcherFactory>,
    /// History reason of the notebook's own writes ("cli"); "" = the ChangeSource's name.
    pub history_reason: String,
    /// Threads the index loader may use (none: everything on the calling thread).
    pub workers: WorkerPool,
    /// Keep the index cache in "<state_dir>/index-cache.bin": read when the index is loaded,
    /// written when the notebook closes after a load that parsed many notes (and in watch mode
    /// after quiet changes). Off without a state folder.
    pub index_cache: bool,
    /// `Vault::set_follows_outside_links`: the app's device setting, so the command line sees and
    /// writes the same files as the app.
    pub follow_outside_links: bool,
    /// The identity of the index cache besides the settings (`LoaderOptions::qt_version`); the
    /// app's version is joined by the clock's time zone ([`index_cache_app_identity`]), as the
    /// app does it.
    pub qt_version: String,
    pub app_version: String,
    /// Is the process with this id alive (a lock file of a dead one is taken over)? `None`:
    /// [`std_process_alive`].
    pub process_alive: Option<Arc<dyn Fn(u32) -> bool + Send + Sync>>,
    /// Where the lock goes without a state folder (`QDir::temp()`); "" = `std::env::temp_dir()`.
    pub temp_dir: String,
}

impl Default for NotebookOptions {
    fn default() -> Self {
        Self {
            state_dir: String::new(),
            watch: false,
            watcher: None,
            history_reason: "cli".into(),
            workers: WorkerPool::default(),
            index_cache: true,
            follow_outside_links: false,
            qt_version: String::new(),
            app_version: String::new(),
            process_alive: None,
            temp_dir: String::new(),
        }
    }
}

impl std::fmt::Debug for NotebookOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotebookOptions")
            .field("state_dir", &self.state_dir)
            .field("watch", &self.watch)
            .finish_non_exhaustive()
    }
}

/// Is the process `pid` alive: on Linux its `/proc` entry is there; elsewhere assumed.
pub fn std_process_alive(pid: u32) -> bool {
    if cfg!(target_os = "linux") {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    } else {
        true
    }
}

/// The file as it is on disk now ([`Notebook::read`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    pub exists: bool,
    pub bytes: Vec<u8>,
    /// `decode_text(bytes)`.
    pub text: String,
    /// `content_hash(bytes)`; "" when missing.
    pub hash: String,
    pub valid_utf8: bool,
    /// Why a file that is there could not be read (permissions, an I/O error, over the read
    /// limit): it is then not `exists` and has no text, yet it is not missing either — nothing
    /// may be created or written over it. `None` for a file read and for one not there.
    pub read_error: Option<String>,
}

impl Default for Current {
    fn default() -> Self {
        Self {
            exists: false,
            bytes: Vec::new(),
            text: String::new(),
            hash: String::new(),
            valid_utf8: true,
            read_error: None,
        }
    }
}

/// What [`Notebook::edit`] is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteOptions {
    /// Refuse unless the file's hash is this (HashMismatch).
    pub expect_hash: String,
    /// Compute, write nothing.
    pub dry_run: bool,
    /// A missing file is created (else NotFound).
    pub may_create: bool,
    /// What a missing file starts from (`may_create`): the edit is applied to it (a daily note's
    /// template, `new_journal_text`), so a dry run shows the file as it would be created.
    pub initial_text: String,
    /// Tries when other programs keep changing the file.
    pub attempts: usize,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self {
            expect_hash: String::new(),
            dry_run: false,
            may_create: false,
            initial_text: String::new(),
            attempts: 3,
        }
    }
}

/// How an edit ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WriteStatus {
    /// The new text is in the file.
    Written,
    /// The edit changed nothing: nothing written.
    Unchanged,
    /// Computed only.
    DryRun,
    /// The edit refused (its own reason).
    Refused,
    /// The file does not exist (and `may_create` is off).
    NotFound,
    /// `expect_hash` differs from the file's hash.
    HashMismatch,
    /// Other programs changed the file on every attempt.
    Conflict,
    /// Not valid UTF-8: rewriting it would change bytes the edit never touched.
    Encoding,
    /// I/O error (`error`).
    #[default]
    Failed,
}

/// [`Notebook::edit`]'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WriteResult {
    pub status: WriteStatus,
    pub path: String,
    pub created: bool,
    /// "" for a missing file.
    pub hash_before: String,
    pub hash_after: String,
    /// The file's text the edit was applied to ("" for a new file).
    pub before: String,
    /// What the edit made of it.
    pub after: String,
    pub error: String,
}

impl WriteResult {
    pub fn ok(&self) -> bool {
        matches!(
            self.status,
            WriteStatus::Written | WriteStatus::Unchanged | WriteStatus::DryRun
        )
    }
}

/// The device's write lock ([`Notebook::lock`]): released when dropped.
pub struct NotebookLock {
    fs: Arc<dyn VaultFs>,
    path: String,
}

impl std::fmt::Debug for NotebookLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotebookLock")
            .field("path", &self.path)
            .finish()
    }
}

impl Drop for NotebookLock {
    fn drop(&mut self) {
        self.fs.remove_file(&self.path);
    }
}

/// The edit: the current text (`initial_text` for a missing file) and whether the file exists →
/// the new text; `None` refuses.
pub type Edit<'a> = &'a mut dyn FnMut(&str, bool) -> Option<String>;

/// Called right before each write attempt (tests: another writer may change the file there).
pub type BeforeWrite = Box<dyn FnMut(&str, usize)>;

/// A vault opened for headless use (see the module's comment).
pub struct Notebook {
    vault: Option<Vault>,
    fs: Arc<dyn VaultFs>,
    index: Option<VaultIndex>,
    /// The local zone of the host's clock: the index reads reminders and task clocks in it.
    time_zone: jiff::tz::TimeZone,
    state_dir: String,
    workers: WorkerPool,
    index_stats: LoaderStats,
    index_cache: bool,
    cache_min_notes: usize,
    watch: bool,
    keeper: Option<IndexCacheKeeper>,
    before_write: Option<BeforeWrite>,
    host_events: Vec<VaultEvent>,
    qt_version: String,
    app_version: String,
    process_alive: Arc<dyn Fn(u32) -> bool + Send + Sync>,
    temp_dir: String,
}

impl std::fmt::Debug for Notebook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Notebook")
            .field("root", &self.vault.as_ref().map_or("", Vault::root_path))
            .field("has_index", &self.index.is_some())
            .finish_non_exhaustive()
    }
}

impl Notebook {
    /// Open the vault folder `root`. Unlike `Vault::open` a missing folder is never created
    /// (Missing), and a file is refused (NotAFolder). The error is the English text.
    pub fn open(
        root: &str,
        options: NotebookOptions,
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn VaultClock>,
    ) -> Result<Notebook, (OpenError, String)> {
        let clean = brulion_qt::clean_path(root);
        let meta = if trimmed(root).is_empty() {
            None
        } else {
            fs.metadata(&clean).filter(|m| m.exists())
        };
        // Vault::open would create a missing folder: a mistyped path must not become a notebook.
        let Some(meta) = meta else {
            return Err((OpenError::Missing, format!("No notebook folder at {clean}")));
        };
        if !meta.is_dir() {
            return Err((OpenError::NotAFolder, format!("{clean} is not a folder")));
        }
        let time_zone = clock.time_zone();
        let mut vault = Vault::new(&clean, &options.state_dir, fs.clone(), clock);
        vault.set_follows_outside_links(options.follow_outside_links);
        vault.set_history_reason(&options.history_reason);
        if let Some(history) = vault.history() {
            // Every replaced text is kept: an agent's edits can be undone one by one.
            let mut policy = history.policy();
            policy.throttle_seconds = 0;
            history.set_policy(policy);
        }
        if options.watch
            && let Some(factory) = options.watcher
        {
            vault.set_watcher_factory(factory);
        }
        if let Err(error) = vault.open() {
            return Err((OpenError::Failed, error));
        }
        if options.watch {
            vault.start_watching();
            vault.set_rescan_interval(120 * 1000);
        }
        let host_events = vault.take_events();
        Ok(Notebook {
            vault: Some(vault),
            fs,
            index: None,
            time_zone,
            state_dir: options.state_dir,
            workers: options.workers,
            index_stats: LoaderStats::default(),
            index_cache: options.index_cache,
            cache_min_notes: 200,
            watch: options.watch,
            keeper: None,
            before_write: None,
            host_events,
            qt_version: options.qt_version,
            app_version: options.app_version,
            process_alive: options
                .process_alive
                .unwrap_or_else(|| Arc::new(std_process_alive)),
            temp_dir: options.temp_dir,
        })
    }

    fn v(&self) -> &Vault {
        self.vault.as_ref().expect("notebook vault present")
    }

    fn v_mut(&mut self) -> &mut Vault {
        self.vault.as_mut().expect("notebook vault present")
    }

    /// The vault. The index follows its changes at the next [`Self::index`] or [`Self::sync`].
    pub fn vault(&mut self) -> &mut Vault {
        self.v_mut()
    }

    pub fn root(&self) -> &str {
        self.v().root_path()
    }

    pub fn state_dir(&self) -> &str {
        &self.state_dir
    }

    /// The vault's events that are the host's (timers, scan status) since the last call; the
    /// changes and the config go to the index ([`Self::sync`]).
    pub fn take_host_events(&mut self) -> Vec<VaultEvent> {
        self.sync();
        std::mem::take(&mut self.host_events)
    }

    /// Delivers the vault's events since the last call: its changes and its config to the index,
    /// if there is one.
    pub fn sync(&mut self) {
        let events = self.v_mut().take_events();
        for event in events {
            match event {
                VaultEvent::Changed { changes, .. } => {
                    if let (Some(vault), Some(index)) = (self.vault.as_mut(), self.index.as_mut()) {
                        apply_changes(vault, index, &changes);
                    }
                }
                VaultEvent::ConfigChanged => {
                    if let (Some(vault), Some(index)) = (self.vault.as_ref(), self.index.as_mut()) {
                        index.set_config(dialect_config(vault.config()));
                    }
                }
                other => self.host_events.push(other),
            }
        }
    }

    /// The index cache file ("" when none is kept: no state folder, or the cache off).
    pub fn index_cache_path(&self) -> String {
        if !self.index_cache || self.state_dir.is_empty() {
            return String::new();
        }
        format!("{}/index-cache.bin", self.state_dir)
    }

    /// Tests: the smallest notebook that gets an index cache (default 200 notes).
    pub fn set_index_cache_min_notes(&mut self, notes: usize) {
        self.cache_min_notes = notes;
    }

    /// Whether the index was built already.
    pub fn has_index(&self) -> bool {
        self.index.is_some()
    }

    /// How [`Self::index`] loaded the index (empty before the first call).
    pub fn index_stats(&self) -> LoaderStats {
        self.index_stats.clone()
    }

    /// The cache keeper of a watch-mode notebook (the host drives its timers).
    pub fn keeper(&mut self) -> Option<&mut IndexCacheKeeper> {
        self.keeper.as_mut()
    }

    /// The index of every note and attachment, read from the disk on first use and kept up to
    /// date with the vault's changes from then on.
    pub fn index(&mut self) -> &mut VaultIndex {
        if self.index.is_none() {
            self.load_index();
        }
        self.sync();
        self.index.get_or_insert_with(VaultIndex::default)
    }

    /// The vault and the index together (a command that plans with the index and writes through
    /// the vault: `relocation_impact(vault, Some(index), …)`). The index is loaded as by
    /// [`Self::index`]; the C++ hands out two pointers, Rust's borrow needs both at once.
    pub fn vault_and_index(&mut self) -> (&mut Vault, &mut VaultIndex) {
        if self.index.is_none() {
            self.load_index();
        }
        self.sync();
        (
            self.vault.as_mut().expect("notebook vault present"),
            self.index.get_or_insert_with(VaultIndex::default),
        )
    }

    /// Temporarily lends the vault and the index as `Rc<RefCell<…>>` to `f` (for single-threaded
    /// callers such as `brulion_extensions::NotebookHost`). Every clone of either `Rc` must be
    /// dropped before `f` returns; the vault and the index are moved back into the notebook
    /// afterwards.
    pub fn with_shared_parts<R>(
        &mut self,
        f: impl FnOnce(Rc<RefCell<Vault>>, Rc<RefCell<VaultIndex>>) -> R,
    ) -> R {
        if self.index.is_none() {
            self.load_index();
        }
        self.sync();
        let vault = self.vault.take().expect("notebook vault present");
        let index = self.index.take().unwrap_or_default();
        let v_rc = Rc::new(RefCell::new(vault));
        let i_rc = Rc::new(RefCell::new(index));
        let out = f(Rc::clone(&v_rc), Rc::clone(&i_rc));
        self.vault = Some(
            Rc::try_unwrap(v_rc)
                .expect("shared vault must not outlive with_shared_parts")
                .into_inner(),
        );
        self.index = Some(
            Rc::try_unwrap(i_rc)
                .expect("shared index must not outlive with_shared_parts")
                .into_inner(),
        );
        out
    }

    fn load_index(&mut self) {
        let config = dialect_config(self.v().config());
        let first_folder = self.v().config().journals_folder.clone();
        let mut index = VaultIndex::new(config);
        // Before any note is read: reminders and task clocks are local wall-clock times, so the
        // index reads them in the host's zone (a window asked for in local time is cut in it).
        index.set_time_zone(self.time_zone.clone());
        // The cache is the app's too (one device state folder): both name the version and the
        // zone the same way, so each reads what the other wrote.
        let identity_app = index_cache_app_identity(&self.app_version, &self.time_zone);
        let options = LoaderOptions {
            first_folder,
            cache_path: self.index_cache_path(),
            qt_version: self.qt_version.clone(),
            app_version: identity_app.clone(),
            ..LoaderOptions::default()
        };
        let cache_path = options.cache_path.clone();
        let mut loader = IndexLoader::new(self.workers.clone(), options);
        let vault = self.vault.as_mut().expect("notebook vault present");
        let files = vault.files();
        loader.start(vault, &mut index, &files);
        loader.finish(vault, &mut index);
        self.index_stats = loader.stats(vault);
        if !self.index_cache && !self.state_dir.is_empty() {
            self.index_stats.cache = "disabled".into();
        }
        if !cache_path.is_empty() {
            let policy = KeeperPolicy {
                min_notes: self.cache_min_notes,
                qt_version: self.qt_version.clone(),
                app_version: identity_app,
                ..KeeperPolicy::default()
            };
            let mut keeper = IndexCacheKeeper::new(self.workers.clone(), &cache_path, policy, None);
            // Watch mode (MCP): saved after changes as in the app (at the latest max_dirty_ms
            // after the first); else at close.
            if self.watch {
                keeper.loaded(&index, &self.index_stats);
            }
            self.keeper = Some(keeper);
        }
        self.index = Some(index);
    }

    /// Take the device's write lock ("<state_dir>/cli.lock", else one in the temp folder named by
    /// the vault id), waiting at most `timeout_ms` (negative: for ever); `Err` (the English
    /// text) when it cannot be had. The lock is released when the returned object is dropped.
    pub fn lock(&self, timeout_ms: i64) -> Result<NotebookLock, String> {
        let file = if self.state_dir.is_empty() {
            let temp = if self.temp_dir.is_empty() {
                std::env::temp_dir().to_string_lossy().replace('\\', "/")
            } else {
                self.temp_dir.clone()
            };
            format!("{temp}/brulion-cli-{}.lock", self.v().id())
        } else {
            self.fs.create_dir_all(&self.state_dir);
            format!("{}/cli.lock", self.state_dir)
        };
        let started = self.fs.monotonic_ns();
        loop {
            match self.fs.create_new(&file) {
                Ok(mut writer) => {
                    use std::io::Write;
                    let _ = writeln!(writer, "{}\nbrulion-cli", std::process::id());
                    let _ = writer.flush();
                    drop(writer);
                    return Ok(NotebookLock {
                        fs: self.fs.clone(),
                        path: file,
                    });
                }
                Err(e) if e.exists => {
                    // A lock is never taken over by age (a long command), only when its process
                    // is gone.
                    let owner = self
                        .fs
                        .read(&file, 4096)
                        .ok()
                        .flatten()
                        .and_then(|b| {
                            String::from_utf8_lossy(&b)
                                .lines()
                                .next()
                                .map(str::to_owned)
                        })
                        .and_then(|l| l.trim().parse::<u32>().ok());
                    if let Some(pid) = owner
                        && !(self.process_alive)(pid)
                        && self.fs.remove_file(&file)
                    {
                        continue;
                    }
                }
                Err(_) => {
                    return Err(format!("Cannot create the lock file {file}"));
                }
            }
            let waited = i64::try_from(self.fs.monotonic_ns().saturating_sub(started) / 1_000_000)
                .unwrap_or(i64::MAX);
            if timeout_ms >= 0 && waited >= timeout_ms {
                break;
            }
            self.fs.sleep_ms(10);
        }
        Err(format!("Another brulion-cli process holds {file}"))
    }

    /// The file as it is on disk now. Never through a link: a link to a file, or a file in a
    /// linked folder the vault does not follow, is not the notebook's (`Vault::reaches`) — it may
    /// lead anywhere on the disk — and is read as missing, as the vault itself reads it. A file
    /// that is there and cannot be read is not missing: `Current::read_error` says why.
    pub fn read(&self, raw_path: &str) -> Current {
        let path = paths::normalize(raw_path);
        let absolute = self.v().absolute_path(&path);
        let mut out = Current::default();
        if !self.v().reaches(&path) || !self.fs.metadata(&absolute).is_some_and(|m| m.is_file()) {
            return out;
        }
        let bytes = match self.fs.read(&absolute, 1 << 31) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                out.read_error = Some("too large".into());
                return out;
            }
            Err(error) => {
                out.read_error = Some(error);
                return out;
            }
        };
        out.exists = true;
        out.text = decode_text(&bytes);
        out.hash = content_hash(&bytes);
        // Invalid UTF-8 would come back as U+FFFD: the round trip tells.
        let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        out.valid_utf8 = std::str::from_utf8(body).is_ok();
        out.bytes = bytes;
        out
    }

    /// Tests: called right before each write attempt (another writer may change the file there).
    pub fn set_before_write(&mut self, hook: Option<BeforeWrite>) {
        self.before_write = hook;
    }

    /// Apply `edit` to `raw_path` as described in the module's comment.
    pub fn edit(&mut self, raw_path: &str, edit: Edit<'_>, options: &WriteOptions) -> WriteResult {
        let mut out = WriteResult::default();
        let path = paths::normalize(raw_path);
        out.path = path.clone();
        if path.is_empty() {
            out.error = "No notebook is open".into();
            return out;
        }
        let attempts = options.attempts.max(1);
        for attempt in 0..attempts {
            let current = self.read(&path);
            // A note that is there and cannot be read is neither missing nor empty: nothing is
            // created over it, written into it or compared with it.
            if let Some(error) = &current.read_error {
                out.status = WriteStatus::Failed;
                out.error = format!("Cannot read {path}: {error}");
                return out;
            }
            if !current.exists && !options.may_create {
                out.status = WriteStatus::NotFound;
                return out;
            }
            // A link in the way (read() gives nothing for one): nothing is created over it, as the
            // vault writes nothing through it.
            if !current.exists && !self.v().reaches(&path) {
                out.status = WriteStatus::Failed;
                out.error = format!("Cannot write {path}: links are not followed");
                return out;
            }
            if current.exists && !current.valid_utf8 {
                out.status = WriteStatus::Encoding;
                return out;
            }
            out.hash_before = current.hash.clone();
            if !options.expect_hash.is_empty() && options.expect_hash != current.hash {
                out.status = WriteStatus::HashMismatch;
                return out;
            }
            let start = if current.exists {
                current.text.as_str()
            } else {
                options.initial_text.as_str()
            };
            let Some(next) = edit(start, current.exists) else {
                out.status = WriteStatus::Refused;
                return out;
            };
            out.before = current.text.clone();
            out.after = next.clone();
            if current.exists && next == current.text {
                out.status = WriteStatus::Unchanged;
                out.hash_after = current.hash;
                return out;
            }
            if options.dry_run {
                out.status = WriteStatus::DryRun;
                out.created = !current.exists;
                return out;
            }
            if let Some(hook) = self.before_write.as_mut() {
                hook(&path, attempt);
            }
            // A file that appeared meanwhile is "changed" too: its text is not the empty expected
            // one.
            let absolute = self.v().absolute_path(&path);
            if !current.exists && self.fs.metadata(&absolute).is_some_and(|m| m.exists()) {
                continue;
            }
            match self.v_mut().write_text_if_unchanged(
                &path,
                &next,
                &current.text,
                ChangeSource::User,
            ) {
                WriteOutcome::Written => {
                    out.status = WriteStatus::Written;
                    out.created = !current.exists;
                    out.hash_after = self.read(&path).hash;
                    self.sync();
                    return out;
                }
                // Another program wrote it: apply the edit to its text.
                WriteOutcome::Changed => continue,
                WriteOutcome::Failed => {
                    out.status = WriteStatus::Failed;
                    out.error = self.v().error_string().to_owned();
                    return out;
                }
            }
        }
        out.status = WriteStatus::Conflict;
        self.sync();
        out
    }
}

impl Drop for Notebook {
    fn drop(&mut self) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        vault.stop_watching();
        // A command that loaded the index by parsing many notes leaves the cache for the next one
        // (repeated calls of an agent do not rewrite it every time).
        if let (Some(keeper), Some(index)) = (self.keeper.as_mut(), self.index.as_mut()) {
            let notes = self
                .index_stats
                .total
                .saturating_sub(self.index_stats.attachments);
            let no_cache = self.index_stats.cache != "used";
            let many_parsed = self.index_stats.parsed >= std::cmp::max(50, notes / 50);
            if no_cache || many_parsed || keeper.is_dirty() {
                keeper.save_now(vault, index);
            }
        }
    }
}
