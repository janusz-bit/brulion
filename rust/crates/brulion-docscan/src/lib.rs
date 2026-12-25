//! A document photographed and scanned — the port of the C++ core module `docscan`
//! (`src/core/docscan`; docs/UI.md "Photo and scan"): the page found on a photo ([`detect`]: its
//! four corners, our own method — no OpenCV), straightened by the perspective of its corners
//! ([`geometry`], [`straighten`]) and given a scan's look (the light evened out, black and white),
//! and the scanned pages as one PDF ([`scanpdf`]: the JPEG pictures as they are). Plain pixel
//! buffers ([`raster`]): the app turns its images into them. Pure, any thread.
//!
//! # Where it matches Qt on purpose
//!
//! * `QPointF`, `QSize` and `QSizeF` are this crate's [`Point`], [`Size`] and [`SizeF`], with Qt's
//!   meaning of an empty size (a side below 1).
//! * `std::lround` is `f64::round` (half away from zero), `int(x)` a truncation, as in the C++.
//! * The PDF's numbers are `QByteArray::number(v, 'f', 2)`: two decimals, an exact tie (x.125)
//!   rounded away from zero and never "-0.00" for a zero (Rust rounds ties to even) — pinned by a
//!   test against Qt's answers.
//!
//! Known difference: [`geometry::order_corners`] sorts stably where the C++ `std::sort` does not;
//! only corners at the same angle from their centre (a corner given twice) can come out in
//! another order.

#![forbid(unsafe_code)]

pub mod detect;
pub mod geometry;
pub mod raster;
pub mod scanpdf;
pub mod straighten;

pub use detect::{MIN_CONTRAST, MIN_SIDE, WORK_SIDE, detect_document, otsu_threshold};
pub use geometry::{
    Homography, Quad, area, clamped, full_quad, homography, is_convex, order_corners,
    straightened_size,
};
pub use raster::{
    Gray, Rgb, blue, blurred, green, luma, red, rgb, sample_gray, sample_rgb, shrunk, to_gray,
    to_rgb,
};
pub use scanpdf::{JpegInfo, PDF_LONG_SIDE, jpeg_info, pdf_page_size, scan_pdf};
pub use straighten::{
    Look, MAX_PAGE_SIDE, apply_look, evened_out, ink_threshold, look_name, look_named, paper_light,
    straighten,
};

/// A point in an image's pixels (`QPointF`): x to the right, y down.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// `QPointF::dotProduct`.
    pub fn dot(self, other: Point) -> f64 {
        self.x * other.x + self.y * other.y
    }

    /// The length of the vector to it.
    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }
}

impl std::ops::Add for Point {
    type Output = Point;
    fn add(self, o: Point) -> Point {
        Point::new(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::Sub for Point {
    type Output = Point;
    fn sub(self, o: Point) -> Point {
        Point::new(self.x - o.x, self.y - o.y)
    }
}

impl std::ops::Mul<f64> for Point {
    type Output = Point;
    fn mul(self, f: f64) -> Point {
        Point::new(self.x * f, self.y * f)
    }
}

impl std::ops::Div<f64> for Point {
    type Output = Point;
    fn div(self, f: f64) -> Point {
        Point::new(self.x / f, self.y / f)
    }
}

impl std::ops::Neg for Point {
    type Output = Point;
    fn neg(self) -> Point {
        Point::new(-self.x, -self.y)
    }
}

/// A size in whole pixels (`QSize`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

impl Size {
    pub const fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }

    /// `QSize::isEmpty()`: a side below 1.
    pub fn is_empty(self) -> bool {
        self.width < 1 || self.height < 1
    }
}

/// A size in fractions (`QSizeF`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SizeF {
    pub width: f64,
    pub height: f64,
}

impl SizeF {
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

impl From<Size> for SizeF {
    fn from(s: Size) -> Self {
        SizeF::new(f64::from(s.width), f64::from(s.height))
    }
}

/// `std::lround` as an `i32` (half away from zero).
pub(crate) fn lround(v: f64) -> i32 {
    v.round() as i32
}
