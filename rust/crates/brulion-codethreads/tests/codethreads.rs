//! `tst_codethreads.cpp` ported function by function, every row: the state a thread page's
//! frontmatter gives; settling, snoozing, waking and a new message's reactivation as content edits
//! that keep everything else byte for byte; the sidebar's section of each mix of states; snooze
//! presets and times in words (Polish and English); inactivity's settling and what holds it; pull
//! requests; worktree cleanup; times read.

use brulion_codethreads::*;
use brulion_dates::Now;
use jiff::civil::DateTime;

const PAGE: &str = "---\nproject: sklep\nbranch: brulion/rabat\n---\n- 🧑 Dodaj rabat 10% — żółw\n";

/// "yyyy-MM-dd HH:mm" ("": none).
fn at(text: &str) -> Option<DateTime> {
    parse_time(text).filter(|_| text.len() == 16)
}

fn t(text: &str) -> DateTime {
    at(text).unwrap()
}

fn formatted(time: Option<DateTime>) -> String {
    time.map_or(String::new(), format_time)
}

/// A wall-clock moment without a zone (the C++ test runs in its system's zone, at times no
/// change of the clocks touches).
fn now(text: &str) -> Now {
    Now::floating(t(text))
}

#[test]
fn state_read() {
    let rows = [
        ("none", PAGE, "", "", false),
        (
            "no frontmatter",
            "- 🧑 settled: 2026-11-28 10:00\n",
            "",
            "",
            false,
        ),
        (
            "settled",
            "---\nproject: a\nsettled: 2026-11-28 10:15\n---\n- 🧑 x\n",
            "2026-11-28 10:15",
            "",
            false,
        ),
        (
            "snoozed, quoted, T",
            "---\nsnoozed: \"2026-11-28T18:00:00\"\n---\n",
            "",
            "2026-11-28 18:00",
            false,
        ),
        (
            "bare date",
            "---\nsnoozed: 2026-12-01\n---\n",
            "",
            "2026-12-01 00:00",
            false,
        ),
        ("never", "---\nauto-settle: never\n---\n", "", "", true),
        (
            "never, other case",
            "---\nAuto-Settle: Never\n---\n",
            "",
            "",
            true,
        ),
        (
            "auto-settle other value",
            "---\nauto-settle: yes\n---\n",
            "",
            "",
            false,
        ),
        (
            "malformed times",
            "---\nsettled: wczoraj\nsnoozed: 2026-13-40 25:00\n---\n",
            "",
            "",
            false,
        ),
        (
            "CRLF",
            "---\r\nsettled: 2026-11-28 10:15\r\n---\r\n",
            "2026-11-28 10:15",
            "",
            false,
        ),
        (
            "after the frontmatter",
            "---\nproject: a\n---\nsettled: 2026-11-28 10:15\n",
            "",
            "",
            false,
        ),
    ];
    for (name, content, settled, snoozed, never) in rows {
        let s = read_state(content);
        assert_eq!(formatted(s.settled), settled, "{name}");
        assert_eq!(formatted(s.snoozed_until), snoozed, "{name}");
        assert_eq!(s.never_auto_settle, never, "{name}");
    }
}

#[test]
fn settle_and_back() {
    let settled = settle(PAGE, t("2026-11-28 10:15"));
    assert_eq!(
        settled,
        "---\nproject: sklep\nbranch: brulion/rabat\nsettled: 2026-11-28 10:15\n---\n- 🧑 Dodaj rabat 10% — żółw\n"
    );
    assert_eq!(unsettle(&settled), PAGE);
    // Settling twice: the time replaced in place, one line.
    let again = settle(&settled, t("2026-11-29 08:00"));
    assert_eq!(read_state(&again).settled, at("2026-11-29 08:00"));
    assert_eq!(again.matches("settled:").count(), 1);
    assert_eq!(unsettle(PAGE), PAGE);
}

#[test]
fn settle_takes_the_snooze_away() {
    let snoozed = snooze(PAGE, at("2026-11-28 18:00"));
    assert!(read_state(&snoozed).snoozed_until.is_some());
    let s = read_state(&settle(&snoozed, t("2026-11-28 12:00")));
    assert!(s.settled.is_some());
    assert!(s.snoozed_until.is_none());
}

#[test]
fn snooze_takes_the_settling_away() {
    let s = read_state(&snooze(
        &settle(PAGE, t("2026-11-28 10:00")),
        at("2026-11-28 18:00"),
    ));
    assert!(s.settled.is_none());
    assert_eq!(s.snoozed_until, at("2026-11-28 18:00"));
    assert_eq!(wake(&snooze(PAGE, at("2026-11-28 18:00"))), PAGE);
    assert_eq!(snooze(&snooze(PAGE, at("2026-11-28 18:00")), None), PAGE);
}

#[test]
fn page_without_frontmatter() {
    let plain = "- 🧑 Cześć\n";
    let settled = settle(plain, t("2026-11-28 10:15"));
    assert_eq!(read_state(&settled).settled, at("2026-11-28 10:15"));
    assert!(settled.ends_with(plain));
}

#[test]
fn crlf_kept() {
    let page = "---\r\nproject: a\r\n---\r\n- 🧑 x\r\n";
    let settled = settle(page, t("2026-11-28 10:15"));
    assert_eq!(
        settled,
        "---\r\nproject: a\r\nsettled: 2026-11-28 10:15\r\n---\r\n- 🧑 x\r\n"
    );
    assert_eq!(unsettle(&settled), page);
}

#[test]
fn never_auto_settle() {
    let never = set_never_auto_settle(PAGE, true);
    assert!(read_state(&never).never_auto_settle);
    assert_eq!(set_never_auto_settle(&never, false), PAGE);
    assert_eq!(set_never_auto_settle(PAGE, false), PAGE);
}

#[test]
fn reactivated_by_a_message() {
    let both = "---\nproject: a\nsettled: 2026-11-28 10:15\nsnoozed: 2026-11-28 18:00\nauto-settle: never\n---\n- 🧑 x\n";
    assert_eq!(
        reactivated(both),
        "---\nproject: a\nauto-settle: never\n---\n- 🧑 x\n"
    );
    assert_eq!(reactivated(PAGE), PAGE);
}

#[test]
fn sections() {
    // (now: 2026-11-28 12:00)
    let rows = [
        ("plain", "", "", false, false, false, "active"),
        ("pinned", "", "", true, false, false, "pinned"),
        (
            "archived wins",
            "2026-11-28 10:00",
            "",
            true,
            true,
            false,
            "archived",
        ),
        (
            "settled",
            "2026-11-28 10:00",
            "",
            false,
            false,
            false,
            "settled",
        ),
        (
            "settled and pinned",
            "2026-11-28 10:00",
            "",
            true,
            false,
            false,
            "settled",
        ),
        (
            "snoozed ahead",
            "",
            "2026-11-28 18:00",
            false,
            false,
            false,
            "snoozed",
        ),
        (
            "snooze over",
            "",
            "2026-11-28 11:59",
            false,
            false,
            false,
            "active",
        ),
        (
            "snooze ends now",
            "",
            "2026-11-28 12:00",
            false,
            false,
            false,
            "active",
        ),
        (
            "snoozed, pinned",
            "",
            "2026-11-28 18:00",
            true,
            false,
            false,
            "snoozed",
        ),
        (
            "snooze over, pinned",
            "",
            "2026-11-28 11:00",
            true,
            false,
            false,
            "pinned",
        ),
        (
            "snoozed but asks",
            "",
            "2026-11-28 18:00",
            false,
            false,
            true,
            "active",
        ),
        (
            "settled, asks",
            "2026-11-28 10:00",
            "",
            false,
            false,
            true,
            "active",
        ),
    ];
    for (name, settled, snoozed, pinned, archived, needs_user, section) in rows {
        let s = State {
            settled: at(settled),
            snoozed_until: at(snoozed),
            never_auto_settle: false,
        };
        let f = Facts {
            pinned,
            archived,
            needs_user,
        };
        assert_eq!(
            section_name(section_of(&s, &f, t("2026-11-28 12:00"))),
            section,
            "{name}"
        );
    }
}

#[test]
fn section_names() {
    assert_eq!(section_name(Section::Pinned), "pinned");
    assert_eq!(section_name(Section::Active), "active");
    assert_eq!(section_name(Section::Snoozed), "snoozed");
    assert_eq!(section_name(Section::Settled), "settled");
    assert_eq!(section_name(Section::Archived), "archived");
}

#[test]
fn snooze_ends() {
    // (now: Saturday 2026-11-28 12:00)
    let rows = [
        ("1h", "1h", "2026-11-28 13:00"),
        ("3h", "3h", "2026-11-28 15:00"),
        ("evening", "evening", "2026-11-28 18:00"),
        ("tomorrow", "tomorrow", "2026-11-29 09:00"),
        ("monday", "monday", "2026-11-30 09:00"),
        ("Polish words", "jutro o 18", "2026-11-29 18:00"),
        ("Polish offset", "za 2 godziny", "2026-11-28 14:00"),
        ("English", "in 30 minutes", "2026-11-28 12:30"),
        ("a day: 9:00", "1 grudnia", "2026-12-01 09:00"),
        ("digits", "2026-12-03 07:45", "2026-12-03 07:45"),
        ("past", "wczoraj o 9", ""),
        ("now itself", "2026-11-28 12:00", ""),
        ("today without time", "dziś", ""),
        ("nothing", "kiedyś tam", ""),
        ("empty", "", ""),
    ];
    for (name, preset, end) in rows {
        assert_eq!(
            formatted(snooze_end(preset, &now("2026-11-28 12:00"))),
            end,
            "{name}"
        );
    }
}

#[test]
fn evening_after_six() {
    assert_eq!(
        formatted(snooze_end("evening", &now("2026-11-28 19:30"))),
        "2026-11-29 18:00"
    );
    assert_eq!(
        formatted(snooze_end("monday", &now("2026-11-30 08:00"))),
        "2026-12-07 09:00"
    );
    // At 18:00 itself: tomorrow's evening, never a snooze of nothing.
    assert_eq!(
        formatted(snooze_end("evening", &now("2026-11-28 18:00"))),
        "2026-11-29 18:00"
    );
    // Hours to the second.
    let start = jiff::civil::date(2026, 11, 28).at(12, 0, 30, 0);
    let n = Now::floating(start);
    assert_eq!(
        snooze_end("1h", &n),
        Some(jiff::civil::date(2026, 11, 28).at(13, 0, 30, 0))
    );
    assert_eq!(
        snooze_end("3h", &n),
        Some(jiff::civil::date(2026, 11, 28).at(15, 0, 30, 0))
    );
    // (Rust only) elapsed hours across a change of the clocks: 01:30 + 1h is 03:30 in Warsaw on
    // the spring-forward night.
    let warsaw = jiff::tz::TimeZone::get("Europe/Warsaw").unwrap();
    let spring = Now::new(jiff::civil::date(2026, 3, 29).at(1, 30, 0, 0), warsaw);
    assert_eq!(formatted(snooze_end("1h", &spring)), "2026-03-29 03:30");
}

#[test]
fn inactivity() {
    // (now: 2026-11-28 12:00); state 0 plain, 1 settled, 2 never, 3 archived
    let rows = [
        ("8 days", "2026-11-20 11:00", 7, false, 0, true),
        ("exactly 7 days", "2026-11-21 12:00", 7, false, 0, true),
        ("6 days", "2026-11-22 12:00", 7, false, 0, false),
        ("off", "2026-01-01 12:00", 0, false, 0, false),
        ("a day", "2026-11-26 12:00", 1, false, 0, true),
        ("busy", "2026-11-01 12:00", 7, true, 0, false),
        ("settled already", "2026-11-01 12:00", 7, false, 1, false),
        ("never", "2026-11-01 12:00", 7, false, 2, false),
        ("archived", "2026-11-01 12:00", 7, false, 3, false),
        ("no time", "", 7, false, 0, false),
    ];
    for (name, last, days, busy, state, settles) in rows {
        let s = State {
            settled: if state == 1 {
                at("2026-11-02 10:00")
            } else {
                None
            },
            snoozed_until: None,
            never_auto_settle: state == 2,
        };
        let f = Facts {
            archived: state == 3,
            ..Facts::default()
        };
        assert_eq!(
            settles_from_inactivity(&s, &f, at(last), t("2026-11-28 12:00"), days, busy),
            settles,
            "{name}"
        );
    }
}

#[test]
fn pull_request_states() {
    assert_eq!(pull_request_of("open"), PullRequest::Open);
    assert_eq!(pull_request_of("draft"), PullRequest::Open);
    assert_eq!(pull_request_of("MERGED"), PullRequest::Merged);
    assert_eq!(pull_request_of("closed"), PullRequest::Closed);
    assert_eq!(pull_request_of(""), PullRequest::None);
    assert_eq!(pull_request_of("zamknięty"), PullRequest::None);
}

#[test]
fn settles_from_pull_request_rows() {
    let rows = [
        ("merged", PullRequest::Merged, 0, false, true),
        ("closed", PullRequest::Closed, 0, false, true),
        ("open", PullRequest::Open, 0, false, false),
        ("none", PullRequest::None, 0, false, false),
        ("merged, busy", PullRequest::Merged, 0, true, false),
        ("merged, settled", PullRequest::Merged, 1, false, false),
        ("merged, never", PullRequest::Merged, 2, false, false),
        ("merged, archived", PullRequest::Merged, 3, false, false),
    ];
    for (name, pr, state, busy, settles) in rows {
        let s = State {
            settled: if state == 1 {
                at("2026-11-20 10:00")
            } else {
                None
            },
            snoozed_until: None,
            never_auto_settle: state == 2,
        };
        let f = Facts {
            archived: state == 3,
            ..Facts::default()
        };
        assert_eq!(
            settles_from_pull_request(&s, &f, pr, busy),
            settles,
            "{name}"
        );
    }
}

#[test]
fn cleanup_setting() {
    assert_eq!(cleanup_of("never"), Cleanup::Never);
    assert_eq!(cleanup_of("merged"), Cleanup::Merged);
    assert_eq!(cleanup_of("7"), Cleanup::Days(7));
    assert_eq!(cleanup_of("30"), Cleanup::Days(30));
    assert_eq!(cleanup_of("1"), Cleanup::Days(1));
    assert_eq!(cleanup_of("0"), Cleanup::Never);
    assert_eq!(cleanup_of("-3"), Cleanup::Never);
    assert_eq!(cleanup_of("jutro"), Cleanup::Never);
    assert_eq!(cleanup_of(""), Cleanup::Never);
}

#[test]
fn removes_worktree_rows() {
    // (now: 2026-11-28 12:00)
    use PullRequest::*;
    let rows = [
        (
            "merged",
            "2026-11-28 11:00",
            Merged,
            "merged",
            0,
            false,
            true,
        ),
        (
            "merged, days",
            "2026-11-28 11:00",
            Merged,
            "7",
            0,
            false,
            true,
        ),
        (
            "open, merged only",
            "2026-11-01 11:00",
            Open,
            "merged",
            0,
            false,
            false,
        ),
        (
            "closed is no merge",
            "2026-11-28 11:00",
            Closed,
            "merged",
            0,
            false,
            false,
        ),
        (
            "7 days settled",
            "2026-11-21 12:00",
            None,
            "7",
            0,
            false,
            true,
        ),
        (
            "6 days settled",
            "2026-11-22 12:00",
            Open,
            "7",
            0,
            false,
            false,
        ),
        ("not settled", "", Merged, "merged", 0, false, false),
        ("changes", "2026-11-01 11:00", Merged, "7", 1, false, false),
        (
            "check failed",
            "2026-11-01 11:00",
            Merged,
            "7",
            -1,
            false,
            false,
        ),
        (
            "another thread there",
            "2026-11-01 11:00",
            Merged,
            "7",
            0,
            true,
            false,
        ),
        (
            "never",
            "2026-11-01 11:00",
            Merged,
            "never",
            0,
            false,
            false,
        ),
    ];
    for (name, settled, pr, setting, changes, others, removes) in rows {
        let s = State {
            settled: at(settled),
            ..State::default()
        };
        assert_eq!(
            removes_worktree(
                &s,
                pr,
                cleanup_of(setting),
                t("2026-11-28 12:00"),
                changes,
                others
            ),
            removes,
            "{name}"
        );
    }
}

#[test]
fn removes_idle_worktree_rows() {
    let rows = [
        ("old enough", "2026-08-30 12:00", 90, 0, false, true),
        ("a minute short", "2026-08-30 12:01", 90, 0, false, false),
        ("off", "2025-01-01 00:00", 0, 0, false, false),
        ("one day", "2026-11-27 12:00", 1, 0, false, true),
        ("changes", "2025-01-01 00:00", 30, 1, false, false),
        ("running", "2025-01-01 00:00", 30, 0, true, false),
        ("no activity known", "", 30, 0, false, false),
    ];
    for (name, last, days, changes, running, removes) in rows {
        assert_eq!(
            removes_idle_worktree(at(last), days, t("2026-11-28 12:00"), changes, running),
            removes,
            "{name}"
        );
    }
}

#[test]
fn times_read() {
    let rows = [
        ("canonical", "2026-11-28 10:15", "2026-11-28 10:15"),
        ("T, seconds", "2026-11-28T10:15:30", "2026-11-28 10:15"),
        ("single quotes", "'2026-11-28 10:15'", "2026-11-28 10:15"),
        ("spaces", "  2026-11-28 10:15  ", "2026-11-28 10:15"),
        ("date", "2026-11-28", "2026-11-28 00:00"),
        ("words", "jutro", ""),
        ("empty", "", ""),
        ("one quote", "\"2026-11-28 10:15", ""),
        ("double quotes", "\"2026-11-28 10:15\"", "2026-11-28 10:15"),
        ("two kinds of quotes", "\"2026-11-28 10:15'", ""),
        // (Rust only, Qt's reading pinned) a sign, a negative year, year 0, one digit.
        ("plus sign", "+2026-11-28 10:15", "2026-11-28 10:15"),
        ("before Christ", "-2026-11-28 10:15", "-2026-11-28 10:15"),
        ("year 0", "0000-11-28 10:15", ""),
        ("one-digit hour", "2026-11-28 9:15", ""),
        ("24:00", "2026-11-28 24:00", ""),
        ("seconds after a space", "2026-11-28 10:15:30", ""),
        ("60 seconds", "2026-11-28T10:15:60", ""),
    ];
    for (name, value, time) in rows {
        assert_eq!(formatted(parse_time(value)), time, "{name}");
    }
}
