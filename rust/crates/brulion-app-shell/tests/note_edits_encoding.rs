//! Every RPC that rewrites a note — `editor.open` (switching the mode), `editor.command`,
//! `page.append`, `page.write`, `tasks.update`, `tasks.toggle`, `tasks.add`, `bases.saveCells`,
//! `page.merge`, `page.extract`, `page.linkMention`, `tags.rename` — reads it first. The vault's
//! text read decodes lossily, so a note that is not UTF-8 (Windows-1250 here) would be written
//! back with U+FFFD in place of its letters: such a note must stay byte for byte as it is (the
//! call is refused, or `tags.rename` passes it by). A note that is there and cannot be read is
//! never taken for an empty one, and a UTF-8 note keeps its BOM, its CRLF and its letters.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, RpcError, ShellConfig};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const PAGE: &str = "Żółw.md";
const NOTE: &str = "/vault/Żółw.md";
const TODAY: &str = "journals/2026-12-17.md";

/// "status:: open", "- [ ] Żółw Cel #stary" and "- koniec", in Windows-1250.
const CP1250: &[u8] = b"status:: open\r\n- [ ] \xaf\xf3\xb3w Cel #stary\r\n- koniec\r\n";

/// The same note in UTF-8, with a BOM, CRLF and every Polish letter.
const UTF8: &str = "\u{feff}status:: open\r\n- [ ] Żółw Cel #stary\r\n- koniec ąćęłńóśźż\r\n";

/// A shell over a notebook holding `files`, on Thursday 2026-12-17 at 09:00 UTC.
fn shell_with(files: &[(&str, &[u8])]) -> (MemFs, AppShell) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    for (path, bytes) in files {
        assert!(fs.write_file(path, bytes, None), "{path}");
    }
    let now = date(2026, 12, 17).at(9, 0, 0, 0);
    let utc_ms = TimeZone::UTC
        .to_ambiguous_zoned_datetime(now)
        .compatible()
        .expect("zoned utc")
        .timestamp()
        .as_millisecond();
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::new(FixedClock::new(now, utc_ms)),
        ShellConfig {
            platform: PlatformKind::Linux,
            vault_path: Some("/vault".to_owned()),
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    (fs, shell)
}

/// Every call that changes [`PAGE`] (the second note it needs is `Cel.md`), by name.
fn edits() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "editor.command",
            "editor.command",
            json!({ "pageId": PAGE, "command": { "type": "appendBlock", "text": "Nowy" } }),
        ),
        (
            "page.append",
            "page.append",
            json!({ "pageId": PAGE, "text": "Nowy" }),
        ),
        (
            "page.write",
            "page.write",
            json!({ "pageId": PAGE, "content": "status:: open\n- [ ] \u{fffd}\u{fffd}\u{fffd}w\n" }),
        ),
        (
            "tasks.update",
            "tasks.update",
            json!({ "taskId": format!("{PAGE}#L1"), "priority": "high" }),
        ),
        (
            "tasks.toggle",
            "tasks.toggle",
            json!({ "taskId": format!("{PAGE}#L1"), "done": true }),
        ),
        (
            "tasks.add",
            "tasks.add",
            json!({ "text": "Nowe zadanie", "pageId": PAGE }),
        ),
        (
            "page.merge (source)",
            "page.merge",
            json!({ "sourcePageId": PAGE, "targetPageId": "Cel.md", "deleteSource": true }),
        ),
        (
            "page.merge (target)",
            "page.merge",
            json!({ "sourcePageId": "Cel.md", "targetPageId": PAGE, "deleteSource": true }),
        ),
        (
            "page.extract",
            "page.extract",
            json!({ "sourcePageId": PAGE, "title": "Wyciąg", "selection": "- koniec" }),
        ),
        (
            "page.linkMention",
            "page.linkMention",
            json!({ "sourcePageId": PAGE, "targetPageId": "Cel.md" }),
        ),
    ]
}

const CEL: &[u8] = "- Cel jest tutaj, zażółć\n".as_bytes();

#[test]
fn every_edit_leaves_a_note_that_is_not_utf8_alone() {
    let mut wrong = Vec::new();
    for (name, method, params) in edits() {
        let (fs, mut shell) = shell_with(&[(NOTE, CP1250), ("/vault/Cel.md", CEL)]);

        let result = shell.handle_rpc(method, params);

        if fs.file(NOTE).as_deref() != Some(CP1250) {
            wrong.push(format!("{name}: the note was rewritten"));
        }
        if fs.file("/vault/Cel.md").as_deref() != Some(CEL) {
            wrong.push(format!("{name}: Cel.md was rewritten"));
        }
        if fs.file("/vault/Wyciąg.md").is_some() {
            wrong.push(format!("{name}: a page was extracted"));
        }
        match result {
            Ok(value) => wrong.push(format!("{name}: not refused: {value}")),
            Err(error) if error.code != "invalid_params" || !error.message.contains("UTF-8") => {
                wrong.push(format!("{name}: {error:?}"));
            }
            Err(_) => {}
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// `page.write` with the text `page.read` gave (lossy) and as its base.
#[test]
fn page_write_from_page_read_does_not_save_replacement_characters() {
    let (fs, mut shell) = shell_with(&[(NOTE, CP1250)]);
    let read = shell
        .handle_rpc("page.read", json!({ "pageId": PAGE }))
        .expect("a note that is not UTF-8 is still shown");
    let shown = read["content"].as_str().expect("content").to_owned();
    assert!(shown.contains('\u{fffd}'), "{shown:?}");

    let plain = shell.handle_rpc(
        "page.write",
        json!({ "pageId": PAGE, "content": format!("{shown}- nowe\r\n") }),
    );
    let based = shell.handle_rpc(
        "page.write",
        json!({ "pageId": PAGE, "content": format!("{shown}- nowe\r\n"), "baseContent": shown }),
    );

    assert_eq!(fs.file(NOTE).as_deref(), Some(CP1250));
    for result in [plain, based] {
        let error = result.expect_err("refused");
        assert_eq!(error.code, "invalid_params", "{error:?}");
    }
}

/// Switching the mode writes the note (`mode::`); asking for the mode it has writes nothing and
/// still opens it.
#[test]
fn editor_open_does_not_switch_the_mode_of_a_note_that_is_not_utf8() {
    let (fs, mut shell) = shell_with(&[(NOTE, CP1250)]);
    let mut refused = 0;
    for mode in ["outline", "document"] {
        match shell.handle_rpc("editor.open", json!({ "pageId": PAGE, "mode": mode })) {
            Ok(value) => assert_eq!(value["mode"], mode, "{value}"),
            Err(error) => {
                assert_eq!(error.code, "invalid_params", "{error:?}");
                refused += 1;
            }
        }
        assert_eq!(fs.file(NOTE).as_deref(), Some(CP1250), "{mode}");
    }
    assert_eq!(refused, 1, "the switch to the other mode is refused");
    let opened = shell
        .handle_rpc("editor.open", json!({ "pageId": PAGE }))
        .expect("opened without a mode");
    assert!(opened["source"].as_str().unwrap().contains("koniec"));
    assert_eq!(fs.file(NOTE).as_deref(), Some(CP1250));
}

#[test]
fn reading_a_note_that_is_not_utf8_still_works() {
    let (fs, mut shell) = shell_with(&[(NOTE, CP1250)]);

    let read = shell
        .handle_rpc("page.read", json!({ "pageId": PAGE }))
        .expect("page.read");
    let blocks = shell
        .handle_rpc("editor.blocks", json!({ "pageId": PAGE }))
        .expect("editor.blocks");

    assert!(read["content"].as_str().unwrap().contains("Cel #stary"));
    assert!(blocks["source"].as_str().unwrap().contains("koniec"));
    assert!(!blocks["blocks"].as_array().unwrap().is_empty());
    assert_eq!(fs.file(NOTE).as_deref(), Some(CP1250));
}

#[test]
fn bases_save_cells_refuses_the_cells_of_a_note_that_is_not_utf8() {
    let (fs, mut shell) = shell_with(&[(NOTE, CP1250), ("/vault/Cel.md", CEL)]);

    let result = shell
        .handle_rpc(
            "bases.saveCells",
            json!({ "cells": [
                { "rowPageId": PAGE, "property": "status", "value": "done", "valueType": "text" },
                { "rowPageId": "Cel.md", "property": "status", "value": "gotowe", "valueType": "text" }
            ] }),
        )
        .expect("bases.saveCells answers cell by cell");

    assert_eq!(fs.file(NOTE).as_deref(), Some(CP1250));
    let cells = result["results"].as_array().expect("results");
    assert_eq!(cells[0]["ok"], false, "{result}");
    assert!(
        cells[0]["error"].as_str().unwrap().contains("UTF-8"),
        "{result}"
    );
    assert_eq!(cells[1]["ok"], true, "{result}");
    let cel = String::from_utf8(fs.file("/vault/Cel.md").unwrap()).unwrap();
    assert!(cel.contains("gotowe"), "{cel:?}");
}

#[test]
fn tags_rename_passes_a_note_that_is_not_utf8_by() {
    let inny = "- Zażółć gęślą jaźń #stary\r\n";
    let (fs, mut shell) = shell_with(&[(NOTE, CP1250), ("/vault/Inny.md", inny.as_bytes())]);

    let result = shell
        .handle_rpc(
            "tags.rename",
            json!({ "oldTag": "stary", "newTag": "nowy" }),
        )
        .expect("tags.rename");

    assert_eq!(fs.file(NOTE).as_deref(), Some(CP1250));
    assert_eq!(
        String::from_utf8(fs.file("/vault/Inny.md").unwrap()).unwrap(),
        "- Zażółć gęślą jaźń #nowy\r\n"
    );
    assert_eq!(result["updatedPages"], 1, "{result}");
}

/// Merging two UTF-8 notes rewrites the links to the source elsewhere — not in a note that is
/// not UTF-8.
#[test]
fn page_merge_leaves_links_in_a_note_that_is_not_utf8_alone() {
    let other: &[u8] = b"- \xaf\xf3\xb3w [[Stary]]\r\n";
    let (fs, mut shell) = shell_with(&[
        ("/vault/Stary.md", "- stara treść\n".as_bytes()),
        ("/vault/Nowy.md", "- nowa treść\n".as_bytes()),
        ("/vault/Inny.md", other),
        ("/vault/Dobry.md", "- Zażółć [[Stary]]\n".as_bytes()),
    ]);

    shell
        .handle_rpc(
            "page.merge",
            json!({ "sourcePageId": "Stary.md", "targetPageId": "Nowy.md", "deleteSource": true }),
        )
        .expect("page.merge");

    assert_eq!(fs.file("/vault/Inny.md").as_deref(), Some(other));
    assert_eq!(
        String::from_utf8(fs.file("/vault/Dobry.md").unwrap()).unwrap(),
        "- Zażółć [[Nowy]]\n"
    );
}

/// `tasks.add` into a note that is there and cannot be read: never taken for an empty note.
#[test]
fn tasks_add_does_not_wipe_a_note_that_cannot_be_read() {
    for (page_id, path) in [
        (Some(PAGE), NOTE.to_owned()),
        (None, format!("/vault/{TODAY}")),
    ] {
        let (fs, mut shell) = shell_with(&[(&path, UTF8.as_bytes())]);
        assert!(fs.set_permissions(&path, false, true, false));

        let mut params = json!({ "text": "Nowe zadanie" });
        if let Some(page_id) = page_id {
            params["pageId"] = json!(page_id);
        }
        let result = shell.handle_rpc("tasks.add", params);

        assert_eq!(fs.file(&path).as_deref(), Some(UTF8.as_bytes()), "{path}");
        let error: RpcError = result.expect_err("refused");
        assert_eq!(error.code, "io_error", "{path}: {error:?}");
    }
}

#[test]
fn tasks_add_still_makes_a_missing_journal_day() {
    let (fs, mut shell) = shell_with(&[]);

    shell
        .handle_rpc("tasks.add", json!({ "text": "Zadzwonić do Łucji" }))
        .expect("tasks.add");

    let day = String::from_utf8(fs.file(&format!("/vault/{TODAY}")).expect("made")).unwrap();
    assert!(day.contains("- [ ] Zadzwonić do Łucji"), "{day:?}");
}

#[test]
fn page_write_and_editor_command_refuse_a_note_that_cannot_be_read() {
    for (method, params) in [
        (
            "page.write",
            json!({ "pageId": PAGE, "content": "- nic\n" }),
        ),
        (
            "editor.command",
            json!({ "pageId": PAGE, "command": { "type": "appendBlock", "text": "Nowy" } }),
        ),
        ("page.append", json!({ "pageId": PAGE, "text": "Nowy" })),
    ] {
        let (fs, mut shell) = shell_with(&[(NOTE, UTF8.as_bytes())]);
        assert!(fs.set_permissions(NOTE, false, true, false));

        let result = shell.handle_rpc(method, params);

        assert_eq!(fs.file(NOTE).as_deref(), Some(UTF8.as_bytes()), "{method}");
        let error = result.expect_err("refused");
        assert_eq!(error.code, "io_error", "{method}: {error:?}");
    }
}

/// The BOM, every CRLF and the Polish letters of a UTF-8 note survive each edit.
#[test]
fn every_edit_keeps_a_utf8_note_with_its_bom_and_crlf() {
    let mut cases = edits();
    cases.retain(|(name, _, _)| *name != "page.merge (source)" && *name != "page.write");
    cases.push((
        "page.write",
        "page.write",
        json!({ "pageId": PAGE, "content": "status:: open\r\n- [ ] Żółw Cel #stary\r\n- koniec ąćęłńóśźż\r\n- nowe\r\n" }),
    ));
    cases.push((
        "tags.rename",
        "tags.rename",
        json!({ "oldTag": "stary", "newTag": "nowy" }),
    ));
    cases.push((
        "editor.open",
        "editor.open",
        json!({ "pageId": PAGE, "mode": "document" }),
    ));
    let mut wrong = Vec::new();
    for (name, method, params) in cases {
        let (fs, mut shell) = shell_with(&[(NOTE, UTF8.as_bytes()), ("/vault/Cel.md", CEL)]);

        if let Err(error) = shell.handle_rpc(method, params) {
            wrong.push(format!("{name}: {error:?}"));
            continue;
        }

        let after = String::from_utf8(fs.file(NOTE).expect("the note")).expect("UTF-8");
        if after == UTF8 {
            wrong.push(format!("{name}: nothing was changed"));
        }
        if !after.starts_with('\u{feff}') {
            wrong.push(format!("{name}: the BOM was lost: {after:?}"));
        }
        if after.replace("\r\n", "").contains('\n') {
            wrong.push(format!("{name}: a line lost its CRLF: {after:?}"));
        }
        if !after.contains("Żółw") || !after.contains("ąćęłńóśźż") {
            wrong.push(format!("{name}: the letters changed: {after:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A quick capture goes after today's journal: not after a lossy copy of it.
#[test]
fn journal_capture_leaves_a_journal_that_is_not_utf8_alone() {
    let path = format!("/vault/{TODAY}");
    let (fs, mut shell) = shell_with(&[(&path, CP1250)]);

    let result = shell.handle_rpc("journal.capture", json!({ "text": "Kupić chleb żytni" }));

    assert_eq!(fs.file(&path).as_deref(), Some(CP1250));
    let error = result.expect_err("refused");
    assert_eq!(error.code, "invalid_params", "{error:?}");
}
