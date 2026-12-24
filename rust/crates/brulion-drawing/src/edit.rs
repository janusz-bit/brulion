//! The edits of a drawing's elements (`drawing/edit.h`): moving, resizing, rotating, mirroring,
//! duplicating, deleting, recolouring, styling, grouping and reordering a selection, new shapes,
//! polygons and text, labels — each a pure function of the drawing (the app passes the clock,
//! random numbers and new ids in an [`EditStamp`] and measures text: [`TextMetrics`]) — and the
//! diff of two element lists the editor's undo history keeps.
//!
//! Every changed element gets version + 1, a new versionNonce and `updated`, as Excalidraw does.

use std::collections::{HashMap, HashSet};
use std::f64::consts::{PI, SQRT_2};
use std::fmt;
use std::sync::atomic::{AtomicI32, Ordering};

use crate::geom::{Point, Rect, Size, qmax, qmin};
use crate::geometry::{element_bounds, element_center, points_rect, rotate_point};
use crate::merge::merge_key;
use crate::model::*;

/// What an edit stamps on what it makes or changes.
#[derive(Default)]
pub struct EditStamp {
    /// Milliseconds since the epoch (`updated`).
    pub now: i64,
    /// A random positive number (seeds, versionNonce); unset: 1.
    pub random: Option<Box<dyn Fn() -> u32>>,
    /// A new element or group id; unset: "e" + a counter.
    pub new_id: Option<Box<dyn Fn() -> String>>,
}

impl fmt::Debug for EditStamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EditStamp")
            .field("now", &self.now)
            .field("random", &self.random.is_some())
            .field("new_id", &self.new_id.is_some())
            .finish()
    }
}

impl EditStamp {
    /// A stamp at `now` with no random numbers (1) and counted ids.
    pub fn at(now: i64) -> Self {
        EditStamp {
            now,
            ..EditStamp::default()
        }
    }
}

/// A new element id as Excalidraw makes them (nanoid: 21 characters of its URL-safe alphabet).
pub fn new_element_id() -> String {
    brulion_util::strings::random_text(
        "useandom-26T198340PX75pxJACKVERYMINDBUSHWOLF_GQZbfghjklqvwyzrict",
        21,
    )
}

/// The stamp of an edit made now with real random numbers and [`new_element_id`].
pub fn random_edit_stamp(now: i64) -> EditStamp {
    EditStamp {
        now,
        random: Some(Box::new(|| rand::random_range(1u32..2_147_483_647u32))),
        new_id: Some(Box::new(new_element_id)),
    }
}

/// How wide a line of text is in a font family and size (the app's font metrics).
pub type LineWidth = dyn Fn(&str, i32, f64) -> f64;

/// The width of a line of text in a font (the app's); unset: 0.55 × fontSize a UTF-16 unit.
#[derive(Default)]
pub struct TextMetrics {
    pub width: Option<Box<LineWidth>>,
}

impl fmt::Debug for TextMetrics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextMetrics")
            .field("width", &self.width.is_some())
            .finish()
    }
}

/// How new shapes are drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeStyle {
    pub color: String,
    pub width: f64,
    pub rounded: bool,
}

impl Default for ShapeStyle {
    fn default() -> Self {
        ShapeStyle {
            color: "#1f2430".into(),
            width: 2.0,
            rounded: true,
        }
    }
}

/// How new text is written.
#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub color: String,
    pub font_size: f64,
    pub font_family: i32,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            color: "#1f2430".into(),
            font_size: 20.0,
            font_family: 2,
        }
    }
}

/// Excalidraw's padding of a label inside its shape.
pub const LABEL_PADDING: f64 = 5.0;
/// The line height of text Brulion writes.
pub const NEW_TEXT_LINE_HEIGHT: f64 = 1.15;

pub(crate) fn random_of(s: &EditStamp) -> i32 {
    let r = s.random.as_ref().map_or(1, |f| f());
    (r % 2_147_483_647).max(1) as i32
}

fn new_id_of(s: &EditStamp) -> String {
    if let Some(f) = &s.new_id {
        return f();
    }
    static COUNTER: AtomicI32 = AtomicI32::new(0);
    format!("e{}", COUNTER.fetch_add(1, Ordering::Relaxed) + 1)
}

/// Marks `e` as changed now: without it the scene keeps the element as it was read
/// ([`crate::excalidraw::element_json`]).
pub fn stamp(e: &mut Element, s: &EditStamp) {
    e.version = if e.version < i32::MAX {
        e.version + 1
    } else {
        2
    };
    e.version_nonce = random_of(s);
    e.updated = s.now;
}

fn new_element(t: ElementType, color: &str, width: f64, s: &EditStamp) -> Element {
    let id = new_id_of(s);
    let seed = random_of(s);
    let version_nonce = random_of(s);
    Element {
        r#type: t,
        id,
        seed,
        version_nonce,
        updated: s.now,
        color: color.to_owned(),
        width,
        ..Element::default()
    }
}

fn font_size_within(size: f64) -> f64 {
    qclamp(size, 1.0, 1000.0)
}

fn centred_box(centre: Point, size: Size) -> Rect {
    Rect::from_size(
        round2p(centre - Point::new(size.width / 2.0, size.height / 2.0)),
        size,
    )
}

fn outermost_group(e: &Element) -> &str {
    e.group_ids.last().map_or("", String::as_str)
}

fn translate(e: &mut Element, delta: Point) {
    for p in &mut e.points {
        p.x = round2(p.x + delta.x);
        p.y = round2(p.y + delta.y);
    }
    e.r#box.translate(delta);
    let tl = round2p(e.r#box.top_left());
    e.r#box.move_top_left(tl);
}

fn line_width(line: &str, family: i32, size: f64, m: &TextMetrics) -> f64 {
    match &m.width {
        Some(f) => qmax(0.0, f(line, family, size)),
        None => 0.55 * size * utf16_len(line) as f64,
    }
}

fn move_end(e: &mut Element, start: bool, delta: Point) {
    let n = e.points.len();
    let tip_at = if start { 0 } else { n - 1 };
    if e.elbowed && n >= 3 {
        let corner_at = if start { 1 } else { n - 2 };
        let tip = e.points[tip_at];
        let corner = &mut e.points[corner_at];
        if (tip.y - corner.y).abs() < 1e-6 {
            corner.y = round2(corner.y + delta.y);
        } else if (tip.x - corner.x).abs() < 1e-6 {
            corner.x = round2(corner.x + delta.x);
        }
    }
    let tip = &mut e.points[tip_at];
    tip.x = round2(tip.x + delta.x);
    tip.y = round2(tip.y + delta.y);
    e.r#box = points_rect(&e.points);
}

/// The point halfway along a polyline.
fn polyline_middle(points: &[StrokePoint]) -> Point {
    if points.is_empty() {
        return Point::default();
    }
    let mut total = 0.0;
    for w in points.windows(2) {
        total += (w[1].x - w[0].x).hypot(w[1].y - w[0].y);
    }
    let mut rest = total / 2.0;
    for w in points.windows(2) {
        let (a, b) = (point_of(&w[0]), point_of(&w[1]));
        let len = (b.x - a.x).hypot(b.y - a.y);
        if len >= rest && len > 0.0 {
            return a + (b - a) * (rest / len);
        }
        rest -= len;
    }
    point_of(&points[0])
}

fn index_by_id(d: &Drawing) -> HashMap<String, usize> {
    let mut index = HashMap::with_capacity(d.strokes.len());
    for (i, e) in d.strokes.iter().enumerate() {
        if !e.id.is_empty() {
            index.insert(e.id.clone(), i);
        }
    }
    index
}

fn locked_in(d: &Drawing, index: &HashMap<String, usize>, e: &Element) -> bool {
    if e.locked {
        return true;
    }
    if e.container_id.is_empty() {
        return false;
    }
    index
        .get(&e.container_id)
        .is_some_and(|&c| d.strokes[c].locked)
}

fn with_labels(
    d: &Drawing,
    index: &HashMap<String, usize>,
    ids: &HashSet<String>,
) -> HashSet<String> {
    let mut out = HashSet::new();
    for e in &d.strokes {
        if ids.contains(&e.id) && !locked_in(d, index, e) {
            out.insert(e.id.clone());
        }
    }
    for e in &d.strokes {
        if e.r#type == ElementType::Text && !e.locked && out.contains(&e.container_id) {
            out.insert(e.id.clone());
        }
    }
    out
}

fn edit_elements(
    d: &mut Drawing,
    ids: &HashSet<String>,
    s: &EditStamp,
    wants: impl Fn(&Element) -> bool,
    edit: impl Fn(&mut Element),
) {
    let index = index_by_id(d);
    for i in 0..d.strokes.len() {
        let e = &d.strokes[i];
        if !ids.contains(&e.id) || !wants(e) || locked_in(d, &index, e) {
            continue;
        }
        edit(&mut d.strokes[i]);
        stamp(&mut d.strokes[i], s);
    }
}

fn shift_arrow_labels(
    d: &mut Drawing,
    moved: &HashSet<String>,
    shift: &HashMap<String, Point>,
    s: &EditStamp,
) {
    if shift.is_empty() {
        return;
    }
    for e in &mut d.strokes {
        if e.r#type == ElementType::Text
            && !moved.contains(&e.id)
            && let Some(&by) = shift.get(&e.container_id)
        {
            translate(e, by);
            stamp(e, s);
        }
    }
}

/// The index of the element `id` in the drawing.
pub fn index_of_element(d: &Drawing, id: &str) -> Option<usize> {
    if id.is_empty() {
        return None;
    }
    d.strokes.iter().position(|e| e.id == id)
}

/// The element is locked, or the label of a locked shape.
pub fn is_locked(d: &Drawing, e: &Element) -> bool {
    if e.locked {
        return true;
    }
    index_of_element(d, &e.container_id).is_some_and(|c| d.strokes[c].locked)
}

/// The ids a selection of `ids` really takes, in drawing order.
pub fn selection_closure(d: &Drawing, ids: &[String]) -> Vec<String> {
    let index = index_by_id(d);
    let mut groups: HashMap<&str, Vec<String>> = HashMap::new();
    let mut labels: HashMap<&str, Vec<String>> = HashMap::new();
    for e in &d.strokes {
        for g in &e.group_ids {
            groups.entry(g.as_str()).or_default().push(e.id.clone());
        }
        if e.r#type == ElementType::Text && !e.container_id.is_empty() {
            labels
                .entry(e.container_id.as_str())
                .or_default()
                .push(e.id.clone());
        }
    }
    let mut taken: HashSet<String> = HashSet::new();
    let mut queued_groups: HashSet<String> = HashSet::new();
    let mut queue: Vec<String> = ids.to_vec();
    while let Some(id) = queue.pop() {
        let Some(&i) = index.get(&id) else { continue };
        if taken.contains(&id) || locked_in(d, &index, &d.strokes[i]) {
            continue;
        }
        let e = &d.strokes[i];
        taken.insert(id);
        if let Some(last) = e.group_ids.last()
            && !queued_groups.contains(last)
        {
            queued_groups.insert(last.clone());
            queue.extend(groups.get(last.as_str()).cloned().unwrap_or_default());
        }
        queue.extend(labels.get(e.id.as_str()).cloned().unwrap_or_default());
        if !e.container_id.is_empty() {
            queue.push(e.container_id.clone());
        }
    }
    let mut out = Vec::new();
    for e in &d.strokes {
        if taken.remove(&e.id) {
            out.push(e.id.clone());
        }
    }
    out
}

/// Move the elements `ids` by `delta` (clamped so nothing leaves the coordinate limit); bound
/// arrows follow, and the labels of arrows that move.
pub fn move_elements(d: &mut Drawing, ids: &HashSet<String>, delta: Point, s: &EditStamp) {
    if !delta.x.is_finite() || !delta.y.is_finite() || (delta.x == 0.0 && delta.y == 0.0) {
        return;
    }
    let moved = with_labels(d, &index_by_id(d), ids);
    if moved.is_empty() {
        return;
    }
    let mut extent = Rect::default();
    for e in &d.strokes {
        if moved.contains(&e.id) {
            let r = if has_points(e.r#type) {
                points_rect(&e.points).adjusted(0.0, 0.0, 1e-9, 1e-9)
            } else {
                e.r#box
            };
            extent.unite(&r);
        }
    }
    let l = COORDINATE_LIMIT;
    let within = |v: f64, lo: f64, hi: f64| if lo <= hi { qclamp(v, lo, hi) } else { 0.0 };
    let delta = Point::new(
        within(delta.x, -l - extent.left(), l - extent.right()),
        within(delta.y, -l - extent.top(), l - extent.bottom()),
    );
    if delta.x == 0.0 && delta.y == 0.0 {
        return;
    }
    let mut arrow_label_shift: HashMap<String, Point> = HashMap::new();
    for e in &mut d.strokes {
        if moved.contains(&e.id) {
            translate(e, delta);
            stamp(e, s);
            continue;
        }
        if !is_linear(e.r#type) || e.locked || e.points.is_empty() {
            continue;
        }
        let start = !e.start_bound.is_empty() && moved.contains(&e.start_bound);
        let end = !e.end_bound.is_empty() && moved.contains(&e.end_bound);
        if !start && !end {
            continue;
        }
        let before = polyline_middle(&e.points);
        if start && end {
            translate(e, delta);
        } else {
            move_end(e, start, delta);
        }
        stamp(e, s);
        arrow_label_shift.insert(e.id.clone(), polyline_middle(&e.points) - before);
    }
    shift_arrow_labels(d, &moved, &arrow_label_shift, s);
}

/// Copies of `ids` above the topmost of them, moved by `offset` (new ids, seeds, groups; labels
/// copied; bindings to elements not copied dropped). The copies' ids, in drawing order.
pub fn duplicate_elements(
    d: &mut Drawing,
    ids: &[String],
    offset: Point,
    s: &EditStamp,
) -> Vec<String> {
    let mut want: HashSet<String> = ids.iter().cloned().collect();
    for e in &d.strokes {
        if e.r#type == ElementType::Text && want.contains(&e.container_id) {
            want.insert(e.id.clone());
        }
    }
    let index = index_by_id(d);
    let mut originals = Vec::new();
    let mut id_map: HashMap<String, String> = HashMap::new();
    for (i, e) in d.strokes.iter().enumerate() {
        if !want.contains(&e.id) || id_map.contains_key(&e.id) || locked_in(d, &index, e) {
            continue;
        }
        originals.push(i);
        id_map.insert(e.id.clone(), new_id_of(s));
    }
    let Some(&last) = originals.last() else {
        return Vec::new();
    };
    let mut group_map: HashMap<String, String> = HashMap::new();
    let mut out = Vec::new();
    let lookup = |m: &HashMap<String, String>, k: &str| m.get(k).cloned().unwrap_or_default();
    for (at, i) in (last + 1..).zip(originals) {
        let mut c = d.strokes[i].clone();
        c.id = lookup(&id_map, &c.id);
        c.seed = random_of(s);
        c.version_nonce = random_of(s);
        c.version = 1;
        c.updated = s.now;
        for g in &mut c.group_ids {
            if !group_map.contains_key(g) {
                group_map.insert(g.clone(), new_id_of(s));
            }
            *g = lookup(&group_map, g);
        }
        c.bound_ids.retain(|b| id_map.contains_key(b));
        for b in &mut c.bound_ids {
            *b = lookup(&id_map, b);
        }
        c.container_id = lookup(&id_map, &c.container_id);
        c.start_bound = lookup(&id_map, &c.start_bound);
        c.end_bound = lookup(&id_map, &c.end_bound);
        translate(&mut c, offset);
        c.element.remove("index");
        out.push(c.id.clone());
        d.strokes.insert(at, c);
    }
    out
}

/// Remove the elements `ids`, their labels and every reference to them.
pub fn delete_elements(d: &mut Drawing, ids: &HashSet<String>, s: &EditStamp) {
    let index = index_by_id(d);
    let mut gone: HashSet<String> = HashSet::new();
    for e in &d.strokes {
        if ids.contains(&e.id) && !locked_in(d, &index, e) {
            gone.insert(e.id.clone());
        }
    }
    for e in &d.strokes {
        if e.r#type == ElementType::Text && gone.contains(&e.container_id) {
            gone.insert(e.id.clone());
        }
    }
    if gone.is_empty() {
        return;
    }
    d.strokes.retain(|e| !gone.contains(&e.id));
    for e in &mut d.strokes {
        let before = e.bound_ids.len();
        e.bound_ids.retain(|b| !gone.contains(b));
        let mut touched = e.bound_ids.len() != before;
        for bound in [&mut e.start_bound, &mut e.end_bound] {
            if !bound.is_empty() && gone.contains(bound.as_str()) {
                bound.clear();
                touched = true;
            }
        }
        if touched {
            stamp(e, s);
        }
    }
}

/// The colour of the elements `ids`.
pub fn recolor_elements(d: &mut Drawing, ids: &HashSet<String>, color: &str, s: &EditStamp) {
    edit_elements(
        d,
        ids,
        s,
        |e| e.color != color,
        |e| e.color = color.to_owned(),
    );
}

/// How [`reorder_elements`] moves a selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reorder {
    Forward,
    Backward,
    ToFront,
    ToBack,
}

/// Move the elements `ids` one step up or down, or to the top or the bottom.
pub fn reorder_elements(d: &mut Drawing, ids: &HashSet<String>, how: Reorder, s: &EditStamp) {
    let mut units: Vec<Vec<usize>> = Vec::new();
    let mut unit_of: HashMap<String, usize> = HashMap::new();
    for (i, e) in d.strokes.iter().enumerate() {
        if e.r#type == ElementType::Text
            && !e.container_id.is_empty()
            && let Some(&u) = unit_of.get(&e.container_id)
        {
            units[u].push(i);
            unit_of.insert(e.id.clone(), u);
            continue;
        }
        unit_of.insert(e.id.clone(), units.len());
        units.push(vec![i]);
    }
    let mut blocks: Vec<Vec<usize>> = Vec::new();
    let mut last_group = String::new();
    for unit in &units {
        let g = outermost_group(&d.strokes[unit[0]]).to_owned();
        if !g.is_empty() && g == last_group && !blocks.is_empty() {
            blocks.last_mut().expect("a block").extend(unit);
        } else {
            blocks.push(unit.clone());
        }
        last_group = g;
    }
    let index = index_by_id(d);
    let locked = |i: usize| locked_in(d, &index, &d.strokes[i]);
    let picked = |i: usize| ids.contains(&d.strokes[i].id) && !locked(i);
    let mut fixed = 0;
    while fixed < blocks.len() && blocks[fixed].iter().all(|&i| locked(i)) {
        fixed += 1;
    }
    let selected: Vec<bool> = (0..blocks.len())
        .map(|b| b >= fixed && blocks[b].iter().any(|&i| picked(i)))
        .collect();
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    match how {
        Reorder::ToFront | Reorder::ToBack => {
            let first = how == Reorder::ToBack;
            let (a, b): (Vec<usize>, Vec<usize>) =
                order[fixed..].iter().partition(|&&b| selected[b] == first);
            order.truncate(fixed);
            order.extend(a);
            order.extend(b);
        }
        Reorder::Forward => {
            let mut k = blocks.len() as isize - 2;
            while k >= fixed as isize {
                let ku = k as usize;
                if selected[order[ku]] && !selected[order[ku + 1]] {
                    order.swap(ku, ku + 1);
                }
                k -= 1;
            }
        }
        Reorder::Backward => {
            for k in fixed + 1..blocks.len() {
                if selected[order[k]] && !selected[order[k - 1]] {
                    order.swap(k, k - 1);
                }
            }
        }
    }
    let flat: Vec<usize> = order
        .iter()
        .flat_map(|&b| blocks[b].iter().copied())
        .collect();
    if flat.windows(2).all(|w| w[0] <= w[1]) {
        return;
    }
    let mut out = Vec::with_capacity(d.strokes.len());
    for &i in &flat {
        let mut e = d.strokes[i].clone();
        if picked(i) {
            stamp(&mut e, s);
        }
        out.push(e);
    }
    d.strokes = out;
}

/// A new rectangle, ellipse, diamond, line or arrow dragged from `from` to `to`.
pub fn new_shape(
    t: ElementType,
    from: Point,
    to: Point,
    constrain: bool,
    st: &ShapeStyle,
    s: &EditStamp,
) -> Element {
    let mut e = new_element(t, &st.color, st.width, s);
    let from = round2p(from);
    let v = to - from;
    let mut end = to;
    if constrain && is_linear(t) {
        let step = PI / 12.0;
        let angle = (v.y.atan2(v.x) / step).round() * step;
        end = from + Point::new(angle.cos(), angle.sin()) * v.x.hypot(v.y);
    } else if constrain {
        let side = qmax(v.x.abs(), v.y.abs());
        end = from
            + Point::new(
                if v.x < 0.0 { -side } else { side },
                if v.y < 0.0 { -side } else { side },
            );
    }
    end = round2p(Point::new(
        qclamp(end.x, -COORDINATE_LIMIT, COORDINATE_LIMIT),
        qclamp(end.y, -COORDINATE_LIMIT, COORDINATE_LIMIT),
    ));
    if !is_linear(t) {
        e.r#box = Rect::from_points(from, end).normalized();
        e.roundness = if t == ElementType::Rectangle && st.rounded {
            3
        } else {
            0
        };
        return e;
    }
    e.points = vec![
        StrokePoint {
            x: from.x,
            y: from.y,
            pressure: 0.5,
        },
        StrokePoint {
            x: end.x,
            y: end.y,
            pressure: 0.5,
        },
    ];
    e.r#box = points_rect(&e.points);
    e.roundness = 2;
    if t == ElementType::Arrow {
        e.end_arrowhead = Arrowhead::Arrow;
    }
    e
}

/// The closed shapes beyond a rectangle, an ellipse and a diamond (each a closed line).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolygonKind {
    Triangle,
    RightTriangle,
    Parallelogram,
    Trapezoid,
    Pentagon,
    Hexagon,
    Star,
    BlockArrow,
    Callout,
    Heart,
    Cloud,
}

fn span_unit_square(mut corners: Vec<Point>) -> Vec<Point> {
    let mut left = corners[0].x;
    let mut right = corners[0].x;
    let mut top = corners[0].y;
    let mut bottom = corners[0].y;
    for p in &corners {
        if p.x < left {
            left = p.x;
        }
        if !(p.x < right) {
            right = p.x;
        }
        if p.y < top {
            top = p.y;
        }
        if !(p.y < bottom) {
            bottom = p.y;
        }
    }
    for p in &mut corners {
        *p = Point::new((p.x - left) / (right - left), (p.y - top) / (bottom - top));
    }
    corners
}

fn ring_corners(count: i32, inner: f64) -> Vec<Point> {
    let out = (0..count)
        .map(|i| {
            let r = if i % 2 == 1 { inner } else { 1.0 };
            let a = -PI / 2.0 + 2.0 * PI * f64::from(i) / f64::from(count);
            Point::new(r * a.cos(), r * a.sin())
        })
        .collect();
    span_unit_square(out)
}

fn heart_corners() -> Vec<Point> {
    const COUNT: i32 = 48;
    let out = (0..COUNT)
        .map(|i| {
            let t = 2.0 * PI * f64::from(i) / f64::from(COUNT);
            let s = t.sin();
            Point::new(
                16.0 * s * s * s,
                -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos()),
            )
        })
        .collect();
    span_unit_square(out)
}

fn cloud_corners() -> Vec<Point> {
    const CIRCLES: [[f64; 3]; 4] = [
        [0.22, 0.62, 0.18],
        [0.42, 0.40, 0.24],
        [0.68, 0.46, 0.19],
        [0.82, 0.64, 0.16],
    ];
    let centre = Point::new(0.5, 0.6);
    let base = Rect::new(0.22, 0.5, 0.6, 0.3);
    const COUNT: i32 = 96;
    let mut out = Vec::new();
    for i in 0..COUNT {
        let a = 2.0 * PI * f64::from(i) / f64::from(COUNT);
        let dir = Point::new(a.cos(), a.sin());
        let mut reach: f64 = 0.0;
        for c in &CIRCLES {
            let to = Point::new(c[0], c[1]) - centre;
            let along = to.dot(dir);
            let disc = along * along - to.dot(to) + c[2] * c[2];
            if disc >= 0.0 {
                reach = qmax(reach, along + disc.sqrt());
            }
        }
        let tx = if dir.x > 0.0 {
            (base.right() - centre.x) / dir.x
        } else if dir.x < 0.0 {
            (base.left() - centre.x) / dir.x
        } else {
            1e9
        };
        let ty = if dir.y > 0.0 {
            (base.bottom() - centre.y) / dir.y
        } else if dir.y < 0.0 {
            (base.top() - centre.y) / dir.y
        } else {
            1e9
        };
        reach = qmax(reach, qmin(tx, ty));
        out.push(centre + dir * reach);
    }
    span_unit_square(out)
}

/// The kind a drawing tool's name stands for.
pub fn polygon_kind_from_name(name: &str) -> Option<PolygonKind> {
    use PolygonKind::*;
    Some(match name {
        "triangle" => Triangle,
        "rightTriangle" => RightTriangle,
        "parallelogram" => Parallelogram,
        "trapezoid" => Trapezoid,
        "pentagon" => Pentagon,
        "hexagon" => Hexagon,
        "star" => Star,
        "blockArrow" => BlockArrow,
        "callout" => Callout,
        "heart" => Heart,
        "cloud" => Cloud,
        _ => return None,
    })
}

fn pts(list: &[(f64, f64)]) -> Vec<Point> {
    list.iter().map(|&(x, y)| Point::new(x, y)).collect()
}

/// The kind's corners in a unit square, spanning all of it (without the closing point).
pub fn polygon_template(kind: PolygonKind) -> Vec<Point> {
    match kind {
        PolygonKind::Triangle => pts(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        PolygonKind::RightTriangle => pts(&[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        PolygonKind::Parallelogram => pts(&[(0.25, 0.0), (1.0, 0.0), (0.75, 1.0), (0.0, 1.0)]),
        PolygonKind::Trapezoid => pts(&[(0.25, 0.0), (0.75, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        PolygonKind::Pentagon => ring_corners(5, 1.0),
        PolygonKind::Hexagon => pts(&[
            (0.25, 0.0),
            (0.75, 0.0),
            (1.0, 0.5),
            (0.75, 1.0),
            (0.25, 1.0),
            (0.0, 0.5),
        ]),
        PolygonKind::Star => ring_corners(10, 0.382),
        PolygonKind::BlockArrow => pts(&[
            (0.0, 0.3),
            (0.6, 0.3),
            (0.6, 0.0),
            (1.0, 0.5),
            (0.6, 1.0),
            (0.6, 0.7),
            (0.0, 0.7),
        ]),
        PolygonKind::Callout => pts(&[
            (0.0, 0.0),
            (1.0, 0.0),
            (1.0, 0.75),
            (0.45, 0.75),
            (0.25, 1.0),
            (0.25, 0.75),
            (0.0, 0.75),
        ]),
        PolygonKind::Heart => heart_corners(),
        PolygonKind::Cloud => cloud_corners(),
    }
}

/// A new polygon filling the box dragged from `from` to `to`.
pub fn new_polygon(
    kind: PolygonKind,
    from: Point,
    to: Point,
    constrain: bool,
    st: &ShapeStyle,
    s: &EditStamp,
) -> Element {
    let mut e = new_shape(ElementType::Rectangle, from, to, constrain, st, s);
    let r = e.r#box;
    e.r#type = ElementType::Line;
    e.roundness = 0;
    e.polygon = true;
    for c in polygon_template(kind) {
        e.points.push(StrokePoint {
            x: round2(r.x + c.x * r.w),
            y: round2(r.y + c.y * r.h),
            pressure: 0.5,
        });
    }
    let first = e.points[0];
    e.points.push(first);
    e.r#box = points_rect(&e.points);
    e
}

fn without_cr(text: &str) -> String {
    text.chars().filter(|&c| c != '\r').collect()
}

/// The size of a text's box: its widest line, its lines × fontSize × lineHeight.
pub fn measure_text(
    text: &str,
    font_family: i32,
    font_size: f64,
    line_height: f64,
    m: &TextMetrics,
) -> Size {
    let text = without_cr(text);
    let mut w: f64 = 0.0;
    let mut count = 0usize;
    for line in text.split('\n') {
        w = qmax(w, line_width(line, font_family, font_size, m));
        count += 1;
    }
    Size::new(round2(w), round2(count as f64 * font_size * line_height))
}

/// `text` wrapped to lines no wider than `max_width` (at spaces; a longer word at characters).
pub fn wrap_text(
    text: &str,
    max_width: f64,
    font_family: i32,
    font_size: f64,
    m: &TextMetrics,
) -> String {
    if !(max_width > 0.0) {
        return text.to_owned();
    }
    let fits = |line: &str| line_width(line, font_family, font_size, m) <= max_width;
    let mut out: Vec<String> = Vec::new();
    for paragraph in without_cr(text).split('\n') {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if fits(&candidate) {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            if fits(word) {
                line = word.to_owned();
                continue;
            }
            let mut chunk = String::new();
            for ch in word.chars() {
                let mut next = chunk.clone();
                next.push(ch);
                if !chunk.is_empty() && !fits(&next) {
                    out.push(std::mem::replace(&mut chunk, ch.to_string()));
                } else {
                    chunk = next;
                }
            }
            line = chunk;
        }
        out.push(line);
    }
    out.join("\n")
}

/// A new text at `top_left`, its box measured.
pub fn new_text(
    top_left: Point,
    text: &str,
    st: &TextStyle,
    m: &TextMetrics,
    s: &EditStamp,
) -> Element {
    let mut e = new_element(ElementType::Text, &st.color, 2.0, s);
    e.font_size = font_size_within(st.font_size);
    e.font_family = st.font_family;
    e.line_height = NEW_TEXT_LINE_HEIGHT;
    e.text = without_cr(text);
    e.original_text = e.text.clone();
    e.r#box = Rect::from_size(
        round2p(top_left),
        measure_text(&e.text, e.font_family, e.font_size, e.line_height, m),
    );
    e
}

/// The text an editor offers for the Text element `e`.
pub fn editable_text(e: &Element) -> String {
    if (e.container_id.is_empty() && e.auto_resize) || e.original_text.is_empty() {
        e.text.clone()
    } else {
        e.original_text.clone()
    }
}

fn label_max(t: ElementType, dimension: f64) -> f64 {
    match t {
        ElementType::Ellipse => js_round(dimension / 2.0 * SQRT_2) - 2.0 * LABEL_PADDING,
        ElementType::Diamond => js_round(dimension / 2.0) - 2.0 * LABEL_PADDING,
        _ => dimension - 2.0 * LABEL_PADDING,
    }
}

fn container_dimension(t: ElementType, dimension: f64) -> f64 {
    let dimension = dimension.ceil();
    let padding = 2.0 * LABEL_PADDING;
    match t {
        ElementType::Ellipse => js_round((dimension + padding) / SQRT_2 * 2.0),
        ElementType::Diamond => 2.0 * (dimension + padding),
        _ => dimension + padding,
    }
}

const POLYGON_LABEL_BAND: f64 = 0.4;

fn chords(points: &[StrokePoint], y: f64) -> Vec<(f64, f64)> {
    let n = points.len();
    let mut xs = Vec::new();
    for i in 0..n {
        let a = &points[i];
        let b = &points[(i + 1) % n];
        if (a.y <= y && b.y > y) || (b.y <= y && a.y > y) {
            xs.push(a.x + (y - a.y) * (b.x - a.x) / (b.y - a.y));
        }
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    xs.as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect()
}

#[derive(Debug, Clone, Copy, Default)]
struct LabelRoom {
    centre: Point,
    width: f64,
    height: f64,
}

fn polygon_room(e: &Element) -> LabelRoom {
    let r = points_rect(&e.points);
    let mut room = LabelRoom {
        centre: r.center(),
        width: r.w,
        height: r.h,
    };
    if !(r.h > 0.0) || !(r.w > 0.0) {
        return room;
    }
    let half = POLYGON_LABEL_BAND / 2.0 * r.h;
    let mut best = -1.0;
    for k in 0..=20i32 {
        let step = (k + 1) / 2 * if k % 2 == 1 { 1 } else { -1 };
        let y = r.top() + (0.5 + 0.02 * f64::from(step)) * r.h;
        for (left, right) in chords(&e.points, y) {
            let (mut lo, mut hi) = (left, right);
            for edge in [y - half, y + half] {
                let (mut best_lo, mut best_hi) = (0.0, -1.0);
                for (a, b) in chords(&e.points, edge) {
                    let l = qmax(a, lo);
                    let h = qmin(b, hi);
                    if h - l > best_hi - best_lo {
                        best_lo = l;
                        best_hi = h;
                    }
                }
                lo = best_lo;
                hi = best_hi;
            }
            if hi - lo > best + 1e-6 * r.w {
                best = hi - lo;
                room.centre = Point::new((lo + hi) / 2.0, y);
            }
        }
    }
    if best <= 0.0 {
        return room;
    }
    room.width = best;
    room.height = 2.0 * half;
    room
}

fn grow_shape(shape: &mut Element, size: Size) -> bool {
    let higher = size.height > label_max(shape.r#type, shape.r#box.h);
    let wider = size.width > label_max(shape.r#type, shape.r#box.w);
    if higher {
        shape.r#box.h = container_dimension(shape.r#type, size.height);
    }
    if wider {
        shape.r#box.w = container_dimension(shape.r#type, size.width);
    }
    higher || wider
}

fn grow_polygon(polygon: &mut Element, room: &LabelRoom, size: Size) -> bool {
    let stretch = |need: f64, has: f64| {
        if need > has - 2.0 * LABEL_PADDING && has > 0.0 {
            (need.ceil() + 2.0 * LABEL_PADDING) / has
        } else {
            1.0
        }
    };
    let sx = stretch(size.width, room.width);
    let sy = stretch(size.height, room.height);
    if sx <= 1.0 && sy <= 1.0 {
        return false;
    }
    let r = points_rect(&polygon.points);
    for p in &mut polygon.points {
        p.x = round2(r.left() + (p.x - r.left()) * sx);
        p.y = round2(r.top() + (p.y - r.top()) * sy);
    }
    polygon.r#box = points_rect(&polygon.points);
    true
}

/// The Text element at `i` given the text `typed`: measured, wrapped, placed — its label's shape
/// grown to hold it — and stamped.
fn layout_text(d: &mut Drawing, i: usize, typed: &str, m: &TextMetrics, s: &EditStamp) {
    let mut e = d.strokes[i].clone();
    e.original_text = typed.to_owned();
    let c = index_of_element(d, &e.container_id);
    if let Some(c) = c.filter(|&c| holds_label(&d.strokes[c])) {
        let container = &mut d.strokes[c];
        let polygon = is_linear(container.r#type);
        let room = if polygon {
            polygon_room(container)
        } else {
            LabelRoom::default()
        };
        let max_width = if polygon {
            room.width - 2.0 * LABEL_PADDING
        } else {
            label_max_width(container)
        };
        e.text = wrap_text(typed, max_width, e.font_family, e.font_size, m);
        let size = measure_text(&e.text, e.font_family, e.font_size, e.line_height, m);
        let grown = if polygon {
            grow_polygon(container, &room, size)
        } else {
            grow_shape(container, size)
        };
        if grown {
            stamp(container, s);
        }
        e.r#box = centred_box(label_center(container), size);
        e.angle = container.angle;
        e.text_align = TextAlign::Center;
        e.vertical_align = VerticalAlign::Middle;
    } else if let Some(c) = c.filter(|&c| is_linear(d.strokes[c].r#type)) {
        e.text = typed.to_owned();
        e.r#box = centred_box(
            polyline_middle(&d.strokes[c].points),
            measure_text(&e.text, e.font_family, e.font_size, e.line_height, m),
        );
    } else if e.auto_resize {
        e.text = typed.to_owned();
        e.r#box.set_size(measure_text(
            &e.text,
            e.font_family,
            e.font_size,
            e.line_height,
            m,
        ));
    } else {
        e.text = wrap_text(typed, e.r#box.w, e.font_family, e.font_size, m);
        e.r#box.h = measure_text(&e.text, e.font_family, e.font_size, e.line_height, m).height;
    }
    stamp(&mut e, s);
    d.strokes[i] = e;
}

/// The element holds a label inside it: a rectangle, an ellipse, a diamond or a polygon.
pub fn holds_label(e: &Element) -> bool {
    is_shape(e.r#type) || (e.r#type == ElementType::Line && e.polygon && e.points.len() >= 4)
}

/// The width a label wraps at in the element `container`.
pub fn label_max_width(container: &Element) -> f64 {
    if is_linear(container.r#type) {
        return if holds_label(container) {
            polygon_room(container).width - 2.0 * LABEL_PADDING
        } else {
            0.0
        };
    }
    label_max(container.r#type, container.r#box.w)
}

/// Where the middle of a label in `container` lies (the container's rotation applied).
pub fn label_center(container: &Element) -> Point {
    if !is_linear(container.r#type) {
        return container.r#box.center();
    }
    let at = if holds_label(container) {
        polygon_room(container).centre
    } else {
        polyline_middle(&container.points)
    };
    rotate_point(at, element_center(container), container.angle)
}

/// The text of the Text element `id` replaced (see the C++ header).
pub fn set_text(d: &mut Drawing, id: &str, text: &str, m: &TextMetrics, s: &EditStamp) {
    let Some(i) = index_of_element(d, id) else {
        return;
    };
    if d.strokes[i].r#type != ElementType::Text || is_locked(d, &d.strokes[i]) {
        return;
    }
    let typed = without_cr(text);
    if typed == without_cr(&editable_text(&d.strokes[i])) {
        return;
    }
    if qt_trimmed(&typed).is_empty() {
        delete_elements(d, &HashSet::from([id.to_owned()]), s);
        return;
    }
    layout_text(d, i, &typed, m, s);
}

/// A label `text` for the shape, polygon or arrow `container_id`, right after it. The new
/// text's id ("" when there is no such shape or the text is empty).
pub fn add_label(
    d: &mut Drawing,
    container_id: &str,
    text: &str,
    st: &TextStyle,
    m: &TextMetrics,
    s: &EditStamp,
) -> String {
    let Some(c) = index_of_element(d, container_id) else {
        return String::new();
    };
    if qt_trimmed(text).is_empty() {
        return String::new();
    }
    let t = d.strokes[c].r#type;
    if (!is_shape(t) && !is_linear(t)) || is_locked(d, &d.strokes[c]) {
        return String::new();
    }
    if d.strokes
        .iter()
        .any(|t| t.r#type == ElementType::Text && t.container_id == container_id)
    {
        return String::new();
    }
    let mut t = new_text(d.strokes[c].r#box.top_left(), text, st, m, s);
    t.container_id = container_id.to_owned();
    t.text_align = TextAlign::Center;
    t.vertical_align = VerticalAlign::Middle;
    let container = &mut d.strokes[c];
    container.bound_ids.push(t.id.clone());
    stamp(container, s);
    let id = t.id.clone();
    let typed = t.text.clone();
    d.strokes.insert(c + 1, t);
    layout_text(d, c + 1, &typed, m, s);
    id
}

/// How a transformation carries one element.
struct Placement<'a> {
    map: &'a dyn Fn(Point) -> Point,
    turn: f64,
    mirror_x: bool,
    mirror_y: bool,
    scale_x: f64,
    scale_y: f64,
    font_scale: f64,
    layout_labels: bool,
}

impl<'a> Placement<'a> {
    fn new(map: &'a dyn Fn(Point) -> Point) -> Self {
        Placement {
            map,
            turn: 0.0,
            mirror_x: false,
            mirror_y: false,
            scale_x: 1.0,
            scale_y: 1.0,
            font_scale: 1.0,
            layout_labels: false,
        }
    }
}

fn normalized_angle(angle: f64) -> f64 {
    let full = 2.0 * PI;
    let mut a = angle % full;
    if a < 0.0 {
        a += full;
    }
    if a.abs() < 1e-9 || (a - full).abs() < 1e-9 {
        0.0
    } else {
        a
    }
}

fn place(e: &mut Element, p: &Placement) {
    let centre = element_center(e);
    let to = (p.map)(centre);
    let text = e.r#type == ElementType::Text;
    let sx = if text {
        p.font_scale
    } else if p.mirror_x {
        -p.scale_x
    } else {
        p.scale_x
    };
    let sy = if text {
        p.font_scale
    } else if p.mirror_y {
        -p.scale_y
    } else {
        p.scale_y
    };
    if has_points(e.r#type) {
        for point in &mut e.points {
            point.x = round2(to.x + (point.x - centre.x) * sx);
            point.y = round2(to.y + (point.y - centre.y) * sy);
        }
        e.r#box = points_rect(&e.points);
    } else {
        e.r#box = centred_box(
            to,
            Size::new(round2(e.r#box.w * sx.abs()), round2(e.r#box.h * sy.abs())),
        );
    }
    if text {
        e.font_size = font_size_within(round2(e.font_size * p.font_scale));
    }
    if e.r#type == ElementType::Image {
        e.flip_x = e.flip_x != p.mirror_x;
        e.flip_y = e.flip_y != p.mirror_y;
    }
    if !e.elbowed {
        e.angle = normalized_angle(if p.mirror_x != p.mirror_y {
            -e.angle
        } else {
            e.angle + p.turn
        });
    }
}

fn within_limit(e: &Element) -> bool {
    let r = if has_points(e.r#type) {
        points_rect(&e.points).adjusted(0.0, 0.0, 1e-9, 1e-9)
    } else {
        e.r#box
    };
    let l = COORDINATE_LIMIT;
    r.left().is_finite()
        && r.top().is_finite()
        && r.right().is_finite()
        && r.bottom().is_finite()
        && r.left() >= -l
        && r.right() <= l
        && r.top() >= -l
        && r.bottom() <= l
}

fn transform_elements(
    d: &mut Drawing,
    ids: &HashSet<String>,
    p: &Placement,
    m: &TextMetrics,
    s: &EditStamp,
) {
    let index = index_by_id(d);
    let moved = with_labels(d, &index, ids);
    if moved.is_empty() {
        return;
    }
    let before = d.strokes.clone();
    let label_of_moved =
        |e: &Element| e.r#type == ElementType::Text && moved.contains(&e.container_id);
    for e in &mut d.strokes {
        if moved.contains(&e.id) && !label_of_moved(e) {
            place(e, p);
            stamp(e, s);
        }
    }
    for i in 0..d.strokes.len() {
        if !moved.contains(&d.strokes[i].id) || !label_of_moved(&d.strokes[i]) {
            continue;
        }
        let Some(&c) = index.get(&d.strokes[i].container_id) else {
            continue;
        };
        let container = d.strokes[c].clone();
        if is_linear(container.r#type) && !holds_label(&container) {
            let label = &mut d.strokes[i];
            let size = Size::new(
                round2(label.r#box.w * p.font_scale),
                round2(label.r#box.h * p.font_scale),
            );
            label.font_size = font_size_within(round2(label.font_size * p.font_scale));
            label.r#box = centred_box(label_center(&container), size);
            stamp(label, s);
        } else if p.layout_labels {
            let label = &mut d.strokes[i];
            label.font_size = font_size_within(round2(label.font_size * p.font_scale));
            let typed = editable_text(label);
            layout_text(d, i, &typed, m, s);
        } else {
            let label = &mut d.strokes[i];
            place(label, p);
            stamp(label, s);
        }
    }
    let mut label_shift: HashMap<String, Point> = HashMap::new();
    for e in &mut d.strokes {
        if moved.contains(&e.id) || !is_linear(e.r#type) || e.locked || e.points.len() < 2 {
            continue;
        }
        let start = !e.start_bound.is_empty() && moved.contains(&e.start_bound);
        let end = !e.end_bound.is_empty() && moved.contains(&e.end_bound);
        if !start && !end {
            continue;
        }
        let middle = polyline_middle(&e.points);
        if start && end && !e.elbowed {
            for point in &mut e.points {
                let to = round2p((p.map)(point_of(point)));
                point.x = to.x;
                point.y = to.y;
            }
            e.r#box = points_rect(&e.points);
        } else if start && end {
            let c = element_center(e);
            translate(e, (p.map)(c) - c);
        } else {
            let tip = point_of(if start {
                &e.points[0]
            } else {
                &e.points[e.points.len() - 1]
            });
            move_end(e, start, (p.map)(tip) - tip);
        }
        stamp(e, s);
        label_shift.insert(e.id.clone(), polyline_middle(&e.points) - middle);
    }
    shift_arrow_labels(d, &moved, &label_shift, s);
    if !d.strokes.iter().all(within_limit) {
        d.strokes = before;
    }
}

/// A handle of a selection's frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

/// The frame `from` with `handle` dragged by `delta` (see the C++ header).
pub fn resized_frame(
    from: &Rect,
    handle: Handle,
    delta: Point,
    proportional: bool,
    min_size: f64,
) -> Rect {
    use Handle::*;
    let west = matches!(handle, TopLeft | Left | BottomLeft);
    let east = matches!(handle, TopRight | Right | BottomRight);
    let north = matches!(handle, TopLeft | Top | TopRight);
    let south = matches!(handle, BottomLeft | Bottom | BottomRight);
    let (w0, h0) = (from.w, from.h);
    let (mut w, mut h) = (w0, h0);
    if w0 > 0.0 && (west || east) {
        w = qmax(min_size, if west { w0 - delta.x } else { w0 + delta.x });
    }
    if h0 > 0.0 && (north || south) {
        h = qmax(min_size, if north { h0 - delta.y } else { h0 + delta.y });
    }
    if proportional {
        let mut scale = 1.0;
        let horizontal = (west || east) && w0 > 0.0;
        let vertical = (north || south) && h0 > 0.0;
        if horizontal && vertical {
            scale = qmax(w / w0, h / h0);
        } else if horizontal {
            scale = w / w0;
        } else if vertical {
            scale = h / h0;
        }
        let shorter = if w0 > 0.0 && h0 > 0.0 {
            qmin(w0, h0)
        } else {
            qmax(w0, h0)
        };
        if shorter > 0.0 {
            scale = qmax(scale, min_size / shorter);
        }
        w = w0 * scale;
        h = h0 * scale;
    }
    let left = if west {
        from.right() - w
    } else if east {
        from.left()
    } else {
        from.center().x - w / 2.0
    };
    let top = if north {
        from.bottom() - h
    } else if south {
        from.top()
    } else {
        from.center().y - h / 2.0
    };
    Rect::new(left, top, w, h)
}

/// Scale the elements `ids` from the frame `from` to `to`, both turned by `angle` about
/// `from`'s centre (see the C++ header).
pub fn resize_elements(
    d: &mut Drawing,
    ids: &HashSet<String>,
    from: &Rect,
    to: &Rect,
    angle: f64,
    m: &TextMetrics,
    s: &EditStamp,
) {
    let finite =
        |r: &Rect| r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite();
    if !finite(from)
        || !finite(to)
        || !angle.is_finite()
        || from.w < 0.0
        || from.h < 0.0
        || to.w < 0.0
        || to.h < 0.0
        || from == to
    {
        return;
    }
    let sx = if from.w > 0.0 { to.w / from.w } else { 1.0 };
    let sy = if from.h > 0.0 { to.h / from.h } else { 1.0 };
    if !(sx > 0.0) || !(sy > 0.0) {
        return;
    }
    let pivot = from.center();
    let (from, to) = (*from, *to);
    let map = move |point: Point| {
        let local = rotate_point(point, pivot, -angle);
        let scaled = Point::new(
            to.left() + (local.x - from.left()) * sx,
            to.top() + (local.y - from.top()) * sy,
        );
        rotate_point(scaled, pivot, angle)
    };
    let mut p = Placement::new(&map);
    p.scale_x = sx;
    p.scale_y = sy;
    p.font_scale = if (sx - sy).abs() < 1e-6 { sx } else { 1.0 };
    p.layout_labels = true;
    transform_elements(d, ids, &p, m, s);
}

/// Turn the elements `ids` by `angle` radians (clockwise) about `pivot`.
pub fn rotate_elements(
    d: &mut Drawing,
    ids: &HashSet<String>,
    pivot: Point,
    angle: f64,
    s: &EditStamp,
) {
    if !angle.is_finite()
        || !pivot.x.is_finite()
        || !pivot.y.is_finite()
        || normalized_angle(angle) == 0.0
    {
        return;
    }
    let map = move |point: Point| rotate_point(point, pivot, angle);
    let mut p = Placement::new(&map);
    p.turn = angle;
    transform_elements(d, ids, &p, &TextMetrics::default(), s);
}

/// Which way [`flip_elements`] mirrors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flip {
    Horizontal,
    Vertical,
}

/// Mirror the elements `ids` about the vertical (Horizontal) or horizontal (Vertical) line
/// through `pivot`.
pub fn flip_elements(
    d: &mut Drawing,
    ids: &HashSet<String>,
    flip: Flip,
    pivot: Point,
    s: &EditStamp,
) {
    if !pivot.x.is_finite() || !pivot.y.is_finite() {
        return;
    }
    let horizontal = flip == Flip::Horizontal;
    let map = move |point: Point| {
        if horizontal {
            Point::new(2.0 * pivot.x - point.x, point.y)
        } else {
            Point::new(point.x, 2.0 * pivot.y - point.y)
        }
    };
    let mut p = Placement::new(&map);
    p.mirror_x = horizontal;
    p.mirror_y = !horizontal;
    transform_elements(d, ids, &p, &TextMetrics::default(), s);
}

/// The element has a fill (a shape, a polygon).
pub fn has_fill(e: &Element) -> bool {
    is_shape(e.r#type) || (e.r#type == ElementType::Line && e.polygon)
}

/// The element is drawn with a line.
pub fn has_thickness(e: &Element) -> bool {
    e.r#type != ElementType::Text && e.r#type != ElementType::Image
}

/// The element's outline may be dashed.
pub fn has_dashes(e: &Element) -> bool {
    is_shape(e.r#type) || is_linear(e.r#type)
}

/// The element's corners may round.
pub fn can_round(e: &Element) -> bool {
    e.r#type == ElementType::Rectangle
        || e.r#type == ElementType::Diamond
        || (is_linear(e.r#type) && !e.elbowed)
}

/// The element has arrowheads.
pub fn has_heads(e: &Element) -> bool {
    is_linear(e.r#type) && !e.polygon
}

/// The stroke's width of a thickness (0 thin, 1 medium, 2 thick) on this element.
pub fn thickness_width(e: &Element, thickness: i32) -> f64 {
    let i = thickness.clamp(0, 2) as usize;
    if e.r#type == ElementType::Freedraw && e.tool == Tool::Highlighter {
        return [3.0, 5.0, 8.0][i];
    }
    if e.r#type == ElementType::Freedraw {
        return [0.5, 1.0, 2.0][i];
    }
    [1.0, 2.0, 4.0][i]
}

/// The thickness nearest to the element's width.
pub fn thickness_of(e: &Element) -> i32 {
    let mut best = 0;
    for i in 1..3 {
        if (thickness_width(e, i) - e.width).abs() < (thickness_width(e, best) - e.width).abs() {
            best = i;
        }
    }
    best
}

/// What a style change sets; what is unset stays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ElementStyle {
    pub fill: Option<String>,
    pub fill_style: Option<FillStyle>,
    pub thickness: Option<i32>,
    pub stroke_style: Option<StrokeStyle>,
    pub opacity: Option<i32>,
    pub rounded: Option<bool>,
    pub font_size: Option<f64>,
    pub start_arrowhead: Option<Arrowhead>,
    pub end_arrowhead: Option<Arrowhead>,
}

fn set<T: PartialEq>(field: &mut T, value: T, changed: &mut bool) {
    if *field != value {
        *field = value;
        *changed = true;
    }
}

/// Set the style on the elements `ids` that have that part of it.
pub fn style_elements(
    d: &mut Drawing,
    ids: &HashSet<String>,
    style: &ElementStyle,
    m: &TextMetrics,
    s: &EditStamp,
) {
    let index = index_by_id(d);
    for i in 0..d.strokes.len() {
        if !ids.contains(&d.strokes[i].id) || locked_in(d, &index, &d.strokes[i]) {
            continue;
        }
        let mut e = d.strokes[i].clone();
        let mut changed = false;
        if has_fill(&e) {
            if let Some(fill) = &style.fill {
                set(&mut e.fill, fill.clone(), &mut changed);
            }
            if let Some(fs) = style.fill_style {
                set(&mut e.fill_style, fs, &mut changed);
            }
        }
        if has_thickness(&e)
            && let Some(t) = style.thickness
        {
            let w = thickness_width(&e, t);
            set(&mut e.width, w, &mut changed);
        }
        if has_dashes(&e)
            && let Some(ss) = style.stroke_style
        {
            set(&mut e.stroke_style, ss, &mut changed);
        }
        if let Some(o) = style.opacity {
            set(&mut e.opacity, o.clamp(0, 100), &mut changed);
        }
        if can_round(&e)
            && let Some(rounded) = style.rounded
        {
            let r = if !rounded {
                0
            } else if e.r#type == ElementType::Rectangle {
                3
            } else {
                2
            };
            set(&mut e.roundness, r, &mut changed);
        }
        if has_heads(&e) {
            if let Some(h) = style.start_arrowhead {
                set(&mut e.start_arrowhead, h, &mut changed);
            }
            if let Some(h) = style.end_arrowhead {
                set(&mut e.end_arrowhead, h, &mut changed);
            }
        }
        let new_size = e.r#type == ElementType::Text
            && style
                .font_size
                .is_some_and(|fs| (e.font_size - fs).abs() > 1e-6);
        if new_size {
            e.font_size = font_size_within(style.font_size.unwrap_or(e.font_size));
            changed = true;
        }
        if !changed {
            continue;
        }
        let typed = editable_text(&e);
        d.strokes[i] = e;
        if new_size {
            layout_text(d, i, &typed, m, s);
        } else {
            stamp(&mut d.strokes[i], s);
        }
    }
}

/// `ids` are two elements or more not all in one outermost group.
pub fn can_group(d: &Drawing, ids: &HashSet<String>) -> bool {
    let mut units = 0;
    let mut one_group = true;
    let mut group = "";
    for e in &d.strokes {
        if !ids.contains(&e.id) || (e.r#type == ElementType::Text && ids.contains(&e.container_id))
        {
            continue;
        }
        units += 1;
        if units == 1 {
            group = outermost_group(e);
        } else if outermost_group(e) != group {
            one_group = false;
        }
    }
    units >= 2 && (!one_group || group.is_empty())
}

/// One of `ids` is in a group.
pub fn can_ungroup(d: &Drawing, ids: &HashSet<String>) -> bool {
    d.strokes
        .iter()
        .any(|e| ids.contains(&e.id) && !e.group_ids.is_empty())
}

/// A new outermost group of the elements `ids`; its id ("" when [`can_group`] is false).
pub fn group_elements(d: &mut Drawing, ids: &HashSet<String>, s: &EditStamp) -> String {
    if !can_group(d, ids) {
        return String::new();
    }
    let group = new_id_of(s);
    edit_elements(d, ids, s, |_| true, |e| e.group_ids.push(group.clone()));
    group
}

/// The elements `ids` taken out of their outermost group.
pub fn ungroup_elements(d: &mut Drawing, ids: &HashSet<String>, s: &EditStamp) {
    edit_elements(
        d,
        ids,
        s,
        |e| !e.group_ids.is_empty(),
        |e| {
            e.group_ids.pop();
        },
    );
}

/// How [`align_elements`] lines up a selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

/// Along which axis [`distribute_elements`] spaces them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Distribute {
    Horizontal,
    Vertical,
}

struct ArrangeUnit {
    ids: HashSet<String>,
    r#box: Rect,
}

fn arrange_units_of(d: &Drawing, ids: &HashSet<String>) -> Vec<ArrangeUnit> {
    let index = index_by_id(d);
    let mut unit_of: HashMap<String, usize> = HashMap::new();
    let mut units: Vec<ArrangeUnit> = Vec::new();
    for e in &d.strokes {
        if e.id.is_empty() || !ids.contains(&e.id) || locked_in(d, &index, e) {
            continue;
        }
        let c = if e.r#type == ElementType::Text {
            index.get(&e.container_id).copied()
        } else {
            None
        };
        let owner = c.map_or(e, |c| &d.strokes[c]);
        let key = match owner.group_ids.last() {
            None => format!("e:{}", owner.id),
            Some(g) => format!("g:{g}"),
        };
        let u = *unit_of.entry(key).or_insert_with(|| {
            units.push(ArrangeUnit {
                ids: HashSet::new(),
                r#box: Rect::default(),
            });
            units.len() - 1
        });
        units[u].ids.insert(e.id.clone());
        let b = element_bounds(e);
        units[u].r#box.unite(&b);
    }
    units.retain(|u| !u.r#box.is_null());
    units
}

fn move_units(d: &mut Drawing, units: &[ArrangeUnit], deltas: &[Point], s: &EditStamp) {
    for (u, delta) in units.iter().zip(deltas) {
        move_elements(d, &u.ids, round2p(*delta), s);
    }
}

/// How many parts of `ids` align and distribute move, each as a whole.
pub fn arrange_units(d: &Drawing, ids: &HashSet<String>) -> usize {
    arrange_units_of(d, ids).len()
}

/// Line the parts of `ids` up along an edge or the middle of the box all of them cover.
pub fn align_elements(d: &mut Drawing, ids: &HashSet<String>, how: Align, s: &EditStamp) {
    let units = arrange_units_of(d, ids);
    if units.len() < 2 {
        return;
    }
    let mut all = Rect::default();
    for u in &units {
        all.unite(&u.r#box);
    }
    let deltas: Vec<Point> = units
        .iter()
        .map(|u| {
            let b = &u.r#box;
            match how {
                Align::Left => Point::new(all.left() - b.left(), 0.0),
                Align::Center => Point::new(all.center().x - b.center().x, 0.0),
                Align::Right => Point::new(all.right() - b.right(), 0.0),
                Align::Top => Point::new(0.0, all.top() - b.top()),
                Align::Middle => Point::new(0.0, all.center().y - b.center().y),
                Align::Bottom => Point::new(0.0, all.bottom() - b.bottom()),
            }
        })
        .collect();
    move_units(d, &units, &deltas, s);
}

/// Space the parts of `ids` evenly between the two outermost ones.
pub fn distribute_elements(
    d: &mut Drawing,
    ids: &HashSet<String>,
    axis: Distribute,
    s: &EditStamp,
) {
    let mut units = arrange_units_of(d, ids);
    if units.len() < 3 {
        return;
    }
    let x = axis == Distribute::Horizontal;
    let start = |r: &Rect| if x { r.left() } else { r.top() };
    let end = |r: &Rect| if x { r.right() } else { r.bottom() };
    let mid = |r: &Rect| if x { r.center().x } else { r.center().y };
    let extent = |r: &Rect| if x { r.w } else { r.h };
    units.sort_by(|a, b| {
        mid(&a.r#box)
            .partial_cmp(&mid(&b.r#box))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut all = Rect::default();
    let mut span = 0.0;
    for u in &units {
        all.unite(&u.r#box);
        span += extent(&u.r#box);
    }
    let n = units.len();
    let shift = |by: f64| {
        if x {
            Point::new(by, 0.0)
        } else {
            Point::new(0.0, by)
        }
    };
    let mut deltas = vec![Point::default(); n];
    let gap = (extent(&all) - span) / (n - 1) as f64;
    if gap >= 0.0 {
        let mut pos = start(&all);
        for k in 0..n {
            deltas[k] = shift(pos - start(&units[k].r#box));
            pos += extent(&units[k].r#box) + gap;
        }
    } else {
        let part_at = |edge: &dyn Fn(&Rect) -> f64, value: f64, fallback: usize| {
            units
                .iter()
                .position(|u| edge(&u.r#box) == value)
                .unwrap_or(fallback)
        };
        let first = part_at(&start, start(&all), 0);
        let last = part_at(&end, end(&all), n - 1);
        let step = (mid(&units[last].r#box) - mid(&units[first].r#box)) / (n - 1) as f64;
        let mut pos = mid(&units[first].r#box);
        for k in 0..n {
            if k == first || k == last {
                continue;
            }
            pos += step;
            deltas[k] = shift(pos - mid(&units[k].r#box));
        }
    }
    move_units(d, &units, &deltas, s);
}

/// What one edit changed (see the C++ header).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ElementDiff {
    pub removed: Vec<(usize, Element)>,
    pub added: Vec<(usize, Element)>,
    pub changed: Vec<(Element, Element)>,
    pub order_before: Vec<String>,
    pub order_after: Vec<String>,
}

impl ElementDiff {
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty()
            && self.added.is_empty()
            && self.changed.is_empty()
            && self.order_before.is_empty()
    }
}

struct Keys {
    list: Vec<String>,
    index: HashMap<String, usize>,
}

impl Keys {
    fn unique(&self) -> bool {
        self.index.len() == self.list.len()
    }
}

fn keys_of(elements: &[Element]) -> Keys {
    let mut keys = Keys {
        list: Vec::with_capacity(elements.len()),
        index: HashMap::with_capacity(elements.len()),
    };
    for (i, e) in elements.iter().enumerate() {
        let k = merge_key(e);
        keys.index.insert(k.clone(), i);
        keys.list.push(k);
    }
    keys
}

/// The diff of two element lists.
pub fn diff_elements(before: &[Element], after: &[Element]) -> ElementDiff {
    let mut diff = ElementDiff::default();
    let kb = keys_of(before);
    let ka = keys_of(after);
    if !kb.unique() || !ka.unique() {
        diff.removed = before.iter().cloned().enumerate().collect();
        diff.added = after.iter().cloned().enumerate().collect();
        return diff;
    }
    let mut common_before = Vec::new();
    let mut common_after = Vec::new();
    for (i, a) in before.iter().enumerate() {
        let Some(&j) = ka.index.get(&kb.list[i]) else {
            diff.removed.push((i, a.clone()));
            continue;
        };
        common_before.push(kb.list[i].clone());
        let b = &after[j];
        if a.version != b.version || a.version_nonce != b.version_nonce || a.updated != b.updated {
            diff.changed.push((a.clone(), b.clone()));
        }
    }
    for (j, b) in after.iter().enumerate() {
        if !kb.index.contains_key(&ka.list[j]) {
            diff.added.push((j, b.clone()));
        } else {
            common_after.push(ka.list[j].clone());
        }
    }
    if common_before != common_after {
        diff.order_before = common_before;
        diff.order_after = common_after;
    }
    diff
}

/// The list `before` (forward) or `after` (back) of the diff made into the other one; with
/// `restamp` every element put back is stamped as an edit made now (see the C++ header).
pub fn apply_diff(
    elements: &mut Vec<Element>,
    diff: &ElementDiff,
    forward: bool,
    restamp: Option<&EditStamp>,
) {
    let stamp_back = |e: &mut Element, replaced: i32| {
        let Some(r) = restamp else { return };
        let own = if e.version < i32::MAX - 1 {
            e.version + 1
        } else {
            1
        };
        let above = replaced.max(own);
        e.version = if above < i32::MAX { above + 1 } else { 2 };
        e.version_nonce = random_of(r);
        e.updated = r.now;
    };
    let mut drop: Vec<usize> = (if forward { &diff.removed } else { &diff.added })
        .iter()
        .map(|(i, _)| *i)
        .collect();
    drop.sort_by(|a, b| b.cmp(a));
    for i in drop {
        if i < elements.len() {
            elements.remove(i);
        }
    }
    if !diff.changed.is_empty() {
        let index = keys_of(elements).index;
        for (a, b) in &diff.changed {
            let Some(&i) = index.get(&merge_key(if forward { a } else { b })) else {
                continue;
            };
            let replaced = elements[i].version;
            elements[i] = if forward { b.clone() } else { a.clone() };
            stamp_back(&mut elements[i], replaced);
        }
    }
    let order = if forward {
        &diff.order_after
    } else {
        &diff.order_before
    };
    if !order.is_empty() {
        let index = keys_of(elements).index;
        let mut sorted = Vec::with_capacity(elements.len());
        let mut used = vec![false; elements.len()];
        for k in order {
            if let Some(&i) = index.get(k)
                && !used[i]
            {
                sorted.push(elements[i].clone());
                used[i] = true;
            }
        }
        for (i, e) in elements.iter().enumerate() {
            if !used[i] {
                sorted.push(e.clone());
            }
        }
        *elements = sorted;
    }
    let mut adds: Vec<(usize, Element)> = if forward {
        diff.added.clone()
    } else {
        diff.removed.clone()
    };
    adds.sort_by_key(|(i, _)| *i);
    for (i, mut e) in adds {
        stamp_back(&mut e, 0);
        let at = i.min(elements.len());
        elements.insert(at, e);
    }
}
