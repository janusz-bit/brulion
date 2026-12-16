//! Lifecycle, locking and sweep edge cases over a recording `SecretFs` in memory: every call
//! that changes the disk is logged in order, and failures are injected one at a time (a lock
//! that cannot be taken, a folder that cannot be made, a file only partly written or not
//! created). Each test also checks the event log's redaction: a value is masked while it lives
//! and is no longer registered once discarded, expired, refused or dropped.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use brulion_log::SecretRegistry;
use brulion_secretdrop::*;

#[derive(Debug, Default)]
struct Inner {
    dirs: BTreeSet<String>,
    files: BTreeMap<String, Vec<u8>>,
    /// Links (to folders): `is_dir` is false for them here, but a folder listing shows them, as
    /// `QDir` does without `QDir::NoSymLinks`.
    links: BTreeSet<String>,
    /// Locks this process holds.
    held: BTreeSet<String>,
    /// Locks another live process holds.
    others: BTreeSet<String>,
    /// The calls that change something, in order.
    calls: Vec<String>,
    // Injected failures.
    refuse_make_path: bool,
    refuse_make_dir: bool,
    refuse_private_run: bool,
    refuse_lock: bool,
    refuse_remove_recursively: bool,
    /// `Some(Ok(false))`: the file is created with half its bytes; `Some(Err(_))`: nothing is
    /// created.
    write_result: Option<Result<bool, String>>,
}

#[derive(Debug, Clone, Default)]
struct Fs(Rc<RefCell<Inner>>);

fn parent(path: &str) -> &str {
    &path[..path.rfind('/').unwrap_or(0)]
}

fn name(path: &str) -> &str {
    &path[path.rfind('/').map_or(0, |i| i + 1)..]
}

impl Fs {
    fn with<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        f(&mut self.0.borrow_mut())
    }
    fn log(&self, call: String) {
        self.with(|s| s.calls.push(call));
    }
    fn take_calls(&self) -> Vec<String> {
        self.with(|s| std::mem::take(&mut s.calls))
    }
    fn mkdir_all(&self, path: &str) {
        let mut p = String::new();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            p += "/";
            p += part;
            let dir = p.clone();
            self.with(|s| s.dirs.insert(dir));
        }
    }
    fn put(&self, path: &str, bytes: &[u8]) {
        self.mkdir_all(parent(path));
        self.with(|s| s.files.insert(path.into(), bytes.to_vec()));
    }
    fn link(&self, path: &str) {
        self.mkdir_all(parent(path));
        self.with(|s| s.links.insert(path.into()));
    }
    /// A lock file nobody holds (its process is gone).
    fn stale_lock(&self, path: &str) {
        self.put(path, b"4242");
    }
    fn other_lock(&self, path: &str) {
        self.put(path, b"77");
        self.with(|s| s.others.insert(path.into()));
    }
    /// The folder disappears behind the program's back (a cleaner of `/tmp`, the user).
    fn vanish(&self, folder: &str) {
        let prefix = format!("{folder}/");
        self.with(|s| {
            s.dirs.retain(|p| p != folder && !p.starts_with(&prefix));
            s.files.retain(|p, _| !p.starts_with(&prefix));
        });
    }
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.with(|s| s.files.get(path).cloned())
    }
    fn held(&self, path: &str) -> bool {
        self.with(|s| s.held.contains(path))
    }
    fn held_count(&self) -> usize {
        self.with(|s| s.held.len())
    }
}

impl SecretFs for Fs {
    fn exists(&self, path: &str) -> bool {
        let path = path.trim_end_matches('/');
        self.with(|s| s.dirs.contains(path) || s.files.contains_key(path) || s.links.contains(path))
    }
    /// As `lstat`: a path that ends in `/` goes through a link at its end.
    fn is_dir(&self, path: &str) -> bool {
        let trimmed = path.trim_end_matches('/');
        self.with(|s| {
            if trimmed.len() < path.len() {
                s.dirs.contains(trimmed) || s.links.contains(trimmed)
            } else {
                s.dirs.contains(path) && !s.links.contains(path)
            }
        })
    }
    fn is_symlink(&self, path: &str) -> bool {
        !path.ends_with('/') && self.with(|s| s.links.contains(path))
    }
    fn make_path(&mut self, path: &str) -> bool {
        self.log(format!("make_path {path}"));
        if self.with(|s| s.refuse_make_path || s.links.contains(path)) {
            return false;
        }
        self.mkdir_all(path);
        true
    }
    fn make_dir(&mut self, path: &str) -> bool {
        self.log(format!("make_dir {path}"));
        self.with(|s| {
            if s.refuse_make_dir
                || s.dirs.contains(path)
                || s.files.contains_key(path)
                || !s.dirs.contains(parent(path))
            {
                return false;
            }
            s.dirs.insert(path.into());
            true
        })
    }
    fn make_private(&mut self, path: &str) -> bool {
        self.log(format!("make_private {path}"));
        self.with(|s| {
            !(s.refuse_private_run && name(path).starts_with("run-")) && s.dirs.contains(path)
        })
    }
    fn write_new_private_file(&mut self, path: &str, bytes: &[u8]) -> Result<bool, String> {
        self.log(format!("write {path}"));
        self.with(|s| {
            if s.files.contains_key(path) || !s.dirs.contains(parent(path)) {
                return Err("File exists".to_owned());
            }
            match s.write_result.clone() {
                Some(Err(e)) => Err(e),
                Some(Ok(false)) => {
                    s.files
                        .insert(path.into(), bytes[..bytes.len() / 2].to_vec());
                    Ok(false)
                }
                _ => {
                    s.files.insert(path.into(), bytes.to_vec());
                    Ok(true)
                }
            }
        })
    }
    fn remove_file(&mut self, path: &str) -> bool {
        self.log(format!("remove_file {path}"));
        self.with(|s| s.files.remove(path).is_some())
    }
    fn remove_recursively(&mut self, path: &str) -> bool {
        self.log(format!("remove_recursively {path}"));
        if self.with(|s| s.refuse_remove_recursively) {
            return false;
        }
        self.vanish(path);
        true
    }
    fn try_lock(&mut self, path: &str) -> bool {
        self.log(format!("try_lock {path}"));
        self.with(|s| {
            if s.refuse_lock || s.held.contains(path) || s.others.contains(path) {
                return false;
            }
            s.held.insert(path.into());
            s.files.insert(path.into(), b"1".to_vec());
            true
        })
    }
    fn unlock(&mut self, path: &str) {
        self.log(format!("unlock {path}"));
        self.with(|s| {
            s.held.remove(path);
            s.files.remove(path);
        });
    }
    fn run_folders(&self, base: &str) -> Vec<String> {
        self.with(|s| {
            s.dirs
                .iter()
                .chain(s.links.iter())
                .filter(|p| parent(p) == base && name(p).starts_with("run-"))
                .map(|p| name(p).to_owned())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        })
    }
    fn run_locks(&self, base: &str) -> Vec<String> {
        self.with(|s| {
            s.files
                .keys()
                .filter(|p| {
                    parent(p) == base && name(p).starts_with("run-") && p.ends_with(".lock")
                })
                .map(|p| name(p).to_owned())
                .collect()
        })
    }
}

fn registry() -> &'static SecretRegistry {
    Box::leak(Box::new(SecretRegistry::new()))
}

/// The value is masked in a log line.
fn masked(r: &SecretRegistry, value: &str) -> bool {
    !r.redact(&format!("agent ran: echo {value} done"))
        .contains(value)
}

const BASE: &str = "/run/user/1000/brulion-sekrety";
const ALA: &str = "AI/Ala ma kota ąćęłńóśźż.md";
const OLA: &str = "AI/Żółć Oli.md";

fn setup(base: &str) -> (Fs, &'static SecretRegistry, SecretDrop<Fs>) {
    let fs = Fs::default();
    let r = registry();
    let drop = SecretDrop::with_registry(fs.clone(), base, r);
    (fs, r, drop)
}

// ---- prepare() ----------------------------------------------------------------------------

#[test]
fn first_write_makes_base_lock_and_folder_in_that_order() {
    let (fs, r, mut drop) = setup("/run/user/1000//brulion-sekrety/");
    assert_eq!(drop.base(), BASE);
    let value = "Hasło żółw ąćęłńóśźż";
    assert!(!masked(r, value));
    let path = drop.write(ALA, value, 1000, 0).unwrap();
    let folder = drop.folder().to_owned();
    assert_eq!(
        fs.take_calls(),
        [
            format!("make_path {BASE}"),
            format!("make_private {BASE}"),
            format!("try_lock {folder}.lock"),
            format!("make_dir {folder}"),
            format!("make_private {folder}"),
            format!("write {path}"),
        ]
    );
    assert_eq!(fs.file(&path).unwrap(), value.as_bytes());
    assert!(masked(r, value));
    // A second write reuses the run's folder: no folder, no lock.
    let second = drop.write(ALA, "Drugie hasło ćma", 1000, 0).unwrap();
    assert_eq!(fs.take_calls(), [format!("write {second}")]);
    assert_eq!(r.count(), 2);
}

#[test]
fn prepare_recreates_a_vanished_folder_and_unlocks_the_old_lock() {
    let (fs, r, mut drop) = setup(BASE);
    let first = drop.write(ALA, "Pierwsze ąćęłńóśźż", 60_000, 0).unwrap();
    let old = drop.folder().to_owned();
    assert!(fs.held(&format!("{old}.lock")));
    fs.vanish(&old);
    fs.take_calls();

    let second = drop.write(OLA, "Drugie ąćęłńóśźż", 60_000, 10).unwrap();
    let new = drop.folder().to_owned();
    assert_ne!(new, old);
    assert!(second.starts_with(&format!("{new}/secret-")));
    assert_eq!(
        fs.take_calls(),
        [
            format!("make_path {BASE}"),
            format!("make_private {BASE}"),
            format!("try_lock {new}.lock"),
            format!("make_dir {new}"),
            format!("make_private {new}"),
            format!("unlock {old}.lock"),
            format!("write {second}"),
        ]
    );
    // Only the new run folder's lock is held now: the old one is not leaked.
    assert!(!fs.held(&format!("{old}.lock")));
    assert!(!fs.exists(&format!("{old}.lock")));
    assert!(fs.held(&format!("{new}.lock")));
    assert_eq!(fs.held_count(), 1);
    // The first value still lives (its file went with the old folder): still masked.
    assert!(masked(r, "Pierwsze ąćęłńóśźż"));
    assert!(masked(r, "Drugie ąćęłńóśźż"));
    assert_eq!(drop.files(ALA), std::slice::from_ref(&first));

    std::mem::drop(drop);
    assert_eq!(
        fs.take_calls(),
        [
            format!("remove_file {second}"),
            format!("remove_file {first}"),
            format!("remove_recursively {new}"),
            format!("unlock {new}.lock"),
        ]
    );
    assert_eq!(fs.held_count(), 0);
    assert!(!fs.exists(&new));
    assert_eq!(r.count(), 0);
}

#[test]
fn recreation_refused_by_the_lock_keeps_the_old_folder_and_lock() {
    let (fs, r, mut drop) = setup(BASE);
    drop.write(ALA, "Stare hasło źdźbło", 60_000, 0).unwrap();
    let old = drop.folder().to_owned();
    fs.vanish(&old);
    fs.with(|s| s.refuse_lock = true);
    fs.take_calls();

    let error = drop.write(ALA, "Nowe hasło źdźbło", 60_000, 0).unwrap_err();
    assert!(
        error.starts_with(&format!("cannot lock {BASE}/run-")),
        "{error}"
    );
    assert_eq!(drop.folder(), old);
    let calls = fs.take_calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert!(calls[2].starts_with("try_lock "));
    assert!(fs.held(&format!("{old}.lock")));
    assert!(!masked(r, "Nowe hasło źdźbło"));
    assert!(masked(r, "Stare hasło źdźbło"));

    std::mem::drop(drop);
    let calls = fs.take_calls();
    assert_eq!(calls.last().unwrap(), &format!("unlock {old}.lock"));
    assert_eq!(fs.held_count(), 0);
    assert_eq!(r.count(), 0);
}

#[test]
fn recreation_refused_by_the_folder_unlocks_only_the_new_lock() {
    let (fs, r, mut drop) = setup(BASE);
    drop.write(ALA, "Stare hasło gęś", 60_000, 0).unwrap();
    let old = drop.folder().to_owned();
    fs.vanish(&old);
    fs.with(|s| s.refuse_make_dir = true);
    fs.take_calls();

    let error = drop.write(ALA, "Nowe hasło gęś", 60_000, 0).unwrap_err();
    let calls = fs.take_calls();
    let new = calls[3].strip_prefix("make_dir ").unwrap().to_owned();
    assert_eq!(error, format!("cannot make {new} private"));
    assert_eq!(
        calls,
        [
            format!("make_path {BASE}"),
            format!("make_private {BASE}"),
            format!("try_lock {new}.lock"),
            format!("make_dir {new}"),
            format!("unlock {new}.lock"),
        ]
    );
    assert_eq!(drop.folder(), old);
    assert!(fs.held(&format!("{old}.lock")));
    assert_eq!(fs.held_count(), 1);
    assert!(!masked(r, "Nowe hasło gęś"));
    std::mem::drop(drop);
    assert_eq!(fs.held_count(), 0);
    assert_eq!(r.count(), 0);
}

#[test]
fn a_first_prepare_that_fails_leaves_nothing_for_the_drop() {
    // The base cannot be made.
    let (fs, r, mut drop) = setup(BASE);
    fs.with(|s| s.refuse_make_path = true);
    assert_eq!(
        drop.write(ALA, "Hasło żółw ąćęłńóśźż", 1000, 0),
        Err(format!("cannot make {BASE} private"))
    );
    assert_eq!(fs.take_calls(), [format!("make_path {BASE}")]);
    assert!(drop.folder().is_empty());
    std::mem::drop(drop);
    assert!(fs.take_calls().is_empty());
    assert_eq!(r.count(), 0);

    // The run's folder cannot be made private: its lock is given back at once.
    let (fs, r, mut drop) = setup(BASE);
    fs.with(|s| s.refuse_private_run = true);
    let error = drop
        .write(ALA, "Hasło żółw ąćęłńóśźż", 1000, 0)
        .unwrap_err();
    let calls = fs.take_calls();
    assert_eq!(calls.len(), 6, "{calls:?}");
    let folder = calls[3].strip_prefix("make_dir ").unwrap().to_owned();
    assert_eq!(error, format!("cannot make {folder} private"));
    assert_eq!(calls[4], format!("make_private {folder}"));
    assert_eq!(calls[5], format!("unlock {folder}.lock"));
    assert_eq!(fs.held_count(), 0);
    assert!(drop.folder().is_empty());
    std::mem::drop(drop);
    // Never locked: the drop has no folder to remove and no lock to give back.
    assert!(fs.take_calls().is_empty());
    assert_eq!(r.count(), 0);
}

// ---- write() failures ---------------------------------------------------------------------

#[test]
fn a_partly_written_file_is_removed_and_the_value_never_registered() {
    let (fs, r, mut drop) = setup(BASE);
    fs.with(|s| s.write_result = Some(Ok(false)));
    let value = "Hasło żółw ąćęłńóśźż";
    let error = drop.write(ALA, value, 60_000, 0).unwrap_err();
    let calls = fs.take_calls();
    let path = calls[5].strip_prefix("write ").unwrap().to_owned();
    assert_eq!(error, format!("cannot write {path}"));
    assert_eq!(
        &calls[5..],
        [format!("write {path}"), format!("remove_file {path}")]
    );
    assert_eq!(fs.file(&path), None, "the partial file stays on disk");
    assert!(!masked(r, value));
    assert_eq!(r.count(), 0);
    assert!(!drop.holds(ALA));
    assert!(drop.owners().is_empty());
    assert_eq!(drop.next_deadline(), None);
    drop.tick(i64::MAX);
    assert!(drop.take_expired().is_empty());

    // The run's folder and lock are kept: the next write goes straight to its file.
    fs.with(|s| s.write_result = None);
    let ok = drop.write(ALA, value, 60_000, 0).unwrap();
    assert_eq!(fs.take_calls(), [format!("write {ok}")]);
    assert!(masked(r, value));
    std::mem::drop(drop);
    assert_eq!(r.count(), 0);
    assert_eq!(fs.held_count(), 0);
}

#[test]
fn a_file_that_cannot_be_created_returns_the_hosts_error() {
    let (fs, r, mut drop) = setup(BASE);
    fs.with(|s| s.write_result = Some(Err("Brak miejsca na dysku — źle".to_owned())));
    let value = "Hasło żółw ąćęłńóśźż";
    assert_eq!(
        drop.write(OLA, value, 60_000, 0),
        Err("Brak miejsca na dysku — źle".to_owned())
    );
    let calls = fs.take_calls();
    assert_eq!(
        calls.len(),
        6,
        "nothing removed after a file never made: {calls:?}"
    );
    assert!(calls[5].starts_with("write "));
    assert!(!masked(r, value));
    assert_eq!(r.count(), 0);
    assert!(drop.owners().is_empty());
    let folder = drop.folder().to_owned();
    assert!(fs.held(&format!("{folder}.lock")));
    std::mem::drop(drop);
    assert_eq!(
        fs.take_calls(),
        [
            format!("remove_recursively {folder}"),
            format!("unlock {folder}.lock"),
        ]
    );
}

// ---- lifetime -----------------------------------------------------------------------------

#[test]
fn lifetimes_are_clamped_to_zero_and_the_longest() {
    let (fs, r, mut drop) = setup(BASE);
    // Negative and zero have ended at once: reported, deleted, unregistered.
    for (lifetime, value) in [
        (-1, "Ujemny czas ąę"),
        (i64::MIN, "Minimalny ćł"),
        (0, "Zero ńó"),
    ] {
        let path = drop.write(ALA, value, lifetime, 5000).unwrap();
        assert_eq!(drop.take_expired(), [(ALA.to_owned(), path.clone())]);
        assert_eq!(fs.file(&path), None);
        assert!(!masked(r, value), "{value}");
        assert_eq!(drop.next_deadline(), None);
    }
    drop.hold(OLA, "Trzymane zero śź", 0, 5000);
    assert_eq!(drop.take_expired(), [(OLA.to_owned(), String::new())]);
    assert!(!masked(r, "Trzymane zero śź"));

    // One ms lives one ms.
    drop.hold(OLA, "Jedna milisekunda", 1, 5000);
    assert_eq!(drop.next_deadline(), Some(5001));
    drop.discard_all();

    // The longest and more than it both end after MAX_LIFETIME_MS.
    for lifetime in [MAX_LIFETIME_MS, MAX_LIFETIME_MS + 1, i64::MAX] {
        drop.hold(OLA, "Najdłuższe żż", lifetime, 5000);
        assert_eq!(
            drop.next_deadline(),
            Some(5000 + MAX_LIFETIME_MS),
            "{lifetime}"
        );
        drop.tick(5000 + MAX_LIFETIME_MS - 1);
        assert!(drop.take_expired().is_empty());
        assert!(masked(r, "Najdłuższe żż"));
        drop.tick(5000 + MAX_LIFETIME_MS);
        assert_eq!(drop.take_expired(), [(OLA.to_owned(), String::new())]);
        assert!(!masked(r, "Najdłuższe żż"));
    }
    assert_eq!(r.count(), 0);
}

#[test]
fn a_clock_near_its_end_saturates_instead_of_overflowing() {
    let (fs, r, mut drop) = setup(BASE);
    let now = i64::MAX - 10;
    let path = drop
        .write(ALA, "Koniec czasu ąćęłńóśźż", MAX_LIFETIME_MS, now)
        .unwrap();
    drop.hold(OLA, "Też koniec ąćę", i64::MAX, now);
    assert_eq!(drop.next_deadline(), Some(i64::MAX));
    drop.tick(i64::MAX - 1);
    assert!(drop.take_expired().is_empty());
    assert!(masked(r, "Koniec czasu ąćęłńóśźż"));
    drop.tick(i64::MAX);
    assert_eq!(
        drop.take_expired(),
        [
            (ALA.to_owned(), path.clone()),
            (OLA.to_owned(), String::new())
        ]
    );
    assert_eq!(fs.file(&path), None);
    assert_eq!(r.count(), 0);

    // And at its very start.
    drop.hold(OLA, "Początek czasu ół", -1, i64::MIN);
    assert_eq!(drop.take_expired(), [(OLA.to_owned(), String::new())]);
    drop.hold(OLA, "Początek czasu ół", 10, i64::MIN);
    assert_eq!(drop.next_deadline(), Some(i64::MIN + 10));
    drop.discard_all();
    assert_eq!(r.count(), 0);
}

// ---- tick() -------------------------------------------------------------------------------

#[test]
fn tick_reports_in_the_order_added_across_owners_and_at_the_boundary() {
    let (fs, r, mut drop) = setup(BASE);
    let a1 = drop.write(ALA, "Ala pierwsza ąć", 100, 0).unwrap();
    let o1 = drop.write(OLA, "Ola pierwsza ęł", 200, 0).unwrap();
    drop.hold("AI/Trzeci źż.md", "Trzymane ńó", 100, 0);
    let a2 = drop.write(ALA, "Ala druga śż", 300, 0).unwrap();
    let o2 = drop.write(OLA, "Ola druga ąę", 100, 0).unwrap();
    assert_eq!(drop.owners(), [ALA, OLA, "AI/Trzeci źż.md"]);
    assert_eq!(drop.next_deadline(), Some(100));

    drop.tick(99); // expires_at - 1: nothing
    assert!(drop.take_expired().is_empty());
    assert_eq!(r.count(), 5);
    fs.take_calls();

    drop.tick(100); // now == expires_at: due
    assert_eq!(
        fs.take_calls(),
        // Removed from the newest, reported in the order added.
        [format!("remove_file {o2}"), format!("remove_file {a1}")]
    );
    for value in ["Ala pierwsza ąć", "Trzymane ńó", "Ola druga ąę"] {
        assert!(!masked(r, value), "{value}");
    }
    for value in ["Ola pierwsza ęł", "Ala druga śż"] {
        assert!(masked(r, value), "{value}");
    }
    drop.tick(199);
    drop.tick(200);
    // Not taken in between: the reports pile up, still in order.
    assert_eq!(
        drop.take_expired(),
        [
            (ALA.to_owned(), a1.clone()),
            ("AI/Trzeci źż.md".to_owned(), String::new()),
            (OLA.to_owned(), o2.clone()),
            (OLA.to_owned(), o1.clone()),
        ]
    );
    assert!(drop.take_expired().is_empty());
    assert_eq!(drop.owners(), [ALA]);
    assert_eq!(drop.files(ALA), std::slice::from_ref(&a2));
    assert_eq!(drop.next_deadline(), Some(300));

    // A later write's own tick reports what was due before it.
    let late = drop.write(OLA, "Późny wpis ćń", 1000, 300).unwrap();
    assert_eq!(drop.take_expired(), [(ALA.to_owned(), a2.clone())]);
    assert_eq!(fs.file(&a2), None);
    assert_eq!(drop.files(OLA), [late]);
    assert_eq!(r.count(), 1);
    std::mem::drop(drop);
    assert_eq!(r.count(), 0);
}

// ---- discard() and hold() -----------------------------------------------------------------

#[test]
fn discard_deletes_files_ends_held_values_and_spares_others() {
    let (fs, r, mut drop) = setup(BASE);
    drop.hold(ALA, "Trzymane w agencie ąć", 60_000, 0);
    assert!(drop.folder().is_empty(), "a held value makes no folder");
    assert!(fs.take_calls().is_empty());
    assert!(drop.holds(ALA));
    assert!(drop.files(ALA).is_empty());
    let file = drop.write(ALA, "Plik Ali ęł", 60_000, 0).unwrap();
    let ola = drop.write(OLA, "Plik Oli ńó", 60_000, 0).unwrap();
    // The same value twice: masked until the last of them ends.
    drop.hold(OLA, "Plik Ali ęł", 60_000, 0);
    assert_eq!(drop.files(ALA), std::slice::from_ref(&file));
    assert_eq!(drop.files(OLA), std::slice::from_ref(&ola));
    fs.take_calls();

    assert_eq!(drop.discard("AI/Nieznany ś.md"), 0);
    assert!(fs.take_calls().is_empty());

    assert_eq!(drop.discard(ALA), 2);
    // The held value has no file: only the real one is removed.
    assert_eq!(fs.take_calls(), [format!("remove_file {file}")]);
    assert_eq!(fs.file(&file), None);
    assert!(!masked(r, "Trzymane w agencie ąć"));
    assert!(masked(r, "Plik Ali ęł"), "still held by Ola");
    assert!(masked(r, "Plik Oli ńó"));
    assert!(!drop.holds(ALA));
    assert!(fs.file(&ola).is_some());
    // A discard is no expiry.
    assert!(drop.take_expired().is_empty());

    assert_eq!(drop.discard(ALA), 0);
    assert!(fs.take_calls().is_empty());

    assert_eq!(drop.discard(OLA), 2);
    assert_eq!(fs.take_calls(), [format!("remove_file {ola}")]);
    assert_eq!(r.count(), 0);
    assert!(drop.owners().is_empty());
    assert_eq!(drop.next_deadline(), None);
}

#[test]
fn a_held_value_only_owner_drops_without_touching_the_disk() {
    let (fs, r, mut drop) = setup(BASE);
    drop.hold(ALA, "Tylko w pamięci ąćęłńóśźż", MAX_LIFETIME_MS, 0);
    assert!(masked(r, "Tylko w pamięci ąćęłńóśźż"));
    std::mem::drop(drop);
    assert!(fs.take_calls().is_empty());
    assert_eq!(r.count(), 0);
}

// ---- Drop ---------------------------------------------------------------------------------

#[test]
fn drop_deletes_every_file_the_folder_and_the_lock() {
    let (fs, r, mut drop) = setup(BASE);
    let a = drop
        .write(ALA, "Pierwszy ąćęłńóśźż", MAX_LIFETIME_MS, 0)
        .unwrap();
    drop.hold(OLA, "Trzymany ąćęłńóśźż", MAX_LIFETIME_MS, 0);
    let b = drop
        .write(OLA, "Drugi ąćęłńóśźż", MAX_LIFETIME_MS, 0)
        .unwrap();
    let folder = drop.folder().to_owned();
    assert_eq!(r.count(), 3);
    fs.take_calls();
    std::mem::drop(drop);
    assert_eq!(
        fs.take_calls(),
        [
            format!("remove_file {b}"),
            format!("remove_file {a}"),
            format!("remove_recursively {folder}"),
            format!("unlock {folder}.lock"),
        ]
    );
    assert!(!fs.exists(&folder));
    assert!(!fs.exists(&format!("{folder}.lock")));
    assert_eq!(fs.held_count(), 0);
    assert_eq!(r.count(), 0);
    assert!(!masked(r, "Trzymany ąćęłńóśźż"));
}

#[test]
fn drop_after_the_folder_vanished_still_gives_back_the_lock() {
    let (fs, r, mut drop) = setup(BASE);
    drop.write(ALA, "Zniknięty folder ąę", MAX_LIFETIME_MS, 0)
        .unwrap();
    let folder = drop.folder().to_owned();
    fs.vanish(&folder);
    std::mem::drop(drop);
    assert!(!fs.held(&format!("{folder}.lock")));
    assert!(!fs.exists(&format!("{folder}.lock")));
    assert_eq!(r.count(), 0);
}

// ---- sweep() ------------------------------------------------------------------------------

#[test]
fn sweep_never_follows_a_base_that_is_a_link() {
    let fs = Fs::default();
    let mut sweeper = fs.clone();
    fs.link("/home/ala/sekrety");
    // What the link would show, were it followed: a run that ended, its lock free.
    fs.put(
        "/home/ala/sekrety/run-stary/secret-1",
        "Hasło żółw".as_bytes(),
    );
    fs.stale_lock("/home/ala/sekrety/run-stary.lock");
    fs.take_calls();
    // Also spelt with a trailing slash, which `lstat` resolves through the link.
    for base in [
        "/home/ala/sekrety",
        "/home/ala/sekrety/",
        "/home/ala/sekrety//",
    ] {
        assert_eq!(sweep(&mut sweeper, base), 0, "{base}");
    }
    assert!(fs.take_calls().is_empty());
    assert!(fs.file("/home/ala/sekrety/run-stary/secret-1").is_some());
    fs.put("/home/ola/plik", b"nie folder");
    for base in ["", "/", "/home/ola/plik", "/home/ola/brak"] {
        assert_eq!(sweep(&mut sweeper, base), 0, "{base}");
    }
    assert!(fs.take_calls().is_empty());
}

#[test]
fn sweep_skips_a_run_folder_that_is_a_link() {
    let fs = Fs::default();
    let mut sweeper = fs.clone();
    fs.mkdir_all(BASE);
    // A link named as a run folder, with a free lock, pointing at the user's own files.
    fs.link(&format!("{BASE}/run-zlosliwy"));
    fs.stale_lock(&format!("{BASE}/run-zlosliwy.lock"));
    fs.take_calls();
    assert_eq!(sweep(&mut sweeper, BASE), 0);
    // Neither removed, nor locked; its lock is no orphan (its name still exists).
    assert!(fs.take_calls().is_empty());
    assert!(fs.exists(&format!("{BASE}/run-zlosliwy")));
    assert!(fs.exists(&format!("{BASE}/run-zlosliwy.lock")));
}

#[test]
fn sweep_skips_folders_whose_lock_is_held() {
    let fs = Fs::default();
    let mut sweeper = fs.clone();
    fs.put(&format!("{BASE}/run-inny/secret-1"), "Żywy ąćę".as_bytes());
    fs.other_lock(&format!("{BASE}/run-inny.lock"));
    let r = registry();
    let mut drop = SecretDrop::with_registry(fs.clone(), BASE, r);
    let mine = drop.write(ALA, "Mój żywy ńó", MAX_LIFETIME_MS, 0).unwrap();
    let folder = drop.folder().to_owned();
    fs.take_calls();
    assert_eq!(sweep(&mut sweeper, BASE), 0);
    let mut expected = [
        format!("try_lock {BASE}/run-inny.lock"),
        format!("try_lock {folder}.lock"),
    ];
    expected.sort();
    assert_eq!(fs.take_calls(), expected);
    assert!(fs.file(&format!("{BASE}/run-inny/secret-1")).is_some());
    assert!(fs.file(&mine).is_some());
    assert!(fs.held(&format!("{folder}.lock")));
    assert!(masked(r, "Mój żywy ńó"));
    std::mem::drop(drop);
    assert_eq!(r.count(), 0);
}

#[test]
fn sweep_removes_stale_folders_and_orphan_locks() {
    let fs = Fs::default();
    let mut sweeper = fs.clone();
    // A run that crashed: its lock file is left, no process holds it.
    fs.put(
        &format!("{BASE}/run-awaria/secret-1"),
        "Hasło żółw ąćęłńóśźż".as_bytes(),
    );
    fs.stale_lock(&format!("{BASE}/run-awaria.lock"));
    // A run whose lock file is gone too.
    fs.put(&format!("{BASE}/run-bez-blokady/secret-2"), b"x");
    // Orphan locks: free (removed), held by a live process (kept).
    fs.stale_lock(&format!("{BASE}/run-sierota.lock"));
    fs.other_lock(&format!("{BASE}/run-zywa-sierota.lock"));
    // No run's.
    fs.put(&format!("{BASE}/notatka-ąę.txt"), b"zostaje");
    fs.take_calls();

    assert_eq!(sweep(&mut sweeper, &format!("{BASE}//")), 2);
    assert_eq!(
        fs.take_calls(),
        [
            format!("try_lock {BASE}/run-awaria.lock"),
            format!("remove_recursively {BASE}/run-awaria"),
            format!("unlock {BASE}/run-awaria.lock"),
            format!("try_lock {BASE}/run-bez-blokady.lock"),
            format!("remove_recursively {BASE}/run-bez-blokady"),
            format!("unlock {BASE}/run-bez-blokady.lock"),
            format!("try_lock {BASE}/run-sierota.lock"),
            format!("unlock {BASE}/run-sierota.lock"),
            format!("try_lock {BASE}/run-zywa-sierota.lock"),
        ]
    );
    for gone in [
        "run-awaria",
        "run-awaria.lock",
        "run-awaria/secret-1",
        "run-bez-blokady",
        "run-bez-blokady.lock",
        "run-sierota.lock",
    ] {
        assert!(!fs.exists(&format!("{BASE}/{gone}")), "{gone}");
    }
    assert!(fs.exists(&format!("{BASE}/run-zywa-sierota.lock")));
    assert!(fs.exists(&format!("{BASE}/notatka-ąę.txt")));
    assert_eq!(fs.held_count(), 0);
    // A second sweep has nothing left.
    assert_eq!(sweep(&mut sweeper, BASE), 0);
}

#[test]
fn sweep_gives_back_the_lock_of_a_folder_it_could_not_remove() {
    let fs = Fs::default();
    let mut sweeper = fs.clone();
    fs.put(&format!("{BASE}/run-uparty/secret-1"), b"x");
    fs.with(|s| s.refuse_remove_recursively = true);
    fs.take_calls();
    assert_eq!(sweep(&mut sweeper, BASE), 0, "not removed: not counted");
    assert_eq!(
        fs.take_calls(),
        [
            format!("try_lock {BASE}/run-uparty.lock"),
            format!("remove_recursively {BASE}/run-uparty"),
            format!("unlock {BASE}/run-uparty.lock"),
        ]
    );
    assert_eq!(fs.held_count(), 0);
}
