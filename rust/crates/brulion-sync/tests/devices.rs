//! tst_sync_devices: two devices syncing through one server — edits, deletions, concurrent
//! journal appends, real conflicts (text and binary), drawings and canvases changed on both
//! devices, first sync with content on both sides, the vault config and the dictionary, line
//! endings, parallel transfers, files that are not UTF-8, failing conflict uploads, renames.
//! (The NFD-spelled folder's row waits for the WebDAV client's port: the server's spellings are
//! its business.)

mod common;

use std::collections::BTreeMap;
use std::rc::Rc;

use brulion_drawing::drawingfile::{FileFormat, read_drawing_file, write_drawing_file};
use brulion_drawing::stroke::StrokePoint;
use brulion_drawing::svgwrite::{SvgOptions, to_svg};
use brulion_drawing::{Drawing, Element};
use brulion_qtjson::{Value, parse};
use brulion_sync::*;
use brulion_vault::config::VAULT_DICTIONARY_PATH;
use brulion_vault::{ChangeSource, ChangeType};
use common::engine::*;

const STAMP: &str = "20261014-100000";

struct Pair {
    server: Rc<MemServer>,
    a: Device,
    b: Device,
}

impl Pair {
    fn new(a: &[(&str, &[u8])], b: &[(&str, &[u8])]) -> Self {
        Self::with(a, b, ServerOptions::default())
    }
    fn with(a: &[(&str, &[u8])], b: &[(&str, &[u8])], options: ServerOptions) -> Self {
        let server = MemServer::with_options(&EventLoop::new(), &TestClock::default(), options);
        let a = Device::new(&server, "laptop", a);
        let b = Device::new(&server, "telefon", b);
        Self { server, a, b }
    }
}

fn conflict_copies(d: &Device) -> Vec<String> {
    d.files()
        .keys()
        .filter(|p| p.contains(".conflict-"))
        .cloned()
        .collect()
}

fn read_bytes(d: &Device, path: &str) -> Vec<u8> {
    d.vault.borrow_mut().read_binary(path).unwrap_or_default()
}

fn drawing_svg(ids: &[&str], foreign: Vec<Value>) -> String {
    let mut d = Drawing::default();
    for id in ids {
        let last = id.chars().last().unwrap() as u32;
        let y = 50.0 + 40.0 * f64::from(last % 12);
        d.strokes.push(Element {
            id: (*id).to_owned(),
            points: vec![
                StrokePoint {
                    x: 100.0,
                    y,
                    pressure: 0.5,
                },
                StrokePoint {
                    x: 200.0,
                    y: y + 10.0,
                    pressure: 0.5,
                },
                StrokePoint {
                    x: 300.0,
                    y,
                    pressure: 0.5,
                },
            ],
            ..Element::default()
        });
    }
    d.foreign = foreign;
    String::from_utf8(to_svg(&d, &SvgOptions::default())).unwrap()
}

fn drawing_ids(text: &str) -> Vec<String> {
    match read_drawing_file(text.as_bytes()) {
        Ok(file) => file.drawing.strokes.iter().map(|s| s.id.clone()).collect(),
        Err(_) => vec!["<no drawing>".to_owned()],
    }
}

const CP1250: &[u8] = b"\x5a\x61\xbf\xf3\xb3\xe6\x20\x67\xea\x9c\x6c\xb9\x0a";

fn map(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[test]
fn propagates_create_edit_and_delete() {
    let p = Pair::new(
        &[("Strona.md", b"v1\n"), ("Zażółć.md", "ź\n".as_bytes())],
        &[],
    );
    p.a.sync();
    assert_eq!(counts(&p.b.sync()), c(0, 2, 0, 0, 0, 0, 0));
    assert_eq!(
        p.b.files(),
        map(&[("Strona.md", "v1\n"), ("Zażółć.md", "ź\n")])
    );
    assert!(p.b.write("Strona.md", "v2 z telefonu\n"));
    assert!(p.b.write("folder/Nowa.md", "nowa\n"));
    assert!(p.b.remove("Zażółć.md"));
    assert_eq!(counts(&p.b.sync()), c(2, 0, 0, 1, 0, 0, 0));
    assert_eq!(counts(&p.a.sync()), c(0, 2, 1, 0, 0, 0, 0));
    let expected = map(&[
        ("Strona.md", "v2 z telefonu\n"),
        ("folder/Nowa.md", "nowa\n"),
    ]);
    assert_eq!(p.a.files(), expected);
    assert_eq!(p.a.trash(), vec![".trash/Zażółć.md"]);
    assert_eq!(p.server.files(FOLDER), expected);
    assert_eq!(counts(&p.a.sync()), Counts::default());
    assert_eq!(counts(&p.b.sync()), Counts::default());
}

#[test]
fn journal_appends_on_both_devices_merge_without_a_conflict() {
    let journal = "journals/2026-10-14.md";
    let p = Pair::new(&[(journal, b"- 08:00 kawa\n")], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.write(journal, "- 08:00 kawa\n- 09:00 spotkanie z Łucją\n"));
    assert!(p.b.write(journal, "- 08:00 kawa\n- 12:30 obiad: żurek\n"));
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(counts(&p.b.sync()), c(0, 0, 0, 0, 1, 0, 0));
    let merged = "- 08:00 kawa\n- 12:30 obiad: żurek\n- 09:00 spotkanie z Łucją\n";
    assert_eq!(p.b.read(journal), merged);
    assert_eq!(
        p.server.text(&format!("{FOLDER}/{journal}")).as_deref(),
        Some(merged)
    );
    assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(p.a.read(journal), merged);
    assert_eq!(counts(&p.a.sync()), Counts::default());
    assert_eq!(counts(&p.b.sync()), Counts::default());
}

#[test]
fn merges_edits_of_different_parts() {
    let p = Pair::new(
        &[(
            "n.md",
            "# Tytuł\n\nakapit 1\n\nakapit 2\n\nakapit 3\n".as_bytes(),
        )],
        &[],
    );
    p.a.sync();
    p.b.sync();
    assert!(p.a.write(
        "n.md",
        "# Tytuł zmieniony\n\nakapit 1\n\nakapit 2\n\nakapit 3\n"
    ));
    assert!(p.b.write(
        "n.md",
        "# Tytuł\n\nakapit 1\n\nakapit 2\n\nakapit 3 — poprawiony\n"
    ));
    p.a.sync();
    assert_eq!(counts(&p.b.sync()), c(0, 0, 0, 0, 1, 0, 0));
    p.a.sync();
    let expected = "# Tytuł zmieniony\n\nakapit 1\n\nakapit 2\n\nakapit 3 — poprawiony\n";
    assert_eq!(p.a.read("n.md"), expected);
    assert_eq!(p.b.read("n.md"), expected);
}

#[test]
fn a_real_conflict_keeps_both_versions() {
    let p = Pair::new(&[("Zakupy.md", b"- [ ] chleb\n")], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.write("Zakupy.md", "- [ ] chleb razowy\n"));
    assert!(p.b.write("Zakupy.md", "- [ ] chleb żytni\n"));
    p.a.sync();
    let rb = p.b.sync();
    let copy = format!("Zakupy.conflict-telefon-{STAMP}.md");
    assert_eq!(counts(&rb), c(0, 0, 0, 0, 0, 1, 0));
    assert_eq!(rb.conflicts, vec!["Zakupy.md"]);
    assert_eq!(rb.conflict_copies, vec![copy.clone()]);
    let expected = map(&[
        ("Zakupy.md", "- [ ] chleb żytni\n"),
        (&copy, "- [ ] chleb razowy\n"),
    ]);
    assert_eq!(p.b.files(), expected);
    assert_eq!(p.server.files(FOLDER), expected);
    assert_eq!(counts(&p.a.sync()), c(0, 2, 0, 0, 0, 0, 0));
    assert_eq!(p.a.files(), expected);
    assert_eq!(counts(&p.a.sync()), Counts::default());
    assert_eq!(counts(&p.b.sync()), Counts::default());
}

#[test]
fn excalidraw_drawings_merge_element_by_element() {
    let plugin = "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\nNotatka z tyłu: ąćęłńóśźż\n\n# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```json\n";
    let rows = [
        (
            "Excalidraw/Szkic ćwiczeń.excalidraw.md",
            plugin,
            true,
            false,
            true,
        ),
        ("Szkic.excalidraw.md", plugin, true, true, true),
        ("Szkic źdźbła.excalidraw.md", plugin, true, false, false),
        (
            "Notatka.md",
            "---\ntytul: Szkic\n---\n```json\n",
            false,
            false,
            true,
        ),
    ];
    for (path, head, drawing, crlf, versioned) in rows {
        let scene = |x1: i32, x2: i32| {
            let mut elements = String::new();
            for i in 0..2 {
                let x = if i == 0 { x1 } else { x2 };
                let version = if versioned && x != (if i == 0 { 0 } else { 100 }) {
                    2
                } else {
                    1
                };
                elements += &format!(
                    "\t\t{{\n\t\t\t\"id\": \"e{i}\",\n\t\t\t\"type\": \"rectangle\",\n\t\t\t\"x\": {x},\n\t\t\t\"y\": 10,\n\t\t\t\"width\": 40,\n\t\t\t\"height\": 40,\n\t\t\t\"angle\": 0,\n\t\t\t\"strokeColor\": \"#1e1e1e\",\n\t\t\t\"version\": {version}\n\t\t}}{}\n",
                    if i == 0 { "," } else { "" }
                );
            }
            let text = format!(
                "{head}{{\n\t\"type\": \"excalidraw\",\n\t\"version\": 2,\n\t\"elements\": [\n{elements}\t],\n\t\"appState\": {{}},\n\t\"files\": {{}}\n}}\n```\n%%"
            );
            if crlf {
                text.replace('\n', "\r\n")
            } else {
                text
            }
        };
        let base = scene(0, 100);
        let p = Pair::new(&[(path, base.as_bytes())], &[]);
        p.a.sync();
        p.b.sync();
        assert!(p.a.write(path, &scene(30, 100)));
        assert!(p.b.write(path, &scene(0, 170)));
        p.a.sync();
        let rb = p.b.sync();
        if !drawing {
            assert_eq!(counts(&rb), c(0, 0, 0, 0, 1, 0, 0), "{path}");
            assert_eq!(p.b.read(path), scene(30, 170));
            continue;
        }
        if !versioned {
            assert_eq!(counts(&rb), c(0, 0, 0, 0, 0, 1, 0), "{path}");
            assert_eq!(rb.conflicts, vec![path]);
            assert_eq!(rb.conflict_copies.len(), 1);
            assert_eq!(p.b.read(path), scene(0, 170));
            assert_eq!(p.b.read(&rb.conflict_copies[0]), scene(30, 100));
            assert_eq!(counts(&p.a.sync()), c(0, 2, 0, 0, 0, 0, 0));
            assert_eq!(p.a.read(path), scene(0, 170));
            continue;
        }
        assert_eq!(counts(&rb), c(0, 0, 0, 0, 1, 0, 0), "{path}");
        assert!(rb.conflict_copies.is_empty());
        let merged = p.b.read(path);
        let file = read_drawing_file(merged.as_bytes()).expect("drawing");
        assert_eq!(file.format, FileFormat::ExcalidrawMarkdown);
        assert_eq!(file.drawing.strokes.len(), 2);
        assert_eq!(file.drawing.strokes[0].r#box.x, 30.0);
        assert_eq!(file.drawing.strokes[1].r#box.x, 170.0);
        let before = if crlf {
            head.replace('\n', "\r\n")
        } else {
            head.to_owned()
        };
        assert!(merged.starts_with(&before));
        assert!(conflict_copies(&p.b).is_empty());
        assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
        assert_eq!(p.a.read(path), merged);
        assert_eq!(counts(&p.a.sync()), Counts::default());
        assert_eq!(counts(&p.b.sync()), Counts::default());
    }
}

#[test]
fn canvas_changed_on_both_devices_merges_by_node() {
    let path = "Plany/Remont kuchni.canvas";
    let canvas = |x: i32, text: &str, third: bool| {
        format!(
            "{{\n\t\"nodes\":[\n\t\t{{\"id\":\"a1\",\"type\":\"text\",\"text\":\"Płytki\",\"x\":{x},\"y\":0,\"width\":250,\"height\":60}},\n\t\t{{\"id\":\"a2\",\"type\":\"text\",\"text\":\"{text}\",\"x\":300,\"y\":0,\"width\":250,\"height\":60}}{}\n\t],\n\t\"edges\":[\n\t\t{{\"id\":\"e1\",\"fromNode\":\"a1\",\"fromSide\":\"right\",\"toNode\":\"a2\",\"toSide\":\"left\"}}\n\t]\n}}",
            if third {
                ",\n\t\t{\"id\":\"a3\",\"type\":\"text\",\"text\":\"Nowa\",\"x\":0,\"y\":200,\"width\":250,\"height\":60}"
            } else {
                ""
            }
        )
    };
    let p = Pair::new(&[(path, canvas(0, "Farba", false).as_bytes())], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.write(path, &canvas(40, "Farba", false)));
    assert!(p.b.write(path, &canvas(0, "Farba żółta", true)));
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    let rb = p.b.sync();
    assert_eq!(counts(&rb), c(0, 0, 0, 0, 1, 0, 0));
    assert!(rb.conflict_copies.is_empty());
    assert_eq!(p.b.read(path), canvas(40, "Farba żółta", true));
    assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(p.a.read(path), p.b.read(path));
    assert_eq!(counts(&p.a.sync()), Counts::default());
    assert_eq!(counts(&p.b.sync()), Counts::default());
}

#[test]
fn broken_canvas_keeps_both_versions() {
    let path = "Tablica.canvas";
    let good = "{\"nodes\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"x\",\"x\":0,\"y\":0,\"width\":9,\"height\":9}]}";
    let p = Pair::new(&[(path, good.as_bytes())], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.write(path, &good.replace("\"x\":0", "\"x\":5")));
    assert!(p.b.write(path, "{\"nodes\":["));
    p.a.sync();
    let rb = p.b.sync();
    assert_eq!(counts(&rb), c(0, 0, 0, 0, 0, 1, 0));
    assert_eq!(rb.conflict_copies.len(), 1);
}

#[test]
fn drawings_changed_on_both_devices_merge_by_stroke() {
    let path = "assets/Rysunek ćwiczeń.svg";
    let p = Pair::new(&[(path, drawing_svg(&["s1"], vec![]).as_bytes())], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.write(path, &drawing_svg(&["s1", "s2"], vec![])));
    assert!(p.b.write(path, &drawing_svg(&["s1", "s3"], vec![])));
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    let rb = p.b.sync();
    assert_eq!(counts(&rb), c(0, 0, 0, 0, 1, 0, 0));
    assert!(rb.conflict_copies.is_empty());
    assert_eq!(drawing_ids(&p.b.read(path)), vec!["s1", "s2", "s3"]);
    assert_eq!(
        p.server.text(&format!("{FOLDER}/{path}")),
        Some(p.b.read(path))
    );
    assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(p.a.read(path), p.b.read(path));
    assert!(conflict_copies(&p.a).is_empty());
    assert!(conflict_copies(&p.b).is_empty());
    assert_eq!(counts(&p.a.sync()), Counts::default());
    assert_eq!(counts(&p.b.sync()), Counts::default());
}

#[test]
fn drawing_erased_on_one_device_stays_erased() {
    let path = "assets/Szkic.svg";
    let p = Pair::new(
        &[(path, drawing_svg(&["s1", "s2"], vec![]).as_bytes())],
        &[],
    );
    p.a.sync();
    p.b.sync();
    assert!(p.a.write(path, &drawing_svg(&["s2"], vec![])));
    assert!(p.b.write(path, &drawing_svg(&["s1", "s2", "s3"], vec![])));
    p.a.sync();
    assert_eq!(counts(&p.b.sync()), c(0, 0, 0, 0, 1, 0, 0));
    assert_eq!(drawing_ids(&p.b.read(path)), vec!["s2", "s3"]);
    p.a.sync();
    assert_eq!(drawing_ids(&p.a.read(path)), vec!["s2", "s3"]);
    assert!(p.a.write(path, &drawing_svg(&["s2", "s3", "s4"], vec![])));
    assert!(p.b.write(path, &drawing_svg(&["s3"], vec![])));
    p.a.sync();
    assert_eq!(counts(&p.b.sync()), c(0, 0, 0, 0, 1, 0, 0));
    assert_eq!(drawing_ids(&p.b.read(path)), vec!["s3", "s4"]);
}

#[test]
fn drawing_with_a_frame_changed_on_both_devices_keeps_both_versions() {
    let path = "assets/Plan.svg";
    let p = Pair::new(&[(path, drawing_svg(&["s1"], vec![]).as_bytes())], &[]);
    p.a.sync();
    p.b.sync();
    let frame = parse(
        br#"{"id":"ramka","type":"frame","x":0,"y":0,"width":300,"height":200,"name":"Ramka"}"#,
    )
    .unwrap();
    let framed = drawing_svg(&["s1", "s2"], vec![frame]);
    assert!(p.a.write(path, &framed));
    assert!(p.b.write(path, &drawing_svg(&["s1", "s3"], vec![])));
    p.a.sync();
    let rb = p.b.sync();
    assert_eq!(counts(&rb), c(0, 0, 0, 0, 0, 1, 0));
    let copy = format!("assets/Plan.conflict-telefon-{STAMP}.svg");
    assert_eq!(rb.conflict_copies, vec![copy.clone()]);
    assert_eq!(drawing_ids(&p.b.read(path)), vec!["s1", "s3"]);
    assert_eq!(p.b.read(&copy), framed);
    assert_eq!(counts(&p.a.sync()), c(0, 2, 0, 0, 0, 0, 0));
}

#[test]
fn two_new_drawings_with_the_same_name_keep_both() {
    let path = "assets/Rysunek 2026-10-14 10.00.svg";
    let p = Pair::new(
        &[(path, drawing_svg(&["laptop1"], vec![]).as_bytes())],
        &[(path, drawing_svg(&["telefon1"], vec![]).as_bytes())],
    );
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    let rb = p.b.sync();
    assert_eq!(counts(&rb), c(0, 0, 0, 0, 0, 1, 0));
    assert_eq!(rb.conflict_copies.len(), 1);
    assert_eq!(drawing_ids(&p.b.read(path)), vec!["telefon1"]);
    assert_eq!(
        drawing_ids(&p.b.read(&rb.conflict_copies[0])),
        vec!["laptop1"]
    );
}

#[test]
fn plugin_drawing_changed_on_both_devices_merges_by_stroke() {
    let path = "Excalidraw/Szkic ćwiczeń.excalidraw.md";
    let original = std::fs::read(format!(
        "{}/../../../tests/data/drawing/obsidian_json.excalidraw.md",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("fixture");
    let file = read_drawing_file(&original).expect("drawing");
    assert_eq!(file.drawing.strokes.len(), 2);
    let kept = file.drawing.strokes[0].id.clone();
    let p = Pair::new(&[(path, &original)], &[]);
    p.a.sync();
    p.b.sync();
    let mut drawn = file.drawing.clone();
    drawn.strokes.push(Element {
        id: "nowa-łódź".into(),
        points: vec![
            StrokePoint {
                x: 10.0,
                y: 10.0,
                pressure: 0.5,
            },
            StrokePoint {
                x: 90.0,
                y: 30.0,
                pressure: 0.5,
            },
        ],
        ..Element::default()
    });
    let mut erased = file.drawing.clone();
    erased.strokes.pop();
    let write = |d: &Drawing| {
        String::from_utf8(write_drawing_file(
            &file,
            d,
            1_761_650_000_000,
            &SvgOptions::default(),
        ))
        .unwrap()
    };
    assert!(p.a.write(path, &write(&drawn)));
    assert!(p.b.write(path, &write(&erased)));
    p.a.sync();
    let rb = p.b.sync();
    assert_eq!(counts(&rb), c(0, 0, 0, 0, 1, 0, 0));
    assert!(conflict_copies(&p.b).is_empty());
    let merged = p.b.read(path);
    assert_eq!(drawing_ids(&merged), vec![kept, "nowa-łódź".to_owned()]);
    let bytes = merged.as_bytes();
    let from = merged.find("```json\n").unwrap() + 8;
    let to = from + merged[from..].find("\n```").unwrap();
    assert!(matches!(parse(&bytes[from..to]), Ok(Value::Object(_))));
    let head = &original[..original
        .windows(10)
        .position(|w| w == b"## Drawing")
        .unwrap()];
    assert!(bytes.starts_with(head));
    p.a.sync();
    assert_eq!(p.a.read(path), merged);
}

#[test]
fn an_excalidraw_drawing_uploaded_again_unchanged_is_no_conflict() {
    let plugin = "---\nexcalidraw-plugin: parsed\n---\nNotatka z tyłu: ąćęłńóśźż\n# Excalidraw Data\n## Text Elements\n%%\n## Drawing\n```json\n{\n\t\"type\": \"excalidraw\",\n\t\"elements\": [%1]\n}\n```\n%%";
    let element = "{\"id\": \"e1\", \"type\": \"rectangle\", \"x\": 10, \"y\": 10, \"version\": 2}";
    for (path, crlf) in [
        ("Excalidraw/Szkic ćwiczeń.excalidraw.md", false),
        ("Szkic źdźbła.excalidraw.md", true),
    ] {
        let text = if crlf {
            plugin.replace('\n', "\r\n")
        } else {
            plugin.to_owned()
        };
        let before = text.replace("%1", "");
        let after = text.replace("%1", element);
        let p = Pair::new(&[(path, before.as_bytes())], &[]);
        p.a.sync();
        p.b.sync();
        assert!(p.b.write(path, &after));
        p.server.touch_etag(&format!("{FOLDER}/{path}"));
        let rb = p.b.sync();
        assert_eq!(counts(&rb), c(1, 0, 0, 0, 0, 0, 0), "{path}");
        assert!(rb.conflict_copies.is_empty());
        assert_eq!(
            p.server.text(&format!("{FOLDER}/{path}")),
            Some(after.clone())
        );
        assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
        assert_eq!(p.a.read(path), after);
        assert!(conflict_copies(&p.a).is_empty());
    }
}

#[test]
fn an_edit_wins_over_a_deletion_in_both_orders() {
    let p = Pair::new(&[("x.md", b"x\n"), ("y.md", b"y\n")], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.remove("x.md"));
    assert!(p.b.write("x.md", "x poprawione\n"));
    assert!(p.a.write("y.md", "y poprawione\n"));
    assert!(p.b.remove("y.md"));
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 1, 0, 0, 0));
    assert_eq!(counts(&p.b.sync()), c(1, 1, 0, 0, 0, 0, 0));
    assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    let expected = map(&[("x.md", "x poprawione\n"), ("y.md", "y poprawione\n")]);
    assert_eq!(p.a.files(), expected);
    assert_eq!(p.b.files(), expected);
    assert_eq!(p.server.files(FOLDER), expected);
}

#[test]
fn binary_files_sync_and_conflicts_keep_both() {
    let p = Pair::new(&[("assets/kot.png", b"\x01\x01\x01")], &[]);
    p.a.sync();
    p.b.sync();
    assert_eq!(read_bytes(&p.b, "assets/kot.png"), b"\x01\x01\x01");
    p.server.clock.advance(1000);
    assert!(p.a.write_bytes("assets/kot.png", b"\x02\x02\x02\x02"));
    assert!(p.b.write_bytes("assets/kot.png", b"\x03\x03"));
    p.a.sync();
    let rb = p.b.sync();
    assert_eq!(rb.conflicts, vec!["assets/kot.png"]);
    let copy = "assets/kot.conflict-telefon-20261014-100001.png";
    assert_eq!(rb.conflict_copies, vec![copy]);
    assert_eq!(read_bytes(&p.b, "assets/kot.png"), b"\x03\x03");
    assert_eq!(read_bytes(&p.b, copy), b"\x02\x02\x02\x02");
    p.a.sync();
    assert_eq!(read_bytes(&p.a, "assets/kot.png"), b"\x03\x03");
    assert_eq!(read_bytes(&p.a, copy), b"\x02\x02\x02\x02");
}

#[test]
fn first_sync_with_content_on_both_sides_keeps_everything() {
    let p = Pair::new(
        &[
            ("wspólny.md", b"taki sam\n"),
            ("tylko-a.md", b"a\n"),
            ("dziennik.md", b"# Dziennik\n- rano: bieganie\n"),
            ("obraz.bin", b"\x01"),
        ],
        &[
            ("wspólny.md", b"taki sam\n"),
            ("tylko-b.md", b"b\n"),
            (
                "dziennik.md",
                "# Dziennik\n- wieczorem: książka\n".as_bytes(),
            ),
            ("obraz.bin", b"\x02"),
        ],
    );
    assert_eq!(counts(&p.a.sync()), c(4, 0, 0, 0, 0, 0, 0));
    assert_eq!(counts(&p.b.sync()), c(1, 1, 0, 0, 1, 1, 0));
    assert_eq!(
        p.b.read("dziennik.md"),
        "# Dziennik\n- wieczorem: książka\n- rano: bieganie\n"
    );
    assert_eq!(read_bytes(&p.b, "obraz.bin"), b"\x02");
    assert_eq!(
        read_bytes(&p.b, &format!("obraz.conflict-telefon-{STAMP}.bin")),
        b"\x01"
    );
    p.a.sync();
    assert_eq!(p.a.files(), p.b.files());
    assert_eq!(p.server.files(FOLDER), p.b.files());
    assert_eq!(counts(&p.a.sync()), Counts::default());
    assert_eq!(counts(&p.b.sync()), Counts::default());
}

#[test]
fn identical_files_on_both_sides_are_only_recorded() {
    let p = Pair::new(&[("a.md", b"same\n")], &[("a.md", b"same\n")]);
    p.a.sync();
    let puts = p.server.requests("PUT").len();
    assert_eq!(counts(&p.b.sync()), Counts::default());
    assert_eq!(p.server.requests("PUT").len(), puts);
    assert_eq!(
        p.b.engine.state_of("a.md").unwrap().remote_etag,
        p.server.etag("Notatki/a.md")
    );
}

#[test]
fn conflict_copies_are_synced_like_normal_files() {
    let p = Pair::new(
        &[
            ("n.sync-conflict-20261014-101010-ABCDEFG.md", b"kopia\n"),
            ("m.conflict-pc-20261013-120000.md", b"moja kopia\n"),
        ],
        &[],
    );
    p.a.sync();
    p.b.sync();
    assert_eq!(
        p.b.files(),
        map(&[
            ("m.conflict-pc-20261013-120000.md", "moja kopia\n"),
            ("n.sync-conflict-20261014-101010-ABCDEFG.md", "kopia\n")
        ])
    );
    assert_eq!(find_conflicts(&p.b.vault.borrow().files()).len(), 2);
}

#[test]
fn vault_config_changes_merge_key_by_key() {
    let base = "{\n  \"journalsFolder\": \"journals\",\n  \"weekStartsOn\": 1,\n  \"defaultReminderTime\": \"09:00\"\n}\n";
    let p = Pair::new(&[(".brulion/config.json", base.as_bytes())], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.write(
        ".brulion/config.json",
        &base.replace("\"journals\"", "\"Dziennik\"")
    ));
    assert!(p.b.write(
        ".brulion/config.json",
        &base.replace("\"weekStartsOn\": 1", "\"weekStartsOn\": 0")
    ));
    p.a.sync();
    let rb = p.b.sync();
    assert!(rb.conflicts.is_empty());
    assert_eq!(rb.merged, 1);
    p.a.sync();
    for d in [&p.a, &p.b] {
        assert_eq!(d.vault.borrow().config().journals_folder, "Dziennik");
    }
}

#[test]
fn first_sync_of_two_different_configs_gives_valid_json() {
    let a = "{\n    \"journalsFolder\": \"journals\",\n    \"version\": 1,\n    \"weekStartsOn\": 1\n}\n";
    let b = "{\n    \"extra\": \"ż\",\n    \"journalsFolder\": \"Dziennik\",\n    \"version\": 1,\n    \"weekStartsOn\": 0\n}\n";
    let p = Pair::new(
        &[(".brulion/config.json", a.as_bytes())],
        &[(".brulion/config.json", b.as_bytes())],
    );
    p.a.sync();
    let rb = p.b.sync();
    assert!(rb.conflicts.is_empty());
    let text = p.server.text("Notatki/.brulion/config.json").unwrap();
    let parsed = parse(text.as_bytes()).unwrap();
    assert_eq!(parsed.get("journalsFolder").to_qstring(), "Dziennik");
    assert_eq!(parsed.get("weekStartsOn").to_int(), 0);
    assert_eq!(parsed.get("extra").to_qstring(), "ż");
    assert_eq!(parsed.get("version").to_int(), 1);
    assert_eq!(p.b.read(".brulion/config.json"), text);
    p.a.sync();
    assert_eq!(p.a.vault.borrow().config().journals_folder, "Dziennik");
}

#[test]
fn personal_dictionary_merges_as_a_set_of_words() {
    let path = VAULT_DICTIONARY_PATH;
    let p = Pair::new(&[(path, "Kraków\nżółw\n".as_bytes())], &[]);
    p.a.sync();
    p.b.sync();
    assert_eq!(p.b.read(path), "Kraków\nżółw\n");
    assert!(p.a.write(path, "Brulion\nKraków\nżółw\n"));
    assert!(p.b.write(path, "Kraków\nźdźbło\n"));
    p.a.sync();
    let rb = p.b.sync();
    assert!(rb.conflicts.is_empty());
    assert_eq!(rb.merged, 1);
    p.a.sync();
    for d in [&p.a, &p.b] {
        assert_eq!(d.read(path), "Brulion\nKraków\nźdźbło\n");
    }
    assert!(find_conflicts(&p.a.vault.borrow().files()).is_empty());
}

#[test]
fn first_sync_of_two_dictionaries_keeps_every_word() {
    let path = VAULT_DICTIONARY_PATH;
    let p = Pair::new(
        &[(path, "Łódź\nkot\n".as_bytes())],
        &[(path, "kot\nPoznań\n".as_bytes())],
    );
    p.a.sync();
    assert!(p.b.sync().conflicts.is_empty());
    p.a.sync();
    for d in [&p.a, &p.b] {
        assert_eq!(d.read(path), "Poznań\nkot\nŁódź\n");
    }
}

#[test]
fn other_files_of_the_settings_folder_stay_on_the_device() {
    let p = Pair::new(
        &[
            (".brulion/notes.txt", b"lokalne"),
            (VAULT_DICTIONARY_PATH, b"kot\n"),
        ],
        &[],
    );
    p.a.sync();
    assert!(
        p.server
            .text(&format!("Notatki/{VAULT_DICTIONARY_PATH}"))
            .is_some()
    );
    assert!(p.server.text("Notatki/.brulion/notes.txt").is_none());
}

#[test]
fn comments_sync_between_devices() {
    const FIRST: &str = ".brulion/comments/20261129-101200-ania-k3f9.md";
    const SECOND: &str = ".brulion/comments/20261130-080000-ola-zz11.md";
    const THIRD: &str = ".brulion/comments/20261201-090000-ewa-q1w2.md";
    let note = "- zażółć gęślą jaźń\n";
    let first_v1 =
        "---\nnote: Żółw.md\nauthor: Ania\nresolved: false\n---\nZażółć gęślą jaźń — ąćęłńóśźż?\n";
    let first_v2 = "---\nnote: Żółw.md\nauthor: Ania\nresolved: true\n---\nPoprawiony komentarz: Źdźbło i łódź.\n";
    let second = "---\nnote: Żółw.md\nauthor: Ola\n---\nOdpowiedź z telefonu: żółć i ćma.\n";
    let third = "---\nnote: Żółw.md\nauthor: Ewa\n---\nZ innego programu: ąęłńóśźż.\n";

    let p = Pair::new(
        &[
            ("Żółw.md", note.as_bytes()),
            (FIRST, first_v1.as_bytes()),
            (".brulion/comments/.ukryty.md", b"ukryty"),
            (".brulion/comments/notatka.txt", b"tekst"),
            (".brulion/comments/głębiej/a.md", b"podfolder"),
        ],
        &[],
    );

    // Comment created on device A reaches device B; non-comment files under .brulion/comments stay local.
    assert_eq!(counts(&p.a.sync()), c(2, 0, 0, 0, 0, 0, 0));
    assert_eq!(
        p.server.files(FOLDER),
        map(&[("Żółw.md", note), (FIRST, first_v1)])
    );
    assert_eq!(counts(&p.b.sync()), c(0, 2, 0, 0, 0, 0, 0));
    assert_eq!(p.b.read(FIRST), first_v1);

    // Edit on device A propagates to device B.
    assert!(p.a.write(FIRST, first_v2));
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(counts(&p.b.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(p.b.read(FIRST), first_v2);

    // Comment created on device B reaches device A.
    assert!(p.b.write(SECOND, second));
    assert_eq!(counts(&p.b.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(p.a.read(SECOND), second);

    // Comment written behind the vault's back (e.g. brulion-cli) is uploaded too.
    p.a.write_behind(THIRD, third.as_bytes());
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(counts(&p.b.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(p.b.read(THIRD), third);

    // Deletions propagate in both directions.
    assert!(p.b.remove(FIRST));
    assert!(p.a.remove(THIRD));
    assert_eq!(counts(&p.b.sync()), c(0, 0, 0, 1, 0, 0, 0));
    assert_eq!(counts(&p.a.sync()), c(0, 0, 1, 1, 0, 0, 0));
    assert_eq!(counts(&p.b.sync()), c(0, 0, 1, 0, 0, 0, 0));
    assert_eq!(
        p.server.files(FOLDER),
        map(&[("Żółw.md", note), (SECOND, second)])
    );
    assert_eq!(p.b.files(), map(&[("Żółw.md", note), (SECOND, second)]));
    assert!(!p.a.vault.borrow_mut().exists(FIRST));
    assert!(!p.b.vault.borrow_mut().exists(THIRD));
    assert!(p.a.trash().iter().any(|t| t.contains("ania-k3f9.md")));
    assert!(p.b.trash().iter().any(|t| t.contains("ewa-q1w2.md")));
    assert_eq!(counts(&p.a.sync()), Counts::default());
    assert_eq!(counts(&p.b.sync()), Counts::default());
}

#[test]
fn comment_conflict_copies_do_not_pile_up_on_retry() {
    const COMMENT: &str = ".brulion/comments/20261129-101200-ania-k3f9.md";
    let p = Pair::new(&[(COMMENT, "Spotkanie o 9 — żółć\n".as_bytes())], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.write(COMMENT, "Spotkanie o 10 — Łódź\n"));
    assert!(p.b.write(COMMENT, "Spotkanie o 11 — Gdańsk\n"));
    p.a.sync();
    let full = Rc::new(std::cell::Cell::new(true));
    let f = full.clone();
    p.server.add_hook(Box::new(move |m, path| {
        (f.get() && m == "PUT" && path.ends_with("/20261129-101200-ania-k3f9.md"))
            .then(|| status_error(m, 507))
    }));
    for _ in 0..3 {
        p.server.clock.advance(60_000);
        let r = p.b.sync();
        assert_eq!(r.errors.len(), 1);
        assert_eq!(r.errors[0].path, COMMENT);
    }
    assert_eq!(conflict_copies(&p.b).len(), 1);
    assert_eq!(
        p.b.files()[&conflict_copies(&p.b)[0]],
        "Spotkanie o 10 — Łódź\n"
    );
    full.set(false);
    p.server.clock.advance(60_000);
    let r = p.b.sync();
    assert_eq!(r.conflicts, vec![COMMENT]);
    assert!(r.conflict_copies.is_empty());
    assert_eq!(conflict_copies(&p.b).len(), 1);
    assert_eq!(
        p.server.text(&format!("{FOLDER}/{COMMENT}")).as_deref(),
        Some("Spotkanie o 11 — Gdańsk\n")
    );
    p.a.sync();
    assert_eq!(p.a.files(), p.b.files());
}

#[test]
fn settings_conflict_copies_do_not_pile_up_and_stay_on_the_device() {
    const CONFIG: &str = ".brulion/config.json";
    let base = "{\n  \"journalsFolder\": \"journals\",\n  \"weekStartsOn\": 1\n}\n";
    let p = Pair::new(&[(CONFIG, base.as_bytes())], &[]);
    p.a.sync();
    p.b.sync();
    assert_eq!(p.b.read(CONFIG), base);

    // Device A renames the journals' folder; on device B the settings were broken by hand (no
    // JSON object any more): nothing to merge key by key, so B keeps A's version in a copy.
    let from_a =
        "{\n  \"journalsFolder\": \"Dziennik — zażółć gęślą jaźń\",\n  \"weekStartsOn\": 1\n}\n";
    let from_b = "{\n  \"journalsFolder\": \"Łódź — ąćęłńóśźż\",\n";
    assert!(p.a.write(CONFIG, from_a));
    assert!(p.b.write(CONFIG, from_b));
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    let full = Rc::new(std::cell::Cell::new(true));
    let f = full.clone();
    p.server.add_hook(Box::new(move |m, path| {
        (f.get() && m == "PUT" && path.ends_with("/config.json")).then(|| status_error(m, 507))
    }));
    // The upload of B's version fails again and again: the copy is made once.
    for _ in 0..3 {
        p.server.clock.advance(60_000);
        let r = p.b.sync();
        assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
        assert_eq!(r.errors[0].path, CONFIG);
    }
    let copies = conflict_copies(&p.b);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(
        copies[0].starts_with(".brulion/config.conflict-telefon-") && copies[0].ends_with(".json"),
        "{copies:?}"
    );
    assert_eq!(p.b.files()[&copies[0]], from_a);
    let listed: Vec<String> =
        p.b.vault
            .borrow_mut()
            .settings_conflict_files()
            .into_iter()
            .map(|s| s.path)
            .collect();
    assert_eq!(listed, copies);

    full.set(false);
    p.server.clock.advance(60_000);
    let r = p.b.sync();
    assert_eq!(r.conflicts, vec![CONFIG]);
    assert!(r.conflict_copies.is_empty(), "{:?}", r.conflict_copies);
    assert_eq!(conflict_copies(&p.b), copies);
    assert_eq!(p.b.read(CONFIG), from_b);
    assert_eq!(
        p.server.text(&format!("{FOLDER}/{CONFIG}")).as_deref(),
        Some(from_b)
    );
    // The copy stays on device B until resolved: never on the server, never on device A.
    assert!(
        p.server
            .files(FOLDER)
            .keys()
            .all(|path| !path.contains(".conflict-"))
    );
    p.a.sync();
    assert!(conflict_copies(&p.a).is_empty());
    assert_eq!(p.a.read(CONFIG), from_b);
    assert_eq!(counts(&p.b.sync()), Counts::default());
}

/// A persisted AI chat thread as the app writes it (`serde_json::to_vec_pretty`).
fn chat_thread(id: &str, title: &str, messages: &[(&str, &str)]) -> String {
    let mut out = format!("{{\n  \"id\": \"{id}\",\n  \"title\": \"{title}\",\n  \"messages\": [");
    for (i, (role, text)) in messages.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "\n    {{\n      \"role\": \"{role}\",\n      \"text\": \"{text}\"\n    }}"
        ));
    }
    out.push_str(if messages.is_empty() {
        "]\n}"
    } else {
        "\n  ]\n}"
    });
    out
}

/// Delete a file behind the vault's back, as the app deletes a chat thread.
fn remove_behind(d: &Device, path: &str) {
    assert!(brulion_vault::fs::VaultFs::remove_file(
        &d.fs,
        &format!("{ROOT}/{path}")
    ));
}

#[test]
fn chat_threads_sync_between_devices() {
    const FIRST: &str = ".brulion/chats/watek-1.json";
    const SECOND: &str = ".brulion/chats/watek-2.json";
    const THIRD: &str = ".brulion/chats/watek-3.json";
    let note = "- zażółć gęślą jaźń\n";
    let first_v1 = chat_thread(
        "watek-1",
        "Zażółć gęślą jaźń",
        &[("user", "Ile to ąćęłńóśźż?")],
    );
    let first_v2 = chat_thread(
        "watek-1",
        "Zażółć gęślą jaźń",
        &[
            ("user", "Ile to ąćęłńóśźż?"),
            ("assistant", "Źdźbło, łódź i żółć."),
        ],
    );
    let second = chat_thread(
        "watek-2",
        "Z telefonu: żółw",
        &[("user", "Gdzie jest Łódź?")],
    );
    let third = chat_thread("watek-3", "Ćma", &[]);

    let p = Pair::new(
        &[
            ("Żółw.md", note.as_bytes()),
            (FIRST, first_v1.as_bytes()),
            (".brulion/chats/.watek-1.json.tmp", b"{}"),
            (".brulion/chats/notatka.txt", b"tekst"),
            (".brulion/chats/archiwum/stary.json", b"{}"),
            (".brulion/chats-old.json", b"{}"),
        ],
        &[],
    );
    // Sync takes chats; backups and GitHub publishing (notebook_data_files) still do not.
    let chats: Vec<String> =
        p.a.vault
            .borrow_mut()
            .chat_data_files()
            .into_iter()
            .map(|s| s.path)
            .collect();
    assert_eq!(chats, vec![FIRST.to_owned()]);
    assert!(
        p.a.vault
            .borrow_mut()
            .notebook_data_files()
            .iter()
            .all(|s| !s.path.starts_with(".brulion/chats"))
    );

    // A thread created on device A reaches device B; temporary files, other extensions and
    // subfolders under .brulion/chats stay local.
    assert_eq!(counts(&p.a.sync()), c(2, 0, 0, 0, 0, 0, 0));
    assert_eq!(
        p.server.files(FOLDER),
        map(&[("Żółw.md", note), (FIRST, &first_v1)])
    );
    assert_eq!(counts(&p.b.sync()), c(0, 2, 0, 0, 0, 0, 0));
    assert_eq!(p.b.read(FIRST), first_v1);

    // The app rewrites a thread behind the vault's back: the edit reaches device B.
    p.server.clock.advance(60_000);
    p.a.write_behind(FIRST, first_v2.as_bytes());
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(counts(&p.b.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(p.b.read(FIRST), first_v2);

    // Threads created on device B (behind the vault, as the app does, and through it) reach A.
    p.b.write_behind(SECOND, second.as_bytes());
    assert!(p.b.write(THIRD, &third));
    assert_eq!(counts(&p.b.sync()), c(2, 0, 0, 0, 0, 0, 0));
    assert_eq!(counts(&p.a.sync()), c(0, 2, 0, 0, 0, 0, 0));
    assert_eq!(p.a.read(SECOND), second);
    assert_eq!(p.a.read(THIRD), third);

    // Deletions propagate in both directions: the app's own (behind the vault) and the vault's.
    remove_behind(&p.b, FIRST);
    assert!(p.a.remove(THIRD));
    assert_eq!(counts(&p.b.sync()), c(0, 0, 0, 1, 0, 0, 0));
    assert_eq!(counts(&p.a.sync()), c(0, 0, 1, 1, 0, 0, 0));
    assert_eq!(counts(&p.b.sync()), c(0, 0, 1, 0, 0, 0, 0));
    assert_eq!(
        p.server.files(FOLDER),
        map(&[("Żółw.md", note), (SECOND, &second)])
    );
    assert!(!p.a.files().contains_key(FIRST));
    assert!(!p.b.files().contains_key(THIRD));
    assert!(!p.a.vault.borrow_mut().exists(FIRST));
    assert!(!p.b.vault.borrow_mut().exists(THIRD));
    assert!(p.a.trash().iter().any(|t| t.contains("watek-1.json")));
    assert_eq!(counts(&p.a.sync()), Counts::default());
    assert_eq!(counts(&p.b.sync()), Counts::default());
    // The local-only files never left device A.
    assert!(p.a.files().contains_key(".brulion/chats/notatka.txt"));
    assert!(!p.b.files().contains_key(".brulion/chats/notatka.txt"));
    assert!(
        !p.b.files()
            .contains_key(".brulion/chats/archiwum/stary.json")
    );
}

#[test]
fn chat_thread_edits_on_both_devices_merge_or_keep_both_versions() {
    const THREAD: &str = ".brulion/chats/watek-1.json";
    let base = chat_thread("watek-1", "Zakupy", &[("user", "Kup żółty ser")]);
    let p = Pair::new(&[(THREAD, base.as_bytes())], &[]);
    p.a.sync();
    p.b.sync();

    // Separate parts changed: merged, still one valid thread on both devices.
    p.server.clock.advance(60_000);
    let renamed = chat_thread("watek-1", "Zakupy na środę", &[("user", "Kup żółty ser")]);
    let answered = chat_thread(
        "watek-1",
        "Zakupy",
        &[
            ("user", "Kup żółty ser"),
            ("assistant", "Dodałem: ser, łosoś"),
        ],
    );
    p.a.write_behind(THREAD, renamed.as_bytes());
    p.b.write_behind(THREAD, answered.as_bytes());
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(counts(&p.b.sync()), c(0, 0, 0, 0, 1, 0, 0));
    p.a.sync();
    let merged = chat_thread(
        "watek-1",
        "Zakupy na środę",
        &[
            ("user", "Kup żółty ser"),
            ("assistant", "Dodałem: ser, łosoś"),
        ],
    );
    assert_eq!(p.a.read(THREAD), merged);
    assert_eq!(p.b.read(THREAD), merged);
    assert!(matches!(parse(merged.as_bytes()), Ok(Value::Object(_))));

    // Both devices answered at the same place: the local thread stays, the other one is kept
    // as a conflict copy in .brulion/chats that reaches both devices, and it does not pile up
    // when the upload has to be retried.
    p.server.clock.advance(60_000);
    let from_a = chat_thread(
        "watek-1",
        "Zakupy na środę",
        &[
            ("user", "Kup żółty ser"),
            ("assistant", "Dodałem: ser, łosoś"),
            ("user", "Laptop: ćma"),
        ],
    );
    let from_b = chat_thread(
        "watek-1",
        "Zakupy na środę",
        &[
            ("user", "Kup żółty ser"),
            ("assistant", "Dodałem: ser, łosoś"),
            ("user", "Telefon: źdźbło"),
        ],
    );
    p.a.write_behind(THREAD, from_a.as_bytes());
    p.b.write_behind(THREAD, from_b.as_bytes());
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    let full = Rc::new(std::cell::Cell::new(true));
    let f = full.clone();
    p.server.add_hook(Box::new(move |m, path| {
        (f.get() && m == "PUT" && path.ends_with("/watek-1.json")).then(|| status_error(m, 507))
    }));
    for _ in 0..3 {
        p.server.clock.advance(60_000);
        let r = p.b.sync();
        assert_eq!(r.errors.len(), 1);
        assert_eq!(r.errors[0].path, THREAD);
    }
    let copies = conflict_copies(&p.b);
    assert_eq!(copies.len(), 1);
    assert!(copies[0].starts_with(".brulion/chats/watek-1.conflict-telefon-"));
    assert!(copies[0].ends_with(".json"));
    assert_eq!(p.b.files()[&copies[0]], from_a);
    full.set(false);
    p.server.clock.advance(60_000);
    let r = p.b.sync();
    assert_eq!(r.conflicts, vec![THREAD]);
    assert!(r.conflict_copies.is_empty());
    assert_eq!(conflict_copies(&p.b), copies);
    assert_eq!(p.b.read(THREAD), from_b);
    assert_eq!(
        p.server.text(&format!("{FOLDER}/{THREAD}")).as_deref(),
        Some(from_b.as_str())
    );
    assert_eq!(counts(&p.a.sync()), c(0, 2, 0, 0, 0, 0, 0));
    assert_eq!(p.a.files(), p.b.files());
    assert_eq!(p.a.read(&copies[0]), from_a);
    // Every thread on both devices and on the server is still a JSON object.
    for (path, text) in p.b.files().into_iter().chain(p.server.files(FOLDER)) {
        assert!(
            matches!(parse(text.as_bytes()), Ok(Value::Object(_))),
            "{path}: {text}"
        );
    }
}

#[test]
fn a_chat_thread_differing_only_in_letter_case_is_never_overwritten() {
    // A case-insensitive disk (Windows, macOS, Android's shared storage) holds "Watek.json";
    // the server's "watek.json" would land on it.
    let server = MemServer::new(&EventLoop::new(), &TestClock::default());
    server.put_text(
        "Notatki/.brulion/chats/watek.json",
        &chat_thread("watek", "Z serwera", &[("user", "Żółw")]),
    );
    let local = chat_thread("Watek", "Lokalny", &[("user", "Źdźbło")]);
    let a = Device::new(&server, "laptop", &[]);
    a.fs.set_case_insensitive(true);
    a.write_behind(".brulion/chats/Watek.json", local.as_bytes());
    let r = a.sync();
    let clash = r
        .errors
        .iter()
        .find(|e| e.path == ".brulion/chats/watek.json")
        .expect("the server's thread is not downloaded");
    assert_eq!(clash.code, "case-clash", "{clash:?}");
    assert!(clash.message.contains(".brulion/chats/Watek.json"));
    assert_eq!(a.read(".brulion/chats/Watek.json"), local);
}

#[test]
fn keeps_crlf_line_endings_of_the_local_file_when_merging() {
    let p = Pair::new(&[("w.md", b"a\r\nb\r\nc\r\n")], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.write("w.md", "A\nb\nc\n"));
    assert!(p.b.write("w.md", "a\r\nb\r\nc\r\nd\r\n"));
    p.a.sync();
    assert_eq!(counts(&p.b.sync()), c(0, 0, 0, 0, 1, 0, 0));
    assert_eq!(p.b.read("w.md"), "A\r\nb\r\nc\r\nd\r\n");
}

#[test]
fn transfers_run_in_parallel_at_most_four_at_a_time() {
    let server = MemServer::new(&EventLoop::new(), &TestClock::default());
    server.latency.borrow_mut().insert("PUT".into(), 5);
    let files: Vec<(String, Vec<u8>)> = (0..12)
        .map(|i| (format!("p{i}.md"), i.to_string().into_bytes()))
        .collect();
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let a = Device::new(&server, "pc", &refs);
    assert_eq!(a.sync().uploaded, 12);
    assert!(server.peak_in_flight("PUT") > 1);
    assert!(server.peak_in_flight("PUT") <= 4);
}

#[test]
fn concurrency_is_configurable() {
    let server = MemServer::new(&EventLoop::new(), &TestClock::default());
    server.latency.borrow_mut().insert("PUT".into(), 5);
    let files: Vec<(String, Vec<u8>)> = (0..6)
        .map(|i| (format!("p{i}.md"), i.to_string().into_bytes()))
        .collect();
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let a = Device::new(&server, "pc", &refs);
    a.engine.set_concurrency(1);
    assert_eq!(a.sync().uploaded, 6);
    assert_eq!(server.peak_in_flight("PUT"), 1);
}

#[test]
fn a_failing_conflict_copy_upload_is_retried_next_time() {
    let p = Pair::new(&[("k.md", b"baza\n")], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.write("k.md", "wersja A\n"));
    assert!(p.b.write("k.md", "wersja B\n"));
    p.a.sync();
    p.server.add_hook(Box::new(|m, path| {
        (m == "PUT" && path.contains(".conflict-")).then(|| status_error(m, 500))
    }));
    let rb = p.b.sync();
    assert_eq!(rb.conflicts, vec!["k.md"]);
    assert!(rb.errors.is_empty());
    p.server.clear_hooks();
    assert_eq!(counts(&p.b.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert!(
        p.server
            .files(FOLDER)
            .keys()
            .any(|p| p.contains(".conflict-telefon-"))
    );
}

#[test]
fn does_not_pile_up_conflict_copies_while_the_upload_keeps_failing() {
    let p = Pair::new(&[("k.md", b"baza\n")], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.write("k.md", "wersja A\n"));
    assert!(p.b.write("k.md", "wersja B\n"));
    p.a.sync();
    let full = Rc::new(std::cell::Cell::new(true));
    let f = full.clone();
    p.server.add_hook(Box::new(move |m, path| {
        (f.get() && m == "PUT" && path.ends_with("/k.md")).then(|| status_error(m, 507))
    }));
    for _ in 0..3 {
        p.server.clock.advance(60_000);
        let r = p.b.sync();
        assert_eq!(r.errors.len(), 1);
        assert_eq!(r.errors[0].path, "k.md");
    }
    assert_eq!(conflict_copies(&p.b).len(), 1);
    assert_eq!(p.b.files()[&conflict_copies(&p.b)[0]], "wersja A\n");
    full.set(false);
    p.server.clock.advance(60_000);
    let r = p.b.sync();
    assert_eq!(r.conflicts, vec!["k.md"]);
    assert!(r.conflict_copies.is_empty());
    assert_eq!(conflict_copies(&p.b).len(), 1);
    assert_eq!(p.server.text("Notatki/k.md").as_deref(), Some("wersja B\n"));
    p.a.sync();
    assert_eq!(p.a.files(), p.b.files());
}

#[test]
fn server_content_is_byte_identical_to_the_vault_text() {
    let text = "Zażółć gęślą jaźń — ĄĆĘŁŃÓŚŹŻ\n";
    let p = Pair::new(&[("pl.md", text.as_bytes())], &[]);
    p.a.sync();
    assert_eq!(p.server.bytes("Notatki/pl.md").unwrap(), text.as_bytes());
}

#[test]
fn text_files_that_are_not_utf8_travel_byte_for_byte() {
    let p = Pair::new(&[("dane.csv", CP1250), ("notatka.md", b"ok\n")], &[]);
    assert_eq!(counts(&p.a.sync()), c(2, 0, 0, 0, 0, 0, 0));
    assert_eq!(p.server.bytes("Notatki/dane.csv").unwrap(), CP1250);
    assert_eq!(counts(&p.b.sync()), c(0, 2, 0, 0, 0, 0, 0));
    assert_eq!(read_bytes(&p.b, "dane.csv"), CP1250);
    assert_eq!(counts(&p.a.sync()), Counts::default());
    assert_eq!(counts(&p.b.sync()), Counts::default());
}

#[test]
fn a_non_utf8_text_file_changed_on_both_sides_becomes_a_conflict_copy() {
    let p = Pair::new(&[("dane.txt", CP1250)], &[]);
    p.a.sync();
    p.b.sync();
    p.server.clock.advance(1000);
    let from_a = [CP1250, b"\xb3\x0a"].concat();
    assert!(p.a.write_bytes("dane.txt", &from_a));
    assert!(p.b.write_bytes("dane.txt", &[CP1250, b"\xea\x0a"].concat()));
    p.a.sync();
    let rb = p.b.sync();
    assert_eq!(rb.conflicts, vec!["dane.txt"]);
    assert_eq!(read_bytes(&p.b, &rb.conflict_copies[0]), from_a);
}

#[test]
fn deleting_on_both_devices_leaves_no_trace() {
    let p = Pair::new(&[("a.md", b"a\n"), ("b.md", b"b\n"), ("c.md", b"c\n")], &[]);
    p.a.sync();
    p.b.sync();
    assert!(p.a.remove("a.md"));
    assert!(p.b.remove("a.md"));
    assert_eq!(counts(&p.a.sync()), c(0, 0, 0, 1, 0, 0, 0));
    assert_eq!(counts(&p.b.sync()), Counts::default());
    assert!(p.b.engine.state_of("a.md").is_none());
    assert_eq!(
        p.server.files(FOLDER).keys().cloned().collect::<Vec<_>>(),
        vec!["b.md", "c.md"]
    );
}

#[test]
fn special_characters_in_names_round_trip() {
    let percent = "100% gotowe #1 ?.md";
    let p = Pair::new(
        &[
            (percent, b"procenty\n"),
            (
                "Notatki (stare)/[szkic] ąę & żółw.md",
                "nawiasy\n".as_bytes(),
            ),
            ("a+b=c; d,e'f.md", b"znaki\n"),
            (
                "Łódź/Źródła/Ćwiczenia/ŚWIT.md",
                "wielkie litery\n".as_bytes(),
            ),
            ("📓 Dziennik/😀 radość 👍🏽.md", "emoji 🎉\n".as_bytes()),
        ],
        &[],
    );
    assert_eq!(counts(&p.a.sync()), c(5, 0, 0, 0, 0, 0, 0));
    assert_eq!(counts(&p.b.sync()), c(0, 5, 0, 0, 0, 0, 0));
    assert_eq!(p.b.files(), p.a.files());
    assert_eq!(p.server.files(FOLDER), p.a.files());
    assert!(p.b.write(percent, "procenty\nzmiana\n"));
    assert_eq!(counts(&p.b.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(p.a.read(percent), "procenty\nzmiana\n");
}

#[test]
fn merged_text_reaches_the_server_as_written_locally() {
    let bom = b"\xef\xbb\xbf";
    let p = Pair::new(
        &[("win.md", &[bom.as_slice(), b"a\r\nb\r\nc\r\n"].concat())],
        &[],
    );
    p.a.sync();
    p.b.sync();
    assert!(p.a.write_bytes("win.md", &[bom.as_slice(), b"A\r\nb\r\nc\r\n"].concat()));
    assert!(p.b.write_bytes("win.md", &[bom.as_slice(), b"a\r\nb\r\nC\r\n"].concat()));
    p.a.sync();
    let rb = p.b.sync();
    assert_eq!(rb.merged, 1);
    let merged = [bom.as_slice(), b"A\r\nb\r\nC\r\n"].concat();
    assert_eq!(read_bytes(&p.b, "win.md"), merged);
    assert_eq!(p.server.bytes("Notatki/win.md").unwrap(), merged);
    assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(read_bytes(&p.a, "win.md"), merged);
    assert_eq!(counts(&p.b.sync()), Counts::default());
}

#[test]
fn renames_travel_as_renames() {
    for (supports_move, file_ids) in [(true, true), (true, false), (false, true)] {
        let p = Pair::with(
            &[
                ("Stara nazwa.md", "treść ąę\n".as_bytes()),
                ("inna.md", b"x\n"),
            ],
            &[],
            ServerOptions {
                supports_move,
                file_ids,
                ..ServerOptions::default()
            },
        );
        p.a.sync();
        p.b.sync();
        assert!(p.a.rename("Stara nazwa.md", "Projekty/Nowa nazwa.md"));
        let r = p.a.sync();
        assert_eq!(
            counts(&r),
            if supports_move {
                Counts::default()
            } else {
                c(1, 0, 0, 1, 0, 0, 0)
            }
        );
        assert_eq!(r.files_moved, i32::from(supports_move));
        p.b.changes.borrow_mut().clear();
        let rb = p.b.sync();
        assert_eq!(
            counts(&rb),
            if supports_move {
                Counts::default()
            } else {
                c(0, 1, 1, 0, 0, 0, 0)
            }
        );
        assert_eq!(rb.files_moved_here, i32::from(supports_move));
        assert_eq!(p.b.trash().len(), usize::from(!supports_move));
        let renamed = p.b.changes.borrow().iter().any(|c| {
            c.kind == ChangeType::Renamed
                && c.source == ChangeSource::Sync
                && c.old_path == "Stara nazwa.md"
                && c.path == "Projekty/Nowa nazwa.md"
        });
        assert_eq!(renamed, supports_move);
        assert_eq!(
            p.b.files(),
            map(&[("Projekty/Nowa nazwa.md", "treść ąę\n"), ("inna.md", "x\n")])
        );
        assert_eq!(counts(&p.a.sync()), Counts::default());
        assert_eq!(counts(&p.b.sync()), Counts::default());
    }
}
