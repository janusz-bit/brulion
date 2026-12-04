//! The task helpers (`taskhelpers.h`): no C++ test calls them directly (the controller's and the
//! planning views' tests reach them through the host); these rows pin `stopTaskClocksIn` and the
//! dependency resolver, and the oracle (`tests/helpers_oracle.rs`) checks `stopTaskClocksIn`
//! against the C++ on generated pages.

use std::sync::Arc;

use brulion_app_editor::taskhelpers::{stop_task_clocks_in, task_dependency_resolver};
use brulion_markdown::{Task, TaskDependencyView, VaultConfig, parse_note};
use jiff::civil::date;
use jiff::tz::TimeZone;

const PAGE: &str = "- DOING Napisać raport\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]\n  :END:\n\
- [ ] Zażółć gęślą\n- DOING Druga\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 11:00:00]\n  :END:\n";

#[test]
fn every_running_clock_stops() {
    let now = date(2026, 11, 3).at(11, 30, 0, 0);
    let out = stop_task_clocks_in(PAGE, now, &TimeZone::UTC, None);
    assert_eq!(
        out,
        "- DOING Napisać raport\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 11:30:00] =>  01:30:00\n  :END:\n\
- [ ] Zażółć gęślą\n- DOING Druga\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 11:00:00]--[2026-11-03 Tue 11:30:00] =>  00:30:00\n  :END:\n"
    );
}

#[test]
fn the_kept_block_runs_on() {
    let now = date(2026, 11, 3).at(11, 30, 0, 0);
    let out = stop_task_clocks_in(PAGE, now, &TimeZone::UTC, Some(5));
    assert!(out.contains("CLOCK: [2026-11-03 Tue 10:00:00]--"));
    assert!(out.contains("CLOCK: [2026-11-03 Tue 11:00:00]\n"));
    // A line that is no task's first line keeps nothing.
    let out = stop_task_clocks_in(PAGE, now, &TimeZone::UTC, Some(6));
    assert!(!out.contains("CLOCK: [2026-11-03 Tue 11:00:00]\n"));
}

#[test]
fn crlf_and_no_clock_unchanged() {
    let now = date(2026, 11, 3).at(11, 30, 0, 0);
    let crlf = PAGE.replace('\n', "\r\n");
    let out = stop_task_clocks_in(&crlf, now, &TimeZone::UTC, None);
    assert!(!out.replace("\r\n", "").contains('\n')); // every line break still CRLF
    assert!(out.contains("=>  00:30:00\r\n"));
    let plain = "- [ ] Zadanie\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:05:00] =>  00:05:00\n  :END:\n";
    assert_eq!(stop_task_clocks_in(plain, now, &TimeZone::UTC, None), plain);
    assert_eq!(stop_task_clocks_in("", now, &TimeZone::UTC, None), "");
}

#[test]
fn a_clock_across_daylight_saving_counts_real_hours() {
    let zone = TimeZone::get("Europe/Warsaw").unwrap();
    let page = "- DOING Noc\n  :LOGBOOK:\n  CLOCK: [2026-03-29 Sun 01:00:00]\n  :END:\n";
    let out = stop_task_clocks_in(page, date(2026, 3, 29).at(4, 0, 0, 0), &zone, None);
    assert!(out.contains("=>  02:00:00"), "{out}");
}

#[test]
fn dependency_resolver() {
    let note = parse_note(
        "",
        "- [ ] Kupić mleko 🆔 mleko\n- [x] Zrobione 🆔 gotowe\n- [-] Anulowane 🆔 nie\n",
        &VaultConfig::default(),
        &TimeZone::UTC,
    );
    let tasks: Vec<Arc<Task>> = note.tasks.clone();
    let resolve =
        task_dependency_resolver(move |id: &str| tasks.iter().find(|t| t.id == id).cloned());
    assert_eq!(
        resolve("mleko"),
        Some(TaskDependencyView {
            text: "Kupić mleko".into(),
            open: true
        })
    );
    assert_eq!(resolve("gotowe").map(|v| v.open), Some(false));
    assert_eq!(resolve("nie").map(|v| v.open), Some(false));
    assert_eq!(resolve("brak"), None);
}
