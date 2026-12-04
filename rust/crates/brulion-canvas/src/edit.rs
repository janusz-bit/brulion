//! Edits of a canvas (`edit.h`): pure functions, canvas in → canvas out. Positions and sizes they
//! set are whole numbers (the spec's integers); a node or edge an edit does not touch keeps its
//! origin and is written back as it was read. New ids come from an id source (`&mut dyn FnMut() ->
//! String`): [`new_id`] in the app, a counter in tests.

use std::collections::{HashMap, HashSet};

use brulion_qt::geom::{Point, Rect, Size};

use crate::canvas::{
    COORDINATE_LIMIT, Canvas, Edge, FILE_TYPE, GROUP_TYPE, LINK_TYPE, Node, TEXT_TYPE,
};
use crate::geometry::{
    GROUP_PADDING, MIN_NODE_SIZE, bounds, bounds_of_ids, clamp, max, node_rect, normalize_color,
    side_from,
};

/// Where new ids come from.
pub type IdSource<'a> = &'a mut dyn FnMut() -> String;

fn whole(v: f64) -> f64 {
    if v.is_finite() {
        clamp(v, -COORDINATE_LIMIT, COORDINATE_LIMIT).round()
    } else {
        0.0
    }
}

fn place_node(n: &mut Node, r: &Rect) {
    n.x = whole(r.x);
    n.y = whole(r.y);
    n.width = max(MIN_NODE_SIZE, whole(r.w));
    n.height = max(MIN_NODE_SIZE, whole(r.h));
}

/// A unique id: from `ids`, again until no node or edge of `c` (or one handed out now) has it.
fn fresh_id(c: &Canvas, ids: IdSource<'_>, taken: &mut HashSet<String>) -> String {
    for _ in 0..1000 {
        let id = ids();
        if !id.is_empty() && !taken.contains(&id) && c.node(&id).is_none() && c.edge(&id).is_none()
        {
            taken.insert(id.clone());
            return id;
        }
    }
    let id = new_id();
    taken.insert(id.clone());
    id
}

/// A new id as Obsidian makes them: 16 lower-case hex digits (random).
pub fn new_id() -> String {
    brulion_util::strings::random_text("0123456789abcdef", 16)
}

/// The size Obsidian gives a new card: text 250×60, a note 400×400, a picture 400×300, a link
/// 400×200 (a web page's card), a group 400×300, other files 400×100.
pub fn default_size(r#type: &str, file: &str) -> Size {
    let ends = |s: &str| brulion_qt::ends_with_ignoring_case(file, s);
    let (w, h) = match r#type {
        TEXT_TYPE => (250.0, 60.0),
        LINK_TYPE => (400.0, 200.0),
        GROUP_TYPE => (400.0, 300.0),
        FILE_TYPE => {
            if ends(".md") || ends(".canvas") {
                (400.0, 400.0)
            } else if brulion_util::paths::is_picture_path(file) || ends(".pdf") {
                (400.0, 300.0)
            } else {
                (400.0, 100.0)
            }
        }
        _ => (250.0, 60.0),
    };
    Size::new(w, h)
}

/// A new node of `type` at `rect` (rounded), with a new id.
pub fn make_node(r#type: &str, rect: &Rect, ids: IdSource<'_>) -> Node {
    let mut n = Node {
        id: ids(),
        r#type: r#type.to_owned(),
        ..Node::default()
    };
    place_node(&mut n, rect);
    n
}

pub fn make_text_node(text: &str, rect: &Rect, ids: IdSource<'_>) -> Node {
    let mut n = make_node(TEXT_TYPE, rect, ids);
    n.text = text.to_owned();
    n
}

fn with_hash(subpath: &str) -> String {
    if subpath.is_empty() || subpath.starts_with('#') {
        subpath.to_owned()
    } else {
        format!("#{subpath}")
    }
}

pub fn make_file_node(path: &str, subpath: &str, rect: &Rect, ids: IdSource<'_>) -> Node {
    let mut n = make_node(FILE_TYPE, rect, ids);
    n.file = path.to_owned();
    n.subpath = with_hash(subpath);
    n
}

pub fn make_link_node(url: &str, rect: &Rect, ids: IdSource<'_>) -> Node {
    let mut n = make_node(LINK_TYPE, rect, ids);
    n.url = url.to_owned();
    n
}

/// `node` on top of the others (a new random id when its id is empty or taken).
pub fn add_node(mut c: Canvas, mut node: Node) -> Canvas {
    if node.id.is_empty() || c.node(&node.id).is_some() {
        node.id = new_id();
    }
    c.nodes.push(node);
    c
}

/// An edge from `from` to `to` (sides as given, "" to choose when drawn), arrow at its end; the
/// new edge's id (`None`: nothing connected — a node missing, or the same node).
pub fn connect_nodes(
    mut c: Canvas,
    from: &str,
    from_side: &str,
    to: &str,
    to_side: &str,
    ids: IdSource<'_>,
) -> (Canvas, Option<String>) {
    if c.node(from).is_none() || c.node(to).is_none() || from == to {
        return (c, None);
    }
    let mut taken = HashSet::new();
    let e = Edge {
        id: fresh_id(&c, ids, &mut taken),
        from_node: from.to_owned(),
        to_node: to.to_owned(),
        from_side: side_or_none(from_side),
        to_side: side_or_none(to_side),
        ..Edge::default()
    };
    let id = e.id.clone();
    c.edges.push(e);
    (c, Some(id))
}

fn side_or_none(side: &str) -> String {
    if side_from(side).is_some() {
        side.to_owned()
    } else {
        String::new()
    }
}

/// The nodes and edges named removed, and the edges of removed nodes with them.
pub fn remove_items(
    mut c: Canvas,
    node_ids: &HashSet<String>,
    edge_ids: &HashSet<String>,
) -> Canvas {
    c.nodes.retain(|n| !node_ids.contains(&n.id));
    c.edges.retain(|e| {
        !(edge_ids.contains(&e.id)
            || node_ids.contains(&e.from_node)
            || node_ids.contains(&e.to_node))
    });
    c
}

/// The nodes moved by `delta` (their new positions rounded; an axis it does not move along keeps
/// its number as written: 12.5 stays).
pub fn move_nodes(mut c: Canvas, ids: &HashSet<String>, delta: Point) -> Canvas {
    if delta.x == 0.0 && delta.y == 0.0 {
        return c;
    }
    for n in c.nodes.iter_mut().filter(|n| ids.contains(&n.id)) {
        if delta.x != 0.0 {
            n.x = whole(n.x + delta.x);
        }
        if delta.y != 0.0 {
            n.y = whole(n.y + delta.y);
        }
    }
    c
}

/// One node's rectangle (rounded; at least [`MIN_NODE_SIZE`]).
pub fn set_node_rect(mut c: Canvas, id: &str, rect: &Rect) -> Canvas {
    if let Some(n) = c.node_mut(id) {
        place_node(n, &rect.normalized());
    }
    c
}

pub fn set_node_text(mut c: Canvas, id: &str, text: &str) -> Canvas {
    if let Some(n) = c.node_mut(id) {
        n.text = text.to_owned();
    }
    c
}

/// A file node's file and subpath.
pub fn set_node_file(mut c: Canvas, id: &str, file: &str, subpath: &str) -> Canvas {
    if let Some(n) = c.node_mut(id) {
        n.file = file.to_owned();
        n.subpath = with_hash(subpath);
    }
    c
}

pub fn set_node_url(mut c: Canvas, id: &str, url: &str) -> Canvas {
    if let Some(n) = c.node_mut(id) {
        n.url = url.to_owned();
    }
    c
}

/// A group's label.
pub fn set_group_label(mut c: Canvas, id: &str, label: &str) -> Canvas {
    if let Some(n) = c.node_mut(id) {
        n.label = label.to_owned();
    }
    c
}

/// A group's background picture and its style ("" none).
pub fn set_group_background(mut c: Canvas, id: &str, path: &str, style: &str) -> Canvas {
    if let Some(n) = c.node_mut(id) {
        n.background = path.to_owned();
        n.background_style = if !path.is_empty() && matches!(style, "cover" | "ratio" | "repeat") {
            style.to_owned()
        } else {
            String::new()
        };
    }
    c
}

/// The colour of nodes and edges (a canvasColor, "" none; anything else changes nothing).
pub fn set_color(
    mut c: Canvas,
    node_ids: &HashSet<String>,
    edge_ids: &HashSet<String>,
    color: &str,
) -> Canvas {
    let normalized = normalize_color(color);
    if !color.is_empty() && normalized.is_empty() {
        return c;
    }
    for n in c.nodes.iter_mut().filter(|n| node_ids.contains(&n.id)) {
        n.color = normalized.clone();
    }
    for e in c.edges.iter_mut().filter(|e| edge_ids.contains(&e.id)) {
        e.color = normalized.clone();
    }
    c
}

pub fn set_edge_label(mut c: Canvas, id: &str, label: &str) -> Canvas {
    if let Some(i) = c.index_of_edge(id) {
        c.edges[i].label = label.to_owned();
    }
    c
}

/// The arrowheads of edges: "none" / "arrow" for each end (written only where they differ from the
/// spec's defaults when the edge did not name them).
pub fn set_edge_ends(
    mut c: Canvas,
    ids: &HashSet<String>,
    arrow_at_start: bool,
    arrow_at_end: bool,
) -> Canvas {
    for e in c.edges.iter_mut().filter(|e| ids.contains(&e.id)) {
        // A default stays unwritten: the spec's (none at the start, an arrow at the end).
        if e.arrow_at_start() != arrow_at_start {
            e.from_end = if arrow_at_start {
                "arrow".into()
            } else if e.from_end.is_empty() {
                String::new()
            } else {
                "none".into()
            };
        }
        if e.arrow_at_end() != arrow_at_end {
            e.to_end = if !arrow_at_end {
                "none".into()
            } else if e.to_end.is_empty() {
                String::new()
            } else {
                "arrow".into()
            };
        }
    }
    c
}

/// The edge's sides ("" to choose when drawn).
pub fn set_edge_sides(mut c: Canvas, id: &str, from_side: &str, to_side: &str) -> Canvas {
    if let Some(i) = c.index_of_edge(id) {
        let e = &mut c.edges[i];
        e.from_side = side_or_none(from_side);
        e.to_side = side_or_none(to_side);
    }
    c
}

/// The edges turned around (the ends keep their arrowheads: an arrow now points the other way).
pub fn reverse_edges(mut c: Canvas, ids: &HashSet<String>) -> Canvas {
    for e in c.edges.iter_mut().filter(|e| ids.contains(&e.id)) {
        std::mem::swap(&mut e.from_node, &mut e.to_node);
        std::mem::swap(&mut e.from_side, &mut e.to_side);
    }
    c
}

/// Copies of the nodes (with the edges between them) moved by `offset`, on top, with new ids; the
/// copies' ids in the canvas's order.
pub fn duplicate(
    mut c: Canvas,
    ids: &HashSet<String>,
    offset: Point,
    id_source: IdSource<'_>,
) -> (Canvas, Vec<String>) {
    let mut taken = HashSet::new();
    let mut renamed: HashMap<String, String> = HashMap::new();
    let mut copies = Vec::new();
    for n in c.nodes.iter().filter(|n| ids.contains(&n.id)) {
        let mut copy = n.clone();
        copy.origin = None;
        copy.id = fresh_id(&c, id_source, &mut taken);
        copy.x = whole(n.x + offset.x);
        copy.y = whole(n.y + offset.y);
        renamed.insert(n.id.clone(), copy.id.clone());
        copies.push(copy);
    }
    let mut edges = Vec::new();
    for e in &c.edges {
        let (Some(from), Some(to)) = (renamed.get(&e.from_node), renamed.get(&e.to_node)) else {
            continue;
        };
        let mut copy = e.clone();
        copy.origin = None;
        copy.id = fresh_id(&c, id_source, &mut taken);
        copy.from_node = from.clone();
        copy.to_node = to.clone();
        edges.push(copy);
    }
    let new_ids = copies.iter().map(|n| n.id.clone()).collect();
    c.nodes.extend(copies);
    c.edges.extend(edges);
    (c, new_ids)
}

/// The fragment's nodes and edges added with new ids, their bounds' top-left at `at` (edges to
/// nodes the fragment lacks left out); the copies' ids in the fragment's order.
pub fn paste(
    mut c: Canvas,
    fragment: &Canvas,
    at: Point,
    ids: IdSource<'_>,
) -> (Canvas, Vec<String>) {
    let b = bounds(fragment);
    let offset = if b.is_null() {
        Point::default()
    } else {
        at - b.top_left()
    };
    let mut staged = c.clone();
    for n in &fragment.nodes {
        let mut copy = n.clone();
        copy.origin = None;
        staged.nodes.push(copy);
    }
    // Copies of the fragment's nodes: new ids, the fragment's edges between them.
    let mut taken = HashSet::new();
    let mut renamed: HashMap<String, String> = HashMap::new();
    let mut new_ids = Vec::new();
    for n in &fragment.nodes {
        if renamed.contains_key(&n.id) {
            continue;
        }
        let mut copy = n.clone();
        copy.origin = None;
        copy.id = fresh_id(&staged, ids, &mut taken);
        copy.x = whole(n.x + offset.x);
        copy.y = whole(n.y + offset.y);
        renamed.insert(n.id.clone(), copy.id.clone());
        new_ids.push(copy.id.clone());
        c.nodes.push(copy);
    }
    for e in &fragment.edges {
        let (Some(from), Some(to)) = (renamed.get(&e.from_node), renamed.get(&e.to_node)) else {
            continue;
        };
        let mut copy = e.clone();
        copy.origin = None;
        copy.id = fresh_id(&staged, ids, &mut taken);
        copy.from_node = from.clone();
        copy.to_node = to.clone();
        c.edges.push(copy);
    }
    (c, new_ids)
}

/// A group around the nodes ([`GROUP_PADDING`] around their bounds), below the lowest of them; the
/// group's id (`None`: no such nodes).
pub fn group(
    mut c: Canvas,
    ids: &HashSet<String>,
    label: &str,
    id_source: IdSource<'_>,
) -> (Canvas, Option<String>) {
    let b = bounds_of_ids(&c, ids);
    if b.is_null() {
        return (c, None);
    }
    let lowest = c
        .nodes
        .iter()
        .position(|n| ids.contains(&n.id))
        .unwrap_or(c.nodes.len());
    let mut taken = HashSet::new();
    let id = fresh_id(&c, id_source, &mut taken);
    let mut g = make_node(
        GROUP_TYPE,
        &b.adjusted(-GROUP_PADDING, -GROUP_PADDING, GROUP_PADDING, GROUP_PADDING),
        &mut || id.clone(),
    );
    g.label = label.to_owned();
    c.nodes.insert(lowest, g);
    (c, Some(id))
}

/// The groups removed, their contents kept where they are.
pub fn ungroup(c: Canvas, group_ids: &HashSet<String>) -> Canvas {
    let groups: HashSet<String> = c
        .nodes
        .iter()
        .filter(|n| n.is_group() && group_ids.contains(&n.id))
        .map(|n| n.id.clone())
        .collect();
    remove_items(c, &groups, &HashSet::new())
}

/// How [`align`] lines nodes up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    HCenter,
    Right,
    Top,
    VCenter,
    Bottom,
}

/// The nodes lined up on the edge (or middle) of their bounds.
pub fn align(mut c: Canvas, ids: &HashSet<String>, how: Align) -> Canvas {
    let b = bounds_of_ids(&c, ids);
    if b.is_null() {
        return c;
    }
    for n in c.nodes.iter_mut().filter(|n| ids.contains(&n.id)) {
        let r = node_rect(n);
        match how {
            Align::Left => n.x = whole(b.left()),
            Align::HCenter => n.x = whole(b.center().x - r.width() / 2.0),
            Align::Right => n.x = whole(b.right() - r.width()),
            Align::Top => n.y = whole(b.top()),
            Align::VCenter => n.y = whole(b.center().y - r.height() / 2.0),
            Align::Bottom => n.y = whole(b.bottom() - r.height()),
        }
    }
    c
}

/// The nodes (three or more) spaced evenly between the first and the last, across or down.
pub fn distribute(mut c: Canvas, ids: &HashSet<String>, horizontal: bool) -> Canvas {
    let mut picked: Vec<usize> = (0..c.nodes.len())
        .filter(|&i| ids.contains(&c.nodes[i].id))
        .collect();
    if picked.len() < 3 {
        return c;
    }
    let start = |c: &Canvas, i: usize| {
        if horizontal {
            c.nodes[i].x
        } else {
            c.nodes[i].y
        }
    };
    let extent = |c: &Canvas, i: usize| {
        let r = node_rect(&c.nodes[i]);
        if horizontal { r.width() } else { r.height() }
    };
    picked.sort_by(|&a, &b| {
        start(&c, a)
            .partial_cmp(&start(&c, b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let first = start(&c, picked[0]);
    let last_index = *picked.last().expect("three nodes");
    let last = start(&c, last_index) + extent(&c, last_index);
    let mut total = 0.0;
    for &i in &picked {
        total += extent(&c, i);
    }
    let gap = (last - first - total) / (picked.len() - 1) as f64;
    let mut at = first;
    for &i in &picked {
        let e = extent(&c, i);
        let n = &mut c.nodes[i];
        if horizontal {
            n.x = whole(at);
        } else {
            n.y = whole(at);
        }
        at += e + gap;
    }
    c
}

/// A move in the z-order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Front,
    Back,
    Forward,
    Backward,
}

/// The nodes moved in the z-order (their order among themselves kept).
pub fn reorder(mut c: Canvas, ids: &HashSet<String>, order: Order) -> Canvas {
    if !c.nodes.iter().any(|n| ids.contains(&n.id)) {
        return c;
    }
    match order {
        Order::Front | Order::Back => {
            let (moved, rest): (Vec<Node>, Vec<Node>) =
                c.nodes.drain(..).partition(|n| ids.contains(&n.id));
            c.nodes = if order == Order::Front {
                rest.into_iter().chain(moved).collect()
            } else {
                moved.into_iter().chain(rest).collect()
            };
        }
        Order::Forward => {
            // One step: each moved node swaps with its neighbour that is not moved.
            let nodes = &mut c.nodes;
            for i in (0..nodes.len().saturating_sub(1)).rev() {
                if ids.contains(&nodes[i].id) && !ids.contains(&nodes[i + 1].id) {
                    nodes.swap(i, i + 1);
                }
            }
        }
        Order::Backward => {
            let nodes = &mut c.nodes;
            for i in 1..nodes.len() {
                if ids.contains(&nodes[i].id) && !ids.contains(&nodes[i - 1].id) {
                    nodes.swap(i, i - 1);
                }
            }
        }
    }
    c
}
