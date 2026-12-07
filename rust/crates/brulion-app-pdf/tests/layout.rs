//! Port of `tests/app/pdf/tst_pdflayout.cpp` (all 13 test functions and every data row).

use brulion_app_pdf::{Anchor, PdfPageLayout};
use brulion_qt::geom::{Point, Size};

const A4_W: f64 = 595.28;
const A4_H: f64 = 841.89;
const A4: Size = Size::new(A4_W, A4_H);
const A4_LANDSCAPE: Size = Size::new(A4_H, A4_W);

fn near(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn three_pages_fit_width() {
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&[A4, A4, A4]);
    layout.set_geometry(800.0, 24.0, 12.0, 1e6);
    let fit = layout.fit_width_scale();
    layout.set_scale(fit);
    let k = (800.0 - 48.0) / A4_W;
    assert!(near(layout.scale(), k, 1e-9));
    let h = A4_H * k;
    assert_eq!(layout.count(), 3);
    assert!(near(layout.rect(0).x, 24.0, 0.01));
    assert!(near(layout.rect(0).y, 24.0, 0.01));
    assert!(near(layout.rect(0).width(), 752.0, 0.01));
    assert!(near(layout.rect(1).y, 24.0 + h + 12.0, 0.01));
    assert!(near(layout.rect(2).y, 24.0 + 2.0 * (h + 12.0), 0.01));
    assert!(near(
        layout.content_size().height,
        24.0 + 3.0 * h + 2.0 * 12.0 + 24.0,
        0.01
    ));
    assert!(near(layout.content_size().width, 800.0, 0.01));
    assert!(layout.rect(3).is_null());
}

#[test]
fn mixed_sizes() {
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&[A4, A4_LANDSCAPE, A4]);
    layout.set_geometry(1000.0, 20.0, 10.0, 1e6);
    let fit = layout.fit_width_scale();
    layout.set_scale(fit);
    assert!(near(layout.rect(1).width(), 960.0, 0.01));
    assert!(near(layout.rect(1).x, 20.0, 0.01));
    assert!(near(
        layout.rect(0).x,
        (1000.0 - layout.rect(0).width()) / 2.0,
        0.01
    ));
    assert!(near(
        layout.rect(0).height() / layout.rect(0).width(),
        A4_H / A4_W,
        1e-6
    ));
}

#[test]
fn fit_width_cap_centres() {
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&[A4]);
    layout.set_geometry(2400.0, 24.0, 12.0, 1000.0);
    let fit = layout.fit_width_scale();
    layout.set_scale(fit);
    assert!(near(layout.rect(0).width(), 1000.0, 0.01));
    assert!(near(layout.rect(0).x, 700.0, 0.01));
}

#[test]
fn zoom_past_the_viewport() {
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&[A4, A4]);
    layout.set_geometry(800.0, 24.0, 12.0, 1e6);
    let s = layout.fit_width_scale() * 3.0;
    layout.set_scale(s);
    assert!(layout.content_size().width > 800.0);
    assert!(near(layout.rect(0).x, 24.0, 0.01));
    assert!(near(
        layout.content_size().width,
        layout.rect(0).width() + 48.0,
        0.01
    ));
    layout.set_scale(1000.0);
    assert_eq!(layout.scale(), PdfPageLayout::MAX_SCALE);
    layout.set_scale(0.0);
    assert_eq!(layout.scale(), PdfPageLayout::MIN_SCALE);
    layout.set_scale(f64::NAN);
    assert_eq!(layout.scale(), PdfPageLayout::MIN_SCALE);
}

#[test]
fn hostile_sizes() {
    let rows: &[(&str, Size, Size)] = &[
        ("zero", Size::new(0.0, 0.0), A4_LANDSCAPE),
        ("negative", Size::new(-5.0, 10.0), A4_LANDSCAPE),
        ("not a number", Size::new(f64::NAN, 10.0), A4_LANDSCAPE),
        ("infinite", Size::new(f64::INFINITY, 10.0), A4_LANDSCAPE),
        (
            "a hostile strip",
            Size::new(1e6, 0.001),
            Size::new(1e6, 1e6 / 32.0),
        ),
        (
            "a hostile column",
            Size::new(0.001, 1e6),
            Size::new(1e6 / 32.0, 1e6),
        ),
        ("sane", Size::new(200.0, 300.0), Size::new(200.0, 300.0)),
    ];
    for &(name, size, expected) in rows {
        let mut layout = PdfPageLayout::new();
        layout.set_pages(&[size, A4_LANDSCAPE]);
        assert_eq!(layout.page_points(0), Some(expected), "{name}");
        // A PDF without a single valid size falls back to A4.
        layout.set_pages(&[Size::default(), Size::new(-1.0, -1.0)]);
        assert_eq!(layout.page_points(0), Some(PdfPageLayout::DEFAULT_PAGE));
        assert_eq!(layout.page_points(1), Some(PdfPageLayout::DEFAULT_PAGE));
    }
}

#[test]
fn index_at() {
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&[A4, A4, A4]);
    layout.set_geometry(800.0, 24.0, 12.0, 1e6);
    layout.set_scale(1.0);
    assert_eq!(layout.index_at_y(-100.0), Some(0));
    assert_eq!(layout.index_at_y(0.0), Some(0));
    assert_eq!(layout.index_at_y(24.0 + 10.0), Some(0));
    assert_eq!(layout.index_at_y(24.0 + A4_H + 6.0), Some(1));
    assert_eq!(layout.index_at_y(24.0 + A4_H + 12.0 + 1.0), Some(1));
    assert_eq!(layout.index_at_y(1e9), Some(2));
    let empty = PdfPageLayout::new();
    assert_eq!(empty.index_at_y(10.0), None);
    assert_eq!(empty.range(0.0, 100.0), None);
}

#[test]
fn range() {
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&[A4, A4, A4, A4]);
    layout.set_geometry(800.0, 24.0, 12.0, 1e6);
    layout.set_scale(1.0);
    assert_eq!(layout.range(0.0, 10.0), None);
    assert_eq!(layout.range(0.0, 30.0), Some((0, 0)));
    assert_eq!(layout.range(30.0, 24.0 + A4_H + 3.0), Some((0, 0)));
    assert_eq!(layout.range(30.0, 24.0 + A4_H + 13.0), Some((0, 1)));
    assert_eq!(layout.range(24.0 + A4_H + 2.0, 24.0 + A4_H + 5.0), None);
    assert_eq!(layout.range(0.0, 1e9), Some((0, 3)));
    assert_eq!(layout.range(100.0, 50.0), None);
}

#[test]
fn anchors_keep_points() {
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&[A4, A4_LANDSCAPE, A4, Size::new(300.0, 500.0)]);
    layout.set_geometry(900.0, 16.0, 12.0, 1e6);
    let fit = layout.fit_width_scale();
    layout.set_scale(fit);

    // Deterministic pseudo-random sequence (matches the 10-sample check in tst_pdflayout.cpp).
    let mut seed: u64 = 7;
    let mut next_unit = || -> f64 {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((seed >> 11) as f64) / ((1u64 << 53) as f64)
    };

    for _ in 0..10 {
        let index = ((next_unit() * 4.0) as usize).min(3);
        let r = layout.rect(index);
        let point = Point::new(
            r.x + next_unit() * r.width(),
            r.y + next_unit() * r.height(),
        );
        let anchor = layout.anchor_at(point);
        assert_eq!(anchor.index, Some(index));
        for scale in [0.5, 1.0, 2.5, 4.0, 8.0] {
            let mut other = layout.clone();
            other.set_scale(scale);
            let back = other.point_of(anchor);
            let ro = other.rect(index);
            assert!(ro.adjusted(-0.5, -0.5, 0.5, 0.5).contains(back));
            assert!(near(
                (back.x - ro.x) / ro.width(),
                (point.x - r.x) / r.width(),
                1e-6
            ));
            let s = layout.scale();
            layout.set_scale(s);
            assert!(near(layout.point_of(anchor).x, point.x, 0.5));
            assert!(near(layout.point_of(anchor).y, point.y, 0.5));
        }
    }
    assert_eq!(layout.point_of(Anchor::default()), Point::default());
}

#[test]
fn page_size_later() {
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&[A4, A4, A4]);
    layout.set_geometry(800.0, 24.0, 12.0, 1e6);
    layout.set_scale(1.0);
    let first = layout.rect(0);
    let third = layout.rect(2);
    layout.set_page_size(1, A4_LANDSCAPE);
    assert_eq!(layout.rect(0).y, first.y);
    assert_eq!(layout.rect(0).size(), first.size());
    assert!(near(layout.rect(2).y, third.y - (A4_H - A4_W), 0.01));
    assert!(!layout.set_page_sizes(0, &[A4]));
    assert!(layout.set_page_sizes(1, &[A4, A4_LANDSCAPE, A4]));
    assert_eq!(layout.page_points(2), Some(A4_LANDSCAPE));
    layout.set_page_size(7, A4);
    assert_eq!(layout.count(), 3);
}

#[test]
fn two_pages_side_by_side() {
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&[A4, A4, A4, A4, A4]);
    layout.set_geometry(1000.0, 20.0, 10.0, 1e6);
    layout.set_spread(true, false);
    let fit = layout.fit_width_scale();
    layout.set_scale(fit);
    let k = (1000.0 - 40.0 - 10.0) / (2.0 * A4_W);
    assert!(near(layout.scale(), k, 1e-9));
    let w = A4_W * k;
    let h = A4_H * k;
    assert_eq!(layout.row_count(), 3);
    assert!(near(layout.rect(0).x, 20.0, 0.01));
    assert!(near(layout.rect(1).x, 20.0 + w + 10.0, 0.01));
    assert!(near(layout.rect(1).y, layout.rect(0).y, 0.01));
    assert!(near(layout.rect(2).y, 20.0 + h + 10.0, 0.01));
    assert!(near(layout.rect(3).x, layout.rect(1).x, 0.01));
    assert_eq!(layout.row_of(4), Some(2));
    assert!(near(layout.rect(4).center().x, 500.0, 0.01));
    assert!(near(layout.rect(4).y, 20.0 + 2.0 * (h + 10.0), 0.01));
    assert!(near(
        layout.content_size().height,
        20.0 + 3.0 * h + 2.0 * 10.0 + 20.0,
        0.01
    ));
    assert!(near(layout.content_size().width, 1000.0, 0.01));
    assert_eq!(layout.first_of_row(1), Some(2));
    assert_eq!(layout.first_of_row(3), None);
    assert_eq!(layout.row_of(5), None);

    assert_eq!(layout.index_at_y(20.0 + h + 15.0), Some(2));
    assert_eq!(
        layout.index_at_point(Point::new(30.0, 20.0 + h + 15.0)),
        Some(2)
    );
    assert_eq!(
        layout.index_at_point(Point::new(990.0, 20.0 + h + 15.0)),
        Some(3)
    );
    assert_eq!(layout.index_at_point(Point::new(506.0, 30.0)), Some(1));
    assert_eq!(layout.index_at_point(Point::new(494.0, 30.0)), Some(0));
    assert_eq!(layout.index_at_point(Point::new(500.0, 1e9)), Some(4));

    assert_eq!(layout.range(30.0, 40.0), Some((0, 1)));
    assert_eq!(layout.range(30.0, 20.0 + h + 20.0), Some((0, 3)));
    assert_eq!(layout.range(0.0, 1e9), Some((0, 4)));

    layout.set_spread(false, false);
    assert_eq!(layout.row_count(), 5);
    let fit2 = layout.fit_width_scale();
    layout.set_scale(fit2);
    assert!(near(layout.rect(1).x, 20.0, 0.01));
    assert!(near(layout.rect(1).width(), 960.0, 0.01));
}

#[test]
fn cover_alone() {
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&[A4, A4, A4, A4]);
    layout.set_geometry(1000.0, 20.0, 10.0, 1e6);
    layout.set_spread(true, true);
    layout.set_scale(1.0);
    assert_eq!(layout.row_count(), 3);
    assert_eq!(layout.row_of(0), Some(0));
    assert_eq!(layout.row_of(1), Some(1));
    assert_eq!(layout.row_of(2), Some(1));
    assert_eq!(layout.row_of(3), Some(2));
    assert!(near(
        layout.rect(0).center().x,
        layout.content_size().width / 2.0,
        0.01
    ));
    assert!(near(layout.rect(2).x, layout.rect(1).right() + 10.0, 0.01));
    assert!(near(layout.rect(1).y, 20.0 + A4_H + 10.0, 0.01));
    assert!(near(
        layout.content_size().width,
        2.0 * A4_W + 10.0 + 40.0,
        0.01
    ));

    let mut one = PdfPageLayout::new();
    one.set_pages(&[A4]);
    one.set_spread(true, false);
    assert_eq!(one.row_count(), 1);
    assert!(near(
        one.rect(0).width(),
        A4_W * PdfPageLayout::POINTS_TO_LOGICAL,
        0.01
    ));
}

#[test]
fn two_pages_mixed_sizes() {
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&[A4, A4_LANDSCAPE, A4_LANDSCAPE, A4_LANDSCAPE]);
    layout.set_geometry(1200.0, 16.0, 12.0, 1e6);
    layout.set_spread(true, false);
    let fit = layout.fit_width_scale();
    layout.set_scale(fit);
    let k = (1200.0 - 32.0 - 12.0) / (2.0 * A4_H);
    assert!(near(layout.scale(), k, 1e-9));
    assert!(near(layout.rect(0).y, layout.rect(1).y, 0.01));
    assert!(near(layout.rect(2).y, 16.0 + A4_H * k + 12.0, 0.01));
    let first_row = layout.rect(1).right() - layout.rect(0).left();
    assert!(near(layout.rect(0).x, (1200.0 - first_row) / 2.0, 0.01));

    let r = layout.rect(3);
    let point = Point::new(r.x + r.width() * 0.25, r.y + r.height() * 0.75);
    let anchor = layout.anchor_at(point);
    assert_eq!(anchor.index, Some(3));
    layout.set_scale(3.0);
    let big = layout.rect(3);
    assert!(near(
        layout.point_of(anchor).x,
        big.x + big.width() * 0.25,
        1e-6
    ));
    assert!(near(
        layout.point_of(anchor).y,
        big.y + big.height() * 0.75,
        1e-6
    ));
}

#[test]
fn many_pages_binary_search() {
    let mut pages = vec![A4; 20_000];
    pages[777] = A4_LANDSCAPE;
    let mut layout = PdfPageLayout::new();
    layout.set_pages(&pages);
    layout.set_geometry(1200.0, 24.0, 12.0, 1000.0);
    let fit = layout.fit_width_scale();
    layout.set_scale(fit);
    assert_eq!(layout.count(), 20_000);
    let height = layout.content_size().height;
    let mut sum = 0usize;
    for i in 0..10_000 {
        sum += layout
            .index_at_y(height * f64::from(i % 1000) / 1000.0)
            .unwrap_or(0);
    }
    assert!(sum > 0);
    assert_eq!(layout.index_at_y(height - 30.0), Some(19_999));
}
