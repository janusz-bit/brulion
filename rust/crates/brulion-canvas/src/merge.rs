//! Two versions of a canvas merged (`merge.h`): the version another device wrote taken in while the
//! canvas is open here, Nextcloud's and GitHub's sync of a canvas changed on two devices
//! ([`merge_canvas_files`]: never a line merge — two line-merged arrays may lose a comma and stop
//! being JSON), the sync center's "Merge canvases" of a conflict copy (no common version: a union).
//!
//! One rule everywhere: theirs (its order, its file's layout) plus what changed here — nodes and
//! edges new here on top in our order, those changed here changed field by field (a card moved here
//! and edited there keeps both), those deleted here gone; what was deleted there stays deleted; a
//! field both changed takes ours. Edges whose nodes the merge removed go with them.

use std::collections::{HashMap, HashSet};

use crate::canvas::{Canvas, Edge, Node, read_canvas, write_canvas};

trait Item: Clone {
    fn id(&self) -> &str;
    fn same_as(&self, o: &Self) -> bool;
    /// Field by field: ours where ours changed it since the base, else theirs.
    fn merged(base: &Self, ours: &Self, theirs: &Self) -> Self;
}

fn pick<T: PartialEq + Clone>(b: &T, o: &T, t: &mut T) {
    if o != b {
        *t = o.clone();
    }
}

impl Item for Node {
    fn id(&self) -> &str {
        &self.id
    }
    fn same_as(&self, o: &Self) -> bool {
        Node::same_as(self, o)
    }
    fn merged(base: &Self, ours: &Self, theirs: &Self) -> Self {
        let mut t = theirs.clone();
        pick(&base.r#type, &ours.r#type, &mut t.r#type);
        pick(&base.x, &ours.x, &mut t.x);
        pick(&base.y, &ours.y, &mut t.y);
        pick(&base.width, &ours.width, &mut t.width);
        pick(&base.height, &ours.height, &mut t.height);
        pick(&base.color, &ours.color, &mut t.color);
        pick(&base.text, &ours.text, &mut t.text);
        pick(&base.file, &ours.file, &mut t.file);
        pick(&base.subpath, &ours.subpath, &mut t.subpath);
        pick(&base.url, &ours.url, &mut t.url);
        pick(&base.label, &ours.label, &mut t.label);
        pick(&base.background, &ours.background, &mut t.background);
        pick(
            &base.background_style,
            &ours.background_style,
            &mut t.background_style,
        );
        t
    }
}

impl Item for Edge {
    fn id(&self) -> &str {
        &self.id
    }
    fn same_as(&self, o: &Self) -> bool {
        Edge::same_as(self, o)
    }
    fn merged(base: &Self, ours: &Self, theirs: &Self) -> Self {
        let mut t = theirs.clone();
        pick(&base.from_node, &ours.from_node, &mut t.from_node);
        pick(&base.to_node, &ours.to_node, &mut t.to_node);
        pick(&base.from_side, &ours.from_side, &mut t.from_side);
        pick(&base.to_side, &ours.to_side, &mut t.to_side);
        pick(&base.from_end, &ours.from_end, &mut t.from_end);
        pick(&base.to_end, &ours.to_end, &mut t.to_end);
        pick(&base.color, &ours.color, &mut t.color);
        pick(&base.label, &ours.label, &mut t.label);
        t
    }
}

/// The items by id (the first of an id kept).
fn by_id<T: Item>(items: &[T]) -> HashMap<&str, &T> {
    let mut out = HashMap::with_capacity(items.len());
    for i in items {
        out.entry(i.id()).or_insert(i);
    }
    out
}

/// theirs' items with ours' changes (`base` known), ours' new items on top.
fn merge_items<T: Item>(base: Option<&[T]>, ours: &[T], theirs: &[T]) -> Vec<T> {
    let was = base.map(by_id).unwrap_or_default();
    let mine = by_id(ours);
    let other = by_id(theirs);
    let mut out = Vec::with_capacity(theirs.len() + ours.len());
    for t in theirs {
        let o = mine.get(t.id());
        let b = was.get(t.id());
        let Some(o) = o else {
            // Deleted here (it was in the base), or new there.
            if base.is_some() && b.is_some() {
                continue;
            }
            out.push(t.clone());
            continue;
        };
        if base.is_none() {
            out.push(t.clone()); // a union: theirs where both have it
            continue;
        }
        match b {
            // New on both sides under one id (a copy of the same paste): ours where it differs.
            None => out.push(if o.same_as(t) {
                t.clone()
            } else {
                T::merged(t, o, t)
            }),
            Some(b) => out.push(T::merged(b, o, t)),
        }
    }
    for o in ours {
        if other.contains_key(o.id()) {
            continue;
        }
        if base.is_some() && was.contains_key(o.id()) {
            continue; // deleted there: stays deleted
        }
        out.push(o.clone()); // (as our file wrote it, when it did not change since)
    }
    out
}

/// `theirs` with the changes `ours` made since `base` applied onto it; with no `base` a union:
/// nothing counts as deleted, an item both have is theirs. Deterministic; never reorders theirs.
/// The result has theirs' layout: what it takes from theirs unchanged is written as theirs has it.
pub fn merge(base: Option<&Canvas>, ours: &Canvas, theirs: &Canvas) -> Canvas {
    merge_keeping(base, ours, theirs, &HashSet::new())
}

/// [`merge`] that leaves the edges named by `loose` though a node of theirs is missing.
fn merge_keeping(
    base: Option<&Canvas>,
    ours: &Canvas,
    theirs: &Canvas,
    loose: &HashSet<&str>,
) -> Canvas {
    let mut out = Canvas {
        layout: theirs.layout.clone(),
        nodes: merge_items(base.map(|b| &b.nodes[..]), &ours.nodes, &theirs.nodes),
        edges: merge_items(base.map(|b| &b.edges[..]), &ours.edges, &theirs.edges),
    };
    // A node the merge may have duplicated by id (new on both sides): the first kept.
    let mut seen: HashSet<String> = HashSet::new();
    out.nodes.retain(|n| seen.insert(n.id.clone()));
    // Edges to nodes no longer there go with them.
    out.edges.retain(|e| {
        (seen.contains(&e.from_node) && seen.contains(&e.to_node)) || loose.contains(e.id.as_str())
    });
    out
}

/// `node` with what differs between `was` and `now`, field by field. Its id and origin stay.
pub fn node_with_changes(node: &Node, was: &Node, now: &Node) -> Node {
    Node::merged(was, now, node)
}

/// What was typed into a card (its words, the note or the address it shows) differs.
fn typed_differs(a: &Node, b: &Node) -> bool {
    a.text != b.text || a.label != b.label || a.url != b.url || a.file != b.file
}

/// The edges of `c` that lead to a node neither `c` nor any of `others` has: another program's (a
/// plugin's portals).
fn loose_edges<'a>(c: &'a Canvas, others: &[&Canvas]) -> HashSet<&'a str> {
    let all = others.iter().copied().chain([c]).flat_map(|c| &c.nodes);
    let nodes: HashSet<&str> = all.map(|n| n.id.as_str()).collect();
    let is_loose =
        |e: &&Edge| !nodes.contains(e.from_node.as_str()) || !nodes.contains(e.to_node.as_str());
    let loose = c.edges.iter().filter(is_loose);
    loose.map(|e| e.id.as_str()).collect()
}

/// A canvas that is open here (`ours`, made from `base`) saved into its file, which may have changed
/// since (`file`). [`merge`], and because somebody is at work in it:
///
/// * a card typed into here and deleted there comes back with what was typed;
/// * the order is ours as long as the file's is that of the base. When the file's changed, it is the
///   file's, and what it does not have and `ours` has below others (a deletion undone) goes back to
///   its place in it instead of on top;
/// * an edge that led to no node before (another program's) stays.
pub fn merge_into_file(base: &Canvas, ours: &Canvas, file: &Canvas) -> Canvas {
    let there: HashSet<&str> = file.nodes.iter().map(|n| n.id.as_str()).collect();
    let was = by_id(&base.nodes);
    let typed: HashSet<&str> = ours
        .nodes
        .iter()
        .filter(|o| !there.contains(o.id.as_str()))
        .filter(|o| was.get(o.id.as_str()).is_some_and(|b| typed_differs(b, o)))
        .map(|o| o.id.as_str())
        .collect();
    // (Not in the base, it counts as new here.)
    let trimmed = (!typed.is_empty()).then(|| {
        let mut base = base.clone();
        base.nodes.retain(|n| !typed.contains(n.id.as_str()));
        base
    });
    let mut loose = loose_edges(file, &[]);
    // (An edge whose card was deleted here goes with it.)
    loose.extend(loose_edges(ours, &[base, file]));
    let mut out = merge_keeping(Some(trimmed.as_ref().unwrap_or(base)), ours, file, &loose);
    let mut seen: HashSet<String> = HashSet::new();
    out.edges.retain(|e| seen.insert(e.id.clone()));
    put_in_order(&mut out.nodes, &base.nodes, &ours.nodes, &file.nodes);
    put_in_order(&mut out.edges, &base.edges, &ours.edges, &file.edges);
    out
}

/// The order of the items merged ([`merge_into_file`]).
fn put_in_order<T: Item>(items: &mut Vec<T>, base: &[T], ours: &[T], file: &[T]) {
    if file.iter().map(Item::id).eq(base.iter().map(Item::id)) {
        // (Of an id that is there twice the first one is kept.)
        let mut at: HashMap<&str, usize> = HashMap::with_capacity(ours.len());
        for (i, o) in ours.iter().enumerate() {
            at.entry(o.id()).or_insert(i);
        }
        items.sort_by_key(|i| at.get(i.id()).copied());
    } else {
        put_in_place(items, ours, &file.iter().map(Item::id).collect());
    }
}

/// Moves the items the file does not have (`there`: the ids it has) before the item they stand
/// before in `ours`; those with none of the file's after them stay on top.
fn put_in_place<T: Item>(items: &mut Vec<T>, ours: &[T], there: &HashSet<&str>) {
    let kept: HashSet<&str> = items.iter().map(Item::id).collect();
    // By the id of the item they go before, in our order.
    let mut before: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut next: Option<&str> = None;
    let mut seen: HashSet<&str> = HashSet::new();
    for o in ours.iter().rev() {
        if !kept.contains(o.id()) || !seen.insert(o.id()) {
            continue;
        }
        if there.contains(o.id()) {
            next = Some(o.id());
        } else if let Some(next) = next {
            before.entry(next).or_default().push(o.id());
        }
    }
    if before.is_empty() {
        return;
    }
    let moved: HashSet<&str> = before.values().flatten().copied().collect();
    let new = by_id(items);
    let mut out = Vec::with_capacity(items.len());
    for item in items.iter().filter(|i| !moved.contains(i.id())) {
        let first = before.remove(item.id()).unwrap_or_default();
        out.extend(first.iter().rev().map(|id| new[id].clone()));
        out.push(item.clone());
    }
    *items = out;
}

/// How two versions and their merge relate (the sync center's card).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MergeCounts {
    /// Nodes and edges of each version.
    pub ours: usize,
    pub theirs: usize,
    /// Items both have (by id), whatever their fields.
    pub common: usize,
    pub only_ours: usize,
    pub only_theirs: usize,
    /// Items both have with other fields.
    pub changed: usize,
    /// Items of the merge.
    pub merged: usize,
}

fn count<T: Item>(m: &mut MergeCounts, a: &[T], b: &[T]) {
    let other = by_id(b);
    for item in a {
        match other.get(item.id()) {
            Some(t) => {
                m.common += 1;
                if !item.same_as(t) {
                    m.changed += 1;
                }
            }
            None => m.only_ours += 1,
        }
    }
    let mine = by_id(a);
    m.only_theirs += b.iter().filter(|i| !mine.contains_key(i.id())).count();
}

pub fn merge_counts(ours: &Canvas, theirs: &Canvas, merged: &Canvas) -> MergeCounts {
    let mut m = MergeCounts {
        ours: ours.nodes.len() + ours.edges.len(),
        theirs: theirs.nodes.len() + theirs.edges.len(),
        merged: merged.nodes.len() + merged.edges.len(),
        ..MergeCounts::default()
    };
    count(&mut m, &ours.nodes, &theirs.nodes);
    count(&mut m, &ours.edges, &theirs.edges);
    m
}

/// Nextcloud's (and GitHub's) merge of a canvas file changed on both devices: `local` and `remote`
/// merged against `base`, written in the remote's layout. `None` — the caller keeps both versions —
/// when any of them is no canvas (broken JSON, beyond the limits).
pub fn merge_canvas_files(base: &str, local: &str, remote: &str) -> Option<String> {
    let b = read_canvas(base).ok()?;
    let l = read_canvas(local).ok()?;
    let r = read_canvas(remote).ok()?;
    let merged = merge(Some(&b), &l, &r);
    let text = write_canvas(&merged);
    // The merge must read back (it always should: a guard against writing a broken file).
    read_canvas(&text).ok()?;
    Some(text)
}
