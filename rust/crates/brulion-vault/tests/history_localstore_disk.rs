//! History and LocalStore over the real disk ([`StdFs`] in a temporary folder): the same
//! formats and behaviour as over the file system in memory.

#[path = "hl/mod.rs"]
mod common;

use std::sync::Arc;

use brulion_qtjson::Value;
use brulion_vault::{History, LocalStore, StdFs, VaultFs};
use common::{TestClock, all_files_in};

struct TempDir(String);

impl TempDir {
    fn new(tag: &str) -> Self {
        let base = std::env::temp_dir().join(format!(
            "brulion-vault-{tag}-{}-{:x}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::create_dir_all(&base).unwrap();
        Self(base.to_str().unwrap().replace('\\', "/"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn history_on_disk() {
    let tmp = TempDir::new("history");
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock = TestClock::at(2026, 10, 14, 9, 0);
    let dir = format!("{}/state/history", tmp.0);
    let history = History::new(fs.clone(), clock.clone(), &dir);
    assert!(history.snapshot("Dziennik/środa.md", "pierwsza — zażółć", "user"));
    clock.advance(60_000);
    assert!(history.snapshot("Dziennik/środa.md", "druga", "user")); // throttled
    assert!(history.snapshot_bytes("Dziennik/środa.md", b"\xEF\xBB\xBFtrzecia\r\n", "sync"));
    let list = history.list("Dziennik/środa.md");
    assert_eq!(list.len(), 2);
    assert_eq!(history.read(&list[0].id).unwrap(), "trzecia\r\n");
    assert_eq!(history.read(&list[1].id).unwrap(), "pierwsza — zażółć");
    assert_eq!(
        history.read_bytes(&list[0].id).unwrap(),
        b"\xEF\xBB\xBFtrzecia\r\n"
    );
    // The index file: compact JSON, as the C++ writes it; no temporary file left behind.
    let index = all_files_in(&*fs, &format!("{dir}/index"));
    assert_eq!(index.len(), 1);
    let json = std::fs::read_to_string(format!("{dir}/index/{}", index[0])).unwrap();
    assert!(json.starts_with(r#"{"entries":[{"hash":""#), "{json}");
    assert!(json.ends_with(r#""path":"Dziennik/środa.md"}"#), "{json}");
    assert_eq!(all_files_in(&*fs, &format!("{dir}/objects")).len(), 2);
    // A second instance on the same folder sees it all; rename, prune and remove.
    let other = History::new(fs.clone(), clock.clone(), &dir);
    assert_eq!(other.paths(), vec!["Dziennik/środa.md".to_string()]);
    assert!(other.rename("Dziennik/środa.md", "Archiwum/środa.md"));
    assert_eq!(history.paths(), vec!["Archiwum/środa.md".to_string()]);
    clock.advance(200 * 24 * 60 * 60_000);
    assert_eq!(history.prune(50, 90, 1), 1);
    assert_eq!(history.list("Archiwum/środa.md").len(), 1);
    assert!(history.remove("Archiwum/środa.md"));
    assert!(history.paths().is_empty());
    assert!(all_files_in(&*fs, &format!("{dir}/objects")).is_empty());
    assert_eq!(history.remove_leftovers(clock.now()), 0);
}

#[test]
fn local_store_on_disk() {
    let tmp = TempDir::new("store");
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let path = format!("{}/state/store.json", tmp.0);
    {
        let mut a = LocalStore::new(fs.clone(), &path);
        let mut b = LocalStore::new(fs.clone(), &path);
        a.set("trash/.trash/ćma.md", Value::from("Ćma.md"));
        a.set("liczba", Value::Integer(1));
        assert!(a.flush());
        b.set("z drugiej", Value::Bool(true));
        assert!(b.flush());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            r#"{"liczba":1,"trash/.trash/ćma.md":"Ćma.md","z drugiej":true}"#
        );
        a.set("liczba", Value::Integer(2)); // flushed on drop
    }
    let mut again = LocalStore::new(fs.clone(), &path);
    assert_eq!(again.get("liczba").to_int(), 2);
    assert!(again.get("z drugiej").to_bool());
    // A corrupt file is kept aside.
    std::fs::write(&path, b"{ zepsute").unwrap();
    assert!(again.reload());
    assert!(again.keys("").is_empty());
    assert_eq!(
        std::fs::read(format!("{path}.corrupt")).unwrap(),
        b"{ zepsute"
    );
    assert_eq!(
        all_files_in(&*fs, &format!("{}/state", tmp.0)),
        vec!["store.json.corrupt".to_string()]
    );
    again.set("po", Value::Integer(1));
    assert!(again.flush());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"po":1}"#);
}
