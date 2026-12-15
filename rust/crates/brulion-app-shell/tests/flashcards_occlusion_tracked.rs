//! Picture occlusion cards and the recall fork's `tracked_files.json` through the shell's RPCs
//! (`docs/SYNTAX.md` §15 "Picture occlusion cards", "The recall fork's `tracked_files.json`").

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, FlashcardsDueResult, FlashcardsSaveOcclusionResult, FlashcardsStatsResult,
    PlatformKind, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use serde_json::json;

/// 2026-12-14 12:00 local, 11:00 UTC (Warsaw in winter).
fn shell_on(fs: &MemFs) -> AppShell {
    let dt = jiff::civil::date(2026, 12, 14).at(12, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_797_246_000_000));
    AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    )
}

fn due(shell: &mut AppShell) -> FlashcardsDueResult {
    serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap()
}

fn read(fs: &MemFs, path: &str) -> String {
    String::from_utf8(fs.read(path, 1 << 24).unwrap().unwrap()).unwrap()
}

const ANATOMIA: &str = "#fiszki\r\n\r\nSerce — budowa\r\n![[Serce.png]]\r\n%%occlusion 1 10 10 20 10;;Aorta;;tętnica%%\r\n%%occlusion 2 50 50 10 10;;Lewa komora%%\r\n%%occlusion 2 60 50 5 5;;Lewa komora%%\r\n\r\n![[Płuca.png]]\r\n\r\nżółw::turtle\r\n";

#[test]
fn picture_occlusion_cards_are_one_per_group_with_their_masks_and_pictures_listed() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Nauka");
    fs.write_file("/vault/Nauka/Anatomia.md", ANATOMIA.as_bytes(), None);
    let mut shell = shell_on(&fs);

    let d = due(&mut shell);
    assert_eq!(d.cards.len(), 3, "{:#?}", d.cards);
    let occl: Vec<_> = d.cards.iter().filter(|c| c.occlusion.is_some()).collect();
    assert_eq!(occl.len(), 2);
    let first = occl[0].occlusion.as_ref().unwrap();
    assert_eq!(first.image, "Serce.png");
    assert_eq!(first.image_line, 3);
    assert_eq!(first.group, 1);
    assert_eq!(first.caption, "Serce — budowa");
    assert_eq!(first.masks.len(), 3);
    assert_eq!(
        (
            first.masks[0].x,
            first.masks[0].width,
            first.masks[0].hint.as_str()
        ),
        (1000, 2000, "tętnica")
    );
    assert_eq!(occl[0].back, "Aorta");
    assert_eq!(occl[0].front, "Serce — budowa\n\n![[Serce.png]]");
    assert_eq!(occl[1].occlusion.as_ref().unwrap().group, 2);
    assert_eq!(occl[1].back, "Lewa komora, Lewa komora");
    assert_ne!(occl[0].id, occl[1].id);

    let images: Vec<(&str, usize, usize)> = d
        .occlusion_images
        .iter()
        .map(|i| (i.image.as_str(), i.image_line, i.masks.len()))
        .collect();
    assert_eq!(images, vec![("Serce.png", 3, 3), ("Płuca.png", 8, 0)]);

    // Masks drawn over the second picture are saved into the note, CRLF kept.
    let saved: FlashcardsSaveOcclusionResult = serde_json::from_value(
        shell
            .handle_rpc(
                "flashcards.saveOcclusion",
                json!({
                    "pageId": "Nauka/Anatomia.md",
                    "image": "Płuca.png",
                    "imageLine": 8,
                    "masks": [
                        {"group": 1, "x": 2550, "y": 1000, "width": 1500, "height": 2000, "label": "Płuco prawe"},
                        {"group": 2, "x": 6000, "y": 1000, "width": 1500, "height": 2000, "label": "Płuco lewe", "hint": "mniejsze"}
                    ]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(saved.changed);
    assert_eq!(saved.masks, 2);
    assert_eq!(
        read(&fs, "/vault/Nauka/Anatomia.md"),
        ANATOMIA.replace(
            "![[Płuca.png]]\r\n",
            "![[Płuca.png]]\r\n%%occlusion 1 25.5 10 15 20;;Płuco prawe%%\r\n%%occlusion 2 60 10 15 20;;Płuco lewe;;mniejsze%%\r\n"
        )
    );
    let d = due(&mut shell);
    assert_eq!(d.cards.len(), 5);
    // The id of a card stays when its masks move.
    assert!(d.cards.iter().any(|c| c.id == occl[0].id));

    // A stale line is refused, nothing written.
    let before = read(&fs, "/vault/Nauka/Anatomia.md");
    let err = shell.handle_rpc(
        "flashcards.saveOcclusion",
        json!({"pageId": "Nauka/Anatomia.md", "image": "Płuca.png", "imageLine": 3, "masks": []}),
    );
    assert!(err.is_err());
    assert_eq!(read(&fs, "/vault/Nauka/Anatomia.md"), before);
}

#[test]
fn reviewing_an_occlusion_card_writes_its_segment_in_the_notes_comment_order() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Mapa.md",
        "#flashcards\n\n![[Mapa Polski.png]]\n%%occlusion 2 40 20 10 8;;Łódź%%\n%%occlusion 1 10 10 5 5;;Szczecin%% <!--SR:!2026-12-20,6,250!2026-12-10,3,250-->\n"
            .as_bytes(),
        None,
    );
    let mut shell = shell_on(&fs);
    let d = due(&mut shell);
    // Group 1 (first segment) is not due till the 20th; group 2 (second) is due.
    assert_eq!(d.cards.len(), 1);
    let card = &d.cards[0];
    assert_eq!(card.occlusion.as_ref().unwrap().group, 2);
    assert_eq!(card.back, "Łódź");
    assert_eq!(card.state.as_deref(), Some("review"));
}

const STORE: &str = r##"{
    "queues": {"queue": [7, 8], "repeatQueue": [], "cramQueue": []},
    "items": [
        {"nextReview": 0, "ID": 0, "fileIndex": 0, "itemType": "note", "deckName": "default", "timesReviewed": 0, "timesCorrect": 0, "errorStreak": 0, "data": {}},
        {"nextReview": 1798617600000, "ID": 7, "fileIndex": 0, "itemType": "card", "deckName": "fiszki/hiszpański", "timesReviewed": 4, "timesCorrect": 4, "errorStreak": 0,
         "data": {"dueAt": "2026-12-30T08:00:00.000Z", "stability": 20.5, "difficulty": 4.1, "state": 2, "scheduledDays": 20, "learningStep": 0, "reps": 4, "lapses": 0, "lastReviewAt": "2026-12-10T08:00:00.000Z", "cardId": "7", "scheduleStatus": "review"}},
        {"nextReview": 1796112000000, "ID": 8, "fileIndex": 0, "itemType": "card", "deckName": "fiszki/hiszpański", "timesReviewed": 2, "timesCorrect": 1, "errorStreak": 1,
         "data": {"dueAt": "2026-12-01T08:00:00.000Z", "stability": 2.5, "difficulty": 7.75, "state": 2, "scheduledDays": 3, "learningStep": 0, "reps": 2, "lapses": 1, "lastReviewAt": "2026-11-28T08:00:00.000Z", "cardId": "8", "scheduleStatus": "review", "własne": "zostaje"}}
    ],
    "trackedFiles": [
        {"path": "Nauka/Hiszpański — słówka.md", "items": {"file": 0}, "tags": ["#fiszki"], "cardItems": [
            {"lineNo": 2, "cardTextHash": "000000", "itemIds": [7]},
            {"lineNo": 77, "cardTextHash": "152d7c", "itemIds": [8]}
        ]}
    ],
    "reviewedCounts": {},
    "mtime": 1796000000000
}"##;

const SLOWKA: &str = "#fiszki/hiszpański\n\nel perro::pies\nel gato::kot\n";

#[test]
fn the_recall_forks_tracked_files_state_schedules_cards_and_a_review_updates_only_its_item() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Nauka");
    fs.mkdir_p("/vault/.obsidian/plugins/obsidian-spaced-repetition-recall");
    fs.write_file(
        "/vault/Nauka/Hiszpański — słówka.md",
        SLOWKA.as_bytes(),
        None,
    );
    let store_path =
        "/vault/.obsidian/plugins/obsidian-spaced-repetition-recall/tracked_files.json";
    fs.write_file(store_path, STORE.as_bytes(), None);
    let mut shell = shell_on(&fs);

    let d = due(&mut shell);
    assert_eq!(d.cards.len(), 1, "{:#?}", d.cards);
    assert_eq!(d.cards[0].front, "el gato");
    assert_eq!(d.cards[0].state.as_deref(), Some("review"));
    let stats: FlashcardsStatsResult =
        serde_json::from_value(shell.handle_rpc("flashcards.stats", json!({})).unwrap()).unwrap();
    assert_eq!(
        (stats.total_cards, stats.new_count, stats.review_count),
        (2, 0, 2)
    );

    let id = d.cards[0].id.clone();
    shell
        .handle_rpc("flashcards.review", json!({"cardId": id, "rating": 3}))
        .unwrap();
    let after = read(&fs, store_path);
    assert_ne!(after, STORE);
    // Item 7 and everything outside item 8's own values stay byte for byte.
    let item7 = &STORE[STORE.find("{\"nextReview\": 1798617600000").unwrap()
        ..STORE.find("\"scheduleStatus\": \"review\"}}").unwrap()];
    assert!(after.contains(item7));
    assert!(after.contains("\"własne\": \"zostaje\""));
    assert!(after.contains("\"timesReviewed\": 3, \"timesCorrect\": 2, \"errorStreak\": 0"));
    assert!(after.contains("\"lastReviewAt\": \"2026-12-14T11:00:00.000Z\""));
    assert!(after.contains("\"reps\": 3, \"lapses\": 1"));
    assert!(after.ends_with("\"reviewedCounts\": {},\n    \"mtime\": 1796000000000\n}"));
    assert!(!after.contains("\"nextReview\": 1796112000000"));
    // No temporary file is left; the card is no longer due.
    assert!(
        fs.read(&format!("{store_path}.brulion-tmp"), 1024)
            .ok()
            .flatten()
            .is_none()
    );
    assert!(due(&mut shell).cards.is_empty());
}

#[test]
fn the_store_is_found_where_data_json_puts_it_and_a_broken_one_is_ignored() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Nauka");
    fs.mkdir_p("/vault/Powtórki");
    fs.mkdir_p("/vault/.obsidian/plugins/obsidian-spaced-repetition-recall");
    fs.write_file(
        "/vault/Nauka/Hiszpański — słówka.md",
        SLOWKA.as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/.obsidian/plugins/obsidian-spaced-repetition-recall/data.json",
        r#"{"settings": {"dataLocation": "In the folder specified below", "customFolder": "Powtórki/stan.json"}}"#
            .as_bytes(),
        None,
    );
    fs.write_file("/vault/Powtórki/stan.json", STORE.as_bytes(), None);
    let mut shell = shell_on(&fs);
    assert_eq!(due(&mut shell).cards.len(), 1);

    // A broken store: the cards are new, nothing is written to it.
    fs.write_file("/vault/Powtórki/stan.json", b"{\"items\": [", None);
    let mut shell = shell_on(&fs);
    let d = due(&mut shell);
    assert_eq!(d.cards.len(), 2);
    shell
        .handle_rpc(
            "flashcards.review",
            json!({"cardId": d.cards[0].id, "rating": 3}),
        )
        .unwrap();
    assert_eq!(read(&fs, "/vault/Powtórki/stan.json"), "{\"items\": [");
}
