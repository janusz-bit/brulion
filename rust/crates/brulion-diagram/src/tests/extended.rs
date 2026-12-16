//! Regression tests of the extended Mermaid types (`render_extended`): the scene size and label
//! limits, front-matter titles, flowchart keywords as names, mindmap labels, the aliases
//! `classDiagram-v2` / `xychart`, and non-finite quadrant points.

use crate::{
    DiagramResult, ErrorCode, ItemKind, Kind, approximate_metrics, light_palette, limits,
    render_extended,
    svg::{SvgOptions, to_svg},
};

fn ext(source: &str) -> DiagramResult {
    render_extended(source, &approximate_metrics(14.0))
}

fn svg_of(r: &DiagramResult) -> String {
    to_svg(&r.scene, &light_palette(), None, &SvgOptions::default())
}

fn texts(r: &DiagramResult) -> Vec<String> {
    r.scene
        .items
        .iter()
        .filter(|i| i.kind == ItemKind::Text)
        .flat_map(|i| i.lines.iter().cloned())
        .collect()
}

fn paths(r: &DiagramResult) -> usize {
    r.scene
        .items
        .iter()
        .filter(|i| i.kind == ItemKind::Path)
        .count()
}

/// One sample of each of the 14 extended type names.
pub(super) const SAMPLES: &[(&str, &str)] = &[
    ("classDiagram", "classDiagram\n  class A\n  A --> B : x"),
    (
        "classDiagram-v2",
        "classDiagram-v2\n  class A\n  A --> B : x",
    ),
    ("stateDiagram", "stateDiagram\n  [*] --> A\n  A --> B"),
    ("stateDiagram-v2", "stateDiagram-v2\n  [*] --> A\n  A --> B"),
    ("erDiagram", "erDiagram\n  A ||--o{ B : x"),
    ("mindmap", "mindmap\n  root((R))\n    A\n    B"),
    ("gantt", "gantt\n  section S\n  T :a1, 2026-12-01, 5d"),
    ("timeline", "timeline\n  2025 : A : B"),
    ("gitGraph", "gitGraph\n  commit\n  branch f\n  commit"),
    ("journey", "journey\n  section S\n  T: 5: Me"),
    ("quadrantChart", "quadrantChart\n  A: [0.3, 0.6]"),
    (
        "xychart-beta",
        "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]",
    ),
    ("xychart", "xychart\n  x-axis [a, b]\n  bar [1, 2]"),
    ("kanban", "kanban\n  Todo\n    A"),
];

// ---- 1. The scene size limit, the label length limit and the kind -------------------------------

#[test]
fn a_git_graph_beyond_the_scene_extent_is_too_large() {
    let src = format!("gitGraph\n{}", "commit\n".repeat(2000));
    let r = ext(&src);
    let e = r.error.as_ref().expect("an error, not a scene");
    assert_eq!(e.code, ErrorCode::TooLarge, "{e:?}");
    assert!(r.scene.items.is_empty());
}

#[test]
fn native_extended_labels_are_cut_to_the_label_limit() {
    let long = "ż".repeat(5000);
    let src = format!("gantt\n  title {long}\n  section {long}\n  {long} :a1, 2026-12-01, 5d");
    let r = ext(&src);
    assert!(r.ok(), "{:?}", r.error);
    for line in texts(&r) {
        assert!(
            brulion_util::strings::utf16_len(&line) <= limits::MAX_LABEL_LENGTH,
            "a line of {} units",
            line.len()
        );
    }
}

#[test]
fn every_extended_type_reports_its_own_kind() {
    for (name, src) in SAMPLES {
        let r = ext(src);
        assert!(r.ok(), "{name}: {:?}", r.error);
        assert_eq!(r.type_name, *name);
        assert_eq!(r.kind, Kind::Extended, "{name}");
    }
}

// ---- 2. Front-matter titles ---------------------------------------------------------------------

#[test]
fn titles_with_breaks_rules_and_entities_render_as_written() {
    let bodies = [
        "classDiagram\n  class A",
        "stateDiagram-v2\n  A --> B",
        "erDiagram\n  A ||--o{ B : x",
        "mindmap\n  root((R))\n    A",
    ];
    for body in bodies {
        let r = ext(&format!("---\ntitle: A<br>---<br>B\n---\n{body}"));
        assert!(r.ok(), "{body}: {:?}", r.error);
        assert_eq!(r.scene.title, "A\n---\nB", "{body}");

        let r = ext(&format!("---\ntitle: x &amp;lt; y\n---\n{body}"));
        assert!(r.ok(), "{body}: {:?}", r.error);
        assert_eq!(r.scene.title, "x &lt; y", "{body}");
        assert!(texts(&r).iter().any(|t| t == "x &lt; y"), "{body}");
    }
}

// ---- 3. Flowchart keywords as names -------------------------------------------------------------

pub(super) const KEYWORDS: [&str; 8] = [
    "end",
    "click",
    "style",
    "class",
    "classDef",
    "linkStyle",
    "subgraph",
    "direction",
];

/// Sources naming `kw` as a node (`{}`), for each lowered type.
pub(super) fn keyword_sources(kw: &str) -> Vec<String> {
    let mut out = vec![
        format!("stateDiagram-v2\n  {kw} --> Loading\n  Loading --> {kw} : back"),
        format!("erDiagram\n  {kw} ||--o{{ B : x\n  A ||--o{{ {kw} : y"),
        format!("classDiagram\n  A --> {kw} : uses"),
    ];
    if kw != "class" {
        // `class …` declares a class in a class diagram, in Mermaid too.
        out.push(format!("classDiagram\n  {kw} --> B : x\n  {kw} : +field"));
    }
    out
}

#[test]
fn keyword_names_keep_their_edges() {
    for kw in KEYWORDS {
        for src in keyword_sources(kw) {
            let r = ext(&src);
            assert!(r.ok(), "{src:?}: {:?}", r.error);
            // The same diagram with a plain name draws as many paths (nodes, edges, heads).
            let (header, body) = src.split_once('\n').expect("a header line");
            let plain = ext(&format!("{header}\n{}", body.replace(kw, "Zwykły")));
            assert!(plain.ok(), "{:?}", plain.error);
            assert_eq!(paths(&r), paths(&plain), "{src:?}");
            assert!(texts(&r).iter().any(|t| t.contains(kw)), "{src:?}");
        }
    }
}

// ---- 4. Mindmap labels --------------------------------------------------------------------------

#[test]
fn mindmap_labels_match_mermaid() {
    let r = ext(
        "mindmap\n  rooted idea\n    A[Square]\n    ::icon(fa fa-book)\n    B((Koło))\n    C{{Sześciokąt}}\n    D)Chmura(\n    E))Huk((\n    F(Zaokrąglony):::pilne\n    G[\"Cytat\"]",
    );
    assert!(r.ok(), "{:?}", r.error);
    let t = texts(&r);
    for want in [
        "rooted idea",
        "Square",
        "Koło",
        "Sześciokąt",
        "Chmura",
        "Huk",
        "Zaokrąglony",
        "Cytat",
    ] {
        assert!(t.iter().any(|l| l == want), "{want} not in {t:?}");
    }
    assert!(!t.iter().any(|l| l.contains("icon")), "{t:?}");
    assert!(
        !t.iter().any(|l| l.contains('[') || l.contains(":::")),
        "{t:?}"
    );
    assert_eq!(t.len(), 8, "{t:?}");
}

// ---- 5. Aliases ---------------------------------------------------------------------------------

#[test]
fn class_diagram_v2_and_xychart_are_drawn() {
    for (name, src) in [
        (
            "classDiagram-v2",
            "classDiagram-v2\n  class Notatka\n  Notatka --> Dziennik",
        ),
        ("xychart", "xychart\n  x-axis [a, b]\n  bar [1, 2]"),
    ] {
        let r = ext(src);
        assert!(r.ok(), "{name}: {:?}", r.error);
        assert_eq!(r.type_name, name);
        assert!(!r.scene.items.is_empty(), "{name}");
        assert!(svg_of(&r).contains("<path"), "{name}");
    }
}

// ---- 6. Non-finite numbers ----------------------------------------------------------------------

#[test]
fn non_finite_quadrant_points_and_chart_values_are_dropped() {
    let base = ext("quadrantChart\n  A: [0.3, 0.6]");
    for bad in ["[nan, 0.5]", "[0.5, NaN]", "[inf, 0.5]", "[0.5, -inf]"] {
        let r = ext(&format!("quadrantChart\n  A: [0.3, 0.6]\n  Zły: {bad}"));
        assert!(r.ok(), "{bad}: {:?}", r.error);
        assert_eq!(r.scene.items.len(), base.scene.items.len(), "{bad}");
        assert!(!texts(&r).iter().any(|t| t == "Zły"), "{bad}");
    }
    let r = ext("xychart-beta\n  x-axis [a, b]\n  bar [1, inf]\n  line [nan, 2]");
    assert!(r.ok(), "{:?}", r.error);
    assert!(!svg_of(&r).contains("NaN") && !svg_of(&r).contains("inf"));
}
