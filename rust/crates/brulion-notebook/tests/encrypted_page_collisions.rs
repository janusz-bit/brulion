//! Regression tests for P1: an encrypted note is the page of its name — `planned_page`,
//! `create_page`, `rename_page`, `move_path`, and `relocation_problem` must never create or move
//! a plain `.md` sibling beside an existing encrypted note (`.mdenc`, legacy `.encrypted`,
//! `.md.encrypted`, case-folded variants, NFD vs NFC Unicode variants, or encrypted journal days).

mod common;

use std::time::{Duration, Instant};

use brulion_notebook::pages::{
    PathProblemKind, build_index, create_page, move_path, planned_page, relocation_problem,
    rename_page, resolve_encrypted_page_link,
};
use brulion_vault::ChangeSource;
use common::{Env, Fixture};

const CIPHER: &str = r#"{"version":"3.0","hint":"tajne","encodedData":"QUJD"}"#;
const USER: ChangeSource = ChangeSource::User;

#[test]
fn planned_and_create_page_never_make_plain_sibling_beside_encrypted_note() {
    let cases: &[(&str, &str, Option<&str>, &str, &str)] = &[
        // (encrypted_file_on_disk, requested_title, folder, plain_sibling, expected_existing_path)
        ("Dom.mdenc", "Dom", Some(""), "Dom.md", "Dom.mdenc"),
        ("DOM.mdenc", "Dom", Some(""), "Dom.md", "DOM.mdenc"),
        ("Dom.mdenc", "dom", Some(""), "dom.md", "Dom.mdenc"),
        ("Dom.encrypted", "Dom", Some(""), "Dom.md", "Dom.encrypted"),
        (
            "Dom.md.encrypted",
            "Dom",
            Some(""),
            "Dom.md",
            "Dom.md.encrypted",
        ),
        (
            "DOM.MD.ENCRYPTED",
            "dom",
            Some(""),
            "dom.md",
            "DOM.MD.ENCRYPTED",
        ),
        (
            "Z\u{0307}o\u{0301}\u{0142}w.mdenc",
            "Żółw",
            Some(""),
            "Żółw.md",
            "Żółw.mdenc",
        ),
        (
            "Żółw.mdenc",
            "Z\u{0307}o\u{0301}\u{0142}w",
            Some(""),
            "Żółw.md",
            "Żółw.mdenc",
        ),
        (
            "S\u{0301}wia\u{0328}teczny/Z\u{0307}o\u{0301}\u{0142}w.mdenc",
            "Żółw",
            Some("Świąteczny"),
            "Świąteczny/Żółw.md",
            "Świąteczny/Żółw.mdenc",
        ),
        (
            "Projekty/DOM.encrypted",
            "Projekty/Dom",
            Some(""),
            "Projekty/Dom.md",
            "Projekty/DOM.encrypted",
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
        (
            "journals/2026-12-24.md.encrypted",
            "2026-12-24",
            Some("journals"),
            "journals/2026-12-24.md",
            "journals/2026-12-24.md.encrypted",
        ),
    ];

    for &(encrypted, title, folder, plain_sibling, expected_path) in cases {
        let mut f = Fixture::open(&[(encrypted, CIPHER)]);
        let planned = planned_page(&mut f.vault, title, folder);
        assert!(
            planned.existing,
            "{encrypted} / {title}: planned_page must report existing=true, got {planned:?}"
        );
        assert_eq!(
            planned.path, expected_path,
            "{encrypted} / {title}: planned_page must point to encrypted note"
        );

        let created = create_page(&mut f.vault, title, folder, None, "- jawny tekst\n", USER);
        assert!(
            created.existing,
            "{encrypted} / {title}: create_page must report existing=true, got {created:?}"
        );
        assert_eq!(created.path, expected_path, "{encrypted} / {title}");
        assert!(
            !f.exists_behind(plain_sibling),
            "{encrypted} / {title}: plain sibling {plain_sibling} must not be created"
        );
        assert_eq!(
            f.read_str(encrypted),
            CIPHER,
            "{encrypted} / {title}: encrypted note bytes must stay untouched"
        );
    }
}

#[test]
fn create_page_numbering_skips_encrypted_numbered_twin() {
    // Plain `Dom.md` exists AND encrypted `Dom 2.mdenc` exists: creating a duplicate `"Dom"` must
    // skip `Dom 2.md` and create `Dom 3.md`, never writing a plain sibling beside `Dom 2.mdenc`.
    let mut f = Fixture::open(&[("Dom.md", "- pierwszy\n"), ("Dom 2.mdenc", CIPHER)]);
    let created = create_page(&mut f.vault, "Dom", Some(""), None, "- trzeci\n", USER);
    assert!(!created.existing);
    assert_eq!(created.path, "Dom 3.md");
    assert!(!f.exists_behind("Dom 2.md"));
    assert_eq!(f.read_str("Dom 2.mdenc"), CIPHER);
}

#[test]
fn rename_and_move_refuse_colliding_onto_encrypted_note() {
    let cases: &[(&str, &str, &str, &str)] = &[
        // (encrypted_on_disk, source_plain, new_title, forbidden_plain_target)
        ("Dom.mdenc", "Inna.md", "Dom", "Dom.md"),
        ("DOM.mdenc", "Inna.md", "Dom", "Dom.md"),
        ("Dom.encrypted", "Inna.md", "Dom", "Dom.md"),
        ("Dom.md.encrypted", "Inna.md", "Dom", "Dom.md"),
        (
            "Z\u{0307}o\u{0301}\u{0142}w.mdenc",
            "Inna.md",
            "Żółw",
            "Żółw.md",
        ),
        (
            "journals/2026-12-24.mdenc",
            "journals/Inna.md",
            "2026-12-24",
            "journals/2026-12-24.md",
        ),
        (
            "Journals/2026_12_24.mdenc",
            "journals/Inna.md",
            "2026-12-24",
            "journals/2026-12-24.md",
        ),
    ];

    for &(encrypted, source, new_title, forbidden) in cases {
        let mut env = Env::open(&[(encrypted, CIPHER), (source, "- jawny\n")]);
        let problem =
            relocation_problem(&mut env.fixture.vault, Some(&env.index), source, forbidden);
        assert_eq!(
            problem.kind,
            PathProblemKind::PageExists,
            "{encrypted}: relocation_problem must refuse {source} -> {forbidden}, got {problem:?}"
        );

        let res = rename_page(
            &mut env.fixture.vault,
            Some(&env.index),
            source,
            new_title,
            false,
            USER,
            None,
        );
        assert!(res.path.is_empty(), "{encrypted}: rename must be refused");
        assert_eq!(res.problem.kind, PathProblemKind::PageExists, "{encrypted}");
        assert!(
            !env.fixture.exists_behind(forbidden),
            "{encrypted}: {forbidden} must not exist"
        );
        assert!(
            env.fixture.exists_behind(source),
            "{encrypted}: source {source} must remain"
        );
        assert_eq!(env.fixture.read_str(encrypted), CIPHER);
    }

    // Moving a plain page into a folder where an encrypted note of that name lives.
    for &(encrypted, source, target_folder, forbidden) in &[
        ("Sub/DOM.mdenc", "Dom.md", "Sub", "Sub/Dom.md"),
        (
            "Sub/Z\u{0307}o\u{0301}\u{0142}w.encrypted",
            "Żółw.md",
            "Sub",
            "Sub/Żółw.md",
        ),
        (
            "journals/2026-12-24.mdenc",
            "2026-12-24.md",
            "journals",
            "journals/2026-12-24.md",
        ),
    ] {
        let mut f = Fixture::open(&[(encrypted, CIPHER), (source, "- jawny\n")]);
        let index = build_index(&mut f.vault);
        let res = move_path(
            &mut f.vault,
            Some(&index),
            source,
            target_folder,
            USER,
            None,
        );
        assert!(
            res.path.is_empty(),
            "{encrypted}: move into {target_folder} must be refused"
        );
        assert_eq!(res.problem.kind, PathProblemKind::PageExists, "{encrypted}");
        assert!(!f.exists_behind(forbidden));
        assert!(f.exists_behind(source));
        assert_eq!(f.read_str(encrypted), CIPHER);
    }
}

#[test]
fn creating_many_plain_pages_in_crowded_folder_stays_fast_and_catches_untracked_encrypted_collisions()
 {
    let seed: Vec<(String, &'static str)> = (0..400)
        .map(|i| (format!("Żółw {i}.md"), "- z synchronizacji\n"))
        .collect();
    let seed_refs: Vec<(&str, &str)> = seed.iter().map(|(p, c)| (p.as_str(), *c)).collect();
    let mut f = Fixture::open(&seed_refs);

    let start = Instant::now();
    for i in 0..120 {
        let title = format!("Karta Żółw {i}");
        let created = create_page(&mut f.vault, &title, Some(""), None, "- ą\n", USER);
        assert!(!created.existing, "{title}: {created:?}");
        assert_eq!(created.path, format!("Karta Żółw {i}.md"));
    }
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(3),
        "creating 120 plain pages in a 400-page folder took too long: {elapsed:?}"
    );

    // Drop untracked NFD `.mdenc` and legacy `.md.encrypted` files behind the vault's back into
    // the now 520-file directory; collision checks must still catch both without creating plain
    // `.md` siblings.
    let nfd_enc = "Z\u{0307}o\u{0301}\u{0142}w tajny.mdenc";
    let legacy_enc = "Sekret.md.encrypted";
    f.write_behind(nfd_enc, CIPHER.as_bytes());
    f.write_behind(legacy_enc, CIPHER.as_bytes());

    for (title, expected, forbidden, raw_disk) in [
        ("Żółw tajny", "Żółw tajny.mdenc", "Żółw tajny.md", nfd_enc),
        ("Sekret", "Sekret.md.encrypted", "Sekret.md", legacy_enc),
    ] {
        assert_eq!(
            resolve_encrypted_page_link(&mut f.vault, title, "").as_deref(),
            Some(expected),
            "{title}: resolve_encrypted_page_link must find untracked encrypted file"
        );
        let planned = planned_page(&mut f.vault, title, Some(""));
        assert!(planned.existing, "{title}: {planned:?}");
        assert_eq!(planned.path, expected);

        let created = create_page(&mut f.vault, title, Some(""), None, "- jawny\n", USER);
        assert!(created.existing, "{title}: {created:?}");
        assert_eq!(created.path, expected);
        assert!(!f.exists_behind(forbidden));
        assert_eq!(f.read_str(raw_disk), CIPHER);
    }
}
