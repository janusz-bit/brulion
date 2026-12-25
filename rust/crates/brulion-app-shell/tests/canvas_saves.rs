//! `canvas.save` with the board it was made from (`base`): what another program wrote into the file
//! meanwhile stays, what a file has beyond the model stays byte for byte, and a file that is no
//! board is never written over.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use brulion_app_shell::{
    AppShell, CanvasDocument, CanvasEdge, CanvasNode, CanvasSaveResult, ExternalChange,
    ExternalChangeKind, PlatformKind, RpcError, ShellConfig, ShellEvent, UiLanguage,
    VaultChangeReason,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::json;

const PLAN: &str = "Plany/Ogród.canvas";

/// As Obsidian writes one: tabs, a card on each line, its order of keys; keys of plugins, a group,
/// colours, a labelled edge, an edge of a plugin that leads to no card here.
const OBSIDIAN: &str = "{\n\t\"nodes\":[\n\t\t{\"id\":\"grupa\",\"type\":\"group\",\"x\":-40,\"y\":-60,\"width\":700,\"height\":400,\"color\":\"4\",\"label\":\"Wiosna\"},\n\t\t{\"id\":\"zolw\",\"type\":\"text\",\"text\":\"Żółw\",\"styleAttributes\":{\"shape\":\"pill\"},\"x\":0,\"y\":0,\"width\":250,\"height\":60},\n\t\t{\"id\":\"notatka\",\"type\":\"file\",\"file\":\"Grządki.md\",\"subpath\":\"#Maj\",\"x\":300,\"y\":0,\"width\":400,\"height\":400,\"color\":\"#a1b2c3\"},\n\t\t{\"id\":\"strona\",\"type\":\"link\",\"url\":\"https://example.org\",\"x\":0,\"y\":200,\"width\":400,\"height\":200}\n\t],\n\t\"edges\":[\n\t\t{\"id\":\"e1\",\"fromNode\":\"zolw\",\"fromSide\":\"right\",\"toNode\":\"notatka\",\"toSide\":\"left\",\"color\":\"1\",\"label\":\"zjada\",\"pathfinding\":\"square\"},\n\t\t{\"id\":\"e2\",\"fromNode\":\"zolw\",\"toNode\":\"w-portalu\"}\n\t],\n\t\"metadata\":{\"version\":\"1.0-1.0\",\"frontmatter\":{}}\n}";

struct Board {
    fs: MemFs,
    shell: AppShell,
}

impl Board {
    fn with(text: &str) -> Self {
        let fs = MemFs::new();
        fs.mkdir_p("/vault/Plany");
        let mut board = Self {
            shell: AppShell::new(
                Arc::new(fs.clone()),
                Arc::new(FixedClock::new(
                    date(2026, 12, 24).at(9, 0, 0, 0),
                    1_798_102_800_000,
                )),
                ShellConfig {
                    platform: PlatformKind::Linux,
                    language: UiLanguage::Pl,
                    vault_path: Some("/vault".to_string()),
                    time_zone: TimeZone::UTC,
                    ..ShellConfig::default()
                },
            ),
            fs,
        };
        board.is_now(text);
        board
    }

    /// Another program writes the file.
    fn is_now(&mut self, text: &str) {
        self.fs
            .write_file(&format!("/vault/{PLAN}"), text.as_bytes(), None);
        self.changed();
        let _ = self.shell.drain_events();
    }

    fn changed(&mut self) {
        self.shell
            .apply_external_changes(&[ExternalChange::new(ExternalChangeKind::Modified, PLAN)])
            .expect("apply_external_changes");
    }

    fn file(&self) -> String {
        String::from_utf8(self.fs.file(&format!("/vault/{PLAN}")).unwrap()).unwrap()
    }

    fn read(&mut self) -> CanvasDocument {
        let answer = self
            .shell
            .handle_rpc("canvas.read", json!({ "canvasId": PLAN }));
        serde_json::from_value(answer.unwrap()).unwrap()
    }

    fn try_save(
        &mut self,
        canvas: &CanvasDocument,
        base: &CanvasDocument,
    ) -> Result<CanvasDocument, RpcError> {
        let params = json!({ "canvas": canvas, "base": base });
        let answer = self.shell.handle_rpc("canvas.save", params)?;
        let saved: CanvasSaveResult = serde_json::from_value(answer).unwrap();
        Ok(saved.canvas)
    }

    fn save(&mut self, canvas: &CanvasDocument, base: &CanvasDocument) -> CanvasDocument {
        self.try_save(canvas, base).unwrap()
    }
}

fn node<'a>(doc: &'a mut CanvasDocument, id: &str) -> &'a mut CanvasNode {
    doc.nodes.iter_mut().find(|n| n.id == id).unwrap()
}

/// The board without what its file has beyond it: that follows the file.
fn shown(doc: &CanvasDocument) -> CanvasDocument {
    let mut out = doc.clone();
    out.nodes.iter_mut().for_each(|n| n.source = None);
    out.edges.iter_mut().for_each(|e| e.source = None);
    out
}

fn without(doc: &CanvasDocument, id: &str) -> CanvasDocument {
    let mut out = doc.clone();
    out.nodes.retain(|n| n.id != id);
    out.edges.retain(|e| e.from_node != id && e.to_node != id);
    out
}

fn card(id: &str, text: &str) -> CanvasNode {
    CanvasNode {
        id: id.to_string(),
        kind: Some("text".to_string()),
        x: 90.0,
        y: 90.0,
        width: 220.0,
        height: 104.0,
        text: text.to_string(),
        ..CanvasNode::default()
    }
}

fn ids(doc: &CanvasDocument) -> Vec<&str> {
    doc.nodes.iter().map(|n| n.id.as_str()).collect()
}

/// `OBSIDIAN` with a card another device added at the end.
fn with_card_from_elsewhere() -> String {
    OBSIDIAN.replace(
        "\"height\":200}\n\t],",
        "\"height\":200},\n\t\t{\"id\":\"telefon\",\"type\":\"text\",\"text\":\"Z telefonu\",\"x\":0,\"y\":500,\"width\":250,\"height\":60}\n\t],",
    )
}

#[test]
fn a_change_touches_its_card_only() {
    for text in [OBSIDIAN.to_string(), OBSIDIAN.replace('\n', "\r\n")] {
        let mut board = Board::with(&text);
        let base = board.read();
        let mut mine = base.clone();
        node(&mut mine, "zolw").text = "Żółw je sałatę".to_string();
        node(&mut mine, "zolw").x = 16.0;
        let saved = board.save(&mine, &base);
        assert_eq!(
            shown(&saved),
            shown(&mine),
            "the answer is the board as it was sent"
        );
        let expected = text
            .replace("\"Żółw\"", "\"Żółw je sałatę\"")
            .replace("\"pill\"},\"x\":0", "\"pill\"},\"x\":16");
        assert_eq!(board.file(), expected);
    }
}

#[test]
fn a_card_added_elsewhere_while_the_board_is_open_stays() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    board.is_now(&with_card_from_elsewhere());
    let mut mine = base.clone();
    mine.nodes.push(card("nowa", "Zażółć gęślą jaźń"));
    let saved = board.save(&mine, &base);
    assert_eq!(
        ids(&saved),
        ["grupa", "zolw", "notatka", "strona", "telefon", "nowa"],
        "both are in the answer"
    );
    assert_eq!(board.read(), saved);
    // The next save is made from that answer.
    let next = without(&saved, "telefon");
    assert_eq!(ids(&board.save(&next, &saved)).len(), 5);
}

#[test]
fn moves_edits_and_deletions_of_both_sides_come_together() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    // There: the turtle moved, the group recoloured, the web page deleted.
    let there = OBSIDIAN
        .replace("\"pill\"},\"x\":0,\"y\":0", "\"pill\"},\"x\":640,\"y\":7")
        .replace("\"color\":\"4\"", "\"color\":\"2\"")
        .replace(
            ",\n\t\t{\"id\":\"strona\",\"type\":\"link\",\"url\":\"https://example.org\",\"x\":0,\"y\":200,\"width\":400,\"height\":200}",
            "",
        );
    board.is_now(&there);
    // Here: the turtle's text, the note deleted with its edge.
    let mut mine = without(&base, "notatka");
    node(&mut mine, "zolw").text = "Żółw śpi".to_string();
    let mut saved = board.save(&mine, &base);
    assert_eq!(ids(&saved), ["grupa", "zolw"]);
    let turtle = node(&mut saved, "zolw");
    assert_eq!(
        (turtle.text.as_str(), turtle.x, turtle.y),
        ("Żółw śpi", 640.0, 7.0)
    );
    assert_eq!(node(&mut saved, "grupa").color.as_deref(), Some("2"));
    let edges: Vec<&str> = saved.edges.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(
        edges,
        ["e2"],
        "the edge to a card that was never there stays"
    );
    assert!(
        board
            .file()
            .contains("\"styleAttributes\":{\"shape\":\"pill\"}")
    );
    assert!(board.file().contains("\"metadata\":{\"version\""));
}

#[test]
fn a_card_typed_into_here_and_deleted_there_keeps_what_was_typed() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let mut there = base.clone();
    there.nodes.retain(|n| n.id != "zolw");
    board.save(&there, &base);
    let mut mine = base.clone();
    node(&mut mine, "zolw").text = "Pisane właśnie: ąćęłńóśźż".to_string();
    let saved = board.save(&mine, &base);
    assert!(
        saved
            .nodes
            .iter()
            .any(|n| n.text == "Pisane właśnie: ąćęłńóśźż")
    );
    assert!(
        board
            .file()
            .contains("\"styleAttributes\":{\"shape\":\"pill\"}")
    );
}

#[test]
fn a_deletion_undone_after_the_save_brings_all_of_the_card_back() {
    let mut board = Board::with(OBSIDIAN);
    let whole = board.read();
    let deleted = board.save(&without(&whole, "zolw"), &whole);
    assert!(!board.file().contains("styleAttributes"));
    let undone = board.save(&whole, &deleted);
    assert_eq!(undone, whole);
    // The edge that led to no card went with the turtle and is back as well.
    assert_eq!(board.file(), OBSIDIAN);
}

#[test]
fn a_colour_and_a_label_taken_off_are_off() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let mut mine = base.clone();
    mine.edges[0] = CanvasEdge {
        color: None,
        label: None,
        ..mine.edges[0].clone()
    };
    node(&mut mine, "notatka").color = None;
    let saved = board.save(&mine, &base);
    assert_eq!(shown(&saved), shown(&mine));
    assert!(!board.file().contains("#a1b2c3") && !board.file().contains("zjada"));
    assert!(board.file().contains("\"pathfinding\":\"square\""));
}

#[test]
fn a_file_that_is_no_board_is_not_written_over() {
    let half = &OBSIDIAN[..OBSIDIAN.find("notatka").unwrap()];
    let marks = format!("<<<<<<< ours\n{OBSIDIAN}\n=======\n{OBSIDIAN}\n>>>>>>> theirs\n");
    for damaged in [half, marks.as_str(), "[]", "{\"nodes\":{}}"] {
        let mut board = Board::with(OBSIDIAN);
        let base = board.read();
        board.is_now(damaged);
        let mut mine = base.clone();
        mine.nodes.push(card("nowa", "Nowa"));
        let refused = board.try_save(&mine, &base).unwrap_err();
        assert_eq!(refused.code, "canvas_unreadable", "{damaged}");
        // Neither without a base.
        let params = json!({ "canvas": mine });
        let refused = board.shell.handle_rpc("canvas.save", params).unwrap_err();
        assert_eq!(refused.code, "canvas_unreadable", "{damaged}");
        assert_eq!(board.file(), damaged);
        assert_eq!(
            board
                .shell
                .handle_rpc("canvas.read", json!({ "canvasId": PLAN }))
                .unwrap_err()
                .code,
            "canvas_unreadable"
        );
        // Whole again, the board is saved into it.
        board.is_now(&with_card_from_elsewhere());
        assert_eq!(ids(&board.save(&mine, &base)).last(), Some(&"nowa"));
        assert!(board.file().contains("Z telefonu"));
    }
}

#[test]
fn a_file_that_is_not_utf_8_keeps_its_letters() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let latin2 = [
        b"{\"nodes\":[{\"id\":\"a\",\"text\":\"".as_slice(),
        &[0xbf],
        b"\"}]}",
    ]
    .concat();
    let path = format!("/vault/{PLAN}");
    board.fs.write_file(&path, &latin2, None);
    board.changed();
    let mut mine = base.clone();
    mine.nodes.push(card("nowa", "Nowa"));
    assert!(board.try_save(&mine, &base).is_err());
    assert_eq!(board.fs.file(&path).unwrap(), latin2);
}

#[test]
fn a_board_whose_file_is_gone_or_blank_is_written_whole() {
    for blank in [None, Some(""), Some(" \r\n")] {
        let mut board = Board::with(OBSIDIAN);
        let base = board.read();
        match blank {
            Some(text) => board.is_now(text),
            None => {
                let path = format!("/vault/{PLAN}");
                assert!(board.fs.remove_file(&path));
                board.changed();
            }
        }
        let mut mine = base.clone();
        mine.nodes.push(card("nowa", "Zażółć"));
        let saved = board.save(&mine, &base);
        assert_eq!(saved, mine);
        assert!(
            board
                .file()
                .contains("\"styleAttributes\":{\"shape\":\"pill\"}")
        );
    }
}

#[test]
fn a_save_that_changes_nothing_writes_and_tells_nothing() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let _ = board.shell.drain_events();
    board.save(&base, &base);
    assert_eq!(board.file(), OBSIDIAN);
    let events = board.shell.drain_events();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, ShellEvent::VaultChanged { .. })),
        "{events:?}"
    );
    let mut mine = base.clone();
    node(&mut mine, "zolw").y = 3.0;
    board.save(&mine, &base);
    let events = board.shell.drain_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ShellEvent::VaultChanged { .. }))
    );
}

#[test]
fn a_board_over_the_limit_is_refused_before_it_is_written() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let mut mine = base.clone();
    mine.nodes
        .extend((0..10_000).map(|i| card(&format!("k{i}"), "Ł")));
    assert_eq!(
        board.try_save(&mine, &base).unwrap_err().code,
        "canvas_too_large"
    );
    assert_eq!(board.file(), OBSIDIAN);
}

#[test]
fn a_source_that_is_no_card_is_refused() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let mut mine = base.clone();
    mine.nodes.push(CanvasNode {
        source: Some("{\"id\":\"x\"},{\"id\":\"y\"}".to_string()),
        ..card("nowa", "Nowa")
    });
    assert_eq!(
        board.try_save(&mine, &base).unwrap_err().code,
        "invalid_params"
    );
    assert_eq!(board.file(), OBSIDIAN);
}

#[test]
fn a_file_over_the_limit_says_so() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let cards: Vec<String> = (0..10_001)
        .map(|i| format!("{{\"id\":\"k{i}\",\"type\":\"text\",\"text\":\"Ł\"}}"))
        .collect();
    let huge = format!("{{\"nodes\":[{}],\"edges\":[]}}", cards.join(","));
    board.is_now(&huge);
    let read = board
        .shell
        .handle_rpc("canvas.read", json!({ "canvasId": PLAN }));
    assert_eq!(read.unwrap_err().code, "canvas_too_large");
    let mut mine = base.clone();
    mine.nodes.push(card("nowa", "Nowa"));
    let saved = board.try_save(&mine, &base);
    assert_eq!(saved.unwrap_err().code, "canvas_too_large");
    assert_eq!(board.file(), huge);
}

/// Whatever a node has, also under a type of its own or beside what its type shows.
#[test]
fn any_card_comes_back_whole_when_its_deletion_is_undone() {
    let odd = [
        r#"{"id":"a","type":"portal","file":"Plany/Sub.canvas","portalId":"pid-1","x":0,"y":0,"width":400,"height":300}"#,
        r#"{"id":"a","type":"portal","file":"Plany/Sub.canvas","text":"Żółw","x":0,"y":0,"width":400,"height":300}"#,
        r#"{"id":"a","type":"file","file":"Żółw.md","text":"obok","label":"etykieta","x":0,"y":0,"width":400,"height":300}"#,
        r#"{"id":"a","type":"link","url":"https://example.org","label":"Strona","background":"tło.png","x":0,"y":0,"width":400,"height":300}"#,
        r#"{"id":"a","type":"group","label":"Wiosna","text":"notka","file":"Maj.md","x":0,"y":0,"width":400,"height":300}"#,
        r#"{"id":"a","type":"text","text":"Łąka","url":"https://example.org","file":"Maj.md","x":0,"y":0,"width":400,"height":300}"#,
        r#"{"id":"a","type":"osadzenie","file":"film.mp4","url":"u","label":"l","x":0,"y":0,"width":400,"height":300}"#,
        r#"{"id":"a","file":"bez-typu.md","x":0,"y":0,"width":400,"height":300}"#,
    ];
    for node in odd {
        let text = format!("{{\n\t\"nodes\":[\n\t\t{node}\n\t],\n\t\"edges\":[]\n}}");
        let mut board = Board::with(&text);
        let whole = board.read();
        let deleted = board.save(&without(&whole, "a"), &whole);
        assert!(!board.file().contains("\"a\""), "{node}");
        board.save(&whole, &deleted);
        assert_eq!(board.file(), text);
        // Moved before its deletion, it comes back where it was then. (A changed node gets a type.)
        let mut moved = whole.clone();
        moved.nodes[0].x = 24.0;
        board.save(&deleted, &whole);
        board.save(&moved, &deleted);
        let file = board.file().replace(",\"type\":\"\"", "");
        assert_eq!(file, text.replace("\"x\":0", "\"x\":24"));
        // And whole into a file that is gone.
        board.is_now("");
        board.save(&whole, &whole);
        assert!(board.file().contains(node), "{}", board.file());
    }
}

#[test]
fn a_save_says_what_became_of_the_file() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let mut change = |canvas: &CanvasDocument, base: Option<&CanvasDocument>| {
        let params = json!({ "canvas": canvas, "base": base });
        board.shell.handle_rpc("canvas.save", params).unwrap()["change"].clone()
    };
    let mut mine = base.clone();
    node(&mut mine, "zolw").y = 3.0;
    assert_eq!(change(&base, Some(&base)), "none");
    assert_eq!(change(&mine, Some(&base)), "changed");
    let new = CanvasDocument {
        id: "Nowa.canvas".to_string(),
        ..mine
    };
    assert_eq!(change(&new, None), "created");
}

#[test]
fn a_save_without_a_base_keeps_what_a_card_does_not_show() {
    let odd = r#"{"id":"a","type":"file","file":"Żółw.md","text":"obok","label":"etykieta","x":0,"y":0,"width":400,"height":300}"#;
    let text = format!("{{\n\t\"nodes\":[\n\t\t{odd}\n\t],\n\t\"edges\":[]\n}}");
    let mut board = Board::with(&text);
    let mut mine = board.read();
    mine.nodes[0].x = 60.0;
    let params = json!({ "canvas": mine });
    board.shell.handle_rpc("canvas.save", params).unwrap();
    assert_eq!(board.file(), text.replace("\"x\":0", "\"x\":60"));
}

/// The view that shows the board knows its own save by the event itself.
#[test]
fn the_event_of_a_save_says_whether_the_view_that_shows_the_board_sent_it() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let _ = board.shell.drain_events();
    let mut reasons = |canvas: &CanvasDocument, from_view: bool| {
        let params = json!({ "canvas": canvas, "base": base, "fromView": from_view });
        board.shell.handle_rpc("canvas.save", params).unwrap();
        let events = board.shell.drain_events().into_iter();
        let reasons = events.filter_map(|e| match e {
            ShellEvent::VaultChanged { reason, .. } => Some(reason),
            _ => None,
        });
        reasons.collect::<Vec<_>>()
    };
    let mut mine = base.clone();
    node(&mut mine, "zolw").y = 3.0;
    assert_eq!(reasons(&mine, true), [VaultChangeReason::Canvas]);
    assert_eq!(reasons(&mine, true), []);
    node(&mut mine, "zolw").y = 4.0;
    assert_eq!(reasons(&mine, false), [VaultChangeReason::Pages]);
    // A new board belongs into the lists at once.
    mine.id = "Nowa.canvas".to_string();
    assert_eq!(reasons(&mine, true), [VaultChangeReason::Pages]);
}

/// Two notebooks with a board of the same path: a window may still save, by itself, a board of the
/// one that was open before.
#[test]
fn a_board_of_another_notebook_is_not_written_into_the_open_one() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let mut mine = base.clone();
    mine.nodes.push(card("nowa", "Źdźbło"));
    let with_base = json!({ "canvas": mine, "base": base, "vaultPath": "/vault" });
    let whole = json!({ "canvas": mine, "vaultPath": "/vault" });

    let other = "{\"nodes\":[],\"edges\":[]}";
    board.fs.mkdir_p("/drugi/Plany");
    let there = format!("/drugi/{PLAN}");
    board.fs.write_file(&there, other.as_bytes(), None);
    let open = |board: &mut Board, path: &str| {
        let opened = board
            .shell
            .handle_rpc("vault.open", json!({ "path": path }));
        opened.expect("vault.open");
        let _ = board.shell.drain_events();
    };
    open(&mut board, "/drugi");
    for params in [&with_base, &whole] {
        let refused = board.shell.handle_rpc("canvas.save", params.clone());
        assert_eq!(refused.unwrap_err().code, "other_vault");
    }
    assert_eq!(board.fs.file(&there).unwrap(), other.as_bytes());
    assert_eq!(board.file(), OBSIDIAN);
    assert_eq!(board.shell.drain_events(), []);

    // Its own notebook is open again, however its path is written: the same call writes.
    open(&mut board, "/vault/");
    board.shell.handle_rpc("canvas.save", with_base).unwrap();
    assert!(board.file().contains("Źdźbło"));
}

#[test]
fn a_file_that_cannot_be_read_is_not_shown_as_an_empty_board() {
    let mut board = Board::with(OBSIDIAN);
    let path = format!("/vault/{PLAN}");
    board.fs.set_permissions(&path, false, true, false);
    let read = |board: &mut Board| {
        let params = json!({ "canvasId": PLAN });
        board.shell.handle_rpc("canvas.read", params)
    };
    assert_eq!(read(&mut board).unwrap_err().code, "io_error");
    board.fs.set_permissions(&path, true, true, false);
    assert_eq!(ids(&board.read()).len(), 4);
}

/// Another program writes the file `times` times, each right before the shell puts its own there.
fn save_while_the_file_changes(times: u32) -> (Board, Result<CanvasDocument, RpcError>) {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let mut mine = base.clone();
    mine.nodes.push(card("nowa", "Źdźbło"));
    let (fs, written) = (board.fs.clone(), Arc::new(AtomicU32::new(0)));
    let hook = Arc::new(move || {
        let label = format!("Lato {}", written.fetch_add(1, Ordering::Relaxed) + 1);
        let text = OBSIDIAN.replace("Wiosna", &label);
        fs.write_file(&format!("/vault/{PLAN}"), text.as_bytes(), None);
    });
    board
        .fs
        .refuse_replaces(Some(PLAN), times, true, "busy", Some(hook));
    let saved = board.try_save(&mine, &base);
    (board, saved)
}

#[test]
fn a_file_that_keeps_changing_is_merged_again_and_given_up_after_five_tries() {
    let (board, saved) = save_while_the_file_changes(4);
    assert!(ids(&saved.unwrap()).contains(&"nowa"));
    let file = board.file();
    assert!(file.contains("Lato 4") && file.contains("Źdźbło"), "{file}");

    let (board, saved) = save_while_the_file_changes(5);
    assert_eq!(saved.unwrap_err().code, "io_error");
    assert_eq!(board.file(), OBSIDIAN.replace("Wiosna", "Lato 5"));
}

/// The title is no part of the file. One given elsewhere meanwhile stays, unless this board was
/// renamed too.
#[test]
fn a_title_that_was_not_changed_here_does_not_put_the_old_one_back() {
    let mut board = Board::with(OBSIDIAN);
    let base = board.read();
    let mut renamed = base.clone();
    renamed.title = "Ogród i sad".to_string();
    assert_eq!(board.save(&renamed, &base).title, "Ogród i sad");

    let mut mine = base.clone();
    node(&mut mine, "zolw").y = 3.0;
    assert_eq!(board.save(&mine, &base).title, "Ogród i sad");
    assert_eq!(board.read().title, "Ogród i sad");
    mine.title = "Grządki".to_string();
    assert_eq!(board.save(&mine, &base).title, "Grządki");
}
