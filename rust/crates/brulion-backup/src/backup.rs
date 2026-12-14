//! Names, manifest, folder and schedule of the backups (`backup.h`, `backup.cpp`): the file name
//! `Brulion-<notebook>-yyyy-MM-dd-HHmmss.zip` and what reads it back, what a backup says about
//! itself in the ZIP's comment ([`backup_manifest`], [`read_backup_manifest`]), the backups of a
//! folder newest first and which of them pruning takes, what a notebook's backup holds
//! ([`collect_sources`], [`fingerprint`]) and when a scheduled check runs one ([`is_due`],
//! [`decide`]).

use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use brulion_dates::days_to;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_util::paths;
use brulion_util::unicode::{nfc, to_lower, to_upper};
use brulion_vault::Vault;
use brulion_vault::config::{
    COMMENTS_FOLDER, NOTEBOOK_SETTINGS_FILES, is_comment_path, is_notebook_settings_file,
};
use brulion_vault::types::{FileStat, sort_by_path, sort_paths};
use jiff::SignedDuration;
use jiff::civil::DateTime;
use sha1::{Digest, Sha1};

pub const DEFAULT_KEEP: i32 = 7;
/// The browser keeps its files in memory as well as in IndexedDB (docs/WEB.md): fewer copies.
pub const BROWSER_DEFAULT_KEEP: i32 = 2;
pub const MIN_KEEP: i32 = 1;
pub const MAX_KEEP: i32 = 100;

/// More than any comment Brulion writes.
const MANIFEST_TAIL_BYTES: u64 = 4096;
const END_OF_DIRECTORY_SIZE: usize = 22;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Interval {
    #[default]
    Daily,
    Weekly,
}

/// A notebook's name as a part of a file name ("Moje notatki/x" → "Moje notatki x"): NFC,
/// nothing a file system or a link cannot take, never empty.
pub fn notebook_file_part(notebook_name: &str) -> String {
    let part = paths::sanitize_file_name(notebook_name);
    let part = part.trim_end_matches('.');
    if part.is_empty() {
        "Untitled".to_owned()
    } else {
        part.to_owned()
    }
}

/// "Brulion-<notebook>-yyyy-MM-dd-HHmmss.zip".
pub fn backup_file_name(notebook_name: &str, now: DateTime) -> String {
    format!(
        "Brulion-{}-{:04}-{:02}-{:02}-{:02}{:02}{:02}.zip",
        notebook_file_part(notebook_name),
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

/// The time in the name of a backup of this notebook; nothing for any other file name, also for
/// a date that does not exist or another notebook's name.
pub fn backup_file_time(file_name: &str, notebook_name: &str) -> Option<DateTime> {
    let name = nfc(file_name);
    let prefix = format!("Brulion-{}-", notebook_file_part(notebook_name));
    if !name.starts_with(&prefix) || !name.ends_with(".zip") || name.len() < prefix.len() + 4 {
        return None;
    }
    let stamp = name.get(prefix.len()..name.len() - 4)?;
    // `^[0-9]{4}-[0-9]{2}-[0-9]{2}-[0-9]{6}$`
    let shape: Vec<char> = "dddd-dd-dd-dddddd".chars().collect();
    let bytes = stamp.as_bytes();
    if bytes.len() != shape.len()
        || !bytes.iter().zip(&shape).all(|(b, s)| match s {
            'd' => b.is_ascii_digit(),
            _ => *b == b'-',
        })
    {
        return None;
    }
    let number = |from: usize, to: usize| -> i32 { stamp[from..to].parse().unwrap_or(0) };
    let year = number(0, 4);
    // (There is no year 0 in `QDate`.)
    if year < 1 {
        return None;
    }
    DateTime::new(
        i16::try_from(year).ok()?,
        i8::try_from(number(5, 7)).ok()?,
        i8::try_from(number(8, 10)).ok()?,
        i8::try_from(number(11, 13)).ok()?,
        i8::try_from(number(13, 15)).ok()?,
        i8::try_from(number(15, 17)).ok()?,
        0,
    )
    .ok()
}

/// `folder`/[`backup_file_name`] at `now`, or a second later while that name is taken.
pub fn free_backup_path(folder: &str, notebook_name: &str, now: DateTime) -> String {
    let join = |name: &str| {
        if folder.is_empty() || folder.ends_with('/') {
            format!("{folder}{name}")
        } else {
            format!("{folder}/{name}")
        }
    };
    let mut time = now;
    let mut path = join(&backup_file_name(notebook_name, time));
    while Path::new(&path).exists() {
        match time.checked_add(SignedDuration::from_secs(1)) {
            Ok(later) => time = later,
            Err(_) => break,
        }
        path = join(&backup_file_name(notebook_name, time));
    }
    path
}

/// What a backup says about itself, in the ZIP's comment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BackupManifest {
    /// Brulion wrote this comment (no comment, or another: not valid).
    pub valid: bool,
    /// `Vault::id()` of the notebook it was made from.
    pub notebook_id: String,
    /// No file was left out.
    pub complete: bool,
    pub files: i32,
}

/// The comment `BackupWriter` stores: `{"brulionBackup":1,"complete":true,"files":3,"notebook":"…"}`
/// as `QJsonDocument::toJson(Compact)` writes it.
pub fn backup_manifest(notebook_id: &str, complete: bool, files: i32) -> Vec<u8> {
    let mut o = Object::new();
    o.insert("brulionBackup", Value::from(1));
    o.insert("notebook", Value::from(notebook_id));
    o.insert("complete", Value::from(complete));
    o.insert("files", Value::from(files));
    to_json(&Value::Object(o), JsonFormat::Compact).into_bytes()
}

/// The manifest of the archive at `path`, from its last bytes only. Never trusted for safety —
/// an archive may come from anywhere; it says which copies are this notebook's own.
pub fn read_backup_manifest(path: &str) -> BackupManifest {
    let Ok(mut file) = std::fs::File::open(path) else {
        return BackupManifest::default();
    };
    let Ok(size) = file.metadata().map(|m| m.len()) else {
        return BackupManifest::default();
    };
    if file
        .seek(SeekFrom::Start(size.saturating_sub(MANIFEST_TAIL_BYTES)))
        .is_err()
    {
        return BackupManifest::default();
    }
    let mut tail = Vec::new();
    if file
        .take(MANIFEST_TAIL_BYTES)
        .read_to_end(&mut tail)
        .is_err()
    {
        return BackupManifest::default();
    }
    manifest_of_tail(&tail)
}

/// [`read_backup_manifest`] of the last bytes of an archive.
pub fn manifest_of_tail(tail: &[u8]) -> BackupManifest {
    const SIGNATURE: &[u8; 4] = b"PK\x05\x06";
    if tail.len() < 4 {
        return BackupManifest::default();
    }
    // The end-of-directory record whose comment reaches exactly to the end of the file.
    for at in (0..=tail.len() - 4).rev() {
        if &tail[at..at + 4] != SIGNATURE || at + END_OF_DIRECTORY_SIZE > tail.len() {
            continue;
        }
        let length = usize::from(tail[at + 20]) | (usize::from(tail[at + 21]) << 8);
        if at + END_OF_DIRECTORY_SIZE + length != tail.len() {
            continue;
        }
        let Ok(Value::Object(json)) = parse(&tail[at + END_OF_DIRECTORY_SIZE..]) else {
            return BackupManifest::default();
        };
        if json.value("brulionBackup").to_int() != 1 {
            return BackupManifest::default();
        }
        return BackupManifest {
            valid: true,
            notebook_id: json.value("notebook").to_qstring(),
            complete: json.value("complete").to_bool(),
            files: json.value("files").to_int(),
        };
    }
    BackupManifest::default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupFile {
    /// As it is on disk.
    pub file_name: String,
    /// Absolute.
    pub path: String,
    /// From the name.
    pub time: DateTime,
    pub size: i64,
    /// From the manifest; "" when it has none.
    pub notebook_id: String,
    /// From the manifest; without one: not known to be complete.
    pub complete: bool,
}

/// The backups named after this notebook in `folder` (regular files, by whole name), newest
/// first, also those of another notebook of that name (their `notebook_id` tells).
pub fn list_backups(folder: &str, notebook_name: &str) -> Vec<BackupFile> {
    let Ok(read) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    // (`QDir`'s order: by name, letter case aside; the newest-first sort below is stable.)
    let mut names: Vec<(String, std::fs::Metadata)> = Vec::new();
    for entry in read.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() || !kind.is_file() {
            continue;
        }
        let (Some(name), Ok(meta)) = (
            entry.file_name().to_str().map(str::to_owned),
            entry.metadata(),
        ) else {
            continue;
        };
        names.push((name, meta));
    }
    names.sort_by_key(|a| to_lower(&a.0));
    let mut out = Vec::new();
    for (name, meta) in names {
        let Some(time) = backup_file_time(&name, notebook_name) else {
            continue;
        };
        let path = Path::new(folder)
            .join(&name)
            .to_string_lossy()
            .replace('\\', "/");
        let manifest = read_backup_manifest(&path);
        out.push(BackupFile {
            file_name: name,
            path,
            time,
            size: i64::try_from(meta.len()).unwrap_or(i64::MAX),
            notebook_id: if manifest.valid {
                manifest.notebook_id
            } else {
                String::new()
            },
            complete: manifest.valid && manifest.complete,
        });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.time));
    out
}

/// The file names to delete so that at most `keep` complete and `keep` incomplete backups of
/// this notebook stay (`backups` newest first, by the time in their names). Only backups with
/// this `notebook_id` are ever given: another notebook's, or one without a manifest, is left
/// alone and not counted. Without `prune_complete` (the new backup left files out) no complete
/// one is given: an incomplete copy never pushes a good one out. `protect` is never given and
/// counts as kept.
pub fn backups_to_prune(
    backups: &[BackupFile],
    keep: i32,
    notebook_id: &str,
    protect: &HashSet<String>,
    prune_complete: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    if notebook_id.is_empty() {
        return out;
    }
    let limit = usize::try_from(keep.max(MIN_KEEP)).unwrap_or(1);
    let mut kept_complete = 0usize;
    let mut kept_incomplete = 0usize;
    for file in backups {
        if file.notebook_id == notebook_id && protect.contains(&file.file_name) {
            if file.complete {
                kept_complete += 1;
            } else {
                kept_incomplete += 1;
            }
        }
    }
    for file in backups {
        if file.notebook_id != notebook_id || protect.contains(&file.file_name) {
            continue;
        }
        let kept = if file.complete {
            &mut kept_complete
        } else {
            &mut kept_incomplete
        };
        if *kept < limit {
            *kept += 1;
        } else if prune_complete || !file.complete {
            out.push(file.file_name.clone());
        }
    }
    out
}

/// What [`prune_backups`] did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pruned {
    /// The names deleted.
    pub removed: Vec<String>,
    /// The names that could not be.
    pub failed: Vec<String>,
}

/// [`backups_to_prune`] on the folder's files, deleted.
pub fn prune_backups(
    folder: &str,
    notebook_name: &str,
    keep: i32,
    notebook_id: &str,
    protect: &HashSet<String>,
    prune_complete: bool,
) -> Pruned {
    let mut out = Pruned::default();
    let names = backups_to_prune(
        &list_backups(folder, notebook_name),
        keep,
        notebook_id,
        protect,
        prune_complete,
    );
    for name in names {
        if std::fs::remove_file(Path::new(folder).join(&name)).is_ok() {
            out.removed.push(name);
        } else {
            out.failed.push(name);
        }
    }
    out
}

/// `\.zip\.[A-Za-z0-9]{6}$` at the end of `name`: where its match starts.
fn partial_suffix_start(name: &str) -> Option<usize> {
    let bytes = name.as_bytes();
    if bytes.len() < 11 {
        return None;
    }
    let start = bytes.len() - 11;
    (&bytes[start..start + 5] == b".zip."
        && bytes[start + 5..].iter().all(u8::is_ascii_alphanumeric))
    .then_some(start)
}

/// Delete what an interrupted run of this notebook left (`QSaveFile`'s "<backup name>.XXXXXX")
/// when older than a day at `now_ms` (ms since the epoch). The number deleted.
pub fn remove_stale_partials(folder: &str, notebook_name: &str, now_ms: i64) -> usize {
    let Ok(read) = std::fs::read_dir(folder) else {
        return 0;
    };
    let mut removed = 0;
    for entry in read.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() || !kind.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some(start) = partial_suffix_start(&name) else {
            continue;
        };
        if !name.starts_with("Brulion-") {
            continue;
        }
        let backup_name = format!("{}.zip", &name[..start]);
        if backup_file_time(&backup_name, notebook_name).is_none() {
            continue;
        }
        let Some(modified_ms) = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| jiff::Timestamp::try_from(t).ok())
            .map(|t| t.as_millisecond())
        else {
            continue;
        };
        if (now_ms - modified_ms) / 1000 > 24 * 3600 && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// The nearest existing folder at or above `path`, canonical, plus what does not exist yet.
fn canonical_as_far_as_it_exists(path: &str) -> String {
    let absolute = std::path::absolute(path)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_owned());
    let mut existing = brulion_qt::clean_path(&absolute);
    let mut rest = String::new();
    while !Path::new(&existing).exists() {
        let Some(slash) = existing.rfind('/') else {
            return brulion_qt::clean_path(path);
        };
        if slash == 0 {
            return brulion_qt::clean_path(path);
        }
        rest.insert_str(0, &existing[slash..]);
        existing.truncate(slash);
    }
    let canonical = std::fs::canonicalize(&existing)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    canonical + &rest
}

/// `path` is `folder` or lies inside it, links resolved; for what does not exist yet the nearest
/// existing folder above it counts.
pub fn is_inside_folder(path: &str, folder: &str) -> bool {
    let inner = canonical_as_far_as_it_exists(path);
    let outer = canonical_as_far_as_it_exists(folder);
    let prefix = if outer.ends_with('/') {
        outer.clone()
    } else {
        format!("{outer}/")
    };
    inner == outer || inner.starts_with(&prefix)
}

/// A file named `<stem><random six letters or digits>` made in `folder` and removed when the
/// returned guard is dropped (`QTemporaryFile`): its name, or why it could not be made.
#[derive(Debug)]
struct Probe {
    path: std::path::PathBuf,
    name: String,
}

impl Probe {
    fn create(folder: &str, stem: &str) -> Result<Probe, String> {
        const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        let mut last = String::from("cannot create a file");
        for _ in 0..16 {
            let name = format!("{stem}{}", brulion_util::strings::random_text(ALPHABET, 6));
            let path = Path::new(folder).join(&name);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(_) => return Ok(Probe { path, name }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    last = e.to_string();
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        Err(last)
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A file can be created in `folder`. `Err` carries the reason (English, for the log).
pub fn check_folder_writable(folder: &str) -> Result<(), String> {
    if !Path::new(folder).is_dir() {
        return Err("no such folder".to_owned());
    }
    Probe::create(folder, ".brulion-backup-probe-").map(|_| ())
}

/// `folder` holds one file for "a" and "A" (Android's shared storage, Windows, macOS): a
/// short-lived probe file (a name the vault ignores). False when it cannot tell.
pub fn is_case_insensitive_folder(folder: &str) -> bool {
    let Ok(probe) = Probe::create(folder, ".brulion-tmp-CaseProbe-") else {
        return false;
    };
    let dir = Path::new(folder);
    dir.join(to_lower(&probe.name)).exists() && dir.join(to_upper(&probe.name)).exists()
}

/// One file of the notebook, as the vault knows it at the start of a run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceFile {
    pub path: String,
    pub absolute_path: String,
    pub size: i64,
    pub mtime: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sources {
    /// Sorted by path; with the settings folder's files that are the notebook's
    /// ([`is_notebook_data_file`]: .brulion/config.json, .brulion/dictionary.txt, the comments).
    pub files: Vec<SourceFile>,
    /// Tracked folders with no tracked file or folder in them.
    pub empty_folders: Vec<String>,
    pub total_bytes: i64,
}

impl Sources {
    /// The files that make a notebook not empty: without those of its settings folder
    /// ([`is_notebook_data_file`]: the settings, the dictionary, the comments).
    pub fn notebook_file_count(&self) -> usize {
        self.files
            .iter()
            .filter(|f| !is_notebook_data_file(&f.path))
            .count()
    }
}

/// A file of the settings folder (`.brulion`) that is the notebook's, not this device's: its
/// settings and its personal dictionary ([`NOTEBOOK_SETTINGS_FILES`]) and a comment of a shared
/// notebook — a `.md` file right in `.brulion/comments`, hidden and temporary names left out as
/// the comments' store leaves them. A backup carries these and nothing else found there (caches,
/// the device's state, AI chats), and never a folder under one of these names.
pub fn is_notebook_data_file(path: &str) -> bool {
    is_notebook_settings_file(path)
        || (path != COMMENTS_FOLDER
            && is_comment_path(path)
            && !paths::basename(path).starts_with('.'))
}

/// A file of the settings folder as it is on disk now (a link is no file of the notebook). Not
/// from the vault's cache: the vault does not watch that folder, so what another program put
/// there — a sync tool, `brulion-cli` — it may not know yet, and the comments' store and the
/// spelling read the disk too.
fn data_file_on_disk(vault: &mut Vault, path: &str) -> Option<FileStat> {
    // (A write of the vault's own that is on its way is waited for.)
    let _known = vault.stat(path);
    let meta = vault.fs().metadata(&vault.absolute_path(path))?;
    if meta.is_symlink || !meta.is_file() {
        return None;
    }
    let target = meta.target?;
    Some(FileStat::new(path, false, target.size, target.mtime_ms))
}

/// The notebook's files of its settings folder, which [`Vault::files`] does not list: the
/// settings files, and the comments by the names their folder holds.
fn notebook_data_files(vault: &mut Vault) -> Vec<FileStat> {
    let mut out = Vec::new();
    for settings in NOTEBOOK_SETTINGS_FILES {
        out.extend(data_file_on_disk(vault, settings));
    }
    let comments = vault.absolute_path(COMMENTS_FOLDER);
    for name in vault.fs().read_dir(&comments).unwrap_or_default() {
        if name.contains('\\') {
            continue; // a separator to the vault: the name of another file there
        }
        let path = paths::join(COMMENTS_FOLDER, &name);
        if is_notebook_data_file(&path) {
            out.extend(data_file_on_disk(vault, &path));
        }
    }
    out
}

/// What a backup of `vault` holds now, on its thread: the notebook's files from the vault's cache
/// (no disk access), the few of its settings folder from the disk ([`is_notebook_data_file`]: the
/// vault lists and watches none of them).
pub fn collect_sources(vault: &mut Vault) -> Sources {
    let mut out = Sources::default();
    let mut files: Vec<FileStat> = vault.files();
    files.extend(notebook_data_files(vault));
    sort_by_path(&mut files);
    out.files.reserve(files.len());
    let mut non_empty: HashSet<String> = HashSet::new();
    let mut mark_parents = |path: &str| {
        let mut end = path.rfind('/');
        while let Some(slash) = end {
            if slash == 0 {
                break;
            }
            let parent = &path[..slash];
            if non_empty.contains(parent) {
                break; // and so are the folders above it
            }
            non_empty.insert(parent.to_owned());
            end = path[..slash].rfind('/');
        }
    };
    for f in &files {
        out.files.push(SourceFile {
            path: f.path.clone(),
            absolute_path: vault.absolute_path(&f.path),
            size: f.size,
            mtime: f.mtime,
        });
        out.total_bytes += f.size;
        mark_parents(&f.path);
    }
    let folders = vault.folders();
    for f in &folders {
        mark_parents(&f.path);
    }
    for f in &folders {
        if !non_empty.contains(&f.path) && !paths::is_ignored(&f.path) {
            out.empty_folders.push(f.path.clone());
        }
    }
    sort_paths(&mut out.empty_folders);
    out
}

/// A hash of the paths, sizes and modification times: unchanged means nothing to back up.
pub fn fingerprint(sources: &Sources) -> String {
    let mut hash = Sha1::new();
    for f in &sources.files {
        hash.update(f.path.as_bytes());
        hash.update(format!("\0{}\0{}\n", f.size, f.mtime).as_bytes());
    }
    for folder in &sources.empty_folders {
        hash.update(folder.as_bytes());
        hash.update(b"/\n");
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    pub interval: Interval,
    pub keep: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            interval: Interval::Daily,
            keep: DEFAULT_KEEP,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScheduleState {
    /// Of the last automatic or manual backup; `None`: none yet.
    pub last_backup: Option<DateTime>,
    /// What it held.
    pub last_fingerprint: String,
    /// The file is still in the folder in use.
    pub last_file_exists: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Disabled,
    /// The interval has not passed.
    NotDue,
    /// Due, but the last backup, still there, holds exactly this.
    Unchanged,
    /// Nothing to back up: an empty notebook never pushes good backups out.
    Empty,
    Run,
}

/// The interval has passed: another calendar day (Daily), seven days (Weekly). No last backup,
/// or a last backup "in the future" (the clock was set back), is due: the schedule never wedges.
pub fn is_due(interval: Interval, last: Option<DateTime>, now: DateTime) -> bool {
    let Some(last) = last else {
        return true;
    };
    if last > now {
        return true;
    }
    let days = days_to(last.date(), now.date());
    match interval {
        Interval::Daily => days >= 1,
        Interval::Weekly => days >= 7,
    }
}

/// What a scheduled check does. `file_count`: [`Sources::notebook_file_count`].
pub fn decide(
    settings: &Settings,
    state: &ScheduleState,
    fingerprint: &str,
    file_count: usize,
    now: DateTime,
) -> Decision {
    if !settings.enabled {
        return Decision::Disabled;
    }
    if !is_due(settings.interval, state.last_backup, now) {
        return Decision::NotDue;
    }
    if file_count == 0 {
        return Decision::Empty;
    }
    if state.last_file_exists
        && !state.last_fingerprint.is_empty()
        && state.last_fingerprint == fingerprint
    {
        return Decision::Unchanged;
    }
    Decision::Run
}
