//! `GitClient` (`gitclient`, `gitfiles`, `gitcheckpoints`, `gitops` — `src/core/gitcli`) over
//! real `git` in temporary repositories: all 63 test cases of
//! `tests/core/gitcli/tst_gitcli_repo.cpp` (skipped when `git` is not on PATH), with `gh` and
//! scripted error cases answered in-process by the test spawner.

mod support;

use brulion_app_code::codegit::FileChange;
use brulion_app_code::diffrows::LineRanges;
use brulion_app_code::gitcheckpoints::{ChangesReport, CheckpointList, RestoreReport};
use brulion_app_code::gitclient::{
    BranchList, CommitList, DefaultBranch, GitClient, Outcome, PullRequest, PullRequestStatus,
    RepoInfo, StatusReport, WorktreeList, args,
};
use brulion_app_code::gitfiles::{
    CommitRequest, FileTexts, FileTextsRequest, HunkAction, MAX_TEXT_BYTES_OF_A_DIFF,
    RangeHunkRequest, Resolution,
};
use brulion_app_code::gitops::{HostedRepositoryList, Operation, StashList};
use brulion_app_code::runtime::{GitOptions, RunResult};
use brulion_gitcli::{
    Change, ForkTarget, is_authentication_failure, is_valid_checkpoint_id, repository_list_fields,
};
use brulion_host::Command;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;
use support::realgit::{
    Repo, TempDir, TestEnv, canonical_string, has_git, output_err, output_ok, path_exists,
    read_file, slot, strings, write_file,
};

fn find_change<'a>(changes: &'a [FileChange], path: &str) -> Option<&'a FileChange> {
    changes.iter().find(|c| c.path == path)
}

fn arg_after<'a>(args: &'a [String], flag: &str) -> &'a str {
    let at = args
        .iter()
        .position(|a| a == flag)
        .unwrap_or_else(|| panic!("missing {flag} in {args:?}"));
    &args[at + 1]
}

// ---- Repository, status, diff, commit, push/pull, branches, worktrees, gh ----------------------

#[test]
fn not_a_repository() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let folder = Repo::plain(&env);
    folder.write("notatka.md", "# Zażółć\n".as_bytes());
    let client = env.client();
    let info: RepoInfo = env.await_call(|d| client.repository(folder.root(), d));
    assert!(!info.is_repo);
    assert!(
        info.error.contains("not a git repository"),
        "{}",
        info.error
    );
    let status: StatusReport = env.await_call(|d| client.status(folder.root(), d));
    assert!(!status.ok);
    assert!(!status.error.is_empty());
    let cp: Outcome = env.await_call(|d| client.checkpoint(folder.root(), "a1", d));
    assert!(!cp.ok);
}

#[test]
fn deleted_folder() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let gone = {
        let repo = Repo::new(&env);
        repo.root().to_string()
    };
    assert!(!path_exists(&gone));
    let client = env.client();
    let info: RepoInfo = env.await_call(|d| client.repository(&gone, d));
    assert!(!info.is_repo);
    assert!(!info.error.is_empty());
    let status: StatusReport = env.await_call(|d| client.status(&gone, d));
    assert!(!status.ok);
    let commit: Outcome = env.await_call(|d| client.commit_all(&gone, "x", d));
    assert!(!commit.ok);
}

#[test]
fn repository_folders() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("katalog/plik.txt", b"a\n");
    let client = env.client();
    let info: RepoInfo = env.await_call(|d| client.repository(&repo.path("katalog"), d));
    assert!(info.is_repo, "{}", info.error);
    assert_eq!(info.top_level, repo.root());
    assert_eq!(
        canonical_string(&info.git_dir),
        canonical_string(&repo.path(".git"))
    );
    assert_eq!(
        canonical_string(&info.common_dir),
        canonical_string(&repo.path(".git"))
    );
    assert!(!info.bare);

    let bare_dir = TempDir::new("bare");
    env.git_in(bare_dir.path(), &["init", "-q", "--bare", "goły.git"]);
    let bare: RepoInfo = env.await_call(|d| client.repository(&bare_dir.file_path("goły.git"), d));
    assert!(!bare.is_repo);
    assert!(bare.bare);
}

#[test]
fn empty_repository() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("pierwszy plik.md", b"jeden\ndwa\ntrzy\n");
    repo.write("staged.txt", b"x\n");
    repo.git(&["add", "staged.txt"]);
    let client = env.client();
    let r: StatusReport = env.await_call(|d| client.status(repo.root(), d));
    assert!(r.ok, "{}", r.error);
    assert!(r.status.branch.initial);
    assert_eq!(r.status.branch.head, "main");
    assert!(r.status.branch.oid.is_empty());
    assert_eq!(r.changes.len(), 2);

    let untracked = find_change(&r.changes, "pierwszy plik.md").expect("untracked");
    assert_eq!(untracked.change, Change::Untracked);
    assert_eq!((untracked.additions, untracked.deletions), (3, 0));
    let staged = find_change(&r.changes, "staged.txt").expect("staged");
    assert_eq!(staged.change, Change::Added);
    assert!(staged.staged);
    assert_eq!(staged.additions, 1);

    let t: FileTexts = env.await_call(|d| {
        client.file_texts(
            repo.root(),
            &FileTextsRequest {
                path: "pierwszy plik.md".to_string(),
                base: "HEAD".to_string(),
                ..FileTextsRequest::default()
            },
            d,
        )
    });
    assert!(t.ok, "{}", t.error);
    assert!(!t.old_exists);
    assert!(t.old_text.is_empty());
    assert_eq!(t.new_text, "jeden\ndwa\ntrzy\n");
}

#[test]
fn status_of_changes() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("zmieniony.txt", b"a\nb\nc\n");
    repo.write("usunięty.txt", b"1\n2\n");
    repo.write(
        "stara nazwa.txt",
        "ten sam tekst\nkilka linii\nżeby git rozpoznał zmianę nazwy\n".as_bytes(),
    );
    repo.write("obraz.bin", b"\x89PNG\0\0\0");
    repo.commit_all("Początek");

    repo.write("zmieniony.txt", b"a\nB\nc\nd\n");
    repo.remove("usunięty.txt");
    repo.git(&["mv", "stara nazwa.txt", "nowa nazwa ż.txt"]);
    repo.write("nowy/folder/zażółć gęślą.txt", "jaźń\n".as_bytes());
    repo.write("obraz.bin", b"\x89PNG\0\x01\0");
    #[cfg(not(windows))]
    repo.write("z\nnową linią.txt", b"x\n");

    let client = env.client();
    let r: StatusReport = env.await_call(|d| client.status(repo.root(), d));
    assert!(r.ok, "{}", r.error);
    assert_eq!(r.status.branch.head, "main");
    assert!(!r.status.branch.initial);
    assert_eq!(r.status.branch.oid, repo.text(&["rev-parse", "HEAD"]));

    let m = find_change(&r.changes, "zmieniony.txt").expect("modified");
    assert_eq!(m.change, Change::Modified);
    assert!(m.unstaged && !m.staged);
    assert_eq!((m.additions, m.deletions), (2, 1));

    let d = find_change(&r.changes, "usunięty.txt").expect("deleted");
    assert_eq!(d.change, Change::Deleted);
    assert_eq!(d.deletions, 2);

    let ren = find_change(&r.changes, "nowa nazwa ż.txt").expect("renamed");
    assert_eq!(ren.change, Change::Renamed);
    assert_eq!(ren.old_path, "stara nazwa.txt");
    assert!(ren.staged);
    assert_eq!((ren.additions, ren.deletions), (0, 0));

    let u = find_change(&r.changes, "nowy/folder/zażółć gęślą.txt").expect("untracked");
    assert_eq!(u.change, Change::Untracked);
    assert_eq!(u.additions, 1);

    #[cfg(not(windows))]
    {
        let nl = find_change(&r.changes, "z\nnową linią.txt").expect("newline filename");
        assert_eq!(nl.additions, 1);
        assert_eq!(r.changes.len(), 6);
    }
    #[cfg(windows)]
    assert_eq!(r.changes.len(), 5);

    let bin = find_change(&r.changes, "obraz.bin").expect("binary");
    assert!(bin.binary);
    assert_eq!(bin.additions, -1);
}

#[test]
fn status_of_a_racily_clean_file() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("obraz.bin", b"\x89PNG\0\0\0");
    repo.commit_all("Początek");
    let written = std::fs::metadata(repo.path(".git/index"))
        .unwrap()
        .modified()
        .unwrap();
    repo.write("obraz.bin", b"\x89PNG\0\x01\0");
    std::fs::OpenOptions::new()
        .write(true)
        .open(repo.path("obraz.bin"))
        .unwrap()
        .set_modified(written)
        .unwrap();
    repo.write("nowy.txt", "nieśledzony\n".as_bytes());
    std::thread::sleep(Duration::from_millis(1100));

    let client = env.client();
    let r: StatusReport = env.await_call(|d| client.status(repo.root(), d));
    assert!(r.ok, "{}", r.error);
    let bin = find_change(&r.changes, "obraz.bin").expect("binary");
    assert!(bin.binary);
    assert_eq!(bin.additions, -1);
    assert_eq!(find_change(&r.changes, "nowy.txt").unwrap().additions, 1);
}

#[test]
fn status_leaves_the_index() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.write("a.txt", b"b\n");
    repo.write("nowy.txt", b"n\n");
    let before = repo.index_bytes();
    let client = env.client();
    for _ in 0..3 {
        let r: StatusReport = env.await_call(|d| client.status(repo.root(), d));
        assert!(r.ok);
    }
    assert_eq!(repo.index_bytes(), before);
    assert!(!path_exists(&repo.path(".git/index.lock")));
    assert_eq!(repo.text(&["ls-files"]), "a.txt");
}

#[test]
fn detached_head() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.git(&["checkout", "-q", "--detach"]);
    let client = env.client();
    let r: StatusReport = env.await_call(|d| client.status(repo.root(), d));
    assert!(r.ok);
    assert!(r.status.branch.detached);
    assert!(r.status.branch.head.is_empty());
    let push: Outcome = env.await_call(|d| client.push(repo.root(), d));
    assert!(!push.ok);
    assert!(push.message.contains("detached"), "{}", push.message);
}

#[test]
fn file_texts() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("tekst.md", "Zażółć\ngęślą\n".as_bytes());
    repo.write("do usunięcia.txt", b"pa\n");
    repo.write("stara.txt", "stara treść\n".as_bytes());
    repo.write("obraz.bin", b"bin\0ary");
    repo.commit_all("a");
    repo.write("tekst.md", "Zażółć\njaźń\n".as_bytes());
    repo.remove("do usunięcia.txt");
    repo.git(&["mv", "stara.txt", "nowa.txt"]);
    repo.write("nowa.txt", "nowa treść\n".as_bytes());
    repo.write("duży.txt", &vec![b'a'; MAX_TEXT_BYTES_OF_A_DIFF + 10]);

    let client = env.client();
    let texts = |path: &str, old_path: &str| -> FileTexts {
        env.await_call(|d| {
            client.file_texts(
                repo.root(),
                &FileTextsRequest {
                    path: path.to_string(),
                    old_path: old_path.to_string(),
                    base: "HEAD".to_string(),
                    target: String::new(),
                },
                d,
            )
        })
    };

    let m = texts("tekst.md", "");
    assert!(m.ok, "{}", m.error);
    assert_eq!(m.old_text, "Zażółć\ngęślą\n");
    assert_eq!(m.new_text, "Zażółć\njaźń\n");
    assert!(m.old_exists && m.new_exists && !m.binary);

    let del = texts("do usunięcia.txt", "");
    assert!(del.ok);
    assert_eq!(del.old_text, "pa\n");
    assert!(del.new_text.is_empty() && !del.new_exists);

    let ren = texts("nowa.txt", "stara.txt");
    assert!(ren.ok);
    assert_eq!(ren.old_text, "stara treść\n");
    assert_eq!(ren.new_text, "nowa treść\n");

    let bin = texts("obraz.bin", "");
    assert!(bin.ok && bin.binary && bin.old_text.is_empty());

    let big = texts("duży.txt", "");
    assert!(big.ok && big.too_large && big.new_text.is_empty());

    assert!(!texts("../poza.txt", "").ok);
    assert!(!texts(".git/config", "").ok);

    let none: FileTexts = env.await_call(|d| {
        client.file_texts(
            repo.root(),
            &FileTextsRequest {
                path: "tekst.md".to_string(),
                old_path: String::new(),
                base: String::new(),
                target: String::new(),
            },
            d,
        )
    });
    assert!(none.ok);
    assert!(none.old_text.is_empty());
    assert_eq!(none.new_text, "Zażółć\njaźń\n");
}

#[test]
fn commit() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.write("a.txt", b"b\n");
    repo.write("nowy plik ą.txt", b"n\n");
    let client = env.client();
    let message =
        "Poprawka: zażółć gęślą jaźń\n\nDłuższy opis — \"cudzysłów\", $(echo nie) i `ls`.\n";
    let o: Outcome = env.await_call(|d| client.commit_all(repo.root(), message, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.value, repo.text(&["rev-parse", "HEAD"]));
    assert!(o.message.contains(&o.value[..7]));
    assert_eq!(repo.text(&["log", "-1", "--format=%B"]), message.trim());
    assert!(repo.text(&["status", "--porcelain"]).is_empty());

    let nothing: Outcome = env.await_call(|d| client.commit_all(repo.root(), "Znowu", d));
    assert!(!nothing.ok);
    assert_eq!(nothing.message, "Nothing to commit");

    repo.write("a.txt", b"c\n");
    let empty: Outcome = env.await_call(|d| client.commit_all(repo.root(), "  \n ", d));
    assert!(!empty.ok);
    assert_eq!(repo.text(&["rev-parse", "HEAD"]), o.value);
}

#[test]
fn push_and_pull() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let remote_dir = TempDir::new("remote");
    let remote = remote_dir.file_path("zdalne repo.git");
    env.git_in(
        remote_dir.path(),
        &["init", "-q", "--bare", "zdalne repo.git"],
    );

    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.git(&["remote", "add", "origin", &remote]);

    let client = env.client();
    let first: Outcome = env.await_call(|d| client.push(repo.root(), d));
    assert!(first.ok, "{}", first.message);
    let s: StatusReport = env.await_call(|d| client.status(repo.root(), d));
    assert_eq!(s.status.branch.upstream, "origin/main");
    assert!(s.status.branch.ahead_behind_known);
    assert_eq!(s.status.branch.ahead, 0);

    repo.write("b.txt", b"b\n");
    repo.commit_all("b");
    let s: StatusReport = env.await_call(|d| client.status(repo.root(), d));
    assert_eq!(s.status.branch.ahead, 1);
    let second: Outcome = env.await_call(|d| client.push(repo.root(), d));
    assert!(second.ok, "{}", second.message);
    let s: StatusReport = env.await_call(|d| client.status(repo.root(), d));
    assert_eq!(s.status.branch.ahead, 0);

    // Another clone pushes; pull fast-forwards.
    let other_dir = TempDir::new("other");
    env.git_in(other_dir.path(), &["clone", "-q", &remote, "inny"]);
    let other = other_dir.file_path("inny");
    env.git_in(&other, &["config", "user.name", "Ktoś"]);
    env.git_in(&other, &["config", "user.email", "ktos@example.com"]);
    write_file(&format!("{other}/c.txt"), "ć\n".as_bytes());
    env.git_in(&other, &["add", "-A"]);
    env.git_in(&other, &["commit", "-q", "-m", "c"]);
    env.git_in(&other, &["push", "-q"]);

    let pulled: Outcome = env.await_call(|d| client.pull(repo.root(), d));
    assert!(pulled.ok, "{}", pulled.message);
    assert_eq!(repo.read("c.txt"), "ć\n".as_bytes());
    let again: Outcome = env.await_call(|d| client.pull(repo.root(), d));
    assert!(again.ok);
    assert_eq!(again.message, "Already up to date");

    // Diverged: --ff-only refuses, HEAD stays put.
    repo.write("d.txt", b"d\n");
    repo.commit_all("d");
    write_file(&format!("{other}/e.txt"), b"e\n");
    env.git_in(&other, &["pull", "-q"]);
    env.git_in(&other, &["add", "-A"]);
    env.git_in(&other, &["commit", "-q", "-m", "e"]);
    env.git_in(&other, &["push", "-q"]);
    let head = repo.text(&["rev-parse", "HEAD"]);
    let refused: Outcome = env.await_call(|d| client.pull(repo.root(), d));
    assert!(!refused.ok);
    assert_eq!(repo.text(&["rev-parse", "HEAD"]), head);

    // No remote.
    let lonely = Repo::new(&env);
    lonely.write("a", b"a");
    lonely.commit_all("a");
    let no_remote: Outcome = env.await_call(|d| client.push(lonely.root(), d));
    assert!(!no_remote.ok);
}

#[test]
fn branches() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let client = env.client();
    repo.write("zmiana.txt", b"w toku\n");
    let created: Outcome = env.await_call(|d| client.create_branch(repo.root(), "funkcja/żółw", d));
    assert!(created.ok, "{}", created.message);
    assert_eq!(repo.text(&["branch", "--show-current"]), "funkcja/żółw");
    assert!(repo.exists("zmiana.txt"));

    let list: BranchList = env.await_call(|d| client.branches(repo.root(), d));
    assert!(list.ok, "{}", list.error);
    assert_eq!(list.branches.len(), 2);
    assert!(list.branches.iter().any(|b| b.name == "main" && !b.current));
    assert!(
        list.branches
            .iter()
            .any(|b| b.name == "funkcja/żółw" && b.current)
    );

    let back: Outcome = env.await_call(|d| client.checkout(repo.root(), "main", d));
    assert!(back.ok, "{}", back.message);
    assert_eq!(repo.text(&["branch", "--show-current"]), "main");

    assert!(
        !env.await_call::<Outcome>(|d| client.create_branch(repo.root(), "zła nazwa", d))
            .ok
    );
    assert!(
        !env.await_call::<Outcome>(|d| client.checkout(repo.root(), "--orphan", d))
            .ok
    );
    assert!(
        !env.await_call::<Outcome>(|d| client.checkout(repo.root(), "nie-ma", d))
            .ok
    );
    assert_eq!(repo.text(&["branch", "--show-current"]), "main");

    // Remote-tracking branch without a local one: switched with --track.
    let remote_dir = TempDir::new("remote");
    let remote = remote_dir.file_path("r.git");
    env.git_in(remote_dir.path(), &["init", "-q", "--bare", "r.git"]);
    repo.git(&["remote", "add", "origin", &remote]);
    repo.git(&["push", "-q", "origin", "main:zdalna"]);
    repo.git(&["fetch", "-q", "origin"]);
    let tracked: Outcome = env.await_call(|d| client.checkout(repo.root(), "origin/zdalna", d));
    assert!(tracked.ok, "{}", tracked.message);
    assert_eq!(repo.text(&["branch", "--show-current"]), "zdalna");
    let with_remote: BranchList = env.await_call(|d| client.branches(repo.root(), d));
    assert!(
        with_remote
            .branches
            .iter()
            .any(|b| b.remote && b.name == "origin/zdalna")
    );
}

#[test]
fn worktrees() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let place = TempDir::new("wt");
    let path = place.file_path("drzewa/gałąź ćma");
    let client = env.client();
    let added: Outcome =
        env.await_call(|d| client.add_worktree(repo.root(), &path, "wt/ćma", "HEAD", false, d));
    assert!(added.ok, "{}", added.message);
    assert_eq!(added.value, path);
    assert!(path_exists(&format!("{path}/a.txt")));

    let list: WorktreeList = env.await_call(|d| client.worktrees(repo.root(), d));
    assert!(list.ok, "{}", list.error);
    assert_eq!(list.worktrees.len(), 2);
    assert_eq!(list.worktrees[0].path, repo.root());
    assert_eq!(list.worktrees[0].branch, "main");
    assert_eq!(list.worktrees[1].path, path);
    assert_eq!(list.worktrees[1].branch, "wt/ćma");

    assert!(Path::new(&format!("{path}/.git")).is_file());
    let info: RepoInfo = env.await_call(|d| client.repository(&path, d));
    assert!(info.is_repo);
    assert_eq!(info.top_level, path);
    assert!(
        info.git_dir.contains("/.git/worktrees/"),
        "{}",
        info.git_dir
    );
    assert_eq!(
        canonical_string(&info.common_dir),
        canonical_string(&repo.path(".git"))
    );

    write_file(&format!("{path}/a.txt"), b"changed\n");
    let s: StatusReport = env.await_call(|d| client.status(&path, d));
    assert!(s.ok);
    assert_eq!(s.status.branch.head, "wt/ćma");
    assert_eq!(s.changes.len(), 1);

    let refused: Outcome = env.await_call(|d| client.remove_worktree(repo.root(), &path, false, d));
    assert!(!refused.ok);
    assert!(path_exists(&path));
    let removed: Outcome = env.await_call(|d| client.remove_worktree(repo.root(), &path, true, d));
    assert!(removed.ok, "{}", removed.message);
    assert!(!path_exists(&path));
    let after: WorktreeList = env.await_call(|d| client.worktrees(repo.root(), d));
    assert_eq!(after.worktrees.len(), 1);

    let bad_branch: Outcome =
        env.await_call(|d| client.add_worktree(repo.root(), &path, "zła nazwa", "", false, d));
    assert!(!bad_branch.ok);
}

#[test]
fn pull_request_through_gh() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    let mode_hook = std::sync::Arc::new(std::sync::Mutex::new("ok".to_string()));
    let mode_for_spawner = std::sync::Arc::clone(&mode_hook);
    env.set_interceptor(move |cmd: &Command| {
        if cmd.program != "gh" {
            return None;
        }
        let m = mode_for_spawner.lock().unwrap().clone();
        match m.as_str() {
            "ok" => Some(output_ok(b"https://github.com/ja/repo/pull/17\n")),
            "exists" => Some(output_err(
                1,
                "a pull request for branch already exists:\nhttps://github.com/ja/repo/pull/9\n",
            )),
            "signed-out" => Some(output_err(
                4,
                "To get started with GitHub CLI, please run:  gh auth login\n",
            )),
            _ => Some(output_err(1, "unexpected mode\n")),
        }
    });

    let client = env.client_with_gh("gh");
    let pr = PullRequest {
        title: "Tytuł z \"cudzysłowem\" i $(rm -rf ~) & del %PATH% \\\" ^|".to_string(),
        body: "Treść;\n`ls` && echo ąę\nC:\\ścieżka\\".to_string(),
        draft: true,
        head: "funkcja/żółw".to_string(),
        base: String::new(),
        repo: String::new(),
    };
    let o: Outcome = env.await_call(|d| client.create_pull_request(repo.root(), &pr, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.url, "https://github.com/ja/repo/pull/17");
    let cmd = env.gh_commands().pop().expect("gh command");
    assert_eq!(
        cmd.args,
        [
            "pr",
            "create",
            "--title",
            pr.title.as_str(),
            "--body",
            pr.body.as_str(),
            "--draft",
            "--head",
            pr.head.as_str(),
        ]
    );
    assert_eq!(canonical_string(&cmd.working_dir), repo.root());

    *mode_hook.lock().unwrap() = "exists".to_string();
    let exists: Outcome = env.await_call(|d| client.create_pull_request(repo.root(), &pr, d));
    assert!(exists.ok);
    assert_eq!(exists.url, "https://github.com/ja/repo/pull/9");

    *mode_hook.lock().unwrap() = "signed-out".to_string();
    let signed_out: Outcome = env.await_call(|d| client.create_pull_request(repo.root(), &pr, d));
    assert!(!signed_out.ok);
    assert!(
        signed_out.message.contains("gh auth login"),
        "{}",
        signed_out.message
    );

    let no_title: Outcome =
        env.await_call(|d| client.create_pull_request(repo.root(), &PullRequest::default(), d));
    assert!(!no_title.ok);
}

#[test]
fn pull_request_without_gh() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    let client = env.client();
    let pr = PullRequest {
        title: "Tytuł".to_string(),
        ..PullRequest::default()
    };
    let o: Outcome = env.await_call(|d| client.create_pull_request(repo.root(), &pr, d));
    assert!(!o.ok);
    assert!(o.message.contains("(gh)"), "{}", o.message);
}

// ---- Checkpoints -------------------------------------------------------------------------------

#[test]
fn checkpoint_leaves_index_head_and_stash() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.write("b.txt", b"b\n");
    repo.commit_all("a");
    repo.write("a.txt", b"staged\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", b"staged then changed\n");
    repo.write("untracked ż.txt", b"u\n");
    let head = repo.text(&["rev-parse", "HEAD"]);
    let cached = repo.text(&["diff", "--cached"]);
    let index = repo.index_bytes();

    let client = env.client();
    let id = GitClient::new_checkpoint_id();
    assert_eq!(id.len(), 32);
    assert!(is_valid_checkpoint_id(&id));
    assert_ne!(GitClient::new_checkpoint_id(), id);
    let o: Outcome = env.await_call(|d| client.checkpoint(repo.root(), &id, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(repo.index_bytes(), index);
    assert_eq!(repo.text(&["rev-parse", "HEAD"]), head);
    assert_eq!(
        repo.text(&["rev-parse", &GitClient::checkpoint_ref(&id)]),
        o.value
    );
    assert_eq!(repo.text(&["rev-parse", &format!("{}^", o.value)]), head);
    assert!(repo.text(&["stash", "list"]).is_empty());
    assert_eq!(repo.text(&["diff", "--cached"]), cached);
    assert_eq!(
        repo.text(&["branch", "--format=%(refname)"]),
        "refs/heads/main"
    );
    assert_eq!(
        repo.git(&["show", &format!("{}:a.txt", o.value)]),
        b"staged then changed\n"
    );
    assert_eq!(
        repo.git(&["show", &format!("{}:untracked ż.txt", o.value)]),
        b"u\n"
    );
    let list: CheckpointList = env.await_call(|d| client.checkpoints(repo.root(), d));
    assert!(list.ok);
    assert_eq!(list.ids, vec![id]);
}

#[test]
fn changes_since_checkpoint() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("zmieniony.txt", b"a\nb\n");
    repo.write("usuwany.txt", b"x\n");
    repo.write(
        "stara nazwa.txt",
        "długi tekst\nktóry zostaje\nten sam po zmianie nazwy\n".as_bytes(),
    );
    repo.commit_all("a");
    repo.write("przed turą.txt", "był\n".as_bytes());

    let client = env.client();
    let cp: Outcome = env.await_call(|d| client.checkpoint(repo.root(), "tura-1", d));
    assert!(cp.ok, "{}", cp.message);
    let none: ChangesReport = env.await_call(|d| client.changes_since(repo.root(), "tura-1", d));
    assert!(none.ok, "{}", none.error);
    assert!(none.changes.is_empty());

    repo.write("zmieniony.txt", b"a\nB\nc\n");
    repo.remove("usuwany.txt");
    std::fs::rename(repo.path("stara nazwa.txt"), repo.path("nowa nazwa ś.txt")).unwrap();
    repo.write("nowy/zagnieżdżony/plik.txt", b"1\n2\n3\n");
    repo.write("przed turą.txt", "był\njest\n".as_bytes());

    let r: ChangesReport = env.await_call(|d| client.changes_since(repo.root(), "tura-1", d));
    assert!(r.ok, "{}", r.error);
    assert_eq!(r.changes.len(), 5);
    let m = find_change(&r.changes, "zmieniony.txt").unwrap();
    assert_eq!(m.change, Change::Modified);
    assert_eq!((m.additions, m.deletions), (2, 1));
    assert_eq!(
        find_change(&r.changes, "usuwany.txt").unwrap().change,
        Change::Deleted
    );
    let ren = find_change(&r.changes, "nowa nazwa ś.txt").unwrap();
    assert_eq!(ren.change, Change::Renamed);
    assert_eq!(ren.old_path, "stara nazwa.txt");
    let a = find_change(&r.changes, "nowy/zagnieżdżony/plik.txt").unwrap();
    assert_eq!(a.change, Change::Added);
    assert_eq!(a.additions, 3);
    let u = find_change(&r.changes, "przed turą.txt").unwrap();
    assert_eq!(u.change, Change::Modified);
    assert_eq!(u.additions, 1);

    let t: FileTexts = env.await_call(|d| {
        client.file_texts(
            repo.root(),
            &FileTextsRequest {
                path: "przed turą.txt".to_string(),
                base: GitClient::checkpoint_ref("tura-1"),
                ..FileTextsRequest::default()
            },
            d,
        )
    });
    assert!(t.ok);
    assert_eq!(t.old_text, "był\n");
    assert_eq!(t.new_text, "był\njest\n");

    let rt: FileTexts = env.await_call(|d| {
        client.file_texts(
            repo.root(),
            &FileTextsRequest {
                path: "nowa nazwa ś.txt".to_string(),
                old_path: "stara nazwa.txt".to_string(),
                base: GitClient::checkpoint_ref("tura-1"),
                target: String::new(),
            },
            d,
        )
    });
    assert!(rt.ok);
    assert_eq!(rt.old_text, rt.new_text);
    assert!(!rt.old_text.is_empty());
}

#[test]
fn restore_checkpoint() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write(".gitignore", b"ignored/\n*.log\n");
    repo.write("keep.txt", b"keep\n");
    repo.write("mod.txt", b"mod\n");
    repo.write("del.txt", b"del\n");
    repo.write("ren.txt", b"ren\nmore\nlines\n");
    repo.write("zażółć gęślą jaźń.txt", b"przed\n");
    repo.write("y", b"y was a file\n");
    repo.write("ignored/x", b"ignored before\n");
    repo.write("a.log", b"log before\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        repo.write("run.sh", b"#!/bin/sh\n");
        let mut perm = std::fs::metadata(repo.path("run.sh"))
            .unwrap()
            .permissions();
        perm.set_mode(perm.mode() | 0o100);
        std::fs::set_permissions(repo.path("run.sh"), perm).unwrap();
        std::os::unix::fs::symlink("keep.txt", repo.path("link")).unwrap();
    }
    repo.commit_all("start");
    repo.write("untracked before.txt", b"untracked before\n");
    repo.write("x/inner", b"x was a folder\n");
    repo.write("keep.txt", b"staged\n");
    repo.git(&["add", "keep.txt"]);
    repo.write("keep.txt", b"keep, changed after staging\n");

    let head = repo.text(&["rev-parse", "HEAD"]);
    let index = repo.index_bytes();
    let client = env.client();
    let cp: Outcome = env.await_call(|d| client.checkpoint(repo.root(), "przed", d));
    assert!(cp.ok, "{}", cp.message);

    // The turn.
    repo.write("mod.txt", b"mod\nchanged\n");
    repo.remove("del.txt");
    std::fs::rename(repo.path("ren.txt"), repo.path("renamed.txt")).unwrap();
    repo.write("zażółć gęślą jaźń.txt", b"po turze\n");
    repo.write("new/deep/nowy plik ś.txt", b"new\n");
    repo.write("untracked before.txt", b"changed by the turn\n");
    repo.write("keep.txt", b"the turn's\n");
    repo.write("brulion.log", b"ignored, new\n");
    repo.write("ignored/y", b"ignored, new\n");
    repo.write("a.log", b"ignored, changed\n");
    std::fs::remove_dir_all(repo.path("x")).unwrap();
    repo.write("x", b"x is a file now\n");
    repo.remove("y");
    repo.write("y/a", b"y is a folder now\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(repo.path("run.sh"), std::fs::Permissions::from_mode(0o600))
            .unwrap();
        repo.remove("link");
        repo.write("link", b"a file instead of a link\n");
    }

    let r: RestoreReport = env.await_call(|d| client.restore(repo.root(), "przed", d));
    assert!(r.ok, "{}", r.error);

    assert_eq!(repo.read("keep.txt"), b"keep, changed after staging\n");
    assert_eq!(repo.read("mod.txt"), b"mod\n");
    assert_eq!(repo.read("del.txt"), b"del\n");
    assert_eq!(repo.read("ren.txt"), b"ren\nmore\nlines\n");
    assert!(!repo.exists("renamed.txt"));
    assert_eq!(repo.read("zażółć gęślą jaźń.txt"), b"przed\n");
    assert!(!repo.exists("new/deep/nowy plik ś.txt"));
    assert!(!repo.exists("new"));
    assert_eq!(repo.read("untracked before.txt"), b"untracked before\n");
    assert_eq!(repo.read("x/inner"), b"x was a folder\n");
    assert_eq!(repo.read("y"), b"y was a file\n");
    assert!(Path::new(&repo.path("y")).is_file());
    assert_eq!(repo.read("brulion.log"), b"ignored, new\n");
    assert_eq!(repo.read("ignored/y"), b"ignored, new\n");
    assert_eq!(repo.read("ignored/x"), b"ignored before\n");
    assert_eq!(repo.read("a.log"), b"ignored, changed\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(repo.path("run.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_ne!(mode & 0o100, 0);
        assert!(
            std::fs::symlink_metadata(repo.path("link"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_link(repo.path("link")).unwrap(),
            Path::new("keep.txt")
        );
    }
    assert!(r.removed.contains(&"renamed.txt".to_string()));
    assert!(r.removed.contains(&"new/deep/nowy plik ś.txt".to_string()));
    assert!(r.restored.contains(&"del.txt".to_string()));
    assert!(r.restored.contains(&"zażółć gęślą jaźń.txt".to_string()));

    let after: ChangesReport = env.await_call(|d| client.changes_since(repo.root(), "przed", d));
    assert!(after.ok);
    assert!(after.changes.is_empty(), "{:?}", after.changes);
    assert_eq!(repo.index_bytes(), index);
    assert_eq!(repo.text(&["rev-parse", "HEAD"]), head);
    assert!(repo.text(&["stash", "list"]).is_empty());
}

#[test]
fn restore_keeps_files_ignored_again() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write(".gitignore", b"*.env\n");
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.write("sekret.env", "HASŁO=tajne\n".as_bytes());
    let client = env.client();
    assert!(
        env.await_call::<Outcome>(|d| client.checkpoint(repo.root(), "c", d))
            .ok
    );
    repo.write(".gitignore", b"\n");
    repo.write("nowy.txt", b"n\n");
    let changes: ChangesReport = env.await_call(|d| client.changes_since(repo.root(), "c", d));
    assert!(find_change(&changes.changes, "sekret.env").is_some());
    let r: RestoreReport = env.await_call(|d| client.restore(repo.root(), "c", d));
    assert!(r.ok, "{}", r.error);
    assert_eq!(repo.read(".gitignore"), b"*.env\n");
    assert_eq!(repo.read("sekret.env"), "HASŁO=tajne\n".as_bytes());
    assert!(r.kept.contains(&"sekret.env".to_string()));
    assert!(!repo.exists("nowy.txt"));
}

#[test]
fn restore_after_the_turn_committed() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let client = env.client();
    assert!(
        env.await_call::<Outcome>(|d| client.checkpoint(repo.root(), "c", d))
            .ok
    );
    repo.write("a.txt", b"the agent's\n");
    repo.write("b.txt", b"b\n");
    repo.commit_all("agent");
    let agent_head = repo.text(&["rev-parse", "HEAD"]);
    let r: RestoreReport = env.await_call(|d| client.restore(repo.root(), "c", d));
    assert!(r.ok, "{}", r.error);
    assert_eq!(repo.read("a.txt"), b"a\n");
    assert!(!repo.exists("b.txt"));
    assert_eq!(repo.text(&["rev-parse", "HEAD"]), agent_head);
    let s: StatusReport = env.await_call(|d| client.status(repo.root(), d));
    assert_eq!(s.changes.len(), 2);
}

#[test]
fn restore_in_empty_repository() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("pierwszy.txt", b"1\n");
    let client = env.client();
    let cp: Outcome = env.await_call(|d| client.checkpoint(repo.root(), "zero", d));
    assert!(cp.ok, "{}", cp.message);
    assert_eq!(
        repo.text(&["rev-list", "--count", &GitClient::checkpoint_ref("zero")]),
        "1"
    );
    let (code, _, _) = repo.git_status(&["rev-parse", "-q", "--verify", "HEAD"]);
    assert_ne!(code, 0);
    repo.write("pierwszy.txt", b"zmieniony\n");
    repo.write("drugi.txt", b"2\n");
    let r: RestoreReport = env.await_call(|d| client.restore(repo.root(), "zero", d));
    assert!(r.ok, "{}", r.error);
    assert_eq!(repo.read("pierwszy.txt"), b"1\n");
    assert!(!repo.exists("drugi.txt"));
}

#[test]
fn checkpoint_of_a_racily_clean_file() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let written = std::fs::metadata(repo.path(".git/index"))
        .unwrap()
        .modified()
        .unwrap();
    repo.write("a.txt", b"w\n");
    std::fs::OpenOptions::new()
        .write(true)
        .open(repo.path("a.txt"))
        .unwrap()
        .set_modified(written)
        .unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    let client = env.client();
    let cp: Outcome = env.await_call(|d| client.checkpoint(repo.root(), "r1", d));
    assert!(cp.ok, "{}", cp.message);
    assert_eq!(
        repo.git(&[
            "show",
            &format!("{}:a.txt", GitClient::checkpoint_ref("r1"))
        ]),
        b"w\n"
    );
}

#[test]
fn checkpoint_in_worktree() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let place = TempDir::new("wt");
    let wt = place.file_path("wt");
    repo.git(&["worktree", "add", "-q", "-b", "wt", &wt]);
    let client = env.client();
    let cp: Outcome = env.await_call(|d| client.checkpoint(&wt, "w1", d));
    assert!(cp.ok, "{}", cp.message);
    write_file(&format!("{wt}/a.txt"), b"w\n");
    let c: ChangesReport = env.await_call(|d| client.changes_since(&wt, "w1", d));
    assert_eq!(c.changes.len(), 1);
    let r: RestoreReport = env.await_call(|d| client.restore(&wt, "w1", d));
    assert!(r.ok);
    assert_eq!(read_file(&format!("{wt}/a.txt")), b"a\n");
    assert_eq!(repo.read("a.txt"), b"a\n");
    assert_eq!(
        repo.text(&["rev-parse", &GitClient::checkpoint_ref("w1")]),
        cp.value
    );
}

#[test]
fn drop_checkpoints() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let client = env.client();
    for id in ["t/1", "t/2", "t/3"] {
        assert!(
            env.await_call::<Outcome>(|d| client.checkpoint(repo.root(), id, d))
                .ok
        );
    }
    let dropped: Outcome = env.await_call(|d| {
        client.drop_checkpoints(
            repo.root(),
            &strings(&["t/1", "t/3", "nie-było", "../zły"]),
            d,
        )
    });
    assert!(dropped.ok, "{}", dropped.message);
    let list: CheckpointList = env.await_call(|d| client.checkpoints(repo.root(), d));
    assert!(list.ok);
    assert_eq!(list.ids, ["t/2"]);
    assert!(
        !env.await_call::<ChangesReport>(|d| client.changes_since(repo.root(), "t/1", d))
            .ok
    );
    assert!(
        !env.await_call::<RestoreReport>(|d| client.restore(repo.root(), "t/3", d))
            .ok
    );
    assert_eq!(repo.read("a.txt"), b"a\n");
}

#[test]
fn bad_checkpoint_ids() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    let client = env.client();
    for id in ["", "../x", "a b", "a..b", ".x"] {
        assert!(
            !env.await_call::<Outcome>(|d| client.checkpoint(repo.root(), id, d))
                .ok
        );
        assert!(
            !env.await_call::<RestoreReport>(|d| client.restore(repo.root(), id, d))
                .ok
        );
    }
    assert!(repo.text(&["for-each-ref"]).is_empty());
}

// ---- Runs --------------------------------------------------------------------------------------

#[test]
fn no_git() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    let client = env.client();
    client.set_git_program("");
    let s: StatusReport = env.await_call(|d| client.status(repo.root(), d));
    assert!(!s.ok);
    assert!(s.error.contains("not installed"), "{}", s.error);
    client.set_git_program(&repo.path("no-such-git"));
    let t: StatusReport = env.await_call(|d| client.status(repo.root(), d));
    assert!(!t.ok);
    assert!(!t.error.is_empty());
    assert_eq!(client.running(), 0);
}

#[test]
fn time_limit() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    let client = env.client();
    client.set_local_timeout_ms(200);
    let (cell, put) = slot::<RunResult>();
    client.git(repo.root(), &args(["status"]), &GitOptions::default(), put);
    assert_eq!(client.running(), 1);
    env.clock.advance(250);
    env.runner.tick();
    env.runner.poll();
    let r = cell.borrow_mut().take().expect("timed out");
    assert!(!r.ok());
    assert!(r.timed_out);
    assert!(r.failure.contains("did not finish"), "{}", r.failure);
    assert_eq!(client.running(), 0);
}

#[test]
fn no_callback_after_destruction() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    // Dropping a CodeGit drops its Weak callbacks; settling in-flight processes must not panic.
    {
        let git = env.code_git();
        git.set_folder(repo.root());
        let _ = git.checkpoint();
    }
    env.settle();
    // Explicit stop cancels tagged GitClient runs cleanly.
    let client = env.client();
    let (cell, put) = slot::<RunResult>();
    client.git(
        repo.root(),
        &args(["status"]),
        &GitOptions {
            tag: "cancel-me".to_string(),
            ..GitOptions::default()
        },
        put,
    );
    assert!(client.stop("cancel-me"));
    env.runner.poll();
    assert_eq!(cell.borrow_mut().take().unwrap().failure, "Stopped");
    assert_eq!(client.running(), 0);
}

// ---- Cloning -----------------------------------------------------------------------------------

#[test]
fn clone_from_this_computer() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let source = Repo::new(&env);
    source.write("README.md", "# Zażółć gęślą jaźń\n".as_bytes());
    source.write("src/main.cpp", b"int main() { return 0; }\n");
    source.commit_all("Pierwszy");
    source.write("notatki/żółw.md", "żółw\n".as_bytes());
    source.commit_all("Drugi");

    let target = TempDir::new("clone");
    let dest = target.file_path("projekty/nowy folder/repo");
    let client = env.client();
    let steps = Rc::new(RefCell::new(Vec::new()));
    let rec = Rc::clone(&steps);
    let o: Outcome = env.await_call(|d| {
        client.clone_repository(
            source.root(),
            &dest,
            "t1",
            Some(Box::new(move |p| rec.borrow_mut().push(p))),
            d,
        )
    });
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.value, brulion_qt::clean_path(&dest));
    assert!(path_exists(&format!("{dest}/README.md")));
    assert!(path_exists(&format!("{dest}/notatki/żółw.md")));
    assert_eq!(
        String::from_utf8_lossy(&env.git_in(&dest, &["rev-list", "--count", "HEAD"])).trim(),
        "2"
    );
    for p in steps.borrow().iter() {
        if let Some(pct) = p.percent {
            assert!(pct <= 100);
        }
    }
    assert_eq!(client.running(), 0);

    let via_url = target.file_path("z adresu");
    let file_url = if source.root().starts_with('/') {
        format!("file://{}", source.root())
    } else {
        format!("file:///{}", source.root())
    };
    let u: Outcome = env.await_call(|d| client.clone_repository(&file_url, &via_url, "", None, d));
    assert!(u.ok, "{}", u.message);
    assert!(path_exists(&format!("{via_url}/src/main.cpp")));
}

#[test]
fn clone_into_an_empty_folder() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let source = Repo::new(&env);
    source.write("a.txt", b"a\n");
    source.commit_all("a");
    let target = TempDir::new("clone");
    let dest = target.file_path("pusty");
    std::fs::create_dir_all(&dest).unwrap();
    let client = env.client();
    let o: Outcome = env.await_call(|d| client.clone_repository(source.root(), &dest, "", None, d));
    assert!(o.ok, "{}", o.message);
    assert!(path_exists(&format!("{dest}/a.txt")));
}

#[test]
fn clone_refuses_a_full_folder() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let source = Repo::new(&env);
    source.write("a.txt", b"a\n");
    source.commit_all("a");
    let target = TempDir::new("clone");
    let dest = target.file_path("zajęty");
    write_file(&format!("{dest}/moje.txt"), b"moje\n");
    let client = env.client();
    let o: Outcome = env.await_call(|d| client.clone_repository(source.root(), &dest, "", None, d));
    assert!(!o.ok);
    assert!(o.message.contains("not an empty folder"), "{}", o.message);
    assert!(path_exists(&format!("{dest}/moje.txt")));
    assert!(!path_exists(&format!("{dest}/a.txt")));

    let f: Outcome = env.await_call(|d| {
        client.clone_repository(source.root(), &format!("{dest}/moje.txt"), "", None, d)
    });
    assert!(!f.ok);
    assert!(
        !env.await_call::<Outcome>(|d| client.clone_repository("", &dest, "", None, d))
            .ok
    );
    assert!(
        !env.await_call::<Outcome>(|d| {
            client.clone_repository("--upload-pack=x", &dest, "", None, d)
        })
        .ok
    );
}

#[test]
fn clone_failure_leaves_nothing() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let target = TempDir::new("clone");
    let dest = target.file_path("nic");
    let missing = target.file_path("nie ma takiego repozytorium");
    let client = env.client();
    let o: Outcome = env.await_call(|d| client.clone_repository(&missing, &dest, "", None, d));
    assert!(!o.ok);
    assert!(!o.message.is_empty());
    assert!(!path_exists(&dest));

    std::fs::create_dir_all(&dest).unwrap();
    let e: Outcome = env.await_call(|d| client.clone_repository(&missing, &dest, "", None, d));
    assert!(!e.ok);
    assert!(Path::new(&dest).is_dir());
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0);
}

#[test]
fn clone_stopped() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let target = TempDir::new("clone");
    let dest = target.file_path("przerwany");
    let client = env.client();
    let (cell, put) = slot::<Outcome>();
    client.clone_repository("https://example.com/a/b.git", &dest, "klon", None, put);
    assert_eq!(client.running(), 1);
    assert!(!client.stop("inny"));
    assert!(client.stop("klon"));
    env.runner.poll();
    let o = cell.borrow_mut().take().expect("stopped");
    assert!(!o.ok);
    assert_eq!(o.message, "Stopped");
    assert!(!path_exists(&dest));
    assert_eq!(client.running(), 0);
    assert!(!client.stop("klon"));
}

#[test]
fn clone_says_why_signing_in_failed() {
    let env = TestEnv::new();
    let dir = TempDir::new("clone");
    env.set_interceptor(|cmd: &Command| {
        if cmd.args.iter().any(|a| a == "clone") {
            Some(output_err(
                128,
                "Cloning into 'x'...\ngit@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\n",
            ))
        } else {
            None
        }
    });
    let client = env.client();
    let o: Outcome = env.await_call(|d| {
        client.clone_repository(
            "git@github.com:ja/repo.git",
            &dir.file_path("repo"),
            "",
            None,
            d,
        )
    });
    assert!(!o.ok);
    assert!(
        o.message.contains("Permission denied (publickey)"),
        "{}",
        o.message
    );
    assert!(
        o.message.contains("Could not read from remote repository"),
        "{}",
        o.message
    );
    assert!(is_authentication_failure(&o.message));
}

#[test]
fn repository_list_through_gh() {
    let env = TestEnv::new();
    env.set_interceptor(|cmd: &Command| {
        if cmd.program != "gh" {
            return None;
        }
        Some(output_ok(
            r#"[{"nameWithOwner":"ja/notatki","description":"Zażółć","isPrivate":true}]"#
                .as_bytes(),
        ))
    });
    let client = env.client_with_gh("gh");
    let list: HostedRepositoryList = env.await_call(|d| client.repository_list(50, d));
    assert!(list.ok, "{}", list.error);
    assert!(list.error.is_empty());
    assert_eq!(list.repositories.len(), 1);
    assert_eq!(list.repositories[0].name_with_owner, "ja/notatki");
    assert_eq!(list.repositories[0].description, "Zażółć");
    let args = env.gh_commands().pop().unwrap().args;
    assert_eq!(
        args,
        [
            "repo",
            "list",
            "--limit",
            "50",
            "--json",
            repository_list_fields()
        ]
    );

    env.set_interceptor(|cmd: &Command| {
        if cmd.program != "gh" {
            return None;
        }
        Some(output_err(
            4,
            "To get started with GitHub CLI, please run:  gh auth login\n",
        ))
    });
    let list: HostedRepositoryList = env.await_call(|d| client.repository_list(50, d));
    assert!(!list.ok);
    assert!(list.repositories.is_empty());
    assert!(list.error.contains("gh auth login"), "{}", list.error);

    client.set_gh_program("");
    let list: HostedRepositoryList = env.await_call(|d| client.repository_list(50, d));
    assert!(!list.ok);
    assert!(list.error.contains("not installed"), "{}", list.error);
}

// ---- History, comparisons, remotes, gh ---------------------------------------------------------

#[test]
fn log_of_commits() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let client = env.client();
    let empty = Repo::new(&env);
    let none: CommitList = env.await_call(|d| client.log(empty.root(), "", 100, d));
    assert!(none.ok, "{}", none.error);
    assert!(none.commits.is_empty());

    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("Pierwszy: zażółć");
    repo.write("a.txt", b"b\n");
    repo.commit_all("Drugi");
    repo.write("a.txt", b"c\n");
    repo.commit_all("Trzeci");
    let all: CommitList = env.await_call(|d| client.log(repo.root(), "", 100, d));
    assert!(all.ok);
    assert_eq!(all.commits.len(), 3);
    assert_eq!(all.commits[0].subject, "Trzeci");
    assert_eq!(all.commits[0].oid, repo.text(&["rev-parse", "HEAD"]));
    assert_eq!(all.commits[0].parents, vec![all.commits[1].oid.clone()]);
    assert_eq!(all.commits[2].subject, "Pierwszy: zażółć");
    assert!(all.commits[2].parents.is_empty());
    assert_eq!(all.commits[0].author_name, "Testowy Użytkownik");
    assert!(all.commits[0].author_time > 1_600_000_000);

    let two: CommitList = env.await_call(|d| client.log(repo.root(), "HEAD~1", 1, d));
    assert_eq!(two.commits.len(), 1);
    assert_eq!(two.commits[0].subject, "Drugi");

    let bad: CommitList = env.await_call(|d| client.log(repo.root(), "--all", 5, d));
    assert!(!bad.ok);
}

#[test]
fn changes_between_revisions() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\nb\n");
    repo.write("stary.txt", b"s\n");
    repo.commit_all("jeden");
    let first = repo.text(&["rev-parse", "HEAD"]);
    repo.write("a.txt", b"a\nB\nc\n");
    repo.remove("stary.txt");
    repo.write("folder ż/nowy.txt", b"n\n");
    repo.commit_all("dwa");
    let second = repo.text(&["rev-parse", "HEAD"]);

    let client = env.client();
    let r: ChangesReport =
        env.await_call(|d| client.changes_between(repo.root(), &first, &second, d));
    assert!(r.ok, "{}", r.error);
    assert_eq!(r.changes.len(), 3);
    let a = find_change(&r.changes, "a.txt").unwrap();
    assert_eq!(a.change, Change::Modified);
    assert_eq!((a.additions, a.deletions), (2, 1));
    assert_eq!(
        find_change(&r.changes, "stary.txt").unwrap().change,
        Change::Deleted
    );
    assert_eq!(
        find_change(&r.changes, "folder ż/nowy.txt").unwrap().change,
        Change::Added
    );

    // Root commit against empty tree.
    let r: ChangesReport = env.await_call(|d| client.changes_between(repo.root(), "", &first, d));
    assert!(r.ok);
    assert_eq!(r.changes.len(), 2);
    assert_eq!(
        find_change(&r.changes, "a.txt").unwrap().change,
        Change::Added
    );

    // Commit against work tree: untracked included, index untouched.
    repo.write("nieśledzony.txt", b"u\n");
    let index = repo.index_bytes();
    let r: ChangesReport = env.await_call(|d| client.changes_between(repo.root(), &second, "", d));
    assert!(r.ok);
    assert_eq!(r.changes.len(), 1);
    assert_eq!(r.changes[0].path, "nieśledzony.txt");
    assert_eq!(repo.index_bytes(), index);

    // Invalid revisions.
    let r: ChangesReport =
        env.await_call(|d| client.changes_between(repo.root(), "nie-ma-takiej", &second, d));
    assert!(!r.ok && r.error.contains("nie-ma-takiej"));
    let r: ChangesReport =
        env.await_call(|d| client.changes_between(repo.root(), "--output=x", &second, d));
    assert!(!r.ok && !repo.exists("x"));
    let r: ChangesReport = env.await_call(|d| {
        client.changes_between(repo.root(), &GitClient::checkpoint_ref("brak"), "", d)
    });
    assert!(!r.ok);
    assert_eq!(r.error, "The checkpoint does not exist");
}

#[test]
fn file_texts_between_revisions() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", "stary ą\n".as_bytes());
    repo.commit_all("jeden");
    let first = repo.text(&["rev-parse", "HEAD"]);
    repo.write("a.txt", "nowy ę\n".as_bytes());
    repo.write("b.txt", b"b\n");
    repo.commit_all("dwa");
    repo.write("a.txt", b"na dysku\n");

    let client = env.client();
    let mut req = FileTextsRequest {
        path: "a.txt".to_string(),
        old_path: String::new(),
        base: first.clone(),
        target: "HEAD".to_string(),
    };
    let t: FileTexts = env.await_call(|d| client.file_texts(repo.root(), &req, d));
    assert!(t.ok, "{}", t.error);
    assert_eq!(t.old_text, "stary ą\n");
    assert_eq!(t.new_text, "nowy ę\n");
    assert!(t.old_exists && t.new_exists);

    req.path = "b.txt".to_string();
    let t: FileTexts = env.await_call(|d| client.file_texts(repo.root(), &req, d));
    assert!(t.ok && !t.old_exists);
    assert_eq!(t.new_text, "b\n");

    req.base = "HEAD".to_string();
    req.target = first.clone();
    let t: FileTexts = env.await_call(|d| client.file_texts(repo.root(), &req, d));
    assert!(t.ok && t.old_exists && !t.new_exists && t.new_text.is_empty());

    req.path = "a.txt".to_string();
    req.base.clear();
    req.target = first;
    let t: FileTexts = env.await_call(|d| client.file_texts(repo.root(), &req, d));
    assert!(t.ok);
    assert_eq!(t.new_text, "stary ą\n");

    req.target = "--output=x".to_string();
    let t: FileTexts = env.await_call(|d| client.file_texts(repo.root(), &req, d));
    assert!(!t.ok);
}

#[test]
fn merge_base_and_default_branch() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let client = env.client();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let base = repo.text(&["rev-parse", "HEAD"]);
    let d: DefaultBranch = env.await_call(|cb| client.default_branch(repo.root(), cb));
    assert!(d.ok);
    assert_eq!((d.name.as_str(), d.reference.as_str()), ("main", "main"));

    repo.git(&["switch", "-q", "-c", "funkcja/żółw"]);
    repo.write("b.txt", b"b\n");
    repo.commit_all("b");
    repo.git(&["switch", "-q", "main"]);
    repo.write("c.txt", b"c\n");
    repo.commit_all("c");
    let m: Outcome =
        env.await_call(|cb| client.merge_base(repo.root(), "main", "funkcja/żółw", cb));
    assert!(m.ok, "{}", m.message);
    assert_eq!(m.value, base);
    assert!(
        !env.await_call::<Outcome>(|cb| client.merge_base(repo.root(), "main", "-x", cb))
            .ok
    );

    repo.git(&["switch", "-q", "--orphan", "sierota"]);
    repo.write("d.txt", b"d\n");
    repo.commit_all("d");
    assert!(
        !env.await_call::<Outcome>(|cb| client.merge_base(repo.root(), "main", "sierota", cb))
            .ok
    );

    let old = Repo::new(&env);
    old.git(&["switch", "-q", "--orphan", "master"]);
    old.write("a", b"a");
    old.commit_all("a");
    let d: DefaultBranch = env.await_call(|cb| client.default_branch(old.root(), cb));
    assert_eq!(d.name, "master");

    let clone_dir = TempDir::new("clone");
    env.git_in(clone_dir.path(), &["clone", "-q", repo.root(), "klon"]);
    let clone = clone_dir.file_path("klon");
    env.git_in(&clone, &["remote", "set-head", "origin", "funkcja/żółw"]);
    let d: DefaultBranch = env.await_call(|cb| client.default_branch(&clone, cb));
    assert!(d.ok);
    assert_eq!(
        (d.name.as_str(), d.reference.as_str()),
        ("funkcja/żółw", "origin/funkcja/żółw")
    );

    let empty = Repo::new(&env);
    let d: DefaultBranch = env.await_call(|cb| client.default_branch(empty.root(), cb));
    assert!(!d.ok);
}

#[test]
fn fork_pull_request_target() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let client = env.client();
    let repo = Repo::new(&env);
    repo.write("a", b"a");
    repo.commit_all("a");
    repo.git(&["remote", "add", "origin", "git@github.com:ja/repo.git"]);
    let t: ForkTarget = env.await_call(|d| client.pull_request_target(repo.root(), "main", d));
    assert!(t.repo.is_empty() && t.head.is_empty());

    repo.git(&[
        "remote",
        "add",
        "upstream",
        "https://github.com/org/repo.git",
    ]);
    let t: ForkTarget = env.await_call(|d| client.pull_request_target(repo.root(), "main", d));
    assert_eq!((t.repo.as_str(), t.head.as_str()), ("org/repo", "ja:main"));

    repo.git(&["config", "branch.main.pushRemote", "upstream"]);
    let t: ForkTarget = env.await_call(|d| client.pull_request_target(repo.root(), "main", d));
    assert!(t.repo.is_empty());
}

#[test]
fn pull_request_view() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    env.set_interceptor(|cmd: &Command| {
        if cmd.program != "gh" {
            return None;
        }
        Some(output_ok(
            r#"{"number":42,"url":"https://github.com/ja/repo/pull/42","state":"OPEN","isDraft":true,"title":"Żółw","baseRefName":"main"}"#.as_bytes(),
        ))
    });
    let client = env.client_with_gh("gh");
    let s: PullRequestStatus = env.await_call(|d| client.pull_request_for(repo.root(), "", "", d));
    assert!(s.ok, "{}", s.error);
    assert!(s.found);
    assert_eq!(s.pr.number, 42);
    assert_eq!(s.pr.state, "draft");
    assert_eq!(s.pr.title, "Żółw");
    assert_eq!(
        env.gh_commands().last().unwrap().args,
        [
            "pr",
            "view",
            "--json",
            "number,url,state,isDraft,title,baseRefName"
        ]
    );

    let _s: PullRequestStatus =
        env.await_call(|d| client.pull_request_for(repo.root(), "ja:x", "org/repo", d));
    assert_eq!(
        env.gh_commands().last().unwrap().args,
        [
            "pr",
            "view",
            "ja:x",
            "--repo",
            "org/repo",
            "--json",
            "number,url,state,isDraft,title,baseRefName"
        ]
    );

    env.set_interceptor(|cmd: &Command| {
        (cmd.program == "gh").then(|| output_err(1, "no pull requests found for branch \"x\"\n"))
    });
    let s: PullRequestStatus = env.await_call(|d| client.pull_request_for(repo.root(), "", "", d));
    assert!(s.ok && !s.found);

    env.set_interceptor(|cmd: &Command| {
        (cmd.program == "gh").then(|| {
            output_err(
                4,
                "To get started with GitHub CLI, please run:  gh auth login\n",
            )
        })
    });
    let s: PullRequestStatus = env.await_call(|d| client.pull_request_for(repo.root(), "", "", d));
    assert!(!s.ok && s.error.contains("gh auth login"));

    client.set_gh_program("");
    let s: PullRequestStatus = env.await_call(|d| client.pull_request_for(repo.root(), "", "", d));
    assert!(!s.ok);

    env.set_interceptor(|cmd: &Command| {
        (cmd.program == "gh").then(|| output_ok(b"https://github.com/org/repo/pull/7\n"))
    });
    client.set_gh_program("gh");
    let pr = PullRequest {
        title: "Tytuł".to_string(),
        body: String::new(),
        draft: false,
        base: "rozwój".to_string(),
        head: "ja:funkcja".to_string(),
        repo: "org/repo".to_string(),
    };
    let o: Outcome = env.await_call(|d| client.create_pull_request(repo.root(), &pr, d));
    assert!(o.ok);
    assert_eq!(o.url, "https://github.com/org/repo/pull/7");
    let args = env.gh_commands().pop().unwrap().args;
    assert_eq!(arg_after(&args, "--base"), "rozwój");
    assert_eq!(arg_after(&args, "--head"), "ja:funkcja");
    assert_eq!(arg_after(&args, "--repo"), "org/repo");
}

#[test]
fn init_and_publish() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let client = env.client();
    let plain = Repo::plain(&env);
    let o: Outcome = env.await_call(|d| client.init_repository(plain.root(), d));
    assert!(o.ok, "{}", o.message);
    let info: RepoInfo = env.await_call(|d| client.repository(plain.root(), d));
    assert!(info.is_repo);
    assert!(
        !env.await_call::<Outcome>(|d| client.init_repository(&plain.path("brak"), d))
            .ok
    );

    env.set_interceptor(|cmd: &Command| {
        if cmd.program != "gh" {
            return None;
        }
        Some(brulion_host::Output {
            exit: brulion_host::Exit::Code(0),
            stdout: b"  https://github.com/ja/notatki\n".to_vec(),
            stderr: "\u{2713} Created repository ja/notatki on GitHub\n"
                .as_bytes()
                .to_vec(),
        })
    });
    client.set_gh_program("gh");
    let o: Outcome = env.await_call(|d| client.publish(plain.root(), "notatki", false, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.url, "https://github.com/ja/notatki");
    assert_eq!(
        env.gh_commands().last().unwrap().args,
        [
            "repo",
            "create",
            "notatki",
            "--private",
            "--source",
            plain.root(),
            "--remote",
            "origin",
            "--push"
        ]
    );
    let _o: Outcome = env.await_call(|d| client.publish(plain.root(), "ja/publiczne", true, d));
    assert!(
        env.gh_commands()
            .last()
            .unwrap()
            .args
            .contains(&"--public".to_string())
    );
    env.clear_gh_log();
    assert!(
        !env.await_call::<Outcome>(|d| client.publish(plain.root(), "--help", true, d))
            .ok
    );
    assert!(
        !env.await_call::<Outcome>(|d| client.publish(plain.root(), "żółw", true, d))
            .ok
    );
    assert!(env.gh_commands().is_empty());
}

#[test]
fn revert_an_older_turn() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n");
    repo.commit_all("a");
    let client = env.client();
    assert!(
        env.await_call::<Outcome>(|d| client.checkpoint(repo.root(), "t1", d))
            .ok
    );
    repo.write("a.txt", b"1\nDWA\n3\n4\n5\n6\n7\n8\n9\n10\n");
    repo.write("nowy ż.txt", b"n\n");
    assert!(
        env.await_call::<Outcome>(|d| client.checkpoint(repo.root(), "t2", d))
            .ok
    );
    repo.write(
        "a.txt",
        "1\nDWA\n3\n4\n5\n6\n7\n8\nDZIEWIĘĆ\n10\n".as_bytes(),
    );
    let index = repo.index_bytes();
    let o: Outcome = env.await_call(|d| {
        client.revert_between(
            repo.root(),
            &GitClient::checkpoint_ref("t1"),
            &GitClient::checkpoint_ref("t2"),
            d,
        )
    });
    assert!(o.ok, "{}", o.message);
    assert_eq!(
        repo.read("a.txt"),
        "1\n2\n3\n4\n5\n6\n7\n8\nDZIEWIĘĆ\n10\n".as_bytes()
    );
    assert!(!repo.exists("nowy ż.txt"));
    assert_eq!(repo.index_bytes(), index);

    // Overlapping edit since: refused, file untouched.
    assert!(
        env.await_call::<Outcome>(|d| client.checkpoint(repo.root(), "t3", d))
            .ok
    );
    repo.write("a.txt", b"1\n2\n3\n4\n5\n6\n7\n8\nINNE\n10\n");
    let o: Outcome = env.await_call(|d| {
        client.revert_between(
            repo.root(),
            &GitClient::checkpoint_ref("t2"),
            &GitClient::checkpoint_ref("t3"),
            d,
        )
    });
    assert!(!o.ok);
    assert_eq!(repo.read("a.txt"), b"1\n2\n3\n4\n5\n6\n7\n8\nINNE\n10\n");

    // Identical refs: nothing to revert (ok).
    let o: Outcome = env.await_call(|d| {
        client.revert_between(
            repo.root(),
            &GitClient::checkpoint_ref("t3"),
            &GitClient::checkpoint_ref("t3"),
            d,
        )
    });
    assert!(o.ok);
    assert!(
        !env.await_call::<Outcome>(|d| client.revert_between(repo.root(), "-x", "HEAD", d))
            .ok
    );
}

// ---- Files, hunks, commits ---------------------------------------------------------------------

#[test]
fn stage_and_unstage() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.write("usuń.txt", b"x\n");
    repo.commit_all("a");
    repo.write("a.txt", b"b\n");
    repo.remove("usuń.txt");
    #[cfg(not(windows))]
    let magic_name = {
        repo.write(":(glob)*", b"dziwna nazwa\n");
        true
    };
    #[cfg(windows)]
    let magic_name = false;
    repo.write("-n", b"opcja?\n");

    let client = env.client();
    let mut to_stage = strings(&["a.txt", "usuń.txt", "-n"]);
    if magic_name {
        to_stage.push(":(glob)*".to_string());
    }
    let o: Outcome = env.await_call(|d| client.stage(repo.root(), &to_stage, d));
    assert!(o.ok, "{}", o.message);
    let raw = repo.git(&["diff", "--cached", "--name-status", "-z"]);
    let parts = raw.split(|&b| b == 0).filter(|p| !p.is_empty()).count();
    assert_eq!(parts, if magic_name { 8 } else { 6 });
    assert!(repo.text(&["diff", "--name-only"]).is_empty());

    let mut to_unstage = strings(&["a.txt"]);
    if magic_name {
        to_unstage.push(":(glob)*".to_string());
    }
    let o: Outcome = env.await_call(|d| client.unstage(repo.root(), &to_unstage, d));
    assert!(o.ok, "{}", o.message);
    let staged = repo.text(&["diff", "--cached", "--name-only"]);
    assert!(!staged.contains("a.txt"));
    assert!(staged.contains("usuń.txt") || staged.contains("\\305"));
    assert_eq!(repo.read("a.txt"), b"b\n");
    if magic_name {
        let porcelain = repo.text(&["status", "--porcelain"]);
        assert!(porcelain.contains("?? \":(glob)*\"") || porcelain.contains("?? :(glob)*"));
    }

    assert!(
        !env.await_call::<Outcome>(|d| client.stage(repo.root(), &strings(&["../poza"]), d))
            .ok
    );
    assert!(
        !env.await_call::<Outcome>(|d| client.stage(repo.root(), &[], d))
            .ok
    );
}

#[test]
fn stage_in_empty_repository() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("pierwszy.txt", b"1\n");
    let client = env.client();
    assert!(
        env.await_call::<Outcome>(|d| client.stage(repo.root(), &strings(&["pierwszy.txt"]), d))
            .ok
    );
    assert_eq!(repo.text(&["ls-files"]), "pierwszy.txt");
    let o: Outcome =
        env.await_call(|d| client.unstage(repo.root(), &strings(&["pierwszy.txt"]), d));
    assert!(o.ok, "{}", o.message);
    assert!(repo.text(&["ls-files"]).is_empty());
    assert!(repo.exists("pierwszy.txt"));
}

#[test]
fn discard_files() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("zmieniony.txt", b"stary\n");
    repo.write("usunięty.txt", "był\n".as_bytes());
    repo.write("przeniesiony.txt", "przenoszę\nwiele\nlinii\n".as_bytes());
    repo.commit_all("a");
    repo.write("zmieniony.txt", b"nowy\n");
    repo.git(&["add", "zmieniony.txt"]);
    repo.write("zmieniony.txt", b"jeszcze nowszy\n");
    repo.remove("usunięty.txt");
    repo.write("dodany.txt", b"dodany\n");
    repo.git(&["add", "dodany.txt"]);
    repo.write("folder/nieśledzony.txt", b"u\n");
    repo.git(&["mv", "przeniesiony.txt", "nowa nazwa.txt"]);

    let client = env.client();
    for (path, old) in [
        ("zmieniony.txt", ""),
        ("usunięty.txt", ""),
        ("dodany.txt", ""),
        ("folder/nieśledzony.txt", ""),
        ("nowa nazwa.txt", "przeniesiony.txt"),
    ] {
        let o: Outcome = env.await_call(|d| client.discard(repo.root(), path, old, d));
        assert!(o.ok, "{path}: {}", o.message);
    }
    assert!(
        repo.text(&["status", "--porcelain", "--untracked-files=all"])
            .is_empty()
    );
    assert_eq!(repo.read("zmieniony.txt"), b"stary\n");
    assert_eq!(repo.read("usunięty.txt"), "był\n".as_bytes());
    assert_eq!(
        repo.read("przeniesiony.txt"),
        "przenoszę\nwiele\nlinii\n".as_bytes()
    );
    assert!(!repo.exists("dodany.txt"));
    assert!(!repo.exists("nowa nazwa.txt"));
    assert!(!repo.exists("folder/nieśledzony.txt"));

    let trashed = env.fs.trashed();
    assert!(
        trashed.iter().any(|p| p.ends_with("/dodany.txt")),
        "{trashed:?}"
    );
    assert!(
        trashed.iter().any(|p| p.ends_with("/nieśledzony.txt")),
        "{trashed:?}"
    );
}

#[test]
fn discard_refused() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.write("podrepo/plik", b"x");
    std::fs::create_dir_all(repo.path("podrepo/.git")).unwrap();
    let client = env.client();
    assert!(
        !env.await_call::<Outcome>(|d| client.discard(repo.root(), "podrepo", "", d))
            .ok
    );
    assert!(repo.exists("podrepo/plik"));
    assert!(
        !env.await_call::<Outcome>(|d| client.discard(repo.root(), "../a.txt", "", d))
            .ok
    );
    assert!(
        !env.await_call::<Outcome>(|d| client.discard(repo.root(), ".git/config", "", d))
            .ok
    );
    #[cfg(unix)]
    {
        let outside = TempDir::new("outside");
        let victim = outside.file_path("ofiara.txt");
        write_file(&victim, b"cenne\n");
        std::os::unix::fs::symlink(outside.path(), repo.path("link")).unwrap();
        assert!(
            !env.await_call::<Outcome>(|d| client.discard(repo.root(), "link/ofiara.txt", "", d))
                .ok
        );
        assert!(path_exists(&victim));
    }

    let conflicted = Repo::new(&env);
    conflicted.make_conflict();
    let _ = conflicted.git_status(&["merge", "-q", "inna"]);
    assert!(
        !env.await_call::<Outcome>(|d| client.discard(conflicted.root(), "wspólny.txt", "", d))
            .ok
    );
    assert!(String::from_utf8_lossy(&conflicted.read("wspólny.txt")).contains("<<<<<<<"));
}

#[test]
fn single_lines() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("wiersze.txt", b"a\nb\nc\nd\n");
    repo.commit_all("a");
    repo.write("wiersze.txt", "a\nB żółw\nC\nd\n".as_bytes());
    let client = env.client();
    let o: Outcome = env.await_call(|d| {
        client.apply_lines(
            repo.root(),
            "wiersze.txt",
            HunkAction::Stage,
            LineRanges {
                old_first: 2,
                old_last: 2,
                new_first: 2,
                new_last: 2,
            },
            d,
        )
    });
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.message, "Staged the lines");
    assert_eq!(repo.text(&["show", ":wiersze.txt"]), "a\nB żółw\nc\nd");

    let o: Outcome = env.await_call(|d| {
        client.apply_lines(
            repo.root(),
            "wiersze.txt",
            HunkAction::Discard,
            LineRanges {
                old_first: 3,
                old_last: 3,
                new_first: 3,
                new_last: 3,
            },
            d,
        )
    });
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.message, "Threw the lines away");
    assert_eq!(repo.read("wiersze.txt"), "a\nB żółw\nc\nd\n".as_bytes());

    let o: Outcome = env.await_call(|d| {
        client.apply_lines(
            repo.root(),
            "wiersze.txt",
            HunkAction::Unstage,
            LineRanges {
                old_first: 2,
                old_last: 2,
                new_first: 2,
                new_last: 2,
            },
            d,
        )
    });
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.message, "Unstaged the lines");
    assert!(repo.text(&["diff", "--cached", "--name-only"]).is_empty());

    assert!(
        !env.await_call::<Outcome>(|d| {
            client.apply_lines(
                repo.root(),
                "wiersze.txt",
                HunkAction::Stage,
                LineRanges {
                    old_first: 4,
                    old_last: 4,
                    new_first: 4,
                    new_last: 4,
                },
                d,
            )
        })
        .ok
    );
}

#[test]
fn hunk_of_a_range_reverted() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    let mut lines = String::new();
    for i in 1..=30 {
        lines.push_str(&format!("linia {i}\n"));
    }
    repo.write("plik ż.txt", lines.as_bytes());
    repo.commit_all("a");
    let changed = lines
        .replace("linia 3\n", "LINIA 3\n")
        .replace("linia 25\n", "LINIA 25\nnowa po 25\n");
    repo.write("plik ż.txt", changed.as_bytes());
    repo.commit_all("b");
    let client = env.client();

    let revert = |path: &str, base: &str, target: &str, first: i32, last: i32| -> Outcome {
        env.await_call(|d| {
            client.revert_hunk(
                repo.root(),
                &RangeHunkRequest {
                    path: path.to_string(),
                    base: base.to_string(),
                    target: target.to_string(),
                    first,
                    last,
                },
                d,
            )
        })
    };

    let o = revert("plik ż.txt", "HEAD~1", "HEAD", 25, 26);
    assert!(o.ok, "{}", o.message);
    let expected = lines.replace("linia 3\n", "LINIA 3\n");
    assert_eq!(repo.read("plik ż.txt"), expected.as_bytes());
    assert!(repo.text(&["diff", "--cached", "--name-only"]).is_empty());

    let edited = expected.replace("LINIA 3\n", "linia trzecia, moja\n");
    repo.write("plik ż.txt", edited.as_bytes());
    assert!(!revert("plik ż.txt", "HEAD~1", "HEAD", 3, 3).ok);
    assert_eq!(repo.read("plik ż.txt"), edited.as_bytes());

    let o = revert("plik ż.txt", "HEAD~1", "HEAD", 12, 12);
    assert!(!o.ok && o.message.contains("revert"), "{}", o.message);
    assert!(!revert("plik ż.txt", "--output=x", "HEAD", 3, 3).ok);
    assert!(!repo.exists("x"));
    assert!(!revert("../poza.txt", "HEAD~1", "HEAD", 3, 3).ok);
    assert!(!revert("plik ż.txt", "HEAD~1", "HEAD", 0, 3).ok);
    assert!(!revert("plik ż.txt", "HEAD~1", "HEAD", 3, 0).ok);
    assert_eq!(repo.read("plik ż.txt"), edited.as_bytes());

    let o = revert("plik ż.txt", "HEAD", "", 3, 3);
    assert!(o.ok, "{}", o.message);
    assert_eq!(repo.read("plik ż.txt"), expected.as_bytes());

    let shifted = format!("nowa 1\nnowa 2\nnowa 3\n{expected}").replace("linia 12\n", "LINIA 12\n");
    repo.write("plik ż.txt", shifted.as_bytes());
    repo.commit_all("c");
    let o = revert("plik ż.txt", "HEAD~1", "HEAD", 15, 15);
    assert!(o.ok, "{}", o.message);
    assert_eq!(
        repo.read("plik ż.txt"),
        format!("nowa 1\nnowa 2\nnowa 3\n{expected}").as_bytes()
    );
}

#[test]
fn hunk_of_a_range_staged() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    let mut lines = String::new();
    for i in 1..=30 {
        lines.push_str(&format!("linia {i}\n"));
    }
    repo.write("plik ż.txt", lines.as_bytes());
    repo.commit_all("a");
    let client = env.client();
    assert!(
        env.await_call::<Outcome>(|d| client.checkpoint(repo.root(), "przed", d))
            .ok
    );
    let turn = lines
        .replace("linia 3\n", "LINIA 3\n")
        .replace("linia 25\n", "LINIA 25\n");
    repo.write("plik ż.txt", turn.as_bytes());
    let o: Outcome = env.await_call(|d| {
        client.stage_hunk_of(
            repo.root(),
            &RangeHunkRequest {
                path: "plik ż.txt".to_string(),
                base: GitClient::checkpoint_ref("przed"),
                target: String::new(),
                first: 25,
                last: 25,
            },
            d,
        )
    });
    assert!(o.ok, "{}", o.message);
    assert!(o.message.starts_with("Staged 1 hunk"), "{}", o.message);
    let staged = String::from_utf8_lossy(&repo.git(&["show", ":plik ż.txt"])).into_owned();
    assert!(staged.contains("LINIA 25\n") && staged.contains("linia 3\n"));
    assert_eq!(repo.read("plik ż.txt"), turn.as_bytes());

    repo.commit_all("b");
    let o: Outcome = env.await_call(|d| {
        client.stage_hunk_of(
            repo.root(),
            &RangeHunkRequest {
                path: "plik ż.txt".to_string(),
                base: "HEAD~1".to_string(),
                target: "HEAD".to_string(),
                first: 3,
                last: 3,
            },
            d,
        )
    });
    assert!(!o.ok);
    assert!(repo.text(&["diff", "--cached", "--name-only"]).is_empty());
    assert!(
        !env.await_call::<Outcome>(|d| {
            client.stage_hunk_of(
                repo.root(),
                &RangeHunkRequest {
                    path: "plik ż.txt".to_string(),
                    base: "-x".to_string(),
                    target: String::new(),
                    first: 3,
                    last: 3,
                },
                d,
            )
        })
        .ok
    );
}

#[test]
fn hunk_of_an_added_or_deleted_file() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("stary.txt", b"a\nb\n");
    repo.commit_all("a");
    repo.write("nowy ż.txt", b"x\ny\n");
    repo.remove("stary.txt");
    repo.commit_all("b");
    let client = env.client();

    let o: Outcome = env.await_call(|d| {
        client.revert_hunk(
            repo.root(),
            &RangeHunkRequest {
                path: "nowy ż.txt".to_string(),
                base: "HEAD~1".to_string(),
                target: "HEAD".to_string(),
                first: 1,
                last: 2,
            },
            d,
        )
    });
    assert!(o.ok, "{}", o.message);
    assert!(!repo.exists("nowy ż.txt"));

    let o: Outcome = env.await_call(|d| {
        client.revert_hunk(
            repo.root(),
            &RangeHunkRequest {
                path: "stary.txt".to_string(),
                base: "HEAD~1".to_string(),
                target: "HEAD".to_string(),
                first: 1,
                last: 1,
            },
            d,
        )
    });
    assert!(o.ok, "{}", o.message);
    assert_eq!(repo.read("stary.txt"), b"a\nb\n");

    assert!(
        env.await_call::<Outcome>(|d| client.checkpoint(repo.root(), "t0", d))
            .ok
    );
    repo.write("z tury.txt", b"1\n2\n");
    let o: Outcome = env.await_call(|d| {
        client.stage_hunk_of(
            repo.root(),
            &RangeHunkRequest {
                path: "z tury.txt".to_string(),
                base: GitClient::checkpoint_ref("t0"),
                target: String::new(),
                first: 1,
                last: 2,
            },
            d,
        )
    });
    assert!(o.ok, "{}", o.message);
    assert_eq!(repo.git(&["show", ":z tury.txt"]), b"1\n2\n");

    repo.write("druga z tury.txt", b"3\n");
    let o: Outcome = env.await_call(|d| {
        client.revert_hunk(
            repo.root(),
            &RangeHunkRequest {
                path: "druga z tury.txt".to_string(),
                base: GitClient::checkpoint_ref("t0"),
                target: String::new(),
                first: 1,
                last: 1,
            },
            d,
        )
    });
    assert!(o.ok, "{}", o.message);
    assert!(!repo.exists("druga z tury.txt"));
}

#[test]
fn hunks() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    let mut lines = String::new();
    for i in 1..=30 {
        lines.push_str(&format!("linia {i}\n"));
    }
    repo.write("plik ż.txt", lines.as_bytes());
    repo.commit_all("a");
    let changed = lines
        .replace("linia 3\n", "LINIA 3\n")
        .replace("linia 25\n", "LINIA 25\nnowa po 25\n");
    repo.write("plik ż.txt", changed.as_bytes());
    let client = env.client();

    let o: Outcome = env
        .await_call(|d| client.apply_hunk(repo.root(), "plik ż.txt", HunkAction::Stage, 25, 26, d));
    assert!(o.ok, "{}", o.message);
    assert!(o.message.starts_with("Staged 1 hunk"), "{}", o.message);
    let staged = String::from_utf8_lossy(&repo.git(&["show", ":plik ż.txt"])).into_owned();
    assert!(staged.contains("LINIA 25\nnowa po 25\n"));
    assert!(staged.contains("linia 3\n"));
    assert_eq!(repo.read("plik ż.txt"), changed.as_bytes());

    assert!(
        !env.await_call::<Outcome>(|d| {
            client.apply_hunk(repo.root(), "plik ż.txt", HunkAction::Stage, 25, 26, d)
        })
        .ok
    );
    assert!(
        env.await_call::<Outcome>(|d| {
            client.apply_hunk(repo.root(), "plik ż.txt", HunkAction::Stage, 3, 3, d)
        })
        .ok
    );
    assert_eq!(repo.git(&["show", ":plik ż.txt"]), changed.as_bytes());

    let o: Outcome = env
        .await_call(|d| client.apply_hunk(repo.root(), "plik ż.txt", HunkAction::Unstage, 3, 3, d));
    assert!(o.ok, "{}", o.message);
    assert!(o.message.starts_with("Unstaged 1 hunk"), "{}", o.message);
    let staged = String::from_utf8_lossy(&repo.git(&["show", ":plik ż.txt"])).into_owned();
    assert!(staged.contains("linia 3\n") && staged.contains("LINIA 25\n"));

    assert!(
        !env.await_call::<Outcome>(|d| {
            client.apply_hunk(repo.root(), "plik ż.txt", HunkAction::Discard, 0, 3, d)
        })
        .ok
    );
    assert!(
        !env.await_call::<Outcome>(|d| {
            client.apply_hunk(repo.root(), "plik ż.txt", HunkAction::Discard, 3, 0, d)
        })
        .ok
    );
    assert!(String::from_utf8_lossy(&repo.read("plik ż.txt")).contains("LINIA 3\n"));
    let o: Outcome = env
        .await_call(|d| client.apply_hunk(repo.root(), "plik ż.txt", HunkAction::Discard, 3, 3, d));
    assert!(o.ok, "{}", o.message);
    assert!(o.message.starts_with("Threw away 1 hunk"), "{}", o.message);
    let now = String::from_utf8_lossy(&repo.read("plik ż.txt")).into_owned();
    assert!(now.contains("linia 3\n") && now.contains("LINIA 25\nnowa po 25\n"));
    assert!(repo.text(&["diff", "--name-only"]).is_empty());

    // Binary file has no hunks.
    repo.write("obraz.bin", b"\0\x01\x02");
    repo.commit_all("bin");
    repo.write("obraz.bin", b"\0\x01\x03");
    assert!(
        !env.await_call::<Outcome>(|d| {
            client.apply_hunk(repo.root(), "obraz.bin", HunkAction::Stage, 1, 1, d)
        })
        .ok
    );
    assert!(
        !env.await_call::<Outcome>(|d| {
            client.apply_hunk(repo.root(), "../x", HunkAction::Stage, 1, 1, d)
        })
        .ok
    );
}

#[test]
fn commit_chosen_files() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.write("b.txt", b"b\n");
    repo.write("usuń.txt", b"u\n");
    repo.commit_all("start");
    repo.write("a.txt", b"A\n");
    repo.write("b.txt", b"B staged\n");
    repo.git(&["add", "b.txt"]);
    repo.write("b.txt", b"B staged and more\n");
    repo.remove("usuń.txt");
    repo.write("nowy ą.txt", b"n\n");
    repo.write("zostaje.txt", b"z\n");

    let client = env.client();
    let req = CommitRequest {
        message: "Tylko wybrane: a, usunięcie i nowy".to_string(),
        mode: "paths".to_string(),
        paths: strings(&["a.txt", "usuń.txt", "nowy ą.txt"]),
        untracked: strings(&["nowy ą.txt"]),
        new_branch: String::new(),
    };
    let o: Outcome = env.await_call(|d| client.commit(repo.root(), &req, d));
    assert!(o.ok, "{}", o.message);
    let committed = repo.text(&[
        "-c",
        "core.quotepath=off",
        "show",
        "--name-status",
        "--format=",
        "HEAD",
    ]);
    assert!(committed.contains("M\ta.txt"), "{committed}");
    assert!(committed.contains("D\tusuń.txt"), "{committed}");
    assert!(committed.contains("A\tnowy ą.txt"), "{committed}");
    assert!(!committed.contains("b.txt") && !committed.contains("zostaje"));
    assert_eq!(repo.git(&["show", ":b.txt"]), b"B staged\n");
    assert_eq!(repo.read("b.txt"), b"B staged and more\n");
    assert!(
        repo.text(&["status", "--porcelain"])
            .contains("?? zostaje.txt")
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        repo.write(".git/hooks/pre-commit", b"#!/bin/sh\nexit 1\n");
        std::fs::set_permissions(
            repo.path(".git/hooks/pre-commit"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let refused = CommitRequest {
            message: "Odrzucony".to_string(),
            mode: "paths".to_string(),
            paths: strings(&["zostaje.txt"]),
            untracked: strings(&["zostaje.txt"]),
            new_branch: String::new(),
        };
        let r: Outcome = env.await_call(|d| client.commit(repo.root(), &refused, d));
        assert!(!r.ok);
        assert!(
            repo.text(&["status", "--porcelain"])
                .contains("?? zostaje.txt")
        );
        repo.remove(".git/hooks/pre-commit");
    }

    let none = CommitRequest {
        message: "x".to_string(),
        mode: "paths".to_string(),
        ..CommitRequest::default()
    };
    assert!(
        !env.await_call::<Outcome>(|d| client.commit(repo.root(), &none, d))
            .ok
    );

    // Caller did not list an untracked file in `untracked`: git finds it anyway.
    repo.write("świeży.txt", b"s\n");
    let unknown = CommitRequest {
        message: "Świeży".to_string(),
        mode: "paths".to_string(),
        paths: strings(&["świeży.txt"]),
        ..CommitRequest::default()
    };
    let u: Outcome = env.await_call(|d| client.commit(repo.root(), &unknown, d));
    assert!(u.ok, "{}", u.message);
    assert!(
        repo.text(&[
            "-c",
            "core.quotepath=off",
            "show",
            "--name-status",
            "--format=",
            "HEAD",
        ])
        .contains("A\tświeży.txt")
    );
}

#[test]
fn commit_staged_only() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n");
    repo.commit_all("start");
    repo.write(
        "a.txt",
        "1\nDWA\n3\n4\n5\n6\n7\n8\n9\nDZIESIĘĆ\n".as_bytes(),
    );
    let client = env.client();
    assert!(
        env.await_call::<Outcome>(|d| {
            client.apply_hunk(repo.root(), "a.txt", HunkAction::Stage, 2, 2, d)
        })
        .ok
    );
    let req = CommitRequest {
        message: "Tylko część pliku".to_string(),
        mode: "staged".to_string(),
        paths: strings(&["a.txt"]),
        ..CommitRequest::default()
    };
    let o: Outcome = env.await_call(|d| client.commit(repo.root(), &req, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(
        repo.git(&["show", "HEAD:a.txt"]),
        b"1\nDWA\n3\n4\n5\n6\n7\n8\n9\n10\n"
    );
    assert_eq!(
        repo.read("a.txt"),
        "1\nDWA\n3\n4\n5\n6\n7\n8\n9\nDZIESIĘĆ\n".as_bytes()
    );
    assert!(
        !env.await_call::<Outcome>(|d| client.commit(repo.root(), &req, d))
            .ok
    );
}

#[test]
fn commit_on_new_branch() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("start");
    repo.write("a.txt", b"b\n");
    let client = env.client();
    let mut req = CommitRequest {
        message: "Na nowej gałęzi".to_string(),
        new_branch: "funkcja/nowa-gałąź".to_string(),
        ..CommitRequest::default()
    };
    let o: Outcome = env.await_call(|d| client.commit(repo.root(), &req, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(
        repo.text(&["symbolic-ref", "--short", "HEAD"]),
        "funkcja/nowa-gałąź"
    );
    assert_eq!(repo.text(&["log", "-1", "--format=%s", "main"]), "start");
    req.new_branch = "zła nazwa".to_string();
    assert!(
        !env.await_call::<Outcome>(|d| client.commit(repo.root(), &req, d))
            .ok
    );
}

#[test]
fn commit_refuses_conflict_markers() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("start");
    repo.write("a.txt", b"a\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> inna\n");
    repo.write("b.txt", b"czysty\n");
    let client = env.client();
    let found: Vec<String> = env.await_call(|d| {
        client.conflict_markers(
            repo.root(),
            &strings(&["a.txt", "b.txt", "brak.txt", "../x"]),
            d,
        )
    });
    assert_eq!(found, ["a.txt"]);

    let req = CommitRequest {
        message: "Z konfliktem".to_string(),
        paths: strings(&["a.txt", "b.txt"]),
        ..CommitRequest::default()
    };
    let o: Outcome = env.await_call(|d| client.commit(repo.root(), &req, d));
    assert!(!o.ok);
    assert!(o.message.contains("a.txt") && !o.message.contains("b.txt"));
    assert_eq!(repo.text(&["log", "-1", "--format=%s"]), "start");

    let mut many = Vec::new();
    for i in 0..40 {
        let name = format!("plik{i}.txt");
        let body: &[u8] = if i == 37 {
            b">>>>>>> koniec\n"
        } else {
            b"ok\n"
        };
        repo.write(&name, body);
        many.push(name);
    }
    let found: Vec<String> = env.await_call(|d| client.conflict_markers(repo.root(), &many, d));
    assert_eq!(found, ["plik37.txt"]);
}

// ---- Merges, rebases, stashes ------------------------------------------------------------------

#[test]
fn merge_conflict_resolved() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.make_conflict();
    let (code, _, _) = repo.git_status(&["merge", "-q", "inna"]);
    assert_ne!(code, 0);
    let client = env.client();
    let info: RepoInfo = env.await_call(|d| client.repository(repo.root(), d));
    assert_eq!(client.operation_in(&info.git_dir), Operation::Merge);
    assert_eq!(GitClient::operation_name(Operation::Merge), "merge");
    assert_eq!(
        GitClient::operation_from_name("cherryPick"),
        Operation::CherryPick
    );
    assert_eq!(GitClient::operation_from_name("x"), Operation::None);

    assert!(
        !env.await_call::<Outcome>(|d| client.continue_operation(repo.root(), Operation::Merge, d))
            .ok
    );
    assert!(
        !env.await_call::<Outcome>(|d| {
            client.resolve(repo.root(), "wspólny.txt", Resolution::Resolved, d)
        })
        .ok
    );

    repo.write("wspólny.txt", b"jeden\nDWA z obu\ntrzy\n");
    let o: Outcome =
        env.await_call(|d| client.resolve(repo.root(), "wspólny.txt", Resolution::Resolved, d));
    assert!(o.ok, "{}", o.message);

    let o: Outcome =
        env.await_call(|d| client.resolve(repo.root(), "usunięty.txt", Resolution::Ours, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(repo.read("usunięty.txt"), b"zmieniony\n");
    assert!(repo.text(&["ls-files", "-u"]).is_empty());

    let o: Outcome =
        env.await_call(|d| client.continue_operation(repo.root(), Operation::Merge, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(client.operation_in(&info.git_dir), Operation::None);
    assert_eq!(
        repo.text(&["log", "-1", "--format=%s"]),
        "Merge branch 'inna'"
    );
    assert_eq!(repo.text(&["rev-list", "--count", "--merges", "HEAD"]), "1");
    assert!(
        !env.await_call::<Outcome>(|d| {
            client.resolve(repo.root(), "wspólny.txt", Resolution::Theirs, d)
        })
        .ok
    );
}

#[test]
fn merge_aborted() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.make_conflict();
    let head = repo.text(&["rev-parse", "HEAD"]);
    let _ = repo.git_status(&["merge", "-q", "inna"]);
    let client = env.client();
    let o: Outcome = env.await_call(|d| client.abort_operation(repo.root(), Operation::Merge, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(repo.text(&["rev-parse", "HEAD"]), head);
    assert_eq!(repo.read("wspólny.txt"), b"jeden\nDWA z main\ntrzy\n");
    assert!(repo.text(&["status", "--porcelain"]).is_empty());
    assert!(
        !env.await_call::<Outcome>(|d| client.abort_operation(repo.root(), Operation::None, d))
            .ok
    );
}

#[test]
fn take_theirs_of_a_deletion() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.make_conflict();
    let _ = repo.git_status(&["merge", "-q", "inna"]);
    let client = env.client();
    let o: Outcome =
        env.await_call(|d| client.resolve(repo.root(), "usunięty.txt", Resolution::Theirs, d));
    assert!(o.ok, "{}", o.message);
    assert!(!repo.exists("usunięty.txt"));
    let o: Outcome =
        env.await_call(|d| client.resolve(repo.root(), "wspólny.txt", Resolution::Theirs, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(repo.read("wspólny.txt"), b"jeden\nDWA z innej\ntrzy\n");
    assert!(repo.text(&["ls-files", "-u"]).is_empty());
}

#[test]
fn rebase_continued() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.make_conflict();
    repo.git(&["switch", "-q", "inna"]);
    let (code, _, _) = repo.git_status(&["rebase", "main"]);
    assert_ne!(code, 0);
    let client = env.client();
    let info: RepoInfo = env.await_call(|d| client.repository(repo.root(), d));
    assert_eq!(client.operation_in(&info.git_dir), Operation::Rebase);
    assert!(
        env.await_call::<Outcome>(|d| {
            client.resolve(repo.root(), "wspólny.txt", Resolution::Theirs, d)
        })
        .ok
    );
    assert!(
        env.await_call::<Outcome>(|d| {
            client.resolve(repo.root(), "usunięty.txt", Resolution::Theirs, d)
        })
        .ok
    );
    let o: Outcome =
        env.await_call(|d| client.continue_operation(repo.root(), Operation::Rebase, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(client.operation_in(&info.git_dir), Operation::None);
    assert_eq!(repo.text(&["log", "-1", "--format=%s"]), "inna zmiana");
    assert_eq!(
        repo.text(&["rev-parse", "HEAD~1"]),
        repo.text(&["rev-parse", "main"])
    );
}

#[test]
fn rebase_skipped() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.make_conflict();
    repo.git(&["switch", "-q", "inna"]);
    let (code, _, _) = repo.git_status(&["rebase", "main"]);
    assert_ne!(code, 0);
    let client = env.client();
    let info: RepoInfo = env.await_call(|d| client.repository(repo.root(), d));
    assert_eq!(client.operation_in(&info.git_dir), Operation::Rebase);
    let o: Outcome = env.await_call(|d| client.skip_operation(repo.root(), Operation::Rebase, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(client.operation_in(&info.git_dir), Operation::None);
    assert_eq!(
        repo.text(&["rev-parse", "HEAD"]),
        repo.text(&["rev-parse", "main"])
    );
    assert!(repo.text(&["status", "--porcelain"]).is_empty());

    // Cherry-pick stopped by a conflict, skipped.
    repo.git(&["switch", "-q", "main"]);
    let head = repo.text(&["rev-parse", "HEAD"]);
    let _ = repo.git_status(&["cherry-pick", "ORIG_HEAD"]);
    if client.operation_in(&info.git_dir) == Operation::CherryPick {
        let o: Outcome =
            env.await_call(|d| client.skip_operation(repo.root(), Operation::CherryPick, d));
        assert!(o.ok, "{}", o.message);
        assert_eq!(client.operation_in(&info.git_dir), Operation::None);
        assert_eq!(repo.text(&["rev-parse", "HEAD"]), head);
    }

    assert!(
        !env.await_call::<Outcome>(|d| client.skip_operation(repo.root(), Operation::Merge, d))
            .ok
    );
    assert!(
        !env.await_call::<Outcome>(|d| client.skip_operation(repo.root(), Operation::None, d))
            .ok
    );
}

#[test]
fn cherry_pick_aborted() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.make_conflict();
    let head = repo.text(&["rev-parse", "HEAD"]);
    let _ = repo.git_status(&["cherry-pick", "inna"]);
    let client = env.client();
    let info: RepoInfo = env.await_call(|d| client.repository(repo.root(), d));
    assert_eq!(client.operation_in(&info.git_dir), Operation::CherryPick);
    let o: Outcome =
        env.await_call(|d| client.abort_operation(repo.root(), Operation::CherryPick, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(client.operation_in(&info.git_dir), Operation::None);
    assert_eq!(repo.text(&["rev-parse", "HEAD"]), head);
}

#[test]
fn stashes() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let client = env.client();
    let list: StashList = env.await_call(|d| client.stashes(repo.root(), d));
    assert!(list.ok && list.stashes.is_empty());
    assert!(
        !env.await_call::<Outcome>(|d| client.stash_push(repo.root(), "nic", d))
            .ok
    );

    repo.write("a.txt", b"zmiana\n");
    repo.write("nowy ż.txt", b"nowy\n");
    let o: Outcome = env.await_call(|d| client.stash_push(repo.root(), "Przed zmianą — ąę", d));
    assert!(o.ok, "{}", o.message);
    assert!(repo.text(&["status", "--porcelain"]).is_empty());

    repo.write("b.txt", b"b\n");
    assert!(
        env.await_call::<Outcome>(|d| client.stash_push(repo.root(), "", d))
            .ok
    );
    let list: StashList = env.await_call(|d| client.stashes(repo.root(), d));
    assert_eq!(list.stashes.len(), 2);
    assert_eq!(list.stashes[1].message, "On main: Przed zmianą — ąę");
    assert_eq!(list.stashes[1].branch, "main");
    let older = list.stashes[1].oid.clone();
    let newer = list.stashes[0].oid.clone();

    let o: Outcome = env.await_call(|d| client.stash_apply(repo.root(), &newer, false, d));
    assert!(o.ok, "{}", o.message);
    assert!(repo.exists("b.txt"));
    repo.remove("b.txt");

    let o: Outcome = env.await_call(|d| client.stash_apply(repo.root(), &older, true, d));
    assert!(o.ok, "{}", o.message);
    assert_eq!(repo.read("a.txt"), b"zmiana\n");
    assert_eq!(repo.read("nowy ż.txt"), b"nowy\n");
    let list: StashList = env.await_call(|d| client.stashes(repo.root(), d));
    assert_eq!(list.stashes.len(), 1);
    assert_eq!(list.stashes[0].oid, newer);

    let o: Outcome = env.await_call(|d| client.stash_drop(repo.root(), &newer, d));
    assert!(o.ok, "{}", o.message);
    let list: StashList = env.await_call(|d| client.stashes(repo.root(), d));
    assert!(list.stashes.is_empty());
    assert!(
        !env.await_call::<Outcome>(|d| client.stash_drop(repo.root(), &newer, d))
            .ok
    );
    assert!(
        !env.await_call::<Outcome>(|d| client.stash_apply(repo.root(), "--index", false, d))
            .ok
    );
}
