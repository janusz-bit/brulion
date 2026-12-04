//! `tst_canvas_edit.cpp`: adding, connecting, removing, moving, resizing, colours, edge ends,
//! duplicating, pasting, groups, alignment, z-order; edges' curves, sides and arrowheads, hit tests,
//! groups' contents, preset colours.

mod common;

use std::collections::HashSet;

use brulion_canvas::*;
use brulion_qt::geom::{Point, Rect, Size};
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

/// Ids "<prefix>1", "<prefix>2", … for a test.
fn counter(prefix: &str) -> impl FnMut() -> String + '_ {
    let mut n = 0;
    move || {
        n += 1;
        format!("{prefix}{n}")
    }
}

fn three_cards() -> Canvas {
    let mut ids = counter("n");
    let c = Canvas::default();
    let c = add_node(
        c,
        make_text_node("Pierwsza", &Rect::new(0.0, 0.0, 100.0, 50.0), &mut ids),
    );
    let c = add_node(
        c,
        make_text_node("Druga", &Rect::new(300.0, 40.0, 120.0, 80.0), &mut ids),
    );
    add_node(
        c,
        make_text_node("Trzecia", &Rect::new(100.0, 300.0, 80.0, 60.0), &mut ids),
    )
}

fn node_ids(c: &Canvas) -> Vec<&str> {
    c.nodes.iter().map(|n| n.id.as_str()).collect()
}

#[test]
fn new_ids() {
    let a = new_id();
    assert_eq!(a.len(), 16);
    assert!(
        a.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    );
    assert_ne!(new_id(), a);
}

#[test]
fn new_nodes() {
    let text = make_text_node("Ćma", &Rect::new(1.4, 2.6, 249.5, 30.0), &mut counter("id"));
    assert_eq!(text.id, "id1");
    assert_eq!(text.r#type, "text");
    assert_eq!(text.x, 1.0);
    assert_eq!(text.y, 3.0);
    assert_eq!(text.width, 250.0);
    assert_eq!(text.height, MIN_NODE_SIZE); // at least the smallest card
    let file = make_file_node(
        "Dom.md",
        "Ogród",
        &Rect::new(0.0, 0.0, 400.0, 400.0),
        &mut new_id,
    );
    assert_eq!(file.subpath, "#Ogród");
    assert_eq!(default_size(FILE_TYPE, "Dom.md"), Size::new(400.0, 400.0));
    assert_eq!(
        default_size(FILE_TYPE, "zdjęcie.PNG"),
        Size::new(400.0, 300.0)
    );
    assert_eq!(default_size(FILE_TYPE, "plik.zip"), Size::new(400.0, 100.0));
    assert_eq!(default_size(TEXT_TYPE, ""), Size::new(250.0, 60.0));
    assert_eq!(default_size(LINK_TYPE, ""), Size::new(400.0, 200.0));
}

#[test]
fn connect_and_remove() {
    let c = three_cards();
    let (c, edge) = connect_nodes(c, "n1", "right", "n2", "left", &mut counter("e"));
    assert_eq!(edge.as_deref(), Some("e1"));
    let (c, _) = connect_nodes(c, "n2", "diagonal", "n3", "", &mut counter("f"));
    assert_eq!(c.edges.len(), 2);
    assert_eq!(c.edges[1].from_side, ""); // an unknown side: chosen when drawn
    // No edge to a node that does not exist, none from a node to itself.
    assert_eq!(
        connect_nodes(c.clone(), "n1", "", "x", "", &mut new_id)
            .0
            .edges
            .len(),
        2
    );
    assert_eq!(
        connect_nodes(c.clone(), "n1", "", "n1", "", &mut new_id)
            .0
            .edges
            .len(),
        2
    );
    // Removing a node takes its edges.
    let without = remove_items(c.clone(), &set(&["n2"]), &none());
    assert_eq!(node_ids(&without), ["n1", "n3"]);
    assert!(without.edges.is_empty());
    let one_edge = remove_items(c, &none(), &set(&["e1"]));
    assert_eq!(one_edge.edges.len(), 1);
    assert_eq!(one_edge.nodes.len(), 3);
}

#[test]
fn move_and_resize() {
    let c = three_cards();
    let c = move_nodes(c, &set(&["n1", "n3"]), Point::new(10.6, -0.4));
    assert_eq!(c.node("n1").unwrap().x, 11.0);
    assert_eq!(c.node("n1").unwrap().y, 0.0);
    assert_eq!(c.node("n2").unwrap().x, 300.0);
    assert_eq!(c.node("n3").unwrap().x, 111.0);
    // Normalised, at least MIN_NODE_SIZE.
    let c = set_node_rect(c, "n2", &Rect::new(500.0, 500.0, -200.0, 10.0));
    assert_eq!(c.node("n2").unwrap().x, 300.0);
    assert_eq!(c.node("n2").unwrap().width, 200.0);
    assert_eq!(c.node("n2").unwrap().height, MIN_NODE_SIZE);
    // Far beyond reach: clamped.
    let c = move_nodes(c, &set(&["n1"]), Point::new(1e300, 0.0));
    assert_eq!(c.node("n1").unwrap().x, COORDINATE_LIMIT);
}

#[test]
fn colours() {
    let rows: &[(&str, &str, &str)] = &[
        ("preset", "3", "3"),
        ("hex", "#FF8800", "#ff8800"),
        ("short hex", "#AbC", "#aabbcc"),
        ("none", "", ""),
        ("css name", "red", "keep"),
        ("css injection", "#fff;background:url(x)", "keep"),
        ("preset 7", "7", "keep"),
    ];
    for (name, color, stored) in rows {
        let c = set_color(three_cards(), &set(&["n1"]), &none(), "2");
        let c = set_color(c, &set(&["n1"]), &none(), color);
        let expected = if *stored == "keep" { "2" } else { stored };
        assert_eq!(c.node("n1").unwrap().color, expected, "{name}");
    }
}

#[test]
fn preset_colours() {
    assert_eq!(color_hex("1", false), "#e93147");
    assert_eq!(color_hex("1", true), "#fb464c");
    assert_eq!(color_hex("6", false), "#7852ee");
    assert_eq!(color_hex("#ABCDEF", false), "#abcdef");
    assert_eq!(color_hex("rgb(0,0,0)", false), "");
    assert_eq!(color_hex("", false), "");
    assert_eq!(preset_index("4"), 4);
    assert_eq!(preset_index("#123456"), 0);
}

#[test]
fn edge_ends() {
    let (c, _) = connect_nodes(three_cards(), "n1", "", "n2", "", &mut counter("e"));
    assert!(!c.edges[0].arrow_at_start());
    assert!(c.edges[0].arrow_at_end());
    let c = set_edge_ends(c, &set(&["e1"]), true, true);
    assert_eq!(c.edges[0].from_end, "arrow");
    assert_eq!(c.edges[0].to_end, ""); // the spec's default stays unwritten
    let c = set_edge_ends(c, &set(&["e1"]), false, false);
    assert_eq!(c.edges[0].to_end, "none");
    assert!(!c.edges[0].arrow_at_end());
    assert!(!c.edges[0].arrow_at_start());
    let c = set_edge_ends(c, &set(&["e1"]), false, true);
    assert_eq!(c.edges[0].to_end, "arrow"); // written once it was named
    let c = reverse_edges(c, &set(&["e1"]));
    assert_eq!(c.edges[0].from_node, "n2");
    assert_eq!(c.edges[0].to_node, "n1");
    let c = set_edge_label(c, "e1", "zależy od");
    assert_eq!(c.edges[0].label, "zależy od");
    let c = set_edge_sides(c, "e1", "bottom", "nowhere");
    assert_eq!(c.edges[0].from_side, "bottom");
    assert_eq!(c.edges[0].to_side, "");
}

#[test]
fn duplicate_and_paste() {
    let (c, _) = connect_nodes(
        three_cards(),
        "n1",
        "right",
        "n2",
        "left",
        &mut counter("e"),
    );
    let (c, _) = connect_nodes(c, "n2", "", "n3", "", &mut counter("f"));
    let (dup, copies) = duplicate(
        c.clone(),
        &set(&["n1", "n2"]),
        Point::new(30.0, 30.0),
        &mut counter("d"),
    );
    assert_eq!(dup.nodes.len(), 5);
    assert_eq!(copies, ["d1", "d2"]);
    assert_eq!(dup.node("d1").unwrap().x, 30.0);
    assert_eq!(dup.node("d1").unwrap().text, "Pierwsza");
    assert!(dup.node("d1").unwrap().origin.is_none());
    // Only the edge between the copies is copied.
    assert_eq!(dup.edges.len(), 3);
    assert_eq!(dup.edges[2].from_node, "d1");
    assert_eq!(dup.edges[2].to_node, "d2");

    let fragment =
        parse_fragment(&fragment_text(&c, &set(&["n2", "n3"]), &none())).expect("a fragment");
    let (p, pasted) = paste(c, &fragment, Point::new(1000.0, 1000.0), &mut counter("p"));
    assert_eq!(pasted.len(), 2);
    // The fragment's top-left at the point given.
    let b = bounds_of_ids(&p, &pasted.iter().cloned().collect());
    assert_eq!(b.top_left(), Point::new(1000.0, 1000.0));
    assert_eq!(p.edges.len(), 3);
    assert_eq!(p.edges.last().unwrap().from_node, pasted[0]);
    // A paste of the canvas's own nodes again: new ids, never the old ones.
    assert!(!pasted.contains(&"n2".to_owned()));
}

#[test]
fn groups() {
    let (c, g) = group(
        three_cards(),
        &set(&["n2", "n3"]),
        "Etap 1",
        &mut counter("g"),
    );
    let g = g.expect("a group");
    assert_eq!(g, "g1");
    // Below the lowest of its members.
    assert_eq!(node_ids(&c), ["n1", "g1", "n2", "n3"]);
    let frame = c.node(&g).unwrap();
    assert!(frame.is_group());
    assert_eq!(frame.label, "Etap 1");
    assert_eq!(
        node_rect(frame),
        Rect::new(
            100.0 - GROUP_PADDING,
            40.0 - GROUP_PADDING,
            320.0 + 2.0 * GROUP_PADDING,
            320.0 + 2.0 * GROUP_PADDING
        )
    );
    assert_eq!(group_contents(&c, &g), set(&["n2", "n3"]));
    assert_eq!(with_group_contents(&c, &set(&[&g])), set(&[&g, "n2", "n3"]));
    // A group inside a group: the outer one holds both.
    let (c, outer) = group(c, &set(&[&g, "n1"]), "", &mut counter("o"));
    let outer = outer.unwrap();
    assert_eq!(group_contents(&c, &outer), set(&[&g, "n1", "n2", "n3"]));
    let c = ungroup(c, &set(&[&outer, "n1"])); // a card is no group: stays
    assert_eq!(node_ids(&c), ["n1", "g1", "n2", "n3"]);
    let c = set_group_background(c, &g, "assets/tło.png", "bogus");
    assert_eq!(c.node(&g).unwrap().background, "assets/tło.png");
    assert_eq!(c.node(&g).unwrap().background_style, "");
    let c = set_group_background(c, &g, "assets/tło.png", "cover");
    assert_eq!(c.node(&g).unwrap().background_style, "cover");
}

#[test]
fn align_and_distribute() {
    let c = three_cards();
    let all = set(&["n1", "n2", "n3"]);
    let left = align(c.clone(), &all, Align::Left);
    assert_eq!(left.node("n2").unwrap().x, 0.0);
    assert_eq!(left.node("n3").unwrap().x, 0.0);
    let right = align(c.clone(), &all, Align::Right);
    assert_eq!(right.node("n1").unwrap().x, 320.0); // the right edge 420 minus its width
    let middle = align(c, &all, Align::VCenter);
    assert_eq!(
        middle.node("n1").unwrap().y + 25.0,
        middle.node("n3").unwrap().y + 30.0
    );
    // Three in a row, spaced evenly between the first and the last.
    let mut ids = counter("id");
    let row = add_node(
        Canvas::default(),
        make_text_node("a", &Rect::new(0.0, 0.0, 100.0, 50.0), &mut ids),
    );
    let row = add_node(
        row,
        make_text_node("b", &Rect::new(130.0, 0.0, 100.0, 50.0), &mut ids),
    );
    let row = add_node(
        row,
        make_text_node("c", &Rect::new(500.0, 0.0, 100.0, 50.0), &mut ids),
    );
    let spaced = distribute(row.clone(), &set(&["id1", "id2", "id3"]), true);
    assert_eq!(spaced.node("id2").unwrap().x, 250.0);
    assert_eq!(spaced.node("id3").unwrap().x, 500.0);
    // Two nodes: nothing to distribute.
    assert_eq!(
        distribute(row, &set(&["id1", "id2"]), true)
            .node("id2")
            .unwrap()
            .x,
        130.0
    );
}

#[test]
fn z_order() {
    let c = three_cards();
    assert_eq!(
        node_ids(&reorder(c.clone(), &set(&["n1"]), Order::Front)),
        ["n2", "n3", "n1"]
    );
    assert_eq!(
        node_ids(&reorder(c.clone(), &set(&["n3"]), Order::Back)),
        ["n3", "n1", "n2"]
    );
    assert_eq!(
        node_ids(&reorder(c.clone(), &set(&["n1"]), Order::Forward)),
        ["n2", "n1", "n3"]
    );
    assert_eq!(
        node_ids(&reorder(c.clone(), &set(&["n3"]), Order::Backward)),
        ["n1", "n3", "n2"]
    );
    assert_eq!(
        node_ids(&reorder(c, &set(&["n2", "n3"]), Order::Forward)),
        ["n1", "n2", "n3"]
    );
}

#[test]
fn untouched_keep_origin() {
    let c = read(fx::obsidian());
    let moved = move_nodes(c, &set(&["0f1e2d3c4b5a6978"]), Point::new(5.0, 5.0));
    assert_eq!(moved.nodes.iter().filter(|n| n.changed()).count(), 1);
    assert!(moved.edges.iter().all(|e| !e.changed()));
}

#[test]
fn edge_curves() {
    let a = Rect::new(0.0, 0.0, 100.0, 100.0);
    let b = Rect::new(400.0, 0.0, 100.0, 100.0);
    let mut e = Edge::default();
    // No sides: the facing ones.
    let s = edge_shape_between(&e, &a, &b);
    assert!(s.valid);
    assert_eq!(s.from_side, Side::Right);
    assert_eq!(s.to_side, Side::Left);
    assert!(s.start_arrow.is_empty());
    assert_eq!(s.end_arrow.len(), 3);
    assert_eq!(s.end_arrow[0], Point::new(400.0, 50.0)); // the tip on the side's middle
    assert!(s.end.x < 400.0); // the line ends inside the arrowhead
    assert_eq!(s.start, Point::new(100.0, 50.0));
    // Below: bottom to top.
    let s = edge_shape_between(&e, &a, &Rect::new(0.0, 500.0, 100.0, 100.0));
    assert_eq!(s.from_side, Side::Bottom);
    assert_eq!(s.to_side, Side::Top);
    // Named sides win; arrows at both ends.
    e.from_side = "top".into();
    e.to_side = "top".into();
    e.from_end = "arrow".into();
    let s = edge_shape_between(&e, &a, &b);
    assert_eq!(s.from_side, Side::Top);
    assert_eq!(s.start_arrow.len(), 3);
    assert_eq!(s.start_arrow[0], Point::new(50.0, 0.0));
    assert!(s.c1.y < 0.0); // leaves upwards
    // The label in the middle of the curve.
    assert_eq!(s.label_point, bezier_point(&s, 0.5));
    assert!(svg_path(&s).starts_with("M 50.0 "));
    // Distance: on the curve 0, far away large.
    assert!(distance_to(&s, bezier_point(&s, 0.3)) < 1.0);
    assert!(distance_to(&s, Point::new(250.0, 400.0)) > 100.0);
}

#[test]
fn hit_tests() {
    let (c, g) = group(three_cards(), &set(&["n2"]), "Ramka", &mut counter("g"));
    let g = g.unwrap();
    let (c, _) = connect_nodes(c, "n1", "right", "n2", "left", &mut counter("e"));
    let at = |p: Point, by_frame: bool, frame: f64| {
        node_at(&c, p, by_frame, frame).map(|i| c.nodes[i].id.clone())
    };
    assert_eq!(
        at(Point::new(10.0, 10.0), false, 12.0).as_deref(),
        Some("n1")
    );
    // A card over its group wins; the group where only the group is.
    assert_eq!(
        at(Point::new(310.0, 50.0), false, 12.0).as_deref(),
        Some("n2")
    );
    assert_eq!(at(Point::new(275.0, 15.0), false, 12.0), Some(g.clone()));
    // By its frame only: inside, away from the frame, nothing.
    assert_eq!(at(Point::new(430.0, 130.0), true, 4.0), None);
    assert_eq!(at(Point::new(272.0, 130.0), true, 4.0), Some(g.clone()));
    // On the label above the frame.
    assert_eq!(at(Point::new(280.0, 5.0), false, 12.0), Some(g.clone()));
    assert_eq!(at(Point::new(-500.0, -500.0), false, 12.0), None);
    // The edge between them.
    let s = edge_shape(&c, &c.edges[0]);
    assert_eq!(edge_at(&c, bezier_point(&s, 0.5), 6.0), Some(0));
    assert_eq!(edge_at(&c, Point::new(150.0, 500.0), 6.0), None);
    // A rubber band: intersecting or inside.
    assert_eq!(
        nodes_in(&c, &Rect::new(-10.0, -10.0, 60.0, 60.0), false),
        set(&["n1"])
    );
    assert_eq!(
        nodes_in(&c, &Rect::new(-10.0, -10.0, 60.0, 60.0), true),
        none()
    );
    assert_eq!(
        nodes_in(&c, &Rect::new(-10.0, -10.0, 200.0, 200.0), true),
        set(&["n1"])
    );
    let square = Rect::new(0.0, 0.0, 100.0, 100.0);
    assert_eq!(nearest_side(&square, Point::new(98.0, 40.0)), Side::Right);
    assert_eq!(nearest_side(&square, Point::new(50.0, 2.0)), Side::Top);
}

#[test]
fn loose_edge() {
    let s = loose_shape(
        &Rect::new(0.0, 0.0, 100.0, 100.0),
        Side::Right,
        Point::new(300.0, 300.0),
    );
    assert!(s.valid);
    assert_eq!(s.start, Point::new(100.0, 50.0));
    assert_eq!(s.end_arrow[0], Point::new(300.0, 300.0));
}

#[test]
fn canvas_bounds() {
    let c = three_cards();
    assert_eq!(bounds(&c), Rect::new(0.0, 0.0, 420.0, 360.0));
    assert_eq!(bounds(&Canvas::default()), Rect::default());
    assert_eq!(
        bounds_of_ids(&c, &set(&["n3"])),
        Rect::new(100.0, 300.0, 80.0, 60.0)
    );
}
