//! `tst_canvas.cpp`: reading the spec's and Obsidian's files, writing them back byte for byte, a
//! changed node with its keys in their order and unknown keys kept, added and removed nodes in the
//! file's own layout, malformed and huge input, clipboard fragments.

mod common;

use std::collections::HashSet;

use brulion_canvas::json::{MAX_JSON_VALUES, json_number, json_string};
use brulion_canvas::*;
use brulion_qt::geom::{Point, Rect};
use common as fx;

fn read(text: &str) -> Canvas {
    read_canvas(text).unwrap_or_else(|e| panic!("not a canvas: {e:?}"))
}

fn set(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

fn none() -> HashSet<String> {
    HashSet::new()
}

/// The lines of `b` that differ from `a`'s.
fn changed_lines(a: &str, b: &str) -> Vec<String> {
    let la: Vec<&str> = a.split('\n').collect();
    let lb: Vec<&str> = b.split('\n').collect();
    (0..la.len().max(lb.len()))
        .filter(|&i| la.get(i) != lb.get(i))
        .map(|i| lb.get(i).copied().unwrap_or_default().to_owned())
        .collect()
}

fn fixed(id: &str) -> impl FnMut() -> String + '_ {
    move || id.to_owned()
}

#[test]
fn spec_sample() {
    let c = read(fx::spec_sample());
    assert_eq!(c.nodes.len(), 5);
    assert_eq!(c.edges.len(), 1);
    assert!(c.nodes[0].is_group());
    assert_eq!(c.nodes[0].label, "JSON Canvas");
    assert_eq!(c.nodes[1].file, "readme.md");
    assert_eq!(c.nodes[1].color, "6");
    assert!(c.nodes[3].text.starts_with("Learn more:\n"));
    assert_eq!(c.nodes[2].width, 217.0);
    let e = &c.edges[0];
    assert_eq!(e.from_node, "7efdbbe0c4742315");
    assert_eq!(e.from_side, "right");
    assert!(!e.arrow_at_start());
    assert!(e.arrow_at_end());
}

#[test]
fn obsidian_fields() {
    let c = read(fx::obsidian());
    assert_eq!(c.nodes.len(), 6);
    let text = c.node("a1b2c3d4e5f60718").expect("the text card");
    assert!(text.is_text());
    assert!(text.text.contains("zamówić płytki"));
    assert!(text.text.contains('\n'));
    assert_eq!(text.color, "4");
    let section = c.node("1122334455667788").expect("the section card");
    assert_eq!(section.subpath, "#Szafki");
    assert_eq!(section.color, "#ff8800");
    assert_eq!(
        c.node("abcdefabcdefabcd").expect("the link").url,
        "https://example.com/żółw"
    );
    assert_eq!(c.edges[1].to_end, "none");
    assert!(!c.edges[1].arrow_at_end());
    assert!(c.edges[2].arrow_at_start());
    assert_eq!(c.edges[0].label, "szczegóły");
}

#[test]
fn round_trip_unchanged() {
    let rows: &[(&str, &str)] = &[
        ("obsidian", fx::obsidian()),
        ("spec sample", fx::spec_sample()),
        ("pretty", fx::pretty()),
        ("advanced canvas", fx::advanced()),
        ("crlf and bom", fx::crlf_bom()),
        (
            "compact",
            r#"{"nodes":[{"id":"a","type":"text","text":"x","x":0,"y":0,"width":1,"height":1}],"edges":[]}"#,
        ),
        ("only nodes", r#"{"nodes":[]}"#),
        ("empty object", "{}"),
        ("escapes", fx::escaped()),
        (
            "fractions",
            r#"{"nodes":[{"id":"f","type":"text","text":"","x":12.5,"y":-0.25,"width":1e2,"height":60}]}"#,
        ),
        (
            "duplicate keys",
            r#"{"nodes":[{"id":"d","x":1,"x":2,"type":"text","text":"a","y":0,"width":9,"height":9}]}"#,
        ),
    ];
    for (name, text) in rows {
        let c = read_canvas(text).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(write_canvas(&c), *text, "{name}");
    }
}

#[test]
fn duplicate_keys_last_wins() {
    let c = read(
        r#"{"nodes":[{"id":"d","x":1,"x":2,"type":"text","text":"a","y":0,"width":9,"height":9}]}"#,
    );
    assert_eq!(c.nodes[0].x, 2.0);
    // A move rewrites the occurrence JSON.parse keeps; the first stays as written.
    let moved = move_nodes(c, &set(&["d"]), Point::new(10.0, 0.0));
    assert_eq!(
        write_canvas(&moved),
        r#"{"nodes":[{"id":"d","x":1,"x":12,"type":"text","text":"a","y":0,"width":9,"height":9}]}"#
    );
}

#[test]
fn escapes_decoded() {
    let c = read(fx::escaped_short());
    assert_eq!(c.nodes[0].text, "\"a\" \\ / \t\ną 😀");
    // Written back changed: JSON.stringify's escaping (Polish letters and emoji as they are).
    let edited = set_node_text(c, "q", "\"b\" \\ \t\nżółw 😀");
    assert_eq!(write_canvas(&edited), fx::escaped_written());
}

#[test]
fn moved_node_only_its_line() {
    let text = fx::obsidian();
    let c = read(text);
    let moved = move_nodes(c, &set(&["0f1e2d3c4b5a6978"]), Point::new(20.4, -10.0));
    let changed = changed_lines(text, &write_canvas(&moved));
    assert_eq!(changed.len(), 1);
    assert_eq!(
        changed[0],
        "\t\t{\"id\":\"0f1e2d3c4b5a6978\",\"type\":\"file\",\"file\":\"Projekty/Kuchnia.md\",\"x\":-20,\"y\":-290,\"width\":400,\"height\":400},"
    );
}

#[test]
fn keys_added_and_removed() {
    let text = fx::obsidian();
    let c = read(text);
    // A colour set: after the last key. A colour removed: the key goes.
    let edited = set_color(c, &set(&["0f1e2d3c4b5a6978"]), &none(), "3");
    let edited = set_color(
        edited,
        &set(&["a1b2c3d4e5f60718"]),
        &set(&["e2e2e2e2e2e2e2e2"]),
        "",
    );
    let changed = changed_lines(text, &write_canvas(&edited));
    assert_eq!(changed.len(), 3);
    assert!(changed[0].ends_with("\"width\":320,\"height\":240},"));
    assert!(changed[1].ends_with("\"width\":400,\"height\":400,\"color\":\"3\"},"));
    assert_eq!(
        changed[2],
        "\t\t{\"id\":\"e2e2e2e2e2e2e2e2\",\"fromNode\":\"0f1e2d3c4b5a6978\",\"fromSide\":\"bottom\",\"toNode\":\"1122334455667788\",\"toSide\":\"top\",\"toEnd\":\"none\"},"
    );
}

#[test]
fn unknown_keys_kept() {
    let text = fx::advanced();
    let c = read(text);
    assert_eq!(c.nodes.len(), 3);
    assert_eq!(c.nodes[2].r#type, "diagram");
    let edited = set_node_text(c, "n1", "Początek");
    let edited = set_edge_label(edited, "x1", "dalej");
    let out = write_canvas(&edited);
    assert!(out.starts_with(
        "{\n\t\"metadata\":{\"version\":\"1.0-1.0\",\"frontmatter\":{\"tags\":[\"projekt\"]},\"startNode\":\"n1\"},"
    ));
    assert!(out.contains(
        r#"{"id":"n1","type":"text","text":"Początek","styleAttributes":{"shape":"pill","border":"dashed"},"x":0,"y":0,"width":200,"height":80,"zIndex":3}"#
    ));
    assert!(out.contains(
        r#"{"id":"x1","styleAttributes":{"path":"dotted","pathfindingMethod":"square"},"fromNode":"n1","fromSide":"right","toNode":"n2","toSide":"left","label":"dalej"}"#
    ));
    // The node of an unknown type is still as written.
    assert!(out.contains(
        r#"{"id":"n3","type":"diagram","text":"(typ, którego Brulion nie zna)","x":0,"y":200,"width":200,"height":100}"#
    ));
}

// Advanced Canvas' portals: a file node of a canvas with "portal": true, the edges into the other
// canvas kept in it as "interdimensionalEdges"; kept as written when it moves or another card
// changes.
#[test]
fn advanced_canvas_portal() {
    let text = r#"{"nodes":[{"id":"p","type":"file","file":"Plany/Kuchnia.canvas","portal":true,"x":0,"y":0,"width":600,"height":400,"interdimensionalEdges":[{"id":"e9","fromNode":"acportal||p||k1","fromSide":"right","toNode":"t","toSide":"left"}]},{"id":"t","type":"text","text":"Lista zakupów","x":700,"y":0,"width":200,"height":80}],"edges":[]}"#;
    let c = read(text);
    assert_eq!(c.nodes.len(), 2);
    assert!(c.nodes[0].is_file());
    assert_eq!(c.nodes[0].file, "Plany/Kuchnia.canvas");
    assert!(c.edges.is_empty());
    assert_eq!(write_canvas(&c), text);
    let moved = move_nodes(c, &set(&["p"]), Point::new(10.0, 20.0));
    let moved = set_node_text(moved, "t", "Lista zakupów — żółw");
    let out = write_canvas(&moved);
    assert!(out.contains("\"portal\":true"), "{out}");
    assert!(
        out.contains(r#""interdimensionalEdges":[{"id":"e9","fromNode":"acportal||p||k1""#),
        "{out}"
    );
    assert!(out.contains("\"x\":10,\"y\":20"));
}

#[test]
fn added_node_in_obsidian_layout() {
    let text = fx::spec_sample();
    let c = read(text);
    let mut n = 0;
    let mut ids = || {
        n += 1;
        format!("new{n}")
    };
    let edited = add_node(
        c,
        make_text_node("Nowa karta", &Rect::new(10.2, 20.7, 250.0, 60.0), &mut ids),
    );
    let (edited, _) = connect_nodes(edited, "new1", "left", "8132d4d894c80022", "", &mut ids);
    let out = write_canvas(&edited);
    assert!(out.contains(concat!(
        "\t\t{\"id\":\"0ba565e7f30e0652\",\"type\":\"file\",\"file\":\"spec/",
        "1.0.md\",\"x\":360,\"y\":-400,\"width\":400,\"height\":400},\n",
        "\t\t{\"id\":\"new1\",\"type\":\"text\",\"text\":\"Nowa karta\",\"x\":10,\"y\":21,\"width\":250,\"height\":60}\n\t],"
    )));
    assert!(out.contains(
        "\"toSide\":\"left\"},\n\t\t{\"id\":\"new2\",\"fromNode\":\"new1\",\"fromSide\":\"left\",\"toNode\":\"8132d4d894c80022\"}\n\t]"
    ));
    assert!(out.ends_with("}\n")); // the sample's newline at the end kept
    assert!(read_canvas(&out).is_ok());
}

#[test]
fn removed_nodes() {
    let c = read(fx::spec_sample());
    let first = remove_items(c.clone(), &set(&["754a8ef995f366bc"]), &none());
    assert!(write_canvas(&first).starts_with("{\n\t\"nodes\":[\n\t\t{\"id\":\"8132d4d894c80022\""));
    // A node's edges go with it; an array left empty is written `[]`.
    let no_logo = remove_items(c.clone(), &set(&["7efdbbe0c4742315"]), &none());
    assert!(write_canvas(&no_logo).contains("\t\"edges\":[]\n}"));
    let mut all = c;
    all.nodes.clear();
    all.edges.clear();
    assert_eq!(
        write_canvas(&all),
        "{\n\t\"nodes\":[],\n\t\"edges\":[]\n}\n"
    );
}

#[test]
fn empty_files() {
    let node = r#"{"id":"a","type":"text","text":"x","x":0,"y":0,"width":250,"height":60}"#;
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "empty",
            "",
            format!("{{\n\t\"nodes\":[\n\t\t{node}\n\t],\n\t\"edges\":[]\n}}"),
        ),
        (
            "whitespace",
            " \n",
            format!("{{\n\t\"nodes\":[\n\t\t{node}\n\t],\n\t\"edges\":[]\n}}"),
        ),
        (
            "{}",
            "{}",
            format!("{{\n\t\"nodes\":[\n\t\t{node}\n\t]\n}}"),
        ),
        (
            "compact without nodes",
            "{\"edges\":[]}",
            format!("{{\"edges\":[],\"nodes\":[{node}]}}"),
        ),
        (
            "obsidian without edges",
            "{\n\t\"nodes\":[]\n}",
            format!("{{\n\t\"nodes\":[\n\t\t{node}\n\t]\n}}"),
        ),
    ];
    for (name, text, expected) in rows {
        let c = read(text);
        assert!(c.is_empty(), "{name}");
        let added = add_node(
            c,
            make_text_node("x", &Rect::new(0.0, 0.0, 250.0, 60.0), &mut fixed("a")),
        );
        assert_eq!(write_canvas(&added), expected, "{name}");
        assert!(read_canvas(&write_canvas(&added)).is_ok(), "{name}");
    }
}

#[test]
fn edges_inserted_when_missing() {
    let c = read(concat!(
        "{\n\t\"nodes\":[\n\t\t{\"id\":\"a\",\"type\":\"text\",\"text\":\"1\",\"x\":0,\"y\":0,\"width\":9,",
        "\"height\":9},\n",
        "\t\t{\"id\":\"b\",\"type\":\"text\",\"text\":\"2\",\"x\":50,\"y\":0,\"width\":9,\"height\":9}\n\t]\n}"
    ));
    let (linked, _) = connect_nodes(c, "a", "right", "b", "left", &mut fixed("e"));
    assert_eq!(
        write_canvas(&linked),
        concat!(
            "{\n\t\"nodes\":[\n\t\t{\"id\":\"a\",\"type\":\"text\",\"text\":\"1\",\"x\":0,\"y\":0,\"width\":9,",
            "\"height\":9},\n",
            "\t\t{\"id\":\"b\",\"type\":\"text\",\"text\":\"2\",\"x\":50,\"y\":0,\"width\":9,\"height\":9}\n\t],\n",
            "\t\"edges\":[\n\t\t{\"id\":\"e\",\"fromNode\":\"a\",\"fromSide\":\"right\",\"toNode\":\"b\",\"toSide\":\"left\"}\n\t]\n}"
        )
    );
}

#[test]
fn pretty_layout_kept() {
    let c = read(fx::pretty());
    let edited = set_node_text(c, "t1", "Nowy tekst");
    let edited = set_color(edited, &set(&["t1"]), &none(), "5");
    let edited = add_node(
        edited,
        make_text_node(
            "Trzecia",
            &Rect::new(0.0, 200.0, 250.0, 60.0),
            &mut fixed("t3"),
        ),
    );
    let out = write_canvas(&edited);
    assert!(out.contains("      \"text\": \"Nowy tekst\",\n"));
    assert!(out.contains("      \"height\": 60,\n      \"color\": \"5\"\n    },"));
    assert!(out.contains(
        "    },\n    {\n      \"id\": \"t3\",\n      \"type\": \"text\",\n      \"text\": \"Trzecia\",\n"
    ));
    assert!(out.contains("      \"height\": 60\n    }\n  ],"));
    assert!(out.ends_with("}\n"));
    assert!(read_canvas(&out).is_ok());
}

#[test]
fn crlf_and_bom_kept() {
    let c = read(fx::crlf_bom());
    assert_eq!(c.nodes[0].text, "ą");
    let out = write_canvas(&move_nodes(c, &set(&["a"]), Point::new(1.0, 1.0)));
    assert!(out.starts_with('\u{FEFF}'));
    assert!(out.contains("\"x\": 2, \"y\": 3,")); // the file's ": " kept
    assert!(out.ends_with("\r\n  \"edges\": []\r\n}\r\n"));
}

#[test]
fn fractions_until_moved() {
    let c = read(
        r#"{"nodes":[{"id":"f","type":"text","text":"","x":12.5,"y":-0.25,"width":1e2,"height":60}]}"#,
    );
    assert_eq!(c.nodes[0].width, 100.0);
    // Untouched numbers as written; moved ones whole.
    assert_eq!(
        write_canvas(&move_nodes(c, &set(&["f"]), Point::new(0.0, 10.0))),
        r#"{"nodes":[{"id":"f","type":"text","text":"","x":12.5,"y":10,"width":1e2,"height":60}]}"#
    );
}

#[test]
fn ids_made_for_missing_and_duplicates() {
    let text = r#"{"nodes":[{"id":"a","type":"text","text":"1","x":0,"y":0,"width":9,"height":9},{"id":"a","type":"text","text":"2","x":0,"y":0,"width":9,"height":9},{"type":"text","text":"3","x":0,"y":0,"width":9,"height":9}]}"#;
    let c = read(text);
    assert_eq!(c.nodes[0].id, "a");
    assert_ne!(c.nodes[1].id, "a");
    assert!(!c.nodes[2].id.is_empty());
    assert_ne!(c.nodes[1].id, c.nodes[2].id);
    // The same ids on every read (deterministic).
    let again = read(text);
    assert_eq!(again.nodes[1].id, c.nodes[1].id);
    assert_eq!(again.nodes[2].id, c.nodes[2].id);
    // Written with them only once the file is saved.
    let out = write_canvas(&c);
    assert!(out.contains(&format!("\"id\":\"{}\"", c.nodes[1].id)));
    assert!(out.contains(&format!(
        "{{\"type\":\"text\",\"text\":\"3\",\"x\":0,\"y\":0,\"width\":9,\"height\":9,\"id\":\"{}\"}}",
        c.nodes[2].id
    )));
}

#[test]
fn malformed() {
    let too_deep = format!("{{\"x\":{}{}}}", "[".repeat(200), "]".repeat(200));
    let rows: Vec<(&str, &str, ReadError)> = vec![
        ("text", "to nie jest JSON", ReadError::NotJson),
        (
            "truncated",
            "{\"nodes\":[{\"id\":\"a\",\"type\":\"text\"",
            ReadError::NotJson,
        ),
        ("trailing garbage", "{} {}", ReadError::NotJson),
        ("trailing comma", r#"{"nodes":[],}"#, ReadError::NotJson),
        (
            "unterminated string",
            "{\"nodes\":[{\"id\":\"a",
            ReadError::NotJson,
        ),
        ("bad escape", "{\"a\":\"\\q\"}", ReadError::NotJson),
        ("bad number", r#"{"a":-}"#, ReadError::NotJson),
        ("array root", "[1, 2]", ReadError::NotCanvas),
        ("string root", "\"canvas\"", ReadError::NotCanvas),
        ("nodes object", r#"{"nodes":{}}"#, ReadError::NotCanvas),
        ("edges string", r#"{"edges":"x"}"#, ReadError::NotCanvas),
        ("node number", r#"{"nodes":[1]}"#, ReadError::NotCanvas),
        ("edge null", r#"{"edges":[null]}"#, ReadError::NotCanvas),
        ("too deep", &too_deep, ReadError::TooLarge),
    ];
    for (name, text, error) in rows {
        assert_eq!(read_canvas(text).err(), Some(error), "{name}");
    }
}

#[test]
fn odd_but_readable() {
    // Strings where numbers belong, numbers where strings belong: read leniently, kept as written.
    let text = r#"{"nodes":[{"id":7,"type":"text","text":null,"x":"10","y":0,"width":9,"height":9,"color":3}]}"#;
    let c = read(text);
    assert_eq!(c.nodes[0].id, "7");
    assert_eq!(c.nodes[0].x, 0.0);
    assert_eq!(c.nodes[0].color, "3");
    assert_eq!(write_canvas(&c), text);
    // Infinity (1e999) reads but stays within reach when drawn.
    let far = read(
        r#"{"nodes":[{"id":"i","type":"text","text":"","x":1e999,"y":0,"width":9,"height":9}]}"#,
    );
    assert!(far.nodes[0].x.is_infinite());
    assert_eq!(node_rect(&far.nodes[0]).x, 0.0);
}

#[test]
fn huge() {
    // Beyond the size limit: refused before parsing.
    let big = format!(
        "{{\"nodes\":[],\"x\":\"{}\"}}",
        "a".repeat(MAX_CANVAS_CHARS)
    );
    assert_eq!(read_canvas(&big).err(), Some(ReadError::TooLarge));
    // Too many nodes.
    let mut many = String::from("{\"nodes\":[");
    for i in 0..=MAX_NODES {
        if i > 0 {
            many.push(',');
        }
        many.push_str(&format!("{{\"id\":\"n{i}\"}}"));
    }
    many.push_str("]}");
    assert_eq!(read_canvas(&many).err(), Some(ReadError::TooLarge));
    // Many values in one unknown key: bounded by the reader.
    let mut values = String::from("{\"x\":[");
    for i in 0..MAX_JSON_VALUES + 10 {
        values.push_str(if i > 0 { ",0" } else { "0" });
    }
    values.push_str("]}");
    assert_eq!(read_canvas(&values).err(), Some(ReadError::TooLarge));
}

#[test]
fn thousand_nodes_fast() {
    let mut c = Canvas::default();
    for i in 0..1000 {
        let id = format!("n{i}");
        c = add_node(
            c,
            make_text_node(
                &format!("Karta {i} z [[Strona {i}]] i tekstem do przeczytania"),
                &Rect::new(
                    f64::from((i % 40) * 300),
                    f64::from((i / 40) * 200),
                    250.0,
                    120.0,
                ),
                &mut fixed(&id),
            ),
        );
    }
    for i in 1..1000 {
        let id = format!("e{i}");
        c = connect_nodes(
            c,
            &format!("n{}", i - 1),
            "",
            &format!("n{i}"),
            "",
            &mut fixed(&id),
        )
        .0;
    }
    let text = write_canvas(&c);
    let back = read(&text);
    assert_eq!(back.nodes.len(), 1000);
    assert_eq!(back.edges.len(), 999);
    assert_eq!(write_canvas(&back), text);
}

#[test]
fn json_numbers() {
    let rows: &[(&str, f64, &str)] = &[
        ("zero", 0.0, "0"),
        ("minus zero", -0.0, "0"),
        ("integer", -15.0, "-15"),
        ("fraction", 1.5, "1.5"),
        ("small", 1.5e-7, "1.5e-7"),
        ("large", 1e21, "1e+21"),
        ("nan", f64::NAN, "0"),
    ];
    for (name, value, expected) in rows {
        assert_eq!(json_number(*value), *expected, "{name}");
    }
}

#[test]
fn json_strings() {
    assert_eq!(
        json_string("a\"b\\c\nd\u{1}ż"),
        "\"a\\\"b\\\\c\\nd\\u0001ż\""
    );
    // (A lone surrogate cannot reach Rust: the C++'s `"\ud800"` row has no counterpart.)
    assert_eq!(json_string("😀"), "\"😀\"");
}

#[test]
fn fragments() {
    let c = read(fx::obsidian());
    let text = fragment_text(&c, &set(&["a1b2c3d4e5f60718", "0f1e2d3c4b5a6978"]), &none());
    let f = parse_fragment(&text).expect("a fragment");
    assert_eq!(f.nodes.len(), 2);
    assert_eq!(f.edges.len(), 1); // only the edge between them
    assert_eq!(f.edges[0].id, "e1e1e1e1e1e1e1e1");
    assert!(f.nodes[0].text.contains("zamówić"));
    // Not fragments.
    assert!(parse_fragment("Zwykły tekst").is_none());
    assert!(parse_fragment("https://example.com").is_none());
    assert!(parse_fragment("{\"a\":1}").is_none());
    assert!(parse_fragment("{\"nodes\":[]}").is_none());
    assert!(parse_fragment("{\"nodes\":[1]}").is_none());
}

#[test]
fn paths() {
    let rows: &[(&str, &str, bool, &str)] = &[
        ("plain", "Tablica.canvas", true, "Tablica"),
        (
            "folder",
            "Plany/Remont kuchni.canvas",
            true,
            "Remont kuchni",
        ),
        ("upper case", "A.CANVAS", true, "A"),
        ("hidden name", "x/.canvas", false, ".canvas"),
        ("note", "Tablica.md", false, "Tablica.md"),
        ("canvas folder", "canvas/Tablica.md", false, "Tablica.md"),
    ];
    for (name, path, canvas, title) in rows {
        assert_eq!(is_canvas_path(path), *canvas, "{name}");
        assert_eq!(canvas_title(path), *title, "{name}");
    }
}

// ---- beyond the C++ tests ------------------------------------------------------------------------

#[test]
fn lone_surrogate_escapes() {
    // The C++ keeps a lone `\ud800` in its UTF-16; Rust reads U+FFFD (a pair of escapes is one
    // character in both). Unchanged, the node is written as read in both.
    let c = read(fx::escaped());
    assert_eq!(c.nodes[0].text, "\"cudzysłów\" \\ / \t\ną 😀 \u{FFFD}");
    assert_eq!(write_canvas(&c), fx::escaped());
    let c = read(r#"{"nodes":[{"id":"s","text":"\ud83d\ud83d\ude00\udc00x\ud83d"}]}"#);
    assert_eq!(c.nodes[0].text, "\u{FFFD}😀\u{FFFD}x\u{FFFD}");
}

#[test]
fn underflow_reads_as_infinity() {
    // `QLocale::c().toDouble("1e-999")` fails like an overflow; the C++ takes infinity (kept).
    let c =
        read(r#"{"nodes":[{"id":"u","x":1e-999,"y":-1e-999,"width":-1e999,"height":0.5e-320}]}"#);
    assert_eq!(c.nodes[0].x, f64::INFINITY);
    assert_eq!(c.nodes[0].y, f64::NEG_INFINITY);
    assert_eq!(c.nodes[0].width, f64::NEG_INFINITY);
    assert_eq!(c.nodes[0].height, 0.5e-320); // a denormal is a number
}

#[test]
fn long_s_canvas() {
    // Qt's case-insensitive endsWith folds "ſ" to "s".
    assert!(is_canvas_path("Plany/Tablica.CANVAſ"));
    assert_eq!(canvas_title("Plany/Tablica.CANVAſ"), "Tablica");
}

#[test]
fn node_styles() {
    let c = read(fx::advanced());
    assert_eq!(
        node_style(&c.nodes[0]),
        NodeStyle {
            shape: "pill".into(),
            border: "dashed".into(),
            text_align: String::new()
        }
    );
    assert_eq!(node_style(&c.nodes[1]), NodeStyle::default());
    let c = read(
        r#"{"nodes":[{"id":"a","styleAttributes":{"shape":"star","textAlign":"right","border":"dotted"}},{"id":"b","styleAttributes":[1]}]}"#,
    );
    assert_eq!(node_style(&c.nodes[0]).shape, "");
    assert_eq!(node_style(&c.nodes[0]).text_align, "right");
    assert_eq!(node_style(&c.nodes[0]).border, "dotted");
    assert_eq!(node_style(&c.nodes[1]), NodeStyle::default());
}
