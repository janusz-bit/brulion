//! GitHub / GitLab / Forgejo (Codeberg) repository sync backend.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use brulion_github::address::normalize_folder;
use brulion_github::client::{
    BranchHead, ErrorCode as GitHubErrorCode, GitHubError, RepoHost, RepoId, Repository,
};
use brulion_github::hostaddress::make_host;
use brulion_github::reposync::{
    ChangeKind, CommitReport, PullReport, RepoLink, RepoSync, RepoSyncEnv, change_kind_name,
};
use brulion_host::Http;
use brulion_sync::remote::{Post, Task};
use brulion_vault::{LocalStore, StdFs, SystemClock, Vault, VaultClock, VaultEvent, VaultFs};

use crate::paths::{PersistedGitHubConfig, normalize_root_str, validate_root};
use crate::sync::{SyncEventLoop, build_http_client, current_sync_time};

use super::config::{resolve_git_server_url, to_brulion_host_kind, validate_github_config};
use super::dto::{
    GitHubCommitArgs, GitHubLocalChangeDto, GitHubLocalChangesDto, GitHubSyncMode,
    GitHubSyncResultDto, GitHubTestResultDto,
};
use super::http::ReqwestHostHttp;

/// Builds a [`RepoHost`] client (`GitHubClient`, `GitLabClient`, or `ForgejoClient`) for `cfg`.
pub fn build_git_host_client(
    cfg: &PersistedGitHubConfig,
    http: Rc<dyn Http>,
    post: Post,
) -> Result<Rc<dyn RepoHost>, String> {
    let server = resolve_git_server_url(cfg)?;
    let host = make_host(to_brulion_host_kind(cfg.host_kind), http, post, &server);
    if !cfg.token.trim().is_empty() {
        host.set_token(cfg.token.trim());
    }
    Ok(host)
}

pub(super) fn format_github_error(err: &GitHubError) -> String {
    match err.code {
        GitHubErrorCode::Auth => {
            "Authentication failed (401): check your personal access token".to_owned()
        }
        GitHubErrorCode::Forbidden => {
            "Access denied (403): token lacks repository permissions".to_owned()
        }
        GitHubErrorCode::RateLimited => {
            "API rate limit exceeded — please wait and try again".to_owned()
        }
        GitHubErrorCode::NotFound => {
            "Repository or branch not found (404): verify owner, repository, branch, and token access"
                .to_owned()
        }
        GitHubErrorCode::EmptyRepository => {
            "Repository is empty (no commits yet)".to_owned()
        }
        GitHubErrorCode::Timeout => "Connection timed out".to_owned(),
        GitHubErrorCode::Network => {
            if err.message.is_empty() {
                "Network error: unable to reach Git host".to_owned()
            } else {
                format!("Network error: {}", err.message)
            }
        }
        _ => {
            if err.message.is_empty() {
                format!("Git host error (HTTP {})", err.status)
            } else {
                err.message.clone()
            }
        }
    }
}

pub(super) fn format_github_refusal(refused: &str) -> String {
    match refused {
        "no-token" => "A personal access token is required to commit or push changes".to_owned(),
        "read-only" => "This token does not have push permission on the repository".to_owned(),
        "conflicts" => "Resolve pending sync conflicts before pushing changes".to_owned(),
        "pull-incomplete" => {
            "Pull did not complete cleanly; push was skipped to protect remote history".to_owned()
        }
        "local-empty" => {
            "Safety guard stopped push because all tracked notes disappeared locally".to_owned()
        }
        "remote-empty" => {
            "Safety guard stopped pull because the remote branch folder appears empty".to_owned()
        }
        "busy" => "Another Git repository sync operation is already running".to_owned(),
        "not-linked" => "Repository link is incomplete".to_owned(),
        "vault-unavailable" => "Active vault folder is unavailable".to_owned(),
        other => format!("Repository sync refused: {other}"),
    }
}

/// Tests connectivity, repository visibility, and branch head reachability synchronously on a
/// blocking thread.
pub fn test_github_connection_blocking(cfg: &PersistedGitHubConfig) -> GitHubTestResultDto {
    if let Err(message) = validate_github_config(cfg, true) {
        return GitHubTestResultDto {
            ok: false,
            message,
            default_branch: String::new(),
            head_sha: String::new(),
        };
    }

    let client = match build_http_client() {
        Ok(c) => c,
        Err(message) => {
            return GitHubTestResultDto {
                ok: false,
                message,
                default_branch: String::new(),
                head_sha: String::new(),
            };
        }
    };
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let http: Rc<dyn Http> = Rc::new(ReqwestHostHttp::new(client, handle, lp.post()));
    let host = match build_git_host_client(cfg, http, lp.post()) {
        Ok(h) => h,
        Err(message) => {
            return GitHubTestResultDto {
                ok: false,
                message,
                default_branch: String::new(),
                head_sha: String::new(),
            };
        }
    };

    let repo_id = RepoId::new(cfg.owner.trim(), cfg.repo.trim());

    let repo_slot: Rc<RefCell<Option<(GitHubError, Repository)>>> = Rc::new(RefCell::new(None));
    let repo_sink = Rc::clone(&repo_slot);
    host.repository(
        &repo_id,
        Box::new(move |err, repo| {
            *repo_sink.borrow_mut() = Some((err, repo));
        }),
    );
    lp.run_until(|| repo_slot.borrow().is_some());

    let Some((repo_err, repo_info)) = repo_slot.borrow_mut().take() else {
        return GitHubTestResultDto {
            ok: false,
            message: "Repository check did not complete".to_owned(),
            default_branch: String::new(),
            head_sha: String::new(),
        };
    };
    if repo_err.is_error() {
        return GitHubTestResultDto {
            ok: false,
            message: format_github_error(&repo_err),
            default_branch: String::new(),
            head_sha: String::new(),
        };
    }

    let default_branch = if repo_info.default_branch.is_empty() {
        "main".to_owned()
    } else {
        repo_info.default_branch.clone()
    };
    let target_branch = if cfg.branch.trim().is_empty() {
        default_branch.clone()
    } else {
        cfg.branch.trim().to_owned()
    };

    if repo_info.empty {
        return GitHubTestResultDto {
            ok: true,
            message: format!(
                "Connected to {} (empty repository — first push will initialize branch '{target_branch}')",
                repo_id.full_name()
            ),
            default_branch,
            head_sha: String::new(),
        };
    }

    let branch_slot: Rc<RefCell<Option<(GitHubError, BranchHead)>>> = Rc::new(RefCell::new(None));
    let branch_sink = Rc::clone(&branch_slot);
    host.branch(
        &repo_id,
        &target_branch,
        "",
        Box::new(move |err, head, _| {
            *branch_sink.borrow_mut() = Some((err, head));
        }),
    );
    lp.run_until(|| branch_slot.borrow().is_some());

    let Some((branch_err, head)) = branch_slot.borrow_mut().take() else {
        return GitHubTestResultDto {
            ok: false,
            message: "Branch check did not complete".to_owned(),
            default_branch,
            head_sha: String::new(),
        };
    };

    if branch_err.code == GitHubErrorCode::EmptyRepository {
        return GitHubTestResultDto {
            ok: true,
            message: format!(
                "Connected to {} (empty repository — first push will initialize branch '{target_branch}')",
                repo_id.full_name()
            ),
            default_branch,
            head_sha: String::new(),
        };
    }

    if branch_err.is_error() {
        return GitHubTestResultDto {
            ok: false,
            message: format!(
                "Repository {} is reachable, but branch '{target_branch}' failed: {}",
                repo_id.full_name(),
                format_github_error(&branch_err)
            ),
            default_branch,
            head_sha: String::new(),
        };
    }

    let short_sha: String = head.commit.chars().take(8).collect();
    let access_note = if repo_info.permissions_known {
        if repo_info.can_push {
            "read/write"
        } else {
            "read-only"
        }
    } else if cfg.token.trim().is_empty() {
        "public read-only"
    } else {
        "authenticated"
    };

    GitHubTestResultDto {
        ok: true,
        message: format!(
            "Connected to {} ({target_branch} @ {short_sha}, {access_note})",
            repo_id.full_name()
        ),
        default_branch,
        head_sha: head.commit,
    }
}

/// Runs a real `brulion-github` pull, push, or bidirectional sync against `vault_root`.
///
/// `device_state_dir` should be the active notebook's device state folder
/// (`AppBackend::device_state_dir`) when syncing an open vault so replaced or merged files are
/// recorded in its version history with reason `"sync"`; pass `None` when cloning into a fresh
/// destination folder.
///
/// Returns `(result, vault_changed)`.
pub fn run_github_sync_blocking(
    vault_root: &str,
    cfg: &PersistedGitHubConfig,
    state_dir: Option<&Path>,
    device_state_dir: Option<&str>,
    mode: GitHubSyncMode,
    commit_message: Option<&str>,
) -> Result<(GitHubSyncResultDto, bool), String> {
    validate_github_config(cfg, true)?;

    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let folder = normalize_folder(&cfg.subdir).ok_or_else(|| {
        "Repository subfolder must not contain '.', '..', or backslashes".to_owned()
    })?;
    let branch = if cfg.branch.trim().is_empty() {
        "main".to_owned()
    } else {
        cfg.branch.trim().to_owned()
    };

    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let device_state = device_state_dir.unwrap_or("");
    let mut vault = Vault::new(&vault_root_norm, device_state, Arc::clone(&fs), clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for repository sync: {e}"))?;
    let vault_id = vault.id().to_owned();
    let vault = Rc::new(RefCell::new(vault));

    let store_path = state_dir
        .map(|dir| {
            dir.join("github")
                .join(&vault_id)
                .join("store.json")
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_default();
    let store = Rc::new(RefCell::new(LocalStore::new(fs, &store_path)));

    let http_client = build_http_client()?;
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let http: Rc<dyn Http> = Rc::new(ReqwestHostHttp::new(http_client, handle, lp.post()));
    let host = build_git_host_client(cfg, http, lp.post())?;

    let started = Instant::now();
    let post_for_delay = lp.post();
    let post_after: Rc<dyn Fn(u32, Task)> = Rc::new(move |_ms, task| {
        post_for_delay(task);
    });
    let monotonic: Rc<dyn Fn() -> i64> =
        Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));
    let env = RepoSyncEnv {
        post: lp.post(),
        post_after,
        clock: Rc::new(current_sync_time),
        monotonic,
    };

    let repo_sync = RepoSync::new(&vault, &host, &store, env);
    repo_sync.set_link(&RepoLink {
        repo: RepoId::new(cfg.owner.trim(), cfg.repo.trim()),
        branch,
        folder,
    });

    let effective_mode = match mode {
        GitHubSyncMode::Sync if !host.has_token() => GitHubSyncMode::Pull,
        other => other,
    };

    let result = match effective_mode {
        GitHubSyncMode::Pull => {
            let slot: Rc<RefCell<Option<PullReport>>> = Rc::new(RefCell::new(None));
            let sink = Rc::clone(&slot);
            repo_sync.pull(Box::new(move |report| {
                *sink.borrow_mut() = Some(report);
            }));
            lp.run_until(|| slot.borrow().is_some());
            let report = slot
                .borrow_mut()
                .take()
                .ok_or_else(|| "Repository pull did not produce a report".to_owned())?;
            summarize_pull_report(&report, &repo_sync.head_commit())
        }
        GitHubSyncMode::Push | GitHubSyncMode::Sync => {
            let default_msg = "Update from Brulion";
            let msg = commit_message
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .unwrap_or(default_msg);
            let slot: Rc<RefCell<Option<CommitReport>>> = Rc::new(RefCell::new(None));
            let sink = Rc::clone(&slot);
            repo_sync.commit(
                msg,
                &[],
                Box::new(move |report| {
                    *sink.borrow_mut() = Some(report);
                }),
            );
            lp.run_until(|| slot.borrow().is_some());
            let report = slot
                .borrow_mut()
                .take()
                .ok_or_else(|| "Repository commit/sync did not produce a report".to_owned())?;
            summarize_commit_report(&report, &repo_sync.head_commit())
        }
    };

    let mut vault_changed = false;
    for ev in vault.borrow_mut().take_events() {
        if let VaultEvent::Changed { changes, .. } = ev {
            if !changes.is_empty() {
                vault_changed = true;
            }
            repo_sync.on_vault_changed(&changes);
        }
    }
    store.borrow_mut().flush();

    Ok((result, vault_changed))
}

pub(super) fn summarize_pull_report(
    report: &PullReport,
    fallback_head: &str,
) -> GitHubSyncResultDto {
    let pulled_files = u32::try_from(
        report.downloaded.max(0)
            + report.merged.max(0)
            + report.deleted_local.max(0)
            + report.renamed.max(0),
    )
    .unwrap_or(u32::MAX);
    let head_sha = if report.commit.is_empty() {
        fallback_head.to_owned()
    } else {
        report.commit.clone()
    };
    let conflicts = report.conflicts.clone();

    if report.failed() {
        let message = if report.error.is_error() {
            format_github_error(&report.error)
        } else {
            format_github_refusal(&report.refused)
        };
        return GitHubSyncResultDto {
            ok: false,
            pulled_files,
            pushed_files: 0,
            head_sha,
            conflicts,
            message,
            proposal_url: None,
        };
    }

    if !report.errors.is_empty() {
        return GitHubSyncResultDto {
            ok: false,
            pulled_files,
            pushed_files: 0,
            head_sha,
            conflicts,
            message: format!(
                "Pull finished with {} file error(s): {}",
                report.errors.len(),
                report.errors[0].message
            ),
            proposal_url: None,
        };
    }

    let message = if !conflicts.is_empty() {
        format!(
            "Pulled {pulled_files} file(s) with {} conflict(s)",
            conflicts.len()
        )
    } else if report.up_to_date && pulled_files == 0 {
        "Already up to date".to_owned()
    } else if report.empty_repository {
        "Remote repository is empty".to_owned()
    } else {
        format!("Pulled {pulled_files} file(s)")
    };

    GitHubSyncResultDto {
        ok: true,
        pulled_files,
        pushed_files: 0,
        head_sha,
        conflicts,
        message,
        proposal_url: None,
    }
}

pub(super) fn summarize_commit_report(
    report: &CommitReport,
    fallback_head: &str,
) -> GitHubSyncResultDto {
    let pulled_files = u32::try_from(
        report.pull.downloaded.max(0)
            + report.pull.merged.max(0)
            + report.pull.deleted_local.max(0)
            + report.pull.renamed.max(0),
    )
    .unwrap_or(u32::MAX);
    let pushed_files = u32::try_from(report.committed.len()).unwrap_or(u32::MAX);
    let head_sha = if !report.commit.is_empty() {
        report.commit.clone()
    } else if !report.pull.commit.is_empty() {
        report.pull.commit.clone()
    } else {
        fallback_head.to_owned()
    };
    let proposal_url = report
        .proposal
        .as_ref()
        .map(|p| p.url.to_encoded())
        .filter(|u| !u.is_empty());

    let mut conflicts = report.pull.conflicts.clone();
    for c in &report.conflicts_pending {
        if !conflicts.contains(c) {
            conflicts.push(c.clone());
        }
    }

    if report.failed() {
        let message = if report.error.is_error() {
            format_github_error(&report.error)
        } else if !report.refused.is_empty() {
            format_github_refusal(&report.refused)
        } else if report.pull.error.is_error() {
            format_github_error(&report.pull.error)
        } else {
            format_github_refusal(&report.pull.refused)
        };
        return GitHubSyncResultDto {
            ok: false,
            pulled_files,
            pushed_files,
            head_sha,
            conflicts,
            message,
            proposal_url,
        };
    }

    let message = if let Some(ref url) = proposal_url {
        format!("Proposal created ({pushed_files} file(s)): {url}")
    } else if report.nothing_to_commit && pulled_files == 0 {
        "Already up to date".to_owned()
    } else if report.nothing_to_commit {
        format!("Pulled {pulled_files} file(s); no local changes to push")
    } else {
        format!("Synced (↓{pulled_files} ↑{pushed_files})")
    };

    GitHubSyncResultDto {
        ok: true,
        pulled_files,
        pushed_files,
        head_sha,
        conflicts,
        message,
        proposal_url,
    }
}

pub(super) fn build_file_diff_preview(vault: &mut Vault, path: &str, kind: ChangeKind) -> String {
    const MAX_PREVIEW_LINES: usize = 80;
    match kind {
        ChangeKind::Deleted => format!("--- a/{path}\n+++ /dev/null\n@@ deleted file @@"),
        ChangeKind::Added => {
            let text = vault.read_text(path).unwrap_or_default();
            let mut out = format!("--- /dev/null\n+++ b/{path}\n");
            for (idx, line) in text.lines().take(MAX_PREVIEW_LINES).enumerate() {
                if idx > 0 {
                    out.push('\n');
                }
                out.push('+');
                out.push_str(line);
            }
            out
        }
        ChangeKind::Modified => {
            let current = vault.read_text(path).unwrap_or_default();
            let base = vault
                .history()
                .and_then(|h| {
                    let entries = h.list(path);
                    entries.first().and_then(|e| h.read(&e.id))
                })
                .unwrap_or_default();
            let old_lines: Vec<String> = base.lines().map(String::from).collect();
            let new_lines: Vec<String> = current.lines().map(String::from).collect();
            let parts = brulion_sync::diff::diff_comm(
                &old_lines,
                &new_lines,
                brulion_sync::diff::DIFF_BUDGET,
            );
            let mut out = format!("--- a/{path}\n+++ b/{path}");
            let mut emitted = 0usize;
            for part in parts {
                if emitted >= MAX_PREVIEW_LINES {
                    out.push_str("\n...");
                    break;
                }
                if part.common {
                    let ctx_count = part.common_lines.len();
                    if ctx_count > 0 {
                        let first = &part.common_lines[0];
                        out.push_str("\n ");
                        out.push_str(first);
                        emitted += 1;
                    }
                } else {
                    for l in &part.a {
                        if emitted >= MAX_PREVIEW_LINES {
                            break;
                        }
                        out.push_str("\n-");
                        out.push_str(l);
                        emitted += 1;
                    }
                    for l in &part.b {
                        if emitted >= MAX_PREVIEW_LINES {
                            break;
                        }
                        out.push_str("\n+");
                        out.push_str(l);
                        emitted += 1;
                    }
                }
            }
            out
        }
    }
}

/// Inspects local uncommitted changes for a GitHub/GitLab/Forgejo linked vault without making
/// network requests.
pub fn list_github_local_changes_blocking(
    vault_root: &str,
    cfg: &PersistedGitHubConfig,
    state_dir: Option<&Path>,
) -> Result<GitHubLocalChangesDto, String> {
    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let folder = normalize_folder(&cfg.subdir).unwrap_or_default();
    let branch = if cfg.branch.trim().is_empty() {
        "main".to_owned()
    } else {
        cfg.branch.trim().to_owned()
    };

    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", Arc::clone(&fs), clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for local changes: {e}"))?;
    let vault_id = vault.id().to_owned();
    let vault = Rc::new(RefCell::new(vault));

    let store_path = state_dir
        .map(|dir| {
            dir.join("github")
                .join(&vault_id)
                .join("store.json")
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_default();
    let store = Rc::new(RefCell::new(LocalStore::new(fs, &store_path)));

    let http_client = build_http_client()?;
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let http: Rc<dyn Http> = Rc::new(ReqwestHostHttp::new(http_client, handle, lp.post()));
    let host = build_git_host_client(cfg, http, lp.post())?;

    let started = Instant::now();
    let post_for_delay = lp.post();
    let post_after: Rc<dyn Fn(u32, Task)> = Rc::new(move |_ms, task| {
        post_for_delay(task);
    });
    let monotonic: Rc<dyn Fn() -> i64> =
        Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));
    let env = RepoSyncEnv {
        post: lp.post(),
        post_after,
        clock: Rc::new(current_sync_time),
        monotonic,
    };

    let repo_sync = RepoSync::new(&vault, &host, &store, env);
    repo_sync.set_link(&RepoLink {
        repo: RepoId::new(cfg.owner.trim(), cfg.repo.trim()),
        branch,
        folder,
    });

    let has_pulled = repo_sync.has_pulled();
    let head_commit = repo_sync.head_commit();
    let raw_changes = repo_sync.local_changes();
    let mut vault_ref = vault.borrow_mut();
    let changes = raw_changes
        .into_iter()
        .map(|c| {
            let diff_preview = build_file_diff_preview(&mut vault_ref, &c.path, c.kind);
            GitHubLocalChangeDto {
                path: c.path,
                kind: change_kind_name(c.kind).to_string(),
                proposed: c.proposed,
                diff_preview,
            }
        })
        .collect();

    Ok(GitHubLocalChangesDto {
        has_pulled,
        head_commit,
        changes,
    })
}

/// Runs a selective `RepoSync::commit` or `RepoSync::propose` (PR/MR) for chosen paths.
pub fn run_github_commit_blocking(
    vault_root: &str,
    cfg: &PersistedGitHubConfig,
    state_dir: Option<&Path>,
    args: &GitHubCommitArgs,
) -> Result<(GitHubSyncResultDto, bool), String> {
    validate_github_config(cfg, true)?;

    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let folder = normalize_folder(&cfg.subdir).ok_or_else(|| {
        "Repository subfolder must not contain '.', '..', or backslashes".to_owned()
    })?;
    let branch = if cfg.branch.trim().is_empty() {
        "main".to_owned()
    } else {
        cfg.branch.trim().to_owned()
    };

    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", Arc::clone(&fs), clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for repository commit: {e}"))?;
    let vault_id = vault.id().to_owned();
    let vault = Rc::new(RefCell::new(vault));

    let store_path = state_dir
        .map(|dir| {
            dir.join("github")
                .join(&vault_id)
                .join("store.json")
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_default();
    let store = Rc::new(RefCell::new(LocalStore::new(fs, &store_path)));

    let http_client = build_http_client()?;
    let handle = Rc::new(tauri::async_runtime::handle());
    let lp = SyncEventLoop::new();
    let http: Rc<dyn Http> = Rc::new(ReqwestHostHttp::new(http_client, handle, lp.post()));
    let host = build_git_host_client(cfg, http, lp.post())?;

    let started = Instant::now();
    let post_for_delay = lp.post();
    let post_after: Rc<dyn Fn(u32, Task)> = Rc::new(move |_ms, task| {
        post_for_delay(task);
    });
    let monotonic: Rc<dyn Fn() -> i64> =
        Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));
    let env = RepoSyncEnv {
        post: lp.post(),
        post_after,
        clock: Rc::new(current_sync_time),
        monotonic,
    };

    let repo_sync = RepoSync::new(&vault, &host, &store, env);
    repo_sync.set_link(&RepoLink {
        repo: RepoId::new(cfg.owner.trim(), cfg.repo.trim()),
        branch,
        folder,
    });

    let slot: Rc<RefCell<Option<CommitReport>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&slot);
    if args.propose {
        let title = if args.proposal_title.trim().is_empty() {
            if args.message.trim().is_empty() {
                "Update from Brulion"
            } else {
                args.message.trim()
            }
        } else {
            args.proposal_title.trim()
        };
        let body = args.proposal_body.trim();
        repo_sync.propose(
            title,
            body,
            &args.paths,
            Box::new(move |report| {
                *sink.borrow_mut() = Some(report);
            }),
        );
    } else {
        let msg = if args.message.trim().is_empty() {
            "Update from Brulion"
        } else {
            args.message.trim()
        };
        repo_sync.commit(
            msg,
            &args.paths,
            Box::new(move |report| {
                *sink.borrow_mut() = Some(report);
            }),
        );
    }
    lp.run_until(|| slot.borrow().is_some());
    let report = slot
        .borrow_mut()
        .take()
        .ok_or_else(|| "Repository commit did not produce a report".to_owned())?;
    let result = summarize_commit_report(&report, &repo_sync.head_commit());

    let mut vault_changed = false;
    for ev in vault.borrow_mut().take_events() {
        if let VaultEvent::Changed { changes, .. } = ev {
            if !changes.is_empty() {
                vault_changed = true;
            }
            repo_sync.on_vault_changed(&changes);
        }
    }
    store.borrow_mut().flush();
    Ok((result, vault_changed))
}
