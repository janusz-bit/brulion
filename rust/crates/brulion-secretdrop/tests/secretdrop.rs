//! The rows of `tests/core/secretdrop/tst_secretdrop.cpp` over a folder tree in memory lent as
//! `SecretFs`: the file holds the value byte for byte (Polish letters, no line end), owner-only
//! (0600) in this run's folder (0700) under a private base (0700); its owner's discard deletes
//! it, its time deletes it, the drop's end deletes the run's folder and its lock; sweep removes
//! the folders runs that ended left, never one a live run holds; a base that is a link is
//! refused; while a value lives the event log's redaction masks it, and not after.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use brulion_log::SecretRegistry;
use brulion_secretdrop::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Node {
    Dir { mode: u32 },
    File { mode: u32 },
    Link,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holder {
    Me,
    OtherLive,
    Gone,
}

#[derive(Debug, Default)]
struct State {
    nodes: BTreeMap<String, Node>,
    contents: BTreeMap<String, Vec<u8>>,
    locks: BTreeMap<String, Holder>,
}

#[derive(Debug, Clone, Default)]
struct Fs(Arc<Mutex<State>>);

fn parent(path: &str) -> &str {
    &path[..path.rfind('/').unwrap_or(0)]
}

impl Fs {
    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut self.0.lock().unwrap())
    }
    fn mkdir_all(&self, path: &str) {
        let mut p = String::new();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            p += "/";
            p += part;
            self.with(|s| {
                s.nodes
                    .entry(p.clone())
                    .or_insert(Node::Dir { mode: 0o755 });
            });
        }
    }
    fn put(&self, path: &str, bytes: &[u8]) {
        self.mkdir_all(parent(path));
        self.with(|s| {
            s.nodes.insert(path.into(), Node::File { mode: 0o644 });
            s.contents.insert(path.into(), bytes.to_vec());
        });
    }
    fn mode(&self, path: &str) -> Option<u32> {
        self.with(|s| match s.nodes.get(path) {
            Some(Node::Dir { mode } | Node::File { mode }) => Some(*mode),
            _ => None,
        })
    }
    fn contents(&self, path: &str) -> Option<Vec<u8>> {
        self.with(|s| s.contents.get(path).cloned())
    }
    fn lock_file(&self, path: &str, holder: Holder) {
        self.with(|s| {
            s.locks.insert(path.into(), holder);
            s.nodes.insert(path.into(), Node::File { mode: 0o644 });
        });
    }
}

impl SecretFs for Fs {
    fn exists(&self, path: &str) -> bool {
        self.with(|s| s.nodes.contains_key(path))
    }
    fn is_dir(&self, path: &str) -> bool {
        self.with(|s| matches!(s.nodes.get(path), Some(Node::Dir { .. })))
    }
    fn is_symlink(&self, path: &str) -> bool {
        self.with(|s| matches!(s.nodes.get(path), Some(Node::Link)))
    }
    fn make_path(&mut self, path: &str) -> bool {
        if self.is_symlink(path) {
            return false;
        }
        self.mkdir_all(path);
        true
    }
    fn make_dir(&mut self, path: &str) -> bool {
        self.with(|s| {
            if s.nodes.contains_key(path)
                || !matches!(s.nodes.get(parent(path)), Some(Node::Dir { .. }))
            {
                return false;
            }
            s.nodes.insert(path.into(), Node::Dir { mode: 0o755 });
            true
        })
    }
    fn make_private(&mut self, path: &str) -> bool {
        self.with(|s| match s.nodes.get_mut(path) {
            Some(Node::Dir { mode }) => {
                *mode = 0o700;
                true
            }
            _ => false,
        })
    }
    fn write_new_private_file(&mut self, path: &str, bytes: &[u8]) -> Result<bool, String> {
        self.with(|s| {
            if s.nodes.contains_key(path) {
                return Err("File exists".to_owned());
            }
            s.nodes.insert(path.into(), Node::File { mode: 0o600 });
            s.contents.insert(path.into(), bytes.to_vec());
            Ok(true)
        })
    }
    fn remove_file(&mut self, path: &str) -> bool {
        self.with(|s| {
            s.contents.remove(path);
            s.nodes.remove(path).is_some()
        })
    }
    fn remove_recursively(&mut self, path: &str) -> bool {
        self.with(|s| {
            let prefix = format!("{path}/");
            s.nodes.retain(|p, _| p != path && !p.starts_with(&prefix));
            s.contents.retain(|p, _| !p.starts_with(&prefix));
            true
        })
    }
    fn try_lock(&mut self, path: &str) -> bool {
        self.with(|s| match s.locks.get(path) {
            Some(Holder::Me | Holder::OtherLive) => false,
            _ => {
                s.locks.insert(path.into(), Holder::Me);
                s.nodes.insert(path.into(), Node::File { mode: 0o644 });
                true
            }
        })
    }
    fn unlock(&mut self, path: &str) {
        self.with(|s| {
            s.locks.remove(path);
            s.nodes.remove(path);
        });
    }
    fn run_folders(&self, base: &str) -> Vec<String> {
        self.with(|s| {
            s.nodes
                .iter()
                .filter(|(p, n)| parent(p) == base && matches!(n, Node::Dir { .. }))
                .map(|(p, _)| p[base.len() + 1..].to_owned())
                .filter(|name| name.starts_with("run-"))
                .collect()
        })
    }
    fn run_locks(&self, base: &str) -> Vec<String> {
        self.with(|s| {
            s.nodes
                .iter()
                .filter(|(p, n)| parent(p) == base && matches!(n, Node::File { .. }))
                .map(|(p, _)| p[base.len() + 1..].to_owned())
                .filter(|name| name.starts_with("run-") && name.ends_with(".lock"))
                .collect()
        })
    }
}

fn registry() -> &'static SecretRegistry {
    Box::leak(Box::new(SecretRegistry::new()))
}

#[test]
fn writes_an_owner_only_file() {
    let fs = Fs::default();
    let base = "/home/ala/.cache//agent-secrets/";
    let mut drop = SecretDrop::with_registry(fs.clone(), base, registry());
    assert!(drop.folder().is_empty());
    let value = "ghp_Zażółć-gęślą-jaźń-1234";
    let path = drop
        .write("AI/Rozmowa.md", value, MAX_LIFETIME_MS, 0)
        .unwrap();
    assert_eq!(fs.contents(&path).unwrap(), value.as_bytes()); // no line end
    assert!(path.starts_with('/'));
    assert!(path.starts_with(&format!("{}/", drop.folder())));
    assert!(
        drop.folder()
            .starts_with("/home/ala/.cache/agent-secrets/run-")
    );
    assert_eq!(
        drop.folder().len(),
        "/home/ala/.cache/agent-secrets/run-".len() + 16
    );
    assert_eq!(path.len(), drop.folder().len() + "/secret-".len() + 24);
    assert_eq!(fs.mode(&path), Some(0o600));
    assert_eq!(fs.mode(drop.folder()), Some(0o700));
    assert_eq!(fs.mode("/home/ala/.cache/agent-secrets"), Some(0o700));
    assert!(fs.exists(&format!("{}.lock", drop.folder())));
    assert_eq!(drop.files("AI/Rozmowa.md"), std::slice::from_ref(&path));
    assert!(drop.holds("AI/Rozmowa.md"));
    assert_eq!(drop.owners(), ["AI/Rozmowa.md"]);
    let second = drop
        .write("AI/Rozmowa.md", "1234", MAX_LIFETIME_MS, 0)
        .unwrap();
    assert_ne!(second, path);
    assert_eq!(drop.files("AI/Rozmowa.md").len(), 2);
}

#[test]
fn discarded_by_its_owner() {
    let fs = Fs::default();
    let mut drop = SecretDrop::with_registry(fs.clone(), "/tmp/s", registry());
    let a = drop
        .write("AI/A.md", "sekret-a", MAX_LIFETIME_MS, 0)
        .unwrap();
    let b = drop
        .write("AI/B.md", "sekret-b", MAX_LIFETIME_MS, 0)
        .unwrap();
    assert!(fs.exists(&a) && fs.exists(&b));
    assert_eq!(drop.discard("AI/A.md"), 1);
    assert!(!fs.exists(&a));
    assert!(fs.exists(&b));
    assert!(!drop.holds("AI/A.md"));
    assert_eq!(drop.discard("AI/A.md"), 0);
    drop.discard_all();
    assert!(!fs.exists(&b));
    assert!(drop.owners().is_empty());
}

#[test]
fn expires_in_its_time() {
    let fs = Fs::default();
    let mut drop = SecretDrop::with_registry(fs.clone(), "/tmp/s", registry());
    let soon = drop.write("AI/A.md", "krótko", 50, 1000).unwrap();
    let later = drop.write("AI/A.md", "dłużej", 60_000, 1000).unwrap();
    assert_eq!(drop.next_deadline(), Some(1050));
    drop.tick(1049);
    assert!(drop.take_expired().is_empty());
    drop.tick(1050);
    assert_eq!(drop.take_expired(), [("AI/A.md".to_owned(), soon.clone())]);
    assert!(!fs.exists(&soon));
    assert!(fs.exists(&later));
    // Never longer than the longest lifetime, whatever is asked.
    let capped = drop
        .write("AI/B.md", "x1234", MAX_LIFETIME_MS * 10, 1050)
        .unwrap();
    assert!(fs.exists(&capped));
    drop.hold("AI/C.md", "trzymane", 30, 1050);
    assert_eq!(drop.next_deadline(), Some(1080));
    drop.tick(1080);
    assert_eq!(drop.take_expired(), [("AI/C.md".to_owned(), String::new())]);
    assert!(!drop.holds("AI/C.md"));
    drop.tick(1050 + MAX_LIFETIME_MS);
    assert!(!fs.exists(&capped));
    // A lifetime of 0 (or less) has ended at once.
    let gone = drop.write("AI/D.md", "zero", -5, 2000).unwrap();
    assert!(!fs.exists(&gone));
    assert_eq!(drop.take_expired().last().unwrap().1, gone);
}

#[test]
fn ends_with_the_run() {
    let fs = Fs::default();
    let (folder, path) = {
        let mut drop = SecretDrop::with_registry(fs.clone(), "/tmp/s", registry());
        let path = drop
            .write("AI/A.md", "wartość", MAX_LIFETIME_MS, 0)
            .unwrap();
        assert!(fs.exists(&path));
        (drop.folder().to_owned(), path)
    };
    assert!(!fs.exists(&path));
    assert!(!fs.exists(&folder));
    assert!(!fs.exists(&format!("{folder}.lock")));
}

#[test]
fn sweeps_leftovers() {
    let fs = Fs::default();
    let base = "/run/user/1000/s";
    fs.put(&format!("{base}/run-dead1/secret-1"), b"stary sekret");
    // A run that crashed: its folder, its file and its lock (of a process that is gone).
    fs.put(
        &format!("{base}/run-crash/secret-2"),
        "zostawiony".as_bytes(),
    );
    fs.lock_file(&format!("{base}/run-crash.lock"), Holder::Gone);
    // A live run (its lock held by another process) keeps its folder.
    fs.mkdir_all(&format!("{base}/run-live"));
    fs.lock_file(&format!("{base}/run-live.lock"), Holder::OtherLive);
    // A lock whose folder is gone; things that are no run folders stay.
    fs.lock_file(&format!("{base}/run-orphan.lock"), Holder::Gone);
    fs.mkdir_all(&format!("{base}/inne"));
    // And this run's own.
    let mut drop = SecretDrop::with_registry(fs.clone(), base, registry());
    let mine = drop.write("AI/A.md", "mój", MAX_LIFETIME_MS, 0).unwrap();

    let mut sweeper = fs.clone();
    assert_eq!(sweep(&mut sweeper, base), 2);
    assert!(!fs.exists(&format!("{base}/run-dead1")));
    assert!(!fs.exists(&format!("{base}/run-dead1.lock")));
    assert!(!fs.exists(&format!("{base}/run-crash/secret-2")));
    assert!(!fs.exists(&format!("{base}/run-crash")));
    assert!(!fs.exists(&format!("{base}/run-crash.lock")));
    assert!(!fs.exists(&format!("{base}/run-orphan.lock")));
    assert!(fs.exists(&format!("{base}/run-live")));
    assert!(fs.exists(&format!("{base}/inne")));
    assert!(fs.exists(&mine));
    fs.with(|s| {
        s.locks
            .insert(format!("{base}/run-live.lock"), Holder::Gone)
    });
    assert_eq!(sweep(&mut sweeper, base), 1);
    assert!(!fs.exists(&format!("{base}/run-live")));
    assert!(fs.exists(&mine));
    assert_eq!(sweep(&mut sweeper, "/tmp/brak"), 0);
    assert_eq!(sweep(&mut sweeper, ""), 0);
}

#[test]
fn refuses_what_is_not_private() {
    let fs = Fs::default();
    let mut none = SecretDrop::with_registry(fs.clone(), "", registry());
    assert_eq!(
        none.write("AI/A.md", "x1234", 1000, 0),
        Err("no private folder for secrets".to_owned())
    );
    fs.mkdir_all("/home/ala/real");
    fs.with(|s| s.nodes.insert("/home/ala/link".into(), Node::Link));
    let mut linked = SecretDrop::with_registry(fs.clone(), "/home/ala/link", registry());
    let error = linked.write("AI/A.md", "x1234", 1000, 0).unwrap_err();
    assert!(error.contains("link"), "{error}");
    assert!(fs.run_folders("/home/ala/real").is_empty());
    let mut sweeper = fs.clone();
    assert_eq!(sweep(&mut sweeper, "/home/ala/link"), 0);
}

#[test]
fn masked_while_it_lives() {
    let r = registry();
    let fs = Fs::default();
    let mut drop = SecretDrop::with_registry(fs, "/tmp/s", r);
    let value = "Hasło-Żółw-7731";
    let line = format!("agent ran: deploy --token {value}");
    assert_eq!(r.redact(&line), line);
    drop.write("AI/A.md", value, MAX_LIFETIME_MS, 0).unwrap();
    assert!(!r.redact(&line).contains(value));
    drop.hold("AI/B.md", "Inny-Sekret-99", MAX_LIFETIME_MS, 0);
    assert!(!r.redact("x Inny-Sekret-99").contains("Inny-Sekret-99"));
    drop.discard("AI/A.md");
    assert_eq!(r.redact(&line), line);
    drop.discard_all();
    assert_eq!(r.count(), 0);
}

#[test]
fn clean_paths() {
    for (path, clean) in [
        ("", ""),
        ("/", "/"),
        ("/a//b/", "/a/b"),
        ("a/./b/../c", "a/c"),
        ("../a", "../a"),
        ("/../a", "/../a"),
        ("//x/../../y", "/../y"),
        ("a/../..", ".."),
        ("a/..", "."),
        (
            "/home/ala/.cache//agent-secrets/",
            "/home/ala/.cache/agent-secrets",
        ),
    ] {
        assert_eq!(clean_path(path), clean, "{path}");
    }
}
