//! `CodeGit` (`src/app/gitpanel/codegit.{h,cpp}`) over real `git` in temporary repositories — the
//! 37 test functions of `tests/app/gitpanel/tst_codegit.cpp` (skipped when `git` is not on PATH),
//! with host watcher / timer events driven directly and `gh` answered in-process by the test
//! spawner.

mod support;

use brulion_app_code::codegit::{
    Checkpoint, CodeGitCommit, CodeGitCommitFiles, CodeGitEvent, DEBOUNCE_MS, MAX_ROWS,
    branch_name_for, row_of, turn_rows,
};
use brulion_app_code::diffrows::{
    Change as ChangeRow, DiffOptions, RowKind, TreeKind, diff_rows, tree_rows,
};
use brulion_app_code::gitclient::GitClient;
use brulion_gitcli::{is_valid_branch_name, is_valid_repository_name, subject_of};
use brulion_host::Command;
use std::path::Path;
use support::realgit::{
    Repo, TempDir, TestEnv, has_git, last_action, output_err, output_ok, path_exists, strings,
    write_file,
};

fn paths_of(rows: &[ChangeRow]) -> Vec<String> {
    rows.iter().map(|r| r.path.clone()).collect()
}

fn gh_runs(env: &TestEnv, a: &str, b: &str) -> Vec<Vec<String>> {
    env.gh_commands()
        .into_iter()
        .map(|c| c.args)
        .filter(|args| args.len() >= 2 && args[0] == a && args[1] == b)
        .collect()
}

fn arg_after<'a>(args: &'a [String], flag: &str) -> &'a str {
    let at = args
        .iter()
        .position(|a| a == flag)
        .unwrap_or_else(|| panic!("missing {flag} in {args:?}"));
    &args[at + 1]
}

#[test]
fn no_folder() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let git = env.code_git();
    git.refresh();
    env.settle();
    assert!(git.loaded());
    assert!(!git.is_repo());
    assert!(git.changes().is_empty());
    assert!(!git.busy());
}

#[test]
fn not_a_repository() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let folder = Repo::plain(&env);
    folder.write("notatka.md", "# Zażółć\n".as_bytes());
    let git = env.code_git();
    git.set_folder(folder.root());
    env.settle();
    assert!(git.loaded());
    assert!(!git.is_repo());
    assert!(!git.last_error().is_empty());
    assert!(git.top_level().is_empty());
    assert!(git.watched_paths().contains(&folder.root().to_string()));
    let _ = git.take_events();

    // An action there fails without running.
    git.commit(CodeGitCommit {
        message: "x".to_string(),
        ..CodeGitCommit::default()
    });
    env.settle();
    let events = git.take_events();
    let (ok, _, _) = last_action(&events, "commit").expect("commit finished");
    assert!(!ok);
    assert!(!git.busy());

    // The changes since a checkpoint there: answered, with nothing.
    git.changes_since("0123456789abcdef0123456789abcdef01234567");
    env.settle();
    let events = git.take_events();
    let since: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            CodeGitEvent::ChangesSinceReady { checkpoint, rows } => Some((checkpoint, rows)),
            _ => None,
        })
        .collect();
    assert_eq!(since.len(), 1);
    assert_eq!(since[0].0, "0123456789abcdef0123456789abcdef01234567");
    assert!(since[0].1.is_empty());

    // `git init` there: the watched folder sees .git appear via debounce.
    env.git_in(folder.root(), &["init", "-q"]);
    git.changed_on_disk();
    let events = git.take_events();
    assert!(events.contains(&CodeGitEvent::StartDebounceTimer(DEBOUNCE_MS)));
    git.fire_debounce();
    env.settle();
    assert!(git.is_repo());
    assert_eq!(git.top_level(), folder.root());
}

#[test]
fn deleted_folder() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert!(git.loaded() && git.is_repo());
    drop(repo);
    git.refresh();
    env.settle();
    assert!(!git.is_repo());
    assert!(git.changes().is_empty());
    assert!(!git.last_error().is_empty());
}

#[test]
fn rows() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("zmieniony.txt", b"a\nb\n");
    repo.write(
        "stara nazwa.txt",
        "tekst, który zostaje\nten sam\npo zmianie nazwy\n".as_bytes(),
    );
    repo.write("usunięty.txt", b"x\n");
    repo.commit_all("Początek");
    repo.write("zmieniony.txt", b"a\nB\nc\n");
    repo.git(&["mv", "stara nazwa.txt", "nowa nazwa.txt"]);
    repo.remove("usunięty.txt");
    repo.write("folder/głęboki/zażółć gęślą.md", "jaźń\n".as_bytes());

    let git = env.code_git();
    git.set_folder(&repo.path("folder/głęboki"));
    env.settle();
    let events = git.take_events();
    assert!(git.loaded());
    assert_eq!(git.change_count(), 4);
    assert!(git.is_repo());
    assert_eq!(git.top_level(), repo.root());
    assert_eq!(git.branch(), "main");
    assert!(git.has_commits());
    assert!(!git.detached());
    assert!(git.upstream().is_empty());
    assert_eq!(git.head_oid(), repo.text(&["rev-parse", "HEAD"]));
    assert!(events.contains(&CodeGitEvent::RevisionChanged));

    let changes = git.changes();
    let m = row_of(&changes, "zmieniony.txt").expect("modified row");
    assert_eq!(m.status, "modified");
    assert_eq!(m.letter, "M");
    assert_eq!(m.additions, 2);
    assert_eq!(m.deletions, 1);
    assert!(!m.staged);
    assert!(m.dir.is_empty());

    let r = row_of(&changes, "nowa nazwa.txt").expect("renamed row");
    assert_eq!(r.status, "renamed");
    assert_eq!(r.letter, "R");
    assert_eq!(r.old_path, "stara nazwa.txt");
    assert!(r.staged);

    let d = row_of(&changes, "usunięty.txt").expect("deleted row");
    assert_eq!(d.status, "deleted");
    assert_eq!(d.letter, "D");

    let u = row_of(&changes, "folder/głęboki/zażółć gęślą.md").expect("untracked row");
    assert_eq!(u.status, "untracked");
    assert_eq!(u.letter, "U");
    assert_eq!(u.name, "zażółć gęślą.md");
    assert_eq!(u.dir, "folder/głęboki");
    assert_eq!(u.additions, 1);

    // A refresh with nothing new changes nothing.
    git.refresh();
    env.settle();
    let before = git.revision();
    git.refresh();
    env.settle();
    assert_eq!(git.revision(), before);
}

#[test]
fn empty_repository() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("pierwszy.md", b"jeden\ndwa\n");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert!(git.loaded());
    assert_eq!(git.change_count(), 1);
    assert!(git.is_repo());
    assert!(!git.has_commits());
    assert_eq!(git.branch(), "main");
    let _ = git.take_events();

    git.request_diff("pierwszy.md", "");
    env.settle();
    let events = git.take_events();
    assert!(events.contains(&CodeGitEvent::DiffReady {
        path: "pierwszy.md".to_string(),
        old_text: String::new(),
        new_text: "jeden\ndwa\n".to_string(),
        binary: false,
        too_large: false,
    }));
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
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert!(git.loaded() && git.is_repo());
    assert!(git.detached());
    assert!(git.branch().is_empty());
    assert!(!git.head_oid().is_empty());
}

#[test]
fn watcher_follows_git() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.write("a.txt", b"b\n");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert!(git.loaded());
    assert_eq!(git.change_count(), 1);
    assert!(!row_of(&git.changes(), "a.txt").unwrap().staged);
    let watched = git.watched_paths();
    assert!(watched.iter().any(|p| p.ends_with("/.git/HEAD")));
    assert!(watched.iter().any(|p| p.ends_with("/.git/index")));
    assert!(watched.contains(&repo.root().to_string()));
    let _ = git.take_events();

    // Coalescing multiple disk notifications into one debounce timer.
    repo.git(&["add", "a.txt"]);
    git.changed_on_disk();
    git.changed_on_disk();
    let events = git.take_events();
    let starts = events
        .iter()
        .filter(|e| matches!(e, CodeGitEvent::StartDebounceTimer(_)))
        .count();
    assert_eq!(starts, 1);
    git.fire_debounce();
    env.settle();
    assert!(row_of(&git.changes(), "a.txt").unwrap().staged);

    // HEAD moves to another branch.
    repo.git(&["switch", "-q", "-c", "inna"]);
    git.changed_on_disk();
    git.fire_debounce();
    env.settle();
    assert_eq!(git.branch(), "inna");

    // A commit empties the list.
    repo.git(&["commit", "-q", "-m", "b"]);
    git.changed_on_disk();
    git.fire_debounce();
    env.settle();
    assert_eq!(git.change_count(), 0);

    // A new file at the top.
    repo.write("nowy.txt", b"n\n");
    git.changed_on_disk();
    git.fire_debounce();
    env.settle();
    assert_eq!(git.change_count(), 1);
    assert!(!git.refreshing());
    let _ = git.take_events();
    // Settled: no further refresh requested on its own.
    env.settle();
    assert!(!git.take_events().contains(&CodeGitEvent::RefreshingChanged));
}

#[test]
fn watcher_in_worktree() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let place = TempDir::new("wtplace");
    let wt = place.file_path("drzewo ćma");
    repo.git(&["worktree", "add", "-q", "-b", "wt", &wt]);
    assert!(Path::new(&format!("{wt}/.git")).is_file());
    write_file(&format!("{wt}/sub/b.txt"), b"b\n");
    let git = env.code_git();
    git.set_folder(&wt);
    env.settle();
    assert!(git.loaded());
    assert_eq!(git.change_count(), 1);
    assert_eq!(git.branch(), "wt");
    assert_eq!(git.top_level(), wt);
    assert!(
        git.watched_paths()
            .iter()
            .any(|p| p.contains("/.git/worktrees/"))
    );

    env.git_in(&wt, &["add", "sub/b.txt"]);
    git.changed_on_disk();
    git.fire_debounce();
    env.settle();
    let changes = git.changes();
    let row = row_of(&changes, "sub/b.txt").expect("sub/b.txt row");
    assert!(row.staged);
    assert_eq!(row.status, "added");
}

#[test]
fn poll() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("sub/a.txt", b"a\n");
    repo.commit_all("a");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert!(git.loaded() && git.is_repo());
    let _ = git.take_events();

    git.set_poll_interval(100);
    assert_eq!(git.poll_interval(), 100);
    let events = git.take_events();
    assert!(events.contains(&CodeGitEvent::SetPollTimer(100)));
    assert!(events.contains(&CodeGitEvent::PollIntervalChanged));

    repo.write("sub/c.txt", b"c\n");
    git.fire_poll();
    env.settle();
    assert_eq!(git.change_count(), 1);

    git.set_poll_interval(0);
    assert!(git.take_events().contains(&CodeGitEvent::SetPollTimer(0)));
}

#[test]
fn diff() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("tekst.md", "Zażółć\ngęślą\n".as_bytes());
    repo.write(
        "stara.txt",
        "stara treść\nkilka linii\nżeby rozpoznać\n".as_bytes(),
    );
    repo.write("obraz.bin", b"bin\0ary");
    repo.commit_all("a");
    repo.write("tekst.md", "Zażółć\njaźń\n".as_bytes());
    repo.git(&["mv", "stara.txt", "nowa.txt"]);
    repo.write("obraz.bin", b"bin\0arx");

    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.change_count(), 3);
    let _ = git.take_events();

    git.request_diff("tekst.md", "");
    env.settle();
    let events = git.take_events();
    assert!(events.contains(&CodeGitEvent::DiffReady {
        path: "tekst.md".to_string(),
        old_text: "Zażółć\ngęślą\n".to_string(),
        new_text: "Zażółć\njaźń\n".to_string(),
        binary: false,
        too_large: false,
    }));

    git.request_diff("nowa.txt", "");
    env.settle();
    let events = git.take_events();
    assert!(events.contains(&CodeGitEvent::DiffReady {
        path: "nowa.txt".to_string(),
        old_text: "stara treść\nkilka linii\nżeby rozpoznać\n".to_string(),
        new_text: "stara treść\nkilka linii\nżeby rozpoznać\n".to_string(),
        binary: false,
        too_large: false,
    }));

    git.request_diff("obraz.bin", "");
    env.settle();
    let events = git.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        CodeGitEvent::DiffReady {
            path,
            binary: true,
            ..
        } if path == "obraz.bin"
    )));

    git.request_diff("../poza.txt", "");
    env.settle();
    let events = git.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        CodeGitEvent::DiffFailed { path, .. } if path == "../poza.txt"
    )));
}

#[test]
fn patch_for_the_ai() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("calc.py", b"def add(a, b):\n    return a - b\n");
    repo.write("inny.txt", b"bez zmian\n");
    repo.commit_all("a");
    repo.write("calc.py", b"def add(a, b):\n    return a + b\n");
    repo.write("inny.txt", b"zmieniony, nie zaznaczony\n");
    repo.write("żółw.md", "# Żółw\nnowy plik\n".as_bytes());

    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.change_count(), 3);
    let _ = git.take_events();

    git.request_patch(&strings(&["calc.py", "żółw.md"]));
    env.settle();
    let text = git
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            CodeGitEvent::PatchReady { text } => Some(text),
            _ => None,
        })
        .expect("patch ready");
    assert!(
        text.contains("-    return a - b") && text.contains("+    return a + b"),
        "{text}"
    );
    assert!(
        text.contains("New file żółw.md:\n# Żółw\nnowy plik\n"),
        "{text}"
    );
    assert!(!text.contains("inny.txt"));

    git.request_patch(&[]);
    env.settle();
    let empty = git
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            CodeGitEvent::PatchReady { text } => Some(text),
            _ => None,
        })
        .expect("empty patch ready");
    assert!(empty.is_empty());
}

#[test]
fn questions_for_the_ai() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("koszyk.py", b"RABAT = 0\n");
    repo.commit_all("Początek");
    repo.git(&["switch", "-q", "-c", "rabat"]);
    repo.write("koszyk.py", "RABAT = 0.05  # zniżka\n".as_bytes());
    repo.git(&["add", "-A"]);
    repo.git(&[
        "commit",
        "-q",
        "-m",
        "Dodaj rabat dla stałych klientów",
        "-m",
        "Rabat 5 % od trzeciego zamówienia.",
    ]);
    repo.git(&["switch", "-q", "main"]);
    repo.write("inne.txt", b"tylko na main\n");
    repo.commit_all("Tylko na main");
    repo.git(&["switch", "-q", "rabat"]);

    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.default_branch(), "main");
    assert_eq!(git.branch(), "rabat");
    let _ = git.take_events();

    let ask = |base: &str| -> (String, String, String) {
        git.request_pull_request_question(base);
        env.settle();
        git.take_events()
            .into_iter()
            .find_map(|e| match e {
                CodeGitEvent::PullRequestQuestionReady {
                    system,
                    prompt,
                    error,
                } => Some((system, prompt, error)),
                _ => None,
            })
            .expect("pr question ready")
    };

    let (system, prompt, error) = ask("");
    assert!(error.is_empty(), "{error}");
    assert!(system.contains("pull request"));
    assert!(
        prompt.contains("Base branch: main\nHead branch: rabat\n"),
        "{prompt}"
    );
    assert!(prompt.contains("Dodaj rabat dla stałych klientów"));
    assert!(prompt.contains("Rabat 5 % od trzeciego zamówienia."));
    assert!(prompt.contains("koszyk.py | "));
    assert!(prompt.contains("+RABAT = 0.05  # zniżka"));
    assert!(!prompt.contains("Tylko na main") && !prompt.contains("inne.txt"));
    assert!(!prompt.contains("Pull request template"));

    // With repository PR template.
    repo.write(".github/pull_request_template.md", b"## Co i dlaczego\n");
    let (_, prompt, error) = ask("main");
    assert!(error.is_empty(), "{error}");
    assert!(prompt.contains("Base branch: main\n"));
    assert!(prompt.contains("Pull request template:\n## Co i dlaczego"));
    assert!(!prompt.contains("conversation"));

    // With thread conversation.
    git.set_conversation("USER:\nStali klienci dostają rabat.\n");
    let (_, prompt, error) = ask("main");
    assert!(error.is_empty(), "{error}");
    assert!(prompt.contains("conversation:\nUSER:\nStali klienci dostają rabat."));

    // Unknown base and option-like base.
    let (_, prompt, error) = ask("nie-ma-takiej");
    assert!(prompt.is_empty());
    assert!(error.contains("nie-ma-takiej"), "{error}");
    let (_, prompt, error) = ask("--output=/tmp/wynik");
    assert!(prompt.is_empty());
    assert_eq!(
        error,
        "“--output=/tmp/wynik” cannot be the name of a branch."
    );

    // On default branch itself: nothing of its own.
    repo.git(&["switch", "-q", "main"]);
    git.refresh();
    env.settle();
    assert_eq!(git.branch(), "main");
    let _ = git.take_events();
    let (_, prompt, error) = ask("");
    assert!(prompt.is_empty());
    assert!(error.contains("main"), "{error}");

    // Reading the AI answer.
    let text = git.pull_request_text("```\nDodaj rabat.\n\n## Summary\n- 5 %\n```");
    assert_eq!(text.title, "Dodaj rabat");
    assert_eq!(text.body, "## Summary\n- 5 %");
    assert!(git.pull_request_text("").title.is_empty());

    // Commit message question.
    let commit = git.commit_question("diff --git a/koszyk.py b/koszyk.py\n");
    assert!(commit.system.contains("commit message"));
    assert!(commit.prompt.starts_with("Branch: main\n"));
    assert!(
        commit
            .prompt
            .ends_with("diff --git a/koszyk.py b/koszyk.py\n")
    );
}

#[test]
fn pull_request_question_against_the_remote() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let remote_dir = TempDir::new("remote");
    let remote = remote_dir.file_path("r.git");
    env.git_in(remote_dir.path(), &["init", "-q", "--bare", "r.git"]);
    let repo = Repo::new(&env);
    repo.write("koszyk.py", b"RABAT = 0\n");
    repo.commit_all("Początek");
    repo.git(&["remote", "add", "origin", &remote]);
    repo.git(&["push", "-q", "-u", "origin", "main", "main:wydanie"]);
    repo.git(&["remote", "set-head", "origin", "main"]);
    repo.git(&["switch", "-q", "-c", "rabat"]);
    repo.write("koszyk.py", b"RABAT = 0.05\n");
    repo.commit_all("Dodaj rabat");
    // Local main moved forward: remote origin/main is still what the PR goes into.
    repo.git(&["branch", "-f", "main", "HEAD"]);

    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.default_branch_ref(), "origin/main");
    assert_eq!(git.branch(), "rabat");
    let _ = git.take_events();

    for base in ["", "main", "origin/main"] {
        git.request_pull_request_question(base);
        env.settle();
        let prompt = git
            .take_events()
            .into_iter()
            .find_map(|e| match e {
                CodeGitEvent::PullRequestQuestionReady { prompt, .. } => Some(prompt),
                _ => None,
            })
            .expect("pr question ready");
        assert!(
            prompt.contains("Base branch: origin/main\n"),
            "base={base:?}: {prompt}"
        );
        assert!(prompt.contains("Dodaj rabat"));
    }
    git.request_pull_request_question("wydanie");
    env.settle();
    let remote_only = git
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            CodeGitEvent::PullRequestQuestionReady { prompt, .. } => Some(prompt),
            _ => None,
        })
        .expect("remote-only base");
    assert!(remote_only.contains("Base branch: origin/wydanie\n"));

    // Folder changes while git is answering: stale answers dropped.
    let other = Repo::new(&env);
    other.write("a.txt", b"a\n");
    other.commit_all("a");
    git.request_pull_request_question("");
    git.set_folder(other.root());
    git.request_pull_request_question("");
    git.set_folder(repo.root());
    env.settle();
    let stale: Vec<_> = git
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, CodeGitEvent::PullRequestQuestionReady { .. }))
        .collect();
    assert!(stale.is_empty());
}

#[test]
fn pull_request_question_refused() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.git(&["switch", "-q", "-c", "funkcja"]);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.write("a.txt", b"b\n");
    repo.commit_all("b");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.branch(), "funkcja");
    let _ = git.take_events();

    git.request_pull_request_question("");
    env.settle();
    let err = git
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            CodeGitEvent::PullRequestQuestionReady { error, .. } => Some(error),
            _ => None,
        })
        .expect("no base error");
    assert_eq!(err, "There is no base branch to compare with: choose one.");

    repo.git(&["switch", "-q", "--detach", "HEAD~1"]);
    git.refresh();
    env.settle();
    assert!(git.detached());
    let _ = git.take_events();
    git.request_pull_request_question("funkcja");
    env.settle();
    let err = git
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            CodeGitEvent::PullRequestQuestionReady { error, .. } => Some(error),
            _ => None,
        })
        .expect("detached error");
    assert_eq!(
        err,
        "A pull request's text is written for a branch with commits."
    );

    // git failing to list commits: its message comes through.
    repo.git(&["switch", "-q", "funkcja"]);
    env.set_interceptor(|cmd: &Command| {
        if cmd.args.iter().any(|a| a == "log") {
            Some(output_err(128, "fatal: zepsuty log\n"))
        } else {
            None
        }
    });
    git.refresh();
    env.settle();
    assert_eq!(git.branch(), "funkcja");
    let _ = git.take_events();
    git.request_pull_request_question("HEAD~1");
    env.settle();
    let err = git
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            CodeGitEvent::PullRequestQuestionReady { error, .. } => Some(error),
            _ => None,
        })
        .expect("log failure");
    assert!(err.contains("zepsuty log"), "{err}");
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
    repo.write("nowy ż.txt", b"n\n");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.change_count(), 2);
    let _ = git.take_events();

    git.commit(CodeGitCommit {
        message: "Poprawka: zażółć gęślą jaźń\n\nOpis.".to_string(),
        ..CodeGitCommit::default()
    });
    assert!(git.busy());
    env.settle();
    let events = git.take_events();
    let (ok, msg, _) = last_action(&events, "commit").expect("commit finished");
    assert!(ok, "{msg}");
    assert_eq!(git.change_count(), 0);
    assert!(!git.busy());
    assert_eq!(
        repo.text(&["log", "-1", "--format=%s"]),
        "Poprawka: zażółć gęślą jaźń"
    );
    assert!(git.last_error().is_empty());

    // Nothing to commit: failure recorded in last_error.
    git.commit(CodeGitCommit {
        message: "Znowu".to_string(),
        ..CodeGitCommit::default()
    });
    env.settle();
    let events = git.take_events();
    let (ok, msg, _) = last_action(&events, "commit").expect("second commit finished");
    assert!(!ok);
    assert_eq!(git.last_error(), msg);
}

#[test]
fn commit_and_push() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let remote_dir = TempDir::new("remote");
    let remote = remote_dir.file_path("r.git");
    env.git_in(remote_dir.path(), &["init", "-q", "--bare", "r.git"]);
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.git(&["remote", "add", "origin", &remote]);
    repo.write("b.txt", b"b\n");

    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.change_count(), 1);
    let _ = git.take_events();

    git.commit(CodeGitCommit {
        message: "Druga".to_string(),
        push: true,
        ..CodeGitCommit::default()
    });
    env.settle();
    let events = git.take_events();
    let (ok, msg, _) = last_action(&events, "commit").expect("commit+push");
    assert!(ok, "{msg}");
    assert_eq!(git.upstream(), "origin/main");
    assert_eq!(git.ahead(), 0);
    assert_eq!(
        String::from_utf8_lossy(&env.git_in(&remote, &["log", "-1", "--format=%s", "main"])).trim(),
        "Druga"
    );

    // One more commit made elsewhere: ahead 1, then push(), then pull().
    repo.write("c.txt", b"c\n");
    repo.commit_all("c");
    git.refresh();
    env.settle();
    assert_eq!(git.ahead(), 1);
    let _ = git.take_events();
    git.push();
    env.settle();
    assert!(last_action(&git.take_events(), "push").unwrap().0);
    assert_eq!(git.ahead(), 0);
    git.pull();
    env.settle();
    assert!(last_action(&git.take_events(), "pull").unwrap().0);

    // Another clone pushes: manual fetch then quiet periodic fetch.
    let other_dir = TempDir::new("other");
    env.git_in(other_dir.path(), &["clone", "-q", &remote, "inny"]);
    let other = other_dir.file_path("inny");
    write_file(&format!("{other}/d.txt"), b"d\n");
    env.git_in(&other, &["add", "-A"]);
    env.git_in(
        &other,
        &[
            "-c",
            "user.name=Ola",
            "-c",
            "user.email=ola@example.com",
            "commit",
            "-qm",
            "d",
        ],
    );
    env.git_in(&other, &["push", "-q", "origin", "main"]);
    let _ = git.take_events();
    git.fetch();
    env.settle();
    assert!(last_action(&git.take_events(), "fetch").unwrap().0);
    assert_eq!(git.behind(), 1);
    assert!(!path_exists(&repo.path("d.txt")));

    write_file(&format!("{other}/e.txt"), b"e\n");
    env.git_in(&other, &["add", "-A"]);
    env.git_in(
        &other,
        &[
            "-c",
            "user.name=Ola",
            "-c",
            "user.email=ola@example.com",
            "commit",
            "-qm",
            "e",
        ],
    );
    env.git_in(&other, &["push", "-q", "origin", "main"]);
    let _ = git.take_events();
    git.set_fetch_interval(200);
    let events = git.take_events();
    assert!(events.contains(&CodeGitEvent::SetFetchTimer(200)));
    assert!(events.contains(&CodeGitEvent::FetchIntervalChanged));
    git.fire_fetch_timer();
    env.settle();
    assert_eq!(git.behind(), 2);
    assert!(git.last_fetch_error().is_empty());
    git.set_fetch_interval(0);
    assert!(git.take_events().contains(&CodeGitEvent::SetFetchTimer(0)));
}

#[test]
fn commit_push_and_pull_request() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let remote_dir = TempDir::new("remote");
    let remote = remote_dir.file_path("r.git");
    env.git_in(remote_dir.path(), &["init", "-q", "--bare", "r.git"]);
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.git(&["remote", "add", "origin", &remote]);
    repo.git(&["switch", "-q", "-c", "funkcja"]);
    repo.write("b.txt", b"b\n");

    env.set_interceptor(|cmd: &Command| {
        if cmd.program != "gh" {
            return None;
        }
        if cmd.args.get(1).map(String::as_str) == Some("view") {
            return Some(output_err(
                1,
                "no pull requests found for branch \"funkcja\"\n",
            ));
        }
        Some(output_ok(b"https://github.com/ja/repo/pull/17\n"))
    });

    let git = env.code_git_with_gh("gh");
    assert!(git.gh_available());
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.change_count(), 1);
    let _ = git.take_events();
    env.clear_gh_log();

    git.commit(CodeGitCommit {
        message: "Tytuł z wiadomości\n\nTreść".to_string(),
        push: true,
        create_pr: true,
        pr_title: String::new(),
        pr_body: "Opis PR".to_string(),
        draft: true,
    });
    env.settle();
    let events = git.take_events();
    let (ok, msg, url) = last_action(&events, "commit").expect("commit+push+pr");
    assert!(ok, "{msg}");
    assert_eq!(url, "https://github.com/ja/repo/pull/17");
    let creates = gh_runs(&env, "pr", "create");
    assert_eq!(creates.len(), 1);
    assert_eq!(arg_after(&creates[0], "--title"), "Tytuł z wiadomości");
    assert_eq!(arg_after(&creates[0], "--body"), "Opis PR");
    assert!(creates[0].contains(&"--draft".to_string()));
    assert_eq!(arg_after(&creates[0], "--head"), "funkcja");
    assert_eq!(
        String::from_utf8_lossy(&env.git_in(&remote, &["log", "-1", "--format=%s", "funkcja"]))
            .trim(),
        "Tytuł z wiadomości"
    );

    // With AI writing pull requests and empty body: waits for pull_request_written.
    git.set_writes_pull_requests(true);
    repo.write("c.txt", b"c\n");
    git.refresh();
    env.settle();
    assert!(paths_of(&git.changes()).contains(&"c.txt".to_string()));
    let _ = git.take_events();
    env.clear_gh_log();

    git.commit_files(CodeGitCommitFiles {
        message: "Trzeci\n\nTreść".to_string(),
        paths: strings(&["c.txt"]),
        push: true,
        create_pr: true,
        pr_base: "main".to_string(),
        ..CodeGitCommitFiles::default()
    });
    env.settle();
    let events = git.take_events();
    assert!(last_action(&events, "commit").is_none());
    let to_write: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            CodeGitEvent::PullRequestToWrite { prompt, .. } => Some(prompt),
            _ => None,
        })
        .collect();
    assert_eq!(
        to_write.len(),
        1,
        "error={}",
        git.last_pull_request_question_error()
    );
    assert!(to_write[0].contains("Trzeci"), "{}", to_write[0]);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, CodeGitEvent::StartPrWaitTimer(_)))
    );

    git.pull_request_written(true, "Tytuł od AI\n\n## Summary\n- dodano c");
    env.settle();
    let events = git.take_events();
    assert!(events.contains(&CodeGitEvent::StopPrWaitTimer));
    let (ok, msg, _) = last_action(&events, "commit").expect("ai commit finished");
    assert!(ok, "{msg}");
    let creates = gh_runs(&env, "pr", "create");
    assert_eq!(creates.len(), 1);
    assert_eq!(arg_after(&creates[0], "--title"), "Tytuł od AI");
    assert!(arg_after(&creates[0], "--body").starts_with("## Summary"));

    // Failed AI answer falls back to commit subject and empty body.
    repo.write("d.txt", b"d\n");
    git.refresh();
    env.settle();
    assert!(paths_of(&git.changes()).contains(&"d.txt".to_string()));
    let _ = git.take_events();
    env.clear_gh_log();

    git.commit_files(CodeGitCommitFiles {
        message: "Czwarty".to_string(),
        paths: strings(&["d.txt"]),
        push: true,
        create_pr: true,
        pr_base: "main".to_string(),
        ..CodeGitCommitFiles::default()
    });
    env.settle();
    assert!(
        git.take_events()
            .iter()
            .any(|e| matches!(e, CodeGitEvent::PullRequestToWrite { .. }))
    );
    git.pull_request_written(false, "model niedostępny");
    env.settle();
    assert!(last_action(&git.take_events(), "commit").unwrap().0);
    let creates = gh_runs(&env, "pr", "create");
    assert_eq!(arg_after(&creates[0], "--title"), "Czwarty");
    assert_eq!(arg_after(&creates[0], "--body"), "");

    // Timeout also falls back cleanly.
    repo.write("e.txt", b"e\n");
    git.refresh();
    env.settle();
    let _ = git.take_events();
    env.clear_gh_log();
    git.commit_files(CodeGitCommitFiles {
        message: "Piąty".to_string(),
        paths: strings(&["e.txt"]),
        push: true,
        create_pr: true,
        pr_base: "main".to_string(),
        ..CodeGitCommitFiles::default()
    });
    env.settle();
    let _ = git.take_events();
    git.fire_pr_wait_timeout();
    env.settle();
    assert!(last_action(&git.take_events(), "commit").unwrap().0);
    let creates = gh_runs(&env, "pr", "create");
    assert_eq!(arg_after(&creates[0], "--title"), "Piąty");

    // Late answer nobody waits for does nothing.
    git.pull_request_written(true, "Spóźniony");
    git.set_writes_pull_requests(false);

    // Create PR alone: nothing to push now, straight to gh.
    let _ = git.take_events();
    env.clear_gh_log();
    git.create_pull_request("Drugi", "", false);
    env.settle();
    assert!(last_action(&git.take_events(), "pullRequest").unwrap().0);
    let creates = gh_runs(&env, "pr", "create");
    assert_eq!(arg_after(&creates[0], "--title"), "Drugi");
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
    repo.git(&["branch", "starsza"]);
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert!(git.loaded() && git.is_repo());
    let _ = git.take_events();

    git.branches();
    env.settle();
    let events = git.take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, CodeGitEvent::BranchesReady { .. }))
    );
    let list = git.branch_list();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "main");
    assert!(list[0].current);

    assert!(is_valid_branch_name("funkcja/żółw"));
    assert!(!is_valid_branch_name("zła nazwa"));
    git.create_branch("funkcja/żółw");
    env.settle();
    assert_eq!(git.branch(), "funkcja/żółw");
    assert!(last_action(&git.take_events(), "createBranch").unwrap().0);

    git.checkout("starsza");
    env.settle();
    assert_eq!(git.branch(), "starsza");
    let _ = git.take_events();

    git.checkout("nie-ma-takiej");
    env.settle();
    assert!(!last_action(&git.take_events(), "checkout").unwrap().0);
    assert_eq!(git.branch(), "starsza");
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
    let wt = place.file_path("wątek 1");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    let _ = git.take_events();

    git.add_worktree(&wt, "watek/1", "");
    env.settle();
    let events = git.take_events();
    let (ok, msg, url) = last_action(&events, "addWorktree").expect("addWorktree");
    assert!(ok, "{msg}");
    assert_eq!(url, wt);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, CodeGitEvent::WorktreesReady { .. }))
    );
    let list = git.worktree_list();
    assert_eq!(list.len(), 2);
    assert!(list[0].current);
    assert_eq!(list[1].branch, "watek/1");
    assert!(!list[1].current);

    git.remove_worktree(&wt, false);
    env.settle();
    assert!(last_action(&git.take_events(), "removeWorktree").unwrap().0);
    assert!(!path_exists(&wt));
    assert_eq!(git.worktree_list().len(), 1);
}

#[test]
fn turn_checkpoint() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.write("usuwany.txt", b"u\n");
    repo.commit_all("a");
    repo.write("przed.txt", "był przed turą\n".as_bytes());
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    let _ = git.take_events();

    let id = git.checkpoint();
    assert!(!id.is_empty());
    assert!(git.busy());
    env.settle();
    let events = git.take_events();
    let made: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            CodeGitEvent::CheckpointMade { id, ok, message } => Some((id, *ok, message)),
            _ => None,
        })
        .collect();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].0, &id);
    assert!(made[0].1, "{}", made[0].2);
    assert!(!git.busy());

    git.set_turn_checkpoint(&id);
    assert_eq!(git.turn_checkpoint(), id);
    env.settle();
    assert!(git.turn_loaded());
    assert!(git.turn_changes().is_empty());

    // The turn.
    repo.write("a.txt", b"a\nagent\n");
    repo.remove("usuwany.txt");
    repo.write("nowy/zagnieżdżony/plik ś.txt", b"n\n");
    git.refresh();
    env.settle();
    let turn = git.turn_changes();
    assert_eq!(turn.len(), 3);
    assert_eq!(row_of(&turn, "a.txt").unwrap().additions, 1);
    assert_eq!(row_of(&turn, "usuwany.txt").unwrap().status, "deleted");
    assert_eq!(
        row_of(&turn, "nowy/zagnieżdżony/plik ś.txt")
            .unwrap()
            .status,
        "added"
    );
    assert_eq!(git.change_count(), 4);

    // Refresh updates turn_changes without emitting ChangesSinceReady; explicit changes_since does.
    let _ = git.take_events();
    git.refresh();
    env.settle();
    let events = git.take_events();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, CodeGitEvent::ChangesSinceReady { .. }))
    );

    git.changes_since(&id);
    env.settle();
    let since: Vec<_> = git
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            CodeGitEvent::ChangesSinceReady { checkpoint, rows } => Some((checkpoint, rows)),
            _ => None,
        })
        .collect();
    assert_eq!(since.len(), 1);
    assert_eq!(since[0].0, id);
    assert_eq!(since[0].1.len(), 3);

    // Diff against the checkpoint.
    git.request_diff("a.txt", &id);
    env.settle();
    assert!(git.take_events().contains(&CodeGitEvent::DiffReady {
        path: "a.txt".to_string(),
        old_text: "a\n".to_string(),
        new_text: "a\nagent\n".to_string(),
        binary: false,
        too_large: false,
    }));

    git.restore(&id);
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "restore").expect("restore");
    assert!(ok, "{msg}");
    assert_eq!(repo.read("a.txt"), b"a\n");
    assert_eq!(repo.read("usuwany.txt"), b"u\n");
    assert!(!repo.exists("nowy"));
    assert_eq!(repo.read("przed.txt"), "był przed turą\n".as_bytes());
    assert!(git.turn_changes().is_empty());
    assert!(!git.refreshing());
    assert_eq!(git.change_count(), 1);
    assert!(git.turn_error().is_empty());

    git.drop_checkpoints(std::slice::from_ref(&id));
    env.settle();
    assert!(
        last_action(&git.take_events(), "dropCheckpoints")
            .unwrap()
            .0
    );
    assert!(repo.text(&["for-each-ref", "refs/brulion/"]).is_empty());

    // Dropped checkpoint reports turn_error (via finish_action's refresh and explicit refresh)
    // instead of empty success.
    assert!(!git.turn_error().is_empty());
    git.refresh();
    env.settle();
    assert!(!git.turn_error().is_empty());
    assert!(git.turn_loaded());
    assert!(git.turn_changes().is_empty());
}

#[test]
fn actions_in_order() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    let _ = git.take_events();

    let id = git.checkpoint();
    assert_eq!(git.busy_action(), "checkpoint");
    git.restore(&id);
    git.create_branch("po");
    assert!(git.busy());
    env.settle();
    let events = git.take_events();
    let order: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            CodeGitEvent::CheckpointMade { ok, .. } => Some(if *ok {
                "checkpoint".to_string()
            } else {
                "checkpoint failed".to_string()
            }),
            CodeGitEvent::ActionFinished { action, ok, .. } => Some(if *ok {
                action.clone()
            } else {
                format!("{action} failed")
            }),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["checkpoint", "restore", "createBranch"]);
    assert!(!git.busy());
    assert!(git.busy_action().is_empty());
    let busy_count = events
        .iter()
        .filter(|e| matches!(e, CodeGitEvent::BusyChanged))
        .count();
    assert!(busy_count >= 2);
}

#[test]
fn folder_change_drops_the_queue() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let a = Repo::new(&env);
    a.write("a.txt", b"a\n");
    a.commit_all("a");
    let b = Repo::new(&env);
    b.write("b.txt", b"b\n");
    b.commit_all("b");
    let git = env.code_git();
    git.set_folder(a.root());
    env.settle();
    let _ = git.take_events();

    git.create_branch("pierwsza"); // running (queued in FakeSpawner)
    let waiting = git.checkpoint(); // waits in queue
    git.pull(); // waits in queue
    git.set_folder(b.root());
    let immediate = git.take_events();
    let made: Vec<_> = immediate
        .iter()
        .filter_map(|e| match e {
            CodeGitEvent::CheckpointMade { id, ok, .. } => Some((id.clone(), *ok)),
            _ => None,
        })
        .collect();
    assert_eq!(made, vec![(waiting, false)]);
    assert!(!last_action(&immediate, "pull").unwrap().0);

    // Running action finishes cleanly; folder b stays clean.
    env.settle();
    let later = git.take_events();
    assert!(last_action(&later, "createBranch").is_some());
    assert!(!git.busy() && git.loaded());
    assert_eq!(git.top_level(), b.root());
    assert_eq!(git.branch(), "main");
    assert!(b.text(&["for-each-ref", "refs/brulion/"]).is_empty());
}

#[test]
fn tools() {
    let env = TestEnv::new();
    let git = env.code_git_with_gh("gh");
    assert!(git.git_available());
    assert!(git.gh_available());
    git.set_gh_program("");
    assert!(!git.gh_available());
    git.set_git_program("");
    assert!(!git.git_available());
    let tools_count = git
        .take_events()
        .iter()
        .filter(|e| matches!(e, CodeGitEvent::ToolsChanged))
        .count();
    assert_eq!(tools_count, 2);
    assert_eq!(subject_of("\n  Tytuł  \nreszta"), "Tytuł");
    assert_eq!(MAX_ROWS, 2000);
}

#[test]
fn compare_sources() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("baza");
    let base = repo.text(&["rev-parse", "HEAD"]);
    repo.git(&["switch", "-q", "-c", "funkcja"]);
    repo.write("b.txt", b"b\n");
    repo.commit_all("b");
    let second = repo.text(&["rev-parse", "HEAD"]);
    repo.git(&["switch", "-q", "main"]);
    repo.write("m.txt", b"m\n");
    repo.commit_all("m na main");
    repo.git(&["switch", "-q", "funkcja"]);
    repo.write("c ż.txt", b"c\n");

    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert!(git.loaded() && git.is_repo());
    assert_eq!(git.default_branch(), "main");
    assert_eq!(git.default_branch_ref(), "main");
    assert!(!git.on_default_branch());

    // Branch against main: merge-base -> work tree.
    git.compare(true, "main", "", true);
    env.settle();
    assert!(git.compare_loaded());
    assert!(git.compare_error().is_empty());
    assert_eq!(git.comparison_base(), base);
    let mut paths = paths_of(&git.compare_changes());
    paths.sort();
    assert_eq!(paths, ["b.txt", "c ż.txt"]);

    // One commit's own changes; root commit against empty tree.
    git.compare(true, &base, &second, false);
    assert!(!git.compare_loaded());
    env.settle();
    assert!(git.compare_loaded());
    assert_eq!(paths_of(&git.compare_changes()), ["b.txt"]);

    git.compare(true, "", &base, false);
    env.settle();
    assert!(git.compare_loaded());
    assert_eq!(paths_of(&git.compare_changes()), ["a.txt"]);
    assert_eq!(git.compare_changes()[0].status, "added");

    // Diff between two revisions and against work tree.
    let _ = git.take_events();
    git.request_diff_between("b.txt", "", &base, &second);
    env.settle();
    assert!(git.take_events().contains(&CodeGitEvent::DiffReady {
        path: "b.txt".to_string(),
        old_text: String::new(),
        new_text: "b\n".to_string(),
        binary: false,
        too_large: false,
    }));
    git.request_diff_between("c ż.txt", "", &second, "");
    env.settle();
    assert!(git.take_events().contains(&CodeGitEvent::DiffReady {
        path: "c ż.txt".to_string(),
        old_text: String::new(),
        new_text: "c\n".to_string(),
        binary: false,
        too_large: false,
    }));

    // Work tree changes follow on refresh.
    repo.write("d.txt", b"d\n");
    git.compare(true, "main", "", true);
    git.refresh();
    env.settle();
    assert!(paths_of(&git.compare_changes()).contains(&"d.txt".to_string()));

    // Missing base reports compare_error; turning compare off clears state.
    git.compare(true, "nie-ma", "", true);
    env.settle();
    assert!(git.compare_loaded());
    assert!(!git.compare_error().is_empty());

    git.compare(false, "", "", false);
    assert!(!git.compare_active());
    assert!(git.compare_changes().is_empty());
}

#[test]
fn commit_list() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("Pierwszy");
    repo.write("a.txt", b"b\n");
    repo.commit_all("Drugi: żółw");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    git.commits();
    env.settle();
    let list = git.commit_list();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].subject, "Drugi: żółw");
    assert_eq!(list[0].author, "Testowy Użytkownik");
    assert_eq!(list[0].short_oid.len(), 7);
    assert_eq!(list[0].parent_oid, list[1].oid);
    assert!(list[1].parent_oid.is_empty());
    assert!(!list[0].when.is_empty());
}

#[test]
fn files_staged_and_thrown_away() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.write("a.txt", b"zmiana\n");
    repo.write("nowy.txt", b"n\n");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.change_count(), 2);
    assert!(git.staged_paths().is_empty());
    let _ = git.take_events();

    git.stage(&strings(&["a.txt"]));
    env.settle();
    assert!(last_action(&git.take_events(), "stage").unwrap().0);
    assert_eq!(git.staged_paths(), ["a.txt"]);
    assert!(row_of(&git.changes(), "a.txt").unwrap().staged);

    git.unstage(&strings(&["a.txt"]));
    env.settle();
    assert!(git.staged_paths().is_empty());

    git.discard("a.txt", "");
    git.discard("nowy.txt", "");
    env.settle();
    assert_eq!(git.change_count(), 0);
    assert_eq!(repo.read("a.txt"), b"a\n");
    assert!(!repo.exists("nowy.txt"));

    repo.write("x/y.txt", b"y\n");
    git.refresh();
    env.settle();
    assert_eq!(git.change_count(), 1);
    let tree = tree_rows(&git.changes(), &[]);
    assert_eq!(tree.len(), 2);
    assert_eq!(tree[0].kind, TreeKind::Folder);
}

#[test]
fn hunks_from_the_panel() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    let mut lines = String::new();
    for i in 1..=20 {
        lines.push_str(&format!("{i}\n"));
    }
    repo.write("plik.txt", lines.as_bytes());
    repo.commit_all("a");
    let changed = lines
        .replace("\n2\n", "\nDWA\n")
        .replace("\n18\n", "\nOSIEMNAŚCIE\n");
    repo.write("plik.txt", changed.as_bytes());
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.change_count(), 1);
    let _ = git.take_events();

    let rows = diff_rows(&lines, &changed, &DiffOptions::default());
    let hunks: Vec<_> = rows.iter().filter(|r| r.kind == RowKind::Hunk).collect();
    assert_eq!(hunks.len(), 2);
    let second = hunks[1];
    assert_eq!(second.new_first, 18);

    git.stage_hunk("plik.txt", second.new_first, second.new_last);
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "stageHunk").expect("stageHunk");
    assert!(ok, "{msg}");
    let staged = String::from_utf8_lossy(&repo.git(&["show", ":plik.txt"])).into_owned();
    assert!(staged.contains("OSIEMNAŚCIE"));
    assert!(!staged.contains("DWA"));

    git.unstage_hunk("plik.txt", second.old_first, second.old_last);
    env.settle();
    assert!(last_action(&git.take_events(), "unstageHunk").unwrap().0);
    let staged = String::from_utf8_lossy(&repo.git(&["show", ":plik.txt"])).into_owned();
    assert!(!staged.contains("OSIEMNAŚCIE"));

    let first = hunks[0];
    git.discard_hunk("plik.txt", first.new_first, first.new_last);
    env.settle();
    assert!(last_action(&git.take_events(), "discardHunk").unwrap().0);
    let disk = String::from_utf8_lossy(&repo.read("plik.txt")).into_owned();
    assert!(!disk.contains("DWA"));
    assert!(disk.contains("OSIEMNAŚCIE"));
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
    repo.commit_all("start");
    repo.write("a.txt", b"A\n");
    repo.write("b.txt", b"B\n");
    repo.write("nowy.txt", b"n\n");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.change_count(), 3);
    let _ = git.take_events();

    // Two of three, one untracked.
    git.commit_files(CodeGitCommitFiles {
        message: "Wybrane".to_string(),
        paths: strings(&["a.txt", "nowy.txt"]),
        ..CodeGitCommitFiles::default()
    });
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "commit").expect("commit");
    assert!(ok, "{msg}");
    assert_eq!(
        repo.text(&["show", "--name-only", "--format=", "HEAD"]),
        "a.txt\nnowy.txt"
    );
    assert_eq!(git.change_paths(), ["b.txt"]);

    // Staged only, on a new branch.
    repo.write("b.txt", b"B staged\n");
    repo.git(&["add", "b.txt"]);
    repo.write("b.txt", b"B staged + more\n");
    repo.write("inny.txt", b"i\n");
    git.refresh();
    env.settle();
    assert_eq!(git.staged_paths(), ["b.txt"]);
    let _ = git.take_events();
    let branch = branch_name_for("Napraw synchronizację: żółw!\n\nszczegóły");
    assert_eq!(branch, "napraw-synchronizację-żółw");
    git.commit_files(CodeGitCommitFiles {
        message: "Tylko staged".to_string(),
        paths: git.staged_paths(),
        new_branch: branch.clone(),
        ..CodeGitCommitFiles::default()
    });
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "commit").expect("staged commit");
    assert!(ok, "{msg}");
    assert_eq!(repo.text(&["show", "HEAD:b.txt"]), "B staged");
    assert_eq!(repo.read("b.txt"), b"B staged + more\n");
    assert_eq!(git.branch(), branch);

    // Conflict markers refuse the commit.
    repo.write("inny.txt", b"<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> b\n");
    git.refresh();
    env.settle();
    let _ = git.take_events();
    git.commit_files(CodeGitCommitFiles {
        message: "Z konfliktem".to_string(),
        paths: strings(&["inny.txt"]),
        ..CodeGitCommitFiles::default()
    });
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "commit").expect("conflict commit");
    assert!(!ok);
    assert!(msg.contains("inny.txt"), "{msg}");

    // Empty paths refused.
    git.commit_files(CodeGitCommitFiles {
        message: "Nic".to_string(),
        ..CodeGitCommitFiles::default()
    });
    env.settle();
    assert!(!last_action(&git.take_events(), "commit").unwrap().0);
}

#[test]
fn pull_request_badge_and_fork() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let remote_dir = TempDir::new("remote");
    let remote = remote_dir.file_path("r.git");
    env.git_in(remote_dir.path(), &["init", "-q", "--bare", "r.git"]);
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    repo.git(&["remote", "add", "origin", &remote]);
    repo.git(&["remote", "set-url", "origin", "git@github.com:ja/repo.git"]);
    repo.git(&["config", "remote.origin.pushurl", &remote]);
    repo.git(&[
        "remote",
        "add",
        "upstream",
        "https://github.com/org/repo.git",
    ]);
    repo.git(&["switch", "-q", "-c", "funkcja"]);
    repo.write("b.txt", b"b\n");
    repo.commit_all("b");

    env.set_interceptor(|cmd: &Command| {
        if cmd.program != "gh" {
            return None;
        }
        if cmd.args.get(1).map(String::as_str) == Some("view") {
            return Some(output_ok(
                br#"{"number":12,"url":"https://github.com/org/repo/pull/12","state":"OPEN","isDraft":false,"title":"Funkcja","baseRefName":"main"}"#,
            ));
        }
        Some(output_ok(b"https://github.com/org/repo/pull/12\n"))
    });

    let git = env.code_git_with_gh("gh");
    git.set_folder(repo.root());
    env.settle();
    let pr = git.pull_request();
    assert_eq!(pr.number, 12);
    assert_eq!(pr.state, "open");
    assert_eq!(pr.url, "https://github.com/org/repo/pull/12");

    let views = gh_runs(&env, "pr", "view");
    assert!(!views.is_empty());
    let last_view = views.last().unwrap();
    assert!(
        last_view.contains(&"ja:funkcja".to_string()),
        "{last_view:?}"
    );
    assert_eq!(arg_after(last_view, "--repo"), "org/repo");
    assert!(git.has_remote());
    assert_eq!(git.primary_action(), "push");
    assert!(!git.unavailable_reason("createPr").is_empty());

    let _ = git.take_events();
    env.clear_gh_log();
    git.create_pull_request_to("Tytuł", "Opis", false, "rozwój");
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "pullRequest").expect("pr");
    assert!(ok, "{msg}");
    let creates = gh_runs(&env, "pr", "create");
    assert_eq!(creates.len(), 1);
    assert_eq!(arg_after(&creates[0], "--base"), "rozwój");
    assert_eq!(arg_after(&creates[0], "--head"), "ja:funkcja");
    assert_eq!(arg_after(&creates[0], "--repo"), "org/repo");
    assert_eq!(
        String::from_utf8_lossy(&env.git_in(&remote, &["log", "-1", "--format=%s", "funkcja"]))
            .trim(),
        "b"
    );
    assert_eq!(git.primary_action(), "openPr");

    // Offline gh failure keeps the known pull request.
    env.set_interceptor(|cmd: &Command| {
        if cmd.program == "gh" {
            Some(output_err(1, "error connecting to api.github.com\n"))
        } else {
            None
        }
    });
    git.refresh_pull_request();
    env.settle();
    assert_eq!(git.pull_request().number, 12);
}

#[test]
fn quick_action() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let remote_dir = TempDir::new("remote");
    let remote = remote_dir.file_path("r.git");
    env.git_in(remote_dir.path(), &["init", "-q", "--bare", "r.git"]);
    let repo = Repo::new(&env);
    repo.write("a.txt", b"a\n");
    repo.commit_all("a");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert!(git.loaded());
    assert_eq!(git.primary_action(), "");
    assert!(!git.unavailable_reason("publish").is_empty());
    assert!(!git.unavailable_reason("push").is_empty());
    assert!(!git.unavailable_reason("commit").is_empty());

    repo.write("a.txt", b"b\n");
    git.refresh();
    env.settle();
    assert_eq!(git.primary_action(), "commit");
    assert!(git.unavailable_reason("commit").is_empty());

    repo.commit_all("b");
    let config_path = repo.path(".git/config");
    let before_mtime = std::fs::metadata(&config_path)
        .ok()
        .and_then(|m| m.modified().ok());
    repo.git(&["remote", "add", "origin", &remote]);
    // Ensure .git/config mtime advances even on coarse-granularity filesystems.
    if let Some(prev) = before_mtime
        && let Ok(f) = std::fs::OpenOptions::new().write(true).open(&config_path)
    {
        let _ = f.set_modified(prev + std::time::Duration::from_secs(2));
    }
    git.refresh();
    env.settle();
    assert_eq!(git.primary_action(), "push");
    assert!(git.on_default_branch());

    let _ = git.take_events();
    git.push();
    env.settle();
    assert!(last_action(&git.take_events(), "push").unwrap().0);
    assert_eq!(git.primary_action(), "");
    assert!(!git.unavailable_reason("push").is_empty());
    assert!(git.unavailable_reason("pull").is_empty());
    assert!(!git.unavailable_reason("createPr").is_empty());

    // Another clone pushes: pull becomes primary action.
    let other_dir = TempDir::new("other");
    env.git_in(other_dir.path(), &["clone", "-q", &remote, "inny"]);
    let other = other_dir.file_path("inny");
    env.git_in(&other, &["config", "user.name", "Ktoś"]);
    env.git_in(&other, &["config", "user.email", "k@example.com"]);
    write_file(&format!("{other}/c.txt"), b"c\n");
    env.git_in(&other, &["add", "-A"]);
    env.git_in(&other, &["commit", "-q", "-m", "c"]);
    env.git_in(&other, &["push", "-q"]);
    repo.git(&["fetch", "-q"]);
    git.refresh();
    env.settle();
    assert_eq!(git.primary_action(), "pull");
    assert!(git.unavailable_reason("push").contains("pull"));
}

#[test]
fn init_and_publish() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let plain = Repo::plain(&env);
    plain.write("notatka.md", b"# Notatka\n");
    let git = env.code_git();
    git.set_folder(plain.root());
    env.settle();
    assert!(git.loaded());
    assert!(!git.is_repo());
    assert_eq!(git.primary_action(), "init");
    assert!(git.unavailable_reason("init").is_empty());
    let _ = git.take_events();

    git.init_repository();
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "init").expect("init");
    assert!(ok, "{msg}");
    assert!(git.is_repo());
    assert_eq!(git.change_count(), 1);
    assert!(!git.unavailable_reason("init").is_empty());

    plain.git(&["config", "user.name", "T"]);
    plain.git(&["config", "user.email", "t@example.com"]);
    plain.commit_all("pierwszy");
    env.set_interceptor(|cmd: &Command| {
        if cmd.program != "gh" {
            return None;
        }
        if cmd.args.get(1).map(String::as_str) == Some("view") {
            return Some(output_err(1, "no pull requests found\n"));
        }
        Some(output_ok(b"https://github.com/ja/notatki\n"))
    });
    git.set_gh_program("gh");
    git.refresh();
    env.settle();
    assert_eq!(git.primary_action(), "publish");
    assert!(is_valid_repository_name("notatki"));
    assert!(!is_valid_repository_name("moje notatki"));

    let _ = git.take_events();
    env.clear_gh_log();
    git.publish("notatki", false);
    env.settle();
    let (ok, msg, url) = last_action(&git.take_events(), "publish").expect("publish");
    assert!(ok, "{msg}");
    assert_eq!(url, "https://github.com/ja/notatki");
    let runs = gh_runs(&env, "repo", "create");
    assert_eq!(runs.len(), 1);
    assert!(runs[0].contains(&"--private".to_string()));
    assert_eq!(arg_after(&runs[0], "--source"), plain.root());
}

#[test]
fn merge_in_progress() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("wspólny.txt", b"jeden\ndwa\n");
    repo.commit_all("baza");
    repo.git(&["switch", "-q", "-c", "inna"]);
    repo.write("wspólny.txt", b"jeden\nDWA z innej\n");
    repo.commit_all("inna");
    repo.git(&["switch", "-q", "main"]);
    repo.write("wspólny.txt", b"jeden\nDWA z main\n");
    repo.commit_all("main");
    let (code, _, _) = repo.git_status(&["merge", "-q", "inna"]);
    assert_ne!(code, 0);

    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.operation(), "merge");
    assert_eq!(git.conflict_count(), 1);
    assert_eq!(
        row_of(&git.changes(), "wspólny.txt").unwrap().status,
        "conflicted"
    );
    assert_eq!(git.primary_action(), "");
    let _ = git.take_events();

    git.resolve("wspólny.txt", "theirs");
    env.settle();
    assert!(last_action(&git.take_events(), "resolve").unwrap().0);
    assert_eq!(git.conflict_count(), 0);

    git.continue_operation();
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "continue").expect("continue");
    assert!(ok, "{msg}");
    assert_eq!(git.operation(), "");
    assert_eq!(repo.read("wspólny.txt"), b"jeden\nDWA z innej\n");

    // Second merge aborted.
    repo.git(&["switch", "-q", "-c", "trzecia", "HEAD~1"]);
    repo.write("wspólny.txt", b"jeden\nTRZY\n");
    repo.commit_all("trzecia");
    let (code, _, _) = repo.git_status(&["merge", "-q", "main"]);
    assert_ne!(code, 0);
    git.refresh();
    env.settle();
    assert_eq!(git.operation(), "merge");
    let _ = git.take_events();
    git.abort_operation();
    env.settle();
    assert!(last_action(&git.take_events(), "abort").unwrap().0);
    assert_eq!(git.operation(), "");
    assert_eq!(repo.read("wspólny.txt"), b"jeden\nTRZY\n");

    // Rebase stopped on the same conflict, skipped.
    let (code, _, _) = repo.git_status(&["rebase", "main"]);
    assert_ne!(code, 0);
    git.refresh();
    env.settle();
    assert_eq!(git.operation(), "rebase");
    let _ = git.take_events();
    git.skip_operation();
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "skip").expect("skip");
    assert!(ok, "{msg}");
    assert_eq!(git.operation(), "");
    assert_eq!(repo.read("wspólny.txt"), b"jeden\nDWA z innej\n");
}

#[test]
fn lines_of_the_diff() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("w.txt", b"a\nb\nc\nd\n");
    repo.commit_all("a");
    repo.write("w.txt", "a\nB żółw\nC\nd\n".as_bytes());
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.change_count(), 1);
    let _ = git.take_events();

    let rows = diff_rows(
        "a\nb\nc\nd\n",
        "a\nB żółw\nC\nd\n",
        &DiffOptions {
            split: true,
            ignore_whitespace: false,
            context: -1,
        },
    );
    let mut b_row: Option<i32> = None;
    let mut big_b_row: Option<i32> = None;
    for (i, r) in rows.iter().enumerate() {
        let idx = i as i32;
        if r.old_no == 2 && r.new_no == 0 {
            b_row = Some(idx);
        }
        if r.new_no == 2 && r.old_no == 0 {
            big_b_row = Some(idx);
        }
        if r.old_no == 2 && r.new_no == 2 {
            b_row = Some(idx);
            big_b_row = Some(idx);
        }
    }
    let b_row = b_row.expect("b row");
    let big_b_row = big_b_row.expect("B row");
    git.stage_lines("w.txt", &rows, b_row.min(big_b_row), b_row.max(big_b_row));
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "stageLines").expect("stageLines");
    assert!(ok, "{msg}");
    assert_eq!(repo.text(&["show", ":w.txt"]), "a\nB żółw\nc\nd");

    let mut c_first: Option<i32> = None;
    let mut c_last: Option<i32> = None;
    for (i, r) in rows.iter().enumerate() {
        if r.old_no == 3 || r.new_no == 3 {
            let idx = i as i32;
            c_first.get_or_insert(idx);
            c_last = Some(idx);
        }
    }
    git.discard_lines("w.txt", &rows, c_first.unwrap(), c_last.unwrap());
    env.settle();
    assert!(last_action(&git.take_events(), "discardLines").unwrap().0);
    assert_eq!(repo.read("w.txt"), "a\nB żółw\nc\nd\n".as_bytes());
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
    repo.write("a.txt", b"zmiana\n");
    repo.write("nowy.txt", b"n\n");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    assert_eq!(git.change_count(), 2);
    let _ = git.take_events();

    git.stash_push("Na później — ąę");
    env.settle();
    assert!(last_action(&git.take_events(), "stash").unwrap().0);
    assert_eq!(git.stash_list().len(), 1);
    assert_eq!(git.change_count(), 0);
    let stash = git.stash_list()[0].clone();
    assert_eq!(stash.message, "On main: Na później — ąę");
    assert_eq!(stash.branch, "main");

    git.stash_apply(&stash.oid);
    env.settle();
    assert_eq!(git.change_count(), 2);
    assert_eq!(git.stash_list().len(), 1);

    git.discard("a.txt", "");
    git.discard("nowy.txt", "");
    env.settle();
    assert_eq!(git.change_count(), 0);

    git.stash_pop(&stash.oid);
    env.settle();
    assert_eq!(git.change_count(), 2);
    assert!(git.stash_list().is_empty());

    git.stash_push("");
    env.settle();
    assert_eq!(git.stash_list().len(), 1);
    let oid = git.stash_list()[0].oid.clone();
    git.stash_drop(&oid);
    env.settle();
    assert!(git.stash_list().is_empty());
    assert_eq!(git.change_count(), 0);
}

#[test]
fn revert_an_older_turn() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    repo.write("a.txt", b"1\n2\n3\n4\n5\n6\n7\n8\n9\n");
    repo.commit_all("a");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    let one = git.checkpoint();
    env.settle();
    repo.write("a.txt", b"1\nDWA\n3\n4\n5\n6\n7\n8\n9\n");
    let two = git.checkpoint();
    env.settle();
    repo.write("a.txt", "1\nDWA\n3\n4\n5\n6\n7\n8\nDZIEWIĘĆ\n".as_bytes());

    git.compare(
        true,
        &GitClient::checkpoint_ref(&one),
        &GitClient::checkpoint_ref(&two),
        false,
    );
    env.settle();
    assert!(git.compare_loaded());
    assert_eq!(paths_of(&git.compare_changes()), ["a.txt"]);
    assert_eq!(git.compare_changes()[0].additions, 1);

    let _ = git.take_events();
    git.revert_between(
        &GitClient::checkpoint_ref(&one),
        &GitClient::checkpoint_ref(&two),
    );
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "revertTurn").expect("revertTurn");
    assert!(ok, "{msg}");
    assert_eq!(
        repo.read("a.txt"),
        "1\n2\n3\n4\n5\n6\n7\n8\nDZIEWIĘĆ\n".as_bytes()
    );
}

#[test]
fn turns_end_at_their_own_snapshot() {
    let checkpoints = [
        Checkpoint {
            id: "a1".to_string(),
            end: "a1-end".to_string(),
            message: 1,
            at: String::new(),
        },
        Checkpoint {
            id: "b2".to_string(),
            end: String::new(),
            message: 2,
            at: String::new(),
        },
        Checkpoint {
            id: "c3".to_string(),
            end: "../zły".to_string(),
            message: 3,
            at: String::new(),
        },
        Checkpoint {
            id: "d4".to_string(),
            end: "d4-end".to_string(),
            message: 4,
            at: String::new(),
        },
    ];
    let rows = turn_rows(&checkpoints);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].target, GitClient::checkpoint_ref("d4-end"));
    assert_eq!(rows[1].target, GitClient::checkpoint_ref("d4"));
    assert_eq!(rows[2].target, GitClient::checkpoint_ref("c3"));
    assert_eq!(rows[3].target, GitClient::checkpoint_ref("a1-end"));
    assert_eq!(rows[3].base, GitClient::checkpoint_ref("a1"));
}

#[test]
fn hunk_of_a_turn_reverted() {
    if !has_git() {
        return;
    }
    let env = TestEnv::new();
    let repo = Repo::new(&env);
    let mut lines = String::new();
    for i in 1..=20 {
        lines.push_str(&format!("wiersz {i}\n"));
    }
    repo.write("ż.txt", lines.as_bytes());
    repo.commit_all("a");
    let git = env.code_git();
    git.set_folder(repo.root());
    env.settle();
    let before = git.checkpoint();
    env.settle();
    let turn = lines
        .replace("wiersz 2\n", "WIERSZ 2\n")
        .replace("wiersz 18\n", "WIERSZ 18\n");
    repo.write("ż.txt", turn.as_bytes());
    let after = git.checkpoint();
    env.settle();
    let _ = git.take_events();

    git.revert_hunk(
        "ż.txt",
        &GitClient::checkpoint_ref(&before),
        &GitClient::checkpoint_ref(&after),
        18,
        18,
    );
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "revertHunk").expect("revertHunk");
    assert!(ok, "{msg}");
    let expected = lines.replace("wiersz 2\n", "WIERSZ 2\n");
    assert_eq!(repo.read("ż.txt"), expected.as_bytes());

    git.stage_hunk_of("ż.txt", &GitClient::checkpoint_ref(&before), "", 2, 2);
    env.settle();
    let (ok, msg, _) = last_action(&git.take_events(), "stageHunk").expect("stageHunk");
    assert!(ok, "{msg}");
    let staged = String::from_utf8_lossy(&repo.git(&["show", ":ż.txt"])).into_owned();
    assert!(staged.contains("WIERSZ 2\n"));
    assert_eq!(repo.read("ż.txt"), expected.as_bytes());
}
