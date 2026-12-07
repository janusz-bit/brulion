//! Port of `tst_remoteprojects.cpp` plus full tests for `RemoteProjects` (HTTP git actions,
//! changes/diff, errors, storage, `CodeProjects` forwarding) and `CodeThreads` (settling,
//! snoozing, scratch promotion, auto-settling, and worktree tidying).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use brulion_app_projects::testing::{FakeLauncher, FakeProjectsFs, FakeThreadsHost};
use brulion_app_projects::{
    CodeProjects, CodeProjectsEvent, CodeThreads, CodeThreadsEvent, Computer,
    DEFAULT_AUTO_SETTLE_DAYS, Launcher, RemoteProjects, RemoteProjectsEvent, SCRATCH_ID,
};
use brulion_host::testing::{FakeHttp, FakeSpawner, FixedClock};
use brulion_host::{Command, Exit, Header, Http, HttpError, HttpResponse, Output};

fn json_ok(status: u16, body: &str) -> Result<HttpResponse, HttpError> {
    Ok(HttpResponse {
        status,
        headers: vec![Header::new("Content-Type", "application/json")],
        body: body.as_bytes().to_vec(),
    })
}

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
fn same_id_on_two_computers() {
    // Exact port of `tst_remoteprojects.cpp::sameIdOnTwoComputers`.
    let nixos_requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let laptop_requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let nix_g = Arc::clone(&nixos_requests);
    let lap_g = Arc::clone(&laptop_requests);

    let http = Rc::new(FakeHttp::new(move |req| {
        let path = req
            .url
            .split_once("://")
            .and_then(|(_, rest)| rest.find('/').map(|i| &rest[i..]))
            .unwrap_or("");
        if req.url.starts_with("http://nixos.local:7001/") {
            nix_g.lock().unwrap().push(path.to_owned());
            if path == "/acp/v1/projects" {
                return json_ok(
                    200,
                    r#"{"projects":[{"id":"brulion","name":"Brulion","path":"/home/ala/src/brulion"}]}"#,
                );
            }
            if path == "/acp/v1/projects/brulion/branches" {
                return json_ok(
                    200,
                    r#"{"branches":[{"name":"main","remote":false,"current":true,"isDefault":true}]}"#,
                );
            }
            if path == "/acp/v1/projects/brulion/worktrees" {
                return json_ok(
                    201,
                    r#"{"folder":"/home/ala/.brulion/worktrees/brulion/naprawa","branch":"brulion/naprawa"}"#,
                );
            }
        }
        if req.url.starts_with("http://laptop.local:7002/") {
            lap_g.lock().unwrap().push(path.to_owned());
            if path == "/acp/v1/projects" {
                return json_ok(
                    200,
                    r#"{"projects":[{"id":"brulion","name":"Brulion","path":"/Users/ala/brulion"}]}"#,
                );
            }
            if path == "/acp/v1/projects/brulion/branches" {
                return json_ok(
                    200,
                    r#"{"branches":[{"name":"dev","remote":false,"current":true,"isDefault":false}]}"#,
                );
            }
            if path == "/acp/v1/projects/brulion/worktrees" {
                return json_ok(
                    201,
                    r#"{"folder":"/Users/ala/.brulion/worktrees/brulion/zadanie","branch":"brulion/zadanie"}"#,
                );
            }
        }
        json_ok(
            404,
            r#"{"error":{"code":"not_found","message":"not found"}}"#,
        )
    }));

    let remote = RemoteProjects::new();
    remote.set_http(Some(http.clone() as Rc<dyn Http>));
    remote.set_computers(&[
        Computer {
            url: "http://nixos.local:7001".to_owned(),
            token: "tok-nix".to_owned(),
            host: "nixos".to_owned(),
        },
        Computer {
            url: "http://laptop.local:7002".to_owned(),
            token: "tok-lap".to_owned(),
            host: "Laptop Ali".to_owned(),
        },
    ]);
    assert!(remote.loading());
    assert_eq!(http.run_pending(), 2);
    assert!(!remote.loading());
    assert!(remote.unreachable().is_empty());

    let list = remote.projects();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "brulion");
    assert_eq!(list[0].remote_id, "brulion");
    assert_eq!(list[0].host, "nixos");
    assert_eq!(list[1].id, "brulion~laptop-ali");
    assert_eq!(list[1].remote_id, "brulion");
    assert_eq!(list[1].host, "Laptop Ali");

    assert_eq!(remote.id_on("nixos", "brulion"), "brulion");
    assert_eq!(remote.id_on("Laptop Ali", "brulion"), "brulion~laptop-ali");
    assert_eq!(remote.remote_id_of("brulion~laptop-ali"), "brulion");

    // Requests for `brulion~laptop-ali` must hit the laptop with remote_id `brulion` (not the disambiguated id).
    remote.take_events();
    assert!(remote.list_branches("brulion~laptop-ali", "/Users/ala/brulion"));
    assert!(remote.create_worktree("brulion~laptop-ali", "Zadanie", "dev"));
    assert_eq!(http.run_pending(), 2);

    let lap_paths = laptop_requests.lock().unwrap().clone();
    assert!(
        lap_paths
            .iter()
            .any(|p| p == "/acp/v1/projects/brulion/branches")
    );
    assert!(
        lap_paths
            .iter()
            .any(|p| p == "/acp/v1/projects/brulion/worktrees")
    );
    let ev = remote.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::BranchesListed { folder, branches, error }
            if folder == "/Users/ala/brulion"
                && branches.len() == 1
                && branches[0].name == "dev"
                && error.is_empty()
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::WorktreeCreated { project, folder, branch, error }
            if project == "brulion~laptop-ali"
                && folder == "/Users/ala/.brulion/worktrees/brulion/zadanie"
                && branch == "brulion/zadanie"
                && error.is_empty()
    )));

    // When this device also has a local project named `brulion`, both remote ones get `~host` suffixes.
    remote.set_taken_here(Some(Box::new(|id| id == "brulion")));
    let both = remote.projects();
    assert_eq!(both[0].id, "brulion~nixos");
    assert_eq!(both[1].id, "brulion~laptop-ali");
    assert_eq!(remote.id_on("nixos", "brulion"), "brulion~nixos");
}

#[test]
fn remote_git_changes_diff_errors_storage_and_forwarding() {
    let fail_push = Arc::new(Mutex::new(false));
    let fail_push_g = Arc::clone(&fail_push);

    let http = Rc::new(FakeHttp::new(move |req| {
        if req.url.starts_with("http://unauth.local:7003/") {
            return json_ok(
                401,
                r#"{"error":{"code":"unauthorized","message":"unauthorized"}}"#,
            );
        }
        if req.url.starts_with("http://offline.local:7004/") {
            return Err(HttpError::Network("connection refused".to_owned()));
        }
        if req.url.starts_with("http://old.local:7005/") {
            return json_ok(
                404,
                r#"{"error":{"code":"not_found","message":"not found"}}"#,
            );
        }
        if req.url.ends_with("/projects") {
            return json_ok(
                200,
                r#"{"projects":[{"id":"sklep","name":"Sklep Łódź","path":"/srv/sklep"}]}"#,
            );
        }
        if req.url.contains("/projects/sklep/changes?") {
            return json_ok(
                200,
                r#"{"changes":[{"path":"src/koszyk.rs","oldPath":"","change":"modified","additions":5,"deletions":2,"binary":false},{"path":"README.md","oldPath":"","change":"added","additions":1,"deletions":0,"binary":false}],"truncated":true}"#,
            );
        }
        if req.url.contains("/projects/sklep/diff?") {
            return json_ok(
                200,
                r#"{"path":"src/koszyk.rs","oldText":"stary","newText":"nowy — żółć","oldExists":true,"newExists":true,"binary":false,"tooLarge":false}"#,
            );
        }
        if req.url.ends_with("/projects/sklep/commit") {
            return json_ok(200, r#"{"commit":"abcdef1234567","branch":"main"}"#);
        }
        if req.url.ends_with("/projects/sklep/push") {
            if *fail_push_g.lock().unwrap() {
                return json_ok(
                    500,
                    r#"{"error":{"code":"push_failed","message":"rejected"}}"#,
                );
            }
            return json_ok(200, r#"{"branch":"main","remote":"origin"}"#);
        }
        if req.url.ends_with("/projects/sklep/pr") {
            return json_ok(
                200,
                r#"{"url":"https://github.com/ala/sklep/pull/17","number":17}"#,
            );
        }
        if req.url.ends_with("/projects/sklep/revert") {
            return json_ok(200, r#"{"restored":["a.rs","b.rs"],"removed":["c.rs"]}"#);
        }
        if req.url.ends_with("/projects/sklep/branches") {
            return json_ok(
                200,
                r#"{"branches":[{"name":"main","remote":false,"current":true,"isDefault":true}]}"#,
            );
        }
        if req.url.ends_with("/projects/sklep/worktrees") {
            return json_ok(
                201,
                r#"{"folder":"/srv/wt/sklep/koszyk","branch":"brulion/koszyk"}"#,
            );
        }
        json_ok(404, r#"{"error":"missing"}"#)
    }));

    let stored = Rc::new(RefCell::new(Vec::<u8>::new()));
    let remote = RemoteProjects::new();
    remote.set_http(Some(http.clone() as Rc<dyn Http>));
    {
        let s1 = Rc::clone(&stored);
        let s2 = Rc::clone(&stored);
        remote.set_storage(
            move || s1.borrow().clone(),
            move |b| *s2.borrow_mut() = b.to_vec(),
        );
    }

    remote.set_computers(&[
        Computer {
            url: "http://host.local:7001/".to_owned(),
            token: "t1".to_owned(),
            host: "serwer".to_owned(),
        },
        Computer {
            url: "http://unauth.local:7003".to_owned(),
            token: "t2".to_owned(),
            host: "stary-tel".to_owned(),
        },
        Computer {
            url: "http://offline.local:7004".to_owned(),
            token: "t3".to_owned(),
            host: "wyłączony".to_owned(),
        },
        Computer {
            url: "http://old.local:7005".to_owned(),
            token: "t4".to_owned(),
            host: "bez-code".to_owned(),
        },
    ]);
    http.run_pending();
    // 404 is treated as "no projects offered", not unreachable; 401 and network failure are unreachable.
    assert_eq!(remote.unreachable(), "stary-tel, wyłączony");
    assert_eq!(remote.projects().len(), 1);
    assert_eq!(remote.projects()[0].id, "sklep");
    assert!(!stored.borrow().is_empty());

    // Changes and diff.
    remote.take_events();
    let s_chg = remote.request_changes("sklep", "/srv/sklep", "");
    let s_diff = remote.request_diff("sklep", "/srv/sklep", "", "src/koszyk.rs", "");
    http.run_pending();
    let ev = remote.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::ChangesReady { serial, changes, truncated: true, error }
            if *serial == s_chg
                && error.is_empty()
                && changes.len() == 2
                && changes[0].letter == "M"
                && changes[0].dir == "src"
                && changes[0].name == "koszyk.rs"
                && changes[1].letter == "A"
                && changes[1].dir.is_empty()
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::DiffReady { serial, path, old_text, new_text, error, .. }
            if *serial == s_diff
                && path == "src/koszyk.rs"
                && old_text == "stary"
                && new_text == "nowy — żółć"
                && error.is_empty()
    )));

    // Validation errors (empty commit message, empty PR title) emit synchronously with ok = false.
    let s_bad_msg = remote.commit("sklep", "", "   ", vec![], false, false, "", "", false);
    let s_bad_pr = remote.create_pull_request("sklep", "", "   ", "", "", false);
    let ev = remote.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::GitDone { serial, action, ok: false, message, .. }
            if *serial == s_bad_msg && action == "commit" && message.contains("commit message")
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::GitDone { serial, action, ok: false, message, .. }
            if *serial == s_bad_pr && action == "pr" && message.contains("title")
    )));

    // Commit plain, commit + push, commit + push failure, commit + PR, push, create PR, revert.
    let s_c1 = remote.commit(
        "sklep",
        "",
        "Popraw koszyk",
        vec![],
        false,
        false,
        "",
        "",
        false,
    );
    let s_c2 = remote.commit(
        "sklep",
        "",
        "Popraw koszyk",
        vec![],
        true,
        false,
        "",
        "",
        false,
    );
    let s_c3 = remote.commit(
        "sklep",
        "",
        "Popraw koszyk\n\nOpis",
        vec![],
        false,
        true,
        "",
        "body",
        false,
    );
    let s_p = remote.push("sklep", "");
    let s_pr = remote.create_pull_request("sklep", "", "Nowy PR", "opis", "main", true);
    let s_rev = remote.revert_turn("sklep", "", "cp-1");
    http.run_pending();
    let ev = remote.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::GitDone { serial, ok: true, message, .. }
            if *serial == s_c1 && message.contains("abcdef1") && message.contains("main")
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::GitDone { serial, ok: true, message, .. }
            if *serial == s_c2 && message.contains("origin")
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::GitDone { serial, ok: true, message, url, .. }
            if *serial == s_c3 && message.contains("#17") && url.ends_with("/pull/17")
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::GitDone { serial, action, ok: true, message, .. }
            if *serial == s_p && action == "push" && message.contains("origin")
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::GitDone { serial, action, ok: true, message, .. }
            if *serial == s_pr && action == "pr" && message.contains("#17")
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::GitDone { serial, action, ok: true, message, .. }
            if *serial == s_rev && action == "revert" && message.contains("3 file(s)")
    )));

    // Commit succeeds, push fails -> reports failure with template.
    *fail_push.lock().unwrap() = true;
    let s_fail_push = remote.commit("sklep", "", "Zmiana", vec![], true, false, "", "", false);
    http.run_pending();
    let ev = remote.take_events();
    assert!(ev.iter().any(|e| matches!(
        e,
        RemoteProjectsEvent::GitDone { serial, ok: false, message, .. }
            if *serial == s_fail_push && message.contains("push failed") && message.contains("rejected")
    )));

    // CodeProjects::set_remote forwards WorktreeCreated and BranchesListed + lists remote projects.
    let fs = Arc::new(FakeProjectsFs::new());
    let clock = Rc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0),
        1_796_637_600_000,
    ));
    let spawner = Rc::new(FakeSpawner::new(|_| ok_out("")));
    let projects = CodeProjects::new(
        fs.clone(),
        clock.clone(),
        spawner,
        Some(Rc::new(FakeLauncher::new()) as Rc<dyn Launcher>),
    );
    projects.set_remote(Some(remote.clone()));
    assert!(projects.is_remote("sklep"));
    assert!(
        projects
            .list()
            .iter()
            .any(|p| p.id == "sklep" && p.remote && p.host == "serwer")
    );

    projects.take_events();
    assert!(projects.create_worktree("sklep", "Koszyk", ""));
    assert!(projects.list_branches("/srv/sklep"));
    http.run_pending();
    let pev = projects.take_events();
    assert!(pev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::WorktreeCreated { project, folder, branch, error }
            if project == "sklep" && folder == "/srv/wt/sklep/koszyk" && branch == "brulion/koszyk" && error.is_empty()
    )));
    assert!(pev.iter().any(|e| matches!(
        e,
        CodeProjectsEvent::BranchesListed { folder, branches, error }
            if folder == "/srv/sklep" && branches.len() == 1 && error.is_empty()
    )));

    // Reload cached remote project list from storage without HTTP.
    let cached = RemoteProjects::new();
    let s3 = Rc::clone(&stored);
    cached.set_storage(move || s3.borrow().clone(), |_| {});
    cached.set_computers(&[Computer {
        url: "http://host.local:7001".to_owned(),
        token: "t1".to_owned(),
        host: "serwer".to_owned(),
    }]);
    assert_eq!(cached.projects().len(), 1);
    assert_eq!(cached.projects()[0].name, "Sklep Łódź");
}

#[test]
fn codethreads_settle_snooze_wake_and_turn_into_project() {
    let fs = Arc::new(FakeProjectsFs::new());
    let clock = Rc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0),
        1_796_637_600_000,
    ));
    let spawner = Rc::new(FakeSpawner::new(|_| ok_out("")));
    let projects = CodeProjects::new(fs.clone(), clock.clone(), spawner, None);

    let now = jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0);
    let host = Rc::new(FakeThreadsHost::new(now));
    let threads = CodeThreads::new(projects.clone(), host.clone());

    assert_eq!(threads.auto_settle_days(), DEFAULT_AUTO_SETTLE_DAYS);
    assert_eq!(threads.worktree_cleanup(), "never");
    assert_eq!(threads.worktree_idle_days(), 0);

    let page = "AI/2026-12-07-naprawa.md";
    host.set_page(
        page,
        "---\nproject: sklep\n---\n- 🧑 Napraw błąd\n  czas:: 2026-12-07 09:30\n",
        0,
    );

    // Non-AI page or missing page is rejected.
    host.set_page("Notes/zwykla.md", "---\nproject: sklep\n---\n", 0);
    assert!(!threads.settle("Notes/zwykla.md"));
    assert!(!threads.settle("AI/brak.md"));

    // Settle & unsettle.
    assert!(threads.settle(page));
    let st = threads.state(page);
    assert_eq!(st.settled, "2026-12-07 10:00");
    assert!(!st.snoozed);
    assert!(
        threads
            .take_events()
            .contains(&CodeThreadsEvent::SettledChanged {
                path: page.to_owned(),
                on: true,
            })
    );

    assert!(threads.unsettle(page));
    assert!(threads.state(page).settled.is_empty());

    // Snooze presets (3h, Polish natural phrase "jutro o 18", invalid phrase).
    assert_eq!(threads.snooze(page, "3h"), "");
    let st = threads.state(page);
    assert!(st.snoozed);
    assert_eq!(st.snoozed_until, "2026-12-07 13:00");
    assert_eq!(threads.snooze_label("3h"), "13:00");
    assert!(threads.snooze_label("tomorrow").contains("tomorrow"));

    assert_eq!(threads.snooze(page, "jutro o 18"), "");
    let st = threads.state(page);
    assert!(st.snoozed);
    assert_eq!(st.snoozed_until, "2026-12-08 18:00");

    let err = threads.snooze(page, "wczoraj");
    assert!(!err.is_empty());

    // Wake clears snooze.
    assert!(threads.wake(page));
    assert!(!threads.state(page).snoozed);

    // auto-settle: never toggle.
    assert!(threads.set_never_auto_settle(page, true));
    assert!(threads.state(page).never);
    assert!(threads.set_never_auto_settle(page, false));
    assert!(!threads.state(page).never);

    // Promote a scratch thread into a real project.
    let scratch_dir = "/home/ala/.brulion/scratch/2026-12-07-szkic-żółw";
    fs.mkdir(scratch_dir);
    let scratch_page = "AI/2026-12-07-szkic.md";
    host.set_page(
        scratch_page,
        &format!(
            "---\nproject: {SCRATCH_ID}\nworktree: {scratch_dir}\nbranch: temp\n---\n- 🧑 Szkic\n"
        ),
        0,
    );
    let new_id = threads.turn_into_project(scratch_page);
    assert!(!new_id.is_empty());
    assert!(projects.contains(&new_id));
    let updated = host.page(scratch_page).unwrap();
    assert!(updated.contains(&format!("project: {new_id}")));
    assert!(!updated.contains("worktree:"));
    assert!(!updated.contains("branch:"));
}

#[test]
fn codethreads_auto_settle_and_tidy() {
    let fs = Arc::new(FakeProjectsFs::new());
    let removed_wts = Arc::new(Mutex::new(Vec::<String>::new()));
    let removed_g = Arc::clone(&removed_wts);

    let clock = Rc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0),
        1_796_637_600_000,
    ));
    let spawner = Rc::new(FakeSpawner::new(move |cmd| {
        if cmd.program == "gh" {
            // `gh pr view <branch> --json ...`
            let branch = cmd.args.get(2).map(String::as_str).unwrap_or("");
            return match branch {
                "brulion/scalony" | "brulion/brudny" | "brulion/wspolny" => ok_out(
                    r#"{"number":10,"url":"https://github.com/ala/sklep/pull/10","state":"MERGED","isDraft":false,"title":"Scalony","baseRefName":"main"}"#,
                ),
                _ => Output {
                    exit: Exit::Code(1),
                    stdout: Vec::new(),
                    stderr: b"no pull requests found for branch".to_vec(),
                },
            };
        }
        let sub = git_subcommand(cmd);
        match sub.first().map(String::as_str) {
            Some("status") => {
                if cmd.working_dir.ends_with("/brudny") {
                    ok_out("# branch.head brulion/brudny\0? zmieniony.txt\0")
                } else {
                    ok_out("# branch.head brulion/scalony\0")
                }
            }
            Some("diff") => ok_out(""),
            Some("worktree") if sub.get(1).map(String::as_str) == Some("remove") => {
                if let Some(path) = sub.last() {
                    removed_g.lock().unwrap().push(path.clone());
                }
                ok_out("")
            }
            _ => ok_out(""),
        }
    }));

    let projects = CodeProjects::new(fs.clone(), clock.clone(), spawner.clone(), None);
    projects.set_programs("git", "gh");
    let repo = "/tmp/sklep";
    fs.mkdir(repo);
    let id = projects.add(repo);
    assert_eq!(id, "sklep");

    let wt_merged = "/tmp/wt/sklep/scalony";
    let wt_dirty = "/tmp/wt/sklep/brudny";
    let wt_shared = "/tmp/wt/sklep/wspolny";
    let wt_idle = "/tmp/wt/sklep/stary";
    for d in [wt_merged, wt_dirty, wt_shared, wt_idle] {
        fs.mkdir(d);
    }

    let now = jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0);
    let host = Rc::new(FakeThreadsHost::new(now));
    let threads = CodeThreads::new(projects.clone(), host.clone());

    // 1. settle_untouched: old thread settles; held_back, never, and fresh threads do not.
    let old_page = "AI/old.md";
    let held_page = "AI/held.md";
    let never_page = "AI/never.md";
    let fresh_page = "AI/fresh.md";
    host.set_page(
        old_page,
        "---\nproject: sklep\n---\n- 🧑 Dawno\n  czas:: 2026-11-20 10:00\n",
        0,
    );
    host.set_page(
        held_page,
        "---\nproject: sklep\n---\n- 🧑 Wstrzymany\n  czas:: 2026-11-20 10:00\n",
        0,
    );
    host.set_held_back(held_page, true);
    host.set_page(
        never_page,
        "---\nproject: sklep\nauto-settle: never\n---\n- 🧑 Nigdy\n  czas:: 2026-11-20 10:00\n",
        0,
    );
    host.set_page(
        fresh_page,
        "---\nproject: sklep\n---\n- 🧑 Świeży\n  czas:: 2026-12-06 10:00\n",
        0,
    );

    let settled = threads.settle_untouched();
    assert_eq!(settled, vec![old_page.to_owned()]);
    assert!(!threads.state(old_page).settled.is_empty());
    assert!(threads.state(held_page).settled.is_empty());
    assert!(threads.state(never_page).settled.is_empty());
    assert!(threads.state(fresh_page).settled.is_empty());
    assert!(threads.take_events().iter().any(|e| matches!(
        e,
        CodeThreadsEvent::AutoSettled { paths, days: 7 } if paths.as_slice() == [old_page]
    )));

    // 2. tidy(): auto-settles merged PRs and cleans eligible clean worktrees, skipping dirty or shared ones.
    let p_merged = "AI/wt-merged.md";
    let p_dirty = "AI/wt-dirty.md";
    let p_shared_a = "AI/wt-shared-a.md";
    let p_shared_b = "AI/wt-shared-b.md";
    let p_idle = "AI/wt-idle.md";
    host.set_page(
        p_merged,
        &format!(
            "---\nproject: sklep\nworktree: {wt_merged}\nbranch: brulion/scalony\n---\n- 🧑 PR\n  czas:: 2026-12-06 10:00\n"
        ),
        0,
    );
    host.set_page(
        p_dirty,
        &format!(
            "---\nproject: sklep\nworktree: {wt_dirty}\nbranch: brulion/brudny\n---\n- 🧑 Brudny\n  czas:: 2026-12-06 10:00\n"
        ),
        0,
    );
    host.set_page(
        p_shared_a,
        &format!(
            "---\nproject: sklep\nworktree: {wt_shared}\nbranch: brulion/wspolny\n---\n- 🧑 A\n  czas:: 2026-12-06 10:00\n"
        ),
        0,
    );
    host.set_page(
        p_shared_b,
        &format!(
            "---\nproject: sklep\nworktree: {wt_shared}\n---\n- 🧑 B (active sibling)\n  czas:: 2026-12-06 11:00\n"
        ),
        0,
    );
    host.set_threads_in(
        wt_shared,
        vec![p_shared_a.to_owned(), p_shared_b.to_owned()],
    );
    host.set_page(
        p_idle,
        &format!(
            "---\nproject: sklep\nworktree: {wt_idle}\nbranch: brulion/stary\n---\n- 🧑 Stary\n  czas:: 2026-11-10 10:00\n"
        ),
        0,
    );
    host.set_threads_in(wt_idle, vec![p_idle.to_owned()]);

    threads.set_worktree_cleanup("merged");
    threads.set_worktree_idle_days(14);
    assert_eq!(threads.worktree_cleanup(), "merged");
    assert_eq!(threads.worktree_idle_days(), 14);
    threads.take_events();

    let checked = threads.tidy();
    assert_eq!(checked, 4);
    drain(&projects, &spawner);

    let ev = threads.take_events();
    assert!(ev.contains(&CodeThreadsEvent::Tidied));
    // Merged PR threads auto-settled with days = 0.
    assert!(!threads.state(p_merged).settled.is_empty());
    assert!(ev.iter().any(|e| matches!(
        e,
        CodeThreadsEvent::AutoSettled { paths, days: 0 } if paths.as_slice() == [p_merged]
    )));
    // Clean merged worktree & clean idle worktree were removed; dirty and shared were kept.
    let removed = removed_wts.lock().unwrap().clone();
    assert!(removed.contains(&wt_merged.to_owned()));
    assert!(removed.contains(&wt_idle.to_owned()));
    assert!(!removed.contains(&wt_dirty.to_owned()));
    assert!(!removed.contains(&wt_shared.to_owned()));
}
