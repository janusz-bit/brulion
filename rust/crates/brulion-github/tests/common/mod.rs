//! The github tests' harness (the C++ tests' `Notebook` and `OtherHost`): a vault over an
//! in-memory file system linked to a folder of a repository on a fake server, the host's event
//! loop, and the servers' doubles.
#![allow(dead_code, unused_imports)]

pub mod fakeforgejo;
pub mod fakegithub;
pub mod fakegitlab;
pub mod net;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use brulion_github::*;
use brulion_host::Http;
use brulion_qt::{IsoDateTime, IsoZone};
use brulion_qurl::Url;
use brulion_sync::SyncTime;
use brulion_util::strings::utf16_cmp;
use brulion_vault::fs::VaultClock;
use brulion_vault::{LocalStore, MemFs, Vault, VaultEvent};

pub use fakeforgejo::FakeForgejo;
pub use fakegithub::FakeGitHub;
pub use fakegitlab::FakeGitLab;
pub use net::{EventLoop, Net};

pub const REPO: &str = "jan/notatki";
pub const ROOT: &str = "/notes";

/// ms since the epoch of a UTC date and time.
pub fn civil_ms(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    ((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000
}

/// ms since the epoch as the engine's time (UTC as the local zone).
pub fn sync_time(ms: i64) -> SyncTime {
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    SyncTime {
        local: IsoDateTime {
            year: y as i32,
            month: m as u8,
            day: d as u8,
            hour: (rest / 3_600_000) as u8,
            minute: (rest / 60_000 % 60) as u8,
            second: (rest / 1000 % 60) as u8,
            msec: (rest % 1000) as u16,
            zone: IsoZone::Local,
        },
        ms,
    }
}

#[derive(Debug, Clone)]
struct VaultTime(Arc<AtomicI64>);

impl VaultClock for VaultTime {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
    fn time_zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::UTC
    }
}

/// Waits for the answer of a call that takes a callback.
pub fn wait_for<T: 'static>(lp: &Rc<EventLoop>, call: impl FnOnce(Done<T>)) -> (GitHubError, T) {
    let result: Rc<RefCell<Option<(GitHubError, T)>>> = Rc::new(RefCell::new(None));
    let r = result.clone();
    call(Box::new(move |error, value| {
        *r.borrow_mut() = Some((error, value))
    }));
    assert!(
        lp.run_until(|| result.borrow().is_some()),
        "the host did not answer"
    );
    let answer = result.borrow_mut().take().expect("an answer");
    answer
}

/// A vault in memory linked to a folder of a repository.
pub struct Notebook {
    pub lp: Rc<EventLoop>,
    pub fs: MemFs,
    pub vault: Rc<RefCell<Vault>>,
    pub store: Rc<RefCell<LocalStore>>,
    pub client: Rc<dyn RepoHost>,
    /// Set when the client is GitHub's.
    pub github: Option<Rc<GitHubClient>>,
    pub sync: RepoSync,
    /// ms since the epoch: 2026-11-08 10:00:00, moved by [`Notebook::advance`].
    pub clock: Rc<Cell<i64>>,
}

impl Notebook {
    pub fn new(github: &FakeGitHub, folder: &str) -> Notebook {
        Notebook::with(github, folder, true, REPO)
    }

    pub fn with(github: &FakeGitHub, folder: &str, with_token: bool, repo: &str) -> Notebook {
        let lp = EventLoop::new();
        let net = Net::new({
            let github = github.clone();
            move |request| github.handle(request)
        });
        lp.add_net(&net);
        let client = Rc::new(GitHubClient::new(net as Rc<dyn Http>, lp.post()));
        if with_token {
            client.set_token(&github.token());
        }
        let dyn_client: Rc<dyn RepoHost> = client.clone();
        let mut nb = Notebook::build(lp, dyn_client, folder, repo);
        nb.github = Some(client);
        nb
    }

    pub fn build(
        lp: Rc<EventLoop>,
        client: Rc<dyn RepoHost>,
        folder: &str,
        repo: &str,
    ) -> Notebook {
        let fs = MemFs::new();
        fs.mkdir_p(ROOT);
        let vault_time = VaultTime(Arc::new(AtomicI64::new(civil_ms(2026, 11, 8, 9, 0, 0))));
        let mut vault = Vault::new(ROOT, "", Arc::new(fs.clone()), Arc::new(vault_time));
        vault.open().expect("open");
        let vault = Rc::new(RefCell::new(vault));
        let store = Rc::new(RefCell::new(LocalStore::new(Arc::new(fs.clone()), "")));
        let clock = Rc::new(Cell::new(civil_ms(2026, 11, 8, 10, 0, 0)));
        let sync = Notebook::make_sync(&lp, &vault, &client, &store, &clock, folder, repo);
        Notebook {
            lp,
            fs,
            vault,
            store,
            client,
            github: None,
            sync,
            clock,
        }
    }

    fn make_sync(
        lp: &Rc<EventLoop>,
        vault: &Rc<RefCell<Vault>>,
        client: &Rc<dyn RepoHost>,
        store: &Rc<RefCell<LocalStore>>,
        clock: &Rc<Cell<i64>>,
        folder: &str,
        repo: &str,
    ) -> RepoSync {
        let time = clock.clone();
        let sync = RepoSync::new(
            vault,
            client,
            store,
            RepoSyncEnv {
                post: lp.post(),
                post_after: lp.post_after(),
                clock: Rc::new(move || sync_time(time.get())),
                monotonic: lp.monotonic(),
            },
        );
        sync.set_fork_wait(1, 50);
        let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
        sync.set_link(&RepoLink {
            repo: RepoId::new(owner, name),
            branch: "main".to_owned(),
            folder: folder.to_owned(),
        });
        sync
    }

    /// Another host's client for this notebook (a new RepoSync over the same vault and store).
    pub fn relink(&mut self, client: Rc<dyn RepoHost>, folder: &str) {
        self.client = client;
        self.sync = Notebook::make_sync(
            &self.lp,
            &self.vault,
            &self.client,
            &self.store,
            &self.clock,
            folder,
            REPO,
        );
    }

    pub fn advance(&self, seconds: i64) {
        self.clock.set(self.clock.get() + seconds * 1000);
    }

    /// Hands the vault's changes to RepoSync (`Vault::changed`).
    pub fn pump(&self) {
        let events = self.vault.borrow_mut().take_events();
        for event in events {
            if let VaultEvent::Changed { changes, .. } = event {
                self.sync.on_vault_changed(&changes);
            }
        }
    }

    pub fn pull(&self) -> PullReport {
        self.pump();
        let out: Rc<RefCell<Option<PullReport>>> = Rc::new(RefCell::new(None));
        let o = out.clone();
        self.sync
            .pull(Box::new(move |report| *o.borrow_mut() = Some(report)));
        assert!(
            self.lp.run_until(|| out.borrow().is_some()),
            "pull did not finish"
        );
        self.pump();
        let report = out.borrow_mut().take().expect("report");
        report
    }

    pub fn commit(&self, message: &str, paths: &[&str]) -> CommitReport {
        self.pump();
        let out: Rc<RefCell<Option<CommitReport>>> = Rc::new(RefCell::new(None));
        let o = out.clone();
        let paths: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
        self.sync.commit(
            message,
            &paths,
            Box::new(move |report| *o.borrow_mut() = Some(report)),
        );
        assert!(
            self.lp.run_until(|| out.borrow().is_some()),
            "commit did not finish"
        );
        self.pump();
        let report = out.borrow_mut().take().expect("report");
        report
    }

    pub fn propose(&self, title: &str, body: &str) -> CommitReport {
        self.pump();
        let out: Rc<RefCell<Option<CommitReport>>> = Rc::new(RefCell::new(None));
        let o = out.clone();
        self.sync.propose(
            title,
            body,
            &[],
            Box::new(move |report| *o.borrow_mut() = Some(report)),
        );
        assert!(
            self.lp.run_until(|| out.borrow().is_some()),
            "propose did not finish"
        );
        self.pump();
        let report = out.borrow_mut().take().expect("report");
        report
    }

    pub fn history(&self, path: &str, limit: i32) -> (GitHubError, Vec<FileCommit>) {
        wait_for(&self.lp, |done| self.sync.history(path, limit, done))
    }

    pub fn version_at(&self, path: &str, commit: &str) -> (GitHubError, Vec<u8>) {
        wait_for(&self.lp, |done| self.sync.version_at(path, commit, done))
    }

    pub fn read(&self, path: &str) -> Vec<u8> {
        self.vault
            .borrow_mut()
            .read_binary(path)
            .unwrap_or_default()
    }

    pub fn has(&self, path: &str) -> bool {
        self.vault.borrow_mut().exists(path)
    }

    pub fn write(&self, path: &str, bytes: &[u8]) {
        let ok =
            self.vault
                .borrow_mut()
                .write_binary(path, bytes, brulion_vault::ChangeSource::User);
        assert!(ok, "could not write {path}");
        self.pump();
    }

    pub fn remove(&self, path: &str) {
        let ok = self
            .vault
            .borrow_mut()
            .remove(path, brulion_vault::ChangeSource::User);
        assert!(ok, "could not remove {path}");
        self.pump();
    }

    pub fn files(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .vault
            .borrow()
            .files()
            .into_iter()
            .map(|f| f.path)
            .collect();
        out.sort_by(|a, b| utf16_cmp(a, b));
        out
    }

    pub fn changes(&self) -> Vec<String> {
        self.pump();
        self.sync
            .local_changes()
            .iter()
            .map(|c| format!("{} {}", change_kind_name(c.kind), c.path))
            .collect()
    }
}

/// A host that writes no trees (as Forgejo's and GitLab's APIs): every tree, blob and commit call
/// fails, so RepoSync must commit through `commit_files` — answered here by GitHub's own calls on
/// the same FakeGitHub (blobs inline in a tree, a commit, the branch moved; never forced).
pub struct FilesOnlyHost {
    pub inner: Rc<GitHubClient>,
    pub commit_files_calls: Cell<i32>,
    lp: Rc<EventLoop>,
}

impl std::fmt::Debug for FilesOnlyHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilesOnlyHost").finish_non_exhaustive()
    }
}

impl FilesOnlyHost {
    pub fn new(github: &FakeGitHub, lp: &Rc<EventLoop>) -> Rc<FilesOnlyHost> {
        let net = Net::new({
            let github = github.clone();
            move |request| github.handle(request)
        });
        lp.add_net(&net);
        Rc::new(FilesOnlyHost {
            inner: Rc::new(GitHubClient::new(net as Rc<dyn Http>, lp.post())),
            commit_files_calls: Cell::new(0),
            lp: lp.clone(),
        })
    }

    fn refuse<T: Default + 'static>(&self, done: Done<T>) {
        let post = self.lp.post();
        post(Box::new(move || {
            done(
                GitHubError::make(ErrorCode::Validation, "no trees here", 0),
                T::default(),
            );
        }));
    }
}

fn finish_commit(
    host: Rc<FilesOnlyHost>,
    repo: RepoId,
    branch: String,
    parent: String,
    entries: Vec<NewTreeEntry>,
    message: String,
    done: Done<FileCommitResult>,
) {
    let inner = host.inner.clone();
    inner.branch(
        &repo.clone(),
        &branch.clone(),
        "",
        Box::new(move |error, head, _| {
            if error.is_error() || head.commit != parent {
                let answer = if error.is_error() {
                    error
                } else {
                    GitHubError::make(ErrorCode::NotFastForward, "moved", 0)
                };
                done(answer, FileCommitResult::default());
                return;
            }
            let inner = host.inner.clone();
            inner.create_tree(
                &repo.clone(),
                &head.tree,
                &entries,
                Box::new(move |e1, tree| {
                    if e1.is_error() {
                        done(e1, FileCommitResult::default());
                        return;
                    }
                    let inner = host.inner.clone();
                    inner.create_commit(
                        &repo.clone(),
                        &message,
                        &tree.clone(),
                        &[parent],
                        Box::new(move |e2, commit| {
                            if e2.is_error() {
                                done(e2, FileCommitResult::default());
                                return;
                            }
                            let inner = host.inner.clone();
                            let made = commit.clone();
                            inner.update_branch(
                                &repo,
                                &branch,
                                &commit,
                                Box::new(move |e3| {
                                    let result = if e3.is_error() {
                                        FileCommitResult::default()
                                    } else {
                                        FileCommitResult { commit: made, tree }
                                    };
                                    done(e3, result);
                                }),
                            );
                        }),
                    );
                }),
            );
        }),
    );
}

#[allow(clippy::too_many_arguments)]
fn upload_next(
    host: Rc<FilesOnlyHost>,
    repo: RepoId,
    branch: String,
    parent: String,
    changes: Rc<Vec<FileChange>>,
    mut entries: Vec<NewTreeEntry>,
    i: usize,
    message: String,
    done: Done<FileCommitResult>,
) {
    if i == changes.len() {
        finish_commit(host, repo, branch, parent, entries, message, done);
        return;
    }
    let change = &changes[i];
    let mut entry = NewTreeEntry::new(change.path.clone());
    entry.mode = change.mode.clone();
    if change.removed {
        entries.push(entry);
        upload_next(
            host,
            repo,
            branch,
            parent,
            changes,
            entries,
            i + 1,
            message,
            done,
        );
        return;
    }
    let inner = host.inner.clone();
    let bytes = change.bytes.clone();
    inner.create_blob(
        &repo.clone(),
        &bytes,
        Box::new(move |error, sha| {
            if error.is_error() {
                done(error, FileCommitResult::default());
                return;
            }
            entry.sha = Some(sha);
            entries.push(entry);
            upload_next(
                host,
                repo,
                branch,
                parent,
                changes,
                entries,
                i + 1,
                message,
                done,
            );
        }),
    );
}

impl RepoHost for FilesOnlyHost {
    fn has_token(&self) -> bool {
        self.inner.has_token()
    }
    fn set_token(&self, token: &str) {
        self.inner.set_token(token);
    }
    fn cancel(&self) {
        self.inner.cancel();
    }
    fn user(&self, done: Done<User>) {
        self.inner.user(done);
    }
    fn repository(&self, repo: &RepoId, done: Done<Repository>) {
        self.inner.repository(repo, done);
    }
    fn branch(&self, repo: &RepoId, name: &str, etag: &str, done: BranchDone) {
        self.inner.branch(repo, name, etag, done);
    }
    fn branch_names(&self, repo: &RepoId, prefix: &str, done: Done<Vec<String>>) {
        self.inner.branch_names(repo, prefix, done);
    }
    fn tree(&self, repo: &RepoId, sha: &str, recursive: bool, done: Done<Tree>) {
        self.inner.tree(repo, sha, recursive, done);
    }
    fn folder(&self, repo: &RepoId, path: &str, git_ref: &str, done: Done<Vec<TreeEntry>>) {
        self.inner.folder(repo, path, git_ref, done);
    }
    fn blob(&self, repo: &RepoId, sha: &str, done: Done<Vec<u8>>) {
        self.inner.blob(repo, sha, done);
    }
    fn raw_file(&self, repo: &RepoId, commit: &str, path: &str, done: Done<Vec<u8>>) {
        self.inner.raw_file(repo, commit, path, done);
    }
    fn commits(
        &self,
        repo: &RepoId,
        git_ref: &str,
        path: &str,
        limit: i32,
        done: Done<Vec<FileCommit>>,
    ) {
        self.inner.commits(repo, git_ref, path, limit, done);
    }
    fn create_blob(&self, _repo: &RepoId, _content: &[u8], done: Done<String>) {
        self.refuse(done);
    }
    fn create_tree(
        &self,
        _repo: &RepoId,
        _base_tree: &str,
        _entries: &[NewTreeEntry],
        done: Done<String>,
    ) {
        self.refuse(done);
    }
    fn create_commit(
        &self,
        _repo: &RepoId,
        _message: &str,
        _tree: &str,
        _parents: &[String],
        done: Done<String>,
    ) {
        self.refuse(done);
    }
    fn update_branch(&self, _repo: &RepoId, _branch: &str, _sha: &str, done: Finished) {
        let post = self.lp.post();
        post(Box::new(move || {
            done(GitHubError::make(ErrorCode::Validation, "no refs here", 0));
        }));
    }
    fn create_branch(&self, repo: &RepoId, branch: &str, sha: &str, done: Finished) {
        self.inner.create_branch(repo, branch, sha, done);
    }
    fn create_fork(&self, repo: &RepoId, done: Done<Repository>) {
        self.inner.create_fork(repo, done);
    }
    fn create_pull_request(
        &self,
        repo: &RepoId,
        title: &str,
        body: &str,
        head: &str,
        base: &str,
        done: Done<PullRequest>,
    ) {
        self.inner
            .create_pull_request(repo, title, body, head, base, done);
    }
    fn pull_request(&self, repo: &RepoId, number: i32, done: Done<PullRequest>) {
        self.inner.pull_request(repo, number, done);
    }
    fn put_file(
        &self,
        repo: &RepoId,
        path: &str,
        branch: &str,
        message: &str,
        content: &[u8],
        done: Done<String>,
    ) {
        self.inner
            .put_file(repo, path, branch, message, content, done);
    }
    fn writes_trees(&self) -> bool {
        false
    }
    fn commit_files(
        &self,
        repo: &RepoId,
        branch: &str,
        parent: &str,
        changes: &[FileChange],
        message: &str,
        done: Done<FileCommitResult>,
    ) {
        self.commit_files_calls
            .set(self.commit_files_calls.get() + 1);
        // (Each file as a blob first — binary ones too —, then one tree, a commit, the branch
        // moved.)
        let host = Rc::new(FilesOnlyHost {
            inner: self.inner.clone(),
            commit_files_calls: Cell::new(0),
            lp: self.lp.clone(),
        });
        upload_next(
            host,
            repo.clone(),
            branch.to_owned(),
            parent.to_owned(),
            Rc::new(changes.to_vec()),
            Vec::new(),
            0,
            message.to_owned(),
            done,
        );
    }
}

/// A Forgejo or GitLab server in front of `github`'s store, and its client.
pub struct OtherHost {
    pub forgejo: Option<FakeForgejo>,
    pub gitlab: Option<FakeGitLab>,
    pub client: Rc<RestHost>,
    pub lp: Rc<EventLoop>,
}

impl std::fmt::Debug for OtherHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OtherHost").finish_non_exhaustive()
    }
}

impl OtherHost {
    pub fn new(kind: &str, lp: &Rc<EventLoop>, github: &FakeGitHub) -> OtherHost {
        let (forgejo, gitlab, client) = if kind == "forgejo" {
            let fake = FakeForgejo::new(github);
            let net = Net::new({
                let fake = fake.clone();
                move |request| Some(fake.handle(request))
            });
            lp.add_net(&net);
            let client = ForgejoClient::create(
                net as Rc<dyn Http>,
                lp.post(),
                &Url::new("https://codeberg.org"),
            );
            (Some(fake), None, client)
        } else {
            let fake = FakeGitLab::new(github);
            let net = Net::new({
                let fake = fake.clone();
                move |request| Some(fake.handle(request))
            });
            lp.add_net(&net);
            let client = GitLabClient::create(
                net as Rc<dyn Http>,
                lp.post(),
                &Url::new("https://gitlab.com"),
            );
            (None, Some(fake), client)
        };
        client.set_token("host-token");
        OtherHost {
            forgejo,
            gitlab,
            client: Rc::new(client),
            lp: lp.clone(),
        }
    }

    /// Requests the server answered (method and API path).
    pub fn log(&self) -> Vec<String> {
        match (&self.forgejo, &self.gitlab) {
            (Some(f), _) => f.log(),
            (_, Some(g)) => g.log(),
            _ => Vec::new(),
        }
    }

    /// Connects `nb` to the folder `folder` of jan/notatki there.
    pub fn link(&self, nb: &mut Notebook, folder: &str) {
        let client: Rc<dyn RepoHost> = self.client.clone();
        nb.relink(client, folder);
    }
}
