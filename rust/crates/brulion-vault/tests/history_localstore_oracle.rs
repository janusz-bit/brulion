//! The differential test of History and LocalStore against the C++ module: every case of
//! `tests/qt_history_localstore.txt` (written by `tests/oracle/history_localstore.py` from what
//! `tests/oracle/history_localstore.cpp` — the C++ classes on a real disk — made of it) run over
//! the file system in memory, the dump after every step hashed and compared. The dump holds
//! store.json's and the corrupt copy's bytes, both stores' contents and pending flags, both
//! History instances' paths, lists (times, sizes, reasons, bytes), the index files' bytes and the
//! objects' names (snapshot ids by alias: their random part differs).

#[path = "hl/mod.rs"]
mod common;

use std::collections::HashMap;
use std::sync::Arc;

use brulion_qtjson::{JsonFormat, Value};
use brulion_vault::{History, HistoryPolicy, LocalStore, MemFs, VaultFs};
use common::TestClock;
use sha2::{Digest, Sha256};

const PATHS: [&str; 4] = ["a.md", "Dziennik/środa.md", "żółw.md", "Zadania/ąę.txt"];
const ROOT: &str = "/tmp/case";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// `QString::toInt()` of the fields the generator writes (decimal, possibly negative).
fn int(s: &str) -> i64 {
    s.parse().unwrap_or(0)
}

struct Case {
    fs: MemFs,
    clock: Arc<TestClock>,
    stores: [LocalStore; 2],
    histories: [History; 2],
    aliases: HashMap<String, String>,
    out: String,
}

fn store_path() -> String {
    format!("{ROOT}/state/store.json")
}

fn history_dir() -> String {
    format!("{ROOT}/state/history")
}

impl Case {
    fn new() -> Self {
        let fs = MemFs::new();
        fs.mkdir_p(&format!("{ROOT}/state"));
        let dynfs: Arc<dyn VaultFs> = Arc::new(fs.clone());
        let clock = TestClock::at(1970, 1, 1, 0, 0);
        let store = || {
            let mut s = LocalStore::new(dynfs.clone(), &store_path());
            s.set_flush_delay(1_000_000);
            s
        };
        let stores = [store(), store()];
        let histories = [
            History::new(dynfs.clone(), clock.clone(), &history_dir()),
            History::new(dynfs.clone(), clock.clone(), &history_dir()),
        ];
        Self {
            fs,
            clock,
            stores,
            histories,
            aliases: HashMap::new(),
            out: String::new(),
        }
    }

    fn alias(&mut self, id: &str) -> String {
        let n = self.aliases.len();
        self.aliases
            .entry(id.to_string())
            .or_insert_with(|| format!("#{n}"))
            .clone()
    }

    fn file_hex(&self, path: &str) -> String {
        self.fs.file(path).map_or_else(|| hex(b"-"), |b| hex(&b))
    }

    fn dump_store(&mut self) {
        let file = self.file_hex(&store_path());
        let corrupt = self.file_hex(&format!("{}.corrupt", store_path()));
        self.out += &format!("F={file} C={corrupt}");
        for i in 0..2 {
            let values = brulion_qtjson::to_json(
                &Value::Object(self.stores[i].values("")),
                JsonFormat::Compact,
            );
            let pending = if self.stores[i].has_pending_changes() {
                "1"
            } else {
                "0"
            };
            self.out += &format!(" K{i}={values} P{pending}");
        }
    }

    fn dump_history(&mut self) {
        for i in 0..2 {
            let paths = self.histories[i].paths().join("|");
            self.out += &format!(" paths{i}={paths}");
            for path in PATHS {
                let list = self.histories[i].list(path);
                if list.is_empty() {
                    continue;
                }
                self.out += &format!(" [{path}]");
                for e in list {
                    let bytes = self.histories[i].read_bytes(&e.id);
                    let alias = self.alias(&e.id);
                    self.out += &format!(
                        " {alias},{},{},{},{},{}",
                        e.time_ms,
                        e.size,
                        e.reason,
                        if bytes.is_some() { "1" } else { "0" },
                        hex(&bytes.unwrap_or_default())
                    );
                }
            }
        }
        let index_dir = format!("{}/index", history_dir());
        let mut names = self.fs.read_dir(&index_dir).unwrap_or_default();
        names.sort();
        for name in names {
            let mut text =
                String::from_utf8_lossy(&self.fs.file(&format!("{index_dir}/{name}")).unwrap())
                    .into_owned();
            for (id, alias) in &self.aliases {
                text = text.replace(&format!("\"id\":\"{id}\""), &format!("\"id\":\"{alias}\""));
            }
            self.out += &format!(" I:{name}={text}");
        }
        let mut objects: Vec<String> = self
            .fs
            .read_dir(&format!("{}/objects", history_dir()))
            .unwrap_or_default()
            .into_iter()
            .map(|name| {
                let id = &name[..name.len() - 4];
                self.aliases
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| "?".to_string())
            })
            .collect();
        objects.sort();
        self.out += &format!(" O={}", objects.join(","));
    }

    fn run(&mut self, op: &[&str]) {
        let kind = op[0];
        let i = op.get(1).map_or(0, |s| int(s)).clamp(0, 1) as usize;
        let b = |v: bool| if v { "1".to_string() } else { "0".to_string() };
        let mut store_op = true;
        let mut result = "-".to_string();
        match kind {
            "S" => {
                let value = match brulion_qtjson::parse(format!("[{}]", op[3]).as_bytes()) {
                    Ok(v) => v.at(0).clone(),
                    Err(_) => Value::Undefined,
                };
                self.stores[i].set(op[2], value);
            }
            "R" => result = b(self.stores[i].remove(op[2])),
            "C" => self.stores[i].clear(),
            "F" => result = b(self.stores[i].flush()),
            "L" => result = b(self.stores[i].reload()),
            "W" => {
                assert!(self.fs.write_file(&store_path(), op[1].as_bytes(), None));
            }
            "G" => {
                assert!(
                    self.fs
                        .write_file(&store_path(), &vec![b'{'; int(op[1]) as usize], None)
                );
            }
            _ => {
                store_op = false;
                let h = &self.histories[i];
                match kind {
                    "H" => {
                        result = b(h.snapshot_bytes_at(op[2], op[3].as_bytes(), op[4], int(op[5])))
                    }
                    "T" => {
                        self.clock.advance(int(op[5]) - self.clock.now());
                        result = b(h.snapshot(op[2], op[3], op[4]));
                    }
                    "N" => result = b(h.rename(op[2], op[3])),
                    "D" => result = b(h.remove(op[2])),
                    "P" => {
                        self.clock.advance(int(op[5]) - self.clock.now());
                        result = h
                            .prune(int(op[2]) as i32, int(op[3]) as i32, int(op[4]) as i32)
                            .to_string();
                    }
                    "Y" => h.set_policy(HistoryPolicy {
                        throttle_seconds: int(op[2]) as i32,
                        max_per_path: 6,
                        keep_at_least: 2,
                        max_age_days: 30,
                    }),
                    other => panic!("unknown operation {other}"),
                }
            }
        }
        self.out += &format!("{kind}={result} ");
        if store_op {
            self.dump_store();
        } else {
            self.dump_history();
        }
        self.out.push('\n');
    }
}

#[test]
fn history_and_local_store_as_the_cpp() {
    let fixture = include_str!("qt_history_localstore.txt");
    let mut cases = 0;
    let mut failed = Vec::new();
    for line in fixture.lines() {
        let (input, want) = line.split_once('\t').unwrap();
        let input = String::from_utf8(unhex(input)).unwrap();
        let mut case = Case::new();
        for op in input.split('\u{1e}').filter(|s| !s.is_empty()) {
            let fields: Vec<&str> = op.split('\u{1f}').collect();
            case.run(&fields);
        }
        let got = hex(&Sha256::digest(case.out.as_bytes()));
        if got != want {
            failed.push(format!("case {cases}: {input:?}\n{}", case.out));
        }
        cases += 1;
    }
    assert!(cases >= 1000, "{cases} cases");
    assert!(
        failed.is_empty(),
        "{} of {cases} cases differ; the first:\n{}",
        failed.len(),
        failed[0]
    );
}
