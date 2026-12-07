//! Ports `tests/app/shell/tst_workspace_git.cpp` (all 5 test cases) using `FakeSpawner`.

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use brulion_app_code::gitclient::GitClient;
use brulion_app_code::host::CodeFs;
use brulion_app_code::runtime::Runner;
use brulion_app_code::testing::FakeFs;
use brulion_app_workspace::{GitEvent, WorkspaceGit};
use brulion_host::testing::{FakeSpawner, FixedClock};
use brulion_host::{Command, Exit, Output, Spawner};

fn ok_out(stdout: &str) -> Output {
    Output {
        exit: Exit::Code(0),
        stdout: stdout.as_bytes().to_vec(),
        stderr: Vec::new(),
    }
}

fn err_out(code: i32, stderr: &str) -> Output {
    Output {
        exit: Exit::Code(code),
        stdout: Vec::new(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

struct GitFixture {
    git: WorkspaceGit,
    spawner: Rc<FakeSpawner>,
    runner: Rc<Runner>,
    log: Arc<Mutex<Vec<String>>>,
}

fn make_git(responder: impl FnMut(&Command) -> Output + Send + 'static) -> GitFixture {
    let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let log_cb = Arc::clone(&log);
    let mut responder = responder;
    let spawner = Rc::new(FakeSpawner::new(move |cmd: &Command| {
        let line = format!("{} {}", cmd.program, cmd.args.join(" "));
        log_cb.lock().unwrap().push(line);
        responder(cmd)
    }));
    let clock = Rc::new(FixedClock::new(
        jiff::civil::date(2026, 5, 15).at(10, 0, 0, 0),
        0,
    ));
    let spawner_dyn: Rc<dyn Spawner> = Rc::clone(&spawner) as Rc<dyn Spawner>;
    let runner = Runner::new(spawner_dyn, clock);
    let fs = Arc::new(FakeFs::new());
    fs.mkdir("/repo");
    fs.mkdir("/plain");
    let client = GitClient::new(Rc::clone(&runner), fs as Arc<dyn CodeFs>, "git", "gh");
    GitFixture {
        git: WorkspaceGit::new(Some(client)),
        spawner,
        runner,
        log,
    }
}

fn drain(spawner: &FakeSpawner, runner: &Runner) {
    while spawner.run_pending() > 0 || runner.poll() > 0 {}
}

const REPO_REV_PARSE: &str = "false\n/repo/.git\n/repo/.git\n/repo\n";

#[test]
fn non_repo_folder_is_unavailable() {
    let GitFixture {
        git,
        spawner,
        runner,
        ..
    } = make_git(|cmd| {
        let line = cmd.args.join(" ");
        if line.contains("rev-parse") {
            err_out(128, "fatal: not a git repository")
        } else {
            ok_out("")
        }
    });
    git.attach("/plain");
    drain(&spawner, &runner);
    assert!(git.checked());
    assert!(!git.available());
    assert!(git.branch().is_empty());
}

#[test]
fn commit_only_when_no_remote() {
    let committed = Arc::new(Mutex::new(false));
    let committed_cb = Arc::clone(&committed);
    let GitFixture {
        git,
        spawner,
        runner,
        log,
    } = make_git(move |cmd| {
        let line = cmd.args.join(" ");
        if line.contains("--is-bare-repository") {
            ok_out(REPO_REV_PARSE)
        } else if line.contains("status --porcelain") {
            if *committed_cb.lock().unwrap() {
                ok_out("# branch.head main\0")
            } else {
                ok_out("# branch.head main\x001 .M N... 100644 100644 100644 0000 0000 Note.md\0")
            }
        } else if line.contains("diff HEAD --numstat") {
            ok_out("1\t0\tNote.md\0")
        } else if line.contains("add -A") {
            ok_out("")
        } else if line.contains("commit --file=-") {
            *committed_cb.lock().unwrap() = true;
            ok_out("[main abc1234] Update 1 note(s) from Brulion\n")
        } else if line.contains("rev-parse HEAD") {
            ok_out("abc1234567890\n")
        } else {
            // Includes `git remote` (no remotes) and any other helper commands.
            ok_out("")
        }
    });

    git.attach("/repo");
    drain(&spawner, &runner);
    assert!(git.available());
    assert_eq!(git.branch(), "main");
    assert_eq!(git.change_count(), 1);
    let _ = git.take_events();

    git.sync("");
    drain(&spawner, &runner);
    assert!(!git.busy());
    assert!(git.last_ok());
    let events = git.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        GitEvent::SyncFinished { ok: true, message } if message.contains("Committed")
    )));
    assert!(!log.lock().unwrap().iter().any(|l| l.contains("push")));
}

#[test]
fn clean_repo_with_upstream_reports_up_to_date() {
    let GitFixture {
        git,
        spawner,
        runner,
        ..
    } = make_git(|cmd| {
        let line = cmd.args.join(" ");
        if line.contains("--is-bare-repository") {
            ok_out(REPO_REV_PARSE)
        } else if line.contains("status --porcelain") {
            ok_out("# branch.head main\0# branch.upstream origin/main\0# branch.ab +0 -0\0")
        } else if line.contains("remote") {
            ok_out("origin\n")
        } else {
            // Includes `git fetch` and any other commands.
            ok_out("")
        }
    });

    git.attach("/repo");
    drain(&spawner, &runner);
    let _ = git.take_events();

    git.sync("");
    drain(&spawner, &runner);
    assert!(git.last_ok());
    let events = git.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        GitEvent::SyncFinished { ok: true, message } if message.contains("Up to date")
    )));
}

#[test]
fn full_sync_commits_fetches_pulls_and_pushes() {
    let pushed = Arc::new(Mutex::new(false));
    let pushed_cb = Arc::clone(&pushed);
    let pulled = Arc::new(Mutex::new(false));
    let pulled_cb = Arc::clone(&pulled);
    let committed = Arc::new(Mutex::new(false));
    let committed_cb = Arc::clone(&committed);

    let GitFixture {
        git,
        spawner,
        runner,
        log,
    } = make_git(move |cmd| {
        let line = cmd.args.join(" ");
        if line.contains("--is-bare-repository") {
            ok_out(REPO_REV_PARSE)
        } else if line.contains("status --porcelain") {
            let is_committed = *committed_cb.lock().unwrap();
            let is_pulled = *pulled_cb.lock().unwrap();
            let is_pushed = *pushed_cb.lock().unwrap();
            if !is_committed {
                ok_out(
                    "# branch.head main\0# branch.upstream origin/main\0# branch.ab +0 -1\x001 .M N... 100644 100644 100644 0000 0000 A.md\0",
                )
            } else if !is_pulled {
                ok_out("# branch.head main\0# branch.upstream origin/main\0# branch.ab +1 -1\0")
            } else if !is_pushed {
                ok_out("# branch.head main\0# branch.upstream origin/main\0# branch.ab +1 -0\0")
            } else {
                ok_out("# branch.head main\0# branch.upstream origin/main\0# branch.ab +0 -0\0")
            }
        } else if line.contains("diff HEAD --numstat") {
            ok_out("1\t0\tA.md\0")
        } else if line.contains("commit --file=-") {
            *committed_cb.lock().unwrap() = true;
            ok_out("[main 1234] sync\n")
        } else if line.contains("rev-parse HEAD") {
            ok_out("1234567890\n")
        } else if line.contains("symbolic-ref") {
            ok_out("main\n")
        } else if line.contains("@{upstream}") && line.contains("rev-parse") {
            ok_out("origin/main\n")
        } else if line.contains("remote") {
            ok_out("origin\n")
        } else if line.contains("fetch") {
            ok_out("")
        } else if line.contains("rebase --quiet @{upstream}") {
            *pulled_cb.lock().unwrap() = true;
            ok_out("")
        } else if line.contains("push") {
            *pushed_cb.lock().unwrap() = true;
            ok_out("")
        } else {
            ok_out("")
        }
    });

    git.attach("/repo");
    drain(&spawner, &runner);
    let _ = git.take_events();

    git.sync("Custom commit");
    drain(&spawner, &runner);
    assert!(git.last_ok());
    let ran = log.lock().unwrap().clone();
    assert!(ran.iter().any(|l| l.contains("commit")));
    assert!(ran.iter().any(|l| l.contains("fetch")));
    assert!(ran.iter().any(|l| l.contains("rebase --quiet")));
    assert!(ran.iter().any(|l| l.contains("push")));
}

#[test]
fn rebase_conflict_aborts_and_reports_failure() {
    let GitFixture {
        git,
        spawner,
        runner,
        log,
    } = make_git(|cmd| {
        let line = cmd.args.join(" ");
        if line.contains("--is-bare-repository") {
            ok_out(REPO_REV_PARSE)
        } else if line.contains("status --porcelain") {
            ok_out("# branch.head main\0# branch.upstream origin/main\0# branch.ab +1 -1\0")
        } else if line.contains("remote") {
            ok_out("origin\n")
        } else if line.contains("fetch") {
            ok_out("")
        } else if line.contains("rebase --quiet @{upstream}") {
            err_out(1, "CONFLICT (content): Merge conflict in Note.md")
        } else {
            // Includes `git rebase --abort` and other commands.
            ok_out("")
        }
    });

    git.attach("/repo");
    drain(&spawner, &runner);
    let _ = git.take_events();

    git.sync("");
    drain(&spawner, &runner);
    assert!(!git.busy());
    assert!(!git.last_ok());
    let ran = log.lock().unwrap().clone();
    assert!(ran.iter().any(|l| l.contains("rebase --abort")));
    assert!(!ran.iter().any(|l| l.contains("push")));
    let events = git.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        GitEvent::SyncFinished { ok: false, message }
            if message.contains("A note changed on both sides")
    )));
}
