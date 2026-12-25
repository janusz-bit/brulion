//! `tst_canvas_index.cpp`: the Markdown text of a canvas's cards, the links of file and text nodes,
//! what of a note never applies (tasks, reminders, properties, ids), the card at a line, the
//! rewriting of paths and links on a rename; the SVG picture.

mod common;

use std::sync::Arc;

use brulion_canvas::*;
use brulion_markdown::{LinkKind, ParsedNote, VaultConfig};
use brulion_qt::geom::{Rect, Size};
use common as fx;

fn read(text: &str) -> Canvas {
    read_canvas(text).expect("a canvas")
}

/// The note of a text that is one card's.
fn note(path: &str, text: &str) -> ParsedNote {
    let segment = IndexSegment {
        first_line: 0,
        last_line: text.matches('\n').count(),
        ..IndexSegment::default()
    };
    index_note(path, &Arc::from(text), &[segment], &VaultConfig::default())
}

fn note_of(path: &str, text: &IndexText) -> ParsedNote {
    index_note(
        path,
        &Arc::from(text.text.as_str()),
        &text.segments,
        &VaultConfig::default(),
    )
}

fn targets(note: &ParsedNote) -> Vec<String> {
    note.links
        .iter()
        .map(|l| {
            if l.heading.is_empty() {
                l.target.clone()
            } else {
                format!("{}#{}", l.target, l.heading)
            }
        })
        .collect()
}

fn text_node(text: &str, y: f64) -> Node {
    make_text_node(text, &Rect::new(0.0, y, 250.0, 60.0), &mut new_id)
}

#[test]
fn text_of_cards() {
    let t = index_text(&read(fx::obsidian()));
    // Group label, the text card, the note, its section, the picture, the web page, the label.
    assert!(
        t.text
            .starts_with("Remont kuchni\n\n# Plan\n\n- [ ] zamówić płytki\n")
    );
    assert!(t.text.contains(concat!(
        "\n\n[[Projekty/Kuchnia.md]]\n\n[[Projekty/Kuchnia.md#Szafki]]\n\n[[assets/płytki.jpg]]\n\n",
        "<https://example.com/żółw>\n\nszczegóły"
    )));
    assert_eq!(t.segments.len(), 7);
    assert_eq!(t.segments[0].node_id, "5b4c2f0e9a1d3c7e");
    assert_eq!(t.segments[1].first_line, 2);
    assert_eq!(t.segments[1].last_line, 7);
    assert_eq!(t.segments.last().unwrap().edge_id, "e1e1e1e1e1e1e1e1");
    assert_eq!(
        node_at_line(&t, 4),
        Some(("a1b2c3d4e5f60718".to_owned(), String::new()))
    );
    assert_eq!(
        node_at_line(&t, t.segments.last().unwrap().first_line),
        Some((String::new(), "e1e1e1e1e1e1e1e1".to_owned()))
    );
    assert_eq!(node_at_line(&t, 1), None); // the blank line between two cards
    assert_eq!(node_at_line(&t, 999), None);
}

#[test]
fn parsed_note() {
    let t = index_text(&read(fx::obsidian()));
    let n = note_of("Plany/Kuchnia.canvas", &t);
    assert_eq!(n.title, "Kuchnia");
    assert_eq!(
        targets(&n),
        [
            "Budżet domowy",
            "Projekty/Kuchnia.md",
            "Projekty/Kuchnia.md#Szafki",
            "assets/płytki.jpg",
            "https://example.com/żółw"
        ]
    );
    assert!(n.tags.contains(&"remont".to_owned()));
    // A card's task is no task of the notebook.
    assert!(n.tasks.is_empty());
    assert!(n.blocks.iter().all(|b| b.task.is_none()));
}

#[test]
fn note_things_left_out() {
    let c = add_node(
        Canvas::default(),
        text_node("---\ntags: [x]\naliases: [Inna]\n---\nkey:: value", 0.0),
    );
    let c = add_node(
        c,
        text_node(
            "- [ ] zadanie 📅 2026-11-21 ⏰ 2026-11-21 09:00 ^blok1",
            100.0,
        ),
    );
    let t = index_text(&c);
    assert!(t.text.starts_with("\n---")); // never frontmatter
    let n = note_of("journals/2026-11-20.canvas", &t);
    assert!(n.frontmatter.is_empty());
    assert!(n.aliases.is_empty());
    assert!(n.properties.is_empty());
    assert!(n.tasks.is_empty());
    assert!(n.reminders.is_empty());
    assert!(n.block_ids.is_empty());
    assert!(n.journal_date.is_none());
    for b in &n.blocks {
        assert!(b.reminders.is_empty());
        assert!(b.id.is_empty());
    }
}

#[test]
fn cards_stay_apart() {
    // An unclosed fence or math block in one card never swallows the next card.
    let mut c = Canvas::default();
    for (i, text) in [
        "```js\nlet a = 1",
        "$$\nx^2",
        "<!-- komentarz",
        "Zobacz [[Dom]]\r\n\r\n",
    ]
    .into_iter()
    .enumerate()
    {
        c = add_node(c, text_node(text, 100.0 * i as f64));
    }
    let t = index_text(&c);
    assert!(
        t.text
            .contains("let a = 1\n```\n\n$$\nx^2\n$$\n\n<!-- komentarz -->\n\nZobacz [[Dom]]")
    );
    assert!(!t.text.contains('\r'));
    assert_eq!(targets(&note_of("A.canvas", &t)), ["Dom"]);
}

#[test]
fn file_links() {
    let rows: &[(&str, &str, &str, &str)] = &[
        ("note", "Dom.md", "", "[[Dom.md]]"),
        ("heading", "Dom.md", "#Ogród", "[[Dom.md#Ogród]]"),
        ("block", "a/Dom.md", "#^abc", "[[a/Dom.md#^abc]]"),
        ("subpath without #", "Dom.md", "Ogród", "[[Dom.md#Ogród]]"),
        (
            "brackets",
            "a/[Szkic] 1.png",
            "",
            "[(Szkic) 1.png](a/%5BSzkic%5D%201.png)",
        ),
        ("hash", "C#.md", "", "[C#.md](C%23.md)"),
    ];
    for (name, path, subpath, link) in rows {
        assert_eq!(file_link(path, subpath), *link, "{name}");
        // Each resolves to its file.
        let n = note("x.canvas", link);
        assert_eq!(n.links.len(), 1, "{name}");
        assert_eq!(n.links[0].target, *path, "{name}");
    }
}

#[test]
fn unreadable_file() {
    assert_eq!(index_text_of_file("nie JSON").text, "");
    assert_eq!(index_text_of_file("").text, "");
}

#[test]
fn rewrite_paths() {
    let text = fx::obsidian();
    let (out, paths) = rewrite_canvas(
        text,
        &mut |t| t.replace("[[Budżet domowy]]", "[[Finanse/Budżet domowy]]"),
        &mut |p| {
            if p == "Projekty/Kuchnia.md" {
                "Archiwum/Kuchnia.md".into()
            } else {
                p.into()
            }
        },
    )
    .expect("a canvas");
    assert_eq!(paths, 2);
    assert!(out.contains("\"file\":\"Archiwum/Kuchnia.md\",\"x\":-40"));
    assert!(out.contains("\"file\":\"Archiwum/Kuchnia.md\",\"subpath\":\"#Szafki\""));
    assert!(out.contains("[[Finanse/Budżet domowy]]"));
    // Untouched lines as they were.
    assert!(out.contains(
        "\t\t{\"id\":\"99aabbccddeeff00\",\"type\":\"file\",\"file\":\"assets/płytki.jpg\",\"x\":-400,\"y\":0,\"width\":320,\"height\":240},"
    ));
    // Nothing to change: the same text, byte for byte.
    let (same, _) = rewrite_canvas(text, &mut |t| t.into(), &mut |p| p.into()).unwrap();
    assert_eq!(same, text);
    assert!(rewrite_canvas("{", &mut |t| t.into(), &mut |p| p.into()).is_none());
}

#[test]
fn group_backgrounds_rewritten() {
    let mut g = make_node(GROUP_TYPE, &Rect::new(0.0, 0.0, 400.0, 300.0), &mut new_id);
    g.background = "assets/tło.png".into();
    let c = add_node(Canvas::default(), g);
    let (out, paths) = rewrite_canvas(&write_canvas(&c), &mut |t| t.into(), &mut |p| {
        if p == "assets/tło.png" {
            "obrazy/tło.png".into()
        } else {
            p.into()
        }
    })
    .unwrap();
    assert_eq!(paths, 1);
    assert!(out.contains("\"background\":\"obrazy/tło.png\""));
}

#[test]
fn group_background_in_index_text() {
    let cases: &[(&str, &str, &str)] = &[
        ("plain", "assets/tło.png", "assets/tło.png"),
        ("spaces", "assets/moje tło.png", "assets/moje tło.png"),
        ("brackets", "a/[Szkic] 1.png", "a/[Szkic] 1.png"),
        ("hash", "a/bg#1.png", "a/bg#1.png"),
        ("pipe", "a/bg|1.png", "a/bg|1.png"),
        ("caret", "a/bg^1.png", "a/bg^1.png"),
        ("trimmed", "  assets/trim.png  ", "assets/trim.png"),
        ("dot-slash", "./assets/rel.png", "./assets/rel.png"),
        ("backslash", r"assets\win.png", r"assets\win.png"),
        ("upper", "ASSETS/UPPER.PNG", "ASSETS/UPPER.PNG"),
        ("bare", "bare.png", "bare.png"),
        (
            "nfd",
            "assets/z\u{0307}o\u{0301}łw.png",
            "assets/z\u{0307}o\u{0301}łw.png",
        ),
    ];
    for (name, background, expected_target) in cases {
        let mut g = make_node(GROUP_TYPE, &Rect::new(0.0, 0.0, 400.0, 300.0), &mut new_id);
        g.id = "grp1".into();
        g.label = "Tło grupy".into();
        g.background = (*background).into();
        let c = add_node(Canvas::default(), g);
        let t = index_text(&c);
        let expected_link = file_link(background.trim(), "");
        assert_eq!(t.text, format!("Tło grupy\n\n{expected_link}"), "{name}");
        assert_eq!(t.segments.len(), 2, "{name}");
        assert_eq!(
            node_at_line(&t, t.segments[1].first_line),
            Some(("grp1".to_owned(), String::new())),
            "{name}"
        );
        let n = note_of("Plany/Tło.canvas", &t);
        assert_eq!(targets(&n), [*expected_target], "{name}");
    }

    // Group without a label still indexes its background picture.
    let mut g = make_node(GROUP_TYPE, &Rect::new(0.0, 0.0, 400.0, 300.0), &mut new_id);
    g.id = "grp_nolabel".into();
    g.background = "assets/solo.png".into();
    let t = index_text(&add_node(Canvas::default(), g));
    assert_eq!(t.text, "[[assets/solo.png]]");
    assert_eq!(
        node_at_line(&t, 0),
        Some(("grp_nolabel".to_owned(), String::new()))
    );

    // Group with blank/whitespace background adds only its label.
    let mut g = make_node(GROUP_TYPE, &Rect::new(0.0, 0.0, 400.0, 300.0), &mut new_id);
    g.id = "grp_blank".into();
    g.label = "Bez tła".into();
    g.background = "   ".into();
    let t = index_text(&add_node(Canvas::default(), g));
    assert_eq!(t.text, "Bez tła");
    assert_eq!(t.segments.len(), 1);

    // An address is no page of the notebook, and a picture written into the canvas is no text.
    for (background, expected) in [
        (
            "https://example.com/i/tapeta",
            "Tło\n\n<https://example.com/i/tapeta>",
        ),
        ("data:image/png;base64,iVBORw0KGgo=", "Tło"),
        ("DATA:image/png;base64,iVBORw0KGgo=", "Tło"),
    ] {
        let mut g = make_node(GROUP_TYPE, &Rect::new(0.0, 0.0, 400.0, 300.0), &mut new_id);
        g.id = "grp_address".into();
        g.label = "Tło".into();
        g.background = background.into();
        let t = index_text(&add_node(Canvas::default(), g));
        assert_eq!(t.text, expected, "{background}");
        assert!(
            note_of("Plany/Tło.canvas", &t)
                .links
                .iter()
                .all(|l| l.kind != LinkKind::Wiki),
            "{background}"
        );
    }
}

#[test]
fn svg_picture() {
    let c = set_node_text(
        read(fx::obsidian()),
        "a1b2c3d4e5f60718",
        "# Plan <script>alert(1)</script>\n\n- [x] zrobione & gotowe",
    );
    let mut o = SvgOptions {
        picture_data_url: Some(Box::new(|path: &str| {
            if path.ends_with(".jpg") {
                "data:image/jpeg;base64,AAAA".into()
            } else {
                String::new()
            }
        })),
        note_text: Some(Box::new(|_: &str, _: &str| "Szafki i blaty".into())),
        ..SvgOptions::default()
    };
    let svg = to_svg(&c, &o);
    assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
    assert!(svg.contains("Remont kuchni"));
    assert!(svg.contains(">Plan"));
    assert!(!svg.contains("<script"));
    assert!(svg.contains("[x] zrobione &amp; gotowe"));
    assert!(svg.contains("href=\"data:image/jpeg;base64,AAAA\""));
    assert!(svg.contains("Szafki i blaty"));
    assert!(svg.contains("https://example.com/żółw"));
    assert!(svg.contains("szczegóły"));
    assert!(svg.contains("stroke=\"#ec7500\"")); // the orange edge
    // A data URL that is no picture is never embedded.
    o.picture_data_url = Some(Box::new(|_: &str| "javascript:alert(1)".into()));
    assert!(!to_svg(&c, &o).contains("javascript"));
    let size = svg_size(&c, &o);
    assert!(size.width > 1300.0 && size.width < 1500.0);
    // A huge canvas is scaled down to the limit.
    let big = add_node(
        Canvas::default(),
        make_text_node("a", &Rect::new(0.0, 0.0, 100000.0, 100.0), &mut new_id),
    );
    assert_eq!(svg_size(&big, &SvgOptions::default()).width, 8192.0);
    assert!(to_svg(&Canvas::default(), &SvgOptions::default()).contains("<svg"));
}

#[test]
fn advanced_canvas_styles() {
    // (style as written, shape, border, align, drawn in the SVG)
    let rows: &[(&str, &str, &str, &str, &str, &str)] = &[
        ("none", "", "", "", "", "rx=\"10\""),
        (
            "a pill",
            "{\"shape\":\"pill\"}",
            "pill",
            "",
            "",
            "<rect x=\"0\" y=\"0\" width=\"200\" height=\"80\" rx=\"40\"",
        ),
        (
            "a circle",
            "{\"shape\":\"circle\"}",
            "circle",
            "",
            "",
            "<ellipse cx=\"100\" cy=\"40\" rx=\"100\" ry=\"40\"",
        ),
        (
            "a diamond, dashed",
            "{\"shape\":\"diamond\",\"border\":\"dashed\"}",
            "diamond",
            "dashed",
            "",
            "<polygon points=\"100,0 200,40 100,80 0,40\" fill=\"none\" stroke=\"#cfcfcf\" stroke-width=\"2\" stroke-dasharray=\"8 6\"",
        ),
        (
            "a parallelogram",
            "{\"shape\":\"parallelogram\"}",
            "parallelogram",
            "",
            "",
            "<polygon points=\"40,0 200,0 160,80 0,80\"",
        ),
        (
            "a database, dotted",
            "{\"shape\":\"database\",\"border\":\"dotted\"}",
            "database",
            "dotted",
            "",
            "rx=\"0\" fill=\"none\" stroke=\"#cfcfcf\" stroke-width=\"2\" stroke-dasharray=\"2 4\"/>\n<ellipse cx=\"100\" cy=\"0\" rx=\"100\" ry=\"12\"",
        ),
        (
            "a document",
            "{\"shape\":\"document\"}",
            "document",
            "",
            "",
            "<path d=\"M0 0 H200 V66.67 Q150 53.33 100 66.67 T0 66.67 Z\"",
        ),
        (
            "a predefined process",
            "{\"shape\":\"predefined-process\"}",
            "predefined-process",
            "",
            "",
            "<line x1=\"180\" y1=\"0\" x2=\"180\" y2=\"80\"",
        ),
        (
            "no border, centred",
            "{\"border\":\"invisible\",\"textAlign\":\"center\"}",
            "",
            "invisible",
            "center",
            "<g text-anchor=\"middle\" transform=\"translate(86 0)\">",
        ),
        (
            "right",
            "{\"textAlign\":\"right\"}",
            "",
            "",
            "right",
            "<g text-anchor=\"end\" transform=\"translate(172 0)\">",
        ),
        (
            "unknown values",
            "{\"shape\":\"żółw\",\"border\":7,\"textAlign\":\"justify\"}",
            "",
            "",
            "",
            "rx=\"10\"",
        ),
        ("not an object", "\"pill\"", "", "", "", "rx=\"10\""),
    ];
    for (name, style, shape, border, align, drawn) in rows {
        let text = format!(
            "{{\"nodes\":[{{\"id\":\"n1\",\"type\":\"text\",\"text\":\"Zażółć\",\"x\":0,\"y\":0,\"width\":200,\"height\":80{}}}],\"edges\":[]}}",
            if style.is_empty() {
                String::new()
            } else {
                format!(",\"styleAttributes\":{style}")
            }
        );
        let c = read(&text);
        let got = node_style(&c.nodes[0]);
        assert_eq!(got.shape, *shape, "{name}");
        assert_eq!(got.border, *border, "{name}");
        assert_eq!(got.text_align, *align, "{name}");
        let svg = to_svg(&c, &SvgOptions::default());
        assert!(svg.contains(drawn), "{name}: {svg}");
        assert_eq!(
            svg.contains("stroke-width=\"2\""),
            *border != "invisible",
            "{name}"
        );
        // Written back as it was.
        assert_eq!(write_canvas(&c), text, "{name}");
    }
}

#[test]
fn outline_paths() {
    let rows: &[(&str, &str, &str)] = &[
        ("diamond", "diamond", "M100 0 L200 40 L100 80 L0 40 Z"),
        (
            "parallelogram",
            "parallelogram",
            "M40 0 L200 0 L160 80 L0 80 Z",
        ),
        (
            "document",
            "document",
            "M0 0 H200 V66.67 Q150 53.33 100 66.67 T0 66.67 Z",
        ),
        (
            "predefined process",
            "predefined-process",
            "M0 0 H200 V80 H0 Z M20 0 V80 M180 0 V80",
        ),
        (
            "database",
            "database",
            "M0 0 H200 V80 H0 Z M0 0 A100 12 0 1 0 200 0 A100 12 0 1 0 0 0",
        ),
        ("a rectangle", "", ""),
        ("a pill (the board rounds it)", "pill", ""),
    ];
    for (name, shape, path) in rows {
        assert_eq!(outline_path(shape, Size::new(200.0, 80.0)), *path, "{name}");
        // A parallelogram's slant is a quarter of the width, at most half the height.
        assert_eq!(
            outline_path("parallelogram", Size::new(200.0, 120.0)),
            "M50 0 L200 0 L150 120 L0 120 Z"
        );
    }
}

#[test]
fn plain_card_lines() {
    let lines = plain_lines(
        "# Tytuł\n\n**Ważne** i *mniej* [[Strona|link]]\n- punkt\n  - [ ] podpunkt",
        40,
        10,
    );
    let texts: Vec<&str> = lines.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Tytuł",
            "",
            "Ważne i mniej link",
            "• punkt",
            " [ ] podpunkt"
        ]
    );
    assert_eq!(lines[0].1, 1);
    let texts = |v: Vec<(String, i32)>| v.into_iter().map(|(l, _)| l).collect::<Vec<_>>();
    assert_eq!(
        texts(plain_lines("jeden dwa trzy cztery", 9, 10)),
        ["jeden dwa", "trzy", "cztery"]
    );
    assert_eq!(plain_lines("a\nb\nc\nd", 10, 2).len(), 2);
}

// ---- beyond the C++ tests ------------------------------------------------------------------------

#[test]
fn wrap_counts_utf16_units() {
    // An emoji is two UTF-16 units: a word of three of them cut at five units splits the third,
    // whose halves Qt's toUtf8() drops.
    let lines = plain_lines("😀😀😀", 4, 10);
    assert_eq!(lines[0].0, "😀😀");
    assert_eq!(lines[1].0, "😀");
    let lines = plain_lines("😀😀😀ąę", 5, 10);
    assert_eq!(lines[0].0, "😀😀");
    assert_eq!(lines[1].0, "ąę");
}

/// What a text may leave open, or begin with.
const LEAKY: &[&str] = &[
    "```",
    "~~~",
    "````js",
    "```\nkod",
    "%%",
    "%% uwaga",
    "$$",
    "$$\nx = 1",
    "$",
    "`",
    "``",
    "<!--",
    "<!-- uwaga",
    "<div>",
    "<pre>",
    "<script>",
    "---",
    "---\ntags: [a]",
    "> [!note] Żółw",
    "- lista\n  - w liście",
    "| a |\n|---|",
    ":LOGBOOK:",
    "[[",
    "[[Żółw",
    "[on](",
    "🔐γ ",
    "%%🔐γ ",
    "tags:: a",
    "\\",
    "pierwsza\nłamana linia",
    "\u{feff}",
];

/// The links (with their lines), the tags and the headings of a card.
type CardLinks = (Vec<(String, usize)>, Vec<String>, Vec<(String, usize)>);

/// Those of the card "zolw", its lines counted from its own first one.
fn of_card(c: &Canvas) -> CardLinks {
    let t = index_text(c);
    let n = note_of("Plany/Ogród.canvas", &t);
    let s = t.segments.iter().find(|s| s.node_id == "zolw").unwrap();
    let mine = |line: usize| (s.first_line..=s.last_line).contains(&line);
    (
        n.links
            .iter()
            .filter(|l| mine(l.line))
            .map(|l| {
                assert!(t.text[l.from..l.to].contains(&l.target), "{l:?}");
                (l.target.clone(), l.line - s.first_line)
            })
            .collect(),
        n.blocks
            .iter()
            .filter(|b| mine(b.line))
            .flat_map(|b| b.tags.clone())
            .collect(),
        n.headings
            .iter()
            .filter(|h| mine(h.line))
            .map(|h| (h.text.clone(), h.line - s.first_line))
            .collect(),
    )
}

#[test]
fn no_card_or_label_changes_the_links_of_another() {
    let card = || {
        let mut n = text_node(
            "# Źdźbło\n\n- zob. [[Łąka]] i ![[tło.png]] #ogród\n- [on](Gęś.md)",
            100.0,
        );
        n.id = "zolw".into();
        n
    };
    let alone = of_card(&add_node(Canvas::default(), card()));
    assert_eq!(alone.0.len(), 3);
    assert_eq!(alone.1, ["ogród"]);
    assert_eq!(alone.2, [("Źdźbło".to_owned(), 0)]);

    for leaky in LEAKY {
        let mut group = make_node(GROUP_TYPE, &Rect::new(0.0, 0.0, 400.0, 300.0), &mut new_id);
        group.label = (*leaky).into();
        for (what, before) in [("label", group), ("card", text_node(leaky, 0.0))] {
            let c = add_node(add_node(Canvas::default(), before.clone()), card());
            assert_eq!(of_card(&c), alone, "{what} {leaky:?} before");
            let c = add_node(add_node(Canvas::default(), card()), before);
            assert_eq!(of_card(&c), alone, "{what} {leaky:?} after");
        }
    }
}
