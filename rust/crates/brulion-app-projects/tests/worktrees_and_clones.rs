//! Port of `tst_codeprojects.cpp` tests for pull request numbers, branch rows/offers, worktree
//! naming and AI branch namer, worktrees/branches/PRs/submodules/sparse checkouts, undo/restore,
//! and repository cloning (`git clone`, `gh repo list`, ssh ↔ https retry, cancellation).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use brulion_app_projects::testing::{FakeLauncher, FakeProjectsFs};
use brulion_app_projects::{
    BranchOfferKind, BranchRow, CodeProjects, CodeProjectsEvent, HostedRepoRow, Launcher,
    ProjectsFs, parse_pull_request, worktree_name,
};
use brulion_host::testing::{FakeSpawner, FixedClock};
use brulion_host::{Command, Exit, Output};

/// Strips leading `-C <dir>`, `--no-pager`, and `-c <k=v>` flags from a `git` command's args.
fn git_subcommand(cmd: &Command) -> &[String] {
    let mut i = 0;
    while i < cmd.args.len() {
        match cmd.args[i].as_str() {
            "-C" | "-c" => i += 2,
            "--no-pager" => i += 1,
            _ => break,
        }
    }
    &cmd.args[i.min(cmd.args.len())..]
}

fn ok_out(stdout: impl AsRef<[u8]>) -> Output {
    Output {
        exit: Exit::Code(0),
        stdout: stdout.as_ref().to_vec(),
        stderr: Vec::new(),
    }
}

fn fail_out(code: i32, stderr: impl AsRef<[u8]>) -> Output {
    Output {
        exit: Exit::Code(code),
        stdout: Vec::new(),
        stderr: stderr.as_ref().to_vec(),
    }
}

fn make_projects(
    runner: impl FnMut(&Command) -> Output + Send + 'static,
) -> (
    CodeProjects,
    Arc<FakeProjectsFs>,
    Rc<FixedClock>,
    Rc<FakeSpawner>,
) {
    let fs = Arc::new(FakeProjectsFs::new());
    let clock = Rc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0),
        1_796_637_600_000,
    ));
    let spawner = Rc::new(FakeSpawner::new(runner));
    let launcher = Rc::new(FakeLauncher::new());
    let projects = CodeProjects::new(
        fs.clone(),
        clock.clone(),
        spawner.clone(),
        Some(launcher as Rc<dyn Launcher>),
    );
    (projects, fs, clock, spawner)
}

fn drain(projects: &CodeProjects, spawner: &FakeSpawner) {
    for _ in 0..32 {
        let ran = spawner.run_pending();
        let polled = projects.poll();
        if ran == 0 && polled == 0 {
            break;
        }
    }
}

#[test]
fn pull_request_number_rows() {
    let rows: &[(&str, i32)] = &[
        ("123", 123),
        (" #42 ", 42),
        ("https://github.com/org/repo/pull/7", 7),
        ("https://github.com/org/repo/pull/7/files#diff-1", 7),
        ("http://git.example/a/b/pull/99?w=1", 99),
        ("0", 0),
        ("#0", 0),
        ("1234567890", 0),
        ("https://github.com/org/repo/issues/7", 0),
        ("pr-7", 0),
        ("", 0),
    ];
    for &(input, expected) in rows {
        assert_eq!(parse_pull_request(input), expected, "input = {input:?}");
    }
}

#[test]
fn branch_rows_and_offers() {
    let (projects, _, _, _) = make_projects(|_| ok_out(""));
    let project_folder = "/home/ala/brulion";
    let branches = vec![
        BranchRow {
            name: "main".to_owned(),
            remote: false,
            current: true,
            is_default: true,
            worktree: project_folder.to_owned(),
            upstream: "origin/main".to_owned(),
            ahead: 2,
            behind: 0,
        },
        BranchRow {
            name: "feature/żółw".to_owned(),
            remote: false,
            current: false,
            is_default: false,
            worktree: "/tmp/wt/zolw".to_owned(),
            upstream: String::new(),
            ahead: 0,
            behind: 1,
        },
        BranchRow {
            name: "origin/dev".to_owned(),
            remote: true,
            current: false,
            is_default: false,
            worktree: String::new(),
            upstream: String::new(),
            ahead: 0,
            behind: 0,
        },
        BranchRow {
            name: "other".to_owned(),
            remote: false,
            current: false,
            is_default: false,
            worktree: project_folder.to_owned(),
            upstream: String::new(),
            ahead: 0,
            behind: 0,
        },
    ];

    let items = projects.branch_items(&branches, project_folder);
    assert_eq!(items.len(), 4);
    assert_eq!(items[0].title, "main");
    assert_eq!(items[0].icon, "git-branch");
    assert!(items[0].subtitle.contains("current"));
    assert!(items[0].subtitle.contains("default"));
    assert!(items[0].subtitle.contains("↑2"));
    assert!(!items[0].subtitle.contains("project's folder"));

    assert_eq!(items[1].title, "feature/żółw");
    assert!(items[1].subtitle.contains("zolw"));
    assert!(items[1].subtitle.contains("↓1"));

    assert_eq!(items[2].title, "origin/dev");
    assert_eq!(items[2].icon, "globe");
    assert!(items[2].subtitle.contains("remote"));

    assert_eq!(items[3].title, "other");
    assert!(items[3].subtitle.contains("project's folder"));

    assert!(projects.has_branch(&branches, "main"));
    assert!(projects.has_branch(&branches, "dev"));
    assert!(projects.has_branch(&branches, "feature/żółw"));
    assert!(!projects.has_branch(&branches, "missing"));

    // Offers: empty, PR number, PR URL, existing local, existing remote, new valid, invalid, !can_create.
    assert!(projects.branch_offers("   ", &branches, true).is_empty());

    let pr = projects.branch_offers("#42", &branches, false);
    assert_eq!(pr.len(), 1);
    assert_eq!(pr[0].kind, BranchOfferKind::PullRequest);
    assert_eq!(pr[0].number, 42);
    assert!(pr[0].title.contains("#42"));

    let pr_url =
        projects.branch_offers("https://github.com/org/repo/pull/7/files", &branches, true);
    assert_eq!(pr_url.len(), 1);
    assert_eq!(pr_url[0].kind, BranchOfferKind::PullRequest);
    assert_eq!(pr_url[0].number, 7);

    assert!(projects.branch_offers("main", &branches, true).is_empty());
    assert!(projects.branch_offers("dev", &branches, true).is_empty());
    assert!(
        projects
            .branch_offers("feature/new", &branches, false)
            .is_empty()
    );
    assert!(
        projects
            .branch_offers("bad..name", &branches, true)
            .is_empty()
    );

    let create = projects.branch_offers("feature/nowa-gałąź", &branches, true);
    assert_eq!(create.len(), 1);
    assert_eq!(create[0].kind, BranchOfferKind::Create);
    assert_eq!(create[0].name, "feature/nowa-gałąź");
    assert!(create[0].title.contains("feature/nowa-gałąź"));
}

#[test]
fn worktree_name_rows() {
    let rows: &[(&str, &str, &str, &str)] = &[
        ("fix-scroll", "Napraw przewijanie", "brulion/", "fix-scroll"),
        (
            "  `fix-scroll` \n",
            "Napraw przewijanie",
            "brulion/",
            "fix-scroll",
        ),
        (
            "Zażółć gęślą jaźń",
            "fallback",
            "brulion/",
            "zazolc-gesla-jazn",
        ),
        (
            "I would call it the cart fix, because it fixes the total of the cart for all",
            "Napraw przewijanie",
            "brulion/",
            "napraw-przewijanie",
        ),
        (
            "fix-the-total-of-the-cart-for-returning-customers-now",
            "Popraw liczenie sumy w koszyku",
            "brulion/",
            "fix-the-total-of-the-cart-for-returning-c",
        ),
        (
            "修复购物车",
            "Napraw przewijanie",
            "brulion/",
            "napraw-przewijanie",
        ),
        (
            "fix-cart",
            "Napraw przewijanie",
            "zły..prefiks/",
            "napraw-przewijanie",
        ),
        ("", "Napraw przewijanie", "brulion/", "napraw-przewijanie"),
        (
            "...",
            "Napraw przewijanie",
            "brulion/",
            "napraw-przewijanie",
        ),
        (
            "Branch: dark-theme",
            "Ciemny motyw",
            "brulion/",
            "dark-theme",
        ),
        ("brulion/fix-scroll", "x", "brulion/", "fix-scroll"),
        ("foo..bar", "Poprawka", "brulion/", "foo-bar"),
        ("fix-scroll", "x", "", "fix-scroll"),
    ];
    for &(answer, title, prefix, expected) in rows {
        assert_eq!(
            worktree_name(answer, title, prefix, false),
            expected,
            "answer={answer:?}"
        );
    }

    // Semantic branch naming keeps conventional prefix.
    assert_eq!(
        worktree_name("feat/dark-mode", "Ciemny motyw", "brulion/", true),
        "feat/dark-mode"
    );
    assert_eq!(
        worktree_name("fix/zażółć", "x", "brulion/", true),
        "fix/zazolc"
    );
}

#[test]
fn worktree_named_by_ai() {
    let existing_branches = Arc::new(Mutex::new(vec!["main".to_owned()]));
    let branches_for_git = Arc::clone(&existing_branches);
    let (projects, fs, clock, spawner) = make_projects(move |cmd| {
        let sub = git_subcommand(cmd);
        match sub.first().map(String::as_str) {
            Some("for-each-ref") => {
                let list = branches_for_git.lock().unwrap().join("\n");
                ok_out(list)
            }
            Some("worktree") if sub.get(1).map(String::as_str) == Some("add") => {
                // Create the branch in our fake list.
                if let Some(pos) = sub.iter().position(|a| a == "-b")
                    && let Some(branch) = sub.get(pos + 1)
                {
                    branches_for_git.lock().unwrap().push(branch.clone());
                }
                ok_out("")
            }
            _ => ok_out(""),
        }
    });

    let repo = "/tmp/repo";
    let wt_root = "/tmp/wt";
    fs.mkdir(repo);
    projects.set_worktrees_root(wt_root);
    projects.set_programs("git", "");
    let id = projects.add(repo);
    assert!(!id.is_empty());

    // 1. Async AI namer answers with a valid name; folder & branch use it.
    type PendingReply = Rc<RefCell<Option<Box<dyn FnOnce(String)>>>>;
    let pending_reply: PendingReply = Rc::new(RefCell::new(None));
    let stopped = Rc::new(Cell::new(0usize));
    {
        let pending = Rc::clone(&pending_reply);
        let stopped = Rc::clone(&stopped);
        projects.set_branch_namer(Some(Box::new(move |_title, done| {
            *pending.borrow_mut() = Some(done);
            let s = Rc::clone(&stopped);
            Some(Box::new(move || s.set(s.get() + 1)))
        })));
    }
    assert!(projects.create_worktree(&id, "Długi polski tytuł", ""));
    assert!(
        projects
            .take_events()
            .iter()
            .all(|e| !matches!(e, CodeProjectsEvent::WorktreeCreated { .. }))
    );
    let reply = pending_reply.borrow_mut().take().unwrap();
    reply("fix-scroll".to_owned());
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { branch, folder, error, .. }
            if branch == "brulion/fix-scroll" && folder.ends_with("/fix-scroll") && error.is_empty()
    )));
    assert_eq!(stopped.get(), 0);

    // 2. Duplicate AI answer gets `-2` suffix.
    assert!(projects.create_worktree(&id, "Drugi wątek", ""));
    pending_reply.borrow_mut().take().unwrap()("fix-scroll".to_owned());
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { branch, folder, error, .. }
            if branch == "brulion/fix-scroll-2" && folder.ends_with("/fix-scroll-2") && error.is_empty()
    )));

    // 3. Timeout cancels the namer and falls back to the title slug; late answer is ignored.
    projects.set_branch_name_timeout(500);
    assert!(projects.create_worktree(&id, "Zażółć gęślą", ""));
    let late = pending_reply.borrow_mut().take().unwrap();
    clock.advance(600);
    projects.fire_namer_timeouts();
    assert_eq!(stopped.get(), 1);
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { branch, error, .. }
            if branch == "brulion/zazolc-gesla" && error.is_empty()
    )));
    // Late answer after timeout must do nothing.
    late("late-answer".to_owned());
    drain(&projects, &spawner);
    assert!(projects.take_events().is_empty());

    // 4. Synchronous empty answer does not invoke stop.
    let sync_stopped = Rc::new(Cell::new(false));
    {
        let sync_stopped = Rc::clone(&sync_stopped);
        projects.set_branch_namer(Some(Box::new(move |_title, done| {
            done(String::new());
            let s = Rc::clone(&sync_stopped);
            Some(Box::new(move || s.set(true)))
        })));
    }
    assert!(projects.create_worktree(&id, "Poprawka okna", ""));
    clock.advance(1000);
    projects.fire_namer_timeouts();
    assert!(!sync_stopped.get());
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { branch, error, .. }
            if branch == "brulion/poprawka-okna" && error.is_empty()
    )));

    // 5. Semantic branches + branch_instructions persistence, and folder replaces `/` with `-`.
    let stored = Rc::new(RefCell::new(Vec::<u8>::new()));
    {
        let s1 = Rc::clone(&stored);
        let s2 = Rc::clone(&stored);
        projects.set_storage(
            move || s1.borrow().clone(),
            move |b| *s2.borrow_mut() = b.to_vec(),
        );
    }
    let id = projects.add(repo);
    assert!(!id.is_empty());
    projects.set_semantic_branches(true);
    projects.set_branch_instructions("Use Polish domain terms");
    assert!(projects.semantic_branches());
    assert_eq!(projects.branch_instructions(), "Use Polish domain terms");

    projects.set_branch_namer(Some(Box::new(|_title, done| {
        done("feat/dark-mode".to_owned());
        None
    })));
    assert!(projects.create_worktree(&id, "Ciemny motyw", ""));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { branch, folder, error, .. }
            if branch == "brulion/feat/dark-mode"
                && folder.ends_with("/feat-dark-mode")
                && error.is_empty()
    )));

    // Reload into a fresh instance to verify semantic_branches & branch_instructions persisted.
    let (reloaded, fs2, _, _) = make_projects(|_| ok_out(""));
    fs2.mkdir(repo);
    let s3 = Rc::clone(&stored);
    reloaded.set_storage(move || s3.borrow().clone(), |_| {});
    assert!(reloaded.semantic_branches());
    assert_eq!(reloaded.branch_instructions(), "Use Polish domain terms");
}

#[test]
fn worktrees_branches_prs_and_undo() {
    let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
    let dirty_repo = Arc::new(Mutex::new(false));
    let dirty_wt = Arc::new(Mutex::new(false));
    let remote_branches = Arc::new(Mutex::new(vec!["origin/feature".to_owned()]));
    let local_branches = Arc::new(Mutex::new(vec![
        "main".to_owned(),
        "brulion/zadanie".to_owned(),
    ]));

    let calls_g = Arc::clone(&calls);
    let dirty_repo_g = Arc::clone(&dirty_repo);
    let dirty_wt_g = Arc::clone(&dirty_wt);
    let remote_g = Arc::clone(&remote_branches);
    let local_g = Arc::clone(&local_branches);

    let (projects, fs, _, spawner) = make_projects(move |cmd| {
        let sub = git_subcommand(cmd);
        calls_g.lock().unwrap().push(sub.to_vec());
        match sub.first().map(String::as_str) {
            Some("for-each-ref") => ok_out(local_g.lock().unwrap().join("\n")),
            Some("show-ref") => {
                let target = sub.last().map(String::as_str).unwrap_or("");
                if let Some(rem) = target.strip_prefix("refs/remotes/") {
                    if remote_g.lock().unwrap().iter().any(|r| r == rem) {
                        return ok_out("");
                    }
                    return fail_out(1, "");
                }
                if let Some(loc) = target.strip_prefix("refs/heads/") {
                    if local_g.lock().unwrap().iter().any(|l| l == loc) {
                        return ok_out("");
                    }
                    return fail_out(1, "");
                }
                fail_out(1, "")
            }
            Some("fetch") => {
                if sub.iter().any(|a| a.contains("pull/999/")) {
                    return fail_out(128, "fatal: couldn't find remote ref pull/999/head");
                }
                ok_out("")
            }
            Some("worktree") => match sub.get(1).map(String::as_str) {
                Some("add") => ok_out(""),
                Some("list") => ok_out(
                    "worktree /tmp/proj\0HEAD aaaa1111\0branch refs/heads/main\0\0\
                     worktree /tmp/wt/proj/zadanie-2\0HEAD bbbb2222\0branch refs/heads/brulion/zadanie-2\0\0",
                ),
                Some("remove") => {
                    let forced = sub.iter().any(|a| a == "--force");
                    if *dirty_wt_g.lock().unwrap() && !forced {
                        fail_out(
                            128,
                            "fatal: '/tmp/wt/proj/zadanie-2' contains modified or untracked files, use --force to delete it",
                        )
                    } else {
                        ok_out("")
                    }
                }
                Some("prune") => ok_out(""),
                _ => ok_out(""),
            },
            Some("symbolic-ref") => ok_out("origin/main\n"),
            Some("branch") if sub.iter().any(|a| a == "--show-current") => {
                ok_out("brulion/pr-12\n")
            }
            Some("branch") => {
                // 7 NUL-separated fields per record
                let mut out = Vec::new();
                out.extend_from_slice(
                    b"refs/heads/main\0aaa\0origin/main\0ahead 1\0*\0/tmp/proj\0\0\n",
                );
                out.extend_from_slice(b"refs/remotes/origin/feature\0bbb\0\0\0 \0\0\0\n");
                ok_out(out)
            }
            Some("switch") => ok_out(""),
            Some("remote") => ok_out("origin\n"),
            Some("status") => {
                let is_proj = cmd.working_dir == "/tmp/proj";
                if is_proj && *dirty_repo_g.lock().unwrap() {
                    ok_out(
                        "# branch.head main\01 .M N... 100644 100644 100644 aaaa1111 bbbb2222 src/main.rs\0",
                    )
                } else if !is_proj && *dirty_wt_g.lock().unwrap() {
                    ok_out("# branch.head brulion/zadanie-2\0? nowy.txt\0")
                } else {
                    ok_out("# branch.head main\0? untracked.txt\0")
                }
            }
            Some("diff") => ok_out(""),
            _ => ok_out(""),
        }
    });

    let repo = "/tmp/proj";
    let wt_root = "/tmp/wt";
    fs.mkdir(repo);
    projects.set_worktrees_root(wt_root);
    projects.set_programs("git", "");
    let id = projects.add(repo);

    // 1. Branch collision bumps to `-2`.
    assert!(projects.create_worktree(&id, "Zadanie", ""));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { branch, folder, error, .. }
            if branch == "brulion/zadanie-2" && folder == "/tmp/wt/proj/zadanie-2" && error.is_empty()
    )));
    fs.mkdir("/tmp/wt/proj/zadanie-2");

    // 2. Remote base fetches `origin feature` before adding worktree.
    calls.lock().unwrap().clear();
    assert!(projects.create_worktree(&id, "Nowa funkcja", "origin/feature"));
    drain(&projects, &spawner);
    let recorded = calls.lock().unwrap().clone();
    assert!(
        recorded
            .iter()
            .any(|a| a == &["fetch", "--", "origin", "feature"])
    );
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { error, .. } if error.is_empty()
    )));

    // 3. Base starting with `-` is rejected asynchronously with an error.
    assert!(projects.create_worktree(&id, "Zła baza", "--evil"));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { folder, error, .. }
            if folder.is_empty() && error.contains("--evil")
    )));

    // 4. list_worktrees excludes the project's own root folder.
    assert!(projects.list_worktrees(&id));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreesListed { worktrees, error, .. }
            if error.is_empty()
                && worktrees.len() == 1
                && worktrees[0].folder == "/tmp/wt/proj/zadanie-2"
                && worktrees[0].exists
    )));

    // 5. list_branches returns parsed branches with origin/HEAD default marked.
    assert!(projects.list_branches(repo));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::BranchesListed { branches, error, .. }
            if error.is_empty()
                && branches.iter().any(|b| b.name == "main" && b.is_default && b.ahead == 1)
                && branches.iter().any(|b| b.name == "origin/feature" && b.remote)
    )));

    // 6. create_branch with Polish name & switch_branch on remote branch strips remote prefix.
    assert!(projects.create_branch(repo, "gałąź-ćwiczebna"));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::BranchSwitched { branch, ok, .. } if branch == "gałąź-ćwiczebna" && *ok
    )));

    assert!(projects.switch_branch(repo, "origin/feature"));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::BranchSwitched { branch, ok, .. } if branch == "feature" && *ok
    )));

    // 7. checkout_pull_request without gh: dirty repo refused; untracked-only ok; in worktree ok; missing PR errors.
    *dirty_repo.lock().unwrap() = true;
    assert!(projects.checkout_pull_request(&id, 12, false));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::PullRequestCheckedOut { number: 12, error, .. }
            if error.contains("uncommitted changes")
    )));

    *dirty_repo.lock().unwrap() = false; // only untracked.txt remains -> allowed
    assert!(projects.checkout_pull_request(&id, 12, false));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::PullRequestCheckedOut { number: 12, folder, branch, error, .. }
            if folder.is_empty() && branch == "brulion/pr-12" && error.is_empty()
    )));

    assert!(projects.checkout_pull_request(&id, 12, true));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::PullRequestCheckedOut { number: 12, folder, error, .. }
            if folder.ends_with("/pr-12") && error.is_empty()
    )));

    assert!(projects.checkout_pull_request(&id, 999, true));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::PullRequestCheckedOut { number: 999, error, .. }
            if error.contains("pull/999/head")
    )));

    // 8. check_worktree & remove_worktree (dirty refused without force, forced succeeds, root refused).
    *dirty_wt.lock().unwrap() = true;
    assert!(projects.check_worktree("/tmp/wt/proj/zadanie-2"));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeChecked { changes: 1, branch, error, .. }
            if branch == "brulion/zadanie-2" && error.is_empty()
    )));

    // Project root folder itself can never be removed.
    assert!(!projects.remove_worktree(&id, repo, true));

    assert!(projects.remove_worktree(&id, "/tmp/wt/proj/zadanie-2", false));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeRemoved { ok: false, message, .. } if message.contains("--force")
    )));

    assert!(projects.remove_worktree(&id, "/tmp/wt/proj/zadanie-2", true));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, CodeProjectsEvent::WorktreeRemoved { ok: true, .. }))
    );

    // 9. keep_undo / undo / forget_undo restores pages and worktree once.
    let restored_pages = Rc::new(RefCell::new(Vec::<String>::new()));
    let r_clone = Rc::clone(&restored_pages);
    projects.set_restorer(move |pages| {
        r_clone.borrow_mut().extend_from_slice(pages);
    });

    // Remove the fake dir so restore_worktree actually runs git worktree prune + add.
    fs.remove_dir_all("/tmp/wt/proj/zadanie-2");
    projects.keep_undo(
        1,
        vec!["AI/watek-1.md".to_owned()],
        &id,
        "/tmp/wt/proj/zadanie-2",
        "brulion/zadanie-2",
        true,
    );
    projects.undo(1);
    assert_eq!(*restored_pages.borrow(), vec!["AI/watek-1.md".to_owned()]);
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeRestored { folder, ok: true, .. }
            if folder == "/tmp/wt/proj/zadanie-2"
    )));
    // Second undo does nothing.
    restored_pages.borrow_mut().clear();
    projects.undo(1);
    assert!(restored_pages.borrow().is_empty());

    projects.keep_undo(
        2,
        vec!["AI/watek-2.md".to_owned()],
        &id,
        "/tmp/wt/proj/x",
        "brulion/x",
        false,
    );
    projects.forget_undo(2);
    projects.undo(2);
    assert!(restored_pages.borrow().is_empty());
}

#[test]
fn worktree_submodules_and_sparse() {
    let calls: Arc<Mutex<Vec<(Vec<String>, Vec<u8>)>>> = Arc::new(Mutex::new(Vec::new()));
    let fail_submodules = Arc::new(Mutex::new(false));
    let fs = Arc::new(FakeProjectsFs::new());

    let calls_g = Arc::clone(&calls);
    let fail_sub_g = Arc::clone(&fail_submodules);
    let fs_g = Arc::clone(&fs);

    let clock = Rc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0),
        1_796_637_600_000,
    ));
    let spawner = Rc::new(FakeSpawner::new(move |cmd| {
        let sub = git_subcommand(cmd);
        calls_g
            .lock()
            .unwrap()
            .push((sub.to_vec(), cmd.stdin.clone()));
        match sub.first().map(String::as_str) {
            Some("for-each-ref") => ok_out("main\n"),
            Some("worktree") if sub.get(1).map(String::as_str) == Some("add") => {
                // Simulate git creating `.gitmodules` inside the new worktree folder.
                if let Some(pos) = sub.iter().position(|a| a == "--")
                    && let Some(wt_folder) = sub.get(pos + 1)
                {
                    fs_g.write(&format!("{wt_folder}/.gitmodules"), b"[submodule \"a\"]\n");
                }
                ok_out("")
            }
            Some("submodule") => {
                if *fail_sub_g.lock().unwrap() {
                    fail_out(1, "fatal: clone of submodule failed")
                } else {
                    ok_out("")
                }
            }
            _ => ok_out(""),
        }
    }));
    let projects = CodeProjects::new(fs.clone(), clock.clone(), spawner.clone(), None);

    let repo = "/tmp/subrepo";
    fs.mkdir(repo);
    projects.set_worktrees_root("/tmp/wt");
    projects.set_programs("git", "");
    let id = projects.add(repo);

    // 1. Default mode: recursive submodule update.
    assert!(projects.create_worktree(&id, "Domyślny", ""));
    drain(&projects, &spawner);
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .any(|(a, _)| { a == &["submodule", "update", "--init", "--recursive"] })
    );
    assert!(projects.take_events().iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { error, .. } if error.is_empty()
    )));

    // 2. top-level mode: omits `--recursive`.
    fs.write(
        &format!("{repo}/t3.json"),
        br#"{"worktreeSubmodules":"top-level"}"#,
    );
    projects.poll_configs();
    projects.fire_config_timer();
    calls.lock().unwrap().clear();
    assert!(projects.create_worktree(&id, "Górny", ""));
    drain(&projects, &spawner);
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .any(|(a, _)| { a == &["submodule", "update", "--init"] })
    );
    projects.take_events();

    // 3. none mode: skips submodule update altogether.
    fs.write(
        &format!("{repo}/t3.json"),
        br#"{"worktreeSubmodules":"none"}"#,
    );
    projects.poll_configs();
    projects.fire_config_timer();
    calls.lock().unwrap().clear();
    assert!(projects.create_worktree(&id, "Brak", ""));
    drain(&projects, &spawner);
    assert!(
        !calls
            .lock()
            .unwrap()
            .iter()
            .any(|(a, _)| a.first().map(String::as_str) == Some("submodule"))
    );
    projects.take_events();

    // 4. Submodule failure emits SubmodulesFailed, while WorktreeCreated still succeeds.
    fs.write(
        &format!("{repo}/t3.json"),
        br#"{"worktreeSubmodules":"recursive"}"#,
    );
    projects.poll_configs();
    projects.fire_config_timer();
    *fail_submodules.lock().unwrap() = true;
    assert!(projects.create_worktree(&id, "Błąd modułu", ""));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { error, .. } if error.is_empty()
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::SubmodulesFailed { message, .. } if message.contains("submodule failed")
    )));
    *fail_submodules.lock().unwrap() = false;

    // 5. Sparse checkout: `.t3/sparse` triggers `--no-checkout`, `sparse-checkout set --no-cone --stdin`, `checkout`.
    fs.write(
        &format!("{repo}/t3.json"),
        br#"{"worktreeSubmodules":"none","worktreeSparsePatternsPath":".t3/sparse"}"#,
    );
    fs.write(
        &format!("{repo}/.t3/sparse"),
        b"# comment\nsrc/\nREADME.md\n",
    );
    projects.poll_configs();
    projects.fire_config_timer();
    calls.lock().unwrap().clear();
    assert!(projects.create_worktree(&id, "Rzadki", ""));
    drain(&projects, &spawner);
    let recorded = calls.lock().unwrap().clone();
    assert!(recorded.iter().any(|(a, _)| a.starts_with(&[
        "worktree".to_owned(),
        "add".to_owned(),
        "--no-checkout".to_owned()
    ])));
    assert!(recorded.iter().any(|(a, stdin)| {
        a == &["sparse-checkout", "set", "--no-cone", "--stdin"] && stdin == b"src/\nREADME.md\n"
    }));
    assert!(recorded.iter().any(|(a, _)| a == &["checkout"]));
    assert!(projects.take_events().iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { error, .. } if error.is_empty()
    )));
}

#[test]
fn pull_request_with_gh() {
    let calls: Arc<Mutex<Vec<(String, Vec<String>)>>> = Arc::new(Mutex::new(Vec::new()));
    let fail_gh_checkout = Arc::new(Mutex::new(false));
    let calls_g = Arc::clone(&calls);
    let fail_g = Arc::clone(&fail_gh_checkout);

    let (projects, fs, _, spawner) = make_projects(move |cmd| {
        if cmd.program == "gh" {
            calls_g
                .lock()
                .unwrap()
                .push(("gh".to_owned(), cmd.args.clone()));
            if cmd.args.get(1).map(String::as_str) == Some("checkout") {
                if *fail_g.lock().unwrap() {
                    return fail_out(1, "pull request not found");
                }
                return ok_out("");
            }
            if cmd.args.get(1).map(String::as_str) == Some("view") {
                return ok_out(r#"{"title":"  Popraw kalkulator — ułamki  "}"#);
            }
            return ok_out("");
        }
        let sub = git_subcommand(cmd);
        calls_g
            .lock()
            .unwrap()
            .push(("git".to_owned(), sub.to_vec()));
        match sub.first().map(String::as_str) {
            Some("for-each-ref") => ok_out("main\n"),
            Some("branch") if sub.iter().any(|a| a == "--show-current") => ok_out("fix-ulamek\n"),
            _ => ok_out(""),
        }
    });

    let repo = "/tmp/ghrepo";
    fs.mkdir(repo);
    projects.set_worktrees_root("/tmp/wt");
    projects.set_programs("git", "gh");
    let id = projects.add(repo);

    // 1. Success in a new worktree: detached worktree + `gh pr checkout 42` + `gh pr view 42 --json title`.
    assert!(projects.checkout_pull_request(&id, 42, true));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::PullRequestCheckedOut {
            number: 42,
            folder,
            branch,
            title,
            error,
            ..
        } if folder.ends_with("/pr-42")
            && branch == "fix-ulamek"
            && title == "Popraw kalkulator — ułamki"
            && error.is_empty()
    )));
    let recorded = calls.lock().unwrap().clone();
    assert!(recorded.iter().any(|(p, a)| {
        p == "git"
            && a.starts_with(&[
                "worktree".to_owned(),
                "add".to_owned(),
                "--detach".to_owned(),
            ])
    }));
    assert!(
        recorded
            .iter()
            .any(|(p, a)| p == "gh" && a == &["pr", "checkout", "42"])
    );

    // 2. When `gh pr checkout` fails, the newly created detached worktree is removed.
    calls.lock().unwrap().clear();
    *fail_gh_checkout.lock().unwrap() = true;
    assert!(projects.checkout_pull_request(&id, 77, true));
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::PullRequestCheckedOut { number: 77, folder, error, .. }
            if folder.is_empty() && error.contains("pull request not found")
    )));
    assert!(calls.lock().unwrap().iter().any(|(p, a)| {
        p == "git"
            && a.starts_with(&[
                "worktree".to_owned(),
                "remove".to_owned(),
                "--force".to_owned(),
            ])
    }));
}

#[test]
fn clone_rows_and_folders() {
    let (projects, fs, _, _) = make_projects(|_| ok_out(""));
    fs.set_home("/home/ala");

    // Source parsing & credential stripping.
    let info = projects.clone_source("https://user:secret@github.com/org/repo.git");
    assert!(info.ok);
    assert_eq!(info.name, "repo");
    assert!(!info.url.contains("secret"));
    assert_eq!(info.title, "org/repo");

    let bad = projects.clone_source("not a repo");
    assert!(!bad.ok);
    assert!(bad.title.is_empty());

    // Repository picker items with Polish description.
    let repos = vec![
        HostedRepoRow {
            name_with_owner: "ala/brulion".to_owned(),
            description: "Zażółć gęślą jaźń".to_owned(),
            is_private: true,
            is_fork: true,
            is_archived: false,
            ..HostedRepoRow::default()
        },
        HostedRepoRow {
            name_with_owner: "org/pub".to_owned(),
            description: String::new(),
            is_private: false,
            is_fork: false,
            is_archived: true,
            ..HostedRepoRow::default()
        },
    ];
    let items = projects.repository_items(&repos);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].icon, "lock");
    assert!(items[0].subtitle.contains("private"));
    assert!(items[0].subtitle.contains("fork"));
    assert!(items[0].subtitle.contains("Zażółć gęślą jaźń"));
    assert_eq!(items[1].icon, "book-open");
    assert!(items[1].subtitle.contains("archived"));

    // Offers & problems.
    assert!(projects.clone_offers("   ", &repos).is_empty());
    assert!(projects.clone_offers("ala/brulion", &repos).is_empty()); // already listed
    let offers = projects.clone_offers("org/nowe", &repos);
    assert_eq!(offers.len(), 1);
    assert!(offers[0].title.contains("org/nowe"));
    assert_eq!(offers[0].kind, "clone");

    assert!(projects.clone_problem("").is_empty());
    assert!(projects.clone_problem("org/nowe").is_empty());
    assert!(projects.clone_problem("just-a-word").is_empty());
    assert!(!projects.clone_problem("ftp://example.com/a/b").is_empty());

    // Default clones_root, custom root, collision `-2`, empty dir reused, `~/x`, `file://`, persistence.
    assert_eq!(projects.clones_root(), "/home/ala/.brulion/projects");
    let stored = Rc::new(RefCell::new(Vec::<u8>::new()));
    {
        let s1 = Rc::clone(&stored);
        let s2 = Rc::clone(&stored);
        projects.set_storage(
            move || s1.borrow().clone(),
            move |b| *s2.borrow_mut() = b.to_vec(),
        );
    }
    projects.set_clones_root("/home/ala/kod");
    assert_eq!(projects.clones_root(), "/home/ala/kod");
    assert_eq!(projects.clone_folder("org/apka", ""), "/home/ala/kod/apka");

    // Non-empty dir causes `-2` suffix; empty dir is reused.
    fs.write("/home/ala/kod/apka/README.md", b"hi");
    assert_eq!(
        projects.clone_folder("org/apka", ""),
        "/home/ala/kod/apka-2"
    );
    fs.mkdir("/home/ala/kod/apka-2");
    assert_eq!(
        projects.clone_folder("org/apka", ""),
        "/home/ala/kod/apka-2"
    );

    // Parent directory already named after repo and empty is reused directly.
    fs.mkdir("/tmp/wybrane/apka");
    assert_eq!(
        projects.clone_folder("org/apka", "file:///tmp/wybrane/apka"),
        "/tmp/wybrane/apka"
    );
    assert_eq!(projects.clean_folder("~/projekty"), "/home/ala/projekty");

    // Persisted clones_root reloads.
    let (reloaded, _, _, _) = make_projects(|_| ok_out(""));
    let s3 = Rc::clone(&stored);
    reloaded.set_storage(move || s3.borrow().clone(), |_| {});
    assert_eq!(reloaded.clones_root(), "/home/ala/kod");
}

#[test]
fn clone_repository_retry_dismiss_progress_and_repo_list() {
    let fail_next = Arc::new(Mutex::new(false));
    let fs = Arc::new(FakeProjectsFs::new());
    let fail_g = Arc::clone(&fail_next);
    let fs_g = Arc::clone(&fs);

    let clock = Rc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0),
        1_796_637_600_000,
    ));
    let spawner = Rc::new(FakeSpawner::new(move |cmd| {
        if cmd.program == "gh" {
            return ok_out(
                r#"[{"nameWithOwner":"ala/zrodlo","description":"Projekt — źródło","url":"https://github.com/ala/zrodlo","sshUrl":"git@github.com:ala/zrodlo.git","isPrivate":false,"isFork":false,"isArchived":false,"updatedAt":"2026-12-01T10:00:00Z"}]"#,
            );
        }
        let sub = git_subcommand(cmd);
        if sub.first().map(String::as_str) == Some("clone") {
            let dest = sub.last().cloned().unwrap_or_default();
            fs_g.write(&format!("{dest}/plik.txt"), b"partial");
            if *fail_g.lock().unwrap() {
                return fail_out(128, "fatal: repository not found");
            }
            return ok_out("");
        }
        ok_out("")
    }));
    let projects = CodeProjects::new(fs.clone(), clock.clone(), spawner.clone(), None);
    projects.set_programs("git", "gh");

    // 1. Successful clone with Polish folder name; duplicate while running refused; progress debounced.
    let dest = "/tmp/klony/źródło";
    assert_eq!(projects.clone_repository("ala/zrodlo", dest), "");
    assert_eq!(projects.clones().len(), 1);
    assert_eq!(projects.clones()[0].phase, "running");
    assert!(!projects.clone_repository("ala/zrodlo", dest).is_empty());

    projects.report_clone_stderr(dest, "Receiving objects:  45% (9/20), 12.4 MiB | 3.1 MiB/s");
    assert!(projects.clone_timer_active());
    projects.take_events();
    projects.fire_clone_timer();
    assert!(!projects.clone_timer_active());
    assert!(
        projects
            .take_events()
            .contains(&CodeProjectsEvent::ClonesChanged)
    );
    let row = projects.clone_of(dest).unwrap();
    assert_eq!(row.percent, 45);
    assert!(row.status.contains("45%"));

    drain(&projects, &spawner);
    assert!(projects.clones().is_empty());
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::Cloned { folder, project, error, cancelled: false }
            if folder == dest && !project.is_empty() && error.is_empty()
    )));
    assert!(projects.contains("zrodlo") || !projects.projects().is_empty());

    // 2. Failing clone leaves failed row and removes partial directory; retry succeeds; dismiss works.
    let dest2 = "/tmp/klony/blad";
    *fail_next.lock().unwrap() = true;
    assert_eq!(projects.clone_repository("ala/blad", dest2), "");
    drain(&projects, &spawner);
    assert!(!fs.exists(dest2)); // cleaned up on failure
    let row = projects.clone_of(dest2).unwrap();
    assert_eq!(row.phase, "failed");
    assert!(row.error.contains("repository not found"));

    // Retry while still failing -> stays failed, then dismiss removes it.
    assert!(projects.retry_clone(dest2));
    drain(&projects, &spawner);
    assert_eq!(projects.clones().len(), 1);
    projects.dismiss_clone(dest2);
    assert!(projects.clones().is_empty());

    // 3. list_repositories parses gh JSON and caches known_repositories.
    assert!(projects.list_repositories());
    drain(&projects, &spawner);
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::RepositoriesListed { repositories, error }
            if error.is_empty()
                && repositories.len() == 1
                && repositories[0].name_with_owner == "ala/zrodlo"
                && repositories[0].description == "Projekt — źródło"
    )));
    assert_eq!(projects.known_repositories().len(), 1);
}

#[test]
fn clone_cancelled_and_retried_over_https() {
    let urls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let fs = Arc::new(FakeProjectsFs::new());
    let urls_g = Arc::clone(&urls);
    let fs_g = Arc::clone(&fs);

    let clock = Rc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0),
        1_796_637_600_000,
    ));
    let spawner = Rc::new(FakeSpawner::new(move |cmd| {
        let sub = git_subcommand(cmd);
        if sub.first().map(String::as_str) == Some("clone") {
            let url = sub.get(3).cloned().unwrap_or_default();
            let dest = sub.get(4).cloned().unwrap_or_default();
            urls_g.lock().unwrap().push(url.clone());
            if url.starts_with("git@") {
                fs_g.write(&format!("{dest}/partial"), b"x");
                return fail_out(128, "git@github.com: Permission denied (publickey).");
            }
            fs_g.mkdir(&dest);
            return ok_out("");
        }
        ok_out("")
    }));
    let projects = CodeProjects::new(fs.clone(), clock.clone(), spawner.clone(), None);
    projects.set_programs("git", "");

    // 1. Cancelling a running clone kills it, removes the row, and emits cancelled Cloned event.
    let cancel_dir = "/tmp/klony/przerwany";
    assert_eq!(
        projects.clone_repository("git@github.com:org/stop.git", cancel_dir),
        ""
    );
    assert_eq!(projects.clones().len(), 1);
    projects.cancel_clone(cancel_dir);
    drain(&projects, &spawner);
    assert!(projects.clones().is_empty());
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::Cloned { folder, cancelled: true, .. } if folder == cancel_dir
    )));

    // 2. SSH auth failure automatically retries over HTTPS and succeeds.
    urls.lock().unwrap().clear();
    let retry_dir = "/tmp/klony/ssh-na-https";
    assert_eq!(
        projects.clone_repository("git@github.com:org/auto.git", retry_dir),
        ""
    );
    drain(&projects, &spawner);
    let tried = urls.lock().unwrap().clone();
    assert_eq!(
        tried,
        vec![
            "git@github.com:org/auto.git".to_owned(),
            "https://github.com/org/auto.git".to_owned(),
        ]
    );
    let ev = projects.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::Cloned { folder, project, error, cancelled: false }
            if folder == retry_dir && !project.is_empty() && error.is_empty()
    )));
}
