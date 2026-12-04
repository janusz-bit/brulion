//! The port of `tests/core/docscan/tst_docscan.cpp`: the page found on synthetic photos — a sheet
//! with a grid, corner marks and lines of "text" drawn in perspective on a textured background,
//! also dark on light, small, turned, near the edge — with its corners within a tolerance; no page
//! where there is none (a plain or graded photo, a plate, a sheet filling the photo, one too
//! small, a tiny photo); the perspective of four points, the corners' order, the straightened
//! page with its marks where the sheet has them, and the scan's looks (the light of a lamp evened
//! out, black and white).

use brulion_docscan::*;

/// The sheet's size in its own units (A4 in millimetres).
const SHEET: SizeF = SizeF::new(210.0, 297.0);

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// A rectangle (x, y, width, height).
#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    /// `QRectF::contains` (edges included).
    fn contains(&self, q: Point) -> bool {
        q.x >= self.x && q.x <= self.x + self.w && q.y >= self.y && q.y <= self.y + self.h
    }
    fn adjusted(&self, d: f64) -> Rect {
        Rect::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
}

/// Where the sheet's dark marks are (a square of 20 × 20 at each corner, 10 in from its edges).
const MARKS: [Rect; 4] = [
    Rect::new(10.0, 10.0, 20.0, 20.0),
    Rect::new(180.0, 10.0, 20.0, 20.0),
    Rect::new(180.0, 267.0, 20.0, 20.0),
    Rect::new(10.0, 267.0, 20.0, 20.0),
];

/// The sheet's brightness at the point `q` of it (its units), `ink` the darkness of its marks.
fn sheet_at(q: Point, paper: i32, ink: i32) -> i32 {
    if MARKS.iter().any(|m| m.contains(q)) {
        return ink;
    }
    // Lines of "text": dashes of 4 units every 12, words of 30 with gaps.
    let text_line = q.y > 50.0 && q.y < 250.0 && q.y % 12.0 < 3.0;
    let word = q.x > 25.0 && q.x < 185.0 && q.x % 36.0 < 30.0;
    if text_line && word {
        return ink + 30;
    }
    // A light grid every 20 units.
    if q.x % 20.0 < 0.6 || q.y % 20.0 < 0.6 {
        return paper - 40;
    }
    paper
}

/// The background's brightness at (x, y): `base` with a fixed texture (wood's grain, ± 12).
fn background_at(x: i32, y: i32, base: i32) -> i32 {
    let h = (x as u32).wrapping_mul(73_856_093) ^ (y as u32).wrapping_mul(19_349_663);
    base + (h % 25) as i32 - 12 + (6.0 * (f64::from(x) * 0.05 + f64::from(y) * 0.01).sin()) as i32
}

struct Scene {
    size: Size,
    corners: Quad,
    background: i32,
    paper: i32,
    ink: i32,
}

/// A photo of the sheet lying at `scene.corners` (each pixel 3 × 3 samples).
fn photo_of(scene: &Scene) -> Rgb {
    let to_sheet = homography(&scene.corners, &full_quad(SHEET, 0.0)).expect("a perspective");
    let mut out = Rgb::filled(scene.size.width, scene.size.height, 0);
    for y in 0..scene.size.height {
        for x in 0..scene.size.width {
            let mut sum = 0;
            for s in 0..9 {
                let at = p(
                    f64::from(x) + (f64::from(s % 3) + 0.5) / 3.0,
                    f64::from(y) + (f64::from(s / 3) + 0.5) / 3.0,
                );
                let q = to_sheet.map(at);
                let on = q.x >= 0.0 && q.y >= 0.0 && q.x < SHEET.width && q.y < SHEET.height;
                sum += if on {
                    sheet_at(q, scene.paper, scene.ink)
                } else {
                    background_at(x, y, scene.background)
                };
            }
            let v = sum / 9;
            out.set(x, y, rgb(v, v - 4, v - 10)); // (a warm tint)
        }
    }
    out
}

fn distance(a: Point, b: Point) -> f64 {
    (a - b).length()
}

fn quad_text(q: &Quad) -> String {
    q.iter()
        .map(|p| format!("({:.1}, {:.1})", p.x, p.y))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The mean brightness of `image` in the rectangle `r` (fractions of its size).
fn mean_in(image: &Gray, r: Rect) -> f64 {
    let x0 = (r.x * f64::from(image.width)) as i32;
    let x1 = (x0 + 1).max(((r.x + r.w) * f64::from(image.width)) as i32);
    let y0 = (r.y * f64::from(image.height)) as i32;
    let y1 = (y0 + 1).max(((r.y + r.h) * f64::from(image.height)) as i32);
    let mut sum = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            sum += f64::from(image.at(x, y));
        }
    }
    sum / f64::from((x1 - x0) * (y1 - y0))
}

/// The mark `m` of the sheet as a fraction of the sheet, shrunk by `inset` units on each side.
fn mark_fraction(m: Rect, inset: f64) -> Rect {
    let r = m.adjusted(inset);
    Rect::new(
        r.x / SHEET.width,
        r.y / SHEET.height,
        r.w / SHEET.width,
        r.h / SHEET.height,
    )
}

// ---- pixels -------------------------------------------------------------------------------------

#[test]
fn images_of_pixels() {
    assert!(Rgb::filled(0, 5, 0).is_null());
    assert_eq!(Rgb::filled(0, 5, 0).height, 0);
    assert_eq!(Gray::filled(5, 0, 0).width, 0);
    assert!(Gray::filled(5, -1, 0).is_null());
    assert!(Rgb::default().is_null());
    let colour = Rgb::filled(3, 2, rgb(300, -5, 128));
    assert_eq!(colour.pixels.len(), 6);
    assert_eq!(colour.at(2, 1), 0xffff0080);
    assert_eq!(red(colour.at(0, 0)), 255);
    assert_eq!(green(colour.at(0, 0)), 0);
    assert_eq!(blue(colour.at(0, 0)), 128);
    // qGray()'s weights.
    assert_eq!(luma(rgb(255, 255, 255)), 255);
    assert_eq!(luma(rgb(0, 0, 0)), 0);
    assert_eq!(luma(rgb(255, 0, 0)), 87);
    assert_eq!(luma(rgb(0, 255, 0)), 127);
    assert_eq!(luma(rgb(0, 0, 255)), 39);
    let gray = to_gray(&colour);
    assert_eq!(gray.width, 3);
    assert_eq!(gray.height, 2);
    assert_eq!(i32::from(gray.at(1, 1)), luma(rgb(255, 0, 128)));
    let back = to_rgb(&gray);
    let g = i32::from(gray.at(1, 1));
    assert_eq!(back.at(1, 1), rgb(g, g, g));
    assert!(to_gray(&Rgb::default()).is_null());
    assert!(to_rgb(&Gray::default()).is_null());
}

#[test]
fn shrinking_and_sampling() {
    // A 4 × 2 image: left half 0, right half 200.
    let mut g = Gray::filled(4, 2, 0);
    for y in 0..2 {
        g.set(2, y, 200);
        g.set(3, y, 200);
    }
    let half = shrunk(&g, 2);
    assert_eq!((half.width, half.height), (2, 1));
    assert_eq!(half.at(0, 0), 0);
    assert_eq!(half.at(1, 0), 200);
    assert_eq!(shrunk(&g, 4).pixels, g.pixels); // (small enough already)
    assert_eq!(shrunk(&g, 0).width, 1); // (at least one pixel a side)
    assert!(shrunk(&Gray::default(), 10).is_null());
    // A malformed image (a size, no pixels) stays as it is, whatever its size.
    let hollow = Gray {
        width: 40,
        height: 40,
        pixels: Vec::new(),
    };
    assert!(shrunk(&hollow, 2).is_null());
    // An odd size: means of what each pixel covers.
    let mut odd = Gray::filled(5, 3, 90);
    odd.set(4, 2, 0);
    let small = shrunk(&odd, 2);
    assert_eq!((small.width, small.height), (2, 1));
    assert_eq!(small.at(0, 0), 90);
    assert_eq!(small.at(1, 0), 80); // columns 2 … 4: (90 × 8 + 0) / 9
    // Between the centres of pixels 1 and 2 (x = 2): half way.
    assert_eq!(sample_gray(&g, 2.0, 1.0), 100.0);
    assert_eq!(sample_gray(&g, 1.5, 1.0), 0.0);
    assert_eq!(sample_gray(&g, 2.5, 0.5), 200.0);
    assert_eq!(sample_gray(&g, 2.25, 1.0), 150.0);
    // Outside: the nearest edge pixel.
    assert_eq!(sample_gray(&g, -10.0, -10.0), 0.0);
    assert_eq!(sample_gray(&g, 50.0, 50.0), 200.0);
    // Colour per channel.
    let mut c = Rgb::filled(2, 1, rgb(0, 100, 200));
    c.set(1, 0, rgb(100, 200, 0));
    assert_eq!(sample_rgb(&c, 1.0, 0.5), rgb(50, 150, 100));
    // The blur keeps a flat image and spreads a dot.
    assert_eq!(
        blurred(&Gray::filled(4, 4, 77)).pixels,
        Gray::filled(4, 4, 77).pixels
    );
    let mut dot = Gray::filled(3, 3, 0);
    dot.set(1, 1, 90);
    let spread = blurred(&dot);
    assert_eq!(spread.at(0, 0), 10);
    assert_eq!(spread.at(1, 1), 10);
    assert_eq!(spread.at(2, 2), 10);
}

// ---- geometry -----------------------------------------------------------------------------------

#[test]
fn corners_in_order() {
    let expected = [
        p(12.0, 10.0),
        p(300.0, 30.0),
        p(280.0, 400.0),
        p(20.0, 380.0),
    ];
    for rotation in 0..4 {
        let mut shuffled = [expected[2], expected[0], expected[3], expected[1]];
        shuffled.rotate_left(rotation);
        assert_eq!(order_corners(&shuffled), expected, "shifted {rotation}");
        // Anticlockwise as given: clockwise again.
        let reversed = [expected[0], expected[3], expected[2], expected[1]];
        assert_eq!(order_corners(&reversed), expected, "shifted {rotation}");
    }
}

#[test]
fn convex_and_area() {
    let square = [p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)];
    assert!(is_convex(&square));
    assert_eq!(area(&square), 100.0);
    let anticlockwise = [square[0], square[3], square[2], square[1]];
    assert!(is_convex(&anticlockwise));
    assert_eq!(area(&anticlockwise), 100.0);
    // A bow tie, a dent, a flat one, a corner twice.
    assert!(!is_convex(&[
        p(0.0, 0.0),
        p(10.0, 10.0),
        p(10.0, 0.0),
        p(0.0, 10.0)
    ]));
    assert!(!is_convex(&[
        p(0.0, 0.0),
        p(10.0, 0.0),
        p(3.0, 3.0),
        p(0.0, 10.0)
    ]));
    assert!(!is_convex(&[
        p(0.0, 0.0),
        p(5.0, 0.0),
        p(10.0, 0.0),
        p(20.0, 0.0)
    ]));
    assert!(!is_convex(&[
        p(0.0, 0.0),
        p(0.0, 0.0),
        p(10.0, 10.0),
        p(0.0, 10.0)
    ]));
    assert_eq!(
        area(&[p(0.0, 0.0), p(5.0, 0.0), p(10.0, 0.0), p(20.0, 0.0)]),
        0.0
    );
    assert_eq!(
        area(&[p(0.0, 0.0), p(4.0, 0.0), p(4.0, 3.0), p(4.0, 3.0)]),
        6.0
    );
}

#[test]
fn full_and_clamped() {
    assert_eq!(
        full_quad(SizeF::new(200.0, 100.0), 0.0),
        [p(0.0, 0.0), p(200.0, 0.0), p(200.0, 100.0), p(0.0, 100.0)]
    );
    assert_eq!(
        full_quad(SizeF::new(200.0, 100.0), 0.1),
        [p(20.0, 10.0), p(180.0, 10.0), p(180.0, 90.0), p(20.0, 90.0)]
    );
    // At most 0.45 in, never outside.
    assert_eq!(full_quad(SizeF::new(100.0, 100.0), 0.9)[0], p(45.0, 45.0));
    assert_eq!(
        full_quad(SizeF::new(100.0, 100.0), -1.0)[2],
        p(100.0, 100.0)
    );
    let out = [p(-5.0, 3.0), p(250.0, -1.0), p(120.0, 140.0), p(7.0, 99.0)];
    assert_eq!(
        clamped(&out, SizeF::new(200.0, 100.0)),
        [p(0.0, 3.0), p(200.0, 0.0), p(120.0, 100.0), p(7.0, 99.0)]
    );
}

#[test]
fn straightened_sizes() {
    // The longer of each pair of sides.
    let q = [p(0.0, 0.0), p(100.0, 0.0), p(110.0, 210.0), p(-10.0, 200.0)];
    let s = straightened_size(&q, 10000);
    assert_eq!(s.width, 120);
    assert_eq!(s.height, 10.0f64.hypot(210.0).round() as i32);
    // Scaled down to the longest side asked for, never up.
    assert_eq!(
        straightened_size(&full_quad(SizeF::new(400.0, 200.0), 0.0), 100),
        Size::new(100, 50)
    );
    assert_eq!(
        straightened_size(&full_quad(SizeF::new(40.0, 20.0), 0.0), 100),
        Size::new(40, 20)
    );
    assert_eq!(
        straightened_size(&full_quad(SizeF::new(1000.0, 1.0), 0.0), 10),
        Size::new(10, 1)
    );
    assert_eq!(
        straightened_size(&full_quad(SizeF::new(1.0, 1000.0), 0.0), 10),
        Size::new(1, 10)
    );
    assert!(
        straightened_size(
            &[p(0.0, 0.0), p(10.0, 10.0), p(10.0, 0.0), p(0.0, 10.0)],
            100
        )
        .is_empty()
    );
}

#[test]
fn perspective_of_four_points() {
    let from = full_quad(SizeF::new(100.0, 100.0), 0.0);
    let to = [
        p(10.0, 20.0),
        p(200.0, 5.0),
        p(230.0, 260.0),
        p(-15.0, 190.0),
    ];
    let h = homography(&from, &to).expect("a perspective");
    for i in 0..4 {
        assert!(distance(h.map(from[i]), to[i]) < 1e-9, "{i}");
    }
    // The square's centre goes where the quad's diagonals cross (a perspective keeps lines).
    let c = h.map(p(50.0, 50.0));
    let on_line = |a: Point, b: Point, q: Point| {
        ((b.x - a.x) * (q.y - a.y) - (b.y - a.y) * (q.x - a.x)).abs()
    };
    assert!(on_line(to[0], to[2], c) < 1e-6);
    assert!(on_line(to[1], to[3], c) < 1e-6);
    // And back.
    let back = h.inverted().expect("an inverse");
    for q in [p(3.0, 7.0), p(77.0, 41.0), p(100.0, 0.0)] {
        assert!(distance(back.map(h.map(q)), q) < 1e-9);
    }
    // The identity by default; a plain scale.
    assert_eq!(Homography::default().map(p(3.0, 4.0)), p(3.0, 4.0));
    let twice = homography(&from, &full_quad(SizeF::new(200.0, 300.0), 0.0)).expect("a scale");
    assert!(distance(twice.map(p(10.0, 10.0)), p(20.0, 30.0)) < 1e-9);
    // None for three corners on a line, nor for a corner twice; a singular matrix has no inverse.
    assert!(
        homography(
            &from,
            &[p(0.0, 0.0), p(5.0, 5.0), p(10.0, 10.0), p(0.0, 10.0)]
        )
        .is_none()
    );
    assert!(homography(&[from[0], from[0], from[2], from[3]], &to).is_none());
    let flat = Homography {
        m: [1.0, 2.0, 3.0, 2.0, 4.0, 6.0, 0.0, 0.0, 1.0],
    };
    assert!(flat.inverted().is_none());
}

// ---- finding the page ---------------------------------------------------------------------------

#[test]
fn otsu_splits_two_classes() {
    let mut h = [0i32; 256];
    assert_eq!(otsu_threshold(&h), 0);
    h[40] = 100;
    h[45] = 50;
    h[200] = 80;
    h[210] = 90;
    let t = otsu_threshold(&h);
    assert!((45..200).contains(&t), "{t}");
    let mut one = [0i32; 256];
    one[128] = 10;
    assert_eq!(otsu_threshold(&one), 0); // (one class: nothing splits it)
}

#[test]
fn finds_the_page() {
    let rows: [(&str, Size, Quad, i32, i32, i32); 8] = [
        (
            "straight",
            Size::new(640, 480),
            [
                p(200.0, 60.0),
                p(440.0, 60.0),
                p(440.0, 420.0),
                p(200.0, 420.0),
            ],
            60,
            235,
            20,
        ),
        (
            "perspective",
            Size::new(640, 480),
            [
                p(180.0, 50.0),
                p(470.0, 70.0),
                p(520.0, 440.0),
                p(130.0, 410.0),
            ],
            70,
            230,
            25,
        ),
        (
            "turned 30°",
            Size::new(800, 800),
            [
                p(330.0, 120.0),
                p(590.0, 270.0),
                p(370.0, 650.0),
                p(110.0, 500.0),
            ],
            50,
            240,
            30,
        ),
        (
            "portrait photo",
            Size::new(1200, 1600),
            [
                p(170.0, 210.0),
                p(1050.0, 160.0),
                p(1100.0, 1400.0),
                p(120.0, 1450.0),
            ],
            90,
            225,
            30,
        ),
        (
            "dark cover on a light desk",
            Size::new(640, 480),
            [
                p(150.0, 80.0),
                p(480.0, 100.0),
                p(470.0, 400.0),
                p(160.0, 420.0),
            ],
            220,
            50,
            10,
        ),
        (
            "a sixth of the photo",
            Size::new(640, 480),
            [
                p(220.0, 120.0),
                p(420.0, 130.0),
                p(410.0, 370.0),
                p(215.0, 365.0),
            ],
            60,
            235,
            20,
        ),
        (
            "near the edge",
            Size::new(640, 480),
            [p(6.0, 8.0), p(400.0, 4.0), p(410.0, 470.0), p(4.0, 474.0)],
            60,
            235,
            20,
        ),
        (
            "small photo",
            Size::new(120, 90),
            [p(30.0, 10.0), p(90.0, 14.0), p(86.0, 80.0), p(28.0, 78.0)],
            60,
            235,
            20,
        ),
    ];
    for (name, size, corners, background, paper, ink) in rows {
        let photo = photo_of(&Scene {
            size,
            corners,
            background,
            paper,
            ink,
        });
        let found =
            detect_document(&to_gray(&photo)).unwrap_or_else(|| panic!("{name}: no page found"));
        // Within 1.5 % of the photo's longer side (two pixels for the small one).
        let tolerance = 2.0f64.max(0.015 * f64::from(size.width.max(size.height)));
        for i in 0..4 {
            assert!(
                distance(found[i], corners[i]) <= tolerance,
                "{name}: corner {i}: found {}, drawn {}",
                quad_text(&found),
                quad_text(&corners)
            );
        }
    }
}

#[test]
#[allow(clippy::if_same_then_else)] // (the C++ test's chain of kinds, kept)
fn no_page_where_there_is_none() {
    const W: i32 = 400;
    const H: i32 = 300;
    let kinds = [
        "plain",
        "graded",
        "a plate",
        "filling the photo",
        "too small a sheet",
        "a thin band",
    ];
    for (kind, name) in kinds.iter().enumerate() {
        let mut g = Gray::filled(W, H, 0);
        for y in 0..H {
            for x in 0..W {
                let dx = f64::from(x) - 200.0;
                let dy = f64::from(y) - 150.0;
                let mut v = background_at(x, y, 100);
                if kind == 1 {
                    v = 20 + x * 200 / W;
                } else if kind == 2 && dx * dx + dy * dy < 120.0 * 120.0 {
                    v = 230;
                } else if kind == 3 {
                    v = 230 - if x % 40 < 2 { 100 } else { 0 };
                } else if kind == 4 && dx.abs() < 30.0 && dy.abs() < 40.0 {
                    v = 230;
                } else if kind == 5 && dy.abs() < 6.0 {
                    v = 230;
                }
                g.set(x, y, v.clamp(0, 255) as u8);
            }
        }
        let found = detect_document(&g);
        assert!(
            found.is_none(),
            "{name}: {}",
            found.map(|q| quad_text(&q)).unwrap_or_default()
        );
    }
}

#[test]
fn tiny_or_empty_photos() {
    assert!(detect_document(&Gray::default()).is_none());
    assert!(detect_document(&Gray::filled(10, 10, 200)).is_none());
    assert!(detect_document(&Gray::filled(1, 1000, 200)).is_none());
    // A sheet on a photo of exactly MIN_SIDE: looked at, not crashing.
    let mut g = Gray::filled(MIN_SIDE, MIN_SIDE, 40);
    for y in 3..13 {
        for x in 3..13 {
            g.set(x, y, 230);
        }
    }
    let found = detect_document(&g).expect("a page");
    assert!(distance(found[0], p(3.0, 3.0)) < 1.5);
    assert!(distance(found[2], p(13.0, 13.0)) < 1.5);
    // One pixel smaller: not looked at.
    assert!(detect_document(&Gray::filled(MIN_SIDE - 1, 40, 40)).is_none());
}

// ---- straightening and looks --------------------------------------------------------------------

#[test]
fn straightens_the_sheet() {
    let corners = [
        p(200.0, 40.0),
        p(430.0, 55.0),
        p(450.0, 440.0),
        p(180.0, 430.0),
    ];
    let photo = photo_of(&Scene {
        size: Size::new(640, 480),
        corners,
        background: 60,
        paper: 235,
        ink: 20,
    });
    let found = detect_document(&to_gray(&photo)).expect("a page");
    let page = straighten(&photo, &found, 1000);
    assert!(!page.is_null());
    assert_eq!(
        Size::new(page.width, page.height),
        straightened_size(&found, 1000)
    );
    // Roughly the sheet's proportions (the longer sides of a perspective overshoot a little).
    let aspect = f64::from(page.height) / f64::from(page.width);
    assert!(
        (aspect - SHEET.height / SHEET.width).abs() < 0.15,
        "{aspect}"
    );
    let g = to_gray(&page);
    // Each corner's mark dark where the sheet has it, the paper beside it light.
    for m in MARKS {
        let in_mark = mean_in(&g, mark_fraction(m, 4.0));
        assert!(in_mark < 70.0, "mark at {}, {}: {in_mark}", m.x, m.y);
    }
    assert!(mean_in(&g, mark_fraction(Rect::new(90.0, 25.0, 20.0, 15.0), 2.0)) > 180.0);
    // The same with the sheet's own corners: the marks as sharp.
    let exact = straighten(&photo, &corners, 1000);
    assert!(mean_in(&to_gray(&exact), mark_fraction(MARKS[2], 2.0)) < 60.0);
    // Nothing for a quad that is no page, nor of no photo.
    assert!(
        straighten(
            &photo,
            &[p(0.0, 0.0), p(10.0, 10.0), p(10.0, 0.0), p(0.0, 10.0)],
            MAX_PAGE_SIDE
        )
        .is_null()
    );
    assert!(straighten(&Rgb::default(), &corners, MAX_PAGE_SIDE).is_null());
    // Every column of the page sampled: the paper at its left and right edges.
    let edges = to_gray(&exact);
    assert!(edges.at(0, edges.height / 2) > 150);
    assert!(edges.at(edges.width - 1, edges.height / 2) > 150);
    // At most the size asked for.
    let small = straighten(&photo, &corners, 100);
    assert_eq!(small.width.max(small.height), 100);
}

#[test]
fn looks_of_a_scan() {
    // A page lit from the left: paper from 250 down to 150, ink dark, a grid line.
    const W: i32 = 300;
    const H: i32 = 200;
    let mut page = Rgb::filled(W, H, 0);
    for y in 0..H {
        for x in 0..W {
            let light = 250 - x / 3;
            let ink = (y > 50 && y < 56 && x > 30 && x < 270)
                || (x > 140 && x < 146 && y > 80 && y < 180);
            let v = if ink { light / 5 } else { light };
            page.set(x, y, rgb(v, v, v - 20));
        }
    }
    assert_eq!(apply_look(&page, Look::Original).pixels, page.pixels);
    let doc = to_gray(&apply_look(&page, Look::Document));
    // The paper as light on both sides, the ink still dark.
    let left = mean_in(&doc, Rect::new(0.02, 0.8, 0.1, 0.1));
    let right = mean_in(&doc, Rect::new(0.88, 0.8, 0.1, 0.1));
    assert!(left > 225.0 && right > 225.0, "{left} {right}");
    assert!((left - right).abs() < 20.0);
    assert!(
        mean_in(
            &doc,
            Rect::new(140.0 / f64::from(W), 0.5, 5.0 / f64::from(W), 0.3)
        ) < 90.0
    );
    assert!(
        mean_in(
            &doc,
            Rect::new(0.85, 52.0 / f64::from(H), 0.03, 3.0 / f64::from(H))
        ) < 90.0
    );
    // Black and white: nothing else, ink black, paper white.
    let bw = to_gray(&apply_look(&page, Look::BlackWhite));
    assert!(bw.pixels.iter().all(|&c| c == 0 || c == 255));
    assert_eq!(bw.at(143, 120), 0);
    assert_eq!(bw.at(280, 20), 255);
    assert_eq!(bw.at(10, 190), 255);
    // The light behind the page follows the lamp, not the ink.
    let light = paper_light(&to_gray(&page));
    assert!(light.at(143, 120) > 150);
    assert!(light.at(10, 100) > light.at(290, 100));
    assert!(paper_light(&Gray::default()).is_null());
    // The light reaches the page's last columns and rows (blocks rounded up).
    let mut edge_lit = Gray::filled(30, 30, 100);
    for y in 0..30 {
        for x in 22..30 {
            edge_lit.set(x, y, 250);
        }
    }
    assert!(paper_light(&edge_lit).at(29, 15) > 200);
    // A pixel brighter than the light around it is white, not wrapped round to black.
    let mut spot = Gray::filled(40, 40, 100);
    spot.set(20, 20, 255);
    assert_eq!(evened_out(&spot).at(20, 20), 255);
    // A white page stays white (nothing is darkest).
    assert!(
        evened_out(&Gray::filled(10, 10, 255))
            .pixels
            .iter()
            .all(|&c| c == 255)
    );
    assert!(evened_out(&Gray::default()).is_null());
    assert!(apply_look(&Rgb::default(), Look::Document).is_null());
}

#[test]
fn look_names() {
    for look in [Look::Original, Look::Document, Look::BlackWhite] {
        assert_eq!(look_named(look_name(look)), Some(look));
    }
    assert_eq!(look_name(Look::Document), "document");
    assert_eq!(look_name(Look::BlackWhite), "blackwhite");
    assert_eq!(look_name(Look::Original), "original");
    assert_eq!(look_named("sepia"), None);
    assert_eq!(look_named(""), None);
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn detection_never_panics(w in 1i32..60, h in 1i32..60, seed in any::<u32>()) {
            let mut g = Gray::filled(w, h, 0);
            for y in 0..h {
                for x in 0..w {
                    let v = (x as u32).wrapping_mul(2654435761) ^ (y as u32).wrapping_mul(40503) ^ seed;
                    g.set(x, y, (v >> 7) as u8);
                }
            }
            if let Some(q) = detect_document(&g) {
                for c in q {
                    prop_assert!(c.x >= 0.0 && c.y >= 0.0 && c.x <= f64::from(w) && c.y <= f64::from(h));
                }
            }
            let _ = apply_look(&to_rgb(&g), Look::BlackWhite);
        }

        #[test]
        fn ordered_corners_are_a_permutation(xs in proptest::array::uniform4(-500.0f64..500.0), ys in proptest::array::uniform4(-500.0f64..500.0)) {
            let q: Quad = std::array::from_fn(|i| Point::new(xs[i], ys[i]));
            let o = order_corners(&q);
            for c in q {
                prop_assert!(o.contains(&c));
            }
        }
    }
}
