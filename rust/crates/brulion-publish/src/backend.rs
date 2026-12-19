//! What the publishers of each kind of target share (`backends_p.h`, `publisher.cpp`'s `detail`
//! namespace): one operation ([`Job`]), the backend that carries it out ([`Backend`]), the report
//! and the manifest after it. Internal to the crate's publishers.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::rc::Rc;

use brulion_log::redact;
use brulion_qt::IsoDateTime;

use crate::manifest::{ManifestFile, PublishManifest};
use crate::plan::{
    FileAction, PlannedFile, PublishPlan, RemoteState, VersionKind, plan_publish, plan_unpublish,
};
use crate::site::SiteBuild;
use crate::target::{PublishTarget, identity};

/// The secrets of a target ([`crate::store`] keeps them).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PublishCredentials {
    /// GitHub: a personal access token.
    pub token: String,
    /// WebDAV, Nextcloud: the (app) password.
    pub password: String,
    /// Nextcloud: the public link's password.
    pub share_password: String,
}

impl PublishCredentials {
    pub fn new(
        token: impl Into<String>,
        password: impl Into<String>,
        share_password: impl Into<String>,
    ) -> Self {
        PublishCredentials {
            token: token.into(),
            password: password.into(),
            share_password: share_password.into(),
        }
    }
}

// (A secret is never printed.)
impl fmt::Debug for PublishCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublishCredentials")
            .field("token", &if self.token.is_empty() { "" } else { "…" })
            .field("password", &if self.password.is_empty() { "" } else { "…" })
            .field(
                "share_password",
                &if self.share_password.is_empty() {
                    ""
                } else {
                    "…"
                },
            )
            .finish()
    }
}

/// A file that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFailure {
    pub path: String,
    /// [`crate::messages::error_text`].
    pub code: String,
    /// Technical (redacted).
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PublishReport {
    /// "preview" | "publish" | "unpublish".
    pub operation: String,
    pub ok: bool,
    pub plan: PublishPlan,
    /// New files.
    pub uploaded: usize,
    pub updated: usize,
    pub deleted: usize,
    pub unchanged: usize,
    pub conflicts: Vec<PlannedFile>,
    pub failures: Vec<FileFailure>,
    /// Where the site is (GitHub Pages' address, the Nextcloud link, the target's site address).
    pub url: String,
    /// GitHub.
    pub commit: String,
    /// GitHub.
    pub commit_url: String,
    /// The failure that stopped it: a code ([`crate::messages::error_text`]; "conflicts" when the
    /// plan has conflicts and force was off) and the technical message.
    pub error_code: String,
    pub error: String,
    /// A dry run could not reach the target: the plan comes from the manifest alone.
    pub remote_error_code: String,
    pub remote_error: String,
    /// Things to tell the user that did not stop it ("pages-not-enabled", "pages-elsewhere",
    /// "share-failed", …: codes for [`crate::messages::warning_text`], with the details).
    pub warning_codes: Vec<String>,
    pub warning_details: Vec<String>,
    /// The manifest after the operation (a preview: the old one).
    pub manifest: PublishManifest,
    pub manifest_changed: bool,
}

/// Progress: a phase ("checking" | "uploading" | "deleting" | "committing" | "sharing" |
/// "pages"), done and total files (0 / 0 unknown).
pub type ProgressFn = Rc<dyn Fn(&str, usize, usize)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Preview,
    Publish,
    Unpublish,
}

type Finish = Box<dyn FnOnce(PublishReport)>;

/// One operation of a Publisher.
pub struct Job {
    pub kind: JobKind,
    pub target: PublishTarget,
    pub site: SiteBuild,
    /// The manifest of this very place (another place's: empty, its identity set).
    pub manifest: PublishManifest,
    pub credentials: PublishCredentials,
    pub force: bool,
    pub now: IsoDateTime,
    pub progress: ProgressFn,
    finish: RefCell<Option<Finish>>,
    finished: Cell<bool>,
}

impl fmt::Debug for Job {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Job")
            .field("kind", &self.kind)
            .field("target", &self.target.id)
            .finish_non_exhaustive()
    }
}

impl Job {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        kind: JobKind,
        target: PublishTarget,
        site: SiteBuild,
        manifest: PublishManifest,
        credentials: PublishCredentials,
        force: bool,
        now: IsoDateTime,
        progress: ProgressFn,
        finish: Finish,
    ) -> Job {
        Job {
            kind,
            target,
            site,
            manifest,
            credentials,
            force,
            now,
            progress,
            finish: RefCell::new(Some(finish)),
            finished: Cell::new(false),
        }
    }

    pub fn preview(&self) -> bool {
        self.kind == JobKind::Preview
    }

    pub fn unpublish(&self) -> bool {
        self.kind == JobKind::Unpublish
    }

    pub fn finished(&self) -> bool {
        self.finished.get()
    }

    /// The plan for `remote` (publish or unpublish by the kind).
    pub fn plan(&self, remote: Option<&RemoteState>, versions: VersionKind) -> PublishPlan {
        if self.unpublish() {
            plan_unpublish(&self.manifest, remote, versions, self.force)
        } else {
            plan_publish(&self.site, &self.manifest, remote, versions, self.force)
        }
    }

    /// Report once: the job's end (a second report is dropped).
    pub fn done(&self, report: PublishReport) {
        if self.finished.replace(true) {
            return;
        }
        let finish = self.finish.borrow_mut().take();
        if let Some(finish) = finish {
            finish(report);
        }
    }

    pub fn progress(&self, phase: &str, done: usize, total: usize) {
        (self.progress)(phase, done, total);
    }
}

/// Carries a [`Job`] out.
pub trait Backend {
    /// Carry `job` out; `job.done` is called once, from the event loop.
    fn run(self: Rc<Self>, job: Rc<Job>);
    /// Stop the requests in flight (their answers are dropped).
    fn cancel(&self) {}
}

/// A report for `job` with `plan` (counts of a dry run: what would happen).
pub fn report_for(job: &Job, plan: &PublishPlan) -> PublishReport {
    let mut r = PublishReport {
        operation: match job.kind {
            JobKind::Preview => "preview",
            JobKind::Unpublish => "unpublish",
            JobKind::Publish => "publish",
        }
        .to_owned(),
        plan: plan.clone(),
        manifest: job.manifest.clone(),
        conflicts: plan.conflicts(),
        unchanged: plan.count(FileAction::Unchanged),
        ..PublishReport::default()
    };
    if job.preview() {
        r.uploaded = plan.count(FileAction::Upload);
        r.updated = plan.count(FileAction::Update);
        r.deleted = plan.count(FileAction::Delete);
        r.ok = true;
    }
    r
}

/// A failure report: `code` with the technical `message`.
pub fn failed(job: &Job, code: &str, message: &str, plan: &PublishPlan) -> PublishReport {
    let mut r = report_for(job, plan);
    r.ok = false;
    r.uploaded = 0;
    r.updated = 0;
    r.deleted = 0;
    r.error_code = code.to_owned();
    r.error = redact(message);
    r
}

/// What the target holds after an operation: the manifest of `job` with every unchanged site file
/// (its version as seen), the written ones (`written`: path → the version the target now has),
/// the deleted ones gone; files that failed or conflicted keep their old entry.
pub fn manifest_after(
    job: &Job,
    plan: &PublishPlan,
    written: &BTreeMap<String, String>,
    deleted: &BTreeSet<String>,
    versions: VersionKind,
) -> PublishManifest {
    let mut m = job.manifest.clone();
    m.identity = identity(&job.target);
    for p in &plan.files {
        let file = job.site.file(&p.path);
        match p.action {
            FileAction::Unchanged => {
                if let Some(f) = file {
                    let remote = if p.remote.is_empty() && versions != VersionKind::Opaque {
                        if versions == VersionKind::GitSha {
                            f.git_sha.clone()
                        } else {
                            f.sha256.clone()
                        }
                    } else {
                        p.remote.clone()
                    };
                    m.files.insert(
                        p.path.clone(),
                        ManifestFile {
                            sha256: f.sha256.clone(),
                            size: f.data.len() as i64,
                            remote,
                        },
                    );
                }
            }
            FileAction::Upload | FileAction::Update => {
                if let (Some(f), Some(version)) = (file, written.get(&p.path)) {
                    m.files.insert(
                        p.path.clone(),
                        ManifestFile {
                            sha256: f.sha256.clone(),
                            size: f.data.len() as i64,
                            remote: version.clone(),
                        },
                    );
                }
            }
            FileAction::Delete => {
                if deleted.contains(&p.path) {
                    m.files.remove(&p.path);
                }
            }
            FileAction::Conflict => {}
        }
    }
    let planned: BTreeSet<&str> = plan.files.iter().map(|p| p.path.as_str()).collect();
    if job.unpublish() {
        m.files.retain(|path, _| planned.contains(path.as_str()));
    } else {
        // A file the manifest had that is gone from the site and from the target: forgotten.
        m.files
            .retain(|path, _| planned.contains(path.as_str()) || job.site.file(path).is_some());
    }
    m
}

/// Fill the report's counts from what was done.
pub fn count_done(
    report: &mut PublishReport,
    plan: &PublishPlan,
    written: &BTreeMap<String, String>,
    deleted: &BTreeSet<String>,
) {
    report.uploaded = 0;
    report.updated = 0;
    report.deleted = 0;
    for p in &plan.files {
        if p.action == FileAction::Upload && written.contains_key(&p.path) {
            report.uploaded += 1;
        } else if p.action == FileAction::Update && written.contains_key(&p.path) {
            report.updated += 1;
        } else if p.action == FileAction::Delete && deleted.contains(&p.path) {
            report.deleted += 1;
        }
    }
}
