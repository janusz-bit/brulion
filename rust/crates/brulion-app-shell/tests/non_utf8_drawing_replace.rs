//! `drawing.save` with `insertIntoPageId`, and `replace.preview` / `replace.apply`. The vault's
//! text read decodes lossily, so a note that is not UTF-8 (Windows-1250 here) would be written
//! back with U+FFFD in place of its letters, and `drawing.save` wrote its `.svg` before it had
//! even looked at the note it was to be embedded in, leaving the file behind when that note was
//! missing, encrypted or could not be read. Now the target note is read first: one that is not
//! UTF-8 or cannot be read is refused (`invalid_params` / `io_error`, a missing one is
//! `not_found`) with the note untouched and no drawing written; the replace calls pass such a
//! note by, in the preview as in the apply. A UTF-8 note keeps its BOM, its CRLF and its Polish
//! letters.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const PAGE: &str = "Żółw.md";
const NOTE: &str = "/vault/Żółw.md";
const OTHER: &str = "/vault/Inny.md";
const ENCRYPTED: &str = "/vault/Sekret.mdenc";

/// "- [ ] Żółw kot" in Windows-1250, CRLF.
const CP1250: &[u8] = b"---\r\nstatus: open\r\n---\r\n- [ ] \xaf\xf3\xb3w kot\r\n- koniec\r\n";

/// The same note in UTF-8, with a BOM, CRLF and every Polish letter.
const UTF8: &str = "\u{feff}---\r\nstatus: open\r\n---\r\n- [ ] Żółw kot\r\n- koniec ąćęłńóśźż\r\n";

/// An LF note with two matches in one line.
const INNY: &str = "- kot i Kot ąćęłńóśźż\n";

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
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_owned()),
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    (fs, shell)
}

fn text_of(fs: &MemFs, path: &str) -> String {
    String::from_utf8(fs.file(path).unwrap_or_else(|| panic!("{path} is there")))
        .unwrap_or_else(|_| panic!("{path} is UTF-8"))
}

/// Files under the notebook's attachment folder.
fn assets(fs: &MemFs) -> Vec<String> {
    fs.read_dir("/vault/assets").unwrap_or_default()
}

fn save_drawing(shell: &mut AppShell, page: &str) -> Result<Value, brulion_app_shell::RpcError> {
    shell.handle_rpc(
        "drawing.save",
        json!({
            "name": "Szkic",
            "width": 200.0,
            "height": 100.0,
            "elements": [],
            "insertIntoPageId": page,
        }),
    )
}

// ---- drawing.save --------------------------------------------------------------------------------

#[test]
fn drawing_save_refuses_a_target_note_it_cannot_write_back_and_writes_no_svg() {
    // (what the target is, its bytes, the code the call is refused with)
    let mut wrong = Vec::new();
    for (what, bytes, unreadable, page, path, code) in [
        ("not UTF-8", CP1250, false, PAGE, NOTE, "invalid_params"),
        ("unreadable", UTF8.as_bytes(), true, PAGE, NOTE, "io_error"),
        (
            "encrypted",
            b"zaszyfrowane".as_slice(),
            false,
            "Sekret.mdenc",
            ENCRYPTED,
            "invalid_params",
        ),
    ] {
        let (fs, mut shell) = shell_with(&[(path, bytes)]);
        if unreadable {
            assert!(fs.set_permissions(path, false, true, false), "{path}");
        }

        let result = save_drawing(&mut shell, page);

        if fs.file(path).as_deref() != Some(bytes) {
            wrong.push(format!("{what}: the note was rewritten"));
        }
        let left = assets(&fs);
        if !left.is_empty() {
            wrong.push(format!("{what}: drawing left behind: {left:?}"));
        }
        match result {
            Ok(value) => wrong.push(format!("{what}: not refused: {value}")),
            Err(error) if error.code != code => wrong.push(format!("{what}: {error:?}")),
            Err(_) => {}
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn drawing_save_answers_not_found_for_a_missing_target_and_writes_no_svg() {
    let (fs, mut shell) = shell_with(&[(OTHER, INNY.as_bytes())]);

    let error = save_drawing(&mut shell, "Nie ma.md").expect_err("refused");

    assert_eq!(error.code, "not_found", "{error:?}");
    assert!(assets(&fs).is_empty(), "{:?}", assets(&fs));
}

#[test]
fn drawing_save_embeds_into_a_utf8_note_keeping_its_bom_crlf_and_polish_letters() {
    let (fs, mut shell) = shell_with(&[(NOTE, UTF8.as_bytes())]);

    let saved = save_drawing(&mut shell, PAGE).expect("drawing.save");

    assert_eq!(saved["path"], "assets/Szkic.svg", "{saved}");
    assert_eq!(assets(&fs), vec!["Szkic.svg".to_owned()]);
    let text = text_of(&fs, NOTE);
    assert_eq!(text, format!("{UTF8}- ![[assets/Szkic.svg]]\r\n"));

    // Saved again: the embed is there already, so the note stays as it is.
    save_drawing(&mut shell, PAGE).expect("drawing.save again");
    assert_eq!(text_of(&fs, NOTE), text);
}

#[test]
fn drawing_save_embeds_into_an_lf_note_and_an_empty_one_and_works_without_a_page() {
    let (fs, mut shell) = shell_with(&[(OTHER, INNY.as_bytes()), (NOTE, b"")]);

    save_drawing(&mut shell, "Inny.md").expect("drawing.save");
    assert_eq!(
        text_of(&fs, OTHER),
        format!("{}\n- ![[assets/Szkic.svg]]\n", INNY.trim_end())
    );
    save_drawing(&mut shell, PAGE).expect("drawing.save into an empty note");
    assert_eq!(text_of(&fs, NOTE), "- ![[assets/Szkic.svg]]\n");

    let (fs, mut shell) = shell_with(&[]);
    shell
        .handle_rpc(
            "drawing.save",
            json!({ "name": "Sam", "width": 200.0, "height": 100.0, "elements": [] }),
        )
        .expect("drawing.save without a page");
    assert_eq!(assets(&fs), vec!["Sam.svg".to_owned()]);
}

// ---- replace.preview and replace.apply -------------------------------------------------------------

/// A notebook with a Windows-1250 note, an unreadable one and a UTF-8 one, all with "kot".
fn replace_shell() -> (MemFs, AppShell) {
    let (fs, shell) = shell_with(&[
        (NOTE, CP1250),
        ("/vault/Nieczytelny.md", UTF8.as_bytes()),
        ("/vault/Dobry.md", UTF8.as_bytes()),
        (OTHER, INNY.as_bytes()),
    ]);
    assert!(
        fs.set_permissions("/vault/Nieczytelny.md", false, true, false),
        "Nieczytelny.md"
    );
    (fs, shell)
}

#[test]
fn replace_preview_and_apply_pass_a_note_they_cannot_write_back_by() {
    let (fs, mut shell) = replace_shell();

    let preview = shell
        .handle_rpc(
            "replace.preview",
            json!({ "find": "kot", "replace": "pies" }),
        )
        .expect("replace.preview");
    let pages: Vec<&str> = preview["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|f| f["pageId"].as_str().expect("pageId"))
        .collect();
    assert_eq!(pages, ["Dobry.md", "Inny.md"], "{preview}");
    assert_eq!(preview["totalMatches"], 3, "{preview}");

    let applied = shell
        .handle_rpc("replace.apply", json!({ "find": "kot", "replace": "pies" }))
        .expect("replace.apply");
    assert_eq!(applied["modifiedPages"], 2, "{applied}");
    assert_eq!(applied["replacedCount"], 3, "{applied}");

    assert_eq!(fs.file(NOTE).as_deref(), Some(CP1250));
    assert_eq!(
        fs.file("/vault/Nieczytelny.md").as_deref(),
        Some(UTF8.as_bytes())
    );
    assert_eq!(text_of(&fs, "/vault/Dobry.md"), UTF8.replace("kot", "pies"));
    assert_eq!(text_of(&fs, OTHER), "- pies i pies ąćęłńóśźż\n");
}

#[test]
fn replace_apply_with_page_ids_still_leaves_a_note_it_cannot_write_back_alone() {
    let (fs, mut shell) = replace_shell();

    let applied = shell
        .handle_rpc(
            "replace.apply",
            json!({ "find": "kot", "replace": "pies", "pageIds": [PAGE, "Nieczytelny.md"] }),
        )
        .expect("replace.apply");

    assert_eq!(applied["modifiedPages"], 0, "{applied}");
    assert_eq!(fs.file(NOTE).as_deref(), Some(CP1250));
    assert_eq!(
        fs.file("/vault/Nieczytelny.md").as_deref(),
        Some(UTF8.as_bytes())
    );
}
