//! [`Vault`]: construction, cached state, reading, writing and the vault config (`vault.cpp`).
//! See `scan.rs` (listing, diffing, watching), `moves.rs` (rename, trash) and `writes.rs` (the
//! writes whose work runs on the host's writer).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use brulion_qtjson::Object;
use brulion_util::paths;

use crate::config::{
    CHATS_FOLDER, COMMENTS_FOLDER, NOTEBOOK_SETTINGS_FILES, ParsedVaultConfig, VAULT_CONFIG_PATH,
    VaultConfig, is_chat_data_file, is_config_conflict_copy, is_notebook_data_file,
    is_notebook_settings_file, parse_vault_config, same_vault_config, serialize_vault_config,
};
use crate::contentcache::ContentCache;
use crate::fs::{VaultClock, VaultFs, VaultWatcher, local_time};
use crate::history::History;
use crate::localstore::LocalStore;
use crate::obsidian::{
    OBSIDIAN_APP_PATH, OBSIDIAN_CORE_PLUGINS_PATH, OBSIDIAN_DAILY_NOTES_PATH,
    OBSIDIAN_TEMPLATES_PATH, ObsidianVaultFiles, adopt_obsidian_settings,
    obsidian_adoption_depends_on,
};
use crate::scan::{DiskListing, ScanScope};
use crate::settingsnote;
use crate::types::{
    ChangeSource, ChangeType, FileStat, VaultChange, VaultPath, change_source_name, qstring_cmp,
};
use crate::util::{self, ContentRead, ReadMark, UTF8_BOM};
use crate::writes::WriteJob;

/// ".trash" — the folder that receives deleted files.
pub const TRASH_FOLDER: &str = ".trash";

/// Text files up to this size are re-read before every overwrite, to catch changes that left size
/// and modification time alone (coarse timestamps: FAT, network mounts).
const VERIFY_BYTES: i64 = 1024 * 1024;
/// `.brulion/config.json` larger than this is not read.
pub(crate) const MAX_CONFIG_BYTES: i64 = 1024 * 1024;
/// `read_text()`, `read_binary()` and `read_detached()` fail for larger files.
pub const MAX_READ_BYTES: i64 = 1 << 30;

/// Result of [`Vault::write_text_if_unchanged`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOutcome {
    /// Written (or nothing to write: the file already held the new text).
    Written,
    /// The file holds other text than expected: nothing written, the change taken in.
    Changed,
    /// I/O error or no usable vault ([`Vault::error_string`]).
    Failed,
}

/// Whether the last scan could see the whole vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScanState {
    #[default]
    Ok,
    /// The vault folder is gone (unmounted SD card, removed folder).
    RootMissing,
    /// The folder lies on another storage than at open() (empty mount point).
    StorageChanged,
    /// Some folders could not be listed; their content was left alone.
    Unreadable,
}

/// [`Vault::scan_status`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VaultScanStatus {
    pub state: ScanState,
    /// Unreadable: sorted; "" = the vault folder itself.
    pub unreadable_folders: Vec<VaultPath>,
    /// English details for logs ("" when Ok).
    pub message: String,
}

impl VaultScanStatus {
    pub fn is_ok(&self) -> bool {
        self.state == ScanState::Ok
    }
}

/// A text file read away from the vault's thread ([`Vault::read_detached`]).
#[derive(Debug, Clone, Default)]
pub struct DetachedRead {
    /// Normalized.
    pub path: VaultPath,
    pub ok: bool,
    /// `util::is_tracked(path)`: `adopt_read()` takes only such a read in.
    pub tracked: bool,
    /// `text` encodes back to `bytes` (a BOM aside): cached as the text.
    pub text_encodes_back: bool,
    /// Taken right before reading.
    pub stat_before: Option<FileStat>,
    pub bytes: Vec<u8>,
    /// FNV-1a 64 of the bytes (hex).
    pub hash: String,
    /// UTF-8 decoded, a BOM dropped.
    pub text: Arc<str>,
    /// Why, when !ok (the "%2" of "Cannot read %1: %2").
    pub error: String,
}

/// Where a trashed file or folder came from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrashInfo {
    /// Empty when it cannot be determined.
    pub original: VaultPath,
    /// ms since the epoch; `None` when unknown (deleted on another device).
    pub deleted_at_ms: Option<i64>,
}

/// The vault's timers, run by the host (R7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Timer {
    /// Single-shot: the watcher's batch ([`Vault::process_pending_events`] when it fires).
    Batch,
    /// Repeating: [`Vault::rescan`].
    Rescan,
    /// Single-shot: a watcher batch waited for writes in flight long enough.
    WriteWait,
}

/// What happened, for the host — the C++'s signals and callbacks, in their order.
#[derive(Debug, Clone, PartialEq)]
pub enum VaultEvent {
    /// Tracked files changed; `ticket`: the async write whose changes these are (the C++'s
    /// `reportingWrite()` while `changed()` reports them), 0 otherwise.
    Changed {
        changes: Vec<VaultChange>,
        ticket: u64,
    },
    /// `config()` or `config_adopted_from_obsidian()` changed.
    ConfigChanged,
    /// `scan_status()` changed.
    ScanStatusChanged,
    /// An async write's outcome (its `done`), right before the `Changed` reporting it; `error`:
    /// `errorString()` for a failure.
    WriteDone {
        ticket: u64,
        outcome: WriteOutcome,
        error: String,
    },
    /// Start (or restart) `timer`: after `ms` (single-shot), or every `ms` (Rescan).
    StartTimer {
        timer: Timer,
        ms: i32,
    },
    StopTimer {
        timer: Timer,
    },
}

/// Obsidian's settings files as last read and the problems reading them.
#[derive(Debug, Clone, Default)]
pub(crate) struct ObsidianRead {
    pub files: ObsidianVaultFiles,
    pub warnings: Vec<String>,
}

/// The text an async write wrote ([`Vault::holds_text`]).
#[derive(Debug, Clone)]
pub(crate) struct OwnText {
    pub path: VaultPath,
    pub text: Arc<str>,
    pub hash: String,
}

pub type BeforeRenameHook = Arc<dyn Fn(&str) + Send + Sync>;
/// Runs a job on the host's writer thread (one at a time, in order).
pub type WriteExecutor = Box<dyn Fn(Box<dyn FnOnce() + Send>) + Send>;
/// Told (on any thread) that a write finished: the host then calls
/// [`Vault::merge_finished_writes`] on the vault's thread.
pub type WriteWaker = Arc<dyn Fn() + Send + Sync>;
/// Makes the watcher when watching starts.
pub type WatcherFactory = Box<dyn FnMut() -> Box<dyn VaultWatcher> + Send>;
/// The storage identity of an absolute folder path.
pub type StorageProbe = Box<dyn Fn(&str) -> String + Send>;

/// One vault folder: Brulion's view of a folder of notes. Everything is synchronous on the
/// owner's thread except [`Vault::write_text_if_unchanged_async`], whose work runs on the host's
/// writer. What the C++ signals is queued as [`VaultEvent`]s ([`Vault::take_events`]).
pub struct Vault {
    pub(crate) fs: Arc<dyn VaultFs>,
    pub(crate) clock: Arc<dyn VaultClock>,
    /// Absolute, clean.
    pub(crate) root: String,
    /// root + "/" (just "/" for the file system root).
    pub(crate) root_prefix: String,
    pub(crate) state_path: String,
    pub(crate) id: String,
    /// Root with symlinks resolved (set by open()).
    pub(crate) canonical_root: String,
    /// Storage identity of the root at open() ("" = unknown).
    pub(crate) storage_id: String,
    pub(crate) follow_outside_links: bool,
    pub(crate) outside_links_skipped: bool,
    /// Files on the disk that could not be read when they changed or appeared, so the vault does
    /// not list them; since the last whole scan.
    pub(crate) not_opened: BTreeSet<VaultPath>,
    pub(crate) scan_status: VaultScanStatus,
    /// Monotonic ns of the last successful require_storage() check.
    pub(crate) storage_checked: Option<u64>,
    pub(crate) is_open: bool,
    pub(crate) error: String,
    pub(crate) history_reason: String,
    pub(crate) storage_probe: Option<StorageProbe>,

    // Known entries. Every tracked ancestor of a known file is a known folder.
    pub(crate) files: HashMap<VaultPath, FileStat>,
    pub(crate) dirs: HashMap<VaultPath, FileStat>,
    /// Lower-cased paths of files + folders (multiset).
    pub(crate) lower_counts: HashMap<String, i32>,
    /// Vault path → on-disk relative path where they differ.
    pub(crate) disk_names: HashMap<VaultPath, String>,
    /// FNV-1a of the content as last seen (read/written).
    pub(crate) hashes: HashMap<VaultPath, String>,
    pub(crate) contents: ContentCache,
    pub(crate) bom_paths: HashSet<VaultPath>,
    pub(crate) stale_content: HashSet<VaultPath>,
    pub(crate) unsettled: HashMap<VaultPath, i64>,
    pub(crate) child_files: HashMap<VaultPath, HashSet<VaultPath>>,
    pub(crate) child_dirs: HashMap<VaultPath, HashSet<VaultPath>>,
    /// Tracked, non-ignored encrypted note paths (`.mdenc`, `.encrypted`, any case) so encrypted
    /// collision checks stay O(E) without rebuilding `sorted_files` after every write.
    pub(crate) encrypted_files: BTreeSet<VaultPath>,
    pub(crate) sorted_files: RefCell<Option<Vec<FileStat>>>,
    pub(crate) sorted_markdown: RefCell<Option<Vec<FileStat>>>,
    pub(crate) sorted_dirs: RefCell<Option<Vec<FileStat>>>,
    pub(crate) folder_stamps: HashMap<VaultPath, i64>,
    /// Folder → when the echo of an own write into it is no longer expected (ms of the echo clock).
    pub(crate) own_echoes: HashMap<VaultPath, i64>,
    pub(crate) echo_clock_start: Option<u64>,
    pub(crate) fine_clock_folders: HashSet<VaultPath>,
    pub(crate) coarse_folder_times: bool,
    pub(crate) listed_folder_count: Cell<i64>,

    pub(crate) config: VaultConfig,
    pub(crate) raw_config: Object,
    pub(crate) config_warnings: Vec<String>,
    pub(crate) config_from_obsidian: Vec<String>,
    pub(crate) settings_note_path: String,
    pub(crate) settings_note_text: String,
    pub(crate) obsidian_files: Option<ObsidianRead>,

    pub(crate) history: Option<Arc<History>>,
    /// Whether what others changed or deleted goes into the history
    /// ([`Self::leave_outside_changes_to_another`]).
    pub(crate) snapshots_outside_changes: bool,
    pub(crate) store: LocalStore,

    // Watching
    pub(crate) watcher: Option<Box<dyn VaultWatcher>>,
    pub(crate) watcher_factory: Option<WatcherFactory>,
    pub(crate) watch_requested: bool,
    pub(crate) file_watches: Vec<VaultPath>,
    pub(crate) pending_dirs: HashSet<VaultPath>,
    pub(crate) pending_files: HashSet<VaultPath>,
    pub(crate) batch_active: bool,
    pub(crate) batch_interval_ms: i32,
    pub(crate) write_wait_active: bool,

    // Writes on the writer
    pub(crate) write_executor: Option<WriteExecutor>,
    pub(crate) write_waker: Option<WriteWaker>,
    pub(crate) writes: VecDeque<Arc<WriteJob>>,
    pub(crate) next_ticket: u64,
    pub(crate) generation: u64,
    pub(crate) reporting: Vec<u64>,
    /// Monotonic ns since when a watcher batch waits for writes.
    pub(crate) batch_deferred: Option<u64>,
    pub(crate) before_rename_hook: Option<BeforeRenameHook>,
    pub(crate) own_texts: VecDeque<OwnText>,

    pub(crate) events: Vec<VaultEvent>,
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vault")
            .field("root", &self.root)
            .field("is_open", &self.is_open)
            .field("files", &self.files.len())
            .field("dirs", &self.dirs.len())
            .finish_non_exhaustive()
    }
}

/// `QDir::cleanPath()` of an absolute path ("" stays "").
fn clean_absolute(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    brulion_qt::clean_path(&path.replace('\\', "/"))
}

fn with_trailing_slash(path: &str) -> String {
    if path.ends_with('/') {
        path.to_string()
    } else {
        format!("{path}/")
    }
}

/// The on-disk spelling of the segments of `rel` after its first `depth` ones, with the leading
/// "/"; empty when `rel` has no more segments.
pub(crate) fn disk_suffix(rel: &str, depth: usize) -> String {
    let mut pos: Option<usize> = None;
    for _ in 0..depth {
        let from = pos.map_or(0, |p| p + 1);
        match rel[from..].find('/') {
            Some(i) => pos = Some(from + i),
            None => return String::new(),
        }
    }
    match pos {
        Some(p) => rel[p..].to_string(),
        None => rel.to_string(),
    }
}

/// Replaces the entry of `stat.path` in `sorted` (sorted by path) with `stat`; false when it is
/// not there.
fn replace_sorted(sorted: &mut [FileStat], stat: &FileStat) -> bool {
    match sorted.binary_search_by(|s| qstring_cmp(&s.path, &stat.path)) {
        Ok(i) => {
            sorted[i] = stat.clone();
            true
        }
        Err(_) => false,
    }
}

fn add_child(children: &mut HashMap<VaultPath, HashSet<VaultPath>>, path: &str) {
    children
        .entry(paths::dirname(path).to_string())
        .or_default()
        .insert(path.to_string());
}

fn remove_child(children: &mut HashMap<VaultPath, HashSet<VaultPath>>, path: &str) {
    let dir = paths::dirname(path);
    if let Some(set) = children.get_mut(dir)
        && set.remove(path)
        && set.is_empty()
    {
        children.remove(dir);
    }
}

/// `path` equals `dir` or lies inside it (absolute file system paths).
pub(crate) fn fs_within(path: &str, dir: &str) -> bool {
    if dir.ends_with('/') {
        return path.starts_with(dir);
    }
    path == dir
        || (path.len() > dir.len() && path.as_bytes()[dir.len()] == b'/' && path.starts_with(dir))
}

/// Stat of a file system entry under the vault path `path`.
pub(crate) fn stat_of(meta: &crate::fs::Meta, path: &str) -> FileStat {
    let t = meta.target.as_ref();
    let is_dir = meta.is_dir();
    FileStat {
        path: path.to_string(),
        is_dir,
        size: if is_dir { 0 } else { t.map_or(0, |t| t.size) },
        mtime: t.map_or(0, |t| t.mtime_ms),
    }
}

/// Same kind, and for files the same size and modification time.
pub(crate) fn same_stat(a: &FileStat, b: &FileStat) -> bool {
    a.is_dir == b.is_dir && (a.is_dir || (a.size == b.size && a.mtime == b.mtime))
}

/// `QString::toLower()`.
pub(crate) fn lower(s: &str) -> String {
    brulion_util::unicode::to_lower(s)
}

/// `%1`, `%2`, … of a message (English source text; the bridge translates).
pub(crate) fn tr(message: &str, args: &[&str]) -> String {
    let mut out = message.to_string();
    for (i, arg) in args.iter().enumerate().rev() {
        out = out.replace(&format!("%{}", i + 1), arg);
    }
    out
}

impl Vault {
    /// `root`: the vault folder (absolute). `device_state`: this vault's AppData folder (History
    /// in `<dir>/history`, LocalStore in `<dir>/store.json`); "" for none (no History, an
    /// in-memory LocalStore).
    pub fn new(
        root: &str,
        device_state: &str,
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn VaultClock>,
    ) -> Self {
        let root = clean_absolute(root);
        let root_prefix = with_trailing_slash(&root);
        let state_path = clean_absolute(device_state);
        let history = (!state_path.is_empty()).then(|| {
            Arc::new(History::new(
                fs.clone(),
                clock.clone(),
                &format!("{state_path}/history"),
            ))
        });
        let store_path = if state_path.is_empty() {
            String::new()
        } else {
            format!("{state_path}/store.json")
        };
        let store = LocalStore::new(fs.clone(), &store_path);
        let id = if root.is_empty() {
            String::new()
        } else {
            Self::id_for_path(fs.as_ref(), &root)
        };
        Self {
            fs,
            clock,
            root,
            root_prefix,
            state_path,
            id,
            canonical_root: String::new(),
            storage_id: String::new(),
            follow_outside_links: false,
            outside_links_skipped: false,
            not_opened: BTreeSet::new(),
            scan_status: VaultScanStatus::default(),
            storage_checked: None,
            is_open: false,
            error: String::new(),
            history_reason: String::new(),
            storage_probe: None,
            files: HashMap::new(),
            dirs: HashMap::new(),
            lower_counts: HashMap::new(),
            disk_names: HashMap::new(),
            hashes: HashMap::new(),
            contents: ContentCache::default(),
            bom_paths: HashSet::new(),
            stale_content: HashSet::new(),
            unsettled: HashMap::new(),
            child_files: HashMap::new(),
            child_dirs: HashMap::new(),
            encrypted_files: BTreeSet::new(),
            sorted_files: RefCell::new(None),
            sorted_markdown: RefCell::new(None),
            sorted_dirs: RefCell::new(None),
            folder_stamps: HashMap::new(),
            own_echoes: HashMap::new(),
            echo_clock_start: None,
            fine_clock_folders: HashSet::new(),
            coarse_folder_times: false,
            listed_folder_count: Cell::new(0),
            config: VaultConfig::default(),
            raw_config: Object::new(),
            config_warnings: Vec::new(),
            config_from_obsidian: Vec::new(),
            settings_note_path: String::new(),
            settings_note_text: String::new(),
            obsidian_files: None,
            history,
            snapshots_outside_changes: true,
            store,
            watcher: None,
            watcher_factory: None,
            watch_requested: false,
            file_watches: Vec::new(),
            pending_dirs: HashSet::new(),
            pending_files: HashSet::new(),
            batch_active: false,
            batch_interval_ms: 50,
            write_wait_active: false,
            write_executor: None,
            write_waker: None,
            writes: VecDeque::new(),
            next_ticket: 0,
            generation: 0,
            reporting: Vec::new(),
            batch_deferred: None,
            before_rename_hook: None,
            own_texts: VecDeque::new(),
            events: Vec::new(),
        }
    }

    /// Stable id of a vault folder: FNV-1a 64 (hex) of its canonical path. For a folder that does
    /// not exist yet: the canonical path of its nearest existing ancestor plus the rest.
    pub fn id_for_path(fs: &dyn VaultFs, root: &str) -> String {
        let clean = clean_absolute(root);
        let mut existing = clean.clone();
        let mut missing: Vec<String> = Vec::new();
        let mut canonical = fs.canonical_path(&existing);
        while canonical.is_none() {
            let parent = util::parent_dir(&existing);
            let name = existing.rsplit('/').next().unwrap_or("").to_string();
            if parent == existing || name.is_empty() {
                break;
            }
            missing.insert(0, name);
            existing = parent;
            canonical = fs.canonical_path(&existing);
        }
        let Some(mut canonical) = canonical else {
            return brulion_text::fnv1a64_hex(clean.as_bytes());
        };
        if !missing.is_empty() {
            canonical = with_trailing_slash(&canonical) + &missing.join("/");
        }
        brulion_text::fnv1a64_hex(canonical.as_bytes())
    }

    // --- events -----------------------------------------------------------------------------

    /// What happened since the last call, in order (the C++'s signals and `done` callbacks).
    pub fn take_events(&mut self) -> Vec<VaultEvent> {
        std::mem::take(&mut self.events)
    }

    pub(crate) fn emit(&mut self, event: VaultEvent) {
        self.events.push(event);
    }

    // --- errors -----------------------------------------------------------------------------

    pub(crate) fn fail(&mut self, message: String) -> bool {
        self.error = message;
        false
    }

    pub(crate) fn require_open(&mut self) -> bool {
        self.is_open || self.fail("The vault is not open".to_string())
    }

    // --- paths on disk ----------------------------------------------------------------------

    pub(crate) fn disk_rel(&self, path: &str) -> String {
        if self.disk_names.is_empty() || path.is_empty() {
            return path.to_string();
        }
        let mut cur = path;
        loop {
            if let Some(name) = self.disk_names.get(cur) {
                return if cur.len() == path.len() {
                    name.clone()
                } else {
                    format!("{name}{}", &path[cur.len()..])
                };
            }
            match cur.rfind('/') {
                Some(slash) => cur = &cur[..slash],
                None => return path.to_string(),
            }
        }
    }

    pub(crate) fn abs_path(&self, path: &str) -> String {
        self.abs_of_disk_rel(&self.disk_rel(path))
    }

    pub(crate) fn abs_of_disk_rel(&self, rel: &str) -> String {
        if rel.is_empty() {
            return self.root.clone();
        }
        format!("{}{rel}", self.root_prefix)
    }

    pub(crate) fn vault_path_of_abs(&self, absolute: &str) -> Option<VaultPath> {
        if absolute == self.root {
            return Some(String::new());
        }
        let rest = absolute.strip_prefix(&self.root_prefix)?;
        Some(paths::normalize(rest))
    }

    pub(crate) fn remember_disk_name(&mut self, path: &str, rel: &str) {
        if path.is_empty() {
            return;
        }
        self.disk_names.remove(path);
        if self.disk_rel(path) != rel {
            self.disk_names.insert(path.to_string(), rel.to_string());
        }
    }

    pub(crate) fn forget_disk_names(&mut self, path: &str) {
        self.disk_names.retain(|k, _| !util::is_within(k, path));
    }

    pub(crate) fn rebase_disk_names(&mut self, from: &str, to: &str) {
        if self.disk_names.is_empty() {
            return;
        }
        let depth = from.matches('/').count() + 1;
        let mut moved: Vec<(VaultPath, String)> = Vec::new();
        self.disk_names.retain(|k, v| {
            if !util::is_within(k, from) {
                return true;
            }
            if k != from {
                let suffix = disk_suffix(v, depth);
                if !suffix.is_empty() {
                    moved.push((util::rebase(k, from, to), suffix));
                }
            }
            false
        });
        moved.sort_by(|a, b| qstring_cmp(&a.0, &b.0).then_with(|| qstring_cmp(&a.1, &b.1)));
        for (path, suffix) in moved {
            let rel = format!("{}{suffix}", self.disk_rel(to));
            self.remember_disk_name(&path, &rel);
        }
    }

    pub(crate) fn respell(&mut self, path: &str, rel: &str) {
        let depth = path.matches('/').count() + 1;
        let mut below: Vec<(VaultPath, String)> = Vec::new();
        self.disk_names.retain(|k, v| {
            if !util::is_strictly_within(k, path) {
                return true;
            }
            let suffix = disk_suffix(v, depth);
            if !suffix.is_empty() {
                below.push((k.clone(), suffix));
            }
            false
        });
        self.remember_disk_name(path, rel);
        below.sort_by(|a, b| qstring_cmp(&a.0, &b.0).then_with(|| qstring_cmp(&a.1, &b.1)));
        for (child, suffix) in below {
            self.remember_disk_name(&child, &format!("{rel}{suffix}"));
        }
    }

    pub(crate) fn adopt_spellings(&mut self, listing: &DiskListing) {
        let mut respelled: Vec<(String, String)> = listing
            .dirs
            .values()
            .filter(|e| {
                self.dirs.contains_key(&e.stat.path) && self.disk_rel(&e.stat.path) != e.disk_rel
            })
            .map(|e| (e.stat.path.clone(), e.disk_rel.clone()))
            .collect();
        respelled.sort_by(|a, b| qstring_cmp(&a.0, &b.0));
        for (path, rel) in respelled {
            if self.disk_rel(&path) != rel {
                self.respell(&path, &rel);
            }
        }
        let files: Vec<(String, String)> = listing
            .files
            .values()
            .filter(|e| {
                self.files.contains_key(&e.stat.path) && self.disk_rel(&e.stat.path) != e.disk_rel
            })
            .map(|e| (e.stat.path.clone(), e.disk_rel.clone()))
            .collect();
        for (path, rel) in files {
            self.remember_disk_name(&path, &rel);
        }
    }

    pub(crate) fn disk_stat(&self, path: &str) -> Option<FileStat> {
        let meta = self.fs.metadata(&self.abs_path(path))?;
        if !meta.exists()
            || (!meta.is_dir() && !meta.is_file())
            || self.behind_unfollowed_link(path)
        {
            return None;
        }
        if meta.is_symlink
            && !path.is_empty()
            && (!meta.is_dir()
                || !self.follows_link(&self.abs_path(path), &self.disk_rel(paths::dirname(path))))
        {
            return None;
        }
        Some(stat_of(&meta, path))
    }

    pub(crate) fn resolve_spelling(&mut self, path: &str) {
        if path.is_empty() || self.exists_on_disk(path) {
            return;
        }
        let mut cur = String::new();
        for segment in path.split('/') {
            let parent = cur.clone();
            cur = if parent.is_empty() {
                segment.to_string()
            } else {
                format!("{parent}/{segment}")
            };
            if self.exists_on_disk(&cur) {
                continue;
            }
            if util::is_tracked(&cur)
                && !self.files.contains_key(&cur)
                && !self.dirs.contains_key(&cur)
            {
                return;
            }
            let Ok(names) = self.fs.read_dir(&self.abs_path(&parent)) else {
                return;
            };
            let Some(found) = names
                .into_iter()
                .find(|name| brulion_util::unicode::nfc(name) == segment)
            else {
                return;
            };
            let parent_rel = self.disk_rel(&parent);
            let rel = if parent_rel.is_empty() {
                found
            } else {
                format!("{parent_rel}/{found}")
            };
            self.respell(&cur, &rel);
        }
    }

    pub(crate) fn is_dir_on_disk(&self, path: &str) -> bool {
        let abs = self.abs_path(path);
        let Some(meta) = self.fs.metadata(&abs) else {
            return false;
        };
        meta.is_dir()
            && (path.is_empty()
                || !meta.is_symlink
                || self.follows_link(&abs, &self.disk_rel(paths::dirname(path))))
            && !self.behind_unfollowed_link(path)
    }

    /// A symlinked folder the vault follows: it leads outside and following is on.
    pub(crate) fn follows_link(&self, link_abs: &str, parent_rel: &str) -> bool {
        self.follow_outside_links && self.leads_outside(link_abs, parent_rel)
    }

    /// The link points to a folder outside the vault, neither into it nor above itself (a loop).
    pub(crate) fn leads_outside(&self, link_abs: &str, parent_rel: &str) -> bool {
        let Some(target) = self.fs.canonical_path(link_abs) else {
            return false;
        };
        if self.canonical_root.is_empty() || fs_within(&target, &self.canonical_root) {
            return false;
        }
        let mut rel = parent_rel.to_string();
        loop {
            if let Some(folder) = self.fs.canonical_path(&self.abs_of_disk_rel(&rel))
                && fs_within(&folder, &target)
            {
                return false;
            }
            if rel.is_empty() {
                return true;
            }
            rel.truncate(rel.rfind('/').unwrap_or(0));
        }
    }

    /// True when a folder above `path` is a symlinked folder the vault does not follow.
    pub(crate) fn behind_unfollowed_link(&self, path: &str) -> bool {
        util::ancestors(path).iter().any(|dir| {
            let abs = self.abs_path(dir);
            self.fs.metadata(&abs).is_some_and(|m| m.is_symlink)
                && !self.follows_link(&abs, &self.disk_rel(paths::dirname(dir)))
        })
    }

    pub(crate) fn exists_on_disk(&self, path: &str) -> bool {
        self.fs
            .metadata(&self.abs_path(path))
            .is_some_and(|m| m.exists() || m.is_symlink)
            && !self.behind_unfollowed_link(path)
    }

    pub(crate) fn now_ms(&self) -> i64 {
        self.clock.now_ms()
    }

    /// The local wall-clock time now.
    pub(crate) fn now_local(&self) -> jiff::civil::DateTime {
        local_time(self.now_ms(), &self.clock.time_zone()).unwrap_or_default()
    }

    // --- known entries -------------------------------------------------------------------------

    pub(crate) fn add_lower(&mut self, path: &str) {
        *self.lower_counts.entry(lower(path)).or_insert(0) += 1;
    }

    pub(crate) fn remove_lower(&mut self, path: &str) {
        let key = lower(path);
        if let Some(count) = self.lower_counts.get_mut(&key) {
            *count -= 1;
            if *count <= 0 {
                self.lower_counts.remove(&key);
            }
        }
    }

    pub(crate) fn is_taken_case_insensitive(&self, path: &str) -> bool {
        self.lower_counts.contains_key(&lower(path))
    }

    pub(crate) fn invalidate_sorted_files(&self) {
        *self.sorted_files.borrow_mut() = None;
        *self.sorted_markdown.borrow_mut() = None;
    }

    pub(crate) fn track_file(&mut self, stat: &FileStat) {
        let p = stat.path.clone();
        if self.dirs.contains_key(&p) {
            self.untrack_dir(&p);
        }
        if let Some(known) = self.files.get_mut(&p) {
            // A save: the sorted lists keep their order, only this entry's stat changes.
            *known = stat.clone();
            let mut sorted = self.sorted_files.borrow_mut();
            if let Some(list) = sorted.as_mut()
                && !replace_sorted(list, stat)
                && !paths::is_ignored(&p)
            {
                *sorted = None;
            }
            let mut sorted = self.sorted_markdown.borrow_mut();
            if let Some(list) = sorted.as_mut()
                && !replace_sorted(list, stat)
                && paths::is_markdown(&p)
                && !paths::is_ignored(&p)
            {
                *sorted = None;
            }
        } else {
            self.add_lower(&p);
            add_child(&mut self.child_files, &p);
            if !stat.is_dir
                && brulion_markdown::is_encrypted_note_path(&p)
                && !paths::is_ignored(&p)
            {
                self.encrypted_files.insert(p.clone());
            }
            self.files.insert(p.clone(), stat.clone());
            self.invalidate_sorted_files();
        }
        self.track_ancestors(&p);
    }

    pub(crate) fn insert_dir(&mut self, stat: &FileStat) {
        let p = stat.path.clone();
        if self.files.contains_key(&p) {
            self.untrack_file(&p);
        }
        let mut st = stat.clone();
        st.is_dir = true;
        st.size = 0;
        if let Some(known) = self.dirs.get_mut(&p) {
            *known = st.clone();
            let mut sorted = self.sorted_dirs.borrow_mut();
            if let Some(list) = sorted.as_mut()
                && !replace_sorted(list, &st)
            {
                *sorted = None;
            }
            return;
        }
        self.add_lower(&p);
        add_child(&mut self.child_dirs, &p);
        self.dirs.insert(p, st);
        *self.sorted_dirs.borrow_mut() = None;
    }

    pub(crate) fn track_dir(&mut self, stat: &FileStat) {
        self.track_ancestors(&stat.path);
        self.insert_dir(stat);
    }

    pub(crate) fn track_ancestors(&mut self, path: &str) {
        for dir in util::ancestors(path) {
            if self.dirs.contains_key(&dir) || !util::is_tracked(&dir) {
                continue;
            }
            let st = match self.disk_stat(&dir) {
                Some(st) if st.is_dir => st,
                _ => FileStat::new(dir.clone(), true, 0, 0),
            };
            self.insert_dir(&st);
        }
    }

    pub(crate) fn untrack_file(&mut self, path: &str) -> bool {
        if self.files.remove(path).is_none() {
            return false;
        }
        self.remove_lower(path);
        self.hashes.remove(path);
        self.contents.remove(path);
        self.bom_paths.remove(path);
        self.stale_content.remove(path);
        self.unsettled.remove(path);
        self.disk_names.remove(path);
        remove_child(&mut self.child_files, path);
        if brulion_markdown::is_encrypted_note_path(path) {
            self.encrypted_files.remove(path);
        }
        self.invalidate_sorted_files();
        true
    }

    pub(crate) fn untrack_dir(&mut self, path: &str) {
        if self.dirs.remove(path).is_none() {
            return;
        }
        self.remove_lower(path);
        self.disk_names.remove(path);
        remove_child(&mut self.child_dirs, path);
        self.folder_stamps.remove(path);
        self.own_echoes.remove(path);
        self.fine_clock_folders.remove(path);
        *self.sorted_dirs.borrow_mut() = None;
    }

    /// [`Vault::existing_case`]; `folders_only`: the last segment is kept as given.
    #[allow(clippy::needless_range_loop)] // (segments are rewritten in place, as the C++ does)
    pub(crate) fn existing_case_of(&self, path: &str, folders_only: bool) -> VaultPath {
        if path.is_empty() || self.files.contains_key(path) || self.dirs.contains_key(path) {
            return path.to_string();
        }
        let mut segments: Vec<String> = path.split('/').map(str::to_string).collect();
        let mut prefix = String::new();
        let n = segments.len();
        for i in 0..n {
            let last = i + 1 == n;
            if last && folders_only {
                break;
            }
            let candidate = if prefix.is_empty() {
                segments[i].clone()
            } else {
                format!("{prefix}/{}", segments[i])
            };
            if !self.files.contains_key(&candidate)
                && !self.dirs.contains_key(&candidate)
                && self.is_taken_case_insensitive(&candidate)
            {
                let lowered = lower(&candidate);
                let len = brulion_util::strings::utf16_len(&candidate);
                // (The C++ takes the first its hash gives; here the first in path order.)
                let spelled = |entries: &HashMap<VaultPath, FileStat>| {
                    entries
                        .keys()
                        .filter(|k| {
                            brulion_util::strings::utf16_len(k) == len && lower(k) == lowered
                        })
                        .min_by(|a, b| qstring_cmp(a, b))
                        .cloned()
                };
                let mut found = spelled(&self.dirs);
                if found.is_none() && last {
                    found = spelled(&self.files);
                }
                if let Some(found) = found {
                    segments[i] = found.rsplit('/').next().unwrap_or("").to_string();
                }
            }
            prefix = if prefix.is_empty() {
                segments[i].clone()
            } else {
                format!("{prefix}/{}", segments[i])
            };
        }
        segments.join("/")
    }

    pub(crate) fn known_stat(&self, path: &str) -> Option<FileStat> {
        self.files
            .get(path)
            .or_else(|| self.dirs.get(path))
            .cloned()
    }

    pub(crate) fn stored_case_variant(&self, path: &str, disk: &FileStat) -> Option<VaultPath> {
        if disk.is_dir || !self.is_taken_case_insensitive(path) {
            return None;
        }
        let lowered = lower(path);
        let mut keys: Vec<&String> = self
            .files
            .keys()
            .filter(|k| *k != path && lower(k) == lowered)
            .collect();
        keys.sort_by(|a, b| qstring_cmp(a, b));
        keys.into_iter()
            .find(|k| self.disk_stat(k).is_some_and(|st| same_stat(&st, disk)))
            .cloned()
    }

    pub(crate) fn forget_tree(&mut self, path: &str, source: ChangeSource) -> Vec<VaultChange> {
        let mut gone_files: Vec<VaultPath> = Vec::new();
        let mut gone_dirs: Vec<VaultPath> = Vec::new();
        if self.files.contains_key(path) {
            gone_files.push(path.to_string());
        }
        if self.dirs.contains_key(path) || !util::is_tracked(path) {
            gone_files.extend(
                self.files
                    .keys()
                    .filter(|k| util::is_strictly_within(k, path))
                    .cloned(),
            );
            gone_dirs.extend(
                self.dirs
                    .keys()
                    .filter(|k| util::is_within(k, path))
                    .cloned(),
            );
        }
        gone_files.sort_by(|a, b| qstring_cmp(a, b));
        let mut out = Vec::new();
        for file in gone_files {
            self.unwatch(&file);
            self.untrack_file(&file);
            out.push(VaultChange::new(ChangeType::Deleted, file, source));
        }
        for dir in gone_dirs {
            self.unwatch(&dir);
            self.untrack_dir(&dir);
        }
        self.forget_disk_names(path);
        self.sync_config_folder_watch();
        out
    }

    pub(crate) fn take_in_kind_change(&mut self, path: &str, is_dir_now: bool) -> Vec<VaultChange> {
        match self.known_stat(path) {
            Some(known) if known.is_dir != is_dir_now => self.reconcile(
                &ScanScope {
                    trees: [path.to_string()].into(),
                    ..Default::default()
                },
                ChangeSource::External,
            ),
            _ => Vec::new(),
        }
    }

    pub(crate) fn reset(&mut self) {
        self.files.clear();
        self.dirs.clear();
        self.lower_counts.clear();
        self.disk_names.clear();
        self.hashes.clear();
        self.contents.clear();
        self.bom_paths.clear();
        self.stale_content.clear();
        self.unsettled.clear();
        self.child_files.clear();
        self.child_dirs.clear();
        self.encrypted_files.clear();
        self.invalidate_sorted_files();
        *self.sorted_dirs.borrow_mut() = None;
        self.folder_stamps.clear();
        self.own_echoes.clear();
        self.fine_clock_folders.clear();
        self.pending_dirs.clear();
        self.pending_files.clear();
        self.stop_batch_timer();
    }

    // --- content ---------------------------------------------------------------------------

    pub(crate) fn is_textual(&self, path: &str) -> bool {
        util::is_text_path(path) || self.contents.contains(path)
    }

    pub(crate) fn compares_content(&self, stat: &FileStat) -> bool {
        stat.size <= ContentCache::MAX_ITEM_BYTES && self.is_textual(&stat.path)
    }

    /// `hash`: FNV-1a hex of the bytes when the caller has it. `text`: what the bytes decode to,
    /// kept instead of the bytes.
    pub(crate) fn remember_content(
        &mut self,
        path: &str,
        bytes: &[u8],
        as_text: bool,
        hash: Option<&str>,
        text: Option<Arc<str>>,
        encodes_back: Option<bool>,
    ) {
        let known = hash.map_or_else(|| brulion_text::fnv1a64_hex(bytes), str::to_string);
        self.hashes.insert(path.to_string(), known.clone());
        if bytes.starts_with(UTF8_BOM) {
            self.bom_paths.insert(path.to_string());
        } else {
            self.bom_paths.remove(path);
        }
        if !as_text && !self.is_textual(path) {
            return;
        }
        match text {
            Some(text) => {
                let key = u64::from_str_radix(&known, 16).unwrap_or(0);
                self.contents.put_text(path, bytes, text, key, encodes_back);
            }
            None => self.contents.put_bytes(path, bytes),
        }
    }

    /// At most `limit` bytes ([`util::read_content`]); `None` for anything else.
    pub(crate) fn read_disk(&self, path: &str, limit: i64) -> Option<Vec<u8>> {
        util::read_content(self.fs.as_ref(), &self.abs_path(path), limit as u64).into_bytes()
    }

    /// Why a read failed: the "%2" of "Cannot read %1: %2".
    pub(crate) fn read_failure(read: &ContentRead) -> String {
        match read {
            ContentRead::Link => "links to files are not followed".to_string(),
            ContentRead::TooBig => tr(
                "it is larger than %1 MB",
                &[&(MAX_READ_BYTES / (1024 * 1024)).to_string()],
            ),
            ContentRead::Failed(error) => error.clone(),
            ContentRead::Ok(_) => String::new(),
        }
    }

    /// The bytes of a file (and its text when `as_text`); `None` with [`Self::error_string`].
    pub(crate) fn read_file(
        &mut self,
        path: &str,
        as_text: bool,
    ) -> Option<(Vec<u8>, Option<Arc<str>>)> {
        if !self.require_open() {
            return None;
        }
        if path.is_empty() {
            self.fail("Cannot read: empty path".to_string());
            return None;
        }
        let tracked = util::is_tracked(path);
        self.resolve_spelling(path);
        if self.behind_unfollowed_link(path) {
            self.fail(tr(
                "Cannot read %1: %2",
                &[path, "it is in a linked folder that is not followed"],
            ));
            if self.files.contains_key(path) {
                self.schedule_check(path);
            }
            return None;
        }
        let before = if tracked { self.disk_stat(path) } else { None };
        let read = util::read_content(
            self.fs.as_ref(),
            &self.abs_path(path),
            MAX_READ_BYTES as u64,
        );
        let ContentRead::Ok(bytes) = read else {
            self.fail(tr(
                "Cannot read %1: %2",
                &[path, &Self::read_failure(&read)],
            ));
            if self.files.contains_key(path) {
                self.schedule_check(path);
            }
            return None;
        };
        let text: Option<Arc<str>> = as_text.then(|| Arc::from(util::decode_utf8(&bytes)));
        if tracked {
            let hash = brulion_text::fnv1a64_hex(&bytes);
            self.take_read(
                path,
                before.as_ref(),
                &bytes,
                as_text,
                &hash,
                text.clone(),
                None,
            );
        }
        Some((bytes, text))
    }

    /// The bookkeeping after reading a tracked file.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn take_read(
        &mut self,
        path: &str,
        before: Option<&FileStat>,
        bytes: &[u8],
        as_text: bool,
        hash: &str,
        text: Option<Arc<str>>,
        encodes_back: Option<bool>,
    ) {
        let known = self.files.get(path);
        match (known, before) {
            (Some(known), Some(before)) if same_stat(before, known) => {
                if let Some(old) = self.hashes.get(path)
                    && old != hash
                {
                    // Other content behind an unchanged stat (coarse timestamps): keep the known
                    // hash and content so the check reports it and History keeps the old.
                    self.stale_content.insert(path.to_string());
                    self.schedule_check(path);
                    return;
                }
                let same_as_known = self.hashes.get(path).is_some_and(|h| h == hash);
                let before = before.clone();
                self.remember_content(path, bytes, as_text, Some(hash), text, encodes_back);
                if same_as_known && self.unsettled.contains_key(path) {
                    self.settle_if_due(path);
                } else {
                    self.note_unsettled(&before, false, None);
                }
            }
            _ => self.schedule_check(path), // changed or created behind our back: report it soon
        }
    }

    /// `stat` (the file's, just recorded with its content) as written by the vault itself
    /// (`own_write`: its stamp is now) or found: unsettled while its time is coarse and recent.
    pub(crate) fn note_unsettled(
        &mut self,
        stat: &FileStat,
        own_write: bool,
        fine_stamp: Option<bool>,
    ) {
        const MAX_UNSETTLED: usize = 4096;
        let path = &stat.path;
        let now_ms = self.now_ms();
        let recent = own_write || (now_ms - stat.mtime).abs() < util::SETTLE_MS;
        let fine = fine_stamp
            .unwrap_or_else(|| util::fine_mtime(self.fs.as_ref(), &self.abs_path(path)).is_some());
        if !recent || !self.compares_content(stat) || fine {
            self.unsettled.remove(path);
            return;
        }
        if !self.unsettled.contains_key(path) && self.unsettled.len() >= MAX_UNSETTLED {
            let oldest = self
                .unsettled
                .iter()
                .min_by_key(|(p, t)| (**t, (*p).clone()))
                .map(|(p, _)| p.clone());
            if let Some(oldest) = oldest {
                self.unsettled.remove(&oldest);
            }
        }
        self.unsettled.insert(path.clone(), now_ms);
    }

    /// The content of an unsettled file was just compared: settled once the tick has passed.
    pub(crate) fn settle_if_due(&mut self, path: &str) {
        if let Some(&at) = self.unsettled.get(path)
            && self.now_ms() - at >= util::SETTLE_MS
        {
            self.unsettled.remove(path);
        }
    }

    /// The text of a note somebody else changed or deleted, as this vault last knew it.
    pub(crate) fn snapshot_outside_change(&mut self, path: &str, reason: &str) {
        if self.snapshots_outside_changes {
            self.snapshot_cached(path, reason);
        }
    }

    pub(crate) fn snapshot_cached(&mut self, path: &str, reason: &str) {
        let Some(history) = self.history.clone() else {
            return;
        };
        let Some(bytes) = self.contents.get(path) else {
            return;
        };
        // The bytes as they were: a BOM, CRLF or a legacy encoding stays recoverable. (A failure
        // is logged by the C++; History keeps its error string.)
        let _ = history.snapshot_bytes(path, &bytes, reason);
    }

    pub(crate) fn uses_bom(&self, path: &str) -> bool {
        if self.hashes.contains_key(path) && !self.stale_content.contains(path) {
            return self.bom_paths.contains(path);
        }
        let abs = self.abs_path(path);
        let Ok(mut reader) = self.fs.open_read(&abs) else {
            return false;
        };
        let mut head = [0u8; 3];
        let mut got = 0;
        while got < 3 {
            match std::io::Read::read(&mut reader, &mut head[got..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => got += n,
            }
        }
        got == 3 && head == *UTF8_BOM
    }

    // --- writing ---------------------------------------------------------------------------

    pub(crate) fn ensure_dirs(&mut self, dir: &str, changes: &mut Vec<VaultChange>) -> bool {
        if dir.is_empty() || (self.dirs.contains_key(dir) && self.is_dir_on_disk(dir)) {
            return true;
        }
        let mut cur = String::new();
        for segment in dir.split('/') {
            cur = if cur.is_empty() {
                segment.to_string()
            } else {
                format!("{cur}/{segment}")
            };
            if self.is_dir_on_disk(&cur) {
                // A folder created behind our back: take in what it holds first.
                if util::is_tracked(&cur) && !self.dirs.contains_key(&cur) {
                    let scope = ScanScope {
                        trees: [cur.clone()].into(),
                        ..Default::default()
                    };
                    changes.extend(self.reconcile(&scope, ChangeSource::External));
                }
                continue;
            }
            let abs = self.abs_path(&cur);
            if self.fs.metadata(&abs).is_some() {
                return self.fail(tr(
                    "Cannot create the folder %1: a file or link with that name exists",
                    &[&cur],
                ));
            }
            if !self.fs.create_dir(&abs) {
                return self.fail(tr("Cannot create the folder %1", &[&cur]));
            }
            if util::is_tracked(&cur) {
                if let Some(st) = self.disk_stat(&cur) {
                    self.track_dir(&st);
                }
                self.watch_dir(&cur);
            } else if cur == util::CONFIG_FOLDER {
                self.watch_dir(&cur);
            }
        }
        true
    }

    pub(crate) fn refresh_known_content(
        &mut self,
        path: &str,
        as_text: bool,
        new_size: i64,
        changes: &mut Vec<VaultChange>,
        read: Option<&DiskRead>,
    ) {
        let size = self.files.get(path).map_or(0, |f| f.size);
        let textual = as_text || self.is_textual(path);
        let needed = if textual {
            !self.hashes.contains_key(path)
                || !self.contents.contains(path)
                || size <= VERIFY_BYTES
                || self.unsettled.contains_key(path)
        } else {
            !self.hashes.contains_key(path) && size == new_size
        };
        if !needed || size > ContentCache::MAX_ITEM_BYTES {
            return;
        }
        let current = match read {
            Some(read) => read.bytes.clone(),
            None => match self.read_disk(path, ContentCache::MAX_ITEM_BYTES) {
                Some(bytes) => bytes,
                None => return,
            },
        };
        let known = self.hashes.get(path).cloned();
        let current_hash = match &known {
            Some(hash) if self.contents.holds(path, &current) => hash.clone(),
            _ => brulion_text::fnv1a64_hex(&current),
        };
        if known.as_ref().is_some_and(|h| *h != current_hash) {
            // Changed behind our back without a visible stat change (coarse timestamps).
            self.stale_content.insert(path.to_string());
            let scope = ScanScope {
                files: [path.to_string()].into(),
                ..Default::default()
            };
            changes.extend(self.reconcile(&scope, ChangeSource::External));
        } else {
            self.remember_content(path, &current, textual, Some(&current_hash), None, None);
        }
    }

    /// Writes one file; see the semantics. `read`: the content the caller read a moment ago (its
    /// stat still matches the disk). `expect`: write only over the file the caller read, checked
    /// here and right before the rename — else the file is taken in and `changed_meanwhile` set.
    /// `staged`: the content is that file's, `bytes` unused.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn write_file(
        &mut self,
        path: &str,
        bytes: &[u8],
        source: ChangeSource,
        as_text: bool,
        changes: &mut Vec<VaultChange>,
        read: Option<&DiskRead>,
        expect: Option<&ReadMark>,
        changed_meanwhile: &mut bool,
        staged: Option<&StagedContent>,
    ) -> bool {
        if path.is_empty() {
            return self.fail("Cannot write: empty path".to_string());
        }
        if read.is_none() && expect.is_none() {
            self.resolve_spelling(path);
        }
        let disk = self.disk_stat(path);
        let changed_since_read =
            |vault: &mut Vault, changes: &mut Vec<VaultChange>, flag: &mut bool| {
                *flag = true;
                if util::is_tracked(path) {
                    if vault.files.contains_key(path) {
                        vault.stale_content.insert(path.to_string());
                    }
                    let scope = ScanScope {
                        files: [path.to_string()].into(),
                        ..Default::default()
                    };
                    changes.extend(vault.reconcile(&scope, ChangeSource::External));
                }
                vault.fail(tr("Cannot write %1: %2", &[path, util::CHANGED_MEANWHILE]))
            };
        let mut read = read.filter(|r| {
            disk.as_ref().is_some_and(|d| same_stat(d, &r.stat))
                && r.bytes.len() as i64 <= ContentCache::MAX_ITEM_BYTES
        });
        if self.dirs.contains_key(path) && disk.as_ref().is_some_and(|d| !d.is_dir) {
            // A file is back in the place of a folder, and no event told so yet: what is known of
            // the folder around it is brought up to the disk first. (A look at the file alone would
            // leave the notes that were inside that folder known.)
            let scope = ScanScope {
                dirs: [paths::dirname(path).to_string()].into(),
                ..Default::default()
            };
            changes.extend(self.reconcile(&scope, ChangeSource::External));
        }
        if self.dirs.contains_key(path) || disk.as_ref().is_some_and(|d| d.is_dir) {
            return self.fail(tr("Cannot write %1: it is a folder", &[path]));
        }
        if disk.is_none()
            && self
                .fs
                .metadata(&self.abs_path(path))
                .is_some_and(|m| m.is_symlink)
        {
            return self.fail(tr(
                "Cannot write %1: it is a link that does not lead to a file",
                &[path],
            ));
        }
        if let Some(expect) = expect {
            let differs = if expect.absent {
                disk.is_some()
            } else {
                disk.as_ref()
                    .is_none_or(|d| d.size != expect.size || d.mtime != expect.mtime_ms)
            };
            if differs {
                return changed_since_read(self, changes, changed_meanwhile);
            }
        }
        let tracked = util::is_tracked(path);
        if tracked {
            if !self.files.contains_key(path)
                && let Some(disk) = &disk
                && let Some(variant) = self.stored_case_variant(path, disk)
            {
                return self.write_file(
                    &variant,
                    bytes,
                    source,
                    as_text,
                    changes,
                    None,
                    expect,
                    changed_meanwhile,
                    staged,
                );
            }
            let changed_behind = match self.files.get(path) {
                None => disk.is_some(),
                Some(known) => disk.as_ref().is_none_or(|d| !same_stat(d, known)),
            };
            if changed_behind {
                let scope = ScanScope {
                    files: [path.to_string()].into(),
                    ..Default::default()
                };
                changes.extend(self.reconcile(&scope, ChangeSource::External));
                read = None;
            }
            if self.files.contains_key(path) {
                let new_size = staged.map_or(bytes.len() as i64, |s| s.size);
                self.refresh_known_content(path, as_text, new_size, changes, read);
            }
        }
        // Text written to a file that has a byte order mark keeps it.
        let mut data: Vec<u8>;
        let data_ref: &[u8] =
            if staged.is_none() && as_text && !bytes.starts_with(UTF8_BOM) && self.uses_bom(path) {
                data = UTF8_BOM.to_vec();
                data.extend_from_slice(bytes);
                &data
            } else {
                bytes
            };
        let data_hash = if !tracked {
            String::new()
        } else if let Some(staged) = staged {
            staged.hash.clone()
        } else {
            brulion_text::fnv1a64_hex(data_ref)
        };
        if tracked && self.files.contains_key(path) {
            if self.hashes.get(path).is_some_and(|h| *h == data_hash) {
                return true; // unchanged: no write, no change
            }
            let reason = if self.history_reason.is_empty() {
                change_source_name(source).to_string()
            } else {
                self.history_reason.clone()
            };
            self.snapshot_cached(path, &reason);
        }
        let existed = if tracked {
            self.files.contains_key(path)
        } else {
            disk.is_some()
        };
        let dir = paths::dirname(path).to_string();
        if !self.ensure_dirs(&dir, changes) {
            return false;
        }
        let pending_before = self.foreign_batch_pending(&dir);
        let hook = self.before_rename_hook.clone();
        let mut before_rename = || {
            if let Some(hook) = &hook {
                hook(path);
            }
        };
        let probe = self.probes_folder_clock(&dir);
        let abs = self.abs_path(path);
        let save = match staged {
            Some(staged) => util::commit_staged_stamped(
                self.fs.as_ref(),
                &abs,
                &staged.file,
                &mut before_rename,
                expect,
                probe,
            ),
            None => util::save_atomically_stamped(
                self.fs.as_ref(),
                &abs,
                data_ref,
                &mut before_rename,
                expect,
                probe,
            ),
        };
        if save.changed {
            return changed_since_read(self, changes, changed_meanwhile);
        }
        if !save.ok {
            return self.fail(tr("Cannot write %1: %2", &[path, &save.error]));
        }
        if !tracked {
            return true;
        }
        let Some(written) = self.disk_stat(path) else {
            return self.fail(tr("%1 disappeared right after it was written", &[path]));
        };
        self.track_file(&written);
        if self.watcher.is_some() {
            self.note_own_write(&dir, &save, pending_before);
        }
        if let Some(staged) = staged {
            self.hashes.insert(path.to_string(), data_hash);
            if staged.bom {
                self.bom_paths.insert(path.to_string());
            } else {
                self.bom_paths.remove(path);
            }
            self.contents.remove(path);
        } else {
            let data_owned = data_ref.to_vec();
            self.remember_content(path, &data_owned, as_text, Some(&data_hash), None, None);
        }
        self.note_unsettled(&written, true, Some(save.fine_stamps));
        self.watch_file(path);
        let kind = if existed {
            ChangeType::Modified
        } else {
            ChangeType::Created
        };
        changes.push(VaultChange::new(kind, path, source));
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn write(
        &mut self,
        path: &str,
        bytes: &[u8],
        source: ChangeSource,
        as_text: bool,
        read: Option<&DiskRead>,
        expect: Option<&ReadMark>,
        changed_meanwhile: &mut bool,
        staged: Option<&StagedContent>,
    ) -> bool {
        if !self.require_open() || !self.require_storage() {
            return false;
        }
        let mut changes = Vec::new();
        let ok = self.write_file(
            path,
            bytes,
            source,
            as_text,
            &mut changes,
            read,
            expect,
            changed_meanwhile,
            staged,
        );
        self.finish(changes, 0);
        ok
    }

    pub(crate) fn create_at(
        &mut self,
        path: &str,
        bytes: &[u8],
        source: ChangeSource,
        as_text: bool,
        staged: Option<&StagedContent>,
    ) -> VaultPath {
        if !self.require_open() || !self.require_storage() {
            return String::new();
        }
        let base = self.existing_case_of(&paths::normalize(path), true);
        if base.is_empty() {
            self.fail("Cannot create a file with an empty name".to_string());
            return String::new();
        }
        let target = util::unique_name(
            &base,
            |candidate| self.is_taken_case_insensitive(candidate) || self.exists_on_disk(candidate),
            false,
        );
        let mut changed = false;
        if self.write(
            &target,
            bytes,
            source,
            as_text,
            None,
            None,
            &mut changed,
            staged,
        ) {
            target
        } else {
            String::new()
        }
    }

    /// The size and hash of a staging file, read piece by piece.
    pub(crate) fn read_staged(&mut self, file: &str) -> Option<StagedContent> {
        let link = self.fs.metadata(file).is_some_and(|m| m.is_symlink);
        let reader = if link {
            Err("links to files are not followed".to_string())
        } else {
            self.fs.open_read(file)
        };
        let reader = match reader {
            Ok(r) => r,
            Err(error) => {
                self.fail(tr("Cannot read %1: %2", &[file, &error]));
                return None;
            }
        };
        let mut hash = brulion_text::Fnv1a64::new();
        let mut size = 0i64;
        let mut bom = false;
        let read = util::read_pieces(reader, PIECE_BYTES, |piece| {
            if size == 0 {
                bom = piece.starts_with(UTF8_BOM);
            }
            hash.add(piece);
            size += piece.len() as i64;
        });
        if let Err(error) = read {
            self.fail(tr("Cannot read %1: %2", &[file, &error]));
            return None;
        }
        Some(StagedContent {
            file: file.to_string(),
            size,
            hash: hash.hex(),
            bom,
        })
    }

    /// open(): removes the leftovers of interrupted own writes.
    pub(crate) fn remove_leftovers(&mut self, rels: &[String]) {
        let now = self.now_ms();
        let mut removed = 0;
        for rel in rels {
            if util::remove_leftover_temp(self.fs.as_ref(), &self.abs_of_disk_rel(rel), now) {
                removed += 1;
            }
        }
        if let Some(history) = &self.history {
            removed += history.remove_leftovers(now);
        }
        let _ = removed;
    }

    // --- config and change delivery ---------------------------------------------------------

    pub(crate) fn read_obsidian_setting(
        &self,
        path: &str,
        warnings: &mut Vec<String>,
    ) -> Option<Vec<u8>> {
        let meta = self.fs.metadata(&self.abs_path(path))?;
        if !meta.is_file() || meta.is_symlink {
            return None;
        }
        let size = meta.target.as_ref().map_or(0, |t| t.size);
        if size > MAX_CONFIG_BYTES {
            warnings.push(format!("{path} is too big ({size} bytes); not used"));
            return None;
        }
        match self.read_disk(path, MAX_CONFIG_BYTES) {
            Some(bytes) => Some(bytes),
            None => {
                warnings.push(format!("Cannot read {path}"));
                None
            }
        }
    }

    pub(crate) fn read_settings_note(&mut self, parsed: &mut ParsedVaultConfig) -> String {
        self.settings_note_path.clear();
        self.settings_note_text.clear();
        for name in settingsnote::note_names() {
            let Some(known) = self.files.get(name) else {
                continue;
            };
            if known.size > MAX_CONFIG_BYTES {
                continue;
            }
            let Some(bytes) = self.read_disk(name, MAX_CONFIG_BYTES) else {
                continue;
            };
            let text = brulion_qt::from_utf8(&bytes);
            if !settingsnote::is_settings_note(&text) {
                continue;
            }
            self.settings_note_path = name.to_string();
            self.settings_note_text = text.clone();
            *parsed = settingsnote::merged_over(parsed, &text);
            return text;
        }
        String::new()
    }

    /// Loads `.brulion/config.json` — or, without it, the settings of `.obsidian/`; true when
    /// config(), config_adopted_from_obsidian() or config_warnings() changed.
    pub(crate) fn load_config(&mut self, _quiet: bool, reread_obsidian: bool) -> bool {
        let mut parsed = ParsedVaultConfig::default();
        let mut adopted: Vec<String> = Vec::new();
        let known = self.files.get(VAULT_CONFIG_PATH).cloned();
        let obsidian_vault = known.is_none()
            && if reread_obsidian {
                self.is_dir_on_disk(".obsidian")
            } else {
                self.obsidian_files.is_some()
            };
        if !obsidian_vault {
            self.obsidian_files = None;
        }
        if let Some(known) = &known
            && known.size > MAX_CONFIG_BYTES
        {
            parsed.warnings.push(format!(
                "{VAULT_CONFIG_PATH} is too big ({} bytes); using the defaults",
                known.size
            ));
        } else if known.is_some() {
            match self.read_disk(VAULT_CONFIG_PATH, MAX_CONFIG_BYTES) {
                Some(bytes) => parsed = parse_vault_config(&bytes),
                None => parsed
                    .warnings
                    .push(format!("Cannot read {VAULT_CONFIG_PATH}")),
            }
        } else if obsidian_vault {
            if reread_obsidian {
                let mut read = ObsidianRead::default();
                read.files.daily_notes =
                    self.read_obsidian_setting(OBSIDIAN_DAILY_NOTES_PATH, &mut read.warnings);
                read.files.app = self.read_obsidian_setting(OBSIDIAN_APP_PATH, &mut read.warnings);
                read.files.templates =
                    self.read_obsidian_setting(OBSIDIAN_TEMPLATES_PATH, &mut read.warnings);
                read.files.core_plugins =
                    self.read_obsidian_setting(OBSIDIAN_CORE_PLUGINS_PATH, &mut read.warnings);
                self.obsidian_files = Some(read);
            }
            let read = self.obsidian_files.clone().unwrap_or_default();
            parsed.warnings.extend(read.warnings.iter().cloned());
            let tracked: Vec<String> = self.files.keys().cloned().collect();
            let adoption = adopt_obsidian_settings(&read.files, &tracked, &VaultConfig::default());
            parsed.config = adoption.config;
            parsed.warnings.extend(adoption.warnings);
            adopted = adoption.adopted_keys;
        }
        let note_path = self.settings_note_path.clone();
        let note_text = self.settings_note_text.clone();
        self.read_settings_note(&mut parsed);
        let differs = !same_vault_config(&self.config, &parsed.config)
            || adopted != self.config_from_obsidian
            || parsed.warnings != self.config_warnings
            || note_path != self.settings_note_path
            || note_text != self.settings_note_text;
        self.config = parsed.config;
        self.raw_config = parsed.raw;
        self.config_warnings = parsed.warnings;
        self.config_from_obsidian = adopted;
        differs
    }

    /// Reports `changes` (and configChanged); `ticket`: the async write whose changes these are.
    pub(crate) fn finish(&mut self, changes: Vec<VaultChange>, ticket: u64) {
        if changes.is_empty() {
            return;
        }
        let names = settingsnote::note_names();
        let config_touched = changes.iter().any(|c| {
            c.path == VAULT_CONFIG_PATH
                || c.old_path == VAULT_CONFIG_PATH
                || names.contains(&c.path.as_str())
                || names.contains(&c.old_path.as_str())
        });
        let base = VaultConfig::default();
        let guarded = self.obsidian_files.is_some()
            && self.scan_status.is_ok()
            && changes.iter().any(|c| {
                c.kind != ChangeType::Modified
                    && (obsidian_adoption_depends_on(&c.path, &base)
                        || (!c.old_path.is_empty()
                            && obsidian_adoption_depends_on(&c.old_path, &base)))
            });
        let config_differs = if config_touched {
            self.load_config(false, true)
        } else {
            guarded && self.load_config(true, false)
        };
        self.reporting.push(ticket);
        self.emit(VaultEvent::Changed { changes, ticket });
        self.reporting.pop();
        if config_differs {
            self.emit(VaultEvent::ConfigChanged);
        }
    }
}

/// A tracked file's content as the caller just read it, with the stat taken before the read.
#[derive(Debug, Clone)]
pub(crate) struct DiskRead {
    pub stat: FileStat,
    pub bytes: Vec<u8>,
}

/// A file's next content written beforehand into a staging file.
#[derive(Debug, Clone)]
pub(crate) struct StagedContent {
    /// Absolute path, in the folder of the file it is for.
    pub file: String,
    pub size: i64,
    pub hash: String,
    pub bom: bool,
}

/// The pieces staged and streamed content is read and copied in.
pub const PIECE_BYTES: usize = 256 * 1024;

// ---------------------------------------------------------------------------------------------
// The public API
// ---------------------------------------------------------------------------------------------

impl Vault {
    /// Creates the folder if missing, scans it and loads the config. `Err` when the folder cannot
    /// be created or is a file. Can be called again to reload (reports no changes).
    pub fn open(&mut self) -> Result<(), String> {
        if self.root.is_empty() {
            let message = "No vault folder given".to_string();
            self.fail(message.clone());
            return Err(message);
        }
        let meta = self.fs.metadata(&self.root);
        if meta.as_ref().is_some_and(|m| m.exists() && !m.is_dir()) {
            let message = tr("%1 is not a folder", &[&self.root]);
            self.fail(message.clone());
            return Err(message);
        }
        if !meta.as_ref().is_some_and(|m| m.exists()) && !self.fs.create_dir_all(&self.root) {
            let message = tr("Cannot create the folder %1", &[&self.root]);
            self.fail(message.clone());
            return Err(message);
        }
        self.wait_for_writes();
        self.generation += 1;
        let watch = self.watch_requested;
        self.stop_watching();
        self.reset();
        self.canonical_root = self.fs.canonical_path(&self.root).unwrap_or_default();
        self.storage_id = self.probe_storage();
        let mut listing = DiskListing::default();
        listing.trees.insert(String::new());
        self.list_children("", "", true, &mut listing);
        self.adopt_listing(&listing);
        self.id = Self::id_for_path(self.fs.as_ref(), &self.root);
        self.is_open = true;
        self.error.clear();
        self.note_listing(&listing, true);
        let leftovers = listing.leftovers.clone();
        self.remove_leftovers(&leftovers);
        let config_differs = self.load_config(false, true);
        if watch {
            self.start_watching();
        }
        if config_differs {
            self.emit(VaultEvent::ConfigChanged);
        }
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// Absolute, clean path of the vault folder.
    pub fn root_path(&self) -> &str {
        &self.root
    }

    pub fn device_state_path(&self) -> &str {
        &self.state_path
    }

    /// File system path of a vault path (the on-disk spelling of known entries).
    pub fn absolute_path(&self, path: &str) -> String {
        self.abs_path(&paths::normalize(path))
    }

    /// False when what is at `path` on disk is not the vault's: a link to a file, or anything in
    /// a linked folder the vault does not follow. True where nothing is yet.
    pub fn reaches(&self, path: &str) -> bool {
        let p = paths::normalize(path);
        if p.is_empty() {
            return true;
        }
        if self.behind_unfollowed_link(&p) {
            return false;
        }
        let abs = self.abs_path(&p);
        let Some(meta) = self.fs.metadata(&abs) else {
            return true;
        };
        !meta.is_symlink
            || (meta.is_dir() && self.follows_link(&abs, &self.disk_rel(paths::dirname(&p))))
    }

    /// Follow symlinked folders that point outside the vault (default off). Takes effect at
    /// open(); on an open vault it rescans.
    pub fn set_follows_outside_links(&mut self, follow: bool) {
        if self.follow_outside_links == follow {
            return;
        }
        self.wait_for_writes();
        self.follow_outside_links = follow;
        if self.is_open {
            self.rescan();
        }
    }

    pub fn follows_outside_links(&self) -> bool {
        self.follow_outside_links
    }

    /// The last full scan left out a symlinked folder pointing outside the vault because
    /// following is off.
    pub fn skipped_outside_links(&self) -> bool {
        self.outside_links_skipped
    }

    /// Description of the last failed operation.
    pub fn error_string(&self) -> &str {
        &self.error
    }

    // --- configuration ----------------------------------------------------------------------

    pub fn config(&self) -> &VaultConfig {
        &self.config
    }

    pub fn config_warnings(&self) -> &[String] {
        &self.config_warnings
    }

    pub fn config_adopted_from_obsidian(&self) -> &[String] {
        &self.config_from_obsidian
    }

    /// Writes `.brulion/config.json` (unknown keys kept) — and, while the notebook has a settings
    /// note, its changed keys there too.
    pub fn save_config(&mut self, config: &VaultConfig) -> bool {
        self.wait_for_writes();
        let changed = settingsnote::changed_settings(&self.config, config);
        let note_path = self.settings_note_path.clone();
        if !note_path.is_empty()
            && !changed.is_empty()
            && let Some(bytes) = self.read_disk(&note_path, MAX_CONFIG_BYTES)
        {
            {
                let mut note = brulion_qt::from_utf8(&bytes);
                if settingsnote::is_settings_note(&note) {
                    for (key, value) in changed.iter() {
                        note = settingsnote::with_setting(&note, key.as_str(), value);
                    }
                    let mut flag = false;
                    if !self.write(
                        &note_path,
                        note.as_bytes(),
                        ChangeSource::User,
                        true,
                        None,
                        None,
                        &mut flag,
                        None,
                    ) {
                        return false;
                    }
                }
            }
        }
        let bytes = serialize_vault_config(config, &self.raw_config);
        let mut flag = false;
        self.write(
            VAULT_CONFIG_PATH,
            &bytes,
            ChangeSource::User,
            true,
            None,
            None,
            &mut flag,
            None,
        )
    }

    /// The settings note config() reads over config.json ("" none).
    pub fn settings_note(&self) -> &str {
        &self.settings_note_path
    }

    /// The settings note's text as last read ("" none).
    pub fn settings_note_text(&self) -> &str {
        &self.settings_note_text
    }

    /// The settings in use as config.json's JSON (unknown keys kept).
    pub fn config_json(&self) -> Vec<u8> {
        serialize_vault_config(&self.config, &self.raw_config)
    }

    // --- queries (cached, no disk access) ---------------------------------------------------

    /// Tracked, non-ignored files (conflict copies included), sorted by path.
    pub fn files(&self) -> Vec<FileStat> {
        self.files_where(|_| true)
    }

    /// Those of [`Self::files`] that `is_wanted` takes; the others are not copied.
    pub fn files_where(&self, is_wanted: impl Fn(&FileStat) -> bool) -> Vec<FileStat> {
        let mut sorted = self.sorted_files.borrow_mut();
        if sorted.is_none() {
            let mut list: Vec<FileStat> = self
                .files
                .values()
                .filter(|s| !paths::is_ignored(&s.path))
                .cloned()
                .collect();
            crate::types::sort_by_path(&mut list);
            *sorted = Some(list);
        }
        let list = sorted.iter().flatten();
        list.filter(|stat| is_wanted(stat)).cloned().collect()
    }

    /// Tracked, non-ignored encrypted note paths (`.mdenc`, `.encrypted`, any case) matching
    /// `is_wanted`, without touching or rebuilding `sorted_files`.
    pub fn encrypted_file_paths(&self, is_wanted: impl Fn(&str) -> bool) -> Vec<VaultPath> {
        self.encrypted_files
            .iter()
            .filter(|path| is_wanted(path))
            .cloned()
            .collect()
    }

    /// Whether an on-disk directory entry name matches `wanted_nfc` (already in NFC) ignoring
    /// letter case and Unicode normalization form, without allocating for ASCII or NFC names.
    fn disk_segment_matches(name: &str, wanted_nfc: &str) -> bool {
        if name.is_ascii() && wanted_nfc.is_ascii() {
            return name.eq_ignore_ascii_case(wanted_nfc);
        }
        let name_nfc = brulion_util::unicode::nfc(name);
        brulion_util::unicode::eq_ignore_case(&name_nfc, wanted_nfc)
    }

    fn read_dir_cached<'a>(
        &self,
        cache: &'a mut HashMap<String, Vec<String>>,
        parent: &str,
    ) -> &'a [String] {
        if !cache.contains_key(parent) {
            let names = self
                .fs
                .read_dir(&self.abs_of_disk_rel(parent))
                .unwrap_or_default();
            cache.insert(parent.to_owned(), names);
        }
        cache.get(parent).map_or(&[], Vec::as_slice)
    }

    fn files_on_disk_in_matching(
        &self,
        folders: &[&str],
        raw_filter: impl Fn(&str) -> bool,
        is_wanted: impl Fn(&str) -> bool,
    ) -> Vec<VaultPath> {
        // Cache directory listings for this single call so probing several folders (e.g. root +
        // `journals` + `newPagesFolder`) reads shared ancestor directories only once.
        let mut dir_cache: HashMap<String, Vec<String>> = HashMap::new();
        let mut resolved_dirs: Vec<String> = Vec::new();
        let mut seen_dirs: HashSet<String> = HashSet::new();
        for &folder in folders {
            let mut current = vec![String::new()];
            for segment in folder.split('/').filter(|s| !s.is_empty()) {
                let wanted_nfc = brulion_util::unicode::nfc(segment);
                let mut next = Vec::new();
                for parent in &current {
                    let matching_rels: Vec<String> = self
                        .read_dir_cached(&mut dir_cache, parent)
                        .iter()
                        .filter(|name| Self::disk_segment_matches(name, &wanted_nfc))
                        .map(|name| {
                            if parent.is_empty() {
                                name.clone()
                            } else {
                                format!("{parent}/{name}")
                            }
                        })
                        .collect();
                    for rel in matching_rels {
                        let abs = self.abs_of_disk_rel(&rel);
                        let meta = self.fs.metadata(&abs);
                        if meta.is_some_and(|m| {
                            m.is_dir() && (!m.is_symlink || self.follows_link(&abs, parent))
                        }) {
                            next.push(rel);
                        }
                    }
                }
                current = next;
                if current.is_empty() {
                    break;
                }
            }
            for dir in current {
                if seen_dirs.insert(dir.clone()) {
                    resolved_dirs.push(dir);
                }
            }
        }
        let mut out = Vec::new();
        for parent in &resolved_dirs {
            let matching_files: Vec<(VaultPath, String)> = self
                .read_dir_cached(&mut dir_cache, parent)
                .iter()
                .filter(|name| raw_filter(name))
                .filter_map(|name| {
                    let rel = if parent.is_empty() {
                        name.clone()
                    } else {
                        format!("{parent}/{name}")
                    };
                    let path = paths::normalize(&rel);
                    is_wanted(&path).then_some((path, rel))
                })
                .collect();
            for (path, rel) in matching_files {
                let meta = self.fs.metadata(&self.abs_of_disk_rel(&rel));
                if meta.is_some_and(|m| m.is_file() && !m.is_symlink) {
                    out.push(path);
                }
            }
        }
        out
    }

    /// The files right in `folder` as they are on the disk now, listed by a scan or not, that
    /// `is_wanted` takes by their vault path. The folder is found under every name on the disk that
    /// differs from `folder` in letter case and Unicode form alone, as a sync between devices may
    /// change both. Like a scan it goes into no linked folder the vault does not follow, and a link
    /// to a file is none of its files.
    pub fn files_on_disk(&self, folder: &str, is_wanted: impl Fn(&str) -> bool) -> Vec<VaultPath> {
        self.files_on_disk_in_matching(&[folder], |_| true, is_wanted)
    }

    /// Encrypted note files (`.mdenc`, `.encrypted`, any case) right in `folder` as they are on
    /// the disk now, listed by a scan or not, that `is_wanted` takes by their normalized vault
    /// path. Pre-filters raw directory entries by encrypted extension before any path
    /// normalization or metadata lookup so folders with hundreds of plain `.md` files incur
    /// near-zero overhead.
    pub fn encrypted_files_on_disk(
        &self,
        folder: &str,
        is_wanted: impl Fn(&str) -> bool,
    ) -> Vec<VaultPath> {
        self.files_on_disk_in_matching(
            &[folder],
            brulion_markdown::is_encrypted_note_path,
            is_wanted,
        )
    }

    /// Like [`Self::encrypted_files_on_disk`], across multiple folders in one call (reading shared
    /// ancestor directories such as the vault root at most once).
    pub fn encrypted_files_on_disk_in(
        &self,
        folders: &[&str],
        is_wanted: impl Fn(&str) -> bool,
    ) -> Vec<VaultPath> {
        self.files_on_disk_in_matching(folders, brulion_markdown::is_encrypted_note_path, is_wanted)
    }

    /// The notebook's own data files inside `.brulion/` ([`crate::config::is_notebook_data_file`]:
    /// `.brulion/config.json`, `.brulion/dictionary.txt`, and `.brulion/comments/*.md`),
    /// sorted by path.
    ///
    /// [`Self::files`] omits `.brulion/**`, and the vault does not watch `.brulion/` on every
    /// platform, so this inspects the file system directly and takes any new, changed, or vanished
    /// regular files into the vault's cache as external changes. Pending async writes to these
    /// files are settled first. Symlinks, folders, hidden/temporary names, and names containing a
    /// backslash are skipped; if `.brulion` or `.brulion/comments` exists on disk as a folder but
    /// cannot be listed, already-known cached entries below it are kept so callers do not mistake
    /// an unreadable folder for deletions.
    pub fn notebook_data_files(&mut self) -> Vec<FileStat> {
        self.config_data_files(&NOTEBOOK_SETTINGS_FILES, COMMENTS_FOLDER, |path| {
            is_notebook_data_file(path) && !is_notebook_settings_file(path)
        })
    }

    /// The notebook's persisted AI chat threads ([`crate::config::is_chat_data_file`]: a `.json`
    /// file right in `.brulion/chats`, conflict copies such as
    /// `.brulion/chats/t1.conflict-<device>-<stamp>.json` included), sorted by path.
    ///
    /// Kept apart from [`Self::notebook_data_files`], which backups and GitHub publishing read and
    /// which leaves chats out on purpose; sync takes both. Like it, this inspects the file system
    /// directly (the app writes the threads beside the vault, not through it), takes new, changed,
    /// or vanished threads into the vault's cache as external changes, and skips symlinks,
    /// folders, hidden/temporary names, other extensions, and names containing a backslash. An
    /// unreadable `.brulion` or `.brulion/chats` keeps the already-known threads.
    pub fn chat_data_files(&mut self) -> Vec<FileStat> {
        self.config_data_files(&[], CHATS_FOLDER, is_chat_data_file)
    }

    /// The conflict copies of the notebook's settings ([`crate::config::is_config_conflict_copy`]:
    /// `.brulion/config.conflict-<device>-<stamp>.json`, `.brulion/config.sync-conflict-….json`),
    /// sorted by path.
    ///
    /// A sync keeps the other side's settings in such a copy when the two could not be merged.
    /// The copy stays on this device — neither [`Self::files`] nor [`Self::notebook_data_files`]
    /// lists it, so no sync, backup or publishing takes it along — until the Sync Center resolves
    /// it; the conflict detectors of the syncs read this list so that one copy is never made twice.
    /// Like [`Self::notebook_data_files`], this inspects `.brulion` directly, takes new, changed,
    /// or vanished copies into the vault's cache as external changes, and skips symlinks, folders
    /// and other names; an unreadable `.brulion` keeps the already-known copies.
    pub fn settings_conflict_files(&mut self) -> Vec<FileStat> {
        self.config_data_files(&[], util::CONFIG_FOLDER, is_config_conflict_copy)
    }

    /// The data files of the settings folder: the files `settings_files` names and the files
    /// right in `folder` that `in_folder` accepts (never `folder` itself).
    fn config_data_files(
        &mut self,
        settings_files: &[&str],
        folder: &str,
        in_folder: fn(&str) -> bool,
    ) -> Vec<FileStat> {
        let is_settings = |path: &str| settings_files.contains(&path);
        let is_data = |path: &str| is_settings(path) || in_folder(path);
        if !self.is_open || self.root_problem(false).is_some() {
            return Vec::new();
        }
        if self.writes.iter().any(|job| is_data(&job.path)) {
            self.settle_writes();
        }
        let cached_data_files = |files: &HashMap<VaultPath, FileStat>, folder_only: bool| {
            let mut list: Vec<FileStat> = files
                .values()
                .filter(|s| {
                    if folder_only {
                        in_folder(&s.path)
                    } else {
                        is_data(&s.path)
                    }
                })
                .cloned()
                .collect();
            crate::types::sort_by_path(&mut list);
            list
        };
        let config_dir_abs = self.abs_path(util::CONFIG_FOLDER);
        let config_dir_meta = self.fs.metadata(&config_dir_abs);
        let config_dir_ok = config_dir_meta.as_ref().is_some_and(|meta| {
            meta.is_dir()
                && (!meta.is_symlink || self.follows_link(&config_dir_abs, ""))
                && !self.behind_unfollowed_link(util::CONFIG_FOLDER)
        });
        if config_dir_ok
            && !config_dir_meta
                .as_ref()
                .and_then(|m| m.target.as_ref())
                .is_some_and(|t| t.readable && t.executable)
        {
            return cached_data_files(&self.files, false);
        }

        let mut on_disk: HashMap<VaultPath, FileStat> = HashMap::new();
        let mut dirty: BTreeSet<VaultPath> = BTreeSet::new();
        let mut vanished: Vec<VaultPath> = Vec::new();
        let mut preserved: Vec<FileStat> = Vec::new();
        let mut folder_vanished = false;
        let mut temp_spellings: Vec<VaultPath> = Vec::new();

        if !config_dir_ok {
            for path in self.files.keys() {
                if is_data(path) {
                    vanished.push(path.clone());
                }
            }
            folder_vanished = self.dirs.contains_key(folder);
        } else {
            for &settings in settings_files {
                match self.disk_stat(settings).filter(|st| !st.is_dir) {
                    Some(disk) => {
                        if self.stale_content.contains(settings)
                            || self
                                .files
                                .get(settings)
                                .is_none_or(|known| !same_stat(known, &disk))
                        {
                            dirty.insert(settings.to_owned());
                        }
                        on_disk.insert(settings.to_owned(), disk);
                    }
                    None => {
                        if self.files.contains_key(settings) {
                            vanished.push(settings.to_owned());
                        }
                    }
                }
            }
            if !self.is_dir_on_disk(folder) {
                for path in self.files.keys() {
                    if in_folder(path) {
                        vanished.push(path.clone());
                    }
                }
                folder_vanished = self.dirs.contains_key(folder);
            } else {
                let folder_abs = self.abs_path(folder);
                let folder_readable = self
                    .fs
                    .metadata(&folder_abs)
                    .and_then(|m| m.target)
                    .is_some_and(|t| t.readable && t.executable);
                let listed = if folder_readable {
                    self.fs.read_dir(&folder_abs).ok()
                } else {
                    None
                };
                match listed {
                    None => {
                        preserved.extend(cached_data_files(&self.files, true));
                    }
                    Some(mut names) => {
                        names.sort_by(|a, b| qstring_cmp(a, b));
                        let folder_rel = self.disk_rel(folder);
                        let mut seen: HashSet<VaultPath> = HashSet::new();
                        for name in names {
                            if name.contains('\\') {
                                continue;
                            }
                            let path = paths::join(folder, &name);
                            if !in_folder(&path) {
                                continue;
                            }
                            let disk_rel = format!("{folder_rel}/{name}");
                            let abs = self.abs_of_disk_rel(&disk_rel);
                            let Some(meta) = self.fs.metadata(&abs) else {
                                continue;
                            };
                            if meta.is_symlink || !meta.is_file() || !seen.insert(path.clone()) {
                                continue;
                            }
                            let disk = stat_of(&meta, &path);
                            let spelling_differs = self.disk_rel(&path) != disk_rel;
                            if spelling_differs {
                                if !self.files.contains_key(&path) {
                                    temp_spellings.push(path.clone());
                                }
                                self.remember_disk_name(&path, &disk_rel);
                            }
                            if self.stale_content.contains(&path)
                                || self
                                    .files
                                    .get(&path)
                                    .is_none_or(|known| !same_stat(known, &disk))
                                || spelling_differs
                            {
                                dirty.insert(path.clone());
                            }
                            on_disk.insert(path, disk);
                        }
                        for path in self.files.keys() {
                            if in_folder(path) && !on_disk.contains_key(path) {
                                vanished.push(path.clone());
                            }
                        }
                    }
                }
            }
        }

        let mut changes = if dirty.is_empty() {
            Vec::new()
        } else {
            let scope = ScanScope {
                files: dirty,
                ..Default::default()
            };
            self.reconcile(&scope, ChangeSource::External)
        };
        for path in temp_spellings {
            if !self.files.contains_key(&path) {
                self.disk_names.remove(&path);
            }
        }
        if !vanished.is_empty() || folder_vanished {
            if let Some(problem) = self.root_problem(true) {
                self.set_scan_status(problem);
            } else {
                vanished.sort_by(|a, b| qstring_cmp(a, b));
                let reason = change_source_name(ChangeSource::External);
                for path in vanished {
                    if self.files.contains_key(&path) {
                        self.snapshot_outside_change(&path, reason);
                        self.unwatch(&path);
                        self.untrack_file(&path);
                        changes.push(VaultChange::new(
                            ChangeType::Deleted,
                            path,
                            ChangeSource::External,
                        ));
                    }
                }
                if folder_vanished && self.dirs.contains_key(folder) {
                    self.unwatch(folder);
                    self.untrack_dir(folder);
                }
                self.sync_config_folder_watch();
            }
        }
        self.finish(changes, 0);

        let mut out: Vec<FileStat> = on_disk
            .into_iter()
            .map(|(path, disk)| self.files.get(&path).cloned().unwrap_or(disk))
            .collect();
        out.extend(preserved);
        crate::types::sort_by_path(&mut out);
        out
    }

    /// Markdown files (.md, .markdown), sorted by path.
    pub fn markdown_files(&self) -> Vec<FileStat> {
        if self.sorted_markdown.borrow().is_none() {
            let list: Vec<FileStat> = self
                .files()
                .into_iter()
                .filter(|s| paths::is_markdown(&s.path))
                .collect();
            *self.sorted_markdown.borrow_mut() = Some(list);
        }
        self.sorted_markdown.borrow().clone().unwrap_or_default()
    }

    /// Tracked folders (also empty ones), sorted by path.
    pub fn folders(&self) -> Vec<FileStat> {
        let mut sorted = self.sorted_dirs.borrow_mut();
        if sorted.is_none() {
            let mut list: Vec<FileStat> = self.dirs.values().cloned().collect();
            crate::types::sort_by_path(&mut list);
            *sorted = Some(list);
        }
        sorted.clone().unwrap_or_default()
    }

    /// True if a tracked file or folder is known at `path` (also the config file).
    pub fn exists(&mut self, path: &str) -> bool {
        let p = paths::normalize(path);
        self.settle_writes_to(&p);
        !p.is_empty() && (self.files.contains_key(&p) || self.dirs.contains_key(&p))
    }

    pub fn stat(&mut self, path: &str) -> Option<FileStat> {
        let p = paths::normalize(path);
        self.settle_writes_to(&p);
        self.known_stat(&p)
    }

    /// `path` spelled like the tracked files and folders it differs from only in letter case,
    /// segment by segment.
    pub fn existing_case(&self, path: &str) -> VaultPath {
        self.existing_case_of(&paths::normalize(path), false)
    }

    // --- reading and writing ----------------------------------------------------------------

    /// Content of a text file (UTF-8, a leading BOM stripped); `None` when it cannot be read
    /// ([`Self::error_string`]).
    pub fn read_text(&mut self, path: &str) -> Option<String> {
        self.settle_writes();
        let (_, text) = self.read_file(&paths::normalize(path), true)?;
        text.map(|t| t.to_string())
    }

    /// [`Self::read_text`] giving the very text the vault keeps (shared, no copy).
    pub fn read_text_shared(&mut self, path: &str) -> Option<Arc<str>> {
        self.settle_writes();
        self.read_file(&paths::normalize(path), true)?.1
    }

    /// Reads the file at `absolute` ([`Self::absolute_path`] of `path`, taken on the vault's
    /// thread) as read_text() reads it, touching no vault state: thread-safe. The vault learns of
    /// it only through [`Self::adopt_read`].
    pub fn read_detached(fs: &dyn VaultFs, path: &str, absolute: &str) -> DetachedRead {
        let mut out = DetachedRead {
            path: paths::normalize(path),
            ..Default::default()
        };
        out.tracked = util::is_tracked(&out.path);
        if let Some(meta) = fs.metadata(absolute)
            && meta.is_file()
        {
            out.stat_before = Some(stat_of(&meta, path));
        }
        match util::read_content(fs, absolute, MAX_READ_BYTES as u64) {
            ContentRead::Ok(bytes) => {
                out.ok = true;
                out.hash = brulion_text::fnv1a64_hex(&bytes);
                let text = util::decode_utf8(&bytes);
                out.text_encodes_back = ContentCache::encodes_back(&bytes, &text);
                out.text = Arc::from(text);
                out.bytes = bytes;
            }
            read => out.error = Self::read_failure(&read),
        }
        out
    }

    /// The vault's file system (for [`Self::read_detached`] on another thread).
    pub fn fs(&self) -> Arc<dyn VaultFs> {
        self.fs.clone()
    }

    /// On the vault's thread: records a detached read exactly as read_text() would have.
    pub fn adopt_read(&mut self, read: &DetachedRead) {
        self.settle_writes();
        let path = read.path.clone();
        if !self.require_open() || path.is_empty() {
            return;
        }
        if !read.ok {
            self.fail(tr("Cannot read %1: %2", &[&path, &read.error]));
            if self.files.contains_key(&path) {
                self.schedule_check(&path);
            }
            return;
        }
        if read.tracked {
            self.take_read(
                &path,
                read.stat_before.as_ref(),
                &read.bytes,
                true,
                &read.hash,
                Some(read.text.clone()),
                Some(read.text_encodes_back),
            );
        }
    }

    pub fn read_binary(&mut self, path: &str) -> Option<Vec<u8>> {
        self.settle_writes();
        self.read_file(&paths::normalize(path), false)
            .map(|(bytes, _)| bytes)
    }

    /// Atomic write; see the semantics. Reports Created or Modified with `source`.
    pub fn write_text(&mut self, path: &str, content: &str, source: ChangeSource) -> bool {
        self.wait_for_writes();
        let mut flag = false;
        self.write(
            &paths::normalize(path),
            content.as_bytes(),
            source,
            true,
            None,
            None,
            &mut flag,
            None,
        )
    }

    pub fn write_binary(&mut self, path: &str, data: &[u8], source: ChangeSource) -> bool {
        self.wait_for_writes();
        let mut flag = false;
        self.write(
            &paths::normalize(path),
            data,
            source,
            false,
            None,
            None,
            &mut flag,
            None,
        )
    }

    /// Compare-and-swap: writes `content` like write_text() only when the file's text on disk
    /// equals `expected` — or when the file does not exist. Otherwise the other program's change
    /// is taken in and Changed returned.
    pub fn write_text_if_unchanged(
        &mut self,
        raw_path: &str,
        content: &str,
        expected: &str,
        source: ChangeSource,
    ) -> WriteOutcome {
        // The exact bytes decide, never a hash.
        let same = |there: Option<&[u8]>| there.is_none_or(|b| util::decode_utf8(b) == expected);
        self.write_if(raw_path, content.as_bytes(), true, &same, source)
    }

    /// [`Self::write_text_if_unchanged`] of a file that has to be there still: one that was deleted,
    /// renamed or encrypted since is not made again.
    pub fn replace_text_if_unchanged(
        &mut self,
        raw_path: &str,
        content: &str,
        expected: &str,
        source: ChangeSource,
    ) -> WriteOutcome {
        let same = |there: Option<&[u8]>| there.is_some_and(|b| util::decode_utf8(b) == expected);
        self.write_if(raw_path, content.as_bytes(), true, &same, source)
    }

    /// [`Self::write_text_if_unchanged`] over a file whose very bytes are known, encrypted ones
    /// among them, or that is no text file by its name: a file that is gone is a change, too.
    pub fn write_text_over(
        &mut self,
        raw_path: &str,
        content: &str,
        read: &[u8],
        source: ChangeSource,
    ) -> WriteOutcome {
        let same = |there: Option<&[u8]>| there == Some(read);
        self.write_if(raw_path, content.as_bytes(), true, &same, source)
    }

    /// [`Self::write_text_if_unchanged`] for a file's bytes, where `None` expects no file: one that
    /// appeared since, or is gone, is a change too.
    pub fn write_binary_if_unchanged(
        &mut self,
        raw_path: &str,
        data: &[u8],
        expected: Option<&[u8]>,
        source: ChangeSource,
    ) -> WriteOutcome {
        self.write_if(raw_path, data, false, &|there| there == expected, source)
    }

    /// Writes only when `same` takes what is on the disk (`None`: no file), checked again right
    /// before the rename.
    fn write_if(
        &mut self,
        raw_path: &str,
        content: &[u8],
        as_text: bool,
        same: &dyn Fn(Option<&[u8]>) -> bool,
        source: ChangeSource,
    ) -> WriteOutcome {
        self.wait_for_writes();
        if !self.require_open() || !self.require_storage() {
            return WriteOutcome::Failed;
        }
        let path = paths::normalize(raw_path);
        if path.is_empty() {
            self.fail("Cannot write: empty path".to_string());
            return WriteOutcome::Failed;
        }
        self.resolve_spelling(&path);
        let mut mark = util::mark_before_read(self.fs.as_ref(), &self.abs_path(&path));
        let disk = self.disk_stat(&path);
        let marked = match &disk {
            Some(d) => !d.is_dir,
            None => mark.absent,
        };
        let mut read: Option<DiskRead> = None;
        if let Some(d) = disk.as_ref().filter(|d| !d.is_dir) {
            let Some(bytes) = self.read_disk(&path, MAX_READ_BYTES) else {
                self.fail(tr("Cannot read %1", &[&path]));
                return WriteOutcome::Failed;
            };
            mark.bytes = bytes.clone();
            read = Some(DiskRead {
                stat: d.clone(),
                bytes,
            });
        }
        let there = read.as_ref().map(|r| r.bytes.as_slice());
        if !same(there) {
            if util::is_tracked(&path) {
                if let (Some(hash), Some(bytes)) = (self.hashes.get(&path), there)
                    && *hash != brulion_text::fnv1a64_hex(bytes)
                {
                    self.stale_content.insert(path.clone());
                }
                let scope = ScanScope {
                    files: [path.clone()].into(),
                    ..Default::default()
                };
                let changes = self.reconcile(&scope, ChangeSource::External);
                self.finish(changes, 0);
            }
            return WriteOutcome::Changed;
        }
        let mut changed_meanwhile = false;
        if self.write(
            &path,
            content,
            source,
            as_text,
            read.as_ref(),
            marked.then_some(&mark),
            &mut changed_meanwhile,
            None,
        ) {
            WriteOutcome::Written
        } else if changed_meanwhile {
            WriteOutcome::Changed
        } else {
            WriteOutcome::Failed
        }
    }

    /// Writes a new file at `path`, or at "Name 2.ext", … when `path` is taken. Returns the path
    /// used, or "" on failure.
    pub fn create(&mut self, path: &str, content: &str, source: ChangeSource) -> VaultPath {
        self.wait_for_writes();
        self.create_at(path, content.as_bytes(), source, true, None)
    }

    pub fn create_binary(&mut self, path: &str, data: &[u8], source: ChangeSource) -> VaultPath {
        self.wait_for_writes();
        self.create_at(path, data, source, false, None)
    }

    /// A file to write `path`'s next content into piece by piece before write_staged() or
    /// create_staged() puts it in place: its absolute path and the open file, or `None`.
    pub fn new_staging_file(
        &mut self,
        raw_path: &str,
    ) -> Option<(String, Box<dyn crate::fs::FsWriter>)> {
        self.wait_for_writes();
        if !self.require_open() || !self.require_storage() {
            return None;
        }
        let path = self.existing_case_of(&paths::normalize(raw_path), true);
        if path.is_empty() {
            self.fail("Cannot write: empty path".to_string());
            return None;
        }
        let dir = paths::dirname(&path).to_string();
        if self.behind_unfollowed_link(&path) {
            self.fail(tr(
                "Cannot write %1: %2",
                &[&path, "it is in a linked folder that is not followed"],
            ));
            return None;
        }
        let mut changes = Vec::new();
        let made = self.ensure_dirs(&dir, &mut changes);
        self.finish(changes, 0);
        if !made {
            return None;
        }
        match util::create_own_temp(self.fs.as_ref(), &self.abs_path(&dir)) {
            Ok(made) => Some(made),
            Err(error) => {
                self.fail(tr("Cannot write %1: %2", &[&path, &error]));
                None
            }
        }
    }

    /// write_binary() of the content of `staged_file`; the staged file is gone afterwards.
    pub fn write_staged(&mut self, path: &str, staged_file: &str, source: ChangeSource) -> bool {
        self.wait_for_writes();
        let staged = self.read_staged(staged_file);
        let mut flag = false;
        let ok = staged.as_ref().is_some_and(|staged| {
            self.write(
                &paths::normalize(path),
                &[],
                source,
                false,
                None,
                None,
                &mut flag,
                Some(staged),
            )
        });
        self.fs.remove_file(staged_file);
        ok
    }

    /// create_binary() of the content of a staged file; the staged file is gone afterwards.
    pub fn create_staged(
        &mut self,
        path: &str,
        staged_file: &str,
        source: ChangeSource,
    ) -> VaultPath {
        self.wait_for_writes();
        let staged = self.read_staged(staged_file);
        let used = match &staged {
            Some(staged) => self.create_at(path, &[], source, false, Some(staged)),
            None => String::new(),
        };
        self.fs.remove_file(staged_file);
        used
    }

    /// create_binary() of the bytes of the file `source_file` (anywhere, left as it is), copied
    /// in pieces into a staging file of `path`.
    pub fn create_binary_from(
        &mut self,
        path: &str,
        source_file: &str,
        source: ChangeSource,
    ) -> VaultPath {
        let reader = match self.fs.open_read(source_file) {
            Ok(r) => r,
            Err(error) => {
                self.fail(tr("Cannot read %1: %2", &[source_file, &error]));
                return String::new();
            }
        };
        let Some((staging, mut out)) = self.new_staging_file(path) else {
            return String::new();
        };
        let mut write_error: Option<String> = None;
        let read = util::read_pieces(reader, PIECE_BYTES, |piece| {
            if write_error.is_none()
                && let Err(e) = std::io::Write::write_all(&mut out, piece)
            {
                write_error = Some(e.to_string());
            }
        });
        let failure = match (read, write_error) {
            (Err(e), _) | (_, Some(e)) => Some(e),
            _ => std::io::Write::flush(&mut out).err().map(|e| e.to_string()),
        };
        drop(out);
        if let Some(why) = failure {
            self.fail(tr("Cannot write %1: %2", &[path, &why]));
            self.fs.remove_file(&staging);
            return String::new();
        }
        self.create_staged(path, &staging, source)
    }

    /// The file at `path`, open for reading piece by piece, with read_binary()'s refusals but no
    /// size limit.
    pub fn open_for_reading(&mut self, raw_path: &str) -> Option<Box<dyn std::io::Read + Send>> {
        self.settle_writes();
        if !self.require_open() {
            return None;
        }
        let path = paths::normalize(raw_path);
        if path.is_empty() {
            self.fail("Cannot read: empty path".to_string());
            return None;
        }
        self.resolve_spelling(&path);
        if self.behind_unfollowed_link(&path) {
            self.fail(tr(
                "Cannot read %1: %2",
                &[&path, "it is in a linked folder that is not followed"],
            ));
            return None;
        }
        let abs = self.abs_path(&path);
        let meta = self.fs.metadata(&abs);
        if meta.as_ref().is_some_and(|m| m.is_symlink) {
            self.fail(tr(
                "Cannot read %1: %2",
                &[&path, "links to files are not followed"],
            ));
            return None;
        }
        if meta.as_ref().is_some_and(|m| m.is_dir()) {
            self.fail(tr("Cannot read %1: %2", &[&path, "it is a folder"]));
            return None;
        }
        match self.fs.open_read(&abs) {
            Ok(r) => Some(r),
            Err(error) => {
                self.fail(tr("Cannot read %1: %2", &[&path, &error]));
                None
            }
        }
    }

    /// Creates a folder (and missing parents).
    pub fn create_folder(&mut self, path: &str) -> bool {
        self.wait_for_writes();
        if !self.require_open() || !self.require_storage() {
            return false;
        }
        let p = paths::normalize(path);
        if p.is_empty() {
            return self.fail("Cannot create a folder with an empty name".to_string());
        }
        if self.files.contains_key(&p) {
            return self.fail(tr(
                "Cannot create the folder %1: a file with that name exists",
                &[&p],
            ));
        }
        let mut changes = Vec::new();
        let ok = self.ensure_dirs(&p, &mut changes);
        self.finish(changes, 0);
        ok
    }

    // --- device-local state ------------------------------------------------------------------

    /// Another vault of the same device state follows this notebook (the app's own, beside the
    /// extensions'): what others change or delete goes into the history there, and never from here.
    /// This one hears of it later, and a text that was purged by then — of a note that is encrypted
    /// now — would come back into the history in plain. Before its own writes it still keeps what
    /// it writes over.
    pub fn leave_outside_changes_to_another(&mut self) {
        self.snapshots_outside_changes = false;
    }

    /// Version history (`None` without a device state folder).
    pub fn history(&self) -> Option<&Arc<History>> {
        self.history.as_ref()
    }

    /// Device-local key/value store of this vault. Keys starting with "trash/" belong to the vault.
    pub fn store(&mut self) -> &mut LocalStore {
        &mut self.store
    }

    /// The store, read-only.
    pub fn store_ref(&self) -> &LocalStore {
        &self.store
    }

    /// Clock for trash stamps and History.
    pub fn set_clock(&mut self, clock: Arc<dyn VaultClock>) {
        if let Some(history) = &self.history {
            history.set_clock(clock.clone());
        }
        self.clock = clock;
    }

    /// History reason of the snapshots taken before this vault's own writes ("" = the name of the
    /// write's source).
    pub fn set_history_reason(&mut self, reason: &str) {
        self.history_reason = reason.to_string();
    }

    pub fn history_reason(&self) -> &str {
        &self.history_reason
    }

    /// Is the content cache's entry of `path` kept as text (tests)?
    pub fn caches_as_text(&self, path: &str) -> bool {
        self.contents.holds_text(&paths::normalize(path))
    }

    /// The text the content cache shares for `path` (tests).
    pub fn cached_text(&self, path: &str) -> Option<Arc<str>> {
        self.contents.text(&paths::normalize(path))
    }

    /// Whether the content cache holds `path` (tests).
    pub fn caches(&self, path: &str) -> bool {
        self.contents.contains(&paths::normalize(path))
    }

    /// The content cache's limit (tests).
    pub fn set_content_cache_limit(&mut self, limit: i64) {
        self.contents.set_limit(limit);
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        self.abandon_writes();
        self.stop_watching();
        self.store.flush();
    }
}

#[cfg(test)]
mod encrypted_scan_tests {
    use std::collections::HashMap;
    use std::io::Read;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use jiff::tz::TimeZone;

    use crate::fs::{CreateError, FsWriter, Meta, Replaced, VaultClock, VaultFs};
    use crate::memfs::MemFs;
    use crate::{ChangeSource, Vault};

    #[derive(Debug)]
    struct FixedClock;
    impl VaultClock for FixedClock {
        fn now_ms(&self) -> i64 {
            1_791_972_672_000
        }
        fn time_zone(&self) -> TimeZone {
            TimeZone::UTC
        }
    }

    struct CountingFs {
        inner: MemFs,
        read_dir_calls: Arc<Mutex<HashMap<String, usize>>>,
        total_read_dirs: Arc<AtomicUsize>,
    }

    impl CountingFs {
        fn new(inner: MemFs) -> Self {
            Self {
                inner,
                read_dir_calls: Arc::new(Mutex::new(HashMap::new())),
                total_read_dirs: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl VaultFs for CountingFs {
        fn metadata(&self, path: &str) -> Option<Meta> {
            self.inner.metadata(path)
        }
        fn canonical_path(&self, path: &str) -> Option<String> {
            self.inner.canonical_path(path)
        }
        fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
            self.total_read_dirs.fetch_add(1, Ordering::Relaxed);
            *self
                .read_dir_calls
                .lock()
                .expect("lock")
                .entry(path.to_owned())
                .or_insert(0) += 1;
            self.inner.read_dir(path)
        }
        fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
            self.inner.read(path, limit)
        }
        fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
            self.inner.open_read(path)
        }
        fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
            self.inner.create_new(path)
        }
        fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
            self.inner.create_truncate(path)
        }
        fn sync_file(&self, path: &str) -> Result<(), String> {
            self.inner.sync_file(path)
        }
        fn copy_permissions(&self, from: &str, to: &str) {
            self.inner.copy_permissions(from, to);
        }
        fn rename(&self, from: &str, to: &str) -> bool {
            self.inner.rename(from, to)
        }
        fn replace(&self, from: &str, to: &str) -> Replaced {
            self.inner.replace(from, to)
        }
        fn remove_file(&self, path: &str) -> bool {
            self.inner.remove_file(path)
        }
        fn remove_dir(&self, path: &str) -> bool {
            self.inner.remove_dir(path)
        }
        fn remove_dir_all(&self, path: &str) -> bool {
            self.inner.remove_dir_all(path)
        }
        fn create_dir(&self, path: &str) -> bool {
            self.inner.create_dir(path)
        }
        fn create_dir_all(&self, path: &str) -> bool {
            self.inner.create_dir_all(path)
        }
        fn storage_id(&self, path: &str) -> String {
            self.inner.storage_id(path)
        }
        fn syncs(&self) -> bool {
            self.inner.syncs()
        }
        fn monotonic_ns(&self) -> u64 {
            self.inner.monotonic_ns()
        }
        fn sleep_ms(&self, ms: u64) {
            self.inner.sleep_ms(ms);
        }
    }

    #[test]
    fn encrypted_file_paths_tracks_encrypted_notes_without_rebuilding_sorted_files() {
        let fs = MemFs::new();
        let root = "/tmp/enc-track/v";
        assert!(fs.mkdir_p(root));
        assert!(fs.write_file(&format!("{root}/Plain.md"), b"hello", None));
        assert!(fs.write_file(&format!("{root}/Secret.mdenc"), b"{}", None));
        assert!(fs.write_file(&format!("{root}/.trash/Gone.mdenc"), b"{}", None));
        let mut vault = Vault::new(
            root,
            "/tmp/enc-track/state",
            Arc::new(fs.clone()),
            Arc::new(FixedClock),
        );
        vault.open().expect("vault opens");

        // Freshly opened vault has not built `sorted_files`; querying encrypted files must not build it.
        assert!(vault.sorted_files.borrow().is_none());
        assert_eq!(vault.encrypted_file_paths(|_| true), vec!["Secret.mdenc"]);
        assert!(vault.sorted_files.borrow().is_none());

        // Creating a plain file invalidates `sorted_files`; querying encrypted files still keeps it empty.
        assert_eq!(
            vault.create("Another.md", "body", ChangeSource::User),
            "Another.md"
        );
        assert!(vault.sorted_files.borrow().is_none());
        assert_eq!(vault.encrypted_file_paths(|_| true), vec!["Secret.mdenc"]);
        assert!(vault.sorted_files.borrow().is_none());

        // Creating and removing an encrypted file updates the tracked set cleanly.
        assert_eq!(
            vault.create("Legacy.md.encrypted", "{}", ChangeSource::User),
            "Legacy.md.encrypted"
        );
        assert_eq!(
            vault.encrypted_file_paths(|_| true),
            vec!["Legacy.md.encrypted", "Secret.mdenc"]
        );
        assert!(vault.remove("Secret.mdenc", ChangeSource::User));
        assert_eq!(
            vault.encrypted_file_paths(|_| true),
            vec!["Legacy.md.encrypted"]
        );
    }

    #[test]
    fn encrypted_files_on_disk_in_reads_root_once_and_finds_nfd_and_legacy_files() {
        let mem = MemFs::new();
        let root = "/tmp/enc-disk/v";
        assert!(mem.mkdir_p(root));
        for i in 0..100 {
            assert!(mem.write_file(&format!("{root}/Żółw {i}.md"), b"plain", None));
        }
        // Untracked NFD folder + NFD encrypted note, plus legacy `.encrypted` in root.
        assert!(mem.write_file(
            &format!("{root}/S\u{0301}wia\u{0328}teczny/Z\u{0307}o\u{0301}\u{0142}w.mdenc"),
            b"{}",
            None
        ));
        assert!(mem.write_file(&format!("{root}/Stary.MD.ENCRYPTED"), b"{}", None));

        let counting = Arc::new(CountingFs::new(mem.clone()));
        let calls = Arc::clone(&counting.read_dir_calls);
        let mut vault = Vault::new(root, "/tmp/enc-disk/state", counting, Arc::new(FixedClock));
        vault.open().expect("vault opens");

        // Reset counters after open().
        calls.lock().expect("lock").clear();

        let mut found = vault
            .encrypted_files_on_disk_in(&["", "journals", "Notatki", "Świąteczny"], |_| true);
        found.sort();
        assert_eq!(found, vec!["Stary.MD.ENCRYPTED", "Świąteczny/Żółw.mdenc"]);
        // Probing four folders sharing the vault root must read the root directory only once.
        assert_eq!(
            calls.lock().expect("lock").get(root).copied().unwrap_or(0),
            1
        );
    }
}
