//! `gym.summary`'s exercise photos and videos: the bundled catalog's free-exercise-db frames for
//! workout exercises and catalog items, and the media of exercise notes (`video::` / `media::`
//! properties, embedded attachments) — resolved inside the notebook, unsafe targets dropped.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, GymMediaKind, GymSummaryResult, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const FILES: &[(&str, &str)] = &[
    (
        "journals/2026-12-09.md",
        "- Trening A #trening\n  - [ ] [[Przysiad]] 100 kg 3×5\n  - [ ] [[Moje ćwiczenie]] 20 kg 3×10\n  - [ ] [[Rzut beretem]] 3×5\n",
    ),
    (
        "journals/2026-12-08.md",
        "- Zdjęcie z dnia ![[dzien.png]]\n",
    ),
    (
        "Ćwiczenia/Przysiad.md",
        "katalog:: back-squat\nvideo:: [[przysiad-bok.mp4]], https://youtu.be/abc\nmedia:: javascript:alert(1); ../poza.mp4; brak.webm\n\n- Technika ąćęłńóśźż ![[łydki.jpg]]\n\n```\n![[w-kodzie.mp4]]\n```\n",
    ),
    ("Moje ćwiczenie.md", "wideo:: moje.webm\n"),
    ("Notatka filmowa.md", "Wieczór filmowy ![[film.mp4]]\n"),
    (
        "Zły pomysł.md",
        "video:: javascript:alert(1), file:///etc/passwd.mp4, /etc/shadow.mp4, http://example.com/a.mp4, data:video/mp4;base64,AAAA\n",
    ),
];

const ATTACHMENTS: &[&str] = &[
    "assets/przysiad-bok.mp4",
    "Ćwiczenia/łydki.jpg",
    "w-kodzie.mp4",
    "moje.webm",
    "film.mp4",
    "dzien.png",
];

fn summary_json(lang: UiLanguage) -> Value {
    let fs = MemFs::new();
    fs.create_dir_all("/vault");
    for (path, content) in FILES {
        assert!(fs.write_file(&format!("/vault/{path}"), content.as_bytes(), None));
    }
    for path in ATTACHMENTS {
        assert!(fs.write_file(&format!("/vault/{path}"), b"\x00media", None));
    }
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 9).at(10, 0, 0, 0),
        1_796_810_400_000,
    ));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: lang,
            time_zone: TimeZone::UTC,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");
    shell
        .handle_rpc("gym.summary", json!({ "weeks": 4 }))
        .expect("gym.summary")
}

fn kinds(media: &[brulion_app_shell::GymMediaDto]) -> Vec<(GymMediaKind, &str, bool, bool)> {
    media
        .iter()
        .map(|m| (m.kind, m.src.as_str(), m.remote, m.missing))
        .collect()
}

#[test]
fn workout_exercises_carry_catalog_frames_and_note_media() {
    let raw = summary_json(UiLanguage::Pl);
    let summary: GymSummaryResult = serde_json::from_value(raw.clone()).expect("summary");
    let exercises = &summary.today_workouts[0].exercises;
    assert_eq!(exercises.len(), 3);

    let squat = &exercises[0];
    assert_eq!(squat.name, "Przysiad");
    assert_eq!(squat.catalog_id.as_deref(), Some("back-squat"));
    assert_eq!(squat.pictures.len(), 2);
    assert!(
        squat.pictures[0]
            .starts_with("https://raw.githubusercontent.com/yuhonas/free-exercise-db/")
    );
    assert!(squat.pictures[0].ends_with("/Barbell_Squat/0.jpg"));
    assert!(squat.pictures[1].ends_with("/Barbell_Squat/1.jpg"));
    assert_eq!(
        kinds(&squat.media),
        vec![
            (GymMediaKind::Video, "assets/przysiad-bok.mp4", false, false),
            (GymMediaKind::Link, "https://youtu.be/abc", true, false),
            (GymMediaKind::Video, "brak.webm", false, true),
            (GymMediaKind::Image, "Ćwiczenia/łydki.jpg", false, false),
        ]
    );
    assert_eq!(squat.media[1].label, "youtu.be");
    assert_eq!(squat.media[3].label, "łydki.jpg");

    let own = &exercises[1];
    assert_eq!(own.catalog_id, None);
    assert!(own.pictures.is_empty());
    assert_eq!(
        kinds(&own.media),
        vec![(GymMediaKind::Video, "moje.webm", false, false)]
    );

    let unknown = &exercises[2];
    assert_eq!(unknown.catalog_id, None);
    assert!(unknown.pictures.is_empty() && unknown.media.is_empty());

    // On the wire: camelCase, lower-case kinds, and no empty lists.
    let wire = &raw["todayWorkouts"][0]["exercises"];
    assert_eq!(wire[0]["catalogId"], "back-squat");
    assert_eq!(wire[0]["media"][0]["kind"], "video");
    assert_eq!(wire[0]["media"][1]["kind"], "link");
    assert!(wire[2].get("media").is_none());
    assert!(wire[2].get("pictures").is_none());
}

#[test]
fn catalog_items_and_exercise_notes_list_media_safely() {
    let summary: GymSummaryResult =
        serde_json::from_value(summary_json(UiLanguage::Pl)).expect("summary");

    // The built-in catalog's back squat: frames, and the note that names it with `katalog::`.
    let squat = summary
        .catalog
        .iter()
        .find(|c| c.id == "back-squat")
        .expect("back-squat in the catalog");
    assert_eq!(squat.name, "Przysiad ze sztangą");
    assert_eq!(squat.pictures.len(), 2);
    assert_eq!(squat.media.len(), 4);
    // Catalog frames for the others too, found by id or English name.
    assert!(
        summary
            .catalog
            .iter()
            .filter(|c| !c.pictures.is_empty())
            .count()
            >= 10
    );

    let names: Vec<&str> = summary
        .exercise_media
        .iter()
        .map(|n| n.name.as_str())
        .collect();
    assert!(names.contains(&"Przysiad"), "{names:?}");
    assert!(names.contains(&"Moje ćwiczenie"), "{names:?}");
    // A note that is no exercise's, a journal, and a note with only unsafe targets: none.
    for absent in ["Notatka filmowa", "Zły pomysł", "2026-12-08"] {
        assert!(!names.contains(&absent), "{absent} in {names:?}");
    }
    let squat_note = summary
        .exercise_media
        .iter()
        .find(|n| n.name == "Przysiad")
        .unwrap();
    assert_eq!(squat_note.page_id, "Ćwiczenia/Przysiad.md");
    assert_eq!(squat_note.catalog_id.as_deref(), Some("back-squat"));
    for note in &summary.exercise_media {
        for m in &note.media {
            assert!(
                !m.src.contains("..")
                    && !m.src.starts_with('/')
                    && !m.src.contains("javascript")
                    && !m.src.starts_with("http:")
                    && !m.src.starts_with("data:")
                    && !m.src.starts_with("file:"),
                "unsafe media {m:?}"
            );
            assert!(!m.src.contains("w-kodzie"), "embed inside code: {m:?}");
        }
    }
}

#[test]
fn english_catalog_names_find_the_same_frames() {
    let summary: GymSummaryResult =
        serde_json::from_value(summary_json(UiLanguage::En)).expect("summary");
    let squat = summary
        .catalog
        .iter()
        .find(|c| c.id == "back-squat")
        .unwrap();
    assert_eq!(squat.name, "Back Squat");
    assert_eq!(squat.pictures.len(), 2);
    assert_eq!(squat.media.len(), 4);
}
