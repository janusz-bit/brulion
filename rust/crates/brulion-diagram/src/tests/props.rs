//! Properties over generated sources (no C++ counterpart; the differential test in
//! `tests/qt_oracle.rs` pins the output itself): rendering never panics, an error has a line
//! (0: the whole diagram), a drawn chart is the same every time, has a finite size and makes
//! well-formed SVG. Most sources are lines of the syntax's own statements (so that most of them
//! get drawn), the rest are pieces glued at random and arbitrary text.

use super::diagram::well_formed;
use super::render;
use crate::svg::{SvgOptions, to_svg};
use crate::{dark_palette, detect_kind, light_palette};
use proptest::prelude::*;

const FLOW_PIECES: &[&str] = &[
    "A",
    "B",
    "węzeł",
    "ż",
    "1",
    " ",
    "\n",
    ";",
    "&",
    "-->",
    "---",
    "-.->",
    "==>",
    "~~~",
    "--o",
    "x--x",
    "<-->",
    "-- tekst -->",
    "|etykieta|",
    "[",
    "]",
    "(",
    ")",
    "((",
    "))",
    "{",
    "}",
    "{{",
    "}}",
    "[(",
    ")]",
    "[[",
    "]]",
    ">",
    "[/",
    "/]",
    "[\\",
    "\\]",
    "\"",
    "<br>",
    "#quot;",
    "#9829;",
    "subgraph s",
    "subgraph t [Tytuł]",
    "end",
    "direction LR",
    "style A fill:#f00",
    "classDef c stroke:#0f0,stroke-width:3px",
    "class A c",
    ":::c",
    "linkStyle 0 stroke:red",
    "linkStyle default color:blue",
    "click A call",
    "%% komentarz",
    "accTitle: t",
    "accDescr { x",
    "\u{0}",
    "\u{feff}",
    "😀",
    "\r",
];

const SEQUENCE_PIECES: &[&str] = &[
    "Alice",
    "Bob",
    "Łucja",
    " ",
    "\n",
    "->>",
    "-->>",
    "->",
    "-x",
    "-)",
    "<<->>",
    "+",
    "-",
    ": ",
    "Cześć",
    "participant A as Ala",
    "actor B",
    "box Aqua Grupa",
    "end",
    "loop co minutę",
    "alt tak",
    "else nie",
    "opt",
    "par",
    "and",
    "critical",
    "break",
    "rect rgb(1,2,3)",
    "Note right of Alice: notatka",
    "Note over Alice,Bob: x",
    "activate Alice",
    "deactivate Alice",
    "autonumber",
    "create participant C",
    "destroy C",
    "title: T",
    "%% x",
    "<br/>",
    "#59;",
    "\u{feff}",
    "😀",
];

const PIE_PIECES: &[&str] = &[
    "\"Koty\"",
    "\"Psy\"",
    "\"\"",
    ": ",
    ":",
    "42",
    "0",
    "-1",
    "1e300",
    "0.5",
    "NaN",
    "inf",
    " ",
    "\n",
    "showData",
    "title Zwierzęta",
    "accTitle: a",
    "%% x",
    "\u{feff}",
];

fn pick(from: &'static [&'static str]) -> BoxedStrategy<&'static str> {
    prop::sample::select(from).boxed()
}

/// Pieces glued together without regard to statements.
fn glued(pieces: &'static [&'static str], at_most: usize) -> BoxedStrategy<String> {
    prop::collection::vec(pick(pieces), 1..at_most)
        .prop_map(|p| p.concat())
        .boxed()
}

/// A node with a shape and a label: `id`, `id[tekst]`, `id((tekst))`…
fn flow_node() -> impl Strategy<Value = String> {
    const IDS: &[&str] = &["A", "B", "C", "Ćma", "x1", "węzeł", "end_", "s"];
    const SHAPES: &[(&str, &str)] = &[
        ("", ""),
        ("[", "]"),
        ("(", ")"),
        ("([", "])"),
        ("[[", "]]"),
        ("[(", ")]"),
        ("((", "))"),
        ("(((", ")))"),
        (">", "]"),
        ("{", "}"),
        ("{{", "}}"),
        ("[/", "/]"),
        ("[\\", "\\]"),
        ("[/", "\\]"),
        ("[\\", "/]"),
    ];
    const LABELS: &[&str] = &[
        "tekst",
        "Zażółć gęślą jaźń",
        "\"a<br>b\"",
        "#9829; serce",
        "bardzo długa etykieta węzła, która się zawija",
        "😀",
        "",
    ];
    (pick(IDS), prop::sample::select(SHAPES), pick(LABELS)).prop_map(
        |(id, (open, close), label)| {
            if open.is_empty() {
                id.to_owned()
            } else {
                format!("{id}{open}{label}{close}")
            }
        },
    )
}

fn flow_line() -> BoxedStrategy<String> {
    const LINKS: &[&str] = &[
        "-->",
        "---",
        "-.->",
        "==>",
        "~~~",
        "--o",
        "--x",
        "<-->",
        "o--o",
        "--->",
        "-->|ja|",
        "-- tak -->",
        "-. nie .->",
        "== gruba ==>",
    ];
    const KEYWORDS: &[&str] = &[
        "style A fill:#f9f,stroke:#333,stroke-width:4px",
        "classDef c fill:#0f0",
        "class A,B c",
        "linkStyle 0 stroke:#f00",
        "linkStyle default stroke-dasharray:3",
        "%% komentarz",
        "A & B --> C & D",
        "click A href",
    ];
    let chain = (
        flow_node(),
        prop::collection::vec((pick(LINKS), flow_node()), 0..3),
    )
        .prop_map(|(first, rest)| {
            let mut line = first;
            for (link, node) in rest {
                line.push(' ');
                line.push_str(link);
                line.push(' ');
                line.push_str(&node);
            }
            line
        });
    let plain = prop_oneof![8 => chain, 2 => pick(KEYWORDS).prop_map(str::to_owned)];
    prop_oneof![
        10 => plain.clone(),
        1 => block(&["subgraph s", "subgraph t [Tytuł grupy]", "subgraph u\ndirection LR"], plain.boxed()),
        1 => glued(FLOW_PIECES, 6),
    ]
    .boxed()
}

fn sequence_line() -> BoxedStrategy<String> {
    const WHO: &[&str] = &["Alice", "Bob", "Łucja", "Ala"];
    const ARROWS: &[&str] = &[
        "->>", "-->>", "->", "-->", "-x", "--x", "-)", "<<->>", "->>+", "-->>-",
    ];
    const TEXTS: &[&str] = &["Cześć", "a<br>b", "", "#59; średnik", "😀"];
    const KEYWORDS: &[&str] = &[
        "participant A as Ala",
        "actor Bob",
        "Note right of Alice: notatka",
        "Note over Alice,Bob: wspólna",
        "activate Alice",
        "deactivate Alice",
        "autonumber",
        "create participant C",
        "destroy C",
        "title: Rozmowa",
        "%% komentarz",
    ];
    let message = (pick(WHO), pick(ARROWS), pick(WHO), pick(TEXTS))
        .prop_map(|(a, arrow, b, text)| format!("{a}{arrow}{b}: {text}"));
    let plain = prop_oneof![6 => message, 3 => pick(KEYWORDS).prop_map(str::to_owned)];
    const BLOCKS: &[&str] = &[
        "loop co minutę",
        "alt tak",
        "opt może",
        "par jeden",
        "critical ważne",
        "break",
        "rect rgb(200, 150, 255)",
    ];
    prop_oneof![
        10 => plain.clone(),
        2 => block(BLOCKS, plain.clone().boxed()),
        1 => (block(&["alt tak"], plain.clone().boxed()), plain)
            .prop_map(|(b, other)| b.replacen("\nend", &format!("\nelse nie\n{other}\nend"), 1)),
        1 => glued(SEQUENCE_PIECES, 6),
    ]
    .boxed()
}

fn pie_line() -> BoxedStrategy<String> {
    const LABELS: &[&str] = &["Koty", "Psy", "Żółwie", "", "a b"];
    const VALUES: &[&str] = &["42", "0", "0.5", "1e3", "7", "-1", "x"];
    const OTHER: &[&str] = &["title Zwierzęta", "showData", "%% x", ""];
    let slice = (pick(LABELS), pick(VALUES)).prop_map(|(l, v)| format!("\"{l}\" : {v}"));
    prop_oneof![
        12 => slice,
        2 => pick(OTHER).prop_map(str::to_owned),
        1 => glued(PIE_PIECES, 4),
    ]
    .boxed()
}

/// `opener`, a few lines, `end`.
fn block(openers: &'static [&'static str], line: BoxedStrategy<String>) -> BoxedStrategy<String> {
    (pick(openers), prop::collection::vec(line, 0..4))
        .prop_map(|(open, inner)| {
            let mut out = open.to_owned();
            for l in inner {
                out.push('\n');
                out.push_str(&l);
            }
            out.push_str("\nend");
            out
        })
        .boxed()
}

fn lines(header: &'static str, line: BoxedStrategy<String>) -> BoxedStrategy<String> {
    prop::collection::vec(line, 0..12)
        .prop_map(move |l| format!("{header}{}", l.join("\n")))
        .boxed()
}

fn pieces(header: &'static str, from: &'static [&'static str]) -> BoxedStrategy<String> {
    glued(from, 60)
        .prop_map(move |s| format!("{header}{s}"))
        .boxed()
}

fn any_source() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => lines("flowchart TD\n", flow_line()),
        2 => lines("graph RL\n", flow_line()),
        3 => lines("sequenceDiagram\n", sequence_line()),
        2 => lines("pie\n", pie_line()),
        1 => pieces("flowchart TD\n", FLOW_PIECES),
        1 => pieces("sequenceDiagram\n", SEQUENCE_PIECES),
        1 => pieces("pie ", PIE_PIECES),
        1 => pieces("", FLOW_PIECES),
        1 => any::<String>(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    #[test]
    fn renders_or_fails_cleanly(src in any_source()) {
        let _ = detect_kind(&src);
        let r = render(&src);
        match &r.error {
            Some(e) => prop_assert!(e.line >= 0, "error with a negative line: {:?}", e),
            None => {
                let scene = &r.scene;
                prop_assert!(scene.size.width.is_finite() && scene.size.height.is_finite());
                let light = light_palette();
                let dark = dark_palette();
                let svg = to_svg(scene, &light, Some(&dark), &SvgOptions::default());
                prop_assert!(well_formed(&svg).is_some(), "malformed SVG for {:?}", src);
                let again = to_svg(&render(&src).scene, &light, Some(&dark), &SvgOptions::default());
                prop_assert_eq!(svg, again);
            }
        }
    }
}

// ---- The extended types (`render_extended`) ------------------------------------------------------

/// Labels and titles that try to break out of the generated flowchart, the front matter or the
/// SVG.
const HOSTILE: &[&str] = &[
    "<>&\"'",
    "</text><script>alert(1)</script>",
    "]]>",
    "<br>",
    "A<br>---<br>B",
    "---",
    "#quot;",
    "#35;",
    "&amp;lt;",
    "&lt;svg onload=alert(1)&gt;",
    "<a href=\"javascript:x\">x</a>",
    "<foreignObject>",
    "ąćęłńóśźż",
    "ŻÓŁĆ Gęślą",
    "👩‍💻👨‍👩‍👧",
    "שלום עולם",
    "مرحبا",
    "end",
    "click",
    "style",
    "class",
    "classDef",
    "linkStyle",
    "subgraph",
    "direction",
    "|",
    ":",
    "[x]",
    "((x))",
    "{",
    "}",
    "\"",
    "`",
    "%%",
    "::icon(x)",
    ":::c",
    "nan",
    "inf",
    "\u{feff}",
];

/// Statement templates of each extended type: `{t}` a title, `{a}`/`{b}` labels.
const EXTENDED: &[(&str, &[&str])] = &[
    (
        "classDiagram",
        &[
            "class {a}",
            "{a} <|-- {b} : {t}",
            "{a} : +{b}",
            "class {a} {\n  +{b}\n}",
        ],
    ),
    ("classDiagram-v2", &["{a} --> {b} : {t}", "{a} : {b}"]),
    (
        "stateDiagram",
        &["[*] --> {a}", "{a} --> {b} : {t}", "{a} : {b}"],
    ),
    (
        "stateDiagram-v2",
        &[
            "state \"{t}\" as {a}",
            "{a} --> {b}",
            "{b} --> [*]",
            "direction LR",
        ],
    ),
    (
        "erDiagram",
        &["{a} ||--o{ {b} : {t}", "{a} {\n  string {b} PK\n}"],
    ),
    (
        "mindmap",
        &[
            "  {a}",
            "    {b}",
            "    {a}[{b}]",
            "      {b}(({t}))",
            "    ::icon({a})",
        ],
    ),
    (
        "gantt",
        &["title {t}", "section {a}", "{b} :a1, 2026-12-01, 5d"],
    ),
    ("timeline", &["title {t}", "{a} : {b} : {t}", "section {a}"]),
    (
        "gitGraph",
        &[
            "commit id: \"{a}\"",
            "branch {b}",
            "checkout {b}",
            "commit",
            "merge {a}",
        ],
    ),
    ("journey", &["title {t}", "section {a}", "{b}: 5: {a}"]),
    (
        "quadrantChart",
        &[
            "title {t}",
            "x-axis {a} --> {b}",
            "quadrant-1 {a}",
            "{b}: [0.3, 0.6]",
            "{a}: [{b}, 0.5]",
        ],
    ),
    (
        "xychart-beta",
        &[
            "title \"{t}\"",
            "x-axis [{a}, {b}]",
            "bar [1, {b}, 3]",
            "line [{a}, 2]",
        ],
    ),
    ("xychart", &["x-axis [{a}]", "bar [5, 6]"]),
    ("kanban", &["{a}", "  {b}", "  {t}"]),
];

fn extended_source() -> impl Strategy<Value = String> {
    (
        0..EXTENDED.len(),
        pick(HOSTILE),
        any::<bool>(),
        prop::collection::vec(
            (any::<prop::sample::Index>(), pick(HOSTILE), pick(HOSTILE)),
            0..10,
        ),
    )
        .prop_map(|(ty, title, front_matter, stmts)| {
            let (name, templates) = EXTENDED[ty];
            let mut out = String::new();
            if front_matter {
                out.push_str(&format!("---\ntitle: {title}\n---\n"));
            }
            out.push_str(name);
            if name == "mindmap" {
                out.push_str("\n  root((Korzeń))");
            }
            for (i, a, b) in stmts {
                let t = i.get(templates);
                out.push('\n');
                out.push_str(&t.replace("{t}", title).replace("{a}", a).replace("{b}", b));
            }
            out
        })
}

/// What a drawn extended diagram must be: finite, within the extent, well-formed SVG with no
/// script, handler, link or foreign content.
fn check_extended(src: &str) -> Result<(), TestCaseError> {
    use crate::{ErrorCode, ItemKind, limits, render_extended};
    let started = std::time::Instant::now();
    let r = render_extended(src, &crate::approximate_metrics(14.0));
    prop_assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "slow: {:?} for {src:?}",
        started.elapsed()
    );
    if let Some(e) = &r.error {
        prop_assert!(e.line >= 0);
        // Hostile labels never break the generated source: only the size limits refuse one.
        prop_assert!(
            e.code == ErrorCode::TooLarge || r.kind == crate::Kind::Unknown,
            "{e:?} for {src:?}"
        );
        prop_assert!(r.scene.items.is_empty());
        return Ok(());
    }
    let scene = &r.scene;
    prop_assert!(scene.size.width.is_finite() && scene.size.height.is_finite());
    prop_assert!(scene.size.width <= limits::MAX_SCENE_EXTENT);
    prop_assert!(scene.size.height <= limits::MAX_SCENE_EXTENT);
    for it in &scene.items {
        let rect = it.rect;
        prop_assert!(
            [rect.x, rect.y, rect.width, rect.height]
                .iter()
                .all(|v| v.is_finite())
        );
        for op in &it.path {
            prop_assert!(
                [op.p.x, op.p.y, op.c1.x, op.c1.y, op.c2.x, op.c2.y]
                    .iter()
                    .all(|v| v.is_finite()),
                "non-finite path in {src:?}"
            );
        }
        if it.kind == ItemKind::Text {
            for line in &it.lines {
                prop_assert!(brulion_util::strings::utf16_len(line) <= limits::MAX_LABEL_LENGTH);
            }
        }
    }
    let svg = to_svg(
        scene,
        &light_palette(),
        Some(&dark_palette()),
        &SvgOptions::default(),
    );
    let Some((elements, attributes)) = well_formed(&svg) else {
        return Err(TestCaseError::fail(format!("malformed SVG for {src:?}")));
    };
    let lower = svg.to_ascii_lowercase();
    prop_assert!(!lower.contains("<script"), "{src:?}");
    prop_assert!(!lower.contains("<foreignobject"), "{src:?}");
    for e in &elements {
        prop_assert!(
            matches!(
                e.as_str(),
                "svg" | "title" | "style" | "path" | "rect" | "text" | "tspan" | "g"
            ),
            "element {e} for {src:?}"
        );
    }
    for a in &attributes {
        let a = a.to_ascii_lowercase();
        prop_assert!(
            !a.starts_with("on") && !a.contains("href"),
            "attribute {a} for {src:?}"
        );
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 600, ..ProptestConfig::default() })]

    #[test]
    fn extended_types_render_hostile_labels_safely(src in extended_source()) {
        check_extended(&src)?;
    }
}

#[test]
fn extended_types_with_many_statements_stay_bounded() {
    for (name, templates) in EXTENDED {
        for count in [1, 50, 400, 2000] {
            let mut src = (*name).to_owned();
            if *name == "mindmap" {
                src.push_str("\n  root((Korzeń))");
            }
            for i in 0..count {
                let t = templates[i % templates.len()];
                src.push('\n');
                src.push_str(
                    &t.replace("{t}", "ż")
                        .replace("{a}", &format!("Węzeł{}", i % 97))
                        .replace("{b}", &format!("N{}", i % 89)),
                );
            }
            if let Err(e) = check_extended(&src) {
                panic!("{name} × {count}: {e}");
            }
        }
    }
}

#[test]
fn keyword_ids_matrix_keeps_every_edge() {
    use super::extended::{KEYWORDS, keyword_sources};
    for kw in KEYWORDS {
        for src in keyword_sources(kw) {
            if let Err(e) = check_extended(&src) {
                panic!("{kw}: {e}");
            }
            let r = crate::render_extended(&src, &crate::approximate_metrics(14.0));
            assert!(r.ok(), "{src:?}: {:?}", r.error);
        }
    }
}
