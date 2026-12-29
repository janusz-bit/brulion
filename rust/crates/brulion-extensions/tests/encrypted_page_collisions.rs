//! Regression tests for P1: `NotebookHost` (`brulion.write`, `brulion.append`) must never create
//! a plain `.md` sibling beside an encrypted note or overwrite the encrypted file itself (in live
//! runs and dry runs alike), across case variants, NFD/NFC, legacy `.encrypted`/`.md.encrypted`,
//! subfolders, and encrypted journal days.

mod common;

use std::time::{Duration, Instant};

use brulion_extensions::Limits;
use common::nb::{Nb, ROOT, nov_14, options_at};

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

#[test]
fn extension_write_of_many_new_pages_in_crowded_folder_completes_quickly_and_still_refuses_encrypted_collisions()
 {
    let seed: Vec<(String, &'static str)> = (0..320)
        .map(|i| (format!("Żółw {i}.md"), "- z synchronizacji\n"))
        .collect();
    let seed_refs: Vec<(&str, &str)> = seed.iter().map(|(p, c)| (p.as_str(), *c)).collect();
    let nb = Nb::open(&seed_refs, options_at(nov_14(), false));
    nb.engine.set_limits(Limits {
        timeout_ms: 2500,
        memory_bytes: 64 << 20,
    });
    nb.load_writer("t");

    let start = Instant::now();
    let res = nb.run(
        r#"
        for i = 1, 120 do
            brulion.write("Karta Żółw " .. tostring(i) .. ".md", "- ą\n")
        end
        "#,
    );
    let elapsed = start.elapsed();
    assert!(
        res.ok(),
        "writing 120 plain pages in a 320-page folder failed after {elapsed:?}: {}",
        res.error
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "writing 120 plain pages in a 320-page folder took too long: {elapsed:?}"
    );
    assert_eq!(nb.on_disk("Karta Żółw 120.md"), "- ą\n");

    // Untracked NFD `.mdenc` and legacy `.encrypted` arriving behind the vault's back in the
    // crowded folder must still be detected and refused by `brulion.write`.
    let nfd_enc = "Z\u{0307}o\u{0301}\u{0142}w tajny.mdenc";
    let legacy_enc = "Hasło.encrypted";
    assert!(
        nb.fs
            .write_file(&format!("{ROOT}/{nfd_enc}"), CIPHER.as_bytes(), None)
    );
    assert!(
        nb.fs
            .write_file(&format!("{ROOT}/{legacy_enc}"), CIPHER.as_bytes(), None)
    );

    for (page_arg, forbidden, raw_disk) in [
        ("Żółw tajny", "Żółw tajny.md", nfd_enc),
        ("Hasło", "Hasło.md", legacy_enc),
    ] {
        let code = format!(r#"brulion.write("{page_arg}", "- jawny\n")"#);
        let err = nb.run_error(&code);
        assert!(
            err.error.contains("encrypted"),
            "{page_arg}: expected encrypted refusal, got: {}",
            err.error
        );
        assert_eq!(nb.on_disk(forbidden), "<missing>");
        assert_eq!(nb.on_disk(raw_disk), CIPHER);
    }
}
