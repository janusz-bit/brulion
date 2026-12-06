//! Helpers of the backup tests: temporary folders, files on disk, a real-disk notebook, running
//! the module's jobs to their end on a thread of their own or in slices, and archives written
//! with the crate's own writer as given (names Brulion itself never writes).
#![allow(dead_code)]

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use brulion_backup::{
    BackupWriter, RestoreApplier, RestoreCheck, RestoreCheckOptions, RestoreChecker, RestorePlan,
    RestoreResult, Sources, Task, WriteError, WriteOptions, WriteResult, ZipOptions, ZipWriter,
    backup_manifest, run_to_end,
};
use brulion_backup::{NotebookFile, notebook_files, notebook_folders};
use brulion_vault::{StdFs, SystemClock, Vault};

/// A fresh folder (removed when dropped).
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> TempDir {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "brulion-backup-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        TempDir(dir)
    }

    pub fn path(&self) -> String {
        self.0.to_string_lossy().replace('\\', "/")
    }

    /// `path()/name`.
    pub fn file(&self, name: &str) -> String {
        format!("{}/{name}", self.path())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn write_file(path: &str, bytes: &[u8]) {
    if let Some(parent) = Path::new(path).parent() {
        std::fs::create_dir_all(parent).expect("a folder");
    }
    std::fs::write(path, bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
}

pub fn read_file(path: &str) -> Vec<u8> {
    std::fs::read(path).unwrap_or_default()
}

/// The names (files, hidden ones too) in `folder`, sorted.
pub fn names_in(folder: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(folder)
        .map(|read| {
            read.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// A notebook over the real disk at `root` (its device state in `state`, "" for none), opened.
pub fn open_vault(root: &str, state: &str) -> Vault {
    std::fs::create_dir_all(root).expect("the notebook's folder");
    let mut vault = Vault::new(root, state, Arc::new(StdFs::new()), Arc::new(SystemClock));
    vault.open().expect("the vault opens");
    vault
}

/// `&[(name, bytes), …]` as the slice of pairs `raw_zip` takes (each side a byte slice).
#[macro_export]
macro_rules! zip_entries {
    ($(($name:expr, $data:expr)),* $(,)?) => {
        &[$(($name as &[u8], $data as &[u8])),*]
    };
}

/// An archive of (name, bytes) written as given; a name ending in "/" is a directory.
pub fn raw_zip(entries: &[(&[u8], &[u8])], level: i32) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()), ZipOptions::default());
    for (name, data) in entries {
        if name.ends_with(b"/") {
            assert!(zip.add_folder(name, 0));
        } else {
            assert!(zip.begin_file(name, 0, data.len() as i64, level));
            assert!(zip.write(data));
            assert!(zip.end_file());
        }
    }
    assert!(zip.finish(&[]));
    zip.into_inner().into_inner()
}

/// `zip` as Brulion's own writer finishes an archive: with a manifest in its comment.
pub fn with_manifest(mut zip: Vec<u8>, notebook_id: &str, complete: bool) -> Vec<u8> {
    let manifest = backup_manifest(notebook_id, complete, 1);
    let n = zip.len();
    zip[n - 2] = (manifest.len() & 0xff) as u8;
    zip[n - 1] = ((manifest.len() >> 8) & 0xff) as u8;
    zip.extend_from_slice(&manifest);
    zip
}

/// Runs `task` to its end: on a thread of its own (`threads`: a worker pool), or in slices of
/// 8 ms on this one (no threads).
pub fn run_task<T: Task + 'static>(mut task: T, threads: bool) -> T {
    if threads {
        std::thread::spawn(move || {
            run_to_end(&mut task);
            task
        })
        .join()
        .expect("the task's thread")
    } else {
        while !task.step(8) {}
        task
    }
}

pub fn run_writer(threads: bool, sources: Sources, options: WriteOptions) -> WriteResult {
    let writer = BackupWriter::new(sources, options);
    run_task(writer, threads).into_result()
}

pub fn run_checker(
    threads: bool,
    archive: &str,
    current: Vec<NotebookFile>,
    folders: Vec<String>,
    options: RestoreCheckOptions,
) -> RestoreCheck {
    let checker = RestoreChecker::new(archive, current, folders, options);
    run_task(checker, threads).into_result()
}

/// Checks `archive` against what `vault` holds now.
pub fn check_against(
    vault: &mut Vault,
    archive: &str,
    options: RestoreCheckOptions,
) -> RestoreCheck {
    let current = notebook_files(vault);
    let folders = notebook_folders(vault);
    run_checker(false, archive, current, folders, options)
}

/// Applies `plan` to `vault` to its end, in slices.
pub fn apply_to(vault: &mut Vault, plan: &RestorePlan, archive: &str) -> RestoreResult {
    let mut applier = RestoreApplier::new(plan.clone(), archive);
    loop {
        if let Some(result) = applier.step(vault, 8) {
            return result;
        }
    }
}

/// A timed-out result (the writer never finishes).
pub fn failed_write(detail: &str) -> WriteResult {
    WriteResult {
        error: WriteError::WriteFailed,
        detail: detail.to_owned(),
        ..WriteResult::default()
    }
}
