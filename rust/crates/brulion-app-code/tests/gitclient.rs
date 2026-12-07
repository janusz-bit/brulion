//! The git client's calls (`gitcli::Client`: `client.cpp`, `client_history.cpp`) over programs
//! answered by a script: the commands each call runs (arguments, environment, standard input) and
//! what it makes of the answers — no real git.

mod support;

use brulion_app_code::diffrows::LineRanges;
use brulion_app_code::gitcheckpoints::{ChangesReport, CheckpointList, RestoreReport};
use brulion_app_code::gitclient::{GitClient, Outcome, PullRequest, RepoInfo, StatusReport};
use brulion_app_code::gitfiles::{
    CommitRequest, FileTexts, FileTextsRequest, HunkAction, MAX_TEXT_BYTES_OF_A_DIFF,
    RangeHunkRequest, Resolution,
};
use brulion_app_code::gitops::{HostedRepositoryList, Operation, StashList};
use brulion_host::{Command, Exit, Output};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use support::{World, output, world};

type Log = Arc<Mutex<Vec<Command>>>;

const OID1: &str = "61780798228d17af2d34fce4cfbdf35556832472";

fn failure(code: i32, stderr: &str) -> Output {
    Output {
        exit: Exit::Code(code),
        stdout: Vec::new(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

/// A client whose programs answer by the first key that their command line contains
/// ("git push -u" …); anything else fails.
fn rig(answers: Vec<(&'static str, Output)>) -> (World, GitClient, Log) {
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&log);
    let w = world("git", move |command| {
        recorded.lock().unwrap().push(command.clone());
        let line = format!("{} {}", command.program, command.args.join(" "));
        for (key, answer) in &answers {
            if line.contains(key) {
                return answer.clone();
            }
        }
        failure(128, "fatal: unexpected command\n")
    });
    w.fs.mkdir("/p");
    let client = GitClient::new(w.runner.clone(), w.code_fs(), "git", "gh");
    (w, client, log)
}

fn slot<T: 'static>() -> (Rc<RefCell<Option<T>>>, impl FnOnce(T) + 'static) {
    let cell = Rc::new(RefCell::new(None));
    let put = Rc::clone(&cell);
    (cell, move |v| *put.borrow_mut() = Some(v))
}

fn lines(log: &Log) -> Vec<String> {
    log.lock()
        .unwrap()
        .iter()
        .map(|c| format!("{} {}", c.program, c.args.join(" ")))
        .collect()
}

fn z(parts: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for p in parts {
        out.extend(p.as_bytes());
        out.push(0);
    }
    out
}

fn env_of(command: &Command, name: &str) -> Option<Option<String>> {
    command
        .env
        .iter()
        .rev()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.clone())
}

fn done<T: 'static>(w: &World, cell: &Rc<RefCell<Option<T>>>) -> T {
    w.settle();
    cell.borrow_mut().take().expect("the call finished")
}

#[test]
fn a_folder_in_a_work_tree() {
    let (w, client, log) = rig(vec![(
        "rev-parse --is-bare-repository",
        output(0, b"false\n/p/.git\n/p/.git\n/p\n"),
    )]);
    let (cell, put) = slot::<RepoInfo>();
    client.repository("/p", put);
    assert!(cell.borrow().is_none(), "never from inside the call");
    let info = done(&w, &cell);
    assert!(info.is_repo);
    assert_eq!(
        (
            info.top_level.as_str(),
            info.git_dir.as_str(),
            info.common_dir.as_str()
        ),
        ("/p", "/p/.git", "/p/.git")
    );
    // The environment: no repository variables, no prompts, English messages, no optional locks.
    let command = log.lock().unwrap()[0].clone();
    assert_eq!(command.program, "git");
    assert_eq!(
        command.args[..5],
        ["-C", "/p", "--no-pager", "-c", "color.ui=false"]
    );
    assert!(command.args.contains(&"core.fsmonitor=false".to_string()));
    assert_eq!(env_of(&command, "GIT_DIR"), Some(None));
    assert_eq!(
        env_of(&command, "GIT_TERMINAL_PROMPT"),
        Some(Some("0".to_string()))
    );
    assert_eq!(env_of(&command, "LC_ALL"), Some(Some("C".to_string())));
    assert_eq!(
        env_of(&command, "GIT_OPTIONAL_LOCKS"),
        Some(Some("0".to_string()))
    );
    assert_eq!(command.working_dir, "/p");
}

#[test]
fn a_folder_that_is_no_repository() {
    let (w, client, _) = rig(vec![(
        "rev-parse",
        failure(
            128,
            "fatal: not a git repository (or any of the parent directories): .git\n",
        ),
    )]);
    let (cell, put) = slot::<RepoInfo>();
    client.repository("/p", put);
    let info = done(&w, &cell);
    assert!(!info.is_repo);
    assert_eq!(
        info.error,
        "not a git repository (or any of the parent directories): .git"
    );
    for (folder, error) in [("", "No folder"), ("/nie/ma", "The folder does not exist")] {
        let (cell, put) = slot::<RepoInfo>();
        client.repository(folder, put);
        assert_eq!(done(&w, &cell).error, error);
    }
    let (bare_world, bare_client, _) = rig(vec![("rev-parse", output(0, b"true\n/p\n/p\n"))]);
    let (cell, put) = slot::<RepoInfo>();
    bare_client.repository("/p", put);
    let bare = done(&bare_world, &cell);
    assert!(bare.bare && !bare.is_repo);
    assert_eq!(bare.error, "A bare repository has no working tree");
}

#[test]
fn the_status_with_its_lines() {
    let status = z(&[
        &format!("# branch.oid {OID1}"),
        "# branch.head main",
        "# branch.upstream origin/main",
        "# branch.ab +2 -1",
        &format!("1 .M N... 100644 100644 100644 {OID1} {OID1} src/żółw.cpp"),
        &format!("1 M. N... 100644 100644 100644 {OID1} {OID1} logo.png"),
        "? nowy.txt",
        "! build/out.o",
    ]);
    let (w, client, log) = rig(vec![
        ("status --porcelain=v2", output(0, &status)),
        (
            "rev-parse --path-format=absolute --git-path index",
            output(0, b"/p/.git/index\n"),
        ),
        ("add --intent-to-add", output(0, b"")),
        (
            "diff HEAD --numstat",
            output(
                0,
                &z(&["3\t1\tsrc/żółw.cpp", "-\t-\tlogo.png", "4\t0\tnowy.txt"]),
            ),
        ),
    ]);
    w.fs.write("/p/.git/index", b"DIRC");
    let (cell, put) = slot::<StatusReport>();
    client.status("/p", put);
    let report = done(&w, &cell);
    assert!(report.ok);
    assert_eq!(report.status.branch.head, "main");
    assert_eq!(report.status.branch.upstream, "origin/main");
    assert_eq!(
        (report.status.branch.ahead, report.status.branch.behind),
        (2, 1)
    );
    // (Ignored entries left out.)
    let paths: Vec<&str> = report.changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["src/żółw.cpp", "logo.png", "nowy.txt"]);
    assert_eq!(
        (report.changes[0].additions, report.changes[0].deletions),
        (3, 1)
    );
    assert!(report.changes[1].binary);
    assert_eq!(
        (report.changes[1].additions, report.changes[1].deletions),
        (-1, -1)
    );
    assert_eq!(
        (report.changes[2].additions, report.changes[2].deletions),
        (4, 0)
    );
    assert!(report.changes[0].unstaged && !report.changes[0].staged);
    assert!(report.changes[1].staged && !report.changes[1].unstaged);
    assert!(report.changes[2].unstaged);
    let cmds = log.lock().unwrap().clone();
    assert_eq!(cmds.len(), 4);
    assert!(lines(&log)[0].contains("--untracked-files=all"));
    assert_eq!(cmds[2].stdin, b"nowy.txt\0");
    assert!(env_of(&cmds[2], "GIT_INDEX_FILE").is_some());
    assert!(env_of(&cmds[3], "GIT_INDEX_FILE").is_some());
    assert!(lines(&log)[3].contains("-M --no-ext-diff --no-textconv"));
}

#[test]
fn a_status_that_fails_and_one_without_changes() {
    let (w, client, log) = rig(vec![(
        "status",
        failure(128, "fatal: not a git repository\n"),
    )]);
    let (cell, put) = slot::<StatusReport>();
    client.status("/p", put);
    let report = done(&w, &cell);
    assert!(!report.ok);
    assert_eq!(report.error, "not a git repository");
    assert_eq!(lines(&log).len(), 1);
    let (w, client, log) = rig(vec![(
        "status",
        output(
            0,
            &z(&[&format!("# branch.oid {OID1}"), "# branch.head main"]),
        ),
    )]);
    let (cell, put) = slot::<StatusReport>();
    client.status("/p", put);
    let report = done(&w, &cell);
    assert!(report.ok && report.changes.is_empty());
    assert_eq!(lines(&log).len(), 1, "no diff to count nothing");
}

#[test]
fn a_status_before_the_first_commit_counts_against_the_empty_tree() {
    let empty_tree = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
    let (w, client, log) = rig(vec![
        (
            "status --porcelain=v2",
            output(
                0,
                &z(&["# branch.oid (initial)", "# branch.head main", "? a.txt"]),
            ),
        ),
        (
            "hash-object -t tree --stdin",
            output(0, format!("{empty_tree}\n").as_bytes()),
        ),
        (
            "rev-parse --path-format=absolute --git-path index",
            output(0, b"/p/.git/index\n"),
        ),
        ("add --intent-to-add", output(0, b"")),
        ("diff 4b825dc", output(0, &z(&["2\t0\ta.txt"]))),
    ]);
    let (cell, put) = slot::<StatusReport>();
    client.status("/p", put);
    let report = done(&w, &cell);
    assert!(report.status.branch.initial);
    assert_eq!(report.changes.len(), 1);
    assert_eq!(report.changes[0].additions, 2);
    assert!(
        lines(&log)
            .last()
            .unwrap()
            .contains(&format!("diff {empty_tree} --numstat"))
    );
}

#[test]
fn a_commit_of_everything() {
    let (w, client, log) = rig(vec![
        ("add -A", output(0, b"")),
        ("commit --file=-", output(0, b"[main 1234567] Poprawka\n")),
        ("rev-parse HEAD", output(0, format!("{OID1}\n").as_bytes())),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.commit_all("/p", "Poprawka żółwia\n\nDłuższy opis.", put);
    let o = done(&w, &cell);
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.value, OID1);
    assert_eq!(o.message, "Committed 6178079");
    let commands = log.lock().unwrap().clone();
    assert_eq!(commands.len(), 3);
    assert_eq!(
        commands[1].stdin,
        "Poprawka żółwia\n\nDłuższy opis.".as_bytes()
    );
    assert!(commands[0].stdin.is_empty());
    // A message without a subject: nothing runs.
    let (cell, put) = slot::<Outcome>();
    client.commit_all("/p", "  \n\n", put);
    assert!(cell.borrow().is_none());
    let o = done(&w, &cell);
    assert!(!o.ok);
    assert_eq!(o.message, "Write a commit message first");
    assert_eq!(log.lock().unwrap().len(), 3);
}

#[test]
fn a_commit_that_finds_nothing_and_one_that_fails() {
    let (w, client, _) = rig(vec![
        ("add -A", output(0, b"")),
        (
            "commit",
            output(
                1,
                b"On branch main\nnothing to commit, working tree clean\n",
            ),
        ),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.commit_all("/p", "x", put);
    assert_eq!(done(&w, &cell).message, "Nothing to commit");
    let (w, client, _) = rig(vec![(
        "add -A",
        failure(128, "fatal: Unable to create index.lock\n"),
    )]);
    let (cell, put) = slot::<Outcome>();
    client.commit_all("/p", "x", put);
    let o = done(&w, &cell);
    assert!(!o.ok);
    assert_eq!(o.message, "Unable to create index.lock");
}

#[test]
fn a_push() {
    let (w, client, log) = rig(vec![
        ("symbolic-ref -q --short HEAD", output(0, b"main\n")),
        ("@{upstream}", output(0, b"origin/main\n")),
        ("color.ui=false push", output(0, b"")),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.push("/p", put);
    let o = done(&w, &cell);
    assert!(o.ok);
    assert_eq!(o.message, "Pushed main to origin/main");
    assert_eq!(
        lines(&log).last().unwrap(),
        "git -C /p --no-pager -c color.ui=false push"
    );
    // Without an upstream: -u to origin, else the only remote.
    let (w, client, log) = rig(vec![
        ("symbolic-ref", output(0, b"feature\n")),
        (
            "@{upstream}",
            failure(128, "fatal: no upstream configured\n"),
        ),
        ("fsmonitor=false remote", output(0, b"fork\norigin\n")),
        ("push -u origin feature", output(0, b"")),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.push("/p", put);
    let o = done(&w, &cell);
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.message, "Pushed feature to origin");
    assert!(
        lines(&log)
            .last()
            .unwrap()
            .ends_with("push -u origin feature")
    );
    let (w, client, log) = rig(vec![
        ("symbolic-ref", output(0, b"feature\n")),
        ("@{upstream}", failure(128, "fatal\n")),
        ("remote", output(0, b"zdalne\n")),
        (
            "push -u zdalne feature",
            failure(1, "error: failed to push some refs\n"),
        ),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.push("/p", put);
    let o = done(&w, &cell);
    assert!(!o.ok);
    assert_eq!(o.message, "failed to push some refs");
    assert!(
        lines(&log)
            .last()
            .unwrap()
            .contains("push -u zdalne feature")
    );
}

#[test]
fn a_push_that_cannot_run() {
    let (w, client, _) = rig(vec![("symbolic-ref", failure(1, ""))]);
    let (cell, put) = slot::<Outcome>();
    client.push("/p", put);
    assert_eq!(
        done(&w, &cell).message,
        "HEAD is detached: switch to a branch to push it"
    );
    let (w, client, _) = rig(vec![
        ("symbolic-ref", output(0, b"main\n")),
        ("@{upstream}", failure(128, "fatal\n")),
        ("remote", output(0, b"")),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.push("/p", put);
    assert_eq!(
        done(&w, &cell).message,
        "The repository has no remote to push to"
    );
}

#[test]
fn pull_and_fetch() {
    let (w, client, log) = rig(vec![
        ("pull --ff-only", output(0, b"Already up to date.\n")),
        ("fetch --prune --quiet", output(0, b"")),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.pull("/p", put);
    assert_eq!(done(&w, &cell).message, "Already up to date");
    let (cell, put) = slot::<Outcome>();
    client.fetch("/p", put);
    assert_eq!(done(&w, &cell).message, "Fetched");
    assert_eq!(lines(&log).len(), 2);
    let (w, client, _) = rig(vec![(
        "pull",
        failure(128, "fatal: Not possible to fast-forward, aborting.\n"),
    )]);
    let (cell, put) = slot::<Outcome>();
    client.pull("/p", put);
    let o = done(&w, &cell);
    assert!(!o.ok);
    assert_eq!(o.message, "Not possible to fast-forward, aborting.");
}

#[test]
fn branches_are_made_and_switched_to() {
    let (w, client, log) = rig(vec![("switch", output(0, b""))]);
    let (cell, put) = slot::<Outcome>();
    client.create_branch("/p", "poprawka-żółwia", put);
    let o = done(&w, &cell);
    assert!(o.ok);
    assert_eq!(o.message, "Created the branch poprawka-żółwia");
    assert!(lines(&log)[0].ends_with("switch -c poprawka-żółwia"));
    for bad in ["", "-x", "a b", "a..b"] {
        let (cell, put) = slot::<Outcome>();
        client.create_branch("/p", bad, put);
        let o = done(&w, &cell);
        assert!(!o.ok, "{bad:?}");
        assert!(o.message.contains("cannot be a branch's name"));
    }
    assert_eq!(lines(&log).len(), 1, "nothing ran for a bad name");
}

#[test]
fn a_checkout_of_a_local_or_a_remote_branch() {
    let (w, client, log) = rig(vec![
        (
            "show-ref --verify --quiet refs/heads/lokalna",
            output(0, b""),
        ),
        (
            "show-ref --verify --quiet refs/remotes/origin/zdalna",
            output(0, b""),
        ),
        ("switch", output(0, b"")),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.checkout("/p", "lokalna", put);
    let o = done(&w, &cell);
    assert!(o.ok);
    assert_eq!(o.message, "Switched to lokalna");
    assert!(lines(&log).last().unwrap().ends_with("switch lokalna"));
    let (cell, put) = slot::<Outcome>();
    client.checkout("/p", "origin/zdalna", put);
    assert!(done(&w, &cell).ok);
    assert!(
        lines(&log)
            .last()
            .unwrap()
            .ends_with("switch --track origin/zdalna")
    );
    let (cell, put) = slot::<Outcome>();
    client.checkout("/p", "nieznana", put);
    assert!(done(&w, &cell).ok);
    assert!(lines(&log).last().unwrap().ends_with("switch nieznana"));
}

#[test]
fn worktrees_are_added_and_removed() {
    let (w, client, log) = rig(vec![("worktree", output(0, b""))]);
    let (cell, put) = slot::<Outcome>();
    client.add_worktree("/p", "../p-poprawka", "poprawka", "main", false, put);
    let o = done(&w, &cell);
    assert!(o.ok);
    assert_eq!(o.value, "/p-poprawka");
    assert_eq!(o.message, "Added a worktree at /p-poprawka");
    assert!(lines(&log)[0].ends_with("worktree add -b poprawka -- /p-poprawka main"));
    let (cell, put) = slot::<Outcome>();
    client.add_worktree("/p", "/tmp/x", "", "", true, put);
    done(&w, &cell);
    assert!(lines(&log)[1].ends_with("worktree add --no-checkout -- /tmp/x"));
    for (path, branch, base, message) in [
        ("  ", "", "", "No folder for the worktree"),
        ("x", "a b", "", "“a b” cannot be a branch's name"),
        ("x", "", "--force", "No folder for the worktree"),
    ] {
        let (cell, put) = slot::<Outcome>();
        client.add_worktree("/p", path, branch, base, false, put);
        let o = done(&w, &cell);
        assert!(!o.ok);
        assert_eq!(o.message, message);
    }
    let (cell, put) = slot::<Outcome>();
    client.remove_worktree("/p", "../p-poprawka", true, put);
    let o = done(&w, &cell);
    assert_eq!(o.message, "Removed the worktree /p-poprawka");
    assert!(
        lines(&log)
            .last()
            .unwrap()
            .ends_with("worktree remove --force -- /p-poprawka")
    );
}

#[test]
fn a_pull_request() {
    let url = "https://github.com/janusz-bit/brulion/pull/84";
    let (w, client, log) = rig(vec![(
        "gh pr create",
        output(0, format!("{url}\n").as_bytes()),
    )]);
    let (cell, put) = slot::<Outcome>();
    client.create_pull_request(
        "/p",
        &PullRequest {
            title: "  Poprawka żółwia ".to_string(),
            body: "Opis".to_string(),
            draft: true,
            head: "ja:poprawka".to_string(),
            base: "main".to_string(),
            repo: "janusz-bit/brulion".to_string(),
        },
        put,
    );
    let o = done(&w, &cell);
    assert!(o.ok);
    assert_eq!(o.url, url);
    assert_eq!(o.message, "Created the pull request");
    let command = log.lock().unwrap()[0].clone();
    assert_eq!(command.program, "gh");
    assert_eq!(
        command.args,
        [
            "pr",
            "create",
            "--title",
            "Poprawka żółwia",
            "--body",
            "Opis",
            "--draft",
            "--head",
            "ja:poprawka",
            "--base",
            "main",
            "--repo",
            "janusz-bit/brulion"
        ]
    );
    assert_eq!(
        env_of(&command, "GH_PROMPT_DISABLED"),
        Some(Some("1".to_string()))
    );
    // One exists already for the branch: ok, with its address.
    let (w, client, _) = rig(vec![(
        "gh pr create",
        failure(
            1,
            &format!(
                "a pull request for branch \"x\" into branch \"main\" already exists:\n{url}\n"
            ),
        ),
    )]);
    let (cell, put) = slot::<Outcome>();
    client.create_pull_request(
        "/p",
        &PullRequest {
            title: "T".to_string(),
            ..PullRequest::default()
        },
        put,
    );
    let o = done(&w, &cell);
    assert!(o.ok);
    assert_eq!(o.url, url);
    assert_eq!(o.message, "A pull request for this branch exists already");
    // Signed out; no title; no gh.
    let (w, client, _) = rig(vec![(
        "gh",
        failure(
            1,
            "To get started with GitHub CLI, please run:  gh auth login\n",
        ),
    )]);
    let (cell, put) = slot::<Outcome>();
    client.create_pull_request(
        "/p",
        &PullRequest {
            title: "T".to_string(),
            ..PullRequest::default()
        },
        put,
    );
    assert_eq!(
        done(&w, &cell).message,
        "Sign in to GitHub first: run “gh auth login” in a terminal"
    );
    let (cell, put) = slot::<Outcome>();
    client.create_pull_request("/p", &PullRequest::default(), put);
    assert_eq!(done(&w, &cell).message, "A pull request needs a title");
    client.set_gh_program("");
    let (cell, put) = slot::<Outcome>();
    client.create_pull_request(
        "/p",
        &PullRequest {
            title: "T".to_string(),
            ..PullRequest::default()
        },
        put,
    );
    assert!(
        done(&w, &cell)
            .message
            .starts_with("The GitHub CLI (gh) is not installed")
    );
}

#[test]
fn the_default_branch() {
    // origin/HEAD says it.
    let (w, client, _) = rig(vec![(
        "symbolic-ref -q --short refs/remotes/origin/HEAD",
        output(0, b"origin/glowna\n"),
    )]);
    let (cell, put) = slot();
    client.default_branch("/p", put);
    let d: brulion_app_code::gitclient::DefaultBranch = done(&w, &cell);
    assert!(d.ok);
    assert_eq!(
        (d.name.as_str(), d.reference.as_str()),
        ("glowna", "origin/glowna")
    );
    // main or master, the remote-tracking one for its reference.
    let (w, client, _) = rig(vec![
        ("symbolic-ref", failure(1, "")),
        (
            "for-each-ref",
            output(0, b"refs/heads/master\nrefs/remotes/origin/master\n"),
        ),
    ]);
    let (cell, put) = slot();
    client.default_branch("/p", put);
    let d: brulion_app_code::gitclient::DefaultBranch = done(&w, &cell);
    assert_eq!(
        (d.name.as_str(), d.reference.as_str()),
        ("master", "origin/master")
    );
    let (w, client, _) = rig(vec![
        ("symbolic-ref", failure(1, "")),
        ("for-each-ref", output(0, b"refs/heads/main\n")),
    ]);
    let (cell, put) = slot();
    client.default_branch("/p", put);
    let d: brulion_app_code::gitclient::DefaultBranch = done(&w, &cell);
    assert_eq!((d.name.as_str(), d.reference.as_str()), ("main", "main"));
    // init.defaultBranch's name, when the branch is there; else none.
    let (w, client, _) = rig(vec![
        ("symbolic-ref", failure(1, "")),
        ("for-each-ref", output(0, b"")),
        ("config --get init.defaultBranch", output(0, b"pien\n")),
        ("show-ref --verify --quiet refs/heads/pien", output(0, b"")),
    ]);
    let (cell, put) = slot();
    client.default_branch("/p", put);
    let d: brulion_app_code::gitclient::DefaultBranch = done(&w, &cell);
    assert!(d.ok);
    assert_eq!(d.name, "pien");
    let (w, client, _) = rig(vec![
        ("symbolic-ref", failure(1, "")),
        ("for-each-ref", output(0, b"")),
        ("config", failure(1, "")),
    ]);
    let (cell, put) = slot();
    client.default_branch("/p", put);
    let d: brulion_app_code::gitclient::DefaultBranch = done(&w, &cell);
    assert!(!d.ok);
}

#[test]
fn the_pull_request_of_a_branch() {
    let json = r#"{"number":84,"url":"https://github.com/janusz-bit/brulion/pull/84","state":"OPEN","isDraft":true,"title":"Żółw","baseRefName":"main"}"#;
    let (w, client, log) = rig(vec![("gh pr view", output(0, json.as_bytes()))]);
    let (cell, put) = slot();
    client.pull_request_for("/p", "ja:poprawka", "janusz-bit/brulion", put);
    let s: brulion_app_code::gitclient::PullRequestStatus = done(&w, &cell);
    assert!(s.ok && s.found);
    assert_eq!(s.pr.number, 84);
    assert_eq!(s.pr.state, "draft");
    assert_eq!(s.pr.title, "Żółw");
    assert_eq!(
        log.lock().unwrap()[0].args[..4],
        ["pr", "view", "ja:poprawka", "--repo"]
    );
    // None for the branch: an answer, not a failure.
    let (w, client, _) = rig(vec![(
        "gh pr view",
        failure(1, "no pull requests found for branch \"x\"\n"),
    )]);
    let (cell, put) = slot();
    client.pull_request_for("/p", "", "", put);
    let s: brulion_app_code::gitclient::PullRequestStatus = done(&w, &cell);
    assert!(s.ok && !s.found);
    let (w, client, _) = rig(vec![(
        "gh pr view",
        failure(4, "gh: not logged in to any hosts\n"),
    )]);
    let (cell, put) = slot();
    client.pull_request_for("/p", "", "", put);
    let s: brulion_app_code::gitclient::PullRequestStatus = done(&w, &cell);
    assert!(!s.ok);
    assert_eq!(
        s.error,
        "Sign in to GitHub first: run “gh auth login” in a terminal"
    );
    // A head that looks like an option: nothing runs.
    let (cell, put) = slot();
    client.pull_request_for("/p", "--web", "", put);
    let s: brulion_app_code::gitclient::PullRequestStatus = done(&w, &cell);
    assert!(!s.ok && !s.found);
}

#[test]
fn history_and_merge_bases() {
    let (w, client, _) = rig(vec![(
        "log",
        failure(
            128,
            "fatal: your current branch 'main' does not have any commits yet\n",
        ),
    )]);
    let (cell, put) = slot();
    client.log("/p", "", 10, put);
    let list: brulion_app_code::gitclient::CommitList = done(&w, &cell);
    assert!(list.ok && list.commits.is_empty());
    // The same for a named revision is an error; so is an unsafe one.
    let (cell, put) = slot();
    client.log("/p", "gałąź", 10, put);
    assert!(!done::<brulion_app_code::gitclient::CommitList>(&w, &cell).ok);
    let (cell, put) = slot();
    client.log("/p", "--all", 10, put);
    let list: brulion_app_code::gitclient::CommitList = done(&w, &cell);
    assert_eq!(list.error, "Not a revision: --all");
    // Commits in git's format.
    let record = format!("{OID1}\0\0Ola\0ola@example.com\01700000000\0Poprawka żółwia\0\n");
    let (w, client, log) = rig(vec![("log", output(0, record.as_bytes()))]);
    let (cell, put) = slot();
    client.log("/p", "", 100_000, put);
    let list: brulion_app_code::gitclient::CommitList = done(&w, &cell);
    assert!(list.ok);
    assert_eq!(list.commits.len(), 1);
    assert_eq!(list.commits[0].subject, "Poprawka żółwia");
    assert!(lines(&log)[0].contains("-n 10000 "), "bounded");
    // merge-base.
    let (w, client, _) = rig(vec![(
        "merge-base a b",
        output(0, format!("{OID1}\n").as_bytes()),
    )]);
    let (cell, put) = slot::<Outcome>();
    client.merge_base("/p", "a", "b", put);
    let o = done(&w, &cell);
    assert!(o.ok);
    assert_eq!(o.value, OID1);
    let (w, client, _) = rig(vec![("merge-base", failure(1, ""))]);
    let (cell, put) = slot::<Outcome>();
    client.merge_base("/p", "a", "b", put);
    assert_eq!(done(&w, &cell).message, "a and b have no commit in common");
    let (cell, put) = slot::<Outcome>();
    client.merge_base("/p", "-a", "b", put);
    assert_eq!(done(&w, &cell).message, "Not a revision to compare with");
}

#[test]
fn a_new_repository_and_publishing_it() {
    let (w, client, log) = rig(vec![
        ("git -C /p --no-pager -c color.ui=false init", output(0, b"Initialized empty Git repository in /p/.git/\n")),
        (
            "gh repo create",
            output(0, b"\xe2\x9c\x93 Created repository ja/zolw on GitHub\n  https://github.com/ja/zolw\n"),
        ),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.init_repository("/p", put);
    let o = done(&w, &cell);
    assert!(o.ok);
    assert_eq!(o.message, "Made a git repository");
    let (cell, put) = slot::<Outcome>();
    client.init_repository("/nie/ma", put);
    assert_eq!(done(&w, &cell).message, "The folder does not exist");
    let (cell, put) = slot::<Outcome>();
    client.publish("/p", "ja/zolw", false, put);
    let o = done(&w, &cell);
    assert!(o.ok);
    assert_eq!(o.url, "https://github.com/ja/zolw");
    assert_eq!(o.message, "Published the repository on GitHub");
    assert!(
        lines(&log)
            .last()
            .unwrap()
            .ends_with("repo create ja/zolw --private --source /p --remote origin --push")
    );
    let (cell, put) = slot::<Outcome>();
    client.publish("/p", "a b", true, put);
    assert_eq!(
        done(&w, &cell).message,
        "“a b” cannot be a repository's name"
    );
}

#[test]
fn programs_that_are_missing_or_do_not_start() {
    let (w, client, _) = rig(vec![]);
    client.set_git_program("");
    let (cell, put) = slot::<Outcome>();
    client.fetch("/p", put);
    assert!(cell.borrow().is_none());
    assert_eq!(
        done(&w, &cell).message,
        "git is not installed (it was not found on PATH)"
    );
    let w = world("git", |_| Output {
        exit: Exit::FailedToStart("No such file or directory".to_string()),
        stdout: Vec::new(),
        stderr: Vec::new(),
    });
    let client = GitClient::new(w.runner.clone(), w.code_fs(), "/nie/ma/git", "gh");
    let (cell, put) = slot::<Outcome>();
    client.fetch("/p", put);
    assert_eq!(
        done(&w, &cell).message,
        "git could not be started: No such file or directory"
    );
    let (cell, put) = slot::<brulion_app_code::gitclient::PullRequestStatus>();
    client.pull_request_for("/p", "", "", put);
    let s: brulion_app_code::gitclient::PullRequestStatus = done(&w, &cell);
    assert_eq!(
        s.error,
        "The GitHub CLI (gh) could not be started: No such file or directory"
    );
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn files_are_staged_and_unstaged() {
    let (w, client, log) = rig(vec![
        ("add -A", output(0, b"")),
        ("rev-parse -q --verify", output(0, b"")),
        ("restore --staged", output(0, b"")),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.stage("/p", &strings(&["a.txt", "żółw.txt"]), put);
    let o = done(&w, &cell);
    assert!(o.ok);
    assert_eq!(o.message, "Staged 2 file(s)");
    let command = log.lock().unwrap()[0].clone();
    assert!(command.args.ends_with(&strings(&[
        "add",
        "-A",
        "--pathspec-from-file=-",
        "--pathspec-file-nul"
    ])));
    assert_eq!(command.stdin, "a.txt\0żółw.txt\0".as_bytes());
    assert_eq!(
        env_of(&command, "GIT_LITERAL_PATHSPECS"),
        Some(Some("1".to_string()))
    );
    let (cell, put) = slot::<Outcome>();
    client.stage("/p", &strings(&["../x"]), put);
    assert_eq!(
        done(&w, &cell).message,
        "Not a path inside the repository: ../x"
    );
    let (cell, put) = slot::<Outcome>();
    client.stage("/p", &[], put);
    assert_eq!(done(&w, &cell).message, "No file to stage");
    assert_eq!(log.lock().unwrap().len(), 1, "nothing ran for those");
    // Unstaged with `restore`; before the first commit with `rm --cached`.
    let (cell, put) = slot::<Outcome>();
    client.unstage("/p", &strings(&["a.txt"]), put);
    assert_eq!(done(&w, &cell).message, "Unstaged 1 file(s)");
    assert!(
        lines(&log)
            .last()
            .unwrap()
            .contains("restore --staged --pathspec-from-file=-")
    );
    let (w, client, log) = rig(vec![
        ("rev-parse -q --verify", failure(1, "")),
        ("rm --cached", output(0, b"")),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.unstage("/p", &strings(&["a.txt", "b.txt"]), put);
    assert_eq!(done(&w, &cell).message, "Unstaged 2 file(s)");
    assert!(
        lines(&log)
            .last()
            .unwrap()
            .contains("rm --cached -q -r --ignore-unmatch --pathspec-from-file=-")
    );
}

#[test]
fn conflict_markers_are_found() {
    let (w, client, _) = rig(vec![]);
    w.fs.write(
        "/p/zły.txt",
        "a\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> gałąź\n".as_bytes(),
    );
    w.fs.write("/p/dobry.txt", b"a\nb\n");
    w.fs.write("/p/obraz.bin", b"\0<<<<<<< HEAD\n");
    let (cell, put) = slot::<Vec<String>>();
    client.conflict_markers(
        "/p",
        &strings(&[
            "zły.txt",
            "dobry.txt",
            "obraz.bin",
            "brak.txt",
            "../zły.txt",
        ]),
        put,
    );
    assert!(cell.borrow().is_none());
    assert_eq!(done(&w, &cell), ["zły.txt"]);
}

#[test]
fn a_commit_of_everything_or_of_the_staged() {
    let (w, client, log) = rig(vec![
        ("add -A", output(0, b"")),
        ("commit --file=-", output(0, b"")),
        ("rev-parse HEAD", output(0, format!("{OID1}\n").as_bytes())),
        ("switch -c", output(0, b"")),
    ]);
    let request = CommitRequest {
        message: "Poprawka".to_string(),
        ..CommitRequest::default()
    };
    let (cell, put) = slot::<Outcome>();
    client.commit("/p", &request, put);
    let o = done(&w, &cell);
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.value, OID1);
    assert!(lines(&log)[0].ends_with("add -A"));
    assert!(lines(&log)[1].ends_with("commit --file=-"));
    // The index as it is: no `add`.
    let before = lines(&log).len();
    let staged = CommitRequest {
        mode: "staged".to_string(),
        message: "Z indeksu".to_string(),
        ..CommitRequest::default()
    };
    let (cell, put) = slot::<Outcome>();
    client.commit("/p", &staged, put);
    assert!(done(&w, &cell).ok);
    assert!(lines(&log)[before].ends_with("commit --file=-"));
    // On a new branch, made first.
    let on_branch = CommitRequest {
        message: "Na gałęzi".to_string(),
        new_branch: "poprawka".to_string(),
        ..CommitRequest::default()
    };
    let before = lines(&log).len();
    let (cell, put) = slot::<Outcome>();
    client.commit("/p", &on_branch, put);
    assert!(done(&w, &cell).ok);
    assert!(lines(&log)[before].ends_with("switch -c poprawka"));
    assert!(lines(&log)[before + 1].ends_with("add -A"));
}

#[test]
fn a_commit_that_is_refused() {
    let (w, client, log) = rig(vec![]);
    w.fs.write("/p/zły.txt", b"<<<<<<< HEAD\nx\n>>>>>>> b\n");
    let refused = |request: CommitRequest| {
        let (cell, put) = slot::<Outcome>();
        client.commit("/p", &request, put);
        let o = done(&w, &cell);
        assert!(!o.ok);
        o.message
    };
    let base = CommitRequest {
        message: "x".to_string(),
        ..CommitRequest::default()
    };
    assert_eq!(
        refused(CommitRequest {
            message: "  ".to_string(),
            ..base.clone()
        }),
        "Write a commit message first"
    );
    assert_eq!(
        refused(CommitRequest {
            mode: "wszystko".to_string(),
            ..base.clone()
        }),
        "Not a way to commit"
    );
    assert_eq!(
        refused(CommitRequest {
            mode: "paths".to_string(),
            ..base.clone()
        }),
        "Choose the files to commit"
    );
    assert_eq!(
        refused(CommitRequest {
            paths: strings(&["/etc/passwd"]),
            ..base.clone()
        }),
        "Not a path inside the repository: /etc/passwd"
    );
    assert_eq!(
        refused(CommitRequest {
            new_branch: "a b".to_string(),
            ..base.clone()
        }),
        "“a b” cannot be a branch's name"
    );
    assert_eq!(
        refused(CommitRequest {
            paths: strings(&["zły.txt"]),
            ..base.clone()
        }),
        "Resolve the conflicts first — conflict markers in: zły.txt"
    );
    assert!(lines(&log).is_empty(), "no program ran for any of them");
}

#[test]
fn a_commit_of_chosen_files() {
    let (w, client, log) = rig(vec![
        ("ls-files -z --others", output(0, b"nowy.txt\0")),
        ("add --pathspec-from-file", output(0, b"")),
        ("commit --only", output(0, b"")),
        ("rev-parse HEAD", output(0, format!("{OID1}\n").as_bytes())),
    ]);
    let request = CommitRequest {
        message: "Dwa pliki".to_string(),
        mode: "paths".to_string(),
        paths: strings(&["stary.txt", "nowy.txt"]),
        ..CommitRequest::default()
    };
    let (cell, put) = slot::<Outcome>();
    client.commit("/p", &request, put);
    let o = done(&w, &cell);
    assert!(o.ok, "{}", o.message);
    let commands = log.lock().unwrap().clone();
    // The untracked ones asked git for, added first; then the commit of only these.
    assert!(commands[0].args.ends_with(&strings(&[
        "--",
        ":(literal)stary.txt",
        ":(literal)nowy.txt"
    ])));
    assert_eq!(commands[1].stdin, "nowy.txt\0".as_bytes());
    assert!(commands[1].args.contains(&"add".to_string()));
    assert!(commands[2].args.ends_with(&strings(&[
        "commit",
        "--only",
        "-m",
        "Dwa pliki",
        "--pathspec-from-file=-",
        "--pathspec-file-nul"
    ])));
    assert_eq!(commands[2].stdin, "stary.txt\0nowy.txt\0".as_bytes());
    assert_eq!(
        env_of(&commands[2], "GIT_LITERAL_PATHSPECS"),
        Some(Some("1".to_string()))
    );
    // A commit that fails takes the new files out of the index again.
    let (w, client, log) = rig(vec![
        ("ls-files -z --others", output(0, b"nowy.txt\0")),
        ("add --pathspec-from-file", output(0, b"")),
        ("commit --only", failure(1, "error: nie wyszło\n")),
        ("rm --cached", output(0, b"")),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.commit("/p", &request, put);
    let o = done(&w, &cell);
    assert!(!o.ok);
    assert_eq!(o.message, "nie wyszło");
    assert!(
        lines(&log)
            .last()
            .unwrap()
            .contains("rm --cached -q --ignore-unmatch")
    );
    // Nothing untracked: no `add`.
    let (w, client, log) = rig(vec![
        ("ls-files -z --others", output(0, b"")),
        ("commit --only", output(0, b"")),
        ("rev-parse HEAD", output(0, format!("{OID1}\n").as_bytes())),
    ]);
    let (cell, put) = slot::<Outcome>();
    client.commit("/p", &request, put);
    assert!(done(&w, &cell).ok);
    assert_eq!(lines(&log).len(), 3);
}

fn texts_of(w: &World, client: &GitClient, request: &FileTextsRequest) -> FileTexts {
    let (cell, put) = slot::<FileTexts>();
    client.file_texts("/p", request, put);
    done(w, &cell)
}

fn request(path: &str) -> FileTextsRequest {
    FileTextsRequest {
        path: path.to_string(),
        ..FileTextsRequest::default()
    }
}

#[test]
fn the_texts_of_a_changed_file() {
    let (w, client, log) = rig(vec![
        (
            "cat-file blob HEAD:src/a.txt",
            output(0, "stary żółw\n".as_bytes()),
        ),
        (
            "cat-file blob HEAD:stara.txt",
            output(0, "przed zmianą nazwy\n".as_bytes()),
        ),
        ("cat-file blob HEAD:binarny.bin", output(0, b"\0\x01\x02")),
        ("cat-file blob HEAD:usuniety.txt", output(0, b"byl\n")),
    ]);
    w.fs.write("/p/src/a.txt", "nowy żółw\n".as_bytes());
    w.fs.write("/p/nowa.txt", b"po zmianie nazwy\n");
    w.fs.write("/p/binarny.bin", b"\0\x01\x03");
    w.fs.write("/p/tylko-nowy.txt", b"nowy\n");
    let t = texts_of(&w, &client, &request("src/a.txt"));
    assert!(t.ok, "{}", t.error);
    assert_eq!(
        (t.old_text.as_str(), t.new_text.as_str()),
        ("stary żółw\n", "nowy żółw\n")
    );
    assert!(t.old_exists && t.new_exists && !t.binary && !t.too_large);
    let command = log.lock().unwrap()[0].clone();
    assert!(
        command
            .args
            .ends_with(&strings(&["cat-file", "blob", "HEAD:src/a.txt"]))
    );
    assert_eq!(
        env_of(&command, "GIT_OPTIONAL_LOCKS"),
        Some(Some("0".to_string()))
    );
    // A rename: the old text from the old path.
    let t = texts_of(
        &w,
        &client,
        &FileTextsRequest {
            old_path: "stara.txt".to_string(),
            ..request("nowa.txt")
        },
    );
    assert_eq!(
        (t.old_text.as_str(), t.new_text.as_str()),
        ("przed zmianą nazwy\n", "po zmianie nazwy\n")
    );
    // A new file (not in the base); a deleted one (not in the work tree).
    let t = texts_of(&w, &client, &request("tylko-nowy.txt"));
    assert!(t.ok && !t.old_exists && t.new_exists);
    assert_eq!((t.old_text.as_str(), t.new_text.as_str()), ("", "nowy\n"));
    let t = texts_of(&w, &client, &request("usuniety.txt"));
    assert!(t.ok && t.old_exists && !t.new_exists);
    assert_eq!((t.old_text.as_str(), t.new_text.as_str()), ("byl\n", ""));
    // A binary file: no texts.
    let t = texts_of(&w, &client, &request("binarny.bin"));
    assert!(t.ok && t.binary);
    assert_eq!((t.old_text.as_str(), t.new_text.as_str()), ("", ""));
    // Nothing to compare with: all new, git not asked.
    let before = log.lock().unwrap().len();
    let t = texts_of(
        &w,
        &client,
        &FileTextsRequest {
            base: String::new(),
            ..request("tylko-nowy.txt")
        },
    );
    assert!(t.ok && !t.old_exists);
    assert_eq!(t.new_text, "nowy\n");
    assert_eq!(log.lock().unwrap().len(), before);
}

#[test]
fn the_texts_of_a_file_in_two_revisions() {
    let (w, client, log) = rig(vec![
        ("cat-file blob abc123:f.txt", output(0, b"a\n")),
        ("cat-file blob def456:f.txt", output(0, b"b\n")),
        ("cat-file blob abc123:g.txt", output(0, b"g\n")),
    ]);
    let both = FileTextsRequest {
        base: "abc123".to_string(),
        target: "def456".to_string(),
        ..request("f.txt")
    };
    let t = texts_of(&w, &client, &both);
    assert!(t.ok);
    assert_eq!((t.old_text.as_str(), t.new_text.as_str()), ("a\n", "b\n"));
    assert!(t.old_exists && t.new_exists);
    // Not there in the target: deleted. No base: all new.
    let t = texts_of(
        &w,
        &client,
        &FileTextsRequest {
            path: "g.txt".to_string(),
            ..both.clone()
        },
    );
    assert!(t.old_exists && !t.new_exists);
    assert_eq!(t.old_text, "g\n");
    let t = texts_of(
        &w,
        &client,
        &FileTextsRequest {
            base: String::new(),
            ..both
        },
    );
    assert!(!t.old_exists && t.new_exists);
    assert_eq!((t.old_text.as_str(), t.new_text.as_str()), ("", "b\n"));
    assert_eq!(lines(&log).len(), 5);
}

#[test]
fn texts_too_large_and_texts_refused() {
    let big = vec![b'x'; MAX_TEXT_BYTES_OF_A_DIFF + 1];
    let (w, client, _) = rig(vec![("cat-file blob HEAD:duzy.txt", output(0, &big))]);
    let t = texts_of(&w, &client, &request("duzy.txt"));
    assert!(t.ok && t.too_large && t.old_exists);
    assert_eq!((t.old_text.as_str(), t.new_text.as_str()), ("", ""));
    // A work tree file over the limit.
    let (w, client, _) = rig(vec![("cat-file blob HEAD:wielki.txt", output(0, b"x"))]);
    w.fs.write("/p/wielki.txt", &big);
    let t = texts_of(&w, &client, &request("wielki.txt"));
    assert!(t.ok && t.too_large && t.new_exists);
    // Paths and revisions that are not.
    let t = texts_of(&w, &client, &request("../x"));
    assert!(!t.ok);
    assert_eq!(t.error, "Not a path inside the repository: ../x");
    let t = texts_of(
        &w,
        &client,
        &FileTextsRequest {
            base: "--output=x".to_string(),
            ..request("a.txt")
        },
    );
    assert!(!t.ok);
    assert!(t.error.starts_with("Not a revision: --output=x"));
}

#[test]
fn checkpoints_and_changes_and_drop() {
    let id = GitClient::new_checkpoint_id();
    assert!(brulion_gitcli::is_valid_checkpoint_id(&id));
    assert_eq!(
        GitClient::checkpoint_ref(&id),
        format!("refs/brulion/checkpoints/{id}")
    );
    let tree = "1111111111111111111111111111111111111111";
    let (w, client, log) = rig(vec![
        (
            "rev-parse --path-format=absolute --git-path index",
            output(0, b"/p/.git/index\n"),
        ),
        ("add -A", output(0, b"")),
        ("write-tree", output(0, format!("{tree}\n").as_bytes())),
        ("commit-tree", output(0, format!("{OID1}\n").as_bytes())),
        ("update-ref", output(0, b"")),
        (
            "for-each-ref --format=%(refname)",
            output(0, format!("refs/brulion/checkpoints/{id}\n").as_bytes()),
        ),
    ]);
    w.fs.write("/p/.git/index", b"DIRC");
    let (cell, put) = slot::<Outcome>();
    client.checkpoint("/p", &id, put);
    let o = done(&w, &cell);
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.value, OID1);
    let cmds = log.lock().unwrap().clone();
    assert!(
        cmds.iter()
            .any(|c| c.args.contains(&"write-tree".to_string()))
    );
    assert!(cmds.iter().any(|c| {
        c.args.contains(&"update-ref".to_string())
            && c.args.contains(&GitClient::checkpoint_ref(&id))
    }));

    let (cell, put) = slot::<CheckpointList>();
    client.checkpoints("/p", put);
    let listed = done(&w, &cell);
    assert!(listed.ok);
    assert_eq!(listed.ids, vec![id.clone()]);

    let (cell, put) = slot::<Outcome>();
    client.drop_checkpoints("/p", std::slice::from_ref(&id), put);
    let dropped = done(&w, &cell);
    assert!(dropped.ok);
    assert!(
        log.lock()
            .unwrap()
            .last()
            .unwrap()
            .stdin
            .starts_with(format!("delete refs/brulion/checkpoints/{id}\n").as_bytes())
    );

    // Invalid checkpoint ids rejected without invoking git.
    let before = log.lock().unwrap().len();
    let (cell, put) = slot::<Outcome>();
    client.checkpoint("/p", "../bad", put);
    assert!(!done(&w, &cell).ok);
    let (cell, put) = slot::<ChangesReport>();
    client.changes_since("/p", "../bad", put);
    assert!(!done(&w, &cell).ok);
    let (cell, put) = slot::<RestoreReport>();
    client.restore("/p", "../bad", put);
    assert!(!done(&w, &cell).ok);
    assert_eq!(log.lock().unwrap().len(), before);
}

#[test]
fn discard_resolve_and_hunk_and_line_actions() {
    let diff = concat!(
        "diff --git a/a.txt b/a.txt\n",
        "index 1111111..2222222 100644\n",
        "--- a/a.txt\n",
        "+++ b/a.txt\n",
        "@@ -1,2 +1,2 @@\n",
        "-old\n",
        "+new\n",
        " keep\n"
    );
    let (w, client, log) = rig(vec![
        ("ls-files -u -z", output(0, b"")),
        ("ls-tree -z --name-only", output(0, b"a.txt\0")),
        ("restore --source=HEAD", output(0, b"")),
        ("diff --no-color", output(0, diff.as_bytes())),
        ("apply --whitespace=nowarn", output(0, b"")),
        ("add -A", output(0, b"")),
    ]);
    w.fs.write("/p/a.txt", b"new\nkeep\n");
    w.fs.write("/p/new.txt", b"hello\n");
    let (cell, put) = slot::<Outcome>();
    client.discard("/p", "a.txt", "", put);
    let o = done(&w, &cell);
    assert!(o.ok, "{}", o.message);

    // Untracked file goes to trash on discard.
    let (w2, client2, _) = rig(vec![
        ("ls-files -u -z", output(0, b"")),
        ("ls-tree -z --name-only", output(0, b"")),
        ("rm --cached", output(0, b"")),
    ]);
    w2.fs.write("/p/new.txt", b"hello\n");
    let (cell, put) = slot::<Outcome>();
    client2.discard("/p", "new.txt", "", put);
    assert!(done(&w2, &cell).ok);
    assert_eq!(w2.fs.trashed(), vec!["/p/new.txt"]);

    // Resolve marked resolved refuses conflict markers.
    w.fs.write("/p/c.txt", b"<<<<<<< HEAD\na\n=======\nb\n>>>>>>> x\n");
    let (cell, put) = slot::<Outcome>();
    client.resolve("/p", "c.txt", Resolution::Resolved, put);
    let o = done(&w, &cell);
    assert!(!o.ok && o.message.contains("conflict markers"));
    w.fs.write("/p/c.txt", b"clean\n");
    let (cell, put) = slot::<Outcome>();
    client.resolve("/p", "c.txt", Resolution::Resolved, put);
    assert!(done(&w, &cell).ok);

    // Hunks and lines.
    let (cell, put) = slot::<Outcome>();
    client.apply_hunk("/p", "a.txt", HunkAction::Stage, 1, 1, put);
    assert_eq!(done(&w, &cell).message, "Staged 1 hunk(s)");
    let (cell, put) = slot::<Outcome>();
    client.apply_lines(
        "/p",
        "a.txt",
        HunkAction::Stage,
        LineRanges {
            old_first: 1,
            old_last: 1,
            new_first: 1,
            new_last: 1,
        },
        put,
    );
    assert_eq!(done(&w, &cell).message, "Staged the lines");
    let (cell, put) = slot::<Outcome>();
    client.revert_hunk(
        "/p",
        &RangeHunkRequest {
            path: "a.txt".to_string(),
            base: "HEAD~1".to_string(),
            target: "HEAD".to_string(),
            first: 1,
            last: 1,
        },
        put,
    );
    assert_eq!(done(&w, &cell).message, "Reverted 1 hunk(s)");
    let (cell, put) = slot::<Outcome>();
    client.stage_hunk_of(
        "/p",
        &RangeHunkRequest {
            path: "a.txt".to_string(),
            base: "HEAD~1".to_string(),
            target: "HEAD".to_string(),
            first: 1,
            last: 1,
        },
        put,
    );
    assert_eq!(done(&w, &cell).message, "Staged 1 hunk(s)");
    assert!(!lines(&log).is_empty());
}

#[test]
fn operations_stashes_clone_and_repository_list() {
    let stash_line = format!("stash@{{0}}\0{OID1}\01700000000\0On main: save\0");
    let repo_json = r#"[{"nameWithOwner":"ja/zolw","description":"d","url":"https://github.com/ja/zolw","sshUrl":"git@github.com:ja/zolw.git","isPrivate":false,"isFork":false,"isArchived":false,"updatedAt":"2026-11-26T12:00:00Z"}]"#;
    let (w, client, log) = rig(vec![
        ("merge --abort", output(0, b"")),
        ("rebase --continue", output(0, b"")),
        ("cherry-pick --skip", output(0, b"")),
        ("stash list", output(0, stash_line.as_bytes())),
        ("stash push", output(0, b"Saved working directory\n")),
        ("stash apply", output(0, b"")),
        ("stash drop", output(0, b"")),
        ("clone --progress", output(0, b"")),
        ("gh repo list", output(0, repo_json.as_bytes())),
    ]);
    w.fs.write("/p/.git/MERGE_HEAD", b"123\n");
    assert_eq!(client.operation_in("/p/.git"), Operation::Merge);
    assert_eq!(GitClient::operation_name(Operation::Merge), "merge");
    assert_eq!(
        GitClient::operation_from_name("cherryPick"),
        Operation::CherryPick
    );

    let (cell, put) = slot::<Outcome>();
    client.abort_operation("/p", Operation::Merge, put);
    assert_eq!(
        done(&w, &cell).message,
        "Aborted: the files are as they were before"
    );
    let (cell, put) = slot::<Outcome>();
    client.continue_operation("/p", Operation::Rebase, put);
    assert_eq!(done(&w, &cell).message, "Continued");
    let (cell, put) = slot::<Outcome>();
    client.skip_operation("/p", Operation::CherryPick, put);
    assert_eq!(
        done(&w, &cell).message,
        "Skipped: the operation goes on without that commit"
    );
    let (cell, put) = slot::<Outcome>();
    client.skip_operation("/p", Operation::Merge, put);
    assert!(!done(&w, &cell).ok);

    let (cell, put) = slot::<StashList>();
    client.stashes("/p", put);
    let list = done(&w, &cell);
    assert!(list.ok && list.stashes.len() == 1);
    assert_eq!(list.stashes[0].oid, OID1);

    let (cell, put) = slot::<Outcome>();
    client.stash_push("/p", "save", put);
    assert_eq!(done(&w, &cell).message, "Stashed the changes");
    let (cell, put) = slot::<Outcome>();
    client.stash_apply("/p", OID1, true, put);
    assert_eq!(done(&w, &cell).message, "Applied and dropped the stash");
    let (cell, put) = slot::<Outcome>();
    client.stash_drop("/p", OID1, put);
    assert_eq!(done(&w, &cell).message, "Dropped the stash");

    // Clone into a fresh target under /p.
    let (cell, put) = slot::<Outcome>();
    client.clone_repository(
        "https://github.com/ja/zolw.git",
        "/p/cloned",
        "clone-tag",
        Some(Box::new(|_| {})),
        put,
    );
    let o = done(&w, &cell);
    assert!(o.ok, "{}", o.message);
    assert_eq!(o.value, "/p/cloned");

    // Repository list through gh.
    let (cell, put) = slot::<HostedRepositoryList>();
    client.repository_list(20, put);
    let repos = done(&w, &cell);
    assert!(repos.ok && repos.repositories.len() == 1);
    assert_eq!(repos.repositories[0].name_with_owner, "ja/zolw");
    assert!(!lines(&log).is_empty());

    // Timeouts accessors.
    client.set_local_timeout_ms(111);
    client.set_network_timeout_ms(222);
    client.set_commit_timeout_ms(333);
    client.set_clone_timeout_ms(444);
    assert_eq!(
        (
            client.local_timeout_ms(),
            client.network_timeout_ms(),
            client.commit_timeout_ms(),
            client.clone_timeout_ms()
        ),
        (111, 222, 333, 444)
    );
}
