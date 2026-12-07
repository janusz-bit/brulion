//! Property tests of the engine: two devices over one in-memory server, random edits, creations,
//! appends and deletions on both (and on the server itself) between syncs. After both have synced
//! twice they hold the same files as the server (convergence), no line a device wrote is lost
//! (kept in place, merged, or in a conflict copy; a deletion loses against an edit), a binary
//! file one device wrote exists byte for byte, and a further sync changes nothing. The
//! mass-deletion guard: a device that lost a large share of its synced files deletes nothing on
//! the server until confirmed.

mod common;

use std::collections::BTreeMap;
use std::rc::Rc;

use brulion_sync::*;
use common::engine::*;
use proptest::prelude::*;

const TEXT_PATHS: [&str; 6] = [
    "a.md",
    "b.md",
    "Dziennik/2026-10-14.md",
    "Projekty/Plan.md",
    "Zażółć gęślą.md",
    "notatka.txt",
];
const BINARY: &str = "Załączniki/obraz.png";

#[derive(Debug, Clone)]
enum Op {
    /// Replace the text file's content with this many new lines.
    Write(usize, usize),
    /// Append this many new lines.
    Append(usize, usize),
    Delete(usize),
    /// Write the binary file with a new content.
    WriteBinary,
    DeleteBinary,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (0..TEXT_PATHS.len(), 1..4usize).prop_map(|(p, n)| Op::Write(p, n)),
        3 => (0..TEXT_PATHS.len(), 1..3usize).prop_map(|(p, n)| Op::Append(p, n)),
        2 => (0..TEXT_PATHS.len()).prop_map(Op::Delete),
        1 => Just(Op::WriteBinary),
        1 => Just(Op::DeleteBinary),
    ]
}

#[derive(Debug, Clone)]
struct Scenario {
    /// Lines of each text file at the start (0: absent).
    initial: Vec<usize>,
    binary: bool,
    a: Vec<Op>,
    b: Vec<Op>,
    server: Vec<Op>,
}

fn scenario() -> impl Strategy<Value = Scenario> {
    (
        proptest::collection::vec(0..4usize, TEXT_PATHS.len()),
        any::<bool>(),
        proptest::collection::vec(op(), 0..5),
        proptest::collection::vec(op(), 0..5),
        proptest::collection::vec(op(), 0..3),
    )
        .prop_map(|(initial, binary, a, b, server)| Scenario {
            initial,
            binary,
            a,
            b,
            server,
        })
}

/// Lines no two writers share: "<who><n> zażółć".
struct Lines {
    who: char,
    next: usize,
}

impl Lines {
    fn take(&mut self, n: usize) -> String {
        let mut out = String::new();
        for _ in 0..n {
            self.next += 1;
            out += &format!("{}{} zażółć\n", self.who, self.next);
        }
        out
    }
}

/// Where one writer's ops went: the content each touched path was left with (None: deleted).
#[derive(Default)]
struct Authored {
    text: BTreeMap<String, Option<String>>,
    binary: Option<Option<Vec<u8>>>,
}

fn binary_of(who: char, n: usize) -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0, 0xff];
    v.extend(format!("{who}{n}").bytes());
    v
}

trait Side {
    fn read_text(&self, path: &str) -> Option<String>;
    fn write_text(&self, path: &str, text: &str);
    fn delete(&self, path: &str);
    fn write_binary(&self, path: &str, data: &[u8]);
}

impl Side for Device {
    fn read_text(&self, path: &str) -> Option<String> {
        self.fs
            .file(&format!("{ROOT}/{path}"))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }
    fn write_text(&self, path: &str, text: &str) {
        assert!(self.write(path, text));
    }
    fn delete(&self, path: &str) {
        self.remove(path);
    }
    fn write_binary(&self, path: &str, data: &[u8]) {
        assert!(self.write_bytes(path, data));
    }
}

struct OnServer(Rc<MemServer>);

impl Side for OnServer {
    fn read_text(&self, path: &str) -> Option<String> {
        self.0.text(&format!("{FOLDER}/{path}"))
    }
    fn write_text(&self, path: &str, text: &str) {
        self.0.put_text(&format!("{FOLDER}/{path}"), text);
    }
    fn delete(&self, path: &str) {
        self.0.remove(&format!("{FOLDER}/{path}"));
    }
    fn write_binary(&self, path: &str, data: &[u8]) {
        self.0.put_file(&format!("{FOLDER}/{path}"), data);
    }
}

fn apply(side: &dyn Side, ops: &[Op], lines: &mut Lines) -> Authored {
    let mut authored = Authored::default();
    for op in ops {
        match *op {
            Op::Write(p, n) => {
                let text = lines.take(n);
                side.write_text(TEXT_PATHS[p], &text);
                authored.text.insert(TEXT_PATHS[p].into(), Some(text));
            }
            Op::Append(p, n) => {
                let text = side.read_text(TEXT_PATHS[p]).unwrap_or_default() + &lines.take(n);
                side.write_text(TEXT_PATHS[p], &text);
                authored.text.insert(TEXT_PATHS[p].into(), Some(text));
            }
            Op::Delete(p) => {
                if side.read_text(TEXT_PATHS[p]).is_some() {
                    side.delete(TEXT_PATHS[p]);
                    authored.text.insert(TEXT_PATHS[p].into(), None);
                }
            }
            Op::WriteBinary => {
                lines.next += 1;
                let data = binary_of(lines.who, lines.next);
                side.write_binary(BINARY, &data);
                authored.binary = Some(Some(data));
            }
            Op::DeleteBinary => {
                if side.read_text(BINARY).is_some() || authored.binary.is_some() {
                    side.delete(BINARY);
                    authored.binary = Some(None);
                }
            }
        }
    }
    authored
}

/// The notebook's own files (the vault's hidden ones left out).
fn notes(files: BTreeMap<String, String>) -> BTreeMap<String, String> {
    files
        .into_iter()
        .filter(|(p, _)| !p.starts_with('.') && !p.contains("/."))
        .collect()
}

fn confirm() -> SyncRunOptions {
    SyncRunOptions {
        confirm_deletions: true,
        ..SyncRunOptions::default()
    }
}

fn check(s: &Scenario) -> Result<(), TestCaseError> {
    let server = MemServer::new(&EventLoop::new(), &TestClock::default());
    let mut initial: Vec<(String, Vec<u8>)> = Vec::new();
    let mut base = Lines { who: 'z', next: 0 };
    for (i, &n) in s.initial.iter().enumerate() {
        if n > 0 {
            initial.push((TEXT_PATHS[i].into(), base.take(n).into_bytes()));
        }
    }
    if s.binary {
        initial.push((BINARY.into(), binary_of('z', 0)));
    }
    let files: Vec<(&str, &[u8])> = initial
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let a = Device::new(&server, "laptop", &files);
    let b = Device::new(&server, "telefon", &[]);
    let r = a.sync_with(confirm());
    prop_assert!(!r.failed(), "{:?}", r.sync_error);
    let r = b.sync_with(confirm());
    prop_assert!(!r.failed(), "{:?}", r.sync_error);
    prop_assert_eq!(notes(a.files()), notes(b.files()));

    let on_server = OnServer(server.clone());
    // Time goes on for the devices' file systems too (their clock is their own): an edit is
    // never stamped with the millisecond of the download it replaces.
    server.clock.advance(5_000);
    a.fs.advance_ns(5_000_000_000);
    b.fs.advance_ns(5_000_000_000);
    let mut written = vec![
        apply(&a, &s.a, &mut Lines { who: 'a', next: 0 }),
        apply(&b, &s.b, &mut Lines { who: 'b', next: 0 }),
    ];
    server.clock.advance(5_000);
    written.push(apply(
        &on_server,
        &s.server,
        &mut Lines { who: 's', next: 0 },
    ));
    server.clock.advance(5_000);

    for device in [&a, &b, &a, &b] {
        let before_files = notes(device.files());
        let before_server = notes(server.files(FOLDER));
        let mut r = device.sync_with(confirm());
        if r.sync_error.is(SyncErrorCode::RemoteEmpty) || r.sync_error.is(SyncErrorCode::LocalEmpty)
        {
            // The empty-side guard (by design even with deletions confirmed): it deletes nothing;
            // the user allows it. When a side looks empty with matching sizes on the other side,
            // the first pass runs non-deletion transfers (downloads, uploads, merges of newly
            // created paths) before the recheck refuses pass 2's deletions (the C++ too). So no
            // existing file disappears on either side.
            prop_assert_eq!(
                (r.deleted_local, r.deleted_remote),
                (0, 0),
                "{:?}",
                r.changes
            );
            let kept = notes(device.files());
            prop_assert!(
                before_files.keys().all(|p| kept.contains_key(p)),
                "a refused run deleted a local file: {:#?} -> {:#?}",
                before_files,
                kept
            );
            let after_server = notes(server.files(FOLDER));
            prop_assert!(
                before_server.keys().all(|p| after_server.contains_key(p)),
                "a refused run deleted a server file: {:#?} -> {:#?}",
                before_server,
                after_server
            );
            r = device.sync_with(SyncRunOptions {
                allow_empty_side: true,
                ..SyncRunOptions::default()
            });
        }
        prop_assert!(!r.failed(), "{:?} {:?}", r.remote_error, r.sync_error);
        prop_assert!(r.errors.is_empty(), "{:?}", r.errors);
        server.clock.advance(1_000);
    }
    let fa = notes(a.files());
    let fb = notes(b.files());
    let fs = notes(server.files(FOLDER));
    prop_assert_eq!(&fa, &fb);
    prop_assert_eq!(&fa, &fs);

    // No written line lost; a written binary exists byte for byte.
    let all: String = fa.values().cloned().collect();
    for w in &written {
        for content in w.text.values().flatten() {
            for line in content.lines() {
                prop_assert!(
                    line.starts_with('z') || all.contains(line),
                    "lost {:?}: {:#?}",
                    line,
                    fa
                );
            }
        }
        if let Some(Some(data)) = &w.binary {
            let text = String::from_utf8_lossy(data).into_owned();
            prop_assert!(fa.values().any(|v| *v == text), "lost a binary: {:#?}", fa);
        }
    }
    // Nothing more to do.
    for device in [&a, &b] {
        let r = device.sync_with(confirm());
        prop_assert_eq!(r.change_count(), 0, "{:?}", r.changes);
    }
    Ok(())
}

/// The failure of CI run 47675497247: device A deleted both synced files and wrote two new ones
/// of the same sizes. B then sees the server's files as possibly its own, moved (same sizes), so
/// its first pass downloaded them before the recheck refused to delete anything: two changes,
/// where the harness asserted none. A refused run may transfer non-deletion groups in pass 1; it
/// never deletes on either side.
#[test]
fn a_refused_empty_side_run_may_download_new_files() {
    let s = Scenario {
        initial: vec![0, 0, 0, 0, 3, 1],
        binary: false,
        a: vec![
            Op::Delete(5),
            Op::Write(0, 3),
            Op::Delete(4),
            Op::Write(1, 1),
        ],
        b: vec![],
        server: vec![],
    };
    check(&s).unwrap();
}

/// The failure of CI run 47679878001: same size-matching recheck, plus device B also wrote `a.md`,
/// so pass 1 merges `a.md` and downloads `b.md` before the recheck refuses pass 2's deletions.
#[test]
fn a_refused_empty_side_run_may_merge_new_files() {
    let s = Scenario {
        initial: vec![0, 0, 0, 0, 3, 1],
        binary: false,
        a: vec![
            Op::Delete(5),
            Op::Write(0, 3),
            Op::Delete(4),
            Op::Write(1, 1),
        ],
        b: vec![Op::Write(0, 1)],
        server: vec![],
    };
    check(&s).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    #[test]
    fn two_devices_converge_and_lose_nothing(s in scenario()) {
        check(&s)?;
    }

    #[test]
    fn the_mass_deletion_guard_holds(total in 12..30usize, share in 0.3f64..1.0) {
        let server = MemServer::new(&EventLoop::new(), &TestClock::default());
        let names: Vec<String> = (0..total).map(|i| format!("Notatka {i}.md")).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), b"tekst\n" as &[u8])).collect();
        let a = Device::new(&server, "laptop", &files);
        prop_assert_eq!(a.sync().uploaded as usize, total);
        let gone = ((total as f64 * share).ceil() as usize).max(MASS_DELETION_MIN_FILES as usize);
        let gone = gone.min(total);
        for n in &names[..gone] {
            a.remove(n);
        }
        let r = a.sync();
        prop_assert_eq!(r.deleted_remote, 0);
        prop_assert_eq!(server.files(FOLDER).len(), total);
        let options = if gone == total {
            // An empty side is refused outright; only allowing it applies the deletions.
            prop_assert!(r.sync_error.is(SyncErrorCode::LocalEmpty), "{:?}", r.sync_error);
            SyncRunOptions { allow_empty_side: true, ..SyncRunOptions::default() }
        } else {
            prop_assert!(r.needs_confirmation);
            prop_assert_eq!(r.pending_deletions.len(), gone);
            confirm()
        };
        // Confirmed: applied.
        let r = a.sync_with(options);
        prop_assert_eq!(r.deleted_remote as usize, gone);
        prop_assert_eq!(server.files(FOLDER).len(), total - gone);
    }
}
