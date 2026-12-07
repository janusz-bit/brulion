//! Port of `tests/app/shell/tst_workspace_github.cpp`: token validation/storage, Forgejo/Codeberg
//! & GitLab hosts, host API auto-detection, link/pull/commit/propose/history/version_at,
//! auto-commit, conflicts & refusals, not-found & empty repositories, openRepository as notebook,
//! and offline handling.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_sync::{
    FsSecretStore, GitHubEvent, MemorySettingsStore, SecretStore, SettingsStore, SyncRuntime,
    WorkspaceGitHub,
};
use brulion_host::{Http, HttpError, HttpResponse};
use brulion_qurl::Url;
use brulion_vault::fs::VaultFs;
use brulion_vault::{ChangeSource, MemFs};

use common::{
    FakeForgejo, FakeGitHub, FakeGitLab, Net, TestRuntime, forward_vault_changes_gh, open_vault,
};

struct Harness {
    rt: Rc<TestRuntime>,
    fs: MemFs,
    settings: Rc<MemorySettingsStore>,
    secrets: Rc<FsSecretStore>,
    github: FakeGitHub,
    forgejo: FakeForgejo,
    gitlab: FakeGitLab,
    offline: Rc<Cell<bool>>,
    http: Rc<dyn Http>,
}

impl Harness {
    fn new() -> Self {
        let rt = TestRuntime::new();
        let fs = MemFs::new();
        let settings = Rc::new(MemorySettingsStore::new());
        let secrets = Rc::new(FsSecretStore::new(Arc::new(fs.clone()) as Arc<dyn VaultFs>));
        let github = FakeGitHub::new();
        let forgejo = FakeForgejo::new(&github);
        let gitlab = FakeGitLab::new(&github);
        let offline = Rc::new(Cell::new(false));

        let gh_c = github.clone();
        let fj_c = forgejo.clone();
        let gl_c = gitlab.clone();
        let off_c = Rc::clone(&offline);
        let net = Net::new(move |req| {
            if off_c.get() {
                return Some(Err(HttpError::Network("Network unreachable".to_owned())));
            }
            let host = Url::new(&req.url).host();
            match host.as_str() {
                "codeberg.org" | "git.example.org" => Some(fj_c.handle(req)),
                "gitlab.com" => Some(gl_c.handle(req)),
                "nothing.example.org" => Some(Ok(HttpResponse {
                    status: 404,
                    headers: Vec::new(),
                    body: b"Not Found".to_vec(),
                })),
                _ => gh_c.handle(req),
            }
        });
        rt.add_net(&net);
        let http: Rc<dyn Http> = net as Rc<dyn Http>;
        Self {
            rt,
            fs,
            settings,
            secrets,
            github,
            forgejo,
            gitlab,
            offline,
            http,
        }
    }

    fn make_gh(&self) -> WorkspaceGitHub {
        let gh = WorkspaceGitHub::new(
            Rc::clone(&self.rt) as Rc<dyn SyncRuntime>,
            Rc::clone(&self.settings) as Rc<dyn SettingsStore>,
            Rc::clone(&self.secrets) as Rc<dyn SecretStore>,
            Arc::new(self.fs.clone()) as Arc<dyn VaultFs>,
        );
        gh.set_http(Some(Rc::clone(&self.http)));
        gh.set_token_file("/secrets/github-token");
        gh.set_notebooks_root("/notebooks/GitHub");
        gh.set_automatic(false);
        gh.set_language("en");
        gh
    }
}

fn wait_token_checked(rt: &Rc<TestRuntime>, gh: &WorkspaceGitHub) -> (bool, String) {
    let mut out = None;
    assert!(rt.run_until(|| {
        for ev in gh.take_events() {
            if let GitHubEvent::TokenChecked { ok, message } = ev {
                out = Some((ok, message));
            }
        }
        out.is_some()
    }));
    assert!(!gh.checking_token());
    out.unwrap()
}

fn wait_link_finished(rt: &Rc<TestRuntime>, gh: &WorkspaceGitHub) -> (bool, String) {
    let mut out = None;
    assert!(rt.run_until(|| {
        for ev in gh.take_events() {
            if let GitHubEvent::LinkFinished { ok, message } = ev {
                out = Some((ok, message));
            }
        }
        out.is_some()
    }));
    assert!(!gh.checking_link());
    out.unwrap()
}

fn wait_operation(
    rt: &Rc<TestRuntime>,
    gh: &WorkspaceGitHub,
    expected_op: &str,
) -> (bool, String, String) {
    let mut out = None;
    assert!(rt.run_until(|| {
        for ev in gh.take_events() {
            if let GitHubEvent::OperationFinished {
                operation,
                ok,
                message,
                tone,
            } = ev
                && operation == expected_op
            {
                out = Some((ok, message, tone));
            }
        }
        out.is_some()
    }));
    assert!(!gh.busy());
    out.unwrap()
}

#[test]
fn token() {
    let h = Harness::new();
    let gh = h.make_gh();

    // Empty / invalid format rejected immediately without network.
    gh.save_token("   ", "");
    let (ok, msg) = wait_token_checked(&h.rt, &gh);
    assert!(!ok);
    assert!(msg.contains("token"));

    gh.save_token("has a space", "");
    let (ok, _msg) = wait_token_checked(&h.rt, &gh);
    assert!(!ok);

    // Bad token rejected by GitHub.
    gh.save_token("ghp_wrong_token", "");
    let (ok, msg) = wait_token_checked(&h.rt, &gh);
    assert!(!ok);
    assert!(msg.contains("GitHub"));
    assert!(!gh.signed_in());

    // Valid token with surrounding whitespace trimmed and saved.
    let valid = h.github.token();
    gh.save_token(&format!("  {valid}  \n"), "");
    let (ok, msg) = wait_token_checked(&h.rt, &gh);
    assert!(ok, "{msg}");
    assert!(gh.signed_in());
    assert_eq!(gh.login(), h.github.login());

    // New controller reads the saved token and login.
    let gh2 = h.make_gh();
    assert!(gh2.signed_in());
    assert_eq!(gh2.login(), h.github.login());

    // Token without repo/public_repo scope warns read-only.
    h.github.set_scopes(Some("read:user"));
    gh.save_token(&valid, "");
    let (ok, msg) = wait_token_checked(&h.rt, &gh);
    assert!(ok);
    assert!(msg.contains("only read"), "{msg}");
    h.github.set_scopes(Some("repo"));

    // Forget removes token and login.
    gh.forget_token();
    assert!(!gh.signed_in());
    assert!(gh.login().is_empty());
    let gh3 = h.make_gh();
    assert!(!gh3.signed_in());
}

#[test]
fn other_servers() {
    let cases = [
        (
            "Codeberg/Forgejo",
            "https://codeberg.org/jan/notatki",
            "codeberg.org",
            "/secrets/github-token-codeberg.org",
        ),
        (
            "GitLab",
            "https://gitlab.com/jan/notatki",
            "gitlab.com",
            "/secrets/github-token-gitlab.com",
        ),
    ];

    for (label, url, host_name, expected_token_file) in cases {
        let h = Harness::new();
        h.github.create_repo(
            "jan",
            "notatki",
            &[("Notatka.md", "Z innego serwera: żółć.\n".as_bytes())],
        );
        let (vault, store) = open_vault(&h.fs, "/vault", "/state", h.rt.wall_ms());
        let gh = h.make_gh();
        gh.attach(Rc::clone(&vault), Rc::clone(&store));

        // Parse address & account_for
        let parsed = gh.parse_address(url);
        assert!(parsed.valid, "{label}");
        assert_eq!(parsed.host_name, host_name, "{label}");
        let acc = gh.account_for(url).expect("account_for");
        assert_eq!(acc.host_name, host_name);
        assert!(!acc.signed_in);
        assert!(!acc.token_url.is_empty());

        // Save token for that server while GitHub is still the active server.
        let tok = h.github.token();
        gh.save_token(&tok, url);
        let (ok, msg) = wait_token_checked(&h.rt, &gh);
        assert!(ok, "{label}: {msg}");
        assert_eq!(h.secrets.read(expected_token_file), tok);
        // Active server is still GitHub, so GitHub is still unsigned in.
        assert_eq!(gh.host_name(), "GitHub");
        assert!(!gh.signed_in());

        // Link notebook to the other server -> switches active server & token.
        gh.link_notebook(url, "", "");
        let (ok, msg) = wait_link_finished(&h.rt, &gh);
        assert!(ok, "{label}: {msg}");
        assert!(gh.linked());
        assert_eq!(gh.host_name(), host_name);
        assert!(gh.signed_in());

        // Pull
        gh.pull();
        let (ok, msg, _) = wait_operation(&h.rt, &gh, "pull");
        assert!(ok, "{label}: {msg}");
        assert_eq!(
            vault.borrow_mut().read_text("Notatka.md").as_deref(),
            Some("Z innego serwera: żółć.\n")
        );

        // Edit & commit
        vault
            .borrow_mut()
            .write_text("Nowa.md", "Dodana lokalnie.\n", ChangeSource::App);
        forward_vault_changes_gh(&vault, &gh);
        gh.refresh_changes();
        assert_eq!(gh.change_count(), 1);
        gh.commit("Dodano notatkę", &[]);
        let (ok, msg, _) = wait_operation(&h.rt, &gh, "commit");
        assert!(ok, "{label}: {msg}");
        assert_eq!(
            h.github.file("jan/notatki", "main", "Nowa.md"),
            Some(b"Dodana lokalnie.\n".to_vec())
        );

        // Reload in fresh controller -> keeps server and link.
        let gh2 = h.make_gh();
        gh2.attach(Rc::clone(&vault), Rc::clone(&store));
        assert!(gh2.linked());
        assert_eq!(gh2.host_name(), host_name);
        assert!(gh2.signed_in());

        // Unlink returns active server to GitHub.
        gh2.unlink();
        assert!(!gh2.linked());
        assert_eq!(gh2.host_name(), "GitHub");
    }
}

#[test]
fn server_told_by_its_api() {
    let h = Harness::new();
    h.github.create_repo("jan", "notatki", &[("A.md", b"a\n")]);
    let (vault, store) = open_vault(&h.fs, "/vault", "/state", h.rt.wall_ms());
    let gh = h.make_gh();
    gh.attach(Rc::clone(&vault), Rc::clone(&store));

    // git.example.org answers /api/v1/version -> detected as Forgejo.
    gh.link_notebook("https://git.example.org/jan/notatki", "", "");
    let (ok, msg) = wait_link_finished(&h.rt, &gh);
    assert!(ok, "{msg}");
    assert_eq!(gh.host_name(), "git.example.org");

    // nothing.example.org answers 404 to both APIs -> refused.
    gh.unlink();
    gh.link_notebook("https://nothing.example.org/jan/notatki", "", "");
    let (ok, msg) = wait_link_finished(&h.rt, &gh);
    assert!(!ok);
    assert!(msg.contains("nothing.example.org"), "{msg}");
}

#[test]
fn link_pull_commit_and_propose() {
    let h = Harness::new();
    h.github.create_repo_on(
        "jan",
        "notatki",
        &[("Dziennik/Żółw.md", "Pierwszy wpis.\n".as_bytes())],
        "feature/x",
        false,
    );
    let (vault, store) = open_vault(&h.fs, "/vault", "/state", h.rt.wall_ms());
    let gh = h.make_gh();
    gh.attach(Rc::clone(&vault), Rc::clone(&store));

    // Save token
    gh.save_token(&h.github.token(), "");
    assert!(wait_token_checked(&h.rt, &gh).0);

    // Link using URL containing branch with "/" and folder
    gh.link_notebook(
        "https://github.com/jan/notatki/tree/feature/x/Dziennik",
        "",
        "",
    );
    let (ok, msg) = wait_link_finished(&h.rt, &gh);
    assert!(ok, "{msg}");
    assert_eq!(gh.repository(), "jan/notatki");
    assert_eq!(gh.branch(), "feature/x");
    assert_eq!(gh.folder(), "Dziennik");
    assert!(gh.link_text().contains("feature/x"));
    assert!(gh.link_text().contains("Dziennik"));

    // Pull
    gh.pull();
    let (ok, _, _) = wait_operation(&h.rt, &gh, "pull");
    assert!(ok);
    assert_eq!(
        vault.borrow_mut().read_text("Żółw.md").as_deref(),
        Some("Pierwszy wpis.\n")
    );
    assert!(!gh.head_text().is_empty());
    assert!(!gh.head_url().is_empty());

    // Create two local changes: leave out all -> refused; leave out one -> commits the other.
    vault
        .borrow_mut()
        .write_text("A.md", "Alpha\n", ChangeSource::App);
    vault
        .borrow_mut()
        .write_text("B.md", "Beta\n", ChangeSource::App);
    forward_vault_changes_gh(&vault, &gh);
    gh.refresh_changes();
    assert_eq!(gh.change_count(), 2);

    gh.commit("Puste", &["A.md".to_owned(), "B.md".to_owned()]);
    let (ok, msg, tone) = wait_operation(&h.rt, &gh, "commit");
    assert!(!ok);
    assert_eq!(tone, "warning");
    assert!(msg.contains("at least one"), "{msg}");

    gh.commit("Tylko A", &["B.md".to_owned()]);
    let (ok, msg, _) = wait_operation(&h.rt, &gh, "commit");
    assert!(ok, "{msg}");
    assert_eq!(
        h.github.file("jan/notatki", "feature/x", "Dziennik/A.md"),
        Some(b"Alpha\n".to_vec())
    );
    assert!(
        h.github
            .file("jan/notatki", "feature/x", "Dziennik/B.md")
            .is_none()
    );
    assert_eq!(gh.change_count(), 1);

    // Check RepoSync::history and version_at directly via repo_sync().
    let repo_sync = gh.repo_sync().expect("repo_sync");
    let commits_out = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&commits_out);
    repo_sync.history(
        "A.md",
        10,
        Box::new(move |err, list| *slot.borrow_mut() = Some((err, list))),
    );
    assert!(h.rt.run_until(|| commits_out.borrow().is_some()));
    let (err, commits) = commits_out.borrow().clone().unwrap();
    assert!(!err.is_error());
    assert_eq!(commits.len(), 1);

    let ver_out = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&ver_out);
    repo_sync.version_at(
        "A.md",
        &commits[0].sha,
        Box::new(move |err, bytes| *slot.borrow_mut() = Some((err, bytes))),
    );
    assert!(h.rt.run_until(|| ver_out.borrow().is_some()));
    let (err, bytes) = ver_out.borrow().clone().unwrap();
    assert!(!err.is_error());
    assert_eq!(bytes, b"Alpha\n");

    // Propose remaining change B.md as a pull request.
    gh.propose("Propozycja B", "Opis", &[]);
    let (ok, msg, _) = wait_operation(&h.rt, &gh, "propose");
    assert!(ok, "{msg}");
    let proposal = gh.proposal().expect("open proposal");
    assert!(proposal.open);
    assert_eq!(proposal.state, "open");
    assert_eq!(proposal.number, 1);

    // Merge PR on server, pull -> proposal shows merged, forget_proposal clears it.
    h.github.merge(proposal.number);
    gh.pull();
    let (ok, _, _) = wait_operation(&h.rt, &gh, "pull");
    assert!(ok);
    let merged = gh.proposal().expect("merged proposal");
    assert_eq!(merged.state, "merged");
    assert!(!merged.open);
    gh.forget_proposal();
    assert!(gh.proposal().is_none());

    // Unlink
    gh.unlink();
    assert!(!gh.linked());
    assert!(gh.app_status().is_none());
}

#[test]
fn auto_commit() {
    let h = Harness::new();
    h.github
        .create_repo("jan", "notatki", &[("Start.md", b"1\n")]);
    let (vault, store) = open_vault(&h.fs, "/vault", "/state", h.rt.wall_ms());
    let gh = h.make_gh();
    gh.attach(Rc::clone(&vault), Rc::clone(&store));
    gh.save_token(&h.github.token(), "");
    assert!(wait_token_checked(&h.rt, &gh).0);
    gh.link_notebook("jan/notatki", "", "");
    assert!(wait_link_finished(&h.rt, &gh).0);
    gh.pull();
    assert!(wait_operation(&h.rt, &gh, "pull").0);

    // Auto-commit off by default: edits do not commit.
    assert_eq!(gh.auto_commit_minutes(), 0);
    vault
        .borrow_mut()
        .write_text("Start.md", "2\n", ChangeSource::App);
    forward_vault_changes_gh(&vault, &gh);
    h.rt.advance_ms(5_000);
    assert_eq!(
        h.github.file("jan/notatki", "main", "Start.md"),
        Some(b"1\n".to_vec())
    );

    // Turn on with short test delay (1000ms) and edit -> commits automatically!
    gh.set_auto_commit_minutes(5);
    assert_eq!(gh.auto_commit_minutes(), 5);
    gh.set_auto_commit_delay_ms(1_000);
    vault
        .borrow_mut()
        .write_text("Start.md", "3\n", ChangeSource::App);
    forward_vault_changes_gh(&vault, &gh);

    assert!(h.rt.run_until(|| {
        h.github.file("jan/notatki", "main", "Start.md") == Some(b"3\n".to_vec())
    }));
    let head = h.github.head("jan/notatki", "main");
    assert_eq!(h.github.message_of(&head), gh.default_commit_message(1));

    // Turn off again -> further edits stay local.
    gh.set_auto_commit_minutes(0);
    vault
        .borrow_mut()
        .write_text("Start.md", "4\n", ChangeSource::App);
    forward_vault_changes_gh(&vault, &gh);
    h.rt.advance_ms(5_000);
    assert_eq!(
        h.github.file("jan/notatki", "main", "Start.md"),
        Some(b"3\n".to_vec())
    );
}

#[test]
fn conflicts_and_refusals() {
    let h = Harness::new();
    // Repository owned by someone else -> read-only for jan.
    h.github
        .create_repo("ania", "wspolne", &[("Nota.md", b"baza\n")]);
    let (vault, store) = open_vault(&h.fs, "/vault", "/state", h.rt.wall_ms());
    let gh = h.make_gh();
    gh.attach(Rc::clone(&vault), Rc::clone(&store));

    gh.link_notebook("ania/wspolne", "", "");
    assert!(wait_link_finished(&h.rt, &gh).0);
    gh.pull();
    assert!(wait_operation(&h.rt, &gh, "pull").0);

    // No token -> commit refused with "no-token" warning.
    vault
        .borrow_mut()
        .write_text("Nota.md", "lokalna\n", ChangeSource::App);
    forward_vault_changes_gh(&vault, &gh);
    gh.refresh_changes();
    gh.commit("Bez tokenu", &[]);
    let (ok, msg, tone) = wait_operation(&h.rt, &gh, "commit");
    assert!(!ok);
    assert_eq!(tone, "warning");
    assert!(msg.contains("token"), "{msg}");

    // Read-only token -> commit refused with "read-only".
    gh.save_token(&h.github.token(), "");
    assert!(wait_token_checked(&h.rt, &gh).0);
    // Token save triggers a pull on the active linked repo; wait for it.
    assert!(h.rt.run_until(|| !gh.busy()));
    gh.commit("Tylko do odczytu", &[]);
    let (ok, msg, tone) = wait_operation(&h.rt, &gh, "commit");
    assert!(!ok);
    assert_eq!(tone, "warning");
    assert!(msg.contains("propose"), "{msg}");

    // Conflicting edit on server -> pull creates conflict copy -> propose refused until resolved.
    h.github
        .push("ania/wspolne", "main", &[("Nota.md", Some(b"zdalna\n"))]);
    gh.pull();
    let (ok, _msg, tone) = wait_operation(&h.rt, &gh, "pull");
    assert!(ok);
    assert_eq!(tone, "warning");
    gh.propose("Z konfliktem", "", &[]);
    let (ok, msg, tone) = wait_operation(&h.rt, &gh, "propose");
    assert!(!ok);
    assert_eq!(tone, "warning");
    assert!(msg.contains("conflict"), "{msg}");

    // Error/problem text coverage.
    for code in [
        "auth",
        "forbidden",
        "rate-limited",
        "not-found",
        "not-fast-forward",
        "validation",
        "server",
        "network",
        "timeout",
        "parse",
        "integrity",
        "too-large",
        "cancelled",
        "busy",
        "not-linked",
        "vault-unavailable",
        "remote-empty",
        "conflicts",
        "pull-incomplete",
        "local-empty",
        "no-token",
        "read-only",
        "proposal-moved",
    ] {
        assert!(
            !gh.error_text(code, "", 0, -1).is_empty(),
            "empty error_text for {code}"
        );
    }
    for code in [
        "too-large",
        "lfs",
        "symlink",
        "submodule",
        "case-clash",
        "name",
        "download-failed",
        "integrity",
        "read-failed",
        "write-failed",
        "changed-meanwhile",
        "conflict-copy-failed",
    ] {
        assert!(
            !gh.problem_text(code).is_empty(),
            "empty problem_text for {code}"
        );
    }
}

#[test]
fn not_found_and_empty() {
    let h = Harness::new();
    h.github
        .create_repo_on("jan", "tajne", &[("S.md", b"secret\n")], "main", true);
    h.github.create_repo("jan", "puste", &[]);
    h.github.with_repo("jan/puste", |r| r.branches.clear());

    let (vault, store) = open_vault(&h.fs, "/vault", "/state", h.rt.wall_ms());
    let gh = h.make_gh();
    gh.attach(Rc::clone(&vault), Rc::clone(&store));

    // Invalid address, bad branch, bad folder
    gh.link_notebook("not a repo", "", "");
    assert!(!wait_link_finished(&h.rt, &gh).0);
    gh.link_notebook("jan/puste", "bad..branch", "");
    assert!(!wait_link_finished(&h.rt, &gh).0);
    gh.link_notebook("jan/puste", "", "../escape");
    assert!(!wait_link_finished(&h.rt, &gh).0);

    // Missing repo & private repo without token
    gh.link_notebook("jan/nie-istnieje", "", "");
    assert!(!wait_link_finished(&h.rt, &gh).0);
    gh.link_notebook("jan/tajne", "", "");
    let (ok, msg) = wait_link_finished(&h.rt, &gh);
    assert!(!ok);
    assert!(
        msg.contains("private") || msg.contains("not found"),
        "{msg}"
    );

    // With token: private repo works, missing branch fails, empty repo succeeds with empty message.
    gh.save_token(&h.github.token(), "");
    assert!(wait_token_checked(&h.rt, &gh).0);

    gh.link_notebook("jan/tajne", "missing-branch", "");
    let (ok, msg) = wait_link_finished(&h.rt, &gh);
    assert!(!ok);
    assert!(msg.contains("missing-branch"), "{msg}");

    gh.link_notebook("jan/tajne", "main", "");
    assert!(wait_link_finished(&h.rt, &gh).0);

    gh.link_notebook("jan/puste", "main", "");
    let (ok, msg) = wait_link_finished(&h.rt, &gh);
    assert!(ok, "{msg}");
    assert!(msg.contains("empty"), "{msg}");
}

#[test]
fn open_repository_as_notebook() {
    let h = Harness::new();
    h.github.create_repo(
        "jan",
        "notatki",
        &[("Praca/A.md", b"a\n"), ("Dom/B.md", b"b\n")],
    );
    let gh = h.make_gh();

    assert_eq!(
        gh.suggested_folder("jan/notatki", "Praca"),
        "/notebooks/GitHub/jan/notatki – Praca"
    );
    assert_eq!(gh.suggested_folder("bad address", ""), "");

    let prepare = |addr: &str, branch: &str, folder: &str, local: &str| -> Result<String, String> {
        let _ = gh.take_events();
        gh.open_repository(addr, branch, folder, local);
        let mut res = None;
        assert!(h.rt.run_until(|| {
            for ev in gh.take_events() {
                match ev {
                    GitHubEvent::NotebookPrepared { path } => res = Some(Ok(path)),
                    GitHubEvent::PrepareFailed { message } => res = Some(Err(message)),
                    _ => {}
                }
            }
            res.is_some()
        }));
        res.unwrap()
    };

    // First open chooses suggested folder.
    let path1 = prepare("jan/notatki", "", "Praca", "").expect("prepared 1");
    assert_eq!(path1, "/notebooks/GitHub/jan/notatki – Praca");

    // Reopening the exact same link reuses the same folder.
    let path1_again = prepare("jan/notatki", "", "Praca", "").expect("prepared 1 again");
    assert_eq!(path1_again, path1);

    // If the folder is taken by unrelated local notes, picks the next free name ("… 2").
    h.fs.mkdir_p("/notebooks/GitHub/jan/notatki");
    h.fs.write_file("/notebooks/GitHub/jan/notatki/Own.md", b"mine\n", None);
    let path2 = prepare("jan/notatki", "", "", "").expect("prepared 2");
    assert_eq!(path2, "/notebooks/GitHub/jan/notatki 2");

    // Explicit local folder is used as given.
    let explicit = prepare("jan/notatki", "", "Dom", "/custom/folder").expect("explicit");
    assert_eq!(explicit, "/custom/folder");
}

#[test]
fn offline_is_not_an_error() {
    let h = Harness::new();
    h.github.create_repo("jan", "notatki", &[("A.md", b"a\n")]);
    let (vault, store) = open_vault(&h.fs, "/vault", "/state", h.rt.wall_ms());
    let gh = h.make_gh();
    gh.attach(Rc::clone(&vault), Rc::clone(&store));
    gh.link_notebook("jan/notatki", "", "");
    assert!(wait_link_finished(&h.rt, &gh).0);

    h.offline.set(true);
    gh.pull();
    let (ok, _msg, _tone) = wait_operation(&h.rt, &gh, "pull");
    assert!(!ok);
    assert_eq!(gh.state(), "offline");
    assert!(gh.last_error_code().is_empty());
    assert!(gh.last_error().is_empty());
    let app = gh.app_status().expect("app_status");
    assert_eq!(app.state, "offline");
    assert_eq!(app.icon, "git-branch");
}
