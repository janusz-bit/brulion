//! Overlays (GPUI's `anchored()` and `deferred()`, docs/ATRAMENT.md "Popups"): an element taken
//! out of the layout of what holds it, laid out at its own size, placed at a point of the window by
//! one of its corners, kept inside the window, and drawn after everything else — a popup menu, a
//! dropdown, a tooltip. The C++ views build them as absolutely positioned divs at the root; here
//! the window draws them last (`Window::defer_draw`), so they are over everything and their hitboxes
//! are the topmost.
//!
//! ```ignore
//! anchored().position(menu_at).corner(Corner::TopLeft).child(menu())
//! ```

use atrament_base::{Point, Rect, Size};
use atrament_layout::{AvailableSpace, Display, LayoutStyle, NodeId, PositionType};

use crate::app::App;
use crate::div::{Div, div};
use crate::element::{Element, IntoElement};
use crate::style::Styled;
use crate::window::Window;

/// The corner of an overlay that goes on its position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// How an overlay is kept in the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// Flipped to the other side of its position where it would go out, then moved in.
    #[default]
    SwitchAnchor,
    /// Moved in only.
    SnapToWindow,
    /// Left where it is.
    None,
}

pub struct Anchored {
    content: Option<Div>,
    position: Option<Point>,
    corner: Corner,
    fit: Fit,
    margin: f32,
    priority: usize,
    offset: Point,
}

impl std::fmt::Debug for Anchored {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Anchored")
            .field("position", &self.position)
            .field("corner", &self.corner)
            .finish()
    }
}

/// An overlay at a point of the window (none: where it would be laid out, its parent's origin).
pub fn anchored() -> Anchored {
    Anchored {
        content: Some(div().flex_col()),
        position: None,
        corner: Corner::TopLeft,
        fit: Fit::SwitchAnchor,
        margin: 0.0,
        priority: 0,
        offset: Point::default(),
    }
}

impl Anchored {
    /// Window coordinates (logical px).
    pub fn position(mut self, p: Point) -> Self {
        self.position = Some(p);
        self
    }
    pub fn corner(mut self, corner: Corner) -> Self {
        self.corner = corner;
        self
    }
    pub fn fit(mut self, fit: Fit) -> Self {
        self.fit = fit;
        self
    }
    /// Kept this far from the window's edges.
    pub fn margin(mut self, px: f32) -> Self {
        self.margin = px;
        self
    }
    /// Moved by this after it is placed (a menu a few px below its button).
    pub fn offset(mut self, d: Point) -> Self {
        self.offset = d;
        self
    }
    /// Overlays of higher priority go over those of lower.
    pub fn priority(mut self, p: usize) -> Self {
        self.priority = p;
        self
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.content = self.content.map(|c| c.child(child));
        self
    }
    pub fn children<E: IntoElement>(mut self, children: impl IntoIterator<Item = E>) -> Self {
        self.content = self.content.map(|c| c.children(children));
        self
    }
}

/// Where a box of `size` goes with its `corner` at `at`, kept inside `window` by `fit`.
pub fn place(at: Point, size: Size, corner: Corner, fit: Fit, window: Rect, margin: f32) -> Point {
    let origin = |corner: Corner| match corner {
        Corner::TopLeft => at,
        Corner::TopRight => Point {
            x: at.x - size.width,
            y: at.y,
        },
        Corner::BottomLeft => Point {
            x: at.x,
            y: at.y - size.height,
        },
        Corner::BottomRight => Point {
            x: at.x - size.width,
            y: at.y - size.height,
        },
    };
    let area = Rect::from_ltrb(
        window.left() + margin,
        window.top() + margin,
        window.right() - margin,
        window.bottom() - margin,
    );
    let mut o = origin(corner);
    if fit == Fit::None {
        return o;
    }
    if fit == Fit::SwitchAnchor {
        // Out on the right (or the left): the other side of the position, if it fits better there.
        let (left_side, top_side) = match corner {
            Corner::TopLeft => (false, false),
            Corner::TopRight => (true, false),
            Corner::BottomLeft => (false, true),
            Corner::BottomRight => (true, true),
        };
        let mut flip_x = left_side;
        let mut flip_y = top_side;
        if !left_side && o.x + size.width > area.right() && at.x - size.width >= area.left() {
            flip_x = true;
        } else if left_side && o.x < area.left() && at.x + size.width <= area.right() {
            flip_x = false;
        }
        if !top_side && o.y + size.height > area.bottom() && at.y - size.height >= area.top() {
            flip_y = true;
        } else if top_side && o.y < area.top() && at.y + size.height <= area.bottom() {
            flip_y = false;
        }
        o = origin(match (flip_x, flip_y) {
            (false, false) => Corner::TopLeft,
            (true, false) => Corner::TopRight,
            (false, true) => Corner::BottomLeft,
            (true, true) => Corner::BottomRight,
        });
    }
    // Moved in: its far edges first, then its near ones (a box larger than the window shows its
    // start).
    o.x = o.x.min(area.right() - size.width).max(area.left());
    o.y = o.y.min(area.bottom() - size.height).max(area.top());
    o
}

impl Element for Anchored {
    fn request_layout(&mut self, window: &mut Window, _cx: &mut App) -> NodeId {
        // No room in its parent: an absolutely positioned point.
        let style = LayoutStyle {
            position: PositionType::Absolute,
            display: Display::Flex,
            ..LayoutStyle::default()
        };
        window.request_layout(&style, &[])
    }

    fn prepaint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        let Some(content) = self.content.take() else {
            return;
        };
        let mut element = content.into_any();
        let size = element.layout_as_root_in(
            AvailableSpace::MaxContent,
            AvailableSpace::MaxContent,
            window,
            cx,
        );
        let at = self.position.unwrap_or(bounds.origin);
        let viewport = window.viewport_size();
        let whole = Rect::from_xywh(0.0, 0.0, viewport.width, viewport.height);
        let origin = place(at, size, self.corner, self.fit, whole, self.margin) + self.offset;
        window.defer_draw(element, origin, self.priority);
    }

    fn paint(&mut self, _bounds: Rect, _window: &mut Window, _cx: &mut App) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use atrament_base::{pt, size};

    #[test]
    fn placed_inside_the_window() {
        let w = Rect::from_xywh(0.0, 0.0, 400.0, 300.0);
        let s = size(100.0, 80.0);
        assert_eq!(
            place(
                pt(10.0, 10.0),
                s,
                Corner::TopLeft,
                Fit::SwitchAnchor,
                w,
                0.0
            ),
            pt(10.0, 10.0)
        );
        // Out on the right: flipped to the left of the point.
        assert_eq!(
            place(
                pt(350.0, 10.0),
                s,
                Corner::TopLeft,
                Fit::SwitchAnchor,
                w,
                0.0
            ),
            pt(250.0, 10.0)
        );
        // Out at the bottom: above it.
        assert_eq!(
            place(
                pt(10.0, 280.0),
                s,
                Corner::TopLeft,
                Fit::SwitchAnchor,
                w,
                0.0
            ),
            pt(10.0, 200.0)
        );
        // Snapped only: moved in.
        assert_eq!(
            place(
                pt(350.0, 280.0),
                s,
                Corner::TopLeft,
                Fit::SnapToWindow,
                w,
                4.0
            ),
            pt(296.0, 216.0)
        );
        // Not fitted at all.
        assert_eq!(
            place(pt(350.0, 280.0), s, Corner::TopLeft, Fit::None, w, 0.0),
            pt(350.0, 280.0)
        );
        // Larger than the window: its start shows.
        assert_eq!(
            place(
                pt(50.0, 50.0),
                size(500.0, 80.0),
                Corner::TopLeft,
                Fit::SwitchAnchor,
                w,
                0.0
            )
            .x,
            0.0
        );
    }
}
