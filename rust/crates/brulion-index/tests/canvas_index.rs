//! tst_index_canvas: canvases in the index (docs/SYNTAX.md §2 "Canvases") — a `.canvas` file is a
//! note of its cards' text: its file nodes and its text nodes' links are links (backlinks, the
//! graph), its words are searched, it is named by its file name like an attachment, nothing of a
//! note's tasks or reminders comes from it; a rename or move rewrites the paths and links in the
//! canvas file itself.

use brulion_index::access::describe_state;
use brulion_index::relocate::RelocationFile;
use brulion_index::{FileMove, VaultConfig, VaultIndex, reads_text};

const BOARD_PATH: &str = "Plany/Kuchnia.canvas";

fn board() -> String {
    concat!(
        "{\n\t\"nodes\":[\n",
        "\t\t{\"id\":\"g1\",\"type\":\"group\",\"x\":-420,\"y\":-320,\"width\":1380,\"height\":660,\"label\":",
        "\"Remont kuchni\"},\n",
        "\t\t{\"id\":\"t1\",\"type\":\"text\",\"text\":\"# Plan\\n\\n- [ ] zamówić płytki 📅 2026-11-21\\n- ",
        "przypomnienie ⏰ 2026-11-21 09:00\\n\\nZobacz [[Budżet domowy]] i ",
        "#remont\",\"x\":-400,\"y\":-280,\"width\":320,\"height\":240},\n",
        "\t\t{\"id\":\"f1\",\"type\":\"file\",\"file\":\"Projekty/",
        "Kuchnia.md\",\"x\":-40,\"y\":-280,\"width\":400,\"height\":400},\n",
        "\t\t{\"id\":\"f2\",\"type\":\"file\",\"file\":\"Projekty/",
        "Kuchnia.md\",\"subpath\":\"#Szafki\",\"x\":-40,\"y\":160,\"width\":400,\"height\":140},\n",
        "\t\t{\"id\":\"f3\",\"type\":\"file\",\"file\":\"assets/",
        "płytki.jpg\",\"x\":-400,\"y\":0,\"width\":320,\"height\":240},\n",
        "\t\t{\"id\":\"l1\",\"type\":\"link\",\"url\":\"https://example.com/",
        "sklep\",\"x\":520,\"y\":-280,\"width\":400,\"height\":200}\n",
        "\t],\n\t\"edges\":[\n",
        "\t\t{\"id\":\"e1\",\"fromNode\":\"t1\",\"fromSide\":\"right\",\"toNode\":\"f1\",\"toSide\":\"left\",",
        "\"label\":\"szczegóły zamówienia\"}\n",
        "\t]\n}"
    )
    .to_owned()
}

fn fill(index: &mut VaultIndex) {
    index.update(
        "Projekty/Kuchnia.md",
        "# Kuchnia\n\nPlan kuchni.\n\n## Szafki\n\nBiałe szafki.",
    );
    index.update("Budżet domowy.md", "# Budżet domowy\n\nKoszty remontu.");
    index.update(
        "Notatka.md",
        "Zobacz [[Plany/Kuchnia.canvas]] i [[Kuchnia]]. Plan Kuchnia na tablicy.",
    );
    index.update("assets/płytki.jpg", "");
    index.update(BOARD_PATH, &board());
}

fn filled() -> VaultIndex {
    let mut index = VaultIndex::default();
    fill(&mut index);
    index
}

/// The index keeps the canvas's file text (describe_state lists it).
fn has_source(index: &VaultIndex, path: &str) -> bool {
    describe_state(index)
        .iter()
        .any(|l| l.starts_with(&format!("canvas {path} ")))
}

fn sources(links: &[brulion_index::Backlink]) -> Vec<String> {
    links.iter().map(|b| b.path.to_string()).collect()
}

fn content(index: &VaultIndex, path: &str) -> String {
    index
        .content(path)
        .map(|c| c.to_string())
        .unwrap_or_default()
}

fn file_of<'a>(files: &'a [RelocationFile], path: &str) -> Option<&'a RelocationFile> {
    files.iter().find(|f| f.path == path)
}

#[test]
fn indexed_as_note() {
    let index = filled();
    assert!(reads_text(BOARD_PATH));
    assert!(!reads_text("assets/płytki.jpg"));
    let note = index.note(BOARD_PATH).expect("indexed");
    assert_eq!(note.title, "Kuchnia");
    assert!(index.paths().iter().any(|p| &**p == BOARD_PATH));
    assert!(!index.attachments().iter().any(|p| &**p == BOARD_PATH));
    // The content is the cards' text, never the JSON.
    assert!(content(&index, BOARD_PATH).starts_with("Remont kuchni\n\n# Plan"));
    assert!(!content(&index, BOARD_PATH).contains("\"nodes\""));
}

#[test]
fn links_and_backlinks() {
    let index = filled();
    let targets: Vec<String> = index
        .outgoing_links(BOARD_PATH)
        .iter()
        .map(|l| l.target.as_deref().unwrap_or("").to_owned())
        .collect();
    assert_eq!(
        targets,
        [
            "Budżet domowy.md",
            "Projekty/Kuchnia.md",
            "Projekty/Kuchnia.md",
            "assets/płytki.jpg"
        ]
    );
    assert_eq!(
        sources(&index.backlinks("Projekty/Kuchnia.md"))
            .iter()
            .filter(|p| *p == BOARD_PATH)
            .count(),
        2
    );
    assert!(sources(&index.backlinks("Budżet domowy.md")).contains(&BOARD_PATH.to_owned()));
    assert!(
        index
            .links_to("assets/płytki.jpg")
            .iter()
            .any(|p| &**p == BOARD_PATH)
    );
    // The canvas by its file name; its title alone names the page.
    assert_eq!(
        index.resolve_link("Plany/Kuchnia.canvas", "").as_deref(),
        Some(BOARD_PATH)
    );
    assert_eq!(
        index.resolve_link("Kuchnia.canvas", "").as_deref(),
        Some(BOARD_PATH)
    );
    assert_eq!(
        index.resolve_link("Kuchnia", "").as_deref(),
        Some("Projekty/Kuchnia.md")
    );
    assert!(sources(&index.backlinks(BOARD_PATH)).contains(&"Notatka.md".to_owned()));
    // In the graph: the canvas with its links.
    let g = index.graph(false, false);
    assert!(g.nodes.iter().any(|n| n.id == BOARD_PATH));
    assert!(
        g.edges
            .iter()
            .any(|e| e.source == BOARD_PATH && e.target == "Projekty/Kuchnia.md")
    );
}

#[test]
fn no_tasks_or_reminders() {
    let index = filled();
    assert!(index.tasks_of(BOARD_PATH).is_empty());
    assert!(index.reminders_of(BOARD_PATH).is_empty());
    assert!(index.tasks().iter().all(|t| &*t.path != BOARD_PATH));
    assert!(index.reminders().iter().all(|r| &*r.path != BOARD_PATH));
    // Its tags are the canvas's (Tags lists it).
    assert!(
        index
            .note(BOARD_PATH)
            .expect("indexed")
            .tags
            .contains(&"remont".to_owned())
    );
}

#[test]
fn searched() {
    let index = filled();
    let hits = index.search("płytki", 50);
    let hit = hits
        .iter()
        .find(|h| &*h.path == BOARD_PATH)
        .expect("the canvas is found");
    assert!(hit.excerpt.contains("zamówić"));
    // The excerpt's line leads to its card.
    let text = brulion_canvas::index_text_of_file(&board());
    assert_eq!(
        brulion_canvas::node_at_line(&text, hit.line.expect("a line")).map(|(n, _)| n),
        Some("t1".to_owned())
    );
    // An edge's label and a group's label are found too; JSON keys never.
    assert!(
        index
            .search("szczegóły zamówienia", 50)
            .iter()
            .any(|h| &*h.path == BOARD_PATH)
    );
    assert!(
        index
            .search("fromSide", 50)
            .iter()
            .all(|h| &*h.path != BOARD_PATH)
    );
}

#[test]
fn no_unlinked_mentions() {
    let mut index = filled();
    index.update(
        "Plany/Druga.canvas",
        "{\"nodes\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"Budżet domowy bez linku\",\"x\":0,\"y\":0,\"width\":250,\"height\":60}]}",
    );
    let refs = index.unlinked_references("Budżet domowy.md");
    assert!(refs.iter().all(|r| !r.path.ends_with(".canvas")));
}

#[test]
fn updates_and_renames() {
    let mut index = filled();
    let v = index.version();
    index.update(BOARD_PATH, &board()); // the same file: nothing
    assert_eq!(index.version(), v);
    let edited = board().replace("[[Budżet domowy]]", "[[Notatka]]");
    index.update(BOARD_PATH, &edited);
    assert!(index.version() > v);
    assert!(!sources(&index.backlinks("Budżet domowy.md")).contains(&BOARD_PATH.to_owned()));
    assert!(sources(&index.backlinks("Notatka.md")).contains(&BOARD_PATH.to_owned()));
    // A move of the canvas (the vault already moved it).
    index.rename(BOARD_PATH, "Archiwum/Kuchnia.canvas", &edited);
    assert!(index.note(BOARD_PATH).is_none());
    assert!(index.note("Archiwum/Kuchnia.canvas").is_some());
    assert!(
        sources(&index.backlinks("Notatka.md")).contains(&"Archiwum/Kuchnia.canvas".to_owned())
    );
    assert!(!has_source(&index, BOARD_PATH));
    index.remove("Archiwum/Kuchnia.canvas");
    assert!(!index.contains("Archiwum/Kuchnia.canvas"));
    assert!(!has_source(&index, "Archiwum/Kuchnia.canvas"));
}

#[test]
fn broken_canvas() {
    let mut index = VaultIndex::default();
    index.update("Zepsuta.canvas", "{\"nodes\":[");
    assert!(index.note("Zepsuta.canvas").is_some());
    assert!(content(&index, "Zepsuta.canvas").is_empty());
    assert!(index.outgoing_links("Zepsuta.canvas").is_empty());
}

#[test]
fn prepared_like_updated() {
    // The loader's way (prepare on a worker, update_prepared here) gives the same index.
    let a = filled();
    let mut b = VaultIndex::default();
    b.update(
        "Projekty/Kuchnia.md",
        "# Kuchnia\n\nPlan kuchni.\n\n## Szafki\n\nBiałe szafki.",
    );
    b.update("Budżet domowy.md", "# Budżet domowy\n\nKoszty remontu.");
    b.update(
        "Notatka.md",
        "Zobacz [[Plany/Kuchnia.canvas]] i [[Kuchnia]]. Plan Kuchnia na tablicy.",
    );
    b.update("assets/płytki.jpg", "");
    let prepared = VaultIndex::prepare(BOARD_PATH, &board(), b.config(), &jiff::tz::TimeZone::UTC);
    assert_eq!(prepared.text(), content(&a, BOARD_PATH));
    b.update_prepared(prepared, None);
    assert_eq!(describe_state(&b), describe_state(&a));
    let v = b.version();
    b.update_prepared(
        VaultIndex::prepare(BOARD_PATH, &board(), b.config(), &jiff::tz::TimeZone::UTC),
        None,
    );
    assert_eq!(b.version(), v); // the same file again: nothing
    // A changed config parses the canvas again from its file.
    let config = VaultConfig {
        journals_folder: "dziennik".into(),
        ..b.config().clone()
    };
    b.set_config(config);
    assert_eq!(content(&b, BOARD_PATH), content(&a, BOARD_PATH));
}

#[test]
fn move_page_rewrites_canvas() {
    let index = filled();
    let plan = index.plan_relocation(&[FileMove {
        from: "Projekty/Kuchnia.md".into(),
        to: "Archiwum/Kuchnia.md".into(),
    }]);
    let f = file_of(plan.files(), BOARD_PATH).expect("the canvas is rewritten");
    assert_eq!(f.before, board()); // the file's JSON, for the compare-and-swap
    assert_eq!(f.links, 2);
    assert!(
        f.after.contains(
            "{\"id\":\"f1\",\"type\":\"file\",\"file\":\"Archiwum/Kuchnia.md\",\"x\":-40"
        )
    );
    assert!(
        f.after
            .contains("\"file\":\"Archiwum/Kuchnia.md\",\"subpath\":\"#Szafki\"")
    );
    // Every other line as it was.
    assert_eq!(f.after.matches('\n').count(), board().matches('\n').count());
    assert!(f.after.contains("\"file\":\"assets/płytki.jpg\""));
    // The file as read after the move: the same rewrite.
    assert_eq!(plan.rewrite(BOARD_PATH, &board()), f.after);
    assert!(brulion_canvas::read_canvas(&f.after).is_ok());
}

#[test]
fn rename_page_rewrites_text_links() {
    let index = filled();
    let plan = index.plan_relocation(&[FileMove {
        from: "Budżet domowy.md".into(),
        to: "Finanse/Wydatki.md".into(),
    }]);
    let f = file_of(plan.files(), BOARD_PATH).expect("the canvas is rewritten");
    assert_eq!(f.links, 1);
    assert!(f.after.contains("Zobacz [[Wydatki]] i #remont"));
    // A canvas edited since the plan: the rewrite applied to what it holds now.
    let now = board().replace("\"x\":520", "\"x\":600");
    let rewritten = plan.rewrite(BOARD_PATH, &now);
    assert!(rewritten.contains("[[Wydatki]]"));
    assert!(rewritten.contains("\"x\":600"));
}

#[test]
fn folder_move_rewrites_paths() {
    let index = filled();
    let plan = index.plan_relocation(&[
        FileMove {
            from: "assets/płytki.jpg".into(),
            to: "zdjęcia/płytki.jpg".into(),
        },
        FileMove {
            from: "Projekty/Kuchnia.md".into(),
            to: "Stare/Projekty/Kuchnia.md".into(),
        },
    ]);
    let f = file_of(plan.files(), BOARD_PATH).expect("the canvas is rewritten");
    assert_eq!(f.links, 3);
    assert!(f.after.contains("\"file\":\"zdjęcia/płytki.jpg\""));
    assert_eq!(
        f.after
            .matches("\"file\":\"Stare/Projekty/Kuchnia.md\"")
            .count(),
        2
    );
}

#[test]
fn moved_canvas_itself() {
    let index = filled();
    // The note linking to the canvas follows it; the canvas's own exact paths stay.
    let plan = index.plan_relocation(&[FileMove {
        from: BOARD_PATH.into(),
        to: "Archiwum/Kuchnia.canvas".into(),
    }]);
    let note = file_of(plan.files(), "Notatka.md").expect("the note is rewritten");
    assert!(note.after.contains("[[Archiwum/Kuchnia.canvas]]"));
    assert!(file_of(plan.files(), BOARD_PATH).is_none());
}

#[test]
fn group_background_backlink_and_rename() {
    let json = "{\n\
\t\"nodes\":[\n\
\t\t{\"id\":\"g1\",\"type\":\"group\",\"x\":0,\"y\":0,\"width\":400,\"height\":300,\"label\":\"Grupa\",\"background\":\"assets/tło.png\",\"backgroundStyle\":\"cover\"},\n\
\t\t{\"id\":\"g2\",\"type\":\"group\",\"x\":450,\"y\":0,\"width\":400,\"height\":300,\"background\":\"a/[Szkic] 1.png\"},\n\
\t\t{\"id\":\"t1\",\"type\":\"text\",\"text\":\"Bez zmian\",\"x\":0,\"y\":350,\"width\":200,\"height\":60}\n\
\t],\n\
\t\"edges\":[],\n\
\t\"metadata\":{\"custom\":true}\n\
}\n";
    let mut index = VaultIndex::default();
    index.update("assets/tło.png", "");
    index.update("a/[Szkic] 1.png", "");
    index.update("Plany/Tło.canvas", json);

    assert!(sources(&index.backlinks("assets/tło.png")).contains(&"Plany/Tło.canvas".to_owned()));
    assert!(sources(&index.backlinks("a/[Szkic] 1.png")).contains(&"Plany/Tło.canvas".to_owned()));

    let plan = index.plan_relocation(&[FileMove {
        from: "assets/tło.png".into(),
        to: "obrazy/nowe-tło.png".into(),
    }]);
    let f = file_of(plan.files(), "Plany/Tło.canvas").expect("the canvas is rewritten");
    assert_eq!(f.links, 1);
    let expected = json.replace(
        "\"background\":\"assets/tło.png\"",
        "\"background\":\"obrazy/nowe-tło.png\"",
    );
    assert_eq!(f.after, expected);

    let plan_brackets = index.plan_relocation(&[FileMove {
        from: "a/[Szkic] 1.png".into(),
        to: "b/[Szkic] 2.png".into(),
    }]);
    let f2 = file_of(plan_brackets.files(), "Plany/Tło.canvas").expect("the canvas is rewritten");
    assert_eq!(f2.links, 1);
    let expected2 = json.replace(
        "\"background\":\"a/[Szkic] 1.png\"",
        "\"background\":\"b/[Szkic] 2.png\"",
    );
    assert_eq!(f2.after, expected2);
}

/// The cards after a group (and a card) that leaves something open are linked, found and tagged as
/// any other.
#[test]
fn what_a_label_or_a_card_leaves_open_hides_no_other_card() {
    for leaky in [
        "```",
        "~~~",
        "%%",
        "$$",
        "<!--",
        "pierwsza\\ndruga",
        "<pre>",
        "[",
    ] {
        let mut index = VaultIndex::default();
        index.update("Łąka.md", "- trawa");
        index.update("Gęś.md", "- pióro");
        index.update("assets/tło.png", "");
        let board = format!(
            r##"{{"nodes":[
{{"id":"g","type":"group","label":"{leaky}","x":0,"y":0,"width":900,"height":900}},
{{"id":"o","type":"text","text":"{leaky}","x":0,"y":0,"width":90,"height":90}},
{{"id":"t","type":"text","text":"Zobacz [[Łąka]], źdźbło #ogród","x":0,"y":0,"width":90,"height":90}},
{{"id":"f","type":"file","file":"Gęś.md","x":0,"y":0,"width":90,"height":90}},
{{"id":"p","type":"file","file":"assets/tło.png","x":0,"y":0,"width":90,"height":90}}
],"edges":[]}}"##
        );
        index.update("Plany/Ogród.canvas", &board);
        for path in ["Łąka.md", "Gęś.md", "assets/tło.png"] {
            assert_eq!(
                sources(&index.backlinks(path)),
                ["Plany/Ogród.canvas"],
                "{path} after {leaky:?}"
            );
        }
        assert_eq!(index.search("źdźbło", 10).len(), 1, "{leaky:?}");
        assert!(index.tags().iter().any(|t| t.tag == "ogród"), "{leaky:?}");
    }
}
