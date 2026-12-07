//! The project file index of the app — the port of `FileIndexCache` and `CodeFileIndex`
//! (`src/app/codefiles/codefileindex.cpp`, docs/CODE-FILES.md "The index").
//!
//! [`FileIndexCache`] keeps one `brulion_codefiles::FileIndex` per folder, built off the main
//! thread and shared; [`CodeFileIndex`] is one view of it — a folder, a query, the ranked rows —
//! for the file picker and a thread's @-mentions.
//!
//! Building: `git -C <folder> ls-files -co --exclude-standard -z` (through the host's processes:
//! no shell, no prompts, read-only), its output parsed in the host's background; no git, or no
//! repository: a walk of the folder there ([`FileIndex::walk`] over [`CodeFs`]). At most 200 000
//! entries. While a build runs the last index answers. `refresh` builds again (a build already
//! running is followed by one more); a `live` view refreshes every 15 s; at most 8 folders are
//! kept (the least recently asked for goes).
//!
//! # What the host drives
//!
//! The C++ followed the disk with a `QFileSystemWatcher` and timers; here the cache says what it
//! wants as [`CacheEvent`]s (`take_events()`) and the host answers with calls: [`CacheEvent::Watch`]
//! lists the folders to watch for a project (it calls [`FileIndexCache::changed_on_disk`] when one
//! changes), [`CacheEvent::StartWatchTimer`] asks for [`FileIndexCache::fire_watch_timer`] after
//! [`WATCH_DELAY_MS`], [`CacheEvent::StartPollTimer`] (polling, on Windows) for
//! [`FileIndexCache::poll`] every [`POLL_MS`]. [`CacheEvent::Updated`] goes to every view
//! ([`CodeFileIndex::cache_updated`]) and search ([`crate::search::CodeSearch::cache_updated`]).
//!
//! # Differences from the C++
//!
//! * Positions of the matched letters are byte offsets; the rows' markup is the same text.
//! * The cache is an object the facade owns and passes to the views (the C++ had one singleton).
//! * Queries of an index bigger than [`SYNC_QUERY_LIMIT`] go to the host's [`Background`]; the
//!   newest query's result is kept.

use brulion_codefiles::{
    DEFAULT_MAX_ENTRIES, DirEntry, FileIndex, Hit, Kinds, WalkFs, clean_relative_path,
};
use brulion_util::colors::{color_hex, parse_color};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::files::file_icon;
use crate::host::CodeFs;
use crate::runtime::{
    Background, GitOptions, RunResult, RunSpec, Runner, git_command, on_background,
};

/// The folders kept at most.
pub const MAX_FOLDERS: usize = 8;
/// The folders of one index watched at most (inotify's watches are the system's).
pub const MAX_WATCHED: usize = 2000;
/// The wait after a change before the index is built again.
pub const WATCH_DELAY_MS: u64 = 400;
/// The folders' times compared this often instead of a watcher (Windows, where a watched folder
/// cannot be deleted).
pub const POLL_MS: u64 = 1000;
/// git's output read at most (64 MiB).
pub const MAX_GIT_OUTPUT: usize = 64 * 1024 * 1024;
/// Queries of bigger indexes than this go to the host's background.
pub const SYNC_QUERY_LIMIT: usize = 20_000;
/// A local git command's time limit.
const LOCAL_TIMEOUT_MS: u64 = 60_000;

fn clean_folder(folder: &str) -> String {
    if folder.is_empty() {
        String::new()
    } else {
        brulion_qt::clean_path(folder)
    }
}

/// What the cache asks of the host, and what it tells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CacheEvent {
    /// `updated(folder)`: the folder's index or its building state changed.
    Updated(String),
    /// Watch exactly these folders for `folder`'s index (an earlier set is replaced).
    Watch { folder: String, dirs: Vec<String> },
    /// Stop watching for `folder`.
    Unwatch { folder: String },
    /// Call `fire_watch_timer` after [`WATCH_DELAY_MS`] (a timer already running restarts).
    StartWatchTimer,
    /// Call `poll` every [`POLL_MS`] from now on.
    StartPollTimer,
}

struct Slot {
    index: Option<Arc<FileIndex>>,
    source: String,
    building: bool,
    again: bool,
    used: u64,
    generation: u64,
    /// Its folders watched (not polling).
    watched: Vec<String>,
    /// Polling instead: its folders' modification times as last seen.
    stamps: HashMap<String, i64>,
}

struct CacheInner {
    fs: Arc<dyn CodeFs>,
    background: Rc<dyn Background>,
    runner: Rc<Runner>,
    git_program: String,
    processes_available: bool,
    slots: HashMap<String, Slot>,
    clock: u64,
    changed: Vec<String>,
    polling: bool,
    poll_started: bool,
    stop: Arc<AtomicBool>,
    events: Vec<CacheEvent>,
}

struct FsWalk {
    fs: Arc<dyn CodeFs>,
    root: String,
}

impl WalkFs for FsWalk {
    fn entries(&self, relative: &str) -> Vec<DirEntry> {
        if relative.is_empty() {
            self.fs.list_dir(&self.root)
        } else {
            self.fs.list_dir(&format!("{}/{relative}", self.root))
        }
    }
}

/// The folders' file indexes.
pub struct FileIndexCache {
    inner: Rc<RefCell<CacheInner>>,
}

impl std::fmt::Debug for FileIndexCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileIndexCache")
            .field("folders", &self.inner.borrow().slots.len())
            .finish()
    }
}

type Shared = Rc<RefCell<CacheInner>>;

fn stamp_of(fs: &dyn CodeFs, dir: &str) -> i64 {
    fs.modified_ms(dir).unwrap_or(-1)
}

fn forget(i: &mut CacheInner, folder: &str) {
    let was_watched = i.slots.get(folder).is_some_and(|s| !s.watched.is_empty());
    if let Some(slot) = i.slots.get_mut(folder) {
        slot.watched.clear();
        slot.stamps.clear();
    }
    if was_watched {
        i.events.push(CacheEvent::Unwatch {
            folder: folder.to_string(),
        });
    }
}

fn watch(i: &mut CacheInner, folder: &str) {
    let Some(slot) = i.slots.get(folder) else {
        return;
    };
    let mut wanted = vec![brulion_qt::clean_path(folder)];
    if let Some(index) = &slot.index {
        for sub in index.folders(MAX_WATCHED - 1) {
            wanted.push(brulion_qt::clean_path(&format!("{folder}/{sub}")));
        }
    }
    // (Windows: a watched folder cannot be deleted there while its change handle is open — a
    // worktree removed, a folder deleted by the agent would fail —: its folders' times compared
    // instead.)
    if i.polling {
        let stamps: HashMap<String, i64> = wanted
            .iter()
            .map(|d| (d.clone(), stamp_of(i.fs.as_ref(), d)))
            .collect();
        if let Some(slot) = i.slots.get_mut(folder) {
            slot.stamps = stamps;
        }
        if !i.poll_started {
            i.poll_started = true;
            i.events.push(CacheEvent::StartPollTimer);
        }
        return;
    }
    if let Some(slot) = i.slots.get_mut(folder) {
        slot.watched = wanted.clone();
    }
    i.events.push(CacheEvent::Watch {
        folder: folder.to_string(),
        dirs: wanted,
    });
}

fn changed_on_disk(i: &mut CacheInner, folder: &str) {
    if !i.changed.iter().any(|f| f == folder) {
        i.changed.push(folder.to_string());
    }
    i.events.push(CacheEvent::StartWatchTimer);
}

fn trim(i: &mut CacheInner) {
    while i.slots.len() > MAX_FOLDERS {
        let Some(oldest) = i
            .slots
            .iter()
            .min_by_key(|(_, s)| s.used)
            .map(|(k, _)| k.clone())
        else {
            return;
        };
        forget(i, &oldest);
        i.slots.remove(&oldest);
    }
}

fn finish(shared: &Shared, folder: &str, generation: u64, index: Arc<FileIndex>, source: &str) {
    let again = {
        let mut i = shared.borrow_mut();
        match i.slots.get_mut(folder) {
            Some(slot) if slot.generation == generation => {
                slot.index = Some(index);
                slot.source = source.to_string();
                slot.building = false;
            }
            _ => return,
        }
        watch(&mut i, folder);
        i.slots.get(folder).is_some_and(|s| s.again)
    };
    if again {
        build(shared, folder);
    }
    shared
        .borrow_mut()
        .events
        .push(CacheEvent::Updated(folder.to_string()));
}

fn build(shared: &Shared, folder: &str) {
    let (generation, fs, background, runner, git, available, stop) = {
        let mut i = shared.borrow_mut();
        let Some(slot) = i.slots.get_mut(folder) else {
            return;
        };
        slot.building = true;
        slot.again = false;
        slot.generation += 1;
        let generation = slot.generation;
        i.events.push(CacheEvent::Updated(folder.to_string()));
        (
            generation,
            Arc::clone(&i.fs),
            Rc::clone(&i.background),
            Rc::clone(&i.runner),
            i.git_program.clone(),
            i.processes_available,
            Arc::clone(&i.stop),
        )
    };
    let walk = {
        let shared = Rc::downgrade(shared);
        let folder = folder.to_string();
        let background = Rc::clone(&background);
        move || {
            let root = folder.clone();
            on_background(
                background.as_ref(),
                move || {
                    Arc::new(FileIndex::walk(
                        &FsWalk { fs, root },
                        DEFAULT_MAX_ENTRIES,
                        Some(stop.as_ref()),
                    ))
                },
                move |index| {
                    if let Some(shared) = shared.upgrade() {
                        finish(&shared, &folder, generation, index, "folder");
                    }
                },
            );
        }
    };
    if git.is_empty() || !available {
        walk();
        return;
    }
    let options = GitOptions {
        read_only: true,
        ..GitOptions::default()
    };
    let args: Vec<String> = ["ls-files", "-co", "--exclude-standard", "-z"]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let command = git_command(&git, folder, &args, &options);
    let spec = RunSpec {
        timeout_ms: LOCAL_TIMEOUT_MS,
        max_output: MAX_GIT_OUTPUT,
        name: "git".to_string(),
        ..RunSpec::default()
    };
    let weak: Weak<RefCell<CacheInner>> = Rc::downgrade(shared);
    let folder = folder.to_string();
    runner.run(command, &spec, move |r: RunResult| {
        // (Cut at the limit: what came is more than an index keeps anyway.)
        if !r.ok() && !r.output_cut {
            walk();
            return;
        }
        let mut out = r.out;
        if r.output_cut {
            let keep = out.iter().rposition(|&b| b == 0).map_or(0, |p| p + 1);
            out.truncate(keep);
        }
        let weak = weak.clone();
        on_background(
            background.as_ref(),
            move || Arc::new(FileIndex::from_nul_separated(&out, DEFAULT_MAX_ENTRIES)),
            move |index| {
                if let Some(shared) = weak.upgrade() {
                    finish(&shared, &folder, generation, index, "git");
                }
            },
        );
    });
}

impl FileIndexCache {
    /// `git_program` "" builds every index by a walk; `processes_available` false (WebAssembly)
    /// too.
    pub fn new(
        fs: Arc<dyn CodeFs>,
        background: Rc<dyn Background>,
        runner: Rc<Runner>,
        git_program: &str,
        processes_available: bool,
    ) -> Self {
        Self {
            inner: Rc::new(RefCell::new(CacheInner {
                fs,
                background,
                runner,
                git_program: git_program.to_string(),
                processes_available,
                slots: HashMap::new(),
                clock: 0,
                changed: Vec::new(),
                polling: false,
                poll_started: false,
                stop: Arc::new(AtomicBool::new(false)),
                events: Vec::new(),
            })),
        }
    }

    /// The events since the last call.
    pub fn take_events(&self) -> Vec<CacheEvent> {
        std::mem::take(&mut self.inner.borrow_mut().events)
    }

    /// Tests: git as this program ("" none: every folder is walked).
    pub fn set_git_program(&self, program: &str) {
        self.inner.borrow_mut().git_program = program.to_string();
    }

    /// The index of `folder` as it is now (`None`: none yet); asks for a build when there is none.
    pub fn index(&self, folder: &str) -> Option<Arc<FileIndex>> {
        let key = clean_folder(folder);
        if key.is_empty() {
            return None;
        }
        let known = {
            let mut i = self.inner.borrow_mut();
            i.clock += 1;
            let clock = i.clock;
            match i.slots.get_mut(&key) {
                Some(slot) => {
                    slot.used = clock;
                    Some(slot.index.clone())
                }
                None => {
                    i.slots.insert(
                        key.clone(),
                        Slot {
                            index: None,
                            source: String::new(),
                            building: false,
                            again: false,
                            used: clock,
                            generation: 0,
                            watched: Vec::new(),
                            stamps: HashMap::new(),
                        },
                    );
                    None
                }
            }
        };
        if let Some(index) = known {
            return index;
        }
        build(&self.inner, &key);
        trim(&mut self.inner.borrow_mut());
        self.inner
            .borrow()
            .slots
            .get(&key)
            .and_then(|s| s.index.clone())
    }

    /// A build of `folder`'s index runs.
    pub fn building(&self, folder: &str) -> bool {
        self.inner
            .borrow()
            .slots
            .get(&clean_folder(folder))
            .is_some_and(|s| s.building)
    }

    /// Where the index came from: "git", "folder" (a walk) or "" none yet.
    pub fn source(&self, folder: &str) -> String {
        self.inner
            .borrow()
            .slots
            .get(&clean_folder(folder))
            .map(|s| s.source.clone())
            .unwrap_or_default()
    }

    /// Build `folder`'s index again (the old one answers meanwhile).
    pub fn refresh(&self, folder: &str) {
        let key = clean_folder(folder);
        if key.is_empty() {
            return;
        }
        let state = {
            let mut i = self.inner.borrow_mut();
            match i.slots.get_mut(&key) {
                None => None,
                Some(slot) if slot.building => {
                    slot.again = true;
                    Some(false)
                }
                Some(_) => Some(true),
            }
        };
        match state {
            None => {
                self.index(&key);
            }
            Some(true) => build(&self.inner, &key),
            Some(false) => {}
        }
    }

    /// How many folders of `folder`'s index are watched (or polled).
    pub fn watched_count(&self, folder: &str) -> usize {
        let i = self.inner.borrow();
        match i.slots.get(&clean_folder(folder)) {
            None => 0,
            Some(slot) if i.polling => slot.stamps.len(),
            Some(slot) => slot.watched.len(),
        }
    }

    pub fn polling(&self) -> bool {
        self.inner.borrow().polling
    }

    /// The folders' times compared every [`POLL_MS`] instead of a watcher.
    pub fn set_polling(&self, on: bool) {
        let mut i = self.inner.borrow_mut();
        if on == i.polling {
            return;
        }
        i.polling = on;
        let keys: Vec<String> = i.slots.keys().cloned().collect();
        for key in keys {
            forget(&mut i, &key);
            watch(&mut i, &key);
        }
    }

    /// The host saw a file made, deleted or renamed in one of `folder`'s watched folders.
    pub fn changed_on_disk(&self, folder: &str) {
        changed_on_disk(&mut self.inner.borrow_mut(), folder);
    }

    /// [`WATCH_DELAY_MS`] after a change: the changed folders' indexes are built again.
    pub fn fire_watch_timer(&self) {
        let changed = std::mem::take(&mut self.inner.borrow_mut().changed);
        for folder in changed {
            let known = self.inner.borrow().slots.contains_key(&folder);
            if known {
                self.refresh(&folder);
            }
        }
    }

    /// Polling: the folders' times compared with what was seen; a changed one, its index again.
    pub fn poll(&self) {
        let mut i = self.inner.borrow_mut();
        let mut changed: Vec<String> = Vec::new();
        for (folder, slot) in &i.slots {
            if slot
                .stamps
                .iter()
                .any(|(dir, stamp)| stamp_of(i.fs.as_ref(), dir) != *stamp)
            {
                changed.push(folder.clone());
            }
        }
        changed.sort();
        for folder in changed {
            changed_on_disk(&mut i, &folder);
        }
    }

    /// Stops the walks still going (the cache is gone).
    pub fn stop_walks(&self) {
        self.inner
            .borrow()
            .stop
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

// ---- Rows -----------------------------------------------------------------------------------------

/// A row of a [`CodeFileIndex`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub path: String,
    pub name: String,
    /// The part before the name ("" at the top).
    pub folder: String,
    pub is_folder: bool,
    /// A folder's path with a "/".
    pub title: String,
    /// StyledText, escaped, matched letters bold in the mark colour.
    pub name_markup: String,
    pub folder_markup: String,
    /// "folder", "code", "file-text", "image".
    pub icon_name: String,
}

/// `text` escaped for StyledText, the characters at `positions` (byte offsets in the whole path;
/// `offset` is where `text` starts in it) bold in `mark`.
fn markup(text: &str, positions: &[usize], offset: usize, mark: &str) -> String {
    let mut out = String::with_capacity(text.len() + positions.len() * 32);
    let mut p = 0usize;
    let mut open = false;
    for (i, c) in text.char_indices() {
        while p < positions.len() && (positions[p] as i64 - offset as i64) < i as i64 {
            p += 1;
        }
        let marked = p < positions.len() && positions[p] as i64 - offset as i64 == i as i64;
        if marked && !open {
            out.push_str("<b><font color=\"");
            out.push_str(mark);
            out.push_str("\">");
            open = true;
        } else if !marked && open {
            out.push_str("</font></b>");
            open = false;
        }
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    if open {
        out.push_str("</font></b>");
    }
    out
}

/// The rows of a [`CodeFileIndex`] for `hits` of `index` (pure); `mark` is the colour text.
pub fn file_rows(index: &FileIndex, hits: &[Hit], mark: &str) -> Vec<FileRow> {
    let mut rows = Vec::with_capacity(hits.len());
    for h in hits {
        let path = index.path(h.entry);
        let name_start = index.name_start(h.entry);
        let folder = index.is_folder(h.entry);
        let name = &path[name_start..];
        let parent = if name_start > 0 {
            &path[..name_start - 1]
        } else {
            ""
        };
        rows.push(FileRow {
            path: path.to_string(),
            name: name.to_string(),
            folder: parent.to_string(),
            is_folder: folder,
            title: if folder {
                format!("{path}/")
            } else {
                path.to_string()
            },
            name_markup: markup(name, &h.positions, name_start, mark),
            folder_markup: markup(parent, &h.positions, 0, mark),
            icon_name: file_icon(path, folder).to_string(),
        });
    }
    rows
}

// ---- CodeFileIndex --------------------------------------------------------------------------------

/// What a view tells (the C++'s signals).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IndexEvent {
    FolderChanged,
    QueryChanged,
    ActiveChanged,
    KindsChanged,
    LimitChanged,
    LiveChanged,
    MarkColorChanged,
    RecentChanged,
    RowsChanged,
    StateChanged,
}

struct ViewInner {
    folder: String,
    query: String,
    active: bool,
    kinds: String,
    limit: i32,
    live: bool,
    mark_colour: String,
    recent: Vec<String>,
    rows: Vec<FileRow>,
    index: Option<Arc<FileIndex>>,
    generation: u64,
    always_sync: bool,
    events: Vec<IndexEvent>,
}

/// One view of the cache: a folder, a query, the ranked rows.
pub struct CodeFileIndex {
    cache: Rc<FileIndexCache>,
    background: Rc<dyn Background>,
    inner: Rc<RefCell<ViewInner>>,
}

impl std::fmt::Debug for CodeFileIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let i = self.inner.borrow();
        f.debug_struct("CodeFileIndex")
            .field("folder", &i.folder)
            .field("rows", &i.rows.len())
            .finish()
    }
}

fn compute_rows(
    index: &FileIndex,
    query: &str,
    limit: usize,
    kinds: Kinds,
    mark: &str,
    recent: &[String],
) -> Vec<FileRow> {
    if !query.trim().is_empty() || recent.is_empty() {
        return file_rows(index, &index.search(query, limit, kinds), mark);
    }
    // An empty query: the recent files the index has, then the shallowest entries.
    let mut hits: Vec<Hit> = Vec::new();
    let mut seen: Vec<usize> = Vec::new();
    for p in recent {
        let Some(e) = index.find(&clean_relative_path(p)) else {
            continue;
        };
        if seen.contains(&e) || (kinds == Kinds::Folders) != index.is_folder(e) {
            continue;
        }
        seen.push(e);
        hits.push(Hit {
            entry: e,
            score: 1,
            positions: Vec::new(),
        });
        if hits.len() >= limit {
            break;
        }
    }
    for h in index.search("", limit + seen.len(), kinds) {
        if hits.len() >= limit {
            break;
        }
        if !seen.contains(&h.entry) {
            hits.push(h);
        }
    }
    file_rows(index, &hits, mark)
}

impl CodeFileIndex {
    pub fn new(cache: Rc<FileIndexCache>, background: Rc<dyn Background>) -> Self {
        Self {
            cache,
            background,
            inner: Rc::new(RefCell::new(ViewInner {
                folder: String::new(),
                query: String::new(),
                active: true,
                kinds: "all".to_string(),
                limit: 50,
                live: false,
                mark_colour: "#2563eb".to_string(),
                recent: Vec::new(),
                rows: Vec::new(),
                index: None,
                generation: 0,
                always_sync: false,
                events: Vec::new(),
            })),
        }
    }

    pub fn take_events(&self) -> Vec<IndexEvent> {
        std::mem::take(&mut self.inner.borrow_mut().events)
    }

    /// Tests: always on the main thread.
    pub fn set_always_sync(&self, on: bool) {
        self.inner.borrow_mut().always_sync = on;
    }

    pub fn folder(&self) -> String {
        self.inner.borrow().folder.clone()
    }

    pub fn set_folder(&self, folder: &str) {
        let clean = clean_folder(folder);
        {
            let mut i = self.inner.borrow_mut();
            if clean == i.folder {
                return;
            }
            i.folder = clean;
            i.events.push(IndexEvent::FolderChanged);
        }
        self.attach();
    }

    fn attach(&self) {
        let (folder, active) = {
            let i = self.inner.borrow();
            (i.folder.clone(), i.active)
        };
        let index = if folder.is_empty() || !active {
            None
        } else {
            self.cache.index(&folder)
        };
        {
            let mut i = self.inner.borrow_mut();
            i.index = index;
            i.events.push(IndexEvent::StateChanged);
        }
        self.update();
    }

    pub fn query(&self) -> String {
        self.inner.borrow().query.clone()
    }

    pub fn set_query(&self, query: &str) {
        {
            let mut i = self.inner.borrow_mut();
            if query == i.query {
                return;
            }
            i.query = query.to_string();
            i.events.push(IndexEvent::QueryChanged);
        }
        self.update();
    }

    pub fn active(&self) -> bool {
        self.inner.borrow().active
    }

    pub fn set_active(&self, active: bool) {
        let attach = {
            let mut i = self.inner.borrow_mut();
            if active == i.active {
                return;
            }
            i.active = active;
            i.events.push(IndexEvent::ActiveChanged);
            // (Inactive: the index is not even asked for; active again: it is.)
            i.active && i.index.is_none() && !i.folder.is_empty()
        };
        if attach {
            self.attach();
        } else {
            self.update();
        }
    }

    pub fn kinds(&self) -> String {
        self.inner.borrow().kinds.clone()
    }

    /// "all" (default), "files", "folders".
    pub fn set_kinds(&self, kinds: &str) {
        {
            let mut i = self.inner.borrow_mut();
            if kinds == i.kinds {
                return;
            }
            i.kinds = kinds.to_string();
            i.events.push(IndexEvent::KindsChanged);
        }
        self.update();
    }

    pub fn limit(&self) -> i32 {
        self.inner.borrow().limit
    }

    pub fn set_limit(&self, limit: i32) {
        let limit = limit.clamp(0, 1000);
        {
            let mut i = self.inner.borrow_mut();
            if limit == i.limit {
                return;
            }
            i.limit = limit;
            i.events.push(IndexEvent::LimitChanged);
        }
        self.update();
    }

    pub fn live(&self) -> bool {
        self.inner.borrow().live
    }

    /// Refreshed every 15 s while true (the picker shown): the host runs the timer and calls
    /// [`refresh`](Self::refresh).
    pub fn set_live(&self, live: bool) {
        {
            let mut i = self.inner.borrow_mut();
            if live == i.live {
                return;
            }
            i.live = live;
        }
        if live {
            self.refresh();
        }
        self.inner.borrow_mut().events.push(IndexEvent::LiveChanged);
    }

    /// The colour of the matched letters in the rows' markup ("#rrggbb").
    pub fn set_mark_color(&self, colour: &str) {
        let hex = parse_color(colour).map_or_else(|| colour.to_string(), |c| color_hex(&c));
        {
            let mut i = self.inner.borrow_mut();
            if hex == i.mark_colour {
                return;
            }
            i.mark_colour = hex;
            i.events.push(IndexEvent::MarkColorChanged);
        }
        self.update();
    }

    pub fn recent(&self) -> Vec<String> {
        self.inner.borrow().recent.clone()
    }

    /// Paths listed first for an empty query (recently opened files), when the index has them.
    pub fn set_recent(&self, recent: &[String]) {
        let empty_query = {
            let mut i = self.inner.borrow_mut();
            if recent == i.recent.as_slice() {
                return;
            }
            i.recent = recent.to_vec();
            i.events.push(IndexEvent::RecentChanged);
            i.query.trim().is_empty()
        };
        if empty_query {
            self.update();
        }
    }

    pub fn rows(&self) -> Vec<FileRow> {
        self.inner.borrow().rows.clone()
    }

    pub fn ready(&self) -> bool {
        self.inner.borrow().index.is_some()
    }

    pub fn building(&self) -> bool {
        let folder = self.inner.borrow().folder.clone();
        !folder.is_empty() && self.cache.building(&folder)
    }

    pub fn file_count(&self) -> usize {
        self.inner
            .borrow()
            .index
            .as_ref()
            .map_or(0, |i| i.file_count())
    }

    pub fn truncated(&self) -> bool {
        self.inner
            .borrow()
            .index
            .as_ref()
            .is_some_and(|i| i.truncated())
    }

    /// "git", "folder", "".
    pub fn source(&self) -> String {
        let folder = self.inner.borrow().folder.clone();
        if folder.is_empty() {
            String::new()
        } else {
            self.cache.source(&folder)
        }
    }

    /// Build the folder's index again.
    pub fn refresh(&self) {
        let folder = self.inner.borrow().folder.clone();
        if !folder.is_empty() {
            self.cache.refresh(&folder);
        }
    }

    /// The index has this relative path (a file or a folder).
    pub fn contains(&self, path: &str) -> bool {
        self.inner
            .borrow()
            .index
            .as_ref()
            .is_some_and(|i| i.contains(&clean_relative_path(path)))
    }

    pub fn is_folder(&self, path: &str) -> bool {
        self.inner.borrow().index.as_ref().is_some_and(|i| {
            i.find(&clean_relative_path(path))
                .is_some_and(|e| i.is_folder(e))
        })
    }

    /// The path of row `row` of the rows ("" out of range).
    pub fn path_at(&self, row: i32) -> String {
        if row < 0 {
            return String::new();
        }
        self.inner
            .borrow()
            .rows
            .get(row as usize)
            .map(|r| r.path.clone())
            .unwrap_or_default()
    }

    /// The cache said `folder` was updated ([`CacheEvent::Updated`]).
    pub fn cache_updated(&self, folder: &str) {
        let own = self.inner.borrow().folder.clone();
        if folder != own {
            return;
        }
        let next = self.cache.index(&own);
        let changed = {
            let mut i = self.inner.borrow_mut();
            let changed = match (&next, &i.index) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                (None, None) => false,
                _ => true,
            };
            i.index = next;
            i.events.push(IndexEvent::StateChanged);
            changed
        };
        if changed {
            self.update();
        }
    }

    fn set_rows(&self, rows: Vec<FileRow>) {
        let mut i = self.inner.borrow_mut();
        if rows == i.rows {
            return;
        }
        i.rows = rows;
        i.events.push(IndexEvent::RowsChanged);
    }

    fn update(&self) {
        let prepared = {
            let mut i = self.inner.borrow_mut();
            i.generation += 1;
            let generation = i.generation;
            match i.index.clone() {
                Some(index) if i.active && i.limit > 0 => {
                    let kinds = match i.kinds.as_str() {
                        "files" => Kinds::Files,
                        "folders" => Kinds::Folders,
                        _ => Kinds::All,
                    };
                    let sync = i.always_sync || index.len() <= SYNC_QUERY_LIMIT;
                    Some((
                        generation,
                        index,
                        i.query.clone(),
                        i.limit as usize,
                        kinds,
                        i.mark_colour.clone(),
                        i.recent.clone(),
                        sync,
                    ))
                }
                _ => None,
            }
        };
        let Some((generation, index, query, limit, kinds, mark, recent, sync)) = prepared else {
            self.set_rows(Vec::new());
            return;
        };
        let compute = move || compute_rows(&index, &query, limit, kinds, &mark, &recent);
        if sync {
            self.set_rows(compute());
            return;
        }
        let weak = Rc::downgrade(&self.inner);
        on_background(self.background.as_ref(), compute, move |rows| {
            if let Some(inner) = weak.upgrade() {
                let mut i = inner.borrow_mut();
                if i.generation == generation && rows != i.rows {
                    i.rows = rows;
                    i.events.push(IndexEvent::RowsChanged);
                }
            }
        });
    }
}
