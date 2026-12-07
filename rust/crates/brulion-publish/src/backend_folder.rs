//! A folder on this device: its files compared by SHA-256, written through a temporary file,
//! removed ones deleted (and the folders they emptied). Hidden files and folders there (`.git/`, a
//! server's own files) are never looked at (`backend_folder.cpp`).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::rc::{Rc, Weak};

use brulion_crypto::{Hash, digest};
use brulion_qt::clean_path;
use brulion_sync::Post;

use crate::backend::{
    Backend, FileFailure, Job, count_done, failed, manifest_after, report_for,
};
use crate::plan::{FileAction, PublishPlan, RemoteFile, RemoteState, VersionKind};
use crate::store::write_atomic;
use crate::target::site_address_of;

fn sha256_of(file: &Path) -> String {
    match fs::read(file) {
        Ok(bytes) => hex(&digest(Hash::Sha256, &bytes)),
        Err(_) => String::new(),
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(char::from_digit(u32::from(b >> 4), 16).unwrap_or('0'));
        out.push(char::from_digit(u32::from(b & 15), 16).unwrap_or('0'));
    }
    out
}

/// Is `path` safe to write below the folder (no "..", no absolute path, no hidden segment)?
fn is_safe_relative(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains(':') {
        return false;
    }
    path.split('/').all(|s| {
        !(s.is_empty() || s == "." || s == ".." || (s.starts_with('.') && s != ".nojekyll"))
    })
}

/// The files below `dir` (`QDirIterator` with `QDir::Files | QDir::NoDotAndDotDot` and
/// subdirectories: no hidden entries, no symbolic links to folders), by their path from `root`.
fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, std::path::PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let is_dir = if kind.is_symlink() {
            // (A link to a file is a file; a link to a folder is not followed.)
            if fs::metadata(&path).is_ok_and(|m| m.is_file()) {
                false
            } else {
                continue;
            }
        } else {
            kind.is_dir()
        };
        if is_dir {
            walk(root, &path, out);
        } else if let Ok(relative) = path.strip_prefix(root) {
            let text = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            out.push((text, path));
        }
    }
}

pub struct FolderBackend {
    post: Post,
}

impl FolderBackend {
    pub fn new(post: Post) -> Self {
        FolderBackend { post }
    }
}

impl Backend for FolderBackend {
    fn run(self: Rc<Self>, job: Rc<Job>) {
        let weak: Weak<FolderBackend> = Rc::downgrade(&self);
        let post = Rc::clone(&self.post);
        post(Box::new(move || {
            if weak.upgrade().is_some() {
                work(&job);
            }
        }));
    }
}

fn work(job: &Job) {
    let root = clean_path(job.target.path.trim());
    let root_path = Path::new(&root);
    let mut remote = RemoteState::new();
    if root_path.exists() {
        if !root_path.is_dir() {
            job.done(failed(
                job,
                "io",
                &format!("Not a folder: {root}"),
                &PublishPlan::default(),
            ));
            return;
        }
        job.progress("checking", 0, 0);
        let mut files = Vec::new();
        walk(root_path, root_path, &mut files);
        for (relative, file) in files {
            // Only the files a publish could have made (hidden ones are the folder's own).
            if !is_safe_relative(&relative) {
                continue;
            }
            let size = fs::metadata(&file).map_or(0, |m| m.len() as i64);
            remote.insert(
                relative,
                RemoteFile {
                    version: sha256_of(&file),
                    size,
                },
            );
        }
    } else if !job.preview() && !job.unpublish() && fs::create_dir_all(root_path).is_err() {
        job.done(failed(
            job,
            "io",
            &format!("Cannot create {root}"),
            &PublishPlan::default(),
        ));
        return;
    }
    let plan = job.plan(Some(&remote), VersionKind::Sha256);
    if job.preview() {
        let mut r = report_for(job, &plan);
        r.url = site_address_of(&job.target);
        job.done(r);
        return;
    }
    // Unpublishing removes the rest and keeps what changed there (listed as conflicts).
    if !plan.conflicts().is_empty() && !job.force && !job.unpublish() {
        job.done(failed(job, "conflicts", "", &plan));
        return;
    }
    let mut report = report_for(job, &plan);
    let mut written: HashMap<String, String> = HashMap::new();
    let mut deleted: HashSet<String> = HashSet::new();
    let total = plan.count(FileAction::Upload)
        + plan.count(FileAction::Update)
        + plan.count(FileAction::Delete);
    let mut done = 0;
    let mut emptied: HashSet<String> = HashSet::new();
    for p in &plan.files {
        let file = format!("{root}/{}", p.path);
        if !is_safe_relative(&p.path) {
            continue;
        }
        if matches!(p.action, FileAction::Upload | FileAction::Update) {
            let Some(f) = job.site.file(&p.path) else {
                continue;
            };
            done += 1;
            job.progress("uploading", done, total);
            if let Some(dir) = Path::new(&file).parent() {
                let _ = fs::create_dir_all(dir);
            }
            if let Err(e) = write_atomic(&file, &f.data, false) {
                report.failures.push(FileFailure {
                    path: p.path.clone(),
                    code: "io".to_owned(),
                    message: e.to_string(),
                });
                continue;
            }
            written.insert(p.path.clone(), f.sha256.clone());
        } else if p.action == FileAction::Delete {
            done += 1;
            job.progress("deleting", done, total);
            if Path::new(&file).exists() && fs::remove_file(&file).is_err() {
                report.failures.push(FileFailure {
                    path: p.path.clone(),
                    code: "io".to_owned(),
                    message: "Cannot remove the file".to_owned(),
                });
                continue;
            }
            deleted.insert(p.path.clone());
            let mut dir = p.path.as_str();
            while let Some((parent, _)) = dir.rsplit_once('/') {
                emptied.insert(parent.to_owned());
                dir = parent;
            }
        }
    }
    // The folders the removals emptied, deepest first (a folder with anything left stays).
    let mut dirs: Vec<String> = emptied.into_iter().collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
    for dir in &dirs {
        let _ = fs::remove_dir(format!("{root}/{dir}"));
    }
    count_done(&mut report, &plan, &written, &deleted);
    report.manifest = manifest_after(job, &plan, &written, &deleted, VersionKind::Sha256);
    report.manifest.published_at = Some(job.now);
    report.manifest.url = if job.unpublish() {
        String::new()
    } else {
        site_address_of(&job.target)
    };
    report.manifest_changed = true;
    report.url = report.manifest.url.clone();
    report.ok = report.failures.is_empty();
    if !report.ok {
        report.error_code = "files-failed".to_owned();
    }
    job.done(report);
}
