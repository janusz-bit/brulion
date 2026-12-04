//! The vault over [`StdFs`] on the real disk, in a fresh temporary folder: the trait's `std`
//! implementation carries the core scenarios — open, writes, compare-and-swap, renames, trash and
//! restore, rescans of external changes, a symlinked folder, leftovers, staged writes — and
//! `read_content()`'s rows of the system's files (/proc, /dev) that have no counterpart in memory.

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use brulion_vault::{ChangeSource, StdFs, Vault, VaultEvent, VaultFs, WriteOutcome};
use common::{TestClock, short_changes, sorted, strings};

const U: ChangeSource = ChangeSource::User;

/// A fresh folder under the system's temporary folder, removed afterwards.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "brulion-vault-stdfs-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> String {
        self.0.to_str().unwrap().replace('\\', "/")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Disk {
    tmp: TempDir,
    clock: Arc<TestClock>,
    vault: Vault,
}

static MTIME: AtomicU32 = AtomicU32::new(0);

impl Disk {
    fn new() -> Self {
        let tmp = TempDir::new();
        let clock = TestClock::new();
        let root = format!("{}/Notatki", tmp.path());
        let vault = Vault::new(
            &root,
            &format!("{}/state", tmp.path()),
            Arc::new(StdFs::new()),
            clock.clone(),
        );
        Self { tmp, clock, vault }
    }
    fn root(&self) -> String {
        format!("{}/Notatki", self.tmp.path())
    }
    fn abs(&self, rel: &str) -> String {
        format!("{}/{rel}", self.root())
    }
    /// Written as another program would, with a distinct modification time in the past.
    fn write(&self, rel: &str, bytes: impl AsRef<[u8]>) {
        let abs = self.abs(rel);
        std::fs::create_dir_all(std::path::Path::new(&abs).parent().unwrap()).unwrap();
        std::fs::write(&abs, bytes).unwrap();
        let n = MTIME.fetch_add(1, Ordering::Relaxed);
        let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + u64::from(n) * 7);
        std::fs::File::options()
            .write(true)
            .open(&abs)
            .unwrap()
            .set_modified(when)
            .unwrap();
    }
    fn read(&self, rel: &str) -> Vec<u8> {
        std::fs::read(self.abs(rel)).unwrap_or_default()
    }
    fn exists(&self, rel: &str) -> bool {
        std::fs::symlink_metadata(self.abs(rel)).is_ok()
    }
    fn changes(&mut self) -> Vec<String> {
        self.vault
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                VaultEvent::Changed { changes, .. } => Some(short_changes(&changes)),
                _ => None,
            })
            .flatten()
            .collect()
    }
    /// Every file below the root (ignored ones too), relative to it, sorted.
    fn disk_files(&self) -> Vec<String> {
        fn walk(dir: &std::path::Path, rel: &str, out: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                let name = entry.file_name().to_str().unwrap().to_string();
                let r = if rel.is_empty() {
                    name
                } else {
                    format!("{rel}/{name}")
                };
                let kind = entry.file_type().unwrap();
                if kind.is_dir() {
                    walk(&entry.path(), &r, out);
                } else {
                    out.push(r);
                }
            }
        }
        let mut out = Vec::new();
        walk(std::path::Path::new(&self.root()), "", &mut out);
        out.sort();
        out
    }
}

#[test]
fn open_write_and_read() {
    let mut d = Disk::new();
    d.write("Dziennik/2026-10-14.md", "- rano\r\n");
    d.write("assets/zdjęcie.png", b"\x89PNG");
    assert!(d.vault.open().is_ok());
    assert_eq!(
        common::stat_paths(&d.vault.files()),
        strings(&["Dziennik/2026-10-14.md", "assets/zdjęcie.png"])
    );
    assert_eq!(
        d.vault.read_text("Dziennik/2026-10-14.md").unwrap(),
        "- rano\r\n"
    );
    assert!(
        d.vault
            .write_text("Projekty/Żółw ąę.md", "# Zażółć gęślą jaźń\r\n", U)
    );
    assert_eq!(
        d.read("Projekty/Żółw ąę.md"),
        "# Zażółć gęślą jaźń\r\n".as_bytes()
    );
    assert!(
        d.vault
            .write_text("Projekty/Żółw ąę.md", "# Zażółć gęślą jaźń\r\n", U)
    ); // no-op
    assert_eq!(d.changes(), strings(&["create:Projekty/Żółw ąę.md@user"]));
    // The vault's own writes leave no temporary files and are no external change.
    assert_eq!(
        d.disk_files(),
        strings(&[
            "Dziennik/2026-10-14.md",
            "Projekty/Żółw ąę.md",
            "assets/zdjęcie.png"
        ])
    );
    assert!(d.vault.rescan().is_empty());
    assert!(
        d.vault
            .write_text("Dziennik/2026-10-14.md", "- wieczór\r\n", U)
    );
    assert_eq!(d.read("Dziennik/2026-10-14.md"), "- wieczór\r\n".as_bytes());
    // The id is the canonical path's.
    assert_eq!(d.vault.id(), Vault::id_for_path(&StdFs::new(), &d.root()));
}

#[test]
fn compare_and_swap_and_external_changes() {
    let mut d = Disk::new();
    d.write("a.md", "v0\n");
    assert!(d.vault.open().is_ok());
    assert_eq!(
        d.vault.write_text_if_unchanged("a.md", "v1\n", "v0\n", U),
        WriteOutcome::Written
    );
    d.write("a.md", "z innego programu\n");
    assert_eq!(
        d.vault.write_text_if_unchanged("a.md", "moje\n", "v1\n", U),
        WriteOutcome::Changed
    );
    assert_eq!(d.read("a.md"), b"z innego programu\n");
    assert_eq!(
        d.changes(),
        strings(&["modify:a.md@user", "modify:a.md@external"])
    );
    // Created, modified, renamed and deleted behind the vault's back: a rescan finds them.
    d.write("nowa.md", "nowa");
    d.write("b.md", "bbb");
    assert_eq!(
        short_changes(&d.vault.rescan()),
        strings(&["create:b.md@external", "create:nowa.md@external"])
    );
    std::fs::rename(d.abs("b.md"), d.abs("c.md")).unwrap();
    std::fs::remove_file(d.abs("nowa.md")).unwrap();
    d.write("a.md", "jeszcze inna treść\n");
    assert_eq!(
        short_changes(&d.vault.rescan()),
        strings(&[
            "delete:nowa.md@external",
            "rename:b.md->c.md@external",
            "modify:a.md@external"
        ])
    );
    assert!(d.vault.rescan().is_empty());
}

#[test]
fn rename_trash_and_restore() {
    let mut d = Disk::new();
    d.write("Projekty/a.md", "a");
    d.write("Projekty/Dom/b.md", "b");
    d.write("notatka.md", "n");
    assert!(d.vault.open().is_ok());
    assert!(d.vault.rename("Projekty", "Archiwum/Projekty 2025", U));
    assert!(d.vault.rename("notatka.md", "Notatka.md", U)); // case only
    assert_eq!(
        sorted(d.changes()),
        strings(&[
            "rename:Projekty/Dom/b.md->Archiwum/Projekty 2025/Dom/b.md@user",
            "rename:Projekty/a.md->Archiwum/Projekty 2025/a.md@user",
            "rename:notatka.md->Notatka.md@user"
        ])
    );
    assert!(d.vault.remove("Archiwum/Projekty 2025/Dom", U));
    assert!(d.vault.remove("Notatka.md", U));
    assert_eq!(
        common::stat_paths(&d.vault.trash()),
        strings(&[
            ".trash/Archiwum/Projekty 2025/Dom/b.md",
            ".trash/Notatka.md"
        ])
    );
    assert_eq!(d.vault.restore(".trash/Notatka.md", U), "Notatka.md");
    assert_eq!(d.read("Notatka.md"), b"n");
    assert!(d.vault.empty_trash());
    assert!(!d.exists(".trash"));
    assert_eq!(
        d.disk_files(),
        strings(&["Archiwum/Projekty 2025/a.md", "Notatka.md"])
    );
    assert!(d.vault.rescan().is_empty());
}

#[test]
fn staged_write() {
    let mut d = Disk::new();
    d.write("film.mp4", "stary");
    assert!(d.vault.open().is_ok());
    let (file, mut out) = d.vault.new_staging_file("film.mp4").unwrap();
    let film: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    std::io::Write::write_all(&mut out, &film).unwrap();
    drop(out);
    assert!(d.vault.write_staged("film.mp4", &file, ChangeSource::Sync));
    assert_eq!(d.read("film.mp4"), film);
    assert!(std::fs::symlink_metadata(&file).is_err());
    assert_eq!(d.changes(), strings(&["modify:film.mp4@sync"]));
    assert!(d.vault.rescan().is_empty());
}

#[cfg(unix)]
#[test]
fn symlinked_folders_and_files() {
    let mut d = Disk::new();
    let outside = format!("{}/Zdjęcia", d.tmp.path());
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(format!("{outside}/lato.png"), b"\x01").unwrap();
    std::fs::write(format!("{}/sekret", d.tmp.path()), b"tajne").unwrap();
    d.write("a.md", "a");
    std::os::unix::fs::symlink(&outside, d.abs("assets")).unwrap();
    std::os::unix::fs::symlink(format!("{}/sekret", d.tmp.path()), d.abs("klucz.md")).unwrap();
    // Not followed by default.
    assert!(d.vault.open().is_ok());
    assert_eq!(common::stat_paths(&d.vault.files()), strings(&["a.md"]));
    assert!(d.vault.skipped_outside_links());
    assert!(d.vault.read_text("klucz.md").is_none());
    assert!(!d.vault.write_text("klucz.md", "nadpisane", U));
    assert_eq!(
        std::fs::read(format!("{}/sekret", d.tmp.path())).unwrap(),
        b"tajne"
    );
    // Followed where the device allows it: the link's files come as changes.
    d.vault.set_follows_outside_links(true);
    assert_eq!(d.changes(), strings(&["create:assets/lato.png@external"]));
    assert!(d.vault.write_binary("assets/nowe.png", b"\x02", U));
    assert!(std::path::Path::new(&format!("{outside}/nowe.png")).exists());
    assert!(d.vault.remove_permanently("assets", U)); // the link, not the photos
    assert!(std::path::Path::new(&format!("{outside}/lato.png")).exists());
    assert!(!d.exists("assets"));
    // The id of a vault reached through a link is its canonical folder's.
    let link = format!("{}/skrót", d.tmp.path());
    std::os::unix::fs::symlink(d.root(), &link).unwrap();
    assert_eq!(Vault::id_for_path(&StdFs::new(), &link), d.vault.id());
}

#[test]
fn leftovers_are_removed_at_open() {
    let mut d = Disk::new();
    d.write("Notatka.md", "- treść\n");
    d.write(".brulion-tmp-0123456789abcdef", "- przerwany zapis\n");
    d.write("Projekty/.brulion-tmp-3w5e11264sgsg", "- zmiana nazwy\n"); // a case-only rename's
    // A day after their metadata change time (now, on the real disk).
    let now = brulion_vault::VaultClock::now_ms(&brulion_vault::SystemClock);
    d.clock.set_ms(now + 48 * 60 * 60 * 1000);
    assert!(d.vault.open().is_ok());
    assert!(!d.exists(".brulion-tmp-0123456789abcdef"));
    assert!(d.exists("Projekty/.brulion-tmp-3w5e11264sgsg"));
    assert_eq!(
        common::stat_paths(&d.vault.files()),
        strings(&["Notatka.md"])
    );
    assert!(d.changes().is_empty());
}

#[test]
fn the_traits_answers() {
    let d = TempDir::new();
    let fs = StdFs::new();
    let dir = d.path();
    let file = format!("{dir}/Żółw.md");
    assert!(fs.metadata(&file).is_none());
    assert!(fs.create_dir(&format!("{dir}/folder")));
    assert!(!fs.create_dir(&format!("{dir}/folder")));
    assert!(fs.create_dir_all(&format!("{dir}/a/b/c")));
    let mut w = fs.create_new(&file).unwrap();
    std::io::Write::write_all(&mut w, "zażółć".as_bytes()).unwrap();
    w.sync().unwrap();
    drop(w);
    assert!(fs.create_new(&file).err().is_some_and(|e| e.exists));
    let meta = fs.metadata(&file).unwrap();
    assert!(meta.is_file() && !meta.is_symlink);
    assert_eq!(meta.target.as_ref().unwrap().size, "zażółć".len() as i64);
    assert_eq!(fs.read(&file, 100).unwrap().unwrap(), "zażółć".as_bytes());
    assert_eq!(fs.read(&file, 3).unwrap(), None);
    let mut names = fs.read_dir(&dir).unwrap();
    names.sort();
    assert_eq!(names, strings(&["a", "folder", "Żółw.md"]));
    // rename() refuses an existing target; replace() goes over it.
    std::fs::write(format!("{dir}/inny.md"), b"inny").unwrap();
    assert!(!fs.rename(&format!("{dir}/inny.md"), &file));
    assert_eq!(
        fs.replace(&format!("{dir}/inny.md"), &file),
        brulion_vault::Replaced::Done
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"inny");
    assert!(fs.rename(&file, &format!("{dir}/folder/Żółw.md")));
    assert!(!fs.remove_dir(&format!("{dir}/folder")));
    assert!(fs.remove_dir_all(&format!("{dir}/folder")));
    assert!(fs.remove_dir(&format!("{dir}/a/b/c")));
    assert_eq!(
        fs.canonical_path(&format!("{dir}/a/./b/..")).unwrap(),
        fs.canonical_path(&format!("{dir}/a")).unwrap()
    );
    assert!(fs.canonical_path(&format!("{dir}/nie ma")).is_none());
    let t0 = fs.monotonic_ns();
    fs.sleep_ms(2);
    assert!(fs.monotonic_ns() >= t0 + 2_000_000);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(format!("{dir}/nigdzie"), format!("{dir}/link")).unwrap();
        let meta = fs.metadata(&format!("{dir}/link")).unwrap();
        assert!(meta.is_symlink && !meta.exists());
        assert!(!fs.storage_id(&dir).is_empty());
        assert!(fs.remove_file(&format!("{dir}/link")));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn read_content_of_the_systems_files() {
    use brulion_vault::util::{ContentRead, read_content};
    // Files that report no size are read to their end, which some never reach.
    let fs = StdFs::new();
    match read_content(&fs, "/proc/self/status", 1 << 20) {
        ContentRead::Ok(bytes) => assert!(bytes.starts_with(b"Name:") && bytes.len() < 1 << 20),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        read_content(&fs, "/proc/self/status", 16),
        ContentRead::TooBig
    );
    assert_eq!(read_content(&fs, "/dev/zero", 100_000), ContentRead::TooBig);
}
