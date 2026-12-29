//! Regression tests for P1: Bases overwrite protection and stale-value conflict guards:
//! - `bases.save` with `onlyNew: true` refuses replacing an existing `.base` file across
//!   case variants, NFC/NFD diacritic spellings, and with/without `.base` suffix.
//! - `bases.save` with `expectedHash` refuses overwriting a `.base` file modified externally
//!   (`conflict`) or deleted externally (`not_found`), leaving disk contents intact.
//! - `bases.save` (row property mode) and `bases.saveCells` with `expectedValue` refuse stale
//!   expected values (`conflict`) while saving valid non-stale edits in the same batch,
//!   including Polish diacritics (`ąćęłńóśźż`) and undo/redo flows.

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use serde_json::json;

const ORIGINAL_BASE_YAML: &str = "\
filters:
  and:
    - file.hasTag(\"książka\")
views:
  - type: table
    name: Książki
    order:
      - file.name
      - note.status
";

const DEFAULT_NEW_BASE_YAML: &str = "\
views:
  - type: table
    name: Table
    order:
      - file.name
      - note.status
      - file.tags
  - type: kanban
    name: Board
    groupBy: status
  - type: cards
    name: Cards
";

const EXTERNAL_BASE_YAML: &str = "\
filters:
  and:
    - file.hasTag(\"książka\")
    - note.rating >= 4
views:
  - type: table
    name: Zmieniona z zewnątrz
    order:
      - file.name
      - note.status
      - note.rating
";

fn seeded_shell() -> (AppShell, MemFs) {
    let mem = MemFs::new();
    mem.mkdir_p("/vault");
    mem.write_file("/vault/Książki.base", ORIGINAL_BASE_YAML.as_bytes(), None);
    mem.write_file(
        "/vault/Wiedźmin.md",
        b"---\ntags: [ksi\xc4\x85\xc5\xbcka]\nstatus: Do przeczytania\nauthor: Sapkowski\n---\n# Wied\xc5\xbamin\n\nTre\xc5\x9b\xc4\x87: \xc4\x85\xc4\x87\xc4\x99\xc5\x82\xc5\x84\xc3\xb3\xc5\x9b\xc5\xba\xc5\xbc\n",
        None,
    );
    mem.write_file(
        "/vault/Lalka.md",
        b"---\ntags: [ksi\xc4\x85\xc5\xbcka]\nstatus: Czytam\nauthor: Prus\n---\n# Lalka\n",
        None,
    );

    let clock = Arc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 24).at(12, 0, 0, 0),
        1_766_577_600_000,
    ));
    let config = ShellConfig {
        platform: PlatformKind::Web,
        language: UiLanguage::Pl,
        vault_path: Some("/vault".to_string()),
        ..ShellConfig::default()
    };
    let shell = AppShell::new(Arc::new(mem.clone()), clock, config);
    (shell, mem)
}

#[test]
fn new_base_refuses_existing_variants_and_preserves_original_file() {
    let (mut shell, mem) = seeded_shell();

    // Without .base suffix, exact case
    let err1 = shell
        .handle_rpc(
            "bases.save",
            json!({
                "path": "Książki",
                "yaml": DEFAULT_NEW_BASE_YAML,
                "onlyNew": true
            }),
        )
        .expect_err("must refuse overwriting Książki.base via 'Książki'");
    assert_eq!(err1.code, "exists");

    // Different letter case, with .base suffix
    let err2 = shell
        .handle_rpc(
            "bases.save",
            json!({
                "path": "KSIĄŻKI.base",
                "yaml": DEFAULT_NEW_BASE_YAML,
                "onlyNew": true
            }),
        )
        .expect_err("must refuse case-variant existing base");
    assert_eq!(err2.code, "exists");

    // NFD diacritics spelling ("Ksia\u{0328}z\u{0307}ki") without .base suffix
    let nfd_name = "Ksia\u{0328}z\u{0307}ki";
    let err3 = shell
        .handle_rpc(
            "bases.save",
            json!({
                "path": nfd_name,
                "yaml": DEFAULT_NEW_BASE_YAML,
                "onlyNew": true
            }),
        )
        .expect_err("must refuse NFD-variant existing base");
    assert_eq!(err3.code, "exists");

    // Original file must remain byte-for-byte untouched.
    let on_disk = String::from_utf8(mem.file("/vault/Książki.base").unwrap()).unwrap();
    assert_eq!(on_disk, ORIGINAL_BASE_YAML);
}

#[test]
fn saving_yaml_refuses_externally_modified_or_deleted_base() {
    let (mut shell, mem) = seeded_shell();

    let eval = shell
        .handle_rpc("bases.evaluate", json!({ "path": "Książki.base" }))
        .unwrap();
    let initial_hash = eval["hash"]
        .as_str()
        .expect("bases.evaluate from disk must return content hash")
        .to_string();

    // External sync modifies Książki.base
    mem.write_file("/vault/Książki.base", EXTERNAL_BASE_YAML.as_bytes(), None);

    let err_conflict = shell
        .handle_rpc(
            "bases.save",
            json!({
                "path": "Książki.base",
                "yaml": DEFAULT_NEW_BASE_YAML,
                "expectedHash": initial_hash
            }),
        )
        .expect_err("must refuse overwriting externally changed base YAML");
    assert_eq!(err_conflict.code, "conflict");

    // External version must stay intact on disk.
    let on_disk = String::from_utf8(mem.file("/vault/Książki.base").unwrap()).unwrap();
    assert_eq!(on_disk, EXTERNAL_BASE_YAML);

    // Re-evaluate picks up the external hash and saving with fresh hash succeeds.
    let eval_fresh = shell
        .handle_rpc("bases.evaluate", json!({ "path": "Książki.base" }))
        .unwrap();
    let saved = shell
        .handle_rpc(
            "bases.save",
            json!({
                "path": "Książki.base",
                "yaml": ORIGINAL_BASE_YAML,
                "expectedHash": eval_fresh["hash"]
            }),
        )
        .unwrap();
    assert_eq!(saved["ok"], json!(true));
    let fresh_saved_hash = saved["hash"]
        .as_str()
        .expect("bases.save for a .base file must return updated hash")
        .to_string();

    // External program deletes Książki.base
    let _ = mem.remove_file("/vault/Książki.base");

    let err_deleted = shell
        .handle_rpc(
            "bases.save",
            json!({
                "path": "Książki.base",
                "yaml": DEFAULT_NEW_BASE_YAML,
                "expectedHash": fresh_saved_hash
            }),
        )
        .expect_err("must refuse saving YAML over a base file that was deleted externally");
    assert_eq!(err_deleted.code, "not_found");
    assert!(mem.file("/vault/Książki.base").is_none());
}

#[test]
fn save_cells_and_single_row_edit_refuse_stale_expected_values() {
    let (mut shell, mem) = seeded_shell();

    // External sync updates Wiedźmin.md status while user still sees "Do przeczytania"
    let updated_wiedzmin =
        "---\ntags: [książka]\nstatus: Przeczytana — sync\nauthor: Sapkowski\n---\n# Wiedźmin\n";
    mem.write_file("/vault/Wiedźmin.md", updated_wiedzmin.as_bytes(), None);

    // Single-row bases.save with stale expectedValue must be refused with conflict.
    let single_err = shell
        .handle_rpc(
            "bases.save",
            json!({
                "rowPageId": "Wiedźmin.md",
                "property": "status",
                "value": "Porzucona",
                "expectedValue": "Do przeczytania"
            }),
        )
        .expect_err("single-cell bases.save must reject stale expectedValue");
    assert_eq!(single_err.code, "conflict");

    // Batch bases.saveCells: stale Wiedźmin status refused with code="conflict",
    // while non-stale Lalka status edit in the same batch succeeds.
    let batch = shell
        .handle_rpc(
            "bases.saveCells",
            json!({
                "cells": [
                    {
                        "rowPageId": "Wiedźmin.md",
                        "property": "note.status",
                        "value": "Moja edycja — żółć",
                        "expectedValue": "Do przeczytania"
                    },
                    {
                        "rowPageId": "Lalka.md",
                        "property": "note.status",
                        "value": "Przeczytana — ąćęłńóśźż",
                        "expectedValue": "Czytam"
                    }
                ]
            }),
        )
        .unwrap();
    assert_eq!(batch["ok"], json!(false));
    assert_eq!(batch["savedCount"], json!(1));
    assert_eq!(batch["refusedCount"], json!(1));
    assert_eq!(batch["modifiedPages"], json!(1));
    assert_eq!(batch["results"][0]["ok"], json!(false));
    assert_eq!(batch["results"][0]["code"], json!("conflict"));
    assert_eq!(batch["results"][1]["ok"], json!(true));

    let wiedzmin_on_disk = String::from_utf8(mem.file("/vault/Wiedźmin.md").unwrap()).unwrap();
    assert!(wiedzmin_on_disk.contains("status: Przeczytana — sync"));
    assert!(!wiedzmin_on_disk.contains("Moja edycja"));

    let lalka_on_disk = String::from_utf8(mem.file("/vault/Lalka.md").unwrap()).unwrap();
    assert!(lalka_on_disk.contains("status: Przeczytana — ąćęłńóśźż"));

    // Undo guard: sync modifies Lalka.md after our edit; undo with expectedValue="Przeczytana — ąćęłńóśźż"
    // must be refused instead of clobbering the synced value.
    let synced_lalka = "---\ntags: [książka]\nstatus: Wypożyczona\nauthor: Prus\n---\n# Lalka\n";
    mem.write_file("/vault/Lalka.md", synced_lalka.as_bytes(), None);

    let undo_batch = shell
        .handle_rpc(
            "bases.saveCells",
            json!({
                "cells": [
                    {
                        "rowPageId": "Lalka.md",
                        "property": "note.status",
                        "value": "Czytam",
                        "expectedValue": "Przeczytana — ąćęłńóśźż"
                    }
                ]
            }),
        )
        .unwrap();
    assert_eq!(undo_batch["ok"], json!(false));
    assert_eq!(undo_batch["results"][0]["code"], json!("conflict"));
    let lalka_after_undo = String::from_utf8(mem.file("/vault/Lalka.md").unwrap()).unwrap();
    assert!(lalka_after_undo.contains("status: Wypożyczona"));
}
