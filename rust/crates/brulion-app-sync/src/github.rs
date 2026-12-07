//! Port of `src/app/shell/workspacegithub.{h,cpp}` (`WorkspaceGitHub`): the open notebook kept in
//! a GitHub, Forgejo/Codeberg or GitLab repository.
//!
//! UI-free and runtime-agnostic (docs/RUST.md R7): HTTP arrives via [`brulion_host::Http`],
//! settings via [`SettingsStore`], tokens via [`SecretStore`], files via [`VaultFs`], and event
//! loop / timers / clocks via [`SyncRuntime`]. Qt signals become [`GitHubEvent`]s drained via
//! [`WorkspaceGitHub::take_events`].

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_dates::ui_language;
use brulion_github::{
    CommitReport, ErrorCode, FileProblem, ForgejoClient, GitHubClient, GitHubError, GitLabClient,
    HostKind, HostedRepo, PullReport, RepoHost, RepoId, RepoLink, RepoSync, RepoSyncEnv,
    Repository, User, WEB_HOST, change_kind_name, detect_host, error_code_name, host_commit_url,
    host_token_url, host_web_url, is_valid_branch_name, is_valid_owner, is_valid_repo_name,
    normalize_folder, parse_hosted_address, short_sha, split_ref_path,
};
use brulion_host::{Http, HttpCallback, HttpError, HttpRequest, RequestId};
use brulion_qt::clean_path;
use brulion_qurl::Url;
use brulion_sync::SyncTime;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::Vault;
use brulion_vault::fs::VaultFs;
use brulion_vault::localstore::LocalStore;
use brulion_vault::types::VaultChange;

use crate::host::{
    SecretStore, SettingsStore, SyncRuntime, format_human_iso, monotonic_from_runtime,
    post_from_runtime, url_authority,
};
use crate::types::{
    AccountInfoView, GitHubAppStatus, GitHubChangeView, GitHubEvent, GitHubProblemView,
    GitHubProposalView, GitHubReportView, ParsedAddressView,
};

const LOGIN_KEY: &str = "github/login";

/// Automatic pulls while the app is in front (15 minutes).
pub const PULL_INTERVAL_MS: i64 = 15 * 60 * 1000;
/// First pull after a notebook opens or the link changes.
pub const START_DELAY_MS: i64 = 1500;
/// Foreground return pulls when the last pull is older than this (5 minutes).
pub const FOREGROUND_PULL_AFTER_MS: i64 = 5 * 60 * 1000;

type Resolved = Box<dyn FnOnce(bool, RepoLink, String, bool)>;

fn title_of(path: &str) -> String {
    if paths::is_markdown(path) {
        paths::page_title(path).to_owned()
    } else {
        paths::basename(path).to_owned()
    }
}

/// Fallback [`Http`] used when the host has not configured one via [`WorkspaceGitHub::set_http`].
struct NoHttp {
    runtime: Rc<dyn SyncRuntime>,
    next_id: AtomicU64,
}

impl NoHttp {
    fn new(runtime: Rc<dyn SyncRuntime>) -> Self {
        Self {
            runtime,
            next_id: AtomicU64::new(1),
        }
    }
}

impl Http for NoHttp {
    fn send(&self, _request: HttpRequest, done: HttpCallback) -> RequestId {
        let id = RequestId(self.next_id.fetch_add(1, Ordering::Relaxed));
        self.runtime.post(Box::new(move || {
            done(Err(HttpError::Network(
                "No HTTP transport configured".to_owned(),
            )));
        }));
        id
    }

    fn cancel(&self, _id: RequestId) {}
}

struct Inner {
    runtime: Rc<dyn SyncRuntime>,
    settings: Rc<dyn SettingsStore>,
    secrets: Rc<dyn SecretStore>,
    fs: Arc<dyn VaultFs>,
    http: Option<Rc<dyn Http>>,
    vault: Option<Rc<RefCell<Vault>>>,
    store: Option<Rc<RefCell<LocalStore>>>,
    // `repo` is declared before `client` / `github_client` so it drops first.
    repo: Option<Rc<RepoSync>>,
    client: Option<Rc<dyn RepoHost>>,
    github_client: Option<Rc<GitHubClient>>,
    active_probes: BTreeMap<u64, Rc<dyn RepoHost>>,
    next_probe_id: u64,
    kind: HostKind,
    server: Url,
    clock: Option<Rc<dyn Fn() -> SyncTime>>,
    token_file: String,
    token: String,
    notebooks_root: String,
    language: String,
    browser: bool,
    automatic: bool,
    app_active: bool,
    checking_token: bool,
    token_check: i32,
    checking_link: bool,
    offline: bool,
    operation: String,
    phase: String,
    done: i32,
    total: i32,
    last_error: String,
    last_error_code: String,
    last_report: Option<GitHubReportView>,
    changes: Vec<GitHubChangeView>,
    pull_timer: i32,
    start_timer: i32,
    changes_timer: i32,
    auto_commit_timer: i32,
    auto_commit_delay_ms: i64,
    events: Vec<GitHubEvent>,
}

/// Controller for a notebook synchronized with a GitHub, Forgejo/Codeberg, or GitLab repository.
pub struct WorkspaceGitHub {
    inner: Rc<RefCell<Inner>>,
}

impl std::fmt::Debug for WorkspaceGitHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let g = self.inner.borrow();
        f.debug_struct("WorkspaceGitHub")
            .field("linked", &g.repo.is_some())
            .field("kind", &g.kind)
            .field("state", &g.state())
            .finish_non_exhaustive()
    }
}

impl Drop for WorkspaceGitHub {
    fn drop(&mut self) {
        let (runtime, timers, repo, probes, client, hub) = {
            let mut g = self.inner.borrow_mut();
            let timers = [
                std::mem::take(&mut g.pull_timer),
                std::mem::take(&mut g.start_timer),
                std::mem::take(&mut g.changes_timer),
                std::mem::take(&mut g.auto_commit_timer),
            ];
            let repo = g.repo.take();
            let probes = std::mem::take(&mut g.active_probes);
            let client = g.client.take();
            let hub = g.github_client.take();
            (Rc::clone(&g.runtime), timers, repo, probes, client, hub)
        };
        for handle in timers {
            if handle != 0 {
                runtime.cancel_timer(handle);
            }
        }
        drop(repo);
        drop(probes);
        drop(client);
        drop(hub);
    }
}

impl WorkspaceGitHub {
    pub fn new(
        runtime: Rc<dyn SyncRuntime>,
        settings: Rc<dyn SettingsStore>,
        secrets: Rc<dyn SecretStore>,
        fs: Arc<dyn VaultFs>,
    ) -> Self {
        Self {
            inner: Rc::new(RefCell::new(Inner {
                runtime,
                settings,
                secrets,
                fs,
                http: None,
                vault: None,
                store: None,
                repo: None,
                client: None,
                github_client: None,
                active_probes: BTreeMap::new(),
                next_probe_id: 1,
                kind: HostKind::GitHub,
                server: Url::new("https://github.com"),
                clock: None,
                token_file: String::new(),
                token: String::new(),
                notebooks_root: String::new(),
                language: "pl".to_owned(),
                browser: false,
                automatic: true,
                app_active: true,
                checking_token: false,
                token_check: 0,
                checking_link: false,
                offline: false,
                operation: String::new(),
                phase: String::new(),
                done: 0,
                total: 0,
                last_error: String::new(),
                last_error_code: String::new(),
                last_report: None,
                changes: Vec::new(),
                pull_timer: 0,
                start_timer: 0,
                changes_timer: 0,
                auto_commit_timer: 0,
                auto_commit_delay_ms: 0,
                events: Vec::new(),
            })),
        }
    }

    // ---- wiring ---------------------------------------------------------------------------------

    pub fn set_http(&self, http: Option<Rc<dyn Http>>) {
        let (repo, client, hub) = {
            let mut g = self.inner.borrow_mut();
            let repo = g.repo.take();
            let client = g.client.take();
            let hub = g.github_client.take();
            g.http = http;
            (repo, client, hub)
        };
        drop(repo);
        drop(client);
        drop(hub);
        rebuild(&self.inner);
    }

    pub fn set_settings(&self, settings: Rc<dyn SettingsStore>) {
        self.inner.borrow_mut().settings = settings;
        rebuild(&self.inner);
        self.inner.borrow_mut().emit(GitHubEvent::AccountChanged);
    }

    pub fn set_token_file(&self, path: &str) {
        let (client, token) = {
            let mut g = self.inner.borrow_mut();
            g.token_file = path.to_owned();
            g.token = if path.is_empty() {
                String::new()
            } else {
                let file = g.token_file_for(&g.server);
                g.secrets.read(&file)
            };
            (g.client.clone(), g.token.clone())
        };
        if let Some(client) = client {
            client.set_token(&token);
        }
        self.inner.borrow_mut().emit(GitHubEvent::AccountChanged);
    }

    pub fn set_notebooks_root(&self, path: &str) {
        self.inner.borrow_mut().notebooks_root = clean_path(path);
    }

    pub fn notebooks_root(&self) -> String {
        self.inner.borrow().notebooks_root.clone()
    }

    pub fn set_browser(&self, browser: bool) {
        let hub = {
            let mut g = self.inner.borrow_mut();
            g.browser = browser;
            g.github_client.clone()
        };
        if let Some(hub) = hub {
            hub.set_browser(browser);
        }
    }

    pub fn set_language(&self, language: &str) {
        let mut g = self.inner.borrow_mut();
        g.language = ui_language(language).to_owned();
        g.emit(GitHubEvent::StatusChanged);
        g.emit(GitHubEvent::ChangesChanged);
    }

    pub fn set_clock(&self, clock: Option<Rc<dyn Fn() -> SyncTime>>) {
        let (repo, effective) = {
            let mut g = self.inner.borrow_mut();
            g.clock = clock;
            let effective = g.effective_clock();
            (g.repo.clone(), effective)
        };
        if let Some(repo) = repo {
            repo.set_clock(effective);
        }
    }

    pub fn set_automatic(&self, on: bool) {
        let (runtime, pull_h, start_h, should_start) = {
            let mut g = self.inner.borrow_mut();
            g.automatic = on;
            if !on {
                let pull_h = std::mem::take(&mut g.pull_timer);
                let start_h = std::mem::take(&mut g.start_timer);
                (Rc::clone(&g.runtime), pull_h, start_h, false)
            } else {
                let should_start = g.repo.is_some();
                (Rc::clone(&g.runtime), 0, 0, should_start)
            }
        };
        if pull_h != 0 {
            runtime.cancel_timer(pull_h);
        }
        if start_h != 0 {
            runtime.cancel_timer(start_h);
        }
        if should_start {
            start_pull_timer(&self.inner);
        }
    }

    pub fn attach(&self, vault: Rc<RefCell<Vault>>, store: Rc<RefCell<LocalStore>>) {
        self.detach();
        {
            let mut g = self.inner.borrow_mut();
            g.vault = Some(vault);
            g.store = Some(store);
        }
        rebuild(&self.inner);
    }

    pub fn detach(&self) {
        let (runtime, timers, repo, had) = {
            let mut g = self.inner.borrow_mut();
            let timers = [
                std::mem::take(&mut g.pull_timer),
                std::mem::take(&mut g.start_timer),
                std::mem::take(&mut g.changes_timer),
                std::mem::take(&mut g.auto_commit_timer),
            ];
            let repo = g.repo.take();
            let had = repo.is_some();
            g.vault = None;
            g.store = None;
            g.operation.clear();
            g.changes.clear();
            g.last_error.clear();
            g.last_error_code.clear();
            g.last_report = None;
            g.offline = false;
            (Rc::clone(&g.runtime), timers, repo, had)
        };
        for handle in timers {
            if handle != 0 {
                runtime.cancel_timer(handle);
            }
        }
        drop(repo);
        if had {
            let mut g = self.inner.borrow_mut();
            g.emit(GitHubEvent::LinkChanged);
            g.emit(GitHubEvent::StatusChanged);
            g.emit(GitHubEvent::ChangesChanged);
        }
    }

    pub fn set_app_active(&self, active: bool) {
        let should_pull = {
            let mut g = self.inner.borrow_mut();
            let back = active && !g.app_active;
            g.app_active = active;
            back && g.automatic
                && g.repo.as_ref().is_some_and(|repo| {
                    !repo.busy() && g.now().ms - repo.last_pull_ms() > FOREGROUND_PULL_AFTER_MS
                })
        };
        if should_pull {
            start_pull(&self.inner, true);
        }
    }

    /// Forward `Vault::changed` notifications here so `RepoSync`'s SHA cache is invalidated and
    /// local changes + auto-commit are scheduled.
    pub fn on_vault_changed(&self, changes: &[VaultChange]) {
        let repo = self.inner.borrow().repo.clone();
        if let Some(repo) = repo {
            repo.on_vault_changed(changes);
        }
        schedule_changes(&self.inner);
    }

    pub fn repo_sync(&self) -> Option<Rc<RepoSync>> {
        self.inner.borrow().repo.clone()
    }

    pub fn take_events(&self) -> Vec<GitHubEvent> {
        std::mem::take(&mut self.inner.borrow_mut().events)
    }

    // ---- state ----------------------------------------------------------------------------------

    pub fn linked(&self) -> bool {
        self.inner.borrow().repo.is_some()
    }

    pub fn repository(&self) -> String {
        self.inner
            .borrow()
            .repo
            .as_ref()
            .map_or_else(String::new, |r| r.link().repo.full_name())
    }

    pub fn branch(&self) -> String {
        self.inner
            .borrow()
            .repo
            .as_ref()
            .map_or_else(String::new, |r| r.link().branch)
    }

    pub fn folder(&self) -> String {
        self.inner
            .borrow()
            .repo
            .as_ref()
            .map_or_else(String::new, |r| r.link().folder)
    }

    pub fn web_url(&self) -> String {
        let g = self.inner.borrow();
        let Some(repo) = &g.repo else {
            return String::new();
        };
        let link = repo.link();
        host_web_url(g.kind, &g.server, &link.repo, &link.branch, &link.folder).to_encoded()
    }

    pub fn link_text(&self) -> String {
        let g = self.inner.borrow();
        let Some(repo) = &g.repo else {
            return String::new();
        };
        let link = repo.link();
        let mut text = format!("{} · {}", link.repo.full_name(), link.branch);
        if !link.folder.is_empty() {
            text.push_str(" · ");
            text.push_str(&link.folder);
        }
        text
    }

    pub fn signed_in(&self) -> bool {
        self.inner.borrow().signed_in()
    }

    pub fn login(&self) -> String {
        let g = self.inner.borrow();
        if g.signed_in() {
            g.setting_string(&Inner::login_key_for(&g.server), "")
        } else {
            String::new()
        }
    }

    pub fn host_name(&self) -> String {
        self.inner.borrow().host_name()
    }

    pub fn token_url(&self) -> String {
        let g = self.inner.borrow();
        host_token_url(g.kind, &g.server).to_encoded()
    }

    pub fn checking_token(&self) -> bool {
        self.inner.borrow().checking_token
    }

    pub fn checking_link(&self) -> bool {
        self.inner.borrow().checking_link
    }

    pub fn state(&self) -> String {
        self.inner.borrow().state().to_owned()
    }

    pub fn busy(&self) -> bool {
        self.inner.borrow().busy()
    }

    pub fn status_text(&self) -> String {
        self.inner.borrow().status_text()
    }

    pub fn progress_text(&self) -> String {
        self.inner.borrow().progress_text()
    }

    pub fn progress(&self) -> f64 {
        self.inner.borrow().progress()
    }

    pub fn last_pull_text(&self) -> String {
        self.inner.borrow().last_pull_text()
    }

    pub fn head_text(&self) -> String {
        let g = self.inner.borrow();
        let Some(repo) = &g.repo else {
            return String::new();
        };
        let head = repo.head_commit();
        if head.is_empty() {
            String::new()
        } else {
            short_sha(&head).to_owned()
        }
    }

    pub fn head_url(&self) -> String {
        let g = self.inner.borrow();
        let Some(repo) = &g.repo else {
            return String::new();
        };
        let head = repo.head_commit();
        if head.is_empty() {
            return String::new();
        }
        let link = repo.link();
        host_commit_url(g.kind, &g.server, &link.repo, &head).to_encoded()
    }

    pub fn push_known(&self) -> bool {
        let g = self.inner.borrow();
        let repo = g.repo.as_ref().and_then(|r| r.repository());
        repo.is_some_and(|r| r.permissions_known) && g.signed_in()
    }

    pub fn can_push(&self) -> bool {
        self.inner.borrow().can_push()
    }

    pub fn last_error(&self) -> String {
        self.inner.borrow().last_error.clone()
    }

    pub fn last_error_code(&self) -> String {
        self.inner.borrow().last_error_code.clone()
    }

    pub fn last_report(&self) -> Option<GitHubReportView> {
        self.inner.borrow().last_report.clone()
    }

    pub fn changes(&self) -> Vec<GitHubChangeView> {
        self.inner.borrow().changes.clone()
    }

    pub fn change_count(&self) -> i32 {
        self.inner.borrow().changes.len() as i32
    }

    pub fn proposal(&self) -> Option<GitHubProposalView> {
        let g = self.inner.borrow();
        let p = g.repo.as_ref().and_then(|r| r.proposal())?;
        let state_text = if p.state == "merged" {
            tr!("brulion::shell::WorkspaceGitHub", "Merged")
        } else if p.state == "closed" {
            tr!("brulion::shell::WorkspaceGitHub", "Closed")
        } else {
            tr!("brulion::shell::WorkspaceGitHub", "Open")
        };
        Some(GitHubProposalView {
            number: p.number,
            url: p.url.to_encoded(),
            title: p.title.clone(),
            state: p.state.clone(),
            state_text,
            open: p.is_open(),
            files: p.files.len() as i32,
        })
    }

    pub fn app_status(&self) -> Option<GitHubAppStatus> {
        let g = self.inner.borrow();
        g.repo.as_ref()?;
        let state = if g.busy() {
            "syncing"
        } else if g.offline {
            "offline"
        } else if !g.last_error_code.is_empty() {
            "error"
        } else {
            "idle"
        };
        Some(GitHubAppStatus {
            state: state.to_owned(),
            text: g.status_text(),
            icon: "git-branch".to_owned(),
        })
    }

    pub fn auto_commit_minutes(&self) -> i32 {
        self.inner.borrow().auto_commit_minutes()
    }

    pub fn set_auto_commit_minutes(&self, minutes: i32) {
        let (runtime, cancel_h) = {
            let mut g = self.inner.borrow_mut();
            let Some(root) = g.vault_root() else {
                return;
            };
            if minutes == g.auto_commit_minutes() {
                return;
            }
            let clamped = minutes.clamp(0, 24 * 60);
            let key = Self::notebook_key(g.fs.as_ref(), &root, "autoCommit");
            g.settings.set_int(&key, clamped);
            let cancel_h = if minutes <= 0 {
                std::mem::take(&mut g.auto_commit_timer)
            } else {
                0
            };
            g.emit(GitHubEvent::AutoCommitChanged);
            (Rc::clone(&g.runtime), cancel_h)
        };
        if cancel_h != 0 {
            runtime.cancel_timer(cancel_h);
        }
    }

    /// Tests: wait after the last edit in ms instead of the minutes (`0`: back to minutes).
    pub fn set_auto_commit_delay_ms(&self, ms: i64) {
        self.inner.borrow_mut().auto_commit_delay_ms = ms;
    }

    // ---- actions --------------------------------------------------------------------------------

    pub fn pull(&self) {
        start_pull(&self.inner, false);
    }

    pub fn commit(&self, message: &str, leave_out: &[String]) {
        let Some((repo, paths)) = begin_send(&self.inner, "commit", leave_out) else {
            return;
        };
        let weak = Rc::downgrade(&self.inner);
        repo.commit(
            message,
            &paths,
            Box::new(move |report| {
                if let Some(inner) = weak.upgrade() {
                    on_committed(&inner, &report, false);
                }
            }),
        );
    }

    pub fn propose(&self, title: &str, body: &str, leave_out: &[String]) {
        let Some((repo, paths)) = begin_send(&self.inner, "propose", leave_out) else {
            return;
        };
        let weak = Rc::downgrade(&self.inner);
        repo.propose(
            title,
            body,
            &paths,
            Box::new(move |report| {
                if let Some(inner) = weak.upgrade() {
                    on_committed(&inner, &report, true);
                }
            }),
        );
    }

    pub fn cancel(&self) {
        let repo = self.inner.borrow().repo.clone();
        if let Some(repo) = repo {
            repo.cancel();
        }
    }

    pub fn refresh_changes(&self) {
        refresh_changes(&self.inner);
    }

    pub fn refresh_proposal(&self) {
        let repo = {
            let g = self.inner.borrow();
            if g.busy() {
                return;
            }
            let Some(repo) = &g.repo else {
                return;
            };
            if repo.proposal().is_none() {
                return;
            }
            Rc::clone(repo)
        };
        let weak = Rc::downgrade(&self.inner);
        repo.refresh_proposal(Box::new(move |_err, _proposal| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            inner.borrow_mut().emit(GitHubEvent::ChangesChanged);
            refresh_changes(&inner);
        }));
    }

    pub fn forget_proposal(&self) {
        let repo = self.inner.borrow().repo.clone();
        let Some(repo) = repo else {
            return;
        };
        repo.forget_proposal();
        refresh_changes(&self.inner);
        self.inner.borrow_mut().emit(GitHubEvent::ChangesChanged);
    }

    pub fn parse_address(&self, address: &str) -> ParsedAddressView {
        let Some(parsed) = parse_hosted_address(address) else {
            return ParsedAddressView {
                valid: false,
                error: if address.trim().is_empty() {
                    String::new()
                } else {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "This is not the address of a repository."
                    )
                },
                ..ParsedAddressView::default()
            };
        };
        let (branch, folder) = split_ref_path(&parsed.ref_path, &[], parsed.file);
        let hub = parsed.kind == Some(HostKind::GitHub);
        ParsedAddressView {
            valid: true,
            owner: parsed.repo.owner.clone(),
            name: parsed.repo.name.clone(),
            full_name: parsed.repo.full_name(),
            branch,
            folder,
            file: parsed.file,
            server: parsed.server.to_display_string(),
            host_name: if hub {
                "GitHub".to_owned()
            } else {
                url_authority(&parsed.server)
            },
            error: String::new(),
        }
    }

    pub fn link_notebook(&self, address: &str, branch: &str, folder: &str) {
        let notebook = {
            let mut g = self.inner.borrow_mut();
            let Some(root) = g.vault_root() else {
                g.emit(GitHubEvent::LinkFinished {
                    ok: false,
                    message: tr!("brulion::shell::WorkspaceGitHub", "Open a notebook first."),
                });
                return;
            };
            root
        };
        let weak = Rc::downgrade(&self.inner);
        resolve_link(
            &self.inner,
            address,
            branch,
            folder,
            Box::new(move |ok, link, message, empty| {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                if !ok {
                    inner
                        .borrow_mut()
                        .emit(GitHubEvent::LinkFinished { ok: false, message });
                    return;
                }
                {
                    let mut g = inner.borrow_mut();
                    if g.vault_root().as_deref() != Some(notebook.as_str()) {
                        g.emit(GitHubEvent::LinkFinished {
                            ok: false,
                            message: tr!(
                                "brulion::shell::WorkspaceGitHub",
                                "Another notebook was opened meanwhile."
                            ),
                        });
                        return;
                    }
                    g.store_link(&notebook, Some(&link));
                    g.set_error("", "");
                }
                rebuild(&inner);
                inner.borrow_mut().emit(GitHubEvent::LinkFinished {
                    ok: true,
                    message: if empty {
                        tr!(
                            "brulion::shell::WorkspaceGitHub",
                            "Linked. The repository is empty: your first commit fills it."
                        )
                    } else {
                        tr!(
                            "brulion::shell::WorkspaceGitHub",
                            "Linked. Brulion now gets the newest version."
                        )
                    },
                });
            }),
        );
    }

    pub fn unlink(&self) {
        let repo = {
            let mut g = self.inner.borrow_mut();
            let Some(root) = g.vault_root() else {
                return;
            };
            g.store_link(&root, None);
            g.set_error("", "");
            g.last_report = None;
            g.repo.clone()
        };
        if let Some(repo) = repo {
            repo.reset_state();
        }
        rebuild(&self.inner);
    }

    pub fn save_token(&self, raw_token: &str, address: &str) {
        let token = raw_token.trim().to_owned();
        let problem = token_problem(&token);
        if !problem.is_empty() {
            self.inner.borrow_mut().emit(GitHubEvent::TokenChecked {
                ok: false,
                message: problem,
            });
            return;
        }
        let parsed = if address.trim().is_empty() {
            None
        } else {
            parse_hosted_address(address)
        };
        let (same_as_current, cur_kind, cur_server) = {
            let g = self.inner.borrow();
            let same = match &parsed {
                None => true,
                Some(p) => p.server == g.server && p.kind.is_none_or(|k| k == g.kind),
            };
            (same, g.kind, g.server.clone())
        };
        if same_as_current {
            check_token(&self.inner, cur_kind, cur_server, token);
            return;
        }
        let parsed = parsed.expect("same_as_current is true when parsed is None");
        if let Some(kind) = parsed.kind {
            check_token(&self.inner, kind, parsed.server, token);
            return;
        }
        detect_and_check(&self.inner, parsed.server, token);
    }

    pub fn account_for(&self, address: &str) -> Option<AccountInfoView> {
        let parsed = parse_hosted_address(address)?;
        let g = self.inner.borrow();
        let hub = parsed.kind == Some(HostKind::GitHub);
        let signed_in = !g.token_file.is_empty()
            && !g.secrets.read(&g.token_file_for(&parsed.server)).is_empty();
        let login = if signed_in {
            g.setting_string(&Inner::login_key_for(&parsed.server), "")
        } else {
            String::new()
        };
        let token_url = parsed
            .kind
            .map(|k| host_token_url(k, &parsed.server).to_encoded())
            .unwrap_or_default();
        Some(AccountInfoView {
            host_name: if hub {
                "GitHub".to_owned()
            } else {
                url_authority(&parsed.server)
            },
            signed_in,
            login,
            token_url,
        })
    }

    pub fn forget_token(&self) {
        let client = {
            let mut g = self.inner.borrow_mut();
            g.token_check += 1;
            if std::mem::replace(&mut g.checking_token, false) {
                g.emit(GitHubEvent::CheckingChanged);
            }
            if !g.token_file.is_empty() {
                let file = g.token_file_for(&g.server);
                let _ = g.secrets.write(&file, "");
            }
            g.token.clear();
            let login_key = Inner::login_key_for(&g.server);
            g.settings.set_string(&login_key, "");
            g.emit(GitHubEvent::AccountChanged);
            g.emit(GitHubEvent::StatusChanged);
            g.client.clone()
        };
        if let Some(client) = client {
            client.set_token("");
        }
    }

    pub fn open_repository(&self, address: &str, branch: &str, folder: &str, local_folder: &str) {
        let chosen = clean_path(local_folder.trim());
        let address_owned = address.to_owned();
        let weak = Rc::downgrade(&self.inner);
        resolve_link(
            &self.inner,
            address,
            branch,
            folder,
            Box::new(move |ok, link, message, _empty| {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                if !ok {
                    inner
                        .borrow_mut()
                        .emit(GitHubEvent::PrepareFailed { message });
                    return;
                }
                let mut g = inner.borrow_mut();
                let use_suggested = chosen.is_empty() || chosen == ".";
                let mut path = if use_suggested {
                    g.suggested_folder(&address_owned, &link.folder)
                } else {
                    chosen
                };
                if path.is_empty() {
                    g.emit(GitHubEvent::PrepareFailed {
                        message: tr!(
                            "brulion::shell::WorkspaceGitHub",
                            "Choose a folder for the notebook."
                        ),
                    });
                    return;
                }
                // A folder of the app's storage taken by another link (or by notes of its own):
                // the next free name. One the user chose is used as it is.
                if use_suggested {
                    let base = path.clone();
                    for n in 2..100 {
                        let stored = g.stored_link(&path);
                        let empty = !g.fs.metadata(&path).is_some_and(|m| m.exists())
                            || g.fs.read_dir(&path).is_ok_and(|entries| entries.is_empty());
                        if stored.as_ref() == Some(&link) || (stored.is_none() && empty) {
                            break;
                        }
                        path = format!("{base} {n}");
                    }
                }
                g.store_link(&path, Some(&link));
                g.emit(GitHubEvent::NotebookPrepared { path });
            }),
        );
    }

    pub fn suggested_folder(&self, address: &str, folder: &str) -> String {
        self.inner.borrow().suggested_folder(address, folder)
    }

    pub fn default_commit_message(&self, count: i32) -> String {
        default_commit_message(count)
    }

    pub fn default_proposal_title(&self, count: i32) -> String {
        tr!("brulion::shell::WorkspaceGitHub", "Changes to %n note(s)")
            .replace("%n", &count.max(1).to_string())
    }

    pub fn error_text(&self, code: &str, message: &str, reset_at: i64, retry_after: i32) -> String {
        self.inner
            .borrow()
            .error_text(code, message, reset_at, retry_after)
    }

    pub fn problem_text(&self, code: &str) -> String {
        problem_text(code)
    }

    /// Settings key for one notebook value (`"repository"`, `"branch"`, `"folder"`, `"path"`, ...).
    pub fn notebook_key(fs: &dyn VaultFs, notebook_path: &str, name: &str) -> String {
        format!(
            "github/notebooks/{}/{name}",
            Vault::id_for_path(fs, notebook_path)
        )
    }
}

// -------------------------------------------------------------------------------------------------
// Internal helpers

impl Inner {
    fn emit(&mut self, event: GitHubEvent) {
        self.events.push(event);
    }

    fn http_client(&self) -> Rc<dyn Http> {
        if let Some(http) = &self.http {
            Rc::clone(http)
        } else {
            Rc::new(NoHttp::new(Rc::clone(&self.runtime))) as Rc<dyn Http>
        }
    }

    fn vault_root(&self) -> Option<String> {
        self.vault
            .as_ref()
            .map(|v| v.borrow().root_path().to_owned())
    }

    fn now(&self) -> SyncTime {
        match &self.clock {
            Some(c) => c(),
            None => self.runtime.now(),
        }
    }

    fn effective_clock(&self) -> Rc<dyn Fn() -> SyncTime> {
        match &self.clock {
            Some(c) => Rc::clone(c),
            None => {
                let rt = Rc::clone(&self.runtime);
                Rc::new(move || rt.now())
            }
        }
    }

    fn signed_in(&self) -> bool {
        !self.token.is_empty()
    }

    fn busy(&self) -> bool {
        !self.operation.is_empty()
    }

    fn setting_string(&self, key: &str, fallback: &str) -> String {
        self.settings.get_string(key, fallback)
    }

    fn token_file_for(&self, server: &Url) -> String {
        if server.host() == WEB_HOST {
            return self.token_file.clone();
        }
        let port = if server.port() > 0 {
            format!("-{}", server.port())
        } else {
            String::new()
        };
        format!(
            "{}-{}",
            self.token_file,
            paths::sanitize_file_name(&format!("{}{port}", server.host()))
        )
    }

    fn login_key_for(server: &Url) -> String {
        if server.host() == WEB_HOST {
            LOGIN_KEY.to_owned()
        } else {
            format!("{LOGIN_KEY}/{}", url_authority(server))
        }
    }

    fn stored_server(&self, notebook_path: &str) -> (HostKind, Url) {
        let server_text = self
            .setting_string(
                &WorkspaceGitHub::notebook_key(self.fs.as_ref(), notebook_path, "server"),
                "",
            )
            .trim()
            .to_owned();
        let host = self.setting_string(
            &WorkspaceGitHub::notebook_key(self.fs.as_ref(), notebook_path, "host"),
            "",
        );
        let server = Url::new(&server_text);
        if !server.is_valid() || server.host().is_empty() || host.is_empty() {
            return (HostKind::GitHub, Url::new("https://github.com"));
        }
        let kind = if host == "gitlab" {
            HostKind::GitLab
        } else {
            HostKind::Forgejo
        };
        (kind, server)
    }

    fn stored_link(&self, notebook_path: &str) -> Option<RepoLink> {
        let repository = self
            .setting_string(
                &WorkspaceGitHub::notebook_key(self.fs.as_ref(), notebook_path, "repository"),
                "",
            )
            .trim()
            .to_owned();
        let slash = repository.find('/')?;
        if slash == 0 {
            return None;
        }
        let link = RepoLink {
            repo: RepoId::new(&repository[..slash], &repository[slash + 1..]),
            branch: self
                .setting_string(
                    &WorkspaceGitHub::notebook_key(self.fs.as_ref(), notebook_path, "branch"),
                    "",
                )
                .trim()
                .to_owned(),
            folder: self
                .setting_string(
                    &WorkspaceGitHub::notebook_key(self.fs.as_ref(), notebook_path, "folder"),
                    "",
                )
                .trim()
                .to_owned(),
        };
        if !link.is_valid() {
            return None;
        }
        let valid_name = if self.stored_server(notebook_path).0 == HostKind::GitHub {
            is_valid_owner(&link.repo.owner) && is_valid_repo_name(&link.repo.name)
        } else {
            normalize_folder(&link.repo.full_name()).is_some()
        };
        if !valid_name {
            return None;
        }
        Some(link)
    }

    fn store_link(&self, notebook_path: &str, link: Option<&RepoLink>) {
        let fs = self.fs.as_ref();
        self.settings.set_string(
            &WorkspaceGitHub::notebook_key(fs, notebook_path, "repository"),
            &link.map_or_else(String::new, |l| l.repo.full_name()),
        );
        self.settings.set_string(
            &WorkspaceGitHub::notebook_key(fs, notebook_path, "branch"),
            link.map_or("", |l| l.branch.as_str()),
        );
        self.settings.set_string(
            &WorkspaceGitHub::notebook_key(fs, notebook_path, "folder"),
            link.map_or("", |l| l.folder.as_str()),
        );
        self.settings.set_string(
            &WorkspaceGitHub::notebook_key(fs, notebook_path, "path"),
            &if link.is_some() {
                clean_path(notebook_path)
            } else {
                String::new()
            },
        );
        let other = link.is_some() && self.kind != HostKind::GitHub;
        self.settings.set_string(
            &WorkspaceGitHub::notebook_key(fs, notebook_path, "server"),
            &if other {
                self.server.to_display_string()
            } else {
                String::new()
            },
        );
        self.settings.set_string(
            &WorkspaceGitHub::notebook_key(fs, notebook_path, "host"),
            if other {
                if self.kind == HostKind::GitLab {
                    "gitlab"
                } else {
                    "forgejo"
                }
            } else {
                ""
            },
        );
    }

    fn ensure_client(&mut self) -> Rc<dyn RepoHost> {
        if let Some(client) = &self.client {
            return Rc::clone(client);
        }
        let http = self.http_client();
        let post = post_from_runtime(&self.runtime);
        let (client, hub) = make_client(self.kind, http, post, &self.server, self.browser);
        client.set_token(&self.token);
        self.client = Some(Rc::clone(&client));
        self.github_client = hub;
        client
    }

    fn host_name(&self) -> String {
        if self.kind == HostKind::GitHub {
            return "GitHub".to_owned();
        }
        if self.server.port() > 0 {
            format!("{}:{}", self.server.host(), self.server.port())
        } else {
            self.server.host()
        }
    }

    fn state(&self) -> &'static str {
        if self.repo.is_none() {
            return "disabled";
        }
        match self.operation.as_str() {
            "pull" => "pulling",
            "commit" => "committing",
            "propose" => "proposing",
            _ if self.offline => "offline",
            _ if !self.last_error_code.is_empty() => "error",
            _ => "idle",
        }
    }

    fn progress_text(&self) -> String {
        if self.operation.is_empty() {
            return String::new();
        }
        if self.phase == "download" && self.total > 0 {
            return tr!(
                "brulion::shell::WorkspaceGitHub",
                "Downloading %1 of %2…",
                (self.done + 1).min(self.total),
                self.total
            );
        }
        if self.phase == "upload" && self.total > 0 {
            return tr!(
                "brulion::shell::WorkspaceGitHub",
                "Uploading %1 of %2…",
                (self.done + 1).min(self.total),
                self.total
            );
        }
        if self.phase == "tree" {
            return tr!("brulion::shell::WorkspaceGitHub", "Comparing the files…");
        }
        if self.phase == "fork" {
            return tr!(
                "brulion::shell::WorkspaceGitHub",
                "Preparing your copy of the repository…"
            );
        }
        if self.phase == "proposal" {
            return tr!(
                "brulion::shell::WorkspaceGitHub",
                "Opening the pull request…"
            );
        }
        if self.phase == "commit" {
            return if self.operation == "propose" {
                tr!("brulion::shell::WorkspaceGitHub", "Writing the proposal…")
            } else {
                tr!("brulion::shell::WorkspaceGitHub", "Committing…")
            };
        }
        if self.operation == "pull" {
            tr!(
                "brulion::shell::WorkspaceGitHub",
                "Getting the newest version from the repository…"
            )
        } else if self.operation == "commit" {
            tr!("brulion::shell::WorkspaceGitHub", "Committing…")
        } else {
            tr!("brulion::shell::WorkspaceGitHub", "Proposing the changes…")
        }
    }

    fn progress(&self) -> f64 {
        if self.operation.is_empty()
            || self.total <= 0
            || (self.phase != "download" && self.phase != "upload")
        {
            return -1.0;
        }
        (f64::from(self.done) / f64::from(self.total)).clamp(0.0, 1.0)
    }

    fn human_ms(&self, ms: i64) -> String {
        if ms <= 0 {
            return String::new();
        }
        let local = self.runtime.local_time_of(ms);
        let today = self.now().local;
        format_human_iso(Some(&local), Some(&today), &self.language)
    }

    fn last_pull_text(&self) -> String {
        let ms = self.repo.as_ref().map_or(0, |r| r.last_pull_ms());
        self.human_ms(ms)
    }

    fn can_push(&self) -> bool {
        let repo = self.repo.as_ref().and_then(|r| r.repository());
        self.signed_in() && repo.is_none_or(|r| !r.permissions_known || (r.can_push && !r.archived))
    }

    fn status_text(&self) -> String {
        let Some(repo) = &self.repo else {
            return String::new();
        };
        if self.busy() {
            return self.progress_text();
        }
        if self.offline {
            return tr!(
                "brulion::shell::WorkspaceGitHub",
                "Offline — Brulion checks the repository again later"
            );
        }
        if !self.last_error_code.is_empty() {
            return self.last_error.clone();
        }
        if !repo.has_pulled() && repo.last_pull_ms() <= 0 {
            return tr!(
                "brulion::shell::WorkspaceGitHub",
                "Not downloaded from the repository yet"
            );
        }
        let when = self.last_pull_text();
        let changes = self.changes.len() as i32;
        if changes > 0 {
            return if when.is_empty() {
                tr!(
                    "brulion::shell::WorkspaceGitHub",
                    "%n change(s) not in the repository yet"
                )
                .replace("%n", &changes.to_string())
            } else {
                tr!(
                    "brulion::shell::WorkspaceGitHub",
                    "%n change(s) not in the repository yet · checked %1",
                    when
                )
                .replace("%n", &changes.to_string())
            };
        }
        if when.is_empty() {
            tr!(
                "brulion::shell::WorkspaceGitHub",
                "The same as in the repository"
            )
        } else {
            tr!(
                "brulion::shell::WorkspaceGitHub",
                "The same as in the repository · checked %1",
                when
            )
        }
    }

    fn auto_commit_minutes(&self) -> i32 {
        let Some(root) = self.vault_root() else {
            return 0;
        };
        let key = WorkspaceGitHub::notebook_key(self.fs.as_ref(), &root, "autoCommit");
        self.settings.get_int(&key, 0).clamp(0, 24 * 60)
    }

    fn set_error(&mut self, code: &str, text: &str) {
        self.last_error_code = code.to_owned();
        self.last_error = text.to_owned();
    }

    fn suggested_folder(&self, address: &str, folder: &str) -> String {
        let Some(parsed) = parse_hosted_address(address) else {
            return String::new();
        };
        if self.notebooks_root.is_empty() {
            return String::new();
        }
        let mut inner = normalize_folder(folder).unwrap_or_default();
        if inner.is_empty() && !parsed.ref_path.is_empty() {
            inner = split_ref_path(&parsed.ref_path, &[], parsed.file).1;
        }
        let mut name = parsed.repo.name.clone();
        if !inner.is_empty() {
            name.push_str(" – ");
            name.push_str(paths::basename(&inner));
        }
        name = paths::sanitize_file_name(&name);
        if name.is_empty() {
            name = parsed.repo.name;
        }
        clean_path(&format!(
            "{}/{}/{}",
            self.notebooks_root, parsed.repo.owner, name
        ))
    }

    fn error_text(&self, code: &str, message: &str, reset_at: i64, retry_after: i32) -> String {
        let host = self.host_name();
        match code {
            "auth" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "%1 did not accept the token. Make a new one and save it again.",
                host
            ),
            "forbidden" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "The token may not do this here. A classic token needs the “repo” scope (“public_repo” for public repositories); a fine-grained one, access to this repository's contents and pull requests."
            ),
            "rate-limited" => {
                if reset_at > 0 {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "The limit of requests of %1 is used up until %2. With a token the limit is much higher.",
                        host,
                        self.human_ms(reset_at)
                    )
                } else if retry_after > 0 {
                    let mins = ((retry_after + 59) / 60).max(1);
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "%1 asks to wait a moment: try again in %n minute(s).",
                        host
                    )
                    .replace("%n", &mins.to_string())
                } else {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "The limit of requests of %1 is used up for now. With a token the limit is much higher.",
                        host
                    )
                }
            }
            "not-found" => {
                if self.signed_in() {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "The repository, branch or folder was not found on %1 — or the token cannot see it.",
                        host
                    )
                } else {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "The repository, branch or folder was not found on %1. A private repository needs a token.",
                        host
                    )
                }
            }
            "not-fast-forward" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "The branch changed in the repository meanwhile. Try again."
            ),
            "validation" | "conflict" => {
                if message.is_empty() {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "%1 refused the request.",
                        host
                    )
                } else {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "%1 refused the request: %2",
                        host,
                        message
                    )
                }
            }
            "server" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "%1 reported an error. Try again later.",
                host
            ),
            "network" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "Cannot reach %1. Check the connection.",
                host
            ),
            "timeout" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "%1 did not answer in time.",
                host
            ),
            "parse" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "%1 sent an answer Brulion does not understand.",
                host
            ),
            "integrity" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "A file was damaged on the way and was not saved. Try again."
            ),
            "too-large" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "This folder has more files than %1 lists at once. Choose a smaller folder.",
                host
            ),
            "cancelled" => tr!("brulion::shell::WorkspaceGitHub", "Stopped."),
            "busy" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "Another operation with the repository is running."
            ),
            "not-linked" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "This notebook is not linked to a repository."
            ),
            "vault-unavailable" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "The notebook folder is not available (an unmounted card or drive?)."
            ),
            "remote-empty" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "The folder in the repository has no files any more, although it had notes: nothing was removed here. Check the branch and the folder, or link the notebook again."
            ),
            "conflicts" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "Merge the conflicting notes first (the sync center's Conflicts tab), then commit."
            ),
            "pull-incomplete" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "Some files could not be brought up to date. Get the newest version again first."
            ),
            "local-empty" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "The notes downloaded from the repository are all gone from this device, so nothing was committed (is the notebook's storage missing?)."
            ),
            "no-token" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "Committing and proposing changes need a token: save one in the settings below."
            ),
            "read-only" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "Your token may not write to this repository: propose the changes instead."
            ),
            "proposal-moved" => tr!(
                "brulion::shell::WorkspaceGitHub",
                "Someone else changed the proposal on GitHub. Open it there, or start a new one."
            ),
            _ => {
                if message.is_empty() {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "Something went wrong with %1.",
                        host
                    )
                } else {
                    message.to_owned()
                }
            }
        }
    }

    fn link_error_text(&self, error: &GitHubError) -> String {
        self.error_text(
            error_code_name(error.code),
            &error.message,
            error.reset_at,
            error.retry_after_seconds,
        )
    }
}

fn make_client(
    kind: HostKind,
    http: Rc<dyn Http>,
    post: brulion_sync::Post,
    server: &Url,
    browser: bool,
) -> (Rc<dyn RepoHost>, Option<Rc<GitHubClient>>) {
    match kind {
        HostKind::Forgejo => (
            Rc::new(ForgejoClient::create(http, post, server)) as Rc<dyn RepoHost>,
            None,
        ),
        HostKind::GitLab => (
            Rc::new(GitLabClient::create(http, post, server)) as Rc<dyn RepoHost>,
            None,
        ),
        HostKind::GitHub => {
            let hub = Rc::new(GitHubClient::new(http, post));
            hub.set_browser(browser);
            let host = Rc::clone(&hub) as Rc<dyn RepoHost>;
            (host, Some(hub))
        }
    }
}

fn default_commit_message(count: i32) -> String {
    tr!(
        "brulion::shell::WorkspaceGitHub",
        "Update %n note(s) from Brulion"
    )
    .replace("%n", &count.max(1).to_string())
}

fn kind_text(kind: &str) -> String {
    if kind == "added" {
        tr!("brulion::shell::WorkspaceGitHub", "New")
    } else if kind == "deleted" {
        tr!("brulion::shell::WorkspaceGitHub", "Removed")
    } else {
        tr!("brulion::shell::WorkspaceGitHub", "Changed")
    }
}

fn problem_text(code: &str) -> String {
    match code {
        "too-large" => tr!(
            "brulion::shell::WorkspaceGitHub",
            "Too large (over 50 MB): left in the repository."
        ),
        "lfs" => tr!(
            "brulion::shell::WorkspaceGitHub",
            "Kept in Git LFS: Brulion does not download it."
        ),
        "symlink" => tr!(
            "brulion::shell::WorkspaceGitHub",
            "A symbolic link: left in the repository."
        ),
        "submodule" => tr!(
            "brulion::shell::WorkspaceGitHub",
            "Another repository (a submodule): left in the repository."
        ),
        "case-clash" => tr!(
            "brulion::shell::WorkspaceGitHub",
            "Another file has the same name in other letter case: left in the repository."
        ),
        "name" => tr!(
            "brulion::shell::WorkspaceGitHub",
            "Two files whose names differ only in how their letters are encoded: one is left in the repository."
        ),
        "download-failed" => tr!(
            "brulion::shell::WorkspaceGitHub",
            "Could not be downloaded; tried again next time."
        ),
        "integrity" => tr!(
            "brulion::shell::WorkspaceGitHub",
            "Damaged on the way; downloaded again next time."
        ),
        "read-failed" => tr!(
            "brulion::shell::WorkspaceGitHub",
            "Could not be read on this device."
        ),
        "write-failed" => tr!(
            "brulion::shell::WorkspaceGitHub",
            "Could not be saved on this device."
        ),
        "changed-meanwhile" => tr!(
            "brulion::shell::WorkspaceGitHub",
            "Changed here meanwhile; merged next time."
        ),
        "conflict-copy-failed" => {
            tr!(
                "brulion::shell::WorkspaceGitHub",
                "The repository's version could not be saved beside it."
            )
        }
        _ => code.to_owned(),
    }
}

fn problem_views(list: &[FileProblem]) -> Vec<GitHubProblemView> {
    list.iter()
        .map(|p| GitHubProblemView {
            path: p.path.clone(),
            title: title_of(&p.path),
            code: p.code.clone(),
            text: problem_text(&p.code),
            message: p.message.clone(),
        })
        .collect()
}

fn token_problem(token: &str) -> String {
    if token.is_empty() {
        return tr!("brulion::shell::WorkspaceGitHub", "Paste the token first.");
    }
    if token.contains(' ') || token.encode_utf16().count() > 255 {
        return tr!(
            "brulion::shell::WorkspaceGitHub",
            "This does not look like an access token."
        );
    }
    String::new()
}

fn signed_in_text(kind: HostKind, server: &Url, user: &User) -> String {
    let handle = format!("@{}", user.login);
    let mut message = if kind == HostKind::GitHub {
        tr!(
            "brulion::shell::WorkspaceGitHub",
            "Signed in to GitHub as %1.",
            handle
        )
    } else {
        tr!(
            "brulion::shell::WorkspaceGitHub",
            "Signed in as %1 (%2).",
            handle,
            url_authority(server)
        )
    };
    if user.scopes_known
        && !user.scopes.iter().any(|s| s == "repo")
        && !user.scopes.iter().any(|s| s == "public_repo")
    {
        message.push(' ');
        message.push_str(&tr!(
            "brulion::shell::WorkspaceGitHub",
            "This token has neither the “repo” nor the “public_repo” scope: it can only read."
        ));
    }
    message
}

fn use_server(inner: &Rc<RefCell<Inner>>, kind: HostKind, server: Url) {
    let (repo, client, hub) = {
        let mut g = inner.borrow_mut();
        if kind == g.kind && server == g.server {
            return;
        }
        let repo = g.repo.take();
        let client = g.client.take();
        let hub = g.github_client.take();
        g.kind = kind;
        g.server = server;
        g.token = if g.token_file.is_empty() {
            String::new()
        } else {
            let file = g.token_file_for(&g.server);
            g.secrets.read(&file)
        };
        g.emit(GitHubEvent::AccountChanged);
        (repo, client, hub)
    };
    drop(repo);
    drop(client);
    drop(hub);
}

fn start_pull_timer(inner: &Rc<RefCell<Inner>>) {
    let (runtime, old) = {
        let mut g = inner.borrow_mut();
        if !g.automatic || g.repo.is_none() {
            return;
        }
        (Rc::clone(&g.runtime), std::mem::take(&mut g.pull_timer))
    };
    if old != 0 {
        runtime.cancel_timer(old);
    }
    let weak = Rc::downgrade(inner);
    let handle = runtime.start_timer(
        PULL_INTERVAL_MS,
        Box::new(move || {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let (should_pull, keep_running) = {
                let mut g = inner.borrow_mut();
                g.pull_timer = 0;
                let keep = g.automatic && g.repo.is_some();
                let pull = keep && g.app_active && g.repo.as_ref().is_some_and(|r| !r.busy());
                (pull, keep)
            };
            if keep_running {
                start_pull_timer(&inner);
            }
            if should_pull {
                start_pull(&inner, true);
            }
        }),
    );
    inner.borrow_mut().pull_timer = handle;
}

fn start_start_timer(inner: &Rc<RefCell<Inner>>) {
    let (runtime, old) = {
        let mut g = inner.borrow_mut();
        if !g.automatic || g.repo.is_none() {
            return;
        }
        (Rc::clone(&g.runtime), std::mem::take(&mut g.start_timer))
    };
    if old != 0 {
        runtime.cancel_timer(old);
    }
    let weak = Rc::downgrade(inner);
    let handle = runtime.start_timer(
        START_DELAY_MS,
        Box::new(move || {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let should_pull = {
                let mut g = inner.borrow_mut();
                g.start_timer = 0;
                g.repo.as_ref().is_some_and(|r| !r.busy())
            };
            if should_pull {
                start_pull(&inner, true);
            }
        }),
    );
    inner.borrow_mut().start_timer = handle;
}

fn schedule_changes(inner: &Rc<RefCell<Inner>>) {
    let (runtime, old_changes, old_auto, auto_delay) = {
        let mut g = inner.borrow_mut();
        if g.repo.is_none() {
            return;
        }
        let old_changes = std::mem::take(&mut g.changes_timer);
        let minutes = g.auto_commit_minutes();
        let (old_auto, auto_delay) = if minutes > 0 {
            let delay = if g.auto_commit_delay_ms > 0 {
                g.auto_commit_delay_ms
            } else {
                i64::from(minutes) * 60 * 1000
            };
            (std::mem::take(&mut g.auto_commit_timer), Some(delay))
        } else {
            (0, None)
        };
        (Rc::clone(&g.runtime), old_changes, old_auto, auto_delay)
    };
    if old_changes != 0 {
        runtime.cancel_timer(old_changes);
    }
    if old_auto != 0 {
        runtime.cancel_timer(old_auto);
    }
    let weak = Rc::downgrade(inner);
    let changes_h = runtime.start_timer(
        700,
        Box::new(move || {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            inner.borrow_mut().changes_timer = 0;
            refresh_changes(&inner);
        }),
    );
    inner.borrow_mut().changes_timer = changes_h;

    if let Some(delay) = auto_delay {
        schedule_auto_commit(inner, delay);
    }
}

fn schedule_auto_commit(inner: &Rc<RefCell<Inner>>, delay_ms: i64) {
    let (runtime, old) = {
        let mut g = inner.borrow_mut();
        (
            Rc::clone(&g.runtime),
            std::mem::take(&mut g.auto_commit_timer),
        )
    };
    if old != 0 {
        runtime.cancel_timer(old);
    }
    let weak = Rc::downgrade(inner);
    let handle = runtime.start_timer(
        delay_ms,
        Box::new(move || {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            inner.borrow_mut().auto_commit_timer = 0;
            auto_commit(&inner);
        }),
    );
    inner.borrow_mut().auto_commit_timer = handle;
}

fn auto_commit(inner: &Rc<RefCell<Inner>>) {
    let decision = {
        let g = inner.borrow();
        if g.repo.is_none() || g.auto_commit_minutes() <= 0 || !g.can_push() {
            return;
        }
        if g.busy() || g.changes_timer != 0 {
            let delay = if g.auto_commit_delay_ms > 0 {
                g.auto_commit_delay_ms
            } else {
                60 * 1000
            };
            Err(delay)
        } else {
            let count = g.changes.len() as i32;
            Ok(count)
        }
    };
    match decision {
        Err(delay) => schedule_auto_commit(inner, delay),
        Ok(count) if count > 0 => {
            let message = default_commit_message(count);
            let Some((repo, paths)) = begin_send(inner, "commit", &[]) else {
                return;
            };
            let weak = Rc::downgrade(inner);
            repo.commit(
                &message,
                &paths,
                Box::new(move |report| {
                    if let Some(inner) = weak.upgrade() {
                        on_committed(&inner, &report, false);
                    }
                }),
            );
        }
        Ok(_) => {}
    }
}

fn rebuild(inner: &Rc<RefCell<Inner>>) {
    let (link, kind, server, already_same) = {
        let g = inner.borrow();
        let root = g.vault_root();
        let link = root.as_deref().and_then(|r| g.stored_link(r));
        let (kind, server) = g.stored_server(if link.is_some() {
            root.as_deref().unwrap_or("")
        } else {
            ""
        });
        let same = match (&g.repo, &link) {
            (Some(repo), Some(l)) => repo.link() == *l && kind == g.kind && server == g.server,
            _ => false,
        };
        (link, kind, server, same)
    };
    if already_same {
        return;
    }
    use_server(inner, kind, server);
    let (runtime, old_pull, old_start, old_repo, start_auto) = {
        let mut g = inner.borrow_mut();
        let old_repo = g.repo.take();
        g.operation.clear();
        let old_pull = std::mem::take(&mut g.pull_timer);
        let old_start = std::mem::take(&mut g.start_timer);
        let runtime = Rc::clone(&g.runtime);
        let mut start_auto = false;

        if let (Some(link), Some(vault), Some(store)) = (link, g.vault.clone(), g.store.clone()) {
            let client = g.ensure_client();
            let rt_for_after = Rc::clone(&g.runtime);
            let env = RepoSyncEnv {
                post: post_from_runtime(&g.runtime),
                post_after: Rc::new(move |ms, task| {
                    let _ = rt_for_after.start_timer(i64::from(ms), task);
                }),
                clock: g.effective_clock(),
                monotonic: monotonic_from_runtime(&g.runtime),
            };
            let repo = Rc::new(RepoSync::new(&vault, &client, &store, env));
            repo.set_link(&link);
            let weak_progress = Rc::downgrade(inner);
            repo.on_progress(Box::new(move |phase, done, total| {
                if let Some(inner) = weak_progress.upgrade() {
                    let mut g = inner.borrow_mut();
                    g.phase = phase.to_owned();
                    g.done = done;
                    g.total = total;
                    g.emit(GitHubEvent::StatusChanged);
                }
            }));
            let weak_state = Rc::downgrade(inner);
            repo.on_state_changed(Box::new(move || {
                if let Some(inner) = weak_state.upgrade() {
                    inner.borrow_mut().emit(GitHubEvent::StatusChanged);
                    schedule_changes(&inner);
                }
            }));
            g.repo = Some(repo);
            start_auto = g.automatic;
        }
        g.changes.clear();
        g.emit(GitHubEvent::LinkChanged);
        g.emit(GitHubEvent::StatusChanged);
        (runtime, old_pull, old_start, old_repo, start_auto)
    };
    if old_pull != 0 {
        runtime.cancel_timer(old_pull);
    }
    if old_start != 0 {
        runtime.cancel_timer(old_start);
    }
    drop(old_repo);
    if start_auto {
        start_start_timer(inner);
        start_pull_timer(inner);
    }
    refresh_changes(inner);
}

fn refresh_changes(inner: &Rc<RefCell<Inner>>) {
    let repo = inner.borrow().repo.clone();
    let list: Vec<GitHubChangeView> = match repo {
        Some(repo) => repo
            .local_changes()
            .into_iter()
            .map(|change| {
                let kind = change_kind_name(change.kind);
                GitHubChangeView {
                    title: title_of(&change.path),
                    path: change.path,
                    kind: kind.to_owned(),
                    kind_text: kind_text(kind),
                    proposed: change.proposed,
                }
            })
            .collect(),
        None => Vec::new(),
    };
    let mut g = inner.borrow_mut();
    if list == g.changes {
        return;
    }
    g.changes = list;
    g.emit(GitHubEvent::ChangesChanged);
    g.emit(GitHubEvent::StatusChanged);
}

fn start_pull(inner: &Rc<RefCell<Inner>>, automatic: bool) {
    let repo = {
        let mut g = inner.borrow_mut();
        if g.busy() {
            return;
        }
        let Some(repo) = g.repo.clone() else {
            return;
        };
        g.operation = "pull".to_owned();
        g.phase.clear();
        g.done = 0;
        g.total = 0;
        g.emit(GitHubEvent::StatusChanged);
        repo
    };
    let weak = Rc::downgrade(inner);
    repo.pull(Box::new(move |report| {
        if let Some(inner) = weak.upgrade() {
            on_pulled(&inner, &report, automatic);
        }
    }));
}

fn on_pulled(inner: &Rc<RefCell<Inner>>, report: &PullReport, automatic: bool) {
    let finish_event = {
        let mut g = inner.borrow_mut();
        g.operation.clear();
        g.phase.clear();
        let code = if !report.refused.is_empty() {
            report.refused.clone()
        } else {
            error_code_name(report.error.code).to_owned()
        };
        g.offline =
            report.error.code == ErrorCode::Network || report.error.code == ErrorCode::Timeout;
        if g.offline || code.is_empty() {
            g.set_error("", "");
        } else {
            let text = g.error_text(
                &code,
                &report.error.message,
                report.error.reset_at,
                report.error.retry_after_seconds,
            );
            g.set_error(&code, &text);
        }
        let skipped = problem_views(&report.skipped);
        let errors = problem_views(&report.errors);
        let mut text = String::new();
        if code.is_empty() {
            let mut parts: Vec<String> = Vec::new();
            if report.downloaded > 0 {
                parts.push(
                    tr!("brulion::shell::WorkspaceGitHub", "%n file(s) downloaded")
                        .replace("%n", &report.downloaded.to_string()),
                );
            }
            if report.deleted_local > 0 {
                parts.push(
                    tr!("brulion::shell::WorkspaceGitHub", "%n removed")
                        .replace("%n", &report.deleted_local.to_string()),
                );
            }
            if report.renamed > 0 {
                parts.push(
                    tr!("brulion::shell::WorkspaceGitHub", "%n renamed")
                        .replace("%n", &report.renamed.to_string()),
                );
            }
            if report.merged > 0 {
                parts.push(
                    tr!("brulion::shell::WorkspaceGitHub", "%n merged")
                        .replace("%n", &report.merged.to_string()),
                );
            }
            if !report.conflicts.is_empty() {
                parts.push(
                    tr!("brulion::shell::WorkspaceGitHub", "%n with conflicts")
                        .replace("%n", &report.conflicts.len().to_string()),
                );
            }
            if !errors.is_empty() {
                parts.push(
                    tr!("brulion::shell::WorkspaceGitHub", "%n failed")
                        .replace("%n", &errors.len().to_string()),
                );
            }
            text = if parts.is_empty() {
                tr!(
                    "brulion::shell::WorkspaceGitHub",
                    "No changes in the repository"
                )
            } else {
                parts.join(", ")
            };
        }
        let report_text = if code.is_empty() {
            text.clone()
        } else {
            g.last_error.clone()
        };
        g.last_report = Some(GitHubReportView {
            operation: "pull".to_owned(),
            text: report_text,
            downloaded: report.downloaded,
            deleted_local: report.deleted_local,
            renamed: report.renamed,
            merged: report.merged,
            kept: report.kept,
            conflicts: report.conflicts.len() as i32,
            skipped,
            errors,
            folder_missing: report.folder_missing,
            empty_repository: report.empty_repository,
            committed: 0,
            commit: String::new(),
            commit_url: String::new(),
        });

        let finish_event = if !code.is_empty() {
            if !automatic || !g.offline {
                let message = if g.offline {
                    g.error_text(&code, "", 0, -1)
                } else {
                    g.last_error.clone()
                };
                Some(GitHubEvent::OperationFinished {
                    operation: "pull".to_owned(),
                    ok: false,
                    message,
                    tone: "error".to_owned(),
                })
            } else {
                None
            }
        } else if !report.conflicts.is_empty() {
            Some(GitHubEvent::OperationFinished {
                operation: "pull".to_owned(),
                ok: true,
                message: tr!(
                    "brulion::shell::WorkspaceGitHub",
                    "%n note(s) changed both here and in the repository. Both versions are kept: merge them in the sync center."
                )
                .replace("%n", &report.conflicts.len().to_string()),
                tone: "warning".to_owned(),
            })
        } else {
            let changed = report.downloaded + report.deleted_local + report.renamed + report.merged;
            if changed > 0 || !automatic {
                let message = if changed > 0 {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "From the repository: %1",
                        text
                    )
                } else {
                    text
                };
                Some(GitHubEvent::OperationFinished {
                    operation: "pull".to_owned(),
                    ok: true,
                    message,
                    tone: "success".to_owned(),
                })
            } else {
                None
            }
        };
        finish_event
    };
    refresh_changes(inner);
    let mut g = inner.borrow_mut();
    g.emit(GitHubEvent::StatusChanged);
    g.emit(GitHubEvent::ChangesChanged);
    if let Some(ev) = finish_event {
        g.emit(ev);
    }
}

fn begin_send(
    inner: &Rc<RefCell<Inner>>,
    operation: &str,
    leave_out: &[String],
) -> Option<(Rc<RepoSync>, Vec<String>)> {
    let mut g = inner.borrow_mut();
    if g.busy() {
        return None;
    }
    let repo = g.repo.clone()?;
    let mut selected = Vec::new();
    if !leave_out.is_empty() {
        for row in &g.changes {
            if !leave_out.iter().any(|skip| skip == &row.path) {
                selected.push(row.path.clone());
            }
        }
        if selected.is_empty() {
            g.emit(GitHubEvent::OperationFinished {
                operation: operation.to_owned(),
                ok: false,
                message: tr!(
                    "brulion::shell::WorkspaceGitHub",
                    "Choose at least one note."
                ),
                tone: "warning".to_owned(),
            });
            return None;
        }
    }
    g.operation = operation.to_owned();
    g.phase.clear();
    g.emit(GitHubEvent::StatusChanged);
    Some((repo, selected))
}

fn on_committed(inner: &Rc<RefCell<Inner>>, report: &CommitReport, proposal: bool) {
    let finish_event = {
        let mut g = inner.borrow_mut();
        let operation = if proposal { "propose" } else { "commit" };
        g.operation.clear();
        g.phase.clear();
        let mut code = report.refused.clone();
        if code.is_empty() {
            code = error_code_name(report.error.code).to_owned();
        }
        if code.is_empty() && report.pull.failed() {
            code = if !report.pull.refused.is_empty() {
                report.pull.refused.clone()
            } else {
                error_code_name(report.pull.error.code).to_owned()
            };
        }
        let error = if report.error.is_error() {
            &report.error
        } else {
            &report.pull.error
        };
        g.offline = error.code == ErrorCode::Network || error.code == ErrorCode::Timeout;
        let failure = if code.is_empty() {
            String::new()
        } else {
            g.error_text(
                &code,
                &error.message,
                error.reset_at,
                error.retry_after_seconds,
            )
        };
        let refusal =
            !report.refused.is_empty() && report.refused != "busy" && !report.pull.failed();
        if refusal {
            g.set_error("", "");
        } else {
            g.set_error(&code, &failure);
        }
        let link = g.repo.as_ref().map_or_else(RepoLink::default, |r| r.link());
        let mut text = String::new();
        let mut commit_url = String::new();
        if code.is_empty() && report.nothing_to_commit {
            text = tr!(
                "brulion::shell::WorkspaceGitHub",
                "Nothing to commit: the notes are the same as in the repository."
            );
        } else if code.is_empty() && proposal {
            if let Some(p) = &report.proposal {
                text = if report.forked {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "Proposed as pull request #%1 from your copy of the repository.",
                        p.number
                    )
                } else {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "Proposed as pull request #%1.",
                        p.number
                    )
                };
            }
        } else if code.is_empty() {
            text = tr!(
                "brulion::shell::WorkspaceGitHub",
                "%n file(s) committed to “%1”.",
                link.branch
            )
            .replace("%n", &report.committed.len().to_string());
            commit_url =
                host_commit_url(g.kind, &g.server, &link.repo, &report.commit).to_encoded();
        }
        g.last_report = Some(GitHubReportView {
            operation: operation.to_owned(),
            text: if code.is_empty() {
                text.clone()
            } else {
                failure.clone()
            },
            committed: report.committed.len() as i32,
            commit: report.commit.clone(),
            commit_url,
            downloaded: report.pull.downloaded,
            deleted_local: 0,
            renamed: 0,
            merged: report.pull.merged,
            kept: 0,
            conflicts: (report.pull.conflicts.len() + report.conflicts_pending.len()) as i32,
            skipped: Vec::new(),
            errors: Vec::new(),
            folder_missing: false,
            empty_repository: false,
        });
        if !code.is_empty() {
            GitHubEvent::OperationFinished {
                operation: operation.to_owned(),
                ok: false,
                message: failure,
                tone: if refusal { "warning" } else { "error" }.to_owned(),
            }
        } else {
            GitHubEvent::OperationFinished {
                operation: operation.to_owned(),
                ok: true,
                message: text,
                tone: if report.nothing_to_commit {
                    "info"
                } else {
                    "success"
                }
                .to_owned(),
            }
        }
    };
    refresh_changes(inner);
    let mut g = inner.borrow_mut();
    g.emit(GitHubEvent::StatusChanged);
    g.emit(GitHubEvent::ChangesChanged);
    g.emit(finish_event);
}

fn resolve_link(
    inner: &Rc<RefCell<Inner>>,
    address: &str,
    branch_text: &str,
    folder_text: &str,
    done: Resolved,
) {
    let Some(parsed) = parse_hosted_address(address) else {
        done(
            false,
            RepoLink::default(),
            tr!(
                "brulion::shell::WorkspaceGitHub",
                "This is not the address of a repository."
            ),
            false,
        );
        return;
    };
    let Some(typed_folder) = normalize_folder(folder_text) else {
        done(
            false,
            RepoLink::default(),
            tr!(
                "brulion::shell::WorkspaceGitHub",
                "This folder name cannot be used: no “..”, “.” or backslashes."
            ),
            false,
        );
        return;
    };
    let typed_branch = branch_text.trim().to_owned();
    if !typed_branch.is_empty() && !is_valid_branch_name(&typed_branch) {
        done(
            false,
            RepoLink::default(),
            tr!(
                "brulion::shell::WorkspaceGitHub",
                "“%1” cannot be the name of a branch.",
                typed_branch
            ),
            false,
        );
        return;
    }
    let http = {
        let mut g = inner.borrow_mut();
        g.checking_link = true;
        g.emit(GitHubEvent::CheckingChanged);
        g.http_client()
    };
    let weak = Rc::downgrade(inner);
    let finish: Resolved = Box::new(move |ok, link, message, empty| {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        {
            let mut g = inner.borrow_mut();
            g.checking_link = false;
            g.emit(GitHubEvent::CheckingChanged);
        }
        if !ok {
            rebuild(&inner);
        }
        done(ok, link, message, empty);
    });
    if let Some(kind) = parsed.kind {
        resolve_on(inner, parsed, kind, typed_branch, typed_folder, finish);
        return;
    }
    let weak_detect = Rc::downgrade(inner);
    let server = parsed.server.clone();
    detect_host(
        http,
        &server,
        Box::new(move |kind| {
            let Some(inner) = weak_detect.upgrade() else {
                return;
            };
            let Some(kind) = kind else {
                finish(
                    false,
                    RepoLink::default(),
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "No Git server Brulion knows answers at %1 (Forgejo, Gitea or GitLab).",
                        url_authority(&parsed.server)
                    ),
                    false,
                );
                return;
            };
            resolve_on(&inner, parsed, kind, typed_branch, typed_folder, finish);
        }),
    );
}

fn resolve_on(
    inner: &Rc<RefCell<Inner>>,
    address: HostedRepo,
    kind: HostKind,
    typed_branch: String,
    typed_folder: String,
    finish: Resolved,
) {
    use_server(inner, kind, address.server.clone());
    let client = inner.borrow_mut().ensure_client();
    let repo_id = address.repo.clone();
    let weak = Rc::downgrade(inner);
    client.repository(
        &repo_id,
        Box::new(move |error, repo| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if error.is_error() {
                let message = inner.borrow().link_error_text(&error);
                finish(false, RepoLink::default(), message, false);
                return;
            }
            if !typed_branch.is_empty() || address.ref_path.is_empty() {
                let address_folder = split_ref_path(
                    &address.ref_path,
                    std::slice::from_ref(&typed_branch),
                    address.file,
                )
                .1;
                let folder = if typed_folder.is_empty() && !typed_branch.is_empty() {
                    address_folder
                } else {
                    typed_folder
                };
                check_link(&inner, repo, typed_branch, folder, finish);
                return;
            }
            let client = inner.borrow_mut().ensure_client();
            let prefix = address.ref_path[0].clone();
            let repo_id = repo.id.clone();
            let weak_branches = Rc::downgrade(&inner);
            client.branch_names(
                &repo_id,
                &prefix,
                Box::new(move |list_error, names| {
                    let Some(inner) = weak_branches.upgrade() else {
                        return;
                    };
                    if list_error.is_error() && list_error.is_fatal() {
                        let message = inner.borrow().link_error_text(&list_error);
                        finish(false, RepoLink::default(), message, false);
                        return;
                    }
                    let (branch, address_folder) =
                        split_ref_path(&address.ref_path, &names, address.file);
                    let folder = if typed_folder.is_empty() {
                        address_folder
                    } else {
                        typed_folder
                    };
                    check_link(&inner, repo, branch, folder, finish);
                }),
            );
        }),
    );
}

fn check_link(
    inner: &Rc<RefCell<Inner>>,
    repo: Repository,
    branch: String,
    folder: String,
    finish: Resolved,
) {
    let mut branch_name = if branch.is_empty() {
        repo.default_branch
    } else {
        branch
    };
    if branch_name.is_empty() {
        branch_name = "main".to_owned();
    }
    let link = RepoLink {
        repo: repo.id,
        branch: branch_name,
        folder,
    };
    let client = inner.borrow_mut().ensure_client();
    let repo_id = link.repo.clone();
    let branch_for_call = link.branch.clone();
    let weak = Rc::downgrade(inner);
    client.branch(
        &repo_id,
        &branch_for_call,
        "",
        Box::new(move |branch_error, _head, _not_modified| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if !branch_error.is_error() {
                finish(true, link, String::new(), false);
                return;
            }
            if branch_error.code != ErrorCode::NotFound
                && branch_error.code != ErrorCode::EmptyRepository
            {
                let message = inner.borrow().link_error_text(&branch_error);
                finish(false, RepoLink::default(), message, false);
                return;
            }
            check_empty(&inner, link, finish);
        }),
    );
}

fn check_empty(inner: &Rc<RefCell<Inner>>, link: RepoLink, finish: Resolved) {
    let client = inner.borrow_mut().ensure_client();
    let repo_id = link.repo.clone();
    let weak = Rc::downgrade(inner);
    client.branch_names(
        &repo_id,
        "",
        Box::new(move |list_error, names| {
            let Some(_inner) = weak.upgrade() else {
                return;
            };
            if !list_error.is_error() && names.is_empty() {
                finish(true, link, String::new(), true);
                return;
            }
            let message = tr!(
                "brulion::shell::WorkspaceGitHub",
                "The repository has no branch “%1”.",
                link.branch
            );
            finish(false, RepoLink::default(), message, false);
        }),
    );
}

fn detect_and_check(inner: &Rc<RefCell<Inner>>, server: Url, token: String) {
    let (http, check) = {
        let mut g = inner.borrow_mut();
        g.checking_token = true;
        g.emit(GitHubEvent::CheckingChanged);
        g.token_check += 1;
        (g.http_client(), g.token_check)
    };
    let weak = Rc::downgrade(inner);
    let server_for_call = server.clone();
    detect_host(
        http,
        &server_for_call,
        Box::new(move |kind| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if inner.borrow().token_check != check {
                return;
            }
            if let Some(kind) = kind {
                check_token(&inner, kind, server, token);
                return;
            }
            let mut g = inner.borrow_mut();
            g.checking_token = false;
            g.emit(GitHubEvent::CheckingChanged);
            g.emit(GitHubEvent::TokenChecked {
                ok: false,
                message: tr!(
                    "brulion::shell::WorkspaceGitHub",
                    "No Git server Brulion knows answers at %1 (Forgejo, Gitea or GitLab).",
                    url_authority(&server)
                ),
            });
        }),
    );
}

fn check_token(inner: &Rc<RefCell<Inner>>, kind: HostKind, server: Url, token: String) {
    let (probe, probe_id, check) = {
        let mut g = inner.borrow_mut();
        g.checking_token = true;
        g.emit(GitHubEvent::CheckingChanged);
        g.token_check += 1;
        let check = g.token_check;
        let http = g.http_client();
        let post = post_from_runtime(&g.runtime);
        let (probe, _hub) = make_client(kind, http, post, &server, g.browser);
        probe.set_token(&token);
        let id = g.next_probe_id;
        g.next_probe_id += 1;
        g.active_probes.insert(id, Rc::clone(&probe));
        (probe, id, check)
    };
    let weak = Rc::downgrade(inner);
    probe.user(Box::new(move |error, user| {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let dropped_probe = inner.borrow_mut().active_probes.remove(&probe_id);
        drop(dropped_probe);
        if inner.borrow().token_check != check {
            return;
        }
        {
            let mut g = inner.borrow_mut();
            g.checking_token = false;
            g.emit(GitHubEvent::CheckingChanged);
            if error.is_error() {
                let host = if kind == HostKind::GitHub {
                    "GitHub".to_owned()
                } else {
                    url_authority(&server)
                };
                let message = if error.code == ErrorCode::Auth {
                    tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "%1 did not accept this token.",
                        host
                    )
                } else {
                    g.link_error_text(&error)
                };
                g.emit(GitHubEvent::TokenChecked { ok: false, message });
                return;
            }
        }
        token_works(&inner, kind, &server, &token, &user);
    }));
}

fn token_works(inner: &Rc<RefCell<Inner>>, kind: HostKind, server: &Url, token: &str, user: &User) {
    let should_pull = {
        let mut g = inner.borrow_mut();
        if !g.token_file.is_empty() {
            let file = g.token_file_for(server);
            if !g.secrets.write(&file, token) {
                g.emit(GitHubEvent::TokenChecked {
                    ok: false,
                    message: tr!(
                        "brulion::shell::WorkspaceGitHub",
                        "The token could not be saved on this device."
                    ),
                });
                return;
            }
        }
        let login_key = Inner::login_key_for(server);
        g.settings.set_string(&login_key, &user.login);
        let in_use = *server == g.server;
        if in_use {
            g.token = token.to_owned();
            let client = g.ensure_client();
            client.set_token(token);
        }
        g.emit(GitHubEvent::AccountChanged);
        g.emit(GitHubEvent::StatusChanged);
        g.emit(GitHubEvent::TokenChecked {
            ok: true,
            message: signed_in_text(kind, server, user),
        });
        in_use && g.repo.as_ref().is_some_and(|r| !r.busy())
    };
    if should_pull {
        start_pull(inner, false);
    }
}
