//! A frame of the link graph as the user sees it, for every renderer of a `GraphModel`
//! (`graphframe.h`): the camera, where each node is on screen and whether it shows, the highlighted
//! neighbourhood, the node under a point and the labels placed. Pure: no Qt Quick, no painting.

use brulion_qt::geom::{Point, Rect, Size};

use super::geometry::{LabelCandidate, place_labels};
use super::model::{GraphModel, Kind, Node};

/// The camera: `zoom` screen px per world unit, the world point (`cx`, `cy`) at the view's
/// centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub cx: f64,
    pub cy: f64,
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            cx: 0.0,
            cy: 0.0,
            zoom: 1.0,
        }
    }
}

impl Camera {
    pub fn to_screen(&self, x: f64, y: f64, size: Size) -> Point {
        Point::new(
            (x - self.cx) * self.zoom + size.width / 2.0,
            (y - self.cy) * self.zoom + size.height / 2.0,
        )
    }

    pub fn to_world(&self, s: Point, size: Size) -> Point {
        Point::new(
            (s.x - size.width / 2.0) / self.zoom + self.cx,
            (s.y - size.height / 2.0) / self.zoom + self.cy,
        )
    }
}

/// The margins and the zoom range of a fit (`top`, `bottom`: px kept clear of a toolbar and the
/// zoom buttons; 36 px at the sides); the zoom is within [`min_zoom`, min(`max_zoom`, 2.2)].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub top: f64,
    pub bottom: f64,
    pub min_zoom: f64,
    pub max_zoom: f64,
}

impl Default for Fit {
    fn default() -> Self {
        Fit {
            top: 0.0,
            bottom: 0.0,
            min_zoom: 0.05,
            max_zoom: 6.0,
        }
    }
}

/// The camera that shows `b` (the nodes' world box) whole in `size` inside the margins.
pub fn fit_camera(b: &Rect, size: Size, fit: &Fit) -> Camera {
    const MARGIN: f64 = 36.0;
    const MAX_FIT_ZOOM: f64 = 2.2;
    // Labels hang below the nodes: a little extra room at the bottom.
    let avail_w = (size.width - 2.0 * MARGIN).max(40.0);
    let avail_h = (size.height - fit.top - fit.bottom - 14.0).max(40.0);
    let z = (avail_w / b.w.max(1.0)).min(avail_h / b.h.max(1.0));
    // clamp(z, min_zoom, min(max_zoom, 2.2)), also defined for a min_zoom above 2.2.
    let zoom = fit.min_zoom.max(z.min(fit.max_zoom).min(MAX_FIT_ZOOM));
    // The free area's centre is (top - bottom) / 2 px below the view's centre.
    let c = b.center();
    Camera {
        cx: c.x,
        cy: c.y - (fit.top - fit.bottom - 14.0) / 2.0 / zoom,
        zoom,
    }
}

/// The camera zoomed to `zoom` (clamped to the fit's range) keeping the world point `world` at the
/// screen point `screen`.
pub fn zoomed_at(
    camera: &Camera,
    zoom: f64,
    world: Point,
    screen: Point,
    size: Size,
    fit: &Fit,
) -> Camera {
    let mut c = *camera;
    c.zoom = zoom.max(fit.min_zoom).min(fit.max_zoom);
    c.cx = world.x - (screen.x - size.width / 2.0) / c.zoom;
    c.cy = world.y - (screen.y - size.height / 2.0) / c.zoom;
    c
}

/// A wheel's `steps` (eighths of a degree, as Qt's angleDelta) as a zoom factor.
pub fn wheel_factor(steps: i32) -> f64 {
    1.0018f64.powf(f64::from(steps))
}

/// What a press released where it was (no drag) does: on a node with the mouse, open it
/// (selected); with a finger, select it first and open it on a second tap; on the background,
/// clear the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tap {
    Open,
    Select,
    Clear,
}

pub fn tap_of(pressed: i32, selected: i32, touch: bool) -> Tap {
    if pressed < 0 {
        return Tap::Clear;
    }
    if touch && pressed != selected {
        Tap::Select
    } else {
        Tap::Open
    }
}

/// How far a press moves before it is a drag (a finger's farther).
pub fn drag_threshold(touch: bool) -> f64 {
    if touch { 10.0 } else { 4.0 }
}

/// The slack around a disc for hits (a finger's wider).
pub fn hit_slack(touch: bool) -> f64 {
    if touch { 20.0 } else { 5.0 }
}

/// A node's colour by its kind, among a renderer's four (a page's for any other).
pub fn kind_color<'a, C>(
    kind: Kind,
    page: &'a C,
    journal: &'a C,
    tag: &'a C,
    missing: &'a C,
) -> &'a C {
    match kind {
        Kind::Journal => journal,
        Kind::Tag => tag,
        Kind::Missing => missing,
        Kind::Page => page,
    }
}

/// A node's disc radius on screen at `zoom`: never below 1.6 px.
pub fn disc_radius(node: &Node, zoom: f64) -> f64 {
    (node.radius * zoom).max(1.6)
}

/// An edge's width at `zoom`: never thinner than 1 px (the links stay visible zoomed out), at most
/// 2.
pub fn edge_width_at(zoom: f64) -> f64 {
    (zoom * 1.1).max(1.0).min(2.0)
}

/// The highlight among the first `n` nodes: the hovered, else the selected node, with its
/// neighbours; the local graph's centre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Highlight {
    /// −1 none.
    pub hl: i32,
    /// `hl` and its neighbours; empty without a highlight (nothing dimmed).
    pub hood: Vec<bool>,
    /// −1 none.
    pub focus: i32,
}

pub fn highlight_of(model: &GraphModel, n: usize, hovered: i32, selected: i32) -> Highlight {
    let mut h = Highlight {
        hl: -1,
        hood: Vec::new(),
        focus: -1,
    };
    let hl = if hovered >= 0 { hovered } else { selected };
    if hl >= 0 && (hl as usize) < n {
        h.hl = hl;
        h.hood = vec![false; n];
        h.hood[hl as usize] = true;
        for &j in &model.adjacency()[hl as usize] {
            if j < n {
                h.hood[j] = true;
            }
        }
    }
    let focus = if model.focus_path().is_empty() {
        None
    } else {
        model.index_of(model.focus_path())
    };
    h.focus = focus.filter(|&f| f < n).map_or(-1, |f| f as i32);
    h
}

/// Screen positions and visibility of the nodes, the highlight and its neighbourhood.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub n: usize,
    pub pos: Vec<Point>,
    pub visible: Vec<bool>,
    /// The hovered, else the selected node; −1 none.
    pub hl: i32,
    /// `hl` and its neighbours; empty without a highlight (nothing dimmed).
    pub hood: Vec<bool>,
    pub dimming: bool,
    /// The local graph's centre; −1 none.
    pub focus: i32,
}

pub fn frame_of(
    model: &GraphModel,
    camera: &Camera,
    size: Size,
    hovered: i32,
    selected: i32,
) -> Frame {
    let nodes = model.nodes();
    let (xs, ys) = (model.xs(), model.ys());
    let n = nodes.len().min(xs.len()).min(ys.len());
    let (w, h) = (size.width, size.height);
    let mut pos = vec![Point::default(); n];
    let mut visible = vec![false; n];
    let margin = 40.0;
    for i in 0..n {
        let p = camera.to_screen(xs[i], ys[i], size);
        pos[i] = p;
        if !p.x.is_finite() || !p.y.is_finite() {
            continue;
        }
        let r = disc_radius(&nodes[i], camera.zoom);
        visible[i] = p.x + r >= -margin
            && p.x - r <= w + margin
            && p.y + r >= -margin
            && p.y - r <= h + margin;
    }
    let lit = highlight_of(model, n, hovered, selected);
    Frame {
        n,
        pos,
        visible,
        hl: lit.hl,
        dimming: !lit.hood.is_empty(),
        hood: lit.hood,
        focus: lit.focus,
    }
}

/// The node whose disc (and `slack` px around it) holds `pos`, the nearest edge first; −1 none (or
/// the layout still settling: nothing drawn).
pub fn node_at(model: &GraphModel, camera: &Camera, size: Size, pos: Point, slack: f64) -> i32 {
    if model.settling() {
        return -1; // (nothing is drawn yet)
    }
    let nodes = model.nodes();
    let (xs, ys) = (model.xs(), model.ys());
    let mut best: i32 = -1;
    let mut best_d = 0.0;
    let n = nodes.len().min(xs.len()).min(ys.len());
    for i in 0..n {
        let s = camera.to_screen(xs[i], ys[i], size);
        let r = disc_radius(&nodes[i], camera.zoom);
        let dist = (s.x - pos.x).hypot(s.y - pos.y); // (NaN for a node not placed)
        if dist <= r + slack && (best < 0 || dist - r < best_d) {
            best = i as i32;
            best_d = dist - r;
        }
    }
    best
}

/// A label of a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedLabel {
    pub node: i32,
    pub rect: Rect,
    pub dimmed: bool,
}

/// The most labels of a frame.
pub const MAX_LABELS: usize = 260;

/// The best connected visible nodes: a few when far away, more when closer; none past a fifth of
/// the labels' zoom.
fn hubs(model: &GraphModel, f: &Frame, z: f64, label_zoom: f64) -> Vec<usize> {
    let nodes = model.nodes();
    if z < label_zoom * 0.2 {
        return Vec::new();
    }
    let mut by_degree: Vec<usize> = (0..f.n)
        .filter(|&i| f.visible[i] && nodes[i].degree > 0)
        .collect();
    let top = by_degree.len().min(if z >= label_zoom * 0.7 {
        40
    } else if z >= label_zoom * 0.45 {
        14
    } else {
        8
    });
    // (std::partial_sort is not stable; a full stable sort gives the same top for distinct
    // degrees, and ties are the C++'s unspecified order.)
    by_degree.sort_by(|&a, &b| nodes[b].degree.cmp(&nodes[a].degree));
    by_degree.truncate(top);
    by_degree
}

/// The nodes of `f` for which `wanted` holds that are visible.
fn visible_where(f: &Frame, wanted: impl Fn(usize) -> bool) -> Vec<usize> {
    (0..f.n).filter(|&i| f.visible[i] && wanted(i)).collect()
}

/// The nodes whose labels may show, unordered: see `labels_of`.
fn label_candidates(
    model: &GraphModel,
    f: &Frame,
    z: f64,
    label_zoom: f64,
    sparse: bool,
) -> Vec<usize> {
    if sparse {
        return visible_where(f, |i| i as i32 == f.hl || i as i32 == f.focus);
    }
    if z >= label_zoom {
        return visible_where(f, |_| true);
    }
    let mut candidates = visible_where(f, |i| f.dimming && f.hood[i]);
    if f.focus >= 0 && f.visible[f.focus as usize] {
        candidates.push(f.focus as usize);
    }
    candidates.extend(hubs(model, f, z, label_zoom));
    candidates
}

/// The candidates in the labels' order: the highlighted node, the local centre, the highlighted
/// neighbourhood, then by links; each once.
fn order_candidates(model: &GraphModel, f: &Frame, candidates: &mut Vec<usize>) {
    let nodes = model.nodes();
    let priority = |i: usize| {
        if i as i32 == f.hl {
            0
        } else if i as i32 == f.focus {
            1
        } else if f.dimming && f.hood[i] {
            2
        } else {
            3
        }
    };
    candidates.sort_by(|&a, &b| {
        priority(a)
            .cmp(&priority(b))
            .then(nodes[b].degree.cmp(&nodes[a].degree))
    });
    candidates.dedup();
}

/// The labels of a frame: at `label_zoom` and closer every visible node, else the highlighted
/// neighbourhood, the local centre and the best connected nodes (more of them as the camera comes
/// closer), never overlapping (except the highlighted one), at most [`MAX_LABELS`]; `sparse` (a
/// slow moving frame): the highlighted and the focused node only. `text_size(node)`: its label's
/// size. `inside` (not empty: the new look's view rect): labels moved inside it.
pub fn labels_of(
    model: &GraphModel,
    f: &Frame,
    zoom: f64,
    label_zoom: f64,
    sparse: bool,
    text_size: &dyn Fn(usize) -> Size,
    inside: &Rect,
) -> Vec<PlacedLabel> {
    if f.n == 0 || model.settling() {
        return Vec::new();
    }
    let nodes = model.nodes();
    let mut candidates = label_candidates(model, f, zoom, label_zoom, sparse);
    order_candidates(model, f, &mut candidates);
    let ordered: Vec<LabelCandidate> = candidates
        .iter()
        .map(|&i| LabelCandidate {
            node: i as i32,
            centre: f.pos[i],
            radius: disc_radius(&nodes[i], zoom),
            text: text_size(i),
            always: i as i32 == f.hl,
        })
        .collect();
    let rects = place_labels(&ordered, MAX_LABELS, inside);
    let mut out = Vec::new();
    for (k, c) in ordered.iter().enumerate() {
        let rect = rects[k];
        if !rect.is_null() {
            out.push(PlacedLabel {
                node: c.node,
                rect,
                dimmed: f.dimming && !f.hood[c.node as usize],
            });
        }
    }
    out
}
