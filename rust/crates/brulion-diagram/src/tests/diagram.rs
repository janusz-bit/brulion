//! `tst_diagram.cpp`: the type of a source, the parsers (every form, Polish labels, errors with
//! their lines), labels and colours, the limits on hostile input, the palettes and the SVG.

use super::{flow, node_index, render};
use crate::common::{Head, Style};
use crate::flowchart::{Direction, FlowEnd, LinkStroke, NodeShape};
use crate::{Dash, ErrorCode, ItemKind, Kind, Role, detect_kind};

#[test]
fn detect() {
    let rows: &[(&str, &str, Kind, &str)] = &[
        ("graph", "graph TD\nA-->B", Kind::Flowchart, "graph"),
        (
            "flowchart",
            "flowchart LR\nA-->B",
            Kind::Flowchart,
            "flowchart",
        ),
        (
            "leading blank lines",
            "\n\n  flowchart\n",
            Kind::Flowchart,
            "flowchart",
        ),
        (
            "comment first",
            "%% opis\ngraph TD",
            Kind::Flowchart,
            "graph",
        ),
        (
            "init directive",
            "%%{init: {'theme':'dark'}}%%\nsequenceDiagram",
            Kind::Sequence,
            "sequenceDiagram",
        ),
        (
            "directive over lines",
            "%%{init: {\n 'theme': 'forest'\n}}%%\npie",
            Kind::Pie,
            "pie",
        ),
        (
            "front matter",
            "---\ntitle: Przepływ\nconfig:\n  look: handDrawn\n---\ngraph TD",
            Kind::Flowchart,
            "graph",
        ),
        ("pie showData", "pie showData", Kind::Pie, "pie"),
        (
            "class diagram",
            "classDiagram\nA <|-- B",
            Kind::Unsupported,
            "classDiagram",
        ),
        (
            "state v2",
            "stateDiagram-v2\n[*] --> A",
            Kind::Unsupported,
            "stateDiagram-v2",
        ),
        ("gantt", "gantt\ntitle Plan", Kind::Unsupported, "gantt"),
        ("mindmap", "mindmap\n  root", Kind::Unsupported, "mindmap"),
        ("er", "erDiagram", Kind::Unsupported, "erDiagram"),
        ("empty", "", Kind::Unknown, ""),
        ("only comments", "%% nic\n%% tu", Kind::Unknown, ""),
        ("prose", "Zażółć gęślą jaźń", Kind::Unknown, ""),
        ("graphs (not graph)", "graphs TD", Kind::Unknown, ""),
        ("case matters", "Graph TD", Kind::Unknown, ""),
    ];
    for &(name, source, kind, type_name) in rows {
        assert_eq!(detect_kind(source), (kind, type_name.to_owned()), "{name}");
    }
}

#[test]
fn render_errors() {
    use ErrorCode as C;
    let rows: &[(&str, &str, ErrorCode, i32)] = &[
        ("empty", "  \n", C::Empty, 0),
        ("unknown", "\nhello world", C::UnknownType, 2),
        ("unsupported", "classDiagram\nA <|-- B", C::Unsupported, 0),
        ("bad statement", "graph TD\nA-->B\nA ??? B", C::Syntax, 3),
        ("dangling link", "graph TD\nA-->", C::Syntax, 2),
        (
            "unclosed bracket",
            "graph TD\n\nA[Początek --> B",
            C::UnterminatedText,
            3,
        ),
        (
            "unclosed quote",
            "graph TD\nA[\"cytat] --> B",
            C::UnterminatedText,
            2,
        ),
        (
            "unclosed pipe",
            "graph TD\nA -->|tak B",
            C::UnterminatedText,
            2,
        ),
        (
            "end without subgraph",
            "graph TD\nA-->B\nend",
            C::UnexpectedEnd,
            3,
        ),
        (
            "subgraph without end",
            "graph TD\nA-->B\nsubgraph S\nC\n",
            C::UnclosedBlock,
            3,
        ),
        (
            "loop without end",
            "sequenceDiagram\nA->>B: x\nloop zawsze\nA->>B: y",
            C::UnclosedBlock,
            3,
        ),
        (
            "sequence end",
            "sequenceDiagram\nA->>B: x\nend",
            C::UnexpectedEnd,
            3,
        ),
        (
            "sequence else outside",
            "sequenceDiagram\nelse nic",
            C::Syntax,
            2,
        ),
        (
            "sequence nonsense",
            "sequenceDiagram\n\nA => B",
            C::Syntax,
            3,
        ),
        (
            "note without colon",
            "sequenceDiagram\nNote right of A tekst",
            C::Syntax,
            2,
        ),
        ("pie value", "pie\n\"Psy\" : dużo", C::InvalidValue, 2),
        (
            "accDescr unclosed",
            "graph TD\nA-->B\naccDescr {\n opis\nC-->D",
            C::UnclosedBlock,
            3,
        ),
        (
            "sequence accDescr unclosed",
            "sequenceDiagram\naccDescr {\nA->>B: x",
            C::UnclosedBlock,
            2,
        ),
        ("pie no quotes", "pie\nPsy : 3", C::Syntax, 2),
        ("pie no data", "pie title Nic", C::NoData, 1),
        ("pie only zeros", "pie\n\"A\" : 0\n\"B\" : -3", C::NoData, 0),
        ("pie header junk", "pie raz dwa", C::Syntax, 1),
        (
            "front matter lines count",
            "---\ntitle: T\n---\ngraph TD\nA -- B",
            C::Syntax,
            5,
        ),
    ];
    for &(name, source, code, line) in rows {
        let r = render(source);
        let e = r
            .error
            .as_ref()
            .unwrap_or_else(|| panic!("{name}: no error"));
        assert_eq!(e.code, code, "{name}");
        assert_eq!(e.line, line, "{name}");
        assert!(r.scene.items.is_empty(), "{name}");
    }
}

#[test]
fn flow_header() {
    let rows = [
        ("default", "graph\nA", Direction::TB),
        ("TD", "graph TD\nA", Direction::TB),
        ("TB", "flowchart TB\nA", Direction::TB),
        ("BT", "flowchart BT\nA", Direction::BT),
        ("LR", "graph LR\nA", Direction::LR),
        ("RL", "graph RL\nA", Direction::RL),
        ("semicolons", "graph LR;A-->B;B-->C", Direction::LR),
        (
            "direction statement",
            "flowchart\ndirection BT\nA",
            Direction::BT,
        ),
    ];
    for (name, source, direction) in rows {
        let f = flow(source);
        assert_eq!(f.direction, direction, "{name}");
        assert!(!f.nodes.is_empty(), "{name}");
    }
}

#[test]
fn flow_shapes() {
    use NodeShape as S;
    let rows: &[(&str, &str, NodeShape, &str)] = &[
        ("plain id", "zażółć", S::Rect, "zażółć"),
        ("rect", "A[Prostokąt]", S::Rect, "Prostokąt"),
        ("rounded", "A(Zaokrąglony)", S::Rounded, "Zaokrąglony"),
        ("stadium", "A([Stadion])", S::Stadium, "Stadion"),
        ("subroutine", "A[[Podprogram]]", S::Subroutine, "Podprogram"),
        ("cylinder", "A[(Baza)]", S::Cylinder, "Baza"),
        ("circle", "A((Koło))", S::Circle, "Koło"),
        ("double circle", "A(((Dwa)))", S::DoubleCircle, "Dwa"),
        ("asymmetric", "A>Flaga]", S::Asymmetric, "Flaga"),
        ("rhombus", "A{Decyzja?}", S::Rhombus, "Decyzja?"),
        ("hexagon", "A{{Sześć}}", S::Hexagon, "Sześć"),
        ("parallelogram", "A[/Wejście/]", S::Parallelogram, "Wejście"),
        (
            "parallelogram alt",
            "A[\\Wyjście\\]",
            S::ParallelogramAlt,
            "Wyjście",
        ),
        ("trapezoid", "A[/Trapez\\]", S::Trapezoid, "Trapez"),
        (
            "trapezoid alt",
            "A[\\Odwrócony/]",
            S::TrapezoidAlt,
            "Odwrócony",
        ),
        (
            "quoted with brackets",
            "A[\"Tekst (z) [nawiasami] {i} klamrami\"]",
            S::Rect,
            "Tekst (z) [nawiasami] {i} klamrami",
        ),
        ("quoted rhombus", "A{\"a } b\"}", S::Rhombus, "a } b"),
        (
            "br",
            "A[Pierwsza<br>druga<br/>trzecia<br />czwarta]",
            S::Rect,
            "Pierwsza\ndruga\ntrzecia\nczwarta",
        ),
        (
            "entities",
            "A[\"#quot;cytat#quot; #35; #9829; &amp; &lt;b&gt;\"]",
            S::Rect,
            "\"cytat\" # ♥ & <b>",
        ),
        (
            "forbidden entity",
            "A[x#0;y#xD800;z]",
            S::Rect,
            "x#0;y#xD800;z",
        ),
        (
            "markdown string",
            "A[\"`**Gruby** i *kursywa*`\"]",
            S::Rect,
            "Gruby i kursywa",
        ),
        (
            "markdown newline",
            "A[\"`raz\\ndwa`\"]",
            S::Rect,
            "raz\ndwa",
        ),
        (
            "simple tags",
            "A[<b>gruby</b> <i>i</i> <span style='x'>s</span>]",
            S::Rect,
            "gruby i s",
        ),
        (
            "other tags kept as text",
            "A[\"<script>alert(1)</script>\"]",
            S::Rect,
            "<script>alert(1)</script>",
        ),
        ("space before bracket", "A [Spacja]", S::Rect, "Spacja"),
        (
            "new syntax",
            "A@{ shape: diam, label: \"Nowa składnia\" }",
            S::Rhombus,
            "Nowa składnia",
        ),
        ("new syntax cyl", "A@{ shape: cyl }", S::Cylinder, "A"),
        ("id with dash", "krok-1[Krok]", S::Rect, "Krok"),
    ];
    for &(name, node, shape, label) in rows {
        let f = flow(&format!("graph TD\n{node}"));
        assert_eq!(f.nodes.len(), 1, "{name}");
        assert_eq!(f.nodes[0].shape, shape, "{name}");
        assert_eq!(f.nodes[0].label, label, "{name}");
    }
}

#[test]
fn flow_links() {
    use LinkStroke::*;
    let (n, ar, ci, cr) = (Head::None, Head::Arrow, Head::Circle, Head::Cross);
    let rows: &[(&str, LinkStroke, Head, Head, i32, &str)] = &[
        ("A-->B", Solid, n, ar, 1, ""),
        ("A --- B", Solid, n, n, 1, ""),
        ("A--->B", Solid, n, ar, 2, ""),
        ("A----B", Solid, n, n, 2, ""),
        ("A-.->B", Dotted, n, ar, 1, ""),
        ("A-..->B", Dotted, n, ar, 2, ""),
        ("A-.-B", Dotted, n, n, 1, ""),
        ("A==>B", Thick, n, ar, 1, ""),
        ("A===B", Thick, n, n, 1, ""),
        ("A====>B", Thick, n, ar, 3, ""),
        ("A~~~B", Invisible, n, n, 1, ""),
        ("A --o B", Solid, n, ci, 1, ""),
        ("A --x B", Solid, n, cr, 1, ""),
        ("A <--> B", Solid, ar, ar, 1, ""),
        ("A o--o B", Solid, ci, ci, 1, ""),
        ("A x--x B", Solid, cr, cr, 1, ""),
        ("A <-.-> B", Dotted, ar, ar, 1, ""),
        ("A <==> B", Thick, ar, ar, 1, ""),
        ("A-->|Tak, zgoda|B", Solid, n, ar, 1, "Tak, zgoda"),
        ("A --> |ąę| B", Solid, n, ar, 1, "ąę"),
        ("A-->|\"a|b\"|B", Solid, n, ar, 1, "a|b"),
        ("A---|tekst|B", Solid, n, n, 1, "tekst"),
        (
            "A-- tekst ze spacjami -->B",
            Solid,
            n,
            ar,
            1,
            "tekst ze spacjami",
        ),
        ("A -- tekst --- B", Solid, n, n, 1, "tekst"),
        ("A-. kropki .->B", Dotted, n, ar, 1, "kropki"),
        ("A == gruba ==> B", Thick, n, ar, 1, "gruba"),
        ("A <-- obie --> B", Solid, ar, ar, 1, "obie"),
        ("A -- pre-test --> B", Solid, n, ar, 1, "pre-test"),
        ("A -- dalej ---> B", Solid, n, ar, 2, "dalej"),
    ];
    for &(link, stroke, start, end, length, label) in rows {
        let f = flow(&format!("graph LR\n{link}"));
        assert_eq!(f.nodes.len(), 2, "{link}");
        assert_eq!(f.nodes[0].id, "A", "{link}");
        assert_eq!(f.nodes[1].id, "B", "{link}");
        assert_eq!(f.edges.len(), 1, "{link}");
        let e = &f.edges[0];
        assert_eq!(
            e.from,
            FlowEnd {
                index: 0,
                cluster: false
            },
            "{link}"
        );
        assert_eq!(
            e.to,
            FlowEnd {
                index: 1,
                cluster: false
            },
            "{link}"
        );
        assert_eq!(e.stroke, stroke, "{link}");
        assert_eq!(e.start_head, start, "{link}");
        assert_eq!(e.end_head, end, "{link}");
        assert_eq!(e.length, length, "{link}");
        assert_eq!(e.label, label, "{link}");
    }
}

#[test]
fn flow_chains_and_groups() {
    let f = flow("graph TD\nA[Jeden] --> B --> C[Trzy] & D --> E & F\nG & H -.- I");
    assert_eq!(f.nodes.len(), 9);
    // A→B, B→C, B→D, C→E, C→F, D→E, D→F, G→I, H→I
    assert_eq!(f.edges.len(), 9);
    assert_eq!(f.nodes[node_index(&f, "C") as usize].label, "Trzy");
    let has = |a: &str, b: &str| {
        f.edges
            .iter()
            .any(|e| e.from.index == node_index(&f, a) && e.to.index == node_index(&f, b))
    };
    assert!(has("B", "D"));
    assert!(has("D", "F"));
    assert!(has("H", "I"));
    assert_eq!(f.edges.last().unwrap().stroke, LinkStroke::Dotted);
    // A later definition gives the shape and label; a mention does not reset them.
    let g = flow("graph TD\nA-->B\nB(Później)\nA[Wcześniej]-->B");
    assert_eq!(g.nodes[1].label, "Później");
    assert_eq!(g.nodes[1].shape, NodeShape::Rounded);
    assert_eq!(g.nodes[0].label, "Wcześniej");
    assert_eq!(g.edges.len(), 2);
}

#[test]
fn flow_subgraphs() {
    let f = flow(
        "flowchart TB\n  c1-->a2\n  subgraph one [Pierwszy podgraf]\n    a1-->a2\n  end\n  subgraph \"Cytowany tytuł\"\n    b1\n    subgraph inner\n      direction LR\n      b2 --> b3\n    end\n  end\n  subgraph Wiele słów\n    c1\n  end\n  one --> inner\n  a1 --> one\n",
    );
    assert_eq!(f.clusters.len(), 4);
    assert_eq!(f.clusters[0].id, "one");
    assert_eq!(f.clusters[0].title, "Pierwszy podgraf");
    assert_eq!(f.clusters[1].title, "Cytowany tytuł");
    assert_eq!(f.clusters[2].id, "inner");
    assert_eq!(f.clusters[2].parent, 1);
    assert_eq!(f.clusters[2].direction, Some(Direction::LR));
    assert_eq!(f.clusters[3].title, "Wiele słów");
    // a2 was first named outside, then inside `one`: it is in `one`; c1 moved into the last.
    assert_eq!(f.nodes[node_index(&f, "a2") as usize].cluster, 0);
    assert_eq!(f.nodes[node_index(&f, "c1") as usize].cluster, 3);
    assert_eq!(f.nodes[node_index(&f, "b1") as usize].cluster, 1);
    assert_eq!(f.nodes[node_index(&f, "b3") as usize].cluster, 2);
    // Links to subgraphs: no node named `one` or `inner`.
    assert_eq!(node_index(&f, "one"), -1);
    assert_eq!(node_index(&f, "inner"), -1);
    let e = &f.edges[f.edges.len() - 2];
    assert_eq!(
        e.from,
        FlowEnd {
            index: 0,
            cluster: true
        }
    );
    assert_eq!(
        e.to,
        FlowEnd {
            index: 2,
            cluster: true
        }
    );
    // A subgraph linked to its own member is laid out, but that link is not drawn.
    assert!(render("flowchart TB\n  subgraph one\n a1-->a2\n end\n a1 --> one\n").ok());
}

#[test]
fn flow_styles() {
    let f = flow(
        "graph TD\n  A:::warm --> B --> C\n  classDef warm fill:#f96,stroke:#333,stroke-width:4px,color:white\n  classDef cold,frozen fill:rgb(10, 20, 30);\n  classDef default stroke-dasharray: 5 5\n  class B,C cold\n  style C fill:#BBF,stroke:url(javascript:alert(1)),color:\"><script>\n  linkStyle 0 stroke:#ff3,stroke-width:3px,color:red\n  linkStyle default stroke:blue\n  click A callback \"Tooltip\"\n  click B href \"https://example.com\" _blank\n",
    );
    assert_eq!(f.nodes.len(), 3);
    let a: &Style = &f.nodes[0].style;
    assert_eq!(a.fill, "#ff9966");
    assert_eq!(a.stroke, "#333333");
    assert_eq!(a.stroke_width, 4.0);
    assert_eq!(a.color, "#ffffff");
    assert_eq!(a.dash, Some(Dash::Dashed));
    assert_eq!(f.nodes[1].style.fill, "#0a141e");
    // Invalid colours are dropped, never passed on.
    assert_eq!(f.nodes[2].style.fill, "#bbbbff");
    assert_eq!(f.nodes[2].style.stroke, "");
    assert_eq!(f.nodes[2].style.color, "");
    assert_eq!(f.edges[0].style.stroke, "#ffff33");
    assert_eq!(f.edges[0].style.stroke_width, 3.0);
    assert_eq!(f.edges[0].style.color, "#ff0000");
    assert_eq!(f.edges[1].style.stroke, "#0000ff");
    // `click` lines add nothing.
    let s = render("graph TD\nA-->B\nclick A \"https://example.com\"").scene;
    assert!(
        s.items
            .iter()
            .all(|it| it.lines.iter().all(|l| !l.contains("example")))
    );
}

#[test]
fn flow_comments_and_title() {
    let r = render(
        "---\ntitle: Mój tytuł\n---\n%%{init: {\"flowchart\": {\"curve\": \"linear\"}}}%%\ngraph TD\n%% komentarz A-->Z\nA --> B %% not a comment in Mermaid either\n",
    );
    assert!(!r.ok()); // `%%` is only a comment on its own line
    let ok = render("---\ntitle: Mój tytuł\n---\ngraph TD\n%% komentarz A-->Z\nA --> B\n");
    assert!(ok.ok());
    assert_eq!(ok.scene.title, "Mój tytuł");
    assert!(
        ok.scene
            .items
            .iter()
            .any(|it| it.color.role == Role::Title && it.lines == ["Mój tytuł"])
    );
    let f = flow("graph TD\n%% komentarz A-->Z\nA --> B");
    assert_eq!(f.nodes.len(), 2);
    assert_eq!(
        flow("graph TD\naccTitle: Dostępny tytuł\naccDescr {\n wiele\n linii\n}\nA").title,
        "Dostępny tytuł"
    );
    // Only the keywords: nodes named like them are nodes.
    let acc = flow("graph TD\naccTitleNode --> accDescrNode");
    assert_eq!(acc.nodes.len(), 2);
    assert_eq!(acc.edges.len(), 1);
    assert!(acc.title.is_empty());
    let _ = ItemKind::Text;
}

#[test]
fn css_colors() {
    let rows = [
        ("#rgb", "#F9f", "#ff99ff"),
        ("#rrggbb", " #1A2b3C ", "#1a2b3c"),
        ("#rgba", "#f008", "#ff000088"),
        ("#rrggbbaa", "#11223344", "#11223344"),
        ("rgb", "rgb(255, 0, 10)", "#ff000a"),
        ("rgb spaces", "rgb(1 2 3)", "#010203"),
        ("rgba", "rgba(0,0,0,0.5)", "#00000080"),
        ("rgba percent", "rgba(0 0 0 / 25%)", "#00000040"),
        ("name", "LightBlue", "#add8e6"),
        ("transparent", "transparent", "#00000000"),
        ("clamped", "rgb(999,0,0)", "#ff0000"),
        ("unknown name", "blurple", ""),
        ("markup", "#fff\"><script>", ""),
        ("url", "url(#x)", ""),
        ("bad hex", "#ggg", ""),
        ("five digits", "#12345", ""),
        ("hsl", "hsl(0,100%,50%)", ""),
        ("empty", "", ""),
    ];
    for (name, css, hex) in rows {
        assert_eq!(crate::parse_css_color(css), hex, "{name}");
    }
}

#[test]
fn sequence_parse() {
    use crate::sequence::{EventType, NotePlace, parse_sequence};
    let d = parse_sequence(concat!(
        "sequenceDiagram\n",
        "  title: Rozmowa\n",
        "  participant A as Alicja Żak\n",
        "  actor B\n",
        "  A->>+B: Cześć<br>Bożena\n",
        "  B-->>-A: Hej\n",
        "  A->B: linia\n",
        "  A-->B: kropki\n",
        "  A-xB: krzyżyk\n",
        "  A--xB: krzyżyk kropki\n",
        "  A-)B: asynchronicznie\n",
        "  A--)B: asynchronicznie kropki\n",
        "  A<<->>B: w obie\n",
        "  A<<-->>B: w obie kropki\n",
        "  C->>C: do siebie\n",
        "  activate C\n",
        "  deactivate C\n",
        "  Note left of A: lewa\n",
        "  note right of B: prawa\n",
        "  Note over A,C: nad wszystkimi\n",
        "  loop Co minutę\n",
        "    A->>B: ping\n",
        "  end\n",
        "  alt sukces\n",
        "    B->>A: ok\n",
        "  else porażka\n",
        "    B->>A: błąd\n",
        "  end\n",
        "  par równolegle\n    A->>B: a\n  and\n    A->>C: b\n  end\n",
        "  critical krytyczne\n    A->>B: x\n  option awaria\n    A->>B: y\n  end\n",
        "  opt opcja\n    A->>B: z\n  end\n",
        "  break przerwa\n    A->>B: q\n  end\n",
        "  rect rgb(200, 220, 255)\n    A->>B: w prostokącie\n  end\n",
        "  links A: {\"Strona\": \"https://example.com\"}\n",
    ))
    .expect("a diagram");
    assert_eq!(d.title, "Rozmowa");
    assert_eq!(d.participants.len(), 3);
    assert_eq!(d.participants[0].label, "Alicja Żak");
    assert!(d.participants[1].actor);
    assert_eq!(d.participants[2].id, "C"); // named by its first message
    let first = &d.events[0];
    assert_eq!(first.kind, EventType::Message);
    assert_eq!(first.text, "Cześć\nBożena");
    assert!(first.activate_target);
    assert_eq!(first.end_head, Head::Arrow);
    assert!(!first.dotted);
    assert!(d.events[1].deactivate_source);
    assert!(d.events[1].dotted);
    let heads = |i: usize| {
        (
            d.events[i].dotted,
            d.events[i].start_head,
            d.events[i].end_head,
        )
    };
    assert_eq!(heads(2), (false, Head::None, Head::None));
    assert_eq!(heads(3), (true, Head::None, Head::None));
    assert_eq!(heads(4), (false, Head::None, Head::Cross));
    assert_eq!(heads(5), (true, Head::None, Head::Cross));
    assert_eq!(heads(6), (false, Head::None, Head::Open));
    assert_eq!(heads(7), (true, Head::None, Head::Open));
    assert_eq!(heads(8), (false, Head::Arrow, Head::Arrow));
    assert_eq!(heads(9), (true, Head::Arrow, Head::Arrow));
    assert_eq!(d.events[10].from, d.events[10].to);
    assert_eq!(d.events[11].kind, EventType::Activate);
    assert_eq!(d.events[12].kind, EventType::Deactivate);
    assert_eq!(d.events[13].place, NotePlace::LeftOf);
    assert_eq!(d.events[14].place, NotePlace::RightOf);
    assert_eq!(d.events[15].place, NotePlace::Over);
    assert_eq!(d.events[15].to, 2);
    let blocks: Vec<String> = d
        .events
        .iter()
        .filter(|e| matches!(e.kind, EventType::BlockStart | EventType::BlockSection))
        .map(|e| {
            format!(
                "{}:{}",
                e.keyword,
                if e.keyword == "rect" {
                    &e.color
                } else {
                    &e.text
                }
            )
        })
        .collect();
    assert_eq!(
        blocks,
        [
            "loop:Co minutę",
            "alt:sukces",
            "else:porażka",
            "par:równolegle",
            "and:",
            "critical:krytyczne",
            "option:awaria",
            "opt:opcja",
            "break:przerwa",
            "rect:#c8dcff"
        ]
    );
    assert!(render("sequenceDiagram\nA->>B: x").ok());
    // Spaces anywhere before the colon; the text after it as written.
    let spaced =
        parse_sequence("sequenceDiagram\nAlicja   Kowalska  ->>+   Bob :  Tekst:  z dwukropkiem")
            .unwrap();
    assert_eq!(spaced.participants[0].id, "Alicja Kowalska");
    assert_eq!(spaced.participants[1].id, "Bob");
    assert!(spaced.events[0].activate_target);
    assert_eq!(spaced.events[0].text, "Tekst:  z dwukropkiem");
    let no_text = parse_sequence("sequenceDiagram\nA->>B").unwrap();
    assert!(no_text.events[0].text.is_empty());
    let note = parse_sequence("sequenceDiagram\nnote   RIGHT OF   A :  uwaga: tak").unwrap();
    assert_eq!(note.events[0].place, NotePlace::RightOf);
    assert_eq!(note.events[0].text, "uwaga: tak");
    assert!(parse_sequence("sequenceDiagram\naccDescr {\nopis\n}\nA->>B: x").is_ok());
}

#[test]
fn sequence_extras() {
    use crate::sequence::parse_sequence;
    let r = parse_sequence(concat!(
        "sequenceDiagram\n",
        "  autonumber 10 5\n",
        "  box Aqua Grupa\n    participant A\n    participant B\n  end\n",
        "  box rgb(1,2,3)\n    participant C\n  end\n",
        "  A->>B: a\n  B->>C: b\n  autonumber off\n  C->>A: c\n",
        "  create participant D\n  C->>D: nowy\n  destroy D\n",
    ))
    .unwrap();
    assert_eq!(r.boxes.len(), 2);
    assert_eq!(r.boxes[0].color, "#00ffff");
    assert_eq!(r.boxes[0].title, "Grupa");
    assert_eq!(r.boxes[1].color, "#010203");
    assert_eq!(r.participants[0].box_index, 0);
    assert_eq!(r.participants[2].box_index, 1);
    assert_eq!(r.participants[3].box_index, -1);
    assert_eq!(r.events[0].number, 10);
    assert_eq!(r.events[1].number, 15);
    assert_eq!(r.events[2].number, 0);
    assert!(render("sequenceDiagram\nautonumber\nA->>B: x\nB->>A: y").ok());
}

#[test]
fn sequence_scene() {
    use crate::PathOpKind;
    let r = render(
        "sequenceDiagram\nparticipant A as Alicja\nA->>B: Wiadomość\nNote left of A: lewa notatka",
    );
    assert!(r.ok());
    // Every item inside the scene (a note left of the first participant moves everything right).
    let w = r.scene.size.width;
    for it in &r.scene.items {
        if it.kind == ItemKind::Text {
            assert!(it.rect.left() >= -0.5 && it.rect.right() <= w + 0.5);
        }
        for op in it.path.iter().filter(|op| op.kind != PathOpKind::Close) {
            assert!(op.p.x >= -0.5 && op.p.x <= w + 0.5);
        }
    }
    // Both participants top and bottom.
    assert_eq!(
        r.scene
            .items
            .iter()
            .filter(|it| it.lines == ["Alicja"])
            .count(),
        2
    );
}

#[test]
fn pie() {
    use crate::pie::{parse_pie, pie_angles};
    let r = parse_pie(
        "pie showData\n  title Zwierzęta w domu\n  \"Psy\" : 386\n  \"Koty\" : 85.5\n  \"Nic\" : 0\n  \"Ujemne\" : -4\n  \"Żółwie\": 15\n",
    )
    .unwrap();
    assert!(r.show_data);
    assert_eq!(r.title, "Zwierzęta w domu");
    assert_eq!(r.slices.len(), 3);
    assert_eq!(r.slices[2].label, "Żółwie");
    assert_eq!(r.slices[1].value, 85.5);
    let angles = pie_angles(&r);
    assert_eq!(angles.len(), 3);
    assert!((angles.iter().sum::<f64>() - 360.0).abs() < 1e-9);
    assert!((angles[0] - 386.0 / 486.5 * 360.0).abs() < 1e-9);
    // A `;` after the value; values whose sum overflows.
    let semi = parse_pie("pie\n\"A\" : 1;\n\"B\" : 3 ;").unwrap();
    assert_eq!(semi.slices[1].value, 3.0);
    let huge = parse_pie("pie\n\"a\" : 1e308\n\"b\" : 1e308").unwrap();
    assert_eq!(pie_angles(&huge), [180.0, 180.0]);
    let t = parse_pie("pie title Tytuł w nagłówku\n\"A\" : 1").unwrap();
    assert_eq!(t.title, "Tytuł w nagłówku");
    // One slice: a whole circle; the legend shows the value with showData.
    let one = render("pie showData\n\"Jedyny\" : 42.5");
    assert!(one.ok());
    assert!(
        one.scene
            .items
            .iter()
            .any(|it| it.lines.len() == 1 && it.lines[0].starts_with("Jedyny [42.5]"))
    );
}

/// Is `svg` well-formed XML? Its element names and attribute names.
pub(super) fn well_formed(svg: &str) -> Option<(Vec<String>, Vec<String>)> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(svg);
    let mut elements = Vec::new();
    let mut attributes = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                elements.push(String::from_utf8_lossy(e.name().as_ref()).into_owned());
                for a in e.attributes() {
                    let a = a.ok()?;
                    a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .ok()?;
                    attributes.push(String::from_utf8_lossy(a.key.as_ref()).into_owned());
                }
            }
            Ok(Event::Text(t)) => {
                t.decode().ok()?;
            }
            // An entity reference: a character's, or one of XML's five.
            Ok(Event::GeneralRef(r)) => {
                if !r.is_char_ref() {
                    quick_xml::escape::resolve_predefined_entity(&r.decode().ok()?)?;
                } else {
                    r.resolve_char_ref().ok()??;
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return None,
        }
    }
    Some((elements, attributes))
}

#[test]
fn limits() {
    use crate::limits as l;
    use std::time::Instant;
    let mut rows: Vec<(&str, String, bool)> = Vec::new();
    rows.push((
        "10000 self-loops",
        format!("graph TD\n{}", "A-->A\n".repeat(10000)),
        false,
    ));
    rows.push((
        "too many nodes",
        format!(
            "graph TD\n{}",
            (0..=l::MAX_NODES)
                .map(|i| format!("n{i}\n"))
                .collect::<String>()
        ),
        false,
    ));
    rows.push((
        "deep subgraphs",
        format!(
            "graph TD\n{}A-->B\n{}",
            (0..40)
                .map(|i| format!("subgraph s{i}\n"))
                .collect::<String>(),
            "end\n".repeat(40)
        ),
        false,
    ));
    rows.push((
        "nested to the limit",
        format!(
            "graph TD\n{}{}",
            (0..l::MAX_NESTING)
                .map(|i| format!("subgraph s{i}\nn{i}-->m{i}\n"))
                .collect::<String>(),
            "end\n".repeat(l::MAX_NESTING)
        ),
        true,
    ));
    rows.push((
        "huge label",
        format!("graph TD\nA[\"{}\"]-->B", "ż".repeat(99000)),
        true,
    ));
    rows.push((
        "huge label words",
        format!("graph TD\nA[\"{}\"]", "słowo ".repeat(16000)),
        true,
    ));
    rows.push((
        "source too large",
        format!("graph TD\n%%{}", "x".repeat(l::MAX_SOURCE_BYTES)),
        false,
    ));
    // (1000 nodes in a row: wider than limits::MAX_SCENE_EXTENT.)
    rows.push((
        "long cycle",
        format!(
            "graph LR\n{}n999-->n0\n",
            (0..999)
                .map(|i| format!("n{i}-->n{}\n", i + 1))
                .collect::<String>()
        ),
        false,
    ));
    rows.push((
        "cycle",
        format!(
            "graph LR\n{}n299-->n0\n",
            (0..299)
                .map(|i| format!("n{i}-->n{}\n", i + 1))
                .collect::<String>()
        ),
        true,
    ));
    let mut dense = String::from("graph TD\n");
    for i in 0..60 {
        for j in 0..50 {
            if (i * 7 + j * 13) % 11 < 1 {
                dense.push_str(&format!("a{i}-->a{}\n", j + 3));
            }
        }
    }
    rows.push(("dense", dense, true));
    rows.push((
        "too many messages",
        format!(
            "sequenceDiagram\n{}",
            "A->>B: m\n".repeat(l::MAX_MESSAGES + 1)
        ),
        false,
    ));
    rows.push((
        "too many participants",
        format!(
            "sequenceDiagram\n{}",
            (0..=l::MAX_PARTICIPANTS)
                .map(|i| format!("participant p{i}\n"))
                .collect::<String>()
        ),
        false,
    ));
    rows.push((
        "too many slices",
        format!(
            "pie\n{}",
            (0..=l::MAX_SLICES)
                .map(|i| format!("\"s{i}\" : 1\n"))
                .collect::<String>()
        ),
        false,
    ));
    // Long runs of spaces where the patterns look for an arrow or a colon.
    rows.push((
        "spaces in a message",
        format!("sequenceDiagram\nA{}B->>C: x", " ".repeat(90000)),
        true,
    ));
    rows.push((
        "spaces around an arrow",
        format!(
            "sequenceDiagram\nA{}->>{}B: x",
            " ".repeat(45000),
            " ".repeat(45000)
        ),
        true,
    ));
    rows.push((
        "spaces in a note",
        format!("sequenceDiagram\nNote over A{}: x", " ".repeat(90000)),
        true,
    ));
    // Drawings beyond any screen, within the other limits.
    rows.push((
        "too tall",
        format!(
            "graph TD\n{}",
            (0..999)
                .map(|i| format!("n{i} ----------> n{}\n", i + 1))
                .collect::<String>()
        ),
        false,
    ));
    rows.push((
        "too many statements",
        format!("sequenceDiagram\nalt a\n{}end\n", "else b\n".repeat(3000)),
        false,
    ));
    rows.push((
        "deep blocks",
        format!("sequenceDiagram\n{}", "loop x\n".repeat(30)),
        false,
    ));
    for (name, source, ok) in rows {
        let started = Instant::now();
        let r = render(&source);
        assert_eq!(r.ok(), ok, "{name}: {:?}", r.error);
        if !ok {
            assert_eq!(
                r.error.as_ref().unwrap().code,
                ErrorCode::TooLarge,
                "{name}"
            );
        }
        // Fast: hostile notes never stall the editor (generous for an unoptimised build).
        assert!(
            started.elapsed().as_millis() < 20000,
            "{name}: {:?}",
            started.elapsed()
        );
        for it in &r.scene.items {
            assert!(it.lines.len() <= l::MAX_LABEL_LINES + 1, "{name}");
            assert!(
                it.lines
                    .iter()
                    .all(|line| brulion_util::strings::utf16_len(line) <= l::MAX_LABEL_LENGTH),
                "{name}"
            );
        }
    }
}

#[test]
fn garbage() {
    use crate::svg::{SvgOptions, to_svg};
    let rows = [
        ("brackets", "graph TD\n[[[(((((]]]))))"),
        ("only arrows", "graph TD\n--> --> -->"),
        ("unicode ids", "graph TD\nżółw-->ŻÓŁW-->日本-->🙂"),
        ("nul", "graph TD\nA[\0]-->B"),
        ("controls", "graph TD\nA[\x01\x02\x1b]-->B"),
        // (A lone surrogate reaches Rust as U+FFFD.)
        ("lone surrogate", "graph TD\nA[x\u{fffd}y]-->B"),
        ("CRLF", "graph TD\r\nA-->B\r\nB-->C\r\n"),
        ("semicolon in quotes", "graph TD;A[\"a;b\"]-->B;"),
        ("empty subgraph", "graph TD\nsubgraph pusty\nend\nA-->pusty"),
        (
            "subgraph to subgraph",
            "graph TD\nsubgraph a\nx\nend\nsubgraph b\ny\nend\na-->b\nb-->a",
        ),
        (
            "link to own subgraph",
            "graph TD\nsubgraph a\nx\nend\nx-->a\na-->x",
        ),
        ("only header", "flowchart LR"),
        ("sequence only header", "sequenceDiagram"),
        ("sequence garbage", "sequenceDiagram\n->>: :\n"),
        ("note over many", "sequenceDiagram\nNote over A,B,C: x"),
        ("pie huge", "pie\n\"a\" : 1e308\n\"b\" : 1e308"),
        ("pie tiny", "pie\n\"a\" : 1e-300\n\"b\" : 1"),
        ("pie nan", "pie\n\"a\" : nan"),
        (
            "style junk",
            "graph TD\nA-->B\nstyle A fill:#f9f;;;:,\nlinkStyle 99 stroke:red\nlinkStyle x y",
        ),
        ("classDef junk", "graph TD\nclassDef\nclass\nA:::"),
        (
            "deactivate unknown",
            "sequenceDiagram\ndeactivate X\nA->>-B: x",
        ),
        ("frontmatter unclosed", "---\ntitle: x\ngraph TD\nA"),
    ];
    for (name, source) in rows {
        let r = render(source);
        if r.ok() {
            assert!(
                r.scene.size.width > 0.0 && r.scene.size.height > 0.0,
                "{name}"
            );
            let svg = to_svg(
                &r.scene,
                &crate::light_palette(),
                None,
                &SvgOptions::default(),
            );
            assert!(well_formed(&svg).is_some(), "{name}: {svg}");
        } else {
            assert!(r.scene.items.is_empty(), "{name}");
        }
    }
}

#[test]
fn deterministic() {
    use crate::svg::{SvgOptions, to_svg};
    let src = "graph TD\nA-->B & C & D\nB-->E\nC-->E\nD-->F\nE-->F\nF-->A\nsubgraph s\nB\nC\nend";
    let svg = || {
        to_svg(
            &render(src).scene,
            &crate::light_palette(),
            None,
            &SvgOptions::default(),
        )
    };
    let a = svg();
    for _ in 0..3 {
        assert_eq!(svg(), a);
    }
}

#[test]
fn palettes() {
    use crate::{
        Paint, ROLE_COUNT, ThemeColors, color_of, dark_palette, light_palette, themed_palette,
    };
    let hex = |c: &str| {
        c.len() == 7
            && c.starts_with('#')
            && c[1..]
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    };
    for p in [
        light_palette(),
        dark_palette(),
        themed_palette(&ThemeColors::default()),
        themed_palette(&ThemeColors::new(
            "garbage", "\"><x", "", "#12", "#abc", true,
        )),
    ] {
        for (r, c) in p.colors[..ROLE_COUNT]
            .iter()
            .enumerate()
            .skip(usize::from(Role::Background.0))
        {
            assert!(hex(c), "{r} {c}");
        }
    }
    // The dark palette is dark, the light one light; the text reads on the nodes.
    assert_ne!(
        light_palette()[Role::Background],
        dark_palette()[Role::Background]
    );
    assert_eq!(light_palette()[Role::NodeText], "#1f2430");
    assert_eq!(dark_palette()[Role::NodeText], "#e6e3dc");
    assert_eq!(
        color_of(
            &Paint {
                role: Role::NodeFill,
                color: "#123456".into()
            },
            &light_palette()
        ),
        "#123456"
    );
    assert_eq!(color_of(&Paint::default(), &light_palette()), "");
}

#[test]
fn svg() {
    use crate::common::rect_path;
    use crate::svg::{SvgOptions, to_svg};
    use crate::{Item, Paint, RectF, Scene, SizeF, dark_palette, light_palette};
    let r = render(concat!(
        "---\ntitle: \"Tytuł & <coś>\"\n---\n",
        "graph TD\nA[\"<script>alert('x')</script> & ą\"] -->|\"onload=x\"| B{\"a#quot;b\"}\n",
        "style A fill:#ff000080\nclick A href \"javascript:alert(1)\"\n"
    ));
    assert!(r.ok());
    let dark = dark_palette();
    let svg = to_svg(
        &r.scene,
        &light_palette(),
        Some(&dark),
        &SvgOptions::default(),
    );
    let (elements, attributes) = well_formed(&svg).expect("well-formed");
    assert_eq!(elements[0], "svg");
    for e in &elements {
        assert!(
            ["svg", "title", "style", "path", "rect", "text"].contains(&e.as_str()),
            "{e}"
        );
    }
    for a in &attributes {
        assert!(!a.to_lowercase().starts_with("on"), "{a}");
        assert!(!a.to_lowercase().contains("href"), "{a}");
    }
    let lower = svg.to_lowercase();
    assert!(!lower.contains("<script"));
    assert!(!lower.contains("foreignobject"));
    assert!(!lower.contains("javascript"));
    assert!(!svg.contains("url("));
    assert!(svg.contains("&lt;script&gt;alert(&apos;x&apos;)&lt;/script&gt;"));
    assert!(svg.contains("&amp;") && svg.contains('ą'));
    assert!(svg.contains("<title>Tytuł &amp; &lt;coś&gt;</title>"));
    assert!(svg.contains("role=\"img\""));
    assert!(svg.contains("viewBox=\"0 0 "));
    // An explicit colour with alpha: the colour and its opacity.
    assert!(svg.contains("fill=\"#ff0000\" fill-opacity=\"0.5\""));
    // The dark theme: one media block with the roles' colours.
    assert!(svg.contains("<style>@media (prefers-color-scheme:dark){"));
    assert!(svg.contains(&format!(
        ".bmd-f{}{{fill:{}}}",
        Role::NodeFill.0,
        dark[Role::NodeFill]
    )));
    assert!(svg.contains("class=\"bmd-f"));
    assert_eq!(svg.matches("@media").count(), 1);
    // Without the dark palette: no style sheet, no classes.
    let light = to_svg(&r.scene, &light_palette(), None, &SvgOptions::default());
    assert!(!light.contains("<style"));
    assert!(!light.contains("class=\"bmd"));
    assert!(well_formed(&light).is_some());
    // Characters XML forbids are left out.
    let mut s = Scene {
        size: SizeF::new(10.0, 10.0),
        ..Scene::default()
    };
    s.items.push(Item {
        kind: ItemKind::Text,
        lines: vec!["a\x01\u{fffe}b\x7f".to_owned()],
        color: Paint::role(Role::NodeText),
        ..Item::default()
    });
    s.items.push(Item {
        path: rect_path(&RectF::new(0.0, 0.0, 1.0, 1.0)),
        fill: Paint {
            role: Role::None,
            color: "\"/><script>".to_owned(),
        },
        ..Item::default()
    });
    let x = to_svg(&s, &light_palette(), None, &SvgOptions::default());
    assert!(well_formed(&x).is_some());
    assert!(!x.contains("script"));
    assert!(x.contains("<title>Diagram</title>"));
}

#[test]
fn labels() {
    let rows = [
        ("trim", "  ąę  ", "ąę"),
        ("quotes", "\"cytat\"", "cytat"),
        ("one quote", "\"pół", "\"pół"),
        ("br lines trimmed", "a <br> b", "a\nb"),
        ("BR upper", "a<BR/>b", "a\nb"),
        ("named entity", "#hellip;", "…"),
        ("hex entity", "#x41;", "A"),
        ("unknown entity", "#nieznany;", "#nieznany;"),
        ("hash text", "#1 na liście", "#1 na liście"),
        ("tab", "a\tb", "a b"),
    ];
    for (name, raw, clean) in rows {
        assert_eq!(crate::common::clean_label(raw), clean, "{name}");
    }
}

#[test]
fn wrapping() {
    use crate::common::layout_text;
    let m = crate::approximate_metrics(14.0);
    let text = "Bardzo długa etykieta węzła, która musi się zawinąć w kilka linii";
    let t = layout_text(&m, text, 14.0, false, 120.0);
    assert!(t.lines.len() > 2);
    for l in &t.lines {
        assert!((m.measure)(l, 14.0, false).width <= 120.0 + 0.01);
    }
    assert_eq!(t.lines.join(" "), text);
    let word = layout_text(&m, &"w".repeat(300), 14.0, false, 100.0);
    assert!(word.lines.len() > 1);
    assert!(word.size.width <= 100.0 + 0.01);
    let many = layout_text(&m, &"x\n".repeat(100), 14.0, false, 0.0);
    assert_eq!(many.lines.len(), crate::limits::MAX_LABEL_LINES);
    assert!(many.lines.last().unwrap().ends_with('…'));
    // Explicit breaks are kept, empty lines too.
    assert_eq!(
        layout_text(&m, "a\n\nb", 14.0, false, 200.0).lines,
        ["a", "", "b"]
    );
    // Bold is wider, wide characters take an em.
    assert!((m.measure)("abc", 14.0, true).width > (m.measure)("abc", 14.0, false).width);
    assert_eq!((m.measure)("日本", 10.0, false).width, 20.0);
}
