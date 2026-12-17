//! "Done" and "Snooze" of a reminder notification rewrite the note: a note that is not UTF-8 must
//! stay as it is, and a UTF-8 one must keep every byte of the lines that were not touched.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

const NOTE: &str = "/vault/Zadania.md";

/// "- [ ] Żółw (@2026-12-17 09:00)" and a second line, in Windows-1250.
const CP1250: &[u8] = b"- [ ] \xaf\xf3\xb3w (@2026-12-17 09:00)\r\n- za\xbf\xf3\xb3\xe6\r\n";

fn today() -> Date {
    date(2026, 12, 17)
}

/// A shell over a notebook holding `note`, at 2026-12-17 09:00 UTC.
fn shell_with(note: &[u8]) -> (MemFs, AppShell) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(NOTE, note, None);
    let now = today().at(9, 0, 0, 0);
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

fn bytes(fs: &MemFs) -> Vec<u8> {
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut fs.open_read(NOTE).expect("note"), &mut out).expect("read");
    out
}

fn text(fs: &MemFs) -> String {
    String::from_utf8(bytes(fs)).expect("UTF-8")
}

#[test]
fn snooze_leaves_a_note_that_is_not_utf8_alone() {
    let (fs, mut shell) = shell_with(CP1250);

    let result = shell.snooze_reminder_at("Zadania.md", 0, 10);

    assert_eq!(bytes(&fs), CP1250);
    let error = result.expect_err("a note that is not UTF-8 is refused");
    assert!(error.message.contains("not valid UTF-8"), "{error:?}");
}

#[test]
fn complete_leaves_a_note_that_is_not_utf8_alone() {
    let (fs, mut shell) = shell_with(CP1250);

    let result = shell.complete_task_at("Zadania.md", 0, Some(today()));

    assert_eq!(bytes(&fs), CP1250);
    let error = result.expect_err("a note that is not UTF-8 is refused");
    assert!(error.message.contains("not valid UTF-8"), "{error:?}");
}

#[test]
fn a_missing_note_is_still_reported_as_not_found() {
    let (_fs, mut shell) = shell_with(b"- [ ] a\n");

    for result in [
        shell.snooze_reminder_at("Nie ma.md", 0, 10),
        shell.complete_task_at("Nie ma.md", 0, Some(today())),
    ] {
        let error = result.expect_err("no such note");
        assert!(error.message.contains("Page not found"), "{error:?}");
    }
}

#[test]
fn snooze_keeps_bom_crlf_and_the_other_bytes() {
    // The target first (right after the BOM) and in the middle, without and with a final newline.
    for (line, end) in [(0, ""), (0, "\r\n"), (1, ""), (1, "\r\n")] {
        let mut lines = ["- Gęś i żółw  ", "- Kaczka\tąę"];
        let task = "- [ ] Zażółć gęślą jaźń ⏰ 2026-12-17 09:00";
        lines[line] = task;
        let before = format!("\u{feff}{}{end}", lines.join("\r\n"));
        let (fs, mut shell) = shell_with(before.as_bytes());

        let changed = shell.snooze_reminder_at("Zadania.md", line, 10);

        assert!(changed.expect("snooze"));
        assert_eq!(text(&fs), before.replace("09:00", "09:10"));
    }
}

#[test]
fn complete_keeps_bom_crlf_and_the_other_bytes() {
    for (line, end) in [(0, ""), (0, "\r\n"), (1, ""), (1, "\r\n")] {
        let mut lines = ["- Gęś i żółw  ", "- Kaczka\tąę"];
        lines[line] = "- [ ] Zażółć gęślą jaźń";
        let before = format!("\u{feff}{}{end}", lines.join("\r\n"));
        let (fs, mut shell) = shell_with(before.as_bytes());

        let changed = shell.complete_task_at("Zadania.md", line, Some(today()));

        assert!(changed.expect("complete"));
        assert_eq!(
            text(&fs),
            before.replace(
                "- [ ] Zażółć gęślą jaźń",
                "- [x] Zażółć gęślą jaźń ✅ 2026-12-17"
            )
        );
    }
}

/// A recurring reminder and a recurring task add a line rather than rewrite one.
#[test]
fn recurring_reminder_and_task_keep_bom_and_crlf() {
    let before = "\u{feff}- [ ] Śmieci 🔁 every week ⏰ 2026-12-17 09:00\r\n- koniec żółć\r\n";

    let (fs, mut shell) = shell_with(before.as_bytes());
    assert!(
        shell
            .snooze_reminder_at("Zadania.md", 0, 10)
            .expect("snooze")
    );
    assert_eq!(
        text(&fs),
        "\u{feff}- [ ] Śmieci 🔁 every week ⏰ 2026-12-17 09:00\r\n\t- ⏰ 2026-12-17 09:10\r\n- koniec żółć\r\n"
    );

    let (fs, mut shell) = shell_with(before.as_bytes());
    let changed = shell.complete_task_at("Zadania.md", 0, Some(today()));
    assert!(changed.expect("complete"));
    let after = text(&fs);
    assert!(
        after.starts_with("\u{feff}- [ ] Śmieci 🔁 every week"),
        "{after:?}"
    );
    assert!(
        after.ends_with(" ✅ 2026-12-17\r\n- koniec żółć\r\n"),
        "{after:?}"
    );
    assert_eq!(after.matches("\r\n").count(), 3, "{after:?}");
    assert_eq!(after.matches('\n').count(), 3, "{after:?}");
}
