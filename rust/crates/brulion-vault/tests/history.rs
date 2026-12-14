//! History: device-local version snapshots (dedupe, throttle, retention, prune, rename, several
//! instances on one directory, clocks set back) — `tests/core/vault/tst_vault_history.cpp`, every
//! function, over [`MemFs`].

#[path = "hl/mod.rs"]
mod common;

use std::sync::Arc;

use brulion_vault::{History, HistoryEntry, HistoryPolicy, MemFs, SystemClock, VaultFs};
use common::{TestClock, files_in, mem, ms_of};
use sha1::{Digest, Sha1};
use unicode_normalization::UnicodeNormalization;

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
const DIR: &str = "/tmp/t/history";

struct Fixture {
    fs: MemFs,
    dynfs: Arc<dyn VaultFs>,
    clock: Arc<TestClock>,
    history: History,
}

impl Fixture {
    fn new() -> Self {
        let (fs, dynfs) = mem();
        fs.mkdir_p("/tmp/t");
        let clock = TestClock::at(2026, 10, 14, 9, 0);
        let history = History::new(dynfs.clone(), clock.clone(), DIR);
        Self {
            fs,
            dynfs,
            clock,
            history,
        }
    }
    fn another(&self) -> History {
        History::new(self.dynfs.clone(), self.clock.clone(), DIR)
    }
    fn contents(&self, path: &str) -> Vec<String> {
        contents_of(&self.history, path)
    }
    fn reasons(&self, path: &str) -> Vec<String> {
        self.history
            .list(path)
            .into_iter()
            .map(|e| e.reason)
            .collect()
    }
    fn set_policy(&self, throttle_seconds: i32, max_per_path: i32, keep_at_least: i32) {
        self.history.set_policy(HistoryPolicy {
            throttle_seconds,
            max_per_path,
            keep_at_least,
            ..HistoryPolicy::default()
        });
    }
    fn count_files(&self, dir: &str) -> usize {
        files_in(&*self.dynfs, dir).len()
    }
}

fn contents_of(history: &History, path: &str) -> Vec<String> {
    history
        .list(path)
        .iter()
        .map(|e| history.read(&e.id).unwrap_or_default())
        .collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn stores_and_lists_newest_first() {
    let f = Fixture::new();
    assert!(f.history.snapshot("Notatka.md", "pierwsza wersja", "user"));
    f.clock.advance(6 * MINUTE);
    assert!(
        f.history
            .snapshot("Notatka.md", "druga wersja — zażółć", "sync")
    );
    let list = f.history.list("Notatka.md");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].reason, "sync");
    assert_eq!(list[0].size, "druga wersja — zażółć".len() as i64);
    assert_eq!(list[1].reason, "user");
    assert_eq!(list[1].size, 15);
    assert_eq!(list[1].time_ms, ms_of(2026, 10, 14, 9, 0));
    assert_eq!(list[0].time_ms, ms_of(2026, 10, 14, 9, 6));
    assert_ne!(list[0].id, list[1].id);
    assert_eq!(
        f.contents("Notatka.md"),
        strings(&["druga wersja — zażółć", "pierwsza wersja"])
    );
    assert_eq!(f.history.paths(), strings(&["Notatka.md"]));
}

#[test]
fn unknown_paths_and_ids() {
    let f = Fixture::new();
    assert!(f.history.list("nic.md").is_empty());
    assert_eq!(f.history.read("nope"), None);
    assert_eq!(f.history.read("../../etc/passwd"), None); // never leaves the folder
    assert_eq!(f.history.read("lq9x2k-0000abcd"), None);
    assert!(!f.history.snapshot("", "x", "user"));
}

#[test]
fn normalises_paths() {
    let f = Fixture::new();
    assert!(f.history.snapshot("./a//b.md", "x", "user"));
    assert_eq!(f.history.list("a/b.md").len(), 1);
    let nfd: String = "Żółw.md".nfd().collect();
    assert_ne!(nfd, "Żółw.md");
    assert!(f.history.snapshot(&nfd, "nfd", "user"));
    assert_eq!(f.history.list("Żółw.md").len(), 1);
}

#[test]
fn preserves_content_byte_for_byte() {
    let f = Fixture::new();
    let content = "- [ ] zadanie\r\n- ćma\r\n\tkod\n\u{feff}";
    assert!(f.history.snapshot("a.md", content, "user"));
    assert_eq!(f.contents("a.md"), strings(&[content]));
}

#[test]
fn dedupes_identical_consecutive_content() {
    let f = Fixture::new();
    assert!(f.history.snapshot("a.md", "same", "user"));
    f.clock.advance(10 * MINUTE);
    assert!(f.history.snapshot("a.md", "same", "user"));
    assert!(f.history.snapshot("a.md", "same", "sync"));
    assert_eq!(f.history.list("a.md").len(), 1);
}

#[test]
fn throttles_ordinary_snapshots() {
    let f = Fixture::new();
    f.history.snapshot("a.md", "v1", "user");
    f.clock.advance(MINUTE);
    f.history.snapshot("a.md", "v2", "user");
    f.clock.advance(3 * MINUTE);
    f.history.snapshot("a.md", "v3", "system");
    f.history
        .snapshot("b.md", "other path is independent", "user");
    f.clock.advance(MINUTE + 1);
    f.history.snapshot("a.md", "v4", "user");
    assert_eq!(f.reasons("a.md"), strings(&["user", "user"]));
    assert_eq!(f.contents("a.md"), strings(&["v4", "v1"]));
    assert_eq!(f.history.list("b.md").len(), 1);
}

#[test]
fn always_keeps_sync_import_external() {
    let f = Fixture::new();
    let steps = ["user", "sync", "user", "external", "import", "user", "user"];
    for (i, step) in steps.iter().enumerate() {
        f.history.snapshot("a.md", &format!("v{}", i + 1), step);
        f.clock.advance(1000);
    }
    assert_eq!(
        f.reasons("a.md"),
        strings(&["user", "import", "external", "user", "sync", "user"])
    );
}

#[test]
fn caps_snapshots_per_path_on_write() {
    let f = Fixture::new();
    f.set_policy(0, 7, 2);
    for i in 0..12 {
        f.clock.advance(MINUTE);
        assert!(f.history.snapshot("a.md", &format!("v{i}"), "user"));
    }
    let all = f.contents("a.md");
    assert_eq!(all.len(), 7);
    assert_eq!(all.first().unwrap(), "v11");
    assert_eq!(all.last().unwrap(), "v5");
    assert_eq!(f.count_files(&format!("{DIR}/objects")), 7);
}

fn index_file(path: &str) -> String {
    let hex: String = Sha1::digest(path.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{DIR}/index/{hex}.json")
}

#[test]
fn recovers_from_corrupted_index() {
    let f = Fixture::new();
    assert!(f.fs.write_file(&index_file("a.md"), b"garbage", None));
    assert!(f.fs.write_file(
        &index_file("b.md"),
        br#"{"path":"b.md","entries":[{"id":1},null,{"id":"x-0000abcd","time":1,"size":1,"reason":"user","hash":"h"}]}"#,
        None
    ));
    assert!(f.history.list("a.md").is_empty());
    let b = f.history.list("b.md");
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].id, "x-0000abcd");
    assert_eq!(b[0].time_ms, 1);
    assert!(f.history.snapshot("a.md", "fresh", "user"));
    assert_eq!(f.history.list("a.md").len(), 1);
}

#[test]
fn prune_drops_old_snapshots_but_keeps_newest() {
    let f = Fixture::new();
    f.set_policy(0, 1000, 5);
    for i in 0..8 {
        f.history.snapshot("old.md", &format!("stara {i}"), "user");
        f.clock.advance(DAY);
    }
    f.history.snapshot("fresh.md", "nowa", "user");
    f.clock.advance(200 * DAY);
    assert_eq!(f.history.prune(50, 90, 5), 3);
    assert_eq!(f.history.list("old.md").len(), 5);
    assert_eq!(f.contents("old.md")[0], "stara 7");
    assert_eq!(f.history.list("fresh.md").len(), 1);
    assert_eq!(f.count_files(&format!("{DIR}/objects")), 6);
}

#[test]
fn prune_keeps_at_most_50_per_path() {
    let f = Fixture::new();
    f.set_policy(0, 1000, 5);
    for i in 0..60 {
        f.clock.advance(MINUTE);
        f.history.snapshot("a.md", &format!("v{i}"), "user");
    }
    assert_eq!(f.history.list("a.md").len(), 60);
    let pruner = f.another();
    assert_eq!(pruner.prune(50, 90, 5), 10);
    let list = pruner.list("a.md");
    assert_eq!(list.len(), 50);
    assert_eq!(pruner.read(&list.last().unwrap().id).unwrap(), "v10");
}

fn base36(mut n: i64) -> String {
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(digits[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

#[test]
fn prune_removes_orphans_but_not_recent_ones() {
    let f = Fixture::new();
    let now = f.clock.now();
    let old_id = format!("{}-0000abcd", base36(now - 60 * MINUTE));
    let new_id = format!("{}-0000efgh", base36(now));
    let objects = format!("{DIR}/objects/");
    for name in [old_id.as_str(), new_id.as_str(), "not-a-time-id"] {
        assert!(f.fs.write_file(&format!("{objects}{name}.txt"), b"orphan", None));
    }
    assert!(f.history.snapshot("a.md", "kept", "user"));
    assert_eq!(f.history.prune(50, 90, 5), 0);
    let left = files_in(&*f.dynfs, &format!("{DIR}/objects"));
    assert_eq!(left.len(), 2);
    assert!(left.contains(&format!("{new_id}.txt")));
    assert!(!left.contains(&format!("{old_id}.txt")));
    assert_eq!(f.contents("a.md"), strings(&["kept"]));
}

#[test]
fn prune_on_empty_directory() {
    let f = Fixture::new();
    assert_eq!(f.history.prune(50, 90, 5), 0);
    assert!(f.history.paths().is_empty());
}

#[test]
fn rename_moves_and_merges_history() {
    let f = Fixture::new();
    f.history.snapshot("stara.md", "a", "user");
    f.clock.advance(MINUTE);
    f.history.snapshot("nowa.md", "b", "user");
    f.clock.advance(MINUTE);
    assert!(f.history.rename("stara.md", "nowa.md"));
    assert!(f.history.list("stara.md").is_empty());
    assert_eq!(f.contents("nowa.md"), strings(&["b", "a"]));
    assert_eq!(f.history.paths(), strings(&["nowa.md"]));
    assert!(f.history.rename("nic.md", "x.md"));
    assert!(f.history.rename("nowa.md", "nowa.md"));
    assert_eq!(f.history.paths(), strings(&["nowa.md"]));
}

#[test]
fn remove_deletes_index_and_content() {
    let f = Fixture::new();
    f.history.snapshot("ź.md", "treść", "user");
    assert!(f.history.remove("ź.md"));
    assert!(f.history.list("ź.md").is_empty());
    assert_eq!(f.count_files(&format!("{DIR}/objects")), 0);
    assert_eq!(f.count_files(&format!("{DIR}/index")), 0);
}

#[test]
fn instances_share_the_directory() {
    let f = Fixture::new();
    let other_tab = f.another();
    assert!(f.history.list("a.md").is_empty());
    other_tab.snapshot("a.md", "z drugiej karty", "user");
    assert_eq!(f.history.list("a.md").len(), 1);
    // Dedupe compares with the newest snapshot on disk, not a stale view.
    f.clock.advance(10 * MINUTE);
    other_tab.snapshot("a.md", "B", "user");
    f.clock.advance(10 * MINUTE);
    f.history.snapshot("a.md", "z drugiej karty", "user");
    assert_eq!(f.history.list("a.md").len(), 3);
    // A rename keeps what the other instance added.
    assert!(f.history.rename("a.md", "b.md"));
    assert_eq!(other_tab.list("b.md").len(), 3);
}

/// A throttled snapshot is decided from what this instance last saw of the index — but only
/// while the index file is as it left it.
#[test]
fn throttle_sees_what_other_instances_did() {
    let f = Fixture::new();
    let cli = f.another();
    let p = "Zadania/żółw.md";
    assert!(f.history.snapshot(p, "v1", "user"));
    f.clock.advance(MINUTE);
    assert!(f.history.snapshot(p, "v2", "user")); // throttled
    assert_eq!(f.contents(p), strings(&["v1"]));
    // Another program on this device keeps a sync snapshot: the next ordinary one is kept.
    assert!(cli.snapshot(p, "z synchronizacji", "sync"));
    f.clock.advance(MINUTE);
    assert!(f.history.snapshot(p, "v3", "user"));
    assert_eq!(f.contents(p), strings(&["v3", "z synchronizacji", "v1"]));
    f.clock.advance(MINUTE);
    assert!(f.history.snapshot(p, "v4", "user")); // throttled again
    assert_eq!(f.history.list(p).len(), 3);
    // Removed elsewhere: the next snapshot starts a new history at once.
    assert!(cli.remove(p));
    f.clock.advance(MINUTE);
    assert!(f.history.snapshot(p, "v5", "user"));
    assert_eq!(f.contents(p), strings(&["v5"]));
    // Moved away by this instance: nothing throttles the path any more.
    assert!(f.history.rename(p, "Archiwum/żółw.md"));
    f.clock.advance(MINUTE);
    assert!(f.history.snapshot(p, "v6", "user"));
    assert_eq!(f.contents(p), strings(&["v6"]));
    assert_eq!(f.contents("Archiwum/żółw.md"), strings(&["v5"]));
    // A policy without throttling applies to the next snapshot.
    f.set_policy(0, 50, 5);
    assert!(f.history.snapshot(p, "v7", "user"));
    assert_eq!(f.contents(p), strings(&["v7", "v6"]));
}

/// The same with coarse file times: the memo is never trusted, every snapshot reads the index.
#[test]
fn throttle_with_coarse_times_reads_the_index() {
    let f = Fixture::new();
    f.fs.set_stamps(brulion_vault::Stamps::Coarse);
    let cli = f.another();
    assert!(f.history.snapshot("a.md", "v1", "user"));
    f.clock.advance(MINUTE);
    assert!(cli.snapshot("a.md", "s", "sync"));
    f.clock.advance(MINUTE);
    assert!(f.history.snapshot("a.md", "v2", "user"));
    assert_eq!(f.contents("a.md"), strings(&["v2", "s", "v1"]));
}

#[test]
fn clock_set_back_keeps_order() {
    let f = Fixture::new();
    f.history.snapshot("Dziennik/środa.md", "wersja 1", "user");
    f.clock.advance(-DAY); // NTP correction, manual change
    f.history.snapshot("Dziennik/środa.md", "wersja 2", "user");
    f.clock.advance(10 * MINUTE);
    f.history.snapshot("Dziennik/środa.md", "wersja 3", "user");
    assert_eq!(
        f.contents("Dziennik/środa.md"),
        strings(&["wersja 3", "wersja 2", "wersja 1"])
    );
}

#[test]
fn prune_keeps_newest_despite_earlier_timestamps() {
    let f = Fixture::new();
    for i in 1..=3 {
        f.history.snapshot("a.md", &format!("stara {i}"), "sync");
        f.clock.advance(MINUTE);
    }
    f.clock.advance(-200 * DAY); // a device that booted without a real-time clock
    f.history.snapshot("a.md", "nowa", "sync");
    f.clock.advance(200 * DAY);
    f.history.prune(50, 90, 2);
    let all = f.contents("a.md");
    assert_eq!(all[0], "nowa");
    assert_eq!(all.len(), 4);
}

#[test]
fn fails_when_the_directory_is_not_writable() {
    let f = Fixture::new();
    assert!(f.fs.mkdir_p(DIR));
    assert!(f.fs.set_permissions(DIR, true, false, true));
    let ok = f.history.snapshot("a.md", "x", "user");
    assert!(f.fs.set_permissions(DIR, true, true, true));
    assert!(!ok);
    assert!(!f.history.error_string().is_empty());
    assert!(f.history.snapshot("a.md", "x", "user")); // works again afterwards
    assert_eq!(f.history.list("a.md").len(), 1);
}

#[test]
fn keeps_bytes_exactly() {
    let f = Fixture::new();
    // Byte order mark, Windows-1250 letters, CRLF and a NUL: kept as they were.
    let bytes = b"\xEF\xBB\xBFZa\xBF\xF3\xB3\xE6\r\n\x00x";
    assert_eq!(bytes.len(), 13);
    assert!(f.history.snapshot_bytes("stary.txt", bytes, "sync"));
    let list = f.history.list("stary.txt");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].size, 13);
    assert_eq!(f.history.read_bytes(&list[0].id).unwrap(), bytes);
    assert!(!f.history.read(&list[0].id).unwrap().starts_with('\u{feff}')); // read() drops the BOM
    assert_eq!(f.history.read_bytes("../index"), None);
    assert!(!f.history.snapshot_bytes("", bytes, "sync"));
}

#[test]
fn text_and_bytes_of_the_same_content_are_one_version() {
    let f = Fixture::new();
    assert!(f.history.snapshot("ćma.md", "- ćma\r\n", "user"));
    f.clock.advance(10 * MINUTE);
    assert!(
        f.history
            .snapshot_bytes("ćma.md", "- ćma\r\n".as_bytes(), "sync")
    );
    assert_eq!(f.history.list("ćma.md").len(), 1);
    let id = f.history.list("ćma.md")[0].id.clone();
    assert_eq!(f.history.read_bytes(&id).unwrap(), "- ćma\r\n".as_bytes());
}

#[test]
fn the_system_clock() {
    // (The C++'s empty clock falls back to the system clock; here it is passed.)
    let f = Fixture::new();
    f.history.set_clock(Arc::new(SystemClock));
    assert!(f.history.snapshot("a.md", "x", "user"));
    let list = f.history.list("a.md");
    assert_eq!(list.len(), 1);
    assert!(list[0].time_ms > ms_of(2026, 1, 1, 0, 0));
    assert_eq!(f.history.prune(50, 90, 5), 0);
}

#[test]
fn snapshot_at_a_given_time() {
    let f = Fixture::new();
    let at = ms_of(2027, 1, 2, 3, 4);
    assert!(f.history.snapshot_bytes_at("a.md", b"x", "user", at));
    assert_eq!(
        f.history.list("a.md"),
        vec![HistoryEntry {
            id: f.history.list("a.md")[0].id.clone(),
            time_ms: at,
            size: 1,
            reason: "user".into()
        }]
    );
    assert!(f.history.list("a.md")[0].id.starts_with(&base36(at)));
}

/// The index file as the C++ writes it: compact JSON, keys in Qt's order, oldest first.
#[test]
fn index_file_bytes() {
    let f = Fixture::new();
    assert!(f.history.snapshot("Żółw.md", "ab", "user"));
    let id = f.history.list("Żółw.md")[0].id.clone();
    let bytes = f.fs.file(&index_file("Żółw.md")).unwrap();
    let expected = format!(
        r#"{{"entries":[{{"hash":"{}","id":"{id}","reason":"user","size":2,"time":{}}}],"path":"Żółw.md"}}"#,
        brulion_text::fnv1a64_hex(b"ab"),
        ms_of(2026, 10, 14, 9, 0)
    );
    assert_eq!(String::from_utf8(bytes).unwrap(), expected);
    assert_eq!(
        f.fs.file(&format!("{DIR}/objects/{id}.txt")).unwrap(),
        b"ab"
    );
}

#[test]
fn removes_leftovers_of_interrupted_writes() {
    let f = Fixture::new();
    assert!(f.history.snapshot("a.md", "x", "user"));
    let old = ms_of(2026, 10, 1, 0, 0);
    for folder in ["index", "objects"] {
        let p = format!("{DIR}/{folder}/.brulion-tmp-0123456789abcdef");
        assert!(f.fs.write_file(&p, b"half", Some(old)));
        assert!(f.fs.set_ctime(&p, old, old));
    }
    let fresh = format!("{DIR}/index/.brulion-tmp-fedcba9876543210");
    assert!(f.fs.write_file(&fresh, b"new", None));
    let now = ms_of(2026, 10, 14, 9, 0);
    assert_eq!(f.history.remove_leftovers(now), 2);
    assert!(f.fs.file(&fresh).is_some());
    assert_eq!(f.history.list("a.md").len(), 1);
}

const ELSEWHERE: &str = "/tmp/t/gdzie indziej/history";

/// The history another folder holds of the same vault is taken over: each path's versions are
/// merged with the ones here in the order of their times, nothing here is replaced, and the
/// other folder is left without them.
#[test]
fn adopts_the_history_kept_elsewhere() {
    let f = Fixture::new();
    let elsewhere = History::new(f.dynfs.clone(), f.clock.clone(), ELSEWHERE);
    let t = ms_of(2026, 10, 14, 9, 0);
    assert!(elsewhere.snapshot_bytes_at("Żółw.md", "tamta pierwsza".as_bytes(), "user", t));
    assert!(f.history.snapshot_bytes_at(
        "Żółw.md",
        "tutejsza — gęślą".as_bytes(),
        "cli",
        t + 10 * MINUTE
    ));
    assert!(elsewhere.snapshot_bytes_at(
        "Żółw.md",
        "tamta druga — jaźń".as_bytes(),
        "sync",
        t + 20 * MINUTE
    ));
    assert!(elsewhere.snapshot_bytes_at("Tylko tam.md", b"x", "user", t));
    assert!(f.history.snapshot_bytes_at("Tylko tu.md", b"y", "user", t));
    let own = f.history.list("Żółw.md")[0].id.clone();

    assert!(f.history.adopt(ELSEWHERE));

    assert_eq!(
        f.contents("Żółw.md"),
        strings(&["tamta druga — jaźń", "tutejsza — gęślą", "tamta pierwsza"])
    );
    assert_eq!(f.reasons("Żółw.md"), strings(&["sync", "cli", "user"]));
    assert_eq!(f.history.list("Żółw.md")[1].id, own);
    assert_eq!(f.contents("Tylko tam.md"), strings(&["x"]));
    assert_eq!(f.contents("Tylko tu.md"), strings(&["y"]));
    let mut paths = f.history.paths();
    paths.sort();
    assert_eq!(paths, strings(&["Tylko tam.md", "Tylko tu.md", "Żółw.md"]));
    // Moved, not copied.
    assert_eq!(f.count_files(&format!("{ELSEWHERE}/index")), 0);
    assert_eq!(f.count_files(&format!("{ELSEWHERE}/objects")), 0);
    assert!(elsewhere.paths().is_empty());

    // Nothing is left to take: a second call changes nothing.
    assert!(f.history.adopt(ELSEWHERE));
    assert_eq!(f.history.list("Żółw.md").len(), 3);
    assert_eq!(f.count_files(&format!("{DIR}/objects")), 5);
}

/// A folder that is not there holds nothing to take, the history's own folder is never taken
/// from itself, and a snapshot whose content is gone is no version.
#[test]
fn adopting_takes_only_what_is_there() {
    let f = Fixture::new();
    assert!(f.history.adopt("/tmp/t/nigdzie/history"));
    assert!(f.history.snapshot("a.md", "tutaj", "sync"));
    assert!(f.history.adopt(DIR));
    assert_eq!(f.contents("a.md"), strings(&["tutaj"]));

    let elsewhere = History::new(f.dynfs.clone(), f.clock.clone(), ELSEWHERE);
    let t = ms_of(2026, 10, 14, 8, 0);
    assert!(elsewhere.snapshot_bytes_at("a.md", b"jest", "sync", t));
    assert!(elsewhere.snapshot_bytes_at("a.md", b"zgubiona", "sync", t + MINUTE));
    let lost = elsewhere.list("a.md")[0].id.clone();
    assert!(
        f.dynfs
            .remove_file(&format!("{ELSEWHERE}/objects/{lost}.txt"))
    );

    assert!(f.history.adopt(ELSEWHERE));
    assert_eq!(f.contents("a.md"), strings(&["tutaj", "jest"]));
    assert_eq!(f.count_files(&format!("{ELSEWHERE}/index")), 0);
    assert_eq!(f.count_files(&format!("{ELSEWHERE}/objects")), 0);
}
