//! Publisher — publishing a built site ([`crate::site`]) to a target, its dry run and
//! unpublishing, asynchronously over the host's network (`publisher.h`, `publisher.cpp`):
//!
//! * **GitHub Pages**: one commit per publish on the target's branch (made without history when
//!   missing; an empty repository gets its first file through the contents API): text inline in
//!   the new tree, other files as blobs, removed files as deletions; the branch moved only as a
//!   fast-forward — when someone pushed meanwhile, the plan is made again on the new head (once).
//!   Pages turned on for a branch's root or docs/ when it is off; its address reported.
//! * **WebDAV**: the folder made when missing; PUT with `If-None-Match: *` (new) or `If-Match`: the
//!   ETag last published (changed) — a 412 is a conflict, never overwritten; DELETE with
//!   `If-Match`; folders emptied by the removals removed.
//! * **Nextcloud**: WebDAV into the user's folder, then its public link (OCS Share API): made when
//!   missing, its password and expiry date set as the target says.
//! * **Folder**: files written through a temporary file, compared by SHA-256.
//!
//! Every operation answers once (from the event loop: the host's `post`) with a
//! [`PublishReport`]; [`Publisher::cancel`] ends it with "cancelled". Single-threaded: the
//! thread that owns the objects, as the C++'s.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brulion_host::{Clock, Http};
use brulion_sync::Post;
use brulion_sync::http::{HostTransport, HttpTransport};

use crate::backend::{Backend, Job, JobKind, failed};
pub use crate::backend::{FileFailure, ProgressFn, PublishCredentials, PublishReport};
use crate::backend_folder::FolderBackend;
use crate::backend_github::GitHubBackend;
use crate::backend_webdav::WebDavBackend;
use crate::manifest::PublishManifest;
use crate::plan::PublishPlan;
use crate::site::SiteBuild;
use crate::target::{PublishTarget, TargetKind, check_target, identity, local_time};

/// Called once with the operation's result.
pub type ReportFn = Box<dyn FnOnce(PublishReport)>;
type ProgressListener = Rc<dyn Fn(&str, usize, usize)>;

struct Running {
    serial: u64,
    job: Rc<Job>,
    backend: Rc<dyn Backend>,
}

struct Inner {
    http: Option<Rc<dyn Http>>,
    transport: Option<Rc<dyn HttpTransport>>,
    post: Post,
    clock: Arc<dyn Clock>,
    browser: Cell<bool>,
    timeout_ms: Cell<u32>,
    running: RefCell<Option<Running>>,
    next_serial: Cell<u64>,
    listeners: RefCell<Vec<ProgressListener>>,
}

pub struct Publisher {
    inner: Rc<Inner>,
}

impl std::fmt::Debug for Publisher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Publisher")
            .field("busy", &self.busy())
            .finish_non_exhaustive()
    }
}

impl Publisher {
    /// A publisher over the host's `http` (GitHub's REST API and, through [`HostTransport`],
    /// WebDAV and Nextcloud's OCS API); `post` runs tasks from the host's event loop; `clock`
    /// gives the local time of the operations (manifests, statuses) and a monotonic one.
    /// `http` is `None` for a publisher of folders only.
    pub fn new(http: Option<Rc<dyn Http>>, post: Post, clock: Arc<dyn Clock>) -> Publisher {
        let transport = http
            .as_ref()
            .map(|http| Rc::new(HostTransport::new(Rc::clone(http))) as Rc<dyn HttpTransport>);
        Publisher::with_transport(http, transport, post, clock)
    }

    /// [`Publisher::new`] with WebDAV's and Nextcloud's HTTP seam of its own (the tests'
    /// in-memory servers answer there).
    pub fn with_transport(
        http: Option<Rc<dyn Http>>,
        transport: Option<Rc<dyn HttpTransport>>,
        post: Post,
        clock: Arc<dyn Clock>,
    ) -> Publisher {
        Publisher {
            inner: Rc::new(Inner {
                http,
                transport,
                post,
                clock,
                browser: Cell::new(false),
                timeout_ms: Cell::new(60_000),
                running: RefCell::new(None),
                next_serial: Cell::new(1),
                listeners: RefCell::new(Vec::new()),
            }),
        }
    }

    /// In a browser: no User-Agent of our own.
    pub fn set_browser(&self, browser: bool) {
        self.inner.browser.set(browser);
    }

    /// Time limit of one request (default 60 s).
    pub fn set_timeout_ms(&self, ms: u32) {
        self.inner.timeout_ms.set(ms);
    }

    /// The `progress` signal: a phase, files done and in all.
    pub fn on_progress(&self, listener: impl Fn(&str, usize, usize) + 'static) {
        self.inner.listeners.borrow_mut().push(Rc::new(listener));
    }

    pub fn busy(&self) -> bool {
        self.inner
            .running
            .borrow()
            .as_ref()
            .is_some_and(|r| !r.job.finished())
    }

    /// Stop what is running: its report says "cancelled".
    pub fn cancel(&self) {
        let running = self
            .inner
            .running
            .borrow()
            .as_ref()
            .filter(|r| !r.job.finished())
            .map(|r| (Rc::clone(&r.job), Rc::clone(&r.backend)));
        let Some((job, backend)) = running else {
            return;
        };
        backend.cancel();
        // The backend's late answer is dropped (the job is finished).
        job.done(failed(
            &job,
            "cancelled",
            "Cancelled",
            &PublishPlan::default(),
        ));
    }

    /// What `publish` would do: the target looked at (a target that cannot be reached: the plan
    /// from the manifest alone, `remote_error` set), nothing written.
    pub fn preview(
        &self,
        target: &PublishTarget,
        site: &SiteBuild,
        manifest: &PublishManifest,
        credentials: &PublishCredentials,
        done: ReportFn,
    ) {
        self.start(
            JobKind::Preview,
            target,
            site.clone(),
            manifest,
            credentials,
            false,
            done,
        );
    }

    /// Publish `site`: conflicts stop it before anything is written unless `force`.
    pub fn publish(
        &self,
        target: &PublishTarget,
        site: &SiteBuild,
        manifest: &PublishManifest,
        credentials: &PublishCredentials,
        force: bool,
        done: ReportFn,
    ) {
        self.start(
            JobKind::Publish,
            target,
            site.clone(),
            manifest,
            credentials,
            force,
            done,
        );
    }

    /// Remove what `manifest` published (files changed there since stay unless `force`); a
    /// Nextcloud link goes too.
    pub fn unpublish(
        &self,
        target: &PublishTarget,
        manifest: &PublishManifest,
        credentials: &PublishCredentials,
        force: bool,
        done: ReportFn,
    ) {
        self.start(
            JobKind::Unpublish,
            target,
            SiteBuild::default(),
            manifest,
            credentials,
            force,
            done,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn start(
        &self,
        kind: JobKind,
        target: &PublishTarget,
        site: SiteBuild,
        manifest: &PublishManifest,
        credentials: &PublishCredentials,
        force: bool,
        done: ReportFn,
    ) {
        let inner = &self.inner;
        if self.busy() {
            self.cancel();
        }
        let now = local_time(inner.clock.now_local());
        let mut warning_codes: Vec<String> = Vec::new();
        // A manifest of another place does not describe this one: everything is new here, and what
        // was published there stays there.
        let mut manifest = manifest.clone();
        if manifest.identity != identity(target) {
            if !manifest.is_empty() {
                warning_codes.push("moved".to_owned());
            }
            manifest = PublishManifest {
                identity: identity(target),
                ..PublishManifest::default()
            };
        }
        let serial = inner.next_serial.get();
        inner.next_serial.set(serial + 1);
        let weak: Weak<Inner> = Rc::downgrade(inner);
        let progress: ProgressFn = {
            let weak = weak.clone();
            Rc::new(move |phase: &str, count: usize, total: usize| {
                if let Some(inner) = weak.upgrade() {
                    let listeners: Vec<_> = inner.listeners.borrow().clone();
                    for listener in listeners {
                        listener(phase, count, total);
                    }
                }
            })
        };
        let finish: Box<dyn FnOnce(PublishReport)> = Box::new(move |mut report| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            for code in &warning_codes {
                report.warning_codes.insert(0, code.clone());
                report.warning_details.insert(0, String::new());
            }
            let weak = Rc::downgrade(&inner);
            // From the event loop, never inside a backend's call.
            let post = Rc::clone(&inner.post);
            post(Box::new(move || {
                if let Some(inner) = weak.upgrade() {
                    let mine = inner
                        .running
                        .borrow()
                        .as_ref()
                        .is_some_and(|r| r.serial == serial);
                    if mine {
                        let finished = inner.running.borrow_mut().take();
                        drop(finished);
                    }
                    done(report);
                }
            }));
        });
        let job = Rc::new(Job::new(
            kind,
            target.clone(),
            site,
            manifest,
            credentials.clone(),
            force,
            now,
            progress,
            finish,
        ));
        let backend: Rc<dyn Backend> = match target.kind {
            TargetKind::GitHubPages => Rc::new(GitHubBackend::new(
                inner.http.clone(),
                Rc::clone(&inner.post),
                inner.browser.get(),
                inner.timeout_ms.get(),
            )),
            TargetKind::WebDav | TargetKind::Nextcloud => Rc::new(WebDavBackend::new(
                inner.transport.clone(),
                Rc::clone(&inner.post),
                Arc::clone(&inner.clock),
                inner.timeout_ms.get(),
            )),
            TargetKind::Folder => Rc::new(FolderBackend::new(Rc::clone(&inner.post))),
        };
        *inner.running.borrow_mut() = Some(Running {
            serial,
            job: Rc::clone(&job),
            backend: Rc::clone(&backend),
        });
        let problem = check_target(&job.target);
        if !problem.is_empty() {
            job.done(failed(&job, &problem, "", &PublishPlan::default()));
            return;
        }
        backend.run(job);
    }
}

impl Drop for Publisher {
    fn drop(&mut self) {
        let backend = self
            .inner
            .running
            .borrow()
            .as_ref()
            .map(|r| Rc::clone(&r.backend));
        if let Some(backend) = backend {
            backend.cancel();
        }
    }
}
