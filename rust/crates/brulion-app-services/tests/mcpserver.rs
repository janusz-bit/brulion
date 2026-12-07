//! Port of `tests/app/shell/tst_mcpserver.cpp` + property tests.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_services::mcpserver::{
    MAX_LOG_LINES, McpConfig, McpServerEvent, McpServerSupervisor, mcp_arguments, restart_delay_ms,
};
use brulion_app_services::serverprocess::{FakeProcessHost, ProcessHost};
use brulion_host::Clock;
use brulion_host::testing::FixedClock;
use jiff::civil::date;
use proptest::prelude::*;

fn make_clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        date(2026, 11, 22).at(12, 0, 0, 0),
        1_795_348_800_000,
    ))
}

#[test]
fn arguments_and_backoff_delays() {
    let cfg = McpConfig {
        enabled: true,
        vault: "/notes/Brulion".to_owned(),
        port: 9090,
        public_url: "  https://notes.example.com  ".to_owned(),
        read_only: true,
        password_file: "/secrets/mcp-password".to_owned(),
    };
    let args = mcp_arguments(&cfg);
    assert_eq!(
        args,
        vec![
            "--compact",
            "--vault",
            "/notes/Brulion",
            "mcp",
            "serve",
            "--port",
            "9090",
            "--password-file",
            "/secrets/mcp-password",
            "--public-url",
            "https://notes.example.com",
            "--read-only",
        ]
    );

    assert_eq!(restart_delay_ms(0), 1_000);
    assert_eq!(restart_delay_ms(1), 2_000);
    assert_eq!(restart_delay_ms(2), 4_000);
    assert_eq!(restart_delay_ms(5), 32_000);
    assert_eq!(restart_delay_ms(6), 60_000);
    assert_eq!(restart_delay_ms(20), 60_000);
}

#[test]
fn validation_failures_for_missing_vault_or_password() {
    let host = Rc::new(RefCell::new(FakeProcessHost::new()));
    let clock = make_clock();
    let mut sup = McpServerSupervisor::new(
        Rc::clone(&host) as Rc<RefCell<dyn ProcessHost>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    sup.set_file_exists(|p| p == "/secrets/ok");
    sup.set_program(vec!["/usr/bin/brulion-cli".to_owned()]);

    // Enabled without vault -> failed.
    sup.set_config(McpConfig {
        enabled: true,
        vault: String::new(),
        password_file: "/secrets/ok".to_owned(),
        ..McpConfig::default()
    });
    assert_eq!(sup.state(), "failed");
    assert_eq!(sup.error(), "Open a notebook first.");

    // Enabled with missing password file -> failed.
    sup.set_config(McpConfig {
        enabled: true,
        vault: "/notes".to_owned(),
        password_file: "/secrets/missing".to_owned(),
        ..McpConfig::default()
    });
    assert_eq!(sup.state(), "failed");
    assert_eq!(sup.error(), "Set a password first.");
}

#[test]
fn running_endpoint_reachability_stderr_log_cap_and_clipboard() {
    let host = Rc::new(RefCell::new(FakeProcessHost::new()));
    let clock = make_clock();
    let mut sup = McpServerSupervisor::new(
        Rc::clone(&host) as Rc<RefCell<dyn ProcessHost>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    sup.set_file_exists(|_| true);
    let copied = Rc::new(RefCell::new(String::new()));
    let copied_cb = Rc::clone(&copied);
    sup.set_clipboard(move |text| {
        *copied_cb.borrow_mut() = text.to_owned();
        true
    });
    sup.set_program(vec!["/usr/bin/brulion".to_owned(), "cli".to_owned()]);
    sup.set_config(McpConfig {
        enabled: true,
        vault: "/notes".to_owned(),
        password_file: "/secrets/pw".to_owned(),
        ..McpConfig::default()
    });

    assert_eq!(sup.state(), "starting");
    let h = sup.current_handle().expect("spawned");
    assert!(sup.process_id() > 0);
    assert_eq!(host.borrow().last().expect("proc").spec.arguments[0], "cli");

    // Announce HTTPS endpoint -> running + reachable.
    sup.on_stdout(
        h,
        b"{\"ok\":true,\"result\":{\"endpoint\":\"https://notes.example.com/mcp\"}}\n",
    );
    assert_eq!(sup.state(), "running");
    assert_eq!(sup.endpoint(), "https://notes.example.com/mcp");
    assert!(sup.reachable());

    assert!(sup.copy(sup.endpoint()));
    assert_eq!(copied.borrow().as_str(), "https://notes.example.com/mcp");
    assert!(!sup.copy(""));

    // Log bounded at MAX_LOG_LINES, oldest dropped.
    sup.take_events();
    for i in 0..(MAX_LOG_LINES + 10) {
        sup.on_stderr(h, format!("GET /mcp 200 #{i}\n").as_bytes());
    }
    assert_eq!(sup.log().len(), MAX_LOG_LINES);
    assert_eq!(sup.log()[0], "GET /mcp 200 #10");
    assert!(sup.take_events().contains(&McpServerEvent::LogChanged));
}

#[test]
fn refusal_stops_retrying_and_five_startup_crashes_give_up() {
    let host = Rc::new(RefCell::new(FakeProcessHost::new()));
    let clock = make_clock();
    let mut sup = McpServerSupervisor::new(
        Rc::clone(&host) as Rc<RefCell<dyn ProcessHost>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    sup.set_file_exists(|_| true);
    sup.set_restart_delay_for_tests(100);
    sup.set_program(vec!["/usr/bin/brulion-cli".to_owned()]);
    sup.set_config(McpConfig {
        enabled: true,
        vault: "/notes".to_owned(),
        password_file: "/secrets/pw".to_owned(),
        ..McpConfig::default()
    });

    // Startup refusal JSON -> permanent failed (no retry timer).
    let h = sup.current_handle().expect("h");
    sup.on_stdout(
        h,
        b"{\"ok\":false,\"error\":{\"message\":\"Public URL must use https\"}}\n",
    );
    host.borrow_mut().mark_exited(h);
    sup.on_exited(h, 1, false);
    assert_eq!(sup.state(), "failed");
    assert_eq!(sup.error(), "Public URL must use https");
    assert_eq!(sup.next_timer_ms(), None);

    // Explicit restart clears failures; 5 consecutive crashes without reaching running -> failed.
    sup.restart();
    for attempt in 0..6 {
        let cur = sup.current_handle().expect("spawned");
        host.borrow_mut().mark_exited(cur);
        sup.on_exited(cur, 0, true);
        if attempt < 5 {
            assert_eq!(sup.state(), "waiting");
            clock.advance(100);
            sup.on_tick();
        } else {
            assert_eq!(sup.state(), "failed");
            assert_eq!(sup.next_timer_ms(), None);
        }
    }
}

proptest! {
    #[test]
    fn prop_restart_delay_monotonic_and_capped(a in 0i32..40, b in 0i32..40) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let d_lo = restart_delay_ms(lo);
        let d_hi = restart_delay_ms(hi);
        prop_assert!(d_lo >= 1_000);
        prop_assert!(d_hi <= 60_000);
        prop_assert!(d_lo <= d_hi);
    }
}
