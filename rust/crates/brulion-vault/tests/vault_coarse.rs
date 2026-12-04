//! Storage whose file times cannot tell two writes apart, and writes racing the vault's own
//! (`tests/core/vault/tst_vault_coarse.cpp`): the compare-and-swap of a save against another
//! program's write that keeps size and time; the stat of a file written within the last tick
//! (`note_unsettled()`); renames refused for a moment; a failing sync; the probe of a folder's
//! clock and another program's change in the tick of an own save's temporary file.
//!
//! The C++ simulates coarse times with a file sync that cuts the temporary file's time, files
//! written with whole-second times, rewrites that put the exact time back, and a stamp filter whose
//! folder clock ticks when told; here the file system in memory does each of them
//! (`Stamps::Coarse`, whole-millisecond times, `rewrite_keeping_stamp`, `Stamps::Tick` with a tick
//! before the vault's renames).

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

use brulion_vault::util::{self, FolderClock, ReadMark};
use brulion_vault::{AsyncTextWrite, ChangeSource, MemFs, Stamps, Vault, VaultFs, WriteOutcome};
use common::*;

/// The vault's clock set to the file system's now (the C++'s `clock.now = currentDateTime()`).
fn clock_to_disk(f: &Fixture) {
    f.clock.set_ms(f.fs.now_stamp().div_euclid(1_000_000));
}

/// A file of another program with a whole-second time `seconds_ago` before the vault's now.
fn write_coarse(f: &Fixture, rel: &str, bytes: &[u8], seconds_ago: i64) {
    let now = brulion_vault::VaultClock::now_ms(f.clock.as_ref());
    let second = now.div_euclid(1000) * 1000 - seconds_ago * 1000;
    f.write_at(rel, bytes, second);
}

/// A file with a fine-grained time `offset_ms` from the file system's now.
fn plant_fine(f: &Fixture, rel: &str, bytes: &[u8], offset_ms: i64) {
    f.write(rel, bytes);
    let stamp = f.fs.now_stamp() + offset_ms * 1_000_000 + 123_000;
    assert!(f.fs.set_mtime_ns(&f.abs(rel), stamp));
    assert!(util::fine_mtime(&f.fs, &f.abs(rel)).is_some());
}

fn has_temp(f: &Fixture) -> bool {
    f.disk_files().iter().any(|p| p.contains(".brulion-tmp-"))
}

/// "async thread", "async inline" or "sync": a save of `next` over `expected`.
fn save(f: &mut Fixture, mode: &str, path: &str, next: &str, expected: &str) -> WriteOutcome {
    if mode == "sync" {
        return f
            .v()
            .write_text_if_unchanged(path, next, expected, ChangeSource::User);
    }
    let ticket = f
        .v()
        .write_text_if_unchanged_async(AsyncTextWrite::new(path, next, expected));
    f.v().wait_for_writes();
    f.outcome(ticket).unwrap_or(WriteOutcome::Failed)
}

// When equal stamps prove a file unchanged since a read: fine-grained, and old already then.
#[test]
fn stamps_vouch() {
    let rows: [(&str, bool, bool, i64, i64, bool); 8] = [
        ("old fine stamp", true, true, 10_000, 0, true),
        ("a second old", true, true, 1000, 0, true),
        ("written just before the read", true, true, 20, 0, false),
        ("two ticks old", true, true, 99, 0, false),
        ("old, but the save took long", true, true, 300, 250, false),
        ("from the future", true, true, -5000, 0, false),
        ("coarse", false, true, 10_000, 0, false),
        ("no clock of the file system", true, false, 10_000, 0, false),
    ];
    for (name, fine, has_now, age_ms, since_read_ms, vouches) in rows {
        let fs = MemFs::new();
        let stamp: i64 = 1_763_456_789_123_456_789;
        let mark = ReadMark {
            fine_mtime: fine.then_some(stamp),
            since_ns: Some(fs.monotonic_ns()),
            ..Default::default()
        };
        if since_read_ms > 0 {
            fs.advance_ns(since_read_ms * 1_000_000);
        }
        let now = has_now.then_some(stamp + age_ms * 1_000_000);
        assert_eq!(
            util::stamps_vouch(&fs, &mark, mark.fine_mtime, now),
            vouches,
            "{name}"
        );
    }
}

// still_as_read(): the kind, size and times — and the bytes, where the stamps cannot tell.
#[test]
fn still_as_read() {
    let f = Fixture::new();
    let fs = &f.fs;
    let abs = f.abs("Zakupy.md");
    let old = fs.now_stamp() + 777; // (a fine "now")

    // Absent, and still or no longer.
    let absent = util::mark_before_read(fs, &abs);
    assert!(absent.absent);
    assert!(util::still_as_read(fs, &abs, &absent, None));
    write_coarse(&f, "Zakupy.md", b"- chleb\n", 0);
    assert!(!util::still_as_read(fs, &abs, &absent, None));

    // Coarse: the same stat with other bytes is a change, with the same bytes none.
    let mut coarse = util::mark_before_read(fs, &abs);
    assert!(!coarse.absent);
    assert!(coarse.fine_mtime.is_none());
    coarse.bytes = b"- chleb\n".to_vec();
    assert!(util::still_as_read(fs, &abs, &coarse, Some(old)));
    assert!(fs.rewrite_keeping_stamp(&abs, b"- mleko\n"));
    assert!(!util::still_as_read(fs, &abs, &coarse, Some(old)));
    assert!(fs.rewrite_keeping_stamp(&abs, b"- chleb\n"));
    assert!(util::still_as_read(fs, &abs, &coarse, Some(old)));
    // Another size or time: a change, whatever the bytes.
    write_coarse(&f, "Zakupy.md", "- chleb\n- masło\n".as_bytes(), 0);
    assert!(!util::still_as_read(fs, &abs, &coarse, Some(old)));

    // Fine and old: the stat vouches (the bytes are not read).
    assert!(fs.remove_file(&abs));
    plant_fine(&f, "Zakupy.md", "- żółty ser\n".as_bytes(), -60_000);
    let mut fine = util::mark_before_read(fs, &abs);
    assert!(fine.fine_mtime.is_some());
    fine.bytes = "- żółty ser\n".as_bytes().to_vec();
    let fs_now = fine.fine_mtime.unwrap() + 60_000_000_000;
    assert!(util::still_as_read(fs, &abs, &fine, Some(fs_now)));
    assert!(fs.rewrite_keeping_stamp(&abs, "- źółty ser\n".as_bytes())); // (a forged nanosecond stamp: not seen)
    assert!(util::still_as_read(fs, &abs, &fine, Some(fs_now)));
    // Fine but written just before the read: the bytes decide.
    assert!(!util::still_as_read(
        fs,
        &abs,
        &fine,
        Some(fine.fine_mtime.unwrap() + 5_000_000)
    ));
    // A link where the file was: not the file read.
    assert!(fs.remove_file(&abs));
    assert!(fs.symlink(&f.abs("inny.md"), &abs));
    assert!(!util::still_as_read(fs, &abs, &fine, Some(fs_now)));
}

// Another program writes the note while a save writes and syncs its own and puts the size and
// time back exactly: the save does not go over it.
#[test]
fn rewrite_while_saving() {
    for mode in ["async thread", "async inline", "sync"] {
        for stamps in ["coarse", "fine, just written", "fine, another size"] {
            let mut f = Fixture::new();
            clock_to_disk(&f);
            let path = "Dziennik/2026-11-18.md";
            let abs = f.abs(path);
            let before = b"- rano: kawa\n";
            if stamps == "coarse" {
                write_coarse(&f, path, before, 60);
            } else {
                plant_fine(&f, path, before, 3_600_000); // (from the future: never older than the read)
            }
            assert!(f.open());
            let writer = Writer::new();
            writer.attach(f.v(), mode == "async thread");
            let text = f.text(path);
            assert_eq!(text.as_bytes(), before);
            let theirs: &[u8] = if stamps == "fine, another size" {
                "- rano: herbata z cytryną\n".as_bytes()
            } else {
                "- rano: żur\n".as_bytes() // (13 bytes too)
            };
            assert_eq!(stamps == "fine, another size", theirs.len() != before.len());
            let rewritten = Arc::new(AtomicI32::new(0));
            let (fs, flag, theirs_owned) = (f.fs.clone(), rewritten.clone(), theirs.to_vec());
            f.v().set_before_rename_hook(Some(Arc::new(move |_: &str| {
                let ok = fs.rewrite_keeping_stamp(&abs, &theirs_owned);
                flag.store(if ok { 1 } else { -1 }, Ordering::SeqCst);
            })));
            let outcome = save(
                &mut f,
                mode,
                path,
                &format!("{text}- południe: obiad\n"),
                &text,
            );
            f.v().set_before_rename_hook(None);
            let row = format!("{mode}, {stamps}");
            assert_eq!(rewritten.load(Ordering::SeqCst), 1, "{row}");
            assert_eq!(outcome, WriteOutcome::Changed, "{row}");
            assert_eq!(f.read(path), theirs, "{row}");
            assert!(!has_temp(&f), "{row}");
            assert_eq!(
                f.changes(),
                strings(&["modify:Dziennik/2026-11-18.md@external"]),
                "{row}"
            );
            assert_eq!(f.text(path).as_bytes(), theirs, "{row}");
            assert!(
                f.history_contents(path)
                    .contains(&String::from_utf8_lossy(before).into_owned()),
                "{row}"
            );
            // The next save over their text goes through.
            let current = f.text(path);
            assert_eq!(
                save(
                    &mut f,
                    mode,
                    path,
                    &format!("{current}- wieczór\n"),
                    &current
                ),
                WriteOutcome::Written,
                "{row}"
            );
            assert_eq!(
                f.read(path),
                [theirs, b"- wiecz\xc3\xb3r\n"].concat(),
                "{row}"
            );
        }
    }
}

// A note created by another program while a save creates it: kept, reported.
#[test]
fn created_while_saving() {
    for mode in ["async inline", "sync"] {
        let mut f = Fixture::new();
        assert!(f.open());
        let (fs, abs) = (f.fs.clone(), f.abs("Nowa.md"));
        let second = brulion_vault::VaultClock::now_ms(f.clock.as_ref()) / 1000 * 1000;
        f.v().set_before_rename_hook(Some(Arc::new(move |_: &str| {
            assert!(fs.write_file(&abs, "- z innego urządzenia\n".as_bytes(), Some(second)));
        })));
        assert_eq!(
            save(&mut f, mode, "Nowa.md", "- moja\n", ""),
            WriteOutcome::Changed,
            "{mode}"
        );
        f.v().set_before_rename_hook(None);
        assert_eq!(f.read("Nowa.md"), "- z innego urządzenia\n".as_bytes());
        assert_eq!(f.changes(), strings(&["create:Nowa.md@external"]));
        assert!(!has_temp(&f));
    }
}

// An own write on coarse storage, then another program's write of the same size in the same tick
// (the stat stays): the next listing compares the content and finds it — until the tick has
// passed; then the stat is trusted again.
#[test]
fn own_write_then_same_tick() {
    for mode in ["sync", "async thread", "writeText"] {
        let mut f = Fixture::new();
        f.fs.set_stamps(Stamps::Coarse); // (the C++: a file sync that cuts the time to a second)
        clock_to_disk(&f);
        let path = "Zakupy.md";
        let abs = f.abs(path);
        write_coarse(&f, path, b"- chleb\n", 3600);
        assert!(f.open());
        let writer = Writer::new();
        writer.attach(f.v(), mode == "async thread");
        let mine = "- chleb\n- mleko\n";
        if mode == "writeText" {
            assert!(f.v().write_text(path, mine, ChangeSource::User));
        } else {
            let current = f.text(path);
            assert_eq!(
                save(&mut f, mode, path, mine, &current),
                WriteOutcome::Written
            );
        }
        assert!(util::fine_mtime(&f.fs, &abs).is_none()); // (the simulation works)
        f.clear();

        assert!(f.rewrite_keeping_stamp(path, "- chleb\n- jajka\n")); // the same size, the same tick
        assert_eq!(
            short_changes(&f.v().rescan()),
            strings(&["modify:Zakupy.md@external"]),
            "{mode}"
        );
        assert_eq!(f.text(path), "- chleb\n- jajka\n");
        assert!(f.v().rescan().is_empty());

        // Once the tick has passed (and a listing compared the note after it) the stat vouches again.
        f.clock.advance_ms(util::SETTLE_MS);
        assert!(f.v().rescan().is_empty());
        assert!(f.rewrite_keeping_stamp(path, "- chleb\n- ryż!\n")); // (impossible on real storage: unseen)
        assert!(f.v().rescan().is_empty(), "{mode}");
    }
}

// Another program writes twice within a tick, the second time with the same size: the first write
// is found by its stat, the second by its content.
#[test]
fn foreign_writes_twice_in_a_tick() {
    let mut f = Fixture::new();
    clock_to_disk(&f);
    write_coarse(&f, "Notatka.md", b"- pierwsza\n", 3600);
    assert!(f.open());
    write_coarse(&f, "Notatka.md", b"- druga wersja\n", 0);
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["modify:Notatka.md@external"])
    );
    assert!(f.rewrite_keeping_stamp("Notatka.md", "- trzecia ąę\n")); // (15 bytes, as the second)
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["modify:Notatka.md@external"])
    );
    assert_eq!(f.text("Notatka.md"), "- trzecia ąę\n");
    // An old write's stat vouches: nothing to compare.
    write_coarse(&f, "Stara.md", b"- stara\n", 3600);
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["create:Stara.md@external"])
    );
    assert!(f.rewrite_keeping_stamp("Stara.md", "- stary\n"));
    assert!(f.v().rescan().is_empty());
}

// Another program touches a note (the same bytes, a new coarse stamp), then writes other bytes of
// the same size within that tick: the touch is no change, the write is found by content.
#[test]
fn touch_then_same_tick() {
    let mut f = Fixture::new();
    clock_to_disk(&f);
    write_coarse(&f, "Notatka.md", b"- wersja A\n", 3600);
    assert!(f.open());
    assert_eq!(f.text("Notatka.md"), "- wersja A\n");
    write_coarse(&f, "Notatka.md", b"- wersja A\n", 0);
    assert!(f.v().rescan().is_empty());
    assert!(f.rewrite_keeping_stamp("Notatka.md", "- wersja B\n")); // (the same size, the same tick)
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["modify:Notatka.md@external"])
    );
    assert_eq!(f.text("Notatka.md"), "- wersja B\n");
}

// Differences of fine stamps are right where the nanoseconds wrap (MSVC's 100 ns ticks from 1601
// counted in nanoseconds do not fit in 64 bits), and whole milliseconds are coarse. (The C++'s
// `fineStampOf()` of any clock's duration is `StdFs`'s reading of a `SystemTime` here: its rows of
// whole seconds, 10 ms, 123.4 µs and nanoseconds before and after 1970 below.)
#[test]
fn fine_stamp_of_any_clock() {
    let a: i64 = (u64::MAX - 1_000_000) as i64; // a stamp just before the wrap
    let b = a.wrapping_add(2_000_444_400);
    assert_eq!(util::fine_stamp_age(b, a), 2_000_444_400);
    assert_eq!(util::fine_stamp_age(a, b), -2_000_444_400);
    use std::time::{Duration, UNIX_EPOCH};
    let noon = UNIX_EPOCH + Duration::from_secs(1_763_467_200);
    let fine = brulion_vault::stdfs::fine_stamp_of;
    assert_eq!(fine(noon), None); // FAT's whole seconds
    assert_eq!(fine(noon + Duration::from_millis(10)), None); // exFAT's 10 ms
    let x = fine(noon + Duration::from_nanos(123_400)).unwrap(); // NTFS: 123.4 µs
    let y = fine(noon + Duration::from_secs(2) + Duration::from_nanos(567_800)).unwrap();
    assert_eq!(util::fine_stamp_age(y, x), 2_000_444_400);
    // (Below a millisecond in 100 ns steps: Windows' SystemTime counts 100 ns ticks, so 7 ns
    // after noon is noon there.)
    assert_eq!(
        fine(noon + Duration::from_nanos(700)),
        Some(1_763_467_200 * 1_000_000_000 + 700)
    );
    let before_1970 =
        UNIX_EPOCH - Duration::from_secs(4_674_196_800) + Duration::from_nanos(123_456_700);
    assert_eq!(
        fine(before_1970),
        Some(-4_674_196_800 * 1_000_000_000 + 123_456_700)
    );
}

// A note read right after another program wrote it, which writes again in the same tick with the
// same size: found by the next listing.
#[test]
fn read_then_same_tick() {
    let mut f = Fixture::new();
    clock_to_disk(&f);
    write_coarse(&f, "Notatka.md", b"- wersja A\n", 0);
    assert!(f.open());
    assert_eq!(f.text("Notatka.md"), "- wersja A\n");
    assert!(f.rewrite_keeping_stamp("Notatka.md", "- wersja B\n"));
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["modify:Notatka.md@external"])
    );
    assert_eq!(f.text("Notatka.md"), "- wersja B\n");
}

// A larger text written over without a condition on coarse storage, right after another
// program's write of the same size in the same tick: its text goes to History first.
#[test]
fn big_text_kept_in_history() {
    let mut f = Fixture::new();
    f.fs.set_stamps(Stamps::Coarse);
    clock_to_disk(&f);
    let path = "Duża.md";
    let line = "- wiersz z polskimi znakami: zażółć gęślą jaźń\n";
    let mut big = String::new();
    while big.len() < 2 * 1024 * 1024 {
        big += line;
    }
    write_coarse(&f, path, big.as_bytes(), 3600);
    assert!(f.open());
    assert_eq!(f.text(path).len(), big.len());
    assert!(
        f.v()
            .write_text(path, &format!("{big}- moja\n"), ChangeSource::User)
    );
    let theirs = format!("{big}- obca\n");
    assert!(f.rewrite_keeping_stamp(path, &theirs));
    assert!(f.v().write_text(path, "- krótko\n", ChangeSource::User));
    assert!(f.history_contents(path).contains(&theirs));
}

// A rename refused for a moment is tried again (0.3 s), the compare-and-swap before every attempt;
// a refusal that lasts, or another failure, fails the write without a trace.
#[test]
fn busy_rename() {
    let attempts = util::REPLACE_WAITS_MS.len() as u32 + 1;
    let rows: [(&str, u32, bool, bool, u32, WriteOutcome); 4] = [
        ("busy three times", 3, true, false, 4, WriteOutcome::Written),
        (
            "busy for good",
            1000,
            true,
            false,
            attempts,
            WriteOutcome::Failed,
        ),
        ("failed", 1000, false, false, 1, WriteOutcome::Failed),
        (
            "busy, another program writes",
            1,
            true,
            true,
            1,
            WriteOutcome::Changed,
        ),
    ];
    for (name, refusals, busy, theirs_meanwhile, calls, outcome) in rows {
        let mut f = Fixture::new();
        f.write("Plan.md", "- plan\n");
        assert!(f.open());
        let hook: Option<Arc<dyn Fn() + Send + Sync>> = theirs_meanwhile.then(|| {
            let (fs, abs) = (f.fs.clone(), f.abs("Plan.md"));
            Arc::new(move || {
                assert!(fs.write_file(&abs, b"- plan innego programu\n", Some(next_fake_mtime())));
            }) as Arc<dyn Fn() + Send + Sync>
        });
        let sleeps_before: u64 = f.fs.sleeps().iter().sum();
        f.fs.refuse_replaces(
            Some("/Plan.md"),
            refusals,
            busy,
            "zajęty przez skaner (test)",
            hook,
        );
        let result = f.v().write_text_if_unchanged(
            "Plan.md",
            "- mój plan\n",
            "- plan\n",
            ChangeSource::User,
        );
        assert_eq!(result, outcome, "{name}");
        assert_eq!(f.fs.replace_calls(), calls, "{name}");
        f.fs.refuse_replaces(None, 0, false, "", None);
        assert!(!has_temp(&f), "{name}");
        if outcome == WriteOutcome::Written {
            assert_eq!(f.read("Plan.md"), "- mój plan\n".as_bytes());
        } else if theirs_meanwhile {
            assert_eq!(f.read("Plan.md"), b"- plan innego programu\n");
        } else {
            assert_eq!(f.read("Plan.md"), b"- plan\n");
        }
        if outcome == WriteOutcome::Failed {
            assert!(
                f.v().error_string().contains("zajęty przez skaner (test)"),
                "{name}"
            );
        }
        if calls == attempts {
            let waited: u64 = f.fs.sleeps().iter().sum::<u64>() - sleeps_before;
            assert!(waited >= 300, "{name}: {waited} ms"); // (all the waits: 0.31 s)
        }
    }
}

// A failing sync says why, and leaves no temporary file.
#[test]
fn failing_sync_says_why() {
    let mut f = Fixture::new();
    f.write("Plan.md", "- plan\n");
    assert!(f.open());
    f.fs.set_fail_syncs(true);
    assert!(
        !f.v()
            .write_text("Plan.md", "- mój plan\n", ChangeSource::User)
    );
    f.fs.set_fail_syncs(false);
    assert!(
        f.v().error_string().contains("Input/output error"),
        "{}",
        f.v().error_string()
    );
    assert_eq!(f.read("Plan.md"), b"- plan\n");
    assert!(!has_temp(&f));
}

// probe_folder_clock(): four own changes of the folder, each right after a look at its stamp —
// Coarse when one kept it, Fine only when all moved it within less than any clock's tick, Unknown
// when it cannot tell. No file is left behind.
#[test]
fn probe_folder_clock() {
    let fs = MemFs::new();
    let dir = "/tmp/p/Dziennik źdźbło";
    assert!(fs.mkdir_p(dir));
    // Multigrain times: Fine.
    assert_eq!(util::probe_folder_clock(&fs, dir, None), FolderClock::Fine);
    assert!(fs.read_dir(dir).unwrap().is_empty());
    // A clock that stamps with its tick: Coarse, every time.
    fs.set_stamps(Stamps::Tick {
        tick_ns: 15_625_000,
    });
    for _ in 0..5 {
        assert_eq!(
            util::probe_folder_clock(&fs, dir, None),
            FolderClock::Coarse
        );
    }
    fs.advance_ns(15_625_000);
    assert_eq!(
        util::probe_folder_clock(&fs, dir, util::fine_mtime(&fs, dir)),
        FolderClock::Coarse
    );
    assert!(fs.read_dir(dir).unwrap().is_empty());
    // Every look takes longer than a tick: moved stamps prove nothing then.
    fs.set_stamps(Stamps::Fine);
    fs.set_look_ns(1_000_000);
    assert_ne!(util::probe_folder_clock(&fs, dir, None), FolderClock::Fine);
    fs.set_look_ns(0);
    assert!(fs.read_dir(dir).unwrap().is_empty());
    // Whole milliseconds (FAT, the browser's file system): Unknown.
    fs.set_stamps(Stamps::Coarse);
    assert_eq!(
        util::probe_folder_clock(&fs, dir, None),
        FolderClock::Unknown
    );
    fs.set_stamps(Stamps::Fine);
    // No folder, or one that cannot be changed: Unknown.
    assert_eq!(
        util::probe_folder_clock(&fs, &format!("{dir}/nie ma"), None),
        FolderClock::Unknown
    );
    let locked = "/tmp/p/Zamknięty";
    assert!(fs.mkdir_p(locked));
    assert!(fs.set_permissions(locked, true, false, true));
    assert_eq!(
        util::probe_folder_clock(&fs, locked, None),
        FolderClock::Unknown
    );
    assert!(fs.set_permissions(locked, true, true, true));
    assert!(fs.read_dir(locked).unwrap().is_empty());
}

// Another program changes a folder within the clock tick in which an own save made its temporary
// file there: where changes are stamped with the clock's tick, the echo of that save must not be
// trusted. The folder clock ticks by hand and right before the vault's renames.
#[test]
fn foreign_change_in_the_tick_of_the_temporary_file() {
    for mode in ["async thread", "async inline", "sync"] {
        for (kind, expected) in [
            ("created", "create:Dziennik/Z telefonu ż.md@external"),
            ("replaced", "modify:Dziennik/Zakupy.md@external"),
            ("deleted", "delete:Dziennik/Zakupy.md@external"),
        ] {
            let mut f = Fixture::new();
            let path = "Dziennik/2026-11-19.md";
            f.write(path, "- moja\n");
            f.write("Dziennik/Zakupy.md", "- chleb\n");
            let tick = 15_625_000;
            f.fs.set_stamps(Stamps::Tick { tick_ns: tick });
            f.fs.set_tick_before_replace(Some(&format!("{}/", f.root())));
            assert!(f.open());
            let writer = Writer::new();
            writer.attach(f.v(), mode == "async thread");
            f.v().set_watch_delay(30);
            f.v().start_watching();
            // An own save first: the folder's stamp is known as the save left it.
            f.fs.advance_ns(tick);
            assert_eq!(
                save(&mut f, mode, path, "- moja\n- 1\n", "- moja\n"),
                WriteOutcome::Written
            );
            f.wait(100); // (its echo)
            f.v().process_pending_events();
            assert_eq!(
                f.changes(),
                strings(&["modify:Dziennik/2026-11-19.md@user"])
            );
            f.clear();

            f.fs.advance_ns(tick);
            let dir = f.abs("Dziennik");
            let done = Arc::new(AtomicI32::new(0));
            let (fs, flag) = (f.fs.clone(), done.clone());
            f.v().set_before_rename_hook(Some(Arc::new(move |_: &str| {
                // (No tick: the temporary file's.)
                let ok = match kind {
                    "deleted" => fs.remove_file(&format!("{dir}/Zakupy.md")),
                    "created" => fs.write_file(
                        &format!("{dir}/Z telefonu ż.md"),
                        "- chleb z innego urządzenia\n".as_bytes(),
                        None,
                    ),
                    _ => {
                        let tmp = format!("{dir}/.syncthing.Zakupy.md.tmp");
                        fs.write_file(&tmp, "- chleb z innego urządzenia\n".as_bytes(), None)
                            && fs.replace(&tmp, &format!("{dir}/Zakupy.md"))
                                == brulion_vault::Replaced::Done
                    }
                };
                flag.store(if ok { 1 } else { -1 }, Ordering::SeqCst);
            })));
            assert_eq!(
                save(&mut f, mode, path, "- moja\n- 1\n- 2\n", "- moja\n- 1\n"),
                WriteOutcome::Written
            );
            f.v().set_before_rename_hook(None);
            assert_eq!(done.load(Ordering::SeqCst), 1);
            f.settle();
            let changes = f.changes();
            assert!(
                changes.contains(&expected.to_string()),
                "{mode}, {kind}: {changes:?}"
            );
            assert_eq!(changes[0], "modify:Dziennik/2026-11-19.md@user");
            assert_eq!(f.read(path), b"- moja\n- 1\n- 2\n");
        }
    }
}

#[allow(dead_code)]
fn _vault(_: &Vault) {}
