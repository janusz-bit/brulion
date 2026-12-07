//! Selection, transform handles, shapes, polygons, text editing and clipboard actions for
//! [`DrawingCanvas`] (`src/app/drawing/drawingcanvas_tools.cpp`). Every edit runs through
//! [`DrawingCanvas::edit_elements`], producing a single undo step of the element diff.

use std::collections::HashSet;
use std::f64::consts::PI;

use brulion_drawing::clipboard::{clipboard_json, parse_clipboard, paste_elements};
use brulion_drawing::edit::{
    Align, Distribute, EditStamp, ElementStyle, Flip, Handle, NEW_TEXT_LINE_HEIGHT, Reorder,
    ShapeStyle, TextStyle, add_label, align_elements, arrange_units, can_group, can_round,
    can_ungroup, delete_elements, distribute_elements, duplicate_elements, editable_text,
    flip_elements, group_elements, has_dashes, has_fill, has_heads, has_thickness, holds_label,
    index_of_element, is_locked, label_center, label_max_width, move_elements, new_element_id,
    new_polygon, new_shape, new_text, polygon_kind_from_name, recolor_elements, reorder_elements,
    resize_elements, resized_frame, rotate_elements, selection_closure, set_text, style_elements,
    thickness_of, ungroup_elements,
};
use brulion_drawing::excalidraw::{arrowhead_name, fill_style_name, stroke_style_name};
use brulion_drawing::geom::{Point, Rect, qmax, qmin};
use brulion_drawing::geometry::{
    element_center, hit_test, lasso_selects, point_in_polygon, points_rect, rotate_point,
};
use brulion_drawing::model::{
    Arrowhead, COORDINATE_LIMIT, Element, ElementType, FillStyle, StrokeStyle, TextAlign,
    VerticalAlign, has_points, is_shape, qclamp, qt_trimmed,
};
use brulion_util::strings::utf16_len;

use super::{
    CanvasEvent, CursorShape, DOUBLE_TAP_DISTANCE, DOUBLE_TAP_INTERVAL_MS, DUPLICATE_OFFSET,
    DrawingCanvas, FRAME_PADDING, FrameHandle, Gesture, HANDLE_REACH, MAX_PASTED_TEXT,
    MIN_RESIZED_SIDE, MIN_SHAPE, MIN_SIDE_FOR_EDGE_HANDLE, MIN_SIDE_FOR_INNER_HANDLES, PasteResult,
    Pointer, ROTATE_HANDLE_DISTANCE, SelectionFrame, SelectionStyleInfo, StylePatch, TAP_LENGTH,
    TAP_TOLERANCE, TOUCH_HANDLE_REACH, TOUCH_TAP_TOLERANCE, TextEditRequest,
};
use crate::render::{Affine2D, Color, polygon_bounds, translate_path};

fn polygon_of(e: &Element) -> Vec<Point> {
    e.points.iter().map(|p| Point::new(p.x, p.y)).collect()
}

fn shape_type(tool: &str) -> ElementType {
    match tool {
        "ellipse" => ElementType::Ellipse,
        "diamond" => ElementType::Diamond,
        "line" => ElementType::Line,
        "arrow" => ElementType::Arrow,
        _ => ElementType::Rectangle,
    }
}

fn fill_style_from_name(name: &str) -> Option<FillStyle> {
    [FillStyle::Solid, FillStyle::Hachure, FillStyle::CrossHatch]
        .into_iter()
        .find(|&v| fill_style_name(v) == name)
}

fn stroke_style_from_name(name: &str) -> Option<StrokeStyle> {
    [StrokeStyle::Solid, StrokeStyle::Dashed, StrokeStyle::Dotted]
        .into_iter()
        .find(|&v| stroke_style_name(v) == name)
}

fn arrowhead_from_name(name: &str) -> Option<Arrowhead> {
    [
        Arrowhead::None,
        Arrowhead::Arrow,
        Arrowhead::Triangle,
        Arrowhead::TriangleOutline,
        Arrowhead::Bar,
        Arrowhead::Circle,
        Arrowhead::CircleOutline,
        Arrowhead::Diamond,
        Arrowhead::DiamondOutline,
    ]
    .into_iter()
    .find(|&v| arrowhead_name(v) == name)
}

fn clamped_to_limit(p: Point) -> Point {
    Point::new(
        qclamp(p.x, -COORDINATE_LIMIT, COORDINATE_LIMIT),
        qclamp(p.y, -COORDINATE_LIMIT, COORDINATE_LIMIT),
    )
}

fn box_within_limit(b: &Rect) -> Rect {
    let l = COORDINATE_LIMIT;
    let x = qclamp(b.x, -l, qmax(-l, l - b.w));
    let y = qclamp(b.y, -l, qmax(-l, l - b.h));
    Rect::new(
        (x * 100.0).round() / 100.0,
        (y * 100.0).round() / 100.0,
        b.w,
        b.h,
    )
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

impl DrawingCanvas {
    // --- The selection ------------------------------------------------------------------------

    pub fn selection_count(&self) -> usize {
        self.selected.len()
    }

    pub(super) fn set_selection(&mut self, ids: HashSet<String>) {
        if ids == self.selected {
            return;
        }
        self.selected = ids;
        self.request_full_repaint();
        self.events.push(CanvasEvent::SelectionChanged);
    }

    pub(super) fn prune_selection(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        let mut kept = HashSet::new();
        for e in &self.doc.strokes {
            if !e.locked && self.selected.contains(&e.id) {
                kept.insert(e.id.clone());
            }
        }
        if kept != self.selected {
            self.set_selection(kept);
        } else {
            self.events.push(CanvasEvent::SelectionChanged);
        }
    }

    fn selection_to_edit(&self) -> HashSet<String> {
        if self.busy() {
            HashSet::new()
        } else {
            self.selected.clone()
        }
    }

    /// Selected element ids in drawing order (`DrawingCanvas::selection`).
    pub fn selection(&self) -> Vec<String> {
        self.doc
            .strokes
            .iter()
            .filter(|e| self.selected.contains(&e.id))
            .map(|e| e.id.clone())
            .collect()
    }

    /// Selects `ids` along with their group and label closure (`DrawingCanvas::select`).
    pub fn select(&mut self, ids: &[String]) {
        let closure: HashSet<String> = selection_closure(&self.doc, ids).into_iter().collect();
        self.set_selection(closure);
    }

    /// Bounding box of the selected elements in scene coordinates.
    pub fn selection_scene_rect(&self) -> Rect {
        let mut out = Rect::default();
        for p in &self.prepared {
            if self.selected.contains(&p.key) && !p.bounds.is_null() {
                out.unite(&p.bounds);
            }
        }
        out
    }

    pub fn set_select_mode(&mut self, mode: &str) {
        let m = if mode == "box" { "box" } else { "lasso" };
        if m == self.select_mode {
            return;
        }
        if self.gesture == Gesture::Lasso {
            self.cancel_tool_gesture();
        }
        self.select_mode = m.to_owned();
        self.events.push(CanvasEvent::SelectModeChanged);
    }

    pub fn selection_frame(&self) -> SelectionFrame {
        let mut only: Option<&Element> = None;
        let mut units = 0usize;
        let mut all = Rect::default();
        for (i, p) in self.prepared.iter().enumerate() {
            if !self.selected.contains(&p.key) {
                continue;
            }
            if !p.bounds.is_null() {
                all.unite(&p.bounds);
            }
            let e = &self.doc.strokes[i];
            if e.r#type == ElementType::Text && self.selected.contains(&e.container_id) {
                continue;
            }
            units += 1;
            only = Some(e);
        }
        if units == 0 {
            return SelectionFrame::default();
        }
        if units > 1 {
            return SelectionFrame {
                valid: true,
                r#box: all,
                angle: 0.0,
                proportional: true,
                fixed_shape: true,
                edges: false,
                rotates: true,
            };
        }
        let only = only.expect("units == 1");
        let b = if has_points(only.r#type) {
            points_rect(&only.points)
        } else {
            only.r#box
        };
        let is_text = only.r#type == ElementType::Text;
        SelectionFrame {
            valid: true,
            r#box: b,
            angle: if only.elbowed { 0.0 } else { only.angle },
            proportional: is_text || only.r#type == ElementType::Image,
            fixed_shape: is_text,
            edges: !is_text,
            rotates: !only.elbowed,
        }
    }

    pub fn padded_frame(&self, frame: &SelectionFrame) -> Rect {
        let pad = FRAME_PADDING / self.zoom;
        frame.r#box.adjusted(-pad, -pad, pad, pad)
    }

    pub fn frame_corners(&self, frame: &SelectionFrame) -> Vec<Point> {
        let r = self.padded_frame(frame);
        let c = frame.r#box.center();
        vec![
            rotate_point(r.top_left(), c, frame.angle),
            rotate_point(r.top_right(), c, frame.angle),
            rotate_point(r.bottom_right(), c, frame.angle),
            rotate_point(r.bottom_left(), c, frame.angle),
        ]
    }

    pub fn frame_handles(&self, frame: &SelectionFrame) -> Vec<(Handle, Point)> {
        let r = self.padded_frame(frame);
        let c = frame.r#box.center();
        let item = |local: Point| self.to_item(rotate_point(local, c, frame.angle));
        let mut out = vec![
            (Handle::TopLeft, item(r.top_left())),
            (Handle::TopRight, item(r.top_right())),
            (Handle::BottomRight, item(r.bottom_right())),
            (Handle::BottomLeft, item(r.bottom_left())),
        ];
        if frame.edges {
            let mid = (r.left() + r.right()) / 2.0;
            let middle = (r.top() + r.bottom()) / 2.0;
            if frame.r#box.height() > 0.0 && r.width() * self.zoom >= MIN_SIDE_FOR_EDGE_HANDLE {
                out.push((Handle::Top, item(Point::new(mid, r.top()))));
                out.push((Handle::Bottom, item(Point::new(mid, r.bottom()))));
            }
            if frame.r#box.width() > 0.0 && r.height() * self.zoom >= MIN_SIDE_FOR_EDGE_HANDLE {
                out.push((Handle::Left, item(Point::new(r.left(), middle))));
                out.push((Handle::Right, item(Point::new(r.right(), middle))));
            }
        }
        out
    }

    pub fn rotate_handle_pos(&self, frame: &SelectionFrame) -> Option<Point> {
        if !frame.rotates {
            return None;
        }
        let r = self.padded_frame(frame);
        let c = frame.r#box.center();
        let at = |y: f64| {
            self.to_item(rotate_point(
                Point::new((r.left() + r.right()) / 2.0, y),
                c,
                frame.angle,
            ))
        };
        let above = at(r.top() - ROTATE_HANDLE_DISTANCE / self.zoom);
        let view =
            Rect::new(0.0, 0.0, self.size.width, self.size.height).adjusted(8.0, 8.0, -8.0, -8.0);
        if view.contains(above) {
            return Some(above);
        }
        let below = at(r.bottom() + ROTATE_HANDLE_DISTANCE / self.zoom);
        Some(if view.contains(below) { below } else { above })
    }

    pub fn frame_handle_at(
        &self,
        frame: &SelectionFrame,
        item_pos: Point,
        wide_reach: bool,
    ) -> Option<FrameHandle> {
        if !frame.valid || !self.editable || self.text_editing {
            return None;
        }
        let reach = if wide_reach {
            TOUCH_HANDLE_REACH
        } else {
            HANDLE_REACH
        };
        if let Some(at) = self.rotate_handle_pos(frame)
            && distance(at, item_pos) <= reach
        {
            return Some(FrameHandle::Rotate);
        }
        let r = self.padded_frame(frame);
        if qmin(r.width(), r.height()) * self.zoom < MIN_SIDE_FOR_INNER_HANDLES {
            let local = rotate_point(self.to_scene(item_pos), frame.r#box.center(), -frame.angle);
            if r.contains(local) {
                return None;
            }
        }
        let mut best: Option<Handle> = None;
        let mut best_distance = reach;
        for (kind, at) in self.frame_handles(frame) {
            let d = distance(at, item_pos);
            if d <= best_distance {
                best = Some(kind);
                best_distance = d;
            }
        }
        best.map(FrameHandle::Resize)
    }

    pub fn selection_rect(&self) -> Rect {
        let scene = self.selection_scene_rect();
        if scene.is_null() {
            return Rect::default();
        }
        let mut r = self
            .scene_to_item()
            .map_rect(&scene)
            .adjusted(-6.0, -6.0, 6.0, 6.0);
        if self.gesture == Gesture::Move {
            r.translate(self.move_delta);
        }
        r
    }

    pub fn selection_outer_rect(&self) -> Rect {
        let frame = self.selection_frame();
        if !frame.valid {
            return Rect::default();
        }
        let corners: Vec<Point> = self
            .frame_corners(&frame)
            .into_iter()
            .map(|p| self.to_item(p))
            .collect();
        let mut out = polygon_bounds(&corners);
        if let Some(at) = self.rotate_handle_pos(&frame) {
            let knob = Rect::new(at.x, at.y, 0.0, 0.0).adjusted(-6.0, -6.0, 6.0, 6.0);
            out = out.united(&knob);
        }
        if self.gesture == Gesture::Move {
            out.translate(self.move_delta);
        }
        out
    }

    pub fn selection_style(&self) -> SelectionStyleInfo {
        let mut style = SelectionStyleInfo::default();
        for e in &self.doc.strokes {
            if !self.selected.contains(&e.id) {
                continue;
            }
            if style.opacity.is_none() {
                style.opacity = Some(e.opacity);
            }
            if has_fill(e) && !style.fillable {
                style.fillable = true;
                style.fill = Some(e.fill.clone());
                style.fill_style = Some(e.fill_style);
            }
            if has_thickness(e) && !style.thick {
                style.thick = true;
                style.thickness = Some(thickness_of(e));
            }
            if has_dashes(e) && !style.dashable {
                style.dashable = true;
                style.stroke_style = Some(e.stroke_style);
            }
            if can_round(e) && !style.roundable {
                style.roundable = true;
                style.rounded = Some(e.roundness != 0);
            }
            if e.r#type == ElementType::Text && !style.text {
                style.text = true;
                style.font_size = Some(e.font_size);
            }
            if has_heads(e) && !style.heads {
                style.heads = true;
                style.start_head = Some(e.start_arrowhead);
                style.end_head = Some(e.end_arrowhead);
            }
        }
        style.can_group = can_group(&self.doc, &self.selected);
        style.can_ungroup = can_ungroup(&self.doc, &self.selected);
        let units = if self.selected.is_empty() {
            0
        } else {
            arrange_units(&self.doc, &self.selected)
        };
        style.can_align = units >= 2;
        style.can_distribute = units >= 3;
        style
    }

    pub fn style_selection(&mut self, change: &StylePatch) {
        let ids = self.selection_to_edit();
        if ids.is_empty() {
            return;
        }
        let mut style = ElementStyle::default();
        if let Some(fill) = &change.fill {
            if fill == "transparent" {
                style.fill = Some("transparent".to_owned());
            } else if let Some(color) =
                Color::from_css_hex(fill).or_else(|| Color::from_qt_string(fill))
            {
                style.fill = Some(color.hex_rgb());
            }
        }
        if let Some(name) = &change.fill_style {
            style.fill_style = fill_style_from_name(name);
        }
        if let Some(t) = change.thickness {
            style.thickness = Some(t.clamp(0, 2));
        }
        if let Some(name) = &change.stroke_style {
            style.stroke_style = stroke_style_from_name(name);
        }
        if let Some(o) = change.opacity {
            style.opacity = Some(o.clamp(0, 100));
        }
        if let Some(rounded) = change.rounded {
            style.rounded = Some(rounded);
        }
        if let Some(size) = change.font_size
            && size.is_finite()
            && (1.0..=1000.0).contains(&size)
        {
            style.font_size = Some(size);
        }
        if let Some(head) = &change.start_head {
            style.start_arrowhead = arrowhead_from_name(head);
        }
        if let Some(head) = &change.end_head {
            style.end_arrowhead = arrowhead_from_name(head);
        }
        let metrics = self.text_metrics();
        let stamp = self.stamp();
        self.edit_elements(|doc| style_elements(doc, &ids, &style, &metrics, &stamp));
    }

    pub fn rotate_selection(&mut self, degrees: f64) {
        let frame = self.selection_frame();
        if !frame.valid || self.busy() || !degrees.is_finite() {
            return;
        }
        let ids = self.selected.clone();
        let pivot = frame.r#box.center();
        let stamp = self.stamp();
        self.edit_elements(|doc| rotate_elements(doc, &ids, pivot, degrees * PI / 180.0, &stamp));
    }

    pub fn flip_selection(&mut self, axis: &str) {
        let frame = self.selection_frame();
        if !frame.valid || self.busy() {
            return;
        }
        let ids = self.selected.clone();
        let flip = if axis == "vertical" {
            Flip::Vertical
        } else {
            Flip::Horizontal
        };
        let pivot = frame.r#box.center();
        let stamp = self.stamp();
        self.edit_elements(|doc| flip_elements(doc, &ids, flip, pivot, &stamp));
    }

    pub fn group_selection(&mut self) {
        let ids = self.selection_to_edit();
        if !ids.is_empty() {
            let stamp = self.stamp();
            self.edit_elements(|doc| {
                group_elements(doc, &ids, &stamp);
            });
        }
    }

    pub fn ungroup_selection(&mut self) {
        let ids = self.selection_to_edit();
        if !ids.is_empty() {
            let stamp = self.stamp();
            self.edit_elements(|doc| ungroup_elements(doc, &ids, &stamp));
        }
    }

    pub fn select_all(&mut self) {
        if !self.editable {
            return;
        }
        let ids: Vec<String> = self
            .doc
            .strokes
            .iter()
            .filter(|e| !e.id.is_empty() && !e.locked)
            .map(|e| e.id.clone())
            .collect();
        self.select(&ids);
    }

    pub fn clear_selection(&mut self) {
        self.set_selection(HashSet::new());
    }

    pub fn delete_selection(&mut self) {
        if self.selected.is_empty() || self.busy() {
            return;
        }
        let ids = self.selected.clone();
        let stamp = self.stamp();
        self.edit_elements(|doc| delete_elements(doc, &ids, &stamp));
        self.set_selection(HashSet::new());
    }

    pub fn duplicate_selection(&mut self) {
        if self.selected.is_empty() || self.busy() {
            return;
        }
        let ids = self.selection();
        let stamp = self.stamp();
        let mut copies = Vec::new();
        self.edit_elements(|doc| {
            copies = duplicate_elements(
                doc,
                &ids,
                Point::new(DUPLICATE_OFFSET, DUPLICATE_OFFSET),
                &stamp,
            );
        });
        if !copies.is_empty() {
            self.select(&copies);
        }
    }

    pub fn recolor_selection(&mut self, stored: Color) {
        let ids = self.selection_to_edit();
        if ids.is_empty() {
            return;
        }
        let color = stored.hex_rgb();
        let stamp = self.stamp();
        self.edit_elements(|doc| recolor_elements(doc, &ids, &color, &stamp));
    }

    pub fn reorder_selection(&mut self, how: &str) {
        let order = match how {
            "forward" => Reorder::Forward,
            "backward" => Reorder::Backward,
            "back" => Reorder::ToBack,
            _ => Reorder::ToFront,
        };
        let ids = self.selection_to_edit();
        if !ids.is_empty() {
            let stamp = self.stamp();
            self.edit_elements(|doc| reorder_elements(doc, &ids, order, &stamp));
        }
    }

    pub fn align_selection(&mut self, how: &str) {
        let align = match how {
            "left" => Align::Left,
            "center" => Align::Center,
            "right" => Align::Right,
            "top" => Align::Top,
            "middle" => Align::Middle,
            "bottom" => Align::Bottom,
            _ => return,
        };
        let ids = self.selection_to_edit();
        if !ids.is_empty() {
            let stamp = self.stamp();
            self.edit_elements(|doc| align_elements(doc, &ids, align, &stamp));
        }
    }

    pub fn distribute_selection(&mut self, axis: &str) {
        let along = match axis {
            "horizontal" => Distribute::Horizontal,
            "vertical" => Distribute::Vertical,
            _ => return,
        };
        let ids = self.selection_to_edit();
        if !ids.is_empty() {
            let stamp = self.stamp();
            self.edit_elements(|doc| distribute_elements(doc, &ids, along, &stamp));
        }
    }

    pub fn copy_selection(&self) -> bool {
        if self.selected.is_empty() || !self.editable {
            return false;
        }
        let json = clipboard_json(&self.doc, &self.selection());
        if json.is_empty() {
            return false;
        }
        let text = String::from_utf8_lossy(&json);
        self.host.set_clipboard_text(&text);
        true
    }

    pub fn cut_selection(&mut self) -> bool {
        if self.busy() || !self.copy_selection() {
            return false;
        }
        self.delete_selection();
        true
    }

    pub fn paste(&mut self) -> PasteResult {
        let text = self.host.clipboard_text();
        self.paste_text(&text)
    }

    pub fn paste_text(&mut self, text: &str) -> PasteResult {
        let mut out = PasteResult::default();
        if !self.editable || self.busy() || self.text_editing || qt_trimmed(text).is_empty() {
            return out;
        }
        let at = clamped_to_limit(self.pointer.map_or(self.center, |p| self.to_scene(p)));
        if let Some(content) = parse_clipboard(text.as_bytes()) {
            out.skipped = content.skipped;
            let stamp = self.stamp();
            let mut pasted = Vec::new();
            self.edit_elements(|doc| {
                pasted = paste_elements(doc, &content, at, &stamp);
            });
            if !pasted.is_empty() {
                self.set_tool("select");
                self.select(&pasted);
            }
            out.pasted = pasted.len();
            return out;
        }
        if utf16_len(text) > MAX_PASTED_TEXT {
            return out;
        }
        let metrics = self.text_metrics();
        let style = TextStyle {
            color: self.color.hex_rgb(),
            font_size: self.font_size,
            ..TextStyle::default()
        };
        let stamp = self.stamp();
        let mut id = String::new();
        self.edit_elements(|doc| {
            let mut t = new_text(at, text, &style, &metrics, &stamp);
            t.r#box.x = at.x - t.r#box.w / 2.0;
            t.r#box.y = at.y - t.r#box.h / 2.0;
            t.r#box = box_within_limit(&t.r#box);
            id = t.id.clone();
            doc.strokes.push(t);
        });
        if !id.is_empty() {
            self.set_tool("select");
            self.select(&[id]);
            out.pasted = 1;
            out.text = true;
        }
        out
    }

    pub fn nudge_selection(&mut self, dx: f64, dy: f64) {
        let ids = self.selection_to_edit();
        if !ids.is_empty() && dx.is_finite() && dy.is_finite() {
            let stamp = self.stamp();
            self.edit_elements(|doc| move_elements(doc, &ids, Point::new(dx, dy), &stamp));
        }
    }

    pub fn cancel_gesture(&mut self) -> bool {
        if matches!(
            self.gesture,
            Gesture::Lasso
                | Gesture::Move
                | Gesture::Shape
                | Gesture::Tap
                | Gesture::Resize
                | Gesture::Rotate
        ) {
            self.cancel_tool_gesture();
            true
        } else {
            false
        }
    }

    // --- Gestures -----------------------------------------------------------------------------

    pub(super) fn begin_tool_gesture(&mut self, item_pos: Point, p: Pointer) {
        if !self.editable {
            return;
        }
        self.last_item_pos = item_pos;
        if p.eraser || self.tool == "eraser" {
            self.begin_erase(item_pos);
        } else if self.tool == "select" {
            self.begin_select(item_pos, p);
        } else if self.is_shape_tool() {
            self.begin_shape(item_pos);
        } else if self.tool == "text" {
            self.gesture_start = item_pos;
            self.set_gesture(Gesture::Tap);
        } else {
            self.begin_stroke(item_pos, p);
        }
    }

    pub(super) fn move_tool_gesture(&mut self, item_pos: Point, p: Pointer) {
        match self.gesture {
            Gesture::Draw => self.extend_stroke(item_pos, p),
            Gesture::Erase => self.erase_to(item_pos),
            Gesture::Pan => self.pan_to(item_pos),
            Gesture::Lasso => self.lasso_to(item_pos),
            Gesture::Move => self.move_selection_to(item_pos),
            Gesture::Resize => self.resize_selection_to(item_pos, p),
            Gesture::Rotate => self.rotate_selection_to(item_pos, p),
            Gesture::Shape => self.shape_to(item_pos, p),
            Gesture::Tap => self.last_item_pos = item_pos,
            Gesture::Pinch | Gesture::None => {}
        }
    }

    pub(super) fn end_tool_gesture(&mut self, item_pos: Point, p: Pointer) {
        match self.gesture {
            Gesture::Draw => {
                self.extend_stroke(item_pos, p);
                self.finish_stroke();
            }
            Gesture::Erase => {
                self.erase_to(item_pos);
                self.finish_erase();
            }
            Gesture::Pan | Gesture::Pinch => {
                self.set_gesture(Gesture::None);
                self.end_view_gesture();
            }
            Gesture::Lasso => {
                self.lasso_to(item_pos);
                self.finish_lasso(item_pos, p);
            }
            Gesture::Move => {
                self.move_selection_to(item_pos);
                self.finish_move(item_pos, p);
            }
            Gesture::Resize => {
                self.resize_selection_to(item_pos, p);
                self.finish_resize();
            }
            Gesture::Rotate => {
                self.rotate_selection_to(item_pos, p);
                self.finish_rotate();
            }
            Gesture::Shape => {
                self.shape_to(item_pos, p);
                self.finish_shape();
            }
            Gesture::Tap => self.finish_tap(item_pos, p),
            Gesture::None => {}
        }
    }

    pub(super) fn cancel_tool_gesture(&mut self) {
        match self.gesture {
            Gesture::Draw => self.cancel_stroke(),
            Gesture::Erase => self.finish_erase(),
            Gesture::Lasso => {
                self.lasso.clear();
                self.set_gesture(Gesture::None);
                self.request_full_repaint();
            }
            Gesture::Move => {
                self.move_delta = Point::default();
                self.set_gesture(Gesture::None);
                self.invalidate_cache();
                self.events.push(CanvasEvent::SelectionChanged);
            }
            Gesture::Resize | Gesture::Rotate => {
                self.set_gesture(Gesture::None);
                self.invalidate_cache();
                self.events.push(CanvasEvent::SelectionChanged);
            }
            Gesture::Shape => {
                self.live_shape_shown = false;
                self.set_gesture(Gesture::None);
                self.request_full_repaint();
            }
            Gesture::Tap => self.set_gesture(Gesture::None),
            Gesture::Pan | Gesture::Pinch => {
                self.set_gesture(Gesture::None);
                self.end_view_gesture();
            }
            Gesture::None => {}
        }
    }

    fn begin_select(&mut self, item_pos: Point, p: Pointer) {
        self.gesture_start = item_pos;
        let shift = p.modifiers.shift;
        let frame = self.selection_frame();
        if let Some(handle) = self.frame_handle_at(&frame, item_pos, p.touch || p.stylus) {
            self.transform_frame = frame;
            self.transform_handle = Some(handle);
            self.resize_to = frame.r#box;
            self.rotate_by = 0.0;
            self.gesture_transform = Affine2D::identity();
            self.set_gesture(match handle {
                FrameHandle::Rotate => Gesture::Rotate,
                FrameHandle::Resize(_) => Gesture::Resize,
            });
            self.invalidate_cache();
            return;
        }
        let margin = if p.touch { 10.0 } else { 0.0 };
        let inside = if frame.valid && frame.angle != 0.0 {
            let grow = margin / self.zoom;
            let local = rotate_point(self.to_scene(item_pos), frame.r#box.center(), -frame.angle);
            self.padded_frame(&frame)
                .adjusted(-grow, -grow, grow, grow)
                .contains(local)
        } else if frame.valid {
            self.selection_rect()
                .adjusted(-margin, -margin, margin, margin)
                .contains(item_pos)
        } else {
            false
        };
        if inside && !shift {
            self.move_delta = Point::default();
            self.set_gesture(Gesture::Move);
            self.invalidate_cache();
            return;
        }
        self.lasso = vec![item_pos];
        self.lasso_length = 0.0;
        self.set_gesture(Gesture::Lasso);
        self.request_full_repaint();
    }

    fn lasso_to(&mut self, item_pos: Point) {
        if self.gesture != Gesture::Lasso || self.lasso.is_empty() {
            return;
        }
        if self.select_mode == "box" {
            let b = Rect::from_points(self.gesture_start, item_pos).normalized();
            self.lasso = vec![
                b.top_left(),
                b.top_right(),
                b.bottom_right(),
                b.bottom_left(),
            ];
            self.lasso_length = distance(self.gesture_start, item_pos);
            self.last_item_pos = item_pos;
            self.request_full_repaint();
            return;
        }
        let step = distance(*self.lasso.last().expect("non-empty lasso"), item_pos);
        if step < 2.0 {
            return;
        }
        self.lasso.push(item_pos);
        self.lasso_length += step;
        self.last_item_pos = item_pos;
        self.request_full_repaint();
    }

    fn finish_lasso(&mut self, item_pos: Point, p: Pointer) {
        let lasso = std::mem::take(&mut self.lasso);
        self.set_gesture(Gesture::None);
        self.request_full_repaint();
        if self.lasso_length < TAP_LENGTH {
            self.select_tap(item_pos, p);
            return;
        }
        let scene: Vec<Point> = lasso.into_iter().map(|pt| self.to_scene(pt)).collect();
        let bounds = polygon_bounds(&scene);
        let mut hit = Vec::new();
        for (i, e) in self.doc.strokes.iter().enumerate() {
            if e.id.is_empty() || e.locked || !self.prepared[i].bounds.intersects(&bounds) {
                continue;
            }
            if lasso_selects(e, &scene) {
                hit.push(e.id.clone());
            }
        }
        let mut chosen: HashSet<String> = selection_closure(&self.doc, &hit).into_iter().collect();
        if p.modifiers.shift {
            chosen.extend(self.selected.iter().cloned());
        }
        self.set_selection(chosen);
    }

    fn move_selection_to(&mut self, item_pos: Point) {
        if self.gesture != Gesture::Move {
            return;
        }
        self.move_delta = item_pos - self.gesture_start;
        self.last_item_pos = item_pos;
        self.request_full_repaint();
        self.events.push(CanvasEvent::SelectionChanged);
    }

    fn finish_move(&mut self, item_pos: Point, p: Pointer) {
        let delta = std::mem::take(&mut self.move_delta);
        self.set_gesture(Gesture::None);
        if delta.x.hypot(delta.y) < MIN_SHAPE {
            self.invalidate_cache();
            self.events.push(CanvasEvent::SelectionChanged);
            self.select_tap(item_pos, p);
            return;
        }
        let ids = self.selected.clone();
        let before = self.doc.strokes.clone();
        let zoom = self.zoom;
        let stamp = self.stamp();
        let moved = self.edit_elements_with_prepared(|doc, prepared_list| {
            move_elements(doc, &ids, delta / zoom, &stamp);
            for ((a, b), prepared) in doc
                .strokes
                .iter()
                .zip(before.iter())
                .zip(prepared_list.iter_mut())
            {
                if a.r#type != ElementType::Freedraw
                    || a.version == b.version
                    || a.id != b.id
                    || a.points.len() != b.points.len()
                    || a.points.is_empty()
                    || prepared.version != b.version
                    || prepared.nonce != b.version_nonce
                    || prepared.updated != b.updated
                {
                    continue;
                }
                let shift =
                    Point::new(a.points[0].x - b.points[0].x, a.points[0].y - b.points[0].y);
                translate_path(&mut prepared.ink, shift);
                translate_path(&mut prepared.area, shift);
                prepared.bounds.translate(shift);
                prepared.version = a.version;
                prepared.nonce = a.version_nonce;
                prepared.updated = a.updated;
            }
        });
        if !moved {
            self.invalidate_cache();
        }
        self.events.push(CanvasEvent::SelectionChanged);
    }

    fn resize_selection_to(&mut self, item_pos: Point, p: Pointer) {
        if self.gesture != Gesture::Resize {
            return;
        }
        let Some(FrameHandle::Resize(handle)) = self.transform_handle else {
            return;
        };
        self.last_item_pos = item_pos;
        let frame = self.transform_frame;
        let drag = rotate_point(
            (item_pos - self.gesture_start) / self.zoom,
            Point::default(),
            -frame.angle,
        );
        let proportional = frame.fixed_shape || (frame.proportional != p.modifiers.shift);
        self.resize_to = resized_frame(
            &frame.r#box,
            handle,
            drag,
            proportional,
            MIN_RESIZED_SIDE / self.zoom,
        );
        let from = frame.r#box;
        let pivot = from.center();
        let sx = if from.width() > 0.0 {
            self.resize_to.width() / from.width()
        } else {
            1.0
        };
        let sy = if from.height() > 0.0 {
            self.resize_to.height() / from.height()
        } else {
            1.0
        };
        let mut t = Affine2D::identity();
        t.translate(pivot.x, pivot.y);
        t.rotate_radians(frame.angle);
        t.translate(-pivot.x, -pivot.y);
        t.translate(self.resize_to.left(), self.resize_to.top());
        t.scale(sx, sy);
        t.translate(-from.left(), -from.top());
        t.translate(pivot.x, pivot.y);
        t.rotate_radians(-frame.angle);
        t.translate(-pivot.x, -pivot.y);
        self.gesture_transform = t;
        self.request_full_repaint();
    }

    fn finish_resize(&mut self) {
        let from = self.transform_frame.r#box;
        let to = self.resize_to;
        let angle = self.transform_frame.angle;
        self.set_gesture(Gesture::None);
        let ids = self.selected.clone();
        let metrics = self.text_metrics();
        let stamp = self.stamp();
        if !self
            .edit_elements(|doc| resize_elements(doc, &ids, &from, &to, angle, &metrics, &stamp))
        {
            self.invalidate_cache();
        }
        self.events.push(CanvasEvent::SelectionChanged);
    }

    fn rotate_selection_to(&mut self, item_pos: Point, p: Pointer) {
        if self.gesture != Gesture::Rotate {
            return;
        }
        self.last_item_pos = item_pos;
        let frame = self.transform_frame;
        let pivot = frame.r#box.center();
        let centre = self.to_item(pivot);
        let bearing = |at: Point| (at.y - centre.y).atan2(at.x - centre.x);
        let mut by = bearing(item_pos) - bearing(self.gesture_start);
        if p.modifiers.shift {
            let step = PI / 12.0;
            by = ((frame.angle + by) / step).round() * step - frame.angle;
        }
        self.rotate_by = by;
        let mut t = Affine2D::identity();
        t.translate(pivot.x, pivot.y);
        t.rotate_radians(by);
        t.translate(-pivot.x, -pivot.y);
        self.gesture_transform = t;
        self.request_full_repaint();
    }

    fn finish_rotate(&mut self) {
        let pivot = self.transform_frame.r#box.center();
        let by = self.rotate_by;
        self.set_gesture(Gesture::None);
        let ids = self.selected.clone();
        let stamp = self.stamp();
        if !self.edit_elements(|doc| rotate_elements(doc, &ids, pivot, by, &stamp)) {
            self.invalidate_cache();
        }
        self.events.push(CanvasEvent::SelectionChanged);
    }

    pub(super) fn update_select_cursor(&mut self, item_pos: Point) {
        if self.pan_mode || self.busy() {
            return;
        }
        let mut shape = CursorShape::Arrow;
        let frame = self.selection_frame();
        if frame.valid {
            match self.frame_handle_at(&frame, item_pos, false) {
                Some(FrameHandle::Rotate) => {
                    shape = CursorShape::PointingHand;
                }
                Some(FrameHandle::Resize(handle)) => {
                    let centre = self.to_item(frame.r#box.center());
                    let mut degrees = 0.0;
                    for (kind, at) in self.frame_handles(&frame) {
                        if kind == handle {
                            degrees = (at.y - centre.y).atan2(at.x - centre.x) * 180.0 / PI;
                        }
                    }
                    let line = (degrees + 180.0).rem_euclid(180.0);
                    shape = if !(22.5..157.5).contains(&line) {
                        CursorShape::SizeHor
                    } else if line < 67.5 {
                        CursorShape::SizeFDiag
                    } else if line < 112.5 {
                        CursorShape::SizeVer
                    } else {
                        CursorShape::SizeBDiag
                    };
                }
                None => {
                    let local =
                        rotate_point(self.to_scene(item_pos), frame.r#box.center(), -frame.angle);
                    if self.padded_frame(&frame).contains(local) {
                        shape = CursorShape::SizeAll;
                    }
                }
            }
        }
        self.cursor = Some(shape);
    }

    fn element_at(&self, item_pos: Point, p: Pointer) -> Option<usize> {
        let scene = self.to_scene(item_pos);
        let tolerance = if p.touch || p.stylus {
            TOUCH_TAP_TOLERANCE
        } else {
            TAP_TOLERANCE
        } / self.zoom;
        for (i, e) in self.doc.strokes.iter().enumerate().rev() {
            if e.id.is_empty() || e.locked {
                continue;
            }
            if !self.prepared[i]
                .bounds
                .adjusted(-tolerance, -tolerance, tolerance, tolerance)
                .contains(scene)
            {
                continue;
            }
            if hit_test(e, scene, tolerance) && !is_locked(&self.doc, e) {
                return Some(i);
            }
        }
        None
    }

    fn text_target_at(&self, item_pos: Point, p: Pointer) -> Option<usize> {
        if let Some(hit) = self.element_at(item_pos, p) {
            let e = &self.doc.strokes[hit];
            if e.r#type == ElementType::Text || holds_label(e) {
                return Some(hit);
            }
        }
        let scene = self.to_scene(item_pos);
        for (i, e) in self.doc.strokes.iter().enumerate().rev() {
            if e.id.is_empty() || e.locked || !holds_label(e) {
                continue;
            }
            let local = rotate_point(scene, element_center(e), -e.angle);
            let inside = if is_shape(e.r#type) {
                e.r#box.contains(local)
            } else {
                point_in_polygon(local, &polygon_of(e))
            };
            if inside {
                return Some(i);
            }
        }
        None
    }

    fn select_tap(&mut self, item_pos: Point, p: Pointer) {
        let now = self.host.monotonic_ms();
        let twice = self.last_tap_ms.is_some_and(|t| {
            now.saturating_sub(t) < DOUBLE_TAP_INTERVAL_MS
                && distance(self.last_tap_pos, item_pos) < DOUBLE_TAP_DISTANCE
        });
        self.last_tap_ms = Some(now);
        self.last_tap_pos = item_pos;
        let shift = p.modifiers.shift;
        if twice
            && !shift
            && let Some(target) = self.text_target_at(item_pos, p)
        {
            self.last_tap_ms = None;
            self.request_text_edit(Some(target), self.to_scene(item_pos));
            return;
        }
        let Some(i) = self.element_at(item_pos, p) else {
            if !shift {
                self.set_selection(HashSet::new());
            }
            return;
        };
        let mut chosen: HashSet<String> =
            selection_closure(&self.doc, std::slice::from_ref(&self.doc.strokes[i].id))
                .into_iter()
                .collect();
        if shift {
            if chosen.is_subset(&self.selected) {
                chosen = self.selected.difference(&chosen).cloned().collect();
            } else {
                chosen.extend(self.selected.iter().cloned());
            }
        }
        self.set_selection(chosen);
    }

    fn begin_shape(&mut self, item_pos: Point) {
        self.gesture_start = item_pos;
        self.live_shape_shown = false;
        self.set_gesture(Gesture::Shape);
    }

    fn shape_to(&mut self, item_pos: Point, p: Pointer) {
        if self.gesture != Gesture::Shape {
            return;
        }
        self.last_item_pos = item_pos;
        let preview = EditStamp {
            now: 0,
            random: None,
            new_id: Some(Box::new(|| "~".to_owned())),
        };
        let style = ShapeStyle {
            color: self.color.hex_rgb(),
            width: qclamp(self.pen_width * 2.0, 0.5, 40.0),
            rounded: true,
        };
        let constrain = p.modifiers.shift;
        let from = clamped_to_limit(self.to_scene(self.gesture_start));
        let to = clamped_to_limit(self.to_scene(item_pos));
        self.live_shape = match polygon_kind_from_name(&self.tool) {
            Some(kind) => new_polygon(kind, from, to, constrain, &style, &preview),
            None => new_shape(
                shape_type(&self.tool),
                from,
                to,
                constrain,
                &style,
                &preview,
            ),
        };
        self.live_shape_shown = distance(self.gesture_start, item_pos) >= MIN_SHAPE;
        self.request_full_repaint();
    }

    fn finish_shape(&mut self) {
        let shown = std::mem::take(&mut self.live_shape_shown);
        self.set_gesture(Gesture::None);
        self.request_full_repaint();
        if !shown {
            return;
        }
        let mut shape = self.live_shape.clone();
        let s = self.stamp();
        shape.id = s.new_id.as_ref().map_or_else(new_element_id, |f| f());
        let nonce = || {
            let r = s.random.as_ref().map_or(1, |f| f());
            (r % 2_147_483_647).max(1) as i32
        };
        shape.seed = nonce();
        shape.version_nonce = nonce();
        shape.updated = s.now;
        self.edit_elements(|doc| doc.strokes.push(shape));
    }

    fn finish_tap(&mut self, item_pos: Point, p: Pointer) {
        self.set_gesture(Gesture::None);
        if distance(self.gesture_start, item_pos) < TAP_LENGTH {
            let target = self.text_target_at(item_pos, p);
            self.request_text_edit(target, self.to_scene(item_pos));
        }
    }

    // --- Text ---------------------------------------------------------------------------------

    fn request_text_edit(&mut self, index: Option<usize>, scene: Point) {
        if !self.editable {
            return;
        }
        self.end_text_edit();
        let mut text_idx: Option<usize> = None;
        let mut shape_idx: Option<usize> = None;
        if let Some(i) = index {
            let e = &self.doc.strokes[i];
            if e.r#type == ElementType::Text {
                text_idx = Some(i);
                if let Some(c) = index_of_element(&self.doc, &e.container_id)
                    && holds_label(&self.doc.strokes[c])
                {
                    shape_idx = Some(c);
                }
            } else {
                shape_idx = Some(i);
                if !e.id.is_empty() {
                    for (k, t) in self.doc.strokes.iter().enumerate() {
                        if t.r#type == ElementType::Text && t.container_id == e.id {
                            text_idx = Some(k);
                        }
                    }
                }
            }
        }
        let text_el = text_idx.map(|i| &self.doc.strokes[i]);
        let shape_el = shape_idx.map(|i| &self.doc.strokes[i]);
        let stored = text_el.map_or_else(|| self.color.hex_rgb(), |t| t.color.clone());
        let parsed_stored = Color::from_css_hex(&stored)
            .or_else(|| Color::from_qt_string(&stored))
            .unwrap_or(self.color);
        let fonts = self.host.text_fonts();
        let default_sans = self.host.default_sans_font();
        let default_mono = self.host.default_mono_font();
        let font_family = fonts.family_for(
            text_el.map_or(2, |t| t.font_family),
            &default_sans,
            &default_mono,
        );
        let (scene_x, scene_y, width, align, valign) = if let Some(shape) = shape_el {
            let w = qmax(1.0, label_max_width(shape));
            let centre = label_center(shape);
            (
                centre.x - w / 2.0,
                centre.y,
                w,
                TextAlign::Center,
                VerticalAlign::Middle,
            )
        } else if let Some(t) = text_el {
            (
                t.r#box.left(),
                t.r#box.top(),
                if t.auto_resize { 0.0 } else { t.r#box.width() },
                t.text_align,
                VerticalAlign::Top,
            )
        } else {
            (
                scene.x,
                scene.y - self.font_size * NEW_TEXT_LINE_HEIGHT / 2.0,
                0.0,
                TextAlign::Left,
                VerticalAlign::Top,
            )
        };
        let req = TextEditRequest {
            id: text_el.map_or_default(|t| t.id.clone()),
            container_id: shape_el.map_or_default(|s| s.id.clone()),
            scene_x,
            scene_y,
            width,
            text: text_el.map_or_default(editable_text),
            font_size: text_el.map_or(self.font_size, |t| t.font_size),
            font_family,
            color: self.display_color(parsed_stored, false),
            stored_color: stored,
            align,
            valign,
        };
        self.text_edit_key = req.id.clone();
        self.text_editing = true;
        self.invalidate_cache();
        self.events.push(CanvasEvent::TextEditingChanged);
        self.text_request = Some(req.clone());
        self.events.push(CanvasEvent::TextEditRequested(req));
    }

    pub(super) fn end_text_edit(&mut self) {
        if !self.text_editing {
            return;
        }
        self.text_editing = false;
        self.text_edit_key.clear();
        self.invalidate_cache();
        self.events.push(CanvasEvent::TextEditingChanged);
    }

    pub fn edit_text(&mut self, id: &str) {
        if let Some(i) = index_of_element(&self.doc, id) {
            let center = self.doc.strokes[i].r#box.center();
            self.request_text_edit(Some(i), center);
        }
    }

    pub fn commit_text(&mut self, request: &TextEditRequest, text: &str) {
        self.end_text_edit();
        if !self.editable {
            return;
        }
        let metrics = self.text_metrics();
        let stored = Color::from_css_hex(&request.stored_color)
            .or_else(|| Color::from_qt_string(&request.stored_color))
            .unwrap_or(self.color);
        let requested_size = if request.font_size.is_finite() && request.font_size > 0.0 {
            request.font_size
        } else {
            self.font_size
        };
        let style = TextStyle {
            color: stored.hex_rgb(),
            font_size: qclamp(requested_size, 1.0, 1000.0),
            ..TextStyle::default()
        };
        let stamp = self.stamp();
        if !request.id.is_empty() {
            let id = request.id.clone();
            self.edit_elements(|doc| set_text(doc, &id, text, &metrics, &stamp));
        } else if !request.container_id.is_empty() {
            let container_id = request.container_id.clone();
            self.edit_elements(|doc| {
                add_label(doc, &container_id, text, &style, &metrics, &stamp);
            });
        } else if !qt_trimmed(text).is_empty() {
            let at = Point::new(request.scene_x, request.scene_y);
            if !at.x.is_finite() || !at.y.is_finite() {
                return;
            }
            self.edit_elements(|doc| {
                let mut t = new_text(clamped_to_limit(at), text, &style, &metrics, &stamp);
                t.r#box = box_within_limit(&t.r#box);
                doc.strokes.push(t);
            });
        }
    }

    pub fn cancel_text(&mut self) {
        self.end_text_edit();
    }

    pub fn ensure_visible(&mut self, scene_rect: Rect, bottom_inset: f64) {
        if !scene_rect.is_valid() || self.size.width <= 0.0 || self.size.height <= 0.0 {
            return;
        }
        let margin = 8.0;
        let r = self.scene_to_item().map_rect(&scene_rect);
        let bottom = self.size.height - qmax(0.0, bottom_inset) - margin;
        let mut dx = 0.0;
        let mut dy = 0.0;
        if r.bottom() > bottom {
            dy = r.bottom() - bottom;
        }
        if r.top() - dy < margin {
            dy = r.top() - margin;
        }
        if r.right() > self.size.width - margin {
            dx = r.right() - (self.size.width - margin);
        }
        if r.left() - dx < margin {
            dx = r.left() - margin;
        }
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        self.center += Point::new(dx, dy) / self.zoom;
        self.view_moved(true);
    }
}
