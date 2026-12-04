//! Property tests of History (against a straightforward model of its policy: dedupe, throttle,
//! retention; several instances on one folder; clocks set back; prune) and of LocalStore (what is
//! set reads back, from memory, after a flush, and in a fresh store).

#[path = "hl/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use brulion_qtjson::{Value, value_eq};
use brulion_vault::{History, HistoryPolicy, LocalStore, MemFs, Stamps, VaultFs};
use common::TestClock;
use proptest::prelude::*;

const PATHS: [&str; 3] = ["a.md", "Dziennik/środa.md", "żółw.md"];
const CONTENTS: [&str; 4] = ["", "zażółć", "gęślą jaźń\r\n", "x"];
const REASONS: [&str; 6] = ["user", "system", "sync", "import", "external", "replace"];

#[derive(Debug, Clone)]
enum Op {
    Snapshot {
        instance: usize,
        path: usize,
        content: usize,
        reason: usize,
    },
    Advance(i64),
    Rename(usize, usize),
    Remove(usize),
    Prune(i32, i32, i32),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        6 => (0..2usize, 0..3usize, 0..4usize, 0..6usize).prop_map(|(instance, path, content, reason)| Op::Snapshot {
            instance,
            path,
            content,
            reason
        }),
        4 => prop_oneof![
            Just(1000i64),
            Just(60_000),
            Just(299_999),
            Just(300_000),
            Just(-86_400_000),
            Just(91 * 86_400_000)
        ]
        .prop_map(Op::Advance),
        1 => (0..3usize, 0..3usize).prop_map(|(a, b)| Op::Rename(a, b)),
        1 => (0..3usize).prop_map(Op::Remove),
        1 => (1..6i32, 1..100i32, 0..4i32).prop_map(|(m, d, k)| Op::Prune(m, d, k)),
    ]
}

#[derive(Debug, Clone)]
struct Model {
    content: String,
    reason: String,
    time: i64,
}

fn always_kept(reason: &str) -> bool {
    matches!(reason, "sync" | "import" | "external" | "replace")
}

fn retain(entries: &[Model], now: i64, max: i32, days: i32, keep: i32) -> Vec<Model> {
    let n = entries.len() as i64;
    entries
        .iter()
        .enumerate()
        .filter(|(i, e)| {
            let rank = n - 1 - *i as i64;
            rank < i64::from(keep)
                || (rank < i64::from(max) && now - e.time <= i64::from(days) * 86_400_000)
        })
        .map(|(_, e)| e.clone())
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn history_follows_its_policy(ops in proptest::collection::vec(op(), 1..60), coarse in any::<bool>()) {
        let fs = MemFs::new();
        if coarse {
            fs.set_stamps(Stamps::Coarse);
        }
        let dynfs: Arc<dyn VaultFs> = Arc::new(fs.clone());
        let clock = TestClock::at(2026, 10, 14, 9, 0);
        let policy = HistoryPolicy { max_per_path: 6, keep_at_least: 2, max_age_days: 30, ..HistoryPolicy::default() };
        let instances = [History::new(dynfs.clone(), clock.clone(), "/h"), History::new(dynfs.clone(), clock.clone(), "/h")];
        for h in &instances {
            h.set_policy(policy);
        }
        let mut model: BTreeMap<&str, Vec<Model>> = BTreeMap::new();
        for op in ops {
            match op {
                Op::Snapshot { instance, path, content, reason } => {
                    let (p, c, r) = (PATHS[path], CONTENTS[content], REASONS[reason]);
                    prop_assert!(instances[instance].snapshot(p, c, r));
                    let now = clock.now();
                    let entries = model.entry(p).or_default();
                    let skip = entries.last().is_some_and(|last| {
                        let age = now - last.time;
                        last.content == c
                            || (!always_kept(r) && !always_kept(&last.reason) && (0..300_000).contains(&age))
                    });
                    if !skip {
                        entries.push(Model { content: c.into(), reason: r.into(), time: now });
                        *entries = retain(entries, now, policy.max_per_path, policy.max_age_days, policy.keep_at_least);
                    }
                }
                Op::Advance(ms) => clock.advance(ms),
                Op::Rename(a, b) => {
                    prop_assert!(instances[0].rename(PATHS[a], PATHS[b]));
                    if a != b && model.get(PATHS[a]).is_some_and(|e| !e.is_empty()) {
                        let moving = model.remove(PATHS[a]).unwrap();
                        let target = model.entry(PATHS[b]).or_default();
                        target.extend(moving);
                        target.sort_by_key(|e| e.time);
                    }
                }
                Op::Remove(a) => {
                    prop_assert!(instances[1].remove(PATHS[a]));
                    model.remove(PATHS[a]);
                }
                Op::Prune(m, d, k) => {
                    let now = clock.now();
                    let mut removed = 0;
                    for entries in model.values_mut() {
                        let kept = retain(entries, now, m, d, k);
                        removed += entries.len() - kept.len();
                        *entries = kept;
                    }
                    prop_assert_eq!(instances[0].prune(m, d, k), removed as i32);
                }
            }
            for h in &instances {
                for p in PATHS {
                    let got: Vec<(String, String, i64)> = h
                        .list(p)
                        .iter()
                        .map(|e| (h.read(&e.id).unwrap(), e.reason.clone(), e.time_ms))
                        .collect();
                    let want: Vec<(String, String, i64)> = model
                        .get(p)
                        .map(|e| e.iter().rev().map(|m| (m.content.clone(), m.reason.clone(), m.time)).collect())
                        .unwrap_or_default();
                    prop_assert_eq!(got, want);
                }
            }
            let mut paths: Vec<String> = model.iter().filter(|(_, e)| !e.is_empty()).map(|(p, _)| p.to_string()).collect();
            brulion_vault::sort_paths(&mut paths);
            prop_assert_eq!(instances[1].paths(), paths);
        }
        // Every object belongs to an index entry (none dangling, none orphaned).
        let objects = fs.files_below("/h/objects");
        let listed: usize = PATHS.iter().map(|p| instances[0].list(p).len()).sum();
        prop_assert_eq!(objects.len(), listed);
    }

    #[test]
    fn local_store_reads_back(ops in proptest::collection::vec((0..6usize, 0..5usize, 0..4u8), 1..80)) {
        let fs = MemFs::new();
        let dynfs: Arc<dyn VaultFs> = Arc::new(fs.clone());
        let keys = ["a", "ui/Łódź", "sync/x.md", "😀", "\u{e000}", "trash/.trash/ż.md"];
        let values = [Value::Null, Value::Integer(-3), Value::Double(0.5), Value::from("gęś"), Value::Array(vec![Value::Bool(true)])];
        let mut store = LocalStore::new(dynfs.clone(), "/s/store.json");
        let mut model: BTreeMap<String, Value> = BTreeMap::new();
        for (k, v, what) in ops {
            match what {
                0 | 1 => {
                    store.set(keys[k], values[v].clone());
                    model.insert(keys[k].into(), values[v].clone());
                }
                2 => {
                    prop_assert_eq!(store.remove(keys[k]), model.remove(keys[k]).is_some());
                }
                _ => prop_assert!(store.flush()),
            }
            prop_assert_eq!(store.size(), model.len());
            for (key, value) in &model {
                prop_assert!(value_eq(&store.get(key), value));
            }
        }
        prop_assert!(store.flush());
        // The file holds exactly the keys, and a fresh store reads them back.
        let parsed = brulion_qtjson::parse(&fs.file("/s/store.json").unwrap_or_else(|| b"{}".to_vec())).unwrap();
        let object = parsed.as_object().unwrap();
        prop_assert_eq!(object.len(), model.len());
        let fresh = LocalStore::new(dynfs, "/s/store.json");
        let mut want: Vec<String> = model.keys().cloned().collect();
        brulion_vault::sort_paths(&mut want);
        prop_assert_eq!(fresh.keys(""), want);
        for (key, value) in &model {
            prop_assert!(value_eq(&fresh.get(key), value));
            prop_assert!(value_eq(object.value(key), value));
        }
    }
}
