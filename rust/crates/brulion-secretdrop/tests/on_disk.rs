//! The same lifecycle on a real disk, in a folder of its own under the system's temporary
//! folder: the permissions the files and folders get, a lock another holder keeps (an `flock`
//! of another open file: a live process), links that `sweep` must never follow, the run's
//! folder recreated after it vanished. The `SecretFs` here behaves as the Qt host's did where it
//! matters for safety: a listing shows a link to a folder as a folder and removing a folder
//! recursively goes into it (`QDir::removeRecursively`), so only the crate's own checks keep
//! the files behind a link.

#![cfg(unix)]

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_log::SecretRegistry;
use brulion_secretdrop::*;

#[derive(Debug, Default)]
struct DiskFs {
    held: HashMap<String, File>,
}

impl SecretFs for DiskFs {
    fn exists(&self, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok()
    }
    fn is_dir(&self, path: &str) -> bool {
        // `QFileInfo::isDir` follows links.
        fs::metadata(path).is_ok_and(|m| m.is_dir())
    }
    fn is_symlink(&self, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
    }
    fn make_path(&mut self, path: &str) -> bool {
        fs::create_dir_all(path).is_ok()
    }
    fn make_dir(&mut self, path: &str) -> bool {
        fs::create_dir(path).is_ok()
    }
    fn make_private(&mut self, path: &str) -> bool {
        !self.is_symlink(path)
            && fs::set_permissions(path, fs::Permissions::from_mode(0o700)).is_ok()
    }
    fn write_new_private_file(&mut self, path: &str, bytes: &[u8]) -> Result<bool, String> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| e.to_string())?;
        Ok(file.write_all(bytes).is_ok() && file.flush().is_ok())
    }
    fn remove_file(&mut self, path: &str) -> bool {
        fs::remove_file(path).is_ok()
    }
    fn remove_recursively(&mut self, path: &str) -> bool {
        // As `QDir(path).removeRecursively()`: what `path` shows goes, through a link too.
        let Ok(entries) = fs::read_dir(path) else {
            return false;
        };
        for entry in entries.flatten() {
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            let _ = if is_dir {
                fs::remove_dir_all(entry.path())
            } else {
                fs::remove_file(entry.path())
            };
        }
        fs::remove_dir(path)
            .or_else(|_| fs::remove_file(path))
            .is_ok()
    }
    fn try_lock(&mut self, path: &str) -> bool {
        if self.held.contains_key(path) {
            return false;
        }
        let Ok(file) = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(path)
        else {
            return false;
        };
        if file.try_lock().is_err() {
            return false;
        }
        self.held.insert(path.to_owned(), file);
        true
    }
    fn unlock(&mut self, path: &str) {
        self.held.remove(path);
        let _ = fs::remove_file(path);
    }
    fn run_folders(&self, base: &str) -> Vec<String> {
        // `QDir::Dirs` lists a link to a folder as a folder.
        names(base)
            .into_iter()
            .filter(|n| n.starts_with("run-") && !n.ends_with(".lock"))
            .filter(|n| self.is_dir(&format!("{base}/{n}")))
            .collect()
    }
    fn run_locks(&self, base: &str) -> Vec<String> {
        names(base)
            .into_iter()
            .filter(|n| n.starts_with("run-") && n.ends_with(".lock"))
            .filter(|n| fs::metadata(format!("{base}/{n}")).is_ok_and(|m| m.is_file()))
            .collect()
    }
}

fn names(base: &str) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(base)
        .map(|it| {
            it.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// A folder of the test's own, removed at its end (`remove_dir_all` does not follow links).
struct Root(PathBuf);

impl Root {
    fn new(test: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "brulion-secretdrop-{}-{}-{test}-ąćęłńóśźż",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Root(path)
    }
    fn path(&self, rel: &str) -> String {
        self.0.join(rel).to_str().unwrap().to_owned()
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn registry() -> &'static SecretRegistry {
    Box::leak(Box::new(SecretRegistry::new()))
}

fn masked(r: &SecretRegistry, value: &str) -> bool {
    !r.redact(&format!("agent ran: echo {value} done"))
        .contains(value)
}

fn mode(path: &str) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
}

fn exists(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn put(path: &str, text: &str) {
    fs::create_dir_all(Path::new(path).parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

const VALUE: &str = "Hasło żółw ąćęłńóśźż";
const OWNER: &str = "AI/Rozmowa ąćęłńóśźż.md";

#[test]
fn a_value_lives_owner_only_on_disk_and_ends_with_the_run() {
    let root = Root::new("lifecycle");
    let base = root.path("sekrety");
    let r = registry();
    let mut drop = SecretDrop::with_registry(DiskFs::default(), &base, r);
    assert!(!masked(r, VALUE));
    let path = drop.write(OWNER, VALUE, MAX_LIFETIME_MS, 0).unwrap();
    let folder = drop.folder().to_owned();
    let lock = format!("{folder}.lock");

    assert_eq!(fs::read(&path).unwrap(), VALUE.as_bytes());
    assert_eq!(mode(&path), 0o600);
    assert_eq!(mode(&folder), 0o700);
    assert_eq!(mode(&base), 0o700);
    assert!(exists(&lock));
    assert!(masked(r, VALUE));
    // Another process cannot take the run's lock, nor can a sweep remove the live folder.
    let mut other = DiskFs::default();
    assert!(!other.try_lock(&lock));
    assert_eq!(sweep(&mut other, &base), 0);
    assert!(exists(&path));

    // Its time is up.
    let held = drop.write(OWNER, "Krótkie życie ćma", 10, 100).unwrap();
    drop.tick(110);
    assert_eq!(drop.take_expired(), [(OWNER.to_owned(), held.clone())]);
    assert!(!exists(&held));
    assert!(!masked(r, "Krótkie życie ćma"));

    assert_eq!(drop.discard(OWNER), 1);
    assert!(!exists(&path));
    assert!(!masked(r, VALUE));
    let again = drop.write(OWNER, VALUE, MAX_LIFETIME_MS, 200).unwrap();
    drop.hold("AI/Inna.md", "Trzymane źdźbło", MAX_LIFETIME_MS, 200);
    assert!(masked(r, "Trzymane źdźbło"));

    std::mem::drop(drop);
    assert!(!exists(&again));
    assert!(!exists(&folder));
    assert!(!exists(&lock));
    assert!(exists(&base));
    assert_eq!(r.count(), 0);
    // The lock is free again.
    assert!(other.try_lock(&lock));
    other.unlock(&lock);
}

#[test]
fn a_vanished_run_folder_is_recreated_and_the_old_lock_freed() {
    let root = Root::new("recreate");
    let base = root.path("sekrety");
    let r = registry();
    let mut drop = SecretDrop::with_registry(DiskFs::default(), &base, r);
    drop.write(OWNER, VALUE, MAX_LIFETIME_MS, 0).unwrap();
    let old = drop.folder().to_owned();
    fs::remove_dir_all(&old).unwrap();

    let path = drop
        .write(OWNER, "Drugie ąćęłńóśźż", MAX_LIFETIME_MS, 0)
        .unwrap();
    let new = drop.folder().to_owned();
    assert_ne!(new, old);
    assert_eq!(fs::read(&path).unwrap(), "Drugie ąćęłńóśźż".as_bytes());
    assert_eq!(mode(&new), 0o700);
    assert!(!exists(&format!("{old}.lock")));
    assert!(drop.fs().held.contains_key(&format!("{new}.lock")));
    assert_eq!(drop.fs().held.len(), 1);
    assert!(masked(r, VALUE) && masked(r, "Drugie ąćęłńóśźż"));
    std::mem::drop(drop);
    assert_eq!(names(&base), Vec::<String>::new());
    assert_eq!(r.count(), 0);
}

#[test]
fn sweep_on_disk_removes_only_what_ended_and_never_follows_links() {
    let root = Root::new("sweep");
    let base = root.path("sekrety");
    // The user's own files, which links point at.
    let outside = root.path("moje pliki");
    put(&format!("{outside}/run-dane/ważne.txt"), "nie usuwaj ąćę");
    put(&format!("{outside}/ważne.txt"), "nie usuwaj żółw");

    // Runs that ended: one left its (free) lock, one did not.
    put(&format!("{base}/run-awaria/secret-1"), VALUE);
    put(&format!("{base}/run-awaria.lock"), "4242");
    put(&format!("{base}/run-bez-blokady/secret-2"), VALUE);
    // A live run of another process.
    put(&format!("{base}/run-zywy/secret-3"), "Żywy ąćę");
    let mut other = DiskFs::default();
    assert!(other.try_lock(&format!("{base}/run-zywy.lock")));
    // A link named as a run folder, its lock free.
    symlink(&outside, format!("{base}/run-link")).unwrap();
    put(&format!("{base}/run-link.lock"), "4242");
    // An orphan lock.
    put(&format!("{base}/run-sierota.lock"), "4242");
    // This run's own.
    let r = registry();
    let mut drop = SecretDrop::with_registry(DiskFs::default(), &base, r);
    let mine = drop.write(OWNER, VALUE, MAX_LIFETIME_MS, 0).unwrap();
    let mine_folder = drop.folder().to_owned();

    assert_eq!(sweep(&mut DiskFs::default(), &base), 2);
    for gone in [
        "run-awaria",
        "run-awaria.lock",
        "run-bez-blokady",
        "run-bez-blokady.lock",
        "run-sierota.lock",
    ] {
        assert!(!exists(&format!("{base}/{gone}")), "{gone}");
    }
    assert!(exists(&format!("{base}/run-zywy/secret-3")));
    assert!(exists(&format!("{base}/run-zywy.lock")));
    assert!(exists(&format!("{base}/run-link")));
    assert!(exists(&format!("{base}/run-link.lock")));
    assert_eq!(
        fs::read_to_string(format!("{outside}/ważne.txt")).unwrap(),
        "nie usuwaj żółw"
    );
    assert!(exists(&format!("{outside}/run-dane/ważne.txt")));
    assert_eq!(fs::read(&mine).unwrap(), VALUE.as_bytes());
    assert!(masked(r, VALUE));

    // The live run ends: its folder goes at the next sweep.
    other.unlock(&format!("{base}/run-zywy.lock"));
    assert_eq!(sweep(&mut DiskFs::default(), &base), 1);
    assert!(!exists(&format!("{base}/run-zywy")));
    assert!(exists(&mine));

    std::mem::drop(drop);
    assert!(!exists(&mine_folder));
    assert_eq!(r.count(), 0);
}

#[test]
fn a_base_that_is_a_link_is_neither_written_nor_swept() {
    let root = Root::new("base-link");
    let real = root.path("prawdziwy");
    put(&format!("{real}/run-stary/secret-1"), VALUE);
    put(&format!("{real}/run-stary.lock"), "4242");
    put(&format!("{real}/run-sierota.lock"), "4242");
    let link = root.path("link");
    symlink(&real, &link).unwrap();

    for base in [link.clone(), format!("{link}/"), format!("{link}//")] {
        assert_eq!(sweep(&mut DiskFs::default(), &base), 0, "{base}");
        let r = registry();
        let mut drop = SecretDrop::with_registry(DiskFs::default(), &base, r);
        let error = drop.write(OWNER, VALUE, MAX_LIFETIME_MS, 0).unwrap_err();
        assert!(error.contains("is a link"), "{error}");
        assert!(!masked(r, VALUE));
        assert_eq!(r.count(), 0);
    }
    assert!(exists(&format!("{real}/run-stary/secret-1")));
    assert!(exists(&format!("{real}/run-stary.lock")));
    assert!(exists(&format!("{real}/run-sierota.lock")));
    assert_eq!(
        names(&real),
        ["run-sierota.lock", "run-stary", "run-stary.lock"]
    );
    // The real folder itself is swept.
    assert_eq!(sweep(&mut DiskFs::default(), &real), 1);
}
