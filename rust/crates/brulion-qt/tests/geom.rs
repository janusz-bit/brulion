//! Rows of Qt 6.12's own `tst_qrect.cpp` for `QRectF` that apply to what is ported, then Brulion's.

use brulion_qt::geom::{Point, Rect, Size, fuzzy_compare, qmax, qmin};

fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h)
}

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

#[test]
fn united_rect_f() {
    // unitedRectF_data: a null rectangle is ignored, a negative one normalised first.
    let rows = [
        (r(0., 0., 10., 10.), r(2., 2., 6., 6.), r(0., 0., 10., 10.)),
        (
            r(0., 0., 10., 10.),
            r(0., 0., 10., 10.),
            r(0., 0., 10., 10.),
        ),
        (
            r(0., 0., 10., 10.),
            r(2., 2., 10., 10.),
            r(0., 0., 12., 12.),
        ),
        (
            r(0., 0., 10., 10.),
            r(20., 20., 10., 10.),
            r(0., 0., 30., 30.),
        ),
        (
            r(10., 10., -10., -10.),
            r(2., 2., 6., 6.),
            r(0., 0., 10., 10.),
        ),
        (
            r(10., 10., -10., -10.),
            r(0., 0., 10., 10.),
            r(0., 0., 10., 10.),
        ),
        (
            r(10., 10., -10., -10.),
            r(2., 2., 10., 10.),
            r(0., 0., 12., 12.),
        ),
        (
            r(10., 10., -10., -10.),
            r(20., 20., 10., 10.),
            r(0., 0., 30., 30.),
        ),
        (
            r(0., 0., 10., 10.),
            r(8., 8., -6., -6.),
            r(0., 0., 10., 10.),
        ),
        (
            r(0., 0., 10., 10.),
            r(10., 10., -10., -10.),
            r(0., 0., 10., 10.),
        ),
        (
            r(0., 0., 10., 10.),
            r(12., 12., -10., -10.),
            r(0., 0., 12., 12.),
        ),
        (
            r(0., 0., 10., 10.),
            r(30., 30., -10., -10.),
            r(0., 0., 30., 30.),
        ),
        (
            Rect::default(),
            r(10., 10., 10., 10.),
            r(10., 10., 10., 10.),
        ),
        (
            r(10., 10., 10., 10.),
            Rect::default(),
            r(10., 10., 10., 10.),
        ),
        (Rect::default(), Rect::default(), Rect::default()),
        (
            r(0., 0., 100., 0.),
            r(0., 0., 0., 100.),
            r(0., 0., 100., 100.),
        ),
    ];
    for (i, (a, b, united)) in rows.iter().enumerate() {
        assert_eq!(a.united(b), *united, "test {:02}", i + 1);
        let mut c = *a;
        c.unite(b);
        assert_eq!(c, *united, "test {:02} (unite)", i + 1);
    }
}

#[test]
fn contains_point_f() {
    // containsPointF_data: the edges are inside; a rectangle without width or height holds none.
    let square = r(0., 0., 10., 10.);
    let turned = r(10., 10., -10., -10.);
    let inside = [
        (0., 0.),
        (0., 10.),
        (10., 0.),
        (10., 10.),
        (0., 9.),
        (9., 0.),
        (9., 9.),
        (1., 0.),
        (9., 1.),
        (1., 1.),
        (1., 8.),
        (8., 8.),
    ];
    for (x, y) in inside {
        assert!(square.contains(p(x, y)), "({x}, {y})");
        assert!(turned.contains(p(x, y)), "turned ({x}, {y})");
    }
    assert!(!r(-1., 1., 10., 10.).contains(Point::default()));
    assert!(!Rect::default().contains(p(1., 1.)));
    assert!(!Rect::default().contains(Point::default()));
}

#[test]
fn fuzzy_and_strict() {
    // comparison_data's QRectF column: "NearlySimilar" differs, "WithQREAL_MIN" is equal.
    let nearly = Rect::from_points(p(1.1, 9.9), p(9.9, 1.1));
    assert_ne!(nearly, Rect::from_points(p(1., 10.), p(10., 1.)));
    let min = f64::MIN_POSITIVE;
    assert_eq!(
        Rect::from_points(p(0., -10.), p(-1., 0.)),
        Rect::from_points(p(-min, -10.), p(-1., min))
    );
    // isNull_data: QRectF::isNull() compares strictly.
    assert!(!Rect::from_points(p(-min, min), p(min, -min)).is_null());
    assert!(Rect::default().is_null());
    assert!(r(5., 5., 0., 0.).is_null());
    assert!(!r(5., 5., 0., 1.).is_null());
    // newIsEmpty / newIsValid: a side of 0 or less is empty; a valid one has both above 0.
    assert!(r(0., 0., 0., 10.).is_empty());
    assert!(r(0., 0., -1., 10.).is_empty());
    assert!(!r(0., 0., 1., 10.).is_empty());
    assert!(r(0., 0., 1., 10.).is_valid());
    assert!(!r(0., 0., -1., 10.).is_valid());
}

#[test]
fn normalized_and_moves() {
    assert_eq!(r(10., 10., -10., -5.).normalized(), r(0., 5., 10., 5.));
    assert_eq!(
        r(1., 2., 3., 4.).adjusted(1., 1., -1., -1.),
        r(2., 3., 1., 2.)
    );
    let mut a = r(1., 2., 3., 4.);
    a.translate(p(10., -2.));
    assert_eq!(a, r(11., 0., 3., 4.));
    a.move_top_left(p(0., 0.));
    assert_eq!(a, r(0., 0., 3., 4.));
    a.set_size(Size::new(5., 6.));
    assert_eq!(a, r(0., 0., 5., 6.));
    assert_eq!(a.center(), p(2.5, 3.));
    assert_eq!(a.bottom_right(), p(5., 6.));
    assert_eq!(
        Rect::from_size(p(1., 1.), Size::new(2., 2.)),
        r(1., 1., 2., 2.)
    );
}

#[test]
fn numbers_as_cpp_compares_them() {
    assert!(fuzzy_compare(1.0, 1.0 + 1e-13));
    assert!(!fuzzy_compare(1.0, 1.0 + 1e-11));
    assert!(fuzzy_compare(0.0, 1e-12));
    assert!(!fuzzy_compare(0.0, 1e-11));
    // std::min/std::max with NaN: the first unless the second is less (greater).
    assert!(qmin(f64::NAN, 1.0).is_nan());
    assert_eq!(qmin(1.0, f64::NAN), 1.0);
    assert!(qmax(f64::NAN, 1.0).is_nan());
    assert_eq!(qmax(1.0, f64::NAN), 1.0);
}
