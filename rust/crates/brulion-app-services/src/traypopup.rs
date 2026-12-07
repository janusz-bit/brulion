//! Tray calendar popup placement and reopen guard (`src/app/shell/traypopup.{h,cpp}`): pure
//! geometry next to the tray icon, for a taskbar on any edge of the screen, and the guard that
//! keeps a click on the icon from reopening the popup it has just hidden.
//!
//! All rectangles are in logical (device-independent) pixels: tray icon geometry (often empty on
//! X11 and Wayland), cursor position, and each screen's available work area (the screen without
//! taskbars or panels).

use std::ops::Sub;

/// A 2D point in logical pixels (`QPoint`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// Manhattan length (`QPoint::manhattanLength`): `|x| + |y|`.
    pub fn manhattan_length(self) -> i32 {
        self.x
            .saturating_abs()
            .saturating_add(self.y.saturating_abs())
    }
}

impl Sub for Point {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self {
            x: self.x.saturating_sub(rhs.x),
            y: self.y.saturating_sub(rhs.y),
        }
    }
}

/// A 2D size in logical pixels (`QSize`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

impl Size {
    pub const fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }
}

/// An axis-aligned rectangle in logical pixels (`QRect` semantics: `width <= 0 || height <= 0` is
/// empty, inclusive right is `x + width - 1`, inclusive bottom is `y + height - 1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn from_point_size(top_left: Point, size: Size) -> Self {
        Self {
            x: top_left.x,
            y: top_left.y,
            width: size.width,
            height: size.height,
        }
    }

    pub const fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub const fn left(self) -> i32 {
        self.x
    }

    pub const fn top(self) -> i32 {
        self.y
    }

    /// Inclusive right coordinate (`QRect::right()`).
    pub const fn right(self) -> i32 {
        self.x + self.width - 1
    }

    /// Inclusive bottom coordinate (`QRect::bottom()`).
    pub const fn bottom(self) -> i32 {
        self.y + self.height - 1
    }

    /// Centre point (`QRect::center()`).
    pub fn center(self) -> Point {
        if self.is_empty() {
            return Point::new(self.x, self.y);
        }
        let cx = (i64::from(self.left()) + i64::from(self.right())) / 2;
        let cy = (i64::from(self.top()) + i64::from(self.bottom())) / 2;
        Point::new(cx as i32, cy as i32)
    }

    /// Whether `point` lies inside this rectangle (`QRect::contains(QPoint)`).
    pub const fn contains(self, point: Point) -> bool {
        if self.is_empty() {
            return false;
        }
        point.x >= self.x
            && point.x <= self.right()
            && point.y >= self.y
            && point.y <= self.bottom()
    }
}

/// One display as seen by tray placement: full screen bounds (for hit-testing) and the available
/// work area (without taskbars or panels).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrayScreen {
    pub geometry: Rect,
    pub available: Rect,
}

/// The edge of the work area the taskbar (the anchor) sits at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrayEdge {
    Bottom,
    Top,
    Left,
    Right,
}

/// Within this many milliseconds after the popup hid itself on losing activation, a click on the
/// tray icon always means "close", so the popup stays closed.
pub const TRAY_POPUP_REOPEN_GUARD_MS: i64 = 300;
/// Longer guard when the hide happened where the click comes from (same click with button held
/// down: a slow click or touchpad tap-and-hold).
pub const TRAY_POPUP_HELD_CLICK_MS: i64 = 3000;
/// Maximum cursor drift (Manhattan pixels) considered the same click for [`TRAY_POPUP_HELD_CLICK_MS`].
pub const TRAY_POPUP_CLICK_SLOP_PX: i32 = 8;

/// One axis of the popup kept inside `[lo, hi)` — `margin` px from both ends when it fits so, else
/// centred, or from `lo` on when it is larger.
fn clamp_axis(pos: i32, size: i32, lo: i32, hi: i32, margin: i32) -> i32 {
    if size > hi - lo - 2 * margin {
        if size > hi - lo {
            lo
        } else {
            lo + (hi - lo - size) / 2
        }
    } else {
        pos.clamp(lo + margin, hi - margin - size)
    }
}

/// The edge nearest to `anchor`: outside the work area (a taskbar the work area leaves out) the
/// side it is on, inside it (a panel the desktop does not reserve, a cursor) the closest side.
/// Ties go to the bottom, then the right, the top and the left.
pub fn tray_edge(anchor: Point, available: Rect) -> TrayEdge {
    let sides = [
        (
            available.top() + available.height - anchor.y,
            TrayEdge::Bottom,
        ),
        (
            available.left() + available.width - anchor.x,
            TrayEdge::Right,
        ),
        (anchor.y - available.top(), TrayEdge::Top),
        (anchor.x - available.left(), TrayEdge::Left),
    ];
    let mut best = sides[0];
    for side in sides.into_iter().skip(1) {
        if side.0 < best.0 {
            best = side;
        }
    }
    best.1
}

/// The top-left corner for a popup of `popup` size next to the tray icon `icon`, or next to
/// `cursor` when the icon's rectangle is empty; with neither, the work area's bottom-right corner.
/// The popup sits against the taskbar's edge of the work area (`margin` px away), centred on the
/// anchor along that edge, and is kept inside `available` (`margin` px from its sides when it
/// fits; one larger than the work area starts at its top-left corner).
pub fn tray_popup_position(
    icon: Rect,
    cursor: Option<Point>,
    available: Rect,
    popup: Size,
    margin: i32,
) -> Point {
    let w = popup.width;
    let h = popup.height;
    let area_left = available.left();
    let area_top = available.top();
    let area_right = area_left + available.width;
    let area_bottom = area_top + available.height;
    // With neither an icon nor a cursor: the work area's bottom-right corner.
    let mut x = area_right - margin - w;
    let mut y = area_bottom - margin - h;
    if !icon.is_empty() || cursor.is_some() {
        let anchor = if !icon.is_empty() {
            icon
        } else {
            Rect::from_point_size(cursor.unwrap_or_default(), Size::new(1, 1))
        };
        let centre = Point::new(
            anchor.left() + anchor.width / 2,
            anchor.top() + anchor.height / 2,
        );
        x = centre.x - w / 2;
        y = centre.y - h / 2;
        match tray_edge(centre, available) {
            TrayEdge::Bottom => y = anchor.top().min(area_bottom) - margin - h,
            TrayEdge::Top => y = (anchor.top() + anchor.height).max(area_top) + margin,
            TrayEdge::Left => x = (anchor.left() + anchor.width).max(area_left) + margin,
            TrayEdge::Right => x = anchor.left().min(area_right) - margin - w,
        }
    }
    Point::new(
        clamp_axis(x, w, area_left, area_right, margin),
        clamp_axis(y, h, area_top, area_bottom, margin),
    )
}

/// [`tray_popup_position`] on the screen of the anchor (`screens` in priority order, with the
/// primary screen first). Without any screen (headless / unit tests), returns the anchor itself —
/// the icon's centre or the cursor (or `(0, 0)` with neither).
pub fn tray_popup_position_on_screen(
    icon: Rect,
    cursor: Option<Point>,
    screens: &[TrayScreen],
    popup: Size,
    margin: i32,
) -> Point {
    let anchor = if !icon.is_empty() {
        icon.center()
    } else {
        cursor.unwrap_or_default()
    };
    if screens.is_empty() {
        return anchor;
    }
    let screen = if !icon.is_empty() || cursor.is_some() {
        screens
            .iter()
            .find(|s| s.geometry.contains(anchor))
            .or_else(|| screens.first())
    } else {
        screens.first()
    };
    match screen {
        Some(s) => tray_popup_position(icon, cursor, s.available, popup, margin),
        None => anchor,
    }
}

/// Whether a click on the tray icon may open the popup `ms_since_hidden_by_deactivation` ms after
/// it hid itself on losing activation (negative: it did not since the last click), the cursor then
/// at `cursor_at_hide`; the click's icon rectangle `icon` (empty when unknown) and cursor
/// `cursor_at_click` (both unknown on some platforms).
pub fn tray_popup_should_reopen(
    ms_since_hidden_by_deactivation: i64,
    cursor_at_hide: Option<Point>,
    icon: Rect,
    cursor_at_click: Option<Point>,
) -> bool {
    if ms_since_hidden_by_deactivation < 0 {
        return true;
    }
    if ms_since_hidden_by_deactivation < TRAY_POPUP_REOPEN_GUARD_MS {
        return false;
    }
    let same_click = cursor_at_hide.is_some_and(|at_hide| {
        (!icon.is_empty() && icon.contains(at_hide))
            || cursor_at_click.is_some_and(|at_click| {
                (at_click - at_hide).manhattan_length() <= TRAY_POPUP_CLICK_SLOP_PX
            })
    });
    !same_click || ms_since_hidden_by_deactivation >= TRAY_POPUP_HELD_CLICK_MS
}
