//! `StdStateFs` atomic writes on the real disk: private state files and regular notebook and
//! project files, the temporary file they go through, and the modes they leave.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_cli_serve::host::{StateFs, StdStateFs};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-cli-serve-statefs-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn join(&self, rel: &str) -> PathBuf {
        self.path.join(rel)
    }

    fn s(&self, rel: &str) -> String {
        self.join(rel).to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .expect("read dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    fs::symlink_metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o7777
}

// ---- (1) an existing `<file>.new` keeps its bytes ------------------------------------------------

#[test]
fn private_write_keeps_an_existing_dot_new_file() {
    let dir = TempDir::new("private-dotnew");
    let target = dir.s("config");
    fs::write(dir.join("config.new"), "mój własny plik\n").unwrap();

    StdStateFs::new()
        .write_private_atomic(&target, b"{\"a\":1}\n")
        .expect("write");

    assert_eq!(fs::read(&target).unwrap(), b"{\"a\":1}\n");
    assert_eq!(
        fs::read_to_string(dir.join("config.new")).unwrap(),
        "mój własny plik\n",
        "the user's config.new must keep its exact bytes"
    );
    assert_eq!(names(&dir.path), vec!["config", "config.new"]);
}

// ---- (2) a `<file>.new` symlink is never followed -------------------------------------------------

#[cfg(unix)]
#[test]
fn private_write_never_follows_a_dot_new_symlink() {
    let dir = TempDir::new("private-symlink");
    fs::create_dir_all(dir.join("outside")).unwrap();
    fs::create_dir_all(dir.join("notes")).unwrap();
    let secret = dir.join("outside/secret");
    fs::write(&secret, "tajne — nie nadpisywać\n").unwrap();
    std::os::unix::fs::symlink(&secret, dir.join("notes/note.md.new")).unwrap();

    StdStateFs::new()
        .write_private_atomic(&dir.s("notes/note.md"), b"nowa notatka\n")
        .expect("write");

    assert_eq!(
        fs::read_to_string(&secret).unwrap(),
        "tajne — nie nadpisywać\n",
        "the symlink's target outside the notebook must stay untouched"
    );
    let link = fs::symlink_metadata(dir.join("notes/note.md.new")).unwrap();
    assert!(link.file_type().is_symlink(), "the symlink itself stays");
    assert_eq!(
        fs::read_link(dir.join("notes/note.md.new")).unwrap(),
        secret
    );
    assert_eq!(
        fs::read_to_string(dir.join("notes/note.md")).unwrap(),
        "nowa notatka\n"
    );
    assert!(
        !fs::symlink_metadata(dir.join("notes/note.md"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

// ---- (4) private state files are owner-only ------------------------------------------------------

#[cfg(unix)]
#[test]
fn private_write_creates_and_keeps_owner_only_files() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = TempDir::new("private-mode");
    let target = dir.join("stan/acp-remote.json");
    let target_s = target.to_string_lossy().into_owned();

    StdStateFs::new()
        .write_private_atomic(&target_s, b"{}\n")
        .expect("write");
    assert_eq!(mode(&target), 0o600);

    // An existing state file someone made world-readable becomes private again.
    fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
    StdStateFs::new()
        .write_private_atomic(&target_s, b"{\"devices\":[]}\n")
        .expect("rewrite");
    assert_eq!(mode(&target), 0o600);
    assert_eq!(fs::read(&target).unwrap(), b"{\"devices\":[]}\n");
    assert_eq!(names(&dir.join("stan")), vec!["acp-remote.json"]);
}

// ---- regular notebook and project writes ---------------------------------------------------------

#[test]
fn regular_write_keeps_an_existing_dot_new_file_with_polish_names() {
    let dir = TempDir::new("regular-dotnew");
    fs::create_dir_all(dir.join("Notatki")).unwrap();
    fs::write(dir.join("zażółć.md.new"), "kopia — zażółć gęślą jaźń\n").unwrap();
    fs::write(dir.join("Notatki/Żółw — łąka.md.new"), "łąka\n").unwrap();
    let mut fs_ = StdStateFs::new();

    fs_.write_atomic(&dir.s("zażółć.md"), "# Zażółć\n\nGęślą jaźń.\n".as_bytes())
        .expect("write");
    fs_.write_atomic(
        &dir.s("Notatki/Żółw — łąka.md"),
        "żółw ąćęłńóśźż\n".as_bytes(),
    )
    .expect("write");
    // A note in a folder that does not exist yet.
    fs_.write_atomic(&dir.s("Nowe/Dziennik/2026-12-16.md"), "- dziś\n".as_bytes())
        .expect("write into new folders");

    assert_eq!(
        fs::read_to_string(dir.join("zażółć.md")).unwrap(),
        "# Zażółć\n\nGęślą jaźń.\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("zażółć.md.new")).unwrap(),
        "kopia — zażółć gęślą jaźń\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("Notatki/Żółw — łąka.md")).unwrap(),
        "żółw ąćęłńóśźż\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("Notatki/Żółw — łąka.md.new")).unwrap(),
        "łąka\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("Nowe/Dziennik/2026-12-16.md")).unwrap(),
        "- dziś\n"
    );
    assert_eq!(
        names(&dir.path),
        vec!["Notatki", "Nowe", "zażółć.md", "zażółć.md.new"]
    );
    assert_eq!(
        names(&dir.join("Notatki")),
        vec!["Żółw — łąka.md", "Żółw — łąka.md.new"]
    );
}

#[cfg(unix)]
#[test]
fn regular_write_never_follows_a_dot_new_symlink_even_dangling() {
    let dir = TempDir::new("regular-symlink");
    fs::create_dir_all(dir.join("outside")).unwrap();
    fs::create_dir_all(dir.join("project")).unwrap();
    let secret = dir.join("outside/secret");
    fs::write(&secret, "tajne\n").unwrap();
    std::os::unix::fs::symlink(&secret, dir.join("project/x.new")).unwrap();
    let missing = dir.join("outside/missing");
    std::os::unix::fs::symlink(&missing, dir.join("project/y.new")).unwrap();

    let mut fs_ = StdStateFs::new();
    fs_.write_atomic(&dir.s("project/x"), b"x\n")
        .expect("write x");
    fs_.write_atomic(&dir.s("project/y"), b"y\n")
        .expect("write y");

    assert_eq!(fs::read_to_string(&secret).unwrap(), "tajne\n");
    assert!(
        !missing.exists(),
        "a dangling symlink is not created through"
    );
    assert_eq!(fs::read_link(dir.join("project/x.new")).unwrap(), secret);
    assert_eq!(fs::read_link(dir.join("project/y.new")).unwrap(), missing);
    assert_eq!(
        names(&dir.join("project")),
        vec!["x", "x.new", "y", "y.new"]
    );
}

#[cfg(unix)]
#[test]
fn regular_write_keeps_existing_modes_and_does_not_force_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = TempDir::new("regular-modes");
    fs::create_dir_all(dir.join("scripts")).unwrap();
    let script = dir.join("scripts/build.sh");
    let note = dir.join("Notatka.md");
    let locked = dir.join("tylko-właściciel.md");
    fs::write(&script, "#!/bin/sh\n").unwrap();
    fs::write(&note, "a\n").unwrap();
    fs::write(&locked, "a\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(&note, fs::Permissions::from_mode(0o644)).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).unwrap();

    let mut fs_ = StdStateFs::new();
    fs_.write_atomic(&script.to_string_lossy(), b"#!/bin/sh\necho ok\n")
        .unwrap();
    fs_.write_atomic(&note.to_string_lossy(), "żółw\n".as_bytes())
        .unwrap();
    fs_.write_atomic(&locked.to_string_lossy(), b"b\n").unwrap();
    assert_eq!(mode(&script), 0o755);
    assert_eq!(mode(&note), 0o644);
    assert_eq!(mode(&locked), 0o600);
    assert_eq!(fs::read(&script).unwrap(), b"#!/bin/sh\necho ok\n");

    // A new file gets what a plain create gives it under the current umask, not 0600.
    let reference = dir.join("reference");
    fs::write(&reference, b"").unwrap();
    let fresh = dir.join("scripts/nowy.rs");
    fs_.write_atomic(&fresh.to_string_lossy(), b"fn main() {}\n")
        .unwrap();
    assert_eq!(mode(&fresh), mode(&reference));
    assert_eq!(names(&dir.join("scripts")), vec!["build.sh", "nowy.rs"]);
}

#[cfg(unix)]
#[test]
fn regular_write_replaces_a_target_symlink_without_reading_its_mode_through_it() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = TempDir::new("regular-target-link");
    let real = dir.join("real.sh");
    fs::write(&real, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o755)).unwrap();
    let link = dir.join("link.sh");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let reference = dir.join("reference");
    fs::write(&reference, b"").unwrap();

    StdStateFs::new()
        .write_atomic(&link.to_string_lossy(), b"nowe\n")
        .unwrap();

    assert_eq!(
        fs::read(&real).unwrap(),
        b"#!/bin/sh\n",
        "the link's target is kept"
    );
    assert_eq!(mode(&real), 0o755);
    let meta = fs::symlink_metadata(&link).unwrap();
    assert!(
        meta.file_type().is_file(),
        "the symlink is replaced by a file"
    );
    assert_eq!(mode(&link), mode(&reference));
    assert_eq!(fs::read(&link).unwrap(), b"nowe\n");
}

#[test]
fn failed_rename_leaves_no_temporary_file() {
    let dir = TempDir::new("rename-fails");
    // The target is a non-empty folder: the rename over it fails.
    fs::create_dir_all(dir.join("folder/inside")).unwrap();
    let mut fs_ = StdStateFs::new();
    assert!(fs_.write_atomic(&dir.s("folder"), b"x").is_err());
    assert!(fs_.write_private_atomic(&dir.s("folder"), b"x").is_err());
    assert_eq!(names(&dir.path), vec!["folder"]);
    assert_eq!(names(&dir.join("folder")), vec!["inside"]);
}

#[test]
fn repeated_and_concurrent_writes_leave_whole_content_and_no_temporary_files() {
    let dir = TempDir::new("concurrent");
    let target = dir.s("wspólny — żółw.md");
    for i in 0..50 {
        StdStateFs::new()
            .write_atomic(&target, format!("wersja {i} ąę\n").as_bytes())
            .unwrap();
    }
    assert_eq!(fs::read_to_string(&target).unwrap(), "wersja 49 ąę\n");

    let contents: Vec<String> = (0..8)
        .map(|t| format!("wątek {t}: {}\n", "żółw ".repeat(2000 + t)))
        .collect();
    std::thread::scope(|scope| {
        for (t, text) in contents.iter().enumerate() {
            let target = target.clone();
            scope.spawn(move || {
                for _ in 0..20 {
                    let mut fs_ = StdStateFs::new();
                    if t % 2 == 0 {
                        fs_.write_atomic(&target, text.as_bytes()).unwrap();
                    } else {
                        fs_.write_private_atomic(&target, text.as_bytes()).unwrap();
                    }
                }
            });
        }
    });
    let last = fs::read_to_string(&target).unwrap();
    assert!(
        contents.contains(&last),
        "the file holds one complete version"
    );
    assert_eq!(names(&dir.path), vec!["wspólny — żółw.md"]);
}

#[test]
fn mem_state_fs_regular_write_keeps_the_private_mark() {
    use brulion_cli_serve::host::MemStateFs;
    let mut mem = MemStateFs::new();
    mem.write_private_atomic("/stan/a.json", b"{}").unwrap();
    mem.write_atomic("/stan/a.json", b"{\"b\":1}").unwrap();
    assert!(mem.is_private("/stan/a.json"));
    mem.write_atomic("/notatnik/Żółw.md", "żółw".as_bytes())
        .unwrap();
    assert!(!mem.is_private("/notatnik/Żółw.md"));
    assert_eq!(mem.read("/notatnik/Żółw.md").unwrap(), "żółw".as_bytes());
}
