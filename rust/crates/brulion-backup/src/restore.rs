//! Restoring a backup into the open notebook as a reviewable, reversible operation
//! (`restore.h`): [`plan_restore`] says what would change, come back and go to the trash (the
//! user sees the counts first), then [`RestoreApplier`] applies it through the Vault with
//! `ChangeSource::Import` — what is replaced stays in History, what the backup does not hold goes
//! to the trash, and the sync's mass-deletion guard sees ordinary deletions. Nothing is written
//! before the whole backup was checked ([`RestoreChecker`]).

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use brulion_util::unicode::case_fold;
use brulion_vault::types::{ChangeSource, change_source_name, sort_paths};
use brulion_vault::{FsWriter, Vault};

use crate::archive::{
    ArchiveEntry, ArchiveLimits, ArchiveProblem, ArchiveReader, Extraction, Step, file_crc32,
};
use crate::backup::{
    BackupManifest, collect_sources, is_case_insensitive_folder, is_notebook_data_file,
};
use crate::task::{Clock, Task};

/// The largest entry restored (the archive limit): a file above 4 MiB is inflated into a staging
/// file next to its place, never into memory.
pub const MAX_RESTORED_ENTRY_BYTES: i64 = 64 << 30;
/// A file above this is never held in memory: it is inflated into a staging file next to its
/// place (`Vault::new_staging_file`) and put in place by `Vault::write_staged`.
const STREAM_ABOVE_BYTES: i64 = 4 << 20;
/// History keeps text; anything larger is compared by size elsewhere in the vault as well.
const MAX_HISTORY_BYTES: i64 = 16 << 20;
/// The budget of one piece of a check's inflating, as the C++ gives it.
const VERIFY_SLICE_MS: u32 = 4;

/// One file of a restore's target (from the vault's cache).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotebookFile {
    pub path: String,
    pub absolute_path: String,
    pub size: i64,
}

/// An entry to write, and where: the notebook's spelling of a name that differs only in letter
/// case (case-insensitive storage holds one file for both).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlannedWrite {
    pub entry: ArchiveEntry,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RestorePlan {
    /// The file exists with other bytes.
    pub to_change: Vec<PlannedWrite>,
    /// The file is gone.
    pub to_recreate: Vec<PlannedWrite>,
    /// Files of the notebook the backup does not hold.
    pub to_trash: Vec<String>,
    /// Trashed before anything is written: a folder where the backup has a file, a file where
    /// the backup has a folder. (Their files are also in `to_trash`.)
    pub remove_first: Vec<String>,
    /// Empty folders of the backup that are missing.
    pub folders_to_create: Vec<String>,
    /// Entries above the limit: left alone (the file stays as it is).
    pub too_large: Vec<String>,
    /// Same bytes: not touched.
    pub identical: i32,
    pub bytes_to_write: i64,
    /// The backup left files out, or does not say: what it lacks may just have been missed, so
    /// only blockers go to the trash ([`RestoreChecker`]). [`plan_restore`] itself does not
    /// decide this.
    pub incomplete: bool,
}

impl RestorePlan {
    pub fn has_changes(&self) -> bool {
        !self.to_change.is_empty()
            || !self.to_recreate.is_empty()
            || !self.to_trash.is_empty()
            || !self.folders_to_create.is_empty()
    }
}

/// The notebook's file an entry's file lands on: its own; on case-insensitive storage also a
/// spelling in another letter case, unless another entry has that very name.
struct TargetLookup<'a> {
    case_insensitive: bool,
    files: HashMap<&'a str, &'a NotebookFile>,
    folded: HashMap<String, &'a NotebookFile>,
    entries: HashSet<&'a str>,
}

impl<'a> TargetLookup<'a> {
    fn new(
        current: &'a [NotebookFile],
        entries: &'a [ArchiveEntry],
        case_insensitive: bool,
    ) -> Self {
        let mut files = HashMap::new();
        let mut folded = HashMap::new();
        for file in current {
            files.insert(file.path.as_str(), file);
            if case_insensitive {
                folded.insert(case_fold(&file.path), file);
            }
        }
        let mut names = HashSet::new();
        if case_insensitive {
            for entry in entries {
                names.insert(entry.path.as_str());
            }
        }
        Self {
            case_insensitive,
            files,
            folded,
            entries: names,
        }
    }

    /// `None`: the entry's file lands on none of the notebook's.
    fn find(&self, path: &str) -> Option<&'a NotebookFile> {
        if let Some(file) = self.files.get(path) {
            return Some(*file);
        }
        if !self.case_insensitive {
            return None;
        }
        let twin = self.folded.get(&case_fold(path))?;
        (!self.entries.contains(twin.path.as_str())).then_some(*twin)
    }
}

/// `path` is one of `folders` or lies inside one.
fn is_inside_any(path: &str, folders: &[String]) -> bool {
    folders.iter().any(|folder| {
        path.starts_with(folder.as_str())
            && (path.len() == folder.len() || path.as_bytes().get(folder.len()) == Some(&b'/'))
    })
}

/// Names one case-insensitive storage cannot hold apart: two files, or a file and a folder.
fn case_collision(entries: &[ArchiveEntry]) -> Option<String> {
    let mut files: HashMap<String, String> = HashMap::new();
    let mut folders: HashSet<String> = HashSet::new();
    for entry in entries {
        let folded = case_fold(&entry.path);
        if entry.folder {
            folders.insert(folded.clone());
        } else if files.contains_key(&folded) {
            return Some(entry.path.clone());
        } else {
            files.insert(folded.clone(), entry.path.clone());
        }
        for (slash, _) in folded.match_indices('/') {
            if slash > 0 {
                folders.insert(folded[..slash].to_owned());
            }
        }
    }
    // (In the entries' order, so that the answer does not depend on a hash's.)
    entries
        .iter()
        .filter(|e| !e.folder)
        .find(|e| folders.contains(&case_fold(&e.path)))
        .map(|e| e.path.clone())
}

/// The plan (pure). `crc_of`: the CRC-32 of the notebook's files whose size equals their entry's
/// (a file without one counts as different). The settings folder's files — .brulion/config.json,
/// .brulion/dictionary.txt, the comments ([`is_notebook_data_file`]) — are compared and written
/// like files, but never trashed: a backup without them (one made before they were in backups,
/// or of a notebook that had none) leaves them alone. Names differing only
/// in letter case are different files unless `case_insensitive` (the notebook's storage holds one
/// file for both); then an entry takes the notebook's spelling, unless another entry has that
/// very name.
pub fn plan_restore(
    entries: &[ArchiveEntry],
    current: &[NotebookFile],
    current_folders: &[String],
    crc_of: &HashMap<String, u32>,
    case_insensitive: bool,
    max_entry_bytes: i64,
) -> RestorePlan {
    let mut plan = RestorePlan::default();
    let lookup = TargetLookup::new(current, entries, case_insensitive);
    let mut kept: HashSet<&str> = HashSet::new();
    let folder_key = |path: &str| {
        if case_insensitive {
            case_fold(path)
        } else {
            path.to_owned()
        }
    };
    let mut folders: HashMap<String, &str> = HashMap::new();
    for folder in current_folders {
        folders.insert(folder_key(folder), folder.as_str());
    }
    let mut blockers: HashSet<String> = HashSet::new();
    let note_blockers = |blockers: &mut HashSet<String>, path: &str, entry_is_file: bool| {
        // A file of the notebook where the entry needs a folder…
        for (slash, _) in path.match_indices('/') {
            if slash > 0
                && let Some(file) = lookup.find(&path[..slash])
            {
                blockers.insert(file.path.clone());
            }
        }
        // … and for a file, a folder of the notebook where it would go.
        if entry_is_file
            && lookup.find(path).is_none()
            && let Some(folder) = folders.get(&folder_key(path))
        {
            blockers.insert((*folder).to_owned());
        }
    };

    let mut identical: Vec<PlannedWrite> = Vec::new();
    for entry in entries {
        if entry.folder {
            note_blockers(&mut blockers, &entry.path, false);
            if let Some(file) = lookup.find(&entry.path) {
                blockers.insert(file.path.clone());
            }
            if !folders.contains_key(&folder_key(&entry.path)) {
                plan.folders_to_create.push(entry.path.clone());
            }
            continue;
        }
        let target = lookup.find(&entry.path);
        if let Some(target) = target {
            kept.insert(target.path.as_str());
        }
        if entry.size > max_entry_bytes {
            plan.too_large.push(entry.path.clone());
            continue;
        }
        let Some(target) = target else {
            note_blockers(&mut blockers, &entry.path, true);
            plan.to_recreate.push(PlannedWrite {
                entry: entry.clone(),
                target: entry.path.clone(),
            });
            plan.bytes_to_write += entry.size;
            continue;
        };
        let same = target.size == entry.size
            && crc_of
                .get(&target.path)
                .is_some_and(|crc| *crc == entry.crc32);
        let write = PlannedWrite {
            entry: entry.clone(),
            target: target.path.clone(),
        };
        if same {
            identical.push(write);
        } else {
            plan.bytes_to_write += entry.size;
            plan.to_change.push(write);
        }
    }
    for file in current {
        if !kept.contains(file.path.as_str()) && !is_notebook_data_file(&file.path) {
            plan.to_trash.push(file.path.clone());
        }
    }
    plan.remove_first = blockers.into_iter().collect();
    sort_paths(&mut plan.remove_first);
    // A blocker goes with all it holds: what is identical below it must be written back.
    for write in identical {
        if is_inside_any(&write.target, &plan.remove_first) {
            plan.bytes_to_write += write.entry.size;
            plan.to_recreate.push(write);
        } else {
            plan.identical += 1;
        }
    }
    plan
}

/// The notebook's files as a restore compares them. On the vault's thread, from its cache.
pub fn notebook_files(vault: &mut Vault) -> Vec<NotebookFile> {
    collect_sources(vault)
        .files
        .into_iter()
        .map(|f| NotebookFile {
            path: f.path,
            absolute_path: f.absolute_path,
            size: f.size,
        })
        .collect()
}

pub fn notebook_folders(vault: &Vault) -> Vec<String> {
    vault.folders().into_iter().map(|f| f.path).collect()
}

// ---- Checking ---------------------------------------------------------------------------------

/// What checking a backup is asked.
#[derive(Debug, Clone, Default)]
pub struct RestoreCheckOptions {
    /// Its storage is probed ([`is_case_insensitive_folder`]).
    pub notebook_root: String,
    /// Tests: instead of the probe.
    pub case_insensitive: Option<bool>,
    pub limits: ArchiveLimits,
    /// Refuse (`ArchiveProblem::NotABackup`) an archive without Brulion's manifest: a file the
    /// user picked may be any ZIP. The listed backups of the notebook's folder are Brulion's by
    /// their names.
    pub require_manifest: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RestoreCheck {
    pub problem: ArchiveProblem,
    pub cancelled: bool,
    /// English, for the log.
    pub detail: String,
    pub plan: RestorePlan,
    /// What the archive says about itself and holds (set once its entries were read).
    pub manifest: BackupManifest,
    /// Files in it (folders not counted).
    pub files: i32,
    /// Their size, uncompressed.
    pub bytes: i64,
}

impl RestoreCheck {
    pub fn ok(&self) -> bool {
        self.problem == ArchiveProblem::None && !self.cancelled
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Entries,
    Hash,
    Verify,
}

/// Checks a backup against the notebook, a step at a time: every entry validated, the notebook's
/// files compared (size, then CRC-32), the bytes to be written inflated and their checksums
/// compared. A [`Task`]: the host steps it on a thread of its pool, or in slices.
#[derive(Debug)]
pub struct RestoreChecker {
    archive: String,
    current: Vec<NotebookFile>,
    folders: Vec<String>,
    options: RestoreCheckOptions,
    case_insensitive: bool,
    cancel: Arc<AtomicBool>,
    phase: Phase,
    reader: Option<ArchiveReader>,
    verifying: Option<Extraction>,
    entries: Vec<ArchiveEntry>,
    /// The notebook's files of an entry's size.
    to_hash: Vec<NotebookFile>,
    crcs: HashMap<String, u32>,
    to_verify: Vec<PlannedWrite>,
    next: usize,
    result: RestoreCheck,
}

impl RestoreChecker {
    pub fn new(
        archive_path: &str,
        current: Vec<NotebookFile>,
        current_folders: Vec<String>,
        options: RestoreCheckOptions,
    ) -> Self {
        Self {
            archive: archive_path.to_owned(),
            current,
            folders: current_folders,
            options,
            case_insensitive: false,
            cancel: Arc::new(AtomicBool::new(false)),
            phase: Phase::Entries,
            reader: None,
            verifying: None,
            entries: Vec::new(),
            to_hash: Vec::new(),
            crcs: HashMap::new(),
            to_verify: Vec::new(),
            next: 0,
            result: RestoreCheck::default(),
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// A handle to cancel from another thread.
    pub fn canceller(&self) -> crate::archive::Canceller {
        crate::archive::Canceller::from_flag(self.cancel.clone())
    }

    pub fn result(&self) -> &RestoreCheck {
        &self.result
    }

    pub fn into_result(self) -> RestoreCheck {
        self.result
    }

    /// One piece of the check: the entries, a file's checksum or an entry inflated. `true` when
    /// over.
    fn advance(&mut self) -> bool {
        if self.cancel.load(Ordering::SeqCst) {
            self.result.cancelled = true;
            return true;
        }
        match self.phase {
            Phase::Entries => {
                self.read_entries();
                !self.result.ok()
            }
            Phase::Hash => {
                if self.next < self.to_hash.len() {
                    self.hash_next();
                    return false;
                }
                self.result.plan = plan_restore(
                    &self.entries,
                    &self.current,
                    &self.folders,
                    &self.crcs,
                    self.case_insensitive,
                    MAX_RESTORED_ENTRY_BYTES,
                );
                self.apply_manifest();
                self.to_verify = self
                    .result
                    .plan
                    .to_change
                    .iter()
                    .chain(self.result.plan.to_recreate.iter())
                    .cloned()
                    .collect();
                self.next = 0;
                self.phase = Phase::Verify;
                false
            }
            Phase::Verify => {
                if self.next >= self.to_verify.len() {
                    return true;
                }
                // An entry is inflated a few milliseconds at a time: without threads a large one
                // must not hold the host.
                if self.verifying.is_none() {
                    let entry = &self.to_verify[self.next].entry;
                    self.verifying = self
                        .reader
                        .as_ref()
                        .and_then(|reader| reader.begin_extract(entry));
                }
                let step = match self.verifying.as_mut() {
                    Some(extraction) => {
                        extraction.step(None, VERIFY_SLICE_MS, Some(self.cancel.as_ref()))
                    }
                    None => Step::Failed,
                };
                if step == Step::More {
                    return false;
                }
                if step == Step::Done || self.cancel.load(Ordering::SeqCst) {
                    self.verifying = None;
                    self.next += 1;
                    return false;
                }
                self.result.problem = ArchiveProblem::Damaged;
                self.result.detail = self.to_verify[self.next].entry.path.clone();
                true
            }
        }
    }

    fn read_entries(&mut self) {
        let mut reader = ArchiveReader::new(&self.archive);
        let info = reader.read_entries(&self.options.limits);
        if !info.ok() {
            self.result.problem = info.problem;
            self.result.detail = info.detail;
            self.reader = Some(reader);
            return;
        }
        self.reader = Some(reader);
        self.entries = info.entries;
        self.result.manifest = crate::backup::read_backup_manifest(&self.archive);
        self.result.files =
            i32::try_from(self.entries.iter().filter(|e| !e.folder).count()).unwrap_or(i32::MAX);
        self.result.bytes = info.total_bytes;
        if self.options.require_manifest && !self.result.manifest.valid {
            // A ZIP of someone else's: restoring it would replace the notebook with whatever it
            // holds.
            self.result.problem = ArchiveProblem::NotABackup;
            self.result.detail = "no Brulion manifest in the archive".to_owned();
            return;
        }
        // Restoring an archive without a single file of a notebook would only empty this one.
        let has_files = self
            .entries
            .iter()
            .any(|e| !e.folder && !is_notebook_data_file(&e.path));
        if !has_files {
            self.result.problem = ArchiveProblem::NoFiles;
            self.result.detail = "no files in the archive".to_owned();
            return;
        }
        self.case_insensitive = match self.options.case_insensitive {
            Some(value) => value,
            None => {
                !self.options.notebook_root.is_empty()
                    && is_case_insensitive_folder(&self.options.notebook_root)
            }
        };
        if self.case_insensitive
            && let Some(collision) = case_collision(&self.entries)
        {
            self.result.problem = ArchiveProblem::CaseCollision;
            self.result.detail = format!("“{collision}” collides on this storage");
            return;
        }
        let lookup = TargetLookup::new(&self.current, &self.entries, self.case_insensitive);
        let mut to_hash = Vec::new();
        for entry in &self.entries {
            let target = if entry.folder {
                None
            } else {
                lookup.find(&entry.path)
            };
            if let Some(target) = target
                && target.size == entry.size
                && entry.size <= MAX_RESTORED_ENTRY_BYTES
            {
                to_hash.push(target.clone());
            }
        }
        self.to_hash = to_hash;
        self.phase = Phase::Hash;
    }

    /// A backup that left files out (or does not say) cannot tell what the notebook should not
    /// hold: of the trash only what stands in the way of its files stays in the plan.
    fn apply_manifest(&mut self) {
        if self.result.manifest.valid && self.result.manifest.complete {
            return;
        }
        let plan = &mut self.result.plan;
        plan.incomplete = true;
        let blockers = plan.remove_first.clone();
        plan.to_trash.retain(|path| is_inside_any(path, &blockers));
    }

    fn hash_next(&mut self) {
        let file = &self.to_hash[self.next];
        self.next += 1;
        if let Some(crc) = file_crc32(&file.absolute_path, Some(self.cancel.as_ref())) {
            self.crcs.insert(file.path.clone(), crc);
        }
    }
}

impl Task for RestoreChecker {
    fn step(&mut self, budget_ms: u32) -> bool {
        let clock = Clock::start();
        while !self.advance() {
            if clock.over(budget_ms) {
                return false;
            }
        }
        self.verifying = None;
        self.reader = None; // the archive is closed as soon as the check is over
        true
    }
}

// ---- Applying ---------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RestoreResult {
    pub changed: i32,
    pub recreated: i32,
    pub trashed: i32,
    pub folders_created: i32,
    /// Files that could not be written or trashed.
    pub failed: Vec<String>,
    /// Stopped: what was done stays done.
    pub cancelled: bool,
    /// Something could not be written: nothing else was trashed.
    pub trash_skipped: bool,
    /// English, for the log.
    pub detail: String,
}

impl RestoreResult {
    pub fn ok(&self) -> bool {
        self.failed.is_empty() && !self.cancelled && !self.trash_skipped && self.detail.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApplyPhase {
    Start,
    Writes,
    Folders,
    Trash,
}

/// A large entry on its way into a staging file.
struct Staging {
    path: String,
    writer: Box<dyn FsWriter>,
    extraction: Extraction,
    write: usize,
}

impl std::fmt::Debug for Staging {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Staging")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

/// Applies a plan: blockers to the trash, files written, folders made, the rest to the trash —
/// the last only when every write succeeded. Everything happens on the caller's thread a slice
/// at a time ([`RestoreApplier::step`] with the vault): the vault is the owner's. (The C++ reads
/// the next files ahead on a pool's thread; here the host runs `step` where it likes.)
#[derive(Debug)]
pub struct RestoreApplier {
    plan: RestorePlan,
    archive: String,
    reader: ArchiveReader,
    writes: Vec<PlannedWrite>,
    phase: ApplyPhase,
    next_write: usize,
    next_trash: usize,
    staging: Option<Staging>,
    cancel: Arc<AtomicBool>,
    result: RestoreResult,
    events: Vec<String>,
    warnings: Vec<String>,
    finished: bool,
}

impl RestoreApplier {
    /// Apply `plan` from the backup at `archive_path`.
    pub fn new(plan: RestorePlan, archive_path: &str) -> Self {
        let writes = plan
            .to_change
            .iter()
            .chain(plan.to_recreate.iter())
            .cloned()
            .collect();
        Self {
            plan,
            archive: archive_path.to_owned(),
            reader: ArchiveReader::new(archive_path),
            writes,
            phase: ApplyPhase::Start,
            next_write: 0,
            next_trash: 0,
            staging: None,
            cancel: Arc::new(AtomicBool::new(false)),
            result: RestoreResult::default(),
            events: Vec::new(),
            warnings: Vec::new(),
            finished: false,
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// A handle to cancel from another thread.
    pub fn canceller(&self) -> crate::archive::Canceller {
        crate::archive::Canceller::from_flag(self.cancel.clone())
    }

    pub fn is_running(&self) -> bool {
        !self.finished
    }

    /// 0 … 1 of the writes and the trash done.
    pub fn progress(&self) -> f64 {
        let total = self.writes.len() + self.plan.to_trash.len();
        if total > 0 {
            (self.next_write + self.next_trash) as f64 / total as f64
        } else {
            1.0
        }
    }

    /// The paths (a file or a folder) that go to the trash now, since the last call: an editor
    /// showing one must not save it back (the C++'s `aboutToRemove` signal).
    pub fn take_events(&mut self) -> Vec<String> {
        std::mem::take(&mut self.events)
    }

    /// The warnings for the log since the last call (the C++'s `lcVault` warnings).
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    fn warn(&mut self, text: String) {
        self.warnings.push(text);
    }

    fn finish(&mut self, vault: &mut Vault) -> Option<RestoreResult> {
        self.drop_staging(vault);
        self.finished = true;
        Some(self.result.clone())
    }

    fn drop_staging(&mut self, vault: &Vault) {
        if let Some(staging) = self.staging.take() {
            drop(staging.writer);
            vault.fs().remove_file(&staging.path);
        }
    }

    fn remove_blockers(&mut self, vault: &mut Vault) {
        for path in self.plan.remove_first.clone() {
            self.events.push(path.clone());
            if !vault.remove(&path, ChangeSource::Import) {
                self.result.failed.push(path);
            }
        }
    }

    /// The archive is still what was checked: the first thing before the first write.
    fn archive_unchanged(&mut self) -> bool {
        let info = self.reader.read_entries(&ArchiveLimits::default());
        if !info.ok() {
            self.result.detail = info.detail;
            return false;
        }
        let unchanged = self.writes.iter().all(|write| {
            info.entries.get(write.entry.index).is_some_and(|now| {
                now.path == write.entry.path
                    && now.crc32 == write.entry.crc32
                    && now.size == write.entry.size
            })
        });
        if !unchanged {
            self.result.detail = "the backup changed since it was checked".to_owned();
        }
        unchanged
    }

    /// The file at the write's target may be replaced (History first, a file that cannot be read
    /// never). `bytes`: the new content, or `None` when it is too large to be held (streamed):
    /// the file differs, the plan saw to that.
    fn may_replace(
        &mut self,
        vault: &mut Vault,
        write: &PlannedWrite,
        bytes: Option<&[u8]>,
    ) -> bool {
        // A file that exists but cannot be read is never replaced: neither History nor a safety
        // backup could have its bytes. The vault snapshots what it holds in memory; what a
        // restore replaces is recorded from the disk. Binary files have no History: the safety
        // backup holds them.
        let Some(stat) = vault.stat(&write.target) else {
            return true;
        };
        if stat.is_dir {
            return true;
        }
        let current: Option<Vec<u8>> = if stat.size <= MAX_HISTORY_BYTES {
            vault.read_binary(&write.target)
        } else {
            std::fs::File::open(vault.absolute_path(&write.target))
                .ok()
                .map(|_| Vec::new())
        };
        let Some(current) = current else {
            self.warn(format!(
                "Restore: {} cannot be read: not replaced",
                write.target
            ));
            return false;
        };
        let history = vault.history().cloned();
        if let Some(history) = history
            && stat.size <= MAX_HISTORY_BYTES
            && bytes.is_none_or(|new| current != new)
            && !current.contains(&0)
            && !history.snapshot_bytes(
                &write.target,
                &current,
                change_source_name(ChangeSource::Import),
            )
        {
            self.warn(format!(
                "Restore: no history of {}: {}",
                write.target,
                history.error_string()
            ));
            return false;
        }
        true
    }

    fn write_one(&mut self, vault: &mut Vault, write: &PlannedWrite, bytes: &[u8]) -> bool {
        if !self.may_replace(vault, write, Some(bytes)) {
            return false;
        }
        if !vault.write_binary(&write.target, bytes, ChangeSource::Import) {
            let text = format!("Restore: {}", vault.error_string());
            self.warn(text);
            return false;
        }
        true
    }

    fn write_staged(
        &mut self,
        vault: &mut Vault,
        write: &PlannedWrite,
        staging: Option<&str>,
    ) -> bool {
        let Some(staging) = staging else {
            let text = format!("Restore: {}: {}", write.target, vault.error_string());
            self.warn(text);
            return false;
        };
        if !self.may_replace(vault, write, None) {
            vault.fs().remove_file(staging);
            return false;
        }
        // (The staged file is gone afterwards in every case.)
        if !vault.write_staged(&write.target, staging, ChangeSource::Import) {
            let text = format!("Restore: {}", vault.error_string());
            self.warn(text);
            return false;
        }
        true
    }

    fn count_write(&mut self, index: usize, written: bool, target: &str) {
        if !written {
            self.result.failed.push(target.to_owned());
        } else if index < self.plan.to_change.len() {
            self.result.changed += 1;
        } else {
            self.result.recreated += 1;
        }
    }

    /// One write: a note read whole and written, or a large file inflated into its staging file
    /// a step at a time. `None` while a large one is not over.
    fn write_next(&mut self, vault: &mut Vault, budget_ms: u32, clock: &Clock) -> bool {
        let index = self.next_write;
        let write = self.writes[index].clone();
        if write.entry.size > STREAM_ABOVE_BYTES {
            // Alone: inflated into a staging file, never into memory.
            if self.staging.is_none() {
                let made = vault.new_staging_file(&write.target);
                let extraction = self.reader.begin_extract(&write.entry);
                match (made, extraction) {
                    (Some((path, writer)), Some(extraction)) => {
                        self.staging = Some(Staging {
                            path,
                            writer,
                            extraction,
                            write: index,
                        });
                    }
                    (made, _) => {
                        if let Some((path, writer)) = made {
                            drop(writer);
                            vault.fs().remove_file(&path);
                        }
                        let ok = self.write_staged(vault, &write, None);
                        self.count_write(index, ok, &write.target);
                        self.next_write += 1;
                        return false;
                    }
                }
            }
            let Some(staging) = self.staging.as_mut() else {
                return false;
            };
            debug_assert_eq!(staging.write, index);
            let remaining = budget_ms
                .saturating_sub(u32::try_from(clock.elapsed_ms()).unwrap_or(u32::MAX))
                .max(1);
            let step = staging.extraction.step(
                Some(&mut staging.writer as &mut dyn std::io::Write),
                remaining,
                Some(self.cancel.as_ref()),
            );
            if step == Step::More {
                return true;
            }
            if step == Step::Failed && self.cancel.load(Ordering::SeqCst) {
                // Cancelled: the staging file goes, the file stays as it was, and nothing is
                // counted as failed (the next turn of `step` ends the run).
                if let Some(cancelled) = self.staging.take() {
                    drop(cancelled.writer);
                    vault.fs().remove_file(&cancelled.path);
                }
                return false;
            }
            let mut done = step == Step::Done;
            if done {
                done = staging.writer.flush().is_ok() && staging.writer.sync().is_ok();
            }
            let Some(finished) = self.staging.take() else {
                return false;
            };
            drop(finished.writer);
            let ok = if done {
                self.write_staged(vault, &write, Some(&finished.path))
            } else {
                vault.fs().remove_file(&finished.path);
                self.write_staged(vault, &write, None)
            };
            self.count_write(index, ok, &write.target);
            self.next_write += 1;
            return false;
        }
        let ok = match self.reader.read(&write.entry) {
            Some(bytes) => self.write_one(vault, &write, &bytes),
            None => false,
        };
        self.count_write(index, ok, &write.target);
        self.next_write += 1;
        false
    }

    /// Work for about `budget_ms` on the vault's thread. `Some` when over: the result.
    pub fn step(&mut self, vault: &mut Vault, budget_ms: u32) -> Option<RestoreResult> {
        if self.finished {
            return Some(self.result.clone());
        }
        let clock = Clock::start();
        loop {
            if self.cancel.load(Ordering::SeqCst) {
                self.result.cancelled = true;
                return self.finish(vault);
            }
            match self.phase {
                ApplyPhase::Start => {
                    self.remove_blockers(vault);
                    self.phase = ApplyPhase::Writes;
                }
                ApplyPhase::Writes => {
                    if self.next_write >= self.writes.len() {
                        self.phase = ApplyPhase::Folders;
                        continue;
                    }
                    if !vault.is_storage_available() {
                        self.result.detail = "the notebook's storage is gone".to_owned();
                        return self.finish(vault);
                    }
                    // The file was checked before the user confirmed: it must still be that file.
                    if self.next_write == 0 && self.staging.is_none() && !self.archive_unchanged() {
                        return self.finish(vault);
                    }
                    let more = self.write_next(vault, budget_ms, &clock);
                    if more && clock.over(budget_ms) {
                        return None;
                    }
                }
                ApplyPhase::Folders => {
                    for folder in self.plan.folders_to_create.clone() {
                        if vault.create_folder(&folder) {
                            self.result.folders_created += 1;
                        } else {
                            self.result.failed.push(folder);
                        }
                    }
                    if !self.result.failed.is_empty() {
                        // What the backup holds is not all back: nothing else leaves the
                        // notebook.
                        self.result.trash_skipped = !self.plan.to_trash.is_empty();
                        return self.finish(vault);
                    }
                    self.phase = ApplyPhase::Trash;
                }
                ApplyPhase::Trash => {
                    if self.next_trash >= self.plan.to_trash.len() {
                        return self.finish(vault);
                    }
                    // Vault::remove(), not notebook::delete_path(): that one lists the whole
                    // trash for each file to name its entry, which nobody needs here.
                    let path = self.plan.to_trash[self.next_trash].clone();
                    self.next_trash += 1;
                    // Already there with its blocker; what the backup put in its place is not to
                    // be touched.
                    let gone = is_inside_any(&path, &self.plan.remove_first);
                    if !gone {
                        self.events.push(path.clone());
                    }
                    if gone || vault.remove(&path, ChangeSource::Import) {
                        self.result.trashed += 1;
                    } else {
                        self.result.failed.push(path);
                    }
                }
            }
            if clock.over(budget_ms) {
                return None;
            }
        }
    }

    /// The path of the backup being applied.
    pub fn archive_path(&self) -> &str {
        &self.archive
    }
}
