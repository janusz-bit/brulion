//! The first part of `tests/core/drawing/tst_drawing_elements.cpp` (its functions from
//! readElements to svgOfShapes): Excalidraw's elements read (every kind, malformed ones
//! normalised or kept foreign), written back byte for byte while unchanged and from the model
//! after an edit, new elements as excalidraw.com reads them, fractional indices, the geometry
//! (rotation, corners, arrowheads, hatching), the hit tests of the tools, the edits and their undo
//! diffs, and the SVG of shapes and text.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::f64::consts::{PI, SQRT_2};
use std::rc::Rc;

use brulion_drawing::edit::*;
use brulion_drawing::excalidraw::*;
use brulion_drawing::geom::{Point, Rect};
use brulion_drawing::geometry::{self, *};
use brulion_drawing::merge::{MergeBase, merge, merge_base};
use brulion_drawing::palette::dark_color;
use brulion_drawing::qjson::{array_eq, object_eq, value_eq};
use brulion_drawing::svgwrite::{SvgOptions, picture_rect, to_svg};
use brulion_drawing::*;
use brulion_qtjson::{Object, Value};

// ---- helpers (the C++ file's) ----

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../../tests/data/drawing/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("missing fixture {name}: {e}"))
}

fn shapes_fixture() -> Drawing {
    read_drawing(&fixture("excalidraw_shapes.excalidraw")).expect("shapes fixture unreadable")
}

fn find<'a>(d: &'a Drawing, id: &str) -> &'a Element {
    d.strokes
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn ids(d: &Drawing) -> Vec<String> {
    d.strokes.iter().map(|s| s.id.clone()).collect()
}

fn strs(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn set(list: &[&str]) -> HashSet<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h)
}

fn sp(x: f64, y: f64, pressure: f64) -> StrokePoint {
    StrokePoint { x, y, pressure }
}

/// QCOMPARE of two doubles (QTest's `floatingCompare`).
fn qcompare(actual: f64, expected: f64) -> bool {
    if expected.is_infinite() {
        return actual.is_infinite() && (expected < 0.0) == (actual < 0.0);
    }
    if expected.is_nan() {
        return actual.is_nan();
    }
    if expected.abs() > 1e-12 {
        (actual - expected).abs() * 1_000_000_000_000.0 <= actual.abs().min(expected.abs())
    } else {
        actual.abs() <= 1e-12
    }
}

/// `QRectF::contains(QRectF)`.
fn rect_contains(outer: &Rect, inner: &Rect) -> bool {
    let span = |p: f64, len: f64| {
        if len < 0.0 {
            (p + len, p)
        } else {
            (p, p + len)
        }
    };
    let (l1, r1) = span(outer.x, outer.w);
    let (l2, r2) = span(inner.x, inner.w);
    if l1 == r1 || l2 == r2 || l2 < l1 || r2 > r1 {
        return false;
    }
    let (t1, b1) = span(outer.y, outer.h);
    let (t2, b2) = span(inner.y, inner.h);
    !(t1 == b1 || t2 == b2 || t2 < t1 || b2 > b1)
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

fn fake_width(line: &str, size: f64) -> f64 {
    0.55 * size * utf16_len(line) as f64
}

/// The measure of the tests: 0.55 em a character (a UTF-16 unit).
fn fake_metrics() -> TextMetrics {
    TextMetrics {
        width: Some(Box::new(|line: &str, _family: i32, size: f64| {
            fake_width(line, size)
        })),
    }
}

/// `QString::arg(double)` for the numbers of these tests (Rust's shortest form is Qt's for them).
fn qarg(v: f64) -> String {
    format!("{v}")
}

/// The fields Brulion models, as one line (the rows of readElements and malformedElements look for
/// parts of it).
fn describe(s: &Element) -> String {
    let heads = |h: Arrowhead| {
        if h == Arrowhead::None {
            "-".to_owned()
        } else {
            arrowhead_name(h).to_owned()
        }
    };
    let parts = [
        format!("type={}", element_type_name(s.r#type)),
        // (Freehand lines, lines and arrows are their points.)
        if has_points(s.r#type) {
            "box=-".to_owned()
        } else {
            format!(
                "box={},{},{},{}",
                qarg(s.r#box.x),
                qarg(s.r#box.y),
                qarg(s.r#box.w),
                qarg(s.r#box.h)
            )
        },
        format!("points={}", s.points.len()),
        format!("angle={}", qarg(s.angle)),
        format!("color={}", s.color),
        format!("fill={}", s.fill),
        format!("fillStyle={}", fill_style_name(s.fill_style)),
        format!("width={}", qarg(s.width)),
        format!("strokeStyle={}", stroke_style_name(s.stroke_style)),
        format!("roughness={}", s.roughness),
        format!("opacity={}", s.opacity),
        format!("roundness={}", s.roundness),
        format!("locked={}", s.locked),
        format!("groups={}", s.group_ids.join("+")),
        format!("bound={}", s.bound_ids.join("+")),
        format!(
            "heads={}/{}",
            heads(s.start_arrowhead),
            heads(s.end_arrowhead)
        ),
        format!("bindings={}/{}", s.start_bound, s.end_bound),
        format!("elbowed={}", s.elbowed),
        format!("text={}", s.text),
        format!("fontSize={}", qarg(s.font_size)),
        format!("fontFamily={}", s.font_family),
        format!(
            "align={}/{}",
            text_align_name(s.text_align),
            vertical_align_name(s.vertical_align)
        ),
        format!("lineHeight={}", qarg(s.line_height)),
        format!("container={}", s.container_id),
        format!("file={}", s.file_id),
    ];
    parts.join(" ")
}

fn rectangle(id: &str, r#box: Rect) -> Element {
    Element {
        r#type: ElementType::Rectangle,
        id: id.to_owned(),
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
        id: id.to_owned(),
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

fn freehand(id: &str, x0: f64, y0: f64, n: i32, dx: f64) -> Element {
    Element {
        id: id.to_owned(),
        points: (0..n)
            .map(|i| sp(x0 + f64::from(i) * dx, y0, 0.5))
            .collect(),
        ..Element::default()
    }
}

fn text_of(id: &str, r#box: Rect, text: &str) -> Element {
    Element {
        r#type: ElementType::Text,
        id: id.to_owned(),
        r#box,
        text: text.to_owned(),
        original_text: text.to_owned(),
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

/// The first point of a path step (the C++ `PathOp::a`).
fn op_a(op: &PathOp) -> Point {
    match *op {
        PathOp::Move(a) | PathOp::Line(a) | PathOp::Quad(a, _) | PathOp::Cubic(a, _, _) => a,
        PathOp::Close => Point::default(),
    }
}

fn shape(s: &Element) -> ElementShape {
    element_shape(s, true, MAX_HATCH_LINES)
}

fn svg_of(d: &Drawing) -> Vec<u8> {
    to_svg(d, &SvgOptions::default())
}

fn index_of(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > hay.len() {
        return None;
    }
    hay[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

fn has(hay: &[u8], needle: &str) -> bool {
    index_of(hay, needle.as_bytes(), 0).is_some()
}

fn count(hay: &[u8], needle: &str) -> usize {
    let mut n = 0;
    let mut at = 0;
    while let Some(i) = index_of(hay, needle.as_bytes(), at) {
        n += 1;
        at = i + 1;
    }
    n
}

fn scene_elements(json: &[u8]) -> Vec<Value> {
    brulion_qtjson::parse(json)
        .expect("scene JSON")
        .get("elements")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// XML well-formedness as `QXmlStreamReader` checks it (the parts an SVG of Brulion's has: the
/// prolog, comments, CDATA, a doctype, elements, attributes, character and entity references).
fn well_formed(xml: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(xml) else {
        return false;
    };
    let xml_char = |c: char| matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..);
    if !text.chars().all(xml_char) {
        return false;
    }
    let b = text.as_bytes();
    let name_char = |c: u8| {
        !c.is_ascii_whitespace()
            && !matches!(
                c,
                b'<' | b'>' | b'/' | b'=' | b'"' | b'\'' | b'&' | b'!' | b'?'
            )
    };
    let reference_ok = |at: usize| -> Option<usize> {
        // `at` is on '&': the reference's end after its ';'.
        let end = text[at..].find(';')? + at;
        let name = &text[at + 1..end];
        let ok = match name {
            "lt" | "gt" | "amp" | "apos" | "quot" => true,
            _ if name.starts_with("#x") => u32::from_str_radix(&name[2..], 16)
                .ok()
                .and_then(char::from_u32)
                .is_some_and(xml_char),
            _ if name.starts_with('#') => name[1..]
                .parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .is_some_and(xml_char),
            _ => false,
        };
        ok.then_some(end + 1)
    };
    let mut stack: Vec<&str> = Vec::new();
    let mut root_seen = false;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'&' {
            if stack.is_empty() {
                return false;
            }
            match reference_ok(i) {
                Some(next) => i = next,
                None => return false,
            }
            continue;
        }
        if b[i] != b'<' {
            if stack.is_empty() && !b[i].is_ascii_whitespace() {
                return false;
            }
            i += 1;
            continue;
        }
        let rest = &text[i..];
        let skip_to = |end: &str| rest.find(end).map(|e| i + e + end.len());
        if rest.starts_with("<?") {
            match skip_to("?>") {
                Some(n) => i = n,
                None => return false,
            }
        } else if rest.starts_with("<!--") {
            match skip_to("-->") {
                Some(n) => i = n,
                None => return false,
            }
        } else if rest.starts_with("<![CDATA[") {
            if stack.is_empty() {
                return false;
            }
            match skip_to("]]>") {
                Some(n) => i = n,
                None => return false,
            }
        } else if rest.starts_with("<!DOCTYPE") {
            if root_seen {
                return false;
            }
            match skip_to(">") {
                Some(n) => i = n,
                None => return false,
            }
        } else if rest.starts_with("</") {
            let start = i + 2;
            let mut j = start;
            while j < b.len() && name_char(b[j]) {
                j += 1;
            }
            let name = &text[start..j];
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= b.len() || b[j] != b'>' || stack.pop() != Some(name) {
                return false;
            }
            i = j + 1;
        } else {
            if stack.is_empty() && root_seen {
                return false; // a second root
            }
            let start = i + 1;
            let mut j = start;
            while j < b.len() && name_char(b[j]) {
                j += 1;
            }
            if j == start {
                return false;
            }
            let name = &text[start..j];
            let mut attributes: HashSet<&str> = HashSet::new();
            loop {
                let before = j;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= b.len() {
                    return false;
                }
                if b[j] == b'>' {
                    stack.push(name);
                    root_seen = true;
                    i = j + 1;
                    break;
                }
                if b[j] == b'/' {
                    if j + 1 >= b.len() || b[j + 1] != b'>' {
                        return false;
                    }
                    root_seen = true;
                    i = j + 2;
                    break;
                }
                if j == before {
                    return false; // no space before an attribute
                }
                let a = j;
                while j < b.len() && name_char(b[j]) {
                    j += 1;
                }
                if j == a || !attributes.insert(&text[a..j]) {
                    return false;
                }
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= b.len() || b[j] != b'=' {
                    return false;
                }
                j += 1;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= b.len() || (b[j] != b'"' && b[j] != b'\'') {
                    return false;
                }
                let quote = b[j];
                j += 1;
                while j < b.len() && b[j] != quote {
                    match b[j] {
                        b'<' => return false,
                        b'&' => match reference_ok(j) {
                            Some(n) => j = n,
                            None => return false,
                        },
                        _ => j += 1,
                    }
                }
                if j >= b.len() {
                    return false;
                }
                j += 1;
            }
        }
    }
    stack.is_empty() && root_seen
}

/// Qt's `QRandomGenerator(seed)`: `std::mt19937` seeded through `std::seed_seq{seed}`.
struct QRandom {
    mt: [u32; 624],
    index: usize,
}

impl QRandom {
    fn new(seed: u32) -> Self {
        const N: usize = 624;
        let s = 1usize;
        let v = [seed];
        let mut b = [0x8b8b_8b8bu32; N];
        let t = 11;
        let p = (N - t) / 2;
        let q = p + t;
        let m = N.max(s + 1);
        let tf = |x: u32| x ^ (x >> 27);
        for k in 0..m {
            let r1 = 1_664_525u32.wrapping_mul(tf(b[k % N] ^ b[(k + p) % N] ^ b[(k + N - 1) % N]));
            let add = if k == 0 {
                s as u32
            } else if k <= s {
                ((k % N) as u32).wrapping_add(v[k - 1])
            } else {
                (k % N) as u32
            };
            let r2 = r1.wrapping_add(add);
            b[(k + p) % N] = b[(k + p) % N].wrapping_add(r1);
            b[(k + q) % N] = b[(k + q) % N].wrapping_add(r2);
            b[k % N] = r2;
        }
        for k in m..m + N {
            let r3 = 1_566_083_941u32.wrapping_mul(tf(b[k % N]
                .wrapping_add(b[(k + p) % N])
                .wrapping_add(b[(k + N - 1) % N])));
            let r4 = r3.wrapping_sub((k % N) as u32);
            b[(k + p) % N] ^= r3;
            b[(k + q) % N] ^= r4;
            b[k % N] = r4;
        }
        if b[0] & 0x8000_0000 == 0 && b[1..].iter().all(|&x| x == 0) {
            b[0] = 0x8000_0000;
        }
        QRandom { mt: b, index: N }
    }

    fn generate(&mut self) -> u32 {
        const N: usize = 624;
        if self.index >= N {
            for i in 0..N {
                let y = (self.mt[i] & 0x8000_0000) | (self.mt[(i + 1) % N] & 0x7fff_ffff);
                let mut x = self.mt[(i + 397) % N] ^ (y >> 1);
                if y & 1 != 0 {
                    x ^= 0x9908_b0df;
                }
                self.mt[i] = x;
            }
            self.index = 0;
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }

    /// `QRandomGenerator::bounded(quint32)`.
    fn bounded(&mut self, highest: u32) -> u32 {
        ((u64::from(self.generate()) * u64::from(highest)) >> 32) as u32
    }
}

// ---- the tests ----

#[test]
fn read_elements() {
    let rows: [(&str, &str, &[&str]); 16] = [
        (
            "rounded rectangle with a label",
            "prostokat",
            &[
                "type=rectangle",
                "box=40,40,200,100",
                "roundness=3",
                "bound=etykieta+strzalka",
                "roughness=1",
                "width=2",
                "color=#1e1e1e",
            ],
        ),
        (
            "its label",
            "etykieta",
            &[
                "type=text",
                "text=Zażółć gęślą jaźń",
                "container=prostokat",
                "align=center/middle",
                "fontFamily=5",
                "lineHeight=1.25",
                "fontSize=20",
            ],
        ),
        (
            "hachure ellipse, dashed",
            "elipsa",
            &[
                "type=ellipse",
                "fill=#a5d8ff",
                "fillStyle=hachure",
                "strokeStyle=dashed",
                "roundness=0",
            ],
        ),
        (
            "rounded diamond",
            "romb",
            &["type=diamond", "roundness=2", "box=520,40,120,120"],
        ),
        (
            "curved line, dotted",
            "linia",
            &[
                "type=line",
                "points=3",
                "roundness=2",
                "strokeStyle=dotted",
                "heads=-/-",
            ],
        ),
        (
            "arrow with bindings and a label",
            "strzalka",
            &[
                "type=arrow",
                "points=2",
                "heads=-/arrow",
                "bindings=prostokat/romb",
                "bound=podpis",
                "elbowed=false",
            ],
        ),
        (
            "the arrow's label",
            "podpis",
            &["type=text", "text=tak", "container=strzalka"],
        ),
        (
            "elbow arrow",
            "lokiec",
            &["type=arrow", "points=3", "elbowed=true", "heads=-/triangle"],
        ),
        (
            "rotated rectangle",
            "obrocony",
            &["type=rectangle", "angle=0.5"],
        ),
        (
            "two lines of text",
            "tekst",
            &[
                "type=text",
                "text=Dwie linie: ąćęłńóśźż\nI emoji 🙂",
                "fontFamily=2",
                "container=",
                "align=left/top",
            ],
        ),
        ("group: a rectangle", "grupa1", &["groups=grupaA"]),
        (
            "group: an ellipse",
            "grupa2",
            &["type=ellipse", "groups=grupaA"],
        ),
        (
            "picture",
            "obrazek",
            &["type=image", "file=plik-png", "box=440,320,40,40"],
        ),
        (
            "picture without its file",
            "bez-pliku",
            &["type=image", "file=brak"],
        ),
        (
            "filled freehand line",
            "wypelniona",
            &["type=freedraw", "fill=#ffc9c9", "points=4"],
        ),
        (
            "rotated freehand line",
            "obrocona",
            &["type=freedraw", "angle=1", "points=12"],
        ),
    ];
    let d = shapes_fixture();
    let svg = read_drawing(&fixture("excalidraw_shapes.svg")).expect("the SVG fixture");
    for (name, id, expected) in rows {
        assert!(editable(&d), "{name}");
        assert_eq!(d.strokes.len(), 16, "{name}");
        let s = find(&d, id);
        let text = describe(s);
        for part in expected {
            assert!(text.contains(part), "{name}: {part} not in {text}");
        }
        // The points of lines and arrows are in scene coordinates.
        if id == "strzalka" {
            assert_eq!(s.points.first(), Some(&sp(240.0, 90.0, 0.5)), "{name}");
            assert_eq!(s.points.last(), Some(&sp(520.0, 100.0, 0.5)), "{name}");
        }
        // The SVG fixture holds the same scene.
        assert_eq!(describe(find(&svg, id)), text, "{name}");
    }
}

#[test]
fn a_frame_keeps_the_drawing_read_only() {
    let d = read_drawing(&fixture("excalidraw_frame.svg")).expect("the frame fixture");
    assert!(!editable(&d));
    assert_eq!(d.foreign.len(), 1);
    assert_eq!(d.foreign[0].get("type").to_qstring(), "frame");
    // A frame that was deleted is no frame: editable.
    let scene = br#"{"type":"excalidraw","elements":[{"type":"frame","x":0,"y":0,"isDeleted":true},
                              {"type":"rectangle","id":"r","x":1,"y":2,"width":3,"height":4}]}"#;
    let deleted = parse_scene(scene);
    assert!(deleted.is_some_and(|d| editable(&d) && d.strokes.len() == 1));
}

#[test]
fn malformed_elements() {
    let rows: [(&str, &str, bool, &str); 18] = [
        (
            "text that is a number",
            r#"{"type":"text","x":0,"y":0,"text":5}"#,
            false,
            "",
        ),
        (
            "font size of text",
            r#"{"type":"text","x":0,"y":0,"text":"ą","fontSize":"NaN"}"#,
            true,
            "fontSize=20",
        ),
        (
            "huge font size",
            r#"{"type":"text","x":0,"y":0,"text":"ą","fontSize":1e9}"#,
            true,
            "fontSize=1000",
        ),
        (
            "tiny line height",
            r#"{"type":"text","x":0,"y":0,"text":"ą","lineHeight":0.01}"#,
            true,
            "lineHeight=1.25",
        ),
        (
            "line of one point",
            r#"{"type":"line","x":0,"y":0,"points":[[0,0]]}"#,
            false,
            "",
        ),
        (
            "point of text",
            r#"{"type":"arrow","x":0,"y":0,"points":[[0,"a"],[1,1]]}"#,
            false,
            "",
        ),
        (
            "arrowhead 42",
            r#"{"type":"arrow","x":0,"y":0,"points":[[0,0],[9,9]],"endArrowhead":42}"#,
            true,
            "heads=-/arrow",
        ),
        (
            "arrowhead of the future",
            r#"{"type":"arrow","x":0,"y":0,"points":[[0,0],[9,9]],"startArrowhead":"crowfoot_one"}"#,
            true,
            "heads=arrow/-",
        ),
        (
            "boundElements a string",
            r#"{"type":"rectangle","x":0,"y":0,"width":5,"height":5,"boundElements":"x"}"#,
            true,
            "bound= ",
        ),
        (
            "groupIds an object",
            r#"{"type":"rectangle","x":0,"y":0,"width":5,"height":5,"groupIds":{}}"#,
            true,
            "groups= ",
        ),
        (
            "image without a file",
            r#"{"type":"image","x":0,"y":0,"width":5,"height":5}"#,
            true,
            "file=",
        ),
        (
            "far away",
            r#"{"type":"ellipse","x":2e6,"y":0,"width":5,"height":5}"#,
            false,
            "",
        ),
        (
            "negative width",
            r#"{"type":"rectangle","x":100,"y":10,"width":-50,"height":20}"#,
            true,
            "box=50,10,50,20",
        ),
        (
            "opacity over 100",
            r#"{"type":"diamond","x":0,"y":0,"width":5,"height":5,"opacity":400}"#,
            true,
            "opacity=100",
        ),
        (
            "stroke width 0",
            r#"{"type":"diamond","x":0,"y":0,"strokeWidth":0}"#,
            true,
            "width=0.05",
        ),
        (
            "colour a number",
            r#"{"type":"ellipse","x":0,"y":0,"strokeColor":7}"#,
            true,
            "color=#1e1e1e",
        ),
        (
            "roundness a string",
            r#"{"type":"rectangle","x":0,"y":0,"roundness":"round"}"#,
            true,
            "roundness=0",
        ),
        ("no x", r#"{"type":"rectangle","y":0}"#, false, ""),
    ];
    for (name, json, drawn, expected) in rows {
        let scene = format!("{{\"type\":\"excalidraw\",\"elements\":[{json}]}}");
        let d = parse_scene(scene.as_bytes()).unwrap_or_else(|| panic!("{name}: no scene"));
        assert_eq!(d.strokes.len(), usize::from(drawn), "{name}");
        assert_eq!(d.foreign.len(), usize::from(!drawn), "{name}");
        if drawn {
            let text = describe(&d.strokes[0]) + " ";
            assert!(text.contains(expected), "{name}: {text}");
            // Drawn and written without trouble.
            assert!(well_formed(&svg_of(&d)), "{name}");
            assert!(parse_scene(&scene_json(&d)).is_some(), "{name}");
        }
    }
}

#[test]
fn write_unchanged_is_byte_identical() {
    let bytes = fixture("excalidraw_shapes.excalidraw");
    let raw = scene_elements(&bytes);
    let mut d = shapes_fixture();
    // Fields Brulion does not know survive.
    let r = &mut d.strokes[0];
    r.element.insert("zażółć", 1);
    let mut custom = Object::new();
    custom.insert("własne", true);
    r.element.insert("customData", custom);
    r.element.insert("link", "https://example.org/ą");
    let json = scene_json(&d);
    let again = parse_scene(&json).expect("read back");
    assert_eq!(again.strokes.len(), d.strokes.len());
    for (a, b) in again.strokes.iter().zip(&d.strokes) {
        assert!(object_eq(&a.element, &b.element), "{}", a.id);
    }
    for (s, raw) in again.strokes.iter().zip(&raw).skip(1) {
        let original = raw.as_object().expect("an element");
        assert!(object_eq(&s.element, original), "{}", s.id);
    }
    assert_eq!(again.strokes[0].element.value("zażółć").to_int(), 1);
    assert_eq!(scene_json(&again), json);
    // The files of the pictures are kept.
    assert!(again.files.contains_key("plik-png"));
}

#[test]
fn write_changed_bumps_version() {
    let mut d = shapes_fixture();
    let before = find(&d, "elipsa").clone();
    let mut stamp = test_stamp_at(1761700000000);
    stamp.random = Some(Box::new(|| 42));
    move_elements(&mut d, &set(&["elipsa"]), pt(10.0, -5.0), &stamp);
    let after = find(&d, "elipsa");
    assert_eq!(after.version, before.version + 1);
    assert_eq!(after.version_nonce, 42);
    assert_eq!(after.updated, 1761700000000);
    let e = element_json(after, None);
    assert!(qcompare(e.value("x").to_double(), 310.0));
    assert!(qcompare(e.value("y").to_double(), 35.0));
    assert_eq!(e.value("version").to_int(), before.version + 1);
    assert_eq!(e.value("versionNonce").to_int(), 42);
    assert!(qcompare(e.value("updated").to_double(), 1761700000000.0));
    // What Brulion does not change, as read: rough strokes stay rough in excalidraw.com.
    for key in [
        "roughness",
        "seed",
        "index",
        "strokeStyle",
        "fillStyle",
        "backgroundColor",
        "frameId",
        "link",
    ] {
        assert!(value_eq(e.value(key), before.element.value(key)), "{key}");
    }
    // Read back: the same element, moved.
    let back = parse_scene(&scene_json(&d)).expect("read back");
    assert_eq!(find(&back, "elipsa").r#box, rect(310.0, 35.0, 160.0, 100.0));
    // A moved arrow: its points relative to its new x, y.
    move_elements(&mut d, &set(&["linia"]), pt(-40.0, 0.0), &stamp);
    let line = element_json(find(&d, "linia"), None);
    assert!(qcompare(line.value("x").to_double(), 0.0));
    let second = line
        .value("points")
        .at(1)
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        array_eq(&second, &[Value::Integer(80), Value::Integer(-40)]),
        "{second:?}"
    );
    assert!(qcompare(line.value("width").to_double(), 160.0));
    assert!(qcompare(line.value("height").to_double(), 40.0));
}

#[test]
fn new_elements_are_excalidraw_elements() {
    let linear = [
        "points",
        "lastCommittedPoint",
        "startBinding",
        "endBinding",
        "startArrowhead",
        "endArrowhead",
    ];
    let with = |extra: &[&'static str]| {
        let mut keys = linear.to_vec();
        keys.extend_from_slice(extra);
        keys
    };
    let rows: Vec<(&str, ElementType, Vec<&str>)> = vec![
        ("rectangle", ElementType::Rectangle, vec![]),
        ("ellipse", ElementType::Ellipse, vec![]),
        ("diamond", ElementType::Diamond, vec![]),
        ("line", ElementType::Line, with(&["polygon"])),
        ("arrow", ElementType::Arrow, with(&["elbowed"])),
        (
            "text",
            ElementType::Text,
            vec![
                "text",
                "fontSize",
                "fontFamily",
                "textAlign",
                "verticalAlign",
                "containerId",
                "originalText",
                "autoResize",
                "lineHeight",
            ],
        ),
        (
            "freedraw",
            ElementType::Freedraw,
            vec![
                "points",
                "pressures",
                "simulatePressure",
                "lastCommittedPoint",
            ],
        ),
    ];
    // What Excalidraw's restore.ts reads of every element.
    let common = [
        "id",
        "type",
        "x",
        "y",
        "width",
        "height",
        "angle",
        "strokeColor",
        "backgroundColor",
        "fillStyle",
        "strokeWidth",
        "strokeStyle",
        "roughness",
        "opacity",
        "groupIds",
        "frameId",
        "roundness",
        "seed",
        "version",
        "versionNonce",
        "isDeleted",
        "boundElements",
        "updated",
        "link",
        "locked",
    ];
    for (name, t, keys) in rows {
        let stamp = test_stamp();
        let s = match t {
            ElementType::Text => new_text(
                pt(10.0, 20.0),
                "Ćma",
                &TextStyle::default(),
                &fake_metrics(),
                &stamp,
            ),
            ElementType::Freedraw => freehand("f", 0.0, 0.0, 5, 10.0),
            _ => new_shape(
                t,
                pt(10.0, 20.0),
                pt(110.0, 80.0),
                false,
                &ShapeStyle {
                    color: "#2f6fdd".into(),
                    width: 2.0,
                    rounded: true,
                },
                &stamp,
            ),
        };
        let d = Drawing {
            strokes: vec![s.clone()],
            ..Drawing::default()
        };
        let elements = scene_elements(&scene_json(&d));
        let e = elements[0].as_object().expect("an element");
        for key in common.iter().chain(&keys) {
            assert!(e.contains_key(key), "{name}: {key}");
        }
        assert_eq!(e.value("type").to_qstring(), element_type_name(t), "{name}");
        assert_eq!(e.value("roughness").to_int(), 0, "{name}");
        assert!(!e.contains_key("index"), "{name}");
        assert!(!e.value("isDeleted").to_bool(), "{name}");
        if t == ElementType::Rectangle {
            assert_eq!(e.value("roundness").get("type").to_int(), 3, "{name}");
        }
        if t == ElementType::Arrow {
            assert_eq!(e.value("endArrowhead").to_qstring(), "arrow", "{name}");
            assert!(e.value("startBinding").is_null(), "{name}"); // Brulion never binds new arrows
        }
        if t == ElementType::Text {
            assert_eq!(e.value("fontFamily").to_int(), 2, "{name}");
            assert!(
                qcompare(e.value("lineHeight").to_double(), NEW_TEXT_LINE_HEIGHT),
                "{name}"
            );
            assert!(e.value("containerId").is_null(), "{name}");
        }
        // And read back as it was.
        let back = parse_scene(&scene_json(&d)).expect("read back");
        assert_eq!(describe(&back.strokes[0]), describe(&s), "{name}");
    }
}

#[test]
fn index_kept_or_dropped() {
    let rows = [
        ("unchanged", "none", true),
        ("moved", "move", true),
        ("a new stroke on top", "add", true),
        ("to the front", "front", false),
        ("one step back", "backward", false),
    ];
    for (name, edit, kept) in rows {
        let mut d = shapes_fixture();
        let stamp = test_stamp();
        match edit {
            "move" => move_elements(&mut d, &set(&["romb"]), pt(5.0, 5.0), &stamp),
            "add" => d.strokes.push(freehand("nowa", 0.0, 600.0, 4, 10.0)),
            "front" => reorder_elements(&mut d, &set(&["elipsa"]), Reorder::ToFront, &stamp),
            "backward" => reorder_elements(&mut d, &set(&["romb"]), Reorder::Backward, &stamp),
            _ => {}
        }
        let with_index = scene_elements(&scene_json(&d))
            .iter()
            .filter(|v| v.as_object().is_some_and(|o| o.contains_key("index")))
            .count();
        assert_eq!(with_index, if kept { 16 } else { 0 }, "{name}");
    }
}

#[test]
fn corner_radius() {
    let rows = [
        ("adaptive, small", rect(0.0, 0.0, 100.0, 100.0), 3, 25.0),
        ("adaptive, large", rect(0.0, 0.0, 400.0, 300.0), 3, 32.0),
        (
            "adaptive at the cutoff",
            rect(0.0, 0.0, 128.0, 500.0),
            3,
            32.0,
        ),
        ("proportional", rect(0.0, 0.0, 100.0, 60.0), 2, 15.0),
        ("legacy", rect(0.0, 0.0, 40.0, 400.0), 1, 10.0),
        ("sharp", rect(0.0, 0.0, 100.0, 100.0), 0, 0.0),
    ];
    for (name, r#box, roundness, radius) in rows {
        let mut s = rectangle("r", r#box);
        s.roundness = roundness;
        let got = geometry::corner_radius(&s);
        assert!(qcompare(got, radius), "{name}: {got}");
    }
}

#[test]
fn rotated_bounds() {
    let mut s = rectangle("r", rect(0.0, 0.0, 100.0, 50.0));
    s.angle = PI / 2.0;
    let b = element_bounds(&s);
    // About the centre (50, 25): 50 wide, 100 high; half the stroke around.
    assert!(
        (b.left() - 24.0).abs() < 1e-6 && (b.right() - 76.0).abs() < 1e-6,
        "{b:?}"
    );
    assert!(
        (b.top() + 26.0).abs() < 1e-6 && (b.bottom() - 76.0).abs() < 1e-6,
        "{b:?}"
    );
    // Text and pictures: their rotated box.
    let mut t = text_of("t", rect(0.0, 0.0, 100.0, 20.0), "ą");
    t.angle = PI / 2.0;
    let tb = element_bounds(&t);
    assert!(
        (tb.left() - 40.0).abs() < 1e-6 && (tb.top() + 40.0).abs() < 1e-6,
        "{tb:?}"
    );
    assert!(
        (tb.width() - 20.0).abs() < 1e-6 && (tb.height() - 100.0).abs() < 1e-6,
        "{tb:?}"
    );
}

#[test]
fn arrowheads() {
    let rows = [
        ("long arrow", 100.0, 25.0, 20.0),
        ("short arrow: half its length, wider", 10.0, 5.0, 30.0),
    ];
    for (name, length, size, degrees) in rows {
        let s = line_of(ElementType::Arrow, "a", &[(0.0, 0.0), (length, 0.0)]);
        let shape = shape(&s);
        assert_eq!(shape.heads.len(), 1, "{name}");
        assert!(!shape.head_filled[0], "{name}");
        let h = &shape.heads[0];
        assert_eq!(h.len(), 3, "{name}");
        assert_eq!(op_a(&h[1]), pt(length, 0.0), "{name}"); // the tip at the end
        for wing in [op_a(&h[0]), op_a(&h[2])] {
            assert!(
                ((wing.x - length).hypot(wing.y) - size).abs() < 1e-6,
                "{name}"
            );
            let angle = wing.y.abs().atan2(length - wing.x) * 180.0 / PI;
            assert!((angle - degrees).abs() < 1e-6, "{name}: {angle}");
        }
        assert!(op_a(&h[0]).y * op_a(&h[2]).y < 0.0, "{name}"); // one wing either side
        // Bounds hold the head.
        assert!(
            shape.bounds.contains(op_a(&h[0])) && shape.bounds.contains(op_a(&h[2])),
            "{name}"
        );
    }
}

#[test]
fn other_arrowheads() {
    let rows = [
        ("triangle", Arrowhead::Triangle, 4, true),
        ("triangle outline", Arrowhead::TriangleOutline, 4, false),
        ("bar", Arrowhead::Bar, 2, false),
        ("diamond", Arrowhead::Diamond, 5, true),
        ("circle", Arrowhead::Circle, 6, true),
        ("dot", Arrowhead::Dot, 6, true),
        ("circle outline", Arrowhead::CircleOutline, 6, false),
        ("unknown: an arrow", Arrowhead::Other, 3, false),
    ];
    for (name, head, ops, filled) in rows {
        let (p, full) = arrowhead(head, pt(100.0, 0.0), pt(0.0, 0.0), 2.0);
        assert_eq!(p.len(), ops, "{name}");
        assert_eq!(full, filled, "{name}");
        // No length: none.
        assert!(
            arrowhead(head, pt(5.0, 5.0), pt(5.0, 5.0), 2.0)
                .0
                .is_empty(),
            "{name}"
        );
    }
}

#[test]
fn hatching() {
    let rows = [
        (
            "square, hachure",
            ElementType::Rectangle,
            FillStyle::Hachure,
            17,
            19,
        ),
        (
            "square, cross-hatch",
            ElementType::Rectangle,
            FillStyle::CrossHatch,
            34,
            38,
        ),
        (
            "square, zigzag (as hachure)",
            ElementType::Rectangle,
            FillStyle::Zigzag,
            17,
            19,
        ),
        (
            "square, solid",
            ElementType::Rectangle,
            FillStyle::Solid,
            0,
            0,
        ),
        ("diamond", ElementType::Diamond, FillStyle::Hachure, 8, 19),
        ("ellipse", ElementType::Ellipse, FillStyle::Hachure, 10, 19),
    ];
    for (name, t, style, min_lines, max_lines) in rows {
        let mut s = shape_of(t, "s", rect(0.0, 0.0, 100.0, 100.0));
        s.fill = "#ffc9c9".into();
        s.fill_style = style;
        let shape = shape(&s);
        let n = shape.hatch.len();
        assert!(n >= min_lines && n <= max_lines, "{name}: {n}");
        assert!(qcompare(shape.hatch_width, 1.0), "{name}");
        assert_eq!(shape.area.is_empty(), style != FillStyle::Solid, "{name}");
        for l in &shape.hatch {
            for p in [l.p1, l.p2] {
                if t == ElementType::Rectangle {
                    // On the border.
                    let on_border = p.x.abs() < 1e-6
                        || (p.x - 100.0).abs() < 1e-6
                        || p.y.abs() < 1e-6
                        || (p.y - 100.0).abs() < 1e-6;
                    assert!(on_border, "{name}: {},{}", p.x, p.y);
                } else if t == ElementType::Ellipse {
                    let r = (p.x - 50.0).hypot(p.y - 50.0);
                    assert!((r - 50.0).abs() < 1e-6, "{name}");
                } else {
                    assert!(
                        ((p.x - 50.0).abs() + (p.y - 50.0).abs() - 50.0).abs() < 1e-6,
                        "{name}"
                    );
                }
            }
        }
    }
}

#[test]
fn hatching_is_bounded() {
    // A small file of huge hatched shapes never turns into millions of lines: at most
    // MaxHatchLines an element (further apart), and bounds and hit tests make none.
    let rows = [
        (
            "huge cross-hatch, hair-thin",
            ElementType::Rectangle,
            FillStyle::CrossHatch,
            55000.0,
            0.05,
        ),
        (
            "huge hachure ellipse",
            ElementType::Ellipse,
            FillStyle::Hachure,
            1e6,
            1.0,
        ),
        (
            "huge diamond",
            ElementType::Diamond,
            FillStyle::Zigzag,
            2e5,
            0.5,
        ),
        (
            "concave polygon",
            ElementType::Line,
            FillStyle::CrossHatch,
            50000.0,
            1.0,
        ),
    ];
    for (name, t, style, side, width) in rows {
        let mut s = if t == ElementType::Line {
            // A comb: 2000 teeth, each scan line cut in many pieces.
            let mut points = Vec::new();
            for i in 0..2000 {
                let i = f64::from(i);
                points.push((i * side / 2000.0, 0.0));
                points.push(((i + 0.5) * side / 2000.0, side));
            }
            points.push((side, -10.0));
            points.push((0.0, -10.0));
            let mut s = line_of(ElementType::Line, "grzebień", &points);
            s.polygon = true;
            s
        } else {
            shape_of(t, "wielki", rect(-side / 2.0, -side / 2.0, side, side))
        };
        s.width = width;
        s.fill = "#ffc9c9".into();
        s.fill_style = style;
        let shape = shape(&s);
        let n = shape.hatch.len();
        assert!(n <= MAX_HATCH_LINES, "{name}: {n}");
        assert!(n >= MAX_HATCH_LINES / 4, "{name}: {n}");
        assert!(shape.area.is_empty(), "{name}");
        // A smaller share: fewer lines; none: drawn solid.
        assert!(element_shape(&s, true, 100).hatch.len() <= 100, "{name}");
        let solid = element_shape(&s, true, 0);
        assert!(solid.hatch.is_empty(), "{name}");
        assert!(!solid.area.is_empty(), "{name}");
        assert_eq!(solid.bounds, shape.bounds, "{name}");
        assert_eq!(element_bounds(&s), shape.bounds, "{name}");
        // Hit tests without hatching: an outline edge hits, the far outside does not.
        assert!(
            !geometry::hit_test(&s, pt(4.0 * side, 4.0 * side), 1.0),
            "{name}"
        );
    }
}

#[test]
fn svg_hatching_is_bounded() {
    // 110 hatched squares wanting MaxHatchLines each: the SVG has DrawingHatchLines in all, the
    // squares beyond them filled solid.
    let mut d = Drawing::default();
    for i in 0..110 {
        let mut s = rectangle(&format!("k{i}"), rect(0.0, 0.0, 50000.0, 50000.0));
        s.width = 0.05;
        s.fill = "#ffc9c9".into();
        s.fill_style = FillStyle::CrossHatch;
        d.strokes.push(s);
    }
    d.theme = PaperTheme::Light;
    let svg = svg_of(&d);
    let (mut hatched, mut segments) = (0usize, 0usize);
    let mut at = index_of(&svg, b"<path d=\"", 0);
    while let Some(start) = at {
        let end = index_of(&svg, b"/>", start).unwrap_or(svg.len());
        let path = &svg[start..end];
        if has(path, "stroke=\"#ffc9c9\"") {
            hatched += 1;
            segments += path.iter().filter(|&&c| c == b'M').count();
        }
        at = index_of(&svg, b"<path d=\"", start + 1);
    }
    let solid = count(&svg, "fill=\"#ffc9c9\"");
    assert!(
        hatched >= 100 && hatched + solid == 110 && solid >= 5,
        "{hatched} hatched, {solid} solid"
    );
    assert!(segments <= DRAWING_HATCH_LINES, "{segments}");
    assert!(svg.len() < 16 * 1024 * 1024);
    assert!(well_formed(&svg));
}

#[test]
fn ellipse_within_its_box() {
    let s = shape_of(ElementType::Ellipse, "e", rect(10.0, 20.0, 160.0, 60.0));
    let inside = rect(10.0, 20.0, 160.0, 60.0).adjusted(-0.01, -0.01, 0.01, 0.01);
    for line in flatten(&shape(&s).outline, 0.1) {
        for p in line {
            assert!(inside.contains(p), "{p:?}");
        }
    }
}

#[test]
fn text_lines_are_font_independent() {
    let mut t = text_of("t", rect(10.0, 20.0, 100.0, 46.0), "Ąę\r\nżółw");
    t.line_height = 1.15;
    t.text_align = TextAlign::Center;
    let lines = text_lines(&t);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].text, "Ąę");
    assert_eq!(lines[1].text, "żółw");
    assert!((lines[0].baseline.y - (20.0 + 0.5 * 23.0 + 7.0)).abs() < 1e-9);
    assert!((lines[1].baseline.y - lines[0].baseline.y - 23.0).abs() < 1e-9);
    assert!(qcompare(lines[0].baseline.x, 60.0));
}

#[test]
fn hit_test() {
    let rows = [
        (
            "unfilled rectangle: inside",
            "rect",
            pt(50.0, 50.0),
            8.0,
            false,
        ),
        (
            "unfilled rectangle: on its edge",
            "rect",
            pt(100.0, 50.0),
            8.0,
            true,
        ),
        (
            "unfilled rectangle: 5 px off",
            "rect",
            pt(105.0, 50.0),
            8.0,
            true,
        ),
        (
            "unfilled rectangle: far",
            "rect",
            pt(120.0, 50.0),
            8.0,
            false,
        ),
        (
            "filled rectangle: inside",
            "filled",
            pt(50.0, 50.0),
            8.0,
            true,
        ),
        (
            "filled ellipse: its box's corner",
            "ellipse",
            pt(3.0, 3.0),
            2.0,
            false,
        ),
        (
            "filled ellipse: inside",
            "ellipse",
            pt(50.0, 50.0),
            2.0,
            true,
        ),
        (
            "rotated text: in its turned box",
            "text",
            pt(50.0, 50.0),
            0.0,
            true,
        ),
        (
            "rotated text: where it was",
            "text",
            pt(90.0, 10.0),
            0.0,
            false,
        ),
        ("arrow: near its head", "arrow", pt(90.0, 4.5), 2.0, true),
        ("line: as far", "line", pt(90.0, 4.5), 2.0, false),
        ("freehand line", "stroke", pt(45.0, 3.0), 2.0, true),
        ("freehand line: far", "stroke", pt(45.0, 30.0), 2.0, false),
        ("picture", "image", pt(20.0, 20.0), 0.0, true),
        ("locked", "locked", pt(50.0, 50.0), 8.0, false),
    ];
    for (name, what, at, tolerance, hit) in rows {
        let s = match what {
            "rect" | "filled" | "locked" => {
                let mut s = rectangle("r", rect(0.0, 0.0, 100.0, 100.0));
                if what != "rect" {
                    s.fill = "#ffec99".into();
                }
                s.locked = what == "locked";
                s
            }
            "ellipse" => {
                let mut s = shape_of(ElementType::Ellipse, "e", rect(0.0, 0.0, 100.0, 100.0));
                s.fill = "#ffec99".into();
                s
            }
            "text" => {
                let mut s = text_of("t", rect(0.0, 0.0, 100.0, 20.0), "Zażółć");
                s.angle = PI / 2.0;
                s
            }
            "arrow" | "line" => line_of(
                if what == "arrow" {
                    ElementType::Arrow
                } else {
                    ElementType::Line
                },
                "a",
                &[(0.0, 0.0), (100.0, 0.0)],
            ),
            "stroke" => freehand("f", 0.0, 0.0, 10, 10.0),
            "image" => shape_of(ElementType::Image, "i", rect(0.0, 0.0, 40.0, 40.0)),
            _ => Element::default(),
        };
        assert_eq!(geometry::hit_test(&s, at, tolerance), hit, "{name}");
    }
}

#[test]
fn eraser_touches() {
    let r = rectangle("r", rect(0.0, 0.0, 100.0, 100.0));
    assert!(touches_segment(&r, pt(-20.0, 50.0), pt(20.0, 50.0), 2.0)); // across its edge
    assert!(!touches_segment(&r, pt(30.0, 50.0), pt(70.0, 50.0), 2.0)); // inside, unfilled
    let mut filled = r.clone();
    filled.fill = "#a5d8ff".into();
    assert!(touches_segment(
        &filled,
        pt(30.0, 50.0),
        pt(70.0, 50.0),
        2.0
    ));
    let mut locked = filled.clone();
    locked.locked = true;
    assert!(!touches_segment(
        &locked,
        pt(-20.0, 50.0),
        pt(20.0, 50.0),
        2.0
    ));
    let t = text_of("t", rect(0.0, 0.0, 100.0, 20.0), "Ćma");
    assert!(touches_segment(&t, pt(50.0, -10.0), pt(50.0, 30.0), 1.0));
    assert!(!touches_segment(&t, pt(150.0, -10.0), pt(150.0, 30.0), 1.0));
}

#[test]
fn lasso_selects() {
    let points = |list: &[(f64, f64)]| list.iter().map(|&(x, y)| pt(x, y)).collect::<Vec<_>>();
    let square = points(&[(-20.0, -30.0), (160.0, -30.0), (160.0, 40.0), (-20.0, 40.0)]);
    let rows: Vec<(&str, Vec<Point>, Vec<&str>)> = vec![
        ("around two of three", square, vec!["a", "b"]),
        (
            "half of the long one: taken",
            points(&[(345.0, -10.0), (399.0, -10.0), (399.0, 10.0), (345.0, 10.0)]),
            vec!["d"],
        ),
        (
            "40 % of it: not",
            points(&[(355.0, -10.0), (399.0, -10.0), (399.0, 10.0), (355.0, 10.0)]),
            vec![],
        ),
        // A bow-tie (self-intersecting, even-odd): its left wing holds "e", its top gap not "f".
        (
            "self-intersecting",
            points(&[(0.0, 100.0), (100.0, 200.0), (100.0, 100.0), (0.0, 200.0)]),
            vec!["e"],
        ),
        (
            "two points: nothing",
            points(&[(-1000.0, -1000.0), (1000.0, 1000.0)]),
            vec![],
        ),
    ];
    // d: x 400 … 310 (10 points); "e" in the bow-tie's left wing, "f" in its top gap.
    let mut all = vec![
        freehand("a", 0.0, 0.0, 5, 10.0),
        freehand("b", 100.0, 0.0, 5, 10.0),
        freehand("c", 300.0, 0.0, 5, 10.0),
        freehand("d", 400.0, 0.0, 10, -10.0),
        shape_of(ElementType::Rectangle, "e", rect(5.0, 140.0, 20.0, 20.0)),
        shape_of(ElementType::Rectangle, "f", rect(40.0, 105.0, 20.0, 20.0)),
    ];
    let mut locked = shape_of(ElementType::Rectangle, "g", rect(0.0, 0.0, 10.0, 10.0));
    locked.locked = true;
    all.push(locked);
    for (name, lasso, selected) in rows {
        let got: Vec<&str> = all
            .iter()
            .filter(|s| geometry::lasso_selects(s, &lasso))
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(got, selected, "{name}");
    }
}

#[test]
fn move_follows_labels_and_arrows() {
    // R (with label L) — A1 → D; A2 → D; A3 an elbow arrow from R.
    let mut r = rectangle("R", rect(0.0, 0.0, 100.0, 50.0));
    r.bound_ids = strs(&["L", "A1", "A3"]);
    let mut l = text_of("L", rect(20.0, 15.0, 60.0, 20.0), "Ala");
    l.container_id = "R".into();
    let mut a1 = line_of(ElementType::Arrow, "A1", &[(100.0, 25.0), (200.0, 25.0)]);
    a1.start_bound = "R".into();
    a1.end_bound = "D".into();
    let mut dia = shape_of(ElementType::Diamond, "D", rect(200.0, 0.0, 60.0, 50.0));
    dia.bound_ids = strs(&["A1", "A2"]);
    let mut a2 = line_of(ElementType::Arrow, "A2", &[(100.0, 100.0), (230.0, 50.0)]);
    a2.end_bound = "D".into();
    let mut a3 = line_of(
        ElementType::Arrow,
        "A3",
        &[(50.0, 50.0), (50.0, 80.0), (150.0, 80.0)],
    );
    a3.elbowed = true;
    a3.start_bound = "R".into();
    let d = Drawing {
        strokes: vec![r, l, a1, dia, a2, a3],
        ..Drawing::default()
    };
    let stamp = test_stamp();
    let mut one = d.clone();
    let closure = selection_closure(&one, &strs(&["R"]));
    assert_eq!(closure, strs(&["R", "L"]));
    let closure: HashSet<String> = closure.into_iter().collect();
    move_elements(&mut one, &closure, pt(10.0, 5.0), &stamp);
    assert_eq!(find(&one, "R").r#box, rect(10.0, 5.0, 100.0, 50.0));
    assert_eq!(find(&one, "L").r#box, rect(30.0, 20.0, 60.0, 20.0));
    // One end bound to what moved: that end moves.
    assert_eq!(find(&one, "A1").points[0], sp(110.0, 30.0, 0.5));
    assert_eq!(find(&one, "A1").points.last(), Some(&sp(200.0, 25.0, 0.5)));
    assert_eq!(find(&one, "A1").version, 2);
    assert_eq!(find(&one, "A2").version, 1); // not bound to what moved
    // The elbow arrow keeps its right angles.
    let e = &find(&one, "A3").points;
    assert_eq!(e[0], sp(60.0, 55.0, 0.5));
    assert_eq!(e[1], sp(60.0, 80.0, 0.5));
    assert_eq!(e[2], sp(150.0, 80.0, 0.5));
    // Both ends bound to what moved: the arrow moves.
    let mut both = d.clone();
    move_elements(&mut both, &set(&["R", "L", "D"]), pt(-10.0, 10.0), &stamp);
    assert_eq!(find(&both, "A1").points[0], sp(90.0, 35.0, 0.5));
    assert_eq!(find(&both, "A1").points.last(), Some(&sp(190.0, 35.0, 0.5)));
    // Nothing leaves the paper's limit.
    let mut far = d.clone();
    move_elements(&mut far, &set(&["D"]), pt(5e6, 0.0), &stamp);
    assert!(qcompare(find(&far, "D").r#box.right(), COORDINATE_LIMIT));
    // Locked elements stay.
    let mut locked = d.clone();
    locked.strokes[3].locked = true;
    move_elements(&mut locked, &set(&["D"]), pt(5.0, 5.0), &stamp);
    assert_eq!(find(&locked, "D").r#box, rect(200.0, 0.0, 60.0, 50.0));
}

#[test]
fn duplicate_with_group_and_label() {
    let mut r = rectangle("R", rect(0.0, 0.0, 100.0, 50.0));
    r.bound_ids = strs(&["L", "A"]);
    r.group_ids = strs(&["G"]);
    let mut l = text_of("L", rect(20.0, 15.0, 60.0, 20.0), "Źrebak");
    l.container_id = "R".into();
    let mut e = shape_of(ElementType::Ellipse, "E", rect(120.0, 0.0, 50.0, 50.0));
    e.group_ids = strs(&["G"]);
    let mut a = line_of(ElementType::Arrow, "A", &[(100.0, 25.0), (300.0, 25.0)]);
    a.start_bound = "R".into();
    let top = freehand("T", 0.0, 200.0, 4, 10.0);
    let mut d = Drawing {
        strokes: vec![r.clone(), l, e, a, top],
        ..Drawing::default()
    };
    let closure = selection_closure(&d, &strs(&["E"]));
    assert_eq!(closure, strs(&["R", "L", "E"])); // the whole group, the label
    let copies = duplicate_elements(&mut d, &closure, pt(10.0, 10.0), &test_stamp());
    assert_eq!(copies.len(), 3);
    let mut expected = strs(&["R", "L", "E"]);
    expected.extend(copies.iter().cloned());
    expected.extend(strs(&["A", "T"]));
    assert_eq!(ids(&d), expected);
    let rc = find(&d, &copies[0]);
    let lc = find(&d, &copies[1]);
    let ec = find(&d, &copies[2]);
    assert_eq!(rc.r#box, rect(10.0, 10.0, 100.0, 50.0));
    assert_eq!(lc.container_id, rc.id);
    assert_eq!(rc.bound_ids, vec![lc.id.clone()]); // the arrow was not copied
    assert_eq!(rc.group_ids, ec.group_ids);
    assert_ne!(rc.group_ids[0], "G");
    assert_eq!(rc.version, 1);
    assert_ne!(rc.seed, r.seed);
    // Written as new elements (never the original's JSON).
    let back = parse_scene(&scene_json(&d)).expect("read back");
    assert_eq!(ids(&back), ids(&d));
    assert_eq!(find(&back, &lc.id).container_id, rc.id);
}

#[test]
fn delete_a_container() {
    let mut r = rectangle("R", rect(0.0, 0.0, 100.0, 50.0));
    r.bound_ids = strs(&["L", "A"]);
    let mut l = text_of("L", rect(20.0, 15.0, 60.0, 20.0), "Ala");
    l.container_id = "R".into();
    let mut a = line_of(ElementType::Arrow, "A", &[(100.0, 25.0), (300.0, 25.0)]);
    a.start_bound = "R".into();
    let d = Drawing {
        strokes: vec![r, l, a],
        ..Drawing::default()
    };
    let mut gone = d.clone();
    delete_elements(&mut gone, &set(&["R"]), &test_stamp());
    assert_eq!(ids(&gone), strs(&["A"]));
    assert_eq!(gone.strokes[0].start_bound, "");
    assert_eq!(gone.strokes[0].version, 2);
    assert!(
        element_json(&gone.strokes[0], None)
            .value("startBinding")
            .is_null()
    );
    // A label alone: its shape forgets it.
    let mut label = d.clone();
    delete_elements(&mut label, &set(&["L"]), &test_stamp());
    assert_eq!(ids(&label), strs(&["R", "A"]));
    assert_eq!(label.strokes[0].bound_ids, strs(&["A"]));
}

#[test]
fn recolour_skips_locked() {
    let mut d = Drawing {
        strokes: vec![
            rectangle("a", rect(0.0, 0.0, 10.0, 10.0)),
            rectangle("b", rect(20.0, 0.0, 10.0, 10.0)),
            freehand("h", 0.0, 40.0, 3, 10.0),
        ],
        ..Drawing::default()
    };
    d.strokes[1].locked = true;
    d.strokes[2].tool = Tool::Highlighter;
    d.strokes[2].opacity = 40;
    recolor_elements(&mut d, &set(&["a", "b", "h"]), "#e03131", &test_stamp());
    assert_eq!(d.strokes[0].color, "#e03131");
    assert_eq!(d.strokes[1].color, "#1f2430");
    assert_eq!(d.strokes[1].version, 1);
    // A highlighter stays one.
    assert_eq!(d.strokes[2].color, "#e03131");
    assert_eq!(d.strokes[2].tool, Tool::Highlighter);
    assert_eq!(d.strokes[2].opacity, 40);
}

#[test]
fn reorder() {
    // B a locked backdrop; L the label of R; g1 and g2 a group.
    let rows: [(&str, &[&str], Reorder, &[&str]); 7] = [
        (
            "to the front",
            &["R"],
            Reorder::ToFront,
            &["B", "x", "y", "g1", "g2", "z", "R", "L"],
        ),
        (
            "to the back: above the backdrop",
            &["R"],
            Reorder::ToBack,
            &["B", "R", "L", "x", "y", "g1", "g2", "z"],
        ),
        (
            "forward: over one",
            &["R"],
            Reorder::Forward,
            &["B", "x", "y", "R", "L", "g1", "g2", "z"],
        ),
        (
            "forward over a group",
            &["y"],
            Reorder::Forward,
            &["B", "x", "R", "L", "g1", "g2", "y", "z"],
        ),
        (
            "a group backward",
            &["g1", "g2"],
            Reorder::Backward,
            &["B", "x", "R", "L", "g1", "g2", "y", "z"],
        ),
        (
            "backward at the bottom: nothing",
            &["x"],
            Reorder::Backward,
            &["B", "x", "R", "L", "y", "g1", "g2", "z"],
        ),
        (
            "the backdrop stays",
            &["B"],
            Reorder::ToFront,
            &["B", "x", "R", "L", "y", "g1", "g2", "z"],
        ),
    ];
    for (name, selected, how, order) in rows {
        let mut b = rectangle("B", rect(0.0, 0.0, 500.0, 500.0));
        b.locked = true;
        let mut r = rectangle("R", rect(0.0, 0.0, 100.0, 50.0));
        r.bound_ids = strs(&["L"]);
        let mut l = text_of("L", rect(20.0, 15.0, 60.0, 20.0), "Ala");
        l.container_id = "R".into();
        let mut g1 = rectangle("g1", rect(0.0, 100.0, 10.0, 10.0));
        g1.group_ids = strs(&["G"]);
        let mut g2 = rectangle("g2", rect(20.0, 100.0, 10.0, 10.0));
        g2.group_ids = strs(&["G"]);
        let mut d = Drawing {
            strokes: vec![
                b,
                freehand("x", 0.0, 0.0, 3, 10.0),
                r,
                l,
                freehand("y", 0.0, 0.0, 3, 10.0),
                g1,
                g2,
                freehand("z", 0.0, 0.0, 3, 10.0),
            ],
            ..Drawing::default()
        };
        let before = ids(&d);
        reorder_elements(&mut d, &set(selected), how, &test_stamp());
        let order = strs(order);
        assert_eq!(ids(&d), order, "{name}");
        // Moved elements stamped; nothing else.
        for s in &d.strokes {
            let moved = before != order && selected.contains(&s.id.as_str()) && !s.locked;
            assert_eq!(s.version, if moved { 2 } else { 1 }, "{name}: {}", s.id);
        }
    }
}

#[test]
fn new_shapes() {
    let rows = [
        (
            "rectangle",
            ElementType::Rectangle,
            pt(50.0, 30.0),
            false,
            rect(10.0, 10.0, 40.0, 20.0),
            pt(0.0, 0.0),
        ),
        (
            "Shift: a square",
            ElementType::Rectangle,
            pt(50.0, 30.0),
            true,
            rect(10.0, 10.0, 40.0, 40.0),
            pt(0.0, 0.0),
        ),
        (
            "Shift: a square up and left",
            ElementType::Ellipse,
            pt(-20.0, 30.0),
            true,
            rect(-20.0, 10.0, 30.0, 30.0),
            pt(0.0, 0.0),
        ),
        (
            "diamond dragged back",
            ElementType::Diamond,
            pt(0.0, 0.0),
            false,
            rect(0.0, 0.0, 10.0, 10.0),
            pt(0.0, 0.0),
        ),
        (
            "line",
            ElementType::Line,
            pt(110.0, 20.0),
            false,
            Rect::default(),
            pt(110.0, 20.0),
        ),
        (
            "Shift: a level line",
            ElementType::Line,
            pt(110.0, 20.0),
            true,
            Rect::default(),
            pt(110.5, 10.0),
        ),
        (
            "Shift: an arrow at 45°",
            ElementType::Arrow,
            pt(60.0, 62.0),
            true,
            Rect::default(),
            pt(61.01, 61.01),
        ),
    ];
    for (name, t, to, constrain, r#box, end) in rows {
        let s = new_shape(
            t,
            pt(10.0, 10.0),
            to,
            constrain,
            &ShapeStyle {
                color: "#e03131".into(),
                width: 4.0,
                rounded: true,
            },
            &test_stamp(),
        );
        assert_eq!(s.r#type, t, "{name}");
        assert_eq!(s.color, "#e03131", "{name}");
        assert!(qcompare(s.width, 4.0), "{name}");
        assert_eq!(s.roughness, 0, "{name}");
        assert_eq!(s.id, "n1", "{name}");
        if is_linear(s.r#type) {
            assert_eq!(s.points.len(), 2, "{name}");
            assert_eq!(s.points[0], sp(10.0, 10.0, 0.5), "{name}");
            let last = s.points[1];
            assert!(
                (last.x - end.x).abs() < 0.01 && (last.y - end.y).abs() < 0.01,
                "{name}: {},{}",
                last.x,
                last.y
            );
            let head = if s.r#type == ElementType::Arrow {
                Arrowhead::Arrow
            } else {
                Arrowhead::None
            };
            assert_eq!(s.end_arrowhead, head, "{name}");
        } else {
            assert_eq!(s.r#box, r#box, "{name}");
            let roundness = if s.r#type == ElementType::Rectangle {
                3
            } else {
                0
            };
            assert_eq!(s.roundness, roundness, "{name}");
        }
    }
}

#[test]
fn text_edits() {
    let m = fake_metrics();
    let stamp = test_stamp();
    let mut d = Drawing::default();
    // A new text: measured.
    let t = new_text(
        pt(10.0, 10.0),
        "Zażółć gęślą jaźń 🙂\nDruga",
        &TextStyle {
            color: "#2f6fdd".into(),
            font_size: 20.0,
            font_family: 2,
        },
        &m,
        &stamp,
    );
    assert_eq!(t.r#box.top_left(), pt(10.0, 10.0));
    assert!(
        (t.r#box.width() - 0.55 * 20.0 * utf16_len("Zażółć gęślą jaźń 🙂") as f64).abs() < 0.01
    );
    assert!((t.r#box.height() - 2.0 * 20.0 * 1.15).abs() < 0.01);
    d.strokes = vec![t.clone()];
    // Edited: measured again.
    set_text(&mut d, &t.id, "Ąę", &m, &stamp);
    assert_eq!(d.strokes[0].text, "Ąę");
    assert!((d.strokes[0].r#box.width() - 22.0).abs() < 0.01);
    assert_eq!(d.strokes[0].version, 2);
    // Emptied: gone.
    set_text(&mut d, &t.id, "  \n ", &m, &stamp);
    assert!(d.strokes.is_empty());
    // A label: wrapped to its shape (60 units inside), centred; the shape grows to hold it.
    d.strokes = vec![rectangle("R", rect(0.0, 0.0, 70.0, 50.0))];
    let label = add_label(
        &mut d,
        "R",
        "Zażółć gęślą jaźń",
        &TextStyle::default(),
        &m,
        &stamp,
    );
    assert!(!label.is_empty());
    assert_eq!(ids(&d), vec!["R".to_owned(), label.clone()]);
    let l = &d.strokes[1];
    let r = &d.strokes[0];
    assert_eq!(r.bound_ids, vec![label.clone()]);
    assert_eq!(l.container_id, "R");
    assert_eq!(l.original_text, "Zażółć gęślą jaźń");
    let lines: Vec<&str> = l.text.split('\n').collect();
    assert!(lines.len() >= 3, "{}", l.text);
    for line in &lines {
        assert!(fake_width(line, 20.0) <= 60.0 + 1e-9, "{line}");
    }
    assert_eq!(l.text.replace(['\n', ' '], ""), "Zażółćgęśląjaźń");
    assert!((l.r#box.center().x - r.r#box.center().x).abs() < 0.01);
    assert!((l.r#box.center().y - r.r#box.center().y).abs() < 0.01);
    assert!(r.r#box.height() >= l.r#box.height() + 2.0 * LABEL_PADDING - 0.01);
    assert_eq!(l.text_align, TextAlign::Center);
    // No label on a picture, none of nothing.
    assert!(add_label(&mut d, &label, "x", &TextStyle::default(), &m, &stamp).is_empty());
    assert!(add_label(&mut d, "R", "", &TextStyle::default(), &m, &stamp).is_empty());
}

#[test]
fn unchanged_text_is_no_edit() {
    // Closing the editor on a text as it is changes nothing: no stamp, no wrapping in Brulion's
    // fonts (docs/SYNTAX.md: Brulion never re-wraps text it did not edit).
    let rows = [
        ("Excalidraw's free text", "free"),
        ("a text wrapped at its box", "fixed"),
        ("a label Excalidraw wrapped", "label"),
        ("a label without originalText", "bare label"),
        ("an arrow's label", "arrow"),
        ("CRLF lines", "crlf"),
    ];
    for (name, kind) in rows {
        let mut d = Drawing::default();
        let mut t = text_of("T", rect(10.0, 10.0, 123.45, 25.0), "Zażółć gęślą jaźń");
        t.font_family = 5;
        t.version = 3;
        match kind {
            "fixed" => {
                t.auto_resize = false;
                t.text = "Zażółć\ngęślą jaźń".into();
            }
            "label" | "bare label" => {
                let mut r = rectangle("R", rect(0.0, 0.0, 80.0, 40.0));
                r.bound_ids = strs(&["T"]);
                t.container_id = "R".into();
                t.text = "Zażółć\ngęślą\njaźń".into(); // (Virgil's metrics: not Brulion's)
                if kind == "bare label" {
                    t.original_text.clear();
                }
                d.strokes.push(r);
            }
            "arrow" => {
                let mut a = line_of(ElementType::Arrow, "A", &[(0.0, 0.0), (300.0, 0.0)]);
                a.bound_ids = strs(&["T"]);
                t.container_id = "A".into();
                t.text = "Zażółć gęślą\njaźń".into();
                d.strokes.push(a);
            }
            "crlf" => {
                t.text = "Zażółć\r\ngęślą".into();
                t.original_text = t.text.clone();
            }
            _ => {}
        }
        d.strokes.push(t.clone());
        let before = d.clone();
        let shown = editable_text(&t);
        assert!(!shown.is_empty(), "{name}");
        set_text(
            &mut d,
            "T",
            &shown.replace('\r', ""),
            &fake_metrics(),
            &test_stamp(),
        );
        assert!(same_elements(&d.strokes, &before.strokes), "{name}");
        assert_eq!(find(&d, "T").text, t.text, "{name}");
        assert_eq!(find(&d, "T").r#box, t.r#box, "{name}");
        assert_eq!(find(&d, "T").version_nonce, t.version_nonce, "{name}");
        assert!(
            diff_elements(&before.strokes, &d.strokes).is_empty(),
            "{name}"
        );
        // Changed: written in Brulion's measure, stamped.
        set_text(
            &mut d,
            "T",
            &format!("{shown} ąę"),
            &fake_metrics(),
            &test_stamp(),
        );
        assert_eq!(find(&d, "T").version, 4, "{name}");
        assert_eq!(
            find(&d, "T").original_text,
            format!("{} ąę", shown.replace('\r', "")),
            "{name}"
        );
    }
}

#[test]
fn locked_shapes_keep_their_labels() {
    // A locked rectangle (a backdrop) with a label of its own, not locked itself: the label is
    // as locked as its shape.
    let mut r = rectangle("R", rect(0.0, 0.0, 100.0, 50.0));
    r.locked = true;
    r.bound_ids = strs(&["L"]);
    let mut l = text_of("L", rect(20.0, 15.0, 60.0, 20.0), "Tło");
    l.container_id = "R".into();
    let mut d = Drawing {
        strokes: vec![r, l, rectangle("S", rect(0.0, 100.0, 50.0, 50.0))],
        ..Drawing::default()
    };
    assert!(is_locked(&d, &d.strokes[0]));
    assert!(is_locked(&d, &d.strokes[1]));
    assert!(!is_locked(&d, &d.strokes[2]));
    let stamp = test_stamp();
    let before = d.clone();
    let label = set(&["L"]);
    delete_elements(&mut d, &label, &stamp);
    move_elements(&mut d, &label, pt(10.0, 10.0), &stamp);
    recolor_elements(&mut d, &label, "#e03131", &stamp);
    reorder_elements(&mut d, &label, Reorder::ToFront, &stamp);
    set_text(
        &mut d,
        "L",
        "Zmieniony napis, dłuższy niż ramka",
        &fake_metrics(),
        &stamp,
    );
    assert!(duplicate_elements(&mut d, &strs(&["L"]), pt(10.0, 10.0), &stamp).is_empty());
    assert!(
        add_label(
            &mut d,
            "R",
            "Drugi",
            &TextStyle::default(),
            &fake_metrics(),
            &stamp
        )
        .is_empty()
    );
    assert!(selection_closure(&d, &strs(&["L"])).is_empty());
    assert!(same_elements(&d.strokes, &before.strokes));
    assert_eq!(d.strokes[0].version, 1);
    assert_eq!(d.strokes[1].color, before.strokes[1].color);
    // The backdrop with its label stays at the bottom.
    reorder_elements(&mut d, &set(&["S"]), Reorder::ToBack, &stamp);
    assert_eq!(ids(&d), strs(&["R", "L", "S"]));
    // Unlocked: it is an ordinary label again.
    d.strokes[0].locked = false;
    delete_elements(&mut d, &label, &stamp);
    assert_eq!(ids(&d), strs(&["R", "S"]));
}

#[test]
fn labels_wrap_inside_their_shape() {
    // Excalidraw's getBoundTextMaxWidth (BOUND_TEXT_PADDING 5).
    let rows = [
        (
            "rectangle",
            ElementType::Rectangle,
            rect(0.0, 0.0, 100.0, 100.0),
            90.0,
        ),
        (
            "ellipse",
            ElementType::Ellipse,
            rect(0.0, 0.0, 100.0, 100.0),
            61.0,
        ), // round(50√2) − 10
        (
            "diamond",
            ElementType::Diamond,
            rect(0.0, 0.0, 100.0, 100.0),
            40.0,
        ),
        (
            "wide ellipse",
            ElementType::Ellipse,
            rect(10.0, 20.0, 300.0, 60.0),
            202.0,
        ),
        (
            "tiny diamond",
            ElementType::Diamond,
            rect(0.0, 0.0, 15.0, 15.0),
            -2.0,
        ),
    ];
    for (name, t, r#box, max_width) in rows {
        let m = fake_metrics();
        let mut d = Drawing {
            strokes: vec![shape_of(t, "K", r#box)],
            ..Drawing::default()
        };
        let got = label_max_width(&d.strokes[0]);
        assert!(qcompare(got, max_width), "{name}: {got}");
        let id = add_label(
            &mut d,
            "K",
            "Zażółć gęślą jaźń",
            &TextStyle::default(),
            &m,
            &test_stamp(),
        );
        assert!(!id.is_empty(), "{name}");
        let shape = find(&d, "K");
        let label = find(&d, &id);
        assert_eq!(
            label.text.replace(['\n', ' '], ""),
            "Zażółćgęśląjaźń",
            "{name}"
        );
        // Every line within the inside's width (a shape too small for one letter grows instead).
        let width = max_width.max(label_max_width(shape));
        for line in label.text.split('\n') {
            assert!(fake_width(line, 20.0) <= width + 1e-9, "{name}: {line}");
        }
        assert!(
            label.r#box.width() <= label_max_width(shape) + 1e-9,
            "{name}"
        );
        // The shape holds the text's height as Excalidraw's getBoundTextMaxHeight measures it.
        let h = shape.r#box.height();
        let max_height = match t {
            ElementType::Ellipse => (h / 2.0 * SQRT_2 + 0.5).floor() - 10.0,
            ElementType::Diamond => (h / 2.0 + 0.5).floor() - 10.0,
            _ => h - 10.0,
        };
        assert!(
            label.r#box.height() <= max_height + 1e-9,
            "{name}: {} > {max_height}",
            label.r#box.height()
        );
        assert!(
            (label.r#box.center().x - shape.r#box.center().x).abs() < 0.01,
            "{name}"
        );
        assert!(
            (label.r#box.center().y - shape.r#box.center().y).abs() < 0.01,
            "{name}"
        );
        // (Grown from its top left, as Excalidraw does.)
        assert_eq!(shape.r#box.top_left(), r#box.top_left(), "{name}");
    }
}

#[test]
fn wrapping() {
    // (0.55 × 20 = 11 a character.)
    let rows = [
        ("fits", "Ala ma", 100.0, "Ala ma"),
        ("at a space", "Ala ma kota", 70.0, "Ala ma\nkota"),
        ("a long word", "Źdźbłoźdźbło", 50.0, "Źdźb\nłoźd\nźbło"),
        ("emoji kept whole", "🙂🙂🙂", 30.0, "🙂\n🙂\n🙂"),
        ("its own lines stay", "a\nb", 100.0, "a\nb"),
        ("no width: as it is", "Ala ma kota", 0.0, "Ala ma kota"),
    ];
    for (name, text, width, wrapped) in rows {
        assert_eq!(
            wrap_text(text, width, 2, 20.0, &fake_metrics()),
            wrapped,
            "{name}"
        );
    }
}

#[test]
fn diff_apply() {
    // Random edits: every diff turns before into after and back. (The C++ evaluates the
    // arguments of one call in an order the compiler picks; this takes them left to right, as
    // Clang does.)
    let random = Rc::new(RefCell::new(QRandom::new(20261028)));
    let mut d = shapes_fixture();
    let m = fake_metrics();
    let mut stamp = test_stamp();
    let source = Rc::clone(&random);
    stamp.random = Some(Box::new(move || source.borrow_mut().generate()));
    let bounded = |n: u32| random.borrow_mut().bounded(n);
    let pick = |d: &Drawing| -> String {
        if d.strokes.is_empty() {
            String::new()
        } else {
            d.strokes[bounded(d.strokes.len() as u32) as usize]
                .id
                .clone()
        }
    };
    for step in 0..200 {
        let before = d.strokes.clone();
        match bounded(8) {
            0 => {
                let x = f64::from(bounded(300));
                let y = f64::from(bounded(300));
                d.strokes.push(freehand(&format!("f{step}"), x, y, 4, 10.0));
            }
            1 => {
                let ids: HashSet<String> = [pick(&d)].into();
                delete_elements(&mut d, &ids, &stamp);
            }
            2 => {
                let ids: HashSet<String> = [pick(&d), pick(&d)].into();
                let dx = f64::from(bounded(20) as i32 - 10);
                move_elements(&mut d, &ids, pt(dx, 3.0), &stamp);
            }
            3 => {
                let ids: HashSet<String> = [pick(&d)].into();
                recolor_elements(&mut d, &ids, "#7048e8", &stamp);
            }
            4 => {
                let ids: HashSet<String> = [pick(&d)].into();
                let how = [
                    Reorder::Forward,
                    Reorder::Backward,
                    Reorder::ToFront,
                    Reorder::ToBack,
                ][bounded(4) as usize];
                reorder_elements(&mut d, &ids, how, &stamp);
            }
            5 => {
                let closure = selection_closure(&d, &[pick(&d)]);
                duplicate_elements(&mut d, &closure, pt(10.0, 10.0), &stamp);
            }
            6 => {
                let id = pick(&d);
                if let Some(i) = index_of_element(&d, &id) {
                    if d.strokes[i].r#type == ElementType::Text {
                        let text = if step % 5 != 0 {
                            format!("Nowy ąę {step}")
                        } else {
                            String::new()
                        };
                        set_text(&mut d, &id, &text, &m, &stamp);
                    } else if is_shape(d.strokes[i].r#type) {
                        add_label(&mut d, &id, "Etykieta", &TextStyle::default(), &m, &stamp);
                    }
                }
            }
            _ => {} // nothing changed
        }
        let diff = diff_elements(&before, &d.strokes);
        let mut forward = before.clone();
        apply_diff(&mut forward, &diff, true, None);
        assert!(same_elements(&forward, &d.strokes), "step {step} forward");
        let mut back = d.strokes.clone();
        apply_diff(&mut back, &diff, false, None);
        assert!(same_elements(&back, &before), "step {step} back");
    }
    assert!(diff_elements(&d.strokes, &d.strokes).is_empty());
}

#[test]
fn undo_restamps_versions() {
    // Undo and redo put elements back as a new edit: their versions only go up.
    let stamp = test_stamp();
    let mut d = Drawing {
        strokes: vec![
            freehand("a", 100.0, 0.0, 3, 10.0),
            freehand("b", 100.0, 100.0, 3, 10.0),
        ],
        ..Drawing::default()
    };
    d.strokes[0].version = 1;
    d.strokes[1].version = 5;
    // A move (a: v2), undone (the old place, v3) and redone (the new place, v4).
    let mut before = d.strokes.clone();
    move_elements(&mut d, &set(&["a"]), pt(50.0, 0.0), &stamp);
    assert_eq!(d.strokes[0].version, 2);
    let mv = diff_elements(&before, &d.strokes);
    let mut list = d.strokes.clone();
    let mut later = test_stamp_at(1761600009000);
    later.random = Some(Box::new(|| 4242));
    apply_diff(&mut list, &mv, false, Some(&later));
    assert!(qcompare(list[0].points[0].x, 100.0));
    assert_eq!(list[0].version, 3);
    assert_eq!(list[0].updated, 1761600009000);
    assert_ne!(list[0].version_nonce, d.strokes[0].version_nonce);
    assert_eq!(list[1].version, 5); // untouched
    apply_diff(&mut list, &mv, true, Some(&later));
    assert!(qcompare(list[0].points[0].x, 150.0));
    assert_eq!(list[0].version, 4);
    // A deletion undone: back above the tombstone a save may have written (version + 1).
    before = list.clone();
    d.strokes = list.clone();
    delete_elements(&mut d, &set(&["b"]), &stamp);
    assert_eq!(d.strokes.len(), 1);
    let del = diff_elements(&before, &d.strokes);
    list = d.strokes.clone();
    apply_diff(&mut list, &del, false, Some(&later));
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].id, "b");
    assert_eq!(list[1].version, 7);
    // A new element removed by undo and drawn again by redo: above its first version + 1.
    before = list.clone();
    let mut c = freehand("c", 0.0, 200.0, 3, 10.0);
    c.version = 1;
    list.push(c);
    let add = diff_elements(&before, &list);
    apply_diff(&mut list, &add, false, Some(&later));
    assert_eq!(list.len(), 2);
    apply_diff(&mut list, &add, true, Some(&later));
    assert_eq!(list.len(), 3);
    assert_eq!(list[2].version, 3);
    // Without a stamp the diff restores the elements as they were.
    apply_diff(&mut list, &add, false, None);
    apply_diff(&mut list, &add, true, None);
    assert_eq!(list[2].version, 1);
}

#[test]
fn undo_after_save_merges() {
    // Saved with "a" moved right (v2); the move undone and "a" moved down here, while another
    // device took the saved version (a moved right, v2) and added "d": the move down stays.
    let stamp = test_stamp();
    let mut d = Drawing {
        strokes: vec![freehand("a", 100.0, 0.0, 3, 10.0)],
        ..Drawing::default()
    };
    d.strokes[0].version = 1;
    let before = d.strokes.clone();
    move_elements(&mut d, &set(&["a"]), pt(50.0, 0.0), &stamp);
    let saved = d.clone();
    let mv = diff_elements(&before, &d.strokes);
    apply_diff(&mut d.strokes, &mv, false, Some(&stamp));
    move_elements(&mut d, &set(&["a"]), pt(0.0, 80.0), &stamp);
    let mut theirs = saved.clone();
    theirs.strokes.push(freehand("d", 0.0, 300.0, 3, 10.0));
    let merged = merge(&merge_base(&saved), &d, theirs);
    assert_eq!(merged.strokes.len(), 2);
    let a = index_of_element(&merged, "a").expect("a merged");
    assert!(qcompare(merged.strokes[a].points[0].x, 100.0));
    assert!(qcompare(merged.strokes[a].points[0].y, 80.0));
    // A conflict copy of the saved version merged with no base (the sync center's union):
    // the undone move does not come back.
    let mut undone = saved.clone();
    apply_diff(&mut undone.strokes, &mv, false, Some(&stamp));
    let united = merge(&MergeBase::default(), &undone, saved);
    assert!(qcompare(united.strokes[0].points[0].x, 100.0));
}

#[test]
fn svg_of_shapes() {
    let mut d = shapes_fixture();
    // Markup in text is text; a picture of another kind is not let in.
    d.strokes[1].text = "<script>alert('ą')</script> & \u{1}".into();
    d.strokes[1].version += 1;
    let mut bad = Object::new();
    bad.insert("dataURL", "javascript:alert(1)");
    d.files.insert("zły", bad);
    d.strokes[13].file_id = "zły".into();
    d.strokes[13].version += 1;
    let svg = svg_of(&d);
    assert!(well_formed(&svg));
    assert!(has(&svg, "stroke-dasharray=\"8 10\"")); // the dashed ellipse (width 2)
    assert!(has(&svg, "stroke-dasharray=\"1.5 8\"")); // the dotted line
    assert!(has(&svg, "xml:space=\"preserve\""));
    assert!(has(
        &svg,
        "&lt;script&gt;alert(&apos;ą&apos;)&lt;/script&gt; &amp; </text>"
    ));
    assert!(!has(&svg, "<script"));
    assert!(!has(&svg, "javascript"));
    assert!(has(&svg, "transform=\"rotate(28.65 ")); // the rotated rectangle (0.5 rad)
    assert!(has(&svg, "xmlns:xlink=\"http://www.w3.org/1999/xlink\""));
    assert!(has(&svg, "xlink:href=\"data:image/png;base64,"));
    assert!(has(&svg, "fill=\"#e9ecef\"")); // the pictures without a file
    assert!(has(&svg, "font-family=\"Helvetica, Arial, sans-serif\""));
    assert!(has(&svg, "text-anchor=\"middle\"")); // the label
    assert!(has(&svg, "Dwie linie: ąćęłńóśźż</text>"));
    assert!(has(&svg, "I emoji 🙂</text>"));
    assert!(looks_like_excalidraw_svg(&svg[..svg.len().min(HEAD_BYTES)]));
    // Auto: the dark colours of outlines and fills for browsers.
    assert!(has(&svg, ".s0{stroke:"));
    assert!(has(&svg, ".f0{fill:"));
    // The picture covers everything: the text box too.
    let picture = picture_rect(&d);
    assert!(rect_contains(&picture, &find(&d, "tekst").r#box));
    // Read again: the same elements; written again: the same file.
    let back = read_drawing(&svg).expect("read back");
    assert!(editable(&back));
    assert_eq!(ids(&back), ids(&d));
    assert_eq!(back.strokes[1].text, d.strokes[1].text);
    assert_eq!(svg_of(&back), svg);
    // Dark: every colour mapped in the attributes, the picture's colours kept.
    d.theme = PaperTheme::Dark;
    let dark = svg_of(&d);
    assert!(well_formed(&dark));
    assert!(has(
        &dark,
        &format!("stroke=\"{}\"", dark_color("#1e1e1e", ""))
    ));
    assert!(!has(&dark, "<style>"));
    assert!(has(&dark, "xlink:href=\"data:image/png;base64,"));
}
