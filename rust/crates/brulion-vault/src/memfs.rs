//! [`MemFs`]: a file system in memory for the tests — folders, files, symbolic links,
//! permissions, the file system's clock (fine-grained, ticking or whole milliseconds), letter
//! case folded or not, storage identities, a watcher whose events the test delivers, and faults
//! (renames refused for a moment, syncs failing).
//!
//! Its clock moves on by [`MemFs::set_step_ns`] at every change, and the monotonic clock with it,
//! so stamps are distinct as on a fine-grained file system (multigrain times); [`Stamps`] makes
//! them coarse.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::fs::{CreateError, FsWriter, Kind, Meta, Replaced, Target, VaultFs, VaultWatcher};

/// How the file system stamps modification times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stamps {
    /// Every change gets the clock's nanoseconds (Linux 6.13 and later: multigrain times).
    Fine,
    /// Changes get the start of the clock's tick of `tick_ns` (Linux before 6.13, Android, NTFS):
    /// nanoseconds, but every change within one tick gets the same stamp.
    Tick { tick_ns: i64 },
    /// Whole milliseconds (FAT, exFAT, HFS+, the browser's file system): never fine.
    Coarse,
}

const ROOT: usize = 0;
const MAX_LINKS: usize = 40;
/// 2026-10-14 08:00:00 UTC — the clock's start (ns since the epoch, plus an odd offset).
const START_NS: i64 = 1_791_964_800_000_000_000 + 123_457;

#[derive(Debug, Clone)]
enum NodeKind {
    File(Vec<u8>),
    Dir(BTreeMap<String, usize>),
    Link(String),
}

#[derive(Debug, Clone)]
struct Node {
    kind: NodeKind,
    mtime_ns: i64,
    ctime_ns: i64,
    birth_ns: i64,
    readable: bool,
    writable: bool,
    executable: bool,
    /// A sparse file's size: its content reads as that many zero bytes (none held in memory).
    sparse: Option<u64>,
}

#[derive(Debug, Default)]
struct WatchState {
    dirs: BTreeSet<String>,
    files: BTreeSet<String>,
    events: Vec<(String, bool)>,
}

#[derive(Debug)]
struct State {
    nodes: Vec<Option<Node>>,
    start_ns: i64,
    clock_ns: i64,
    step_ns: i64,
    stamps: Stamps,
    case_insensitive: bool,
    syncs: bool,
    busy_replaces: u32,
    fail_syncs: bool,
    storage: BTreeMap<String, String>,
    watchers: Vec<std::sync::Weak<Mutex<WatchState>>>,
    sleeps: Vec<u64>,
    reads: u64,
    listings: u64,
    refusal: Option<Refusal>,
    replace_calls: u32,
    tick_before_replace: Option<String>,
    look_ns: i64,
}

/// Renames over files whose path ends with `suffix` refused (`MemFs::refuse_replaces`).
struct Refusal {
    suffix: String,
    count: u32,
    busy: bool,
    reason: String,
    hook: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl std::fmt::Debug for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Refusal")
            .field("suffix", &self.suffix)
            .finish_non_exhaustive()
    }
}

/// A file system in memory (cheap to clone: clones share it).
#[derive(Clone)]
pub struct MemFs {
    state: Arc<Mutex<State>>,
}

impl std::fmt::Debug for MemFs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemFs").finish_non_exhaustive()
    }
}

impl Default for MemFs {
    fn default() -> Self {
        Self::new()
    }
}

fn split(path: &str) -> Vec<&str> {
    path.split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect()
}

fn parent_of(path: &str) -> &str {
    match path.trim_end_matches('/').rfind('/') {
        Some(0) => "/",
        Some(i) => &path[..i],
        None => "/",
    }
}

fn name_of(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

fn join_abs(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

impl State {
    fn node(&self, id: usize) -> &Node {
        self.nodes[id].as_ref().expect("live node")
    }
    fn node_mut(&mut self, id: usize) -> &mut Node {
        self.nodes[id].as_mut().expect("live node")
    }
    fn stamp(&self) -> i64 {
        match self.stamps {
            // (Never a whole millisecond: a fine stamp.)
            Stamps::Fine if self.clock_ns.rem_euclid(1_000_000) == 0 => self.clock_ns + 1,
            Stamps::Fine => self.clock_ns,
            Stamps::Tick { tick_ns } => {
                let phase = 98_765;
                (self.clock_ns - phase).div_euclid(tick_ns) * tick_ns + phase
            }
            Stamps::Coarse => self.clock_ns.div_euclid(1_000_000) * 1_000_000,
        }
    }
    fn tick(&mut self) -> i64 {
        self.clock_ns += self.step_ns;
        self.stamp()
    }
    fn find(&self, dir: usize, name: &str) -> Option<(String, usize)> {
        let NodeKind::Dir(entries) = &self.node(dir).kind else {
            return None;
        };
        if let Some(&id) = entries.get(name) {
            return Some((name.to_string(), id));
        }
        if self.case_insensitive {
            let lower = name.to_lowercase();
            return entries
                .iter()
                .find(|(n, _)| n.to_lowercase() == lower)
                .map(|(n, &id)| (n.clone(), id));
        }
        None
    }
    /// The node at `path` and its real path; `follow` the last segment's link too.
    fn resolve(&self, path: &str, follow: bool, depth: usize) -> Option<(usize, String)> {
        if depth > MAX_LINKS {
            return None;
        }
        let segments = split(path);
        let mut cur = ROOT;
        let mut real = String::from("/");
        for (i, segment) in segments.iter().enumerate() {
            if *segment == ".." {
                real = parent_of(&real).to_string();
                cur = self.resolve(&real, true, depth + 1)?.0;
                continue;
            }
            let (name, id) = self.find(cur, segment)?;
            let last = i + 1 == segments.len();
            if let NodeKind::Link(target) = &self.node(id).kind
                && (!last || follow)
            {
                let target = if target.starts_with('/') {
                    target.clone()
                } else {
                    join_abs(&real, target)
                };
                let (tid, treal) = self.resolve(&target, true, depth + 1)?;
                cur = tid;
                real = treal;
            } else {
                cur = id;
                real = join_abs(&real, &name);
            }
            if !last && !matches!(self.node(cur).kind, NodeKind::Dir(_)) {
                return None;
            }
        }
        Some((cur, real))
    }
    /// The folder `path` is to be in (followed) and the name it has there.
    fn parent(&self, path: &str) -> Option<(usize, String, String)> {
        let name = name_of(path);
        if name.is_empty() || name == ".." {
            return None;
        }
        let (dir, real) = self.resolve(parent_of(path), true, 0)?;
        matches!(self.node(dir).kind, NodeKind::Dir(_)).then(|| (dir, real, name.to_string()))
    }
    fn insert(&mut self, dir: usize, name: &str, node: Node) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Some(node));
        let stamp = self.tick();
        let d = self.node_mut(dir);
        if let NodeKind::Dir(entries) = &mut d.kind {
            entries.insert(name.to_string(), id);
        }
        d.mtime_ns = stamp;
        d.ctime_ns = stamp;
        id
    }
    fn unlink(&mut self, dir: usize, name: &str) {
        let stamp = self.tick();
        let d = self.node_mut(dir);
        if let NodeKind::Dir(entries) = &mut d.kind {
            entries.remove(name);
        }
        d.mtime_ns = stamp;
        d.ctime_ns = stamp;
    }
    fn new_node(&mut self, kind: NodeKind) -> Node {
        let stamp = self.tick();
        Node {
            kind,
            mtime_ns: stamp,
            ctime_ns: stamp,
            birth_ns: stamp,
            readable: true,
            writable: true,
            executable: true,
            sparse: None,
        }
    }
    fn target_of(&self, id: usize) -> Target {
        let n = self.node(id);
        let (kind, size) = match &n.kind {
            NodeKind::File(bytes) => (
                Kind::File,
                n.sparse.map_or(bytes.len() as i64, |l| l as i64),
            ),
            NodeKind::Dir(_) => (Kind::Dir, 0),
            NodeKind::Link(_) => (Kind::Other, 0),
        };
        Target {
            kind,
            size,
            mtime_ms: n.mtime_ns.div_euclid(1_000_000),
            fine_mtime: (n.mtime_ns.rem_euclid(1_000_000) != 0).then_some(n.mtime_ns),
            ctime_ms: Some(n.ctime_ns.div_euclid(1_000_000)),
            birth_ms: Some(n.birth_ns.div_euclid(1_000_000)),
            readable: n.readable,
            writable: n.writable,
            executable: n.executable,
        }
    }
    fn event(&self, path: &str, is_dir: bool) {
        for w in &self.watchers {
            if let Some(w) = w.upgrade() {
                let mut w = w.lock().unwrap_or_else(PoisonError::into_inner);
                let watched = if is_dir {
                    w.dirs.contains(path)
                } else {
                    w.files.contains(path)
                };
                if watched {
                    w.events.push((path.to_string(), is_dir));
                }
            }
        }
    }
    /// The events of a change of the entry `name` in the folder `dir_real`: the folder's, and the
    /// entry's own when watched as a file.
    fn entry_changed(&self, dir_real: &str, name: &str) {
        self.event(dir_real, true);
        self.event(&join_abs(dir_real, name), false);
    }
}

impl MemFs {
    /// An empty file system: just "/" (clock starts at the deterministic [`START_NS`] epoch).
    pub fn new() -> Self {
        Self::with_clock_ns(START_NS)
    }

    /// An empty file system whose clock and root timestamps start at `start_ns` (nanoseconds
    /// since the Unix epoch).
    pub fn with_clock_ns(start_ns: i64) -> Self {
        let root = Node {
            kind: NodeKind::Dir(BTreeMap::new()),
            mtime_ns: start_ns,
            ctime_ns: start_ns,
            birth_ns: start_ns,
            readable: true,
            writable: true,
            executable: true,
            sparse: None,
        };
        Self {
            state: Arc::new(Mutex::new(State {
                nodes: vec![Some(root)],
                start_ns,
                clock_ns: start_ns,
                step_ns: 1_003,
                stamps: Stamps::Fine,
                case_insensitive: false,
                syncs: true,
                busy_replaces: 0,
                fail_syncs: false,
                storage: BTreeMap::new(),
                watchers: Vec::new(),
                sleeps: Vec::new(),
                reads: 0,
                listings: 0,
                refusal: None,
                replace_calls: 0,
                tick_before_replace: None,
                look_ns: 0,
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How the file system stamps changes from now on.
    pub fn set_stamps(&self, stamps: Stamps) {
        self.lock().stamps = stamps;
    }
    /// How far the file system's clock (and the monotonic one) moves at each change.
    pub fn set_step_ns(&self, step: i64) {
        self.lock().step_ns = step.max(1);
    }
    /// Sets the file system's clock to `now_ns` (nanoseconds since the Unix epoch).
    pub fn set_clock_ns(&self, now_ns: i64) {
        self.lock().clock_ns = now_ns;
    }
    /// Advances the file system's clock to `now_ns` if it is newer than the current clock,
    /// without moving backwards when fine step ticks have already advanced past `now_ns`.
    pub fn sync_clock_ns(&self, now_ns: i64) {
        let mut s = self.lock();
        if now_ns > s.clock_ns {
            s.clock_ns = now_ns;
        }
    }
    /// Lets `ns` pass on the file system's and the monotonic clock.
    pub fn advance_ns(&self, ns: i64) {
        self.lock().clock_ns += ns;
    }
    /// Names in a folder match in any letter case (FAT, NTFS, macOS, Android's shared storage).
    pub fn set_case_insensitive(&self, on: bool) {
        self.lock().case_insensitive = on;
    }
    /// Whether the vault's own writes sync themselves ([`VaultFs::syncs`]).
    pub fn set_syncs(&self, on: bool) {
        self.lock().syncs = on;
    }
    /// The next `count` replaces are refused for a moment ([`Replaced::Busy`]).
    pub fn set_busy_replaces(&self, count: u32) {
        self.lock().busy_replaces = count;
    }
    /// Every sync fails.
    pub fn set_fail_syncs(&self, on: bool) {
        self.lock().fail_syncs = on;
    }
    /// The storage identity of `folder` and everything below it ("" none).
    pub fn set_storage(&self, folder: &str, id: &str) {
        self.lock()
            .storage
            .insert(folder.to_string(), id.to_string());
    }
    /// The file system's clock now, ms since the epoch (the times of what is written now).
    pub fn now_ms(&self) -> i64 {
        self.lock().clock_ns.div_euclid(1_000_000)
    }
    /// A sparse file of `size` zero bytes at `path` (its folder there): `truncate -s`, nothing held
    /// in memory until it is read.
    pub fn write_sparse(&self, path: &str, size: u64) -> bool {
        if !self.write_file(path, b"", None) {
            return false;
        }
        let mut s = self.lock();
        match s.resolve(path, true, 0) {
            Some((id, _)) => {
                s.node_mut(id).sparse = Some(size);
                true
            }
            None => false,
        }
    }
    /// The waits asked for ([`VaultFs::sleep_ms`]).
    pub fn sleeps(&self) -> Vec<u64> {
        self.lock().sleeps.clone()
    }
    /// How many reads of whole files there were.
    pub fn reads(&self) -> u64 {
        self.lock().reads
    }
    /// How many times a folder was listed.
    pub fn listings(&self) -> u64 {
        self.lock().listings
    }

    /// Renames (`VaultFs::replace`) over a file whose path ends with `suffix` are refused the next
    /// `count` times — for a moment (`busy`: tried again) or for good — with `reason`; `hook` runs
    /// at each refusal (another program meanwhile). `None` lifts it.
    pub fn refuse_replaces(
        &self,
        suffix: Option<&str>,
        count: u32,
        busy: bool,
        reason: &str,
        hook: Option<Arc<dyn Fn() + Send + Sync>>,
    ) {
        let mut s = self.lock();
        s.replace_calls = 0;
        s.refusal = suffix.map(|suffix| Refusal {
            suffix: suffix.to_string(),
            count,
            busy,
            reason: reason.to_string(),
            hook,
        });
    }
    /// How many renames over the refused suffix were asked for since `refuse_replaces`.
    pub fn replace_calls(&self) -> u32 {
        self.lock().replace_calls
    }
    /// The clock moves on by a whole tick ([`Stamps::Tick`]) right before every rename over a
    /// path starting with `prefix` (a folder clock that ticks between an own write's temporary
    /// file and its rename); `None`: never.
    pub fn set_tick_before_replace(&self, prefix: Option<&str>) {
        self.lock().tick_before_replace = prefix.map(str::to_string);
    }
    /// Every look at a folder's metadata takes `ns` (on the file system's and the monotonic clock).
    pub fn set_look_ns(&self, ns: i64) {
        self.lock().look_ns = ns.max(0);
    }
    /// The file system's clock now (ns), as it would stamp a change.
    pub fn now_stamp(&self) -> i64 {
        self.lock().stamp()
    }
    /// Rewrites the existing file `path` in place, as an editor that truncates and writes it: the
    /// same entry, a fresh modification time; only a watch of the file itself sees it (inotify's
    /// IN_MODIFY, which a folder's watch does not ask for).
    pub fn rewrite_in_place(&self, path: &str, bytes: &[u8]) -> bool {
        let mut s = self.lock();
        let Some((dir, dir_real, name)) = s.parent(path) else {
            return false;
        };
        let Some((stored, id)) = s.find(dir, &name) else {
            return false;
        };
        let stamp = s.tick();
        let n = s.node_mut(id);
        let NodeKind::File(content) = &mut n.kind else {
            return false;
        };
        *content = bytes.to_vec();
        n.mtime_ns = stamp;
        s.event(&join_abs(&dir_real, &stored), false);
        true
    }
    /// Rewrites the existing file `path` and puts its exact modification time back (another
    /// program on storage whose time keeps ticks): the stat stays as it was. The folder's watch
    /// sees the time set back (IN_ATTRIB), the file's watch both.
    pub fn rewrite_keeping_stamp(&self, path: &str, bytes: &[u8]) -> bool {
        let mut s = self.lock();
        let Some((dir, dir_real, name)) = s.parent(path) else {
            return false;
        };
        let Some((stored, id)) = s.find(dir, &name) else {
            return false;
        };
        let stamp = s.tick();
        let n = s.node_mut(id);
        let NodeKind::File(content) = &mut n.kind else {
            return false;
        };
        *content = bytes.to_vec();
        n.ctime_ns = stamp;
        s.entry_changed(&dir_real, &stored);
        true
    }

    /// Creates the folder `path` and the ones above it.
    pub fn mkdir_p(&self, path: &str) -> bool {
        self.create_dir_all(path)
    }
    /// Writes `bytes` to the file `path` as another program would (its folders created), with
    /// `mtime_ms` as its modification time when given (a whole millisecond: not fine).
    pub fn write_file(&self, path: &str, bytes: &[u8], mtime_ms: Option<i64>) -> bool {
        if !self.create_dir_all(parent_of(path)) {
            return false;
        }
        let mut s = self.lock();
        let Some((dir, dir_real, name)) = s.parent(path) else {
            return false;
        };
        let id = match s.find(dir, &name) {
            Some((stored, id)) => {
                let stamp = s.tick();
                let n = s.node_mut(id);
                match &mut n.kind {
                    NodeKind::File(content) => {
                        *content = bytes.to_vec();
                        n.sparse = None;
                        n.mtime_ns = stamp;
                        n.ctime_ns = stamp;
                    }
                    _ => return false,
                }
                s.entry_changed(&dir_real, &stored);
                id
            }
            None => {
                let node = s.new_node(NodeKind::File(bytes.to_vec()));
                let id = s.insert(dir, &name, node);
                s.entry_changed(&dir_real, &name);
                id
            }
        };
        if let Some(ms) = mtime_ms {
            s.node_mut(id).mtime_ns = ms * 1_000_000;
        }
        true
    }
    /// Sets the modification time of the entry at `path` (ms; not fine), as `touch -d` does.
    pub fn set_mtime(&self, path: &str, mtime_ms: i64) -> bool {
        let mut s = self.lock();
        let Some((dir, dir_real, name)) = s.parent(path) else {
            return false;
        };
        let Some((stored, id)) = s.find(dir, &name) else {
            return false;
        };
        let stamp = s.tick();
        let n = s.node_mut(id);
        n.mtime_ns = mtime_ms * 1_000_000;
        n.ctime_ns = stamp;
        s.entry_changed(&dir_real, &stored);
        true
    }
    /// Sets the modification time of the entry at `path` in nanoseconds (of the file system's
    /// clock).
    pub fn set_mtime_ns(&self, path: &str, mtime_ns: i64) -> bool {
        let mut s = self.lock();
        let Some((id, _)) = s.resolve(path, false, 0) else {
            return false;
        };
        s.node_mut(id).mtime_ns = mtime_ns;
        true
    }
    /// The entry's metadata change and birth times (ms), as a synced-in file has them.
    pub fn set_ctime(&self, path: &str, ctime_ms: i64, birth_ms: i64) -> bool {
        let mut s = self.lock();
        let Some((id, _)) = s.resolve(path, false, 0) else {
            return false;
        };
        let n = s.node_mut(id);
        n.ctime_ns = ctime_ms * 1_000_000;
        n.birth_ns = birth_ms * 1_000_000;
        true
    }
    /// The file's bytes (followed through links).
    pub fn file(&self, path: &str) -> Option<Vec<u8>> {
        let s = self.lock();
        let (id, _) = s.resolve(path, true, 0)?;
        match &s.node(id).kind {
            NodeKind::File(bytes) => Some(bytes.clone()),
            _ => None,
        }
    }
    /// A symbolic link at `path` leading to `target` (absolute, or relative to its folder).
    pub fn symlink(&self, target: &str, path: &str) -> bool {
        let mut s = self.lock();
        let Some((dir, dir_real, name)) = s.parent(path) else {
            return false;
        };
        if s.find(dir, &name).is_some() {
            return false;
        }
        let node = s.new_node(NodeKind::Link(target.to_string()));
        s.insert(dir, &name, node);
        s.entry_changed(&dir_real, &name);
        true
    }
    /// Sets the entry's permissions (`chmod`).
    pub fn set_permissions(
        &self,
        path: &str,
        readable: bool,
        writable: bool,
        executable: bool,
    ) -> bool {
        let mut s = self.lock();
        let Some((dir, dir_real, name)) = s.parent(path) else {
            return false;
        };
        let Some((stored, id)) = s.find(dir, &name) else {
            return false;
        };
        let stamp = s.tick();
        let n = s.node_mut(id);
        n.readable = readable;
        n.writable = writable;
        n.executable = executable;
        n.ctime_ns = stamp;
        s.entry_changed(&dir_real, &stored);
        true
    }
    /// Every file below `root` (links not followed), relative to it, sorted.
    pub fn files_below(&self, root: &str) -> Vec<String> {
        let s = self.lock();
        let Some((id, _)) = s.resolve(root, true, 0) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut todo = vec![(id, String::new())];
        while let Some((id, rel)) = todo.pop() {
            if let NodeKind::Dir(entries) = &s.node(id).kind {
                for (name, &child) in entries {
                    let r = if rel.is_empty() {
                        name.clone()
                    } else {
                        format!("{rel}/{name}")
                    };
                    match s.node(child).kind {
                        NodeKind::Dir(_) => todo.push((child, r)),
                        _ => out.push(r),
                    }
                }
            }
        }
        out.sort();
        out
    }
    /// A watcher of this file system whose events [`MemWatchHandle::take_events`] gives.
    pub fn watcher(&self) -> MemWatcher {
        let state = Arc::new(Mutex::new(WatchState::default()));
        self.lock().watchers.push(Arc::downgrade(&state));
        MemWatcher {
            fs: self.clone(),
            state,
        }
    }

    fn write_to(&self, id: usize, dir_real: &str, name: &str, data: &[u8]) -> bool {
        let mut s = self.lock();
        if s.nodes.get(id).and_then(Option::as_ref).is_none() {
            return false;
        }
        let stamp = s.tick();
        let n = s.node_mut(id);
        let NodeKind::File(content) = &mut n.kind else {
            return false;
        };
        content.extend_from_slice(data);
        n.mtime_ns = stamp;
        n.ctime_ns = stamp;
        s.event(&join_abs(dir_real, name), false);
        true
    }
}

struct MemWriter {
    fs: MemFs,
    id: usize,
    dir_real: String,
    name: String,
}

impl Write for MemWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.fs.write_to(self.id, &self.dir_real, &self.name, buf) {
            Ok(buf.len())
        } else {
            Err(std::io::Error::other("No such file or directory"))
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl FsWriter for MemWriter {
    fn sync(&mut self) -> Result<(), String> {
        if self.fs.lock().fail_syncs {
            Err("Input/output error".to_string())
        } else {
            Ok(())
        }
    }
}

impl VaultFs for MemFs {
    fn metadata(&self, path: &str) -> Option<Meta> {
        let mut s = self.lock();
        let (id, _) = s.resolve(path, false, 0)?;
        if s.look_ns > 0 && matches!(s.node(id).kind, NodeKind::Dir(_)) {
            s.clock_ns += s.look_ns;
        }
        let is_symlink = matches!(s.node(id).kind, NodeKind::Link(_));
        let target = if is_symlink {
            s.resolve(path, true, 0).map(|(t, _)| s.target_of(t))
        } else {
            Some(s.target_of(id))
        };
        Some(Meta { is_symlink, target })
    }

    fn canonical_path(&self, path: &str) -> Option<String> {
        let s = self.lock();
        s.resolve(path, true, 0).map(|(_, real)| real)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
        let mut s = self.lock();
        s.listings += 1;
        let (id, _) = s
            .resolve(path, true, 0)
            .ok_or("No such file or directory")?;
        let n = s.node(id);
        let NodeKind::Dir(entries) = &n.kind else {
            return Err("Not a directory".to_string());
        };
        if !n.readable {
            return Err("Permission denied".to_string());
        }
        Ok(entries.keys().cloned().collect())
    }

    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        let mut s = self.lock();
        let (id, _) = s
            .resolve(path, true, 0)
            .ok_or("No such file or directory")?;
        s.reads += 1;
        let n = s.node(id);
        match &n.kind {
            NodeKind::File(_) if !n.readable => Err("Permission denied".to_string()),
            NodeKind::File(_) if n.sparse.is_some_and(|l| l > limit) => Ok(None),
            NodeKind::File(_) if n.sparse.is_some() => {
                Ok(Some(vec![0; n.sparse.unwrap_or(0) as usize]))
            }
            NodeKind::File(bytes) if bytes.len() as u64 > limit => Ok(None),
            NodeKind::File(bytes) => Ok(Some(bytes.clone())),
            NodeKind::Dir(_) => Err("Is a directory".to_string()),
            NodeKind::Link(_) => Err("Too many levels of symbolic links".to_string()),
        }
    }

    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        let bytes = self.read(path, u64::MAX)?.unwrap_or_default();
        Ok(Box::new(std::io::Cursor::new(bytes)))
    }

    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
        let mut s = self.lock();
        let err = |exists: bool, message: &str| CreateError {
            exists,
            message: message.to_string(),
        };
        let (dir, dir_real, name) = s
            .parent(path)
            .ok_or_else(|| err(false, "No such file or directory"))?;
        if s.find(dir, &name).is_some() {
            return Err(err(true, "File exists"));
        }
        if !s.node(dir).writable {
            return Err(err(false, "Permission denied"));
        }
        let node = s.new_node(NodeKind::File(Vec::new()));
        let id = s.insert(dir, &name, node);
        s.entry_changed(&dir_real, &name);
        Ok(Box::new(MemWriter {
            fs: self.clone(),
            id,
            dir_real,
            name,
        }))
    }

    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
        let mut s = self.lock();
        let (dir, dir_real, name) = s.parent(path).ok_or("No such file or directory")?;
        let (name, id) = match s.find(dir, &name) {
            Some((stored, id)) => {
                let stamp = s.tick();
                let n = s.node_mut(id);
                let NodeKind::File(content) = &mut n.kind else {
                    return Err("Is a directory".to_string());
                };
                content.clear();
                n.mtime_ns = stamp;
                (stored, id)
            }
            None => {
                let node = s.new_node(NodeKind::File(Vec::new()));
                let id = s.insert(dir, &name, node);
                (name, id)
            }
        };
        s.entry_changed(&dir_real, &name);
        Ok(Box::new(MemWriter {
            fs: self.clone(),
            id,
            dir_real,
            name,
        }))
    }

    fn sync_file(&self, path: &str) -> Result<(), String> {
        let s = self.lock();
        s.resolve(path, true, 0)
            .ok_or("No such file or directory")?;
        if s.fail_syncs {
            return Err("Input/output error".to_string());
        }
        Ok(())
    }

    fn copy_permissions(&self, from: &str, to: &str) {
        let mut s = self.lock();
        let (Some((f, _)), Some((t, _))) = (s.resolve(from, true, 0), s.resolve(to, true, 0))
        else {
            return;
        };
        let (r, w, x) = {
            let n = s.node(f);
            (n.readable, n.writable, n.executable)
        };
        let n = s.node_mut(t);
        n.readable = r;
        n.writable = w;
        n.executable = x;
    }

    fn rename(&self, from: &str, to: &str) -> bool {
        let mut s = self.lock();
        let (Some((fdir, freal, fname)), Some((tdir, treal, tname))) =
            (s.parent(from), s.parent(to))
        else {
            return false;
        };
        let Some((fstored, id)) = s.find(fdir, &fname) else {
            return false;
        };
        // (Refused over an existing entry — but the source itself, in another letter case, on a
        // case-insensitive file system.)
        if let Some((_, other)) = s.find(tdir, &tname)
            && other != id
        {
            return false;
        }
        // Not into itself.
        let source = join_abs(&freal, &fstored);
        if treal == source || treal.starts_with(&format!("{source}/")) {
            return false;
        }
        s.unlink(fdir, &fstored);
        let stamp = s.tick();
        if let NodeKind::Dir(entries) = &mut s.node_mut(tdir).kind {
            entries.insert(tname.clone(), id);
        }
        let d = s.node_mut(tdir);
        d.mtime_ns = stamp;
        s.node_mut(id).ctime_ns = stamp;
        s.entry_changed(&freal, &fstored);
        s.entry_changed(&treal, &tname);
        true
    }

    fn replace(&self, from: &str, to: &str) -> Replaced {
        let mut s = self.lock();
        if s.refusal.as_ref().is_some_and(|r| to.ends_with(&r.suffix)) {
            s.replace_calls += 1;
            let calls = s.replace_calls;
            let refusal = s.refusal.as_ref().expect("a refusal");
            if calls <= refusal.count {
                let (busy, reason, hook) =
                    (refusal.busy, refusal.reason.clone(), refusal.hook.clone());
                drop(s);
                if let Some(hook) = hook {
                    hook();
                }
                return if busy {
                    Replaced::Busy(reason)
                } else {
                    Replaced::Failed(reason)
                };
            }
        }
        if let Some(prefix) = &s.tick_before_replace
            && to.starts_with(prefix.as_str())
            && let Stamps::Tick { tick_ns } = s.stamps
        {
            s.clock_ns += tick_ns;
        }
        if s.busy_replaces > 0 {
            s.busy_replaces -= 1;
            return Replaced::Busy("Permission denied".to_string());
        }
        let (Some((fdir, freal, fname)), Some((tdir, treal, tname))) =
            (s.parent(from), s.parent(to))
        else {
            return Replaced::Failed("No such file or directory".to_string());
        };
        let Some((fstored, id)) = s.find(fdir, &fname) else {
            return Replaced::Failed("No such file or directory".to_string());
        };
        let tstored = match s.find(tdir, &tname) {
            Some((stored, other)) => {
                if matches!(s.node(other).kind, NodeKind::Dir(_)) {
                    return Replaced::Failed("Is a directory".to_string());
                }
                stored
            }
            None => tname,
        };
        if let NodeKind::Dir(entries) = &mut s.node_mut(fdir).kind {
            entries.remove(&fstored);
        }
        let stamp = s.tick();
        if let NodeKind::Dir(entries) = &mut s.node_mut(tdir).kind {
            entries.insert(tstored.clone(), id);
        }
        for d in [fdir, tdir] {
            let n = s.node_mut(d);
            n.mtime_ns = stamp;
            n.ctime_ns = stamp;
        }
        s.entry_changed(&freal, &fstored);
        s.entry_changed(&treal, &tstored);
        Replaced::Done
    }

    fn remove_file(&self, path: &str) -> bool {
        let mut s = self.lock();
        let Some((dir, dir_real, name)) = s.parent(path) else {
            return false;
        };
        let Some((stored, id)) = s.find(dir, &name) else {
            return false;
        };
        if matches!(s.node(id).kind, NodeKind::Dir(_)) || !s.node(dir).writable {
            return false;
        }
        s.unlink(dir, &stored);
        s.nodes[id] = None;
        s.entry_changed(&dir_real, &stored);
        true
    }

    fn remove_dir(&self, path: &str) -> bool {
        let mut s = self.lock();
        let Some((dir, dir_real, name)) = s.parent(path) else {
            return false;
        };
        let Some((stored, id)) = s.find(dir, &name) else {
            return false;
        };
        match &s.node(id).kind {
            NodeKind::Dir(entries) if entries.is_empty() => {}
            _ => return false,
        }
        s.unlink(dir, &stored);
        s.nodes[id] = None;
        s.entry_changed(&dir_real, &stored);
        s.event(&join_abs(&dir_real, &stored), true);
        true
    }

    fn remove_dir_all(&self, path: &str) -> bool {
        let names = match self.read_dir(path) {
            Ok(names) => names,
            Err(_) => return self.metadata(path).is_none(),
        };
        let real = self
            .canonical_path(path)
            .unwrap_or_else(|| path.to_string());
        let mut ok = true;
        for name in names {
            let child = join_abs(&real, &name);
            let meta = self.metadata(&child);
            let is_real_dir = meta.as_ref().is_some_and(|m| !m.is_symlink && m.is_dir());
            ok &= if is_real_dir {
                self.remove_dir_all(&child)
            } else {
                self.remove_file(&child)
            };
        }
        ok && self.remove_dir(path)
    }

    fn create_dir(&self, path: &str) -> bool {
        let mut s = self.lock();
        let Some((dir, dir_real, name)) = s.parent(path) else {
            return false;
        };
        if s.find(dir, &name).is_some() || !s.node(dir).writable {
            return false;
        }
        let node = s.new_node(NodeKind::Dir(BTreeMap::new()));
        s.insert(dir, &name, node);
        s.entry_changed(&dir_real, &name);
        true
    }

    fn create_dir_all(&self, path: &str) -> bool {
        let mut cur = String::from("/");
        for segment in split(path) {
            cur = join_abs(&cur, segment);
            match self.metadata(&cur) {
                Some(meta) if meta.is_dir() => {}
                Some(_) => return false,
                None => {
                    if !self.create_dir(&cur) {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn storage_id(&self, path: &str) -> String {
        let s = self.lock();
        s.storage
            .iter()
            .filter(|(folder, _)| {
                path == folder.as_str()
                    || folder.as_str() == "/"
                    || path.starts_with(&format!("{}/", folder.trim_end_matches('/')))
            })
            .max_by_key(|(folder, _)| folder.len())
            .map(|(_, id)| id.clone())
            .unwrap_or_default()
    }

    fn syncs(&self) -> bool {
        self.lock().syncs
    }

    fn monotonic_ns(&self) -> u64 {
        let s = self.lock();
        s.clock_ns.saturating_sub(s.start_ns).max(0) as u64
    }

    fn sleep_ms(&self, ms: u64) {
        let mut s = self.lock();
        s.sleeps.push(ms);
        s.clock_ns += ms as i64 * 1_000_000;
    }
}

/// A watcher of a [`MemFs`]: watches as `QFileSystemWatcher` does (folders: entries created,
/// removed, renamed, their attributes changed; files: written, replaced, removed) and keeps the
/// events for the test to deliver.
pub struct MemWatcher {
    fs: MemFs,
    state: Arc<Mutex<WatchState>>,
}

impl std::fmt::Debug for MemWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemWatcher").finish_non_exhaustive()
    }
}

impl MemWatcher {
    /// A handle on the same watch (for the test, while the vault owns the watcher).
    pub fn handle(&self) -> MemWatchHandle {
        MemWatchHandle {
            state: self.state.clone(),
        }
    }
}

/// The events of a [`MemWatcher`], for the test.
#[derive(Clone)]
pub struct MemWatchHandle {
    state: Arc<Mutex<WatchState>>,
}

impl std::fmt::Debug for MemWatchHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemWatchHandle").finish_non_exhaustive()
    }
}

impl MemWatchHandle {
    /// The events since the last call: (absolute path, is a folder), in order, duplicates kept.
    pub fn take_events(&self) -> Vec<(String, bool)> {
        std::mem::take(
            &mut self
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .events,
        )
    }
    /// The watched folders, then the watched files (each sorted).
    pub fn watched(&self) -> Vec<String> {
        let s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        s.dirs.iter().chain(s.files.iter()).cloned().collect()
    }
}

impl VaultWatcher for MemWatcher {
    fn add_paths(&mut self, paths: &[String]) -> Vec<String> {
        let mut failed = Vec::new();
        for p in paths {
            match self.fs.metadata(p) {
                Some(meta) if meta.is_dir() => {
                    self.state
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .dirs
                        .insert(p.clone());
                }
                Some(meta) if meta.exists() => {
                    self.state
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .files
                        .insert(p.clone());
                }
                _ => failed.push(p.clone()),
            }
        }
        failed
    }
    fn remove_paths(&mut self, paths: &[String]) {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        for p in paths {
            s.dirs.remove(p);
            s.files.remove(p);
        }
    }
    fn directories(&self) -> Vec<String> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .dirs
            .iter()
            .cloned()
            .collect()
    }
    fn files(&self) -> Vec<String> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .files
            .iter()
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_clock_ns_and_sync_clock_ns_stamp_files_without_going_backwards() {
        let dec10_ms: i64 = 1_796_900_400_000;
        let dec10_ns: i64 = dec10_ms * 1_000_000;
        let fs = MemFs::with_clock_ns(dec10_ns);

        assert_eq!(fs.now_ms(), dec10_ms);
        assert_eq!(fs.monotonic_ns(), 0);
        assert!(fs.write_file("/note.md", b"hello", None));

        let meta = fs.metadata("/note.md").expect("note metadata");
        let target = meta.target.expect("target metadata");
        assert_eq!(target.mtime_ms, dec10_ms);
        assert!(fs.monotonic_ns() > 0);

        // Syncing to the same or older wall time does not rewind step ticks.
        let before_stamp = fs.now_stamp();
        fs.sync_clock_ns(dec10_ns);
        assert_eq!(fs.now_stamp(), before_stamp);
        fs.sync_clock_ns(dec10_ns - 5_000_000);
        assert_eq!(fs.now_stamp(), before_stamp);

        // Syncing to a newer wall time advances the clock.
        let later_ms = dec10_ms + 60_000;
        let later_ns = later_ms * 1_000_000;
        fs.sync_clock_ns(later_ns);
        assert_eq!(fs.now_ms(), later_ms);

        // Explicit set_clock_ns sets an arbitrary clock timestamp.
        let earlier_ms = dec10_ms - 86_400_000;
        fs.set_clock_ns(earlier_ms * 1_000_000);
        assert_eq!(fs.now_ms(), earlier_ms);
        assert_eq!(fs.monotonic_ns(), 0);
    }
}
