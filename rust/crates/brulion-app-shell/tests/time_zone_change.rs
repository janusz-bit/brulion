//! `AppShell::set_time_zone`: the shell and the open notebook's index follow a change of the
//! local time zone (a laptop that travelled), so note reminders are read at their wall-clock
//! time in the new zone.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_dates::UiLocale;
use brulion_host::testing::FixedClock;
use brulion_reminders::{local, upcoming_notifications};
use brulion_vault::MemFs;
use jiff::ZonedDateTime;
use jiff::civil::date;
use jiff::tz::TimeZone;

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("zone")
}

fn london() -> TimeZone {
    TimeZone::get("Europe/London").expect("zone")
}

fn shell_in(fs: &MemFs, zone: TimeZone) -> AppShell {
    let now = date(2026, 12, 16).at(7, 0, 0, 0);
    let utc_ms = local(now, &zone)
        .expect("local")
        .timestamp()
        .as_millisecond();
    AppShell::new(
        Arc::new(fs.clone()),
        Arc::new(FixedClock::new(now, utc_ms)),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_owned()),
            time_zone: zone,
            ..ShellConfig::default()
        },
    )
}

fn first_reminder(shell: &AppShell, now: &ZonedDateTime) -> (String, String) {
    let index = shell.active_index().expect("open notebook");
    let up = upcoming_notifications(index, now, 14, 64, UiLocale::Polish);
    let n = up.notifications.first().expect("a reminder");
    (n.title.clone(), n.at.timestamp().to_string())
}

#[test]
fn set_time_zone_moves_the_index_and_its_note_reminders_to_the_new_wall_clock() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Notatki");
    fs.write_file(
        "/vault/Notatki/Żółw — łąka.md",
        "- [ ] Zadzwonić do Łukasza — ąćęłńóśźż ⏰ 2026-12-16 09:00\n".as_bytes(),
        None,
    );
    let mut shell = shell_in(&fs, warsaw());
    let now = local(date(2026, 12, 16).at(7, 0, 0, 0), &warsaw()).expect("local");
    assert_eq!(
        first_reminder(&shell, &now),
        (
            "Zadzwonić do Łukasza — ąćęłńóśźż".to_owned(),
            "2026-12-16T08:00:00Z".to_owned()
        )
    );

    assert!(!shell.set_time_zone(warsaw()), "the same zone is no change");
    assert!(shell.set_time_zone(london()));
    assert_eq!(shell.time_zone(), &london());
    assert_eq!(shell.active_index().expect("index").time_zone(), &london());
    // 09:00 in London.
    assert_eq!(first_reminder(&shell, &now).1, "2026-12-16T09:00:00Z");

    // An unnamed POSIX zone (no IANA name) and a fixed offset are compared by their rules.
    let posix = TimeZone::posix("XST-2").expect("posix");
    assert!(shell.set_time_zone(posix.clone()));
    assert!(!shell.set_time_zone(TimeZone::posix("XST-2").expect("posix")));
    assert_eq!(first_reminder(&shell, &now).1, "2026-12-16T07:00:00Z");
    assert!(shell.set_time_zone(TimeZone::fixed(jiff::tz::offset(-5))));
    assert_eq!(
        shell.active_index().expect("index").time_zone(),
        &TimeZone::fixed(jiff::tz::offset(-5))
    );
    assert_eq!(first_reminder(&shell, &now).1, "2026-12-16T14:00:00Z");
}

#[test]
fn set_time_zone_without_a_notebook_only_changes_the_shell() {
    let fs = MemFs::new();
    let mut shell = AppShell::new(
        Arc::new(fs),
        Arc::new(FixedClock::new(
            date(2026, 10, 25).at(12, 0, 0, 0),
            1_793_012_400_000,
        )),
        ShellConfig {
            time_zone: warsaw(),
            ..ShellConfig::default()
        },
    );
    assert!(shell.active_index().is_none());
    assert!(shell.set_time_zone(london()));
    assert_eq!(shell.time_zone(), &london());
}
