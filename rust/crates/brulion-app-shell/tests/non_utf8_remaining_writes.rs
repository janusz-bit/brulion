//! The remaining calls that read a note and write it back — `qr.receive` into the journal,
//! `io.importFiles` appending to a journal day, `flashcards.review` (its monthly review log),
//! `habits.create` with `writeToMarkdown`, `bases.save` (a row's property), `properties.manage`
//! (rename, delete), `page.saveAttachment` into a note and `format.convert`. The vault's text
//! read decodes lossily, so a note that is not UTF-8 (Windows-1250 here) would be written back
//! with U+FFFD in place of its letters, and a note that is there and cannot be read would be
//! taken for an empty one and replaced by the new text alone. Such a note stays byte for byte as
//! it is: a call about that one note is refused (`page.saveAttachment` before the attachment is
//! written), the import skips it with a warning, and the best-effort and whole-notebook calls
//! pass it by and still change every other note. A UTF-8 note keeps its BOM, its CRLF and its
//! Polish letters.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_crypto::encode_base64;
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const PAGE: &str = "Żółw.md";
const NOTE: &str = "/vault/Żółw.md";
const OTHER: &str = "/vault/Inny.md";
const TODAY: &str = "/vault/journals/2026-12-17.md";
const REVIEW_LOG: &str = "/vault/Fiszki/Powtórki 2026-12.md";
const HABITS: &str = "/vault/Nawyki.md";
const CARDS: &str = "/vault/Słówka.md";

/// "status: open" in front matter, "- [ ] Żółw [Cel](Cel.md)" and "- koniec", in Windows-1250.
const CP1250: &[u8] =
    b"---\r\nstatus: open\r\n---\r\n- [ ] \xaf\xf3\xb3w [Cel](Cel.md)\r\n- koniec\r\n";

/// The same note in UTF-8, with a BOM, CRLF and every Polish letter.
const UTF8: &str =
    "\u{feff}---\r\nstatus: open\r\n---\r\n- [ ] Żółw [Cel](Cel.md)\r\n- koniec ąćęłńóśźż\r\n";

/// A note with a property and a link the whole-notebook calls change.
const INNY: &str = "---\nstatus: open\n---\n- Zażółć gęślą jaźń [Cel](Cel.md)\n";

/// One flashcard, in a deck the Polish notebook reviews.
const SLOWKA: &str = "#fiszki\n\n- kot :: cat\n";

/// A calendar with one event on 2026-12-17: its import appends to that journal day.
const ICS: &[u8] = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:1@brulion\r\nDTSTART;VALUE=DATE:20261217\r\nSUMMARY:Spotkanie z \xc5\x81ucj\xc4\x85\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nzdj\xc4\x99cie";

/// A Polish shell over a notebook holding `files`, on Thursday 2026-12-17 at 09:00 UTC.
fn shell_with(files: &[(&str, &[u8])]) -> (MemFs, AppShell) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    fs.mkdir_p("/vault/Fiszki");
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

/// How a note that cannot be written back faithfully is put in front of a call.
#[derive(Debug, Clone, Copy)]
enum Bad {
    /// Windows-1250 bytes ([`CP1250`]).
    NotUtf8,
    /// A UTF-8 note ([`UTF8`]) that is there and cannot be read.
    Unreadable,
}

impl Bad {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::NotUtf8 => CP1250,
            Self::Unreadable => UTF8.as_bytes(),
        }
    }

    /// The error code a call about this one note is refused with.
    fn code(self) -> &'static str {
        match self {
            Self::NotUtf8 => "invalid_params",
            Self::Unreadable => "io_error",
        }
    }

    /// A shell over `files` with the bad note at `path`.
    fn shell(self, path: &str, files: &[(&str, &[u8])]) -> (MemFs, AppShell) {
        let mut all: Vec<(&str, &[u8])> = vec![(path, self.bytes())];
        all.extend_from_slice(files);
        let (fs, shell) = shell_with(&all);
        if let Self::Unreadable = self {
            assert!(fs.set_permissions(path, false, true, false), "{path}");
        }
        (fs, shell)
    }
}

const BAD: [Bad; 2] = [Bad::NotUtf8, Bad::Unreadable];

fn text_of(fs: &MemFs, path: &str) -> String {
    String::from_utf8(fs.file(path).unwrap_or_else(|| panic!("{path} is there")))
        .unwrap_or_else(|_| panic!("{path} is UTF-8"))
}

/// Files under the notebook's attachment folder.
fn attachments(fs: &MemFs) -> Vec<String> {
    fs.read_dir("/vault/assets").unwrap_or_default()
}

/// The calls about the one note at [`NOTE`] (or the journal day [`TODAY`]), by name.
fn single_note_calls() -> Vec<(&'static str, &'static str, &'static str, Value)> {
    vec![
        (
            "qr.receive",
            TODAY,
            "qr.receive",
            json!({ "text": "- Zeskanowane źdźbło", "target": "journal" }),
        ),
        (
            "bases.save",
            NOTE,
            "bases.save",
            json!({ "rowPageId": PAGE, "property": "status", "value": "gotowe" }),
        ),
        (
            "page.saveAttachment",
            NOTE,
            "page.saveAttachment",
            json!({ "filename": "zdjęcie.png", "base64Data": encode_base64(PNG), "pageId": PAGE }),
        ),
    ]
}

#[test]
fn single_note_calls_refuse_a_note_they_cannot_write_back() {
    let mut wrong = Vec::new();
    for bad in BAD {
        for (name, path, method, params) in single_note_calls() {
            let (fs, mut shell) = bad.shell(path, &[]);

            let result = shell.handle_rpc(method, params);

            if fs.file(path).as_deref() != Some(bad.bytes()) {
                wrong.push(format!("{bad:?} {name}: the note was rewritten"));
            }
            let left = attachments(&fs);
            if !left.is_empty() {
                wrong.push(format!("{bad:?} {name}: attachments left behind: {left:?}"));
            }
            match result {
                Ok(value) => wrong.push(format!("{bad:?} {name}: not refused: {value}")),
                Err(error) if error.code != bad.code() => {
                    wrong.push(format!("{bad:?} {name}: {error:?}"));
                }
                Err(_) => {}
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn single_note_calls_still_change_a_utf8_note_with_its_bom_and_crlf() {
    for (name, path, method, params) in single_note_calls() {
        let (fs, mut shell) = shell_with(&[(path, UTF8.as_bytes())]);

        shell
            .handle_rpc(method, params)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));

        let text = text_of(&fs, path);
        match method {
            // Its text goes after the note's own, trimmed at the end, with the note's line endings.
            "qr.receive" => assert_eq!(
                text,
                format!("{}\r\n\r\n- Zeskanowane źdźbło", UTF8.trim_end()),
                "{name}"
            ),
            "bases.save" => assert_eq!(
                text,
                UTF8.replace("status: open", "status: gotowe"),
                "{name}"
            ),
            _ => assert_eq!(text, format!("{UTF8}- ![[assets/zdjęcie.png]]\n"), "{name}"),
        }
    }
}

#[test]
fn bases_save_and_save_attachment_still_answer_not_found_for_a_missing_note() {
    for (method, params) in [
        (
            "bases.save",
            json!({ "rowPageId": "Nie ma.md", "property": "status", "value": "gotowe" }),
        ),
        (
            "page.saveAttachment",
            json!({ "filename": "zdjęcie.png", "base64Data": encode_base64(PNG), "pageId": "Nie ma.md" }),
        ),
    ] {
        let (fs, mut shell) = shell_with(&[]);
        let error = shell.handle_rpc(method, params).expect_err("refused");
        assert_eq!(error.code, "not_found", "{method}: {error:?}");
        assert!(attachments(&fs).is_empty(), "{method}");
    }
}

#[test]
fn qr_receive_still_makes_a_missing_journal_day() {
    let (fs, mut shell) = shell_with(&[]);
    shell
        .handle_rpc(
            "qr.receive",
            json!({ "text": "- Zeskanowane źdźbło", "target": "journal" }),
        )
        .expect("qr.receive");
    assert!(text_of(&fs, TODAY).contains("Zeskanowane źdźbło"));
}

// ---- io.importFiles appending to a journal day ------------------------------------------------

fn import_ics(shell: &mut AppShell) -> Value {
    shell
        .handle_rpc(
            "io.importFiles",
            json!({
                "importerId": "ics",
                "files": [{ "path": "kalendarz.ics", "contentBase64": encode_base64(ICS) }],
            }),
        )
        .expect("io.importFiles")
}

#[test]
fn import_skips_a_journal_day_it_cannot_append_to_with_a_warning() {
    for bad in BAD {
        for dry_run in [false, true] {
            let (fs, mut shell) = bad.shell(TODAY, &[]);

            let result = shell
                .handle_rpc(
                    "io.importFiles",
                    json!({
                        "importerId": "ics",
                        "files": [{ "path": "kalendarz.ics", "contentBase64": encode_base64(ICS) }],
                        "dryRun": dry_run,
                    }),
                )
                .expect("io.importFiles");

            assert_eq!(
                fs.file(TODAY).as_deref(),
                Some(bad.bytes()),
                "{bad:?} dry run {dry_run}: {result}"
            );
            assert_eq!(result["importedPages"], 0, "{bad:?} {dry_run}: {result}");
            assert_eq!(result["skipped"], 1, "{bad:?} {dry_run}: {result}");
            let warnings = result["warnings"].as_array().expect("warnings");
            assert!(
                warnings
                    .iter()
                    .any(|w| w.as_str().unwrap().contains("journals/2026-12-17.md")),
                "{bad:?} {dry_run}: {result}"
            );
        }
    }
}

#[test]
fn import_still_appends_to_a_utf8_journal_day_and_makes_a_missing_one() {
    let (fs, mut shell) = shell_with(&[(TODAY, UTF8.as_bytes())]);
    let result = import_ics(&mut shell);
    assert_eq!(result["importedPages"], 1, "{result}");
    let text = text_of(&fs, TODAY);
    assert!(text.starts_with(UTF8), "{text:?}");
    assert!(text.contains("Spotkanie z Łucją"), "{text:?}");

    let (fs, mut shell) = shell_with(&[]);
    let result = import_ics(&mut shell);
    assert_eq!(result["importedPages"], 1, "{result}");
    assert!(text_of(&fs, TODAY).contains("Spotkanie z Łucją"));
}

// ---- flashcards.review (the monthly review log) and habits.create (writeToMarkdown) ----------

fn review_the_card(shell: &mut AppShell) {
    let due = shell
        .handle_rpc("flashcards.due", json!({}))
        .expect("flashcards.due");
    let card = due["cards"][0]["id"].as_str().expect("a card").to_owned();
    shell
        .handle_rpc("flashcards.review", json!({ "cardId": card, "rating": 3 }))
        .expect("the review itself is kept");
}

fn create_habit(shell: &mut AppShell) {
    let created = shell
        .handle_rpc(
            "habits.create",
            json!({ "name": "Ćwiczenia", "scheduleKind": "daily", "writeToMarkdown": true }),
        )
        .expect("the habit itself is made");
    assert_eq!(created["habit"]["name"], "Ćwiczenia", "{created}");
}

#[test]
fn review_log_is_left_alone_when_it_cannot_be_written_back() {
    for bad in BAD {
        let (fs, mut shell) = bad.shell(REVIEW_LOG, &[(CARDS, SLOWKA.as_bytes())]);
        review_the_card(&mut shell);
        assert_eq!(fs.file(REVIEW_LOG).as_deref(), Some(bad.bytes()), "{bad:?}");
        let stats = shell
            .handle_rpc("flashcards.stats", json!({}))
            .expect("flashcards.stats");
        assert_eq!(stats["reviewedToday"], 1, "{bad:?}: {stats}");
    }
}

#[test]
fn habits_note_is_left_alone_when_it_cannot_be_written_back() {
    for bad in BAD {
        let (fs, mut shell) = bad.shell(HABITS, &[]);
        create_habit(&mut shell);
        assert_eq!(fs.file(HABITS).as_deref(), Some(bad.bytes()), "{bad:?}");
        let summary = shell
            .handle_rpc("habits.summary", json!({}))
            .expect("habits.summary");
        assert!(
            summary.to_string().contains("Ćwiczenia"),
            "{bad:?}: {summary}"
        );
    }
}

#[test]
fn review_log_and_habits_note_still_append_to_a_utf8_note_and_make_a_missing_one() {
    let (fs, mut shell) = shell_with(&[
        (REVIEW_LOG, UTF8.as_bytes()),
        (CARDS, SLOWKA.as_bytes()),
        (HABITS, UTF8.as_bytes()),
    ]);
    review_the_card(&mut shell);
    create_habit(&mut shell);
    for (path, added) in [(REVIEW_LOG, "dobrze · nowa · kot"), (HABITS, "- Ćwiczenia")] {
        let text = text_of(&fs, path);
        assert!(text.starts_with(UTF8), "{path}: {text:?}");
        assert!(text.contains(added), "{path}: {text:?}");
    }

    let (fs, mut shell) = shell_with(&[(CARDS, SLOWKA.as_bytes())]);
    review_the_card(&mut shell);
    create_habit(&mut shell);
    assert!(text_of(&fs, REVIEW_LOG).contains("dobrze · nowa · kot"));
    assert!(text_of(&fs, HABITS).contains("- Ćwiczenia"));
}

// ---- properties.manage and format.convert across the notebook --------------------------------

/// The whole-notebook calls, by name, with what each leaves in [`INNY`].
fn notebook_calls() -> Vec<(&'static str, &'static str, Value, &'static str)> {
    vec![
        (
            "properties.manage rename",
            "properties.manage",
            json!({ "action": "rename", "key": "status", "newKey": "stan" }),
            "stan: open",
        ),
        (
            "properties.manage delete",
            "properties.manage",
            json!({ "action": "delete", "key": "status" }),
            "- Zażółć gęślą jaźń",
        ),
        (
            "format.convert",
            "format.convert",
            json!({ "linksToWikilinks": true, "dryRun": false }),
            "[[Cel",
        ),
    ]
}

#[test]
fn notebook_calls_pass_a_bad_note_by_and_still_change_the_others() {
    let mut wrong = Vec::new();
    for bad in BAD {
        for (name, method, params, expected) in notebook_calls() {
            let (fs, mut shell) = bad.shell(NOTE, &[(OTHER, INNY.as_bytes())]);

            let result = shell.handle_rpc(method, params);

            if fs.file(NOTE).as_deref() != Some(bad.bytes()) {
                wrong.push(format!("{bad:?} {name}: the note was rewritten"));
            }
            match result {
                Ok(value) if value["modifiedPages"] != 1 => {
                    wrong.push(format!("{bad:?} {name}: {value}"));
                }
                Ok(_) => {}
                Err(error) => wrong.push(format!("{bad:?} {name}: {error:?}")),
            }
            let inny = text_of(&fs, OTHER);
            if inny == INNY || !inny.contains(expected) {
                wrong.push(format!("{bad:?} {name}: Inny.md not changed: {inny:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn format_convert_dry_run_does_not_count_a_note_that_is_not_utf8() {
    let (fs, mut shell) = shell_with(&[(NOTE, CP1250), (OTHER, INNY.as_bytes())]);
    let plan = shell
        .handle_rpc(
            "format.convert",
            json!({ "linksToWikilinks": true, "dryRun": true }),
        )
        .expect("format.convert");
    assert_eq!(plan["modifiedPages"], 1, "{plan}");
    assert_eq!(plan["samplePaths"], json!(["Inny.md"]), "{plan}");
    assert_eq!(fs.file(NOTE).as_deref(), Some(CP1250));
    assert_eq!(text_of(&fs, OTHER), INNY);
}

#[test]
fn notebook_calls_still_change_a_utf8_note_with_its_bom_and_crlf() {
    for (name, method, params, _) in notebook_calls() {
        let (fs, mut shell) = shell_with(&[(NOTE, UTF8.as_bytes())]);

        let result = shell
            .handle_rpc(method, params)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));

        assert_eq!(result["modifiedPages"], 1, "{name}: {result}");
        let text = text_of(&fs, NOTE);
        assert!(text.starts_with('\u{feff}'), "{name}: {text:?}");
        assert!(
            text.ends_with("\r\n- koniec ąćęłńóśźż\r\n"),
            "{name}: {text:?}"
        );
        assert!(!text.contains('\u{fffd}'), "{name}: {text:?}");
        assert_ne!(text, UTF8, "{name}");
    }
}
