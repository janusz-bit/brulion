//! Port of `tests/app/shell/tst_serverprocess.cpp` + property tests.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_services::serverprocess::{
    FakeProcessHost, ProcessHost, ServerProcess, ServerProcessEvent, ServerState, without_time,
};
use brulion_host::Clock;
use brulion_host::testing::FixedClock;
use jiff::civil::date;
use proptest::prelude::*;

fn make_clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        date(2026, 11, 22).at(10, 30, 0, 0),
        1_795_343_400_000,
    ))
}

#[test]
fn announcement_stderr_timestamp_stripping_and_clean_stop() {
    let host = Rc::new(RefCell::new(FakeProcessHost::new()));
    let clock = make_clock();
    let mut sp = ServerProcess::new(
        "test-server",
        Rc::clone(&host) as Rc<RefCell<dyn ProcessHost>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    sp.set_program("/usr/bin/brulion-cli", vec!["serve".to_owned()]);
    sp.start();
    assert_eq!(sp.state(), ServerState::Starting);
    let h = sp.current_handle().expect("spawned");
    assert!(sp.process_id() > 0);

    // Announcement split across chunks.
    sp.on_stdout(h, b"{\"ok\":true,\"result\":");
    assert_eq!(sp.state(), ServerState::Starting);
    sp.on_stdout(h, b"{\"url\":\"http://127.0.0.1:8791\"}}\n");
    assert_eq!(sp.state(), ServerState::Running);
    assert_eq!(
        sp.announcement().value("url").to_qstring(),
        "http://127.0.0.1:8791"
    );

    // Stderr strips leading timestamp prefix.
    sp.on_stderr(h, b"2026-11-22 10:30:00 paired urzadzenie Zosia\n");
    let events = sp.take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ServerProcessEvent::LogLine(l) if l == "paired urzadzenie Zosia"))
    );

    // Stopping closes stdin and transitions to Stopped.
    sp.stop();
    assert_eq!(sp.state(), ServerState::Stopped);
    assert!(host.borrow().get(h).expect("proc").stdin_closed);
}

#[test]
fn refusal_exit_codes_fail_permanently_including_multiline_json() {
    let host = Rc::new(RefCell::new(FakeProcessHost::new()));
    let clock = make_clock();
    let mut sp = ServerProcess::new(
        "test-server",
        Rc::clone(&host) as Rc<RefCell<dyn ProcessHost>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    sp.set_program("/usr/bin/brulion-cli", vec!["serve".to_owned()]);
    sp.start();
    let h = sp.current_handle().expect("spawned");

    // Multi-line indented JSON refusal on stdout + exit code 7.
    sp.on_stdout(
        h,
        b"{\n  \"ok\": false,\n  \"error\": {\n    \"code\": \"port_in_use\",\n    \"message\": \"Port 8791 is busy\"\n  }\n}\n",
    );
    host.borrow_mut().mark_exited(h);
    sp.on_exited(h, 7, false);

    assert_eq!(sp.state(), ServerState::Failed);
    assert_eq!(sp.error(), "Port 8791 is busy");
    assert_eq!(sp.error_code(), "port_in_use");
    assert_eq!(sp.retry_in_ms(), 0);

    // Exit code 2 (usage error) also fails permanently.
    sp.start();
    let h2 = sp.current_handle().expect("spawned");
    host.borrow_mut().mark_exited(h2);
    sp.on_exited(h2, 2, false);
    assert_eq!(sp.state(), ServerState::Failed);
}

#[test]
fn crash_retries_with_backoff_and_stable_run_resets_schedule() {
    let host = Rc::new(RefCell::new(FakeProcessHost::new()));
    let clock = make_clock();
    let mut sp = ServerProcess::new(
        "test-server",
        Rc::clone(&host) as Rc<RefCell<dyn ProcessHost>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    sp.set_program("/usr/bin/brulion-cli", vec!["serve".to_owned()]);
    sp.set_retry_delays(vec![1_000, 2_000, 5_000]);
    sp.set_stable_ms(10_000);

    // First crash -> Waiting 1000 ms.
    sp.start();
    let h1 = sp.current_handle().expect("h1");
    host.borrow_mut().mark_exited(h1);
    sp.on_exited(h1, 0, true);
    assert_eq!(sp.state(), ServerState::Waiting);
    assert_eq!(sp.retry_in_ms(), 1_000);

    // Advance 1000 ms -> restarts automatically.
    clock.advance(1_000);
    sp.on_tick();
    assert_eq!(sp.state(), ServerState::Starting);
    let h2 = sp.current_handle().expect("h2");
    assert_ne!(h1, h2);

    // Second quick exit (code 5) -> Waiting 2000 ms.
    host.borrow_mut().mark_exited(h2);
    sp.on_exited(h2, 5, false);
    assert_eq!(sp.state(), ServerState::Waiting);
    assert_eq!(sp.retry_in_ms(), 2_000);

    // Restart, announce, run longer than stable_ms, then exit -> resets delay to 1000 ms.
    clock.advance(2_000);
    sp.on_tick();
    let h3 = sp.current_handle().expect("h3");
    sp.on_stdout(
        h3,
        b"{\"ok\":true,\"result\":{\"url\":\"http://127.0.0.1:8791\"}}\n",
    );
    assert_eq!(sp.state(), ServerState::Running);
    clock.advance(15_000);
    host.borrow_mut().mark_exited(h3);
    sp.on_exited(h3, 1, false);
    assert_eq!(sp.state(), ServerState::Waiting);
    assert_eq!(sp.retry_in_ms(), 1_000);
}

#[test]
fn restart_waits_for_stopping_predecessor_and_escalates_stop() {
    let host = Rc::new(RefCell::new(FakeProcessHost::new()));
    let clock = make_clock();
    let mut sp = ServerProcess::new(
        "test-server",
        Rc::clone(&host) as Rc<RefCell<dyn ProcessHost>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    sp.set_program("/usr/bin/brulion-cli", vec!["serve".to_owned()]);
    sp.set_stop_ms(500);

    sp.start();
    let h1 = sp.current_handle().expect("h1");

    // Calling start() while h1 is still alive defers spawn until h1 exits.
    sp.start();
    assert_eq!(sp.state(), ServerState::Starting);
    assert_eq!(sp.current_handle(), None);
    assert_eq!(sp.stopping_handle(), Some(h1));
    assert!(host.borrow().get(h1).expect("h1").stdin_closed);

    // Escalate after stop_ms -> terminate.
    clock.advance(500);
    sp.on_tick();
    assert!(host.borrow().get(h1).expect("h1").terminated);
    assert!(!host.borrow().get(h1).expect("h1").killed);

    // h1 exits -> deferred start launches h2 immediately.
    host.borrow_mut().mark_exited(h1);
    sp.on_exited(h1, 0, false);
    let h2 = sp.current_handle().expect("h2 spawned");
    assert_ne!(h1, h2);

    // Stop h2 and escalate all the way to kill().
    sp.stop();
    clock.advance(500);
    sp.on_tick();
    assert!(host.borrow().get(h2).expect("h2").terminated);
    clock.advance(500);
    sp.on_tick();
    assert!(host.borrow().get(h2).expect("h2").killed);
}

#[test]
fn prepare_hook_empty_program_and_cannot_run_platform() {
    let host = Rc::new(RefCell::new(FakeProcessHost::new()));
    let clock = make_clock();
    let mut sp = ServerProcess::new(
        "test-server",
        Rc::clone(&host) as Rc<RefCell<dyn ProcessHost>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );

    // Empty program -> Failed.
    sp.start();
    assert_eq!(sp.state(), ServerState::Failed);
    assert!(!sp.error().is_empty());

    // Prepare hook injects fresh env variable on each launch.
    let counter = Rc::new(RefCell::new(0usize));
    let counter_cb = Rc::clone(&counter);
    sp.set_program("/usr/bin/brulion-cli", vec!["serve".to_owned()]);
    sp.set_environment(BTreeMap::from([("BASE".to_owned(), "1".to_owned())]));
    sp.set_prepare(Some(Box::new(move |env| {
        let mut c = counter_cb.borrow_mut();
        *c += 1;
        env.insert("TOKEN".to_owned(), format!("tok-{c}"));
    })));
    sp.start();
    let env = host
        .borrow()
        .last()
        .expect("spawned")
        .spec
        .environment
        .clone()
        .expect("env");
    assert_eq!(env.get("BASE").map(String::as_str), Some("1"));
    assert_eq!(env.get("TOKEN").map(String::as_str), Some("tok-1"));

    // Platform that cannot run programs -> Failed.
    sp.stop();
    host.borrow_mut().can_run = false;
    sp.start();
    assert_eq!(sp.state(), ServerState::Failed);
}

proptest! {
    #[test]
    fn prop_without_time_strips_valid_iso_prefix_and_keeps_rest(
        year in 2000u16..2099,
        month in 1u8..=12,
        day in 1u8..=28,
        hour in 0u8..=23,
        min in 0u8..=59,
        sec in 0u8..=59,
        msg in "[a-ząćęłńóśźżA-Z0-9 _:-]{0,60}",
    ) {
        let line = format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02} {msg}");
        prop_assert_eq!(without_time(&line), msg);
    }
}
