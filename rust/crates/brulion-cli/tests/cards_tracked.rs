//! Integration tests for Obsidian Spaced Repetition (recall fork) `tracked_files.json`
//! overlay in `brulion-cli card due|stats|review`.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use brulion_qtjson::{Object, Value, parse};

struct TempVault {
    dir: PathBuf,
}

impl TempVault {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("brulion-cli-tracked-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp vault dir");
        Self { dir }
    }

    fn write(&self, rel: &str, text: &str) {
        let full = self.dir.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&full, text.as_bytes()).expect("write file");
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.dir.join(rel)).expect("read file")
    }

    fn cli(&self, args: &[&str]) -> Object {
        let out = Command::new(env!("CARGO_BIN_EXE_brulion-cli-rs"))
            .arg("--vault")
            .arg(&self.dir)
            .arg("--now")
            .arg("2026-12-14 12:00")
            .arg("--format")
            .arg("json")
            .env("HOME", &self.dir)
            .env("XDG_CONFIG_HOME", self.dir.join(".xdg-config"))
            .env("XDG_DATA_HOME", self.dir.join(".xdg-data"))
            .env("XDG_STATE_HOME", self.dir.join(".xdg-state"))
            .args(args)
            .output()
            .expect("run brulion-cli-rs");
        assert!(
            out.status.success(),
            "cli failed ({}): stdout={} stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let val = parse(&out.stdout).expect("parse json");
        val.as_object().expect("json object").clone()
    }
}

impl Drop for TempVault {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

const STORE: &str = r##"{
    "queues": {"queue": [7, 8], "repeatQueue": [], "cramQueue": []},
    "items": [
        {"nextReview": 0, "ID": 0, "fileIndex": 0, "itemType": "note", "deckName": "default", "timesReviewed": 0, "timesCorrect": 0, "errorStreak": 0, "data": {}},
        {"nextReview": 1798617600000, "ID": 7, "fileIndex": 0, "itemType": "card", "deckName": "fiszki/hiszpański", "timesReviewed": 4, "timesCorrect": 4, "errorStreak": 0,
         "data": {"dueAt": "2026-12-30T08:00:00.000Z", "stability": 20.5, "difficulty": 4.1, "state": 2, "scheduledDays": 20, "learningStep": 0, "reps": 4, "lapses": 0, "lastReviewAt": "2026-12-10T08:00:00.000Z", "cardId": "7", "scheduleStatus": "review"}},
        {"nextReview": 1796112000000, "ID": 8, "fileIndex": 0, "itemType": "card", "deckName": "fiszki/hiszpański", "timesReviewed": 2, "timesCorrect": 1, "errorStreak": 1,
         "data": {"dueAt": "2026-12-01T08:00:00.000Z", "stability": 2.5, "difficulty": 7.75, "state": 2, "scheduledDays": 3, "learningStep": 0, "reps": 2, "lapses": 1, "lastReviewAt": "2026-11-28T08:00:00.000Z", "cardId": "8", "scheduleStatus": "review", "własne": "zostaje"}}
    ],
    "trackedFiles": [
        {"path": "Nauka/Hiszpański — słówka.md", "items": {"file": 0}, "tags": ["#fiszki"], "cardItems": [
            {"lineNo": 2, "cardTextHash": "000000", "itemIds": [7]},
            {"lineNo": 77, "cardTextHash": "152d7c", "itemIds": [8]}
        ]}
    ],
    "reviewedCounts": {},
    "mtime": 1796000000000
}"##;

const SLOWKA: &str = "#fiszki/hiszpański\n\nel perro::pies\nel gato::kot\n";

#[test]
fn cli_card_due_stats_and_review_use_and_persist_tracked_files() {
    let vault = TempVault::new("persist");
    vault.write("Nauka/Hiszpański — słówka.md", SLOWKA);
    let store_rel = ".obsidian/plugins/obsidian-spaced-repetition-recall/tracked_files.json";
    vault.write(store_rel, STORE);

    let due = vault.cli(&["card", "due"]);
    let cards = due.value("result").get("cards").to_array();
    assert_eq!(cards.len(), 1, "only el gato is due: {due:?}");
    assert_eq!(cards[0].get("question").to_qstring(), "el gato");
    let id = cards[0].get("id").to_qstring();

    let stats = vault.cli(&["card", "stats"]);
    let sres = stats.value("result");
    assert_eq!(sres.get("total").to_integer(), 2);
    assert_eq!(sres.get("new").to_integer(), 0);
    assert_eq!(sres.get("due").to_integer(), 1);

    // Dry run must leave tracked_files.json untouched.
    let _dry = vault.cli(&["--dry-run", "card", "review", &id, "good"]);
    assert_eq!(vault.read(store_rel), STORE);

    // Real review updates only item 8 and preserves item 7, custom fields, and formatting.
    let _rev = vault.cli(&["card", "review", &id, "good"]);
    let after = vault.read(store_rel);
    assert_ne!(after, STORE);
    assert!(after.contains("\"własne\": \"zostaje\""), "{after}");
    assert!(
        after.contains("\"timesReviewed\": 3, \"timesCorrect\": 2, \"errorStreak\": 0"),
        "{after}"
    );
    assert!(after.contains("\"reps\": 3, \"lapses\": 1"), "{after}");
    assert!(
        after.ends_with("\"reviewedCounts\": {},\n    \"mtime\": 1796000000000\n}"),
        "{after}"
    );
    assert!(!after.contains("\"nextReview\": 1796112000000"));
    assert!(!vault.dir.join(format!("{store_rel}.brulion-tmp")).exists());

    let after_due = vault.cli(&["card", "due"]);
    assert!(
        after_due.value("result").get("cards").to_array().is_empty(),
        "reviewed card is no longer due"
    );
}

#[test]
fn cli_honors_custom_data_json_and_ignores_broken_tracked_store() {
    let vault = TempVault::new("custom");
    vault.write("Nauka/Hiszpański — słówka.md", SLOWKA);
    vault.write(
        ".obsidian/plugins/obsidian-spaced-repetition-recall/data.json",
        r#"{"settings": {"dataLocation": "In the folder specified below", "customFolder": "Powtórki/stan.json"}}"#,
    );
    vault.write("Powtórki/stan.json", STORE);

    let due = vault.cli(&["card", "due"]);
    assert_eq!(due.value("result").get("cards").to_array().len(), 1);

    // Broken store is ignored and never overwritten.
    let broken = "{\"items\": [";
    vault.write("Powtórki/stan.json", broken);
    let due2 = vault.cli(&["card", "due"]);
    let cards = due2.value("result").get("cards").to_array();
    assert_eq!(cards.len(), 2);
    let id = cards[0].get("id").to_qstring();
    let _rev = vault.cli(&["card", "review", &id, "easy"]);
    assert_eq!(vault.read("Powtórki/stan.json"), broken);
}

#[test]
fn cli_rejects_traversal_in_custom_tracked_folder() {
    let vault = TempVault::new("traversal");
    vault.write("Nauka/Hiszpański — słówka.md", SLOWKA);
    vault.write(
        ".obsidian/plugins/obsidian-spaced-repetition-recall/data.json",
        r#"{"settings": {"dataLocation": "In the folder specified below", "customFolder": "../escape.json"}}"#,
    );
    let due = vault.cli(&["card", "due"]);
    // Safely falls back and sees both new cards without crashing or traversing.
    let res: &Value = due.value("result");
    assert_eq!(res.get("cards").to_array().len(), 2);
}
