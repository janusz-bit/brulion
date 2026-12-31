//! Regression tests for P1: `NotebookHost` (`write`, `append_to_page`) must never create a plain
//! `.md` sibling beside an encrypted note or overwrite the encrypted file itself (in live runs
//! and dry runs alike), across case variants, NFD/NFC, legacy `.encrypted`/`.md.encrypted`,
//! subfolders, and encrypted journal days.

mod common;

use std::time::{Duration, Instant};

use brulion_extensions::Host;
use common::nb::{Nb, ROOT, nov_14, options_at};

const CIPHER: &str = r#"{"version":"3.0","hint":"tajne","encodedData":"QUJD"}"#;

#[test]
fn extension_write_and_append_refuse_encrypted_notes_without_creating_plain_siblings() {
    let cases: &[(&str, &str, &str, &str)] = &[
        // (config_json, encrypted_on_disk, page_arg, forbidden_plain)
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

            let wr = nb
                .host
                .borrow_mut()
                .write("t", page_arg, "- tajny tekst\n")
                .expect_err("write must refuse encrypted note");
            assert!(
                wr.contains("encrypted"),
                "dry_run={dry_run} {encrypted}: expected encrypted refusal, got: {wr}"
            );

            let ar = nb
                .host
                .borrow_mut()
                .append_to_page("t", page_arg, "- dopisek żółwia")
                .expect_err("append must refuse encrypted note");
            assert!(
                ar.contains("encrypted"),
                "dry_run={dry_run} {encrypted}: expected encrypted refusal on append, got: {ar}"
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

    let start = Instant::now();
    for i in 1..=120 {
        let name = format!("Karta Żółw {i}.md");
        nb.host
            .borrow_mut()
            .write("t", &name, "- ą\n")
            .unwrap_or_else(|e| panic!("writing {name} failed: {e}"));
    }
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(2),
        "writing 120 plain pages in a 320-page folder took too long: {elapsed:?}"
    );
    assert_eq!(nb.on_disk("Karta Żółw 120.md"), "- ą\n");

    // Untracked NFD `.mdenc` and legacy `.encrypted` arriving behind the vault's back in the
    // crowded folder must still be detected and refused by `NotebookHost::write`.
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
        let err = nb
            .host
            .borrow_mut()
            .write("t", page_arg, "- jawny\n")
            .expect_err("write must refuse untracked encrypted collision");
        assert!(
            err.contains("encrypted"),
            "{page_arg}: expected encrypted refusal, got: {err}"
        );
        assert_eq!(nb.on_disk(forbidden), "<missing>");
        assert_eq!(nb.on_disk(raw_disk), CIPHER);
    }
}
