//! Tests for GitHub / GitLab / Forgejo sync, diff previews, and version history recording.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use brulion_github::client::{ErrorCode as GitHubErrorCode, GitHubError, RepoId};
use brulion_github::hostaddress::{HostKind, parse_hosted_address};
use brulion_github::reposync::{ChangeKind, CommitReport, PullReport};
use brulion_host::Http;
use brulion_qurl::Url as QUrl;
use brulion_vault::{StdFs, SystemClock, Vault, VaultClock, VaultFs};
use tauri::Manager;

use crate::backend::AppBackend;
use crate::paths::{GitHostKind, PersistedGitHubConfig, normalize_root_str};
use crate::sync::SyncEventLoop;

use super::super::IntegrationsState;
use super::super::commands::github_sync_now;
use super::super::config::{resolve_git_server_url, validate_github_config};
use super::super::dto::GitHubSyncMode;
use super::super::github::{
    build_file_diff_preview, build_git_host_client, format_github_error, format_github_refusal,
    summarize_commit_report, summarize_pull_report,
};
use super::DummyHttp;

#[test]
fn github_gitlab_forgejo_address_parsing_and_host_construction() {
    let gh_addr = parse_hosted_address("https://github.com/jan/notatki/tree/main/notes")
        .expect("github address");
    assert_eq!(gh_addr.kind, Some(HostKind::GitHub));
    assert_eq!(gh_addr.repo, RepoId::new("jan", "notatki"));

    let gl_addr =
        parse_hosted_address("https://gitlab.com/team/sub/notes/-/tree/main").expect("gitlab");
    assert_eq!(gl_addr.kind, Some(HostKind::GitLab));
    assert_eq!(gl_addr.repo, RepoId::new("team/sub", "notes"));

    let cb_addr =
        parse_hosted_address("https://codeberg.org/jan/notatki/src/branch/main").expect("codeberg");
    assert_eq!(cb_addr.kind, Some(HostKind::Forgejo));
    assert_eq!(cb_addr.repo, RepoId::new("jan", "notatki"));

    let lp = SyncEventLoop::new();
    let http: Rc<dyn Http> = Rc::new(DummyHttp);

    let gh_cfg = PersistedGitHubConfig {
        host_kind: GitHostKind::Github,
        owner: "jan".to_owned(),
        repo: "notatki".to_owned(),
        branch: "main".to_owned(),
        token: "tok".to_owned(),
        ..PersistedGitHubConfig::default()
    };
    assert!(validate_github_config(&gh_cfg, true).is_ok());
    let gh_host = build_git_host_client(&gh_cfg, Rc::clone(&http), lp.post()).unwrap();
    assert!(gh_host.has_token());
    assert!(gh_host.writes_trees());

    let gl_cfg = PersistedGitHubConfig {
        host_kind: GitHostKind::Gitlab,
        api_base_url: "https://git.example.org/api/v4".to_owned(),
        owner: "org/sub".to_owned(),
        repo: "notebook".to_owned(),
        branch: "main".to_owned(),
        ..PersistedGitHubConfig::default()
    };
    assert!(validate_github_config(&gl_cfg, true).is_ok());
    assert_eq!(
        resolve_git_server_url(&gl_cfg).unwrap().to_encoded(),
        "https://git.example.org"
    );
    let gl_host = build_git_host_client(&gl_cfg, Rc::clone(&http), lp.post()).unwrap();
    assert!(!gl_host.writes_trees());

    let fj_cfg = PersistedGitHubConfig {
        host_kind: GitHostKind::Forgejo,
        api_base_url: "https://codeberg.org/api/v1".to_owned(),
        owner: "jan".to_owned(),
        repo: "vault".to_owned(),
        branch: "main".to_owned(),
        ..PersistedGitHubConfig::default()
    };
    assert!(validate_github_config(&fj_cfg, true).is_ok());
    assert_eq!(
        resolve_git_server_url(&fj_cfg).unwrap().to_encoded(),
        "https://codeberg.org"
    );
    let fj_host = build_git_host_client(&fj_cfg, http, lp.post()).unwrap();
    assert!(!fj_host.writes_trees());

    // Reject traversal in subdir and unsupported schemes in API URL.
    let bad_subdir = PersistedGitHubConfig {
        subdir: "../secrets".to_owned(),
        ..gh_cfg.clone()
    };
    assert!(validate_github_config(&bad_subdir, true).is_err());

    let bad_scheme = PersistedGitHubConfig {
        host_kind: GitHostKind::Gitlab,
        api_base_url: "file:///etc/passwd".to_owned(),
        ..gl_cfg
    };
    assert!(validate_github_config(&bad_scheme, true).is_err());
}

// ---------------------------------------------------------------------------------------
// GitHub / GitLab / Forgejo helpers
// ---------------------------------------------------------------------------------------

fn gh_error(code: GitHubErrorCode, status: i32, message: &str) -> GitHubError {
    GitHubError {
        code,
        status,
        message: message.to_owned(),
        ..GitHubError::default()
    }
}

#[test]
fn format_github_error_maps_every_code_to_a_readable_message() {
    use GitHubErrorCode as C;
    let cases = [
        (
            C::Auth,
            401,
            "x",
            "Authentication failed (401): check your personal access token",
        ),
        (
            C::Forbidden,
            403,
            "x",
            "Access denied (403): token lacks repository permissions",
        ),
        (
            C::RateLimited,
            429,
            "x",
            "API rate limit exceeded — please wait and try again",
        ),
        (
            C::NotFound,
            404,
            "x",
            "Repository or branch not found (404): verify owner, repository, branch, and token access",
        ),
        (
            C::EmptyRepository,
            409,
            "x",
            "Repository is empty (no commits yet)",
        ),
        (C::Timeout, 0, "x", "Connection timed out"),
        (C::Network, 0, "", "Network error: unable to reach Git host"),
        (
            C::Network,
            0,
            "DNS: brak hosta żółw.example",
            "Network error: DNS: brak hosta żółw.example",
        ),
        (C::Server, 502, "", "Git host error (HTTP 502)"),
        (
            C::Validation,
            422,
            "Gałąź już istnieje",
            "Gałąź już istnieje",
        ),
        (C::Conflict, 409, "", "Git host error (HTTP 409)"),
    ];
    for (code, status, message, want) in cases {
        assert_eq!(
            format_github_error(&gh_error(code, status, message)),
            want,
            "{code:?}"
        );
    }
}

#[test]
fn format_github_refusal_explains_every_known_reason_and_echoes_unknown_ones() {
    let known = [
        "no-token",
        "read-only",
        "conflicts",
        "pull-incomplete",
        "local-empty",
        "remote-empty",
        "busy",
        "not-linked",
        "vault-unavailable",
    ];
    let mut texts = HashSet::new();
    for reason in known {
        let text = format_github_refusal(reason);
        assert!(!text.starts_with("Repository sync refused:"), "{reason}");
        assert!(texts.insert(text), "{reason} shares its text");
    }
    assert_eq!(
        format_github_refusal("no-token"),
        "A personal access token is required to commit or push changes"
    );
    assert_eq!(
        format_github_refusal("remote-empty"),
        "Safety guard stopped pull because the remote branch folder appears empty"
    );
    assert_eq!(
        format_github_refusal("zajęte-ąę"),
        "Repository sync refused: zajęte-ąę"
    );
    assert_eq!(format_github_refusal(""), "Repository sync refused: ");
}

#[test]
fn summarize_pull_report_counts_files_and_picks_the_message() {
    let clean = PullReport {
        commit: "abc123".to_owned(),
        downloaded: 2,
        merged: 1,
        deleted_local: 1,
        renamed: 1,
        kept: 40,
        ..PullReport::default()
    };
    let dto = summarize_pull_report(&clean, "fallback");
    assert!(dto.ok);
    assert_eq!(dto.pulled_files, 5);
    assert_eq!(dto.pushed_files, 0);
    assert_eq!(dto.head_sha, "abc123");
    assert_eq!(dto.message, "Pulled 5 file(s)");
    assert_eq!(dto.proposal_url, None);

    // Negative counters never subtract; an empty commit falls back to the known head.
    let odd = PullReport {
        downloaded: -3,
        merged: 2,
        up_to_date: false,
        ..PullReport::default()
    };
    let dto = summarize_pull_report(&odd, "head-ż");
    assert_eq!(dto.pulled_files, 2);
    assert_eq!(dto.head_sha, "head-ż");

    let up_to_date = PullReport {
        up_to_date: true,
        ..PullReport::default()
    };
    assert_eq!(
        summarize_pull_report(&up_to_date, "h").message,
        "Already up to date"
    );
    // "Up to date" with files written (a first pull of the head) still reports them.
    let first_pull = PullReport {
        up_to_date: true,
        downloaded: 2,
        ..PullReport::default()
    };
    assert_eq!(
        summarize_pull_report(&first_pull, "h").message,
        "Pulled 2 file(s)"
    );
    let empty = PullReport {
        empty_repository: true,
        ..PullReport::default()
    };
    assert_eq!(
        summarize_pull_report(&empty, "h").message,
        "Remote repository is empty"
    );

    let conflicted = PullReport {
        downloaded: 1,
        conflicts: vec![
            "Notatki/żółw.md".to_owned(),
            "Dziennik/2026-03-29.md".to_owned(),
        ],
        up_to_date: true,
        ..PullReport::default()
    };
    let dto = summarize_pull_report(&conflicted, "h");
    assert!(dto.ok);
    assert_eq!(dto.message, "Pulled 1 file(s) with 2 conflict(s)");
    assert_eq!(dto.conflicts, conflicted.conflicts);

    let file_errors = PullReport {
        downloaded: 1,
        errors: vec![brulion_github::reposync::FileProblem {
            path: "Zdjęcia/łąka.png".to_owned(),
            code: "write-failed".to_owned(),
            message: "disk full".to_owned(),
        }],
        ..PullReport::default()
    };
    let dto = summarize_pull_report(&file_errors, "h");
    assert!(!dto.ok);
    assert_eq!(dto.message, "Pull finished with 1 file error(s): disk full");

    let refused = PullReport {
        refused: "remote-empty".to_owned(),
        downloaded: 3,
        ..PullReport::default()
    };
    let dto = summarize_pull_report(&refused, "h");
    assert!(!dto.ok);
    assert_eq!(dto.pulled_files, 3);
    assert_eq!(dto.message, format_github_refusal("remote-empty"));

    // An error outranks a refusal.
    let errored = PullReport {
        refused: "busy".to_owned(),
        error: gh_error(GitHubErrorCode::Auth, 401, ""),
        ..PullReport::default()
    };
    assert_eq!(
        summarize_pull_report(&errored, "h").message,
        format_github_error(&errored.error)
    );
}

#[test]
fn summarize_commit_report_merges_pull_and_push_results() {
    let synced = CommitReport {
        pull: PullReport {
            commit: "pull-sha".to_owned(),
            downloaded: 2,
            conflicts: vec!["a.md".to_owned()],
            ..PullReport::default()
        },
        commit: "push-sha".to_owned(),
        committed: vec![
            "Notatki/ćma.md".to_owned(),
            "b.md".to_owned(),
            "c.md".to_owned(),
        ],
        conflicts_pending: vec!["a.md".to_owned(), "Notatki/źrebię.md".to_owned()],
        ..CommitReport::default()
    };
    let dto = summarize_commit_report(&synced, "fallback");
    assert!(dto.ok);
    assert_eq!((dto.pulled_files, dto.pushed_files), (2, 3));
    assert_eq!(dto.head_sha, "push-sha");
    assert_eq!(dto.message, "Synced (↓2 ↑3)");
    assert_eq!(
        dto.conflicts,
        vec!["a.md".to_owned(), "Notatki/źrebię.md".to_owned()]
    );

    let pulled_only = CommitReport {
        pull: PullReport {
            commit: "pull-sha".to_owned(),
            merged: 4,
            ..PullReport::default()
        },
        nothing_to_commit: true,
        ..CommitReport::default()
    };
    let dto = summarize_commit_report(&pulled_only, "fallback");
    assert_eq!(dto.head_sha, "pull-sha");
    assert_eq!(dto.message, "Pulled 4 file(s); no local changes to push");

    let idle = CommitReport {
        nothing_to_commit: true,
        ..CommitReport::default()
    };
    let dto = summarize_commit_report(&idle, "fallback");
    assert_eq!(dto.head_sha, "fallback");
    assert_eq!(dto.message, "Already up to date");

    let proposed = CommitReport {
        committed: vec!["x.md".to_owned()],
        proposal: Some(brulion_github::reposync::Proposal {
            url: QUrl::new("https://github.com/jan/notatki/pull/7"),
            ..brulion_github::reposync::Proposal::default()
        }),
        ..CommitReport::default()
    };
    let dto = summarize_commit_report(&proposed, "h");
    assert_eq!(
        dto.proposal_url.as_deref(),
        Some("https://github.com/jan/notatki/pull/7")
    );
    assert_eq!(
        dto.message,
        "Proposal created (1 file(s)): https://github.com/jan/notatki/pull/7"
    );
    let no_url = CommitReport {
        proposal: Some(brulion_github::reposync::Proposal::default()),
        nothing_to_commit: true,
        ..CommitReport::default()
    };
    assert_eq!(summarize_commit_report(&no_url, "h").proposal_url, None);

    // Failure precedence: own error, own refusal, the pull's error, the pull's refusal.
    let mut failed = CommitReport {
        error: gh_error(GitHubErrorCode::Forbidden, 403, ""),
        refused: "read-only".to_owned(),
        pull: PullReport {
            error: gh_error(GitHubErrorCode::Timeout, 0, ""),
            refused: "busy".to_owned(),
            ..PullReport::default()
        },
        ..CommitReport::default()
    };
    let messages = [
        format_github_error(&failed.error),
        format_github_refusal("read-only"),
        format_github_error(&failed.pull.error),
        format_github_refusal("busy"),
    ];
    for (step, want) in messages.iter().enumerate() {
        let dto = summarize_commit_report(&failed, "h");
        assert!(!dto.ok, "step {step}");
        assert_eq!(&dto.message, want, "step {step}");
        match step {
            0 => failed.error = GitHubError::default(),
            1 => failed.refused.clear(),
            2 => failed.pull.error = GitHubError::default(),
            _ => {}
        }
    }
}

#[test]
fn build_file_diff_preview_of_added_and_deleted_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = normalize_root_str(&dir.path().to_string_lossy());
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&root, "", fs, clock);
    vault.open().unwrap();
    let body: String = (1..=100)
        .map(|n| format!("Linia {n}: ąćęłńóśźż\n"))
        .collect();
    fs::write(dir.path().join("Żółw.md"), &body).unwrap();

    let added = build_file_diff_preview(&mut vault, "Żółw.md", ChangeKind::Added);
    let lines: Vec<&str> = added.lines().collect();
    assert_eq!(lines[0], "--- /dev/null");
    assert_eq!(lines[1], "+++ b/Żółw.md");
    assert_eq!(lines[2], "+Linia 1: ąćęłńóśźż");
    // At most 80 lines of content.
    assert_eq!(lines.len(), 2 + 80);
    assert_eq!(lines[81], "+Linia 80: ąćęłńóśźż");

    assert_eq!(
        build_file_diff_preview(&mut vault, "Notatki/źrebię.md", ChangeKind::Deleted),
        "--- a/Notatki/źrebię.md\n+++ /dev/null\n@@ deleted file @@"
    );
    // A file that cannot be read previews as empty.
    assert_eq!(
        build_file_diff_preview(&mut vault, "brak.md", ChangeKind::Added),
        "--- /dev/null\n+++ b/brak.md\n"
    );
}

#[test]
fn github_sync_now_records_sync_version_history_without_watcher() {
    use std::collections::BTreeMap;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::AtomicBool;
    use std::thread;

    use brulion_app_shell::{HistoryListResult, HistoryReadResult, PlatformKind};
    use brulion_github::gitobjects::blob_sha;
    use brulion_vault::History;
    use serde_json::json;

    struct MockRepoState {
        head_commit: String,
        commits: HashMap<String, String>,
        trees: HashMap<String, Vec<(String, String, usize)>>,
        blobs: HashMap<String, Vec<u8>>,
    }

    impl MockRepoState {
        fn new() -> Self {
            Self {
                head_commit: String::new(),
                commits: HashMap::new(),
                trees: HashMap::new(),
                blobs: HashMap::new(),
            }
        }

        fn publish_commit(
            &mut self,
            commit_sha: &str,
            tree_sha: &str,
            files: BTreeMap<&str, &[u8]>,
        ) {
            let mut entries = Vec::with_capacity(files.len());
            for (path, bytes) in files {
                let sha = blob_sha(bytes);
                self.blobs
                    .entry(sha.clone())
                    .or_insert_with(|| bytes.to_vec());
                entries.push((path.to_owned(), sha, bytes.len()));
            }
            self.trees.insert(tree_sha.to_owned(), entries);
            self.commits
                .insert(commit_sha.to_owned(), tree_sha.to_owned());
            self.head_commit = commit_sha.to_owned();
        }
    }

    struct MockForgejoServer {
        url: String,
        addr: std::net::SocketAddr,
        state: Arc<Mutex<MockRepoState>>,
        stop: Arc<AtomicBool>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl MockForgejoServer {
        fn start(initial: MockRepoState) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let url = format!("http://127.0.0.1:{}", addr.port());
            let state = Arc::new(Mutex::new(initial));
            let stop = Arc::new(AtomicBool::new(false));
            let state_bg = Arc::clone(&state);
            let stop_bg = Arc::clone(&stop);

            let handle = thread::spawn(move || {
                for incoming in listener.incoming() {
                    if stop_bg.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(mut stream) = incoming else {
                        continue;
                    };
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                    let mut buf = [0u8; 8192];
                    let Ok(n) = stream.read(&mut buf) else {
                        continue;
                    };
                    if n == 0 {
                        continue;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let raw_target = first_line.split_whitespace().nth(1).unwrap_or("");
                    let path = raw_target.split('?').next().unwrap_or("");

                    let (status, body) = {
                        let repo = state_bg.lock().unwrap_or_else(|e| e.into_inner());
                        let prefix = "/api/v1/repos/jan/notes";
                        if path == format!("{prefix}/branches/main") {
                            (
                                "200 OK",
                                json!({ "commit": { "id": repo.head_commit } }).to_string(),
                            )
                        } else if let Some(commit_id) =
                            path.strip_prefix(&format!("{prefix}/git/commits/"))
                        {
                            match repo.commits.get(commit_id) {
                                Some(tree_sha) => (
                                    "200 OK",
                                    json!({ "commit": { "tree": { "sha": tree_sha } } })
                                        .to_string(),
                                ),
                                None => {
                                    ("404 Not Found", json!({ "message": "commit" }).to_string())
                                }
                            }
                        } else if let Some(tree_sha) =
                            path.strip_prefix(&format!("{prefix}/git/trees/"))
                        {
                            match repo.trees.get(tree_sha) {
                                Some(entries) => {
                                    let items: Vec<_> = entries
                                        .iter()
                                        .map(|(p, sha, size)| {
                                            json!({
                                                "path": p,
                                                "mode": "100644",
                                                "type": "blob",
                                                "sha": sha,
                                                "size": size,
                                            })
                                        })
                                        .collect();
                                    (
                                        "200 OK",
                                        json!({
                                            "sha": tree_sha,
                                            "truncated": false,
                                            "tree": items,
                                        })
                                        .to_string(),
                                    )
                                }
                                None => ("404 Not Found", json!({ "message": "tree" }).to_string()),
                            }
                        } else if let Some(sha) = path.strip_prefix(&format!("{prefix}/git/blobs/"))
                        {
                            match repo.blobs.get(sha) {
                                Some(bytes) => (
                                    "200 OK",
                                    json!({
                                        "sha": sha,
                                        "content": brulion_qt::base64::encode(bytes),
                                        "encoding": "base64",
                                    })
                                    .to_string(),
                                ),
                                None => ("404 Not Found", json!({ "message": "blob" }).to_string()),
                            }
                        } else {
                            ("404 Not Found", json!({ "message": path }).to_string())
                        }
                    };

                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                }
            });

            Self {
                url,
                addr,
                state,
                stop,
                handle: Some(handle),
            }
        }
    }

    impl Drop for MockForgejoServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            let _ = TcpStream::connect(self.addr);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    for platform in [PlatformKind::Linux, PlatformKind::Android] {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik zażółć");
        let state_path = tmp.path().join("config").join("shell-state.json");
        let docs_dir = tmp.path().join("docs");
        let shared_app_data = tmp.path().join("shared-app-data");
        let android_app_data = tmp.path().join("android-private-data");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(state_path.parent().unwrap()).unwrap();

        let replaced_page = "Zażółć gęślą.md";
        let replaced_original = "# Stara treść\nPierwszy wiersz: żółw\nDrugi wiersz: źdźbło\n";
        let replaced_remote = "# Jedna linia\n";

        let merged_page = "Wspólna ąę.md";
        let merged_base = "Wiersz 1: początkowy\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: koniec\n";
        let merged_local =
            "Wiersz 1: zmiana lokalna żółć\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: koniec\n";
        let merged_remote =
            "Wiersz 1: początkowy\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: zmiana zdalna gęś\n";
        let merged_expected = "Wiersz 1: zmiana lokalna żółć\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: zmiana zdalna gęś\n";

        let untouched_page = "Niezmieniona śńź.md";
        let untouched_text = "# Bez zmian\nTreść zostaje taka sama.\n";

        fs::write(vault_dir.join(replaced_page), replaced_original).unwrap();
        fs::write(vault_dir.join(merged_page), merged_base).unwrap();
        fs::write(vault_dir.join(untouched_page), untouched_text).unwrap();

        let mut repo = MockRepoState::new();
        let commit1 = "1111111111111111111111111111111111111111";
        let tree1 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        repo.publish_commit(
            commit1,
            tree1,
            BTreeMap::from([
                (replaced_page, replaced_original.as_bytes()),
                (merged_page, merged_base.as_bytes()),
                (untouched_page, untouched_text.as_bytes()),
            ]),
        );
        let server = MockForgejoServer::start(repo);

        let shared_str = shared_app_data.to_string_lossy().into_owned();
        let device_state = crate::backend::device_state_config_for_platform(
            platform,
            &shared_str,
            Some(&android_app_data),
        );
        assert!(device_state.is_some());

        let backend = AppBackend::with_persisted_and_legacy(
            Some(state_path.clone()),
            crate::paths::load_vault_state(&state_path),
            Some(vault_dir.clone()),
            Some(docs_dir),
            None,
            device_state,
        );

        let expected_base = match platform {
            PlatformKind::Android => &android_app_data,
            _ => &shared_app_data,
        };
        let device_state_dir = backend
            .device_state_dir()
            .expect("open vault must have device_state_dir")
            .to_owned();
        assert!(
            Path::new(&device_state_dir).starts_with(expected_base),
            "platform {platform:?}: device_state_dir {device_state_dir} must live under {}",
            expected_base.display()
        );

        let mut integrations = IntegrationsState::with_state_path(Some(state_path));
        integrations
            .set_github_config(PersistedGitHubConfig {
                host_kind: GitHostKind::Forgejo,
                api_base_url: server.url.clone(),
                owner: "jan".to_owned(),
                repo: "notes".to_owned(),
                branch: "main".to_owned(),
                token: "test-token".to_owned(),
                ..PersistedGitHubConfig::default()
            })
            .unwrap();

        let app = tauri::test::mock_app();
        app.manage(Mutex::new(backend));
        app.manage(Mutex::new(integrations));
        let handle = app.handle().clone();

        let run_pass = || {
            tauri::async_runtime::block_on(github_sync_now(
                handle.clone(),
                GitHubSyncMode::Pull,
                None,
            ))
            .expect("github_sync_now")
        };
        let list_history = |page_id: &str| -> HistoryListResult {
            let state = app.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            serde_json::from_value(
                backend
                    .dispatch("history.list", json!({ "pageId": page_id }))
                    .expect("history.list"),
            )
            .expect("HistoryListResult")
        };
        let read_history = |page_id: &str, snapshot_id: &str| -> HistoryReadResult {
            let state = app.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            serde_json::from_value(
                backend
                    .dispatch(
                        "history.read",
                        json!({ "pageId": page_id, "snapshotId": snapshot_id }),
                    )
                    .expect("history.read"),
            )
            .expect("HistoryReadResult")
        };

        // Pass 1: initial pull matching local files establishes the common base.
        let run1 = run_pass();
        assert!(
            run1.ok,
            "platform {platform:?} run1 failed: {}",
            run1.message
        );
        assert!(list_history(replaced_page).entries.is_empty());
        assert!(list_history(merged_page).entries.is_empty());
        assert!(list_history(untouched_page).entries.is_empty());

        // Pass 2: unchanged pull adds no versions.
        let run2 = run_pass();
        assert!(
            run2.ok,
            "platform {platform:?} run2 failed: {}",
            run2.message
        );
        assert_eq!(run2.pulled_files, 0);
        assert!(list_history(replaced_page).entries.is_empty());
        assert!(list_history(merged_page).entries.is_empty());
        assert!(list_history(untouched_page).entries.is_empty());

        // Pass 3: remote replaces one Polish-named page; both sides edit another page on
        // non-overlapping lines so GitHub pull performs a 3-way merge.
        {
            let mut repo = server.state.lock().unwrap_or_else(|e| e.into_inner());
            let commit2 = "2222222222222222222222222222222222222222";
            let tree2 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
            repo.publish_commit(
                commit2,
                tree2,
                BTreeMap::from([
                    (replaced_page, replaced_remote.as_bytes()),
                    (merged_page, merged_remote.as_bytes()),
                    (untouched_page, untouched_text.as_bytes()),
                ]),
            );
        }
        fs::write(vault_dir.join(merged_page), merged_local).unwrap();

        let run3 = run_pass();
        assert!(
            run3.ok,
            "platform {platform:?} run3 failed: {}",
            run3.message
        );
        assert!(
            run3.conflicts.is_empty(),
            "unexpected conflicts: {:?}",
            run3.conflicts
        );
        assert!(
            run3.pulled_files >= 2,
            "expected download + merge, got pulled_files={}",
            run3.pulled_files
        );
        assert_eq!(
            fs::read_to_string(vault_dir.join(replaced_page)).unwrap(),
            replaced_remote
        );
        assert_eq!(
            fs::read_to_string(vault_dir.join(merged_page)).unwrap(),
            merged_expected
        );

        // Both overwritten texts must be recorded with reason "sync" immediately (no watcher).
        let replaced_hist = list_history(replaced_page);
        assert_eq!(
            replaced_hist.entries.len(),
            1,
            "platform {platform:?}: expected 1 version for {replaced_page}, got {:?}",
            replaced_hist.entries
        );
        assert_eq!(replaced_hist.entries[0].reason, "sync");
        let replaced_snapshot = read_history(replaced_page, &replaced_hist.entries[0].id);
        assert_eq!(replaced_snapshot.content, replaced_original);

        let merged_hist = list_history(merged_page);
        assert_eq!(
            merged_hist.entries.len(),
            1,
            "platform {platform:?}: expected 1 version for {merged_page}, got {:?}",
            merged_hist.entries
        );
        assert_eq!(merged_hist.entries[0].reason, "sync");
        let merged_snapshot = read_history(merged_page, &merged_hist.entries[0].id);
        assert_eq!(merged_snapshot.content, merged_local);

        assert!(list_history(untouched_page).entries.is_empty());

        // Also verify directly on disk in the device state folder.
        let disk_history = History::new(
            Arc::new(StdFs::new()),
            Arc::new(SystemClock),
            &format!("{device_state_dir}/history"),
        );
        assert_eq!(disk_history.list(replaced_page).len(), 1);
        assert_eq!(disk_history.list(merged_page).len(), 1);
        assert!(disk_history.list(untouched_page).is_empty());

        // Pass 4: unchanged pull after download/merge adds no new versions.
        let run4 = run_pass();
        assert!(
            run4.ok,
            "platform {platform:?} run4 failed: {}",
            run4.message
        );
        assert_eq!(run4.pulled_files, 0);
        assert_eq!(list_history(replaced_page).entries.len(), 1);
        assert_eq!(list_history(merged_page).entries.len(), 1);
        assert!(list_history(untouched_page).entries.is_empty());

        // History stays strictly outside the notebook folder.
        assert!(!vault_dir.join(".brulion/state").exists());
        assert!(!vault_dir.join("history").exists());
    }
}
