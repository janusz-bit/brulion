//! Regression tests for P1: `NotebookHost` (`brulion.write`, `brulion.append`) must never create
//! a plain `.md` sibling beside an encrypted note or overwrite the encrypted file itself (in live
//! runs and dry runs alike), across case variants, NFD/NFC, legacy `.encrypted`/`.md.encrypted`,
//! subfolders, and encrypted journal days.

mod common;

use common::nb::{Nb, nov_14, options_at};

const CIPHER: &str = r#"{"version":"3.0","hint":"tajne","encodedData":"QUJD"}"#;

#[test]
fn extension_write_and_append_refuse_encrypted_notes_without_creating_plain_siblings() {
    let cases: &[(&str, &str, &str, &str)] = &[
        // (config_json, encrypted_on_disk, lua_page_arg, forbidden_plain)
        ("{}", "Dom.mdenc", "Dom", "Dom.md"),
        ("{}", "DOM.mdenc", "dom", "dom.md"),
        ("{}", "Dom.encrypted", "Dom", "Dom.md"),
        ("{}", "Dom.md.encrypted", "Dom", "Dom.md"),
        ("{}", "Z\u{0307}o\u{0301}\u{0142}w.mdenc", "Żółw", "Żółw.md"),
        (
            r#"{"newPagesFolder":"Notatki"}"#,
            "Sub/Dom.mdenc",
            "Dom",
            "Notatki/Dom.md",
        ),
        (
            r#"{"newPagesFolder":"journals"}"#,
            "journals/2026-12-24.mdenc",
            "2026-12-24",
            "journals/2026-12-24.md",
        ),
    ];

    for dry_run in [false, true] {
        for &(config, encrypted, page_arg, forbidden_plain) in cases {
            let nb = Nb::open(
                &[(".brulion/config.json", config), (encrypted, CIPHER)],
                options_at(nov_14(), dry_run),
            );
            nb.load_writer("t");

            let write_code = format!(r#"brulion.write("{page_arg}", "- tajny tekst\n")"#);
            let wr = nb.run_error(&write_code);
            assert!(
                wr.error.contains("encrypted"),
                "dry_run={dry_run} {encrypted}: expected encrypted refusal, got: {}",
                wr.error
            );

            let append_code = format!(r#"brulion.appendToPage("{page_arg}", "- dopisek żółwia")"#);
            let ar = nb.run_error(&append_code);
            assert!(
                ar.error.contains("encrypted"),
                "dry_run={dry_run} {encrypted}: expected encrypted refusal on append, got: {}",
                ar.error
            );

            assert_eq!(
                nb.on_disk(forbidden_plain),
                "<missing>",
                "dry_run={dry_run} {encrypted}: plain sibling {forbidden_plain} must not exist"
            );
            assert_eq!(
                nb.on_disk(encrypted),
                CIPHER,
                "dry_run={dry_run} {encrypted}: encrypted file bytes must stay untouched"
            );
            assert!(
                nb.host.borrow().dry_writes().is_empty(),
                "dry_run={dry_run} {encrypted}: dry_writes must stay empty"
            );
        }
    }
}
