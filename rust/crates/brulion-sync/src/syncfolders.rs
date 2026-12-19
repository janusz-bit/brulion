//! One run, continued (`syncfolders.cpp`): moved content and folders.
//!
//! * Moves: a file whose content arrives under a new path in the same run was moved, not
//!   deleted — the guards do not count it. A folder renamed in the vault is moved on the server
//!   with one MOVE; a single file renamed in the vault likewise (proven by the rename journal,
//!   else by its unchanged content in exactly one new file).
//! * Renames on the server: a folder or file renamed there is known by the server's file ids
//!   (else by the ETag a move keeps, and the size) and renamed here with `Vault::rename`.
//! * Folders: an empty folder travels both ways; a folder deleted on one side is deleted on the
//!   other once it holds nothing there.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use brulion_qtjson::{Object, Value};
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::{eq_ignore_case, to_lower};
use brulion_vault::config::is_notebook_settings_file;
use brulion_vault::types::{ChangeSource, VaultPath};

use crate::errors::*;
use crate::pool::JobPool;
use crate::remote::*;
use crate::syncengine::*;
use crate::syncrun::*;
use crate::synctypes::*;

/// `path` is `folder` or lies below it.
pub(crate) fn is_within(path: &str, folder: &str) -> bool {
    path == folder
        || (path.len() > folder.len()
            && path.starts_with(folder)
            && path.as_bytes()[folder.len()] == b'/')
}

fn add_ancestors(path: &str, out: &mut BTreeSet<VaultPath>) {
    for (i, c) in path.char_indices() {
        if c == '/' && i > 0 {
            out.insert(path[..i].to_owned());
        }
    }
}

fn depth_of(path: &str) -> usize {
    path.matches('/').count()
}

fn sorted_list(paths: &BTreeSet<VaultPath>) -> Vec<VaultPath> {
    let mut list: Vec<VaultPath> = paths.iter().cloned().collect();
    list.sort_by(|a, b| utf16_cmp(a, b));
    list
}

fn bare_entry(path: &str, is_dir: bool) -> RemoteEntry {
    RemoteEntry {
        path: path.to_owned(),
        is_dir,
        ..RemoteEntry::default()
    }
}

fn add_remote_parents(listing: &mut BTreeMap<VaultPath, RemoteEntry>, path: &str) {
    let mut parents = BTreeSet::new();
    add_ancestors(path, &mut parents);
    for parent in parents {
        listing
            .entry(parent.clone())
            .or_insert_with(|| bare_entry(&parent, true));
    }
}

trait HasPath {
    fn path_mut(&mut self) -> &mut VaultPath;
}
impl HasPath for RemoteEntry {
    fn path_mut(&mut self) -> &mut VaultPath {
        &mut self.path
    }
}
impl HasPath for brulion_vault::types::FileStat {
    fn path_mut(&mut self) -> &mut VaultPath {
        &mut self.path
    }
}

/// `from` renamed to `to` in a listing keyed by path.
fn rehome<E: HasPath>(entries: &mut BTreeMap<VaultPath, E>, from: &str, to: &str, folder: bool) {
    if !folder {
        if let Some(mut entry) = entries.remove(from) {
            *entry.path_mut() = to.to_owned();
            entries.insert(to.to_owned(), entry);
        }
        return;
    }
    let old = std::mem::take(entries);
    for (_, mut entry) in old {
        let p = entry.path_mut();
        if is_within(p, from) {
            *p = format!("{to}{}", &p[from.len()..]);
        }
        let key = p.clone();
        entries.insert(key, entry);
    }
}

fn synced_below(
    known: &BTreeSet<VaultPath>,
    states: &BTreeMap<VaultPath, SyncFileState>,
    folder: &str,
) -> bool {
    known.iter().any(|p| is_within(p, folder)) || states.keys().any(|p| is_within(p, folder))
}

/// Both absolute paths name one entry on disk (false when either is missing).
fn same_entry_on_disk(rc: &RunRc, a: &str, b: &str) -> bool {
    let fs = v(rc).borrow().fs();
    match (fs.canonical_path(a), fs.canonical_path(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

fn exists_abs(rc: &RunRc, abs: &str) -> bool {
    v(rc)
        .borrow()
        .fs()
        .metadata(abs)
        .is_some_and(|m| m.exists())
}

/// The synced files of `folder`, the ones directly in it first.
fn files_below(states: &BTreeMap<VaultPath, SyncFileState>, folder: &str) -> Vec<VaultPath> {
    let mut files: Vec<VaultPath> = states
        .keys()
        .filter(|k| k.as_str() != folder && is_within(k, folder) && !is_notebook_settings_file(k))
        .cloned()
        .collect();
    files.sort_by(|a, b| depth_of(a).cmp(&depth_of(b)).then_with(|| utf16_cmp(a, b)));
    files
}

/// At least half of the folder's parts are proven at the new name.
fn mostly_proven(folder: &str, files: &[VaultPath], proven: &BTreeSet<VaultPath>) -> bool {
    let (mut parts, mut proven_parts) = (0, 0);
    let mut subfolders: BTreeMap<String, (i32, i32)> = BTreeMap::new();
    for file in files {
        let rel = &file[folder.len() + 1..];
        match rel.find('/') {
            None => {
                parts += 1;
                if proven.contains(file) {
                    proven_parts += 1;
                }
            }
            Some(slash) => {
                let counts = subfolders.entry(rel[..slash].to_owned()).or_default();
                counts.1 += 1;
                if proven.contains(file) {
                    counts.0 += 1;
                }
            }
        }
    }
    for (proven_files, total) in subfolders.values() {
        parts += 1;
        if *proven_files > 0 && proven_files * 2 >= *total {
            proven_parts += 1;
        }
    }
    proven_parts > 0 && proven_parts * 2 >= parts
}

// ---------------------------------------------------------------------------------------------
// Moved content

pub(crate) fn is_deletion_candidate(r: &Run, path: &str) -> bool {
    r.states.contains_key(path) && r.local.contains_key(path) != r.remote.contains_key(path)
}

fn known_folders(r: &Run) -> BTreeSet<VaultPath> {
    let mut out = r.folder_states.clone();
    for path in r.states.keys() {
        if !is_notebook_settings_file(path) {
            add_ancestors(path, &mut out);
        }
    }
    out
}

pub(crate) fn new_local_hashes(rc: &RunRc, wanted: &[SyncFileState]) -> BTreeMap<String, i32> {
    let sizes: BTreeSet<i64> = wanted.iter().map(|s| s.size).collect();
    let max = max_file_size(rc);
    let candidates: Vec<(VaultPath, brulion_vault::types::FileStat)> = {
        let r = rc.borrow();
        r.local
            .iter()
            .filter(|(p, s)| !r.states.contains_key(*p) && sizes.contains(&s.size) && s.size <= max)
            .map(|(p, s)| (p.clone(), s.clone()))
            .collect()
    };
    let mut out = BTreeMap::new();
    for (path, stat) in candidates {
        if let Some(snap) = read_local(rc, &path, &stat, None).snap {
            *out.entry(snap.hash).or_default() += 1;
        }
    }
    out
}

pub(crate) fn count_moved(
    rc: &RunRc,
    paths: &[VaultPath],
    here: bool,
    arrived: &mut BTreeMap<String, i32>,
) -> i32 {
    let r = rc.borrow();
    let mut renamed_case: BTreeSet<String> = BTreeSet::new();
    let mut versions: BTreeMap<String, i32> = BTreeMap::new();
    let mut ids: BTreeSet<String> = BTreeSet::new();
    if here {
        for path in r.local.keys() {
            if !r.states.contains_key(path) {
                renamed_case.insert(to_lower(path));
            }
        }
    } else {
        for (path, entry) in &r.remote {
            if r.states.contains_key(path) {
                continue;
            }
            renamed_case.insert(to_lower(path));
            if !entry.etag.is_empty() {
                *versions.entry(entry.etag.clone()).or_default() += 1;
            }
            if !entry.file_id.is_empty() {
                ids.insert(entry.file_id.clone());
            }
        }
    }
    let take_one = |counts: &mut BTreeMap<String, i32>, key: &str| match counts.get_mut(key) {
        Some(n) if *n > 0 => {
            *n -= 1;
            true
        }
        _ => false,
    };
    let mut moved = 0;
    for path in paths {
        let state = r.states.get(path).cloned().unwrap_or_default();
        if renamed_case.contains(&to_lower(path))
            || take_one(arrived, &state.local_hash)
            || (!here && !state.remote_id.is_empty() && ids.remove(&state.remote_id))
            || take_one(&mut versions, &state.remote_etag)
        {
            moved += 1;
        }
    }
    moved
}

pub(crate) fn find_folder_moves(rc: &RunRc) -> Vec<FolderMove> {
    if rc.borrow().states.is_empty() {
        return Vec::new();
    }
    let mut new_by_name: BTreeMap<String, Vec<VaultPath>> = BTreeMap::new();
    {
        let r = rc.borrow();
        for path in r.local.keys() {
            if !r.states.contains_key(path) && !r.remote.contains_key(path) {
                new_by_name
                    .entry(paths::basename(path).to_owned())
                    .or_default()
                    .push(path.clone());
            }
        }
    }
    if new_by_name.is_empty() {
        return Vec::new();
    }
    for list in new_by_name.values_mut() {
        list.sort_by(|a, b| utf16_cmp(a, b));
    }
    let mut here = local_folders(rc);
    for path in rc.borrow().local.keys() {
        add_ancestors(path, &mut here);
    }
    let known = known_folders(&rc.borrow());
    let vanished = |folder: &str| {
        if folder.is_empty()
            || !known.contains(folder)
            || here.contains(folder)
            || !is_syncable_path(folder)
        {
            return false;
        }
        rc.borrow().remote_all.get(folder).is_some_and(|e| e.is_dir)
    };
    let sorted_known = sorted_list(&known);
    let mut queue: std::collections::VecDeque<VaultPath> = sorted_known
        .iter()
        .filter(|f| vanished(f) && !vanished(paths::dirname(f)))
        .cloned()
        .collect();
    let mut moves = Vec::new();
    let mut taken = BTreeSet::new();
    while let Some(from) = queue.pop_front() {
        if let Some(to) = rename_target(rc, &from, &known, &here, &new_by_name, &taken) {
            taken.insert(to.clone());
            moves.push(FolderMove { from, to });
            continue;
        }
        for folder in &sorted_known {
            if paths::dirname(folder) == from && vanished(folder) {
                queue.push_back(folder.clone());
            }
        }
    }
    moves.sort_by(|a, b| utf16_cmp(&a.to, &b.to));
    moves
}

fn rename_target(
    rc: &RunRc,
    from: &str,
    known: &BTreeSet<VaultPath>,
    local_folders: &BTreeSet<VaultPath>,
    new_by_name: &BTreeMap<String, Vec<VaultPath>>,
    taken: &BTreeSet<VaultPath>,
) -> Option<VaultPath> {
    let files = files_below(&rc.borrow().states, from);
    if files.is_empty() {
        return None;
    }
    let renamed_to = |to: &str| -> bool {
        if taken.contains(to)
            || is_within(to, from)
            || is_within(from, to)
            || !is_syncable_path(to)
            || !local_folders.contains(to)
        {
            return false;
        }
        if synced_below(known, &rc.borrow().states, to) {
            return false;
        }
        let lower = to_lower(to);
        let clash = rc
            .borrow()
            .remote_all
            .keys()
            .any(|p| !is_within(p, from) && is_within(&to_lower(p), &lower));
        if clash {
            return false;
        }
        let mut unchanged = BTreeSet::new();
        let mut found = 0;
        for file in &files {
            let target = format!("{to}{}", &file[from.len()..]);
            let (has_target, has_remote, journal, state) = {
                let r = rc.borrow();
                (
                    r.local.contains_key(&target),
                    r.remote.contains_key(file),
                    r.renamed_here.get(&target).cloned(),
                    r.states.get(file).cloned().unwrap_or_default(),
                )
            };
            if !has_target {
                continue;
            }
            if !has_remote || replaced_on_server(&rc.borrow(), file) {
                return false;
            }
            found += 1;
            if journal.as_deref() == Some(file.as_str()) || same_content(rc, &target, &state) {
                unchanged.insert(file.clone());
            }
        }
        if rc.borrow().local_looked_empty && unchanged.len() != found {
            return false;
        }
        mostly_proven(from, &files, &unchanged)
    };
    let mut tried = BTreeSet::new();
    for file in &files {
        let rel = &file[from.len()..];
        let Some(candidates) = new_by_name.get(paths::basename(file)) else {
            continue;
        };
        for candidate in candidates {
            if !candidate.ends_with(rel) || candidate.len() == rel.len() {
                continue;
            }
            let to = candidate[..candidate.len() - rel.len()].to_owned();
            if !tried.insert(to.clone()) {
                continue;
            }
            if renamed_to(&to) {
                return Some(to);
            }
        }
    }
    None
}

fn same_content(rc: &RunRc, local_path: &str, state: &SyncFileState) -> bool {
    let stat = rc
        .borrow()
        .local
        .get(local_path)
        .cloned()
        .unwrap_or_default();
    if !is_sync_text_path(local_path)
        && state
            .mtime
            .is_some_and(|m| stat.size == state.size && stat.mtime == m)
    {
        return true;
    }
    if stat.size != state.size || stat.size > max_file_size(rc) {
        return false;
    }
    read_local(rc, local_path, &stat, None)
        .snap
        .is_some_and(|s| s.hash == state.local_hash)
}

pub(crate) type Next = Box<dyn FnOnce(&RunRc)>;

pub(crate) fn move_folders(rc: &RunRc, index: usize, next: Next) {
    let mv = {
        let r = rc.borrow();
        if index >= r.moves.len() || r.cancelled {
            None
        } else {
            Some(r.moves[index].clone())
        }
    };
    let Some(mv) = mv else {
        next(rc);
        return;
    };
    let options = MoveOptions {
        folder: true,
        overwrite: false,
    };
    let m = mv.clone();
    r(rc).move_path(
        &mv.from,
        &mv.to,
        options,
        guarded(rc, move |rc, error: WebDavError| {
            if !error.is_error() {
                apply_remote_move(rc, &m, true);
            } else if error.is_fatal() {
                rc.borrow_mut().report.remote_error = error;
                finish(rc);
                return;
            }
            move_folders(rc, index + 1, next);
        }),
    );
}

pub(crate) fn find_file_moves(rc: &RunRc) -> Vec<FolderMove> {
    {
        let r = rc.borrow();
        if r.states.is_empty() || r.local_looked_empty {
            return Vec::new();
        }
    }
    let max_size = max_file_size(rc);
    let gone_here = |r: &Run, path: &str| {
        !is_notebook_settings_file(path)
            && r.states.contains_key(path)
            && !r.local.contains_key(path)
            && r.remote.contains_key(path)
            && !replaced_on_server(r, path)
    };
    let new_here = |r: &Run, path: &str| {
        !is_notebook_settings_file(path)
            && r.local.contains_key(path)
            && !r.states.contains_key(path)
            && !r.remote.contains_key(path)
    };
    let mut remote_names: BTreeMap<String, i32> = BTreeMap::new();
    for key in rc.borrow().remote_all.keys() {
        *remote_names.entry(to_lower(key)).or_default() += 1;
    }
    let free = |from: &str, to: &str| {
        let lower = to_lower(to);
        remote_names.get(&lower).copied().unwrap_or(0) - i32::from(to_lower(from) == lower) <= 0
    };
    let mut moves = Vec::new();
    let mut journaled: BTreeSet<VaultPath> = BTreeSet::new();
    {
        let r = rc.borrow();
        let mut origins: BTreeMap<&str, i32> = BTreeMap::new();
        for from in r.renamed_here.values() {
            *origins.entry(from.as_str()).or_default() += 1;
        }
        for (to, from) in &r.renamed_here {
            if origins.get(from.as_str()).copied() != Some(1)
                || !gone_here(&r, from)
                || !new_here(&r, to)
                || !free(from, to)
            {
                continue;
            }
            moves.push(FolderMove {
                from: from.clone(),
                to: to.clone(),
            });
            journaled.insert(from.clone());
            journaled.insert(to.clone());
        }
    }
    let mut gone_by_hash: BTreeMap<String, Vec<VaultPath>> = BTreeMap::new();
    let mut sizes: BTreeSet<i64> = BTreeSet::new();
    {
        let r = rc.borrow();
        let mut keys: Vec<&VaultPath> = r.states.keys().collect();
        keys.sort_by(|a, b| utf16_cmp(a, b));
        for path in keys {
            let s = &r.states[path];
            if !gone_here(&r, path) || journaled.contains(path) || s.size <= 0 || s.size > max_size
            {
                continue;
            }
            gone_by_hash
                .entry(s.local_hash.clone())
                .or_default()
                .push(path.clone());
            sizes.insert(s.size);
        }
    }
    let mut new_by_hash: BTreeMap<String, Vec<VaultPath>> = BTreeMap::new();
    if !gone_by_hash.is_empty() {
        let candidates: Vec<(VaultPath, brulion_vault::types::FileStat)> = {
            let r = rc.borrow();
            let mut c: Vec<_> = r
                .local
                .iter()
                .filter(|(p, s)| {
                    new_here(&r, p) && !journaled.contains(*p) && sizes.contains(&s.size)
                })
                .map(|(p, s)| (p.clone(), s.clone()))
                .collect();
            c.sort_by(|a, b| utf16_cmp(&a.0, &b.0));
            c
        };
        for (path, stat) in candidates {
            if let Some(snap) = read_local(rc, &path, &stat, None).snap {
                new_by_hash.entry(snap.hash).or_default().push(path);
            }
        }
    }
    for (hash, gone) in &gone_by_hash {
        let Some(arrived) = new_by_hash.get(hash) else {
            continue;
        };
        if gone.len() == 1 && arrived.len() == 1 {
            if free(&gone[0], &arrived[0]) {
                moves.push(FolderMove {
                    from: gone[0].clone(),
                    to: arrived[0].clone(),
                });
            }
            continue;
        }
        // Look-alikes: only a name that tells them apart.
        for from in gone {
            let name = paths::basename(from);
            let named = |p: &&VaultPath| paths::basename(p) == name;
            if arrived.iter().filter(named).count() != 1 || gone.iter().filter(named).count() != 1 {
                continue;
            }
            let to = arrived.iter().find(named).expect("one");
            if free(from, to) {
                moves.push(FolderMove {
                    from: from.clone(),
                    to: to.clone(),
                });
            }
        }
    }
    moves.sort_by(|a, b| utf16_cmp(&a.to, &b.to));
    moves
}

pub(crate) fn move_files(rc: &RunRc, next: Next) {
    let moves = {
        let r = rc.borrow();
        if r.file_moves.is_empty() || r.cancelled {
            None
        } else {
            Some(r.file_moves.clone())
        }
    };
    let Some(moves) = moves else {
        next(rc);
        return;
    };
    let Some(post_fn) = engine(rc).map(|e| e.borrow().post.clone()) else {
        return;
    };
    let pool = JobPool::new(engine(rc).map_or(1, |e| e.borrow().concurrency), post_fn);
    rc.borrow_mut().pool = Some(pool.clone());
    for mv in moves {
        let weak = Rc::downgrade(rc);
        pool.add(Box::new(move |done| {
            let Some(run) = weak.upgrade() else {
                done();
                return;
            };
            if run.borrow().finished || run.borrow().cancelled || remote(&run).is_none() {
                done();
                return;
            }
            let m = mv.clone();
            r(&run).move_path(
                &mv.from,
                &mv.to,
                MoveOptions::default(),
                guarded(&run, move |rc, error: WebDavError| {
                    if !error.is_error() {
                        apply_remote_move(rc, &m, false);
                    } else if error.is_fatal() {
                        let pool = {
                            let mut r = rc.borrow_mut();
                            if !r.report.remote_error.is_error() {
                                r.report.remote_error = error;
                            }
                            r.pool.clone()
                        };
                        if let Some(pool) = pool {
                            pool.stop();
                        }
                    }
                    done();
                }),
            );
        }));
    }
    let next = guarded(rc, move |rc, ()| {
        if rc.borrow().report.remote_error.is_error() {
            finish(rc);
            return;
        }
        next(rc);
    });
    pool.start(Box::new(move || next(())));
}

fn folder_stamp(rc: &RunRc) -> Value {
    let mut o = Object::new();
    o.insert("syncedAt", Value::Integer(now(rc).ms));
    Value::Object(o)
}

fn rebase_states(rc: &RunRc, from: &str, to: &str, is_folder: bool) {
    let rebased = |path: &str| format!("{to}{}", &path[from.len()..]);
    let state_paths: Vec<VaultPath> = {
        let r = rc.borrow();
        if !is_folder {
            r.states
                .contains_key(from)
                .then(|| from.to_owned())
                .into_iter()
                .collect()
        } else {
            r.states
                .keys()
                .filter(|k| is_within(k, from))
                .cloned()
                .collect()
        }
    };
    let store = st(rc);
    for path in state_paths {
        let target = rebased(&path);
        {
            let mut r = rc.borrow_mut();
            if let Some(s) = r.states.remove(&path) {
                r.states.insert(target.clone(), s);
            }
        }
        let mut store = store.borrow_mut();
        let state = store.get(&state_key(&path));
        let base = store.get(&base_key(&path));
        store.remove(&state_key(&path));
        store.remove(&base_key(&path));
        store.remove(&renamed_key(&target));
        if !state.is_undefined() {
            store.set(&state_key(&target), state);
        }
        if !base.is_undefined() {
            store.set(&base_key(&target), base);
        }
    }
    if !is_folder {
        return;
    }
    let folders: Vec<VaultPath> = rc.borrow().folder_states.iter().cloned().collect();
    for folder in folders {
        if !is_within(&folder, from) {
            continue;
        }
        let target = rebased(&folder);
        {
            let mut r = rc.borrow_mut();
            r.folder_states.remove(&folder);
            r.folder_states.insert(target.clone());
        }
        let stamp = folder_stamp(rc);
        let mut store = store.borrow_mut();
        store.remove(&folder_key(&folder));
        store.set(&folder_key(&target), stamp);
    }
}

fn rebase_journal(rc: &RunRc, here: Option<&str>, from: &str, to: &str, folder: bool) {
    let moved = |path: &str, old: &str, now: &str| -> Option<VaultPath> {
        let hit = if folder {
            is_within(path, old)
        } else {
            path == old
        };
        hit.then(|| format!("{now}{}", &path[old.len()..]))
    };
    let old = std::mem::take(&mut rc.borrow_mut().renamed_here);
    let store = st(rc);
    let mut journal = BTreeMap::new();
    for (key, value) in old {
        let new_key = here.and_then(|h| moved(&key, h, to));
        let origin = moved(&value, from, to);
        if new_key.is_none() && origin.is_none() {
            journal.insert(key, value);
            continue;
        }
        let new_key = new_key.unwrap_or_else(|| key.clone());
        let new_origin = origin.unwrap_or(value);
        store.borrow_mut().remove(&renamed_key(&key));
        if new_key == new_origin || rc.borrow().states.contains_key(&new_key) {
            continue;
        }
        let mut o = Object::new();
        o.insert("from", Value::String(new_origin.as_str().into()));
        store
            .borrow_mut()
            .set(&renamed_key(&new_key), Value::Object(o));
        journal.insert(new_key, new_origin);
    }
    rc.borrow_mut().renamed_here = journal;
}

pub(crate) fn adopt_case_only_folder_renames(rc: &RunRc) {
    let remote_dirs: BTreeMap<String, VaultPath> = {
        let r = rc.borrow();
        r.remote_all
            .iter()
            .filter(|(k, e)| e.is_dir && is_syncable_path(k))
            .map(|(k, _)| (to_lower(k), k.clone()))
            .collect()
    };
    if remote_dirs.is_empty() || rc.borrow().states.is_empty() {
        return;
    }
    let mut renamed = true;
    while renamed {
        renamed = false;
        let folders = sorted_list(&known_folders(&rc.borrow()));
        for from in folders {
            if from.is_empty()
                || !is_syncable_path(&from)
                || rc.borrow().remote_all.contains_key(&from)
            {
                continue;
            }
            let Some(to) = remote_dirs.get(&to_lower(&from)).cloned() else {
                continue;
            };
            if paths::dirname(&to) != paths::dirname(&from) {
                continue;
            }
            let (abs_from, abs_to) = {
                let vault = v(rc);
                let vault = vault.borrow();
                (vault.absolute_path(&from), vault.absolute_path(&to))
            };
            let is_dir = v(rc)
                .borrow()
                .fs()
                .metadata(&abs_from)
                .is_some_and(|m| m.is_dir());
            if !is_dir || !same_entry_on_disk(rc, &abs_from, &abs_to) {
                continue;
            }
            let here = v(rc).borrow().existing_case(&from);
            if paths::dirname(&here) != paths::dirname(&from) {
                continue;
            }
            if !rename_here(rc, &here, &from, &to, true) {
                continue;
            }
            if here != to {
                rc.borrow_mut()
                    .report
                    .local_folder_moves
                    .push(SyncFolderMove {
                        from: here.clone(),
                        to: to.clone(),
                    });
                record(rc, &to, SyncAction::MoveLocal);
            }
            renamed = true;
            break;
        }
    }
}

fn rename_here(rc: &RunRc, here: &str, from: &str, to: &str, folder: bool) -> bool {
    if here != to && !v(rc).borrow_mut().rename(here, to, ChangeSource::Sync) {
        return false;
    }
    rebase_states(rc, from, to, folder);
    rebase_journal(rc, Some(here), from, to, folder);
    rehome(&mut rc.borrow_mut().local, here, to, folder);
    true
}

pub(crate) fn replaced_on_server(r: &Run, path: &str) -> bool {
    match (r.states.get(path), r.remote.get(path)) {
        (Some(s), Some(e)) => {
            !s.remote_id.is_empty() && !e.file_id.is_empty() && s.remote_id != e.file_id
        }
        _ => false,
    }
}

fn same_remote_file(entry: &RemoteEntry, state: &SyncFileState) -> bool {
    if !state.remote_id.is_empty() && !entry.file_id.is_empty() {
        return entry.file_id == state.remote_id;
    }
    !entry.etag.is_empty() && entry.etag == state.remote_etag && entry.size == state.size
}

fn taken_here(rc: &RunRc, to: &str, from: &str) -> bool {
    let lower = to_lower(to);
    let clashes = |path: &str| !is_within(path, from) && is_within(&to_lower(path), &lower);
    if rc.borrow().local.keys().any(|p| clashes(p)) {
        return true;
    }
    let folders = v(rc).borrow().folders();
    if folders.iter().any(|f| clashes(&f.path)) {
        return true;
    }
    let (abs_to, abs_from) = {
        let vault = v(rc);
        let vault = vault.borrow();
        (vault.absolute_path(to), vault.absolute_path(from))
    };
    exists_abs(rc, &abs_to) && !same_entry_on_disk(rc, &abs_from, &abs_to)
}

pub(crate) fn adopt_remote_folder_moves(rc: &RunRc) {
    if rc.borrow().states.is_empty() {
        return;
    }
    let mut taken: BTreeSet<VaultPath> = BTreeSet::new();
    let mut refused: BTreeSet<VaultPath> = BTreeSet::new();
    let mut renamed = true;
    while renamed {
        renamed = false;
        let mut by_id: BTreeMap<String, VaultPath> = BTreeMap::new();
        let mut by_etag: BTreeMap<String, Vec<VaultPath>> = BTreeMap::new();
        {
            let r = rc.borrow();
            let mut keys: Vec<&VaultPath> = r.remote.keys().collect();
            keys.sort_by(|a, b| utf16_cmp(a, b));
            for path in keys {
                let e = &r.remote[path];
                if r.states.contains_key(path) {
                    continue;
                }
                if !e.file_id.is_empty() {
                    by_id.insert(e.file_id.clone(), path.clone());
                }
                if !e.etag.is_empty() {
                    by_etag
                        .entry(e.etag.clone())
                        .or_default()
                        .push(path.clone());
                }
            }
        }
        if by_id.is_empty() && by_etag.is_empty() {
            return;
        }
        let known = known_folders(&rc.borrow());
        let vanished = |folder: &str, refused: &BTreeSet<VaultPath>| {
            if folder.is_empty()
                || !known.contains(folder)
                || !is_syncable_path(folder)
                || rc.borrow().remote_all.contains_key(folder)
                || refused.contains(folder)
            {
                return false;
            }
            v(rc).borrow_mut().stat(folder).is_some_and(|s| s.is_dir)
        };
        let sorted_known = sorted_list(&known);
        let mut queue: std::collections::VecDeque<VaultPath> = sorted_known
            .iter()
            .filter(|f| vanished(f, &refused) && !vanished(paths::dirname(f), &refused))
            .cloned()
            .collect();
        while !renamed {
            let Some(from) = queue.pop_front() else {
                break;
            };
            if let Some(to) = remote_rename_target(rc, &from, &known, &by_id, &by_etag, &taken) {
                if !rename_here(rc, &from, &from, &to, true) {
                    refused.insert(from);
                    continue;
                }
                taken.insert(to.clone());
                rc.borrow_mut()
                    .report
                    .local_folder_moves
                    .push(SyncFolderMove {
                        from: from.clone(),
                        to: to.clone(),
                    });
                record(rc, &to, SyncAction::MoveLocal);
                renamed = true;
                continue;
            }
            for folder in &sorted_known {
                if paths::dirname(folder) == from && vanished(folder, &refused) {
                    queue.push_back(folder.clone());
                }
            }
        }
    }
}

fn remote_rename_target(
    rc: &RunRc,
    from: &str,
    known: &BTreeSet<VaultPath>,
    by_id: &BTreeMap<String, VaultPath>,
    by_etag: &BTreeMap<String, Vec<VaultPath>>,
    taken: &BTreeSet<VaultPath>,
) -> Option<VaultPath> {
    let files = files_below(&rc.borrow().states, from);
    if files.is_empty() {
        return None;
    }
    let renamed_to = |to: &str| -> bool {
        if taken.contains(to) || is_within(to, from) || is_within(from, to) || !is_syncable_path(to)
        {
            return false;
        }
        if synced_below(known, &rc.borrow().states, to) {
            return false;
        }
        if taken_here(rc, to, from) {
            return false;
        }
        let r = rc.borrow();
        let mut proven = BTreeSet::new();
        let mut found = 0;
        for file in &files {
            let Some(remote) = r.remote.get(&format!("{to}{}", &file[from.len()..])) else {
                continue;
            };
            found += 1;
            if same_remote_file(remote, &r.states[file]) {
                proven.insert(file.clone());
            }
        }
        if r.remote_looked_empty && proven.len() != found {
            return false;
        }
        mostly_proven(from, &files, &proven)
    };
    let mut tried = BTreeSet::new();
    for file in &files {
        let state = rc.borrow().states[file].clone();
        let rel = &file[from.len()..];
        let candidates: Vec<VaultPath> = match by_id.get(&state.remote_id) {
            Some(id) if !state.remote_id.is_empty() => vec![id.clone()],
            _ => by_etag.get(&state.remote_etag).cloned().unwrap_or_default(),
        };
        for candidate in candidates {
            if !candidate.ends_with(rel) || candidate.len() == rel.len() {
                continue;
            }
            let to = candidate[..candidate.len() - rel.len()].to_owned();
            if !tried.insert(to.clone()) {
                continue;
            }
            if renamed_to(&to) {
                return Some(to);
            }
        }
    }
    None
}

pub(crate) fn adopt_remote_file_moves(rc: &RunRc) {
    {
        let r = rc.borrow();
        if r.states.is_empty() || r.local_looked_empty {
            return;
        }
    }
    let mut by_id: BTreeMap<String, VaultPath> = BTreeMap::new();
    let mut by_etag: BTreeMap<String, Vec<VaultPath>> = BTreeMap::new();
    let mut gone: Vec<VaultPath> = Vec::new();
    let mut synced_etags: BTreeMap<String, i32> = BTreeMap::new();
    {
        let r = rc.borrow();
        let mut keys: Vec<&VaultPath> = r.remote.keys().collect();
        keys.sort_by(|a, b| utf16_cmp(a, b));
        for path in keys {
            let e = &r.remote[path];
            if is_notebook_settings_file(path) {
                continue;
            }
            if r.states.contains_key(path) {
                if replaced_on_server(&r, path) {
                    by_id.insert(e.file_id.clone(), path.clone());
                }
                continue;
            }
            if !e.file_id.is_empty() {
                by_id.insert(e.file_id.clone(), path.clone());
            }
            if !e.etag.is_empty() {
                by_etag
                    .entry(e.etag.clone())
                    .or_default()
                    .push(path.clone());
            }
        }
        if by_id.is_empty() && by_etag.is_empty() {
            return;
        }
        for path in r.states.keys() {
            if !is_notebook_settings_file(path)
                && r.local.contains_key(path)
                && (!r.remote_all.contains_key(path) || replaced_on_server(&r, path))
            {
                gone.push(path.clone());
            }
        }
        for s in r.states.values() {
            if !s.remote_etag.is_empty() {
                *synced_etags.entry(s.remote_etag.clone()).or_default() += 1;
            }
        }
    }
    gone.sort_by(|a, b| utf16_cmp(a, b));
    let here: Rc<RefCell<BTreeSet<String>>> = Rc::new(RefCell::new(BTreeSet::new()));
    let add_here = |path: &str| {
        let mut h = here.borrow_mut();
        h.insert(to_lower(path));
        let mut parents = BTreeSet::new();
        add_ancestors(path, &mut parents);
        for parent in parents {
            h.insert(to_lower(&parent));
        }
    };
    let local_keys: Vec<VaultPath> = rc.borrow().local.keys().cloned().collect();
    for path in &local_keys {
        add_here(path);
    }
    for folder in v(rc).borrow().folders() {
        here.borrow_mut().insert(to_lower(&folder.path));
    }
    let taken_here_already = |to: &str, from: &str| {
        let lower = to_lower(to);
        if lower != to_lower(from) && here.borrow().contains(&lower) {
            return true;
        }
        let (abs_to, abs_from) = {
            let vault = v(rc);
            let vault = vault.borrow();
            (vault.absolute_path(to), vault.absolute_path(from))
        };
        exists_abs(rc, &abs_to) && !same_entry_on_disk(rc, &abs_from, &abs_to)
    };
    let mut taken: BTreeSet<VaultPath> = BTreeSet::new();
    let mut renamed = true;
    while renamed && !gone.is_empty() {
        renamed = false;
        let mut i = 0;
        while i < gone.len() {
            let from = gone[i].clone();
            let (state, looked_empty) = {
                let r = rc.borrow();
                (r.states[&from].clone(), r.remote_looked_empty)
            };
            let mut to: Option<VaultPath> = None;
            match by_id.get(&state.remote_id) {
                Some(id) if !state.remote_id.is_empty() => to = Some(id.clone()),
                _ => {
                    if !looked_empty && synced_etags.get(&state.remote_etag).copied() == Some(1) {
                        let r = rc.borrow();
                        let versions = by_etag.get(&state.remote_etag).cloned().unwrap_or_default();
                        let same: Vec<&VaultPath> = versions
                            .iter()
                            .filter(|p| {
                                r.remote
                                    .get(*p)
                                    .is_some_and(|e| same_remote_file(e, &state))
                            })
                            .collect();
                        if same.len() == 1 {
                            to = Some(same[0].clone());
                        }
                    }
                }
            }
            let Some(to) = to else {
                i += 1;
                continue;
            };
            let ok = !taken.contains(&to)
                && rc
                    .borrow()
                    .remote
                    .get(&to)
                    .is_some_and(|e| same_remote_file(e, &state))
                && !taken_here_already(&to, &from);
            if !ok {
                i += 1;
                continue;
            }
            if !rename_here(rc, &from, &from, &to, false) {
                gone.remove(i);
                continue;
            }
            taken.insert(to.clone());
            add_here(&to);
            here.borrow_mut().remove(&to_lower(&from));
            gone.remove(i);
            renamed = true;
            rc.borrow_mut()
                .report
                .local_file_moves
                .push(SyncFolderMove {
                    from: from.clone(),
                    to: to.clone(),
                });
            record(rc, &to, SyncAction::MoveFileLocal);
        }
    }
}

fn apply_remote_move(rc: &RunRc, mv: &FolderMove, folder: bool) {
    rebase_states(rc, &mv.from, &mv.to, folder);
    rebase_journal(rc, None, &mv.from, &mv.to, folder);
    {
        let mut r = rc.borrow_mut();
        rehome(&mut r.remote, &mv.from, &mv.to, folder);
        rehome(&mut r.remote_all, &mv.from, &mv.to, folder);
        add_remote_parents(&mut r.remote_all, &mv.to);
        let m = SyncFolderMove {
            from: mv.from.clone(),
            to: mv.to.clone(),
        };
        if folder {
            r.report.folder_moves.push(m);
        } else {
            r.report.file_moves.push(m);
        }
    }
    record(
        rc,
        &mv.to,
        if folder {
            SyncAction::MoveRemote
        } else {
            SyncAction::MoveFileRemote
        },
    );
}

pub(crate) fn note_remote_written(rc: &RunRc, path: &str, is_dir: bool) {
    let mut r = rc.borrow_mut();
    if r.remote_all.get(path).is_none_or(|e| e.is_dir != is_dir) {
        r.remote_all
            .insert(path.to_owned(), bare_entry(path, is_dir));
    }
    add_remote_parents(&mut r.remote_all, path);
}

pub(crate) fn note_remote_deleted(rc: &RunRc, path: &str) {
    rc.borrow_mut()
        .remote_all
        .retain(|k, _| !is_within(k, path));
}

// ---------------------------------------------------------------------------------------------
// Folders

fn local_folders(rc: &RunRc) -> BTreeSet<VaultPath> {
    v(rc)
        .borrow()
        .folders()
        .into_iter()
        .filter(|f| !f.path.is_empty() && is_syncable_path(&f.path))
        .map(|f| f.path)
        .collect()
}

fn remote_folders(r: &Run) -> BTreeSet<VaultPath> {
    r.remote_all
        .iter()
        .filter(|(k, e)| e.is_dir && is_syncable_path(k))
        .map(|(k, _)| k.clone())
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FolderOpKind {
    DeleteLocal,
    DeleteRemote,
    CreateLocal,
    CreateRemote,
}

#[derive(Debug, Clone)]
struct FolderOp {
    kind: FolderOpKind,
    path: VaultPath,
}

pub(crate) fn sync_folders(rc: &RunRc, done: Next) {
    let local = local_folders(rc);
    let (remote, known, hold) = {
        let r = rc.borrow();
        (remote_folders(&r), known_folders(&r), r.hold_deletions)
    };
    let mut all: BTreeSet<VaultPath> = local.union(&remote).cloned().collect();
    for f in &known {
        if is_syncable_path(f) {
            all.insert(f.clone());
        }
    }
    let sorted = sorted_list(&all);
    let mut ops = Vec::new();
    let one_sided = |ops: &mut Vec<FolderOp>,
                     folder: &str,
                     local_only: FolderOpKind,
                     remote_only: FolderOpKind| {
        let l = local.contains(folder);
        let r = remote.contains(folder);
        if l != r {
            ops.push(FolderOp {
                kind: if l { local_only } else { remote_only },
                path: folder.to_owned(),
            });
        }
    };
    if !hold {
        let mut deepest = sorted.clone();
        deepest.sort_by_key(|p| std::cmp::Reverse(depth_of(p)));
        for folder in &deepest {
            if known.contains(folder) {
                one_sided(
                    &mut ops,
                    folder,
                    FolderOpKind::DeleteLocal,
                    FolderOpKind::DeleteRemote,
                );
            }
        }
    }
    for folder in &sorted {
        if !known.contains(folder) {
            one_sided(
                &mut ops,
                folder,
                FolderOpKind::CreateRemote,
                FolderOpKind::CreateLocal,
            );
        }
    }
    run_folder_ops(
        rc,
        Rc::new(ops),
        0,
        Rc::new(RefCell::new(Some(Box::new(move |rc: &RunRc| {
            let go = {
                let r = rc.borrow();
                !r.finished && !r.cancelled && !r.report.remote_error.is_error()
            };
            if go {
                record_folders(rc);
            }
            done(rc);
        }) as Next))),
    );
}

fn folder_failed(rc: &RunRc, path: &str, code: &str, message: &str, status: i32) {
    rc.borrow_mut().report.errors.push(SyncFileError {
        path: path.to_owned(),
        message: brulion_log::redact(message),
        code: code.to_owned(),
        status,
    });
}

type SharedNext = Rc<RefCell<Option<Next>>>;

fn run_folder_ops(rc: &RunRc, ops: Rc<Vec<FolderOp>>, mut index: usize, done: SharedNext) {
    let fatal = |rc: &RunRc, error: &WebDavError| {
        if !error.is_fatal() {
            return false;
        }
        {
            let mut r = rc.borrow_mut();
            if !r.report.remote_error.is_error() {
                r.report.remote_error = error.clone();
            }
        }
        finish(rc);
        true
    };
    while index < ops.len() {
        {
            let r = rc.borrow();
            if r.cancelled || r.finished {
                break;
            }
        }
        let op = ops[index].clone();
        let next = {
            let (ops, done) = (ops.clone(), done.clone());
            move |rc: &RunRc| run_folder_ops(rc, ops, index + 1, done)
        };
        match op.kind {
            FolderOpKind::DeleteLocal => {
                let vault = v(rc);
                let (absolute, fs) = {
                    let vault = vault.borrow();
                    (vault.absolute_path(&op.path), vault.fs())
                };
                let meta = fs.metadata(&absolute);
                if !meta.as_ref().is_some_and(|m| m.is_dir())
                    || meta.as_ref().is_some_and(|m| m.is_symlink)
                {
                    index += 1;
                    continue;
                }
                let others: Vec<VaultPath> = rc
                    .borrow()
                    .remote_all
                    .values()
                    .filter(|e| e.is_dir && e.path != op.path && eq_ignore_case(&e.path, &op.path))
                    .map(|e| e.path.clone())
                    .collect();
                let still_there = others.iter().any(|p| {
                    let abs = vault.borrow().absolute_path(p);
                    same_entry_on_disk(rc, &absolute, &abs)
                });
                if still_there {
                    index += 1;
                    continue;
                }
                let empty = fs.read_dir(&absolute).is_ok_and(|e| e.is_empty());
                if !empty || !fs.remove_dir(&absolute) {
                    index += 1;
                    continue;
                }
                vault.borrow_mut().remove(&op.path, ChangeSource::Sync);
                record(rc, &op.path, SyncAction::DeleteFolderLocal);
                index += 1;
                continue;
            }
            FolderOpKind::CreateLocal => {
                let vault = v(rc);
                let skip = {
                    let mut vault = vault.borrow_mut();
                    vault.exists(&op.path) || vault.existing_case(&op.path) != op.path
                };
                if skip {
                    index += 1;
                    continue;
                }
                let ok = vault.borrow_mut().create_folder(&op.path);
                if ok {
                    record(rc, &op.path, SyncAction::CreateFolderLocal);
                } else {
                    let error = vault.borrow().error_string().to_owned();
                    folder_failed(rc, &op.path, "write-failed", &error, 0);
                }
                index += 1;
                continue;
            }
            FolderOpKind::CreateRemote => {
                let clash = rc
                    .borrow()
                    .remote_all
                    .keys()
                    .any(|p| eq_ignore_case(p, &op.path));
                if clash {
                    index += 1;
                    continue;
                }
                let path = op.path.clone();
                r(rc).mkdirs(
                    &op.path,
                    guarded(rc, move |rc, error: WebDavError| {
                        if fatal(rc, &error) {
                            return;
                        }
                        if error.is_error() {
                            folder_failed(
                                rc,
                                &path,
                                web_dav_error_code_name(error.code),
                                &error.message,
                                error.status,
                            );
                        } else {
                            note_remote_written(rc, &path, true);
                            record(rc, &path, SyncAction::CreateFolderRemote);
                        }
                        next(rc);
                    }),
                );
                return;
            }
            FolderOpKind::DeleteRemote => {
                let holds = rc
                    .borrow()
                    .remote_all
                    .keys()
                    .any(|p| *p != op.path && is_within(p, &op.path));
                if holds {
                    index += 1;
                    continue;
                }
                let path = op.path.clone();
                r(rc).list_folder(
                    &op.path,
                    guarded(rc, move |rc, listed: ListResult| {
                        if listed.error.is(WebDavErrorCode::NotFound) {
                            note_remote_deleted(rc, &path);
                            next(rc);
                            return;
                        }
                        if fatal(rc, &listed.error) {
                            return;
                        }
                        if listed.error.is_error() {
                            folder_failed(
                                rc,
                                &path,
                                web_dav_error_code_name(listed.error.code),
                                &listed.error.message,
                                listed.error.status,
                            );
                            next(rc);
                            return;
                        }
                        if !listed.entries.is_empty() {
                            let mut r = rc.borrow_mut();
                            for entry in listed.entries {
                                r.remote_all.insert(entry.path.clone(), entry);
                            }
                            drop(r);
                            next(rc);
                            return;
                        }
                        let p = path.clone();
                        r(rc).remove(
                            &path,
                            RemoveOptions::default(),
                            guarded(rc, move |rc, error: WebDavError| {
                                if fatal(rc, &error) {
                                    return;
                                }
                                if error.is_error() {
                                    folder_failed(
                                        rc,
                                        &p,
                                        web_dav_error_code_name(error.code),
                                        &error.message,
                                        error.status,
                                    );
                                } else {
                                    note_remote_deleted(rc, &p);
                                    record(rc, &p, SyncAction::DeleteFolderRemote);
                                }
                                next(rc);
                            }),
                        );
                    }),
                );
                return;
            }
        }
    }
    let done = done.borrow_mut().take();
    if let Some(done) = done {
        done(rc);
    }
}

fn record_folders(rc: &RunRc) {
    let local = local_folders(rc);
    let (remote, known, old) = {
        let r = rc.borrow();
        (
            remote_folders(&r),
            known_folders(&r),
            r.folder_states.clone(),
        )
    };
    let mut keep: BTreeSet<VaultPath> = local.intersection(&remote).cloned().collect();
    for folder in &known {
        if is_syncable_path(folder) && (local.contains(folder) || remote.contains(folder)) {
            keep.insert(folder.clone());
        }
    }
    let stamp = folder_stamp(rc);
    let store = st(rc);
    let mut store = store.borrow_mut();
    for folder in &keep {
        if !old.contains(folder) {
            store.set(&folder_key(folder), stamp.clone());
        }
    }
    for folder in &old {
        if !keep.contains(folder) {
            store.remove(&folder_key(folder));
        }
    }
    drop(store);
    rc.borrow_mut().folder_states = keep;
}
