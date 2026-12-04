//! The rows of `tests/core/drawing/tst_drawing_clipboard.cpp`: elements copied and pasted as
//! Excalidraw's clipboard — the JSON Brulion copies (bindings to what was not copied dropped, the
//! pictures' files, a polygon's label grouped with it), what it pastes (excalidraw.com's
//! clipboard with frames, embedded pages, deleted elements and frame membership; a whole scene;
//! new ids, groups and bindings among the pasted elements; placed at the pointer; within the
//! limit) and what it refuses. Plus a property test: copied, read and pasted, elements keep their
//! content and get fresh ids.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use brulion_drawing::clipboard::*;
use brulion_drawing::edit::*;
use brulion_drawing::excalidraw::{
    MAX_SCENE_BYTES, MAX_SCENE_CONTAINERS, parse_scene, polygon_label_group, scene_json,
};
use brulion_drawing::geom::{Point, Rect};
use brulion_drawing::geometry::element_bounds;
use brulion_drawing::qjson::to_object;
use brulion_drawing::*;
use brulion_qtjson::{Object, Value, parse};
use proptest::prelude::*;

fn test_stamp(prefix: &str) -> EditStamp {
    let counter = Rc::new(Cell::new(0));
    let random = Rc::new(Cell::new(1000u32));
    let prefix = prefix.to_owned();
    EditStamp {
        now: 1_761_600_000_000,
        random: Some(Box::new(move || {
            random.set(random.get() + 1);
            random.get()
        })),
        new_id: Some(Box::new(move || {
            counter.set(counter.get() + 1);
            format!("{prefix}{}", counter.get())
        })),
    }
}

fn stamp() -> EditStamp {
    test_stamp("n")
}

fn fake_metrics() -> TextMetrics {
    TextMetrics {
        width: Some(Box::new(|line: &str, _family: i32, size: f64| {
            0.55 * size * utf16_len(line) as f64
        })),
    }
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

fn find<'a>(d: &'a Drawing, id: &str) -> &'a Element {
    d.strokes
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn by_id(elements: &[Value], id: &str) -> Object {
    elements
        .iter()
        .find(|v| v.get("id").to_qstring() == id)
        .map(to_object)
        .unwrap_or_default()
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn root_of(json: &[u8]) -> Object {
    to_object(&parse(json).unwrap_or_default())
}

/// R (with the label L) — the arrow A → E (an ellipse); a picture P with its file; a triangle T
/// with the label TL; the locked rectangle K.
fn sample() -> Drawing {
    let m = fake_metrics();
    let mut d = Drawing::default();
    let mut r = rectangle("R", Rect::new(0.0, 0.0, 100.0, 60.0));
    let mut e = rectangle("E", Rect::new(300.0, 0.0, 80.0, 60.0));
    e.r#type = ElementType::Ellipse;
    let p = |x: f64, y: f64| StrokePoint {
        x,
        y,
        pressure: 0.5,
    };
    let a = Element {
        r#type: ElementType::Arrow,
        id: "A".into(),
        points: vec![p(101.0, 30.0), p(299.0, 30.0)],
        start_bound: "R".into(),
        end_bound: "E".into(),
        ..Element::default()
    };
    r.bound_ids = strings(&["A"]);
    e.bound_ids = strings(&["A"]);
    let picture = Element {
        r#type: ElementType::Image,
        id: "P".into(),
        r#box: Rect::new(0.0, 100.0, 40.0, 30.0),
        file_id: "plik".into(),
        ..Element::default()
    };
    let mut t = new_polygon(
        PolygonKind::Triangle,
        Point::new(200.0, 100.0),
        Point::new(300.0, 200.0),
        false,
        &ShapeStyle::default(),
        &stamp(),
    );
    t.id = "T".into();
    let mut k = rectangle("K", Rect::new(-50.0, -50.0, 10.0, 10.0));
    k.locked = true;
    d.strokes = vec![k, r, e, a, picture, t];
    let mut plik = Object::new();
    plik.insert("id", "plik");
    plik.insert("mimeType", "image/png");
    plik.insert("dataURL", "data:image/png;base64,AAAA");
    d.files.insert("plik", plik);
    let mut inny = Object::new();
    inny.insert("id", "inny");
    inny.insert("mimeType", "image/png");
    d.files.insert("inny", inny);
    let mut s = stamp();
    s.new_id = Some(Box::new(|| "L".to_owned()));
    add_label(&mut d, "R", "Zażółć", &TextStyle::default(), &m, &s);
    s.new_id = Some(Box::new(|| "TL".to_owned()));
    add_label(&mut d, "T", "Gęś", &TextStyle::default(), &m, &s);
    d
}

fn drawing_of(strokes: Vec<Element>) -> Drawing {
    Drawing {
        strokes,
        ..Drawing::default()
    }
}

#[test]
fn copies_as_excalidraw() {
    let d = sample();
    let json = clipboard_json(
        &d,
        &selection_closure(&d, &strings(&["R", "A", "P", "T", "K"])),
    );
    let clip = root_of(&json);
    assert_eq!(clip.value("type").to_qstring(), "excalidraw/clipboard");
    let elements = clip
        .value("elements")
        .as_array()
        .cloned()
        .unwrap_or_default();
    let ids: Vec<String> = elements.iter().map(|v| v.get("id").to_qstring()).collect();
    // In drawing order, with labels; the locked one and E (not chosen) left out.
    assert_eq!(ids, strings(&["R", "L", "A", "P", "T", "TL"]));
    // The arrow's binding to E (not copied) dropped; R still names its arrow and its label.
    let a = by_id(&elements, "A");
    assert_eq!(a.value("startBinding").get("elementId").to_qstring(), "R");
    assert!(a.value("endBinding").is_null());
    assert_eq!(by_id(&elements, "L").value("containerId").to_qstring(), "R");
    assert_eq!(
        by_id(&elements, "R")
            .value("boundElements")
            .as_array()
            .map_or(0, Vec::len),
        2
    );
    // The triangle's label as excalidraw.com shows it: a text grouped with it.
    let tl = by_id(&elements, "TL");
    assert!(tl.value("containerId").is_null());
    assert_eq!(
        tl.value("groupIds").at(0).to_qstring(),
        polygon_label_group("T")
    );
    // Only the files of the pictures copied.
    let files = to_object(clip.value("files"));
    assert_eq!(files.keys().collect::<Vec<_>>(), vec!["plik"]);
    assert_eq!(
        files.value("plik").get("dataURL").to_qstring(),
        "data:image/png;base64,AAAA"
    );
    // Nothing (unknown ids, only the locked one): nothing copied.
    assert!(clipboard_json(&d, &strings(&["nie ma"])).is_empty());
    assert!(clipboard_json(&d, &strings(&["K"])).is_empty());
    assert!(clipboard_json(&d, &[]).is_empty());
}

#[test]
fn pastes_what_it_copied() {
    let source = sample();
    let json = clipboard_json(
        &source,
        &selection_closure(&source, &strings(&["R", "A", "P", "T"])),
    );
    let content = parse_clipboard(&json).expect("the clipboard reads");
    assert_eq!(content.elements.len(), 6);
    assert_eq!(content.skipped, 0);
    // The triangle's label is one again.
    let read = Drawing {
        strokes: content.elements.clone(),
        ..Drawing::default()
    };
    assert_eq!(find(&read, "TL").container_id, "T");

    let mut d = drawing_of(vec![rectangle("R", Rect::new(0.0, 0.0, 10.0, 10.0))]); // (an id the paste has too)
    let pasted = paste_elements(&mut d, &content, Point::new(1000.0, 500.0), &stamp());
    assert_eq!(pasted.len(), 6);
    assert_eq!(d.strokes.len(), 7);
    assert_eq!(d.strokes[0].id, "R");
    let originals = strings(&["R", "L", "A", "P", "T", "TL"]);
    for id in &pasted {
        assert!(!originals.contains(id), "{id}");
        assert!(!find(&d, id).locked, "{id}");
    }
    let r = find(&d, &pasted[0]).clone();
    let l = find(&d, &pasted[1]).clone();
    let a = find(&d, &pasted[2]).clone();
    let t = find(&d, &pasted[4]).clone();
    let tl = find(&d, &pasted[5]).clone();
    assert_eq!(l.container_id, r.id);
    assert_eq!(a.start_bound, r.id);
    assert!(a.end_bound.is_empty());
    assert_eq!(tl.container_id, t.id);
    assert!(r.bound_ids.contains(&l.id) && r.bound_ids.contains(&a.id));
    // Placed with the middle of what they cover at the point.
    let mut r#box = Rect::default();
    for id in &pasted {
        let b = element_bounds(find(&d, id));
        r#box = if r#box.is_null() { b } else { r#box.united(&b) };
    }
    let c = r#box.center();
    assert!((c.x - 1000.0).hypot(c.y - 500.0) < 0.02, "{c:?}");
    // The picture's file came along; the drawing's own one is never replaced.
    assert!(d.files.contains_key("plik"));
    // A second paste: other ids again.
    let again = paste_elements(&mut d, &content, Point::new(0.0, 0.0), &test_stamp("m"));
    assert_eq!(again.len(), 6);
    for id in &again {
        assert!(!pasted.contains(id), "{id}");
    }
    // Written and read back: a drawing like any other, the triangle's label still one.
    let back = parse_scene(&scene_json(&d)).expect("the scene reads back");
    assert!(editable(&back));
    assert_eq!(find(&back, &tl.id).container_id, t.id);
}

#[test]
fn groups_paste_as_their_own() {
    let mut source = Drawing::default();
    let mut a = rectangle("a", Rect::new(0.0, 0.0, 10.0, 10.0));
    a.group_ids = strings(&["G"]);
    let mut b = rectangle("b", Rect::new(20.0, 0.0, 10.0, 10.0));
    b.group_ids = strings(&["G"]);
    source.strokes = vec![a, b];
    let content = parse_clipboard(&clipboard_json(&source, &strings(&["a", "b"])))
        .expect("the clipboard reads");
    let mut d = source.clone();
    let pasted = paste_elements(&mut d, &content, Point::new(100.0, 100.0), &stamp());
    assert_eq!(pasted.len(), 2);
    let groups = find(&d, &pasted[0]).group_ids.clone();
    assert_eq!(groups.len(), 1);
    assert_ne!(groups[0], "G");
    assert_eq!(find(&d, &pasted[1]).group_ids, groups);
    assert_eq!(selection_closure(&d, &pasted[..1]), pasted);
}

#[test]
fn pastes_excalidraws_clipboard() {
    // As excalidraw.com copies: elements with fractional indices and frame membership, a frame
    // (Brulion draws none), an embedded page, a deleted element, a freehand line in Polish.
    let json = r##"{"type":"excalidraw/clipboard","elements":[
{"id":"ramka","type":"frame","x":0,"y":0,"width":400,"height":300,"angle":0,"strokeColor":"#bbb","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":0,"opacity":100,"groupIds":[],"frameId":null,"index":"a0","roundness":null,"seed":1,"version":3,"versionNonce":7,"isDeleted":false,"boundElements":null,"updated":1,"link":null,"locked":false,"name":"Ramka"},
{"id":"prost","type":"rectangle","x":10,"y":20,"width":100,"height":50,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"#a5d8ff","fillStyle":"hachure","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":"ramka","index":"a1","roundness":{"type":3},"seed":2,"version":5,"versionNonce":9,"isDeleted":false,"boundElements":[{"type":"text","id":"napis"}],"updated":2,"link":null,"locked":false},
{"id":"napis","type":"text","x":30,"y":35,"width":60,"height":25,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":"ramka","index":"a2","roundness":null,"seed":3,"version":4,"versionNonce":11,"isDeleted":false,"boundElements":null,"updated":3,"link":null,"locked":false,"text":"Źdźbło","fontSize":20,"fontFamily":5,"textAlign":"center","verticalAlign":"middle","containerId":"prost","originalText":"Źdźbło","autoResize":true,"lineHeight":1.25},
{"id":"usuniety","type":"ellipse","x":0,"y":0,"width":10,"height":10,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":null,"index":"a3","roundness":null,"seed":4,"version":2,"versionNonce":1,"isDeleted":true,"boundElements":null,"updated":4,"link":null,"locked":false},
{"id":"strona","type":"embeddable","x":500,"y":0,"width":100,"height":100,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":null,"index":"a4","roundness":null,"seed":5,"version":2,"versionNonce":1,"isDeleted":false,"boundElements":null,"updated":5,"link":"https:\/\/example.com","locked":false},
{"id":"kreska","type":"freedraw","x":200,"y":200,"width":20,"height":10,"angle":0,"strokeColor":"#e03131","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":"ramka","index":"a5","roundness":null,"seed":6,"version":9,"versionNonce":3,"isDeleted":false,"boundElements":null,"updated":6,"link":null,"locked":true,"points":[[0,0],[10,5],[20,10]],"pressures":[],"simulatePressure":true,"lastCommittedPoint":null}
],"files":{}}"##;
    let content = parse_clipboard(json.as_bytes()).expect("the clipboard reads");
    assert_eq!(content.skipped, 2); // the frame and the embedded page
    assert_eq!(content.elements.len(), 3);
    let mut d = Drawing::default();
    let pasted = paste_elements(&mut d, &content, Point::new(0.0, 0.0), &stamp());
    assert_eq!(pasted.len(), 3);
    assert_eq!(find(&d, &pasted[1]).container_id, pasted[0]);
    assert_eq!(find(&d, &pasted[1]).text, "Źdźbło");
    assert!(!find(&d, &pasted[2]).locked);
    // Written: out of the frame it came from, no index of the other drawing, editable.
    let written = root_of(&scene_json(&d))
        .value("elements")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(written.len(), 3);
    for v in &written {
        assert!(v.get("frameId").is_null(), "{v:?}");
        assert!(!to_object(v).contains_key("index"), "{v:?}");
    }
    assert!(parse_scene(&scene_json(&d)).is_some_and(|back| editable(&back)));
}

#[test]
fn pastes_a_scene() {
    // A whole scene (a `.excalidraw` file's text) and Excalidraw's API clipboard paste too.
    let scene = scene_json(&sample());
    let content = parse_clipboard(&scene).expect("a scene reads");
    assert_eq!(content.elements.len(), 8);
    let api = String::from_utf8(clipboard_json(&sample(), &strings(&["R"])))
        .unwrap_or_default()
        .replace("excalidraw/clipboard", "excalidraw-api/clipboard");
    let content = parse_clipboard(api.as_bytes()).expect("the API clipboard reads");
    assert_eq!(content.elements.len(), 1);
}

#[test]
fn refuses() {
    let mut nested = b"{\"type\":\"excalidraw/clipboard\",\"elements\":[".to_vec();
    nested.extend(std::iter::repeat_n(b'[', MAX_SCENE_CONTAINERS + 1));
    let rows: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("plain text", "Zażółć gęślą jaźń".as_bytes().to_vec()),
        ("spaces", b"   \n\t ".to_vec()),
        (
            "broken JSON",
            br#"{"type":"excalidraw/clipboard","elements":["#.to_vec(),
        ),
        ("an array", b"[1,2,3]".to_vec()),
        (
            "another type",
            br#"{"type":"obsidian/clipboard","elements":[]}"#.to_vec(),
        ),
        ("no type", br#"{"elements":[]}"#.to_vec()),
        (
            "no elements",
            br#"{"type":"excalidraw/clipboard"}"#.to_vec(),
        ),
        (
            "elements an object",
            br#"{"type":"excalidraw/clipboard","elements":{}}"#.to_vec(),
        ),
        ("type a number", br#"{"type":7,"elements":[]}"#.to_vec()),
        ("too many arrays", nested),
        ("too large", vec![b' '; MAX_SCENE_BYTES + 1]),
    ];
    for (name, text) in rows {
        assert!(parse_clipboard(&text).is_none(), "{name}");
    }
}

#[test]
fn malformed_elements() {
    // Entries that are no element, or broken ones: skipped, the rest pasted.
    let json = br#"{"type":"excalidraw/clipboard","elements":[1,"x",null,[],
{"id":"zly","type":"rectangle","x":"tu","y":0,"width":10,"height":10},
{"id":"daleko","type":"rectangle","x":1e9,"y":0,"width":10,"height":10},
{"type":"rectangle","x":0,"y":0,"width":10,"height":10},
{"id":"dwa","type":"rectangle","x":0,"y":0,"width":10,"height":10},
{"id":"dwa","type":"ellipse","x":20,"y":0,"width":10,"height":10}],"files":"nie"}"#;
    let content = parse_clipboard(json.as_slice()).expect("the clipboard reads");
    assert_eq!(content.elements.len(), 3); // no id, and the same id twice: each gets one
    assert!(content.skipped >= 6, "{}", content.skipped);
    let mut d = Drawing::default();
    let pasted = paste_elements(&mut d, &content, Point::new(5.0, 5.0), &stamp());
    assert_eq!(pasted.len(), 3);
    assert_eq!(pasted.iter().collect::<HashSet<_>>().len(), 3);
}

#[test]
fn pasted_within_the_limit() {
    let source = drawing_of(vec![rectangle("r", Rect::new(0.0, 0.0, 100.0, 100.0))]);
    let content =
        parse_clipboard(&clipboard_json(&source, &strings(&["r"]))).expect("the clipboard reads");
    let mut d = Drawing::default();
    assert_eq!(
        paste_elements(
            &mut d,
            &content,
            Point::new(COORDINATE_LIMIT, COORDINATE_LIMIT),
            &stamp()
        )
        .len(),
        1
    );
    assert!(d.strokes[0].r#box.right() <= COORDINATE_LIMIT);
    assert!(d.strokes[0].r#box.bottom() <= COORDINATE_LIMIT);
    assert!(editable(&d));
    // Nowhere: nothing.
    let mut none = Drawing::default();
    assert!(paste_elements(&mut none, &content, Point::new(f64::NAN, 0.0), &stamp()).is_empty());
    assert!(
        paste_elements(
            &mut none,
            &ClipboardContent::default(),
            Point::new(0.0, 0.0),
            &stamp()
        )
        .is_empty()
    );
    assert!(none.strokes.is_empty());
}

const COLORS: [&str; 5] = ["#1e1e1e", "#e03131", "#2f9e44", "#1971c2", "#f08c00"];
const FILLS: [&str; 3] = ["transparent", "#a5d8ff", "#ffc9c9"];
const FILL_STYLES: [FillStyle; 4] = [
    FillStyle::Solid,
    FillStyle::Hachure,
    FillStyle::CrossHatch,
    FillStyle::Zigzag,
];
const STROKE_STYLES: [StrokeStyle; 3] =
    [StrokeStyle::Solid, StrokeStyle::Dashed, StrokeStyle::Dotted];
const TYPES: [ElementType; 5] = [
    ElementType::Rectangle,
    ElementType::Ellipse,
    ElementType::Diamond,
    ElementType::Text,
    ElementType::Freedraw,
];

/// An element of a random type and style, in a random place.
fn element_strategy() -> impl Strategy<Value = Element> {
    (
        (0..TYPES.len(), 0..COLORS.len(), 0..FILLS.len(), 0..4usize),
        (0..3usize, 1..=4i32, 1..=100i32, 0..=2i32),
        (
            -5000.0..5000.0f64,
            -5000.0..5000.0f64,
            1.0..500.0f64,
            1.0..500.0f64,
        ),
        "[a-zA-Ząćęłńóśźż][a-zA-Ząćęłńóśźż ]{0,19}",
    )
        .prop_map(
            |(
                (t, color, fill, fill_style),
                (stroke_style, width, opacity, roughness),
                (x, y, w, h),
                text,
            )| {
                let (x, y, w, h) = (round2(x), round2(y), round2(w), round2(h));
                let r#type = TYPES[t];
                let mut e = Element {
                    r#type,
                    color: COLORS[color].into(),
                    fill: FILLS[fill].into(),
                    fill_style: FILL_STYLES[fill_style],
                    stroke_style: STROKE_STYLES[stroke_style],
                    width: f64::from(width),
                    opacity,
                    roughness,
                    r#box: Rect::new(x, y, w, h),
                    ..Element::default()
                };
                match r#type {
                    ElementType::Text => {
                        e.text = text.clone();
                        e.original_text = text;
                    }
                    ElementType::Freedraw => {
                        e.points = vec![
                            StrokePoint {
                                x,
                                y,
                                pressure: 0.5,
                            },
                            StrokePoint {
                                x: x + w,
                                y: y + h,
                                pressure: 0.5,
                            },
                        ];
                        e.r#box = Rect::default();
                    }
                    _ => {}
                }
                e
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `clipboard_json` → `parse_clipboard` → `paste_elements` keeps the elements' content
    /// (types, styles, text) and gives fresh ids.
    #[test]
    fn copy_paste_keeps_content(
        elements in proptest::collection::vec(element_strategy(), 1..12),
        at in (-10_000.0..10_000.0f64, -10_000.0..10_000.0f64),
    ) {
        let mut source = Drawing::default();
        for (i, mut e) in elements.into_iter().enumerate() {
            e.id = format!("e{i}");
            source.strokes.push(e);
        }
        let all: Vec<String> = source.strokes.iter().map(|e| e.id.clone()).collect();
        let json = clipboard_json(&source, &all);
        prop_assert!(!json.is_empty());
        let content = parse_clipboard(&json).expect("the clipboard reads");
        prop_assert_eq!(content.skipped, 0);
        prop_assert_eq!(content.elements.len(), source.strokes.len());
        let mut d = source.clone();
        let pasted = paste_elements(&mut d, &content, Point::new(at.0, at.1), &random_edit_stamp(1_761_600_000_000));
        prop_assert_eq!(pasted.len(), source.strokes.len());
        prop_assert_eq!(d.strokes.len(), 2 * source.strokes.len());
        let fresh: HashSet<&String> = pasted.iter().collect();
        prop_assert_eq!(fresh.len(), pasted.len());
        for (original, id) in source.strokes.iter().zip(&pasted) {
            prop_assert!(!all.contains(id), "{} reused", id);
            let copy = find(&d, id);
            prop_assert_eq!(copy.r#type, original.r#type);
            prop_assert_eq!(&copy.color, &original.color);
            prop_assert_eq!(&copy.fill, &original.fill);
            prop_assert_eq!(copy.fill_style, original.fill_style);
            prop_assert_eq!(copy.stroke_style, original.stroke_style);
            prop_assert_eq!(copy.width, original.width);
            prop_assert_eq!(copy.opacity, original.opacity);
            prop_assert_eq!(copy.roughness, original.roughness);
            prop_assert_eq!(&copy.text, &original.text);
            prop_assert_eq!(&copy.original_text, &original.original_text);
            prop_assert!(!copy.locked);
            // Moved as a whole: the size is kept.
            let (a, b) = (element_bounds(original), element_bounds(copy));
            prop_assert!((a.w - b.w).abs() < 0.02 && (a.h - b.h).abs() < 0.02, "{:?} {:?}", a, b);
        }
        // The originals are untouched.
        prop_assert_eq!(&d.strokes[..source.strokes.len()], &source.strokes[..]);
    }
}
