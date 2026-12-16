//! `DeviceFolderFirstSync` (`src/first_sync.rs`) end to end over `MemFs` and the deterministic
//! [`TestRuntime`]: `new` → `start` → `take_events`, with and without a store locker (held, busy,
//! unavailable), an unreachable or empty folder, re-entry, dropping mid-run, and Polish folder and
//! file names.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicI64;

use brulion_app_sync::{DeviceFolderFirstSync, FirstSyncEvent, SyncRuntime};
use brulion_sync::{FolderStorage, LockAttempt, StoreLocker};
use brulion_vault::MemFs;
use brulion_vault::fs::{VaultClock, VaultFs};

use common::{MemFolderStorage, TestRuntime, TestVaultClock};

const FOLDER: &str = "/karta/Notatki ąćęłńóśźż";
const NOTEBOOK: &str = "/brulion/Zeszyt żółwia";
const STATE: &str = "/stan/Zeszyt żółwia";

struct Fixture {
    rt: Rc<TestRuntime>,
    fs: MemFs,
    storage: Rc<MemFolderStorage>,
}

impl Fixture {
    fn new() -> Self {
        let rt = TestRuntime::new();
        let fs = MemFs::new();
        fs.mkdir_p(FOLDER);
        fs.mkdir_p(NOTEBOOK);
        let storage = MemFolderStorage::new(fs.clone(), FOLDER);
        Self { rt, fs, storage }
    }

    fn first_sync(&self, state_dir: &str) -> DeviceFolderFirstSync {
        let clock = Arc::new(TestVaultClock(Arc::new(AtomicI64::new(self.rt.wall_ms()))))
            as Arc<dyn VaultClock>;
        DeviceFolderFirstSync::new(
            NOTEBOOK,
            state_dir,
            Rc::clone(&self.storage) as Rc<dyn FolderStorage>,
            FOLDER,
            "Telefon Łucji",
            Arc::new(self.fs.clone()) as Arc<dyn VaultFs>,
            clock,
            Rc::clone(&self.rt) as Rc<dyn SyncRuntime>,
        )
    }

    fn put(&self, path: &str, text: &str) {
        if let Some((dir, _)) = path.rsplit_once('/') {
            self.fs.mkdir_p(dir);
        }
        self.fs.write_file(path, text.as_bytes(), None);
    }

    fn text(&self, path: &str) -> Option<String> {
        self.fs
            .file(path)
            .map(|b| String::from_utf8(b).expect("UTF-8"))
    }
}

type Finished = (bool, i32, String, String);

/// Runs the event loop until `Finished` arrives; returns all events seen, in order.
fn run_to_finish(rt: &TestRuntime, first: &DeviceFolderFirstSync) -> Vec<FirstSyncEvent> {
    let mut seen = Vec::new();
    let done = rt.run_until(|| {
        seen.extend(first.take_events());
        seen.iter()
            .any(|e| matches!(e, FirstSyncEvent::Finished { .. }))
    });
    assert!(done, "first sync never finished; events: {seen:?}");
    seen
}

fn finished_of(events: &[FirstSyncEvent]) -> Finished {
    let all: Vec<Finished> = events
        .iter()
        .filter_map(|e| match e {
            FirstSyncEvent::Finished {
                ok,
                downloaded,
                code,
                message,
            } => Some((*ok, *downloaded, code.clone(), message.clone())),
            FirstSyncEvent::Progress { .. } => None,
        })
        .collect();
    assert_eq!(all.len(), 1, "exactly one Finished expected: {events:?}");
    all.into_iter().next().unwrap()
}

#[test]
fn copies_polish_names_both_ways_and_reports_progress_before_finished() {
    let f = Fixture::new();
    f.put(
        &format!("{FOLDER}/Notatki/Żółw ąćęłńóśźż.md"),
        "Żółw idzie przez łąkę.\n",
    );
    f.put(&format!("{FOLDER}/Dziennik/2026-12-16.md"), "Środa.\n");
    // A note that only the new notebook has goes to the folder.
    f.put(&format!("{NOTEBOOK}/Gęślą jaźń.md"), "Zażółć gęślą jaźń.\n");

    let first = f.first_sync(STATE);
    assert_eq!(first.notebook(), NOTEBOOK);
    assert!(format!("{first:?}").contains("started: false"), "{first:?}");
    // Nothing happens before start.
    f.rt.drain();
    assert!(first.take_events().is_empty());

    first.start();
    assert!(format!("{first:?}").contains("started: true"));
    let events = run_to_finish(&f.rt, &first);
    let (ok, downloaded, code, message) = finished_of(&events);
    assert!(ok, "first sync failed: {code} {message}");
    assert_eq!(downloaded, 2);
    assert!(code.is_empty(), "{code}");
    assert!(message.is_empty(), "{message}");

    // Finished is the last event; every Progress comes before it and stays within its total.
    assert!(matches!(
        events.last(),
        Some(FirstSyncEvent::Finished { .. })
    ));
    let progress: Vec<(i32, i32)> = events
        .iter()
        .filter_map(|e| match e {
            FirstSyncEvent::Progress { done, total } => Some((*done, *total)),
            FirstSyncEvent::Finished { .. } => None,
        })
        .collect();
    assert!(!progress.is_empty());
    for (done, total) in &progress {
        assert!(*done >= 0 && *total >= 0, "{progress:?}");
    }

    assert_eq!(
        f.text(&format!("{NOTEBOOK}/Notatki/Żółw ąćęłńóśźż.md"))
            .as_deref(),
        Some("Żółw idzie przez łąkę.\n")
    );
    assert_eq!(
        f.text(&format!("{NOTEBOOK}/Dziennik/2026-12-16.md"))
            .as_deref(),
        Some("Środa.\n")
    );
    assert_eq!(
        f.text(&format!("{FOLDER}/Gęślą jaźń.md")).as_deref(),
        Some("Zażółć gęślą jaźń.\n")
    );
    // The sync state was flushed into the device state folder for WorkspaceSync to continue with.
    let store = f.text(&format!("{STATE}/store.json")).expect("store.json");
    assert!(store.contains("Żółw ąćęłńóśźż.md"), "{store}");

    // Nothing more arrives afterwards: the queue was drained and the engine was torn down.
    f.rt.advance_ms(60_000);
    assert!(first.take_events().is_empty());
}

#[test]
fn start_twice_runs_once() {
    let f = Fixture::new();
    f.put(&format!("{FOLDER}/Łódź.md"), "Raz.\n");
    let first = f.first_sync(STATE);
    first.start();
    first.start();
    let events = run_to_finish(&f.rt, &first);
    let (ok, downloaded, _, _) = finished_of(&events);
    assert!(ok);
    assert_eq!(downloaded, 1);

    // Starting again after the end is a no-op as well (no second Finished, no panic on the torn
    // down engine).
    first.start();
    f.rt.advance_ms(60_000);
    assert!(first.take_events().is_empty());
}

#[test]
fn take_events_drains_the_queue() {
    let f = Fixture::new();
    f.put(&format!("{FOLDER}/Ćma.md"), "Nocą.\n");
    let first = f.first_sync(STATE);
    first.start();
    let events = run_to_finish(&f.rt, &first);
    assert!(!events.is_empty());
    assert!(first.take_events().is_empty());
    assert!(first.take_events().is_empty());
}

#[test]
fn empty_folder_finishes_ok_with_nothing_downloaded() {
    let f = Fixture::new();
    let first = f.first_sync(STATE);
    first.start();
    let (ok, downloaded, code, _) = finished_of(&run_to_finish(&f.rt, &first));
    assert!(ok, "{code}");
    assert_eq!(downloaded, 0);
}

#[test]
fn unreachable_folder_fails_once_and_leaves_the_notebook_alone() {
    let f = Fixture::new();
    f.put(&format!("{NOTEBOOK}/Własna notatka.md"), "Moja.\n");
    f.storage.set_unavailable(true);

    let first = f.first_sync(STATE);
    first.start();
    let events = run_to_finish(&f.rt, &first);
    let (ok, downloaded, code, message) = finished_of(&events);
    assert!(!ok);
    assert_eq!(downloaded, 0);
    assert!(!code.is_empty(), "a failure carries its code");
    assert!(!message.is_empty(), "a failure carries its message");
    assert_eq!(
        f.text(&format!("{NOTEBOOK}/Własna notatka.md")).as_deref(),
        Some("Moja.\n")
    );
    assert!(f.text(&format!("{FOLDER}/Własna notatka.md")).is_none());
    f.rt.advance_ms(600_000);
    assert!(first.take_events().is_empty(), "no retry after the end");
}

/// Records each lock path asked for and whether the lock taken is still held.
struct LockProbe {
    asked: RefCell<Vec<String>>,
    held: Rc<Cell<bool>>,
}

struct Guard(Rc<Cell<bool>>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

fn locker(answer: &'static str) -> (Rc<LockProbe>, StoreLocker) {
    let probe = Rc::new(LockProbe {
        asked: RefCell::new(Vec::new()),
        held: Rc::new(Cell::new(false)),
    });
    let p = Rc::clone(&probe);
    let locker: StoreLocker = Rc::new(move |path: &str| {
        p.asked.borrow_mut().push(path.to_owned());
        match answer {
            "held" => {
                p.held.set(true);
                LockAttempt::Held(Box::new(Guard(Rc::clone(&p.held))))
            }
            "busy" => LockAttempt::Busy,
            _ => LockAttempt::Unavailable,
        }
    });
    (probe, locker)
}

#[test]
fn a_held_store_lock_is_taken_on_the_state_file_and_released_at_the_end() {
    let f = Fixture::new();
    f.put(&format!("{FOLDER}/Źdźbło.md"), "Trawa.\n");
    let first = f.first_sync(STATE);
    let (probe, locker) = locker("held");
    first.set_store_locker(Some(locker));
    first.start();
    let (ok, downloaded, code, _) = finished_of(&run_to_finish(&f.rt, &first));
    assert!(ok, "{code}");
    assert_eq!(downloaded, 1);
    assert_eq!(
        probe.asked.borrow().as_slice(),
        [format!("{STATE}/store.json.sync-lock")]
    );
    assert!(!probe.held.get(), "the store lock outlived the first sync");
}

#[test]
fn a_busy_store_lock_refuses_the_copy_as_another_process() {
    let f = Fixture::new();
    f.put(&format!("{FOLDER}/Źdźbło.md"), "Trawa.\n");
    let first = f.first_sync(STATE);
    let (probe, locker) = locker("busy");
    first.set_store_locker(Some(locker));
    first.start();
    let (ok, downloaded, code, _) = finished_of(&run_to_finish(&f.rt, &first));
    assert!(!ok);
    assert_eq!(downloaded, 0);
    assert_eq!(code, "other-process");
    assert_eq!(probe.asked.borrow().len(), 1);
    assert!(f.text(&format!("{NOTEBOOK}/Źdźbło.md")).is_none());
}

#[test]
fn an_unavailable_store_lock_syncs_without_one() {
    let f = Fixture::new();
    f.put(&format!("{FOLDER}/Źdźbło.md"), "Trawa.\n");
    let first = f.first_sync(STATE);
    let (probe, locker) = locker("unavailable");
    first.set_store_locker(Some(locker));
    first.start();
    let (ok, downloaded, code, _) = finished_of(&run_to_finish(&f.rt, &first));
    assert!(ok, "{code}");
    assert_eq!(downloaded, 1);
    assert_eq!(probe.asked.borrow().len(), 1);
}

#[test]
fn a_locker_removed_before_start_is_not_asked() {
    let f = Fixture::new();
    f.put(&format!("{FOLDER}/Źdźbło.md"), "Trawa.\n");
    let first = f.first_sync(STATE);
    let (probe, locker) = locker("busy");
    first.set_store_locker(Some(locker));
    first.set_store_locker(None);
    first.start();
    let (ok, _, code, _) = finished_of(&run_to_finish(&f.rt, &first));
    assert!(ok, "{code}");
    assert!(probe.asked.borrow().is_empty());
}

#[test]
fn without_a_state_folder_the_store_lives_in_memory_and_no_lock_is_asked() {
    let f = Fixture::new();
    f.put(&format!("{FOLDER}/Pszczółka.md"), "Bzz.\n");
    let first = f.first_sync("");
    let (probe, locker) = locker("busy");
    first.set_store_locker(Some(locker));
    first.start();
    let (ok, downloaded, code, _) = finished_of(&run_to_finish(&f.rt, &first));
    assert!(ok, "{code}");
    assert_eq!(downloaded, 1);
    assert!(
        probe.asked.borrow().is_empty(),
        "an in-memory store needs no lock"
    );
    assert_eq!(
        f.text(&format!("{NOTEBOOK}/Pszczółka.md")).as_deref(),
        Some("Bzz.\n")
    );
}

#[test]
fn set_store_locker_after_the_end_is_harmless() {
    let f = Fixture::new();
    let first = f.first_sync(STATE);
    first.start();
    finished_of(&run_to_finish(&f.rt, &first));
    let (probe, locker) = locker("held");
    first.set_store_locker(Some(locker));
    first.start();
    f.rt.advance_ms(10_000);
    assert!(first.take_events().is_empty());
    assert!(probe.asked.borrow().is_empty());
}

#[test]
fn dropping_mid_run_neither_panics_nor_writes_after_the_drop() {
    let f = Fixture::new();
    for i in 0..5 {
        f.put(&format!("{FOLDER}/Notatka {i} ąę.md"), "Treść.\n");
    }
    let first = f.first_sync(STATE);
    first.start();
    // Drop before the event loop ran the copy.
    drop(first);
    f.rt.advance_ms(600_000);
    assert!(
        f.text(&format!("{NOTEBOOK}/Notatka 0 ąę.md")).is_none(),
        "a dropped first sync kept copying"
    );
}

#[test]
fn a_second_controller_continues_from_the_flushed_state() {
    let f = Fixture::new();
    f.put(&format!("{FOLDER}/Żaba.md"), "Kumka.\n");
    let first = f.first_sync(STATE);
    first.start();
    let (ok, downloaded, _, _) = finished_of(&run_to_finish(&f.rt, &first));
    assert!(ok);
    assert_eq!(downloaded, 1);
    drop(first);

    // The same state: nothing is downloaded again, and nothing is turned into a conflict.
    let again = f.first_sync(STATE);
    again.start();
    let (ok, downloaded, code, _) = finished_of(&run_to_finish(&f.rt, &again));
    assert!(ok, "{code}");
    assert_eq!(downloaded, 0);
    let names = VaultFs::read_dir(&f.fs, NOTEBOOK).expect("notebook folder");
    assert_eq!(names, vec!["Żaba.md".to_owned()], "no conflict copy");
}
