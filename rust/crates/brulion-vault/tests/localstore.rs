//! LocalStore: the device-local JSON key/value store (persistence, debounced atomic saves,
//! concurrent writers, corrupt files) — `tests/core/vault/tst_vault_localstore.cpp`, every
//! function and row, over [`MemFs`].

#[path = "hl/mod.rs"]
mod common;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use brulion_qtjson::{JsonFormat, Object, Value, value_eq};
use brulion_vault::{LocalStore, MemFs, PendingChanges, VaultFs};
use common::{all_files_in, mem};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

struct Fixture {
    fs: MemFs,
    dynfs: Arc<dyn VaultFs>,
    counter: usize,
}

impl Fixture {
    fn new() -> Self {
        let (fs, dynfs) = mem();
        fs.mkdir_p("/tmp/t");
        Self {
            fs,
            dynfs,
            counter: 0,
        }
    }
    fn fresh_path(&mut self) -> String {
        self.counter += 1;
        format!("/tmp/t/store-{}/store.json", self.counter)
    }
    fn store(&self, path: &str) -> LocalStore {
        LocalStore::new(self.dynfs.clone(), path)
    }
    fn bytes(&self, path: &str) -> Vec<u8> {
        self.fs.file(path).unwrap_or_default()
    }
    fn object(&self, path: &str) -> Object {
        match brulion_qtjson::parse(&self.bytes(path)) {
            Ok(Value::Object(o)) => o,
            _ => Object::new(),
        }
    }
    fn exists(&self, path: &str) -> bool {
        self.fs.file(path).is_some()
    }
}

fn obj(members: &[(&str, Value)]) -> Object {
    let mut o = Object::new();
    for (k, v) in members {
        o.insert(*k, v.clone());
    }
    o
}

fn json(o: &Object) -> Vec<u8> {
    brulion_qtjson::to_json(&Value::Object(o.clone()), JsonFormat::Compact).into_bytes()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn int(i: i64) -> Value {
    Value::Integer(i)
}

#[test]
fn get_set_remove() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut store = f.store(&path);
    assert!(store.is_persistent());
    assert!(store.get("missing").is_undefined());
    assert_eq!(store.get_or("missing", int(7)).to_int(), 7);
    let value = obj(&[
        ("x", int(1)),
        ("tags", Value::Array(vec![Value::from("zażółć")])),
    ]);
    store.set("a", Value::Object(value.clone()));
    assert_eq!(store.get("a"), Value::Object(value));
    assert!(store.contains("a"));
    store.set("a", int(2));
    assert_eq!(store.get("a").to_int(), 2);
    assert!(store.remove("a"));
    assert!(!store.contains("a"));
    assert!(!store.remove("never-existed"));
    store.set("k", int(1));
    store.set("k", Value::Undefined); // Undefined removes
    assert!(!store.contains("k"));
    store.set("null", Value::Null); // null is a value
    assert!(store.contains("null"));
    assert_eq!(store.size(), 1);
}

#[test]
fn keys_and_values_by_prefix() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut store = f.store(&path);
    store.set("sync/b", int(2));
    store.set("sync/a", int(1));
    store.set("history/x", Value::from("h"));
    store.set("synchro", Value::from("not sync/"));
    store.set("sync/ż", int(3));
    assert_eq!(
        store.keys("sync/"),
        strings(&["sync/a", "sync/b", "sync/ż"])
    );
    let values = store.values("sync/");
    assert_eq!(values.len(), 3);
    assert_eq!(values.value("sync/ż").to_int(), 3);
    assert_eq!(
        store.keys(""),
        strings(&["history/x", "sync/a", "sync/b", "sync/ż", "synchro"])
    );
    assert!(store.keys("nothing/").is_empty());
    assert!(store.values("nothing/").is_empty());
}

#[test]
fn prefix_ending_in_highest_code_unit() {
    let f = Fixture::new();
    let high = "a\u{ffff}";
    let mut store = f.store("");
    store.set(&format!("{high}1"), int(1));
    store.set(high, int(0));
    store.set("b", int(2));
    assert_eq!(store.keys(high), vec![high.to_string(), format!("{high}1")]);
}

/// Keys are in `QString`'s order: a character above U+FFFF (a surrogate pair) sorts before one in
/// U+E000–U+FFFF.
#[test]
fn keys_in_qstring_order() {
    let f = Fixture::new();
    let mut store = f.store("");
    store.set("\u{ffff}", int(1));
    store.set("😀", int(2));
    store.set("\u{e000}", int(3));
    assert_eq!(store.keys(""), strings(&["😀", "\u{e000}", "\u{ffff}"]));
}

#[test]
fn remove_prefix_and_clear() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut store = f.store(&path);
    store.set("trash/.trash/a.md", int(1));
    store.set("trash/.trash/F/b.md", int(2));
    store.set("trash2", int(3));
    store.set("other", int(4));
    assert_eq!(store.remove_prefix("trash/"), 2);
    assert_eq!(store.keys(""), strings(&["other", "trash2"]));
    store.clear();
    assert!(store.keys("").is_empty());
    assert!(store.flush());
    assert!(f.object(store.file_path()).is_empty());
}

#[test]
fn persists_across_instances() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    {
        let mut store = f.store(&path);
        store.set("zażółć", Value::Object(obj(&[("n", int(1))])));
        store.set("gęś", Value::from("Łódź"));
        assert!(store.has_pending_changes());
    } // dropping flushes
    let again = f.store(&path);
    assert_eq!(again.keys(""), strings(&["gęś", "zażółć"]));
    assert_eq!(again.get("gęś").to_qstring(), "Łódź");
    assert!(!again.has_pending_changes());
}

#[test]
fn debounced_flush() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut store = f.store(&path);
    assert_eq!(store.flush_due(), None);
    store.set_flush_delay(30);
    assert_eq!(store.flush_delay(), 30);
    store.set("a", int(1));
    store.set("b", int(2));
    assert!(!f.exists(&path)); // not written synchronously
    assert_eq!(store.flush_due(), Some(30));
    store.on_flush_timer(); // (the host's timer)
    assert_eq!(store.flush_due(), None);
    assert!(f.exists(&path));
    assert!(!store.has_pending_changes());
    assert_eq!(f.object(&path), obj(&[("a", int(1)), ("b", int(2))]));
    assert!(store.take_save_failures().is_empty());
}

#[test]
fn zero_delay_writes_immediately() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut store = f.store(&path);
    store.set_flush_delay(0);
    store.set("a", int(1));
    assert!(!store.has_pending_changes());
    assert_eq!(f.object(&path).value("a").to_int(), 1);
    store.set_flush_delay(-5);
    assert_eq!(store.flush_delay(), 0);
}

#[test]
fn unchanged_value_is_not_a_change() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut store = f.store(&path);
    store.set("a", int(1));
    assert!(store.flush());
    store.set("a", int(1));
    assert!(!store.has_pending_changes());
    // (`QJsonValue`'s ==: 1 and 1.0 are one value.)
    store.set("a", Value::Double(1.0));
    assert!(!store.has_pending_changes());
}

#[test]
fn atomic_save_leaves_no_temporary_files() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut store = f.store(&path);
    for i in 0..20 {
        store.set(&format!("klucz {i}"), int(i));
        assert!(store.flush());
    }
    let dir = &path[..path.rfind('/').unwrap()];
    assert_eq!(all_files_in(&*f.dynfs, dir), strings(&["store.json"]));
}

#[test]
fn merges_concurrent_writers() {
    // Two stores on one file (e.g. two app instances): neither loses the other's keys.
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut a = f.store(&path);
    let mut b = f.store(&path);
    a.set("from-a", int(1));
    a.set("shared", Value::from("a"));
    assert!(a.flush());
    b.set("from-b", int(2));
    b.set("shared", Value::from("b"));
    assert!(b.flush());
    assert_eq!(
        f.object(&path),
        obj(&[
            ("from-a", int(1)),
            ("from-b", int(2)),
            ("shared", Value::from("b"))
        ])
    );
    assert_eq!(b.get("from-a").to_int(), 1); // b sees a's key after merging
    // A removal is merged too.
    a.remove("from-a");
    assert!(a.flush());
    assert_eq!(
        f.object(&path),
        obj(&[("from-b", int(2)), ("shared", Value::from("b"))])
    );
    assert!(a.reload());
    assert_eq!(a.keys(""), strings(&["from-b", "shared"]));
}

#[test]
fn unchanged_file_is_not_reparsed_but_changes_are_seen() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut a = f.store(&path);
    a.set("liczba", int(1));
    a.set("tekst", Value::from("zażółć"));
    assert!(a.flush());
    let first = f.bytes(&path);
    a.set("liczba", int(2));
    assert!(a.flush());
    let second = f.bytes(&path);
    assert_eq!(second.len(), first.len());
    // Same size, other content: an older version of the file put back by somebody else.
    assert!(f.fs.write_file(&path, &first, None));
    a.set("nowy", Value::Bool(true));
    assert!(a.flush());
    assert_eq!(
        f.object(&path),
        obj(&[
            ("liczba", int(1)),
            ("tekst", Value::from("zażółć")),
            ("nowy", Value::Bool(true))
        ])
    );
    assert_eq!(a.get("liczba").to_int(), 1);
    // Another writer's keys of the same size as ours.
    let other = obj(&[
        ("liczba", int(7)),
        ("tekst", Value::from("zażółć")),
        ("nowy", Value::Bool(true)),
    ]);
    assert!(f.fs.write_file(&path, &json(&other), None));
    a.remove("nowy");
    assert!(a.flush());
    assert_eq!(
        f.object(&path),
        obj(&[("liczba", int(7)), ("tekst", Value::from("zażółć"))])
    );
    assert_eq!(a.get("liczba").to_int(), 7);
    // Garbage of the same size as the last write: still kept aside, our view written.
    let last = f.bytes(&path);
    let garbage = vec![b'#'; last.len()];
    assert!(f.fs.write_file(&path, &garbage, None));
    a.set("po", int(1));
    assert!(a.flush());
    assert!(
        a.take_warnings()
            .iter()
            .any(|w| w.contains("is not a JSON object"))
    );
    assert_eq!(f.bytes(&format!("{path}.corrupt")), garbage);
    assert_eq!(
        f.object(&path),
        obj(&[
            ("liczba", int(7)),
            ("tekst", Value::from("zażółć")),
            ("po", int(1))
        ])
    );
}

/// The store's semantics written the straightforward way (every flush reads and parses the
/// file): the reference that LocalStore must match whatever shortcuts it takes.
struct ReferenceStore {
    fs: MemFs,
    path: String,
    data: BTreeMap<String, Value>,
    pending: HashMap<String, Option<Value>>,
    cleared: bool,
    last_bytes: Vec<u8>,
}

impl ReferenceStore {
    fn new(fs: MemFs, path: &str) -> Self {
        let mut r = Self {
            fs,
            path: path.to_string(),
            data: BTreeMap::new(),
            pending: HashMap::new(),
            cleared: false,
            last_bytes: Vec::new(),
        };
        r.reload();
        r
    }
    fn set(&mut self, key: &str, value: Value) {
        if value.is_undefined() {
            self.remove(key);
            return;
        }
        if self.data.get(key).is_some_and(|old| value_eq(old, &value)) {
            return;
        }
        self.data.insert(key.to_string(), value.clone());
        self.pending.insert(key.to_string(), Some(value));
    }
    fn remove(&mut self, key: &str) {
        if self.data.remove(key).is_some() {
            self.pending.insert(key.to_string(), None);
        }
    }
    fn clear(&mut self) {
        if self.data.is_empty() && self.pending.is_empty() && self.last_bytes.is_empty() {
            return;
        }
        self.data.clear();
        self.pending.clear();
        self.cleared = true;
    }
    fn flush(&mut self) {
        if !self.cleared && self.pending.is_empty() {
            return;
        }
        let (disk, raw) = self.read();
        if !raw.is_empty() && raw != self.last_bytes {
            self.data = self.applied(disk);
        }
        let mut object = Object::new();
        for (k, v) in &self.data {
            object.insert(k.as_str(), v.clone());
        }
        self.last_bytes = json(&object);
        assert!(self.fs.write_file(&self.path, &self.last_bytes, None));
        self.pending.clear();
        self.cleared = false;
    }
    fn reload(&mut self) {
        let (disk, raw) = self.read();
        self.last_bytes = raw;
        self.data = self.applied(disk);
    }
    fn read(&mut self) -> (BTreeMap<String, Value>, Vec<u8>) {
        let mut out = BTreeMap::new();
        let Some(raw) = self.fs.file(&self.path) else {
            return (out, Vec::new());
        };
        match brulion_qtjson::parse(&raw) {
            Ok(Value::Object(o)) => {
                for (k, v) in o.iter() {
                    out.insert(k.as_str().to_string(), v.clone());
                }
                (out, raw)
            }
            _ => {
                let corrupt = format!("{}.corrupt", self.path);
                self.fs.remove_file(&corrupt);
                self.fs.rename(&self.path, &corrupt);
                (out, Vec::new())
            }
        }
    }
    fn applied(&self, disk: BTreeMap<String, Value>) -> BTreeMap<String, Value> {
        let mut out = if self.cleared { BTreeMap::new() } else { disk };
        for (k, v) in &self.pending {
            match v {
                Some(v) => {
                    out.insert(k.clone(), v.clone());
                }
                None => {
                    out.remove(k);
                }
            }
        }
        out
    }
}

/// Random operations on two stores sharing a file (two app instances) and on another program
/// writing that file, mirrored on two reference stores sharing a second file: the stores'
/// contents and the files' bytes must be the same after every step. (The C++'s rows: seeds
/// 1–12; here 1–48.)
#[test]
#[allow(clippy::needless_late_init)]
fn matches_the_reference_store() {
    for seed in 1..=48u64 {
        let mut f = Fixture::new();
        let real = f.fresh_path();
        let model = f.fresh_path();
        f.fs.mkdir_p(&real[..real.rfind('/').unwrap()]);
        f.fs.mkdir_p(&model[..model.rfind('/').unwrap()]);
        let mut stores = [f.store(&real), f.store(&real)];
        let mut refs = [
            ReferenceStore::new(f.fs.clone(), &model),
            ReferenceStore::new(f.fs.clone(), &model),
        ];
        let mut rng = StdRng::seed_from_u64(seed);
        let keys = [
            "ui/folds/a.md",
            "ui/folds/Łódź.md",
            "sync/base/x.md",
            "sync/state/x.md",
            "trash/.trash/ż.md",
            "ui/recentPages",
            "reminders/seen",
            "zażółć",
        ];
        let random_value = |rng: &mut StdRng| -> Value {
            match rng.random_range(0..5) {
                0 => int(rng.random_range(0..20)),
                1 => Value::from(format!("wartość {} gęślą", rng.random_range(0..9))),
                2 => Value::Object(obj(&[
                    ("etag", Value::from(rng.random_range(0..4).to_string())),
                    ("size", int(rng.random_range(0..3))),
                ])),
                3 => Value::Null,
                _ => Value::Array(vec![int(rng.random_range(0..3)), Value::from("ą")]),
            }
        };
        for step in 0..400 {
            let who = rng.random_range(0..2usize);
            let op = rng.random_range(0..100);
            let what;
            if op < 35 {
                let key = keys[rng.random_range(0..keys.len())];
                let value = random_value(&mut rng);
                stores[who].set(key, value.clone());
                refs[who].set(key, value);
                what = "set";
            } else if op < 45 {
                let key = keys[rng.random_range(0..keys.len())];
                stores[who].remove(key);
                refs[who].remove(key);
                what = "remove";
            } else if op < 48 {
                stores[who].clear();
                refs[who].clear();
                what = "clear";
            } else if op < 75 {
                assert!(stores[who].flush());
                refs[who].flush();
                what = "flush";
            } else if op < 82 {
                assert!(stores[who].reload());
                refs[who].reload();
                what = "reload";
            } else if op < 90 {
                // Another program writes keys of its own.
                let mut object = Object::new();
                for key in keys {
                    if rng.random_range(0..2) == 1 {
                        object.insert(key, random_value(&mut rng));
                    }
                }
                let bytes = json(&object);
                assert!(f.fs.write_file(&real, &bytes, None));
                assert!(f.fs.write_file(&model, &bytes, None));
                what = "external write";
            } else if op < 97 {
                // The same bytes written again (a copy back from a backup, a sync echo).
                let bytes = f.bytes(&real);
                assert!(f.fs.write_file(&real, &bytes, None));
                let bytes = f.bytes(&model);
                assert!(f.fs.write_file(&model, &bytes, None));
                what = "rewrite";
            } else {
                let garbage = vec![b'{'; f.bytes(&real).len()];
                assert!(f.fs.write_file(&real, &garbage, None));
                assert!(f.fs.write_file(&model, &garbage, None));
                what = "garbage";
            }
            let at = format!("seed {seed} step {step} ({what} by {who})");
            for i in 0..2 {
                let ref_keys: Vec<String> = refs[i].data.keys().cloned().collect();
                assert_eq!(stores[i].keys(""), ref_keys, "{at}");
                for key in &ref_keys {
                    assert!(
                        value_eq(&stores[i].get(key), &refs[i].data[key]),
                        "{at} key {key}"
                    );
                }
            }
            assert_eq!(f.bytes(&real), f.bytes(&model), "{at}");
            assert_eq!(
                f.fs.file(&format!("{real}.corrupt")),
                f.fs.file(&format!("{model}.corrupt")),
                "{at}"
            );
        }
    }
}

#[test]
fn clear_drops_keys_of_the_file() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut a = f.store(&path);
    a.set("x", int(1));
    assert!(a.flush());
    let mut b = f.store(&path);
    b.clear();
    b.set("y", int(2));
    assert!(b.flush());
    assert_eq!(f.object(&path), obj(&[("y", int(2))]));
}

#[test]
fn reload_keeps_pending_changes() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut a = f.store(&path);
    let mut b = f.store(&path);
    a.set("a", int(1));
    assert!(a.flush());
    b.set("b", int(2)); // pending
    assert!(b.reload());
    assert_eq!(b.keys(""), strings(&["a", "b"]));
    assert!(b.has_pending_changes());
}

#[test]
fn reload_sees_what_others_wrote_and_keeps_what_it_has() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut a = f.store(&path);
    a.set("liczba", int(1));
    a.set("tekst", Value::from("zażółć"));
    assert!(a.flush());
    let first = f.bytes(&path);
    a.set("oczekuje", Value::from("gęś")); // pending
    assert!(a.reload());
    assert_eq!(a.keys(""), strings(&["liczba", "oczekuje", "tekst"]));
    assert_eq!(a.get("liczba").to_int(), 1);
    assert!(a.has_pending_changes());
    assert_eq!(f.bytes(&path), first); // a reload writes nothing
    // Another writer: a value of the same size.
    {
        let mut b = f.store(&path);
        b.set("liczba", int(2));
        assert!(b.flush());
    }
    assert_eq!(f.bytes(&path).len(), first.len());
    assert!(a.reload());
    assert_eq!(a.get("liczba").to_int(), 2);
    assert_eq!(a.get("oczekuje").to_qstring(), "gęś");
    // Back to the bytes this store wrote first (a copy from a backup).
    assert!(f.fs.write_file(&path, &first, None));
    assert!(a.reload());
    assert_eq!(a.get("liczba").to_int(), 1);
    // The file gone: only what is pending is left, and a flush writes it.
    assert!(f.fs.remove_file(&path));
    assert!(a.reload());
    assert_eq!(a.keys(""), strings(&["oczekuje"]));
    assert!(a.flush());
    assert_eq!(f.object(&path), obj(&[("oczekuje", Value::from("gęś"))]));
}

#[test]
fn reload_after_a_failed_save_keeps_the_other_writers_keys() {
    let f = Fixture::new();
    let dir = "/tmp/t/readonly-reload";
    let path = format!("{dir}/store.json");
    assert!(f.fs.mkdir_p(dir));
    let mut a = f.store(&path);
    a.set("a", int(1));
    assert!(a.flush());
    {
        let mut b = f.store(&path);
        b.set("b", int(2));
        assert!(b.flush());
    }
    assert!(f.fs.set_permissions(dir, true, false, true));
    a.set("c", int(3));
    assert!(!a.flush());
    assert_eq!(a.keys(""), strings(&["a", "b", "c"]));
    assert!(a.reload());
    assert_eq!(a.keys(""), strings(&["a", "b", "c"]));
    assert!(a.has_pending_changes());
    assert!(f.fs.set_permissions(dir, true, true, true));
    assert!(a.flush());
    assert_eq!(
        f.object(&path),
        obj(&[("a", int(1)), ("b", int(2)), ("c", int(3))])
    );
}

#[test]
fn missing_file_on_flush_keeps_our_data() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut store = f.store(&path);
    store.set("a", int(1));
    assert!(store.flush());
    assert!(f.fs.remove_file(&path));
    store.set("b", int(2));
    assert!(store.flush());
    assert_eq!(f.object(&path), obj(&[("a", int(1)), ("b", int(2))]));
}

#[test]
fn corrupt_file_is_kept_aside() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    assert!(f.fs.write_file(&path, b"{ to nie jest JSON", None));
    let mut store = f.store(&path);
    assert!(
        store
            .take_warnings()
            .iter()
            .any(|w| w.contains("is not a JSON object"))
    );
    assert!(store.keys("").is_empty());
    assert_eq!(f.bytes(&format!("{path}.corrupt")), b"{ to nie jest JSON");
    store.set("ćma", Value::from("nocna"));
    assert!(store.flush());
    assert_eq!(f.object(&path), obj(&[("ćma", Value::from("nocna"))]));
}

#[test]
fn in_memory_store() {
    let f = Fixture::new();
    let mut store = f.store("");
    assert!(!store.is_persistent());
    assert!(store.file_path().is_empty());
    store.set("a", int(1));
    assert!(store.flush());
    assert!(!store.has_pending_changes());
    assert_eq!(store.get("a").to_int(), 1);
    let other = f.store("");
    assert!(!other.contains("a")); // independent
}

#[test]
fn save_failure_keeps_changes_pending() {
    let f = Fixture::new();
    let dir = "/tmp/t/readonly";
    assert!(f.fs.mkdir_p(dir));
    assert!(f.fs.set_permissions(dir, true, false, true));
    let mut store = f.store(&format!("{dir}/store.json"));
    store.set("a", int(1));
    assert!(!store.flush());
    assert_eq!(store.take_save_failures().len(), 1);
    assert!(store.has_pending_changes());
    assert!(!store.error_string().is_empty());
    assert!(f.fs.set_permissions(dir, true, true, true));
    assert!(store.flush()); // retried successfully once writable again
    assert!(!store.has_pending_changes());
    assert!(store.take_save_failures().is_empty());
}

/// A debounced save that fails is reported through `take_save_failures` (the C++'s
/// `saveFailed` from the timer).
#[test]
fn a_failed_debounced_save_is_reported() {
    let f = Fixture::new();
    let dir = "/tmp/t/readonly-timer";
    assert!(f.fs.mkdir_p(dir));
    let mut store = f.store(&format!("{dir}/store.json"));
    assert!(f.fs.set_permissions(dir, true, false, true));
    store.set("a", int(1));
    assert_eq!(store.flush_due(), Some(LocalStore::DEFAULT_FLUSH_DELAY));
    store.on_flush_timer();
    let failures = store.take_save_failures();
    assert_eq!(failures.len(), 1);
    assert!(failures[0].starts_with("Cannot save /tmp/t/readonly-timer/store.json: "));
    assert!(store.has_pending_changes());
    assert!(f.fs.set_permissions(dir, true, true, true));
}

/// store.json as Qt writes it: compact, keys in `QString`'s order, Qt's numbers.
#[test]
fn file_bytes_are_qts() {
    let mut f = Fixture::new();
    let path = f.fresh_path();
    let mut store = f.store(&path);
    store.set("ż", Value::Double(0.1));
    store.set(
        "a",
        Value::Object(obj(&[
            ("deletedAt", int(1_791_964_800_000)),
            ("original", Value::from("Ćma.md")),
        ])),
    );
    store.set(
        "b",
        Value::Array(vec![Value::Bool(true), Value::Null, Value::Double(1e20)]),
    );
    assert!(store.flush());
    assert_eq!(
        String::from_utf8(f.bytes(&path)).unwrap(),
        r#"{"a":{"deletedAt":1791964800000,"original":"Ćma.md"},"b":[true,null,1e+20],"ż":0.1}"#
    );
}

/// Changes a store could not write move to another store of the same file (the notebook loaded
/// again while its saves fail) — set values, removals and a `clear()` — and are written by it;
/// the store they were taken from writes nothing more, not even when it is dropped.
#[test]
fn pending_changes_move_to_another_store_of_the_same_file() {
    let (fs, dynfs) = mem();
    fs.mkdir_p("/stan");
    let path = "/stan/store.json";
    {
        let mut first = LocalStore::new(Arc::clone(&dynfs), path);
        first.set("zostaje", Value::from("żółw"));
        first.set("usunięty", Value::from(1));
        assert!(first.flush());
    }
    let mut old = LocalStore::new(Arc::clone(&dynfs), path);
    old.set("nowy", Value::from("gęślą jaźń"));
    old.remove("usunięty");
    let pending = old.take_pending();
    assert!(!pending.is_empty());
    assert!(!old.has_pending_changes());
    assert_eq!(
        old.get("nowy").as_str(),
        Some("gęślą jaźń"),
        "its values stay"
    );
    drop(old);
    let on_disk = LocalStore::new(Arc::clone(&dynfs), path);
    assert!(!on_disk.contains("nowy"), "the dropped store wrote nothing");
    assert!(on_disk.contains("usunięty"));
    drop(on_disk);

    let mut new = LocalStore::new(Arc::clone(&dynfs), path);
    new.adopt_pending(pending);
    assert!(new.has_pending_changes());
    assert_eq!(new.get("nowy").as_str(), Some("gęślą jaźń"));
    assert!(!new.contains("usunięty"));
    assert!(new.flush());
    let check = LocalStore::new(Arc::clone(&dynfs), path);
    assert_eq!(check.keys(""), ["nowy", "zostaje"]);

    // A clear() moves too: the other store's file keys are dropped, later changes kept.
    let mut clearing = LocalStore::new(Arc::clone(&dynfs), path);
    clearing.clear();
    clearing.set("po wyczyszczeniu", Value::Bool(true));
    let pending = clearing.take_pending();
    let mut other = LocalStore::new(Arc::clone(&dynfs), path);
    other.adopt_pending(pending);
    assert_eq!(other.keys(""), ["po wyczyszczeniu"]);
    assert!(other.flush());
    assert_eq!(
        LocalStore::new(Arc::clone(&dynfs), path).keys(""),
        ["po wyczyszczeniu"]
    );
    // Nothing pending adopts nothing.
    let mut quiet = LocalStore::new(Arc::clone(&dynfs), path);
    quiet.adopt_pending(PendingChanges::default());
    assert!(!quiet.has_pending_changes());
}

/// A key put back as it was: its value, and a change not written yet only if it was one.
#[test]
fn a_key_is_put_back_as_it_was_pending_or_not() {
    let (fs, dynfs) = mem();
    fs.mkdir_p("/stan");
    let path = "/stan/store.json";
    let mut store = LocalStore::new(Arc::clone(&dynfs), path);
    store.set("zapisany", Value::from("żółw"));
    assert!(store.flush());

    // Written before: the change made since is undone and not saved.
    let before = store.key_snapshot("zapisany");
    store.set("zapisany", Value::from("gęś"));
    store.restore_key(before);
    assert_eq!(store.get("zapisany").as_str(), Some("żółw"));
    assert!(!store.has_pending_changes());

    // Pending before: it stays a change, with its value then.
    store.set("czeka", Value::from(1));
    let before = store.key_snapshot("czeka");
    store.remove("czeka");
    store.restore_key(before);
    assert_eq!(store.get("czeka"), Value::from(1));
    assert!(store.has_pending_changes());

    // Not there before: gone again, nothing pending for it.
    let before = store.key_snapshot("nowy");
    store.set("nowy", Value::Bool(true));
    store.restore_key(before);
    assert!(!store.contains("nowy"));
    assert!(store.flush());
    assert_eq!(
        LocalStore::new(Arc::clone(&dynfs), path).keys(""),
        ["czeka", "zapisany"]
    );
}

/// A change taken back after a failed save does not put back a value remembered from before:
/// another process saved the key meanwhile (changed, created or removed it), the failed save
/// read that, and a later save of another key keeps the other process's version on the disk.
#[test]
fn a_change_taken_back_keeps_what_another_process_saved_meanwhile() {
    let (fs, dynfs) = mem();
    fs.mkdir_p("/stan");
    let path = "/stan/store.json";
    {
        let mut first = LocalStore::new(Arc::clone(&dynfs), path);
        first.set("zmieniony", Value::from("lb"));
        first.set("usunięty", Value::from("stary"));
        assert!(first.flush());
    }
    let mut app = LocalStore::new(Arc::clone(&dynfs), path);
    let snapshots: Vec<_> = ["zmieniony", "nowy", "usunięty"]
        .iter()
        .map(|key| app.key_snapshot(key))
        .collect();
    app.set("zmieniony", Value::from("st"));
    app.set("nowy", Value::from("aplikacji"));
    app.set("usunięty", Value::from("aplikacji"));

    // `brulion-cli` (or a plugin) saves the same keys meanwhile.
    let mut cli = LocalStore::new(Arc::clone(&dynfs), path);
    cli.set("zmieniony", Value::from("kg"));
    cli.set("nowy", Value::from("z wiersza poleceń"));
    cli.remove("usunięty");
    assert!(cli.flush());

    fs.refuse_replaces(Some("store.json"), u32::MAX, false, "Brak miejsca", None);
    assert!(
        !app.flush(),
        "the save fails after reading the other's bytes"
    );
    for snapshot in snapshots {
        app.restore_key(snapshot);
    }
    assert_eq!(app.get("zmieniony").as_str(), Some("kg"));
    assert_eq!(app.get("nowy").as_str(), Some("z wiersza poleceń"));
    assert!(!app.contains("usunięty"));
    assert!(!app.has_pending_changes());

    fs.refuse_replaces(None, 0, false, "", None);
    app.set("inny", Value::Bool(true));
    assert!(app.flush());
    let disk = LocalStore::new(Arc::clone(&dynfs), path);
    assert_eq!(disk.get("zmieniony").as_str(), Some("kg"));
    assert_eq!(disk.get("nowy").as_str(), Some("z wiersza poleceń"));
    assert!(!disk.contains("usunięty"));
    assert!(disk.get("inny").to_bool());
}
