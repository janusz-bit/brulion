//! `page.setProperty` and `page.deleteProperty` rewrite the note: a note that is not UTF-8 or
//! cannot be read must stay as it is, a UTF-8 one must keep every byte that was not touched, and
//! a journal day, week or month without a file is still made by its first property.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{AppShell, PagePropertiesResult, PlatformKind, RpcError, ShellConfig};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const PAGE: &str = "Żółw.md";
const NOTE: &str = "/vault/Żółw.md";

/// "status:: open" and "- Żółw", in Windows-1250.
const CP1250: &[u8] = b"status:: open\r\n- \xaf\xf3\xb3w\r\n";

/// A shell over a notebook holding `files`, on Thursday 2026-12-17 at 09:00 UTC.
fn shell_with(files: &[(&str, &[u8])]) -> (MemFs, AppShell) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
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

fn properties(result: Result<Value, RpcError>) -> Vec<(String, String)> {
    let value = result.expect("the property is changed");
    let result: PagePropertiesResult = serde_json::from_value(value).expect("properties");
    result
        .properties
        .into_iter()
        .map(|p| (p.key, p.value))
        .collect()
}

fn set(shell: &mut AppShell, page: &str, key: &str, value: &str) -> Result<Value, RpcError> {
    shell.handle_rpc(
        "page.setProperty",
        json!({ "pageId": page, "key": key, "value": value }),
    )
}

fn delete(shell: &mut AppShell, page: &str, key: &str) -> Result<Value, RpcError> {
    shell.handle_rpc("page.deleteProperty", json!({ "pageId": page, "key": key }))
}

fn text(fs: &MemFs, path: &str) -> String {
    String::from_utf8(fs.file(path).expect("a file")).expect("UTF-8")
}

#[test]
fn set_leaves_a_note_that_is_not_utf8_alone() {
    let (fs, mut shell) = shell_with(&[(NOTE, CP1250)]);

    let result = set(&mut shell, PAGE, "status", "done");

    assert_eq!(fs.file(NOTE).as_deref(), Some(CP1250));
    let error = result.expect_err("a note that is not UTF-8 is refused");
    assert_eq!(error.code, "invalid_params");
    assert!(error.message.contains("not valid UTF-8"), "{error:?}");
}

#[test]
fn delete_leaves_a_note_that_is_not_utf8_alone() {
    let (fs, mut shell) = shell_with(&[(NOTE, CP1250)]);

    // A property the note has, and one it does not.
    for key in ["status", "nastrój"] {
        let result = delete(&mut shell, PAGE, key);

        assert_eq!(fs.file(NOTE).as_deref(), Some(CP1250), "{key}");
        let error = result.expect_err("a note that is not UTF-8 is refused");
        assert_eq!(error.code, "invalid_params");
        assert!(error.message.contains("not valid UTF-8"), "{error:?}");
    }
}

/// Also where the note would start with a text of its own had it no file.
#[test]
fn a_journal_day_that_is_not_utf8_is_not_started_anew() {
    let path = "/vault/journals/2026-12-16.md";
    let (fs, mut shell) = shell_with(&[(path, CP1250)]);

    let set = set(&mut shell, "journals/2026-12-16.md", "status", "done");
    let deleted = delete(&mut shell, "journals/2026-12-16.md", "status");

    assert_eq!(fs.file(path).as_deref(), Some(CP1250));
    for result in [set, deleted] {
        let error = result.expect_err("a note that is not UTF-8 is refused");
        assert!(error.message.contains("not valid UTF-8"), "{error:?}");
    }
}

/// A note that is there and cannot be read is neither missing nor empty.
#[test]
fn a_note_that_cannot_be_read_is_an_error_and_is_not_started_anew() {
    for page in [PAGE, "journals/2026-12-16.md"] {
        let path = format!("/vault/{page}");
        let (fs, mut shell) = shell_with(&[(&path, b"status:: open\n")]);
        assert!(fs.set_permissions(&path, false, true, false));

        let set = set(&mut shell, page, "status", "done");
        let deleted = delete(&mut shell, page, "status");

        assert_eq!(text(&fs, &path), "status:: open\n");
        for result in [set, deleted] {
            let error = result.expect_err("a note that cannot be read is refused");
            assert_eq!(error.code, "io_error", "{page}: {error:?}");
            assert!(error.message.contains("Cannot read"), "{error:?}");
        }
    }
}

#[test]
fn a_property_makes_the_note_of_an_unwritten_day_week_and_month() {
    for (page, template_key) in [
        ("journals/2026-12-18.md", "journalTemplate"),
        ("journals/2026-W51.md", "weeklyTemplate"),
        ("journals/2026-12.md", "monthlyTemplate"),
    ] {
        let path = format!("/vault/{page}");
        let (fs, mut shell) = shell_with(&[(
            "/vault/templates/start.md",
            "- Zażółć gęślą jaźń\n".as_bytes(),
        )]);
        shell
            .handle_rpc(
                "vault.setConfig",
                json!({ template_key: "templates/start.md" }),
            )
            .expect("the template is set");

        // Taking away what the note does not have is no change, so no file.
        assert_eq!(properties(delete(&mut shell, page, "nastrój")), []);
        assert_eq!(fs.file(&path), None, "{page}");

        let props = properties(set(&mut shell, page, "nastrój", "żółć"));

        assert_eq!(props, [("nastrój".to_owned(), "żółć".to_owned())]);
        let written = text(&fs, &path);
        assert!(written.contains("nastrój"), "{page}: {written:?}");
        assert!(
            written.ends_with("- Zażółć gęślą jaźń\n"),
            "{page}: {written:?}"
        );

        assert_eq!(properties(delete(&mut shell, page, "nastrój")), []);
        assert!(!text(&fs, &path).contains("nastrój"), "{page}");
    }
}

#[test]
fn set_and_delete_keep_bom_crlf_and_the_other_bytes() {
    let body = "- ąćęłńóśźż  \r\n\t- Zażółć\tgęślą jaźń\r\n\r\n- bez końca";
    for bom in ["", "\u{feff}"] {
        for (status, author) in [
            ("status:: open\r\n", "autor:: Gęś\r\n"),
            ("---\r\nstatus: open\r\n", "autor: Gęś\r\n---\r\n"),
        ] {
            let before = format!("{bom}{status}{author}{body}");
            let (fs, mut shell) = shell_with(&[(NOTE, before.as_bytes())]);

            let props = properties(set(&mut shell, PAGE, "status", "zrobione żółć"));

            assert_eq!(props[0], ("status".to_owned(), "zrobione żółć".to_owned()));
            let changed = before.replace("open", "zrobione żółć");
            assert_eq!(text(&fs, NOTE), changed);

            let props = properties(delete(&mut shell, PAGE, "status"));

            assert_eq!(props, [("autor".to_owned(), "Gęś".to_owned())]);
            let line = status.replace("open", "zrobione żółć");
            let line = line.trim_start_matches("---\r\n");
            assert_eq!(text(&fs, NOTE), changed.replacen(line, "", 1));
        }
    }
}

#[test]
fn a_missing_page_is_still_reported_as_not_found() {
    let (fs, mut shell) = shell_with(&[(NOTE, "- żółw\n".as_bytes())]);

    for result in [
        set(&mut shell, "Nie ma.md", "status", "done"),
        delete(&mut shell, "Nie ma.md", "status"),
    ] {
        let error = result.expect_err("no such page");
        assert_eq!(error.code, "not_found");
        assert!(error.message.contains("Page not found"), "{error:?}");
    }
    assert_eq!(fs.file("/vault/Nie ma.md"), None);
}

/// Another program changed the note since a property was shown: what is typed over the old value
/// is not put over the new one, unless they agree or the caller says nothing of what it saw.
#[test]
fn a_property_changed_meanwhile_is_not_written_over() {
    for note in [
        "---\nstan: zamknięte — żółw\nautor: Gęś\n---\n- blok\n",
        "stan:: zamknięte — żółw\nautor:: Gęś\n\n- blok\n",
    ] {
        let (fs, mut shell) = shell_with(&[(NOTE, note.as_bytes())]);
        let mut call = |method: &str, value: Option<&str>, key: &str, base: Option<&str>| {
            let mut params = json!({ "pageId": PAGE, "key": key });
            if let Some(value) = value {
                params["value"] = json!(value);
            }
            if let Some(base) = base {
                params["baseValue"] = json!(base);
            }
            shell.handle_rpc(method, params)
        };
        let set = "page.setProperty";
        let delete = "page.deleteProperty";

        for result in [
            call(set, Some("świeże"), "stan", Some("otwarte")),
            // A property that is gone was changed, too.
            call(set, Some("świeże"), "kolor", Some("żółty")),
            call(delete, None, "stan", Some("otwarte")),
        ] {
            let error = result.expect_err("changed meanwhile");
            assert_eq!(error.code, "conflict");
            let conflict = error.conflict.expect("the note as it is now");
            assert_eq!(
                (conflict.page_id.as_str(), conflict.current_content.as_str()),
                (PAGE, note)
            );
        }
        // The same change on both sides, and a deletion of what is gone.
        call(set, Some("zamknięte — żółw"), "stan", Some("otwarte")).expect("agrees");
        call(delete, None, "kolor", Some("żółty")).expect("gone already");
        assert_eq!(text(&fs, NOTE), note);

        call(set, Some("świeże"), "stan", Some("zamknięte — żółw")).expect("as it was shown");
        assert_eq!(text(&fs, NOTE), note.replace("zamknięte — żółw", "świeże"));
        call(set, Some("bez podstawy"), "stan", None).expect("without a base");
        call(delete, None, "stan", Some("bez podstawy")).expect("as it was shown");
        assert!(!text(&fs, NOTE).contains("stan"));
    }
}

/// A property renamed to a name another one has does not take its place.
#[test]
fn only_new_never_changes_a_property_that_is_there() {
    for note in [
        "---\nstan: otwarte\nautor: Gęś\n---\n- blok\n",
        "stan:: otwarte\nautor:: Gęś\n\n- blok\n",
    ] {
        let (fs, mut shell) = shell_with(&[(NOTE, note.as_bytes())]);
        let mut add = |key: &str| {
            shell.handle_rpc(
                "page.setProperty",
                json!({ "pageId": PAGE, "key": key, "value": "otwarte", "onlyNew": true }),
            )
        };
        assert_eq!(add("autor").expect_err("taken").code, "exists");
        assert_eq!(text(&fs, NOTE), note);
        add("kolor").expect("a new one");
        assert!(text(&fs, NOTE).contains("kolor"));
    }
}

/// A table cell typed over a note another program rewrote (`table.mutate`, `setCell` with `base`).
#[test]
fn a_table_cell_goes_to_the_row_it_was_typed_in() {
    let now =
        "- żółw\n\n| Rzecz | Ile |\n| --- | --- |\n| Źdźbło | 1 |\n| Kawa | 20 |\n| Ser | 5 |\n";
    let (fs, mut shell) = shell_with(&[(NOTE, now.as_bytes())]);
    let mut type_in = |row: usize, value: &str| {
        let base = json!({ "headers": ["Rzecz", "Ile"], "rows": [["Kawa", "12"], ["Ser", "5"]] });
        shell.handle_rpc(
            "table.mutate",
            json!({
                "pageId": PAGE,
                "tableIndex": 0,
                "op": { "type": "setCell", "row": row, "col": 1, "value": value, "base": base },
            }),
        )
    };
    let result = type_in(0, "15").expect("kept beside");
    assert_eq!(result["draftKeptBeside"], json!(true));
    let result = type_in(1, "7").expect("written");
    assert_eq!(result.get("draftKeptBeside"), None);
    let cells: Vec<String> = text(&fs, NOTE)
        .lines()
        .filter(|line| line.starts_with('|') && !line.contains("--"))
        .map(|line| line.replace(' ', ""))
        .collect();
    assert_eq!(
        cells,
        [
            "|Rzecz|Ile|",
            "|Źdźbło|1|",
            "|Kawa|20|",
            "|Kawa|15|",
            "|Ser|7|"
        ]
    );

    fs.write_file(NOTE, "- bez tabeli\n".as_bytes(), None);
    let error = type_in(0, "15").expect_err("no table");
    assert_eq!(error.code, "conflict");
    assert_eq!(
        error.conflict.expect("the note").current_content,
        "- bez tabeli\n"
    );
    assert_eq!(text(&fs, NOTE), "- bez tabeli\n");
}

/// The table of an encrypted note is changed while the note is unlocked, and stays encrypted.
#[test]
fn a_table_cell_of_an_unlocked_encrypted_note_is_written() {
    let note = "- żółw\n\n| Rzecz | Ile |\n| --- | --- |\n| Źdźbło | 1 |\n";
    let (fs, mut shell) = shell_with(&[(NOTE, note.as_bytes())]);
    shell
        .handle_rpc(
            "encryption.encryptNote",
            json!({ "pageId": PAGE, "password": "Zażółć gęślą" }),
        )
        .expect("encrypted");
    let page = "Żółw.mdenc";
    let mut type_in = |value: &str| {
        shell.handle_rpc(
            "table.mutate",
            json!({
                "pageId": page,
                "tableIndex": 0,
                "op": {
                    "type": "setCell", "row": 0, "col": 1, "value": value,
                    "base": { "headers": ["Rzecz", "Ile"], "rows": [["Źdźbło", "1"]] },
                },
            }),
        )
    };
    let result = type_in("7").expect("written");
    assert_eq!(
        result["richBlocks"]["tables"][0]["rows"],
        json!([["Źdźbło", "7"]])
    );
    assert!(!text(&fs, "/vault/Żółw.mdenc").contains("Źdźbło"));

    shell
        .handle_rpc("encryption.lockNote", json!({ "pageId": page }))
        .expect("locked");
    let locked = fs.file("/vault/Żółw.mdenc");
    let error = shell
        .handle_rpc(
            "table.mutate",
            json!({
                "pageId": page,
                "tableIndex": 0,
                "op": { "type": "setCell", "row": 0, "col": 1, "value": "9" },
            }),
        )
        .expect_err("locked");
    assert_eq!(error.code, "note_locked");
    assert_eq!(fs.file("/vault/Żółw.mdenc"), locked);
}
