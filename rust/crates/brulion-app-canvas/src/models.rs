//! The canvas view's lists (`canvasmodels.h` / `canvasmodels.cpp`): the cards and the edges in or
//! near the view, in z-order. Only those are projected as rows so a canvas of a thousand cards
//! keeps only the few dozen on screen.
//!
//! `CanvasEditor` calls [`CanvasNodeModel::sync`] and [`CanvasEdgeModel::sync`] after every change
//! of the canvas, the view or the selection: a card or edge that stays is changed in place
//! ([`ModelEvent::Changed`]), one that comes into view is inserted ([`ModelEvent::Inserted`]) and
//! one that leaves removed ([`ModelEvent::Removed`]); if the z-order changes among surviving rows
//! the model emits [`ModelEvent::Reset`].

use std::collections::{HashMap, HashSet};

use brulion_canvas::{
    Canvas, GROUP_LABEL_HEIGHT, Node, edge_shape, node_rect, node_style, outline_path, svg_path,
};
use brulion_qt::geom::{Point, Rect};

use crate::events::{EdgeModelEvent, EdgeRole, ModelEvent, NodeModelEvent, NodeRole};

/// What a file card shows: its kind — `"note"`, `"canvas"`, `"picture"`, `"pdf"`, `"drawing"`,
/// `"file"` (any other), `"missing"` (no such file in the notebook) — and the vault path it
/// resolves to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileKind {
    pub kind: String,
    pub path: String,
}

/// Callback that resolves a file card's vault path to its [`FileKind`].
pub type FileKindOf<'a> = &'a dyn Fn(&str) -> FileKind;

fn format_coord(v: f64) -> String {
    brulion_qt::number_f((v * 10.0).round() / 10.0, 1)
}

/// An edge's arrowheads as one SVG path (`"M x y L … Z"` per arrowhead; `""` for none).
pub fn arrows_path(start: &[Point], end: &[Point]) -> String {
    let mut out = String::new();
    for arrow in [start, end] {
        if arrow.len() != 3 {
            continue;
        }
        out.push_str("M ");
        out.push_str(&format_coord(arrow[0].x));
        out.push(' ');
        out.push_str(&format_coord(arrow[0].y));
        for p in &arrow[1..3] {
            out.push_str(" L ");
            out.push_str(&format_coord(p.x));
            out.push(' ');
            out.push_str(&format_coord(p.y));
        }
        out.push_str(" Z ");
    }
    out.trim().to_owned()
}

/// What a card shows as its title when zoomed out: a text card's first line (without Markdown's
/// heading marks), a file's name, a link's address, a group's label.
pub fn title_of(n: &Node) -> String {
    if n.is_file() {
        let name = n.file.rsplit('/').next().unwrap_or(&n.file);
        let name = brulion_qt::strip_suffix_ignoring_case(name, ".md").unwrap_or(name);
        return format!("{name}{}", n.subpath);
    }
    if n.is_link() {
        return n.url.trim().to_owned();
    }
    if n.is_group() {
        return brulion_qt::simplified(&n.label);
    }
    for line in n.text.split('\n') {
        let mut t = line.trim();
        while let Some(rest) = t.strip_prefix(['#', '-', '*', '>']) {
            t = rest.trim();
        }
        if !t.is_empty() {
            let stripped = brulion_markdown::strip_inline_markup(brulion_qt::left(t, 200));
            return brulion_qt::left(&stripped, 120).to_owned();
        }
    }
    String::new()
}

/// One visible card row in [`CanvasNodeModel`] (all QML roles as fields).
#[derive(Debug, Clone, PartialEq)]
pub struct NodeRow {
    pub id: String,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub color: String,
    pub text: String,
    pub file: String,
    pub subpath: String,
    pub url: String,
    pub label: String,
    pub background: String,
    pub background_style: String,
    /// `node_style().shape` (Advanced Canvas).
    pub shape: String,
    /// `node_style().border`.
    pub border: String,
    /// `outline_path()` of its shape and size (`""` for a rectangle).
    pub outline: String,
    /// `node_style().text_align` (`""` left; a shaped card centres it unless it says).
    pub text_align: String,
    pub selected: bool,
    pub file_kind: String,
    pub file_path: String,
    pub title: String,
    /// Index of the node in `Canvas::nodes` (z-order).
    pub order: usize,
}

/// Visible cards in z-order (`CanvasNodeModel`).
#[derive(Debug, Default)]
pub struct CanvasNodeModel {
    rows: Vec<NodeRow>,
    /// Raw nodes parallel to `rows` (with `origin` cleared) for `same_as` diffing matching C++.
    raw_nodes: Vec<Node>,
    kinds: HashMap<String, FileKind>,
    events: Vec<NodeModelEvent>,
}

impl CanvasNodeModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn rows(&self) -> &[NodeRow] {
        &self.rows
    }

    pub fn row(&self, index: usize) -> Option<&NodeRow> {
        self.rows.get(index)
    }

    /// The row index of node `id`, or `None` when not listed.
    pub fn row_of(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|r| r.id == id)
    }

    /// Clear cached file kinds so they are queried again on the next [`Self::sync`].
    pub fn forget_kinds(&mut self) {
        self.kinds.clear();
    }

    /// Drain pending model events in emission order.
    pub fn take_events(&mut self) -> Vec<NodeModelEvent> {
        std::mem::take(&mut self.events)
    }

    /// All roles and their QML names (`CanvasNodeModel::roleNames()`).
    pub const fn role_names() -> &'static [(NodeRole, &'static str)] {
        const ROLES: &[(NodeRole, &str)] = &[
            (NodeRole::NodeId, NodeRole::NodeId.name()),
            (NodeRole::Kind, NodeRole::Kind.name()),
            (NodeRole::X, NodeRole::X.name()),
            (NodeRole::Y, NodeRole::Y.name()),
            (NodeRole::Width, NodeRole::Width.name()),
            (NodeRole::Height, NodeRole::Height.name()),
            (NodeRole::Color, NodeRole::Color.name()),
            (NodeRole::Text, NodeRole::Text.name()),
            (NodeRole::File, NodeRole::File.name()),
            (NodeRole::Subpath, NodeRole::Subpath.name()),
            (NodeRole::Url, NodeRole::Url.name()),
            (NodeRole::Label, NodeRole::Label.name()),
            (NodeRole::Background, NodeRole::Background.name()),
            (NodeRole::BackgroundStyle, NodeRole::BackgroundStyle.name()),
            (NodeRole::Shape, NodeRole::Shape.name()),
            (NodeRole::Border, NodeRole::Border.name()),
            (NodeRole::Outline, NodeRole::Outline.name()),
            (NodeRole::TextAlign, NodeRole::TextAlign.name()),
            (NodeRole::Selected, NodeRole::Selected.name()),
            (NodeRole::FileKind, NodeRole::FileKind.name()),
            (NodeRole::FilePath, NodeRole::FilePath.name()),
            (NodeRole::Title, NodeRole::Title.name()),
            (NodeRole::Order, NodeRole::Order.name()),
        ];
        ROLES
    }

    /// Project the nodes of `canvas` whose rectangles intersect `area` (or that are in `selected`),
    /// in z-order, diffing against the current rows and recording model events.
    pub fn sync(
        &mut self,
        canvas: &Canvas,
        area: &Rect,
        selected: &HashSet<String>,
        kind_of: Option<FileKindOf<'_>>,
    ) {
        let mut next_rows: Vec<NodeRow> = Vec::new();
        let mut next_raw: Vec<Node> = Vec::new();

        for (i, n) in canvas.nodes.iter().enumerate() {
            let mut r = node_rect(n);
            if n.is_group() {
                r.adjust(0.0, -GROUP_LABEL_HEIGHT, 0.0, 0.0);
            }
            if !r.intersects(area) && !selected.contains(&n.id) {
                continue;
            }
            let style = node_style(n);
            let nr = node_rect(n);
            let outline = outline_path(&style.shape, nr.size());
            let mut raw = n.clone();
            raw.origin = None;
            let (file_kind, file_path) = if n.is_file() {
                let fk = self
                    .kinds
                    .entry(n.file.clone())
                    .or_insert_with(|| match kind_of {
                        Some(f) => f(&n.file),
                        None => FileKind {
                            kind: "file".into(),
                            path: n.file.clone(),
                        },
                    });
                (fk.kind.clone(), fk.path.clone())
            } else {
                (String::new(), String::new())
            };
            let row = NodeRow {
                id: n.id.clone(),
                kind: n.r#type.clone(),
                x: nr.x,
                y: nr.y,
                width: nr.w,
                height: nr.h,
                color: n.color.clone(),
                text: n.text.clone(),
                file: n.file.clone(),
                subpath: n.subpath.clone(),
                url: n.url.clone(),
                label: n.label.clone(),
                background: n.background.clone(),
                background_style: n.background_style.clone(),
                shape: style.shape,
                border: style.border,
                outline,
                text_align: style.text_align,
                selected: selected.contains(&n.id),
                file_kind,
                file_path,
                title: title_of(n),
                order: i,
            };
            next_rows.push(row);
            next_raw.push(raw);
        }

        let before = self.rows.len();

        // Remove rows no longer present, from the end so earlier indices stay valid.
        let wanted: HashSet<&str> = next_rows.iter().map(|r| r.id.as_str()).collect();
        for i in (0..self.rows.len()).rev() {
            if !wanted.contains(self.rows[i].id.as_str()) {
                self.rows.remove(i);
                self.raw_nodes.remove(i);
                self.events.push(NodeModelEvent::Model(ModelEvent::Removed {
                    first: i,
                    last: i,
                }));
            }
        }

        // Remaining rows stay in the order of `next_rows` unless z-order changed: then reset.
        let mut k = 0;
        for r in &next_rows {
            if k < self.rows.len() && self.rows[k].id == r.id {
                k += 1;
            }
        }
        if k != self.rows.len() {
            self.rows = next_rows;
            self.raw_nodes = next_raw;
            self.events.push(NodeModelEvent::Model(ModelEvent::Reset));
            if self.rows.len() != before {
                self.events.push(NodeModelEvent::CountChanged);
            }
            return;
        }

        for (i, (row, raw)) in next_rows.into_iter().zip(next_raw).enumerate() {
            if i < self.rows.len() && self.rows[i].id == row.id {
                if !same_node_row(&self.raw_nodes[i], &self.rows[i], &raw, &row) {
                    self.rows[i] = row;
                    self.raw_nodes[i] = raw;
                    self.events.push(NodeModelEvent::Model(ModelEvent::Changed {
                        first: i,
                        last: i,
                        roles: Vec::new(),
                    }));
                }
                continue;
            }
            self.rows.insert(i, row);
            self.raw_nodes.insert(i, raw);
            self.events
                .push(NodeModelEvent::Model(ModelEvent::Inserted {
                    first: i,
                    last: i,
                }));
        }

        if self.rows.len() != before {
            self.events.push(NodeModelEvent::CountChanged);
        }
    }
}

fn same_node_row(a_raw: &Node, a: &NodeRow, b_raw: &Node, b: &NodeRow) -> bool {
    a_raw.same_as(b_raw)
        && a.selected == b.selected
        && a.file_kind == b.file_kind
        && a.file_path == b.file_path
        && a.title == b.title
        && a.order == b.order
        && a.shape == b.shape
        && a.border == b.border
        && a.outline == b.outline
        && a.text_align == b.text_align
}

/// One visible edge row in [`CanvasEdgeModel`] (all QML roles as fields).
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeRow {
    pub id: String,
    pub path: String,
    pub arrows: String,
    pub color: String,
    pub label: String,
    pub label_point: Point,
    pub selected: bool,
    pub from_node: String,
    pub to_node: String,
}

/// Visible edges in canvas order (`CanvasEdgeModel`).
#[derive(Debug, Default)]
pub struct CanvasEdgeModel {
    rows: Vec<EdgeRow>,
    events: Vec<EdgeModelEvent>,
}

impl CanvasEdgeModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn rows(&self) -> &[EdgeRow] {
        &self.rows
    }

    pub fn row(&self, index: usize) -> Option<&EdgeRow> {
        self.rows.get(index)
    }

    /// The row index of edge `id`, or `None` when not listed.
    pub fn row_of(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|r| r.id == id)
    }

    /// Drain pending model events in emission order.
    pub fn take_events(&mut self) -> Vec<EdgeModelEvent> {
        std::mem::take(&mut self.events)
    }

    /// All roles and their QML names (`CanvasEdgeModel::roleNames()`).
    pub const fn role_names() -> &'static [(EdgeRole, &'static str)] {
        const ROLES: &[(EdgeRole, &str)] = &[
            (EdgeRole::EdgeId, EdgeRole::EdgeId.name()),
            (EdgeRole::Path, EdgeRole::Path.name()),
            (EdgeRole::Arrows, EdgeRole::Arrows.name()),
            (EdgeRole::Color, EdgeRole::Color.name()),
            (EdgeRole::Label, EdgeRole::Label.name()),
            (EdgeRole::LabelX, EdgeRole::LabelX.name()),
            (EdgeRole::LabelY, EdgeRole::LabelY.name()),
            (EdgeRole::Selected, EdgeRole::Selected.name()),
            (EdgeRole::FromNode, EdgeRole::FromNode.name()),
            (EdgeRole::ToNode, EdgeRole::ToNode.name()),
        ];
        ROLES
    }

    /// Project the edges of `canvas` whose curve bounds (with a 40-unit margin) intersect `area`.
    pub fn sync(&mut self, canvas: &Canvas, area: &Rect, selected: &HashSet<String>) {
        let mut next: Vec<EdgeRow> = Vec::new();
        for e in &canvas.edges {
            let s = edge_shape(canvas, e);
            if !s.valid {
                continue;
            }
            let bx = Rect::from_points(s.start, s.end)
                .normalized()
                .united(&Rect::from_points(s.c1, s.c2).normalized());
            if !bx.adjusted(-40.0, -40.0, 40.0, 40.0).intersects(area) {
                continue;
            }
            next.push(EdgeRow {
                id: e.id.clone(),
                path: svg_path(&s),
                arrows: arrows_path(&s.start_arrow, &s.end_arrow),
                color: e.color.clone(),
                label: brulion_qt::simplified(&e.label),
                label_point: s.label_point,
                selected: selected.contains(&e.id),
                from_node: e.from_node.clone(),
                to_node: e.to_node.clone(),
            });
        }

        let before = self.rows.len();

        let wanted: HashSet<&str> = next.iter().map(|r| r.id.as_str()).collect();
        for i in (0..self.rows.len()).rev() {
            if !wanted.contains(self.rows[i].id.as_str()) {
                self.rows.remove(i);
                self.events.push(EdgeModelEvent::Model(ModelEvent::Removed {
                    first: i,
                    last: i,
                }));
            }
        }

        let mut k = 0;
        for r in &next {
            if k < self.rows.len() && self.rows[k].id == r.id {
                k += 1;
            }
        }
        if k != self.rows.len() {
            self.rows = next;
            self.events.push(EdgeModelEvent::Model(ModelEvent::Reset));
        } else {
            for (i, r) in next.into_iter().enumerate() {
                if i < self.rows.len() && self.rows[i].id == r.id {
                    if self.rows[i] != r {
                        self.rows[i] = r;
                        self.events.push(EdgeModelEvent::Model(ModelEvent::Changed {
                            first: i,
                            last: i,
                            roles: Vec::new(),
                        }));
                    }
                    continue;
                }
                self.rows.insert(i, r);
                self.events
                    .push(EdgeModelEvent::Model(ModelEvent::Inserted {
                        first: i,
                        last: i,
                    }));
            }
        }

        if self.rows.len() != before {
            self.events.push(EdgeModelEvent::CountChanged);
        }
    }
}
