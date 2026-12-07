//! The process runner over `brulion-host`'s `Spawner`: callbacks from `poll` only, limits, names,
//! the messages of a failed run.

use brulion_app_code::runtime::{GitOptions, RunResult, RunSpec, Runner, gh_command, git_command};
use brulion_host::testing::{FakeSpawner, FixedClock};
use brulion_host::{Command, Exit, Output};
use std::cell::RefCell;
use std::rc::Rc;

fn clock() -> Rc<FixedClock> {
    Rc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 6).at(12, 0, 0, 0),
        0,
    ))
}

fn reply(exit: Exit, stdout: &[u8], stderr: &str) -> Output {
    Output {
        exit,
        stdout: stdout.to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

fn collect() -> (
    Rc<RefCell<Vec<RunResult>>>,
    impl Fn(RunResult) + Clone + 'static,
) {
    let results = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&results);
    (results, move |r| sink.borrow_mut().push(r))
}

#[test]
fn results_come_from_poll_in_the_order_the_processes_ended() {
    let spawner = Rc::new(FakeSpawner::new(|c: &Command| {
        reply(
            Exit::Code(i32::from(c.program == "b")),
            c.program.as_bytes(),
            "",
        )
    }));
    let runner = Runner::new(spawner.clone(), clock());
    let (results, put) = collect();
    for program in ["a", "b", "c"] {
        runner.run(Command::new(program), &RunSpec::default(), put.clone());
    }
    assert_eq!(runner.running(), 3);
    assert_eq!(runner.poll(), 0, "nothing ended yet");
    assert!(results.borrow().is_empty());
    assert_eq!(spawner.run_pending(), 3);
    assert!(
        results.borrow().is_empty(),
        "never from the host's callback"
    );
    assert_eq!(runner.poll(), 3);
    let got = results.borrow();
    assert_eq!(
        got.iter().map(|r| r.out.clone()).collect::<Vec<_>>(),
        [b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]
    );
    assert!(got[0].ok() && !got[1].ok() && got[2].ok());
    assert_eq!(runner.running(), 0);
}

#[test]
fn a_callback_may_start_another_run() {
    let spawner = Rc::new(FakeSpawner::new(|_| reply(Exit::Code(0), b"x", "")));
    let runner = Runner::new(spawner.clone(), clock());
    let (results, put) = collect();
    let again = Rc::clone(&runner);
    runner.run(Command::new("one"), &RunSpec::default(), move |r| {
        put(r);
        again.run(Command::new("two"), &RunSpec::default(), |_| {});
    });
    spawner.run_pending();
    assert_eq!(runner.poll(), 1);
    assert_eq!(runner.running(), 1);
    spawner.run_pending();
    assert_eq!(runner.poll(), 1);
    assert_eq!(results.borrow().len(), 1);
}

#[test]
fn deferred_work_runs_from_poll() {
    let spawner = Rc::new(FakeSpawner::new(|_| reply(Exit::Code(0), b"", "")));
    let runner = Runner::new(spawner, clock());
    let seen = Rc::new(RefCell::new(0));
    let put = Rc::clone(&seen);
    runner.defer(move || *put.borrow_mut() += 1);
    assert_eq!(*seen.borrow(), 0);
    assert_eq!(runner.poll(), 1);
    assert_eq!(*seen.borrow(), 1);
}

#[test]
fn a_run_past_its_limit_is_killed() {
    let spawner = Rc::new(FakeSpawner::new(|_| reply(Exit::Code(0), b"", "")));
    let time = clock();
    let runner = Runner::new(spawner.clone(), time.clone());
    let (results, put) = collect();
    let spec = RunSpec {
        timeout_ms: 5_000,
        name: "git".to_string(),
        ..RunSpec::default()
    };
    runner.run(Command::new("git"), &spec, put);
    time.advance(4_999);
    runner.tick();
    assert_eq!(runner.poll(), 0);
    time.advance(1);
    runner.tick();
    assert_eq!(runner.poll(), 1);
    let r = results.borrow()[0].clone();
    assert!(r.timed_out && !r.ok());
    assert_eq!(r.failure, "git did not finish within 5 s");
}

#[test]
fn a_named_run_is_stopped() {
    let spawner = Rc::new(FakeSpawner::new(|_| reply(Exit::Code(0), b"", "")));
    let runner = Runner::new(spawner, clock());
    let (results, put) = collect();
    let spec = RunSpec {
        tag: "clone".to_string(),
        ..RunSpec::default()
    };
    runner.run(Command::new("git"), &spec, put.clone());
    runner.run(Command::new("git"), &RunSpec::default(), put);
    assert!(!runner.stop(""));
    assert!(!runner.stop("other"));
    assert!(runner.stop("clone"));
    assert_eq!(runner.poll(), 1);
    assert_eq!(results.borrow()[0].failure, "Stopped");
    assert!(!results.borrow()[0].timed_out);
}

#[test]
fn what_a_failed_run_says() {
    let sync = std::sync::Mutex::new(vec![
        reply(Exit::Code(0), &[b'x'; 100], ""),
        reply(Exit::Crashed, b"", ""),
        reply(Exit::FailedToStart("no such file".to_string()), b"", ""),
        reply(
            Exit::Code(1),
            b"",
            "hint: x\nfatal: first\nerror: second\nmore\n",
        ),
        reply(Exit::Code(1), b"out line\n", ""),
        reply(Exit::Code(7), b"", ""),
    ]);
    let spawner = Rc::new(FakeSpawner::new(move |_| sync.lock().unwrap().remove(0)));
    let runner = Runner::new(spawner.clone(), clock());
    let (results, put) = collect();
    let cut = RunSpec {
        max_output: 10,
        ..RunSpec::default()
    };
    runner.run(Command::new("git"), &cut, put.clone());
    let named = |name: &str| RunSpec {
        name: name.to_string(),
        ..RunSpec::default()
    };
    runner.run(Command::new("git"), &named("git"), put.clone());
    runner.run(Command::new("gh"), &named("gh"), put.clone());
    for _ in 0..3 {
        runner.run(Command::new("git"), &named("git"), put.clone());
    }
    spawner.run_pending();
    runner.poll();
    let got = results.borrow();
    // The output cut at its limit: kept to there, and no success.
    assert!(got[0].output_cut);
    assert_eq!(got[0].out.len(), 10);
    assert_eq!(got[0].failure, "The output was too long");
    assert_eq!(got[1].failure, "git stopped unexpectedly");
    assert!(!got[1].timed_out);
    assert_eq!(
        got[2].failure,
        "The GitHub CLI (gh) could not be started: no such file"
    );
    assert!(got[2].failed_to_start);
    // The lines of standard error that git marks, the last four of them.
    assert_eq!(got[3].message(), "first\nsecond");
    // Else standard output; else the exit code.
    assert_eq!(got[4].message(), "out line");
    assert_eq!(got[5].message(), "The command ended with code 7");
    assert_eq!(got[2].exit_code, -1);
}

#[test]
fn the_environment_of_git_and_gh() {
    let git = git_command(
        "git",
        "/p",
        &["status".to_string()],
        &GitOptions {
            no_hooks: true,
            input: b"in".to_vec(),
            env: vec![("GIT_INDEX_FILE".to_string(), "/t/index".to_string())],
            ..GitOptions::default()
        },
    );
    assert_eq!(
        git.args,
        [
            "-C",
            "/p",
            "--no-pager",
            "-c",
            "color.ui=false",
            "-c",
            "core.fsmonitor=false",
            "status"
        ]
    );
    assert_eq!(git.stdin, b"in");
    let value = |name: &str| {
        git.env
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(value("GIT_DIR"), Some(None));
    assert_eq!(
        value("GIT_INDEX_FILE"),
        Some(Some("/t/index".to_string())),
        "set after it was removed"
    );
    assert_eq!(
        value("GIT_OPTIONAL_LOCKS"),
        None,
        "only for read-only commands"
    );
    assert_eq!(value("GIT_TERMINAL_PROMPT"), Some(Some("0".to_string())));
    assert_eq!(value("PAGER"), Some(Some("cat".to_string())));
    let gh = gh_command("gh", "/p", &["pr".to_string()], &GitOptions::default());
    assert_eq!(gh.args, ["pr"]);
    assert_eq!(gh.working_dir, "/p");
    assert_eq!(value("GH_NO_UPDATE_NOTIFIER"), None);
    assert!(
        gh.env
            .contains(&("GH_NO_UPDATE_NOTIFIER".to_string(), Some("1".to_string())))
    );
    assert!(
        gh.env
            .contains(&("NO_COLOR".to_string(), Some("1".to_string())))
    );
}
