//! `tst_canvas_merge.cpp`: against their base field by field, as a union without one, edges of
//! removed nodes, the remote's layout and order, files that are no canvas.

mod common;

use std::collections::HashSet;

use brulion_canvas::*;
use brulion_qt::geom::{Point, Rect};
use common as fx;

fn read(text: &str) -> Canvas {
    read_canvas(text).expect("a canvas")
}

fn set(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

fn none() -> HashSet<String> {
    HashSet::new()
}

fn ids(c: &Canvas) -> Vec<String> {
    c.nodes.iter().map(|n| n.id.clone()).collect()
}

fn fixed(id: &str) -> impl FnMut() -> String + '_ {
    move || id.to_owned()
}

#[test]
fn field_by_field() {
    let base = read(fx::obsidian());
    // Here: the note moved. There: its section card's text… and the note recoloured.
    let ours = move_nodes(
        base.clone(),
        &set(&["0f1e2d3c4b5a6978"]),
        Point::new(100.0, 0.0),
    );
    let theirs = set_color(base.clone(), &set(&["0f1e2d3c4b5a6978"]), &none(), "5");
    let theirs = set_node_text(theirs, "a1b2c3d4e5f60718", "Zmienione gdzie indziej");
    let m = merge(Some(&base), &ours, &theirs);
    let note = m.node("0f1e2d3c4b5a6978").unwrap();
    assert_eq!(note.x, base.node("0f1e2d3c4b5a6978").unwrap().x + 100.0);
    assert_eq!(note.color, "5");
    assert_eq!(
        m.node("a1b2c3d4e5f60718").unwrap().text,
        "Zmienione gdzie indziej"
    );
    assert_eq!(ids(&m), ids(&base));
}

#[test]
fn both_changed_ours_wins() {
    let base = read(fx::obsidian());
    let ours = set_node_text(base.clone(), "a1b2c3d4e5f60718", "Nasze");
    let theirs = set_node_text(base.clone(), "a1b2c3d4e5f60718", "Ich");
    assert_eq!(
        merge(Some(&base), &ours, &theirs)
            .node("a1b2c3d4e5f60718")
            .unwrap()
            .text,
        "Nasze"
    );
}

#[test]
fn deletions() {
    let base = read(fx::obsidian());
    // Deleted here: gone (with its edges).
    let ours = remove_items(base.clone(), &set(&["99aabbccddeeff00"]), &none());
    let theirs = remove_items(
        base.clone(),
        &set(&["abcdefabcdefabcd"]),
        &set(&["e1e1e1e1e1e1e1e1"]),
    );
    let m = merge(Some(&base), &ours, &theirs);
    assert!(m.node("99aabbccddeeff00").is_none());
    assert!(m.node("abcdefabcdefabcd").is_none()); // deleted there: stays deleted
    assert!(m.edge("e3e3e3e3e3e3e3e3").is_none()); // its node deleted here
    assert!(m.edge("e1e1e1e1e1e1e1e1").is_none()); // deleted there
    assert!(m.edge("e2e2e2e2e2e2e2e2").is_some());
    assert_eq!(m.nodes.len(), 4);
}

#[test]
fn additions_on_top() {
    let base = read(fx::obsidian());
    let ours = add_node(
        base.clone(),
        make_text_node(
            "Tutaj",
            &Rect::new(0.0, 600.0, 250.0, 60.0),
            &mut fixed("ours1"),
        ),
    );
    let theirs = add_node(
        base.clone(),
        make_text_node(
            "Tam",
            &Rect::new(0.0, 700.0, 250.0, 60.0),
            &mut fixed("theirs1"),
        ),
    );
    let theirs = reorder(theirs, &set(&["abcdefabcdefabcd"]), Order::Back);
    let m = merge(Some(&base), &ours, &theirs);
    // Theirs' order (their reorder too), ours' new card on top.
    let order = ids(&m);
    assert_eq!(order[0], "abcdefabcdefabcd");
    assert_eq!(order[order.len() - 2..], ["theirs1", "ours1"]);
    // An edge new here to a card deleted there: left out.
    let (ours2, _) = connect_nodes(
        base.clone(),
        "0f1e2d3c4b5a6978",
        "",
        "abcdefabcdefabcd",
        "",
        &mut fixed("x1"),
    );
    let theirs2 = remove_items(base.clone(), &set(&["abcdefabcdefabcd"]), &none());
    assert!(merge(Some(&base), &ours2, &theirs2).edge("x1").is_none());
}

#[test]
fn union_without_base() {
    let base = read(fx::obsidian());
    let ours = remove_items(base.clone(), &set(&["99aabbccddeeff00"]), &none());
    let theirs = set_node_text(base, "a1b2c3d4e5f60718", "Ich");
    let theirs = add_node(
        theirs,
        make_text_node("Nowa", &Rect::new(0.0, 0.0, 250.0, 60.0), &mut fixed("t1")),
    );
    let m = merge(
        None,
        &set_node_text(ours.clone(), "a1b2c3d4e5f60718", "Nasze"),
        &theirs,
    );
    // Nothing deleted, theirs where both have it.
    assert!(m.node("99aabbccddeeff00").is_some());
    assert!(m.node("t1").is_some());
    assert_eq!(m.node("a1b2c3d4e5f60718").unwrap().text, "Ich");
    let counts = merge_counts(&ours, &theirs, &m);
    assert_eq!(counts.ours, 5 + 2); // the picture's edge went with it
    assert_eq!(counts.theirs, 7 + 3);
    assert_eq!(counts.only_theirs, 3);
    assert_eq!(counts.only_ours, 0);
    assert_eq!(counts.changed, 1);
    assert_eq!(counts.merged, 10);
}

#[test]
fn same_id_new_on_both_sides() {
    let base = read(fx::spec_sample());
    let mine = make_text_node(
        "Wklejone",
        &Rect::new(0.0, 0.0, 250.0, 60.0),
        &mut fixed("p1"),
    );
    let mut other = mine.clone();
    other.x = 50.0;
    let m = merge(
        Some(&base),
        &add_node(base.clone(), mine),
        &add_node(base.clone(), other),
    );
    assert_eq!(ids(&m).iter().filter(|id| *id == "p1").count(), 1);
    assert_eq!(m.node("p1").unwrap().x, 0.0);
}

#[test]
fn remote_bytes_kept() {
    let remote_text = fx::obsidian();
    let base = read(remote_text);
    let local = move_nodes(
        base.clone(),
        &set(&["0f1e2d3c4b5a6978"]),
        Point::new(10.0, 0.0),
    );
    let merged = merge_canvas_files(&write_canvas(&base), &write_canvas(&local), remote_text)
        .expect("merged");
    // Only the moved card's line differs from the remote file.
    let a: Vec<&str> = remote_text.split('\n').collect();
    let b: Vec<&str> = merged.split('\n').collect();
    assert_eq!(a.len(), b.len());
    assert_eq!(a.iter().zip(&b).filter(|(x, y)| x != y).count(), 1);
    assert!(merged.contains("\"x\":-30,"));
}

#[test]
fn pretty_remote_layout() {
    // A local Obsidian-style file and a pretty remote one: written in the remote's layout.
    let remote = read(fx::pretty());
    let mut base = remote;
    base.layout = None;
    let local = add_node(
        base.clone(),
        make_text_node(
            "Lokalna",
            &Rect::new(0.0, 300.0, 250.0, 60.0),
            &mut fixed("l1"),
        ),
    );
    let merged = merge_canvas_files(&write_canvas(&base), &write_canvas(&local), fx::pretty())
        .expect("merged");
    assert!(merged.starts_with("{\n  \"nodes\": [\n    {\n      \"id\": \"t1\","));
    // The local card as the local file wrote it (in the pretty layout its nodes came with).
    assert!(merged.contains("\"id\": \"l1\""));
    assert_eq!(read(&merged).nodes.len(), 3);
}

#[test]
fn not_canvases() {
    let ok = fx::spec_sample();
    assert!(merge_canvas_files(ok, "{\"nodes\":[", ok).is_none());
    assert!(merge_canvas_files(ok, ok, "nie JSON").is_none());
    assert!(merge_canvas_files("[]", ok, ok).is_none());
    // Empty files are empty canvases (a canvas created on both devices).
    let from_empty = merge_canvas_files("", ok, "").expect("merged");
    assert_eq!(read(&from_empty).nodes.len(), 5);
}

#[test]
fn deterministic() {
    let base = read(fx::obsidian());
    let ours = move_nodes(
        base.clone(),
        &set(&["a1b2c3d4e5f60718"]),
        Point::new(1.0, 1.0),
    );
    let theirs = set_color(base.clone(), &set(&["a1b2c3d4e5f60718"]), &none(), "1");
    assert_eq!(
        write_canvas(&merge(Some(&base), &ours, &theirs)),
        write_canvas(&merge(Some(&base), &ours, &theirs))
    );
}

// ---- an open board saved into its file ----------------------------------------------------------

const NOTE: &str = "0f1e2d3c4b5a6978";
const SECTION: &str = "a1b2c3d4e5f60718";

#[test]
fn a_file_that_holds_what_was_read_gets_the_open_board() {
    let base = read(fx::obsidian());
    let ours = move_nodes(base.clone(), &set(&[NOTE]), Point::new(8.0, 0.0));
    let saved = merge_into_file(&base, &ours, &base);
    assert_eq!(write_canvas(&saved), write_canvas(&ours));
    assert_eq!(
        write_canvas(&merge_into_file(&base, &base, &base)),
        fx::obsidian()
    );
}

#[test]
fn a_card_typed_into_here_and_deleted_there_comes_back() {
    let base = read(fx::obsidian());
    let there = remove_items(base.clone(), &set(&[SECTION, NOTE]), &none());
    let typed = set_node_text(base.clone(), SECTION, "Zażółć gęślą jaźń");
    // Only moved here, it stays deleted.
    let ours = move_nodes(typed, &set(&[NOTE]), Point::new(8.0, 0.0));
    let saved = merge_into_file(&base, &ours, &there);
    assert_eq!(saved.node(SECTION).unwrap().text, "Zażółć gęślą jaźń");
    assert!(saved.node(NOTE).is_none());
}

#[test]
fn a_deletion_undone_goes_back_to_its_place() {
    let whole = read(fx::obsidian());
    let (first, last) = (&whole.nodes[0].id, &whole.nodes[whole.nodes.len() - 1].id);
    let without = remove_items(whole.clone(), &set(&[first, last]), &none());
    // The file took the deletion already, and another program added a card.
    let there = add_node(
        without.clone(),
        make_text_node(
            "Dopisane",
            &Rect::new(0.0, 0.0, 200.0, 60.0),
            &mut fixed("other"),
        ),
    );
    let saved = merge_into_file(&without, &whole, &there);
    let mut expected = ids(&whole);
    let top = expected.pop().unwrap();
    expected.extend(["other".to_owned(), top]);
    assert_eq!(ids(&saved), expected);
    let undone = merge_into_file(&without, &whole, &without);
    assert_eq!(write_canvas(&undone), fx::obsidian());
}

#[test]
fn an_edge_to_a_card_the_file_never_had_stays() {
    let text = "{\"nodes\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"A\",\"x\":0,\"y\":0,\"width\":10,\"height\":10}],\n\"edges\":[{\"id\":\"e\",\"fromNode\":\"a\",\"toNode\":\"portal-b\"}]}";
    let base = read(text);
    let ours = set_node_text(base.clone(), "a", "Ą");
    assert_eq!(
        write_canvas(&merge_into_file(&base, &ours, &base)),
        text.replace("\"A\"", "\"Ą\"")
    );
    // It is deleted here like any other.
    let gone = remove_items(base.clone(), &none(), &set(&["e"]));
    assert!(merge_into_file(&base, &gone, &base).edges.is_empty());
}

#[test]
fn a_node_as_its_file_has_it() {
    let plain = r#"{"id":"a","type":"text","text":"Ł","x":1,"y":2,"width":3,"height":4}"#;
    let styled = r#"{"id":"a", "styleAttributes":{"shape":"pill"},"type":"text","text":"Ł","x":1,"y":2,"width":3,"height":4}"#;
    assert_eq!(read_node(plain).unwrap().source_beyond_model(), None);
    let node = read_node(styled).unwrap();
    assert_eq!(node.source_beyond_model(), Some(styled));
    assert_eq!(node_style(&node).shape, "pill");
    let edge = r#"{"id":"e","fromNode":"a","toNode":"b","pathfinding":"square"}"#;
    assert_eq!(read_edge(edge).unwrap().source_beyond_model(), Some(edge));
    for damaged in ["", "[]", "1", "{\"id\":", "{},{}"] {
        assert!(read_node(damaged).is_none(), "{damaged}");
        assert!(read_edge(damaged).is_none(), "{damaged}");
    }
}

#[test]
fn an_id_sent_twice_is_there_once() {
    let base = read(fx::obsidian());
    let twice = |mut c: Canvas| {
        let mut card = c.nodes[0].clone();
        card.id = "dup".to_owned();
        c.nodes.splice(0..0, [card.clone(), card]);
        let mut edge = c.edges[0].clone();
        edge.id = "edup".to_owned();
        c.edges.splice(0..0, [edge.clone(), edge]);
        c
    };
    // The order the file has, and one another program changed.
    for file in [
        base.clone(),
        reorder(base.clone(), &set(&[NOTE]), Order::Front),
    ] {
        let saved = merge_into_file(&base, &twice(base.clone()), &file);
        let count = |id: &str| {
            saved.nodes.iter().filter(|n| n.id == id).count()
                + saved.edges.iter().filter(|e| e.id == id).count()
        };
        assert_eq!((count("dup"), count("edup")), (1, 1), "{:?}", ids(&saved));
    }
}

#[test]
fn cards_put_in_front_here_are_there_unless_the_file_has_another_order() {
    let base = read(fx::obsidian());
    let ours = reorder(base.clone(), &set(&[SECTION]), Order::Front);
    assert_ne!(ids(&ours), ids(&base));
    assert_eq!(ids(&merge_into_file(&base, &ours, &base)), ids(&ours));
    let theirs = reorder(base.clone(), &set(&[NOTE]), Order::Front);
    assert_eq!(ids(&merge_into_file(&base, &ours, &theirs)), ids(&theirs));
}

#[test]
fn an_edge_left_behind_by_a_card_deleted_here_goes_with_it() {
    let base = read(fx::obsidian());
    let (edge, card) = (&base.edges[0].id, &base.edges[0].from_node);
    let mut ours = base.clone();
    ours.nodes.retain(|n| n.id != *card);
    let theirs = add_node(
        base.clone(),
        make_text_node(
            "Dopisane",
            &Rect::new(0.0, 0.0, 200.0, 60.0),
            &mut fixed("other"),
        ),
    );
    for file in [&base, &theirs] {
        let saved = merge_into_file(&base, &ours, file);
        assert!(saved.node(card).is_none());
        assert!(saved.edge(edge).is_none(), "{edge} leads to {card}");
    }
}

#[test]
fn an_id_sent_twice_stands_where_it_was_first() {
    let base = read(fx::obsidian());
    let mut ours = base.clone();
    let mut card = |at: usize, text: &str| {
        let mut n = ours.nodes[0].clone();
        n.id = "dup".to_owned();
        n.text = text.to_owned();
        ours.nodes.insert(at, n);
    };
    card(0, "pierwsza");
    card(2, "druga");
    let saved = merge_into_file(&base, &ours, &base);
    assert_eq!(saved.index_of_node("dup"), Some(0), "{:?}", ids(&saved));
    assert_eq!(saved.nodes[0].text, "pierwsza");
}
