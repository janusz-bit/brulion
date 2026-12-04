//! The container element (`ui/div.h`): a flexbox node with a background, a border, rounded
//! corners and a shadow, children, a click listener, focus and its node of the semantic tree —
//! styled with GPUI-like builder methods over logical pixels (docs/ATRAMENT.md D14).

use atrament_base::{Color, Corners, Edges, Rect};
use atrament_layout::{AlignItems, FlexDirection, JustifyContent, LayoutStyle, Length, NodeId};
use atrament_scene::{Background, Quad, Shadow};

use crate::element::{AnyElement, Element, ElementId, IntoElement};
use crate::semantics::Role;
use crate::window::{FocusHandle, Window};

type ClickListener = Box<dyn FnMut(&mut Window)>;

pub struct Div {
    layout: LayoutStyle,
    background: Option<Background>,
    border_color: Color,
    border_widths: Edges,
    corner_radii: Corners,
    shadow: Option<(f32, Color)>,
    children: Vec<AnyElement>,
    child_nodes: Vec<NodeId>,
    on_click: Option<ClickListener>,
    focus: Option<FocusHandle>,
    role: Option<Role>,
    label: Option<String>,
    toggled: Option<bool>,
    id: Option<ElementId>,
}

impl std::fmt::Debug for Div {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Div")
            .field("id", &self.id)
            .field("role", &self.role)
            .field("label", &self.label)
            .field("children", &self.children.len())
            .finish()
    }
}

/// A new container: a flex row of auto size.
pub fn div() -> Div {
    Div {
        layout: LayoutStyle::default(),
        background: None,
        border_color: Color::default(),
        border_widths: Edges::default(),
        corner_radii: Corners::default(),
        shadow: None,
        children: Vec::new(),
        child_nodes: Vec::new(),
        on_click: None,
        focus: None,
        role: None,
        label: None,
        toggled: None,
        id: None,
    }
}

impl Div {
    pub fn id(mut self, name: &str) -> Self {
        self.id = Some(ElementId::named(name));
        self
    }
    pub fn flex_row(mut self) -> Self {
        self.layout.flex_direction = FlexDirection::Row;
        self
    }
    pub fn flex_col(mut self) -> Self {
        self.layout.flex_direction = FlexDirection::Column;
        self
    }
    /// Padding on every side.
    pub fn p(mut self, px: f32) -> Self {
        self.layout.padding = Edges::all(px);
        self
    }
    /// Padding left and right, top and bottom.
    pub fn px_py(mut self, x: f32, y: f32) -> Self {
        self.layout.padding = Edges::symmetric(y, x);
        self
    }
    pub fn gap(mut self, px: f32) -> Self {
        self.layout.row_gap = px;
        self.layout.column_gap = px;
        self
    }
    pub fn w(mut self, px: f32) -> Self {
        self.layout.width = Length::Px(px);
        self
    }
    pub fn h(mut self, px: f32) -> Self {
        self.layout.height = Length::Px(px);
        self
    }
    pub fn size_full(mut self) -> Self {
        self.layout.width = Length::Percent(100.0);
        self.layout.height = Length::Percent(100.0);
        self
    }
    pub fn grow(mut self) -> Self {
        self.layout.flex_grow = 1.0;
        self
    }
    pub fn items_center(mut self) -> Self {
        self.layout.align_items = AlignItems::Center;
        self
    }
    pub fn items_start(mut self) -> Self {
        self.layout.align_items = AlignItems::FlexStart;
        self
    }
    pub fn justify_center(mut self) -> Self {
        self.layout.justify_content = JustifyContent::Center;
        self
    }
    pub fn justify_between(mut self) -> Self {
        self.layout.justify_content = JustifyContent::SpaceBetween;
        self
    }
    pub fn bg(mut self, color: Color) -> Self {
        self.background = Some(Background::solid(color));
        self
    }
    pub fn gradient(mut self, angle: f32, from: Color, to: Color) -> Self {
        self.background = Some(Background::linear(angle, from, to));
        self
    }
    pub fn rounded(mut self, radius: f32) -> Self {
        self.corner_radii = Corners::all(radius);
        self
    }
    pub fn border(mut self, width: f32, color: Color) -> Self {
        self.border_widths = Edges::all(width);
        self.layout.border = Edges::all(width);
        self.border_color = color;
        self
    }
    /// A shadow under the box, blurred by `blur` logical pixels.
    pub fn shadow(mut self, blur: f32, color: Color) -> Self {
        self.shadow = Some((blur, color));
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any());
        self
    }
    pub fn children<E: IntoElement>(mut self, children: impl IntoIterator<Item = E>) -> Self {
        self.children
            .extend(children.into_iter().map(IntoElement::into_any));
        self
    }
    /// Called when the box is clicked (the topmost box with a listener under the pointer).
    pub fn on_click(mut self, listener: impl FnMut(&mut Window) + 'static) -> Self {
        self.on_click = Some(Box::new(listener));
        self
    }
    /// The box takes focus with this handle (a click, Tab).
    pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(*handle);
        self
    }
    /// The box's node of the semantic tree (docs/ATRAMENT.md D13).
    pub fn role(mut self, role: Role) -> Self {
        self.role = Some(role);
        self
    }
    pub fn label(mut self, label: &str) -> Self {
        self.label = Some(label.to_string());
        self
    }
    /// A checkbox's or a switch's state, said to a screen reader.
    pub fn toggled(mut self, on: bool) -> Self {
        self.toggled = Some(on);
        self
    }
}

impl Element for Div {
    fn request_layout(&mut self, window: &mut Window) -> NodeId {
        let mut nodes = Vec::with_capacity(self.children.len());
        for child in &mut self.children {
            nodes.push(child.request_layout(window));
        }
        let node = window.layout_engine().new_node(&self.layout, &nodes);
        self.child_nodes = nodes;
        node
    }

    fn prepaint(&mut self, bounds: Rect, window: &mut Window) {
        for (child, &node) in self.children.iter_mut().zip(&self.child_nodes) {
            let r = window.child_bounds(node, bounds);
            child.prepaint(r, window);
        }
    }

    fn paint(&mut self, bounds: Rect, window: &mut Window) {
        let s = window.scale();
        let device = bounds.scaled(s);
        if let Some((blur, color)) = self.shadow {
            window.insert(Shadow {
                bounds: device,
                corner_radii: scaled_corners(self.corner_radii, s),
                color,
                blur_radius: blur * s,
                ..Default::default()
            });
        }
        if self.background.is_some() || !self.border_widths.is_zero() {
            window.insert(Quad {
                bounds: device,
                background: self.background.unwrap_or_default(),
                border_color: self.border_color,
                border_widths: Edges {
                    top: self.border_widths.top * s,
                    right: self.border_widths.right * s,
                    bottom: self.border_widths.bottom * s,
                    left: self.border_widths.left * s,
                },
                corner_radii: scaled_corners(self.corner_radii, s),
                ..Default::default()
            });
        }
        if let Some(listener) = self.on_click.take() {
            window.on_click(bounds, listener);
        }
        if let Some(focus) = self.focus {
            window.register_focusable(focus, bounds);
        }
        let role = self.role.or(if self.focus.is_some() {
            Some(Role::Group)
        } else {
            None
        });
        let semantic = role.map(|role| {
            let node = window.begin_semantics(
                role,
                self.label.clone().unwrap_or_default(),
                bounds,
                self.focus,
            );
            window.set_toggled(node, self.toggled);
            node
        });
        for (child, &node) in self.children.iter_mut().zip(&self.child_nodes) {
            let r = window.child_bounds(node, bounds);
            child.paint(r, window);
        }
        if semantic.is_some() {
            window.end_semantics();
        }
    }
}

fn scaled_corners(c: Corners, s: f32) -> Corners {
    Corners {
        top_left: c.top_left * s,
        top_right: c.top_right * s,
        bottom_right: c.bottom_right * s,
        bottom_left: c.bottom_left * s,
    }
}
