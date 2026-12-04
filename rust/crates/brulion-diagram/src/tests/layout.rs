//! `tst_diagram_layout.cpp`: nodes never overlap, links run along the direction (TB, BT, LR, RL)
//! in acyclic charts, subgraphs hold their members and nothing else, links end on their shapes'
//! outlines (under their heads), labels keep clear of nodes and of each other, everything is
//! inside the scene, and the same chart is laid out the same way every time — on hand-written
//! charts and on seeded random ones.

use super::render;
use crate::common::head_inset;
use crate::flowchart::{
    Direction, FlowEnd, FlowLayout, Flowchart, NodeShape, layout_flowchart, outline_exit,
    parse_flowchart, shape_outline, shape_size,
};
use crate::layered::{LayerEdge, LayerNode, LayerOptions, layered};
use crate::{PathOpKind, PointF, RectF, Role, SizeF, approximate_metrics};

const EPS: f64 = 0.5;

struct Laid {
    chart: Flowchart,
    layout: FlowLayout,
}

fn lay(source: &str) -> Laid {
    let chart = parse_flowchart(source)
        .unwrap_or_else(|e| panic!("parse {:?} {} {}", e.code, e.line, e.detail));
    let layout = layout_flowchart(&chart, &approximate_metrics(14.0))
        .unwrap_or_else(|e| panic!("layout {:?}", e.code));
    Laid { chart, layout }
}

fn adjusted(r: &RectF, d: f64) -> RectF {
    RectF::new(r.x + d, r.y + d, r.width - 2.0 * d, r.height - 2.0 * d)
}

/// `QRectF::intersects`.
fn intersects(a: &RectF, b: &RectF) -> bool {
    a.left() < b.right() && b.left() < a.right() && a.top() < b.bottom() && b.top() < a.bottom()
}

/// `QRectF::contains(QRectF)`.
fn contains_rect(outer: &RectF, inner: &RectF) -> bool {
    inner.left() >= outer.left()
        && inner.right() <= outer.right()
        && inner.top() >= outer.top()
        && inner.bottom() <= outer.bottom()
}

fn contains_point(r: &RectF, p: PointF) -> bool {
    p.x >= r.left() && p.x <= r.right() && p.y >= r.top() && p.y <= r.bottom()
}

fn overlap(a: &RectF, b: &RectF) -> bool {
    intersects(&adjusted(a, EPS), &adjusted(b, EPS))
}

fn contains(outer: &RectF, inner: &RectF) -> bool {
    contains_rect(&adjusted(outer, -EPS), inner)
}

fn rect_is_empty(r: &RectF) -> bool {
    r.width <= 0.0 || r.height <= 0.0
}

fn distance_to_outline(outline: &[PointF], p: PointF) -> f64 {
    let mut best = f64::MAX;
    for i in 0..outline.len() {
        let a = outline[i];
        let b = outline[(i + 1) % outline.len()];
        let ab = b - a;
        let len2 = ab.x * ab.x + ab.y * ab.y;
        let t = if len2 > 0.0 {
            (((p - a).x * ab.x + (p - a).y * ab.y) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = a + ab * t;
        best = best.min((p.x - q.x).hypot(p.y - q.y));
    }
    best
}

/// The subgraphs a node is in (innermost first).
fn clusters_of(f: &Flowchart, node: usize) -> Vec<i32> {
    let mut out = Vec::new();
    let mut c = f.nodes[node].cluster;
    while c >= 0 {
        out.push(c);
        c = f.clusters[c as usize].parent;
    }
    out
}

fn encloses(f: &Flowchart, outer: i32, inner: i32) -> bool {
    let mut c = inner;
    while c >= 0 {
        if c == outer {
            return true;
        }
        c = f.clusters[c as usize].parent;
    }
    false
}

/// Checks every geometric property of a laid-out chart; "" when all hold.
fn check(l: &Laid) -> String {
    let f = &l.chart;
    let g = &l.layout;
    let scene = RectF::new(0.0, 0.0, g.size.width, g.size.height);
    for a in 0..f.nodes.len() {
        if !contains(&scene, &g.nodes[a]) {
            return format!("node {} outside the scene", f.nodes[a].id);
        }
        for b in a + 1..f.nodes.len() {
            if overlap(&g.nodes[a], &g.nodes[b]) {
                return format!("nodes {} and {} overlap", f.nodes[a].id, f.nodes[b].id);
            }
        }
    }
    for c in 0..f.clusters.len() {
        let r = g.clusters[c];
        if !contains(&scene, &r) {
            return format!("subgraph {} outside the scene", f.clusters[c].id);
        }
        for n in 0..f.nodes.len() {
            let member = clusters_of(f, n).contains(&(c as i32));
            if member && !contains(&r, &g.nodes[n]) {
                return format!(
                    "subgraph {} does not hold {}",
                    f.clusters[c].id, f.nodes[n].id
                );
            }
            if !member && overlap(&r, &g.nodes[n]) {
                return format!("subgraph {} overlaps {}", f.clusters[c].id, f.nodes[n].id);
            }
        }
        for d in 0..f.clusters.len() {
            if d == c {
                continue;
            }
            if encloses(f, c as i32, d as i32) {
                if !contains(&r, &g.clusters[d]) {
                    return format!(
                        "subgraph {} does not hold {}",
                        f.clusters[c].id, f.clusters[d].id
                    );
                }
            } else if !encloses(f, d as i32, c as i32) && overlap(&r, &g.clusters[d]) {
                return format!(
                    "subgraphs {} and {} overlap",
                    f.clusters[c].id, f.clusters[d].id
                );
            }
        }
    }
    let mut labels: Vec<RectF> = Vec::new();
    for (e, edge) in f.edges.iter().enumerate() {
        let ge = &g.edges[e];
        if !ge.drawn {
            continue;
        }
        let outline = |end: &FlowEnd| {
            if end.cluster {
                let r = g.clusters[end.index as usize];
                vec![
                    r.top_left(),
                    r.top_right(),
                    r.bottom_right(),
                    r.bottom_left(),
                ]
            } else {
                shape_outline(
                    f.nodes[end.index as usize].shape,
                    &g.nodes[end.index as usize],
                )
            }
        };
        if distance_to_outline(&outline(&edge.from), ge.start) > 1.0 {
            return format!("link {e} does not start on its shape");
        }
        if distance_to_outline(&outline(&edge.to), ge.end) > 1.0 {
            return format!("link {e} does not end on its shape");
        }
        // The curve stops under the heads, the path's ends are the lines' ends.
        if ((ge.end.x - ge.line_end.x).hypot(ge.end.y - ge.line_end.y)
            - head_inset(edge.end_head, ge.width))
        .abs()
            > 0.01
        {
            return format!("link {e} does not stop under its head");
        }
        if ge.path[0].p != ge.line_start || ge.path[ge.path.len() - 1].p != ge.line_end {
            return format!("link {e}'s path is not its line");
        }
        for op in &ge.path {
            if op.kind != PathOpKind::Close && !contains_point(&adjusted(&scene, -EPS), op.p) {
                return format!("link {e} leaves the scene");
            }
        }
        if rect_is_empty(&ge.label) {
            continue;
        }
        if !contains(&scene, &ge.label) {
            return format!("label of link {e} outside the scene");
        }
        for n in 0..f.nodes.len() {
            if overlap(&ge.label, &g.nodes[n]) {
                return format!("label of link {e} overlaps {}", f.nodes[n].id);
            }
        }
        if labels.iter().any(|other| overlap(&ge.label, other)) {
            return format!("label of link {e} overlaps another");
        }
        labels.push(ge.label);
    }
    String::new()
}

/// Do the links of an acyclic chart run along `dir` (each target after its source)?
fn check_direction(l: &Laid, dir: Direction) -> String {
    for e in &l.chart.edges {
        if e.from.cluster || e.to.cluster || e.from.index == e.to.index {
            continue;
        }
        let a = l.layout.nodes[e.from.index as usize];
        let b = l.layout.nodes[e.to.index as usize];
        let ok = match dir {
            Direction::TB => b.top() >= a.bottom() - EPS,
            Direction::BT => b.bottom() <= a.top() + EPS,
            Direction::LR => b.left() >= a.right() - EPS,
            Direction::RL => b.right() <= a.left() + EPS,
        };
        if !ok {
            return format!(
                "{} → {} runs against the direction",
                l.chart.nodes[e.from.index as usize].id, l.chart.nodes[e.to.index as usize].id
            );
        }
    }
    String::new()
}

fn header(d: Direction) -> &'static str {
    match d {
        Direction::TB => "flowchart TB\n",
        Direction::BT => "flowchart BT\n",
        Direction::LR => "flowchart LR\n",
        Direction::RL => "flowchart RL\n",
    }
}

const DIRECTIONS: [Direction; 4] = [Direction::TB, Direction::BT, Direction::LR, Direction::RL];

#[test]
fn properties() {
    let rows = [
        ("chain", "A-->B-->C-->D", true),
        ("diamond", "A-->B & C\nB & C-->D", true),
        (
            "labels",
            "A{Czy działa?}-->|Tak, oczywiście że działa|B[Świetnie]\nA-->|Nie|C[Napraw]\nA-- jeszcze jedna długa etykieta -->C\nB-->D((Koniec))\nC-->D",
            true,
        ),
        (
            "long link",
            "A-->B-->C-->D-->E\nA-->|na skróty|E\nA-->E",
            true,
        ),
        (
            "all shapes",
            "a[x]-->b(x)-->c([x])-->d[[x]]-->e[(x)]-->f((x))-->g(((x)))\ng-->h>x]-->i{x}-->j{{x}}-->k[/x/]-->l[\\x\\]-->m[/x\\]-->n[\\x/]",
            true,
        ),
        ("heads", "A--oB--xC<-->D o--o E x--x F==>G-.->H~~~I", true),
        (
            "wide fan",
            "R-->a & b & c & d & e & f & g & h & i & j & k\na & b & c-->Z",
            true,
        ),
        ("cycle", "A-->B-->C-->A\nC-->D-->B", false),
        (
            "self loops",
            "A-->A\nA-->|jeszcze raz|A\nA-->B\nB-->B",
            false,
        ),
        (
            "subgraphs",
            "c1-->a2\nsubgraph one [Pierwszy]\na1-->a2\nend\nsubgraph two\nb1-->b2\nend\nsubgraph three\nc1-->c2\nend\none --> two\nthree --> two\ntwo --> c2",
            false,
        ),
        (
            "nested subgraphs",
            "X-->a\nsubgraph outer [Zewnętrzny z długim tytułem]\na-->b\nsubgraph mid\nb-->c\nsubgraph inner\nc-->d\nend\nend\nend\nd-->Y",
            true,
        ),
        (
            "subgraph direction",
            "subgraph s\ndirection LR\na-->b-->c\nend\nsubgraph t\ndirection BT\nd-->e\nend\nX-->s\ns-->t",
            false,
        ),
        (
            "empty subgraph",
            "subgraph pusty [Nic tu nie ma]\nend\nA-->pusty\npusty-->B",
            true,
        ),
        ("disconnected", "A-->B\nC\nD-->E-->F\nG", true),
        ("parallel links", "A-->B\nA-->B\nA-.->B\nA==>|trzy|B", true),
        (
            "multiline labels",
            "A[\"Pierwsza linia<br>druga<br>trzecia\"]-->|raz<br>dwa|B\nB-->C[\"Bardzo długa etykieta węzła, która się zawija w kilka linii\"]",
            true,
        ),
    ];
    for (name, body, acyclic) in rows {
        for d in DIRECTIONS {
            let l = lay(&format!("{}{body}", header(d)));
            let problem = check(&l);
            assert!(problem.is_empty(), "{name}: {}{problem}", header(d));
            if acyclic {
                let wrong = check_direction(&l, d);
                assert!(wrong.is_empty(), "{name}: {}{wrong}", header(d));
            }
        }
    }
}

#[test]
fn random() {
    // Seeded random acyclic charts (links from earlier to later nodes), some with subgraphs. (The
    // C++ test draws them with QRandomGenerator; here a splitmix generator draws others of the
    // same kind.)
    let mut state: u64 = 20261103;
    let mut bounded = |n: u64| {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    };
    for round in 0..40 {
        let n = 4 + bounded(30) as usize;
        let links = bounded(n as u64 * 2) as usize;
        let dir = DIRECTIONS[bounded(4) as usize];
        let mut src = header(dir).to_owned();
        for i in 0..n {
            src.push_str(&format!(
                "n{i}[\"{}{i}\"]\n",
                "węzeł ".repeat(1 + bounded(3) as usize)
            ));
        }
        let clusters = round % 3 == 0;
        if clusters {
            // Two subgraphs of consecutive nodes.
            src.push_str("subgraph s1 [Pierwsza grupa]\n");
            for i in 0..n / 3 {
                src.push_str(&format!("n{i}\n"));
            }
            src.push_str("end\nsubgraph s2\n");
            for i in n / 2..n / 2 + n / 4 {
                src.push_str(&format!("n{i}\n"));
            }
            src.push_str("end\n");
        }
        for _ in 0..links {
            let a = bounded(n as u64 - 1) as usize;
            let b = a + 1 + bounded((n - a - 1) as u64) as usize;
            let link = if bounded(4) == 0 {
                "-->|etykieta|"
            } else {
                "-->"
            };
            src.push_str(&format!("n{a}{link}n{b}\n"));
        }
        let l = lay(&src);
        let problem = check(&l);
        assert!(problem.is_empty(), "{src}\n→ {problem}");
        if !clusters {
            // (Links leaving a subgraph run from its box: only charts without them must be strictly
            // monotonic node to node.)
            let wrong = check_direction(&l, dir);
            assert!(wrong.is_empty(), "{src}\n→ {wrong}");
        }
    }
}

#[test]
fn same_every_time() {
    let src =
        "graph LR\nA-->B & C & D\nB-->E\nC-->|x|E\nD-->F\nE-->F\nF-->A\nsubgraph s\nB\nC\nend";
    let a = lay(src);
    for _ in 0..3 {
        let b = lay(src);
        assert_eq!(b.layout.nodes, a.layout.nodes);
        assert_eq!(b.layout.clusters, a.layout.clusters);
        assert_eq!(b.layout.size, a.layout.size);
    }
}

#[test]
fn centred() {
    // A parent over two children sits midway; a straight chain is straight.
    let l = lay("graph TD\nA-->B\nA-->C\nB-->D-->E");
    let cx = |i: usize| l.layout.nodes[i].center().x;
    assert!((cx(0) - (cx(1) + cx(2)) / 2.0).abs() < 1.0);
    assert!((cx(1) - cx(3)).abs() < 1.0);
    assert!((cx(3) - cx(4)).abs() < 1.0);
}

#[test]
fn labels_on_their_links() {
    let l = lay("graph TD\nA-->|eins|B\nA-->|zwei|C\nB-->|drei|C");
    for e in &l.layout.edges {
        assert!(!rect_is_empty(&e.label));
        // The curve passes through the label's centre (its bend there).
        let c = e.label.center();
        assert!(
            e.path
                .iter()
                .any(|op| (op.p.x - c.x).hypot(op.p.y - c.y) < 0.01)
        );
    }
}

#[test]
fn self_loops() {
    let l = lay("graph TD\nA-->A\nA-->|pętla|A");
    let a = l.layout.nodes[0];
    for e in &l.layout.edges {
        assert!(e.drawn);
        assert!(e.start.x >= a.right() - EPS);
        assert!(e.end.x >= a.right() - EPS);
        // The loop bulges out to the right, the second one further.
        assert!(e.path.last().unwrap().c1.x > a.right() + 10.0);
    }
    assert!(
        l.layout.edges[1].path.last().unwrap().c1.x > l.layout.edges[0].path.last().unwrap().c1.x
    );
    assert!(!rect_is_empty(&l.layout.edges[1].label));
    assert!(!overlap(&l.layout.edges[1].label, &a));
    assert!(l.layout.size.width >= l.layout.edges[1].label.right());
}

#[test]
fn invisible_and_impossible() {
    let l = lay("graph TD\nA~~~B\nsubgraph s\nC\nend\nC-->s");
    assert!(!l.layout.edges[0].drawn);
    assert!(!l.layout.edges[1].drawn);
    // An invisible link still orders the ranks.
    assert!(l.layout.nodes[1].top() > l.layout.nodes[0].bottom());
    let r = render("graph TD\nA~~~B");
    assert!(r.scene.items.iter().all(|it| it.stroke.role != Role::Line));
}

#[test]
fn outlines() {
    use NodeShape::*;
    for shape in [
        Rect,
        Rounded,
        Stadium,
        Subroutine,
        Cylinder,
        Circle,
        DoubleCircle,
        Asymmetric,
        Rhombus,
        Hexagon,
        Parallelogram,
        ParallelogramAlt,
        Trapezoid,
        TrapezoidAlt,
    ] {
        let r = RectF::new(10.0, 20.0, 120.0, 60.0);
        let o = shape_outline(shape, &r);
        assert!(o.len() >= 4, "{shape:?}");
        for p in &o {
            assert!(contains_point(&adjusted(&r, -0.01), *p), "{shape:?}");
        }
        // From the centre out in every direction: a point on the outline, inside the bounds.
        for deg in (0..360).step_by(15) {
            let a = f64::from(deg) * std::f64::consts::PI / 180.0;
            let far = r.center() + PointF::new(a.cos(), a.sin()) * 500.0;
            let p = outline_exit(&o, r.center(), far);
            assert!(p != r.center(), "{shape:?} {deg}");
            assert!(distance_to_outline(&o, p) < 0.01, "{shape:?} {deg}");
        }
        // The size around a text holds the text.
        let text = SizeF::new(80.0, 18.0);
        let s = shape_size(shape, text, 14.0);
        assert!(
            s.width >= text.width && s.height >= text.height,
            "{shape:?}"
        );
    }
}

#[test]
fn layered_direct() {
    // The generic layout: ranks follow the links, labels get the rank between.
    let nodes = vec![
        LayerNode {
            width: 40.0,
            height: 20.0,
            extra_after: 0.0
        };
        4
    ];
    let edge = |from, to, min_length, label| LayerEdge {
        from,
        to,
        min_length,
        label,
    };
    let edges = [
        edge(0, 1, 1, SizeF::default()),
        edge(1, 2, 1, SizeF::new(60.0, 16.0)),
        edge(0, 3, 2, SizeF::default()),
        edge(2, 0, 1, SizeF::default()),
    ];
    let r = layered(&nodes, &edges, &LayerOptions::default()).expect("a layout");
    assert!(r.ranks[1] > r.ranks[0]);
    assert!(r.ranks[2] > r.ranks[1]);
    assert!(r.ranks[3] - r.ranks[0] >= 4);
    assert!(r.labels[1].is_some());
    assert!(r.labels[0].is_none());
    let l1 = r.labels[1].unwrap();
    assert!(l1.y > r.centers[1].y && l1.y < r.centers[2].y);
    // The reversed link's bends run from its source to its target.
    assert!(!r.bends[3].is_empty());
    assert!(r.bends[3][0].y > r.bends[3][r.bends[3].len() - 1].y);
    let small = LayerOptions {
        max_nodes: 5,
        ..LayerOptions::default()
    };
    assert!(layered(&nodes, &[edge(0, 1, 10, SizeF::default())], &small).is_none());
    assert!(layered(&[], &[], &LayerOptions::default()).is_some());
}
