//! The plane as Qt's `QPointF`, `QSizeF`, `QRectF` and `QLineF` hold it (ported from Qt 6.12's
//! `qpoint.h`, `qsize.h`, `qrect.h`/`qrect.cpp`): some of their behaviour is not plain arithmetic —
//! `==` of points, sizes and rectangles is Qt's fuzzy comparison, `|` ignores a null rectangle
//! (but not an empty one), `contains` refuses a rectangle without width or height — and
//! [`qmin`]/[`qmax`] are `std::min`/`std::max` with NaN as C++ computes them.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub};

/// Qt's `QtPrivate::fuzzyCompare` of two doubles: within 1e-12 of each other when either is 0,
/// else equal to 12 significant digits.
pub fn fuzzy_compare(a: f64, b: f64) -> bool {
    if a == 0.0 || b == 0.0 {
        (a - b).abs() <= 1e-12
    } else {
        (a - b).abs() * 1_000_000_000_000.0 <= a.abs().min(b.abs())
    }
}

/// A point (`QPointF`). `==` is Qt's fuzzy comparison.
#[derive(Debug, Clone, Copy, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }

    /// `QPointF::dotProduct`.
    pub fn dot(self, other: Point) -> f64 {
        self.x * other.x + self.y * other.y
    }

    /// The two coordinates exactly equal (not Qt's fuzzy `==`).
    pub fn same(self, other: Point) -> bool {
        self.x == other.x && self.y == other.y
    }
}

impl PartialEq for Point {
    fn eq(&self, other: &Self) -> bool {
        fuzzy_compare(self.x, other.x) && fuzzy_compare(self.y, other.y)
    }
}

impl Add for Point {
    type Output = Point;
    fn add(self, o: Point) -> Point {
        Point::new(self.x + o.x, self.y + o.y)
    }
}

impl AddAssign for Point {
    fn add_assign(&mut self, o: Point) {
        self.x += o.x;
        self.y += o.y;
    }
}

impl Sub for Point {
    type Output = Point;
    fn sub(self, o: Point) -> Point {
        Point::new(self.x - o.x, self.y - o.y)
    }
}

impl Mul<f64> for Point {
    type Output = Point;
    fn mul(self, c: f64) -> Point {
        Point::new(self.x * c, self.y * c)
    }
}

impl Div<f64> for Point {
    type Output = Point;
    fn div(self, c: f64) -> Point {
        Point::new(self.x / c, self.y / c)
    }
}

impl Neg for Point {
    type Output = Point;
    fn neg(self) -> Point {
        Point::new(-self.x, -self.y)
    }
}

/// A size (`QSizeF`). `==` is Qt's fuzzy comparison.
#[derive(Debug, Clone, Copy, Default)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

impl Size {
    pub const fn new(width: f64, height: f64) -> Self {
        Size { width, height }
    }

    /// `QSizeF::isEmpty`: a side not above 0.
    pub fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }
}

impl PartialEq for Size {
    fn eq(&self, other: &Self) -> bool {
        fuzzy_compare(self.width, other.width) && fuzzy_compare(self.height, other.height)
    }
}

/// A rectangle (`QRectF`): its top left and its size (which may be negative, as Qt allows).
/// `==` compares the top left and the size fuzzily, as Qt does.
#[derive(Debug, Clone, Copy, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl PartialEq for Rect {
    fn eq(&self, other: &Self) -> bool {
        self.top_left() == other.top_left() && self.size() == other.size()
    }
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Rect { x, y, w, h }
    }

    /// `QRectF(topLeft, bottomRight)`.
    pub fn from_points(top_left: Point, bottom_right: Point) -> Self {
        Rect::new(
            top_left.x,
            top_left.y,
            bottom_right.x - top_left.x,
            bottom_right.y - top_left.y,
        )
    }

    /// `QRectF(topLeft, size)`.
    pub fn from_size(top_left: Point, size: Size) -> Self {
        Rect::new(top_left.x, top_left.y, size.width, size.height)
    }

    pub fn left(&self) -> f64 {
        self.x
    }

    pub fn top(&self) -> f64 {
        self.y
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn width(&self) -> f64 {
        self.w
    }

    pub fn height(&self) -> f64 {
        self.h
    }

    pub fn size(&self) -> Size {
        Size::new(self.w, self.h)
    }

    pub fn top_left(&self) -> Point {
        Point::new(self.x, self.y)
    }

    pub fn top_right(&self) -> Point {
        Point::new(self.x + self.w, self.y)
    }

    pub fn bottom_left(&self) -> Point {
        Point::new(self.x, self.y + self.h)
    }

    pub fn bottom_right(&self) -> Point {
        Point::new(self.x + self.w, self.y + self.h)
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// `QRectF::isNull`: no width and no height.
    pub fn is_null(&self) -> bool {
        self.w == 0.0 && self.h == 0.0
    }

    /// `QRectF::isEmpty`: a side not above 0.
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    /// `QRectF::isValid`: both sides above 0.
    pub fn is_valid(&self) -> bool {
        self.w > 0.0 && self.h > 0.0
    }

    /// `QRectF::normalized`: a negative side turned round.
    pub fn normalized(&self) -> Rect {
        let mut r = *self;
        if r.w < 0.0 {
            r.x += r.w;
            r.w = -r.w;
        }
        if r.h < 0.0 {
            r.y += r.h;
            r.h = -r.h;
        }
        r
    }

    /// `QRectF::adjusted`.
    pub fn adjusted(&self, x1: f64, y1: f64, x2: f64, y2: f64) -> Rect {
        Rect::new(self.x + x1, self.y + y1, self.w + x2 - x1, self.h + y2 - y1)
    }

    /// `QRectF::translate`.
    pub fn translate(&mut self, by: Point) {
        self.x += by.x;
        self.y += by.y;
    }

    /// `QRectF::moveTopLeft`.
    pub fn move_top_left(&mut self, to: Point) {
        self.x = to.x;
        self.y = to.y;
    }

    /// `QRectF::setSize`.
    pub fn set_size(&mut self, size: Size) {
        self.w = size.width;
        self.h = size.height;
    }

    /// `QRectF::contains(QPointF)`: inside or on the edge; never for a rectangle without width
    /// or height.
    pub fn contains(&self, p: Point) -> bool {
        let (mut l, mut r) = (self.x, self.x);
        if self.w < 0.0 {
            l += self.w;
        } else {
            r += self.w;
        }
        if l == r {
            return false;
        }
        if p.x < l || p.x > r {
            return false;
        }
        let (mut t, mut b) = (self.y, self.y);
        if self.h < 0.0 {
            t += self.h;
        } else {
            b += self.h;
        }
        if t == b {
            return false;
        }
        !(p.y < t || p.y > b)
    }

    /// `QRectF::operator|`: both covered; a null rectangle (no width, no height) adds nothing.
    pub fn united(&self, r: &Rect) -> Rect {
        if self.is_null() {
            return *r;
        }
        if r.is_null() {
            return *self;
        }
        let (mut left, mut right) = (self.x, self.x);
        if self.w < 0.0 {
            left += self.w;
        } else {
            right += self.w;
        }
        if r.w < 0.0 {
            left = qmin(left, r.x + r.w);
            right = qmax(right, r.x);
        } else {
            left = qmin(left, r.x);
            right = qmax(right, r.x + r.w);
        }
        let (mut top, mut bottom) = (self.y, self.y);
        if self.h < 0.0 {
            top += self.h;
        } else {
            bottom += self.h;
        }
        if r.h < 0.0 {
            top = qmin(top, r.y + r.h);
            bottom = qmax(bottom, r.y);
        } else {
            top = qmin(top, r.y);
            bottom = qmax(bottom, r.y + r.h);
        }
        Rect::new(left, top, right - left, bottom - top)
    }

    /// `|=`.
    pub fn unite(&mut self, r: &Rect) {
        *self = self.united(r);
    }

    /// `QRectF::adjust`.
    pub fn adjust(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        *self = self.adjusted(x1, y1, x2, y2);
    }

    /// The left and right (or top and bottom) of one axis, a negative side turned round.
    fn span(at: f64, extent: f64) -> (f64, f64) {
        if extent < 0.0 {
            (at + extent, at)
        } else {
            (at, at + extent)
        }
    }

    /// `QRectF::contains(QRectF)`: `r` inside or on the edge; never for a rectangle (either) without
    /// width or height.
    pub fn contains_rect(&self, r: &Rect) -> bool {
        let (l1, r1) = Rect::span(self.x, self.w);
        if l1 == r1 {
            return false;
        }
        let (l2, r2) = Rect::span(r.x, r.w);
        if l2 == r2 {
            return false;
        }
        if l2 < l1 || r2 > r1 {
            return false;
        }
        let (t1, b1) = Rect::span(self.y, self.h);
        if t1 == b1 {
            return false;
        }
        let (t2, b2) = Rect::span(r.y, r.h);
        if t2 == b2 {
            return false;
        }
        !(t2 < t1 || b2 > b1)
    }

    /// `QRectF::intersects`: an overlap with an area (touching edges do not count).
    pub fn intersects(&self, r: &Rect) -> bool {
        let (l1, r1) = Rect::span(self.x, self.w);
        if l1 == r1 {
            return false;
        }
        let (l2, r2) = Rect::span(r.x, r.w);
        if l2 == r2 {
            return false;
        }
        if l1 >= r2 || l2 >= r1 {
            return false;
        }
        let (t1, b1) = Rect::span(self.y, self.h);
        if t1 == b1 {
            return false;
        }
        let (t2, b2) = Rect::span(r.y, r.h);
        if t2 == b2 {
            return false;
        }
        !(t1 >= b2 || t2 >= b1)
    }
}

/// A line (`QLineF`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Line {
    pub p1: Point,
    pub p2: Point,
}

impl Line {
    pub const fn new(p1: Point, p2: Point) -> Self {
        Line { p1, p2 }
    }
}

/// `qMin`/`qMax` as Qt (and `std::min`/`std::max`) pick: the first when neither is less.
pub fn qmin(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

pub fn qmax(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_and_intersects() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert!(a.contains_rect(&Rect::new(0.0, 0.0, 10.0, 10.0)));
        assert!(a.contains_rect(&Rect::new(2.0, 2.0, 3.0, 3.0)));
        assert!(!a.contains_rect(&Rect::new(2.0, 2.0, 9.0, 3.0)));
        assert!(!a.contains_rect(&Rect::new(2.0, 2.0, 0.0, 3.0)));
        assert!(a.contains_rect(&Rect::new(5.0, 5.0, -3.0, -3.0)));
        assert!(a.intersects(&Rect::new(9.0, 9.0, 5.0, 5.0)));
        assert!(!a.intersects(&Rect::new(10.0, 0.0, 5.0, 5.0)));
        assert!(!a.intersects(&Rect::new(5.0, 5.0, 0.0, 5.0)));
        assert!(a.intersects(&Rect::new(12.0, 12.0, -5.0, -5.0)));
    }

    #[test]
    fn fuzzy_points() {
        assert_eq!(Point::new(1.0, 2.0), Point::new(1.0 + 1e-14, 2.0));
        assert_ne!(Point::new(1.0, 2.0), Point::new(1.001, 2.0));
        assert_eq!(Point::new(0.0, 0.0), Point::new(1e-13, -1e-13));
        assert_ne!(Point::new(0.0, 0.0), Point::new(1e-11, 0.0));
    }

    #[test]
    fn union_ignores_null() {
        let a = Rect::new(5.0, 5.0, 0.0, 0.0);
        let b = Rect::new(0.0, 0.0, 2.0, 0.0);
        assert_eq!(a.united(&b), b);
        let c = Rect::new(10.0, 10.0, 1.0, 1.0);
        assert_eq!(b.united(&c), Rect::new(0.0, 0.0, 11.0, 11.0));
        assert!(!Rect::new(0.0, 0.0, 0.0, 5.0).contains(Point::new(0.0, 1.0)));
    }
}
