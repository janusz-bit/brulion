//! The plan of a publish — the dry run: every file of the site and of the last publish with what
//! happens to it (upload, update, unchanged, delete) or why it cannot (a conflict: changed at the
//! target since the last publish, or there without having been published from here). Pure
//! (`plan.h`, `plan.cpp`).

use std::collections::{BTreeMap, BTreeSet};

use brulion_util::strings::utf16_cmp;

use crate::manifest::{ManifestFile, PublishManifest};
use crate::site::{SiteBuild, SiteFile};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileAction {
    /// New at the target.
    Upload,
    /// Changed since the last publish.
    Update,
    /// The target has this very version.
    Unchanged,
    /// Published before, not in the site any more.
    Delete,
    /// Changed at the target (or there, not published from here): left alone.
    Conflict,
}

/// "upload" | "update" | "unchanged" | "delete" | "conflict".
pub fn action_name(action: FileAction) -> &'static str {
    match action {
        FileAction::Upload => "upload",
        FileAction::Update => "update",
        FileAction::Unchanged => "unchanged",
        FileAction::Delete => "delete",
        FileAction::Conflict => "conflict",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub path: String,
    pub action: FileAction,
    pub size: i64,
    /// A conflict of a file that would be deleted (else of one that would be written).
    pub deletion: bool,
    /// The version the target has ("" none): what an upload or a delete expects to find.
    pub remote: String,
}

/// A file at the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteFile {
    /// Its version: GitHub — the blob id, WebDAV — the ETag, a folder — the SHA-256.
    pub version: String,
    pub size: i64,
}

impl Default for RemoteFile {
    fn default() -> Self {
        RemoteFile {
            version: String::new(),
            size: -1,
        }
    }
}

pub type RemoteState = BTreeMap<String, RemoteFile>;

/// How a target's versions compare with a site file's content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionKind {
    /// `RemoteFile::version` is Git's blob id (`SiteFile::git_sha`).
    GitSha,
    /// … the SHA-256 (`SiteFile::sha256`).
    Sha256,
    /// An ETag: equal only to what an upload of ours left (`ManifestFile::remote`).
    Opaque,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PublishPlan {
    /// Sorted by path.
    pub files: Vec<PlannedFile>,
    /// The target's files were looked at (else the plan comes from the manifest alone: offline).
    pub remote_checked: bool,
}

impl PublishPlan {
    pub fn count(&self, action: FileAction) -> usize {
        self.files.iter().filter(|f| f.action == action).count()
    }

    pub fn bytes(&self, action: FileAction) -> i64 {
        self.files
            .iter()
            .filter(|f| f.action == action)
            .map(|f| f.size)
            .sum()
    }

    /// Anything to upload or delete.
    pub fn has_changes(&self) -> bool {
        self.files.iter().any(|f| {
            matches!(
                f.action,
                FileAction::Upload | FileAction::Update | FileAction::Delete
            )
        })
    }

    pub fn conflicts(&self) -> Vec<PlannedFile> {
        self.files
            .iter()
            .filter(|f| f.action == FileAction::Conflict)
            .cloned()
            .collect()
    }
}

/// The site file's version in the target's terms (GitSha / Sha256; "" for Opaque).
fn content_version(f: &SiteFile, kind: VersionKind) -> &str {
    match kind {
        VersionKind::GitSha => &f.git_sha,
        VersionKind::Sha256 => &f.sha256,
        VersionKind::Opaque => "",
    }
}

/// A manifest entry's version as the target spells it (Opaque: the recorded ETag).
fn recorded_version(f: &ManifestFile, kind: VersionKind) -> &str {
    if !f.remote.is_empty() {
        return &f.remote;
    }
    if kind == VersionKind::Sha256 {
        &f.sha256
    } else {
        ""
    }
}

/// The plan of publishing `site` where `manifest` says the last publish went, the target holding
/// `remote` (`None`: unknown — from the manifest alone). `force`: conflicts are written or
/// deleted anyway (the user chose "Replace them").
///
/// * site file, at the target: the same content (by kind) → unchanged; the version the manifest
///   recorded → unchanged or update by the SHA-256; else conflict
/// * site file, not there: upload
/// * in the manifest only: delete when the target still has the recorded version (or the same
///   content), conflict when it changed, nothing when it is gone
pub fn plan_publish(
    site: &SiteBuild,
    manifest: &PublishManifest,
    remote: Option<&RemoteState>,
    kind: VersionKind,
    force: bool,
) -> PublishPlan {
    let mut plan = PublishPlan {
        remote_checked: remote.is_some(),
        ..PublishPlan::default()
    };
    let mut in_site: BTreeSet<&str> = BTreeSet::new();
    for f in &site.files {
        in_site.insert(&f.path);
        let mut p = PlannedFile {
            path: f.path.clone(),
            action: FileAction::Upload,
            size: f.data.len() as i64,
            deletion: false,
            remote: String::new(),
        };
        let recorded = manifest.files.get(&f.path);
        let Some(remote) = remote else {
            // Offline: what the last publish recorded.
            p.action = match recorded {
                None => FileAction::Upload,
                Some(r) if r.sha256 == f.sha256 => FileAction::Unchanged,
                Some(_) => FileAction::Update,
            };
            plan.files.push(p);
            continue;
        };
        match remote.get(&f.path) {
            None => p.action = FileAction::Upload,
            Some(there) => {
                p.remote = there.version.clone();
                let mine = content_version(f, kind);
                p.action = if !mine.is_empty() && mine == there.version {
                    FileAction::Unchanged
                } else if let Some(r) = recorded
                    && !there.version.is_empty()
                    && recorded_version(r, kind) == there.version
                {
                    if r.sha256 == f.sha256 {
                        FileAction::Unchanged
                    } else {
                        FileAction::Update
                    }
                } else if force {
                    FileAction::Update
                } else {
                    FileAction::Conflict
                };
            }
        }
        plan.files.push(p);
    }
    for (path, recorded) in &manifest.files {
        if in_site.contains(path.as_str()) {
            continue;
        }
        let mut p = PlannedFile {
            path: path.clone(),
            action: FileAction::Delete,
            size: recorded.size,
            deletion: true,
            remote: String::new(),
        };
        if let Some(remote) = remote {
            let Some(there) = remote.get(path) else {
                continue; // gone already
            };
            p.remote = there.version.clone();
            let same = (!there.version.is_empty()
                && recorded_version(recorded, kind) == there.version)
                || (kind == VersionKind::Sha256 && there.version == recorded.sha256);
            if !same && !force {
                p.action = FileAction::Conflict;
            }
        }
        plan.files.push(p);
    }
    plan.files.sort_by(|a, b| utf16_cmp(&a.path, &b.path));
    plan
}

/// The plan of removing what the manifest published (every file a delete, or a conflict when it
/// changed at the target since).
pub fn plan_unpublish(
    manifest: &PublishManifest,
    remote: Option<&RemoteState>,
    kind: VersionKind,
    force: bool,
) -> PublishPlan {
    plan_publish(&SiteBuild::default(), manifest, remote, kind, force)
}
