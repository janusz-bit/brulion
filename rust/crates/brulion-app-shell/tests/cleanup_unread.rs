//! What the clean-up does with files that can name others and that it cannot read: nothing such a
//! file may name is offered for the trash, it says which file it was, and what is moved is looked
//! at once more (docs/UI.md "Cleaning up").

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, CleanupScanResult, CleanupTrashResult, CleanupUnreadReason as Reason, PlatformKind,
    ShellConfig, ShellEvent, UiLanguage,
};
use brulion_drawing::Drawing;
use brulion_drawing::drawingfile::{FileFormat, new_drawing_file, read_drawing_file};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const PASSWORD: &str = "Źdźbło trawy";
const PICTURE: &str = "assets/Zdjęcie żółwia.png";
const PAGE: &str = "Łąka.md";
/// Nothing ever names these two.
const ORPHAN_PICTURE: &str = "assets/sierota.png";
const ORPHAN_PAGE: &str = "Sierota.md";

struct App {
    fs: MemFs,
    clock: Arc<FixedClock>,
    shell: AppShell,
}

impl App {
    fn new(files: &[(&str, &[u8])]) -> Self {
        let fs = MemFs::new();
        fs.mkdir_p("/vault");
        for (path, bytes) in [
            (PICTURE, b"\x89PNG-a".as_slice()),
            (PAGE, b"- trawa\n"),
            (ORPHAN_PICTURE, b"\x89PNG-b"),
            (ORPHAN_PAGE, b"- nic\n"),
        ]
        .iter()
        .chain(files)
        {
            write(&fs, path, bytes);
        }
        let clock = Arc::new(FixedClock::new(
            jiff::civil::date(2026, 12, 25).at(10, 0, 0, 0),
            1_798_192_800_000,
        ));
        let shell = AppShell::new(
            Arc::new(fs.clone()),
            clock.clone(),
            ShellConfig {
                platform: PlatformKind::Linux,
                language: UiLanguage::Pl,
                vault_path: Some("/vault".to_string()),
                ..ShellConfig::default()
            },
        );
        Self { fs, clock, shell }
    }

    fn rpc<T: DeserializeOwned>(&mut self, method: &str, params: Value) -> T {
        let value = self
            .shell
            .handle_rpc(method, params)
            .unwrap_or_else(|e| panic!("{method}: {e:?}"));
        serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: {e}"))
    }

    fn scan(&mut self) -> CleanupScanResult {
        self.rpc("cleanup.scan", json!({}))
    }

    fn trash(&mut self, paths: &[&str]) -> CleanupTrashResult {
        self.rpc("cleanup.trash", json!({ "paths": paths }))
    }
}

/// Another program writes a file.
fn write(fs: &MemFs, path: &str, bytes: &[u8]) {
    let path = format!("/vault/{path}");
    fs.mkdir_p(path.rsplit_once('/').expect("a folder").0);
    assert!(fs.write_file(&path, bytes, None), "{path}");
}

fn offered(scan: &CleanupScanResult) -> Vec<&str> {
    let mut paths: Vec<&str> = scan.items.iter().map(|i| i.path.as_str()).collect();
    paths.sort_unstable();
    paths
}

fn unread(scan: &CleanupScanResult) -> Vec<(&str, Reason)> {
    scan.unread
        .iter()
        .map(|f| (f.path.as_str(), f.reason))
        .collect()
}

/// What nothing names is offered, and nothing else.
const ORPHANS: [&str; 2] = [ORPHAN_PAGE, ORPHAN_PICTURE];
const ALL: [&str; 4] = [ORPHAN_PAGE, PICTURE, ORPHAN_PICTURE, PAGE];

fn board() -> String {
    format!(
        "{{\n\t\"nodes\":[\n\t\t{{\"id\":\"a\",\"type\":\"file\",\"file\":\"{PICTURE}\",\"x\":0,\"y\":0,\
         \"width\":90,\"height\":90}},\n\t\t{{\"id\":\"b\",\"type\":\"text\",\"text\":\"Zob. [[Łąka]]\",\
         \"x\":0,\"y\":0,\"width\":90,\"height\":90}}\n\t],\n\t\"edges\":[]\n}}"
    )
}

/// The board as two devices left it, with the marks of a conflict in it.
fn board_with_conflict() -> String {
    board().replace(
        "\t\t{\"id\":\"b\"",
        "<<<<<<< HEAD\n\t\t{\"id\":\"c\",\"type\":\"text\",\"text\":\"moje\",\"x\":0,\"y\":0,\"width\":1,\
         \"height\":1},\n=======\n\t\t{\"id\":\"d\",\n>>>>>>> telefon\n\t\t{\"id\":\"b\"",
    )
}

fn board_over_the_limit() -> String {
    let many =
        "{\"id\":\"\",\"type\":\"text\",\"text\":\"a\",\"x\":0,\"y\":0,\"width\":1,\"height\":1},"
            .repeat(10_000);
    board().replacen("\"nodes\":[", &format!("\"nodes\":[{many}"), 1)
}

/// Without a byte order mark.
fn in_utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn a_notebook_that_reads_well_offers_every_orphan() {
    let mut app = App::new(&[]);
    let scan = app.scan();
    assert_eq!(offered(&scan), ALL);
    assert!(scan.unread.is_empty() && !scan.uncertain);
    assert_eq!((scan.locked_notes, scan.withheld), (0, 0));

    // What a board that reads names is not offered, with a byte order mark, too.
    for text in [board(), format!("\u{feff}{}", board())] {
        let mut app = App::new(&[("Plany/Ogród.canvas", text.as_bytes())]);
        let scan = app.scan();
        assert_eq!(offered(&scan), ORPHANS);
        assert!(scan.unread.is_empty() && !scan.uncertain);
    }
    // An empty board names nothing.
    for text in ["", " \n", "{}", "{\"nodes\":[],\"edges\":[]}"] {
        let mut app = App::new(&[("Pusta.canvas", text.as_bytes())]);
        let scan = app.scan();
        assert_eq!(offered(&scan), ALL, "{text:?}");
        assert!(scan.unread.is_empty(), "{text:?}");
    }
}

/// The whole text is there, so what it does not name is an orphan all the same.
#[test]
fn what_a_whole_file_that_does_not_read_names_is_not_offered() {
    let (conflict, large) = (board_with_conflict(), board_over_the_limit());
    let odd = board().replace("\"nodes\":[", "\"nodes\":[1,");
    let windows_1250 = b"- zob. [[\xA3\xB9ka]] i ![[Zdj\xEAcie \xBF\xF3\xB3wia.png]]\n";
    let mut utf16 = vec![0xFF, 0xFE];
    for unit in "- zob. [[Łąka]] i ![[Zdjęcie żółwia.png]]\n".encode_utf16() {
        utf16.extend(unit.to_le_bytes());
    }
    let mut broken_byte = board().into_bytes();
    let at = board().find("Zob.").expect("the card");
    broken_byte[at] = 0xFF;
    let escaped = r#"{"nodes":[{"file":"assets\/Zdj\u0119cie \u017c\u00f3\u0142wia.png"},{"text":"[[\u0141\u0105ka]]"}],}"#;
    let drawing = format!(
        "---\nexcalidraw-plugin: parsed\n---\n# Excalidraw Data\n## Text Elements\n[[Łąka]] ^a1\n\n\
         ## Embedded Files\nab12: [[{PICTURE}]]\n\n%%\n## Drawing\n```compressed-json\nN4Kzepsute!\n```\n%%\n"
    );
    let scene = format!(
        "{{\"type\":\"excalidraw\",\"elements\":[{{\"link\":\"[[Łąka]]\"}},,{{\"link\":\"[[{PICTURE}]]\"}}]}}"
    );
    let rows: &[(&str, &[u8], Reason)] = &[
        ("Ogród.canvas", conflict.as_bytes(), Reason::Damaged),
        ("Ogród.canvas", large.as_bytes(), Reason::TooLarge),
        ("Ogród.canvas", escaped.as_bytes(), Reason::Damaged),
        ("Ogród.canvas", odd.as_bytes(), Reason::Damaged),
        ("Ogród.canvas", &broken_byte, Reason::NotUtf8),
        ("Notatka.md", windows_1250, Reason::NotUtf8),
        ("Notatka.md", &utf16, Reason::NotUtf8),
        ("templates/Spotkanie.md", windows_1250, Reason::NotUtf8),
        ("Rysunek.excalidraw.md", drawing.as_bytes(), Reason::Damaged),
        ("Rysunek.excalidraw", scene.as_bytes(), Reason::Damaged),
        (
            "Lista.base",
            b"filters: 'file.hasLink(\"\xA3\xB9ka\")'\nimage: Zdj\xEAcie \xBF\xF3\xB3wia.png\n",
            Reason::NotUtf8,
        ),
    ];
    for (i, (path, bytes, reason)) in rows.iter().enumerate() {
        let mut app = App::new(&[(path, bytes)]);
        let scan = app.scan();
        assert_eq!(unread(&scan), [(*path, *reason)], "{i} {path}");
        assert_eq!(offered(&scan), ORPHANS, "{i} {path}");
        // (Of the board with a broken byte and of the plugin's drawing the index has the links.)
        let withheld = match *bytes {
            b if b == broken_byte || b == drawing.as_bytes() => 0,
            b if b == utf16 => 3, // the note itself, too: no link of it is known
            _ => 2,
        };
        assert_eq!(
            (scan.withheld, scan.uncertain),
            (withheld, false),
            "{i} {path}"
        );
        assert_eq!(scan.total_bytes, 12, "{i} {path}");
    }
}

/// A part is missing: what the rest names stays, and the scan says that there may be more.
#[test]
fn what_is_left_of_a_file_names_is_not_offered_and_the_rest_is_told() {
    let whole = board();
    let utf16 = in_utf16("- [[Łąka]]\n");
    let utf16_board = in_utf16(&whole);
    let hole = whole.replacen(&whole[20..70], "", 1);
    let mut zeros = whole.clone().into_bytes();
    zeros[40..60].fill(0);
    let conflict = board_with_conflict();
    let conflict = &conflict[..conflict.find("{\"id\":\"b\"").expect("the last card")];
    let drawing =
        "---\nexcalidraw-plugin: parsed\n---\n# Excalidraw Data\n## Text Elements\nabc ^a1\n";
    let mut svg = new_drawing_file(FileFormat::Svg, &Drawing::default());
    let payload = b"<!-- payload-start -->";
    let at = svg
        .windows(payload.len())
        .position(|w| w == payload)
        .expect("a scene")
        + payload.len();
    svg.splice(at..at + 8, *b"%%%%%%%%");
    let rows: &[(&str, &[u8], Reason, &[&str])] = &[
        (
            "Ogród.canvas",
            &whole.as_bytes()[..60],
            Reason::CutShort,
            &[PICTURE],
        ),
        ("Ogród.canvas", b"{\"nodes\":[", Reason::CutShort, &[]),
        (
            "Ogród.canvas",
            &whole.as_bytes()[60..],
            Reason::CutShort,
            &[PICTURE, PAGE],
        ),
        ("Ogród.canvas", &[0; 400], Reason::Damaged, &[]),
        ("Notatka.md", &[0; 300], Reason::Damaged, &[]),
        ("Notatka.md", &utf16, Reason::Damaged, &[PAGE]),
        (
            "Ogród.canvas",
            &utf16_board,
            Reason::Damaged,
            &[PICTURE, PAGE],
        ),
        // A piece out of the middle, zeros in its place, the end lost after a conflict.
        ("Ogród.canvas", hole.as_bytes(), Reason::CutShort, &[PAGE]),
        ("Ogród.canvas", &zeros, Reason::Damaged, &[PICTURE, PAGE]),
        (
            "Ogród.canvas",
            conflict.as_bytes(),
            Reason::CutShort,
            &[PICTURE],
        ),
        (
            "Obraz.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><met",
            Reason::CutShort,
            &[],
        ),
        (
            "Rysunek.excalidraw.md",
            drawing.as_bytes(),
            Reason::CutShort,
            &[],
        ),
        (
            "Rysunek.excalidraw",
            b"{\"type\":\"excalidraw\",\"elements\":[{\"link\":\"[[\\u0141\\u0105ka]]\",",
            Reason::CutShort,
            &[PAGE],
        ),
        ("Rysunek.svg", &svg, Reason::Damaged, &[]),
        (
            ".brulion/config.json",
            b"{\"templatesFolder\": \"Szab",
            Reason::Damaged,
            &[],
        ),
    ];
    for (i, (path, bytes, reason, kept)) in rows.iter().enumerate() {
        let mut app = App::new(&[(path, bytes)]);
        let scan = app.scan();
        assert_eq!(unread(&scan), [(*path, *reason)], "{i} {path}");
        assert!(scan.unread[0].names_unknown && scan.uncertain, "{i} {path}");
        let expected: Vec<&str> = ALL.into_iter().filter(|p| !kept.contains(p)).collect();
        assert_eq!(offered(&scan), expected, "{i} {path}");
        // Mended, it holds nothing back any more.
        let mended: &[u8] = if path.ends_with(".json") { b"{}" } else { b"" };
        write(&app.fs, path, mended);
        let scan = app.scan();
        let mut left = offered(&scan);
        left.retain(|p| p != path); // (the file itself, empty now)
        assert_eq!(left, ALL, "{i} {path}");
        assert!(scan.unread.is_empty(), "{i} {path}");
    }
}

#[test]
fn a_file_that_does_not_open_is_told() {
    for path in [
        "Notatka.md",
        "Ogród.canvas",
        "Lista.base",
        "Rysunek.excalidraw",
        "Obraz.svg",
    ] {
        let mut app = App::new(&[(path, b"")]);
        write(&app.fs, path, "zob. [[Łąka]]".as_bytes());
        let full = format!("/vault/{path}");
        assert!(app.fs.set_permissions(&full, false, true, false), "{path}");
        let scan = app.scan();
        assert_eq!(unread(&scan), [(path, Reason::Unreadable)], "{path}");
        assert!(scan.uncertain, "{path}");
        assert_eq!(offered(&scan), ALL, "{path}");
    }
}

/// These read well, though the index takes no links from them, or not all.
#[test]
fn what_files_beside_the_index_name_is_not_offered() {
    let whole = board();
    let scene = format!(
        "{{\"type\":\"excalidraw\",\"version\":2,\"elements\":[{{\"id\":\"a\",\"type\":\"rectangle\",\"x\":0,\
         \"y\":0,\"width\":9,\"height\":9,\"link\":\"[[Łąka]]\"}},{{\"id\":\"b\",\"type\":\"rectangle\",\"x\":0,\
         \"y\":0,\"width\":9,\"height\":9,\"link\":\"[[{PICTURE}]]\"}}]}}"
    );
    let drawing = read_drawing_file(scene.as_bytes())
        .expect("a drawing")
        .drawing;
    let svg = new_drawing_file(FileFormat::Svg, &drawing);
    let markdown = new_drawing_file(FileFormat::ExcalidrawMarkdown, &drawing);
    let links = format!("- [[Łąka]] ![[{PICTURE}]]\n");
    let rows: &[(&str, &[u8])] = &[
        ("Rysunek.excalidraw", scene.as_bytes()),
        ("Rysunek.svg", &svg),
        ("Rysunek.excalidraw.md", &markdown),
        (
            "Lista.base",
            "filters:\n  and:\n    - file.hasLink(\"Łąka\")\ncover: 'Zdjęcie żółwia.png'\n"
                .as_bytes(),
        ),
        (
            "Dom.sync-conflict-20261224-101010-ABCDEFG.md",
            links.as_bytes(),
        ),
        (
            "Ogród.sync-conflict-20261224-101010-ABCDEFG.canvas",
            whole.as_bytes(),
        ),
        ("templates/Spotkanie.md", links.as_bytes()),
        ("assets/Umowa.pdf.md", links.as_bytes()),
        ("Ustawienia.md", links.as_bytes()),
        ("journals/2026-12-24.md", links.as_bytes()),
    ];
    for (path, bytes) in rows {
        let mut app = App::new(&[(path, bytes)]);
        let scan = app.scan();
        assert_eq!(offered(&scan), ORPHANS, "{path}");
        assert!(scan.unread.is_empty(), "{path}: {:?}", scan.unread);
    }
}

#[test]
fn an_ordinary_word_in_a_base_or_a_drawing_keeps_no_page() {
    let mut app = App::new(&[
        (
            "Lista.base",
            "views:\n  - type: table\n    order:\n      - łąka\n".as_bytes(),
        ),
        (
            "Rysunek.excalidraw",
            "{\"type\":\"excalidraw\",\"elements\":[{\"text\":\"moja łąka wiosną\"}]}".as_bytes(),
        ),
    ]);
    assert_eq!(offered(&app.scan()), ALL);
}

#[test]
fn locked_notes_are_counted_and_not_named() {
    let text = format!("- [[Łąka]] ![[{PICTURE}]]\n");
    let mut app = App::new(&[
        ("Sejf.md", text.as_bytes()),
        ("Drugi sejf.md", b"- [[Sierota]]\n"),
    ]);
    for page in ["Sejf.md", "Drugi sejf.md"] {
        let _: Value = app.rpc(
            "encryption.encryptNote",
            json!({ "pageId": page, "password": PASSWORD }),
        );
    }
    let _: Value = app.rpc("encryption.lockNote", json!({}));

    let answer: Value = app.rpc("cleanup.scan", json!({}));
    let scan: CleanupScanResult = serde_json::from_value(answer.clone()).unwrap();
    assert_eq!((scan.locked_notes, scan.uncertain), (2, true));
    assert_eq!(offered(&scan), ALL);
    assert!(scan.unread.is_empty());
    let told = answer.to_string();
    for secret in ["ejf", "[["] {
        assert!(!told.contains(secret), "{told}");
    }
    // One password opens both notes, as it does in the app: what they name stays, the rest is
    // offered.
    let done: Value = app.rpc(
        "encryption.unlockNote",
        json!({ "pageId": "Sejf.mdenc", "password": PASSWORD }),
    );
    assert_eq!(done["ok"], true);
    let scan = app.scan();
    assert_eq!((scan.locked_notes, scan.uncertain), (0, false));
    assert_eq!(offered(&scan), [ORPHAN_PICTURE]);
}

#[test]
fn a_locked_passage_is_counted_unless_it_is_shown_as_code() {
    let mut app = App::new(&[("Bank.md", b"- a\n")]);
    let sealed: Value = app.rpc(
        "encryption.encryptInline",
        json!({ "pageId": "Bank.md", "text": "zob. [[Łąka]]", "password": PASSWORD }),
    );
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    let fragment = sealed
        .as_object()
        .unwrap()
        .values()
        .filter_map(Value::as_str)
        .find(|s| s.contains('🔐'))
        .expect("a passage")
        .to_owned();
    let card = json!({ "nodes": [{ "id": "a", "type": "text", "text": fragment, "x": 0, "y": 0, "width": 9, "height": 9 }] });
    for (path, text) in [
        ("Bank.md", format!("- Hasło: {fragment}\n")),
        ("Ogród.canvas", card.to_string()),
    ] {
        write(&app.fs, path, text.as_bytes());
        let scan = app.scan();
        assert_eq!((scan.locked_notes, scan.uncertain), (1, true), "{path}");
        write(&app.fs, path, b"");
    }
    for text in [
        format!("- Tak wygląda: `{fragment}`\n"),
        format!("```\n{fragment}\n```\n"),
    ] {
        write(&app.fs, "Bank.md", text.as_bytes());
        let scan = app.scan();
        assert_eq!(scan.locked_notes, 0, "{text}");
        assert!(offered(&scan).contains(&PAGE), "{text}");
    }
}

/// Between the scan and "Move to trash" another device or program was at work.
#[test]
fn what_got_a_link_since_the_scan_stays() {
    let mut app = App::new(&[("Ogród.canvas", b"")]);
    assert_eq!(offered(&app.scan()), ALL);
    app.shell.drain_events();
    write(&app.fs, "Nowa.md", format!("- ![[{PICTURE}]]\n").as_bytes());
    let moved = app.trash(&[
        PICTURE,
        ORPHAN_PICTURE,
        "nie ma.png",
        ".brulion/config.json",
    ]);
    assert_eq!(moved.trashed_paths, [ORPHAN_PICTURE]);
    assert_eq!(moved.trashed_count, 1);
    assert_eq!(moved.kept_paths, [PICTURE]);
    assert!(app.fs.file(&format!("/vault/{PICTURE}")).is_some());
    // The windows hear of the note that came in.
    assert!(
        app.shell
            .drain_events()
            .iter()
            .any(|e| matches!(e, ShellEvent::VaultChanged { .. }))
    );

    // A board that names the page came in, half of it.
    let half = board();
    let half = &half[..half.find("Łąka").expect("the link") + 6];
    write(&app.fs, "Ogród.canvas", half.as_bytes());
    // (Something cannot be read by now, which the window has not told of: nothing moves.)
    let moved = app.trash(&[PAGE, ORPHAN_PAGE]);
    assert!(moved.needs_confirmation);
    assert!(moved.trashed_paths.is_empty());
    assert_eq!(moved.kept_paths, [PAGE], "its text names it");
    let moved: CleanupTrashResult = app.rpc(
        "cleanup.trash",
        json!({ "paths": [PAGE], "evenIfUncertain": true }),
    );
    assert!(!moved.needs_confirmation);
    assert_eq!(moved.trashed_count, 0);
    assert_eq!(moved.kept_paths, [PAGE]);
    // And whole.
    write(&app.fs, "Ogród.canvas", board().as_bytes());
    let moved = app.trash(&[PAGE, ORPHAN_PAGE]);
    assert_eq!(moved.trashed_paths, [ORPHAN_PAGE]);
    assert_eq!(moved.kept_paths, [PAGE]);
}

/// What is no orphan is not moved, whoever asks.
#[test]
fn a_file_that_was_never_offered_stays() {
    let mut app = App::new(&[("Dom.md", "- [[Łąka]]\n".as_bytes())]);
    let moved = app.trash(&["Dom.md", PAGE, "journals/2026-12-24.md"]);
    assert_eq!(moved.trashed_count, 0);
    assert_eq!(moved.kept_paths, ["Dom.md", PAGE]);
}

/// Every way a note links to a page counts in the texts the index does not have, too.
#[test]
fn links_of_open_encrypted_notes_and_conflict_copies() {
    let texts = [
        "- [[ Łąka ]]\n",
        "- [[Łąka |x]]\n",
        "- [x]( Łąka.md )\n",
        "---\ntags: [łąka, inna]\n---\n- a\n",
        "---\ntags:\n  - łąka\n---\n- a\n",
        "tags:: łąka\n\n- a\n",
        "```query\npage:\"Łąka\"\n```\n",
    ];
    for text in texts {
        let copy = "Dom.sync-conflict-20261224-101010-ABCDEFG.md";
        let mut app = App::new(&[(copy, text.as_bytes())]);
        assert!(!offered(&app.scan()).contains(&PAGE), "copy: {text}");

        let mut app = App::new(&[("Sejf.md", text.as_bytes())]);
        let _: Value = app.rpc(
            "encryption.encryptNote",
            json!({ "pageId": "Sejf.md", "password": PASSWORD }),
        );
        let scan = app.scan();
        assert_eq!(scan.locked_notes, 0, "just encrypted, so open");
        assert!(!offered(&scan).contains(&PAGE), "encrypted: {text}");
        assert!(offered(&scan).contains(&ORPHAN_PAGE), "encrypted: {text}");
    }
}

/// A locked passage counts wherever it is: in a board that is damaged, too, and in a note that is
/// open itself.
#[test]
fn a_locked_passage_in_a_damaged_board_and_in_an_open_note() {
    let mut app = App::new(&[("Bank.md", b"- a\n")]);
    let sealed: Value = app.rpc(
        "encryption.encryptInline",
        json!({ "pageId": "Bank.md", "text": "zob. [[Łąka]]", "password": "inne hasło" }),
    );
    let fragment = sealed["fragment"].as_str().map_or_else(
        || {
            let all = sealed.as_object().unwrap().values();
            all.filter_map(Value::as_str)
                .find(|s| s.contains('🔐'))
                .expect("a passage")
                .to_owned()
        },
        str::to_owned,
    );
    let _: Value = app.rpc("encryption.lockNote", json!({}));

    write(&app.fs, "Bank.md", b"- a\n");
    write(
        &app.fs,
        "Ogród.canvas",
        json!({ "nodes": [{ "id": "a", "type": "text", "text": fragment }] })
            .to_string()
            .replace("[{", "[,{")
            .as_bytes(),
    );
    let scan = app.scan();
    assert_eq!((scan.locked_notes, scan.uncertain), (1, true));
    write(&app.fs, "Ogród.canvas", b"");

    write(&app.fs, "Sejf.md", format!("- {fragment}\n").as_bytes());
    app.scan();
    let _: Value = app.rpc(
        "encryption.encryptNote",
        json!({ "pageId": "Sejf.md", "password": PASSWORD }),
    );
    let scan = app.scan();
    assert_eq!((scan.locked_notes, scan.uncertain), (1, true));
}

/// More notes than one scan tries passwords on: the next one goes on from there.
#[test]
fn many_notes_of_one_password_are_read_after_a_few_scans() {
    let mut app = App::new(&[]);
    for i in 0..30 {
        let page = format!("Sejf {i}.md");
        write(&app.fs, &page, b"- a\n");
        app.scan();
        let _: Value = app.rpc(
            "encryption.encryptNote",
            json!({ "pageId": page, "password": PASSWORD }),
        );
    }
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    assert_eq!(app.scan().locked_notes, 30);
    let _: Value = app.rpc(
        "encryption.unlockNote",
        json!({ "pageId": "Sejf 7.mdenc", "password": PASSWORD }),
    );
    let first = app.scan().locked_notes;
    assert!((1..30).contains(&first), "{first}");
    let second = app.scan().locked_notes;
    assert!(second < first, "{second}");
    let later: Vec<usize> = (0..4).map(|_| app.scan().locked_notes).collect();
    assert_eq!(later.last(), Some(&0), "{later:?}");
    assert!(!app.scan().uncertain);
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    assert_eq!(app.scan().locked_notes, 30, "a lock forgets the keys");
}

/// A card of a plugin's type, and a name in an encoding whose letters hold ASCII bytes.
#[test]
fn names_the_index_cannot_have() {
    let card =
        format!("{{\"nodes\":[{{\"id\":\"a\",\"type\":\"galeria\",\"file\":\"{PICTURE}\"}}]}}");
    let mut app = App::new(&[("Ogród.canvas", card.as_bytes())]);
    assert!(!offered(&app.scan()).contains(&PICTURE));

    // "![[予定.png]]" in Shift JIS.
    let mut app = App::new(&[
        ("assets/予定.png", b"png"),
        ("Notatka.md", b"- ![[\x97\x5C\x92\xE8.png]]\n"),
    ]);
    let scan = app.scan();
    assert!(!offered(&scan).contains(&"assets/予定.png"));
    assert!(offered(&scan).contains(&ORPHAN_PICTURE));
}

/// A key or a passage the clean-up found with a note's password goes when that note is locked.
#[test]
fn what_the_cleanup_read_goes_with_the_lock() {
    let mut app = App::new(&[]);
    for (page, text) in [("Ania.md", "- a\n"), ("Bank.md", "- [[Łąka]]\n")] {
        write(&app.fs, page, text.as_bytes());
        app.scan();
        let _: Value = app.rpc(
            "encryption.encryptNote",
            json!({ "pageId": page, "password": PASSWORD }),
        );
    }
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    let _: Value = app.rpc(
        "encryption.unlockNote",
        json!({ "pageId": "Ania.mdenc", "password": PASSWORD }),
    );
    assert!(!offered(&app.scan()).contains(&PAGE));
    let _: Value = app.rpc("encryption.lockNote", json!({ "pageId": "Ania.mdenc" }));
    let scan = app.scan();
    assert_eq!(scan.locked_notes, 2);
    assert!(offered(&scan).contains(&PAGE));
}

/// Names as a damaged or cut text may have them.
#[test]
fn names_in_what_is_left_of_a_text() {
    let cut = |rest: &str| format!("{{\"nodes\":[{{\"id\":\"a\",{rest}").into_bytes();
    let mut half_letter = cut("\"file\":\"assets/Zdję");
    half_letter.pop();
    let mut windows_1250 = cut("\"file\":\"assets/");
    windows_1250.extend(b"Zdj\xEAcie \xBF\xF3");
    let mut zeros = cut("\"file\":\"assets/Zdjęcie ż");
    zeros.extend([0; 200]);
    let mut utf16 = in_utf16("{\"nodes\":[{\"text\":\"[[Łąk");
    utf16.push(0);
    let svg = format!(
        "<svg><image href=\"{PICTURE}\"/><text>[[Łąka]]</text><!-- payload-type:application/vnd.excalidraw+json -->\
         <!-- payload-version:2 --><!-- payload-start -->%%<!-- payload-end --></svg>"
    );
    let json_in_note = "---\nexcalidraw-plugin: parsed\n---\n## Drawing\n```json\n{\"a\":\"[[\\u0141\\u0105ka]]\",,}\n```\n%%\n";
    let plugin = format!(
        "{{\"nodes\":[{{\"type\":\"text\",\"text\":\"file\"}},{{\"type\":\"galeria\",\"file\":\"{PICTURE}\"}}]}}"
    );
    let rows: &[(&str, &[u8], &str)] = &[
        ("a.canvas", &half_letter, PICTURE),
        ("a.canvas", &cut("\"file\":\"assets/Zdj\\u01"), PICTURE),
        ("a.canvas", &cut("\"file\":\"assets/Zdj\\"), PICTURE),
        ("a.canvas", &cut("\"file\":\"assets/Zdję\n"), PICTURE),
        ("a.canvas", &cut("\"text\":\"![x](Zdjęcie żół"), PICTURE),
        (
            "a.canvas",
            &cut("\"text\":\"![x](Zdj%C4%99cie%20%C5%BC%C3"),
            PICTURE,
        ),
        ("a.canvas", &cut("\"text\":\"#łąk"), PAGE),
        ("a.canvas", &cut("\"text\":\"[[Łą"), PAGE),
        ("a.canvas", &windows_1250, PICTURE),
        ("a.canvas", &zeros, PICTURE),
        ("a.canvas", &utf16, PAGE),
        (
            "a.canvas",
            b"{\"nodes\":[,{\"text\":\"![x](foto\\\\_1.png)\"}]}",
            "foto_1.png",
        ),
        ("a.canvas", plugin.as_bytes(), PICTURE),
        ("a.svg", svg.as_bytes(), PICTURE),
        ("a.svg", svg.as_bytes(), PAGE),
        ("a.excalidraw.md", json_in_note.as_bytes(), PAGE),
    ];
    for (i, (path, bytes, named)) in rows.iter().enumerate() {
        let mut app = App::new(&[(path, bytes), ("foto_1.png", b"png")]);
        let scan = app.scan();
        assert!(!offered(&scan).contains(named), "{i} {named}");
        assert!(offered(&scan).contains(&ORPHAN_PICTURE), "{i}");
    }
}

/// Only two of the remembered passwords are tried (here the first ones: all are of one moment). A
/// note they did not open is tried again once the lock of another note brings the third one up.
#[test]
fn a_note_refused_before_is_tried_again_after_a_lock() {
    let mut app = App::new(&[]);
    let notes = [("A", "raz"), ("B", "dwa"), ("C", "trzy"), ("D", "trzy")];
    for (name, password) in notes {
        write(&app.fs, &format!("{name}.md"), b"- a\n");
        app.scan();
        let _: Value = app.rpc(
            "encryption.encryptNote",
            json!({ "pageId": format!("{name}.md"), "password": password }),
        );
    }
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    for (name, password) in &notes[..3] {
        let _: Value = app.rpc(
            "encryption.unlockNote",
            json!({ "pageId": format!("{name}.mdenc"), "password": password }),
        );
    }
    assert_eq!(app.scan().locked_notes, 1, "D");
    let _: Value = app.rpc("encryption.lockNote", json!({ "pageId": "A.mdenc" }));
    assert_eq!(app.scan().locked_notes, 1, "A, and D is open");
}

/// A card of a plugin's type counts whatever else stands on the board.
#[test]
fn the_file_of_a_plugins_card_beside_other_cards() {
    let card = format!("{{\"id\":\"a\",\"type\":\"galeria\",\"file\":\"{PICTURE}\"}}");
    for beside in [
        "{\"id\":\"b\",\"type\":\"file\"}",
        "{\"id\":\"b\",\"type\":\"text\",\"text\":\"a\",\"meta\":{\"type\":\"file\"}}",
    ] {
        let board = format!("{{\"nodes\":[{beside},{card}]}}");
        let mut app = App::new(&[("Ogród.canvas", board.as_bytes())]);
        assert!(!offered(&app.scan()).contains(&PICTURE), "{board}");
    }
}

/// What a card leaves open hides none of its links, as in a note.
#[test]
fn links_of_a_card_that_leaves_a_formula_or_a_comment_open() {
    for text in [
        "$$\n![[Zdjęcie żółwia.png]] [[Łąka]]",
        "Uwaga <!-- [[Łąka]] ![[Zdjęcie żółwia.png]]",
        "Wzór:\n$$\nx^2\nZob. #Łąka i ![[Zdjęcie żółwia.png]]",
        "$$\n![[Zdjęcie żółwia.png]]\n```query\npage:\"Łąka\"\n```\nx",
    ] {
        let board = json!({ "nodes": [{ "id": "a", "type": "text", "text": text }] }).to_string();
        let note = App::new(&[("Dom.md", text.as_bytes())]).scan();
        assert_eq!(offered(&note), ORPHANS, "a note: {text}");
        let board = App::new(&[("Ogród.canvas", board.as_bytes())]).scan();
        assert_eq!(offered(&board), ORPHANS, "a card: {text}");
    }
}

/// A base follows a link with spaces around its target.
#[test]
fn a_spaced_link_in_a_base_keeps_its_page() {
    for link in ["[[ Łąka ]]", "[[Łąka |x]]", "[[ Łąka|x]]"] {
        let base = format!("filters: 'file.hasLink(\"{link}\")'\nviews: []\n");
        let mut app = App::new(&[("Spis.base", base.as_bytes())]);
        assert!(!offered(&app.scan()).contains(&PAGE), "{link}");
    }
}

/// A name is taken as it is.
#[test]
fn a_name_that_begins_with_a_space_is_another_file() {
    let spaced = " Sierota.md";
    let picture = "assets/obraz.png ";
    let mut app = App::new(&[(spaced, b"- a\n"), (picture, b"png")]);
    assert!(offered(&app.scan()).contains(&spaced));
    let moved = app.trash(&[spaced]);
    assert_eq!(moved.trashed_paths, [spaced]);
    assert!(offered(&app.scan()).contains(&ORPHAN_PAGE));
    let moved = app.trash(&[picture]);
    let answered = [moved.trashed_paths, moved.kept_paths, moved.failed_paths].concat();
    assert_eq!(answered, [picture]);
}

/// What stays is told at once; asked is only about what would move.
#[test]
fn nothing_is_asked_about_files_that_stay_anyway() {
    let mut app = App::new(&[]);
    assert_eq!(offered(&app.scan()), ALL);
    let board = board();
    let half = &board[..board.find("\"x\"").expect("a number")];
    write(&app.fs, "Ogród.canvas", half.as_bytes());

    let answer = app.trash(&[PICTURE]);
    assert!(!answer.needs_confirmation);
    assert_eq!(answer.kept_paths, [PICTURE]);

    let answer = app.trash(&[PICTURE, ORPHAN_PICTURE]);
    assert!(answer.needs_confirmation && answer.trashed_paths.is_empty());
    assert_eq!(answer.kept_paths, [PICTURE]);
}

/// Neither a key nor a passage the clean-up found outlives the lock of the note its password is of,
/// or the time encrypted notes stay open.
#[test]
fn what_the_cleanup_read_goes_with_a_lock_and_with_time() {
    for ends_by_time in [false, true] {
        let mut app = App::new(&[("Bank.md", b"- a\n")]);
        let sealed: Value = app.rpc(
            "encryption.encryptInline",
            json!({ "pageId": "Bank.md", "text": "zob. [[Łąka]]", "password": PASSWORD }),
        );
        let fragment = sealed
            .as_object()
            .expect("an answer")
            .values()
            .filter_map(Value::as_str)
            .find(|s| s.contains('🔐'))
            .expect("a passage");
        write(&app.fs, "Bank.md", format!("- {fragment}\n").as_bytes());
        for page in ["Ania.md", "Basia.md"] {
            write(&app.fs, page, b"- a\n");
            app.scan();
            let _: Value = app.rpc(
                "encryption.encryptNote",
                json!({ "pageId": page, "password": PASSWORD }),
            );
        }
        let _: Value = app.rpc("encryption.lockNote", json!({}));
        assert_eq!(app.scan().locked_notes, 3);
        let _: Value = app.rpc(
            "encryption.unlockNote",
            json!({ "pageId": "Ania.mdenc", "password": PASSWORD }),
        );
        assert_eq!(app.scan().locked_notes, 0);
        if ends_by_time {
            app.clock.advance(301_000);
        } else {
            let _: Value = app.rpc("encryption.lockNote", json!({ "pageId": "Ania.mdenc" }));
        }
        assert_eq!(app.scan().locked_notes, 3, "by time: {ends_by_time}");
    }
}

/// The same passage in two notes of different passwords: each note's own is tried first.
#[test]
fn one_passage_in_notes_of_two_passwords() {
    let mut app = App::new(&[("Bank.md", b"- a\n")]);
    let sealed: Value = app.rpc(
        "encryption.encryptInline",
        json!({ "pageId": "Bank.md", "text": "zob. [[Łąka]]", "password": "dwa" }),
    );
    let fragment = sealed
        .as_object()
        .expect("an answer")
        .values()
        .filter_map(Value::as_str)
        .find(|s| s.contains('🔐'))
        .expect("a passage")
        .to_owned();
    write(&app.fs, "Bank.md", b"- a\n");
    for (name, password) in [("Ania", "raz"), ("Basia", "dwa")] {
        write(
            &app.fs,
            &format!("{name}.md"),
            format!("- {fragment}\n").as_bytes(),
        );
        app.scan();
        let _: Value = app.rpc(
            "encryption.encryptNote",
            json!({ "pageId": format!("{name}.md"), "password": password }),
        );
    }
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    for (name, password) in [("Ania", "raz"), ("Basia", "dwa")] {
        let _: Value = app.rpc(
            "encryption.unlockNote",
            json!({ "pageId": format!("{name}.mdenc"), "password": password }),
        );
    }
    let last = (0..4).map(|_| app.scan().locked_notes).last();
    assert_eq!(last, Some(0));
}

/// Inline queries, dataview blocks, and ```base blocks keep the pages and pictures they name,
/// while an ordinary word like `(Linux)` still leaves `Linux.md` offered.
#[test]
fn query_dataview_and_base_blocks_keep_only_referenced_files() {
    let gora = "Góra.md";
    let jezioro = "Jezioro.md";
    let sniardwy = "Wody/Jezioro/Śniardwy.md";
    let linux = "Linux.md";
    let gory_pic = "assets/Góry 1.png";

    let inline_rows: &[(&str, &str)] = &[
        ("`=` wiki link", "- wynik: `= [[Góra]].h`\n"),
        ("`=` wiki alias", "- wynik: `= [[Góra|Szczyt]].h`\n"),
        ("`=` wiki section", "- wynik: `= [[Góra#Wysokość]].h`\n"),
        ("`=` link() double", "- wynik: `= link(\"Góra\")`\n"),
        ("`=` link() single", "- wynik: `= link('Góra', 'szczyt')`\n"),
    ];
    for (label, text) in inline_rows {
        let mut app = App::new(&[
            (gora, b"h:: 2000\n"),
            (linux, b"- system\n"),
            ("Widok.md", text.as_bytes()),
        ]);
        let scan = app.scan();
        let found = offered(&scan);
        assert!(!found.contains(&gora), "{label}: {found:?}");
        assert!(found.contains(&ORPHAN_PAGE), "{label}: {found:?}");
        assert!(found.contains(&linux), "{label}: {found:?}");
    }

    // Inline query naming a picture keeps it.
    let mut app = App::new(&[
        (gory_pic, b"\x89PNG-g"),
        ("Widok.md", b"- `= [[G\xc3\xb3ry 1.png]]`\n"),
    ]);
    let scan = app.scan();
    let found = offered(&scan);
    assert!(!found.contains(&gory_pic), "{found:?}");
    assert!(found.contains(&ORPHAN_PICTURE), "{found:?}");

    // Negative cases: ordinary words, code spans without `=`, string literals, and fenced code
    // blocks must NOT protect Linux.md or Góra.md.
    let negative_rows: &[(&str, &str)] = &[
        ("plain parens", "Opis systemu (Linux).\n"),
        ("inline code no =", "Komenda `[[Linux]]` w tekście.\n"),
        ("inline query string", "Tekst `= \"(Linux)\"`.\n"),
        ("inline query quoted link", "Tekst `= \"[[Linux]]\"`.\n"),
        ("fenced code", "```text\n`= [[Linux]].h`\n```\n"),
        ("commented query", "%%`= [[Linux]].h`%%\n"),
        (
            "dataview string compare",
            "```dataview\nLIST WHERE note = \"Linux\"\n```\n",
        ),
        (
            "dataview invalid unquoted",
            "```dataview\nLIST FROM Linux\n```\n",
        ),
        ("dataview empty FROM", "```dataview\nLIST FROM \"\"\n```\n"),
        (
            "base view name & order",
            "```base\nviews:\n  - type: table\n    name: \"Linux\"\n    order:\n      - linux\n```\n",
        ),
        (
            "base status compare",
            "```base\nfilters:\n  - 'status == \"Linux\"'\n```\n",
        ),
    ];
    for (label, text) in negative_rows {
        let mut app = App::new(&[(linux, b"- system\n"), ("Opis.md", text.as_bytes())]);
        let scan = app.scan();
        let found = offered(&scan);
        assert!(found.contains(&linux), "{label}: {found:?}");
        assert!(found.contains(&ORPHAN_PAGE), "{label}: {found:?}");
    }

    // Dataview blocks.
    let dv_rows: &[(&str, &str, &str)] = &[
        (
            "FROM quoted note",
            "```dataview\nLIST FROM \"Jezioro\"\n```\n",
            jezioro,
        ),
        (
            "FROM quoted .md",
            "```dataview\nLIST FROM \"Jezioro.md\"\n```\n",
            jezioro,
        ),
        (
            "FROM quoted folder",
            "```dataview\nTABLE file.mtime FROM \"Wody/Jezioro/\"\n```\n",
            sniardwy,
        ),
        (
            "FROM wiki link",
            "```dataview\nLIST FROM [[Góra]]\n```\n",
            gora,
        ),
        (
            "FROM outgoing",
            "```dataview\nLIST FROM outgoing([[Góra]])\n```\n",
            gora,
        ),
        (
            "WHERE wiki link",
            "```dataview\nLIST WHERE contains(file.inlinks, [[Góra]])\n```\n",
            gora,
        ),
        (
            "TABLE link()",
            "```dataview\nTABLE link(\"Góra\") AS Cel\n```\n",
            gora,
        ),
        (
            "nested in list item",
            "- Raport\n  ```dataview\n  LIST FROM \"Jezioro\"\n  ```\n",
            jezioro,
        ),
    ];
    for (label, text, kept) in dv_rows {
        let mut app = App::new(&[
            (gora, b"- szczyt\n"),
            (jezioro, b"- woda\n"),
            (sniardwy, b"- mazury\n"),
            (linux, b"- system\n"),
            ("Widok.md", format!("(Linux)\n{text}").as_bytes()),
        ]);
        let scan = app.scan();
        let found = offered(&scan);
        assert!(!found.contains(kept), "{label}: {found:?}");
        assert!(found.contains(&ORPHAN_PAGE), "{label}: {found:?}");
        assert!(found.contains(&linux), "{label}: {found:?}");
    }

    // Dataview FROM #tag resolving a page with the same name.
    let mut app = App::new(&[
        (jezioro, b"- woda\n"),
        (linux, b"- system\n"),
        ("Tag.md", b"- #jezioro\n"),
        ("Widok.md", b"```dataview\nLIST FROM #jezioro\n```\n"),
    ]);
    let scan = app.scan();
    let found = offered(&scan);
    assert!(!found.contains(&jezioro), "FROM #jezioro: {found:?}");
    assert!(found.contains(&ORPHAN_PAGE), "FROM #jezioro: {found:?}");
    assert!(found.contains(&linux), "FROM #jezioro: {found:?}");

    // ```base blocks inside notes (and standalone .base YAML escapes / inFolder).
    let base_rows: &[(&str, &str, &str, &str)] = &[
        (
            "base hasLink",
            "Widok.md",
            "```base\nfilters:\n  and:\n    - file.hasLink(\"Góra\")\n```\n",
            gora,
        ),
        (
            "base inFolder",
            "Widok.md",
            "```base\nfilters:\n  - file.inFolder(\"Wody/Jezioro\")\n```\n",
            sniardwy,
        ),
        (
            "base yaml \\u escape",
            "Widok.md",
            "```base\nfilters:\n  - \"file.hasLink(\\\"G\\u00f3ra\\\")\"\n```\n",
            gora,
        ),
        (
            "base nested in list",
            "Widok.md",
            "- Baza\n  ```base\n  filters:\n    - file.hasLink(\"Góra\")\n  ```\n",
            gora,
        ),
        (
            "base file yaml \\u escape",
            "Spis.base",
            "filters:\n  - \"file.hasLink(\\\"G\\u00f3ra\\\")\"\n",
            gora,
        ),
        (
            "base file inFolder",
            "Spis.base",
            "filters:\n  - file.inFolder(\"Wody/Jezioro\")\n",
            sniardwy,
        ),
    ];
    for (label, path, text, kept) in base_rows {
        let mut app = App::new(&[
            (gora, b"- szczyt\n"),
            (sniardwy, b"- mazury\n"),
            (linux, b"- system\n"),
            (path, text.as_bytes()),
        ]);
        let scan = app.scan();
        let found = offered(&scan);
        assert!(!found.contains(kept), "{label}: {found:?}");
        assert!(found.contains(&ORPHAN_PAGE), "{label}: {found:?}");
        assert!(found.contains(&linux), "{label}: {found:?}");
    }

    // ```base view image property with percent-encoding and YAML \u escape.
    for (label, text) in [
        (
            "base image percent-encoded",
            "```base\nviews:\n  - type: cards\n    image: \"[](assets/Góry%201.png)\"\n```\n",
        ),
        (
            "base image yaml escape + %20",
            "```base\nviews:\n  - type: cards\n    image: \"[](assets/G\\u00f3ry%201.png)\"\n```\n",
        ),
        (
            "base image yaml escape angle brackets",
            "```base\nviews:\n  - type: cards\n    image: \"[](<assets/G\\u00f3ry 1.png>)\"\n```\n",
        ),
        (
            "base image wiki yaml escape",
            "```base\nviews:\n  - type: cards\n    image: \"![[assets/G\\u00f3ry 1.png]]\"\n```\n",
        ),
    ] {
        let mut app = App::new(&[(gory_pic, b"\x89PNG-g"), ("Widok.md", text.as_bytes())]);
        let scan = app.scan();
        let found = offered(&scan);
        assert!(!found.contains(&gory_pic), "{label}: {found:?}");
        assert!(found.contains(&ORPHAN_PICTURE), "{label}: {found:?}");
    }
}

/// Gallery covers whose path is percent-encoded beside a Polish letter or uses YAML `\u` escapes
/// (including surrogate pairs) are never offered for the trash.
#[test]
fn gallery_covers_percent_encoded_and_yaml_escaped_are_kept() {
    let gory = "assets/Góry 1.png";
    let zolc = "assets/Żółć.png";
    let turtle = "assets/🐢 1.png";
    let rows: &[(&str, &str, &str)] = &[
        (
            "md link percent beside Polish",
            "---\nbanner: \"[](assets/Góry%201.png)\"\n---\n- tekst\n",
            gory,
        ),
        (
            "md link fully percent-encoded",
            "---\nbanner: \"[](assets/G%C3%B3ry%201.png)\"\n---\n- tekst\n",
            gory,
        ),
        (
            "md link yaml escape",
            "---\nbanner: \"[](assets/G\\u00f3ry 1.png)\"\n---\n- tekst\n",
            gory,
        ),
        (
            "md link yaml escape + %20",
            "---\nbanner: \"[](assets/G\\u00f3ry%201.png)\"\n---\n- tekst\n",
            gory,
        ),
        (
            "wiki embed yaml escape",
            "---\nbanner: \"![[assets/G\\u00f3ry 1.png]]\"\n---\n- tekst\n",
            gory,
        ),
        (
            "bare yaml escape",
            "---\nbanner: \"assets/\\u017b\\u00f3\\u0142\\u0107.png\"\n---\n- tekst\n",
            zolc,
        ),
        (
            "surrogate pair + %20",
            "---\nbanner: \"[](assets/\\uD83D\\uDC22%201.png)\"\n---\n- tekst\n",
            turtle,
        ),
        (
            "custom property yaml escape",
            "---\nokladka: \"[](assets/G\\u00f3ry%201.png)\"\n---\n- tekst\n",
            gory,
        ),
    ];
    for (label, text, kept) in rows {
        let mut app = App::new(&[
            (gory, b"\x89PNG-g"),
            (zolc, b"\x89PNG-z"),
            (turtle, b"\x89PNG-t"),
            ("Okładka.md", text.as_bytes()),
        ]);
        let scan = app.scan();
        let found = offered(&scan);
        assert!(!found.contains(kept), "{label}: {found:?}");
        assert!(found.contains(&ORPHAN_PICTURE), "{label}: {found:?}");
        assert!(found.contains(&ORPHAN_PAGE), "{label}: {found:?}");

        // Conflict copy with the same cover keeps it too.
        let copy = "Okładka.sync-conflict-20261224-101010-ABCDEFG.md";
        let mut app = App::new(&[
            (gory, b"\x89PNG-g"),
            (zolc, b"\x89PNG-z"),
            (turtle, b"\x89PNG-t"),
            (copy, text.as_bytes()),
        ]);
        let scan = app.scan();
        let found = offered(&scan);
        assert!(!found.contains(kept), "copy {label}: {found:?}");
        assert!(found.contains(&ORPHAN_PICTURE), "copy {label}: {found:?}");
    }
}

/// Bookmarked pages and pictures (including nested groups and `.obsidian/bookmarks.json`
/// fallback) are kept like favorites, while search bookmarks and ordinary words are not.
#[test]
fn bookmarked_files_and_groups_are_kept() {
    let top = "Zakładka.md";
    let grouped = "W grupie.md";
    let deep = "Głęboko.md";
    let pic = "assets/Góry 1.png";
    let linux = "Linux.md";
    let spaced = " Sierota.md";
    let bookmarks = json!({
        "items": [
            { "id": "b1", "type": "file", "path": top },
            { "id": "b2", "type": "file", "path": pic },
            {
                "id": "g1",
                "type": "group",
                "title": "Grupa",
                "items": [
                    { "id": "b3", "kind": "file", "path": grouped },
                    {
                        "id": "g2",
                        "type": "group",
                        "title": "Podgrupa",
                        "items": [
                            { "id": "b4", "type": "file", "path": deep }
                        ]
                    }
                ]
            },
            { "id": "s1", "type": "search", "query": "Linux" },
            { "id": "sp", "type": "file", "path": ORPHAN_PAGE }
        ]
    });
    let bm_bytes = bookmarks.to_string();

    for bm_path in [".brulion/bookmarks.json", ".obsidian/bookmarks.json"] {
        let mut app = App::new(&[
            (top, b"- z\n"),
            (grouped, b"- w\n"),
            (deep, b"- g\n"),
            (pic, b"\x89PNG-g"),
            (linux, b"- system\n"),
            (spaced, b"- sp\n"),
            ("Notatka.md", b"W tekscie (Linux).\n"),
            (bm_path, bm_bytes.as_bytes()),
        ]);
        let scan = app.scan();
        let found = offered(&scan);
        for kept in [top, grouped, deep, pic, ORPHAN_PAGE] {
            assert!(!found.contains(&kept), "{bm_path}: kept {kept}: {found:?}");
        }
        assert!(found.contains(&ORPHAN_PICTURE), "{bm_path}: {found:?}");
        assert!(found.contains(&linux), "{bm_path}: {found:?}");
        assert!(found.contains(&spaced), "{bm_path}: {found:?}");
    }

    // Saved via bookmarks.save RPC: stays kept immediately, and offered again after removal.
    let mut app = App::new(&[(top, b"- z\n"), (linux, b"- system\n")]);
    assert!(offered(&app.scan()).contains(&top));
    let _: Value = app.rpc(
        "bookmarks.save",
        json!({
            "items": [
                { "id": "b1", "kind": "file", "title": "Zakładka", "path": top }
            ]
        }),
    );
    let scan = app.scan();
    let found = offered(&scan);
    assert!(!found.contains(&top), "after bookmarks.save: {found:?}");
    assert!(found.contains(&ORPHAN_PAGE), "{found:?}");
    assert!(found.contains(&linux), "{found:?}");

    // Empty .brulion/bookmarks.json overrides .obsidian/bookmarks.json.
    write(&app.fs, ".obsidian/bookmarks.json", bm_bytes.as_bytes());
    let _: Value = app.rpc("bookmarks.save", json!({ "items": [] }));
    assert!(offered(&app.scan()).contains(&top));
}
