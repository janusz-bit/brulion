//! Port of all 29 UI-free tests from `tests/app/shell/tst_workspace_backups.cpp` (schedule,
//! clock-set-back, empty notebook, pruning, folder choices, unplugged drive, restore plan, apply,
//! history, and trash, picked files, foreign warnings, hostile/truncated/manifest-less ZIPs,
//! browser picker bytes, unreadable documents, concurrent restore refusal, failed safety backup,
//! browser deferred-storage rules, close while running, drive pulled mid-run, incomplete copy
//! protection, settings-only notebook, safety backup missing touched file, foreign notebook copies,
//! lost device state, unloaded browser mount, interrupted restore, finished restore marker,
//! default folder inside notebook, no device state, and paused/available behavior).

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use brulion_app_workspace_ops::workspacebackups::{
    BackupAttachment, BackupEvent, BackupMessageKind, BackupPhase, BackupPlatform, BackupStatus,
    RestorePlanSummary, RestoreSource, WorkspaceBackups,
};
use brulion_dates::add_days;
use brulion_vault::{ChangeSource, StdFs, SystemClock, Vault};
use jiff::SignedDuration;
use jiff::civil::DateTime;

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "brulion-app-workspace-ops-bkp-{}-{}-{id}",
            std::process::id(),
            tag
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path_str(&self, rel: &str) -> String {
        self.0.join(rel).to_string_lossy().replace('\\', "/")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct TestPlatform {
    temp_dir: String,
    available_bytes: Option<i64>,
}

impl TestPlatform {
    fn new(tmp: &TempDir) -> Self {
        let temp_dir = tmp.path_str("tmp");
        std::fs::create_dir_all(&temp_dir).unwrap();
        Self {
            temp_dir,
            available_bytes: None,
        }
    }
}

impl BackupPlatform for TestPlatform {
    fn available_bytes(&self, _path: &str) -> Option<i64> {
        self.available_bytes
    }

    fn temp_dir(&self) -> String {
        self.temp_dir.clone()
    }
}

fn write_raw(file: &str, bytes: &[u8]) {
    if let Some(parent) = Path::new(file).parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(file, bytes).unwrap();
}

fn read_raw(file: &str) -> Vec<u8> {
    std::fs::read(file).unwrap_or_default()
}

fn zips_in(folder: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".zip"))
        .collect();
    out.sort();
    out
}

fn file_url(path: &str) -> String {
    let encoded = path.replace('%', "%25").replace(' ', "%20");
    format!("file://{encoded}")
}

fn default_clock() -> Rc<Cell<DateTime>> {
    Rc::new(Cell::new(
        DateTime::new(2026, 10, 14, 10, 30, 0, 0).unwrap(),
    ))
}

fn advance_days(clock: &Rc<Cell<DateTime>>, days: i64) {
    let dt = clock.get();
    let d = add_days(dt.date(), days).unwrap();
    clock.set(d.at(dt.hour(), dt.minute(), dt.second(), 0));
}

fn advance_secs(clock: &Rc<Cell<DateTime>>, secs: i64) {
    let dt = clock
        .get()
        .checked_add(SignedDuration::from_secs(secs))
        .unwrap();
    clock.set(dt);
}

fn open_vault_and_backups(
    root: &str,
    state: &str,
    clock: &Rc<Cell<DateTime>>,
    platform: &dyn BackupPlatform,
) -> (Vault, WorkspaceBackups) {
    std::fs::create_dir_all(root).unwrap();
    if !state.is_empty() {
        std::fs::create_dir_all(state).unwrap();
    }
    let mut vault = Vault::new(root, state, Arc::new(StdFs::new()), Arc::new(SystemClock));
    vault.open().expect("open vault");
    let _ = vault.take_events();

    let clock_ref = clock.clone();
    let mut b = WorkspaceBackups::new(Box::new(move || clock_ref.get()));
    b.set_check_timings(24 * 3600 * 1000, 24 * 3600 * 1000);
    let notebook_name = Path::new(root)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let default_folder = if state.is_empty() {
        String::new()
    } else {
        format!("{state}/backups")
    };
    b.attach(
        &vault,
        BackupAttachment {
            notebook_name,
            default_folder,
            work_folder: String::new(),
            max_bytes: 0,
        },
    );
    b.start(&vault, platform);
    b.drive_all_sync(&mut vault, platform);
    let _ = b.take_events();
    (vault, b)
}

fn run_check(
    b: &mut WorkspaceBackups,
    vault: &mut Vault,
    platform: &dyn BackupPlatform,
) -> (String, Vec<BackupEvent>) {
    let _ = b.take_events();
    b.check(vault, platform);
    b.drive_all_sync(vault, platform);
    let events = b.take_events();
    let written = events
        .iter()
        .find_map(|e| match e {
            BackupEvent::BackupWritten(name) => Some(name.clone()),
            _ => None,
        })
        .unwrap_or_default();
    (written, events)
}

fn create_now_sync(
    b: &mut WorkspaceBackups,
    vault: &mut Vault,
    platform: &dyn BackupPlatform,
) -> bool {
    let _ = b.take_events();
    if !b.create_now(vault, platform) {
        return false;
    }
    b.drive_all_sync(vault, platform);
    let events = b.take_events();
    let written = events
        .iter()
        .filter(|e| matches!(e, BackupEvent::BackupWritten(_)))
        .count();
    written == 1 && !b.backups().is_empty()
}

fn plan_restore_sync(
    b: &mut WorkspaceBackups,
    vault: &mut Vault,
    name: &str,
    allow_foreign: bool,
    platform: &dyn BackupPlatform,
) -> Option<RestorePlanSummary> {
    let _ = b.take_events();
    if !b.prepare_restore(vault, name, allow_foreign, platform) {
        return None;
    }
    b.drive_all_sync(vault, platform);
    b.take_events().into_iter().find_map(|e| match e {
        BackupEvent::RestorePlanReady(plan) => Some(plan),
        _ => None,
    })
}

fn copy_of_newest(b: &WorkspaceBackups, vault: &Vault, where_dir: &str, name: &str) -> String {
    let source = &b.backups()[0].name;
    std::fs::create_dir_all(where_dir).unwrap();
    let target = format!("{where_dir}/{name}");
    let _ = std::fs::remove_file(&target);
    let src_path = format!("{}/{source}", b.folder(Some(vault)));
    std::fs::copy(&src_path, &target).expect("copy backup");
    target
}

fn messages_of(events: &[BackupEvent]) -> Vec<(String, BackupMessageKind)> {
    events
        .iter()
        .filter_map(|e| match e {
            BackupEvent::MessageRequested { text, kind } => Some((text.clone(), *kind)),
            _ => None,
        })
        .collect()
}

#[test]
fn schedule_over_days() {
    let tmp = TempDir::new("schedule");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-1");
    let state = format!("{root}-state");
    write_raw(&format!("{root}/Notatka ąć.md"), b"- a\n");

    let (mut vault, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
    assert!(b.available());
    assert!(b.enabled(Some(&vault)));
    assert_eq!(b.interval(Some(&vault)), "daily");
    assert_eq!(b.keep(Some(&vault)), 7);
    assert_eq!(b.status(Some(&vault)), BackupStatus::None);
    assert!(b.folder(Some(&vault)).starts_with(&state));
    assert!(!b.folder(Some(&vault)).starts_with(&format!("{root}/")));

    // First check creates a backup named after the notebook.
    let (first, _) = run_check(&mut b, &mut vault, &platform);
    assert_eq!(first, "Brulion-Żółw-1-2026-10-14-103000.zip");
    assert_eq!(zips_in(&b.folder(Some(&vault))), vec![first]);
    assert_eq!(b.status(Some(&vault)), BackupStatus::Ok);
    assert!(!b.last_backup_text(Some(&vault)).is_empty());
    assert_eq!(b.backups().len(), 1);

    // Same day, even after an edit: not due.
    assert!(vault.write_text("Notatka ąć.md", "- b\n", ChangeSource::User));
    assert_eq!(run_check(&mut b, &mut vault, &platform).0, "");

    // Next day: due and changed.
    advance_days(&clock, 1);
    assert!(!run_check(&mut b, &mut vault, &platform).0.is_empty());

    // Day after, unchanged: nothing written no matter how often it checks.
    advance_days(&clock, 1);
    assert_eq!(run_check(&mut b, &mut vault, &platform).0, "");
    assert_eq!(run_check(&mut b, &mut vault, &platform).0, "");
    assert_eq!(zips_in(&b.folder(Some(&vault))).len(), 2);

    // A change is backed up at the next check that same day.
    assert!(vault.write_text("Nowa.md", "- nowa\n", ChangeSource::User));
    assert!(!run_check(&mut b, &mut vault, &platform).0.is_empty());

    // Unchanged, but the last backup file is gone: written again.
    advance_days(&clock, 1);
    let before = zips_in(&b.folder(Some(&vault)));
    std::fs::remove_file(format!(
        "{}/{}",
        b.folder(Some(&vault)),
        before.last().unwrap()
    ))
    .unwrap();
    assert!(!run_check(&mut b, &mut vault, &platform).0.is_empty());

    // Weekly: 6 days not enough, 7 days is.
    b.set_interval(&mut vault, "weekly", &platform);
    b.drive_all_sync(&mut vault, &platform);
    assert!(vault.write_text("Nowa.md", "- zmiana\n", ChangeSource::User));
    advance_days(&clock, 6);
    assert_eq!(run_check(&mut b, &mut vault, &platform).0, "");
    advance_days(&clock, 1);
    assert!(!run_check(&mut b, &mut vault, &platform).0.is_empty());

    // Off: never runs.
    b.set_enabled(&mut vault, false, &platform);
    assert!(vault.write_text("Nowa.md", "- znów\n", ChangeSource::User));
    advance_days(&clock, 30);
    assert_eq!(run_check(&mut b, &mut vault, &platform).0, "");

    // Settings persist across reopen, and never live inside the vault.
    vault.store().flush();
    drop(b);
    drop(vault);
    let (vault2, b2) = open_vault_and_backups(&root, &state, &clock, &platform);
    assert!(!b2.enabled(Some(&vault2)));
    assert_eq!(b2.interval(Some(&vault2)), "weekly");
    assert!(!Path::new(&format!("{root}/backups")).exists());
}

#[test]
fn a_clock_set_back_does_not_wedge_it() {
    let tmp = TempDir::new("clockback");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-2");
    let state = format!("{root}-state");
    write_raw(&format!("{root}/a.md"), b"- a\n");

    let (mut vault, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
    let (future, _) = run_check(&mut b, &mut vault, &platform);
    assert!(!future.is_empty());

    clock.set(DateTime::new(2024, 10, 14, 10, 30, 0, 0).unwrap());
    assert!(vault.write_text("a.md", "- bb\n", ChangeSource::User));
    let (past, _) = run_check(&mut b, &mut vault, &platform);
    assert!(!past.is_empty(), "a last backup in the future is due");

    // Newest by clock is older by name: still protected from pruning.
    b.set_keep(&mut vault, 1);
    assert!(vault.write_text("a.md", "- ccc\n", ChangeSource::User));
    advance_days(&clock, 1);
    let (next, _) = run_check(&mut b, &mut vault, &platform);
    assert!(!next.is_empty());
    assert!(zips_in(&b.folder(Some(&vault))).contains(&next));
}

#[test]
fn an_empty_notebook_is_not_backed_up_by_schedule() {
    let tmp = TempDir::new("empty");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-empty");
    let state = format!("{root}-state");

    let (mut vault, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
    assert_eq!(run_check(&mut b, &mut vault, &platform).0, "");
    assert!(!b.create_now(&mut vault, &platform));
}

#[test]
fn pruning_takes_only_its_own() {
    let tmp = TempDir::new("prune");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-prune");
    let state = format!("{root}-state");
    write_raw(&format!("{root}/a.md"), b"- a\n");

    let chosen = tmp.path_str("pendrive");
    let foreign = vec![
        format!("{chosen}/Brulion-Żółw-prune-2020-01-01-120000.zip"),
        format!("{chosen}/Brulion-Inny-2020-01-01-120000.zip"),
        format!("{chosen}/zdjęcia.zip"),
        format!("{chosen}/notatka.md"),
    ];
    for f in &foreign {
        write_raw(f, b"cudze");
    }

    let (mut vault, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
    b.choose_folder(&vault, &file_url(&chosen), &platform);
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(b.folder(Some(&vault)), chosen);
    assert!(!b.using_default_folder(Some(&vault)));

    b.set_keep(&mut vault, 2);
    for i in 0..4usize {
        assert!(vault.write_text(
            "a.md",
            &format!("- wersja {i} {}\n", "x".repeat(i)),
            ChangeSource::User,
        ));
        assert!(!run_check(&mut b, &mut vault, &platform).0.is_empty());
        advance_days(&clock, 1);
    }
    assert_eq!(zips_in(&chosen).len(), 2 + 3);
    for f in &foreign {
        assert_eq!(read_raw(f), b"cudze");
    }
    assert!(!b.remove(&vault, "zdjęcia.zip", false));
    assert!(!b.remove(&vault, "../a.md", false));
    assert!(Path::new(&format!("{chosen}/zdjęcia.zip")).exists());

    b.use_default_folder(&mut vault);
    b.drive_all_sync(&mut vault, &platform);
    assert!(b.using_default_folder(Some(&vault)));
    assert_eq!(zips_in(&chosen).len(), 5);
}

#[test]
fn folder_choices() {
    let tmp = TempDir::new("folders");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-folders");
    let state = format!("{root}-state");
    write_raw(&format!("{root}/a.md"), b"- a\n");

    let (mut vault, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
    let default_folder = b.folder(Some(&vault));

    // Inside notebook: refused.
    std::fs::create_dir_all(format!("{root}/Kopie")).unwrap();
    let _ = b.take_events();
    b.choose_folder(&vault, &file_url(&format!("{root}/Kopie")), &platform);
    let msgs = messages_of(&b.take_events());
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].1, BackupMessageKind::Error);

    b.choose_folder(&vault, &file_url(&root), &platform);
    assert_eq!(messages_of(&b.take_events()).len(), 1);
    assert_eq!(b.folder(Some(&vault)), default_folder);

    // Cloud content:// URI and https:// URL: refused.
    b.choose_folder(
        &vault,
        "content://com.google.android.apps.docs.storage/tree/acc%3D1",
        &platform,
    );
    assert_eq!(messages_of(&b.take_events()).len(), 1);
    assert_eq!(b.folder(Some(&vault)), default_folder);

    b.choose_folder(&vault, "https://example.com/kopie", &platform);
    assert_eq!(messages_of(&b.take_events()).len(), 1);
    assert_eq!(b.folder(Some(&vault)), default_folder);

    // Missing folder: refused and never created.
    let missing = tmp.path_str("nie ma");
    b.choose_folder(&vault, &file_url(&missing), &platform);
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(messages_of(&b.take_events()).len(), 1);
    assert_eq!(b.folder(Some(&vault)), default_folder);
    assert!(!Path::new(&missing).exists());
}

#[test]
fn an_unplugged_folder_is_a_status_not_a_loss() {
    let tmp = TempDir::new("unplugged");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-drive");
    let state = format!("{root}-state");
    write_raw(&format!("{root}/a.md"), b"- a\n");
    let drive = tmp.path_str("dysk-1");
    std::fs::create_dir_all(&drive).unwrap();

    let (mut vault, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
    b.choose_folder(&vault, &file_url(&drive), &platform);
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(b.folder(Some(&vault)), drive);
    assert!(!run_check(&mut b, &mut vault, &platform).0.is_empty());
    let older = zips_in(&drive)[0].clone();
    let older_bytes = read_raw(&format!("{drive}/{older}"));

    // Unplug drive.
    let away = format!("{drive}-odpięty");
    std::fs::rename(&drive, &away).unwrap();
    assert!(vault.write_text("a.md", "- bb\n", ChangeSource::User));
    advance_days(&clock, 1);

    let (written, events) = run_check(&mut b, &mut vault, &platform);
    assert!(written.is_empty());
    assert_eq!(b.status(Some(&vault)), BackupStatus::Failed);
    assert!(b.status_text(Some(&vault), &platform).contains(&drive));
    let msgs = messages_of(&events);
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].1, BackupMessageKind::Warning);
    assert!(!Path::new(&drive).exists());

    // Repeated automatic check: still failed in status, no duplicate toast.
    let (written2, events2) = run_check(&mut b, &mut vault, &platform);
    assert!(written2.is_empty());
    assert!(messages_of(&events2).is_empty());

    // Plug back in: succeeds, older copy untouched.
    std::fs::rename(&away, &drive).unwrap();
    assert!(!run_check(&mut b, &mut vault, &platform).0.is_empty());
    assert_eq!(b.status(Some(&vault)), BackupStatus::Ok);
    assert_eq!(b.status_text(Some(&vault), &platform), "");
    assert_eq!(read_raw(&format!("{drive}/{older}")), older_bytes);
    assert_eq!(zips_in(&drive).len(), 2);
}

#[test]
fn restore_from_plan_to_files() {
    let tmp = TempDir::new("restore");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-restore");
    let state = format!("{root}-state");
    let crlf = "- zażółć\r\n- gęślą\r\n".as_bytes();
    let binary = b"\x89PNG\0\0\x01\x02";
    write_raw(&format!("{root}/Żółw.md"), crlf);
    write_raw(&format!("{root}/assets/a.png"), binary);
    write_raw(&format!("{root}/Bez zmian.md"), b"- ta sama\n");

    let (mut vault, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
    b.set_keep(&mut vault, 1); // safety backup must not prune the backup being restored
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let source = b.backups()[0].name.clone();

    assert!(vault.write_text("Żółw.md", "- po kopii\n", ChangeSource::User));
    assert!(vault.remove("assets/a.png", ChangeSource::User));
    assert!(vault.write_text("Późniejsza.md", "- nowa\n", ChangeSource::User));
    advance_secs(&clock, 120);

    let plan = plan_restore_sync(&mut b, &mut vault, &source, false, &platform).expect("plan");
    assert_eq!(plan.name, source);
    assert_eq!(plan.changed, 1);
    assert_eq!(plan.recreated, 1);
    assert_eq!(plan.trashed, 1);
    assert_eq!(plan.identical, 1);
    assert!(plan.has_changes);
    assert!(Path::new(&format!("{root}/Późniejsza.md")).exists());

    let _ = b.take_events();
    b.confirm_restore(&mut vault, &platform);
    assert!(b.running());
    b.drive_all_sync(&mut vault, &platform);
    let events = b.take_events();

    assert_eq!(read_raw(&format!("{root}/Żółw.md")), crlf);
    assert_eq!(read_raw(&format!("{root}/assets/a.png")), binary);
    assert!(!Path::new(&format!("{root}/Późniejsza.md")).exists());
    let msgs = messages_of(&events);
    assert_eq!(msgs.last().unwrap().1, BackupMessageKind::Success);

    // Reversible three ways: safety backup (+ source kept), History, trash.
    let written: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            BackupEvent::BackupWritten(n) => Some(n.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(written.len(), 1);
    let safety = &written[0];
    assert_ne!(safety, &source);
    let zips = zips_in(&b.folder(Some(&vault)));
    assert_eq!(zips.len(), 2);
    assert!(zips.contains(&source));
    assert!(zips.contains(safety));

    let history = vault.history().unwrap();
    let versions = history.list("Żółw.md");
    assert!(!versions.is_empty());
    assert_eq!(
        history.read(&versions[0].id).as_deref(),
        Some("- po kopii\n")
    );

    // Restoring again changes nothing.
    let again = plan_restore_sync(&mut b, &mut vault, &source, false, &platform).expect("plan2");
    assert!(!again.has_changes);
    b.dismiss_restore();
}

#[test]
fn restore_from_a_picked_file() {
    let tmp = TempDir::new("picked");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-picked");
    let state = format!("{root}-state");
    let crlf = "- zażółć\r\n- gęślą\r\n".as_bytes();
    write_raw(&format!("{root}/Żółw.md"), crlf);
    write_raw(
        &format!("{root}/Podfolder ąę/Łódź.md"),
        "- w głębi\n".as_bytes(),
    );
    write_raw(&format!("{root}/Bez zmian.md"), b"- ta sama\n");

    let (mut vault, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let picked = copy_of_newest(
        &b,
        &vault,
        &tmp.path_str("Pobrane ąę"),
        "Moja kopia — zażółć.zip",
    );
    for zip in zips_in(&b.folder(Some(&vault))) {
        std::fs::remove_file(format!("{}/{zip}", b.folder(Some(&vault)))).unwrap();
    }
    b.refresh(&vault);
    b.drive_all_sync(&mut vault, &platform);
    assert!(b.backups().is_empty());

    assert!(vault.write_text("Żółw.md", "- po kopii\n", ChangeSource::User));
    assert!(vault.remove("Podfolder ąę/Łódź.md", ChangeSource::User));
    assert!(vault.write_text("Późniejsza.md", "- nowa\n", ChangeSource::User));
    advance_secs(&clock, 120);

    let _ = b.take_events();
    assert!(b.prepare_restore_from_file(&mut vault, &file_url(&picked), &platform));
    assert!(b.running());
    b.drive_all_sync(&mut vault, &platform);
    let plan = b
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            BackupEvent::RestorePlanReady(p) => Some(p),
            _ => None,
        })
        .expect("plan");
    assert_eq!(plan.source, RestoreSource::File);
    assert_eq!(plan.file_name, "Moja kopia — zażółć.zip");
    assert!(!plan.foreign);
    assert_eq!(plan.files, 3);
    assert!(!plan.size_text.is_empty());
    assert_eq!(plan.changed, 1);
    assert_eq!(plan.recreated, 1);
    assert_eq!(plan.trashed, 1);
    assert_eq!(plan.identical, 1);
    assert!(Path::new(&format!("{root}/Późniejsza.md")).exists());

    b.confirm_restore(&mut vault, &platform);
    b.drive_all_sync(&mut vault, &platform);
    let msgs = messages_of(&b.take_events());
    assert_eq!(msgs.last().unwrap().1, BackupMessageKind::Success);
    assert_eq!(read_raw(&format!("{root}/Żółw.md")), crlf);
    assert_eq!(
        read_raw(&format!("{root}/Podfolder ąę/Łódź.md")),
        "- w głębi\n".as_bytes()
    );
    assert!(!Path::new(&format!("{root}/Późniejsza.md")).exists());
    assert!(Path::new(&picked).exists());
    assert_eq!(b.backups().len(), 1);
}

#[test]
fn a_picked_file_of_another_notebook_needs_its_own_warning() {
    let tmp = TempDir::new("foreign-picked");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root_a = tmp.path_str("obcy/Notatki");
    let root_b = tmp.path_str("swój/Notatki");
    write_raw(&format!("{root_a}/a.md"), b"- cudzy\n");
    write_raw(&format!("{root_b}/b.md"), "- własny\n".as_bytes());

    let picked = {
        let (mut va, mut ba) =
            open_vault_and_backups(&root_a, &format!("{root_a}-state"), &clock, &platform);
        assert!(create_now_sync(&mut ba, &mut va, &platform));
        copy_of_newest(&ba, &va, &tmp.path_str("obce"), "kopia.zip")
    };

    let (mut vb, mut bb) =
        open_vault_and_backups(&root_b, &format!("{root_b}-state"), &clock, &platform);
    assert!(bb.prepare_restore_from_file(&mut vb, &file_url(&picked), &platform));
    bb.drive_all_sync(&mut vb, &platform);
    let plan = bb
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            BackupEvent::RestorePlanReady(p) => Some(p),
            _ => None,
        })
        .expect("plan");
    assert!(plan.foreign);
    assert_eq!(plan.trashed, 1);
    bb.dismiss_restore();
    assert!(Path::new(&format!("{root_b}/b.md")).exists());
    assert!(!Path::new(&format!("{root_b}/a.md")).exists());
}

#[test]
fn a_picked_file_that_is_no_backup_is_refused() {
    let rows: &[(&str, &[u8], &str)] = &[
        (
            "Eksport żółwia.zip",
            b"PK\x03\x04\x0a\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00",
            "cut short",
        ),
        (
            "notatki.zip",
            b"to nie jest archiwum\n",
            "not a backup Brulion can restore",
        ),
        ("pusty.zip", b"", "not a backup Brulion can restore"),
    ];
    for (idx, (name, bytes, expected)) in rows.iter().enumerate() {
        let tmp = TempDir::new(&format!("nobkp-{idx}"));
        let platform = TestPlatform::new(&tmp);
        let clock = default_clock();
        let root = tmp.path_str("Żółw-nobkp");
        write_raw(&format!("{root}/Żółw.md"), b"- bez zmian\n");
        let (mut vault, mut b) =
            open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);

        let picked = tmp.path_str(&format!("plik/{name}"));
        write_raw(&picked, bytes);
        let _ = b.take_events();
        assert!(b.prepare_restore_from_file(&mut vault, &file_url(&picked), &platform));
        b.drive_all_sync(&mut vault, &platform);
        let msgs = messages_of(&b.take_events());
        assert!(
            msgs.iter().any(|(t, _)| t.contains(expected)),
            "row {name}: got {msgs:?}"
        );
        assert_eq!(read_raw(&format!("{root}/Żółw.md")), b"- bez zmian\n");
        assert!(!b.running());
        assert!(!b.prepare_restore_from_file(
            &mut vault,
            &file_url(&tmp.path_str("nie ma takiego.zip")),
            &platform
        ));
    }
}

#[test]
fn a_zip_without_our_manifest_and_a_truncated_backup_are_told() {
    let tmp = TempDir::new("manifest");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-manifest");
    write_raw(&format!("{root}/Żółw.md"), b"- tekst\n");
    let mut big = vec![b'x'; 200_000];
    big.push(b'\n');
    write_raw(&format!("{root}/Druga.md"), &big);

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let good = copy_of_newest(&b, &vault, &tmp.path_str("kopie"), "dobra.zip");
    let bytes = read_raw(&good);

    // Truncated.
    let cut = tmp.path_str("kopie/ucięta.zip");
    write_raw(&cut, &bytes[..bytes.len() / 2]);
    let _ = b.take_events();
    assert!(b.prepare_restore_from_file(&mut vault, &file_url(&cut), &platform));
    b.drive_all_sync(&mut vault, &platform);
    let msgs = messages_of(&b.take_events());
    assert!(
        msgs.iter().any(|(t, _)| t.contains("cut short")),
        "{msgs:?}"
    );

    // Strip ZIP comment (manifest).
    let sig = b"PK\x05\x06";
    let end = bytes
        .windows(4)
        .rposition(|w| w == sig)
        .expect("EOCD signature");
    let mut foreign = bytes[..end + 20].to_vec();
    foreign.extend_from_slice(&[0u8, 0u8]);
    let plain = tmp.path_str("kopie/zwykły eksport.zip");
    write_raw(&plain, &foreign);
    let _ = b.take_events();
    assert!(b.prepare_restore_from_file(&mut vault, &file_url(&plain), &platform));
    b.drive_all_sync(&mut vault, &platform);
    let msgs = messages_of(&b.take_events());
    assert!(
        msgs.iter().any(|(t, _)| t.contains("not a Brulion backup")),
        "{msgs:?}"
    );
    assert_eq!(read_raw(&format!("{root}/Żółw.md")), b"- tekst\n");
}

#[test]
fn a_file_from_the_browsers_picker_is_restored_from_its_bytes() {
    let tmp = TempDir::new("bytes");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-bytes");
    write_raw(&format!("{root}/Żółw.md"), "- zażółć\n".as_bytes());

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let bytes = read_raw(&format!(
        "{}/{}",
        b.folder(Some(&vault)),
        b.backups()[0].name
    ));
    assert!(vault.write_text("Żółw.md", "- zmienione\n", ChangeSource::User));

    let _ = b.take_events();
    assert!(b.prepare_restore_from_bytes(
        &mut vault,
        "Kopia z przeglądarki.zip",
        &bytes,
        &platform
    ));
    b.drive_all_sync(&mut vault, &platform);
    let plan = b
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            BackupEvent::RestorePlanReady(p) => Some(p),
            _ => None,
        })
        .expect("plan");
    assert_eq!(plan.file_name, "Kopia z przeglądarki.zip");

    b.confirm_restore(&mut vault, &platform);
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(
        read_raw(&format!("{root}/Żółw.md")),
        "- zażółć\n".as_bytes()
    );
    let work_dir = format!("{}/brulion-restore", platform.temp_dir);
    assert!(zips_in(&work_dir).is_empty());
}

#[test]
fn a_document_that_cannot_be_read_is_told_and_nothing_is_left_running() {
    let tmp = TempDir::new("docfail");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-doc");
    write_raw(&format!("{root}/Żółw.md"), b"- tekst\n");

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    let _ = b.take_events();
    assert!(b.prepare_restore_from_file(
        &mut vault,
        "content://com.example.chmura/document/kopia%20zapasowa.zip",
        &platform
    ));
    assert!(b.running());
    b.drive_all_sync(&mut vault, &platform);
    let msgs = messages_of(&b.take_events());
    assert!(
        msgs.iter().any(|(t, _)| t.contains("cannot be read")),
        "{msgs:?}"
    );
    assert!(!b.running());

    // Cancelling while copying drops it cleanly.
    assert!(b.prepare_restore_from_file(
        &mut vault,
        "content://com.example.chmura/document/inna.zip",
        &platform
    ));
    b.cancel();
    assert!(!b.running());
}

#[test]
fn a_picked_file_opens_nothing_while_another_restore_runs() {
    let tmp = TempDir::new("one-at-a-time");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-one");
    write_raw(&format!("{root}/Żółw.md"), b"- tekst\n");

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let picked = copy_of_newest(&b, &vault, &tmp.path_str("kopie"), "a.zip");
    assert!(vault.write_text("Żółw.md", "- inne\n", ChangeSource::User));

    assert!(b.prepare_restore_from_file(&mut vault, &file_url(&picked), &platform));
    assert!(!b.prepare_restore_from_file(&mut vault, &file_url(&picked), &platform));
    b.drive_all_sync(&mut vault, &platform);
    b.dismiss_restore();
}

#[cfg(unix)]
#[test]
fn a_failed_safety_backup_aborts_the_restore() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDir::new("safetyfail");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-ro");
    write_raw(&format!("{root}/a.md"), b"- z kopii\n");
    let folder = tmp.path_str("tylko-do-odczytu");
    std::fs::create_dir_all(&folder).unwrap();

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    b.choose_folder(&vault, &file_url(&folder), &platform);
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(b.folder(Some(&vault)), folder);
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let source = b.backups()[0].name.clone();
    assert!(vault.write_text("a.md", "- po kopii\n", ChangeSource::User));
    assert!(plan_restore_sync(&mut b, &mut vault, &source, false, &platform).is_some());

    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o500)).unwrap();
    // Skip gracefully if running as root (can write into 0o500 dirs).
    let probe = format!("{folder}/.probe-rw");
    if std::fs::write(&probe, b"").is_ok() {
        let _ = std::fs::remove_file(&probe);
        let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700));
        return;
    }

    let _ = b.take_events();
    b.confirm_restore(&mut vault, &platform);
    b.drive_all_sync(&mut vault, &platform);
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();

    let msgs = messages_of(&b.take_events());
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].1, BackupMessageKind::Error);
    assert_eq!(read_raw(&format!("{root}/a.md")), b"- po kopii\n");
}

#[test]
fn a_hostile_file_in_the_folder_is_refused() {
    let tmp = TempDir::new("hostile");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-hostile");
    write_raw(&format!("{root}/a.md"), b"- moja\n");

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let name = "Brulion-Żółw-hostile-2020-01-01-120000.zip";
    write_raw(
        &format!("{}/{name}", b.folder(Some(&vault))),
        b"to nie jest archiwum",
    );
    b.refresh(&vault);
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(b.backups().len(), 2);

    // No manifest => foreign => requires allow_foreign.
    assert!(!b.prepare_restore(&mut vault, name, false, &platform));
    let _ = b.take_events();
    assert!(b.prepare_restore(&mut vault, name, true, &platform));
    b.drive_all_sync(&mut vault, &platform);
    let events = b.take_events();
    let msgs = messages_of(&events);
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].1, BackupMessageKind::Error);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, BackupEvent::RestorePlanReady(_)))
    );

    b.confirm_restore(&mut vault, &platform);
    assert!(!b.running());
    assert_eq!(read_raw(&format!("{root}/a.md")), b"- moja\n");
    assert!(!b.prepare_restore(&mut vault, "../inny.zip", true, &platform));
}

#[test]
fn browser_rules() {
    let tmp = TempDir::new("browser");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-browser");
    let state = format!("{root}-state");
    write_raw(&format!("{root}/a.md"), b"- a\n");
    std::fs::create_dir_all(&state).unwrap();

    let mut vault = Vault::new(&root, &state, Arc::new(StdFs::new()), Arc::new(SystemClock));
    vault.open().unwrap();
    let clock_ref = clock.clone();
    let mut b = WorkspaceBackups::new(Box::new(move || clock_ref.get()));
    b.set_browser(true);
    b.set_defer_until_stored(true);
    b.attach(
        &vault,
        BackupAttachment {
            notebook_name: "Żółw-browser".to_owned(),
            default_folder: format!("{state}/backups"),
            work_folder: tmp.path_str("work"),
            max_bytes: 0,
        },
    );
    b.start(&vault, &platform);
    b.drive_all_sync(&mut vault, &platform);

    assert!(!b.enabled(Some(&vault)));
    assert_eq!(b.keep(Some(&vault)), 2);
    assert_eq!(b.keep_choices().len(), 3);
    let folder = b.folder(Some(&vault));
    b.choose_folder(&vault, &file_url(&tmp.path_str("")), &platform);
    assert_eq!(b.folder(Some(&vault)), folder);

    // 3 copies with limit 2: oldest stays until storage_flushed().
    b.set_keep(&mut vault, 2);
    for i in 0..3 {
        assert!(vault.write_text("a.md", &format!("- {i}\n"), ChangeSource::User));
        assert!(b.create_now(&mut vault, &platform));
        b.drive_all_sync(&mut vault, &platform);
        if i < 2 {
            b.storage_flushed(&mut vault);
            b.drive_all_sync(&mut vault, &platform);
        }
        advance_secs(&clock, 60);
    }
    assert_eq!(zips_in(&folder).len(), 3);
    b.storage_flushed(&mut vault);
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(zips_in(&folder).len(), 2);
    let kept = zips_in(&folder);

    // Quota refuses next copy: removed, older kept, status Failed.
    assert!(vault.write_text("a.md", "- za duża\n", ChangeSource::User));
    assert!(b.create_now(&mut vault, &platform));
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(zips_in(&folder).len(), 3);
    b.storage_refused(&mut vault, "QuotaExceededError", &platform);
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(zips_in(&folder), kept);
    assert_eq!(b.status(Some(&vault)), BackupStatus::Failed);
    assert_eq!(b.backups().len(), 2);

    // Schedule unaffected by refused copy: enabling tomorrow triggers a check immediately.
    assert!(vault.write_text("a.md", "- mniejsza\n", ChangeSource::User));
    advance_days(&clock, 1);
    let _ = b.take_events();
    b.set_enabled(&mut vault, true, &platform);
    b.drive_all_sync(&mut vault, &platform);
    let source = b
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            BackupEvent::BackupWritten(n) => Some(n),
            _ => None,
        })
        .expect("backup written");
    b.storage_flushed(&mut vault);
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(zips_in(&folder).len(), 2);
    assert_eq!(b.status(Some(&vault)), BackupStatus::Ok);

    // Restore waits for safety backup to be stored; refused -> nothing restored.
    assert_eq!(b.backups()[0].name, source);
    assert!(vault.write_text("a.md", "- przed przywróceniem\n", ChangeSource::User));
    assert!(plan_restore_sync(&mut b, &mut vault, &source, false, &platform).is_some());
    b.confirm_restore(&mut vault, &platform);
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(zips_in(&folder).len(), 3);
    assert!(b.running());
    b.storage_refused(&mut vault, "QuotaExceededError", &platform);
    b.drive_all_sync(&mut vault, &platform);
    assert!(!b.running());
    assert_eq!(
        vault.read_text("a.md").as_deref(),
        Some("- przed przywróceniem\n")
    );
    assert_eq!(zips_in(&folder).len(), 2);

    // Stored -> restore proceeds to completion.
    assert!(plan_restore_sync(&mut b, &mut vault, &source, false, &platform).is_some());
    b.confirm_restore(&mut vault, &platform);
    b.drive_all_sync(&mut vault, &platform);
    assert_eq!(zips_in(&folder).len(), 3);
    b.storage_flushed(&mut vault);
    b.drive_all_sync(&mut vault, &platform);
    assert!(!b.running());
    assert_eq!(vault.read_text("a.md").as_deref(), Some("- mniejsza\n"));
}

#[test]
fn closing_while_it_runs_is_safe() {
    let tmp = TempDir::new("close");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-close");
    for i in 0..5 {
        write_raw(&format!("{root}/Notatka {i}.md"), &vec![b'x'; 5_000]);
    }
    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    let folder = b.folder(Some(&vault));
    assert!(b.create_now(&mut vault, &platform));
    assert!(b.running());
    let mut jobs = b.take_jobs();
    b.detach();
    assert!(!b.running());
    assert!(!b.available());
    // Running the cancelled job leaves no half-written ZIP behind.
    for job in jobs.drain(..) {
        let res = job.run_with_platform(&platform);
        b.finish_job(&mut vault, &platform, res);
    }
    for name in zips_in(&folder) {
        assert!(std::fs::metadata(format!("{folder}/{name}")).unwrap().len() > 0);
    }
}

#[test]
fn a_run_the_storage_went_under_is_no_backup() {
    let tmp = TempDir::new("storage-gone");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-gone");
    for name in ["a.md", "b.md", "c.md"] {
        write_raw(&format!("{root}/{name}"), format!("- {name}\n").as_bytes());
    }
    let drive = tmp.path_str("kopie-gone");
    std::fs::create_dir_all(&drive).unwrap();

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    b.choose_folder(&vault, &file_url(&drive), &platform);
    b.drive_all_sync(&mut vault, &platform);
    b.set_keep(&mut vault, 1);
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let good = zips_in(&drive);
    assert_eq!(good.len(), 1);

    assert!(vault.write_text("a.md", "- zmiana\n", ChangeSource::User));
    advance_days(&clock, 1);
    let away = format!("{root}-odpięty");
    let pulled = Arc::new(AtomicBool::new(false));
    let pulled_ref = pulled.clone();
    let root_clone = root.clone();
    let away_clone = away.clone();
    b.set_read_hook(Some(Arc::new(move |path, _| {
        if path == "b.md" && !pulled_ref.swap(true, Ordering::SeqCst) {
            let _ = std::fs::rename(&root_clone, &away_clone);
        }
    })));

    let _ = b.take_events();
    assert!(b.create_now(&mut vault, &platform));
    b.drive_all_sync(&mut vault, &platform);
    b.set_read_hook(None);
    assert!(pulled.load(Ordering::SeqCst));
    let events = b.take_events();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, BackupEvent::BackupWritten(_)))
    );
    assert_eq!(zips_in(&drive), good);
    assert_eq!(b.status(Some(&vault)), BackupStatus::Failed);
    assert_eq!(messages_of(&events).len(), 1);

    std::fs::rename(&away, &root).unwrap();
    let _ = vault.rescan();
    assert!(!run_check(&mut b, &mut vault, &platform).0.is_empty());
}

#[cfg(unix)]
#[test]
fn an_incomplete_copy_neither_prunes_nor_counts_as_current() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDir::new("incomplete");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-inc");
    write_raw(&format!("{root}/a.md"), b"- a\n");
    write_raw(&format!("{root}/tajne.md"), b"- tajne\n");

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    b.set_keep(&mut vault, 1);
    let (good, _) = run_check(&mut b, &mut vault, &platform);
    assert!(!good.is_empty());
    assert_eq!(b.backups().len(), 1);
    assert!(b.backups()[0].complete);

    let secret_path = format!("{root}/tajne.md");
    std::fs::set_permissions(&secret_path, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(&secret_path).is_ok() {
        let _ = std::fs::set_permissions(&secret_path, std::fs::Permissions::from_mode(0o600));
        return;
    }

    assert!(vault.write_text("a.md", "- bb\n", ChangeSource::User));
    advance_days(&clock, 1);
    let (partial, events) = run_check(&mut b, &mut vault, &platform);
    assert!(!partial.is_empty());
    assert_eq!(b.backups().len(), 2);
    assert!(zips_in(&b.folder(Some(&vault))).contains(&good));
    assert_eq!(b.status(Some(&vault)), BackupStatus::Warning);
    let msgs = messages_of(&events);
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].1, BackupMessageKind::Warning);

    // Next day, nothing changed: still retries because partial had no fingerprint; old partial pruned.
    advance_days(&clock, 1);
    let (again, _) = run_check(&mut b, &mut vault, &platform);
    assert!(!again.is_empty());
    assert!(!zips_in(&b.folder(Some(&vault))).contains(&partial));
    assert!(zips_in(&b.folder(Some(&vault))).contains(&good));

    // Readable again: complete copy replaces old complete copy.
    std::fs::set_permissions(&secret_path, std::fs::Permissions::from_mode(0o600)).unwrap();
    advance_days(&clock, 1);
    let (complete, _) = run_check(&mut b, &mut vault, &platform);
    assert!(!complete.is_empty());
    assert_eq!(b.status(Some(&vault)), BackupStatus::Ok);
    assert!(!zips_in(&b.folder(Some(&vault))).contains(&good));
}

#[test]
fn only_the_settings_left_is_an_empty_notebook() {
    let tmp = TempDir::new("settings-only");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-cfg");
    write_raw(&format!("{root}/.brulion/config.json"), b"{}");

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    assert_eq!(run_check(&mut b, &mut vault, &platform).0, "");
    assert!(!b.create_now(&mut vault, &platform));
    assert!(zips_in(&b.folder(Some(&vault))).is_empty());
}

#[cfg(unix)]
#[test]
fn a_safety_backup_missing_a_file_the_plan_touches_aborts() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDir::new("safety-missing");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-sm");
    write_raw(&format!("{root}/a.md"), b"- z kopii\n");
    write_raw(&format!("{root}/obraz.bin"), b"\0z kopii");

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let source = b.backups()[0].name.clone();

    write_raw(&format!("{root}/obraz.bin"), b"\0inne bajty");
    let _ = vault.rescan();
    assert!(vault.write_text("a.md", "- po kopii\n", ChangeSource::User));
    advance_secs(&clock, 120);
    let plan = plan_restore_sync(&mut b, &mut vault, &source, false, &platform).expect("plan");
    assert_eq!(plan.changed, 2);

    let bin_path = format!("{root}/obraz.bin");
    std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o200)).unwrap();
    if std::fs::File::open(&bin_path).is_ok() {
        let _ = std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o600));
        return;
    }

    let _ = b.take_events();
    b.confirm_restore(&mut vault, &platform);
    b.drive_all_sync(&mut vault, &platform);
    std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o600)).unwrap();

    let msgs = messages_of(&b.take_events());
    assert_eq!(msgs.last().unwrap().1, BackupMessageKind::Error);
    assert!(msgs.last().unwrap().0.contains("obraz.bin"));
    assert_eq!(read_raw(&bin_path), b"\0inne bajty");
    assert_eq!(read_raw(&format!("{root}/a.md")), b"- po kopii\n");
}

#[test]
fn another_notebooks_copies_are_foreign() {
    let tmp = TempDir::new("foreign");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let shared = tmp.path_str("wspólny");
    std::fs::create_dir_all(&shared).unwrap();
    let root_a = tmp.path_str("pierwszy/Notatki");
    let root_b = tmp.path_str("drugi/Notatki");
    write_raw(&format!("{root_a}/a.md"), b"- pierwszy\n");
    write_raw(&format!("{root_b}/b.md"), b"- drugi\n");

    let copy_of_a = {
        let (mut va, mut ba) =
            open_vault_and_backups(&root_a, &format!("{root_a}-state"), &clock, &platform);
        ba.choose_folder(&va, &file_url(&shared), &platform);
        ba.drive_all_sync(&mut va, &platform);
        assert!(create_now_sync(&mut ba, &mut va, &platform));
        ba.backups()[0].name.clone()
    };

    let (mut vb, mut bb) =
        open_vault_and_backups(&root_b, &format!("{root_b}-state"), &clock, &platform);
    bb.choose_folder(&vb, &file_url(&shared), &platform);
    bb.drive_all_sync(&mut vb, &platform);
    assert_eq!(bb.backups().len(), 1);
    assert!(bb.backups()[0].foreign);

    assert!(!bb.prepare_restore(&mut vb, &copy_of_a, false, &platform));
    assert!(!bb.remove(&vb, &copy_of_a, false));
    assert!(Path::new(&format!("{shared}/{copy_of_a}")).exists());

    bb.set_keep(&mut vb, 1);
    advance_secs(&clock, 60);
    assert!(create_now_sync(&mut bb, &mut vb, &platform));
    assert!(vb.write_text("b.md", "- zmiana\n", ChangeSource::User));
    advance_secs(&clock, 60);
    assert!(create_now_sync(&mut bb, &mut vb, &platform));
    assert_eq!(zips_in(&shared).len(), 2);
    assert!(zips_in(&shared).contains(&copy_of_a));
    assert_eq!(bb.backups().len(), 2);

    let plan = plan_restore_sync(&mut bb, &mut vb, &copy_of_a, true, &platform).expect("plan");
    assert!(plan.foreign);
    bb.dismiss_restore();
    assert!(bb.remove(&vb, &copy_of_a, true));
    assert!(!Path::new(&format!("{shared}/{copy_of_a}")).exists());
}

#[test]
fn copies_from_before_a_lost_device_state_are_still_own() {
    let tmp = TempDir::new("lost-state");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-lost");
    let state = format!("{root}-state");
    write_raw(&format!("{root}/a.md"), b"- a\n");
    let shared = tmp.path_str("pendrive");
    std::fs::create_dir_all(&shared).unwrap();

    let old = {
        let (mut v, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
        b.choose_folder(&v, &file_url(&shared), &platform);
        b.drive_all_sync(&mut v, &platform);
        assert!(create_now_sync(&mut b, &mut v, &platform));
        zips_in(&shared)[0].clone()
    };
    std::fs::remove_dir_all(&state).unwrap();

    let (mut v, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
    b.choose_folder(&v, &file_url(&shared), &platform);
    b.drive_all_sync(&mut v, &platform);
    assert_eq!(b.backups().len(), 1);
    assert!(!b.backups()[0].foreign);

    b.set_keep(&mut v, 1);
    advance_days(&clock, 1);
    assert!(v.write_text("a.md", "- b\n", ChangeSource::User));
    assert!(create_now_sync(&mut b, &mut v, &platform));
    assert!(!zips_in(&shared).contains(&old));
}

#[test]
fn an_unloaded_browser_mount_refuses_everything() {
    let tmp = TempDir::new("unloaded");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-unloaded");
    write_raw(&format!("{root}/a.md"), b"- a\n");

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let source = b.backups()[0].name.clone();
    let before = zips_in(&b.folder(Some(&vault))).len();

    b.set_storage_unavailable("UnknownError");
    assert_eq!(b.status(Some(&vault)), BackupStatus::Failed);
    assert!(!b.status_text(Some(&vault), &platform).is_empty());

    let _ = b.take_events();
    assert!(!b.create_now(&mut vault, &platform));
    assert_eq!(messages_of(&b.take_events()).len(), 1);
    assert!(!b.prepare_restore(&mut vault, &source, false, &platform));
    advance_days(&clock, 1);
    assert_eq!(run_check(&mut b, &mut vault, &platform).0, "");
    assert_eq!(zips_in(&b.folder(Some(&vault))).len(), before);
}

#[test]
fn an_interrupted_restore_is_told_again() {
    let tmp = TempDir::new("interrupted");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-int");
    let state = format!("{root}-state");
    for i in 0..5 {
        write_raw(&format!("{root}/Notatka {i}.md"), b"- z kopii\n");
    }

    let (mut vault, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let source = b.backups()[0].name.clone();
    for i in 0..5 {
        assert!(vault.write_text(
            &format!("Notatka {i}.md"),
            "- po kopii\n",
            ChangeSource::User
        ));
    }
    advance_secs(&clock, 120);
    assert!(plan_restore_sync(&mut b, &mut vault, &source, false, &platform).is_some());

    b.confirm_restore(&mut vault, &platform);
    // Drive jobs only until RestoreApplier starts (without stepping RestoreApplier to completion).
    while b.phase() != BackupPhase::Restore {
        let jobs = b.take_jobs();
        assert!(!jobs.is_empty());
        for job in jobs {
            let res = job.run_with_platform(&platform);
            b.finish_job(&mut vault, &platform, res);
        }
    }
    let _ = b.take_events();
    b.detach();
    let msgs = messages_of(&b.take_events());
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].1, BackupMessageKind::Warning);
    drop(b);
    drop(vault);

    // Reopen: interrupted marker is detected and announced on start().
    let mut vault2 = Vault::new(&root, &state, Arc::new(StdFs::new()), Arc::new(SystemClock));
    vault2.open().unwrap();
    let clock_ref = clock.clone();
    let mut b2 = WorkspaceBackups::new(Box::new(move || clock_ref.get()));
    b2.attach(
        &vault2,
        BackupAttachment {
            notebook_name: "Żółw-int".to_owned(),
            default_folder: format!("{state}/backups"),
            work_folder: String::new(),
            max_bytes: 0,
        },
    );
    let _ = b2.take_events();
    b2.start(&vault2, &platform);
    let start_msgs = messages_of(&b2.take_events());
    b2.drive_all_sync(&mut vault2, &platform);

    assert!(b2.interrupted(Some(&vault2)));
    assert_eq!(b2.status(Some(&vault2)), BackupStatus::Failed);
    assert_eq!(start_msgs.len(), 1);
    assert_eq!(start_msgs[0].0, b2.status_text(Some(&vault2), &platform));

    // No automatic backup while interrupted.
    advance_days(&clock, 1);
    assert_eq!(run_check(&mut b2, &mut vault2, &platform).0, "");

    b2.dismiss_interrupted(&mut vault2);
    assert!(!b2.interrupted(Some(&vault2)));
    assert_eq!(b2.status(Some(&vault2)), BackupStatus::Ok);
}

#[test]
fn a_finished_restore_leaves_no_marker() {
    let tmp = TempDir::new("nomarker");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-ok");
    write_raw(&format!("{root}/a.md"), b"- z kopii\n");

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let source = b.backups()[0].name.clone();
    assert!(vault.write_text("a.md", "- po kopii\n", ChangeSource::User));
    advance_secs(&clock, 120);
    assert!(plan_restore_sync(&mut b, &mut vault, &source, false, &platform).is_some());

    b.confirm_restore(&mut vault, &platform);
    b.drive_all_sync(&mut vault, &platform);
    assert!(!b.running());
    assert!(!b.interrupted(Some(&vault)));
}

#[test]
fn the_default_folder_inside_the_notebook_is_refused() {
    let tmp = TempDir::new("inside-default");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-inside");
    let state = format!("{root}/stan");
    write_raw(&format!("{root}/a.md"), b"- a\n");

    let (mut vault, mut b) = open_vault_and_backups(&root, &state, &clock, &platform);
    assert!(b.folder(Some(&vault)).starts_with(&format!("{root}/")));
    let _ = b.take_events();
    assert!(!b.create_now(&mut vault, &platform));
    assert_eq!(messages_of(&b.take_events()).len(), 1);
    assert_eq!(b.status(Some(&vault)), BackupStatus::Failed);
    assert!(zips_in(&b.folder(Some(&vault))).is_empty());
}

#[test]
fn no_device_state_no_backups() {
    let tmp = TempDir::new("nostate");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-nostate");
    write_raw(&format!("{root}/a.md"), b"- a\n");

    let (mut vault, mut b) = open_vault_and_backups(&root, "", &clock, &platform);
    assert!(!b.available());
    assert!(!b.create_now(&mut vault, &platform));
}

#[test]
fn paused_disables_backups_and_sync_hold_coordinates_restore() {
    let tmp = TempDir::new("paused-sync");
    let platform = TestPlatform::new(&tmp);
    let clock = default_clock();
    let root = tmp.path_str("Żółw-sync");
    write_raw(&format!("{root}/Start.md"), b"- start\n");

    let (mut vault, mut b) =
        open_vault_and_backups(&root, &format!("{root}-state"), &clock, &platform);
    assert!(b.available());
    b.set_paused(true);
    assert!(!b.available());
    assert!(!b.create_now(&mut vault, &platform));
    b.set_paused(false);
    assert!(b.available());

    assert!(create_now_sync(&mut b, &mut vault, &platform));
    let source = b.backups()[0].name.clone();
    assert!(vault.write_text("Start.md", "- edited\n", ChangeSource::User));
    advance_secs(&clock, 60);
    assert!(plan_restore_sync(&mut b, &mut vault, &source, false, &platform).is_some());

    // With sync control enabled, confirm_restore waits in WaitForSync until on_sync_held().
    b.set_has_sync_control(true);
    let _ = b.take_events();
    b.confirm_restore(&mut vault, &platform);
    assert_eq!(b.phase(), BackupPhase::WaitForSync);
    let hold_gen = b
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            BackupEvent::HoldSync { generation } => Some(generation),
            _ => None,
        })
        .expect("HoldSync event");

    b.on_sync_held(&mut vault, hold_gen);
    b.drive_all_sync(&mut vault, &platform);
    let events = b.take_events();
    assert!(events.contains(&BackupEvent::ReleaseSync));
    assert_eq!(vault.read_text("Start.md").as_deref(), Some("- start\n"));
}
