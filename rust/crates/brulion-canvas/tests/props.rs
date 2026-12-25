//! Property tests: files read and written back byte for byte, written canvases read back with the
//! same content, edits that leave every other node's bytes alone, merges that are deterministic and
//! keep the other side when one side did not change, JSON strings and numbers that read back, the
//! index text's segments, and no panic on any text.

use std::collections::HashSet;
use std::sync::Arc;

use brulion_canvas::json::{json_number, json_string, parse_json};
use brulion_canvas::*;
use brulion_markdown::VaultConfig;
use brulion_qt::geom::{Point, Rect};
use proptest::prelude::*;

const WORDS: &[&str] = &[
    "Zażółć",
    "gęślą",
    "jaźń",
    "😀",
    "[[Dom]]",
    "#remont",
    "- [ ] zadanie",
    "\n",
    "\r\n",
    "\"",
    "\\",
    "\t",
    "```",
    "$$",
    "<!--",
    "ŁÓDŹ",
    "\u{1}",
    "a/b",
    " ",
];

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(WORDS), 0..8).prop_map(|w| w.concat())
}

#[derive(Debug, Clone)]
struct NodeSpec {
    kind: usize,
    text: String,
    rect: (i32, i32, i32, i32),
    color: usize,
}

fn node_spec() -> impl Strategy<Value = NodeSpec> {
    (
        0usize..5,
        text(),
        (-5000i32..5000, -5000i32..5000, -50i32..900, -50i32..900),
        0usize..5,
    )
        .prop_map(|(kind, text, rect, color)| NodeSpec {
            kind,
            text,
            rect,
            color,
        })
}

fn build(specs: &[NodeSpec], edges: &[(usize, usize, usize)]) -> Canvas {
    let mut c = Canvas::default();
    let mut counter = 0;
    let mut ids = || {
        counter += 1;
        format!("n{counter}")
    };
    for s in specs {
        let r = Rect::new(
            f64::from(s.rect.0),
            f64::from(s.rect.1),
            f64::from(s.rect.2),
            f64::from(s.rect.3),
        );
        let mut n = match s.kind {
            0 => make_text_node(&s.text, &r, &mut ids),
            1 => make_file_node(&format!("{}.md", s.text.trim()), "#Ogród", &r, &mut ids),
            2 => make_link_node(&s.text, &r, &mut ids),
            3 => make_node(GROUP_TYPE, &r, &mut ids),
            _ => make_node("diagram", &r, &mut ids),
        };
        n.color = ["", "1", "6", "#ff8800", "#abc"][s.color].into();
        if n.is_group() {
            n.label = s.text.clone();
        }
        c = add_node(c, n);
    }
    let all: Vec<String> = c.nodes.iter().map(|n| n.id.clone()).collect();
    if !all.is_empty() {
        for (i, (a, b, side)) in edges.iter().enumerate() {
            let side = ["", "top", "right", "bottom", "left"][side % 5];
            let id = format!("e{i}");
            c = connect_nodes(
                c,
                &all[a % all.len()],
                side,
                &all[b % all.len()],
                "",
                &mut || id.clone(),
            )
            .0;
        }
    }
    c
}

/// The same canvas written in another layout: pretty-printed with two spaces (as JSON.stringify
/// with an indent), CRLF and a BOM, or compact on one line.
fn relayout(text: &str, how: usize) -> String {
    match how {
        0 => text.to_owned(),
        1 => text.replace("\n\t\t", "\n    ").replace("\n\t", "\n  "),
        2 => format!("\u{FEFF}{}\r\n", text.replace('\n', "\r\n")),
        _ => text.replace(['\n', '\t'], ""),
    }
}

fn canvas_case() -> impl Strategy<Value = (Vec<NodeSpec>, Vec<(usize, usize, usize)>, usize)> {
    (
        prop::collection::vec(node_spec(), 0..8),
        prop::collection::vec((0usize..8, 0usize..8, 0usize..5), 0..6),
        0usize..4,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn read_write_unchanged((specs, edges, how) in canvas_case()) {
        let text = relayout(&write_canvas(&build(&specs, &edges)), how);
        let c = read_canvas(&text).expect("a canvas");
        prop_assert_eq!(write_canvas(&c), text.clone());
        // And again: reading what was written gives the same canvas.
        let again = read_canvas(&write_canvas(&c)).expect("a canvas");
        prop_assert!(again.same_content(&c));
    }

    /// Two at work in one file: what neither touched stays byte for byte, what either added or typed
    /// is there, and the board alone at work is written as it is.
    #[test]
    fn an_open_board_saved_into_its_file(
        (specs, edges, how) in canvas_case(),
        mine in prop::collection::vec((0usize..6, 0usize..8, text()), 0..5),
        theirs in prop::collection::vec((0usize..6, 0usize..8, text()), 0..5),
    ) {
        let text = relayout(&write_canvas(&build(&specs, &edges)), how);
        let base = read_canvas(&text).expect("a canvas");
        prop_assert_eq!(write_canvas(&merge_into_file(&base, &base, &base)), text);
        let edited = |who: &str, steps: &[(usize, usize, String)]| {
            let mut c = base.clone();
            for (i, (what, at, words)) in steps.iter().enumerate() {
                let id = base.nodes.get(at % base.nodes.len().max(1)).map(|n| n.id.clone());
                let ids: HashSet<String> = id.iter().cloned().collect();
                let id = id.unwrap_or_default();
                c = match what {
                    0 => remove_items(c, &ids, &HashSet::new()),
                    1 => move_nodes(c, &ids, Point::new(7.0, -3.0)),
                    2 => set_node_text(c, &id, &format!("{who}{i}{words}")),
                    3 => set_color(c, &ids, &HashSet::new(), "3"),
                    4 => reorder(c, &ids, Order::Front),
                    _ => add_node(c, make_text_node(words, &Rect::new(0.0, 0.0, 200.0, 60.0), &mut || {
                        format!("{who}{i}")
                    })),
                };
            }
            c
        };
        let ours = edited("tu", &mine);
        // The other's board is what its file says.
        let file = read_canvas(&write_canvas(&edited("tam", &theirs))).expect("a canvas");
        prop_assert_eq!(write_canvas(&merge_into_file(&base, &ours, &base)), write_canvas(&ours));
        prop_assert_eq!(write_canvas(&merge_into_file(&base, &base, &file)), write_canvas(&file));

        let saved = merge_into_file(&base, &ours, &file);
        for n in ours.nodes.iter().chain(&file.nodes).filter(|n| base.node(&n.id).is_none()) {
            prop_assert!(saved.node(&n.id).is_some(), "the new card {} is gone", n.id);
        }
        for n in &ours.nodes {
            if base.node(&n.id).is_some_and(|b| b.text != n.text) {
                prop_assert_eq!(&saved.node(&n.id).expect("a card typed into").text, &n.text);
            }
        }
        let again = read_canvas(&write_canvas(&saved)).expect("a canvas");
        prop_assert!(again.same_content(&saved));
        // Sent once more (the answer was lost), it changes no card, and adds none.
        let mut twice = merge_into_file(&base, &ours, &again);
        let mut once = again.clone();
        for c in [&mut twice, &mut once] {
            c.nodes.sort_by(|a, b| a.id.cmp(&b.id));
            c.edges.sort_by(|a, b| a.id.cmp(&b.id));
        }
        prop_assert!(twice.same_content(&once));
    }

    #[test]
    fn written_canvases_read_back((specs, edges, _how) in canvas_case()) {
        let c = build(&specs, &edges);
        let back = read_canvas(&write_canvas(&c)).expect("a canvas");
        prop_assert!(back.same_content(&c));
    }

    #[test]
    fn edits_keep_other_nodes(
        (specs, edges, how) in canvas_case(),
        pick in 0usize..8,
        new_text in text(),
        delta in (-100i32..100, -100i32..100),
    ) {
        prop_assume!(!specs.is_empty());
        let text = relayout(&write_canvas(&build(&specs, &edges)), how);
        let c = read_canvas(&text).expect("a canvas");
        let id = c.nodes[pick % c.nodes.len()].id.clone();
        let only = HashSet::from([id.clone()]);
        let edited = set_node_text(c.clone(), &id, &new_text);
        let edited = move_nodes(edited, &only, Point::new(f64::from(delta.0), f64::from(delta.1)));
        let out = write_canvas(&edited);
        for n in c.nodes.iter().filter(|n| n.id != id) {
            let source = &n.origin.as_ref().expect("read").source;
            prop_assert!(out.contains(source.as_str()), "{} lost", n.id);
        }
        for e in &c.edges {
            let source = &e.origin.as_ref().expect("read").source;
            prop_assert!(out.contains(source.as_str()));
        }
        let back = read_canvas(&out).expect("a canvas");
        prop_assert!(back.same_content(&edited));
    }

    #[test]
    fn merges(
        (specs, edges, how) in canvas_case(),
        (ours_text, theirs_text) in (text(), text()),
        pick in 0usize..8,
    ) {
        let text = relayout(&write_canvas(&build(&specs, &edges)), how);
        let base = read_canvas(&text).expect("a canvas");
        let mut theirs = add_node(
            base.clone(),
            make_text_node(&theirs_text, &Rect::new(0.0, 0.0, 100.0, 50.0), &mut || "t1".into()),
        );
        if !theirs.nodes.is_empty() {
            let id = theirs.nodes[pick % theirs.nodes.len()].id.clone();
            theirs = remove_items(theirs, &HashSet::from([id]), &HashSet::new());
        }
        // Nothing changed here: the merge is theirs.
        prop_assert!(merge(Some(&base), &base, &theirs).same_content(&theirs));
        // Deterministic, and a file merge reads back.
        let ours = add_node(
            base.clone(),
            make_text_node(&ours_text, &Rect::new(0.0, 0.0, 100.0, 50.0), &mut || "o1".into()),
        );
        let a = write_canvas(&merge(Some(&base), &ours, &theirs));
        let b = write_canvas(&merge(Some(&base), &ours, &theirs));
        prop_assert_eq!(&a, &b);
        let files = merge_canvas_files(&text, &write_canvas(&ours), &write_canvas(&theirs));
        prop_assert!(files.is_some());
        prop_assert!(read_canvas(&files.unwrap()).is_ok());
    }

    #[test]
    fn json_strings_read_back(s in "\\PC*") {
        let doc = parse_json(&json_string(&s)).expect("JSON");
        prop_assert_eq!(doc.root.string, s);
    }

    #[test]
    fn json_numbers_read_back(bits in any::<u64>()) {
        let v = f64::from_bits(bits);
        prop_assume!(v.is_finite());
        let doc = parse_json(&json_number(v)).expect("JSON");
        prop_assert!(doc.root.number == v || (v == 0.0 && doc.root.number == 0.0));
    }

    #[test]
    fn index_segments((specs, edges, _how) in canvas_case()) {
        let c = build(&specs, &edges);
        let t = index_text(&c);
        let lines = t.text.split('\n').count();
        let mut last: Option<usize> = None;
        for s in &t.segments {
            prop_assert!(s.first_line <= s.last_line);
            prop_assert!(s.last_line < lines);
            prop_assert!(last.is_none_or(|l| s.first_line > l));
            last = Some(s.last_line);
            let at = node_at_line(&t, s.first_line).expect("a card");
            prop_assert_eq!(at, (s.node_id.clone(), s.edge_id.clone()));
        }
    }

    /// Whatever a card and a group's label hold, the link of the card after them is read.
    #[test]
    fn a_link_is_read_after_any_text(before in text(), any in "\\PC{0,40}", label in text()) {
        let r = Rect::new(0.0, 0.0, 200.0, 100.0);
        let mut c = Canvas::default();
        for (i, t) in [&before, &any].into_iter().enumerate() {
            c = add_node(c, make_text_node(t, &r, &mut || format!("t{i}")));
        }
        let mut group = make_node(GROUP_TYPE, &r, &mut || "g".into());
        group.label = label;
        c = add_node(c, group);
        c = add_node(c, make_file_node("Żółw.md", "", &r, &mut || "plik".into()));
        let t = index_text(&c);
        let note = index_note("a.canvas", &Arc::from(t.text.as_str()), &t.segments, &VaultConfig::default());
        let at = t.segments.last().expect("the file's").first_line;
        prop_assert!(note.links.iter().any(|l| l.target == "Żółw.md" && l.line == at));
    }

    #[test]
    fn no_panic_on_any_text(s in "\\PC{0,200}") {
        let _ = read_canvas(&s);
        let _ = parse_fragment(&s);
        let _ = index_text_of_file(&s);
        let _ = plain_lines(&s, 12, 20);
        let _ = rewrite_canvas(&s, &mut |t| t.to_owned(), &mut |p| p.to_owned());
    }

    #[test]
    fn no_panic_on_broken_canvases((specs, edges, how) in canvas_case(), cut in any::<prop::sample::Index>()) {
        let text = relayout(&write_canvas(&build(&specs, &edges)), how);
        let mut at = cut.index(text.len() + 1);
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        let _ = read_canvas(&text[..at]);
        let _ = read_canvas(&format!("{}{}", &text[..at], text[at..].replacen('"', "", 1)));
    }
}
