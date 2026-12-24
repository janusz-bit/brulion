//! A drawing goes back into the `.excalidraw` or plugin file it was read from with every byte that
//! did not change, also of what Brulion does not know (`write_into_file`). The writers for whole
//! scenes (`write_drawing_file`) sort the keys, type the numbers anew, put foreign elements last
//! and drop deleted ones and unused files.

use brulion_drawing::drawingfile::*;
use brulion_drawing::lzstring;
use brulion_drawing::*;

const NOW: i64 = 1_790_000_000_000;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../../tests/data/drawing/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("missing fixture {path}: {e}"))
}

fn stamp(s: &mut Element) {
    s.version += 1;
    s.version_nonce = 7;
    s.updated = NOW;
}

/// `bytes` with `edit` made to its drawing.
fn edited(bytes: &[u8], edit: impl FnOnce(&mut Drawing)) -> Vec<u8> {
    let file = read_drawing_file(bytes).expect("a drawing");
    let mut drawing = file.drawing.clone();
    edit(&mut drawing);
    let written = write_into_file(bytes, &file, &drawing, NOW).expect("written");
    let read = read_drawing_file(&written).expect("reads back").drawing;
    let ids = |d: &Drawing| d.strokes.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&read), ids(&drawing));
    assert_eq!(read.foreign, drawing.foreign);
    written
}

fn edited_text(text: &str, edit: impl FnOnce(&mut Drawing)) -> String {
    String::from_utf8(edited(text.as_bytes(), edit)).expect("UTF-8")
}

fn stroke<'a>(d: &'a mut Drawing, id: &str) -> &'a mut Element {
    d.strokes
        .iter_mut()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no {id}"))
}

fn erase(d: &mut Drawing, id: &str) {
    let before = d.strokes.len();
    d.strokes.retain(|s| s.id != id);
    assert_eq!(d.strokes.len() + 1, before, "{id}");
}

fn line(id: &str) -> Element {
    Element {
        id: id.into(),
        r#type: ElementType::Freedraw,
        points: vec![
            StrokePoint {
                x: 1.0,
                y: 2.0,
                pressure: 0.5,
            },
            StrokePoint {
                x: 11.0,
                y: 7.5,
                pressure: 0.5,
            },
        ],
        color: "#112233".into(),
        width: 2.0,
        ..Element::default()
    }
}

fn label(id: &str, text: &str) -> Element {
    Element {
        id: id.into(),
        r#type: ElementType::Text,
        r#box: geom::Rect::new(1.0, 2.0, 60.0, 25.0),
        text: text.into(),
        original_text: text.into(),
        ..Element::default()
    }
}

/// Replaces the one `from` in `text`.
fn with(text: &str, from: &str, to: &str) -> String {
    assert_eq!(text.matches(from).count(), 1, "{from}");
    text.replace(from, to)
}

/// The scene's JSON in a plugin file's compressed block.
fn block(file: &[u8]) -> String {
    let text = std::str::from_utf8(file).expect("UTF-8");
    let (_, rest) = text.split_once("```compressed-json").expect("a block");
    let (block, _) = rest.split_once("```").expect("closed");
    lzstring::decompress_from_base64(block, usize::MAX).expect("a scene")
}

/// What no writer of whole scenes keeps: the order of the keys, how numbers and letters are typed,
/// elements of other kinds between the drawn ones, a deleted one, a file nobody shows, fields and
/// settings from elsewhere, a key written twice, a lone surrogate, no line break at the end.
const SCENE: &str = r##"{
  "type": "excalidraw",
  "zażółć": {"gęślą": [1.0, 2.50, 1e3]},
  "version": 2,
  "elements": [
    {
      "type": "frame",
      "id": "ramka",
      "name": "Łąka",
      "x": 0.0, "y": -0.0, "width": 1e2, "height": 50
    },
    {
      "y": 20.10,
      "x": 10.0,
      "id": "prostokąt",
      "type": "rectangle",
      "width": 30.123456789,
      "height": 40,
      "strokeColor": "#1E1E1E",
      "strokeWidth": 0.01,
      "fillStyle": "dots",
      "index": "a1",
      "version": 3,
      "version": 5,
      "link": "https:\/\/example.org\/\u017c\u00f3\u0142w",
      "customData": { "inny": "\ud800", "ile": 12345678901234567890 },
      "boundElements": [{"id":"strzałka", "type":"arrow"}, {"type": "laser", "id": "nieznany"}]
    },
    {"id":"ślad","type":"laser","x":"?","moc":9.0},
    {
      "id": "strzałka",
      "type": "arrow",
      "x": 1.005, "y": 2,
      "points": [[0.0, 0.0], [10.126, 5.50]],
      "endArrowhead": "crowfoot_many",
      "index": "a2"
    },
    {
      "id": "zdjęcie",
      "type": "image",
      "x": 5, "y": 5, "width": 10, "height": 10,
      "fileId": "plik-1",
      "index": "a3"
    },
    {
      "id": "dawno",
      "type": "ellipse",
      "isDeleted": true,
      "x": 1, "y": 1, "version": 9
    }
  ],
  "appState": {
    "gridSize": 20.0,
    "theme": "dark",
    "viewBackgroundColor": "#FFFFFF"
  },
  "files": {
    "plik-1": {"id": "plik-1", "mimeType": "image/png", "dataURL": "data:image/png;base64,AA=="},
    "niczyj": {"created": 1.0}
  }
}"##;

#[test]
fn a_file_saved_unchanged_is_the_same_file() {
    for name in [
        "excalidraw_mixed.excalidraw",
        "excalidraw_shapes.excalidraw",
        "excalidraw_freedraw.excalidraw",
        "obsidian_mixed.excalidraw.md",
        "obsidian_frame.excalidraw.md",
        "obsidian_json.excalidraw.md",
        "obsidian_crlf.excalidraw.md",
        "obsidian_commented.excalidraw.md",
        "obsidian_freedraw.excalidraw.md",
    ] {
        let bytes = fixture(name);
        assert!(edited(&bytes, |_| {}) == bytes, "{name}");
    }
    let compact = SCENE.lines().map(str::trim).collect::<String>();
    for text in [
        SCENE.to_owned(),
        SCENE.replace('\n', "\r\n"),
        format!("\u{feff}\n {SCENE}\n\n"),
        compact,
        r#"{"type":"excalidraw"}"#.to_owned(),
        r#"{ "type": "excalidraw", "elements": [ ], "files": null }"#.to_owned(),
    ] {
        assert_eq!(edited_text(&text, |_| {}), text);
    }
}

/// In every fixture: a new colour of one element changes the four lines that say it, whatever else
/// is in the file.
#[test]
fn a_changed_element_changes_only_the_lines_of_the_change() {
    for name in [
        "excalidraw_mixed.excalidraw",
        "excalidraw_shapes.excalidraw",
        "obsidian_mixed.excalidraw.md",
        "obsidian_frame.excalidraw.md",
        "obsidian_json.excalidraw.md",
        "obsidian_crlf.excalidraw.md",
        "obsidian_commented.excalidraw.md",
    ] {
        let bytes = fixture(name);
        let drawing = read_drawing_file(&bytes).expect(name).drawing;
        assert!(!drawing.strokes.is_empty(), "{name}");
        for s in &drawing.strokes {
            let written = edited(&bytes, |d| {
                let s = stroke(d, &s.id);
                s.color = "#0b7285".into();
                stamp(s);
            });
            let (before, after) = if bytes.windows(12).any(|w| w == b"```compresse") {
                let around = |file: &[u8]| {
                    let text = String::from_utf8(file.to_vec()).expect("UTF-8");
                    let (head, rest) = text.split_once("```compressed-json").expect("block");
                    (
                        head.to_owned(),
                        rest.split_once("```").expect("end").1.to_owned(),
                    )
                };
                assert_eq!(around(&written), around(&bytes), "{name} {}", s.id);
                (block(&bytes), block(&written))
            } else {
                (
                    String::from_utf8(bytes.clone()).expect("UTF-8"),
                    String::from_utf8(written).expect("UTF-8"),
                )
            };
            assert_eq!(before.lines().count(), after.lines().count(), "{name}");
            let changed: Vec<&str> = before
                .split('\n')
                .zip(after.split('\n'))
                .filter(|(a, b)| a != b)
                .map(|(_, b)| b.trim().split(':').next().unwrap_or(""))
                .collect();
            let mut expected = vec![
                "\"strokeColor\"",
                "\"version\"",
                "\"versionNonce\"",
                "\"updated\"",
            ];
            let mut found = changed.clone();
            expected.sort_unstable();
            found.sort_unstable();
            assert_eq!(found, expected, "{name} {}", s.id);
        }
    }
}

#[test]
fn what_brulion_does_not_know_stays_where_it_is() {
    // Moved and recoloured. The width Brulion does not draw (0.01) and the fill it does not know
    // stay, and so does what it reads rounder (30.123456789).
    let moved = edited_text(SCENE, |d| {
        let s = stroke(d, "prostokąt");
        s.r#box.x = 12.5;
        s.color = "#0b7285".into();
        stamp(s);
    });
    let mut expected = with(SCENE, "\"x\": 10.0,", "\"x\": 12.5,");
    expected = with(&expected, "#1E1E1E", "#0b7285");
    expected = with(&expected, "\"version\": 5,", "\"version\": 6,");
    expected = with(
        &expected,
        "\"id\": \"nieznany\"}]\n",
        "\"id\": \"nieznany\"}],\n      \"updated\": 1790000000000,\n      \"versionNonce\": 7\n",
    );
    assert_eq!(moved, expected);

    // One point of a line: the other as it was typed.
    let bent = edited_text(SCENE, |d| {
        let s = stroke(d, "strzałka");
        s.points[1].y = 30.0;
        stamp(s);
    });
    assert!(
        bent.contains("\"points\": [[0.0, 0.0], [10.126, 28]],"),
        "{bent}"
    );
    assert!(
        bent.contains("\"endArrowhead\": \"crowfoot_many\","),
        "{bent}"
    );

    // Erased: with the picture's data, which nothing shows any more. The file nobody showed stays.
    let erased = edited_text(SCENE, |d| erase(d, "zdjęcie"));
    let from = SCENE
        .find("    {\n      \"id\": \"zdjęcie\"")
        .expect("there");
    let to = SCENE.find("    {\n      \"id\": \"dawno\"").expect("there");
    let mut expected = format!("{}{}", &SCENE[..from], &SCENE[to..]);
    let from = expected.find("    \"plik-1\": {").expect("there");
    let to = expected.find("    \"niczyj\"").expect("there");
    expected.replace_range(from..to, "");
    assert_eq!(erased, expected);

    // A new one after the last drawn one, in the file's layout.
    let drawn = edited_text(SCENE, |d| d.strokes.push(line("nowa")));
    let at = SCENE.find("    {\n      \"id\": \"dawno\"").expect("there");
    let at = at + SCENE[at..].find("}\n").expect("closed") + 1;
    assert_eq!(drawn[..at], SCENE[..at]);
    assert!(
        drawn[at..].starts_with(",\n    {\n      \"angle\": 0,\n"),
        "{drawn}"
    );
    assert!(drawn.ends_with(&SCENE[at..]), "{drawn}");
}

/// The reader takes a negative size, and points that do not start at 0, 0. Such an element, moved,
/// got its new `x` beside the old size or points: it was somewhere else when the file was read.
#[test]
fn an_element_whose_place_the_file_says_another_way_is_where_it_was_moved() {
    let text = r##"{"type":"excalidraw","elements":[
        {"id":"ramka","type":"rectangle","x":450.0,"y":160,"width":-150,"height":-120.0,"link":"[[Łąka]]"},
        {"id":"słupek","type":"ellipse","x":50,"y":10,"width":20.0,"height":-5},
        {"id":"kreska","type":"line","x":100.0,"y":100,"points":[[40,30],[90,30.0]],"width":50,"height":0},
        {"id":"ślad","type":"freedraw","x":10,"y":10,"points":[[5.0,0],[15,8]],"lastCommittedPoint":[15,8]},
        {"id":"prosta","type":"line","x":1.0,"y":2.0,"points":[[0.0,0.0],[7.0,0.0]],"width":7.0}
    ]}"##;
    assert_eq!(edited_text(text, |_| {}), text);
    let place = |s: &Element| {
        let at = |v: f64| (v * 100.0).round() / 100.0;
        let points = s.points.iter().map(|p| (at(p.x), at(p.y)));
        let r = if has_points(s.r#type) {
            geom::Rect::default()
        } else {
            s.r#box
        };
        (r.x, r.y, r.w, r.h, points.collect::<Vec<_>>())
    };
    let read = |text: &str| read_drawing_file(text.as_bytes()).expect("read").drawing;
    for id in ["ramka", "słupek", "kreska", "ślad", "prosta"] {
        let recoloured = edited_text(text, |d| {
            let s = stroke(d, id);
            s.color = "#0b7285".into();
            stamp(s);
        });
        // Not moved: its place stays as it was typed.
        for (old, new) in text.lines().zip(recoloured.lines()) {
            let old = old.trim_end_matches([',', '}']);
            assert!(new.starts_with(old), "{id}: {new}");
        }
        for (dx, dy) in [(120.5, 0.0), (0.0, -7.25), (30.0, 40.0)] {
            let mut expected = None;
            let moved = edited_text(text, |d| {
                let s = stroke(d, id);
                s.r#box.x += dx;
                s.r#box.y += dy;
                for p in &mut s.points {
                    p.x += dx;
                    p.y += dy;
                }
                stamp(s);
                expected = Some(place(s));
            });
            let after = read(&moved);
            let s = after.strokes.iter().find(|s| s.id == id).expect(id);
            assert_eq!(Some(place(s)), expected, "{id}: {moved}");
            for s in read(text).strokes.iter().filter(|s| s.id != id) {
                let same = after.strokes.iter().find(|t| t.id == s.id);
                assert_eq!(same, Some(s), "{id}: {moved}");
            }
        }
    }
    // One in the usual form gets the new `x` alone.
    let moved = edited_text(text, |d| {
        let s = stroke(d, "prosta");
        s.points.iter_mut().for_each(|p| p.x += 2.0);
        stamp(s);
    });
    assert!(
        moved.contains(r#""x":3,"y":2.0,"points":[[0.0,0.0],[7.0,0.0]],"width":7.0"#),
        "{moved}"
    );
}

#[test]
fn a_scene_on_one_line_stays_on_one_line() {
    let text = r##"{"type":"excalidraw","elements":[{"id":"a","type":"ellipse","x":1.0,"y":2.0,"width":3.0,"height":4.0,"version":1}],"inne":[1.0]}"##;
    let written = edited_text(text, |d| {
        d.strokes.push(line("nowa"));
        d.paper = "#fffce8".into();
    });
    let (head, tail) = text.split_at(text.find("],\"inne\"").expect("there"));
    assert!(
        written.starts_with(&format!("{head},{{\"angle\":0,")),
        "{written}"
    );
    let tail = tail.strip_suffix('}').expect("closed");
    assert!(
        written.ends_with(&format!(
            "}}{tail},\"appState\":{{\"viewBackgroundColor\":\"#fffce8\"}}}}"
        )),
        "{written}"
    );
    // The last element erased, and a first one in an empty list.
    let empty = edited_text(text, |d| d.strokes.clear());
    assert!(empty.contains("\"elements\":[],\"inne\""), "{empty}");
    let again = edited_text(&empty, |d| d.strokes.push(line("nowa")));
    assert!(again.contains("\"elements\":[{\"angle\":0,"), "{again}");
    // No list at all.
    let bare = edited_text("{\n \"type\": \"excalidraw\"\n}\n", |d| {
        d.strokes.push(line("nowa"));
    });
    assert!(
        bare.starts_with("{\n \"type\": \"excalidraw\",\n \"elements\": [\n  {\n   \"angle\": 0,"),
        "{bare}"
    );
    assert!(bare.ends_with("\n  }\n ]\n}\n"), "{bare}");
}

#[test]
fn reordered_elements_take_what_followed_them_and_leave_out_the_indices() {
    let written = edited_text(SCENE, |d| {
        let front = d.strokes.remove(0);
        d.strokes.push(front);
    });
    let place = |id: &str| {
        written
            .find(&format!("\"{id}\","))
            .unwrap_or_else(|| panic!("{id}"))
    };
    let mut order = ["ramka", "strzałka", "zdjęcie", "dawno", "prostokąt"].map(place);
    let ordered = order;
    order.sort_unstable();
    assert_eq!(order, ordered, "{written}");
    assert!(place("prostokąt") < written.find("\"laser\",\"x\":\"?\"").expect("ślad"));
    assert!(!written.contains("\"index\""), "{written}");
    // Without a new order they stay, beside elements that have none.
    let added = edited_text(SCENE, |d| d.strokes.insert(1, line("nowa")));
    for index in ["a1", "a2", "a3"] {
        assert!(
            added.contains(&format!("\"index\": \"{index}\"")),
            "{added}"
        );
    }
}

#[test]
fn a_shape_let_go_of_an_erased_arrow_keeps_what_else_is_bound_to_it() {
    let written = edited_text(SCENE, |d| {
        erase(d, "strzałka");
        let s = stroke(d, "prostokąt");
        s.bound_ids.push("nowa".into());
        s.color = "#0b7285".into();
        stamp(s);
        d.strokes.push(line("nowa"));
    });
    assert!(
        written.contains("\"boundElements\": [{\"type\": \"laser\", \"id\": \"nieznany\"}, {"),
        "{written}"
    );
    assert!(!written.contains("\"strzałka\""), "{written}");
}

#[test]
fn a_plugin_file_keeps_an_erased_element_as_a_deleted_one_in_its_place() {
    let around = |scene: &str| {
        format!(
            "---\r\nexcalidraw-plugin: raw\r\nmoje: [żółw, 1.0]\r\n---\r\nTył karty: jaźń\r\n# Excalidraw Data\r\n## Text Elements\r\nŹdźbło [[Łąka|łąki]] ^napis--1\r\n\r\nDrugi ^napis--2\r\n\r\n%%\r\n## Drawing\r\n```json\r\n{scene}\r\n```\r\n%%\r\nDopisane później\r\n"
        )
    };
    let scene = "{\r\n\t\"type\": \"excalidraw\",\r\n\t\"elements\": [\r\n\t\t{\"id\":\"napis--1\",\"type\":\"text\",\"x\":1.0,\"y\":2.0,\"text\":\"Źdźbło łąki\",\"rawText\":\"Źdźbło [[Łąka|łąki]]\",\"version\":4,\"link\":\"[[Łąka]]\"},\r\n\t\t{\"id\":\"ramka\",\"type\":\"frame\",\"x\":0.0},\r\n\t\t{\"id\":\"napis--2\",\"type\":\"text\",\"x\":1.0,\"y\":9.0,\"text\":\"Drugi\",\"version\":2}\r\n\t]\r\n}";
    let file = around(scene);
    let erased = edited_text(&file, |d| erase(d, "napis--1"));
    let nonce = erased
        .split_once("\"versionNonce\": ")
        .expect("a nonce")
        .1
        .split(['}', ','])
        .next()
        .expect("a number")
        .trim();
    let expected = with(
        &file,
        "\"version\":4,\"link\":\"[[Łąka]]\"}",
        &format!(
            "\"version\":5,\"link\":\"[[Łąka]]\",\"isDeleted\": true,\"updated\": {NOW},\"versionNonce\": {nonce}}}"
        ),
    );
    let expected = with(&expected, "Źdźbło [[Łąka|łąki]] ^napis--1\r\n\r\n", "");
    assert_eq!(erased, expected);

    // Drawn again (an undo after the save): newer than its deletion, or the plugin's open view
    // would take it for deleted.
    let again = edited_text(&erased, |d| {
        d.strokes.insert(0, label("napis--1", "Źdźbło"))
    });
    assert_eq!(again.matches("\"napis--1\"").count(), 1, "{again}");
    assert!(again.contains("\"version\": 6,"), "{again}");
    // As it was before: the deleted one goes on, with the link and all else it holds.
    let mut before = read_drawing_file(file.as_bytes())
        .expect("read")
        .drawing
        .strokes
        .remove(0);
    stamp(&mut before);
    let back = edited_text(&erased, |d| d.strokes.insert(0, before));
    let mut expected = with(&erased, "\"version\":5,", "\"version\":6,");
    expected = with(&expected, "\"isDeleted\": true", "\"isDeleted\": false");
    expected = with(&expected, nonce, "7");
    assert_eq!(back, expected);

    // Another text: also in its entry, with the file's line breaks.
    let changed = edited_text(&file, |d| {
        let s = stroke(d, "napis--2");
        s.text = "Ćma\ni żuk".into();
        s.original_text = s.text.clone();
        stamp(s);
    });
    assert!(
        changed.contains("\r\n\r\nĆma\r\ni żuk ^napis--2\r\n\r\n%%"),
        "{changed}"
    );
    assert!(changed.contains("\"text\":\"Ćma\\ni żuk\","), "{changed}");
    assert!(
        changed.contains("\"rawText\": \"Ćma\\ni żuk\""),
        "{changed}"
    );
    assert!(
        changed.contains("Źdźbło [[Łąka|łąki]] ^napis--1"),
        "{changed}"
    );
}

#[test]
fn a_compressed_block_changes_as_its_json_does() {
    let bytes = fixture("obsidian_mixed.excalidraw.md");
    let id = read_drawing_file(&bytes).expect("read").drawing.strokes[0]
        .id
        .clone();
    let written = edited(&bytes, |d| {
        erase(d, &id);
        d.strokes.push(line("nowa-linia"));
    });
    let (before, after) = (block(&bytes), block(&written));
    // The erased one is deleted in its place, the new one comes last, the rest is as it was.
    let last = before.find("\n\t],").expect("the elements end");
    let changed: Vec<&str> = before[..last]
        .lines()
        .zip(after.lines())
        .filter(|(a, b)| a != b)
        .map(|(_, b)| b.trim().split(':').next().unwrap_or(""))
        .collect();
    let mut expected = [
        "\"version\"",
        "\"versionNonce\"",
        "\"isDeleted\"",
        "\"updated\"",
    ];
    let mut found = changed.clone();
    expected.sort_unstable();
    found.sort_unstable();
    // (The comma after what was the last element is the line's that follows it.)
    assert_eq!(found, [&expected[..], &["},"]].concat(), "{changed:?}");
    assert!(after.contains("\n\t\t\t\"id\": \"nowa-linia\",\n"));
    assert!(after.ends_with(&before[last..]));
    // In lines of 256 characters with an empty one between, as the plugin writes them.
    let text = String::from_utf8(written).expect("UTF-8");
    let (_, rest) = text.split_once("```compressed-json\n").expect("a block");
    let lines: Vec<&str> = rest
        .split_once("\n```")
        .expect("end")
        .0
        .split("\n\n")
        .collect();
    let (last, whole) = lines.split_last().expect("lines");
    assert!(whole.iter().all(|l| l.len() == 256) && last.len() <= 256);
}

#[test]
fn the_oldest_form_of_the_plugin_is_written_only_as_a_copy_in_a_later_one() {
    let bytes = fixture("obsidian_legacy.excalidraw.md");
    let theirs = String::from_utf8(bytes.clone()).expect("UTF-8");
    let scene = theirs
        .lines()
        .find(|l| l.starts_with('{'))
        .expect("a scene");
    let theirs = with(
        &theirs,
        "# Text Elements\n",
        "Tył karty: zażółć gęślą jaźń\n# Text Elements\nŹdźbło [[Łąka]] ^napis--1\n\n# Embedded files\na1b2c3d4e5f6: [[Ogród.png|200]]\n\n",
    );
    for theirs in [
        theirs.clone(),
        theirs.replace('\n', "\r\n"),
        with(&theirs, "}\n%%", "}%%"),
        with(&theirs, "}\n%%", "}"),
    ] {
        let file = read_drawing_file(theirs.as_bytes()).expect("read");
        assert!(!file.writable);
        let write = |d: &Drawing| write_into_file(theirs.as_bytes(), &file, d, NOW);
        assert_eq!(write(&file.drawing), None);

        let copy = |edit: fn(&mut Drawing)| {
            let mut drawing = file.drawing.clone();
            edit(&mut drawing);
            let copy = write_copy(theirs.as_bytes(), &file, &drawing, NOW).expect("a copy");
            let read = read_drawing_file(&copy).expect("reads back");
            assert!(read.writable);
            assert_eq!(read.drawing.strokes.len(), drawing.strokes.len());
            let links = excalidrawmd::embedded_files(&copy);
            assert_eq!(links[0].link, "Ogród.png", "{links:?}");
            copy
        };
        let (head, tail) = theirs.split_once(scene).expect("the scene");
        let eol = if head.contains('\r') { "\r\n" } else { "\n" };
        let same = copy(|_| {});
        assert_eq!(block(&same), scene);
        let more = copy(|d| d.strokes.push(line("nowa-linia")));
        let (before, _) = block(&more).split_once(r#","appState""#).map_or_else(
            || panic!("no appState"),
            |(a, b)| (a.to_owned(), b.to_owned()),
        );
        assert!(before.contains(r#""id":"nowa-linia""#), "{before}");
        for copy in [same, more] {
            let copy = String::from_utf8(copy).expect("UTF-8");
            assert!(copy.starts_with(&format!("{head}```compressed-json{eol}")));
            let (_, after) = copy.rsplit_once("```").expect("closed");
            assert_eq!(after.trim_start(), tail.trim_start(), "{copy}");
            assert!(after.is_empty() || after.starts_with(eol), "{copy}");
        }
    }
}

#[test]
fn a_new_file_reads_back_and_a_plugin_file_is_as_the_plugin_makes_it() {
    let mut drawing = read_drawing_file(&fixture("excalidraw_shapes.excalidraw"))
        .expect("read")
        .drawing;
    drawing.strokes.push(line("nowa"));
    // An id too short for an entry, held by a shape.
    let mut shape = Element {
        id: "s".into(),
        r#type: ElementType::Rectangle,
        r#box: geom::Rect::new(0.0, 0.0, 90.0, 40.0),
        ..Element::default()
    };
    shape.bound_ids.push("t".into());
    let mut text = label("t", "Żółw \"i\" jaźń");
    text.container_id = "s".into();
    // An arrow bound to it at both ends.
    let arrow = Element {
        id: "strzałka".into(),
        r#type: ElementType::Arrow,
        start_bound: "t".into(),
        end_bound: "t".into(),
        ..line("strzałka")
    };
    drawing.strokes.extend([arrow, shape, text]);
    for format in [
        FileFormat::Svg,
        FileFormat::Excalidraw,
        FileFormat::ExcalidrawMarkdown,
    ] {
        let bytes = new_drawing_file(format, &drawing);
        let file = read_drawing_file(&bytes).expect("reads back");
        assert_eq!(file.format, format);
        assert!(file.writable);
        assert_eq!(file.drawing.strokes.len(), drawing.strokes.len());
        assert_eq!(file.drawing.files, drawing.files);
        assert!(edited(&bytes, |_| {}) == bytes, "{format:?}");
    }
    let bytes = new_drawing_file(FileFormat::ExcalidrawMarkdown, &drawing);
    let theirs = String::from_utf8(fixture("obsidian_freedraw.excalidraw.md")).expect("UTF-8");
    let mine = String::from_utf8(bytes.clone()).expect("UTF-8");
    let head = |file: &str| {
        let (front, rest) = file.split_once("'Saving'\n").expect("the plugin's line");
        let data = rest.split_once("# Excalidraw Data").expect("data").1;
        (
            front.to_owned(),
            data.split_once("```").expect("a block").0.to_owned(),
        )
    };
    assert_eq!(head(&mine).0, head(&theirs).0);
    assert_eq!(head(&mine).1, "\n\n## Text Elements\n%%\n## Drawing\n");
    assert!(mine.ends_with("```\n%%"));

    let read = read_drawing_file(&bytes).expect("read").drawing;
    let text = read.strokes.last().expect("the text");
    assert_eq!(text.id.len(), 8, "{}", text.id);
    assert_eq!(text.id, excalidrawmd::plugin_text_id("t"));
    assert_eq!(
        text.element.value("rawText").as_str(),
        Some("Żółw \"i\" jaźń")
    );
    assert_eq!(text.container_id, "s");
    let shape = &read.strokes[read.strokes.len() - 2];
    assert_eq!(shape.bound_ids, [text.id.as_str()]);
    let arrow = &read.strokes[read.strokes.len() - 3];
    assert_eq!([&arrow.start_bound, &arrow.end_bound], [&text.id, &text.id]);
    // One long enough is the plugin's to change.
    assert_eq!(excalidrawmd::plugin_text_id("ąćęłńóśź"), "ąćęłńóśź");
    // Also of a text new to a file that is there.
    let more = edited_ids(&bytes, label("u", "Ćma"));
    assert_eq!(more, excalidrawmd::plugin_text_id("u"));
}

/// A text gets an id the plugin's entries can have; the shape that holds it and the arrow that ends
/// at it are in the file already.
#[test]
fn a_text_put_on_a_shape_of_a_plugin_file_is_the_one_the_shape_names() {
    let mut drawing = Drawing::default();
    let shape = |id: &str| Element {
        id: id.into(),
        r#type: ElementType::Rectangle,
        r#box: geom::Rect::new(0.0, 0.0, 90.0, 40.0),
        ..Element::default()
    };
    let arrow = Element {
        r#type: ElementType::Arrow,
        ..line("strzałka")
    };
    // (A text of the file with a short id of its own keeps it, and what is bound to it.)
    let mut held = shape("ramka-2");
    held.bound_ids.push("stary".into());
    let mut old = label("stary", "Łąka");
    old.container_id = "ramka-2".into();
    drawing.strokes.extend([shape("ramka-1"), arrow, held, old]);
    let plugin = |scene: &str| {
        format!(
            "---\nexcalidraw-plugin: parsed\n---\n# Excalidraw Data\n## Text Elements\nŁąka ^stary\n\n%%\n## Drawing\n```json\n{scene}\n```\n%%"
        )
    };
    let scene = String::from_utf8(new_drawing_file(FileFormat::Excalidraw, &drawing));
    let bytes = plugin(&scene.expect("UTF-8")).into_bytes();

    let file = read_drawing_file(&bytes).expect("a drawing");
    let mut drawing = file.drawing.clone();
    let mut text = label("t", "Żółw");
    text.container_id = "ramka-1".into();
    drawing.strokes.push(text);
    stroke(&mut drawing, "ramka-1").bound_ids.push("t".into());
    stamp(stroke(&mut drawing, "ramka-1"));
    stroke(&mut drawing, "strzałka").end_bound = "t".into();
    stamp(stroke(&mut drawing, "strzałka"));
    let written = write_into_file(&bytes, &file, &drawing, NOW).expect("written");
    let mut read = read_drawing_file(&written).expect("reads back").drawing;
    let id = excalidrawmd::plugin_text_id("t").into_owned();
    assert_eq!(stroke(&mut read, &id).container_id, "ramka-1");
    assert_eq!(stroke(&mut read, "ramka-1").bound_ids, [id.as_str()]);
    assert_eq!(stroke(&mut read, "strzałka").end_bound, id);
    assert_eq!(stroke(&mut read, "ramka-2").bound_ids, ["stary"]);
    assert_eq!(stroke(&mut read, "stary").container_id, "ramka-2");
}

fn edited_ids(bytes: &[u8], added: Element) -> String {
    let file = read_drawing_file(bytes).expect("a drawing");
    let mut drawing = file.drawing.clone();
    drawing.strokes.push(added);
    let written = write_into_file(bytes, &file, &drawing, NOW).expect("written");
    let read = read_drawing_file(&written).expect("reads back").drawing;
    read.strokes.last().expect("the last").id.clone()
}
