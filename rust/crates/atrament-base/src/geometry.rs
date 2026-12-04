//! Points, sizes, rectangles, edges and corners in floating-point pixels (`src/atrament/base/
//! geometry.h`). Elements work in logical pixels; the scene holds device pixels (logical × the
//! window's scale factor). Plain `Copy` values.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// `Point { x, y }` in fewer characters.
pub const fn pt(x: f32, y: f32) -> Point {
    Point { x, y }
}

impl Add for Point {
    type Output = Point;
    fn add(self, o: Point) -> Point {
        pt(self.x + o.x, self.y + o.y)
    }
}
impl Sub for Point {
    type Output = Point;
    fn sub(self, o: Point) -> Point {
        pt(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f32> for Point {
    type Output = Point;
    fn mul(self, s: f32) -> Point {
        pt(self.x * s, self.y * s)
    }
}
impl Div<f32> for Point {
    type Output = Point;
    fn div(self, s: f32) -> Point {
        pt(self.x / s, self.y / s)
    }
}
impl Neg for Point {
    type Output = Point;
    fn neg(self) -> Point {
        pt(-self.x, -self.y)
    }
}
impl AddAssign for Point {
    fn add_assign(&mut self, o: Point) {
        self.x += o.x;
        self.y += o.y;
    }
}
impl SubAssign for Point {
    fn sub_assign(&mut self, o: Point) {
        self.x -= o.x;
        self.y -= o.y;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

pub const fn size(width: f32, height: f32) -> Size {
    Size { width, height }
}

impl Size {
    /// Not positive along either axis (NaN counts as empty).
    pub fn is_empty(self) -> bool {
        !(self.width > 0.0) || !(self.height > 0.0)
    }
}
impl Mul<f32> for Size {
    type Output = Size;
    fn mul(self, s: f32) -> Size {
        size(self.width * s, self.height * s)
    }
}
impl Div<f32> for Size {
    type Output = Size;
    fn div(self, s: f32) -> Size {
        size(self.width / s, self.height / s)
    }
}
impl Add for Size {
    type Output = Size;
    fn add(self, o: Size) -> Size {
        size(self.width + o.width, self.height + o.height)
    }
}
impl Sub for Size {
    type Output = Size;
    fn sub(self, o: Size) -> Size {
        size(self.width - o.width, self.height - o.height)
    }
}

/// Widths of four sides: padding, margins, borders.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Edges {
    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Edges {
        Edges {
            top,
            right,
            bottom,
            left,
        }
    }
    pub const fn all(v: f32) -> Edges {
        Edges::new(v, v, v, v)
    }
    pub const fn symmetric(vertical: f32, horizontal: f32) -> Edges {
        Edges::new(vertical, horizontal, vertical, horizontal)
    }
    pub fn horizontal(self) -> f32 {
        self.left + self.right
    }
    pub fn vertical(self) -> f32 {
        self.top + self.bottom
    }
    pub fn is_zero(self) -> bool {
        self.top == 0.0 && self.right == 0.0 && self.bottom == 0.0 && self.left == 0.0
    }
}
impl Mul<f32> for Edges {
    type Output = Edges;
    fn mul(self, s: f32) -> Edges {
        Edges::new(self.top * s, self.right * s, self.bottom * s, self.left * s)
    }
}

/// Radii of four corners.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corners {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl Corners {
    pub const fn new(
        top_left: f32,
        top_right: f32,
        bottom_right: f32,
        bottom_left: f32,
    ) -> Corners {
        Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }
    pub const fn all(v: f32) -> Corners {
        Corners::new(v, v, v, v)
    }
    pub fn is_zero(self) -> bool {
        self.top_left == 0.0
            && self.top_right == 0.0
            && self.bottom_right == 0.0
            && self.bottom_left == 0.0
    }
    /// The largest radius (C++'s `std::max` chain: a NaN radius in front loses to the next).
    pub fn max(self) -> f32 {
        fmax(
            fmax(self.top_left, self.top_right),
            fmax(self.bottom_right, self.bottom_left),
        )
    }
    /// Radii no larger than half the shorter side (as CSS scales overlapping radii down).
    pub fn clamped_to(self, s: Size) -> Corners {
        let limit = fmax(0.0, fmin(s.width, s.height) / 2.0);
        let c = |r: f32| fclamp(r, 0.0, limit);
        Corners::new(
            c(self.top_left),
            c(self.top_right),
            c(self.bottom_right),
            c(self.bottom_left),
        )
    }
}
impl Mul<f32> for Corners {
    type Output = Corners;
    fn mul(self, s: f32) -> Corners {
        Corners::new(
            self.top_left * s,
            self.top_right * s,
            self.bottom_right * s,
            self.bottom_left * s,
        )
    }
}

/// `std::max(a, b)` of C++: `a < b ? b : a` — not `f32::max`, which ignores a NaN. Ported code
/// keeps C++'s choice so that malformed values take the same path in both.
#[inline]
pub fn fmax(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

/// `std::min(a, b)` of C++: `b < a ? b : a`.
#[inline]
pub fn fmin(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

/// `std::clamp(v, lo, hi)` of C++: `v < lo ? lo : hi < v ? hi : v` (a NaN stays NaN).
#[inline]
pub fn fclamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

impl Rect {
    pub const fn new(origin: Point, size: Size) -> Rect {
        Rect { origin, size }
    }
    pub fn from_ltrb(l: f32, t: f32, r: f32, b: f32) -> Rect {
        Rect::new(pt(l, t), size(r - l, b - t))
    }
    pub const fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(pt(x, y), size(w, h))
    }

    pub fn left(&self) -> f32 {
        self.origin.x
    }
    pub fn top(&self) -> f32 {
        self.origin.y
    }
    pub fn right(&self) -> f32 {
        self.origin.x + self.size.width
    }
    pub fn bottom(&self) -> f32 {
        self.origin.y + self.size.height
    }
    pub fn width(&self) -> f32 {
        self.size.width
    }
    pub fn height(&self) -> f32 {
        self.size.height
    }
    pub fn center(&self) -> Point {
        pt(
            self.origin.x + self.size.width / 2.0,
            self.origin.y + self.size.height / 2.0,
        )
    }
    pub fn top_right(&self) -> Point {
        pt(self.right(), self.top())
    }
    pub fn bottom_left(&self) -> Point {
        pt(self.left(), self.bottom())
    }
    pub fn bottom_right(&self) -> Point {
        pt(self.right(), self.bottom())
    }
    pub fn is_empty(&self) -> bool {
        self.size.is_empty()
    }

    /// Half-open: the right and bottom edges are outside.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.left() && p.x < self.right() && p.y >= self.top() && p.y < self.bottom()
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.left() < o.right()
            && o.left() < self.right()
            && self.top() < o.bottom()
            && o.top() < self.bottom()
    }
    /// The common part; an empty rectangle (size 0) at the nearest corner when they do not meet.
    pub fn intersected(&self, o: &Rect) -> Rect {
        let l = fmax(self.left(), o.left());
        let t = fmax(self.top(), o.top());
        let r = fmax(l, fmin(self.right(), o.right()));
        let b = fmax(t, fmin(self.bottom(), o.bottom()));
        Rect::from_ltrb(l, t, r, b)
    }
    pub fn united(&self, o: &Rect) -> Rect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        Rect::from_ltrb(
            fmin(self.left(), o.left()),
            fmin(self.top(), o.top()),
            fmax(self.right(), o.right()),
            fmax(self.bottom(), o.bottom()),
        )
    }
    pub fn translated(&self, d: Point) -> Rect {
        Rect::new(self.origin + d, self.size)
    }
    pub fn inset(&self, e: &Edges) -> Rect {
        Rect::new(
            pt(self.origin.x + e.left, self.origin.y + e.top),
            size(
                fmax(0.0, self.size.width - e.horizontal()),
                fmax(0.0, self.size.height - e.vertical()),
            ),
        )
    }
    pub fn outset(&self, e: &Edges) -> Rect {
        Rect::new(
            pt(self.origin.x - e.left, self.origin.y - e.top),
            size(
                self.size.width + e.horizontal(),
                self.size.height + e.vertical(),
            ),
        )
    }
    pub fn dilated(&self, d: f32) -> Rect {
        self.outset(&Edges::all(d))
    }
    pub fn scaled(&self, s: f32) -> Rect {
        Rect::new(self.origin * s, self.size * s)
    }
    /// The smallest rectangle of whole pixels that covers this one.
    pub fn rounded_out(&self) -> Rect {
        Rect::from_ltrb(
            self.left().floor(),
            self.top().floor(),
            self.right().ceil(),
            self.bottom().ceil(),
        )
    }
    /// Edges moved to the nearest whole pixel (sharp borders at any scale; halves away from 0,
    /// as C's `round`).
    pub fn snapped(&self) -> Rect {
        Rect::from_ltrb(
            self.left().round(),
            self.top().round(),
            self.right().round(),
            self.bottom().round(),
        )
    }
}

/// A range of a text in UTF-8 bytes, `[start, end)` (docs/RUST.md R5; the C++ `Range` counts UTF-16
/// code units).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextRange {
    pub start: usize,
    pub end: usize,
}

impl TextRange {
    pub const fn new(start: usize, end: usize) -> TextRange {
        TextRange { start, end }
    }
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }
    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
    pub fn contains(&self, i: usize) -> bool {
        i >= self.start && i < self.end
    }
}

impl From<std::ops::Range<usize>> for TextRange {
    fn from(r: std::ops::Range<usize>) -> TextRange {
        TextRange::new(r.start, r.end)
    }
}
