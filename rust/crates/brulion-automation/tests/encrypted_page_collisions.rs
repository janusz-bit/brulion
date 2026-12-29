//! Regression tests for P1: `brulion://new`, `brulion://open`, `brulion://append`,
//! `brulion://prepend`, and `brulion://task` must recognize encrypted notes (`.mdenc`, legacy
//! `.encrypted`/`.md.encrypted`, case variants, NFD/NFC, encrypted journal days) and never create
//! a plain `.md` sibling beside them.

mod common;

use common::Env;

const CIPHER: &[u8] = br#"{"version":"3.0","hint":"tajne","encodedData":"QUJD"}"#;

#[test]
fn uri_new_refuses_when_encrypted_page_exists() {
    let cases: &[(&str, &str, &str, &str)] = &[
        // (encrypted_on_disk, uri, expected_path, forbidden_plain)
        (
            "Dom.mdenc",
            "brulion://new?title=Dom&text=jawne",
            "Dom.mdenc",
            "Dom.md",
        ),
        (
            "DOM.mdenc",
            "brulion://new?title=dom&text=jawne",
            "DOM.mdenc",
            "dom.md",
        ),
        (
            "Dom.encrypted",
            "brulion://new?title=Dom&text=jawne",
            "Dom.encrypted",
            "Dom.md",
        ),
        (
            "Dom.md.encrypted",
            "brulion://new?title=Dom&text=jawne",
            "Dom.md.encrypted",
            "Dom.md",
        ),
        (
            "Z\u{0307}o\u{0301}\u{0142}w.mdenc",
            "brulion://new?title=%C5%BB%C3%B3%C5%82w&text=jawne",
            "Żółw.mdenc",
            "Żółw.md",
        ),
        (
            "journals/2026-12-24.mdenc",
            "brulion://new?title=2026-12-24&folder=journals&text=jawne",
            "journals/2026-12-24.mdenc",
            "journals/2026-12-24.md",
        ),
    ];

    for &(encrypted, uri, expected_path, forbidden_plain) in cases {
        let mut env = Env::new(&[(encrypted, CIPHER)]);
        let out = env.run(uri);
        assert!(!out.ok, "{encrypted} / {uri}: must be refused");
        assert_eq!(out.error, "exists", "{encrypted} / {uri}");
        assert_eq!(out.path, expected_path, "{encrypted} / {uri}");
        assert!(
            !env.exists(forbidden_plain),
            "{encrypted}: plain sibling {forbidden_plain} must not exist"
        );
        assert_eq!(env.read(encrypted), CIPHER);
    }
}

#[test]
fn uri_open_and_write_actions_resolve_encrypted_pages_without_plain_siblings() {
    let cases: &[(&str, &str, &str, &str)] = &[
        // (encrypted_on_disk, page_param, expected_path, forbidden_plain)
        ("Dom.mdenc", "Dom", "Dom.mdenc", "Dom.md"),
        ("DOM.mdenc", "dom", "DOM.mdenc", "dom.md"),
        ("Dom.encrypted", "Dom", "Dom.encrypted", "Dom.md"),
        ("Dom.md.encrypted", "Dom", "Dom.md.encrypted", "Dom.md"),
        (
            "Z\u{0307}o\u{0301}\u{0142}w.mdenc",
            "%C5%BB%C3%B3%C5%82w",
            "Żółw.mdenc",
            "Żółw.md",
        ),
    ];

    for &(encrypted, page_param, expected_path, forbidden_plain) in cases {
        let mut env = Env::new(&[(encrypted, CIPHER)]);

        // brulion://open opens the encrypted page.
        let open_uri = format!("brulion://open?page={page_param}");
        let opened = env.run(&open_uri);
        assert!(opened.ok, "{encrypted}: open failed: {opened:?}");
        assert_eq!(opened.path, expected_path, "{encrypted}: open path");

        // brulion://append / prepend / task with create=yes must refuse with note_encrypted.
        for action in ["append", "prepend", "task"] {
            let uri = format!("brulion://{action}?page={page_param}&text=tajne&create=yes");
            let out = env.run(&uri);
            assert!(!out.ok, "{encrypted} / {action}: must refuse");
            assert_eq!(out.error, "note_encrypted", "{encrypted} / {action}");
            assert_eq!(out.path, expected_path, "{encrypted} / {action}");
            assert!(
                !env.exists(forbidden_plain),
                "{encrypted} / {action}: plain sibling {forbidden_plain} must not be created"
            );
            assert_eq!(env.read(encrypted), CIPHER);
        }
    }
}
