//! The leftovers of interrupted own writes (`tests/core/vault/tst_vault_leftovers.cpp`):
//! `.brulion-tmp-…` files removed when the vault opens — only regular files with our own names,
//! never links or folders, only after a day without a change (the newest of the modification,
//! metadata change and creation times), only in the folders the vault lists and in History's
//! folders — and never seen as notes meanwhile.

mod common;

use brulion_vault::util::{is_leftover_temp_name, remove_leftover_temp};
use brulion_vault::{MemFs, VaultFs};
use common::*;
use proptest::prelude::*;

const TEMP: &str = ".brulion-tmp-0123456789abcdef";
const HOUR_MS: i64 = 60 * 60 * 1000;

/// A file written now (its metadata and creation times are now, whatever its modification time).
fn plant(fs: &MemFs, abs: &str, bytes: &[u8]) {
    assert!(fs.write_file(abs, bytes, None), "{abs}");
}

fn plant_default(fs: &MemFs, abs: &str) {
    plant(fs, abs, "- przerwany zapis: zażółć gęślą jaźń\n".as_bytes());
}

/// The vault's clock `hours` after now (the planted files' times are now).
fn clock_in(f: &Fixture, hours: i64) {
    f.clock.set_ms(f.fs.now_ms() + hours * HOUR_MS);
}

fn names() -> Vec<(&'static str, &'static str, bool)> {
    vec![
        ("own write", TEMP, true),
        ("own write, zeros", ".brulion-tmp-0000000000000000", true),
        (
            "Android journal append",
            ".brulion-tmp-3f2504e0-4f89-41d3-9a0c-0305e82c3301",
            true,
        ),
        ("backup case probe", ".brulion-tmp-CaseProbe-aB3dE9", true),
        // A case-only rename's name (base 36, at most 13 digits): a note or a folder waits there.
        ("case rename", ".brulion-tmp-3w5e11264sgsg", false),
        ("case rename, short", ".brulion-tmp-z1", false),
        ("15 digits", ".brulion-tmp-0123456789abcde", false),
        ("17 digits", ".brulion-tmp-0123456789abcdef0", false),
        ("upper case", ".brulion-tmp-0123456789ABCDEF", false),
        ("extension", ".brulion-tmp-0123456789abcdef.md", false),
        ("prefix inside", "x.brulion-tmp-0123456789abcdef", false),
        ("test probe", ".brulion-tmp-probe", false),
        (
            "UUID, upper case",
            ".brulion-tmp-3F2504E0-4F89-41D3-9A0C-0305E82C3301",
            false,
        ),
        ("case probe, 5", ".brulion-tmp-CaseProbe-aB3dE", false),
        ("QSaveFile's", "Zakupy.md.aB3dE9", false),
        ("Syncthing's", ".syncthing.Zakupy.md.tmp", false),
        ("a note", "Żółw.md", false),
        ("Polish digits", ".brulion-tmp-0123456789abcdeż", false),
    ]
}

#[test]
fn names_of_leftovers() {
    for (row, name, leftover) in names() {
        assert_eq!(is_leftover_temp_name(name), leftover, "{row}");
    }
}

// Each kind of leftover by name, old enough: removed at open; the others stay.
#[test]
fn removed_at_open() {
    for (row, name, leftover) in names() {
        let mut f = Fixture::new();
        f.write("Notatka.md", "- treść\n");
        plant_default(&f.fs, &f.abs(name));
        clock_in(&f, 25);
        assert!(f.open());
        assert_eq!(f.exists_behind(name), !leftover, "{row}");
        assert_eq!(f.read("Notatka.md"), "- treść\n".as_bytes());
        assert!(f.changes().is_empty());
    }
}

// Where: every folder the vault lists (the config folder too); not the ignored folders it never
// lists, not behind a link to a folder outside that it does not follow.
#[test]
fn where_they_are_removed() {
    let mut f = Fixture::new();
    f.write("Projekty/Dom/Plan.md", "- plan\n");
    let removed = [
        TEMP.to_string(),
        format!("Projekty/{TEMP}"),
        format!("Projekty/Dom/{TEMP}"),
        format!(".brulion/{TEMP}"),
    ];
    let kept = [
        format!(".trash/{TEMP}"),
        format!(".git/{TEMP}"),
        format!("node_modules/x/{TEMP}"),
    ];
    for rel in removed.iter().chain(kept.iter()) {
        plant_default(&f.fs, &f.abs(rel));
    }
    // A linked folder outside the vault (not followed): what lies there is not the vault's.
    let outside = format!("{TMP}/zewnątrz");
    plant_default(&f.fs, &format!("{outside}/{TEMP}"));
    assert!(f.fs.symlink(&outside, &f.abs("Zewnętrzny")));
    clock_in(&f, 48);
    assert!(f.open());
    for rel in &removed {
        assert!(!f.exists_behind(rel), "{rel}");
    }
    for rel in &kept {
        assert!(f.exists_behind(rel), "{rel}");
    }
    assert!(f.fs.metadata(&format!("{outside}/{TEMP}")).is_some());
    assert_eq!(f.files(), strings(&["Projekty/Dom/Plan.md"]));
}

// How old: a day after the newest of its times. A synced or copied-in file keeps an old
// modification time but its metadata (and creation) time is when it arrived: kept.
#[test]
fn age() {
    let rows: [(&str, i64, i64, bool); 6] = [
        ("fresh", 0, 0, false),
        ("an hour", 1, 0, false),
        ("23 hours", 23, 0, false),
        ("25 hours", 25, 0, true),
        ("old modification time, arrived now", 1, 72, false),
        ("from the future (another clock)", -48, 0, false),
    ];
    for (row, hours, old_mtime, removed) in rows {
        let mut f = Fixture::new();
        let abs = f.abs(TEMP);
        plant_default(&f.fs, &abs);
        if old_mtime > 0 {
            assert!(f.fs.set_mtime(&abs, f.fs.now_ms() - old_mtime * HOUR_MS));
        }
        clock_in(&f, hours);
        assert!(f.open());
        assert_eq!(f.fs.metadata(&abs).is_none(), removed, "{row}");
    }
}

// Never a link (whatever it points to) or a folder with a leftover's name; never a case-only
// rename's note.
#[test]
fn never_links_folders_or_notes() {
    let mut f = Fixture::new();
    f.write("Ważne.md", "- nie ruszać\n");
    assert!(f.fs.mkdir_p(&f.abs(&format!("Archiwum/{TEMP}"))));
    plant_default(&f.fs, &f.abs(&format!("Archiwum/{TEMP}/notatka.md")));
    plant(
        &f.fs,
        &f.abs(".brulion-tmp-3w5e11264sgsg"),
        "- notatka w połowie zmiany nazwy\n".as_bytes(),
    );
    assert!(f.fs.symlink(&f.abs("Ważne.md"), &f.abs(TEMP)));
    let outside = format!("{TMP}/poza");
    plant(
        &f.fs,
        &format!("{outside}/cel.md"),
        "- poza notatnikiem\n".as_bytes(),
    );
    assert!(f.fs.symlink(
        &format!("{outside}/cel.md"),
        &f.abs(".brulion-tmp-fedcba9876543210")
    ));
    clock_in(&f, 100);
    assert!(f.open());
    assert!(
        f.fs.metadata(&f.abs(&format!("Archiwum/{TEMP}")))
            .unwrap()
            .is_dir()
    );
    assert!(f.exists_behind(&format!("Archiwum/{TEMP}/notatka.md")));
    assert_eq!(
        f.read(".brulion-tmp-3w5e11264sgsg"),
        "- notatka w połowie zmiany nazwy\n".as_bytes()
    );
    assert_eq!(f.read("Ważne.md"), "- nie ruszać\n".as_bytes());
    assert!(f.fs.metadata(&f.abs(TEMP)).unwrap().is_symlink);
    assert!(
        f.fs.metadata(&f.abs(".brulion-tmp-fedcba9876543210"))
            .unwrap()
            .is_symlink
    );
    assert_eq!(
        f.fs.file(&format!("{outside}/cel.md")).unwrap(),
        "- poza notatnikiem\n".as_bytes()
    );
    // (The direct call refuses them too: a fresh look right before the removal.)
    let later = brulion_vault::VaultClock::now_ms(f.clock.as_ref());
    assert!(!remove_leftover_temp(
        &f.fs,
        &f.abs(&format!("Archiwum/{TEMP}")),
        later
    ));
    assert!(!remove_leftover_temp(
        &f.fs,
        &f.abs(".brulion-tmp-3w5e11264sgsg"),
        later
    ));
    assert!(!remove_leftover_temp(
        &f.fs,
        &f.abs(&format!("missing/{TEMP}")),
        later
    ));
    assert!(!remove_leftover_temp(&f.fs, &f.abs(TEMP), later));
    assert!(!remove_leftover_temp(
        &f.fs,
        &f.abs(".brulion-tmp-fedcba9876543210"),
        later
    ));
    assert!(f.fs.metadata(&f.abs(TEMP)).unwrap().is_symlink);
}

// History's folders (device state): the leftovers of its index and snapshot writes.
#[test]
fn history_leftovers() {
    let mut f = Fixture::new();
    f.write("Notatka.md", "- treść\n");
    let index = format!("{}/history/index/", f.state());
    let objects = format!("{}/history/objects/", f.state());
    plant(
        &f.fs,
        &format!("{index}{TEMP}"),
        b"{\"path\":\"Notatka.md\"}",
    );
    plant_default(&f.fs, &format!("{objects}.brulion-tmp-00000000deadbeef"));
    plant_default(&f.fs, &format!("{objects}keep.txt"));
    clock_in(&f, 30);
    assert!(f.open());
    assert!(f.fs.metadata(&format!("{index}{TEMP}")).is_none());
    assert!(
        f.fs.metadata(&format!("{objects}.brulion-tmp-00000000deadbeef"))
            .is_none()
    );
    assert!(f.fs.metadata(&format!("{objects}keep.txt")).is_some());
    // The History keeps working afterwards.
    assert!(f.v().write_text(
        "Notatka.md",
        "- nowa treść\n",
        brulion_vault::ChangeSource::User
    ));
    assert_eq!(f.history_contents("Notatka.md"), strings(&["- treść\n"]));
    // A fresh one is left alone (another instance may be writing it).
    plant_default(&f.fs, &format!("{index}{TEMP}"));
    let now = f.fs.now_ms();
    assert_eq!(f.v().history().unwrap().remove_leftovers(now), 0);
    assert!(f.fs.metadata(&format!("{index}{TEMP}")).is_some());
}

// Meanwhile they are never notes: not listed, not reported by the watcher or a rescan, not
// removed by one (only open() removes, and only old ones).
#[test]
fn ignored_meanwhile() {
    let mut f = Fixture::new();
    f.write("Dziennik/2026-11-18.md", "- rano\n");
    assert!(f.open());
    f.v().set_watch_delay(20);
    let watching = f.use_mem_watcher();
    f.v().start_watching();
    plant_default(&f.fs, &f.abs(&format!("Dziennik/{TEMP}")));
    plant_default(&f.fs, &f.abs(TEMP));
    f.deliver_to(&watching);
    f.v().process_pending_events();
    assert!(f.changes().is_empty());
    assert!(f.v().rescan().is_empty());
    assert_eq!(f.files(), strings(&["Dziennik/2026-11-18.md"]));
    assert!(!f.v().exists(&format!("Dziennik/{TEMP}")));
    assert!(f.exists_behind(&format!("Dziennik/{TEMP}")));
}

proptest! {
    /// Only the three shapes of an own leftover's name count: 16 lower-case hex digits, a
    /// lower-case UUID, `CaseProbe-` and six letters or digits.
    #[test]
    fn leftover_names(hex in "[0-9a-f]{16}", other in "[0-9a-zA-Z.-]{0,20}") {
        let own = format!(".brulion-tmp-{hex}");
        prop_assert!(is_leftover_temp_name(&own));
        prop_assert!(!is_leftover_temp_name(&own.to_uppercase()));
        let candidate = format!(".brulion-tmp-{other}");
        let is_hex16 = other.len() == 16 && other.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
        let groups: Vec<&str> = other.split('-').collect();
        let is_uuid = groups.len() == 5
            && groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12])
            && groups.iter().all(|g| g.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
        let is_probe = other.strip_prefix("CaseProbe-").is_some_and(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_alphanumeric()));
        prop_assert_eq!(is_leftover_temp_name(&candidate), is_hex16 || is_uuid || is_probe);
    }
}
