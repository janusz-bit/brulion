//! Regression tests for P1: encrypted notes must never get a plain `.md` sibling from
//! `page.create`, `page.followLink`, `page.rename`, `page.move`, `page.extract`, or
//! `templates.createPage` — across Polish names, case-folded variants, NFD vs NFC, legacy
//! `.encrypted` / `.md.encrypted`, and encrypted journal days.

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::json;

const CIPHER: &str = r#"{"version":"3.0","hint":"tajne hasło","encodedData":"QUJD"}"#;

fn make_shell(files: &[(&str, &str)]) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    for (rel, body) in files {
        fs.write_file(&format!("/vault/{rel}"), body.as_bytes(), None);
    }
    let dt = jiff::civil::date(2026, 12, 24).at(10, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_798_108_200_000));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

#[test]
fn page_create_returns_existing_encrypted_page_without_leaking_ciphertext_or_creating_plain_md() {
    let cases: &[(&str, &str, Option<&str>, &str, &str)] = &[
        ("Dom.mdenc", "Dom", None, "Dom.md", "Dom.mdenc"),
        ("DOM.mdenc", "dom", None, "dom.md", "DOM.mdenc"),
        ("Dom.encrypted", "Dom", None, "Dom.md", "Dom.encrypted"),
        (
            "Dom.md.encrypted",
            "Dom",
            None,
            "Dom.md",
            "Dom.md.encrypted",
        ),
        (
            "Z\u{0307}o\u{0301}\u{0142}w.mdenc",
            "Żółw",
            None,
            "Żółw.md",
            "Żółw.mdenc",
        ),
        (
            "journals/2026-12-24.mdenc",
            "2026-12-24",
            Some("journals"),
            "journals/2026-12-24.md",
            "journals/2026-12-24.mdenc",
        ),
        (
            "Journals/2026_12_24.mdenc",
            "2026-12-24",
            Some("journals"),
            "journals/2026-12-24.md",
            "Journals/2026_12_24.mdenc",
        ),
    ];

    for &(encrypted, title, folder_id, plain_sibling, expected_id) in cases {
        let (mut shell, fs) = make_shell(&[(encrypted, CIPHER)]);
        let mut params = json!({ "title": title });
        if let Some(folder) = folder_id {
            params["folderId"] = json!(folder);
        }
        let page = shell
            .handle_rpc("page.create", params)
            .unwrap_or_else(|e| panic!("page.create {encrypted}/{title}: {e:?}"));

        assert_eq!(page["id"], expected_id, "{encrypted} / {title}");
        assert_eq!(page["existing"], true, "{encrypted} / {title}");
        assert_eq!(page["encrypted"], true, "{encrypted} / {title}");
        assert_eq!(page["unlocked"], false, "{encrypted} / {title}");
        assert_eq!(
            page["content"], "",
            "{encrypted} / {title}: must never leak raw ciphertext"
        );
        assert!(
            fs.file(&format!("/vault/{plain_sibling}")).is_none(),
            "{encrypted} / {title}: plain sibling {plain_sibling} must not be created"
        );
        assert_eq!(
            fs.file(&format!("/vault/{encrypted}")).unwrap(),
            CIPHER.as_bytes()
        );
    }
}

#[test]
fn page_follow_link_opens_encrypted_page_and_never_creates_plain_sibling() {
    let cases: &[(&str, &str, &str, &str, &str)] = &[
        // (config_json, encrypted_on_disk, link_target, expected_page_id, forbidden_plain)
        ("{}", "Dom.mdenc", "Dom", "Dom.mdenc", "Dom.md"),
        ("{}", "DOM.mdenc", "dom", "DOM.mdenc", "dom.md"),
        ("{}", "Dom.encrypted", "Dom", "Dom.encrypted", "Dom.md"),
        (
            "{}",
            "Dom.md.encrypted",
            "Dom",
            "Dom.md.encrypted",
            "Dom.md",
        ),
        (
            "{}",
            "Z\u{0307}o\u{0301}\u{0142}w.mdenc",
            "Żółw",
            "Żółw.mdenc",
            "Żółw.md",
        ),
        (
            r#"{"newPagesFolder":"Notatki"}"#,
            "Sub/Dom.mdenc",
            "Dom",
            "Sub/Dom.mdenc",
            "Notatki/Dom.md",
        ),
        (
            "{}",
            "journals/2026-12-24.mdenc",
            "2026-12-24",
            "journals/2026-12-24.mdenc",
            "journals/2026-12-24.md",
        ),
    ];

    for &(config, encrypted, target, expected_id, forbidden_plain) in cases {
        let (mut shell, fs) = make_shell(&[
            (".brulion/config.json", config),
            (encrypted, CIPHER),
            ("Start.md", &format!("- Zobacz [[{target}]]\n")),
        ]);
        let res = shell
            .handle_rpc(
                "page.followLink",
                json!({ "target": target, "fromPageId": "Start.md" }),
            )
            .unwrap_or_else(|e| panic!("followLink {encrypted}/{target}: {e:?}"));

        assert_eq!(res["pageId"], expected_id, "{encrypted} / {target}");
        assert_eq!(res["created"], false, "{encrypted} / {target}");
        assert!(
            fs.file(&format!("/vault/{forbidden_plain}")).is_none(),
            "{encrypted} / {target}: plain sibling {forbidden_plain} must not exist"
        );
        assert_eq!(
            fs.file(&format!("/vault/{encrypted}")).unwrap(),
            CIPHER.as_bytes()
        );
    }
}

#[test]
fn page_rename_move_extract_and_template_create_refuse_encrypted_collisions() {
    // 1. page.rename onto encrypted note & encrypted journal day
    for &(encrypted, source, new_title, forbidden_plain) in &[
        ("Dom.mdenc", "Inna.md", "Dom", "Dom.md"),
        (
            "Z\u{0307}o\u{0301}\u{0142}w.mdenc",
            "Inna.md",
            "Żółw",
            "Żółw.md",
        ),
        ("DOM.encrypted", "Inna.md", "Dom", "Dom.md"),
        (
            "journals/2026-12-24.mdenc",
            "journals/Inna.md",
            "2026-12-24",
            "journals/2026-12-24.md",
        ),
    ] {
        let (mut shell, fs) = make_shell(&[(encrypted, CIPHER), (source, "- tekst\n")]);
        let err = shell
            .handle_rpc(
                "page.rename",
                json!({ "pageId": source, "title": new_title }),
            )
            .expect_err(&format!(
                "page.rename must refuse collision with {encrypted}"
            ));
        assert_eq!(err.code, "invalid_params", "{encrypted}: {err:?}");
        assert!(fs.file(&format!("/vault/{forbidden_plain}")).is_none());
        assert!(fs.file(&format!("/vault/{source}")).is_some());
        assert_eq!(
            fs.file(&format!("/vault/{encrypted}")).unwrap(),
            CIPHER.as_bytes()
        );
    }

    // 2. page.move into folder with encrypted note / encrypted journal day
    for &(encrypted, source, folder_id, forbidden_plain) in &[
        ("Sub/DOM.mdenc", "Dom.md", "Sub", "Sub/Dom.md"),
        (
            "journals/2026-12-24.mdenc",
            "2026-12-24.md",
            "journals",
            "journals/2026-12-24.md",
        ),
    ] {
        let (mut shell, fs) = make_shell(&[(encrypted, CIPHER), (source, "- tekst\n")]);
        let err = shell
            .handle_rpc(
                "page.move",
                json!({ "pageId": source, "folderId": folder_id }),
            )
            .expect_err(&format!("page.move must refuse collision with {encrypted}"));
        assert_eq!(err.code, "invalid_params", "{encrypted}: {err:?}");
        assert!(fs.file(&format!("/vault/{forbidden_plain}")).is_none());
        assert!(fs.file(&format!("/vault/{source}")).is_some());
        assert_eq!(
            fs.file(&format!("/vault/{encrypted}")).unwrap(),
            CIPHER.as_bytes()
        );
    }

    // 3. page.extract with title colliding onto encrypted note or encrypted journal day
    for &(encrypted, title, folder_id, forbidden_plain) in &[
        ("Dom.mdenc", "Dom", None, "Dom.md"),
        (
            "Z\u{0307}o\u{0301}\u{0142}w.encrypted",
            "Żółw",
            None,
            "Żółw.md",
        ),
        (
            "journals/2026-12-24.mdenc",
            "2026-12-24",
            Some("journals"),
            "journals/2026-12-24.md",
        ),
    ] {
        let source_text = "- wycinek żółwia\n";
        let (mut shell, fs) = make_shell(&[(encrypted, CIPHER), ("Zrodlo.md", source_text)]);
        let mut params = json!({
            "sourcePageId": "Zrodlo.md",
            "title": title,
            "selection": "- wycinek żółwia",
        });
        if let Some(folder) = folder_id {
            params["folderId"] = json!(folder);
        }
        let err = shell
            .handle_rpc("page.extract", params)
            .expect_err(&format!(
                "page.extract must refuse collision with {encrypted}"
            ));
        assert_eq!(err.code, "invalid_params", "{encrypted}: {err:?}");
        assert!(fs.file(&format!("/vault/{forbidden_plain}")).is_none());
        assert_eq!(
            fs.file("/vault/Zrodlo.md").unwrap(),
            source_text.as_bytes(),
            "{encrypted}: source must remain untouched"
        );
        assert_eq!(
            fs.file(&format!("/vault/{encrypted}")).unwrap(),
            CIPHER.as_bytes()
        );
    }

    // 4. templates.createPage (`create_page_from_template`) colliding onto encrypted note
    for &(encrypted, title, folder, forbidden_plain) in &[
        ("Dom.mdenc", "Dom", None, "Dom.md"),
        ("DOM.md.encrypted", "dom", None, "dom.md"),
        ("Z\u{0307}o\u{0301}\u{0142}w.mdenc", "Żółw", None, "Żółw.md"),
        (
            "journals/2026-12-24.mdenc",
            "2026-12-24",
            Some("journals"),
            "journals/2026-12-24.md",
        ),
    ] {
        let (mut shell, fs) = make_shell(&[
            (encrypted, CIPHER),
            ("templates/szablon.md", "# {{title}}\n- treść szablonu\n"),
        ]);
        let mut params = json!({
            "templatePath": "templates/szablon.md",
            "title": title,
        });
        if let Some(f) = folder {
            params["folder"] = json!(f);
        }
        let err = shell
            .handle_rpc("templates.createPage", params)
            .expect_err(&format!(
                "templates.createPage must refuse collision with {encrypted}"
            ));
        assert_eq!(err.code, "invalid_params", "{encrypted}: {err:?}");
        assert!(fs.file(&format!("/vault/{forbidden_plain}")).is_none());
        assert_eq!(
            fs.file(&format!("/vault/{encrypted}")).unwrap(),
            CIPHER.as_bytes()
        );
    }
}
