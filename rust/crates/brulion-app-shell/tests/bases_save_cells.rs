//! Batch multi-cell Bases writes (`bases.saveCells`):
//! - Groups multiple cell edits targeting the same note and writes each affected note once.
//! - Emits a single `ShellEvent::VaultChanged` event per batch (zero when nothing changed).
//! - Returns refused cells cleanly (missing page, invalid typed value, empty key/path, encrypted
//!   note) without losing valid edits in the same batch or on the same note.
//! - Preserves Polish diacritics (`ąćęłńóśźż`), CRLF line endings, untouched body bytes, and keeps
//!   both `VaultIndex` and open editor sessions synchronized.

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::{Arc, Mutex};

use brulion_app_shell::{
    AppShell, BasesEvaluateResult, BasesSaveCellsResult, EditorStateResult, PageDetail,
    PlatformKind, ShellConfig, ShellEvent, UiLanguage, VaultChangeReason,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{CreateError, FsWriter, MemFs, Meta, Replaced, VaultFs};
use serde_json::json;

/// `VaultFs` wrapper around `MemFs` that counts actual file commits (`replace` / `rename` /
/// `create_truncate`) per target path so tests prove each note is written at most once per batch.
struct WriteCountingFs {
    inner: MemFs,
    writes: Mutex<BTreeMap<String, usize>>,
}

impl WriteCountingFs {
    fn new(inner: MemFs) -> Self {
        Self {
            inner,
            writes: Mutex::new(BTreeMap::new()),
        }
    }

    fn record_write(&self, path: &str) {
        *self
            .writes
            .lock()
            .unwrap()
            .entry(path.to_owned())
            .or_default() += 1;
    }

    fn reset_writes(&self) {
        self.writes.lock().unwrap().clear();
    }

    fn note_write_count(&self, abs_path: &str) -> usize {
        self.writes
            .lock()
            .unwrap()
            .get(abs_path)
            .copied()
            .unwrap_or(0)
    }
}

impl VaultFs for WriteCountingFs {
    fn metadata(&self, path: &str) -> Option<Meta> {
        self.inner.metadata(path)
    }
    fn canonical_path(&self, path: &str) -> Option<String> {
        self.inner.canonical_path(path)
    }
    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
        self.inner.read_dir(path)
    }
    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        self.inner.read(path, limit)
    }
    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        self.inner.open_read(path)
    }
    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
        self.inner.create_new(path)
    }
    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
        let w = self.inner.create_truncate(path)?;
        self.record_write(path);
        Ok(w)
    }
    fn sync_file(&self, path: &str) -> Result<(), String> {
        self.inner.sync_file(path)
    }
    fn copy_permissions(&self, from: &str, to: &str) {
        self.inner.copy_permissions(from, to);
    }
    fn rename(&self, from: &str, to: &str) -> bool {
        let ok = self.inner.rename(from, to);
        if ok {
            self.record_write(to);
        }
        ok
    }
    fn replace(&self, from: &str, to: &str) -> Replaced {
        let res = self.inner.replace(from, to);
        if matches!(res, Replaced::Done) {
            self.record_write(to);
        }
        res
    }
    fn remove_file(&self, path: &str) -> bool {
        self.inner.remove_file(path)
    }
    fn remove_dir(&self, path: &str) -> bool {
        self.inner.remove_dir(path)
    }
    fn remove_dir_all(&self, path: &str) -> bool {
        self.inner.remove_dir_all(path)
    }
    fn create_dir(&self, path: &str) -> bool {
        self.inner.create_dir(path)
    }
    fn create_dir_all(&self, path: &str) -> bool {
        self.inner.create_dir_all(path)
    }
    fn storage_id(&self, path: &str) -> String {
        self.inner.storage_id(path)
    }
    fn syncs(&self) -> bool {
        self.inner.syncs()
    }
    fn monotonic_ns(&self) -> u64 {
        self.inner.monotonic_ns()
    }
    fn sleep_ms(&self, ms: u64) {
        self.inner.sleep_ms(ms);
    }
}

fn make_clock() -> Arc<FixedClock> {
    let dt = jiff::civil::date(2026, 12, 15).at(10, 30, 0, 0);
    Arc::new(FixedClock::new(dt, 1_797_327_000_000))
}

fn seeded_batch_shell() -> (AppShell, MemFs, Arc<WriteCountingFs>) {
    let mem = MemFs::new();
    mem.mkdir_p("/vault/Projekty");
    mem.mkdir_p("/vault/Tajne");
    mem.write_file(
        "/vault/Projekty/Żółć.md",
        concat!(
            "---\n",
            "status: todo\n",
            "priority: niski\n",
            "budget: 1500\n",
            "owner: Zażółć\n",
            "tags:\n",
            "  - projekt\n",
            "---\n",
            "- Treść notatki z polskimi znakami: ąćęłńóśźż.\n",
        )
        .as_bytes(),
        None,
    );
    mem.write_file(
        "/vault/Projekty/Ćma.md",
        concat!(
            "---\n",
            "status: aktywny\n",
            "priority: średni\n",
            "budget: 800\n",
            "tags:\n",
            "  - projekt\n",
            "---\n",
            "- Druga notatka o ćmie i źródle.\n",
        )
        .as_bytes(),
        None,
    );
    mem.write_file(
        "/vault/Projekty/Źrebię.md",
        concat!(
            "---\n",
            "status: wstrzymane\n",
            "budget: 400\n",
            "tags:\n",
            "  - projekt\n",
            "---\n",
            "- Nietknięta notatka.\n",
        )
        .as_bytes(),
        None,
    );
    mem.write_file(
        "/vault/Projekty/CRLF.md",
        b"---\r\nstatus: szkic\r\npriority: niski\r\n---\r\n- Linia z CRLF: \xc4\x85\xc4\x87\xc4\x99\xc5\x82\xc5\x84\xc3\xb3\xc5\x9b\xc5\xba\xc5\xbc\r\n",
        None,
    );
    mem.write_file(
        "/vault/Tajne/Sekret.mdenc",
        b"BRL1:encrypted-ciphertext-must-stay-untouched",
        None,
    );
    mem.write_file(
        "/vault/Projekty.base",
        concat!(
            "filters:\n",
            "  and:\n",
            "    - file.hasTag(\"projekt\")\n",
            "views:\n",
            "  - type: table\n",
            "    name: Tabela\n",
            "    order:\n",
            "      - file.name\n",
            "      - note.status\n",
            "      - note.priority\n",
            "      - note.budget\n",
        )
        .as_bytes(),
        None,
    );

    let counting = Arc::new(WriteCountingFs::new(mem.clone()));
    let config = ShellConfig {
        platform: PlatformKind::Web,
        language: UiLanguage::Pl,
        vault_path: Some("/vault".to_string()),
        ..ShellConfig::default()
    };
    let mut shell = AppShell::new(counting.clone(), make_clock(), config);
    // Drain bootstrap events and reset counters before assertions.
    let _ = shell.drain_events();
    counting.reset_writes();
    (shell, mem, counting)
}

#[test]
fn batch_groups_multiple_cells_per_note_writes_once_and_emits_single_vault_changed() {
    let (mut shell, _mem, counting) = seeded_batch_shell();

    // Interleave 3 edits on Projekty/Żółć.md (including a ./ non-normalized alias and a clear)
    // with 2 edits on Projekty/Ćma.md in one bases.saveCells batch.
    let resp = shell
        .handle_rpc(
            "bases.saveCells",
            json!({
                "cells": [
                    {
                        "rowPageId": "Projekty/Żółć.md",
                        "property": "note.status",
                        "value": "W trakcie — żółć",
                        "valueType": "text"
                    },
                    {
                        "rowPageId": "Projekty/Ćma.md",
                        "property": "status",
                        "value": "Gotowe — ąćęłńóśźż",
                        "valueType": "text"
                    },
                    {
                        "rowPageId": "./Projekty/Żółć.md",
                        "property": "priority",
                        "value": "Wysoki źrebię",
                        "valueType": "text"
                    },
                    {
                        "rowPageId": "Projekty/Ćma.md",
                        "property": "note.budget",
                        "value": "2450",
                        "valueType": "number"
                    },
                    {
                        "rowPageId": "Projekty/Żółć.md",
                        "property": "owner",
                        "value": "",
                        "valueType": "text"
                    }
                ]
            }),
        )
        .expect("bases.saveCells must succeed");

    assert_eq!(resp["ok"], json!(true));
    assert_eq!(resp["savedCount"], json!(5));
    assert_eq!(resp["refusedCount"], json!(0));
    assert_eq!(resp["modifiedPages"], json!(2));
    let results = resp["results"].as_array().expect("results array");
    assert_eq!(results.len(), 5);
    for (idx, item) in results.iter().enumerate() {
        assert_eq!(item["index"], json!(idx));
        assert_eq!(item["ok"], json!(true));
        assert!(item.get("error").is_none());
    }
    let typed: BasesSaveCellsResult = serde_json::from_value(resp).expect("typed result");
    assert!(typed.ok);
    assert_eq!(typed.saved_count, 5);
    assert_eq!(typed.refused_count, 0);
    assert_eq!(typed.modified_pages, 2);

    // Each affected note was committed to disk exactly once; untouched notes had 0 writes.
    assert_eq!(counting.note_write_count("/vault/Projekty/Żółć.md"), 1);
    assert_eq!(counting.note_write_count("/vault/Projekty/Ćma.md"), 1);
    assert_eq!(counting.note_write_count("/vault/Projekty/Źrebię.md"), 0);

    // Exactly one VaultChanged(Pages) event for the entire 5-cell batch.
    let events = shell.drain_events();
    let vault_changed: Vec<&ShellEvent> = events
        .iter()
        .filter(|ev| {
            matches!(
                ev,
                ShellEvent::VaultChanged {
                    reason: VaultChangeReason::Pages,
                    ..
                }
            )
        })
        .collect();
    assert_eq!(
        vault_changed.len(),
        1,
        "expected exactly 1 VaultChanged event, got {events:?}"
    );

    // Verify note contents (including Polish diacritics, cleared owner, untouched body).
    let zolc: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Projekty/Żółć.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(zolc.content.contains("status: W trakcie — żółć"));
    assert!(zolc.content.contains("priority: Wysoki źrebię"));
    assert!(zolc.content.contains("budget: 1500"));
    assert!(!zolc.content.contains("owner:"));
    assert!(
        zolc.content
            .contains("- Treść notatki z polskimi znakami: ąćęłńóśźż.\n")
    );

    let cma: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Projekty/Ćma.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(cma.content.contains("status: Gotowe — ąćęłńóśźż"));
    assert!(cma.content.contains("budget: 2450"));
    assert!(cma.content.contains("- Druga notatka o ćmie i źródle.\n"));

    // VaultIndex was synced once: bases.evaluate immediately sees the updated values.
    let eval: BasesEvaluateResult = serde_json::from_value(
        shell
            .handle_rpc("bases.evaluate", json!({ "path": "Projekty.base" }))
            .unwrap(),
    )
    .unwrap();
    let zolc_row = eval
        .result
        .rows
        .iter()
        .find(|r| r.path == "Projekty/Żółć.md")
        .expect("Żółć row");
    assert_eq!(zolc_row.cells[1].text, "W trakcie — żółć");
    assert_eq!(zolc_row.cells[2].text, "Wysoki źrebię");

    let cma_row = eval
        .result
        .rows
        .iter()
        .find(|r| r.path == "Projekty/Ćma.md")
        .expect("Ćma row");
    assert_eq!(cma_row.cells[1].text, "Gotowe — ąćęłńóśźż");
    assert_eq!(cma_row.cells[3].text, "2450");
}

#[test]
fn batch_returns_refused_cells_cleanly_while_saving_valid_cells() {
    let (mut shell, mem, counting) = seeded_batch_shell();

    let resp = shell
        .handle_rpc(
            "bases.saveCells",
            json!({
                "cells": [
                    {
                        "rowPageId": "Projekty/Żółć.md",
                        "property": "status",
                        "value": "Gotowe — żółć"
                    },
                    {
                        "rowPageId": "Projekty/Żółć.md",
                        "property": "budget",
                        "value": "nie-liczba",
                        "valueType": "number"
                    },
                    {
                        "rowPageId": "Projekty/Brak.md",
                        "property": "status",
                        "value": "Nowy"
                    },
                    {
                        "rowPageId": "Projekty/Ćma.md",
                        "property": "note.",
                        "value": "Pusty klucz"
                    },
                    {
                        "rowPageId": "Projekty/Żółć.md",
                        "property": "priority",
                        "value": "Krytyczny"
                    },
                    {
                        "rowPageId": "Tajne/Sekret.mdenc",
                        "property": "status",
                        "value": "Jawny"
                    }
                ]
            }),
        )
        .expect("bases.saveCells must return partial results cleanly");

    assert_eq!(resp["ok"], json!(false));
    assert_eq!(resp["savedCount"], json!(2));
    assert_eq!(resp["refusedCount"], json!(4));
    assert_eq!(resp["modifiedPages"], json!(1));

    let results = resp["results"].as_array().expect("results array");
    assert_eq!(results.len(), 6);
    assert_eq!(results[0]["ok"], json!(true));
    assert_eq!(results[1]["ok"], json!(false));
    assert!(
        results[1]["error"].as_str().is_some_and(|e| !e.is_empty()),
        "refused invalid number must carry error: {:?}",
        results[1]
    );
    assert_eq!(results[2]["ok"], json!(false));
    assert!(
        results[2]["error"]
            .as_str()
            .is_some_and(|e| e.contains("Projekty/Brak.md")),
        "missing page refusal must name page: {:?}",
        results[2]
    );
    assert_eq!(results[3]["ok"], json!(false));
    assert_eq!(results[4]["ok"], json!(true));
    assert_eq!(results[5]["ok"], json!(false));

    // Only Projekty/Żółć.md was written — once — with both valid edits applied and budget intact.
    assert_eq!(counting.note_write_count("/vault/Projekty/Żółć.md"), 1);
    assert_eq!(counting.note_write_count("/vault/Projekty/Ćma.md"), 0);
    assert_eq!(counting.note_write_count("/vault/Tajne/Sekret.mdenc"), 0);

    let zolc = String::from_utf8(mem.file("/vault/Projekty/Żółć.md").unwrap()).unwrap();
    assert!(zolc.contains("status: Gotowe — żółć"));
    assert!(zolc.contains("priority: Krytyczny"));
    assert!(zolc.contains("budget: 1500"));

    let secret = mem.file("/vault/Tajne/Sekret.mdenc").unwrap();
    assert_eq!(secret, b"BRL1:encrypted-ciphertext-must-stay-untouched");

    let events = shell.drain_events();
    assert_eq!(
        events
            .iter()
            .filter(|ev| matches!(ev, ShellEvent::VaultChanged { .. }))
            .count(),
        1
    );
}

#[test]
fn batch_with_no_modifications_writes_nothing_and_emits_no_vault_changed() {
    let (mut shell, _mem, counting) = seeded_batch_shell();

    // 1. Empty batch
    let empty = shell
        .handle_rpc("bases.saveCells", json!({ "cells": [] }))
        .unwrap();
    assert_eq!(empty["ok"], json!(true));
    assert_eq!(empty["savedCount"], json!(0));
    assert_eq!(empty["refusedCount"], json!(0));
    assert_eq!(empty["modifiedPages"], json!(0));
    assert!(shell.drain_events().is_empty());

    // 2. All-refused batch
    let refused = shell
        .handle_rpc(
            "bases.saveCells",
            json!({
                "cells": [
                    { "rowPageId": "NieMaTakiej.md", "property": "status", "value": "X" },
                    { "rowPageId": "", "property": "status", "value": "Y" }
                ]
            }),
        )
        .unwrap();
    assert_eq!(refused["ok"], json!(false));
    assert_eq!(refused["savedCount"], json!(0));
    assert_eq!(refused["refusedCount"], json!(2));
    assert_eq!(refused["modifiedPages"], json!(0));
    assert!(shell.drain_events().is_empty());

    // 3. No-op edit (writing the exact existing value)
    let noop = shell
        .handle_rpc(
            "bases.saveCells",
            json!({
                "cells": [
                    { "rowPageId": "Projekty/Żółć.md", "property": "status", "value": "todo" }
                ]
            }),
        )
        .unwrap();
    assert_eq!(noop["ok"], json!(true));
    assert_eq!(noop["savedCount"], json!(1));
    assert_eq!(noop["refusedCount"], json!(0));
    assert_eq!(noop["modifiedPages"], json!(0));
    assert_eq!(counting.note_write_count("/vault/Projekty/Żółć.md"), 0);
    assert!(shell.drain_events().is_empty());
}

#[test]
fn batch_preserves_crlf_line_endings_and_syncs_open_editor_session() {
    let (mut shell, mem, counting) = seeded_batch_shell();

    shell
        .handle_rpc("editor.open", json!({ "pageId": "Projekty/CRLF.md" }))
        .unwrap();
    let _ = shell.drain_events();
    counting.reset_writes();

    let resp = shell
        .handle_rpc(
            "bases.saveCells",
            json!({
                "cells": [
                    { "rowPageId": "Projekty/CRLF.md", "property": "status", "value": "gotowe" },
                    { "rowPageId": "Projekty/CRLF.md", "property": "priority", "value": "wysoki" }
                ]
            }),
        )
        .unwrap();
    assert_eq!(resp["ok"], json!(true));
    assert_eq!(resp["modifiedPages"], json!(1));
    assert_eq!(counting.note_write_count("/vault/Projekty/CRLF.md"), 1);

    let raw = String::from_utf8(mem.file("/vault/Projekty/CRLF.md").unwrap()).unwrap();
    assert!(raw.contains("status: gotowe\r\n"));
    assert!(raw.contains("priority: wysoki\r\n"));
    assert!(raw.contains("- Linia z CRLF: ąćęłńóśźż\r\n"));

    let blocks: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.blocks", json!({ "pageId": "Projekty/CRLF.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(blocks.source.contains("status: gotowe"));
    assert!(blocks.source.contains("priority: wysoki"));
}
