//! A WebDAV folder (and Nextcloud's: the user's folder plus its public link). The folder's listing
//! is the target's state: a file whose ETag is the one the last publish left is ours, anything
//! else is a conflict — PUT and DELETE carry `If-Match` (`If-None-Match: *` for new files), so a
//! file changed meanwhile is never overwritten (`backend_webdav.cpp`).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brulion_crypto::sha256_hex;
use brulion_host::Clock;
use brulion_sync::Post;
use brulion_sync::errors::{WebDavError, WebDavErrorCode};
use brulion_sync::http::HttpTransport;
use brulion_sync::normalize_etag;
use brulion_sync::remote::{ListOptions, ListResult, PutOptions, PutResult, Remote, RemoveOptions};
use brulion_sync::webdavclient::WebDavClient;
use jiff::civil::Date;

use crate::backend::{Backend, FileFailure, Job, count_done, failed, manifest_after, report_for};
use crate::ocs::{OcsError, OcsShareClient, Share, share_path};
use crate::plan::{FileAction, PlannedFile, PublishPlan, RemoteFile, RemoteState, VersionKind};
use crate::target::{TargetKind, dav_url, site_address};

/// Uploads and deletions at the same time.
const PARALLEL: usize = 3;

fn error_code(error: &WebDavError) -> &'static str {
    match error.code {
        WebDavErrorCode::Auth => "auth",
        WebDavErrorCode::Forbidden => "forbidden",
        WebDavErrorCode::NotFound => "not-found",
        WebDavErrorCode::Network => "network",
        WebDavErrorCode::Timeout => "timeout",
        WebDavErrorCode::Precondition => "conflicts",
        WebDavErrorCode::InsufficientStorage => "no-space",
        WebDavErrorCode::TooLarge => "too-large",
        WebDavErrorCode::Server => "server",
        WebDavErrorCode::Cancelled => "cancelled",
        _ => "refused",
    }
}

fn password_hash(password: &str) -> String {
    if password.is_empty() {
        String::new()
    } else {
        sha256_hex(password.as_bytes())
    }
}

#[derive(Default)]
struct State {
    job: Option<Rc<Job>>,
    nextcloud: bool,
    cancelled: bool,
    remote: RemoteState,
    dirs: BTreeSet<String>,
    plan: PublishPlan,
    writes: Vec<PlannedFile>,
    deletes: Vec<PlannedFile>,
    next_write: usize,
    next_delete: usize,
    in_flight: usize,
    done: usize,
    total: usize,
    fatal: bool,
    fatal_code: String,
    fatal_message: String,
    written: BTreeMap<String, String>,
    deleted: BTreeSet<String>,
    late_conflicts: Vec<PlannedFile>,
    failures: Vec<FileFailure>,
    prune_queue: VecDeque<String>,
    pruned: bool,
    refreshing_etags: bool,
    share: Option<Share>,
    share_removed: bool,
    share_password_hash: String,
    share_expires: Option<Date>,
    share_error: Option<OcsError>,
    warnings: Vec<(String, String)>,
}

pub struct WebDavBackend {
    transport: Option<Rc<dyn HttpTransport>>,
    post: Post,
    clock: Arc<dyn Clock>,
    timeout_ms: u32,
    client: RefCell<Option<Rc<WebDavClient>>>,
    ocs: RefCell<Option<Rc<OcsShareClient>>>,
    st: RefCell<State>,
}

impl WebDavBackend {
    pub fn new(
        transport: Option<Rc<dyn HttpTransport>>,
        post: Post,
        clock: Arc<dyn Clock>,
        timeout_ms: u32,
    ) -> Self {
        WebDavBackend {
            transport,
            post,
            clock,
            timeout_ms,
            client: RefCell::new(None),
            ocs: RefCell::new(None),
            st: RefCell::new(State::default()),
        }
    }

    fn job(&self) -> Rc<Job> {
        self.st.borrow().job.clone().expect("a job (set in run)")
    }

    fn client(&self) -> Option<Rc<WebDavClient>> {
        self.client.borrow().clone()
    }

    fn ocs(&self) -> Option<Rc<OcsShareClient>> {
        self.ocs.borrow().clone()
    }

    fn fail(&self, code: &str, message: &str) {
        let job = self.job();
        let st = self.st.borrow();
        let mut r = failed(&job, code, message, &st.plan);
        // Stopped part way (the sign-in refused, the connection lost): what did go up or away is
        // recorded, else the next publish takes our own files for someone else's (conflicts).
        if !st.written.is_empty() || !st.deleted.is_empty() {
            r.failures = st.failures.clone();
            r.conflicts.extend(st.late_conflicts.iter().cloned());
            count_done(&mut r, &st.plan, &st.written, &st.deleted);
            r.manifest = manifest_after(
                &job,
                &st.plan,
                &st.written,
                &st.deleted,
                VersionKind::Opaque,
            );
            r.manifest.published_at = Some(job.now);
            r.manifest_changed = true;
        }
        drop(st);
        job.done(r);
    }

    /// A callback with one value, for as long as the backend lives.
    fn on<T: 'static>(
        self: &Rc<Self>,
        f: impl FnOnce(&Rc<Self>, T) + 'static,
    ) -> Box<dyn FnOnce(T)> {
        let weak: Weak<Self> = Rc::downgrade(self);
        Box::new(move |value| {
            if let Some(me) = weak.upgrade() {
                f(&me, value);
            }
        })
    }

    /// An OCS answer with a value, for as long as the backend lives.
    fn on_ocs<T: 'static>(
        self: &Rc<Self>,
        f: impl FnOnce(&Rc<Self>, Option<OcsError>, T) + 'static,
    ) -> Box<dyn FnOnce(Option<OcsError>, T)> {
        let weak: Weak<Self> = Rc::downgrade(self);
        Box::new(move |error, value| {
            if let Some(me) = weak.upgrade() {
                f(&me, error, value);
            }
        })
    }

    /// An OCS answer without a value, for as long as the backend lives.
    fn on_ocs_finished(
        self: &Rc<Self>,
        f: impl FnOnce(&Rc<Self>, Option<OcsError>) + 'static,
    ) -> Box<dyn FnOnce(Option<OcsError>)> {
        let weak: Weak<Self> = Rc::downgrade(self);
        Box::new(move |error| {
            if let Some(me) = weak.upgrade() {
                f(&me, error);
            }
        })
    }

    fn list(self: &Rc<Self>) {
        let Some(client) = self.client() else {
            return;
        };
        let options = ListOptions {
            // Hidden folders of the server (.well-known, a client's own) are none of the site's.
            skip_dir: Some(Box::new(|path: &str| {
                path.rsplit('/').next().unwrap_or("").starts_with('.')
            })),
            ..ListOptions::default()
        };
        client.list(
            options,
            self.on(|me, result: ListResult| me.on_list(result)),
        );
    }

    fn on_list(self: &Rc<Self>, result: ListResult) {
        let job = self.job();
        let refreshing = self.st.borrow().refreshing_etags;
        if refreshing {
            // The listing after the uploads: the ETags their answers did not carry.
            {
                let mut st = self.st.borrow_mut();
                for e in &result.entries {
                    if !e.is_dir && st.written.get(&e.path).is_some_and(String::is_empty) {
                        st.written.insert(e.path.clone(), e.etag.clone());
                    }
                }
            }
            self.after_etags();
            return;
        }
        if result.error.is_error() && !result.error.is(WebDavErrorCode::NotFound) {
            if job.preview() {
                let mut r = report_for(&job, &job.plan(None, VersionKind::Opaque));
                r.remote_error_code = error_code(&result.error).to_owned();
                r.remote_error = result.error.message.clone();
                r.url = site_address(&job.target, "", "", &job.manifest.share_url);
                job.done(r);
            } else {
                self.fail(error_code(&result.error), &result.error.message);
            }
            return;
        }
        let mut remote = RemoteState::new();
        let mut dirs: BTreeSet<String> = BTreeSet::new();
        for e in &result.entries {
            if e.is_dir {
                dirs.insert(e.path.clone());
            } else {
                remote.insert(
                    e.path.clone(),
                    RemoteFile {
                        version: e.etag.clone(),
                        size: e.size,
                    },
                );
            }
        }
        let plan = job.plan(Some(&remote), VersionKind::Opaque);
        {
            let mut st = self.st.borrow_mut();
            st.remote = remote;
            st.dirs = dirs;
            st.plan = plan.clone();
        }
        if job.preview() {
            let mut r = report_for(&job, &plan);
            r.url = site_address(&job.target, "", "", &job.manifest.share_url);
            job.done(r);
            return;
        }
        if !plan.conflicts().is_empty() && !job.force && !job.unpublish() {
            self.fail("conflicts", "");
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            for p in &plan.files {
                if matches!(p.action, FileAction::Upload | FileAction::Update) {
                    st.writes.push(p.clone());
                } else if p.action == FileAction::Delete {
                    st.deletes.push(p.clone());
                }
            }
            st.total = st.writes.len() + st.deletes.len();
        }
        self.pump();
    }

    /// Keep [`PARALLEL`] requests going: the uploads, then the deletions, then the emptied
    /// folders.
    fn pump(self: &Rc<Self>) {
        loop {
            enum Next {
                Write(PlannedFile),
                Delete(PlannedFile),
                Stop,
            }
            let next = {
                let mut st = self.st.borrow_mut();
                if st.cancelled {
                    return;
                }
                if st.fatal
                    || st.in_flight >= PARALLEL
                    || (st.next_write >= st.writes.len() && st.next_delete >= st.deletes.len())
                {
                    Next::Stop
                } else if st.next_write < st.writes.len() {
                    let p = st.writes[st.next_write].clone();
                    st.next_write += 1;
                    Next::Write(p)
                } else if st.in_flight > 0 {
                    // Deletions after every upload has answered: a page and the links to it
                    // change together.
                    Next::Stop
                } else {
                    let p = st.deletes[st.next_delete].clone();
                    st.next_delete += 1;
                    Next::Delete(p)
                }
            };
            match next {
                Next::Write(p) => self.start_write(&p),
                Next::Delete(p) => self.start_delete(&p),
                Next::Stop => break,
            }
        }
        let (in_flight, fatal, finished) = {
            let st = self.st.borrow();
            (
                st.in_flight,
                st.fatal,
                st.next_write >= st.writes.len() && st.next_delete >= st.deletes.len(),
            )
        };
        if in_flight > 0 {
            return;
        }
        if fatal {
            let (code, message) = {
                let st = self.st.borrow();
                (st.fatal_code.clone(), st.fatal_message.clone())
            };
            self.fail(&code, &message);
            return;
        }
        if finished {
            self.prune_folders();
        }
    }

    fn start_write(self: &Rc<Self>, p: &PlannedFile) {
        let job = self.job();
        let Some(f) = job.site.file(&p.path) else {
            return;
        };
        let Some(client) = self.client() else {
            return;
        };
        let (done, total) = {
            let mut st = self.st.borrow_mut();
            st.in_flight += 1;
            st.done += 1;
            (st.done, st.total)
        };
        job.progress("uploading", done, total);
        let mut options = PutOptions::default();
        if p.action == FileAction::Upload || p.remote.is_empty() {
            options.if_none_match = p.action == FileAction::Upload;
        } else {
            options.if_match = p.remote.clone();
        }
        let path = p.path.clone();
        client.put(
            &p.path,
            f.data.clone(),
            options,
            self.on(move |me, result: PutResult| {
                me.st.borrow_mut().in_flight -= 1;
                me.on_answer(&path, &result.error, false, &result.etag);
                me.pump();
            }),
        );
    }

    fn start_delete(self: &Rc<Self>, p: &PlannedFile) {
        let job = self.job();
        let Some(client) = self.client() else {
            return;
        };
        let (done, total) = {
            let mut st = self.st.borrow_mut();
            st.in_flight += 1;
            st.done += 1;
            (st.done, st.total)
        };
        job.progress("deleting", done, total);
        let options = RemoveOptions {
            if_match: p.remote.clone(),
        };
        let path = p.path.clone();
        client.remove(
            &p.path,
            options,
            self.on(move |me, error: WebDavError| {
                me.st.borrow_mut().in_flight -= 1;
                me.on_answer(&path, &error, true, "");
                me.pump();
            }),
        );
    }

    fn on_answer(&self, path: &str, error: &WebDavError, deletion: bool, etag: &str) {
        let mut st = self.st.borrow_mut();
        if !error.is_error() {
            if deletion {
                st.deleted.insert(path.to_owned());
            } else {
                st.written.insert(path.to_owned(), normalize_etag(etag));
            }
            return;
        }
        if error.is(WebDavErrorCode::Precondition) {
            // Changed at the target meanwhile (or made there): never overwritten.
            st.late_conflicts.push(PlannedFile {
                path: path.to_owned(),
                action: FileAction::Conflict,
                size: 0,
                deletion,
                remote: String::new(),
            });
            return;
        }
        if error.is_fatal() {
            st.fatal = true;
            st.fatal_code = error_code(error).to_owned();
            st.fatal_message = error.message.clone();
            return;
        }
        st.failures.push(FileFailure {
            path: path.to_owned(),
            code: error_code(error).to_owned(),
            message: error.message.clone(),
        });
    }

    /// The folders the deletions emptied, deepest first.
    fn prune_folders(self: &Rc<Self>) {
        let first = {
            let st = self.st.borrow();
            st.prune_queue.is_empty() && !st.pruned
        };
        if first {
            let mut st = self.st.borrow_mut();
            st.pruned = true;
            let mut remaining: BTreeSet<String> = st
                .remote
                .keys()
                .filter(|k| !st.deleted.contains(*k))
                .cloned()
                .collect();
            remaining.extend(st.written.keys().cloned());
            let mut candidates: BTreeSet<String> = BTreeSet::new();
            for path in &st.deleted {
                let mut dir = path.as_str();
                while let Some((parent, _)) = dir.rsplit_once('/') {
                    candidates.insert(parent.to_owned());
                    dir = parent;
                }
            }
            let mut queue: Vec<String> = Vec::new();
            for dir in &candidates {
                let prefix = format!("{dir}/");
                let used = remaining.iter().any(|p| p.starts_with(&prefix))
                    || st
                        .dirs
                        .iter()
                        .any(|d| d.starts_with(&prefix) && !candidates.contains(d));
                if !used && st.dirs.contains(dir) {
                    queue.push(dir.clone());
                }
            }
            queue.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
            st.prune_queue = queue.into();
        }
        let dir = self.st.borrow_mut().prune_queue.pop_front();
        let Some(dir) = dir else {
            self.after_files();
            return;
        };
        let Some(client) = self.client() else {
            return;
        };
        client.remove(
            &dir,
            RemoveOptions::default(),
            self.on(|me, _: WebDavError| me.prune_folders()),
        );
    }

    fn after_files(self: &Rc<Self>) {
        // Servers that give no ETag with a PUT: the listing tells it (else the next publish would
        // take our own files for changed ones).
        let missing = self.st.borrow().written.values().any(String::is_empty);
        if missing && !self.job().unpublish() {
            self.st.borrow_mut().refreshing_etags = true;
            self.list();
            return;
        }
        self.after_etags();
    }

    fn after_etags(self: &Rc<Self>) {
        if self.st.borrow().nextcloud {
            self.share_step();
        } else {
            self.finish_ok();
        }
    }

    // ---- Nextcloud's public link ------------------------------------------------------------

    fn share_step(self: &Rc<Self>) {
        let job = self.job();
        job.progress("sharing", 0, 0);
        let id = job.manifest.share_id.clone();
        let Some(ocs) = self.ocs() else {
            self.finish_ok();
            return;
        };
        if job.unpublish() || !job.target.share {
            if id.is_empty() {
                self.finish_ok();
                return;
            }
            ocs.remove(
                &id,
                self.on_ocs_finished(|me, error| {
                    {
                        let mut st = me.st.borrow_mut();
                        match error {
                            Some(e) => st.share_error = Some(e),
                            None => {
                                st.share = None;
                                st.share_removed = true;
                            }
                        }
                    }
                    me.finish_ok();
                }),
            );
            return;
        }
        let found = self.on_ocs(|me, error, share: Option<Share>| {
            if let Some(e) = error {
                me.st.borrow_mut().share_error = Some(e);
                me.finish_ok();
                return;
            }
            match share {
                Some(share) => me.adjust_share(&share),
                None => me.find_share(),
            }
        });
        if id.is_empty() {
            self.find_share();
        } else {
            ocs.get(&id, found);
        }
    }

    fn find_share(self: &Rc<Self>) {
        let job = self.job();
        let Some(ocs) = self.ocs() else {
            self.finish_ok();
            return;
        };
        let path = share_path(&job.target.folder);
        let made_path = path.clone();
        ocs.find(
            &path,
            self.on_ocs(move |me, error, share: Option<Share>| {
                if let Some(e) = error {
                    me.st.borrow_mut().share_error = Some(e);
                    me.finish_ok();
                    return;
                }
                if let Some(share) = share {
                    me.adjust_share(&share);
                    return;
                }
                let job = me.job();
                let t = &job.target;
                let password = if t.share_password {
                    job.credentials.share_password.clone()
                } else {
                    String::new()
                };
                if t.share_password && password.is_empty() {
                    // Never a link without the password the target asks for.
                    me.warn("no-share-password", "");
                    me.finish_ok();
                    return;
                }
                let Some(ocs) = me.ocs() else {
                    me.finish_ok();
                    return;
                };
                let hash = password_hash(&password);
                ocs.create(
                    &made_path,
                    &password,
                    t.share_expires,
                    me.on_ocs(move |me, error, made: Share| {
                        {
                            let mut st = me.st.borrow_mut();
                            match error {
                                Some(e) => st.share_error = Some(e),
                                None => {
                                    st.share = Some(made);
                                    st.share_password_hash = hash;
                                    st.share_expires =
                                        st.job.as_ref().and_then(|j| j.target.share_expires);
                                }
                            }
                        }
                        me.finish_ok();
                    }),
                );
            }),
        );
    }

    /// The link as the target says: its password and expiry date set when they differ.
    fn adjust_share(self: &Rc<Self>, share: &Share) {
        let job = self.job();
        let t = &job.target;
        let password = job.credentials.share_password.clone();
        {
            let mut st = self.st.borrow_mut();
            st.share = Some(share.clone());
            st.share_password_hash = job.manifest.share_password_hash.clone();
            st.share_expires = share.expires;
        }
        if t.share_password && password.is_empty() && !share.has_password {
            self.warn("no-share-password", "");
        }
        let hash = self.st.borrow().share_password_hash.clone();
        let wanted = if t.share_password {
            password_hash(&password)
        } else {
            String::new()
        };
        let password_changes = if t.share_password {
            !password.is_empty() && (wanted != hash || !share.has_password)
        } else {
            share.has_password
        };
        if !password_changes {
            self.adjust_expiry();
            return;
        }
        let value = if t.share_password {
            password
        } else {
            String::new()
        };
        let next_hash = password_hash(&value);
        let Some(ocs) = self.ocs() else {
            self.finish_ok();
            return;
        };
        ocs.set_password(
            &share.id,
            &value,
            self.on_ocs_finished(move |me, error| {
                if let Some(e) = error {
                    me.st.borrow_mut().share_error = Some(e);
                    me.finish_ok();
                    return;
                }
                me.st.borrow_mut().share_password_hash = next_hash;
                me.adjust_expiry();
            }),
        );
    }

    fn adjust_expiry(self: &Rc<Self>) {
        let job = self.job();
        let wanted = job.target.share_expires;
        let (current, id) = {
            let st = self.st.borrow();
            (
                st.share_expires,
                st.share.as_ref().map(|s| s.id.clone()).unwrap_or_default(),
            )
        };
        if wanted == current {
            self.finish_ok();
            return;
        }
        let Some(ocs) = self.ocs() else {
            self.finish_ok();
            return;
        };
        ocs.set_expires(
            &id,
            wanted,
            self.on_ocs_finished(move |me, error| {
                {
                    let mut st = me.st.borrow_mut();
                    match error {
                        Some(e) => st.share_error = Some(e),
                        None => st.share_expires = wanted,
                    }
                }
                me.finish_ok();
            }),
        );
    }

    fn warn(&self, code: &str, detail: &str) {
        self.st
            .borrow_mut()
            .warnings
            .push((code.to_owned(), detail.to_owned()));
    }

    fn finish_ok(&self) {
        let job = self.job();
        let st = self.st.borrow();
        let mut r = report_for(&job, &st.plan);
        // Conflicts the server found (a 412) count as such too.
        r.conflicts.extend(st.late_conflicts.iter().cloned());
        r.failures = st.failures.clone();
        count_done(&mut r, &st.plan, &st.written, &st.deleted);
        r.manifest = manifest_after(
            &job,
            &st.plan,
            &st.written,
            &st.deleted,
            VersionKind::Opaque,
        );
        r.manifest.published_at = Some(job.now);
        if let Some(share) = &st.share {
            r.manifest.share_id = share.id.clone();
            r.manifest.share_url = share.url.clone();
            r.manifest.share_password_hash = st.share_password_hash.clone();
            r.manifest.share_expires = st.share_expires;
        } else if st.share_removed {
            r.manifest.share_id.clear();
            r.manifest.share_url.clear();
            r.manifest.share_password_hash.clear();
            r.manifest.share_expires = None;
        }
        r.url = if job.unpublish() {
            String::new()
        } else {
            site_address(&job.target, "", "", &r.manifest.share_url)
        };
        r.manifest.url = r.url.clone();
        r.manifest_changed = true;
        for (code, detail) in &st.warnings {
            r.warning_codes.push(code.clone());
            r.warning_details.push(detail.clone());
        }
        r.ok = st.failures.is_empty() && st.late_conflicts.is_empty() && st.share_error.is_none();
        if let Some(e) = &st.share_error {
            let code = e.code();
            r.error_code = if code == "share" || code == "not-found" {
                "share".to_owned()
            } else {
                code.to_owned()
            };
            r.error = e.message.clone();
        } else if !st.late_conflicts.is_empty() {
            r.error_code = "conflicts".to_owned();
        } else if !st.failures.is_empty() {
            r.error_code = "files-failed".to_owned();
        }
        drop(st);
        job.done(r);
    }
}

impl Backend for WebDavBackend {
    fn run(self: Rc<Self>, job: Rc<Job>) {
        let t = job.target.clone();
        let nextcloud = t.kind == TargetKind::Nextcloud;
        {
            let mut st = self.st.borrow_mut();
            st.job = Some(Rc::clone(&job));
            st.nextcloud = nextcloud;
        }
        let Some(transport) = self.transport.clone() else {
            self.fail("network", "No network");
            return;
        };
        if !job.preview() && nextcloud && job.credentials.password.is_empty() {
            self.fail("no-password", "");
            return;
        }
        let clock = Arc::clone(&self.clock);
        let client = WebDavClient::new(
            &dav_url(&t),
            t.username.trim(),
            &job.credentials.password,
            Some(Rc::clone(&transport)),
            Rc::clone(&self.post),
            Rc::new(move || clock.monotonic_ms() as i64),
        );
        client.set_timeout(i32::try_from(self.timeout_ms).unwrap_or(i32::MAX));
        client.set_log_tag("publish");
        *self.client.borrow_mut() = Some(Rc::new(client));
        if nextcloud {
            *self.ocs.borrow_mut() = Some(Rc::new(OcsShareClient::new(
                &t.server,
                t.username.trim(),
                &job.credentials.password,
                transport,
            )));
        }
        job.progress("checking", 0, 0);
        if job.kind == crate::backend::JobKind::Publish {
            let Some(client) = self.client() else {
                return;
            };
            client.ensure_base(self.on(|me, error: WebDavError| {
                if error.is_error() {
                    me.fail(error_code(&error), &error.message);
                    return;
                }
                me.list();
            }));
            return;
        }
        self.list();
    }

    fn cancel(&self) {
        self.st.borrow_mut().cancelled = true;
        let client = self.client.borrow_mut().take();
        let ocs = self.ocs.borrow_mut().take();
        drop(client);
        drop(ocs);
    }
}
