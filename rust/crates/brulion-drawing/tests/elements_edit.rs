//! The rows of `tests/core/drawing/tst_drawing_elements.cpp` from `randomElementsNeverCrash` on:
//! random elements, polygons, the frame's handles, resizing, rotating, mirroring, style, groups,
//! align and distribute, and the labels of polygons in the scene.

use std::cell::Cell;
use std::collections::HashSet;
use std::f64::consts::PI;
use std::rc::Rc;

use brulion_drawing::edit::*;
use brulion_drawing::excalidraw::*;
use brulion_drawing::geom::{Point, Rect, Size};
use brulion_drawing::geometry::*;
use brulion_drawing::svgwrite::{SvgOptions, to_svg};
use brulion_drawing::*;
use brulion_qtjson::{JsonFormat, Object, Value};
use brulion_qtjson::{array_eq, value_eq};
use rand::{Rng, SeedableRng};

// ---- the helpers of the C++ file ----

fn find<'a>(d: &'a Drawing, id: &str) -> &'a Element {
    d.strokes
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn try_find<'a>(d: &'a Drawing, id: &str) -> Option<&'a Element> {
    d.strokes.iter().find(|s| s.id == id)
}

fn ids(d: &Drawing) -> Vec<String> {
    d.strokes.iter().map(|s| s.id.clone()).collect()
}

fn set(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

fn list(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn sp(x: f64, y: f64, pressure: f64) -> StrokePoint {
    StrokePoint { x, y, pressure }
}

fn length(a: Point, b: Point) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

/// `QCOMPARE` of two doubles (QTest's floating compare: fuzzy, 0 within 1e-12).
fn qcompare(actual: f64, expected: f64) -> bool {
    if expected.is_infinite() {
        return actual == expected;
    }
    if expected.is_nan() {
        return actual.is_nan();
    }
    if expected.abs() > 1e-12 {
        (actual - expected).abs() * 1e12 <= actual.abs().min(expected.abs())
    } else {
        actual.abs() <= 1e-12
    }
}

macro_rules! assert_f {
    ($actual:expr, $expected:expr) => {{
        let (a, e): (f64, f64) = ($actual, $expected);
        assert!(qcompare(a, e), "{} != {}", a, e);
    }};
    ($actual:expr, $expected:expr, $($ctx:tt)+) => {{
        let (a, e): (f64, f64) = ($actual, $expected);
        assert!(qcompare(a, e), "{} != {}: {}", a, e, format_args!($($ctx)+));
    }};
}

/// An edit stamp of fixed time, numbers and ids ("n1", "n2", …).
fn test_stamp_at(now: i64) -> EditStamp {
    let counter = Rc::new(Cell::new(0));
    let random = Rc::new(Cell::new(1000u32));
    EditStamp {
        now,
        random: Some(Box::new(move || {
            random.set(random.get() + 1);
            random.get()
        })),
        new_id: Some(Box::new(move || {
            counter.set(counter.get() + 1);
            format!("n{}", counter.get())
        })),
    }
}

fn test_stamp() -> EditStamp {
    test_stamp_at(1761600000000)
}

/// One of each: a rectangle "r" (10,10 20×20, rounded), a freehand line "f" (10,10 → 50,50, with
/// pressures), a text "x", an arrow "a" and a locked rectangle "locked" (10,10 20×20).
fn one_of_each() -> Drawing {
    let r = Element {
        r#type: ElementType::Rectangle,
        id: "r".into(),
        r#box: Rect::new(10.0, 10.0, 20.0, 20.0),
        roundness: 3,
        width: 2.0,
        ..Element::default()
    };
    let f = Element {
        r#type: ElementType::Freedraw,
        id: "f".into(),
        simulate_pressure: false,
        points: vec![sp(10.0, 10.0, 0.2), sp(50.0, 50.0, 0.9)],
        ..Element::default()
    };
    let x = Element {
        r#type: ElementType::Text,
        id: "x".into(),
        r#box: Rect::new(60.0, 60.0, 30.0, 20.0),
        text: "ą".into(),
        original_text: "ą".into(),
        ..Element::default()
    };
    let a = Element {
        r#type: ElementType::Arrow,
        id: "a".into(),
        points: vec![sp(0.0, 90.0, 0.5), sp(90.0, 90.0, 0.5)],
        end_arrowhead: Arrowhead::Arrow,
        ..Element::default()
    };
    let locked = Element {
        id: "locked".into(),
        locked: true,
        ..r.clone()
    };
    Drawing {
        strokes: vec![r, f, x, a, locked],
        ..Drawing::default()
    }
}

/// The measure of the tests: 0.55 em a character.
fn fake_metrics() -> TextMetrics {
    TextMetrics {
        width: Some(Box::new(|line: &str, _family: i32, size: f64| {
            0.55 * size * utf16_len(line) as f64
        })),
    }
}

fn measure(m: &TextMetrics, line: &str, family: i32, size: f64) -> f64 {
    (m.width.as_ref().expect("metrics"))(line, family, size)
}

fn rectangle(id: &str, r#box: Rect) -> Element {
    Element {
        r#type: ElementType::Rectangle,
        id: id.into(),
        r#box,
        width: 2.0,
        ..Element::default()
    }
}

fn shape_of(t: ElementType, id: &str, r#box: Rect) -> Element {
    Element {
        r#type: t,
        ..rectangle(id, r#box)
    }
}

fn line_of(t: ElementType, id: &str, points: &[(f64, f64)]) -> Element {
    let mut s = Element {
        r#type: t,
        id: id.into(),
        width: 2.0,
        points: points.iter().map(|&(x, y)| sp(x, y, 0.5)).collect(),
        ..Element::default()
    };
    s.r#box = points_rect(&s.points);
    if t == ElementType::Arrow {
        s.end_arrowhead = Arrowhead::Arrow;
    }
    s
}

fn freehand(id: &str, x0: f64, y0: f64, n: usize, dx: f64) -> Element {
    Element {
        id: id.into(),
        points: (0..n).map(|i| sp(x0 + i as f64 * dx, y0, 0.5)).collect(),
        ..Element::default()
    }
}

fn text_of(id: &str, r#box: Rect, text: &str) -> Element {
    Element {
        r#type: ElementType::Text,
        id: id.into(),
        r#box,
        text: text.into(),
        original_text: text.into(),
        ..Element::default()
    }
}

/// The same elements (ids, versions, geometry) in the same order.
fn same_elements(a: &[Element], b: &[Element]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.id == y.id
                && x.version == y.version
                && x.version_nonce == y.version_nonce
                && x.r#box == y.r#box
                && x.points == y.points
                && x.color == y.color
                && x.text == y.text
                && x.bound_ids == y.bound_ids
                && x.start_bound == y.start_bound
                && x.group_ids == y.group_ids
        })
}

/// The bytes are well-formed XML (as `QXmlStreamReader` reads it to the end without an error).
fn well_formed(xml: &[u8]) -> bool {
    use quick_xml::events::Event;
    let Ok(text) = std::str::from_utf8(xml) else {
        return false;
    };
    let mut reader = quick_xml::Reader::from_str(text);
    let mut depth = 0usize;
    let mut roots = 0usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if depth == 0 {
                    roots += 1;
                }
                depth += 1;
                if e.attributes().any(|a| {
                    a.map(|a| {
                        a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                            .is_err()
                    })
                    .unwrap_or(true)
                }) {
                    return false;
                }
            }
            Ok(Event::Empty(e)) => {
                if depth == 0 {
                    roots += 1;
                }
                if e.attributes().any(|a| {
                    a.map(|a| {
                        a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                            .is_err()
                    })
                    .unwrap_or(true)
                }) {
                    return false;
                }
            }
            Ok(Event::End(_)) => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            Ok(Event::Text(t)) => {
                if t.decode().is_err() {
                    return false;
                }
            }
            // An entity reference: a character's, or one of XML's five.
            Ok(Event::GeneralRef(r)) => {
                let known = if r.is_char_ref() {
                    matches!(r.resolve_char_ref(), Ok(Some(_)))
                } else {
                    r.decode().is_ok_and(|name| {
                        quick_xml::escape::resolve_predefined_entity(&name).is_some()
                    })
                };
                if !known {
                    return false;
                }
            }
            Ok(Event::Eof) => return depth == 0 && roots == 1,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
}

fn svg(d: &Drawing) -> Vec<u8> {
    to_svg(d, &SvgOptions::default())
}

fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn index_of_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// `QByteArray::replace(before, after)`: every occurrence.
fn replace_bytes(hay: &[u8], before: &[u8], after: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(hay.len());
    let mut i = 0;
    while i < hay.len() {
        if hay[i..].starts_with(before) {
            out.extend_from_slice(after);
            i += before.len();
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    out
}

/// The scene's `elements` as JSON values.
fn scene_elements(json: &[u8]) -> Vec<Value> {
    let root = brulion_qtjson::parse(json).expect("scene JSON");
    root.get("elements").as_array().cloned().unwrap_or_default()
}

fn strings(values: &[&str]) -> Vec<Value> {
    values.iter().map(|s| Value::from(*s)).collect()
}

fn to_array(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

fn corners_of(e: &Element) -> Vec<Point> {
    e.points.iter().map(|c| pt(c.x, c.y)).collect()
}

const POLYGON_KINDS: [&str; 11] = [
    "triangle",
    "rightTriangle",
    "parallelogram",
    "trapezoid",
    "pentagon",
    "hexagon",
    "star",
    "blockArrow",
    "callout",
    "heart",
    "cloud",
];

// ---- the tests ----

#[test]
fn random_elements_never_crash() {
    // Elements of every kind with random fields (a broken or hostile file): read, drawn, hit,
    // edited and written without trouble.
    let mut random = rand::rngs::StdRng::seed_from_u64(29102026);
    let types = [
        "freedraw",
        "rectangle",
        "ellipse",
        "diamond",
        "line",
        "arrow",
        "text",
        "image",
        "frame",
    ];
    let value = |random: &mut rand::rngs::StdRng| -> Value {
        match random.random_range(0..7) {
            0 => qjson_num(random.random_range(0.0..2000.0) - 1000.0),
            1 => qjson_num(1e300),
            2 => Value::from("ąę"),
            3 => Value::Null,
            4 => Value::Array(vec![
                Value::from(random.random_range(0..50i32)),
                Value::from("x"),
            ]),
            5 => {
                let mut o = Object::new();
                o.insert("type", random.random_range(0..5i32));
                Value::Object(o)
            }
            _ => qjson_num(-random.random_range(0.0..100.0)),
        }
    };
    let keys = [
        "width",
        "height",
        "angle",
        "strokeWidth",
        "opacity",
        "roundness",
        "fontSize",
        "lineHeight",
        "groupIds",
        "boundElements",
        "text",
        "containerId",
        "fileId",
        "startBinding",
        "endArrowhead",
        "fillStyle",
        "backgroundColor",
    ];
    for i in 0..400 {
        let mut e = Object::new();
        e.insert("type", types[random.random_range(0..types.len())]);
        e.insert("id", format!("e{}", i % 7));
        e.insert("x", qjson_num(random.random_range(0.0..200.0)));
        e.insert("y", qjson_num(random.random_range(0.0..200.0)));
        e.insert("text", "Zażółć");
        let mut points = Vec::new();
        for _ in 0..random.random_range(0..5) {
            points.push(Value::Array(vec![
                qjson_num(random.random_range(0.0..100.0)),
                qjson_num(random.random_range(0.0..100.0)),
            ]));
        }
        e.insert("points", Value::Array(points));
        for _ in 0..4 {
            let key = keys[random.random_range(0..keys.len())];
            let v = value(&mut random);
            e.insert(key, v);
        }
        let Some(s) = element_from_json(&e) else {
            continue;
        };
        let mut d = Drawing {
            strokes: vec![s.clone(), s.clone()],
            ..Drawing::default()
        };
        let _ = element_shape(&s, true, MAX_HATCH_LINES);
        let _ = hit_test(&s, pt(50.0, 50.0), 4.0);
        let _ = touches_segment(&s, pt(0.0, 0.0), pt(100.0, 100.0), 4.0);
        let _ = lasso_selects(&s, &[pt(0.0, 0.0), pt(100.0, 0.0), pt(100.0, 100.0)]);
        let stamp = test_stamp();
        let one = set(&[s.id.as_str()]);
        move_elements(&mut d, &one, pt(3.0, 4.0), &stamp);
        duplicate_elements(&mut d, std::slice::from_ref(&s.id), pt(1.0, 1.0), &stamp);
        reorder_elements(&mut d, &one, Reorder::ToBack, &stamp);
        set_text(&mut d, &s.id, "x", &fake_metrics(), &stamp);
        resize_elements(
            &mut d,
            &one,
            &Rect::new(0.0, 0.0, 100.0, 100.0),
            &Rect::new(0.0, 0.0, 50.0, 300.0),
            0.3,
            &fake_metrics(),
            &stamp,
        );
        rotate_elements(&mut d, &one, pt(7.0, 9.0), 1.1, &stamp);
        flip_elements(&mut d, &one, Flip::Vertical, pt(7.0, 9.0), &stamp);
        let style = ElementStyle {
            font_size: Some(44.0),
            thickness: Some(2),
            rounded: Some(true),
            ..ElementStyle::default()
        };
        style_elements(&mut d, &one, &style, &fake_metrics(), &stamp);
        assert!(well_formed(&svg(&d)), "{i}: {e:?}");
        assert!(parse_scene(&scene_json(&d)).is_some(), "{i}: {e:?}");
    }
}

fn qjson_num(v: f64) -> Value {
    brulion_qtjson::qt_double(v)
}

// --- Polygons ---------------------------------------------------------------------------------

#[test]
fn polygons() {
    for name in POLYGON_KINDS {
        let kind = polygon_kind_from_name(name);
        assert!(kind.is_some(), "{name}");
        let kind = kind.unwrap_or(PolygonKind::Triangle);
        let style = ShapeStyle {
            color: "#e03131".into(),
            width: 4.0,
            rounded: true,
        };
        // Dragged up and to the left too: always upright in the box dragged.
        let e = new_polygon(
            kind,
            pt(300.0, 240.0),
            pt(100.0, 100.0),
            false,
            &style,
            &test_stamp(),
        );
        assert_eq!(e.r#type, ElementType::Line, "{name}");
        assert!(e.polygon, "{name}");
        assert_eq!(e.roundness, 0, "{name}");
        assert_eq!(e.color, "#e03131", "{name}");
        assert_f!(e.width, 4.0, "{name}");
        assert!(e.fill == "transparent", "{name}");
        // As Excalidraw keeps a polygon (restore's isValidPolygon: over 3 points, last = first).
        assert!(e.points.len() > 3, "{name}");
        assert_eq!(e.points.first(), e.points.last(), "{name}");
        assert_eq!(
            points_rect(&e.points),
            Rect::new(100.0, 100.0, 200.0, 140.0),
            "{name}"
        );

        let json = element_json(&e, None);
        assert_eq!(json.value("type").as_str(), Some("line"), "{name}");
        assert!(json.value("polygon").to_bool(), "{name}");
        assert!(json.value("roundness").is_null(), "{name}");
        assert_f!(json.value("width").to_double(), 200.0, "{name}");
        assert_f!(json.value("height").to_double(), 140.0, "{name}");
        let points = to_array(json.value("points"));
        assert!(value_eq(&points[0], &points[points.len() - 1]), "{name}");
        assert!(json.value("endArrowhead").is_null(), "{name}");

        let d = Drawing {
            strokes: vec![e.clone()],
            ..Drawing::default()
        };
        assert!(editable(&d), "{name}");
        assert!(well_formed(&svg(&d)), "{name}");
        let back = read_drawing(&svg(&d));
        assert!(back.is_ok(), "{name}");
        let back = back.unwrap_or_default();
        let first = &back.strokes[0];
        assert_eq!(first.points.len(), e.points.len(), "{name}");
        for (b, p) in first.points.iter().zip(&e.points) {
            assert!((b.x - p.x).abs() < 0.011, "{name}");
            assert!((b.y - p.y).abs() < 0.011, "{name}");
        }
        assert!(first.polygon, "{name}");
        assert!(editable(&back), "{name}");

        // Filled: the fill and its hatching stay inside, the inside is a hit.
        let mut filled = e.clone();
        filled.fill = "#a5d8ff".into();
        assert!(
            !element_shape(&filled, true, MAX_HATCH_LINES)
                .area
                .is_empty(),
            "{name}"
        );
        filled.fill_style = FillStyle::Hachure;
        let r#box = element_bounds(&filled);
        let hatched = element_shape(&filled, true, MAX_HATCH_LINES);
        assert!(!hatched.hatch.is_empty(), "{name}");
        for line in &hatched.hatch {
            assert!(r#box.contains(line.p1), "{name}");
            assert!(r#box.contains(line.p2), "{name}");
        }
    }
}

#[test]
fn polygon_with_shift() {
    let style = ShapeStyle::default();
    let e = new_polygon(
        PolygonKind::Star,
        pt(10.0, 10.0),
        pt(110.0, 60.0),
        true,
        &style,
        &test_stamp(),
    );
    assert_eq!(points_rect(&e.points), Rect::new(10.0, 10.0, 100.0, 100.0));
    assert!(polygon_kind_from_name("rectangle").is_none());
    assert!(polygon_kind_from_name("").is_none());
}

#[test]
fn closed_curve_goes_through_each_corner_once() {
    // Excalidraw's polygon ends on its first point: rounded, that point is one corner, no kink.
    let mut e = new_polygon(
        PolygonKind::Hexagon,
        pt(0.0, 0.0),
        pt(100.0, 100.0),
        false,
        &ShapeStyle::default(),
        &test_stamp(),
    );
    e.roundness = 2;
    let path = element_shape(&e, true, MAX_HATCH_LINES).outline;
    let cubics = path
        .iter()
        .filter(|op| matches!(op, PathOp::Cubic(..)))
        .count();
    assert_eq!(cubics, 6);
    assert!(matches!(path.last(), Some(PathOp::Close)));
}

// --- The frame's handles ------------------------------------------------------------------------

#[test]
fn resized_frames() {
    let f = Rect::new(100.0, 100.0, 200.0, 100.0);
    let line = Rect::new(0.0, 50.0, 200.0, 0.0);
    let rows: [(&str, Rect, Handle, Point, bool, Rect); 11] = [
        (
            "bottom right",
            f,
            Handle::BottomRight,
            pt(50.0, 20.0),
            false,
            Rect::new(100.0, 100.0, 250.0, 120.0),
        ),
        (
            "top left",
            f,
            Handle::TopLeft,
            pt(-50.0, -20.0),
            false,
            Rect::new(50.0, 80.0, 250.0, 120.0),
        ),
        (
            "right",
            f,
            Handle::Right,
            pt(50.0, 99.0),
            false,
            Rect::new(100.0, 100.0, 250.0, 100.0),
        ),
        (
            "top",
            f,
            Handle::Top,
            pt(99.0, 30.0),
            false,
            Rect::new(100.0, 130.0, 200.0, 70.0),
        ),
        (
            "never past the other side",
            f,
            Handle::Left,
            pt(900.0, 0.0),
            false,
            Rect::new(296.0, 100.0, 4.0, 100.0),
        ),
        (
            "corner, proportional: the larger scale",
            f,
            Handle::BottomRight,
            pt(200.0, 10.0),
            true,
            Rect::new(100.0, 100.0, 400.0, 200.0),
        ),
        (
            "corner, proportional from the top left",
            f,
            Handle::TopLeft,
            pt(-200.0, 0.0),
            true,
            Rect::new(-100.0, 0.0, 400.0, 200.0),
        ),
        (
            "edge, proportional: about the middle",
            f,
            Handle::Right,
            pt(200.0, 0.0),
            true,
            Rect::new(100.0, 50.0, 400.0, 200.0),
        ),
        (
            "proportional, never below the least",
            f,
            Handle::BottomRight,
            pt(-900.0, -900.0),
            true,
            Rect::new(100.0, 100.0, 8.0, 4.0),
        ),
        (
            "a straight line stays straight",
            line,
            Handle::BottomRight,
            pt(100.0, 40.0),
            false,
            Rect::new(0.0, 50.0, 300.0, 0.0),
        ),
        (
            "a straight line, proportional",
            line,
            Handle::BottomRight,
            pt(100.0, 40.0),
            true,
            Rect::new(0.0, 50.0, 300.0, 0.0),
        ),
    ];
    for (name, from, handle, delta, proportional, to) in rows {
        assert_eq!(
            resized_frame(&from, handle, delta, proportional, 4.0),
            to,
            "{name}"
        );
    }
}

// --- Resizing ---------------------------------------------------------------------------------

#[test]
fn resize_scales_points_and_boxes() {
    let mut d = one_of_each();
    let from = Rect::new(0.0, 0.0, 100.0, 100.0);
    let to = Rect::new(0.0, 0.0, 200.0, 300.0);
    let rect_before = find(&d, "r").clone();
    resize_elements(
        &mut d,
        &set(&["r", "f", "locked"]),
        &from,
        &to,
        0.0,
        &fake_metrics(),
        &test_stamp(),
    );
    let r = find(&d, "r");
    assert_eq!(r.r#box, Rect::new(20.0, 30.0, 40.0, 60.0));
    assert_f!(r.width, rect_before.width); // lines keep their width
    assert_eq!(r.version, rect_before.version + 1);
    let f = find(&d, "f");
    assert_eq!(f.points[0], sp(20.0, 30.0, 0.2)); // pressures kept
    assert_eq!(f.points[f.points.len() - 1], sp(100.0, 150.0, 0.9));
    assert_eq!(find(&d, "locked").r#box, Rect::new(10.0, 10.0, 20.0, 20.0));
}

#[test]
fn resize_keeps_the_anchor_of_a_turned_element() {
    let r = Element {
        r#type: ElementType::Rectangle,
        id: "r".into(),
        r#box: Rect::new(100.0, 100.0, 200.0, 100.0),
        angle: 0.7,
        ..Element::default()
    };
    let mut d = Drawing {
        strokes: vec![r.clone()],
        ..Drawing::default()
    };
    let anchor = rotate_point(r.r#box.top_left(), r.r#box.center(), r.angle);
    let to = resized_frame(&r.r#box, Handle::BottomRight, pt(100.0, 50.0), false, 4.0);
    resize_elements(
        &mut d,
        &set(&["r"]),
        &r.r#box,
        &to,
        r.angle,
        &fake_metrics(),
        &test_stamp(),
    );
    let e = &d.strokes[0];
    assert_eq!(e.r#box.size(), Size::new(300.0, 150.0));
    assert_f!(e.angle, 0.7);
    let now = rotate_point(e.r#box.top_left(), e.r#box.center(), e.angle);
    assert!(length(anchor, now) < 0.02);

    // A freehand line the same way, its centre that of its points.
    let f = Element {
        r#type: ElementType::Freedraw,
        id: "f".into(),
        points: vec![sp(0.0, 0.0, 0.5), sp(100.0, 50.0, 0.5)],
        angle: 1.2,
        ..Element::default()
    };
    d.strokes = vec![f.clone()];
    let r#box = points_rect(&f.points);
    let start = rotate_point(pt(0.0, 0.0), r#box.center(), f.angle);
    resize_elements(
        &mut d,
        &set(&["f"]),
        &r#box,
        &Rect::new(0.0, 0.0, 200.0, 100.0),
        f.angle,
        &fake_metrics(),
        &test_stamp(),
    );
    let g = &d.strokes[0];
    assert!(
        length(
            start,
            rotate_point(pt(g.points[0].x, g.points[0].y), element_center(g), g.angle)
        ) < 0.02
    );
}

#[test]
fn resize_text() {
    let t = new_text(
        pt(100.0, 100.0),
        "Zażółć",
        &TextStyle::default(),
        &fake_metrics(),
        &test_stamp(),
    );
    let mut d = Drawing {
        strokes: vec![t.clone()],
        ..Drawing::default()
    };
    let ids = set(&[t.id.as_str()]);
    // The same scale both ways: its size and box.
    resize_elements(
        &mut d,
        &ids,
        &t.r#box,
        &Rect::new(100.0, 100.0, t.r#box.w * 2.0, t.r#box.h * 2.0),
        0.0,
        &fake_metrics(),
        &test_stamp(),
    );
    assert_f!(d.strokes[0].font_size, 40.0);
    assert_eq!(d.strokes[0].r#box.top_left(), pt(100.0, 100.0));
    assert_eq!(d.strokes[0].text, "Zażółć");
    // Stretched one way only: carried along, never distorted.
    let before = d.strokes[0].clone();
    resize_elements(
        &mut d,
        &ids,
        &before.r#box,
        &Rect::new(100.0, 100.0, before.r#box.w * 2.0, before.r#box.h),
        0.0,
        &fake_metrics(),
        &test_stamp(),
    );
    assert_f!(d.strokes[0].font_size, 40.0);
    assert_eq!(d.strokes[0].r#box.size(), before.r#box.size());
}

#[test]
fn resize_wraps_a_label_and_grows_its_shape() {
    let mut r = new_shape(
        ElementType::Rectangle,
        pt(0.0, 0.0),
        pt(400.0, 100.0),
        false,
        &ShapeStyle::default(),
        &test_stamp(),
    );
    r.id = "r".into();
    let mut d = Drawing {
        strokes: vec![r],
        ..Drawing::default()
    };
    let label = add_label(
        &mut d,
        "r",
        "Zażółć gęślą jaźń",
        &TextStyle::default(),
        &fake_metrics(),
        &test_stamp(),
    );
    assert!(!label.is_empty());
    assert_eq!(find(&d, &label).text, "Zażółć gęślą jaźń"); // one line in 400
    resize_elements(
        &mut d,
        &set(&["r", &label]),
        &Rect::new(0.0, 0.0, 400.0, 100.0),
        &Rect::new(0.0, 0.0, 120.0, 100.0),
        0.0,
        &fake_metrics(),
        &test_stamp(),
    );
    let text = find(&d, &label);
    let shape = find(&d, "r");
    assert_f!(text.font_size, 20.0); // a label keeps its size in a resize of its shape
    assert!(text.text.contains('\n'));
    assert_eq!(text.original_text, "Zażółć gęślą jaźń");
    assert!((text.r#box.center().x - shape.r#box.center().x).abs() < 0.02);
    // Too low for the wrapped lines now: the shape holds them.
    let r#box = shape.r#box;
    resize_elements(
        &mut d,
        &set(&["r", &label]),
        &r#box,
        &Rect::new(0.0, 0.0, 120.0, 5.0),
        0.0,
        &fake_metrics(),
        &test_stamp(),
    );
    assert!(find(&d, "r").r#box.h >= find(&d, &label).r#box.h);
}

#[test]
fn bound_arrows_follow() {
    let r = Element {
        r#type: ElementType::Rectangle,
        id: "r".into(),
        r#box: Rect::new(0.0, 0.0, 100.0, 100.0),
        bound_ids: list(&["a"]),
        ..Element::default()
    };
    let a = Element {
        r#type: ElementType::Arrow,
        id: "a".into(),
        points: vec![
            sp(100.0, 50.0, 0.5),
            sp(200.0, 50.0, 0.5),
            sp(300.0, 50.0, 0.5),
        ],
        start_bound: "r".into(),
        ..Element::default()
    };
    let mut d = Drawing {
        strokes: vec![r, a],
        ..Drawing::default()
    };
    resize_elements(
        &mut d,
        &set(&["r"]),
        &Rect::new(0.0, 0.0, 100.0, 100.0),
        &Rect::new(0.0, 0.0, 200.0, 200.0),
        0.0,
        &fake_metrics(),
        &test_stamp(),
    );
    assert_eq!(find(&d, "a").points[0], sp(200.0, 100.0, 0.5));
    assert_eq!(find(&d, "a").points[2], sp(300.0, 50.0, 0.5));
    rotate_elements(
        &mut d,
        &set(&["r"]),
        pt(100.0, 100.0),
        PI / 2.0,
        &test_stamp(),
    );
    let tip = find(&d, "a").points[0];
    assert!((tip.x - 100.0).abs() < 0.02 && (tip.y - 200.0).abs() < 0.02);
}

#[test]
fn transforms_refuse_to_leave_the_limit() {
    let r = Element {
        r#type: ElementType::Rectangle,
        id: "r".into(),
        r#box: Rect::new(COORDINATE_LIMIT - 200.0, 0.0, 100.0, 100.0),
        ..Element::default()
    };
    let mut d = Drawing {
        strokes: vec![r.clone()],
        ..Drawing::default()
    };
    let one = set(&["r"]);
    let m = fake_metrics();
    resize_elements(
        &mut d,
        &one,
        &r.r#box,
        &Rect::new(r.r#box.left(), 0.0, 900.0, 900.0),
        0.0,
        &m,
        &test_stamp(),
    );
    assert_eq!(d.strokes[0].r#box, r.r#box);
    assert_eq!(d.strokes[0].version, r.version);
    rotate_elements(&mut d, &one, pt(0.0, 0.0), PI / 2.0, &test_stamp());
    assert!(d.strokes[0].r#box.top() > 0.0 || d.strokes[0].r#box == r.r#box);
    // Frames that cannot be used change nothing.
    let same = d.strokes[0].clone();
    let ten = Rect::new(0.0, 0.0, 10.0, 10.0);
    resize_elements(&mut d, &one, &ten, &ten, 0.0, &m, &test_stamp());
    resize_elements(
        &mut d,
        &one,
        &ten,
        &Rect::new(0.0, 0.0, f64::NAN, 10.0),
        0.0,
        &m,
        &test_stamp(),
    );
    resize_elements(
        &mut d,
        &one,
        &ten,
        &Rect::new(0.0, 0.0, 0.0, 0.0),
        0.0,
        &m,
        &test_stamp(),
    );
    rotate_elements(&mut d, &one, pt(0.0, 0.0), f64::INFINITY, &test_stamp());
    rotate_elements(&mut d, &one, pt(0.0, 0.0), 0.0, &test_stamp());
    assert_eq!(d.strokes[0].version, same.version);
}

// --- Rotating ---------------------------------------------------------------------------------

#[test]
fn rotate() {
    let r = Element {
        r#type: ElementType::Rectangle,
        id: "r".into(),
        r#box: Rect::new(100.0, 0.0, 100.0, 50.0),
        bound_ids: list(&["t"]),
        ..Element::default()
    };
    let t = Element {
        r#type: ElementType::Text,
        id: "t".into(),
        container_id: "r".into(),
        r#box: Rect::new(130.0, 15.0, 40.0, 20.0),
        text: "ż".into(),
        ..Element::default()
    };
    let line = Element {
        r#type: ElementType::Line,
        id: "l".into(),
        points: vec![sp(0.0, 0.0, 0.5), sp(100.0, 0.0, 0.5)],
        ..Element::default()
    };
    let elbow = Element {
        r#type: ElementType::Arrow,
        id: "e".into(),
        elbowed: true,
        points: vec![
            sp(0.0, 200.0, 0.5),
            sp(50.0, 200.0, 0.5),
            sp(50.0, 250.0, 0.5),
        ],
        ..Element::default()
    };
    let mut d = Drawing {
        strokes: vec![r, t, line, elbow],
        ..Drawing::default()
    };
    let s = test_stamp();
    rotate_elements(&mut d, &set(&["r", "l", "e"]), pt(0.0, 0.0), PI / 2.0, &s);
    let shape = find(&d, "r");
    assert!((shape.angle - PI / 2.0).abs() < 1e-9);
    assert!(length(shape.r#box.center(), pt(-25.0, 150.0)) < 0.02);
    // The label with it (its angle too); it came along though only its shape was named.
    let label = find(&d, "t");
    assert!((label.angle - shape.angle).abs() < 1e-9);
    assert!(length(label.r#box.center(), shape.r#box.center()) < 0.02);
    // A line keeps its points' shape: the angle says the rest.
    let l = find(&d, "l");
    assert_eq!(points_rect(&l.points).size(), Size::new(100.0, 0.0));
    assert!(length(element_center(l), pt(0.0, 50.0)) < 0.02);
    // An elbow arrow keeps its right angles: moved, never turned.
    let arrow = find(&d, "e");
    assert_f!(arrow.angle, 0.0);
    assert_f!(arrow.points[0].y, arrow.points[1].y);
    assert_f!(arrow.points[1].x, arrow.points[2].x);
    // Round and round: the angle stays in a turn, a full turn ends where it began.
    for _ in 0..3 {
        rotate_elements(&mut d, &set(&["r"]), pt(0.0, 0.0), PI / 2.0, &s);
    }
    assert_f!(find(&d, "r").angle, 0.0);
    assert!(length(find(&d, "r").r#box.center(), pt(150.0, 25.0)) < 0.05);
}

#[test]
fn rotated_arrow_label_stays_level() {
    let mut a = new_shape(
        ElementType::Arrow,
        pt(0.0, 0.0),
        pt(200.0, 0.0),
        false,
        &ShapeStyle::default(),
        &test_stamp(),
    );
    a.id = "a".into();
    let mut d = Drawing {
        strokes: vec![a],
        ..Drawing::default()
    };
    let label = add_label(
        &mut d,
        "a",
        "tak",
        &TextStyle::default(),
        &fake_metrics(),
        &test_stamp(),
    );
    assert!(!label.is_empty());
    rotate_elements(
        &mut d,
        &set(&["a"]),
        pt(100.0, 0.0),
        PI / 2.0,
        &test_stamp(),
    );
    let text = find(&d, &label);
    assert_f!(text.angle, 0.0);
    assert!(length(text.r#box.center(), pt(100.0, 0.0)) < 0.05);
}

// --- Mirroring --------------------------------------------------------------------------------

#[test]
fn flip() {
    let mut d = one_of_each();
    let rect = find(&d, "r").clone();
    let freehand = find(&d, "f").clone();
    let s = test_stamp();
    flip_elements(
        &mut d,
        &set(&["r", "f", "locked"]),
        Flip::Horizontal,
        pt(50.0, 0.0),
        &s,
    );
    assert_eq!(
        find(&d, "r").r#box,
        Rect::new(
            100.0 - rect.r#box.right(),
            rect.r#box.top(),
            rect.r#box.w,
            rect.r#box.h
        )
    );
    assert_f!(find(&d, "f").points[0].x, 100.0 - freehand.points[0].x);
    assert_f!(find(&d, "f").points[0].y, freehand.points[0].y);
    assert_f!(
        find(&d, "f").points[0].pressure,
        freehand.points[0].pressure
    );
    assert_eq!(find(&d, "locked").r#box, Rect::new(10.0, 10.0, 20.0, 20.0));
    // Twice: where it was.
    flip_elements(
        &mut d,
        &set(&["r", "f"]),
        Flip::Horizontal,
        pt(50.0, 0.0),
        &s,
    );
    assert_eq!(find(&d, "r").r#box, rect.r#box);
    assert_eq!(find(&d, "f").points, freehand.points);

    // Turned: the mirror of the turn; the far corner lands where the mirror puts it.
    let r = Element {
        r#type: ElementType::Rectangle,
        id: "t".into(),
        r#box: Rect::new(100.0, 100.0, 200.0, 50.0),
        angle: 0.5,
        ..Element::default()
    };
    d.strokes = vec![r.clone()];
    let corner = rotate_point(r.r#box.top_left(), r.r#box.center(), r.angle);
    flip_elements(&mut d, &set(&["t"]), Flip::Vertical, pt(0.0, 500.0), &s);
    let m = &d.strokes[0];
    assert!((m.angle - (2.0 * PI - 0.5)).abs() < 1e-9);
    let mirrored = rotate_point(m.r#box.bottom_left(), m.r#box.center(), m.angle);
    assert!(length(mirrored, pt(corner.x, 1000.0 - corner.y)) < 0.02);

    // A text stays readable: it only changes place.
    let t = new_text(
        pt(0.0, 0.0),
        "Łódź",
        &TextStyle::default(),
        &fake_metrics(),
        &test_stamp(),
    );
    d.strokes = vec![t.clone()];
    flip_elements(
        &mut d,
        &set(&[t.id.as_str()]),
        Flip::Horizontal,
        pt(100.0, 0.0),
        &s,
    );
    assert_eq!(d.strokes[0].text, "Łódź");
    assert_f!(d.strokes[0].r#box.right(), 200.0);
    assert_f!(d.strokes[0].font_size, 20.0);
}

#[test]
fn flipped_pictures() {
    let image = Element {
        r#type: ElementType::Image,
        id: "i".into(),
        r#box: Rect::new(10.0, 20.0, 100.0, 50.0),
        file_id: "f".into(),
        ..Element::default()
    };
    let mut d = Drawing {
        strokes: vec![image.clone()],
        ..Drawing::default()
    };
    let mut file = Object::new();
    file.insert("id", "f");
    file.insert("mimeType", "image/png");
    file.insert("dataURL", "data:image/png;base64,iVBORw0KGgo=");
    d.files.insert("f", file);
    flip_elements(
        &mut d,
        &set(&["i"]),
        Flip::Horizontal,
        pt(60.0, 45.0),
        &test_stamp(),
    );
    assert!(d.strokes[0].flip_x);
    assert!(!d.strokes[0].flip_y);
    assert_eq!(d.strokes[0].r#box, image.r#box);
    let json = element_json(&d.strokes[0], None);
    let scale = to_array(json.value("scale"));
    assert!(
        array_eq(&scale, &[Value::Integer(-1), Value::Integer(1)]),
        "{scale:?}"
    );
    // Read back, and as Excalidraw flips one; the SVG shows it mirrored.
    let read = element_from_json(&json);
    assert!(read.is_some_and(|r| r.flip_x));
    let picture = svg(&d);
    assert!(well_formed(&picture));
    assert!(contains_bytes(&picture, b"scale(-1 1)"));
    flip_elements(
        &mut d,
        &set(&["i"]),
        Flip::Horizontal,
        pt(60.0, 45.0),
        &test_stamp(),
    );
    assert!(!d.strokes[0].flip_x);
    assert!(!contains_bytes(&svg(&d), b"scale(-1 1)"));
}

// --- Style ------------------------------------------------------------------------------------

#[test]
fn style() {
    let mut d = one_of_each();
    let text = find(&d, "x").clone();
    let freehand = find(&d, "f").clone();
    let style = ElementStyle {
        fill: Some("#a5d8ff".into()),
        fill_style: Some(FillStyle::CrossHatch),
        thickness: Some(2),
        stroke_style: Some(StrokeStyle::Dashed),
        opacity: Some(50),
        rounded: Some(false),
        ..ElementStyle::default()
    };
    let everything = set(&["r", "f", "x", "a", "locked"]);
    style_elements(&mut d, &everything, &style, &fake_metrics(), &test_stamp());
    let r = find(&d, "r");
    assert_eq!(r.fill, "#a5d8ff");
    assert_eq!(r.fill_style, FillStyle::CrossHatch);
    assert_f!(r.width, 4.0);
    assert_eq!(r.stroke_style, StrokeStyle::Dashed);
    assert_eq!(r.opacity, 50);
    assert_eq!(r.roundness, 0);
    // A freehand line has its own widths and no fill or dashes.
    let f = find(&d, "f");
    assert_f!(f.width, 2.0);
    assert_eq!(f.fill, freehand.fill);
    assert_eq!(f.stroke_style, StrokeStyle::Solid);
    assert_eq!(f.opacity, 50);
    assert_eq!(thickness_of(f), 2);
    // A text: opacity only.
    let x = find(&d, "x");
    assert_f!(x.width, text.width);
    assert_eq!(x.opacity, 50);
    assert_f!(x.font_size, text.font_size);
    assert_eq!(find(&d, "locked").opacity, 100);

    // Nothing changes: nothing is stamped.
    let version = find(&d, "r").version;
    style_elements(&mut d, &everything, &style, &fake_metrics(), &test_stamp());
    assert_eq!(find(&d, "r").version, version);

    // Corners, as Excalidraw rounds each.
    let rounded = ElementStyle {
        rounded: Some(true),
        ..ElementStyle::default()
    };
    style_elements(
        &mut d,
        &set(&["r"]),
        &rounded,
        &fake_metrics(),
        &test_stamp(),
    );
    assert_eq!(find(&d, "r").roundness, 3);
    d.strokes.push(Element {
        r#type: ElementType::Diamond,
        id: "d".into(),
        ..Element::default()
    });
    style_elements(
        &mut d,
        &set(&["d"]),
        &rounded,
        &fake_metrics(),
        &test_stamp(),
    );
    assert_eq!(find(&d, "d").roundness, 2);

    // Arrowheads, written as Excalidraw's names; an elbow arrow keeps its corners.
    let heads = ElementStyle {
        start_arrowhead: Some(Arrowhead::Circle),
        end_arrowhead: Some(Arrowhead::None),
        ..ElementStyle::default()
    };
    style_elements(&mut d, &set(&["a"]), &heads, &fake_metrics(), &test_stamp());
    let arrow = element_json(find(&d, "a"), None);
    assert_eq!(arrow.value("startArrowhead").as_str(), Some("circle"));
    assert!(arrow.value("endArrowhead").is_null());
    let mut elbow = find(&d, "a").clone();
    elbow.elbowed = true;
    assert!(!can_round(&elbow));

    // What is written reads back.
    let back = element_from_json(&element_json(find(&d, "r"), None));
    assert!(back.is_some());
    let back = back.unwrap_or_default();
    assert_eq!(back.fill, "#a5d8ff");
    assert_eq!(back.fill_style, FillStyle::CrossHatch);
    assert_eq!(back.stroke_style, StrokeStyle::Dashed);
    assert_eq!(back.opacity, 50);
}

#[test]
fn style_font_size() {
    let stamp = test_stamp(); // (one stamp: its ids differ)
    let t = new_text(
        pt(5.0, 5.0),
        "Zażółć",
        &TextStyle::default(),
        &fake_metrics(),
        &stamp,
    );
    let r = new_shape(
        ElementType::Rectangle,
        pt(0.0, 100.0),
        pt(100.0, 140.0),
        false,
        &ShapeStyle::default(),
        &stamp,
    );
    let mut d = Drawing {
        strokes: vec![t.clone(), r.clone()],
        ..Drawing::default()
    };
    let label = add_label(
        &mut d,
        &r.id,
        "Ąć",
        &TextStyle::default(),
        &fake_metrics(),
        &stamp,
    );
    let style = ElementStyle {
        font_size: Some(36.0),
        ..ElementStyle::default()
    };
    style_elements(
        &mut d,
        &set(&[t.id.as_str(), label.as_str()]),
        &style,
        &fake_metrics(),
        &stamp,
    );
    let text = find(&d, &t.id);
    assert_f!(text.font_size, 36.0);
    assert_eq!(text.r#box.top_left(), pt(5.0, 5.0));
    assert_f!(
        text.r#box.w,
        (0.55 * 36.0 * 6.0 * 100.0_f64).round() / 100.0
    );
    // A label stays centred and its shape holds it.
    let inside = find(&d, &label);
    assert_f!(inside.font_size, 36.0);
    let shape = find(&d, &r.id);
    assert!(length(inside.r#box.center(), shape.r#box.center()) < 0.02);
    assert!(shape.r#box.h >= inside.r#box.h);
}

// --- Groups -----------------------------------------------------------------------------------

#[test]
fn groups() {
    let mut d = one_of_each();
    let two = set(&["r", "f"]);
    assert!(can_group(&d, &two));
    assert!(!can_group(&d, &set(&["r"])));
    assert!(!can_ungroup(&d, &two));
    let group = group_elements(&mut d, &two, &test_stamp());
    assert!(!group.is_empty());
    assert_eq!(find(&d, "r").group_ids, vec![group.clone()]);
    // One tap takes the whole group; one group already: nothing more to group.
    assert_eq!(selection_closure(&d, &list(&["r"])), list(&["r", "f"]));
    assert!(!can_group(&d, &two));
    assert!(can_ungroup(&d, &two));
    assert!(group_elements(&mut d, &two, &test_stamp()).is_empty());
    // A group in a group: outermost last, ungrouped layer by layer.
    let outer = group_elements(&mut d, &set(&["r", "f", "x"]), &test_stamp());
    assert!(!outer.is_empty());
    assert_eq!(find(&d, "r").group_ids, vec![group.clone(), outer.clone()]);
    assert_eq!(find(&d, "x").group_ids, vec![outer.clone()]);
    ungroup_elements(&mut d, &set(&["r", "f", "x"]), &test_stamp());
    assert_eq!(find(&d, "r").group_ids, vec![group.clone()]);
    assert!(find(&d, "x").group_ids.is_empty());
    ungroup_elements(&mut d, &two, &test_stamp());
    assert!(find(&d, "r").group_ids.is_empty());
    assert_eq!(selection_closure(&d, &list(&["r"])), list(&["r"]));
    // A label counts with its shape.
    let s = Element {
        r#type: ElementType::Rectangle,
        id: "s".into(),
        r#box: Rect::new(0.0, 0.0, 100.0, 100.0),
        ..Element::default()
    };
    let mut labelled = Drawing {
        strokes: vec![s],
        ..Drawing::default()
    };
    let label = add_label(
        &mut labelled,
        "s",
        "ż",
        &TextStyle::default(),
        &fake_metrics(),
        &test_stamp(),
    );
    assert!(!can_group(&labelled, &set(&["s", &label])));
}

#[test]
fn transforms_undo_as_one_step() {
    let mut d = one_of_each();
    let before = d.strokes.clone();
    let s = test_stamp();
    resize_elements(
        &mut d,
        &set(&["r"]),
        &Rect::new(0.0, 0.0, 100.0, 100.0),
        &Rect::new(0.0, 0.0, 200.0, 200.0),
        0.0,
        &fake_metrics(),
        &s,
    );
    let diff = diff_elements(&before, &d.strokes);
    assert_eq!(diff.changed.len(), 1);
    let mut back = d.strokes.clone();
    apply_diff(&mut back, &diff, false, None);
    assert_eq!(back[0].r#box, before[0].r#box);
}

#[test]
fn align() {
    let rows = [
        ("left", Align::Left),
        ("center", Align::Center),
        ("right", Align::Right),
        ("top", Align::Top),
        ("middle", Align::Middle),
        ("bottom", Align::Bottom),
    ];
    for (name, a) in rows {
        // A rectangle, a group of two (moved as one), a rotated diamond (by its turned outline), a
        // shape with its Polish label, a locked rectangle (never moved).
        let mut d = Drawing::default();
        d.strokes
            .push(rectangle("R", Rect::new(0.0, 0.0, 40.0, 20.0)));
        let mut g1 = rectangle("G1", Rect::new(100.0, 50.0, 20.0, 20.0));
        g1.group_ids = list(&["G"]);
        let mut g2 = shape_of(
            ElementType::Ellipse,
            "G2",
            Rect::new(130.0, 80.0, 30.0, 10.0),
        );
        g2.group_ids = list(&["G"]);
        d.strokes.extend([g1, g2]);
        let mut turned = shape_of(
            ElementType::Diamond,
            "D",
            Rect::new(200.0, 200.0, 60.0, 20.0),
        );
        turned.angle = PI / 4.0;
        d.strokes.push(turned);
        d.strokes
            .push(rectangle("S", Rect::new(-50.0, 300.0, 100.0, 60.0)));
        let label = add_label(
            &mut d,
            "S",
            "Żółw",
            &TextStyle::default(),
            &fake_metrics(),
            &test_stamp(),
        );
        let mut locked = rectangle("K", Rect::new(-500.0, -500.0, 10.0, 10.0));
        locked.locked = true;
        d.strokes.push(locked);
        let all = set(&["R", "G1", "G2", "D", "S", &label, "K"]);
        assert_eq!(arrange_units(&d, &all), 4, "{name}");
        let unit_box = |d: &Drawing, members: &[&str]| {
            let mut r = Rect::default();
            for id in members {
                let b = element_bounds(find(d, id));
                r = if r.is_null() { b } else { r.united(&b) };
            }
            r
        };
        let units: [Vec<&str>; 4] = [
            vec!["R"],
            vec!["G1", "G2"],
            vec!["D"],
            vec!["S", label.as_str()],
        ];
        let mut before = Rect::default();
        for u in &units {
            let b = unit_box(&d, u);
            before = if before.is_null() {
                b
            } else {
                before.united(&b)
            };
        }
        let group_offset = find(&d, "G2").r#box.top_left() - find(&d, "G1").r#box.top_left();
        let label_offset = find(&d, &label).r#box.top_left() - find(&d, "S").r#box.top_left();
        align_elements(&mut d, &all, a, &test_stamp());
        for u in &units {
            let b = unit_box(&d, u);
            let near = |x: f64, y: f64| (x - y).abs() < 0.011;
            let ok = match a {
                Align::Left => near(b.left(), before.left()),
                Align::Center => near(b.center().x, before.center().x),
                Align::Right => near(b.right(), before.right()),
                Align::Top => near(b.top(), before.top()),
                Align::Middle => near(b.center().y, before.center().y),
                Align::Bottom => near(b.bottom(), before.bottom()),
            };
            assert!(ok, "{name}: {}", u.join(","));
        }
        // Groups and labels move as one, the rotation stays, the locked rectangle stays put.
        assert_eq!(
            find(&d, "G2").r#box.top_left() - find(&d, "G1").r#box.top_left(),
            group_offset,
            "{name}"
        );
        assert_eq!(
            find(&d, &label).r#box.top_left() - find(&d, "S").r#box.top_left(),
            label_offset,
            "{name}"
        );
        assert_f!(find(&d, "D").angle, PI / 4.0, "{name}");
        assert_eq!(
            find(&d, "K").r#box,
            Rect::new(-500.0, -500.0, 10.0, 10.0),
            "{name}"
        );
        assert_eq!(find(&d, "K").version, 1, "{name}");
        // Aligned already: nothing changes, nothing is stamped.
        let aligned = d.strokes.clone();
        align_elements(&mut d, &all, a, &test_stamp());
        assert!(same_elements(&d.strokes, &aligned), "{name}");
    }
}

#[test]
fn align_needs_two_parts() {
    let mut d = one_of_each();
    let before = d.strokes.clone();
    // One element, one group, a shape with its label, only locked ones, unknown ids: nothing.
    align_elements(&mut d, &set(&["r"]), Align::Left, &test_stamp());
    align_elements(&mut d, &set(&["locked", "r"]), Align::Left, &test_stamp());
    align_elements(&mut d, &set(&["nie ma", "ż"]), Align::Right, &test_stamp());
    align_elements(&mut d, &set(&[]), Align::Top, &test_stamp());
    assert!(same_elements(&d.strokes, &before));
    assert_eq!(arrange_units(&d, &set(&["r", "locked"])), 1);
    assert_eq!(arrange_units(&d, &set(&[])), 0);
    // A freehand line without points covers nothing: no part.
    let empty = Drawing {
        strokes: vec![
            freehand("f0", 0.0, 0.0, 0, 10.0),
            rectangle("r", Rect::new(0.0, 0.0, 10.0, 10.0)),
        ],
        ..Drawing::default()
    };
    assert_eq!(arrange_units(&empty, &set(&["f0", "r"])), 1);
    let mut grouped = d.clone();
    group_elements(&mut grouped, &set(&["r", "f"]), &test_stamp());
    assert_eq!(arrange_units(&grouped, &set(&["r", "f"])), 1);
    let group = grouped.strokes.clone();
    align_elements(&mut grouped, &set(&["r", "f"]), Align::Left, &test_stamp());
    assert!(same_elements(&grouped.strokes, &group));
}

#[test]
fn aligned_arrows_follow() {
    // An arrow bound to two rectangles that are aligned: its ends follow them.
    let mut a = rectangle("A", Rect::new(0.0, 0.0, 40.0, 40.0));
    a.bound_ids = list(&["X"]);
    let mut b = rectangle("B", Rect::new(100.0, 60.0, 40.0, 40.0));
    b.bound_ids = list(&["X"]);
    let mut x = line_of(ElementType::Arrow, "X", &[(41.0, 20.0), (99.0, 80.0)]);
    x.start_bound = "A".into();
    x.end_bound = "B".into();
    let mut d = Drawing {
        strokes: vec![a, b, x],
        ..Drawing::default()
    };
    align_elements(&mut d, &set(&["A", "B"]), Align::Top, &test_stamp());
    assert_eq!(find(&d, "B").r#box, Rect::new(100.0, 0.0, 40.0, 40.0));
    assert_eq!(find(&d, "X").points[0], sp(41.0, 20.0, 0.5));
    assert_eq!(find(&d, "X").points[1], sp(99.0, 20.0, 0.5));
}

#[test]
fn distribute() {
    for (name, horizontal) in [("horizontal", true), ("vertical", false)] {
        let at = |along: f64, size: f64| {
            if horizontal {
                Rect::new(along, 0.0, size, 20.0)
            } else {
                Rect::new(0.0, along, 20.0, size)
            }
        };
        let start = |r: &Rect| if horizontal { r.left() } else { r.top() };
        let end = |r: &Rect| if horizontal { r.right() } else { r.bottom() };
        let axis = if horizontal {
            Distribute::Horizontal
        } else {
            Distribute::Vertical
        };
        // Gaps: the first and the last stay, the gaps between the boxes become equal (in the
        // order of their middles, whatever the drawing order).
        let mut d = Drawing {
            strokes: vec![
                rectangle("C", at(130.0, 50.0)),
                rectangle("A", at(0.0, 20.0)),
                rectangle("B", at(30.0, 10.0)),
                rectangle("D", at(400.0, 40.0)),
            ],
            ..Drawing::default()
        };
        let all = set(&["A", "B", "C", "D"]);
        distribute_elements(&mut d, &all, axis, &test_stamp());
        let order = ["A", "B", "C", "D"];
        assert_eq!(find(&d, "A").r#box, at(0.0, 20.0), "{name}");
        assert_eq!(find(&d, "D").r#box, at(400.0, 40.0), "{name}");
        let gaps: Vec<f64> = order
            .windows(2)
            .map(|w| start(&element_bounds(find(&d, w[1]))) - end(&element_bounds(find(&d, w[0]))))
            .collect();
        for g in &gaps {
            assert!((g - gaps[0]).abs() < 0.02, "{name}: {g}");
        }
        // Evenly spaced already: nothing stamped.
        let even = d.strokes.clone();
        distribute_elements(&mut d, &all, axis, &test_stamp());
        assert!(same_elements(&d.strokes, &even), "{name}");

        // Overlapping too much for gaps: equal steps between the middles, the outermost stay.
        let mut o = Drawing {
            strokes: vec![
                rectangle("P", at(0.0, 100.0)),
                rectangle("Q", at(10.0, 100.0)),
                rectangle("R", at(20.0, 100.0)),
                rectangle("S", at(90.0, 100.0)),
            ],
            ..Drawing::default()
        };
        distribute_elements(&mut o, &set(&["P", "Q", "R", "S"]), axis, &test_stamp());
        let mid = |id: &str| {
            let r = find(&o, id).r#box;
            if horizontal {
                r.center().x
            } else {
                r.center().y
            }
        };
        assert_f!(mid("P"), 50.0, "{name}");
        assert_f!(mid("Q"), 80.0, "{name}");
        assert_f!(mid("R"), 110.0, "{name}");
        assert_f!(mid("S"), 140.0, "{name}");

        // Two parts: nothing to distribute.
        let mut two = Drawing {
            strokes: vec![
                rectangle("A", at(0.0, 20.0)),
                rectangle("B", at(100.0, 20.0)),
            ],
            ..Drawing::default()
        };
        let two_before = two.strokes.clone();
        distribute_elements(&mut two, &set(&["A", "B", "nie ma"]), axis, &test_stamp());
        assert!(same_elements(&two.strokes, &two_before), "{name}");
    }
}

#[test]
fn distribute_groups_as_one() {
    let mut g1 = rectangle("G1", Rect::new(0.0, 0.0, 10.0, 10.0));
    g1.group_ids = list(&["inner", "G"]);
    let mut g2 = rectangle("G2", Rect::new(20.0, 0.0, 10.0, 10.0));
    g2.group_ids = list(&["G"]);
    let mut d = Drawing {
        strokes: vec![
            g1,
            g2,
            rectangle("M", Rect::new(35.0, 0.0, 10.0, 10.0)),
            rectangle("Z", Rect::new(200.0, 0.0, 10.0, 10.0)),
        ],
        ..Drawing::default()
    };
    let all = set(&["G1", "G2", "M", "Z"]);
    assert_eq!(arrange_units(&d, &all), 3);
    distribute_elements(&mut d, &all, Distribute::Horizontal, &test_stamp());
    // The group (0–30, with the strokes' half widths −1–31) and Z (199–211) stay; M in between.
    assert_f!(find(&d, "G1").r#box.left(), 0.0);
    assert_f!(find(&d, "G2").r#box.left(), 20.0);
    assert_f!(find(&d, "Z").r#box.left(), 200.0);
    let m = element_bounds(find(&d, "M"));
    assert!(((m.left() - 31.0) - (199.0 - m.right())).abs() < 0.02);
}

#[test]
fn polygon_labels() {
    for kind in POLYGON_KINDS {
        let m = fake_metrics();
        let mut p = new_polygon(
            polygon_kind_from_name(kind).unwrap_or(PolygonKind::Triangle),
            pt(100.0, 100.0),
            pt(300.0, 260.0),
            false,
            &ShapeStyle::default(),
            &test_stamp(),
        );
        p.id = "P".into();
        let mut d = Drawing {
            strokes: vec![p.clone(), rectangle("R", Rect::new(0.0, 0.0, 10.0, 10.0))],
            ..Drawing::default()
        };
        assert!(holds_label(&p), "{kind}");
        assert!(label_max_width(&p) > 0.0, "{kind}");
        assert!(
            point_in_polygon(label_center(&p), &corners_of(&p)),
            "{kind}"
        );

        let id = add_label(
            &mut d,
            "P",
            "Zażółć gęślą jaźń",
            &TextStyle::default(),
            &m,
            &test_stamp(),
        );
        assert!(!id.is_empty(), "{kind}");
        assert_eq!(ids(&d), list(&["P", &id, "R"]), "{kind}");
        let poly = find(&d, "P").clone();
        let label = find(&d, &id).clone();
        assert_eq!(label.container_id, "P", "{kind}");
        assert!(poly.bound_ids.contains(&id), "{kind}");
        assert_eq!(label.text_align, TextAlign::Center, "{kind}");
        assert_eq!(label.vertical_align, VerticalAlign::Middle, "{kind}");
        assert_eq!(
            label.text.replace(['\n', ' '], ""),
            "Zażółćgęśląjaźń",
            "{kind}"
        );
        // Centred in its room, every line within the room's width, the box inside the polygon.
        assert!(
            (label.r#box.center().x - label_center(&poly).x).abs() < 0.01,
            "{kind}"
        );
        assert!(
            (label.r#box.center().y - label_center(&poly).y).abs() < 0.01,
            "{kind}"
        );
        for line in label.text.split('\n') {
            let first: String = line.chars().take(1).collect();
            assert!(
                measure(&m, line, 2, 20.0)
                    <= label_max_width(&poly).max(measure(&m, &first, 2, 20.0)) + 1e-9,
                "{kind}: {line}"
            );
        }
        assert!(
            point_in_polygon(label.r#box.center(), &corners_of(&poly)),
            "{kind}"
        );
        // A second label is no label: the one it has is edited.
        assert!(
            add_label(
                &mut d,
                "P",
                "drugi",
                &TextStyle::default(),
                &m,
                &test_stamp()
            )
            .is_empty(),
            "{kind}"
        );
        // A label longer than the polygon is tall makes it taller, from its top left.
        let mut tall = d.clone();
        set_text(
            &mut tall,
            &id,
            "jeden\ndwa\ntrzy\ncztery\npięć\nsześć\nsiedem",
            &m,
            &test_stamp(),
        );
        let tp = find(&tall, "P");
        assert_eq!(
            points_rect(&tp.points).top_left(),
            points_rect(&poly.points).top_left(),
            "{kind}"
        );
        assert!(
            points_rect(&tp.points).h > points_rect(&poly.points).h,
            "{kind}"
        );
        assert!(
            find(&tall, &id).r#box.h <= points_rect(&tp.points).h * 0.4,
            "{kind}"
        );
        // Moved, turned, mirrored and deleted with its polygon.
        let mut moved = d.clone();
        move_elements(&mut moved, &set(&["P", &id]), pt(10.0, -5.0), &test_stamp());
        let mut shifted = label.r#box;
        shifted.translate(pt(10.0, -5.0));
        assert_eq!(find(&moved, &id).r#box, shifted, "{kind}");
        let mut turned = d.clone();
        rotate_elements(
            &mut turned,
            &set(&["P", &id]),
            element_center(&poly),
            PI / 2.0,
            &test_stamp(),
        );
        assert!((find(&turned, &id).angle - PI / 2.0).abs() < 1e-9, "{kind}");
        assert!(
            length(
                find(&turned, &id).r#box.center(),
                label_center(find(&turned, "P"))
            ) < 0.05,
            "{kind}"
        );
        let mut flipped = d.clone();
        flip_elements(
            &mut flipped,
            &set(&["P", &id]),
            Flip::Vertical,
            element_center(&poly),
            &test_stamp(),
        );
        assert!(
            length(
                find(&flipped, &id).r#box.center(),
                label_center(find(&flipped, "P"))
            ) < 0.05,
            "{kind}"
        );
        let mut resized = d.clone();
        let from = points_rect(&poly.points);
        resize_elements(
            &mut resized,
            &set(&["P", &id]),
            &from,
            &Rect::new(from.x, from.y, from.w * 2.0, from.h * 2.0),
            0.0,
            &m,
            &test_stamp(),
        );
        assert!(
            length(
                find(&resized, &id).r#box.center(),
                label_center(find(&resized, "P"))
            ) < 0.05,
            "{kind}"
        );
        let mut gone = d.clone();
        delete_elements(&mut gone, &set(&["P"]), &test_stamp());
        assert_eq!(ids(&gone), list(&["R"]), "{kind}");
    }
}

#[test]
fn polygon_labels_in_the_scene() {
    // Excalidraw binds text only to rectangles, ellipses, diamonds and arrows: a polygon's
    // label is a free text in a group of its own with the polygon, marked in its customData.
    let m = fake_metrics();
    let mut p = new_polygon(
        PolygonKind::Star,
        pt(0.0, 0.0),
        pt(200.0, 200.0),
        false,
        &ShapeStyle::default(),
        &test_stamp(),
    );
    p.id = "P".into();
    p.group_ids = list(&["outer"]);
    let mut d = Drawing {
        strokes: vec![p],
        ..Drawing::default()
    };
    let id = add_label(
        &mut d,
        "P",
        "Gwiazdka ąę",
        &TextStyle::default(),
        &m,
        &test_stamp(),
    );
    d.strokes[1].group_ids = list(&["outer"]);
    let json = scene_json(&d);
    let elements = scene_elements(&json);
    assert_eq!(elements.len(), 2);
    let pj = &elements[0];
    let tj = &elements[1];
    let group = polygon_label_group("P");
    assert!(array_eq(
        &to_array(pj.get("groupIds")),
        &strings(&[&group, "outer"])
    ));
    assert!(array_eq(
        &to_array(tj.get("groupIds")),
        &strings(&[&group, "outer"])
    ));
    assert!(tj.get("containerId").is_null());
    assert!(tj.get("customData").get("brulionLabel").to_bool());
    assert!(pj.get("boundElements").is_null());
    assert_eq!(tj.get("text").to_qstring(), find(&d, &id).text);

    // Read back: the polygon's label again, the group taken out; unchanged, written the same.
    let back = parse_scene(&json);
    assert!(back.is_some());
    let mut back = back.unwrap_or_default();
    assert_eq!(find(&back, &id).container_id, "P");
    assert_eq!(find(&back, &id).group_ids, list(&["outer"]));
    assert_eq!(find(&back, "P").group_ids, list(&["outer"]));
    assert_eq!(find(&back, "P").bound_ids, vec![id.clone()]);
    assert_eq!(scene_json(&back), json);
    assert_eq!(selection_closure(&back, &list(&["P"])), list(&["P", &id]));
    // Edited in Brulion: still written as Excalidraw shows it.
    set_text(&mut back, &id, "Nowy napis", &m, &test_stamp());
    let edited = scene_elements(&scene_json(&back));
    assert!(edited[1].get("containerId").is_null());
    assert!(array_eq(
        &to_array(edited[1].get("groupIds")),
        &strings(&[&group, "outer"])
    ));
    assert_eq!(edited[1].get("originalText").to_qstring(), "Nowy napis");
    // The label deleted: the polygon leaves the group, written anew.
    let mut unlabelled = back.clone();
    delete_elements(&mut unlabelled, &set(&[&id]), &test_stamp());
    let rest = scene_elements(&scene_json(&unlabelled));
    assert_eq!(rest.len(), 1);
    assert!(array_eq(
        &to_array(rest[0].get("groupIds")),
        &strings(&["outer"])
    ));

    // A copy made in excalidraw.com (new ids, a new group): a label, its group renamed.
    let copied = replace_bytes(&json, group.as_bytes(), b"kopiaGrupy");
    let copied = replace_bytes(&copied, b"\"P\"", b"\"P2\"");
    let copy = parse_scene(&copied);
    assert!(copy.is_some());
    let copy = copy.unwrap_or_default();
    assert_eq!(find(&copy, &id).container_id, "P2");
    let rewritten = scene_elements(&scene_json(&copy));
    assert!(array_eq(
        &to_array(rewritten[0].get("groupIds")),
        &strings(&[&polygon_label_group("P2"), "outer"])
    ));
    assert!(array_eq(
        &to_array(rewritten[1].get("groupIds")),
        &strings(&[&polygon_label_group("P2"), "outer"])
    ));
    let again = parse_scene(&scene_json(&copy));
    assert!(again.is_some());
    assert_eq!(find(&again.unwrap_or_default(), &id).container_id, "P2");

    // A duplicate in Brulion is a label of the copy.
    let mut dup = back.clone();
    let copies = duplicate_elements(&mut dup, &list(&["P", &id]), pt(10.0, 10.0), &test_stamp());
    let dup_back = parse_scene(&scene_json(&dup));
    assert!(dup_back.is_some());
    let dup_back = dup_back.unwrap_or_default();
    assert_eq!(find(&dup_back, &copies[1]).container_id, copies[0]);
    assert_eq!(find(&dup_back, &id).container_id, "P");
}

#[test]
fn not_polygon_labels() {
    // What was written changed so that the text is no label any more (the first match: the
    // polygon's groups).
    let rows: [(&str, &str, &str); 5] = [
        (
            "no marker",
            "\"brulionLabel\":true",
            "\"brulionLabel\":false",
        ),
        ("ungrouped", "[\"brulion-label-P\"]", "[]"),
        (
            "another group",
            "\"groupIds\":[\"brulion-label-P\"],\"height\"",
            "\"groupIds\":[\"ktoś\"],\"height\"",
        ),
        ("not closed", "\"polygon\":true", "\"polygon\":false"),
        ("a rectangle", "\"type\":\"line\"", "\"type\":\"rectangle\""),
    ];
    for (name, change, with) in rows {
        let m = fake_metrics();
        let mut p = new_polygon(
            PolygonKind::Triangle,
            pt(0.0, 0.0),
            pt(200.0, 200.0),
            false,
            &ShapeStyle::default(),
            &test_stamp(),
        );
        p.id = "P".into();
        let mut d = Drawing {
            strokes: vec![p],
            ..Drawing::default()
        };
        let id = add_label(&mut d, "P", "Ćma", &TextStyle::default(), &m, &test_stamp());
        let json = scene_json(&d);
        let at = index_of_bytes(&json, change.as_bytes());
        assert!(at.is_some(), "{name}: {}", String::from_utf8_lossy(&json));
        let at = at.unwrap_or_default();
        // (the first: the polygon's)
        let mut json2 = json[..at].to_vec();
        json2.extend_from_slice(with.as_bytes());
        json2.extend_from_slice(&json[at + change.len()..]);
        let back = parse_scene(&json2);
        assert!(back.is_some(), "{name}");
        let back = back.unwrap_or_default();
        let t = try_find(&back, &id);
        assert!(t.is_some(), "{name}");
        assert!(t.is_some_and(|t| t.container_id.is_empty()), "{name}");
        // Written back as it was read.
        let written = brulion_qtjson::parse(&scene_json(&back));
        let read = brulion_qtjson::parse(&json2);
        assert!(written.is_ok() && read.is_ok(), "{name}");
        assert!(
            value_eq(&written.unwrap_or_default(), &read.unwrap_or_default()),
            "{name}"
        );
    }
}

#[test]
fn polygon_labels_in_crowded_groups() {
    // Three in the group, or two marked texts for one polygon: only a pair is a label.
    let mut p = new_polygon(
        PolygonKind::Hexagon,
        pt(0.0, 0.0),
        pt(100.0, 100.0),
        false,
        &ShapeStyle::default(),
        &test_stamp(),
    );
    p.id = "P".into();
    p.group_ids = list(&["G"]);
    let mut a = text_of("A", Rect::new(10.0, 10.0, 20.0, 20.0), "a");
    a.group_ids = list(&["G"]);
    let mut b = text_of("B", Rect::new(10.0, 40.0, 20.0, 20.0), "b");
    b.group_ids = list(&["G"]);
    let d = Drawing {
        strokes: vec![p, a, b],
        ..Drawing::default()
    };
    let parsed = brulion_qtjson::parse(&scene_json(&d));
    assert!(parsed.is_ok());
    let mut root = parsed
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let mut elements = to_array(root.value("elements"));
    for i in [1, 2] {
        let mut e = elements[i].as_object().cloned().unwrap_or_default();
        let mut custom = Object::new();
        custom.insert("brulionLabel", true);
        e.insert("customData", custom);
        elements[i] = Value::Object(e);
    }
    root.insert("elements", elements);
    let text = brulion_qtjson::to_json(&Value::Object(root), JsonFormat::Indented);
    let back = parse_scene(text.as_bytes());
    assert!(back.is_some());
    let back = back.unwrap_or_default();
    assert!(find(&back, "A").container_id.is_empty());
    assert!(find(&back, "B").container_id.is_empty());
    assert_eq!(find(&back, "P").group_ids, list(&["G"]));
}
