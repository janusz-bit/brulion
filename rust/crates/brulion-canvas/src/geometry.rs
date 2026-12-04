//! The geometry of a canvas (`geometry.h`): node rectangles, where an edge leaves and enters a
//! node, edges as cubic Bézier curves with arrowheads and their labels' places, hit tests, the
//! nodes inside a group, bounds — and the preset colours. Units are the canvas's own (Obsidian's
//! pixels at 100 %). Points and rectangles are `brulion-qt`'s `QPointF` / `QRectF`.

use std::collections::HashSet;

use brulion_qt::geom::{Point, Rect};

use crate::canvas::{COORDINATE_LIMIT, Canvas, Edge, Node};

/// The smallest card a resize leaves.
pub const MIN_NODE_SIZE: f64 = 40.0;
/// How far around a group's members the frame "Group" makes lies.
pub const GROUP_PADDING: f64 = 30.0;
/// The room a group's label takes above its frame (the frame stays where the members are).
pub const GROUP_LABEL_HEIGHT: f64 = 32.0;
/// An arrowhead's length (canvas units).
pub const ARROW_LENGTH: f64 = 16.0;
/// An arrowhead's width.
pub const ARROW_WIDTH: f64 = 12.0;

/// `std::clamp(v, lo, hi)`: `lo` when `v < lo`, `hi` when `hi < v`, else `v` (NaN stays NaN).
pub(crate) fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

/// `std::min` / `std::max`: the first unless the second is less (greater).
pub(crate) fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}
pub(crate) fn max(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

fn clamp_coordinate(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    clamp(v, -COORDINATE_LIMIT, COORDINATE_LIMIT)
}

fn clamp_size(v: f64) -> f64 {
    if !v.is_finite() {
        return 1.0;
    }
    clamp(v, 1.0, COORDINATE_LIMIT)
}

fn normalized(v: Point) -> Point {
    let len = v.x.hypot(v.y);
    if len > 1e-9 {
        v / len
    } else {
        Point::new(1.0, 0.0)
    }
}

fn arrow_at(tip: Point, direction: Point) -> Vec<Point> {
    let d = normalized(direction);
    let n = Point::new(-d.y, d.x);
    let base = tip - d * ARROW_LENGTH;
    vec![
        tip,
        base + n * (ARROW_WIDTH / 2.0),
        base - n * (ARROW_WIDTH / 2.0),
    ]
}

fn distance_to_segment(p: Point, a: Point, b: Point) -> f64 {
    let ab = b - a;
    let len2 = ab.dot(ab);
    let t = if len2 > 0.0 {
        (p - a).dot(ab) / len2
    } else {
        0.0
    };
    let t = clamp(t, 0.0, 1.0);
    let q = a + ab * t;
    (p.x - q.x).hypot(p.y - q.y)
}

/// A side of a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

/// "top", "right", … → Side; `None` for "" or anything else.
pub fn side_from(name: &str) -> Option<Side> {
    match name {
        "top" => Some(Side::Top),
        "right" => Some(Side::Right),
        "bottom" => Some(Side::Bottom),
        "left" => Some(Side::Left),
        _ => None,
    }
}

pub fn side_name(side: Side) -> &'static str {
    match side {
        Side::Top => "top",
        Side::Right => "right",
        Side::Bottom => "bottom",
        Side::Left => "left",
    }
}

/// The middle of a side of `r`.
pub fn anchor(r: &Rect, side: Side) -> Point {
    match side {
        Side::Top => Point::new(r.center().x, r.top()),
        Side::Right => Point::new(r.right(), r.center().y),
        Side::Bottom => Point::new(r.center().x, r.bottom()),
        Side::Left => Point::new(r.left(), r.center().y),
    }
}

/// The direction a side faces (unit vector out of the rectangle).
pub fn outward(side: Side) -> Point {
    match side {
        Side::Top => Point::new(0.0, -1.0),
        Side::Right => Point::new(1.0, 0.0),
        Side::Bottom => Point::new(0.0, 1.0),
        Side::Left => Point::new(-1.0, 0.0),
    }
}

/// The side of `r` nearest to `p` (a point dropped on a card connects there; the first of equals).
pub fn nearest_side(r: &Rect, p: Point) -> Side {
    let d = [
        ((p.y - r.top()).abs(), Side::Top),
        ((p.x - r.right()).abs(), Side::Right),
        ((p.y - r.bottom()).abs(), Side::Bottom),
        ((p.x - r.left()).abs(), Side::Left),
    ];
    let mut best = d[0];
    for c in &d[1..] {
        if c.0 < best.0 {
            best = *c;
        }
    }
    best.1
}

/// An edge as it is drawn: a cubic Bézier from `start` to `end` (shortened where an arrowhead
/// sits), the arrowheads' triangles (tip first) and the label's point.
#[derive(Debug, Clone)]
pub struct EdgeShape {
    /// Both nodes exist.
    pub valid: bool,
    pub start: Point,
    pub c1: Point,
    pub c2: Point,
    pub end: Point,
    /// Empty: none.
    pub start_arrow: Vec<Point>,
    pub end_arrow: Vec<Point>,
    pub label_point: Point,
    pub from_side: Side,
    pub to_side: Side,
}

impl Default for EdgeShape {
    /// Invalid; from the right side to the left one (the C++'s defaults).
    fn default() -> Self {
        EdgeShape {
            valid: false,
            start: Point::default(),
            c1: Point::default(),
            c2: Point::default(),
            end: Point::default(),
            start_arrow: Vec::new(),
            end_arrow: Vec::new(),
            label_point: Point::default(),
            from_side: Side::Right,
            to_side: Side::Left,
        }
    }
}

/// The sides two rectangles connect by when the edge names none: the pair facing each other.
fn facing_sides(from: &Rect, to: &Rect) -> (Side, Side) {
    let d = to.center() - from.center();
    // Prefer the axis with the larger gap between the rectangles.
    let gap_x = max(to.left() - from.right(), from.left() - to.right());
    let gap_y = max(to.top() - from.bottom(), from.top() - to.bottom());
    let horizontal = gap_x > gap_y || (gap_x == gap_y && d.x.abs() >= d.y.abs());
    if horizontal {
        if d.x >= 0.0 {
            (Side::Right, Side::Left)
        } else {
            (Side::Left, Side::Right)
        }
    } else if d.y >= 0.0 {
        (Side::Bottom, Side::Top)
    } else {
        (Side::Top, Side::Bottom)
    }
}

fn shape_between(
    a: Point,
    dir_a: Point,
    b: Point,
    dir_b: Point,
    arrow_start: bool,
    arrow_end: bool,
) -> EdgeShape {
    let mut s = EdgeShape {
        valid: true,
        ..EdgeShape::default()
    };
    let dist = (b.x - a.x).hypot(b.y - a.y);
    let bend = clamp(dist / 2.0, 40.0, 300.0);
    let mut start = a;
    let mut end = b;
    if arrow_start {
        s.start_arrow = arrow_at(a, -dir_a);
        start = a + dir_a * (ARROW_LENGTH * 0.8);
    }
    if arrow_end {
        s.end_arrow = arrow_at(b, -dir_b);
        end = b + dir_b * (ARROW_LENGTH * 0.8);
    }
    s.start = start;
    s.end = end;
    s.c1 = a + dir_a * bend;
    s.c2 = b + dir_b * bend;
    s.label_point = bezier_point(&s, 0.5);
    s
}

/// The node's rectangle (sizes at least 1, coordinates within the limit).
pub fn node_rect(n: &Node) -> Rect {
    Rect::new(
        clamp_coordinate(n.x),
        clamp_coordinate(n.y),
        clamp_size(n.width),
        clamp_size(n.height),
    )
}

fn bounds_of<'a>(nodes: impl Iterator<Item = &'a Node>) -> Rect {
    let mut r = Rect::default();
    for n in nodes {
        r = if r.is_null() {
            node_rect(n)
        } else {
            r.united(&node_rect(n))
        };
    }
    r
}

/// The rectangle of all nodes (null for an empty canvas).
pub fn bounds(c: &Canvas) -> Rect {
    bounds_of(c.nodes.iter())
}

/// The rectangle of the nodes `node_ids` names.
pub fn bounds_of_ids(c: &Canvas, node_ids: &HashSet<String>) -> Rect {
    bounds_of(c.nodes.iter().filter(|n| node_ids.contains(&n.id)))
}

/// The edge between two rectangles. Sides the edge does not name are chosen facing each other
/// (by the centres' offset). The curve leaves and enters along the sides' directions, bending as
/// far as half the distance (at least 40, at most 300).
pub fn edge_shape_between(e: &Edge, from: &Rect, to: &Rect) -> EdgeShape {
    let (auto_from, auto_to) = facing_sides(from, to);
    let fs = side_from(&e.from_side).unwrap_or(auto_from);
    let ts = side_from(&e.to_side).unwrap_or(auto_to);
    let mut s = shape_between(
        anchor(from, fs),
        outward(fs),
        anchor(to, ts),
        outward(ts),
        e.arrow_at_start(),
        e.arrow_at_end(),
    );
    s.from_side = fs;
    s.to_side = ts;
    s
}

/// The edge of a canvas (invalid when a node is missing).
pub fn edge_shape(c: &Canvas, e: &Edge) -> EdgeShape {
    match (c.node(&e.from_node), c.node(&e.to_node)) {
        (Some(from), Some(to)) => edge_shape_between(e, &node_rect(from), &node_rect(to)),
        _ => EdgeShape::default(),
    }
}

/// A curve to a loose point (an edge being dragged out of a side).
pub fn loose_shape(from: &Rect, from_side: Side, to: Point) -> EdgeShape {
    let a = anchor(from, from_side);
    let dir = outward(from_side);
    // The loose end comes in from where it is, as if along the line to the start.
    let back = normalized(a - to);
    let mut s = shape_between(a, dir, to, back, false, true);
    s.from_side = from_side;
    s
}

/// The point of the curve at `t` (0…1).
pub fn bezier_point(s: &EdgeShape, t: f64) -> Point {
    let u = 1.0 - t;
    s.start * (u * u * u)
        + s.c1 * (3.0 * u * u * t)
        + s.c2 * (3.0 * u * t * t)
        + s.end * (t * t * t)
}

/// The curve as a polyline of `segments` pieces.
pub fn polyline(s: &EdgeShape, segments: i32) -> Vec<Point> {
    let segments = segments.max(1);
    (0..=segments)
        .map(|i| bezier_point(s, f64::from(i) / f64::from(segments)))
        .collect()
}

/// The distance from `p` to the curve (infinity for an invalid shape).
pub fn distance_to(s: &EdgeShape, p: Point) -> f64 {
    if !s.valid {
        return f64::INFINITY;
    }
    let pts = polyline(s, 32);
    let mut best = f64::INFINITY;
    for w in pts.windows(2) {
        best = min(best, distance_to_segment(p, w[0], w[1]));
    }
    best
}

/// The curve as an SVG path ("M x y C …") in canvas units.
pub fn svg_path(s: &EdgeShape) -> String {
    let n = |v: f64| brulion_qt::number_f((v * 10.0).round() / 10.0, 1);
    let pt = |p: Point| format!("{} {}", n(p.x), n(p.y));
    format!(
        "M {} C {}, {}, {}",
        pt(s.start),
        pt(s.c1),
        pt(s.c2),
        pt(s.end)
    )
}

/// The topmost node whose rectangle holds `p` (groups only where nothing else is, and only on
/// their label or frame when `groups_by_frame`).
pub fn node_at(c: &Canvas, p: Point, groups_by_frame: bool, frame: f64) -> Option<usize> {
    let mut group = None;
    for (i, n) in c.nodes.iter().enumerate().rev() {
        let r = node_rect(n);
        if n.is_group() {
            if group.is_some() {
                continue;
            }
            let label = Rect::new(
                r.left(),
                r.top() - GROUP_LABEL_HEIGHT,
                max(r.width(), 1.0),
                GROUP_LABEL_HEIGHT,
            );
            let on_label = !n.label.is_empty() && label.contains(p);
            if !r.contains(p) && !on_label {
                continue;
            }
            if groups_by_frame && !on_label && r.adjusted(frame, frame, -frame, -frame).contains(p)
            {
                continue;
            }
            group = Some(i);
            continue;
        }
        if r.contains(p) {
            return Some(i);
        }
    }
    group
}

/// The edge whose curve passes within `tolerance` of `p` (the topmost: the last).
pub fn edge_at(c: &Canvas, p: Point, tolerance: f64) -> Option<usize> {
    let mut best = None;
    let mut best_distance = tolerance;
    for (i, e) in c.edges.iter().enumerate().rev() {
        let s = edge_shape(c, e);
        if !s.valid {
            continue;
        }
        // Cheap rejection by the curve's bounding box.
        let bx = Rect::from_points(s.start, s.end)
            .normalized()
            .united(&Rect::from_points(s.c1, s.c2).normalized());
        let m = tolerance + ARROW_LENGTH;
        if !bx.adjusted(-m, -m, m, m).contains(p) {
            continue;
        }
        let d = distance_to(&s, p);
        if d < best_distance {
            best_distance = d;
            best = Some(i);
        }
    }
    best
}

/// The nodes whose rectangles intersect `r` (a rubber band: `contained` — only those inside it).
pub fn nodes_in(c: &Canvas, r: &Rect, contained: bool) -> HashSet<String> {
    let band = r.normalized();
    c.nodes
        .iter()
        .filter(|n| {
            let nr = node_rect(n);
            if contained {
                band.contains_rect(&nr)
            } else {
                band.intersects(&nr)
            }
        })
        .map(|n| n.id.clone())
        .collect()
}

/// The nodes a group holds: those whose rectangle lies inside the group's (groups inside it and
/// their nodes too), as Obsidian moves them with it.
pub fn group_contents(c: &Canvas, group_id: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let Some(g) = c.node(group_id).filter(|g| g.is_group()) else {
        return out;
    };
    let gr = node_rect(g);
    for n in &c.nodes {
        if n.id != group_id && gr.contains_rect(&node_rect(n)) {
            out.insert(n.id.clone());
        }
    }
    out
}

/// `ids` with the contents of each group among them.
pub fn with_group_contents(c: &Canvas, ids: &HashSet<String>) -> HashSet<String> {
    let mut out = ids.clone();
    for n in &c.nodes {
        if n.is_group() && ids.contains(&n.id) {
            out.extend(group_contents(c, &n.id));
        }
    }
    out
}

// Obsidian's --color-red … --color-purple (light and dark themes).
const PRESETS: [(&str, &str); 6] = [
    ("#e93147", "#fb464c"),
    ("#ec7500", "#e9973f"),
    ("#e0ac00", "#e0de71"),
    ("#08b94e", "#44cf6e"),
    ("#00bfbc", "#53dfdd"),
    ("#7852ee", "#a882ff"),
];

/// A preset's number 1–6, or 0 (a hex colour, none).
pub fn preset_index(canvas_color: &str) -> i32 {
    let c = canvas_color.trim();
    match c.as_bytes() {
        [d @ b'1'..=b'6'] => i32::from(d - b'0'),
        _ => 0,
    }
}

/// `color` normalised as a canvasColor: "1"–"6", "#rrggbb" (lower case); "" when it is neither.
pub fn normalize_color(color: &str) -> String {
    let c = color.trim();
    if preset_index(c) > 0 {
        return c.to_owned();
    }
    let Some(hex) = c.strip_prefix('#') else {
        return String::new();
    };
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return String::new();
    }
    match hex.len() {
        6 => c.to_ascii_lowercase(),
        3 => {
            let mut out = String::from("#");
            for h in hex.chars() {
                out.push(h.to_ascii_lowercase());
                out.push(h.to_ascii_lowercase());
            }
            out
        }
        _ => String::new(),
    }
}

/// The colour of a canvasColor: a preset ("1" red, "2" orange, "3" yellow, "4" green, "5" cyan,
/// "6" purple — as Obsidian shows them, lighter in the dark theme) or "#rgb" / "#rrggbb"; "" for
/// no colour or anything else (never a note's CSS).
pub fn color_hex(canvas_color: &str, dark: bool) -> String {
    let i = preset_index(canvas_color);
    if i > 0 {
        let (light, d) = PRESETS[(i - 1) as usize];
        return if dark { d } else { light }.to_owned();
    }
    let hex = normalize_color(canvas_color);
    if hex.starts_with('#') {
        hex
    } else {
        String::new()
    }
}
