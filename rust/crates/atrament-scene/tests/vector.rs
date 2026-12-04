//! `tests/atrament/scene/tst_atrament_vector.cpp`, ported: curves flattened within the tolerance,
//! SVG's arcs, rounded rectangles; strokes as polygons of one winding — their coverage the area of
//! a line of a width with its caps, the joins' corners, a closed outline's hole, dashes and dots;
//! SVG path data with every command and compact numbers; icons of the SVG subset (every icon of
//! assets/icons reads), what is skipped, malformed and oversized input, the outline cached per size.

use std::f32::consts::PI;
use std::sync::Arc;

use atrament_base::*;
use atrament_scene::*;

fn distance(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// The coverage of a path primitive in a w × h target.
struct Coverage {
    width: i32,
    height: i32,
    cells: Vec<f32>,
}

impl Coverage {
    fn at(&self, x: i32, y: i32) -> f32 {
        if x >= 0 && y >= 0 && x < self.width && y < self.height {
            self.cells[(y * self.width + x) as usize]
        } else {
            0.0
        }
    }
    fn total(&self) -> f32 {
        self.cells.iter().sum()
    }
}

fn rasterize(p: &PathPrimitive, w: i32, h: i32) -> Coverage {
    let mut r = CoverageRasterizer::new();
    r.reset(w, h);
    let mut start = 0usize;
    for &end in &p.contour_ends {
        let end = end as usize;
        if end > start + 1 {
            r.move_to(p.points[start]);
            for q in &p.points[start + 1..end] {
                r.line_to(*q);
            }
            r.close();
        }
        start = end;
    }
    let mut cells = Vec::new();
    r.accumulate(&mut cells);
    Coverage {
        width: w,
        height: h,
        cells,
    }
}

fn identity() -> PathTransform {
    PathTransform::default()
}

fn stroked(path: &VectorPath, style: &StrokeStyle) -> PathPrimitive {
    let mut b = PathBuilder::new();
    stroke_contours(&path.flatten(&identity(), 0.2), style, &mut b, 0.2);
    b.build(BLACK, ContentMask::default())
}

/// The signed area of each contour (positive: the stroke's one orientation).
fn contour_areas(p: &PathPrimitive) -> Vec<f32> {
    let mut areas = Vec::new();
    let mut start = 0usize;
    for &end in &p.contour_ends {
        let end = end as usize;
        let mut area = 0.0f32;
        for i in start..end {
            let a = p.points[i];
            let b = p.points[if i + 1 < end { i + 1 } else { start }];
            area += a.x * b.y - b.x * a.y;
        }
        areas.push(area / 2.0);
        start = end;
    }
    areas
}

#[test]
fn curves_flattened_within_tolerance() {
    let mut p = VectorPath::new();
    p.move_to(pt(0., 0.));
    p.cubic_to(pt(0., 100.), pt(100., 100.), pt(100., 0.));
    p.quad_to(pt(150., -50.), pt(200., 0.));
    let flat = p.flatten(&identity(), 0.1);
    assert_eq!(flat.len(), 1);
    assert!(!flat[0].closed);
    let pts = &flat[0].points;
    assert_eq!(pts[0], pt(0., 0.));
    assert_eq!(*pts.last().unwrap(), pt(200., 0.));
    assert!(pts.len() > 20);
    // Every chord's middle is near the cubic: its distance to the curve within the tolerance.
    let curve: Vec<Point> = (0..=20000)
        .map(|k| {
            let t = k as f32 / 20000.;
            pt(
                3. * (1. - t) * t * t * 100. + t * t * t * 100.,
                3. * (1. - t) * (1. - t) * t * 100. + 3. * (1. - t) * t * t * 100.,
            )
        })
        .collect();
    let mut i = 1;
    while i < pts.len() && pts[i].x <= 100. && pts[i - 1].x < 100. {
        let mid = (pts[i - 1] + pts[i]) / 2.;
        let nearest = curve
            .iter()
            .map(|c| distance(mid, *c))
            .fold(1e9f32, f32::min);
        assert!(nearest < 0.12, "{nearest}");
        i += 1;
    }
    // A closed contour, and a line after close() starting a new one at the old start.
    let mut q = VectorPath::new();
    q.move_to(pt(1., 1.));
    q.line_to(pt(5., 1.));
    q.line_to(pt(5., 5.));
    q.close();
    q.line_to(pt(9., 9.));
    let two = q.flatten(&identity(), 0.2);
    assert_eq!(two.len(), 2);
    assert!(two[0].closed);
    assert_eq!(two[1].points[0], pt(1., 1.));
    assert!(!two[1].closed);
}

#[test]
fn transform_applied() {
    let mut p = VectorPath::new();
    p.move_to(pt(1., 2.));
    p.line_to(pt(3., 4.));
    let flat = p.flatten(
        &PathTransform {
            scale: 2.,
            offset: pt(10., 20.),
        },
        0.2,
    );
    assert_eq!(flat[0].points[0], pt(12., 24.));
    assert_eq!(flat[0].points[1], pt(16., 28.));
    assert_eq!(p.bounds(), Rect::from_ltrb(1., 2., 3., 4.));
}

#[test]
fn arcs_follow_svg() {
    // A half circle above the chord (sweep: clockwise on screen, y down).
    let mut p = VectorPath::new();
    p.move_to(pt(0., 0.));
    p.arc_to(5., 5., 0., false, true, pt(10., 0.));
    let flat = p.flatten(&identity(), 0.05);
    let mut min_y = 0.0f32;
    for q in &flat[0].points {
        let d = distance(*q, pt(5., 0.));
        assert!((d - 5.).abs() < 0.1, "{d}");
        min_y = min_y.min(q.y);
    }
    assert!((min_y + 5.).abs() < 0.05);
    assert_eq!(*flat[0].points.last().unwrap(), pt(10., 0.));
    // The other sweep goes below.
    let mut below = VectorPath::new();
    below.move_to(pt(0., 0.));
    below.arc_to(5., 5., 0., false, false, pt(10., 0.));
    let max_y = below.flatten(&identity(), 0.2)[0]
        .points
        .iter()
        .fold(0.0f32, |m, q| m.max(q.y));
    assert!((max_y - 5.).abs() < 0.1);
    // Radii too small grow to join the points (a half circle of radius 5 again).
    let mut small = VectorPath::new();
    small.move_to(pt(0., 0.));
    small.arc_to(1., 1., 0., false, true, pt(10., 0.));
    for q in &small.flatten(&identity(), 0.2)[0].points {
        assert!((distance(*q, pt(5., 0.)) - 5.).abs() < 0.15);
    }
    // The large arc of a circle of radius 10 through two points 10 apart: more than half a turn.
    let mut large = VectorPath::new();
    large.move_to(pt(0., 0.));
    large.arc_to(10., 10., 0., true, true, pt(10., 0.));
    assert!(large.bounds().height() > 15.);
    // Zero radii: a line.
    let mut line = VectorPath::new();
    line.move_to(pt(0., 0.));
    line.arc_to(0., 4., 0., false, true, pt(4., 4.));
    assert_eq!(line.flatten(&identity(), 0.2)[0].points.len(), 2);
}

#[test]
fn rounded_rects_and_ellipses() {
    let mut r = VectorPath::new();
    r.add_rect(Rect::from_xywh(2., 3., 20., 10.), 4., 4.);
    let flat = r.flatten(&identity(), 0.05);
    assert_eq!(flat.len(), 1);
    assert!(flat[0].closed);
    for q in &flat[0].points {
        assert!(q.x >= 2. - 1e-3 && q.x <= 22. + 1e-3 && q.y >= 3. - 1e-3 && q.y <= 13. + 1e-3);
        // No point in the corner the radius cuts off.
        assert!(!(q.x < 2.5 && q.y < 3.5));
    }
    // Radii clamped to half the sides: a 10 × 10 square with radius 50 is a circle.
    let mut c = VectorPath::new();
    c.add_rect(Rect::from_xywh(0., 0., 10., 10.), 50., 50.);
    for q in &c.flatten(&identity(), 0.02)[0].points {
        assert!((distance(*q, pt(5., 5.)) - 5.).abs() < 0.05);
    }
    // An ellipse's area, filled.
    let mut e = VectorPath::new();
    e.add_ellipse(pt(20., 20.), 10., 5.);
    let mut b = PathBuilder::new();
    fill_contours(&e.flatten(&identity(), 0.05), &mut b);
    let cov = rasterize(&b.build(BLACK, ContentMask::default()), 40, 40);
    assert!((cov.total() - PI * 50.).abs() < 1.5);
}

#[test]
fn line_stroke_area_with_caps() {
    let rows = [
        ("butt", LineCap::Butt, 40.0f32 * 4.),
        ("round", LineCap::Round, 40.0 * 4. + PI * 4.),
        ("square", LineCap::Square, 44.0 * 4.),
    ];
    for (name, cap, area) in rows {
        let mut p = VectorPath::new();
        p.move_to(pt(10., 10.));
        p.line_to(pt(50., 10.));
        let style = StrokeStyle {
            width: 4.,
            cap,
            ..Default::default()
        };
        let c = rasterize(&stroked(&p, &style), 64, 24);
        assert!((c.total() - area).abs() < 1.0, "{name}: {}", c.total());
        // Inside the line: covered; above and below it: not.
        assert!(c.at(30, 9) > 0.99 && c.at(30, 10) > 0.99, "{name}");
        assert!(c.at(30, 6) < 0.01 && c.at(30, 13) < 0.01, "{name}");
    }
}

#[test]
fn stroke_of_one_winding() {
    let mut p = VectorPath::new();
    p.move_to(pt(10., 10.));
    p.cubic_to(pt(40., 0.), pt(0., 40.), pt(30., 30.));
    p.line_to(pt(5., 30.));
    for join in [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel] {
        let style = StrokeStyle {
            width: 3.,
            join,
            cap: LineCap::Round,
            ..Default::default()
        };
        let s = stroked(&p, &style);
        assert!(!s.contour_ends.is_empty());
        for a in contour_areas(&s) {
            assert!(a >= 0., "{a}");
        }
    }
}

#[test]
fn joins() {
    // An L: right along y = 40, then up along x = 40; the corner's outer point is (43, 43).
    let mut p = VectorPath::new();
    p.move_to(pt(10., 40.));
    p.line_to(pt(40., 40.));
    p.line_to(pt(40., 10.));
    let mut style = StrokeStyle {
        width: 6.,
        join: LineJoin::Miter,
        ..Default::default()
    };
    let miter = rasterize(&stroked(&p, &style), 60, 60);
    style.join = LineJoin::Bevel;
    let bevel = rasterize(&stroked(&p, &style), 60, 60);
    style.join = LineJoin::Round;
    let round = rasterize(&stroked(&p, &style), 60, 60);
    assert!(miter.at(42, 42) > 0.99); // the miter's square corner
    assert!(bevel.at(42, 42) < 0.01); // cut off
    assert!(miter.at(42, 41) > 0.99 && bevel.at(42, 41) < 0.01);
    assert!(round.at(42, 41) > 0.2 && round.at(42, 41) < 0.95); // the round join's edge
    // Miter > round > bevel by area; the inside of the corner is covered the same.
    assert!(miter.total() > round.total() && round.total() > bevel.total());
    assert!(miter.at(38, 38) > 0.99 && bevel.at(38, 38) > 0.99);
    // A sharp V past the miter limit becomes a bevel.
    let mut v = VectorPath::new();
    v.move_to(pt(10., 50.));
    v.line_to(pt(30., 10.));
    v.line_to(pt(50., 50.));
    style.join = LineJoin::Miter;
    style.miter_limit = 1.5;
    let limited = rasterize(&stroked(&v, &style), 60, 60);
    style.join = LineJoin::Bevel;
    let beveled = rasterize(&stroked(&v, &style), 60, 60);
    assert!((limited.total() - beveled.total()).abs() < 0.5);
}

#[test]
fn closed_outline_has_a_hole() {
    let mut p = VectorPath::new();
    p.add_rect(Rect::from_xywh(10., 10., 30., 30.), 0., 0.);
    let style = StrokeStyle {
        width: 2.,
        ..Default::default()
    };
    let c = rasterize(&stroked(&p, &style), 50, 50);
    assert!(c.at(25, 25) < 0.01); // inside: not filled
    assert!(c.at(25, 10) > 0.99 || c.at(25, 9) > 0.99);
    assert!(c.at(9, 9) > 0.99); // a closed outline joins at its start (a miter's corner)
    assert!((c.total() - (32.0 * 32. - 28.0 * 28.)).abs() < 1.5);
}

#[test]
fn dashes_and_dots() {
    let mut p = VectorPath::new();
    p.move_to(pt(0., 10.));
    p.line_to(pt(100., 10.));
    let mut style = StrokeStyle {
        width: 2.,
        dashes: vec![10., 10.],
        ..Default::default()
    };
    let c = rasterize(&stroked(&p, &style), 110, 20);
    assert!(c.at(5, 9) > 0.99);
    assert!(c.at(15, 9) < 0.01);
    assert!(c.at(25, 9) > 0.99);
    assert!((c.total() - 100.0).abs() < 1.0); // half of 100 × 2
    // An offset moves the pattern.
    style.dash_offset = 10.;
    let c = rasterize(&stroked(&p, &style), 110, 20);
    assert!(c.at(5, 9) < 0.01 && c.at(15, 9) > 0.99);
    // An odd list repeats: {5} is 5 on, 5 off.
    style.dash_offset = 0.;
    style.dashes = vec![5.];
    let c = rasterize(&stroked(&p, &style), 110, 20);
    assert!(c.at(2, 9) > 0.99 && c.at(7, 9) < 0.01 && c.at(12, 9) > 0.99);
    // Dots: dashes of no length with round caps, every 10 px from x 5 (x 5 … 95).
    let mut dotted = VectorPath::new();
    dotted.move_to(pt(5., 10.));
    dotted.line_to(pt(100., 10.));
    style.dashes = vec![0., 10.];
    style.cap = LineCap::Round;
    let c = rasterize(&stroked(&dotted, &style), 110, 20);
    let dot = PI; // r = 1
    assert!((c.total() - 10. * dot).abs() < 1.0, "{}", c.total());
    assert!(c.at(10, 9) < 0.01);
    assert!(c.at(14, 9) > 0.3);
    // Dashes across a corner and a closed contour's closing segment.
    let mut square = VectorPath::new();
    square.add_rect(Rect::from_xywh(10., 10., 20., 20.), 0., 0.);
    let pieces = dash_contours(&square.flatten(&identity(), 0.2), &[4., 4.], 0.);
    assert_eq!(pieces.len(), 10); // 80 px of outline, a dash every 8
    assert!(pieces.iter().all(|piece| !piece.closed));
}

#[test]
fn malformed_strokes() {
    let mut p = VectorPath::new();
    p.move_to(pt(0., 0.));
    p.line_to(pt(f32::NAN, 3.));
    p.line_to(pt(10., 0.));
    let mut style = StrokeStyle {
        width: 2.,
        ..Default::default()
    };
    let s = stroked(&p, &style);
    assert!(s.points.iter().all(|q| q.x.is_finite() && q.y.is_finite()));
    // No width: nothing; a negative dash: solid; a pattern far too fine: solid.
    style.width = 0.;
    assert!(stroked(&p, &style).points.is_empty());
    style.width = 2.;
    assert_eq!(
        dash_contours(&p.flatten(&identity(), 0.2), &[3., -1.], 0.).len(),
        1
    );
    let mut long_line = VectorPath::new();
    long_line.move_to(pt(0., 0.));
    long_line.line_to(pt(1e6, 0.));
    assert_eq!(
        dash_contours(&long_line.flatten(&identity(), 0.2), &[1e-3, 1e-3], 0.).len(),
        1
    );
    // A point alone: a dot with round caps, nothing with butt caps.
    let mut dot = VectorPath::new();
    dot.move_to(pt(5., 5.));
    dot.line_to(pt(5., 5.));
    style.cap = LineCap::Round;
    assert!(!stroked(&dot, &style).points.is_empty());
    style.cap = LineCap::Butt;
    assert!(stroked(&dot, &style).points.is_empty());
}

#[test]
fn path_data_commands() {
    let rows: &[(&str, &str, [f32; 4], usize)] = &[
        (
            "absolute lines",
            "M10 10 L20 10 L20 20 Z",
            [10., 10., 10., 10.],
            1,
        ),
        (
            "implicit lines after M",
            "M10 10 20 10 20 20z",
            [10., 10., 10., 10.],
            1,
        ),
        (
            "relative, H and V",
            "m10 10h10v10H10z",
            [10., 10., 10., 10.],
            1,
        ),
        (
            "compact numbers",
            "M.5.5L10-2e1l-1.5.25",
            [0.5, -20., 9.5, 20.5],
            1,
        ),
        ("two subpaths", "M0 0h4M10 10h4", [0., 0., 14., 10.], 2),
        (
            "smooth cubics",
            "M0 0C0 10 10 10 10 0S20-10 20 0",
            [0., -10., 20., 20.],
            1,
        ),
        (
            "smooth quads",
            "M0 0Q5 10 10 0T20 0",
            [0., -10., 20., 20.],
            1,
        ),
        (
            "compact arc flags",
            "M4 2a2 2 0 0 0-2 2",
            [2., 2., 2., 2.],
            1,
        ),
        ("glued flags", "M0 0a5 5 0 1110 0", [0., -5., 10., 10.], 1),
        (
            "Lucide's bell",
            "M10.268 21a2 2 0 0 0 3.464 0",
            [10.268, 21., 3.464, 1.],
            1,
        ),
    ];
    for (name, d, [bx, by, bw, bh], contours) in rows {
        let mut p = VectorPath::new();
        assert!(parse_svg_path_data(d, &mut p), "{name}");
        let flat = p.flatten(&identity(), 0.01);
        assert_eq!(flat.len(), *contours, "{name}");
        let (mut l, mut t, mut r, mut b) = (1e9f32, 1e9f32, -1e9f32, -1e9f32);
        for q in flat.iter().flat_map(|c| &c.points) {
            l = l.min(q.x);
            t = t.min(q.y);
            r = r.max(q.x);
            b = b.max(q.y);
        }
        // Curves stay inside their control points' hull: compare the flattened extent loosely.
        assert!(
            (l - bx).abs() < 0.6 && (r - (bx + bw)).abs() < 0.6,
            "{name}: {l} {r}"
        );
        assert!(t >= by - 0.6 && b <= by + bh + 0.6, "{name}: {t} {b}");
    }
}

#[test]
fn path_data_stops_at_a_mistake() {
    let mut p = VectorPath::new();
    assert!(!parse_svg_path_data("M0 0 L10 0 L10 x10 L0 10", &mut p));
    let flat = p.flatten(&identity(), 0.2);
    assert_eq!(flat.len(), 1);
    assert_eq!(flat[0].points.len(), 2); // what came before the mistake
    let mut q = VectorPath::new();
    assert!(!parse_svg_path_data("10 10 L20 20", &mut q)); // numbers before any command
    assert!(q.is_empty());
    let mut r = VectorPath::new();
    assert!(!parse_svg_path_data("M0 0 Z 5 5", &mut r)); // numbers after Z
    assert!(!parse_svg_path_data("M0 0 A5 5 0 2 0 10 10", &mut r)); // a flag that is no 0 or 1
    assert!(parse_svg_path_data("", &mut r));
}

#[test]
fn icon_of_the_subset() {
    // Lucide's "tag": a stroked outline and a filled dot (fill="#000" on the circle).
    let tag = VectorIcon::parse_svg(concat!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" "##,
        r##"stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"##,
        r##"<path d="M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704"##,
        r##"a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z"/>"##,
        r##"<circle cx="7.5" cy="7.5" r=".5" fill="#000"/></svg>"##
    ))
    .unwrap();
    assert_eq!(tag.view_box(), Rect::from_xywh(0., 0., 24., 24.));
    assert_eq!(tag.shapes().len(), 2);
    let outline = &tag.shapes()[0];
    assert!(outline.stroked && !outline.filled);
    assert_eq!(outline.stroke.width, 2.0);
    assert!(outline.stroke.cap == LineCap::Round && outline.stroke.join == LineJoin::Round);
    assert!(tag.shapes()[1].filled && tag.shapes()[1].stroked);
    // Rect, line, polyline, polygon, ellipse and a group's attributes inherited.
    let shapes = VectorIcon::parse_svg(concat!(
        "<?xml version=\"1.0\"?><!-- ikona: zażółć --><svg viewBox=\"0 0 48 24\">",
        "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"square\">",
        "<rect x=\"3\" y=\"3\" width=\"18\" height=\"18\" rx=\"2\"/><line x1=\"1\" y1=\"1\" x2=\"5\" y2=\"5\"/>",
        "<polyline points=\"1,2 3,4 5,6\"/><polygon points=\"10 10 12 10 12 12\" fill=\"red\"/>",
        "<ellipse cx=\"30\" cy=\"12\" rx=\"6\" ry=\"3\"/></g></svg>"
    ))
    .unwrap();
    assert_eq!(shapes.view_box(), Rect::from_xywh(0., 0., 48., 24.));
    assert_eq!(shapes.shapes().len(), 5);
    for s in shapes.shapes() {
        assert!(s.stroked);
        assert_eq!(s.stroke.width, 1.5);
        assert_eq!(s.stroke.cap, LineCap::Square);
    }
    assert!(shapes.shapes()[3].filled); // the polygon's own fill
    assert!(!shapes.shapes()[1].filled); // a line has no inside
    // Without fill="none" a shape is filled (SVG's default black).
    let filled =
        VectorIcon::parse_svg("<svg width='16' height='16'><path d='M0 0h16v16H0z'/></svg>")
            .unwrap();
    assert!(filled.shapes()[0].filled && !filled.shapes()[0].stroked);
    assert_eq!(filled.view_box(), Rect::from_xywh(0., 0., 16., 16.));
}

#[test]
fn icon_skips_what_is_not_drawn() {
    let icon = VectorIcon::parse_svg(concat!(
        "<svg viewBox='0 0 24 24'><defs><clipPath id='c'><path d='M0 0h24v24H0z'/></clipPath></defs>",
        "<title>Dzwonek &amp; gęś</title><text x='1' y='1'>ąę</text>",
        "<path d='M2 2h20'><title>linia</title></path><style>path{}</style></svg>"
    ))
    .unwrap();
    assert_eq!(icon.shapes().len(), 1);
}

#[test]
fn malformed_icons() {
    assert!(VectorIcon::parse_svg("").is_none());
    assert!(VectorIcon::parse_svg("nie jest to SVG: źdźbło").is_none());
    assert!(VectorIcon::parse_svg("<svg viewBox='0 0 24 24'></svg>").is_none()); // nothing to draw
    assert!(VectorIcon::parse_svg("<path d='M0 0h5v5z'/>").is_none()); // no <svg>
    // A shape after a broken tag is never reached; the one before is kept.
    let half =
        VectorIcon::parse_svg("<svg><path d='M0 0h5v5z'/><path d='M1 1 <circle r=\"3\"/></svg>");
    assert_eq!(half.map(|h| h.shapes().len()), Some(1));
    // Unclosed quotes, a stray '<', garbage numbers.
    assert!(VectorIcon::parse_svg("<svg viewBox='0 0 24 24'><path d=\"M0 0h5/></svg>").is_none());
    assert!(
        VectorIcon::parse_svg("<svg viewBox='x y z w'><circle cx='a' cy='5' r='3'/></svg>")
            .is_some()
    );
    // Too large.
    let mut big = String::from("<svg viewBox='0 0 24 24'>");
    while big.len() <= VectorIcon::MAX_SVG_BYTES {
        big += "<path d='M0 0h1'/>";
    }
    big += "</svg>";
    assert!(VectorIcon::parse_svg(&big).is_none());
}

#[test]
fn outline_cached_per_size() {
    let icon = VectorIcon::parse_svg(concat!(
        "<svg viewBox='0 0 24 24' fill='none' stroke='#000' stroke-width='2'><path d='M4 12h16'/>",
        "<circle cx='12' cy='12' r='1' fill='#000' stroke='none'/></svg>"
    ))
    .unwrap();
    let at24 = icon.outline(24.);
    assert!(Arc::ptr_eq(&icon.outline(24.), &at24));
    let at48 = icon.outline(48.);
    assert!(!Arc::ptr_eq(&at48, &at24));
    assert!(Arc::ptr_eq(&icon.outline(24.), &at24)); // both kept
    // The stroke of a 2 px line from x 4 to 20 across the middle at 24 px: 16 × 2 px.
    let c = rasterize(&at24.stroke, 24, 24);
    assert!((c.total() - 16. * 2.).abs() < 0.5, "{}", c.total());
    assert!(c.at(10, 11) > 0.99 && c.at(10, 14) < 0.01);
    // Twice the size: twice the stroke's width and length.
    let c48 = rasterize(&at48.stroke, 48, 48);
    assert!((c48.total() - 4. * c.total()).abs() < 8.);
    assert!(!at24.fill.points.is_empty());
    // A wider viewBox is fitted into the square and centred.
    let wide =
        VectorIcon::parse_svg("<svg viewBox='0 0 48 24'><path d='M0 0h48v24H0z'/></svg>").unwrap();
    let w = rasterize(&wide.outline(24.).fill, 24, 24);
    assert!((w.total() - 24. * 12.).abs() < 1.);
    assert!(w.at(12, 2) < 0.01 && w.at(12, 12) > 0.99);
    assert!(icon.outline(0.).fill.points.is_empty());
}

#[test]
fn every_app_icon_reads() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/icons");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("assets/icons")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "svg"))
        .collect();
    files.sort();
    assert!(files.len() > 100);
    for path in files {
        let name = path.display().to_string();
        let svg = std::fs::read_to_string(&path).expect("an icon");
        let icon = VectorIcon::parse_svg(&svg).unwrap_or_else(|| panic!("{name}"));
        // Something inside the square at 20 px, nothing far outside it.
        let outline = icon.outline(20.);
        assert!(
            !outline.stroke.points.is_empty() || !outline.fill.points.is_empty(),
            "{name}"
        );
        let b = if outline.stroke.points.is_empty() {
            outline.fill.bounds
        } else {
            outline.stroke.bounds
        };
        assert!(
            b.left() > -2. && b.top() > -2. && b.right() < 22. && b.bottom() < 22.,
            "{name}"
        );
    }
}
