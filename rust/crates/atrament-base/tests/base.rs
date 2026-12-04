//! `tests/atrament/base/tst_atrament_base.cpp`, ported: geometry, colours, the frame arena, the
//! coverage rasterizer, hashing.

use atrament_base::*;
use std::f64::consts::PI;

#[test]
fn rect_intersection() {
    let rows = [
        (
            "overlap",
            Rect::from_xywh(0., 0., 10., 10.),
            Rect::from_xywh(5., 5., 10., 10.),
            Rect::from_xywh(5., 5., 5., 5.),
            true,
        ),
        (
            "inside",
            Rect::from_xywh(0., 0., 10., 10.),
            Rect::from_xywh(2., 3., 4., 5.),
            Rect::from_xywh(2., 3., 4., 5.),
            true,
        ),
        (
            "touching",
            Rect::from_xywh(0., 0., 10., 10.),
            Rect::from_xywh(10., 0., 10., 10.),
            Rect::from_xywh(10., 0., 0., 10.),
            false,
        ),
        (
            "apart",
            Rect::from_xywh(0., 0., 10., 10.),
            Rect::from_xywh(20., 20., 5., 5.),
            Rect::from_xywh(20., 20., 0., 0.),
            false,
        ),
    ];
    for (name, a, b, expected, intersects) in rows {
        assert_eq!(a.intersects(&b), intersects, "{name}");
        assert_eq!(a.intersected(&b), expected, "{name}");
        assert_eq!(a.intersected(&b).is_empty(), !intersects, "{name}");
    }
}

#[test]
fn rect_union_and_inset() {
    let a = Rect::from_xywh(0., 0., 10., 10.);
    let b = Rect::from_xywh(20., 5., 5., 20.);
    assert_eq!(a.united(&b), Rect::from_ltrb(0., 0., 25., 25.));
    assert_eq!(Rect::default().united(&b), b);
    assert_eq!(
        a.inset(&Edges::new(1., 2., 3., 4.)),
        Rect::from_ltrb(4., 1., 8., 7.)
    );
    // Insets larger than the rectangle leave nothing, never a negative size.
    assert_eq!(a.inset(&Edges::all(8.)).size, size(0., 0.));
    assert_eq!(
        Rect::from_ltrb(0.4, 0.6, 10.2, 9.5).rounded_out(),
        Rect::from_ltrb(0., 0., 11., 10.)
    );
    assert_eq!(
        Rect::from_ltrb(0.4, 0.6, 10.2, 9.5).snapped(),
        Rect::from_ltrb(0., 1., 10., 10.)
    );
    assert!(a.contains(pt(0., 0.)));
    assert!(!a.contains(pt(10., 5.))); // half-open
}

#[test]
fn corners_clamp() {
    let c = Corners::new(50., 2., -3., 8.).clamped_to(size(20., 10.));
    assert_eq!(c, Corners::new(5., 2., 0., 5.));
}

#[test]
fn color_hex() {
    let c = rgb(0x336699);
    assert_eq!(c.r, 0x33 as f32 / 255.0);
    assert_eq!(c.g, 0x66 as f32 / 255.0);
    assert_eq!(c.b, 0x99 as f32 / 255.0);
    assert_eq!(c.a, 1.0);
    assert_eq!(rgba(0xff000080).a, 128.0 / 255.0);
    let p = PremulColor::from_color(rgba(0xffffff80));
    assert_eq!(p.r, p.a);
}

/// QCOMPARE's comparison of floats: qFuzzyCompare, and qFuzzyIsNull when one side is 0.
fn fuzzy(a: f32, b: f32) -> bool {
    if a == 0.0 || b == 0.0 {
        (a + b).abs() <= 1e-5
    } else {
        (a - b).abs() * 100000.0 <= a.abs().min(b.abs())
    }
}

#[test]
fn color_hsl() {
    // (QCOMPARE of floats is fuzzy: 0 means within 1e-5 — the blue of red is 3.6e-7 in both.)
    let red = Color::hsla(0., 1., 0.5, 1.);
    assert!(fuzzy(red.r, 1.) && fuzzy(red.g, 0.) && fuzzy(red.b, 0.));
    let gray = Color::hsla(123., 0., 0.25, 1.);
    assert_eq!((gray.r, gray.g), (0.25, 0.25));
    let wrapped = Color::hsla(-240., 1., 0.5, 1.); // = 120: green
    assert!((wrapped.g - 1.).abs() < 1e-5 && wrapped.r < 1e-5);
}

#[test]
fn color_oklch() {
    // White and black are exact; a mid grey has equal components.
    let w = Color::oklch(1., 0., 0., 1.);
    assert!((w.r - 1.).abs() < 1e-3 && (w.g - 1.).abs() < 1e-3 && (w.b - 1.).abs() < 1e-3);
    let k = Color::oklch(0., 0., 0., 1.);
    assert!(k.r < 1e-4 && k.g < 1e-4 && k.b < 1e-4);
    let g = Color::oklch(0.6, 0., 200., 1.);
    assert!((g.r - g.g).abs() < 1e-3 && (g.g - g.b).abs() < 1e-3);
    // A saturated colour stays within sRGB (clipped).
    let c = Color::oklch(0.7, 0.4, 30., 1.);
    for v in [c.r, c.g, c.b] {
        assert!((0.0..=1.0).contains(&v));
    }
}

#[test]
fn arena_alignment_and_reuse() {
    let mut arena = FrameArena::with_capacity(1024);
    let a = arena.alloc([0u8; 3]) as *mut [u8; 3] as usize;
    let b = arena.alloc(0u64) as *mut u64 as usize;
    let c = arena.alloc(0u128) as *mut u128 as usize;
    assert_eq!(b % 8, 0);
    assert_eq!(c % std::mem::align_of::<u128>(), 0);
    assert!(arena.used() >= 3 + 8 + 16);
    let capacity = arena.capacity();
    arena.reset();
    assert_eq!(arena.used(), 0);
    // The same memory again after a reset: a steady frame allocates nothing new.
    let a2 = arena.alloc([0u8; 3]) as *mut [u8; 3] as usize;
    assert_eq!(a2, a);
    for _ in 0..60 {
        arena.alloc([0u64; 5]);
    }
    arena.reset();
    let grown = arena.capacity();
    assert!(grown > capacity);
    for _ in 0..60 {
        arena.alloc([0u64; 5]);
    }
    assert_eq!(arena.capacity(), grown);
    // And again: a frame that needed more chunks than one gets one chunk for all of it.
    arena.reset();
    for _ in 0..60 {
        arena.alloc([0u64; 5]);
    }
    assert_eq!(arena.capacity(), grown);
}

struct Tracked<'a> {
    log: &'a std::cell::RefCell<Vec<i32>>,
    id: i32,
}
impl Drop for Tracked<'_> {
    fn drop(&mut self) {
        self.log.borrow_mut().push(self.id);
    }
}

#[test]
fn arena_boxes_run_their_destructors() {
    // What the C++ registered with the arena is an ArenaBox here: dropped with the frame's tree,
    // in the tree's order (a Vec of children drops front to back), before reset() may run.
    let log = std::cell::RefCell::new(Vec::new());
    let mut arena = FrameArena::new();
    arena.reset();
    {
        let mut v = ArenaVec::new_in(arena.bump());
        v.push(ArenaBox::new_in(Tracked { log: &log, id: 1 }, arena.bump()));
        v.push(ArenaBox::new_in(Tracked { log: &log, id: 2 }, arena.bump()));
        arena.alloc(5i32); // nothing to drop
        let three = ArenaBox::new_in(Tracked { log: &log, id: 3 }, arena.bump());
        drop(three);
        drop(v);
    }
    arena.reset();
    assert_eq!(*log.borrow(), vec![3, 1, 2]);
}

#[test]
fn arena_large_allocation() {
    let mut arena = FrameArena::with_capacity(256);
    let big = arena.bump().alloc_slice_fill_copy(10000, b'x');
    let (big_start, big_end) = (big.as_ptr() as usize, big.as_ptr() as usize + big.len());
    let small = arena.bump().alloc_slice_fill_copy(10, 0u8).as_ptr() as usize;
    assert!(small < big_start || small >= big_end);
    assert!(arena.capacity() >= 10000);
    arena.reset();
}

#[test]
fn arena_vector() {
    let mut arena = FrameArena::new();
    {
        let mut v = ArenaVec::new_in(arena.bump());
        for i in 0..1000 {
            v.push(i);
        }
        assert_eq!(v.iter().sum::<i32>(), 999 * 1000 / 2);
    }
    // (The vector's memory came from the arena; dropped last, bumpalo took its bytes back.)
    assert!(arena.capacity() >= 1000 * std::mem::size_of::<i32>());
    let s = arena.alloc_str("zażółć gęślą jaźń");
    assert_eq!(s.len(), "zażółć gęślą jaźń".len());
    arena.reset();
}

fn coverage_bytes(r: &CoverageRasterizer, w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    r.accumulate_bytes(&mut out, w);
    out
}

fn coverage_floats(r: &CoverageRasterizer) -> Vec<f32> {
    let mut out = Vec::new();
    r.accumulate(&mut out);
    out
}

#[test]
fn coverage_full_pixels() {
    let mut r = CoverageRasterizer::new();
    r.reset(8, 8);
    r.move_to(pt(2., 2.));
    r.line_to(pt(6., 2.));
    r.line_to(pt(6., 6.));
    r.line_to(pt(2., 6.));
    r.close();
    let out = coverage_bytes(&r, 8, 8);
    for y in 0..8 {
        for x in 0..8 {
            let inside = (2..6).contains(&x) && (2..6).contains(&y);
            assert_eq!(out[y * 8 + x], if inside { 255 } else { 0 });
        }
    }
}

#[test]
fn coverage_half_pixel() {
    // A square from 1.5 to 3.5: its edge pixels are half covered, the corners a quarter.
    let mut r = CoverageRasterizer::new();
    r.reset(5, 5);
    r.move_to(pt(1.5, 1.5));
    r.line_to(pt(3.5, 1.5));
    r.line_to(pt(3.5, 3.5));
    r.line_to(pt(1.5, 3.5));
    r.close();
    let out = coverage_floats(&r);
    let at = |x: usize, y: usize| out[y * 5 + x];
    assert!((at(2, 2) - 1.0).abs() < 1e-5);
    assert!((at(1, 2) - 0.5).abs() < 1e-5);
    assert!((at(2, 1) - 0.5).abs() < 1e-5);
    assert!((at(1, 1) - 0.25).abs() < 1e-5);
    assert!((at(3, 3) - 0.25).abs() < 1e-5);
    assert_eq!(at(0, 0), 0.0);
    assert_eq!(at(4, 4), 0.0);
}

#[test]
fn coverage_circle_area() {
    // A circle of radius 20 from four cubic Béziers: the covered area is πr² within 0.5 %.
    let mut r = CoverageRasterizer::new();
    r.reset(50, 50);
    let k = 0.5522847f32 * 20.;
    let c = pt(25., 25.);
    r.move_to(pt(c.x + 20., c.y));
    r.cubic_to(
        pt(c.x + 20., c.y + k),
        pt(c.x + k, c.y + 20.),
        pt(c.x, c.y + 20.),
    );
    r.cubic_to(
        pt(c.x - k, c.y + 20.),
        pt(c.x - 20., c.y + k),
        pt(c.x - 20., c.y),
    );
    r.cubic_to(
        pt(c.x - 20., c.y - k),
        pt(c.x - k, c.y - 20.),
        pt(c.x, c.y - 20.),
    );
    r.cubic_to(
        pt(c.x + k, c.y - 20.),
        pt(c.x + 20., c.y - k),
        pt(c.x + 20., c.y),
    );
    r.close();
    let area: f64 = coverage_floats(&r).iter().map(|&v| v as f64).sum();
    let expected = PI * 400.;
    assert!((area - expected).abs() / expected < 0.005, "{area}");
}

#[test]
fn coverage_quad_area() {
    // The parabola from (0, 10) through the control (10, -10) to (20, 10) closed by its chord: two
    // thirds of 20 × 10, within 1 % — also when the curve starts a contour after a close().
    for after_close in [false, true] {
        let mut r = CoverageRasterizer::new();
        r.reset(24, 12);
        r.move_to(pt(0., 10.));
        if after_close {
            r.close();
        }
        r.quad_to(pt(10., -10.), pt(20., 10.));
        r.close();
        let area: f64 = coverage_floats(&r).iter().map(|&v| v as f64).sum();
        assert!((area - 400. / 3.).abs() / (400. / 3.) < 0.01, "{area}");
    }
}

#[test]
fn coverage_contours_without_move_to() {
    // A line_to with no contour open starts one there; a cubic_to after close() starts at the
    // closed contour's start; a one-row target is filled as any other.
    let mut r = CoverageRasterizer::new();
    r.reset(8, 1);
    r.line_to(pt(2., 0.));
    r.line_to(pt(6., 0.));
    r.line_to(pt(6., 1.));
    r.line_to(pt(2., 1.));
    r.close();
    assert_eq!(
        coverage_bytes(&r, 8, 1),
        vec![0, 0, 255, 255, 255, 255, 0, 0]
    );

    let mut c = CoverageRasterizer::new();
    c.reset(10, 10);
    c.move_to(pt(1., 1.));
    c.close();
    c.cubic_to(pt(9., 1.), pt(9., 1.), pt(9., 9.)); // (a triangle's two sides)
    c.close();
    let area: f64 = coverage_floats(&c).iter().map(|&v| v as f64).sum();
    assert!(area > 25. && area < 32., "{area}");
}

#[test]
fn coverage_winding_of_hole() {
    // An outer square clockwise and an inner one counter-clockwise: a ring with a hole.
    let mut r = CoverageRasterizer::new();
    r.reset(10, 10);
    r.move_to(pt(0., 0.));
    r.line_to(pt(10., 0.));
    r.line_to(pt(10., 10.));
    r.line_to(pt(0., 10.));
    r.close();
    r.move_to(pt(3., 3.));
    r.line_to(pt(3., 7.));
    r.line_to(pt(7., 7.));
    r.line_to(pt(7., 3.));
    r.close();
    let out = coverage_bytes(&r, 10, 10);
    assert_eq!(out[0], 255);
    assert_eq!(out[5 * 10 + 5], 0);
    assert_eq!(out[5 * 10 + 2], 255);
}

#[test]
fn coverage_clips_outside() {
    // A shape larger than the target, partly to the left and above: full coverage inside.
    let mut r = CoverageRasterizer::new();
    r.reset(4, 4);
    r.move_to(pt(-10., -10.));
    r.line_to(pt(2., -10.));
    r.line_to(pt(2., 20.));
    r.line_to(pt(-10., 20.));
    r.close();
    let out = coverage_bytes(&r, 4, 4);
    for y in 0..4 {
        assert_eq!(&out[y * 4..y * 4 + 4], &[255, 255, 0, 0]);
    }
}

/// A square [from, to) on both axes, clockwise (y down) unless `reversed`.
fn square(from: f32, to: f32, reversed: bool) -> Vec<Point> {
    if reversed {
        vec![pt(from, from), pt(from, to), pt(to, to), pt(to, from)]
    } else {
        vec![pt(from, from), pt(to, from), pt(to, to), pt(from, to)]
    }
}

/// A pentagram around (6, 6), radius 6: one contour crossing itself, its middle wound twice.
fn pentagram() -> Vec<Point> {
    (0..5)
        .map(|i| {
            let a = -PI / 2. + i as f64 * 4. * PI / 5.;
            pt((6. + 6. * a.cos()) as f32, (6. + 6. * a.sin()) as f32)
        })
        .collect()
}

fn rasterized(contours: &[Vec<Point>], rule: FillRule) -> CoverageRasterizer {
    let mut r = CoverageRasterizer::new();
    r.reset(12, 12);
    r.set_fill_rule(rule);
    for contour in contours {
        r.move_to(contour[0]);
        for p in &contour[1..] {
            r.line_to(*p);
        }
        r.close();
    }
    r
}

#[test]
fn coverage_fill_rule() {
    // Contours in a 12 × 12 target; a pixel's coverage under each rule (8-bit, the floats' the same).
    let nested = vec![square(0., 12., false), square(3., 9., false)];
    let ring = vec![square(0., 12., false), square(3., 9., true)];
    let three = vec![
        square(0., 12., false),
        square(2., 10., false),
        square(4., 8., false),
    ];
    let half = vec![square(0., 12., false), square(3.5, 8.5, false)];
    let star = vec![pentagram()];
    use FillRule::*;
    type Row<'a> = (&'a str, &'a Vec<Vec<Point>>, FillRule, (usize, usize), u8);
    let rows: Vec<Row> = vec![
        (
            "nested, non-zero: the middle filled",
            &nested,
            NonZero,
            (6, 6),
            255,
        ),
        (
            "nested, even-odd: the middle a hole",
            &nested,
            EvenOdd,
            (6, 6),
            0,
        ),
        (
            "nested, even-odd: the outer band filled",
            &nested,
            EvenOdd,
            (1, 6),
            255,
        ),
        (
            "ring, non-zero: a hole (unchanged)",
            &ring,
            NonZero,
            (6, 6),
            0,
        ),
        ("ring, even-odd: a hole", &ring, EvenOdd, (6, 6), 0),
        (
            "ring, non-zero: the band filled",
            &ring,
            NonZero,
            (1, 6),
            255,
        ),
        (
            "three, even-odd: the innermost filled",
            &three,
            EvenOdd,
            (6, 6),
            255,
        ),
        (
            "three, even-odd: the second band a hole",
            &three,
            EvenOdd,
            (3, 6),
            0,
        ),
        (
            "half pixel, even-odd: the hole's edge half",
            &half,
            EvenOdd,
            (3, 6),
            128,
        ),
        (
            "half pixel, even-odd: the hole's corner",
            &half,
            EvenOdd,
            (3, 3),
            191,
        ),
        (
            "half pixel, non-zero: the edge full",
            &half,
            NonZero,
            (3, 6),
            255,
        ),
        (
            "pentagram, non-zero: the middle filled",
            &star,
            NonZero,
            (6, 6),
            255,
        ),
        (
            "pentagram, even-odd: the middle a hole",
            &star,
            EvenOdd,
            (6, 6),
            0,
        ),
        ("pentagram, non-zero: a point", &star, NonZero, (6, 1), 124),
        (
            "pentagram, even-odd: a point as non-zero's",
            &star,
            EvenOdd,
            (6, 1),
            124,
        ),
    ];
    for (name, contours, rule, (x, y), coverage) in rows {
        let r = rasterized(contours, rule);
        let bytes = coverage_bytes(&r, 12, 12);
        let floats = coverage_floats(&r);
        let at = y * 12 + x;
        assert_eq!(bytes[at], coverage, "{name}");
        assert_eq!((floats[at] * 255.0 + 0.5) as u8, coverage, "{name}");
    }
}

#[test]
fn coverage_fill_rule_keeps_edges() {
    // One contour wound once: both rules give its anti-aliased edges the same coverage.
    let circle = vec![
        (0..64)
            .map(|i| {
                let a = i as f64 * PI / 32.;
                pt((6. + 4.7 * a.cos()) as f32, (6. + 4.7 * a.sin()) as f32)
            })
            .collect::<Vec<_>>(),
    ];
    let non_zero = coverage_floats(&rasterized(&circle, FillRule::NonZero));
    let even_odd = coverage_floats(&rasterized(&circle, FillRule::EvenOdd));
    assert_eq!(non_zero.len(), even_odd.len());
    for (i, (a, b)) in non_zero.iter().zip(&even_odd).enumerate() {
        assert!((a - b).abs() < 1e-5, "{i}");
    }
    assert!(non_zero.iter().any(|&c| c > 0.1 && c < 0.9));
}

#[test]
fn hash_stable() {
    assert_eq!(hash_str("ąę", HASH_SEED), hash_str("ąę", HASH_SEED));
    assert_ne!(hash_str("ą", HASH_SEED), hash_str("a", HASH_SEED));
    assert_ne!(hash_combine(1, 2), hash_combine(2, 1));
    assert_eq!(hash_float(0.0, HASH_SEED), hash_float(-0.0, HASH_SEED));
    // FNV-1a's published vectors (the C++ hashBytes is the same function).
    assert_eq!(hash_bytes(b"", HASH_SEED), 0xcbf29ce484222325);
    assert_eq!(hash_bytes(b"a", HASH_SEED), 0xaf63dc4c8601ec8c);
}

#[test]
fn text_difference_on_character_boundaries() {
    let d = text_difference("zażółć", "zażółć gęślą");
    assert_eq!((d.from, d.to, d.inserted), (10, 10, " gęślą"));
    // ó → ò share their first byte (0xC3): the change starts at the character, not inside it.
    let d = text_difference("kóło", "kòło");
    assert_eq!((d.from, d.to, d.inserted), (1, 3, "ò"));
    // ą (C4 85) → ę (C4 99) at the end: the common suffix does not split a character either.
    let d = text_difference("mąka", "męka");
    assert_eq!((d.from, d.to, d.inserted), (1, 3, "ę"));
    let d = text_difference("ćma", "ćma");
    assert!(d.is_empty());
    let d = text_difference("aaa", "aa");
    assert_eq!((d.from, d.to, d.inserted), (2, 3, ""));
    let d = text_difference("", "😀");
    assert_eq!((d.from, d.to, d.inserted), (0, 0, "😀"));
}
