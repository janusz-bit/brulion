//! [`CanvasEditor`]'s pointer input (`canvaseditor_input.cpp`): mouse, hover, wheel, native
//! pinch/smart-zoom gestures, and touch (single-finger tap/double-tap/long-press/pan/move/resize/
//! band/connect and two-finger pinch).

use std::collections::HashSet;

use brulion_canvas::{
    Edge, MIN_NODE_SIZE, Side, TEXT_TYPE, add_node, anchor, connect_nodes, default_size, edge_at,
    edge_shape_between, loose_shape, make_text_node, move_nodes, nearest_side, node_at, node_rect,
    nodes_in, set_node_rect, side_from, side_name, svg_path, with_group_contents,
};
use brulion_qt::geom::{Point, Rect, fuzzy_compare};

use super::{CanvasEditor, Gesture, Hit, Part, ResizeEdges, make_id_source, rect_centered_at};
use crate::events::{CanvasEvent, CursorShape, Modifiers, MouseButton};
use crate::models::arrows_path;

/// State of one touch contact (`QEventPoint::State`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TouchPointState {
    Pressed,
    Updated,
    Stationary,
    Released,
}

/// One contact in a [`TouchEvent`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchPoint {
    pub position: Point,
    pub state: TouchPointState,
}

/// A multi-touch update (`QTouchEvent`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TouchEvent {
    pub points: Vec<TouchPoint>,
    pub modifiers: Modifiers,
    /// True for `QEvent::TouchCancel`.
    pub cancelled: bool,
    /// Monotonic timestamp in milliseconds (drives touch double-tap detection; R7).
    pub time_ms: u64,
}

/// A mouse wheel or two-finger touchpad scroll event (`QWheelEvent`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WheelEvent {
    pub position: Point,
    pub pixel_delta: Point,
    pub angle_delta: Point,
    pub modifiers: Modifiers,
}

/// A native touchpad gesture (`QNativeGestureEvent`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NativeGesture {
    /// `Qt::ZoomNativeGesture` (magnification delta `value` at `position`).
    Zoom { value: f64, position: Point },
    /// `Qt::SmartZoomNativeGesture`.
    SmartZoom,
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn resize_cursor(edges: ResizeEdges) -> CursorShape {
    if (edges.left && edges.top) || (edges.right && edges.bottom) {
        CursorShape::SizeFDiag
    } else if (edges.right && edges.top) || (edges.left && edges.bottom) {
        CursorShape::SizeBDiag
    } else if edges.left || edges.right {
        CursorShape::SizeHor
    } else {
        CursorShape::SizeVer
    }
}

/// The side a new card dropped at the end of an edge receives it on: facing the start.
fn opposite_side(side: &str) -> &'static str {
    match side {
        "left" => "right",
        "right" => "left",
        "top" => "bottom",
        _ => "top",
    }
}

impl CanvasEditor {
    fn hit_at(&self, item_pos: Point) -> Hit {
        let p = self.to_canvas(item_pos.x, item_pos.y);
        let r = self.handle_radius / self.zoom;
        let single = if self.sel_nodes.len() == 1 && self.sel_edges.is_empty() {
            self.sel_nodes.iter().next().map(String::as_str)
        } else {
            None
        };

        // Side handles of the card under the pointer and of the single selected card.
        for id in [self.hover_node.as_str(), single.unwrap_or("")] {
            if id.is_empty() || id == self.editing_node {
                continue;
            }
            let Some(n) = self.canvas.node(id) else {
                continue;
            };
            let rect = node_rect(n);
            for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
                if distance(p, anchor(&rect, side)) <= r {
                    return Hit {
                        part: Part::Handle,
                        node: id.to_owned(),
                        side: side_name(side).to_owned(),
                        ..Hit::default()
                    };
                }
            }
        }

        // Resize edges and corners of the single selected card.
        if let Some(single_id) = single
            && !single_id.is_empty()
            && single_id != self.editing_node
            && let Some(n) = self.canvas.node(single_id)
        {
            let rect = node_rect(n);
            let band = r * 0.8;
            if rect.adjusted(-band, -band, band, band).contains(p) {
                let edges = ResizeEdges {
                    left: (p.x - rect.left()).abs() <= band,
                    right: (p.x - rect.right()).abs() <= band,
                    top: (p.y - rect.top()).abs() <= band,
                    bottom: (p.y - rect.bottom()).abs() <= band,
                };
                // A group's top edge is where it is dragged by (its label above it moves it too).
                if !edges.is_empty() && !(n.is_group() && edges.is_top_only()) {
                    return Hit {
                        part: Part::Resize,
                        node: single_id.to_owned(),
                        edges,
                        ..Hit::default()
                    };
                }
            }
        }

        if let Some(i) = node_at(&self.canvas, p, true, 14.0 / self.zoom) {
            return Hit {
                part: Part::Body,
                node: self.canvas.nodes[i].id.clone(),
                ..Hit::default()
            };
        }
        if let Some(e) = edge_at(&self.canvas, p, r) {
            return Hit {
                part: Part::Body,
                edge: self.canvas.edges[e].id.clone(),
                ..Hit::default()
            };
        }
        Hit::default()
    }

    fn set_gesture(&mut self, g: Gesture) {
        if self.gesture == g {
            return;
        }
        self.gesture = g;
        self.emit(CanvasEvent::GestureChanged);
    }

    fn press_at(&mut self, pos: Point, button: MouseButton, modifiers: Modifiers, touch: bool) {
        self.view_animation_active = false;
        self.press_pos = pos;
        self.last_pos = pos;
        self.press_canvas = self.to_canvas(pos.x, pos.y);
        self.press_modifiers = modifiers;
        self.press_button = button;
        self.press_touch = touch;
        self.long_pressed = false;
        self.press_hit = Hit::default();

        if button == MouseButton::Middle || (self.pan_mode && button == MouseButton::Left) {
            self.set_cursor(CursorShape::ClosedHand);
            self.set_gesture(Gesture::Pan);
            return;
        }

        let h = self.hit_at(pos);
        self.press_hit = h.clone();
        if button == MouseButton::Right {
            self.set_gesture(Gesture::Press);
            return;
        }
        if h.part == Part::Handle {
            self.connect_from = h.node;
            self.connect_side = h.side;
            self.set_gesture(Gesture::Connect);
            self.update_connect(pos);
            return;
        }
        if h.part == Part::Resize {
            self.gesture_start = self.canvas.clone();
            if let Some(n) = self.canvas.node(&h.node) {
                self.resize_start = node_rect(n);
            }
            self.set_gesture(Gesture::Resize);
            return;
        }

        let adding = modifiers.any_add_modifier() || self.select_mode;
        if !h.node.is_empty() {
            self.press_selected = self.sel_nodes.contains(&h.node);
            // A finger on an unselected card pans the canvas (a tap selects it).
            if !self.press_selected && (!touch || self.select_mode) {
                let mut nodes = if adding {
                    self.sel_nodes.clone()
                } else {
                    HashSet::new()
                };
                let edges = if adding {
                    self.sel_edges.clone()
                } else {
                    HashSet::new()
                };
                nodes.insert(h.node);
                self.set_selection(nodes, edges);
            }
        } else if !h.edge.is_empty() {
            self.press_selected = self.sel_edges.contains(&h.edge);
            if !self.press_selected && !touch {
                let nodes = if adding {
                    self.sel_nodes.clone()
                } else {
                    HashSet::new()
                };
                let mut edges = if adding {
                    self.sel_edges.clone()
                } else {
                    HashSet::new()
                };
                edges.insert(h.edge);
                self.set_selection(nodes, edges);
            }
        }
        self.set_gesture(Gesture::Press);
        if touch {
            self.long_press_active = true;
        }
    }

    fn begin_move(&mut self) {
        self.gesture_start = self.canvas.clone();
        self.moving = with_group_contents(&self.canvas, &self.sel_nodes);
        self.set_cursor(CursorShape::SizeAll);
        self.set_gesture(Gesture::Move);
    }

    fn move_to(&mut self, pos: Point) {
        match self.gesture {
            Gesture::None | Gesture::Pinch => return,
            Gesture::Press => {
                let threshold = if self.press_touch { 10.0 } else { 4.0 };
                if distance(pos, self.press_pos) < threshold {
                    return;
                }
                self.long_press_active = false;
                if self.press_button == MouseButton::Right || self.long_pressed {
                    return;
                }
                let node_pressed = !self.press_hit.node.is_empty();
                let node_selected = node_pressed && self.sel_nodes.contains(&self.press_hit.node);
                if node_selected && (!self.press_touch || self.press_selected || self.select_mode) {
                    self.begin_move();
                } else if !node_pressed && (!self.press_touch || self.select_mode) {
                    let adding = self.press_modifiers.any_band_modifier() || self.select_mode;
                    self.band_base = if adding {
                        self.sel_nodes.clone()
                    } else {
                        HashSet::new()
                    };
                    if !adding {
                        self.set_selection(HashSet::new(), HashSet::new());
                    }
                    self.set_gesture(Gesture::Band);
                } else {
                    self.set_cursor(CursorShape::ClosedHand);
                    self.set_gesture(Gesture::Pan);
                }
                self.move_to(pos);
                return;
            }
            Gesture::Move => {
                let delta = (pos - self.press_pos) / self.zoom;
                let next = move_nodes(self.gesture_start.clone(), &self.moving, delta);
                self.set_document(next);
            }
            Gesture::Resize => {
                let d = (pos - self.press_pos) / self.zoom;
                let mut left = self.resize_start.left();
                let mut right = self.resize_start.right();
                let mut top = self.resize_start.top();
                let mut bottom = self.resize_start.bottom();
                let edges = self.press_hit.edges;
                let min = MIN_NODE_SIZE;
                if edges.left {
                    left = (left + d.x).min(right - min);
                }
                if edges.right {
                    right = (right + d.x).max(left + min);
                }
                if edges.top {
                    top = (top + d.y).min(bottom - min);
                }
                if edges.bottom {
                    bottom = (bottom + d.y).max(top + min);
                }
                let r = Rect::new(left, top, right - left, bottom - top);
                let next = set_node_rect(self.gesture_start.clone(), &self.press_hit.node, &r);
                self.set_document(next);
            }
            Gesture::Band => {
                self.last_pos = pos;
                let band =
                    Rect::from_points(self.press_canvas, self.to_canvas(pos.x, pos.y)).normalized();
                let mut nodes = self.band_base.clone();
                // Cards the band touches; a group only once the band holds the whole group.
                let touched = nodes_in(&self.canvas, &band, false);
                for n in &self.canvas.nodes {
                    if !touched.contains(&n.id) {
                        continue;
                    }
                    if !n.is_group() || band.contains_rect(&node_rect(n)) {
                        nodes.insert(n.id.clone());
                    }
                }
                self.set_selection(nodes, HashSet::new());
                self.emit(CanvasEvent::GestureChanged);
            }
            Gesture::Connect => {
                self.update_connect(pos);
            }
            Gesture::Pan => {
                let d = pos - self.last_pos;
                self.last_pos = pos;
                self.set_view(self.zoom, self.pan + d);
            }
        }
        self.last_pos = pos;
    }

    fn release_at(
        &mut self,
        pos: Point,
        button: MouseButton,
        modifiers: Modifiers,
        touch: bool,
        time_ms: u64,
    ) {
        self.long_press_active = false;
        let g = self.gesture;
        let h = self.press_hit.clone();
        self.set_gesture(Gesture::None);
        self.set_cursor(CursorShape::Unset);
        match g {
            Gesture::Press => {
                if !self.long_pressed {
                    let c = self.to_canvas(pos.x, pos.y);
                    if button == MouseButton::Right {
                        if !h.node.is_empty() && !self.sel_nodes.contains(&h.node) {
                            self.set_selection(HashSet::from([h.node.clone()]), HashSet::new());
                        } else if !h.edge.is_empty() && !self.sel_edges.contains(&h.edge) {
                            self.set_selection(HashSet::new(), HashSet::from([h.edge.clone()]));
                        } else if h.node.is_empty() && h.edge.is_empty() {
                            self.set_selection(HashSet::new(), HashSet::new());
                        }
                        self.emit(CanvasEvent::ContextMenuRequested {
                            node_id: h.node,
                            edge_id: h.edge,
                            x: pos.x,
                            y: pos.y,
                        });
                    } else {
                        let adding = modifiers.any_add_modifier() || self.select_mode;
                        if !h.node.is_empty() {
                            if adding && self.press_selected {
                                let mut nodes = self.sel_nodes.clone();
                                nodes.remove(&h.node);
                                let edges = self.sel_edges.clone();
                                self.set_selection(nodes, edges);
                            } else if adding {
                                let mut nodes = self.sel_nodes.clone();
                                nodes.insert(h.node.clone());
                                let edges = self.sel_edges.clone();
                                self.set_selection(nodes, edges);
                            } else {
                                self.set_selection(HashSet::from([h.node.clone()]), HashSet::new());
                            }
                        } else if !h.edge.is_empty() {
                            if adding && self.press_selected {
                                let nodes = self.sel_nodes.clone();
                                let mut edges = self.sel_edges.clone();
                                edges.remove(&h.edge);
                                self.set_selection(nodes, edges);
                            } else if !adding {
                                self.set_selection(HashSet::new(), HashSet::from([h.edge.clone()]));
                            } else {
                                let nodes = self.sel_nodes.clone();
                                let mut edges = self.sel_edges.clone();
                                edges.insert(h.edge.clone());
                                self.set_selection(nodes, edges);
                            }
                        } else if !adding {
                            self.set_selection(HashSet::new(), HashSet::new());
                        }
                        self.emit(CanvasEvent::Tapped {
                            node_id: h.node.clone(),
                            x: c.x,
                            y: c.y,
                            button,
                            modifiers,
                        });
                        if touch {
                            if let Some(prev) = self.last_tap_ms
                                && time_ms >= prev
                                && (time_ms - prev) < Self::DOUBLE_TAP_MS
                                && distance(pos, self.last_tap_pos) < 24.0
                            {
                                self.last_tap_ms = None;
                                self.emit(CanvasEvent::DoubleTapped {
                                    node_id: h.node,
                                    edge_id: h.edge,
                                    x: c.x,
                                    y: c.y,
                                });
                            } else {
                                self.last_tap_ms = Some(time_ms);
                                self.last_tap_pos = pos;
                            }
                        }
                    }
                }
            }
            Gesture::Move | Gesture::Resize => {
                if !self.canvas.same_content(&self.gesture_start) {
                    let before = std::mem::take(&mut self.gesture_start);
                    self.push_undo(before);
                    self.set_modified(true);
                    self.emit(CanvasEvent::ContentChanged);
                }
                self.moving.clear();
            }
            Gesture::Band => self.emit(CanvasEvent::GestureChanged),
            Gesture::Connect => self.finish_connect(pos),
            Gesture::Pan | Gesture::Pinch | Gesture::None => {}
        }
        self.emit(CanvasEvent::SelectionGeometryChanged);
        self.take_pending_external();
    }

    fn update_connect(&mut self, pos: Point) {
        let Some(from_rect) = self.canvas.node(&self.connect_from).map(node_rect) else {
            return;
        };
        let p = self.to_canvas(pos.x, pos.y);
        let at = node_at(&self.canvas, p, false, 0.0);
        let mut target = at
            .map(|i| self.canvas.nodes[i].id.clone())
            .unwrap_or_default();
        if target == self.connect_from {
            target.clear();
        }
        let shape = if let Some(i) = at
            && !target.is_empty()
        {
            let to_rect = node_rect(&self.canvas.nodes[i]);
            let e = Edge {
                from_side: self.connect_side.clone(),
                to_side: side_name(nearest_side(&to_rect, p)).to_owned(),
                ..Edge::default()
            };
            edge_shape_between(&e, &from_rect, &to_rect)
        } else {
            loose_shape(
                &from_rect,
                side_from(&self.connect_side).unwrap_or(Side::Right),
                p,
            )
        };
        self.connect_path = svg_path(&shape);
        self.connect_arrow = arrows_path(&shape.start_arrow, &shape.end_arrow);
        self.connect_target = target;
        self.emit(CanvasEvent::GestureChanged);
    }

    fn finish_connect(&mut self, pos: Point) {
        let from = std::mem::take(&mut self.connect_from);
        let from_side = std::mem::take(&mut self.connect_side);
        self.connect_path.clear();
        self.connect_arrow.clear();
        let target = std::mem::take(&mut self.connect_target);
        self.emit(CanvasEvent::GestureChanged);
        if self.canvas.node(&from).is_none() {
            return;
        }
        let p = self.to_canvas(pos.x, pos.y);
        if !target.is_empty() {
            let Some(t_rect) = self.canvas.node(&target).map(node_rect) else {
                return;
            };
            let to_side = side_name(nearest_side(&t_rect, p));
            let (next, id) = connect_nodes(
                self.canvas.clone(),
                &from,
                &from_side,
                &target,
                to_side,
                &mut make_id_source(&mut self.id_source),
            );
            self.apply(next, true);
            if let Some(id) = id {
                self.set_selection(HashSet::new(), HashSet::from([id]));
            }
            return;
        }
        // Dropped on empty canvas away from the card: create a new text card and connect it.
        if distance(pos, self.press_pos) < 30.0 {
            return;
        }
        let size = default_size(TEXT_TYPE, "");
        let to_side = opposite_side(&from_side);
        let r = rect_centered_at(p, size);
        let side = side_from(to_side).unwrap_or(Side::Left);
        let anchor_offset = anchor(&r, side) - r.center();
        let placed = rect_centered_at(p - anchor_offset, size);
        let card = make_text_node("", &placed, &mut make_id_source(&mut self.id_source));
        let next = add_node(self.canvas.clone(), card);
        let id = next.nodes.last().expect("added node").id.clone();
        let (next, _) = connect_nodes(
            next,
            &from,
            &from_side,
            &id,
            to_side,
            &mut make_id_source(&mut self.id_source),
        );
        self.apply(next, true);
        self.set_selection(HashSet::from([id.clone()]), HashSet::new());
        self.emit(CanvasEvent::EditRequested { node_id: id });
    }

    /// Cancel an in-progress gesture (e.g. Escape); returns `false` when no gesture is active.
    pub fn cancel_gesture(&mut self) -> bool {
        match self.gesture {
            Gesture::Move | Gesture::Resize => {
                let start = std::mem::take(&mut self.gesture_start);
                self.set_document(start);
                self.moving.clear();
            }
            Gesture::Connect => {
                self.connect_from.clear();
                self.connect_side.clear();
                self.connect_path.clear();
                self.connect_arrow.clear();
                self.connect_target.clear();
            }
            Gesture::Band | Gesture::Press | Gesture::Pan | Gesture::Pinch => {}
            Gesture::None => return false,
        }
        self.long_press_active = false;
        self.set_gesture(Gesture::None);
        self.set_cursor(CursorShape::Unset);
        self.take_pending_external();
        true
    }

    fn update_hover(&mut self, pos: Point) {
        self.pointer = Some(pos);
        if self.gesture != Gesture::None {
            return;
        }
        let h = self.hit_at(pos);
        if h.node != self.hover_node {
            self.hover_node = h.node;
            self.emit(CanvasEvent::HoverChanged);
        }
        if self.pan_mode {
            self.set_cursor(CursorShape::OpenHand);
        } else if h.part == Part::Handle {
            self.set_cursor(CursorShape::Cross);
        } else if h.part == Part::Resize {
            self.set_cursor(resize_cursor(h.edges));
        } else {
            self.set_cursor(CursorShape::Unset);
        }
    }

    /// Fire the touch long-press timer after [`Self::LONG_PRESS_MS`] ms.
    pub fn fire_long_press(&mut self) {
        if !self.long_press_active {
            return;
        }
        self.long_press_active = false;
        if self.gesture != Gesture::Press || !self.press_touch {
            return;
        }
        self.long_pressed = true;
        let h = self.press_hit.clone();
        if !h.node.is_empty() && !self.sel_nodes.contains(&h.node) {
            self.set_selection(HashSet::from([h.node.clone()]), HashSet::new());
        } else if !h.edge.is_empty() && !self.sel_edges.contains(&h.edge) {
            self.set_selection(HashSet::new(), HashSet::from([h.edge.clone()]));
        }
        self.emit(CanvasEvent::ContextMenuRequested {
            node_id: h.node,
            edge_id: h.edge,
            x: self.press_pos.x,
            y: self.press_pos.y,
        });
    }

    // ---- Public pointer events ------------------------------------------------------------------

    pub fn mouse_press(&mut self, pos: Point, button: MouseButton, modifiers: Modifiers) {
        if self.gesture != Gesture::None {
            return;
        }
        self.press_at(pos, button, modifiers, false);
    }

    pub fn mouse_move(&mut self, pos: Point) {
        self.pointer = Some(pos);
        self.move_to(pos);
    }

    pub fn mouse_release(&mut self, pos: Point, button: MouseButton, modifiers: Modifiers) {
        if button != self.press_button {
            return;
        }
        self.release_at(pos, button, modifiers, false, 0);
        self.update_hover(pos);
    }

    pub fn mouse_double_click(&mut self, pos: Point, button: MouseButton) {
        if button != MouseButton::Left {
            return;
        }
        let h = self.hit_at(pos);
        let c = self.to_canvas(pos.x, pos.y);
        self.press_button = MouseButton::Left;
        self.set_gesture(Gesture::None);
        if h.part != Part::Handle && h.part != Part::Resize {
            self.emit(CanvasEvent::DoubleTapped {
                node_id: h.node,
                edge_id: h.edge,
                x: c.x,
                y: c.y,
            });
        }
    }

    pub fn mouse_ungrab(&mut self) {
        if self.gesture != Gesture::None && self.gesture != Gesture::Pinch && self.touch_points == 0
        {
            self.cancel_gesture();
        }
    }

    pub fn hover_move(&mut self, pos: Point) {
        self.update_hover(pos);
    }

    pub fn hover_leave(&mut self) {
        self.pointer = None;
        if !self.hover_node.is_empty() && self.gesture == Gesture::None {
            self.hover_node.clear();
            self.emit(CanvasEvent::HoverChanged);
        }
    }

    pub fn wheel(&mut self, event: &WheelEvent) {
        self.view_animation_active = false;
        if event.modifiers.ctrl_or_meta() {
            let steps = if event.angle_delta.y != 0.0 {
                event.angle_delta.y
            } else {
                event.pixel_delta.y * 4.0
            };
            self.zoom_by(1.0015_f64.powf(steps), event.position.x, event.position.y);
            return;
        }
        let pixel_is_null = event.pixel_delta.x == 0.0 && event.pixel_delta.y == 0.0;
        let mut delta = if !pixel_is_null {
            event.pixel_delta
        } else {
            event.angle_delta / 120.0 * 60.0
        };
        if event.modifiers.shift && fuzzy_compare(delta.x, 0.0) {
            delta = Point::new(delta.y, 0.0);
        }
        if fuzzy_compare(delta.x, 0.0) && !event.modifiers.shift {
            let node = self.node_at_screen(event.position.x, event.position.y);
            if !node.is_empty() && self.sel_nodes.contains(&node) && self.scrollable.contains(&node)
            {
                self.emit(CanvasEvent::CardScrollRequested {
                    node_id: node,
                    dy: -delta.y / self.zoom,
                });
                return;
            }
        }
        self.pan_by(-delta.x, -delta.y);
    }

    pub fn native_gesture(&mut self, gesture: NativeGesture) -> bool {
        match gesture {
            NativeGesture::Zoom { value, position } => {
                self.zoom_by(1.0 + value, position.x, position.y);
                true
            }
            NativeGesture::SmartZoom => {
                self.zoom_to_fit();
                true
            }
        }
    }

    pub fn touch(&mut self, event: &TouchEvent) {
        if event.cancelled {
            self.touch_ungrab();
            return;
        }
        let down: Vec<&TouchPoint> = event
            .points
            .iter()
            .filter(|p| p.state != TouchPointState::Released)
            .collect();
        self.touch_points = down.len();
        if down.len() >= 2 {
            let a = down[0].position;
            let b = down[1].position;
            let mid = (a + b) / 2.0;
            let d = 1.0_f64.max(distance(a, b));
            if self.gesture != Gesture::Pinch {
                if matches!(
                    self.gesture,
                    Gesture::Move | Gesture::Resize | Gesture::Connect | Gesture::Band
                ) {
                    self.cancel_gesture();
                }
                self.long_press_active = false;
                self.view_animation_active = false;
                self.set_gesture(Gesture::Pinch);
                self.pinch_distance = d;
                self.pinch_zoom = self.zoom;
                self.pinch_canvas = self.to_canvas(mid.x, mid.y);
            } else {
                let z = self.clamp_zoom(self.pinch_zoom * d / self.pinch_distance);
                self.set_view(z, mid - self.pinch_canvas * z);
            }
        } else if down.len() == 1 {
            let p = down[0].position;
            if self.gesture == Gesture::Pinch {
                // One finger lifted: the remaining finger continues panning.
                self.last_pos = p;
                self.press_pos = p;
                self.set_gesture(Gesture::Pan);
            } else if self.gesture == Gesture::None {
                self.press_at(p, MouseButton::Left, event.modifiers, true);
            } else {
                self.move_to(p);
            }
        } else {
            let pos = event.points.first().map_or(self.last_pos, |p| p.position);
            if matches!(self.gesture, Gesture::Pinch | Gesture::Pan) {
                self.set_gesture(Gesture::None);
                self.take_pending_external();
            } else if self.gesture != Gesture::None {
                self.release_at(pos, MouseButton::Left, event.modifiers, true, event.time_ms);
            }
        }
    }

    pub fn touch_ungrab(&mut self) {
        self.touch_points = 0;
        if self.gesture != Gesture::None {
            self.cancel_gesture();
        }
    }
}
