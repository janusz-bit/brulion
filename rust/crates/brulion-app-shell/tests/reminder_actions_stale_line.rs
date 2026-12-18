//! "Done" and "Snooze" of a reminder notification find the task again by its identity (the
//! notification id: path, time and text) when lines were added or removed above it between the
//! moment the reminder fired and the tap: they never touch the neighbour that moved into the
//! remembered line, and touch nothing when the task is gone.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig};
use brulion_dates::UiLocale;
use brulion_host::testing::FixedClock;
use brulion_reminders::{ScheduledNotification, local, upcoming_notifications, without_note_text};
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

const NOTE: &str = "/vault/Zadania.md";

fn today() -> Date {
    date(2026, 12, 18)
}

const FIRST: &str = "- [ ] Zadanie ąę ⏰ 2026-12-18 09:00";
const SECOND: &str = "- [ ] Inne zadanie ąćęłńóśźż ⏰ 2026-12-18 10:00";

fn shell_with(note: &str) -> (MemFs, AppShell) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(NOTE, note.as_bytes(), None);
    let now = today().at(8, 0, 0, 0);
    let utc_ms = TimeZone::UTC
        .to_ambiguous_zoned_datetime(now)
        .compatible()
        .expect("zoned utc")
        .timestamp()
        .as_millisecond();
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::new(FixedClock::new(now, utc_ms)),
        ShellConfig {
            platform: PlatformKind::Linux,
            vault_path: Some("/vault".to_owned()),
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    (fs, shell)
}

/// The notification the scheduler fires for the reminder titled `title`.
fn fired(shell: &AppShell, title: &str) -> ScheduledNotification {
    let now = local(today().at(8, 0, 0, 0), &TimeZone::UTC).expect("local");
    let index = shell.active_index().expect("open notebook");
    let up = upcoming_notifications(index, &now, 1, 64, UiLocale::Polish);
    up.notifications
        .into_iter()
        .find(|n| n.title == title)
        .unwrap_or_else(|| panic!("no reminder titled {title:?}"))
}

fn text(fs: &MemFs) -> String {
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut fs.open_read(NOTE).expect("note"), &mut out).expect("read");
    String::from_utf8(out).expect("UTF-8")
}

fn note(lines: &[&str]) -> String {
    format!("{}\r\n", lines.join("\r\n"))
}

#[test]
fn done_finds_the_task_after_a_line_was_inserted_above_it() {
    let (fs, mut shell) = shell_with(&note(&[FIRST, SECOND]));
    let n = fired(&shell, "Zadanie ąę");
    assert_eq!((n.line, n.task_line), (0, Some(0)));
    fs.write_file(NOTE, note(&["# Dziś", FIRST, SECOND]).as_bytes(), None);

    let changed = shell.complete_task_for_reminder(&n, Some(today()));

    assert!(changed.expect("complete"));
    assert_eq!(
        text(&fs),
        note(&[
            "# Dziś",
            "- [x] Zadanie ąę ⏰ 2026-12-18 09:00 ✅ 2026-12-18",
            SECOND
        ])
    );
}

#[test]
fn done_finds_the_task_after_a_line_was_removed_above_it() {
    let (fs, mut shell) = shell_with(&note(&["# Dziś", "akapit", FIRST, SECOND]));
    let n = fired(&shell, "Inne zadanie ąćęłńóśźż");
    assert_eq!(n.task_line, Some(3));
    fs.write_file(NOTE, note(&[FIRST, SECOND]).as_bytes(), None);

    let changed = shell.complete_task_for_reminder(&n, Some(today()));

    assert!(changed.expect("complete"));
    assert_eq!(
        text(&fs),
        note(&[
            FIRST,
            "- [x] Inne zadanie ąćęłńóśźż ⏰ 2026-12-18 10:00 ✅ 2026-12-18"
        ])
    );
}

#[test]
fn done_touches_nothing_when_the_task_is_gone() {
    let (fs, mut shell) = shell_with(&note(&[FIRST, SECOND]));
    let n = fired(&shell, "Zadanie ąę");
    // The first task was deleted: the second one moved into line 0.
    let after = note(&[SECOND]);
    fs.write_file(NOTE, after.as_bytes(), None);

    let changed = shell.complete_task_for_reminder(&n, Some(today()));

    assert!(!changed.expect("refused, not an error"));
    assert_eq!(text(&fs), after);
}

#[test]
fn done_touches_nothing_when_the_task_was_rewritten() {
    let (fs, mut shell) = shell_with(&note(&[FIRST, SECOND]));
    let n = fired(&shell, "Zadanie ąę");
    let after = note(&["- [ ] Zupełnie coś innego ⏰ 2026-12-18 09:00", SECOND]);
    fs.write_file(NOTE, after.as_bytes(), None);

    let changed = shell.complete_task_for_reminder(&n, Some(today()));

    assert!(!changed.expect("refused, not an error"));
    assert_eq!(text(&fs), after);
}

#[test]
fn done_tells_two_tasks_with_one_text_apart_by_their_time() {
    let a = "- [ ] Leki ⏰ 2026-12-18 09:00";
    let b = "- [ ] Leki ⏰ 2026-12-18 10:00";
    let (fs, mut shell) = shell_with(&note(&[a, b]));
    let n = fired(&shell, "Leki");
    let evening = fired_at(&shell, "Leki", 10);
    assert_eq!(n.line, 0);
    fs.write_file(NOTE, note(&["# Dziś", a, b]).as_bytes(), None);

    let changed = shell.complete_task_for_reminder(&evening, Some(today()));

    assert!(changed.expect("complete"));
    assert_eq!(
        text(&fs),
        note(&["# Dziś", a, "- [x] Leki ⏰ 2026-12-18 10:00 ✅ 2026-12-18"])
    );
}

fn fired_at(shell: &AppShell, title: &str, hour: i8) -> ScheduledNotification {
    let now = local(today().at(8, 0, 0, 0), &TimeZone::UTC).expect("local");
    let index = shell.active_index().expect("open notebook");
    let up = upcoming_notifications(index, &now, 1, 64, UiLocale::Polish);
    up.notifications
        .into_iter()
        .find(|n| n.title == title && n.at.hour() == hour)
        .expect("reminder")
}

#[test]
fn done_works_when_the_notification_hides_the_note_text() {
    let (fs, mut shell) = shell_with(&note(&[FIRST, SECOND]));
    let n = without_note_text(&fired(&shell, "Zadanie ąę"), UiLocale::Polish);
    assert_eq!(n.title, "Przypomnienie");
    fs.write_file(NOTE, note(&["# Dziś", FIRST, SECOND]).as_bytes(), None);

    assert!(
        shell
            .complete_task_for_reminder(&n, Some(today()))
            .expect("complete")
    );
    assert!(text(&fs).contains("- [x] Zadanie ąę ⏰ 2026-12-18 09:00 ✅ 2026-12-18\r\n"));
    assert!(text(&fs).contains(&format!("{SECOND}\r\n")));
}

#[test]
fn done_acts_on_the_remembered_line_when_nothing_moved() {
    let (fs, mut shell) = shell_with(&note(&[FIRST, SECOND]));
    let n = fired(&shell, "Inne zadanie ąćęłńóśźż");

    assert!(
        shell
            .complete_task_for_reminder(&n, Some(today()))
            .expect("complete")
    );
    assert_eq!(
        text(&fs),
        note(&[
            FIRST,
            "- [x] Inne zadanie ąćęłńóśźż ⏰ 2026-12-18 10:00 ✅ 2026-12-18"
        ])
    );
}

#[test]
fn snooze_finds_the_reminder_after_a_line_was_inserted_above_it() {
    let (fs, mut shell) = shell_with(&note(&[FIRST, SECOND]));
    let n = fired(&shell, "Zadanie ąę");
    fs.write_file(NOTE, note(&["# Dziś", FIRST, SECOND]).as_bytes(), None);

    let changed = shell.snooze_reminder_for(&n, 10);

    assert!(changed.expect("snooze"));
    assert_eq!(
        text(&fs),
        note(&["# Dziś", "- [ ] Zadanie ąę ⏰ 2026-12-18 08:10", SECOND])
    );
}

#[test]
fn snooze_touches_nothing_when_the_task_is_gone() {
    let (fs, mut shell) = shell_with(&note(&[FIRST, SECOND]));
    let n = fired(&shell, "Zadanie ąę");
    let after = note(&[SECOND]);
    fs.write_file(NOTE, after.as_bytes(), None);

    let changed = shell.snooze_reminder_for(&n, 10);

    assert!(!changed.expect("refused, not an error"));
    assert_eq!(text(&fs), after);
}

#[test]
fn snooze_twice_on_one_notification_moves_the_reminder_once() {
    let (fs, mut shell) = shell_with(&note(&[FIRST, SECOND]));
    let n = fired(&shell, "Zadanie ąę");

    assert!(shell.snooze_reminder_for(&n, 10).expect("snooze"));
    let once = text(&fs);
    // The reminder now has another time: the old notification no longer names it.
    assert!(!shell.snooze_reminder_for(&n, 10).expect("refused"));
    assert_eq!(text(&fs), once);
}

#[test]
fn a_note_that_is_not_utf8_stays_untouched() {
    let cp1250: &[u8] =
        b"- [ ] \xaf\xf3\xb3w \xe2\x8f\xb0 2026-12-18 09:00\r\n- za\xbf\xf3\xb3\xe6\r\n";
    let (fs, mut shell) = shell_with(&note(&[FIRST]));
    let n = fired(&shell, "Zadanie ąę");
    fs.write_file(NOTE, cp1250, None);

    let err = shell
        .complete_task_for_reminder(&n, Some(today()))
        .expect_err("refused");

    assert!(err.message.contains("not valid UTF-8"), "{err:?}");
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut fs.open_read(NOTE).expect("note"), &mut out).expect("read");
    assert_eq!(out, cp1250);
}

/// A reminder written as a bare child bullet belongs to the task above it: "Done" completes that
/// task (not the bullet, not the neighbour), also after the lines moved.
#[test]
fn done_finds_a_task_whose_reminder_is_a_child_bullet() {
    let task = "- [ ] Zadzwonić do Łukasza ąę";
    let child = "  - ⏰ 2026-12-18 09:00";
    let (fs, mut shell) = shell_with(&note(&[task, child, SECOND]));
    let n = fired(&shell, "Zadzwonić do Łukasza ąę");
    assert_eq!((n.line, n.task_line), (1, Some(0)));
    fs.write_file(
        NOTE,
        note(&["# Dziś", "", task, child, SECOND]).as_bytes(),
        None,
    );

    let changed = shell.complete_task_for_reminder(&n, Some(today()));

    assert!(changed.expect("complete"));
    assert_eq!(
        text(&fs),
        note(&[
            "# Dziś",
            "",
            "- [x] Zadzwonić do Łukasza ąę ✅ 2026-12-18",
            child,
            SECOND
        ])
    );
}
