//! The rows of `tests/core/drawing/tst_drawing_backdrop.cpp`: a drawing's backdrop — the image
//! element at index 0, locked, with `customData.brulionBackdrop` and its raster in `files`; set,
//! replaced, removed; read back from the scene and the SVG; only index 0 counts; hostile markers
//! and files; the pages a user types; the SVG's theme with a backdrop; a merge keeps a backdrop
//! new here at the bottom, and one of two set on both sides; a new drawing on a backdrop and the
//! random stamp; a drawing written in each format reads back. Plus property tests of the page
//! ranges' round trip.

#![allow(clippy::type_complexity)] // (the tables of rows)

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use brulion_drawing::backdrop::*;
use brulion_drawing::base64;
use brulion_drawing::drawingfile::{DrawingFile, FileFormat, reads_back};
use brulion_drawing::edit::*;
use brulion_drawing::excalidraw::{
    HEAD_BYTES, MAX_SCENE_BYTES, looks_like_excalidraw_svg, parse_scene, scene_json,
};
use brulion_drawing::geom::{Point, Rect, Size, fuzzy_compare};
use brulion_drawing::merge::{MergeBase, merge, merge_base};
use brulion_drawing::svgwrite::{SvgOptions, picture_rect, to_svg};
use brulion_drawing::*;
use brulion_qtjson::value_eq;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use proptest::prelude::*;

fn test_stamp(now: i64) -> EditStamp {
    let counter = Rc::new(Cell::new(0));
    let random = Rc::new(Cell::new(500u32));
    EditStamp {
        now,
        random: Some(Box::new(move || {
            random.set(random.get() + 1);
            random.get()
        })),
        new_id: Some(Box::new(move || {
            counter.set(counter.get() + 1);
            format!("b{}", counter.get())
        })),
    }
}

fn stamp() -> EditStamp {
    test_stamp(1_761_700_000_000)
}

fn image_of(bytes: &[u8], width: i32, height: i32, mime: &str) -> BackdropImage {
    BackdropImage {
        bytes: bytes.to_vec(),
        mime_type: mime.into(),
        width,
        height,
    }
}

fn image() -> BackdropImage {
    image_of(b"slajd-PNG-bajty", 2400, 1350, "image/png")
}

fn lecture() -> BackdropSource {
    BackdropSource {
        path: "Załączniki/Fizyka – wykład 3.pdf".into(),
        page: 3,
    }
}

fn ink(id: &str, x: f64, y: f64) -> Element {
    let p = |x: f64, y: f64| StrokePoint {
        x,
        y,
        pressure: 0.5,
    };
    Element {
        id: id.into(),
        color: "#1f2430".into(),
        points: vec![p(x, y), p(x + 40.0, y + 10.0), p(x + 80.0, y)],
        version: 1,
        version_nonce: 7,
        updated: 1_761_600_000_000,
        seed: 3,
        ..Element::default()
    }
}

fn obj(members: Vec<(&str, Value)>) -> Object {
    let mut o = Object::new();
    for (k, v) in members {
        o.insert(k, v);
    }
    o
}

/// A scene JSON with these elements and files.
fn scene(elements: Vec<Value>, files: Object) -> Vec<u8> {
    let root = obj(vec![
        ("type", "excalidraw".into()),
        ("version", 2.into()),
        ("elements", Value::Array(elements)),
        ("appState", Object::new().into()),
        ("files", files.into()),
    ]);
    to_json(&Value::Object(root), JsonFormat::Compact).into_bytes()
}

fn image_element(id: &str, locked: bool, marker: Option<Value>, file_id: Value) -> Value {
    let mut e = obj(vec![
        ("id", id.into()),
        ("type", "image".into()),
        ("x", 10.into()),
        ("y", 20.into()),
        ("width", 120.into()),
        ("height", 90.into()),
        ("angle", 0.into()),
        ("strokeColor", "transparent".into()),
        ("backgroundColor", "transparent".into()),
        ("locked", locked.into()),
        ("fileId", file_id),
        ("version", 4.into()),
        ("versionNonce", 11.into()),
        ("seed", 5.into()),
        ("isDeleted", false.into()),
        ("status", "saved".into()),
    ]);
    if let Some(marker) = marker {
        e.insert(
            "customData",
            obj(vec![
                ("brulionBackdrop", marker),
                ("inny", "zostaje".into()),
            ]),
        );
    }
    e.into()
}

fn freedraw(id: &str) -> Value {
    obj(vec![
        ("id", id.into()),
        ("type", "freedraw".into()),
        ("x", 0.into()),
        ("y", 0.into()),
        ("width", 10.into()),
        ("height", 10.into()),
        (
            "points",
            Value::Array(vec![
                Value::Array(vec![0.into(), 0.into()]),
                Value::Array(vec![10.into(), 10.into()]),
            ]),
        ),
        ("version", 2.into()),
        ("strokeColor", "#1e1e1e".into()),
    ])
    .into()
}

fn png_file(id: &str, url: &str) -> Value {
    obj(vec![
        ("id", id.into()),
        ("mimeType", "image/png".into()),
        ("dataURL", url.into()),
    ])
    .into()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    find(haystack, needle).is_some()
}

fn count(haystack: &[u8], needle: &[u8]) -> usize {
    let mut n = 0;
    let mut from = 0;
    while let Some(i) = find(&haystack[from..], needle) {
        n += 1;
        from += i + needle.len();
    }
    n
}

fn ids(list: &[&str]) -> HashSet<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn root_of(json: &[u8]) -> Object {
    parse(json).unwrap_or_default().to_object()
}

fn drawing_of(strokes: Vec<Element>) -> Drawing {
    Drawing {
        strokes,
        ..Drawing::default()
    }
}

#[test]
fn file_id_of_known_bytes() {
    assert_eq!(
        file_id_of(b"abc"),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(file_id_of(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    assert_eq!(
        data_url(&image_of(b"abc", 1, 1, "image/jpeg")),
        "data:image/jpeg;base64,YWJj"
    );
}

#[test]
fn backdrop_scene_size_rows() {
    let rows: [(&str, (i32, i32), Option<(f64, f64)>); 6] = [
        ("a slide 16:9", (2400, 1350), Some((1200.0, 675.0))),
        ("an A4 page upright", (1754, 2480), Some((848.71, 1200.0))),
        ("one pixel", (1, 1), Some((1200.0, 1200.0))),
        ("small, wide", (64, 32), Some((1200.0, 600.0))),
        ("empty", (0, 0), None),
        ("negative", (-5, 10), None),
    ];
    for (name, (w, h), expected) in rows {
        let size = backdrop_scene_size(w, h);
        match expected {
            None => assert!(size.is_empty(), "{name}"),
            Some((ew, eh)) => {
                assert!(fuzzy_compare(size.width, ew), "{name}: {size:?}");
                assert!(fuzzy_compare(size.height, eh), "{name}: {size:?}");
            }
        }
    }
}

#[test]
fn set_replace_remove() {
    for (name, start) in [
        ("an empty drawing", "empty"),
        ("with strokes", "strokes"),
        ("replacing a backdrop", "replace"),
    ] {
        let mut d = Drawing::default();
        let stamp = stamp();
        if start != "empty" {
            d.strokes = vec![ink("a", 100.0, 100.0), ink("b", 300.0, 400.0)];
        }
        let mut old_id = String::new();
        let mut old_top_left = Point::new(0.0, 0.0);
        if start == "replace" {
            assert!(
                set_backdrop(
                    &mut d,
                    &image_of(b"stary slajd", 800, 600, "image/png"),
                    &BackdropSource {
                        path: "Załączniki/stary.png".into(),
                        page: 0
                    },
                    &stamp
                ),
                "{name}"
            );
            d.strokes[0].r#box.move_top_left(Point::new(-40.0, 25.0)); // (moved in excalidraw.com)
            old_id = d.strokes[0].id.clone();
            old_top_left = d.strokes[0].r#box.top_left();
        }
        let others: Vec<Element> = if start == "replace" {
            d.strokes[1..].to_vec()
        } else {
            d.strokes.clone()
        };
        let old_version = if start == "replace" {
            d.strokes[0].version
        } else {
            0
        };

        assert!(set_backdrop(&mut d, &image(), &lecture(), &stamp), "{name}");
        assert_eq!(backdrop_index(&d), Some(0), "{name}");
        let b = d.strokes[0].clone();
        assert_eq!(b.r#type, ElementType::Image, "{name}");
        assert!(b.locked, "{name}");
        assert_eq!(b.file_id, file_id_of(b"slajd-PNG-bajty"), "{name}");
        assert_eq!(b.r#box.top_left(), old_top_left, "{name}");
        assert_eq!(b.r#box.size(), Size::new(1200.0, 675.0), "{name}");
        if start == "replace" {
            assert_eq!(b.id, old_id, "{name}"); // the element itself changed: merges and undo see it
            assert_eq!(b.version, old_version + 1, "{name}");
            assert_eq!(b.updated, stamp.now, "{name}");
        }
        assert_eq!(d.strokes.len() - 1, others.len(), "{name}");
        for (i, other) in others.iter().enumerate() {
            assert_eq!(d.strokes[i + 1].id, other.id, "{name}");
            assert_eq!(d.strokes[i + 1].version, other.version, "{name}");
        }
        assert_eq!(backdrop_source(&d), Some(lecture()), "{name}");
        let file = d.files.value(&b.file_id).to_object();
        assert_eq!(file.value("mimeType").to_qstring(), "image/png", "{name}");
        assert_eq!(
            file.value("dataURL").to_qstring(),
            data_url(&image()),
            "{name}"
        );

        // Written: the element with the marker, only the new file (the old one dropped).
        let root = root_of(&scene_json(&d));
        let first = root.value("elements").at(0).to_object();
        assert_eq!(first.value("type").to_qstring(), "image", "{name}");
        assert!(first.value("locked").to_bool(), "{name}");
        assert_eq!(first.value("fileId").to_qstring(), b.file_id, "{name}");
        assert_eq!(first.value("width").to_double(), 1200.0, "{name}");
        let marker = first.value("customData").get("brulionBackdrop").to_object();
        assert_eq!(
            marker.value("path").to_qstring(),
            "Załączniki/Fizyka – wykład 3.pdf",
            "{name}"
        );
        assert_eq!(marker.value("page").to_int(), 3, "{name}");
        let files = root.value("files").to_object();
        assert_eq!(
            files.keys().collect::<Vec<_>>(),
            vec![b.file_id.as_str()],
            "{name}"
        );

        // Removed: the other elements stay, the file entry too (undo brings it back), not written.
        assert!(remove_backdrop(&mut d), "{name}");
        assert_eq!(backdrop_index(&d), None, "{name}");
        assert!(backdrop_source(&d).is_none(), "{name}");
        assert_eq!(d.strokes.len(), others.len(), "{name}");
        assert!(
            d.files.contains_key(&file_id_of(b"slajd-PNG-bajty")),
            "{name}"
        );
        assert!(
            (root_of(&scene_json(&d)).value("files"))
                .to_object()
                .is_empty(),
            "{name}"
        );
        assert!(!remove_backdrop(&mut d), "{name}");
    }
}

#[test]
fn invalid_image_refused() {
    let rows: [(&str, Vec<u8>, &str, (i32, i32)); 5] = [
        ("no bytes", Vec::new(), "image/png", (10, 10)),
        (
            "too large",
            vec![b'x'; MAX_BACKDROP_BYTES + 1],
            "image/png",
            (10, 10),
        ),
        ("SVG", b"<svg/>".to_vec(), "image/svg+xml", (10, 10)),
        ("HTML", b"<b>x</b>".to_vec(), "text/html", (10, 10)),
        ("no size", b"x".to_vec(), "image/jpeg", (0, 10)),
    ];
    for (name, bytes, mime, (w, h)) in rows {
        let mut d = drawing_of(vec![ink("a", 0.0, 0.0)]);
        assert!(
            !set_backdrop(&mut d, &image_of(&bytes, w, h, mime), &lecture(), &stamp()),
            "{name}"
        );
        assert_eq!(d.strokes.len(), 1, "{name}");
        assert!(d.files.is_empty(), "{name}");
    }
}

#[test]
fn round_trip() {
    let mut d = drawing_of(vec![ink("a", 50.0, 60.0)]);
    assert!(set_backdrop(&mut d, &image(), &lecture(), &stamp()));
    // A key of another program in the element's customData survives.
    {
        let mut custom = d.strokes[0].element.value("customData").to_object();
        custom.insert("obcy", "zażółć");
        d.strokes[0].element.insert("customData", custom);
    }
    let back = parse_scene(&scene_json(&d)).expect("the scene reads back");
    assert_eq!(backdrop_index(&back), Some(0));
    assert_eq!(backdrop_source(&back), Some(lecture()));
    assert_eq!(
        back.strokes[0]
            .element
            .value("customData")
            .get("obcy")
            .to_qstring(),
        "zażółć"
    );
    assert_eq!(back.strokes.len(), 2);

    // The SVG: the picture once (the scene has it compressed), self-contained.
    let svg = to_svg(&d, &SvgOptions::default());
    let payload = base64::encode(b"slajd-PNG-bajty");
    assert_eq!(count(&svg, b"xlink:href=\"data:image/png;base64,"), 1);
    assert_eq!(count(&svg, payload.as_bytes()), 1);
    assert!(looks_like_excalidraw_svg(&svg[..HEAD_BYTES.min(svg.len())]));
    let from_svg = read_drawing(&svg).expect("the SVG reads back");
    assert_eq!(backdrop_source(&from_svg), Some(lecture()));
    // The picture covers the backdrop.
    let picture = picture_rect(&d);
    let backdrop = Rect::new(0.0, 0.0, 1200.0, 675.0);
    assert!(
        picture.left() <= backdrop.left()
            && picture.top() <= backdrop.top()
            && backdrop.right() <= picture.right()
            && backdrop.bottom() <= picture.bottom(),
        "{picture:?}"
    );
    // The backdrop is drawn first, under the ink.
    let index = |needle: &[u8]| find(&svg, needle).map_or(-1, |i| i as i64);
    assert!(index(b"<image ") < index(b"<path d="));
}

#[test]
fn only_index_zero_counts() {
    let marker: Value = obj(vec![("path", "slajdy/s1.png".into()), ("page", 0.into())]).into();
    let files = obj(vec![(
        "f1",
        png_file("f1", "data:image/png;base64,iVBORw0KGgo="),
    )]);
    let rect: Value = obj(vec![
        ("id", "r".into()),
        ("type", "rectangle".into()),
        ("x", 0.into()),
        ("y", 0.into()),
        ("width", 10.into()),
        ("height", 10.into()),
        ("locked", true.into()),
        (
            "customData",
            obj(vec![("brulionBackdrop", marker.clone())]).into(),
        ),
    ])
    .into();
    let f1 = || Value::from("f1");
    let rows: Vec<(&str, Vec<u8>, bool, bool)> = vec![
        (
            "index 0, locked, marked",
            scene(
                vec![
                    image_element("i", true, Some(marker.clone()), f1()),
                    freedraw("a"),
                ],
                files.clone(),
            ),
            true,
            true,
        ),
        (
            "marker on index 2: a picture",
            scene(
                vec![
                    freedraw("a"),
                    freedraw("b"),
                    image_element("i", true, Some(marker.clone()), f1()),
                ],
                files.clone(),
            ),
            false,
            false,
        ),
        (
            "index 0 unlocked: a picture",
            scene(
                vec![image_element("i", false, Some(marker.clone()), f1())],
                files.clone(),
            ),
            false,
            false,
        ),
        (
            "locked picture without marker",
            scene(vec![image_element("i", true, None, f1())], files.clone()),
            false,
            true,
        ),
        (
            "a locked rectangle",
            scene(vec![rect], Object::new()),
            false,
            true,
        ),
    ];
    for (name, json, backdrop, first_locked) in rows {
        let d = parse_scene(&json).unwrap_or_else(|| panic!("{name}: no scene"));
        assert_eq!(backdrop_index(&d) == Some(0), backdrop, "{name}");
        assert_eq!(backdrop_source(&d).is_some(), backdrop, "{name}");
        assert_eq!(d.strokes[0].locked, first_locked, "{name}");
        // Written back unchanged.
        assert!(
            value_eq(
                root_of(&scene_json(&d)).value("elements"),
                root_of(&json).value("elements")
            ),
            "{name}"
        );
    }
}

#[test]
fn hostile_backdrop() {
    let marker: Value = obj(vec![
        ("path", "Załączniki/wykład.pdf".into()),
        ("page", 2.into()),
    ])
    .into();
    let with = |url: &str| obj(vec![("f1", png_file("f1", url))]);
    let page =
        |path: Value, page: Value| -> Value { obj(vec![("path", path), ("page", page)]).into() };
    let f1 = || Value::from("f1");
    let aaaa = "data:image/png;base64,AAAA";
    let wyklad = "Załączniki/wykład.pdf";
    let rows: Vec<(&str, Value, Value, Object, bool, &str, i32, bool)> = vec![
        (
            "javascript: URL",
            marker.clone(),
            f1(),
            with("javascript:alert(1)"),
            true,
            wyklad,
            2,
            false,
        ),
        (
            "data:text/html",
            marker.clone(),
            f1(),
            with("data:text/html;base64,PGI+eDwvYj4="),
            true,
            wyklad,
            2,
            false,
        ),
        (
            "quote in the base64",
            marker.clone(),
            f1(),
            with("data:image/png;base64,AA\"/><script>"),
            true,
            wyklad,
            2,
            false,
        ),
        (
            "missing file",
            marker.clone(),
            f1(),
            Object::new(),
            true,
            wyklad,
            2,
            false,
        ),
        (
            "fileId a number",
            marker.clone(),
            7.into(),
            with(aaaa),
            true,
            wyklad,
            2,
            false,
        ),
        (
            "marker a string",
            "x".into(),
            f1(),
            with(aaaa),
            false,
            "",
            0,
            true,
        ),
        (
            "page -3",
            page("a.pdf".into(), (-3).into()),
            f1(),
            with(aaaa),
            true,
            "a.pdf",
            0,
            true,
        ),
        (
            "page 1e9",
            page("a.pdf".into(), Value::Double(1e9)),
            f1(),
            with(aaaa),
            true,
            "a.pdf",
            0,
            true,
        ),
        (
            "page 2.5, a string path",
            page(5.into(), Value::Double(2.5)),
            f1(),
            with(aaaa),
            true,
            "",
            0,
            true,
        ),
        (
            "absolute path",
            page("/etc/passwd".into(), 1.into()),
            f1(),
            with(aaaa),
            true,
            "",
            1,
            true,
        ),
        (
            "leaves the vault",
            page("a/../../b.pdf".into(), 1.into()),
            f1(),
            with(aaaa),
            true,
            "",
            1,
            true,
        ),
        (
            "Windows drive",
            page("C:\\Users\\a.pdf".into(), 1.into()),
            f1(),
            with(aaaa),
            true,
            "",
            1,
            true,
        ),
    ];
    for (name, marker, file_id, files, is_backdrop, path, page, picture_shown) in rows {
        let d = parse_scene(&scene(
            vec![
                image_element("i", true, Some(marker), file_id),
                freedraw("a"),
            ],
            files,
        ))
        .unwrap_or_else(|| panic!("{name}: no scene"));
        assert_eq!(backdrop_index(&d) == Some(0), is_backdrop, "{name}");
        if is_backdrop {
            let source = backdrop_source(&d).unwrap_or_else(|| panic!("{name}: no source"));
            assert_eq!(source.path, path, "{name}");
            assert_eq!(source.page, page, "{name}");
        }
        // Never written into the picture: a placeholder instead.
        for theme in [PaperTheme::Light, PaperTheme::Dark, PaperTheme::Auto] {
            let mut themed = d.clone();
            themed.theme = theme;
            let mut options = SvgOptions::default();
            options
                .picture_images
                .insert("f1".into(), "javascript:alert(2)".into());
            let svg = to_svg(&themed, &options);
            assert!(!contains(&svg, b"javascript:"), "{name} {theme:?}");
            assert!(!contains(&svg, b"text/html"), "{name} {theme:?}");
            assert!(!contains(&svg, b"<script"), "{name} {theme:?}");
            assert_eq!(
                contains(&svg, b"<image "),
                picture_shown,
                "{name} {theme:?}"
            );
            assert!(read_drawing(&svg).is_ok(), "{name} {theme:?}");
        }
    }
}

fn parse_page_ranges_rows() -> Vec<(&'static str, &'static str, i32, Vec<i32>)> {
    let sixty: Vec<i32> = (1..=60).collect();
    let mut lowest = vec![1, 2];
    lowest.extend(100..158);
    vec![
        ("ranges and a page", "1-3, 7", 10, vec![1, 2, 3, 7]),
        ("en dash, reversed", "3–1", 5, vec![1, 2, 3]),
        ("em dash, semicolons", "2—3; 5", 5, vec![2, 3, 5]),
        ("none in range, malformed", "0, 11, abc", 10, vec![]),
        ("wszystkie", "wszystkie", 4, vec![1, 2, 3, 4]),
        ("ALL", " ALL ", 2, vec![1, 2]),
        ("star", "*", 3, vec![1, 2, 3]),
        ("capped at 60", "1-1000", 70, sixty.clone()),
        ("all capped at 60", "wszystkie", 200, sixty),
        ("duplicates, blanks", " 2 ,2,2 ", 5, vec![2]),
        ("empty", "", 3, vec![]),
        ("clipped range", "4-9", 6, vec![4, 5, 6]),
        ("lowest kept", "100-500, 1-2", 1000, lowest),
        ("half ranges ignored", "-3, 4-, 1-2-3, +5, 6", 10, vec![6]),
        ("overflowing number", "99999999999999, 2", 10, vec![2]),
        ("no pages", "1-3", 0, vec![]),
        ("Polish words", "strona żółta, 2", 3, vec![2]),
    ]
}

#[test]
fn parse_page_ranges_rows_test() {
    for (name, text, count, expected) in parse_page_ranges_rows() {
        assert_eq!(
            parse_page_ranges(text, count, MAX_PAGES_PER_INSERT),
            expected,
            "{name}"
        );
        // Written back and read again: the same pages.
        assert_eq!(
            parse_page_ranges(&format_page_ranges(&expected), count, MAX_PAGES_PER_INSERT),
            expected,
            "{name}"
        );
        // One more than the cap (the dialog's "At most 60 pages at once."), or a smaller cap.
        let more = parse_page_ranges(text, count, MAX_PAGES_PER_INSERT + 1);
        assert_eq!(
            &more[..more.len().min(MAX_PAGES_PER_INSERT as usize)],
            &expected[..],
            "{name}"
        );
        assert!(more.len() <= MAX_PAGES_PER_INSERT as usize + 1, "{name}");
        assert_eq!(
            parse_page_ranges(text, count, 2),
            &expected[..expected.len().min(2)],
            "{name}"
        );
        assert!(parse_page_ranges(text, count, 0).is_empty(), "{name}");
    }
}

#[test]
fn format_page_ranges_rows() {
    let rows: [(&str, Vec<i32>, &str); 5] = [
        ("none", vec![], ""),
        ("one", vec![4], "4"),
        ("two in a row: no range", vec![1, 2], "1, 2"),
        ("a run and a page", vec![1, 2, 3, 7], "1-3, 7"),
        (
            "unsorted, duplicates, bad",
            vec![9, 3, 2, 3, 1, 0, -5, 10],
            "1-3, 9, 10",
        ),
    ];
    for (name, pages, expected) in rows {
        assert_eq!(format_page_ranges(&pages), expected, "{name}");
    }
}

#[test]
fn svg_theme_with_backdrop() {
    let rows = [
        (
            "Auto: no style sheet",
            PaperTheme::Auto,
            false,
            false,
            false,
            false,
        ),
        ("Light", PaperTheme::Light, false, false, false, false),
        (
            "Dark with the dark raster",
            PaperTheme::Dark,
            true,
            false,
            true,
            true,
        ),
        (
            "Dark without it: the Light picture",
            PaperTheme::Dark,
            false,
            false,
            false,
            false,
        ),
    ];
    for (name, theme, dark_raster, style, dark_ink, dark_picture) in rows {
        let mut d = drawing_of(vec![ink("a", 50.0, 60.0)]);
        assert!(
            set_backdrop(&mut d, &image(), &lecture(), &stamp()),
            "{name}"
        );
        d.theme = theme;
        let file_id = d.strokes[0].file_id.clone();
        let dark_url = format!("data:image/png;base64,{}", base64::encode(b"ciemny-slajd"));
        let mut options = SvgOptions::default();
        if dark_raster {
            options
                .picture_images
                .insert(file_id.clone(), dark_url.clone());
        }
        let svg = to_svg(&d, &options);
        assert_eq!(contains(&svg, b"<style>"), style, "{name}");
        assert!(!contains(&svg, b"prefers-color-scheme"), "{name}");
        assert_eq!(contains(&svg, dark_url.as_bytes()), dark_picture, "{name}");
        assert_eq!(
            contains(&svg, base64::encode(b"slajd-PNG-bajty").as_bytes()),
            !dark_picture,
            "{name}"
        );
        // The ink: stored #1f2430, the dark theme's light ink otherwise.
        assert_eq!(contains(&svg, b"fill=\"#1f2430\""), !dark_ink, "{name}");
        assert_eq!(contains(&svg, b"fill=\"#ffffff\""), !dark_ink, "{name}"); // (the light paper)
        // The scene keeps the original raster and the theme.
        let back = read_drawing(&svg).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(back.theme, theme, "{name}");
        assert_eq!(
            back.files.value(&file_id).get("dataURL").to_qstring(),
            data_url(&image()),
            "{name}"
        );
        // The dark raster is used only for the backdrop: a picture elsewhere keeps its own.
        if dark_raster {
            let mut moved = d.clone();
            let first = moved.strokes.remove(0);
            moved.strokes.insert(1, first);
            assert!(
                !contains(&to_svg(&moved, &options), dark_url.as_bytes()),
                "{name}"
            );
        }
    }
}

#[test]
fn reorder_keeps_backdrop_at_bottom() {
    let mut d = drawing_of(vec![ink("a", 0.0, 0.0), ink("b", 10.0, 10.0)]);
    assert!(set_backdrop(&mut d, &image(), &lecture(), &stamp()));
    let backdrop = d.strokes[0].id.clone();
    reorder_elements(&mut d, &ids(&["b"]), Reorder::ToBack, &stamp());
    assert_eq!(d.strokes[0].id, backdrop);
    assert_eq!(d.strokes[1].id, "b");
    // Locked: never moved, deleted, recoloured or selected.
    assert!(selection_closure(&d, std::slice::from_ref(&backdrop)).is_empty());
    move_elements(
        &mut d,
        &ids(&[backdrop.as_str()]),
        Point::new(50.0, 50.0),
        &stamp(),
    );
    delete_elements(&mut d, &ids(&[backdrop.as_str()]), &stamp());
    assert_eq!(backdrop_index(&d), Some(0));
    assert_eq!(d.strokes[0].r#box.top_left(), Point::new(0.0, 0.0));
}

#[test]
fn backdrop_merge() {
    // Both devices had the strokes a; here a backdrop was set, there a stroke c added.
    let base = drawing_of(vec![ink("a", 0.0, 0.0)]);
    let known = merge_base(&base);
    let mut ours = base.clone();
    assert!(set_backdrop(&mut ours, &image(), &lecture(), &stamp()));
    let mut theirs = base.clone();
    theirs.strokes.push(ink("c", 200.0, 200.0));
    let merged = merge(&known, &ours, theirs);
    assert_eq!(backdrop_index(&merged), Some(0));
    assert_eq!(backdrop_source(&merged), Some(lecture()));
    assert_eq!(merged.strokes.len(), 3);
    assert!(merged.files.contains_key(&ours.strokes[0].file_id));
    // The picture of the merge still shows the slide.
    assert!(contains(
        &to_svg(&merged, &SvgOptions::default()),
        base64::encode(b"slajd-PNG-bajty").as_bytes()
    ));
}

#[test]
fn backdrops_of_both_sides() {
    // From the same strokes, here page 3 of the lecture was set as the backdrop, there page 4: one
    // backdrop at the bottom (the one set last), the strokes above — never one hidden under another.
    let rows: [(&str, bool, i64, i64, i32); 5] = [
        (
            "known base, theirs later",
            true,
            1_761_700_000_000,
            1_761_700_005_000,
            4,
        ),
        (
            "known base, ours later",
            true,
            1_761_700_009_000,
            1_761_700_005_000,
            3,
        ),
        (
            "known base, the same time: theirs",
            true,
            1_761_700_000_000,
            1_761_700_000_000,
            4,
        ),
        (
            "union, theirs later",
            false,
            1_761_700_000_000,
            1_761_700_005_000,
            4,
        ),
        (
            "union, ours later",
            false,
            1_761_700_009_000,
            1_761_700_005_000,
            3,
        ),
    ];
    for (name, known, ours_updated, theirs_updated, page) in rows {
        let base = drawing_of(vec![ink("a", 0.0, 0.0)]);
        let mut ours = base.clone();
        let path = lecture().path;
        assert!(
            set_backdrop(
                &mut ours,
                &image_of(b"strona-3", 2400, 1350, "image/png"),
                &BackdropSource {
                    path: path.clone(),
                    page: 3
                },
                &test_stamp(ours_updated)
            ),
            "{name}"
        );
        let mut other = test_stamp(theirs_updated);
        other.new_id = Some(Box::new(|| "tam".to_owned()));
        let mut theirs = base.clone();
        assert!(
            set_backdrop(
                &mut theirs,
                &image_of(b"strona-4", 2400, 1350, "image/png"),
                &BackdropSource { path, page: 4 },
                &other
            ),
            "{name}"
        );
        theirs.strokes.push(ink("c", 200.0, 200.0));
        let merge_from = || {
            if known {
                merge_base(&base)
            } else {
                MergeBase::default()
            }
        };
        let merged = merge(&merge_from(), &ours, theirs.clone());
        assert_eq!(backdrop_index(&merged), Some(0), "{name}");
        assert_eq!(
            backdrop_source(&merged).map(|s| s.page),
            Some(page),
            "{name}"
        );
        let backdrops = merged
            .strokes
            .iter()
            .filter(|s| s.r#type == ElementType::Image)
            .count();
        assert_eq!(backdrops, 1, "{name}");
        let ids: Vec<&str> = merged.strokes.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(&ids[1..], ["a", "c"], "{name}");
        // The other way round: the same backdrop stays.
        let back = merge(&merge_from(), &theirs, ours.clone());
        assert_eq!(
            backdrop_source(&back).map(|s| s.page),
            Some(if ours_updated == theirs_updated {
                3
            } else {
                page
            }),
            "{name}"
        );
    }
}

#[test]
fn reads_back_in_each_format() {
    let mut d = drawing_of(vec![ink("a", 0.0, 0.0)]);
    assert!(set_backdrop(&mut d, &image(), &lecture(), &stamp()));
    let svg = DrawingFile::default();
    assert!(reads_back(&svg, &d, 0));
    let json = DrawingFile {
        format: FileFormat::Excalidraw,
        ..DrawingFile::default()
    };
    assert!(reads_back(&json, &d, 0));
    let unwritable = DrawingFile {
        writable: false,
        ..DrawingFile::default()
    };
    assert!(!reads_back(&unwritable, &d, 0));
    // Past an eighth of the limit: written to know (here all of a 5 MB scene fits).
    let mut big = vec![b'x'; 5 * 1024 * 1024];
    for i in (0..big.len()).step_by(7) {
        big[i] = b'a' + (i % 26) as u8;
    }
    let file_id = d.strokes[0].file_id.clone();
    d.files.insert(
        file_id.as_str(),
        obj(vec![
            ("id", file_id.as_str().into()),
            ("mimeType", "image/png".into()),
            (
                "dataURL",
                format!(
                    "data:image/png;base64,{}",
                    String::from_utf8(big).unwrap_or_default()
                )
                .into(),
            ),
        ]),
    );
    assert!(scene_json(&d).len() > MAX_SCENE_BYTES / 8);
    assert!(reads_back(&svg, &d, 0));
    assert!(reads_back(&json, &d, 0));
    // More than a scene may hold: no format reads it.
    d.files.insert(
        "więcej",
        obj(vec![
            ("id", "więcej".into()),
            ("mimeType", "image/png".into()),
            ("dataURL", "y".repeat(MAX_SCENE_BYTES).into()),
        ]),
    );
    d.strokes.push(Element {
        r#type: ElementType::Image,
        id: "więcej".into(),
        file_id: "więcej".into(),
        r#box: Rect::new(0.0, 0.0, 10.0, 10.0),
        ..Element::default()
    });
    assert!(!reads_back(&svg, &d, 0));
    assert!(!reads_back(&json, &d, 0));
}

#[test]
fn reads_back_rejects_svg_over_container_limit() {
    let mut d = Drawing::default();
    d.strokes.push(Element {
        r#type: ElementType::Freedraw,
        id: "punkty".into(),
        simulate_pressure: true,
        points: vec![
            StrokePoint {
                x: 0.0,
                y: 0.0,
                pressure: 0.5,
            };
            500_001
        ],
        ..Element::default()
    });
    assert!(
        scene_json(&d).len() <= MAX_SCENE_BYTES / 8,
        "scene fits under the fast-path byte threshold yet exceeds MAX_SCENE_CONTAINERS"
    );
    let svg = DrawingFile::default();
    assert!(!reads_back(&svg, &d, 0));
}

#[test]
fn new_drawing_on_backdrop_rows() {
    let rows: [(&str, &[u8], &str, (i32, i32), String, i32, bool, PaperTheme); 5] = [
        (
            "PDF page: as the app",
            b"slajd-PNG-bajty",
            "image/png",
            (2400, 1350),
            lecture().path,
            3,
            true,
            PaperTheme::Auto,
        ),
        (
            "picture: light",
            "zdjęcie-JPEG".as_bytes(),
            "image/jpeg",
            (1600, 1200),
            "Załączniki/Tablica – ćwiczenia.jpg".into(),
            0,
            true,
            PaperTheme::Light,
        ),
        (
            "empty bytes",
            b"",
            "image/png",
            (10, 10),
            lecture().path,
            3,
            false,
            PaperTheme::Auto,
        ),
        (
            "no size",
            b"x",
            "image/png",
            (0, 0),
            lecture().path,
            3,
            false,
            PaperTheme::Auto,
        ),
        (
            "HTML is no picture",
            b"<b>",
            "text/html",
            (10, 10),
            lecture().path,
            1,
            false,
            PaperTheme::Auto,
        ),
    ];
    for (name, bytes, mime, (w, h), path, page, made, theme) in rows {
        let source = BackdropSource { path, page };
        let d = new_drawing_on_backdrop(&image_of(bytes, w, h, mime), &source, &stamp());
        assert_eq!(d.is_some(), made, "{name}");
        let Some(d) = d else { continue };
        assert_eq!(d.theme, theme, "{name}");
        assert_eq!(d.strokes.len(), 1, "{name}");
        assert_eq!(backdrop_index(&d), Some(0), "{name}");
        assert_eq!(backdrop_source(&d).as_ref(), Some(&source), "{name}");
        // Written and read back: the same backdrop, the same background.
        let back = parse_scene(&scene_json(&d)).unwrap_or_else(|| panic!("{name}: no scene"));
        assert_eq!(back.theme, theme, "{name}");
        assert_eq!(backdrop_source(&back).as_ref(), Some(&source), "{name}");
    }
}

#[test]
fn random_stamp_and_ids() {
    const ALPHABET: &str = "useandom-26T198340PX75pxJACKVERYMINDBUSHWOLF_GQZbfghjklqvwyzrict";
    let mut seen = HashSet::new();
    for _ in 0..1000 {
        let id = new_element_id();
        assert_eq!(id.chars().count(), 21, "{id}");
        assert!(id.chars().all(|c| ALPHABET.contains(c)), "{id}");
        seen.insert(id);
    }
    assert_eq!(seen.len(), 1000); // (126 random bits each)
    let s = random_edit_stamp(1_761_700_000_123);
    assert_eq!(s.now, 1_761_700_000_123);
    let (Some(random), Some(new_id)) = (&s.random, &s.new_id) else {
        panic!("the stamp has random numbers and ids");
    };
    for _ in 0..100 {
        let r = random();
        assert!((1..2_147_483_647u32).contains(&r), "{r}");
    }
    assert_eq!(new_id().chars().count(), 21);
    // A backdrop made with it gets such an id.
    let mut d = Drawing::default();
    assert!(set_backdrop(&mut d, &image(), &lecture(), &s));
    assert_eq!(d.strokes[0].id.chars().count(), 21);
    assert!(d.strokes[0].seed >= 1);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// `format_page_ranges` → `parse_page_ranges` gives the same pages (sorted, unique, those
    /// within the count, the first `limit`).
    #[test]
    fn page_ranges_round_trip(
        pages in proptest::collection::vec(-5i32..400, 0..80),
        count in 0i32..450,
        limit in 0i32..100,
    ) {
        let text = format_page_ranges(&pages);
        let mut expected: Vec<i32> = pages.iter().copied().filter(|&p| p >= 1 && p <= count).collect();
        expected.sort_unstable();
        expected.dedup();
        expected.truncate(usize::try_from(limit).unwrap_or(0));
        if count <= 0 {
            expected.clear();
        }
        prop_assert_eq!(parse_page_ranges(&text, count, limit), expected);
    }

    /// Pages already valid and within the cap read back exactly.
    #[test]
    fn page_ranges_read_back_exactly(pages in proptest::collection::btree_set(1i32..100_000, 0..60)) {
        let pages: Vec<i32> = pages.into_iter().collect();
        let text = format_page_ranges(&pages);
        prop_assert_eq!(parse_page_ranges(&text, 100_000, MAX_PAGES_PER_INSERT), pages);
    }
}
