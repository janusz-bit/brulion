//! The rows of `tests/core/drawing/tst_drawing_exmd.cpp` beyond LZ-String (those are in
//! `drawing.rs`): the Obsidian Excalidraw plugin's files (`excalidrawmd`), the one API of drawing
//! files (`drawingfile`) and malformed input. The fixtures `obsidian_*.excalidraw.md` are written
//! by `tests/data/drawing/make-fixtures.py` as the plugin writes its files.

use std::collections::HashSet;
use std::time::Instant;

use brulion_drawing::drawingfile::*;
use brulion_drawing::edit::*;
use brulion_drawing::excalidraw::{HEAD_BYTES, scene_json};
use brulion_drawing::excalidrawmd::*;
use brulion_drawing::geom::{Point, Rect};
use brulion_drawing::lzstring;
use brulion_drawing::svgwrite::{SvgOptions, safe_data_url, to_svg};
use brulion_drawing::*;
use brulion_qtjson::{Object, Value, parse};
use brulion_qtjson::{array_eq, object_eq, qt_double, value_eq};
use rand::{Rng, SeedableRng};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../../tests/data/drawing/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("missing fixture {path}: {e}"))
}

const PLUGIN_FRONTMATTER: &str = "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n==⚠  Switch to EXCALIDRAW VIEW in the MORE OPTIONS menu of this document. ⚠==\n\n";

/// The parts one after another.
fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// `PLUGIN_FRONTMATTER` + `rest`.
fn plugin(rest: &str) -> Vec<u8> {
    format!("{PLUGIN_FRONTMATTER}{rest}").into_bytes()
}

fn index_of(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > hay.len() {
        return None;
    }
    if needle.is_empty() {
        return Some(from);
    }
    hay[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    index_of(hay, needle, 0).is_some()
}

/// `QByteArray::left`.
fn left(b: &[u8], n: usize) -> &[u8] {
    &b[..n.min(b.len())]
}

/// `QByteArray::right`.
fn right(b: &[u8], n: usize) -> &[u8] {
    &b[b.len() - n.min(b.len())..]
}

/// `QByteArray::replace(before, after)`.
fn replace(b: &[u8], before: &[u8], after: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut at = 0;
    while let Some(i) = index_of(b, before, at) {
        out.extend_from_slice(&b[at..i]);
        out.extend_from_slice(after);
        at = i + before.len();
    }
    out.extend_from_slice(&b[at..]);
    out
}

fn show(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn new_stroke(id: &str) -> Element {
    let mut s = Element {
        id: id.into(),
        ..Element::default()
    };
    for i in 0..12 {
        s.points.push(StrokePoint {
            x: 100.0 + f64::from(i) * 6.0,
            y: 80.0 + 10.0 * (f64::from(i) / 2.0).sin(),
            pressure: 0.5,
        });
    }
    normalize_stroke(&mut s);
    s.seed = 5;
    s.version_nonce = 9;
    s.updated = 1761650000000;
    s
}

/// The block's content of a written plugin file.
fn block_of(file: &[u8]) -> Vec<u8> {
    match read_excalidraw_markdown(file) {
        Ok(read) => read.layout.bytes[read.layout.scene_from..read.layout.scene_to].to_vec(),
        Err(_) => Vec::new(),
    }
}

fn stroke_ids(d: &Drawing) -> Vec<String> {
    d.strokes.iter().map(|s| s.id.clone()).collect()
}

fn ids(list: &[&str]) -> HashSet<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// A text element as the plugin writes it: `shown` its text, `raw` its Markdown.
fn plugin_text(id: &str, x: f64, y: f64, shown: &str, raw: &str, container_id: &str) -> Object {
    let mut o = Object::new();
    o.insert("id", id);
    o.insert("type", "text");
    o.insert("x", qt_double(x));
    o.insert("y", qt_double(y));
    o.insert("width", 260);
    o.insert("height", 25);
    o.insert("angle", 0);
    o.insert("strokeColor", "#1e1e1e");
    o.insert("backgroundColor", "transparent");
    o.insert("fillStyle", "solid");
    o.insert("strokeWidth", 1);
    o.insert("strokeStyle", "solid");
    o.insert("roughness", 1);
    o.insert("opacity", 100);
    o.insert("groupIds", Value::Array(Vec::new()));
    o.insert("frameId", Value::Null);
    o.insert("roundness", Value::Null);
    o.insert("seed", 7);
    o.insert("version", 3);
    o.insert("versionNonce", 11);
    o.insert("isDeleted", false);
    o.insert("boundElements", Value::Null);
    o.insert("updated", qt_double(1761600000000.0));
    o.insert("link", Value::Null);
    o.insert("locked", false);
    o.insert("text", shown);
    o.insert("rawText", raw);
    o.insert("fontSize", 20);
    o.insert("fontFamily", 5);
    o.insert(
        "textAlign",
        if container_id.is_empty() {
            "left"
        } else {
            "center"
        },
    );
    o.insert(
        "verticalAlign",
        if container_id.is_empty() {
            "top"
        } else {
            "middle"
        },
    );
    o.insert(
        "containerId",
        if container_id.is_empty() {
            Value::Null
        } else {
            Value::from(container_id)
        },
    );
    o.insert("originalText", shown);
    o.insert("autoResize", true);
    o.insert("lineHeight", qt_double(1.25));
    o
}

const LINKED_RAW: &str = "Zobacz [[Plan ogrodu]] i [[Dom|dom]]";
const LABEL_RAW: &str = "![[Notatka z łąki#^blok1]]";

/// A plugin file (the json form) whose texts hold Obsidian's Markdown: a text with links
/// (Tx12Ab34) and a label transcluding a block (Lb34Cd56) in a rectangle (Rr5Kd9mq).
fn linked_plugin_file() -> Vec<u8> {
    let mut rect = plugin_text("Rr5Kd9mq", 300.0, 300.0, "", "", "");
    for key in [
        "text",
        "rawText",
        "originalText",
        "fontSize",
        "fontFamily",
        "textAlign",
        "verticalAlign",
        "containerId",
        "autoResize",
        "lineHeight",
    ] {
        rect.remove(key);
    }
    rect.insert("type", "rectangle");
    rect.insert("height", 80);
    rect.insert("version", 2);
    let mut bound = Object::new();
    bound.insert("type", "text");
    bound.insert("id", "Lb34Cd56");
    rect.insert("boundElements", Value::Array(vec![Value::Object(bound)]));
    let mut app_state = Object::new();
    app_state.insert("viewBackgroundColor", "#ffffff");
    let mut scene = Object::new();
    scene.insert("type", "excalidraw");
    scene.insert("version", 2);
    scene.insert(
        "source",
        "https://github.com/zsviczian/obsidian-excalidraw-plugin/releases/tag/2.16.0",
    );
    scene.insert(
        "elements",
        Value::Array(vec![
            Value::Object(plugin_text(
                "Tx12Ab34",
                10.0,
                10.0,
                "Zobacz Plan ogrodu i dom",
                LINKED_RAW,
                "",
            )),
            Value::Object(rect),
            Value::Object(plugin_text(
                "Lb34Cd56",
                305.0,
                327.0,
                "Żółta kartka",
                LABEL_RAW,
                "Rr5Kd9mq",
            )),
        ]),
    );
    scene.insert("appState", app_state);
    scene.insert("files", Object::new());
    cat(&[
        &plugin("# Excalidraw Data\n\n## Text Elements\n"),
        LINKED_RAW.as_bytes(),
        b" ^Tx12Ab34\n\n",
        LABEL_RAW.as_bytes(),
        b" ^Lb34Cd56\n\n%%\n## Drawing\n```json\n",
        &stringify_json(&Value::Object(scene), b"\t"),
        b"\n```\n%%",
    ])
}

/// The element `id` of a JSON array (empty: none).
fn element_by_id(elements: &[Value], id: &str) -> Object {
    elements
        .iter()
        .find(|v| v.get("id").to_qstring() == id)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn read_md(bytes: &[u8]) -> ExcalidrawMarkdownRead {
    read_excalidraw_markdown(bytes).unwrap_or_else(|e| panic!("not read ({e:?}): {}", show(bytes)))
}

fn write_file(file: &DrawingFile, d: &Drawing, now: i64) -> Vec<u8> {
    write_drawing_file(file, d, now, &SvgOptions::default())
}

/// `QRectF::contains(QRectF)`: `inner` inside `outer` (edges included); never for a rectangle
/// without width or height.
fn rect_contains(outer: &Rect, inner: &Rect) -> bool {
    let (o, i) = (outer.normalized(), inner.normalized());
    if o.w == 0.0 || o.h == 0.0 || i.w == 0.0 || i.h == 0.0 {
        return false;
    }
    i.left() >= o.left() && i.right() <= o.right() && i.top() >= o.top() && i.bottom() <= o.bottom()
}

// ---- The plugin's files -----------------------------------------------------------------------

#[test]
fn read_plugin_files() {
    let compressed = Encoding::CompressedJson;
    let json = Encoding::Json;
    let legacy = Encoding::Legacy;
    // (row, file, encoding, strokes, foreign, entries, tombstones, editable, eol)
    type Row<'a> = (
        &'a str,
        &'a str,
        Encoding,
        usize,
        usize,
        &'a [&'a str],
        usize,
        bool,
        &'a [u8],
    );
    let rows: [Row; 7] = [
        (
            "freedraw",
            "obsidian_freedraw.excalidraw.md",
            compressed,
            2,
            0,
            &[],
            1,
            true,
            b"\n",
        ),
        (
            "mixed",
            "obsidian_mixed.excalidraw.md",
            compressed,
            5,
            0,
            &["Zt8xQw1a", "Dw2Lin3s"],
            0,
            true,
            b"\n",
        ),
        (
            "frame",
            "obsidian_frame.excalidraw.md",
            compressed,
            2,
            1,
            &["Zt8xQw1a"],
            0,
            false,
            b"\n",
        ),
        (
            "json",
            "obsidian_json.excalidraw.md",
            json,
            2,
            0,
            &[],
            0,
            true,
            b"\n",
        ),
        (
            "crlf",
            "obsidian_crlf.excalidraw.md",
            compressed,
            3,
            0,
            &["Zt8xQw1a"],
            0,
            true,
            b"\r\n",
        ),
        (
            "commented",
            "obsidian_commented.excalidraw.md",
            compressed,
            2,
            0,
            &["Zt8xQw1a"],
            0,
            true,
            b"\n",
        ),
        (
            "legacy",
            "obsidian_legacy.excalidraw.md",
            legacy,
            1,
            0,
            &[],
            0,
            true,
            b"\n",
        ),
    ];
    for (row, file, encoding, strokes, foreign, entries, tombstones, is_editable, eol) in rows {
        let bytes = fixture(file);
        assert!(
            looks_like_excalidraw_markdown(left(&bytes, HEAD_BYTES)),
            "{row}"
        );
        let read = read_excalidraw_markdown(&bytes);
        assert!(read.is_ok(), "{row}: {:?}", read.err());
        let Ok(read) = read else { continue };
        assert_eq!(read.layout.encoding, encoding, "{row}");
        assert_eq!(read.drawing.strokes.len(), strokes, "{row}");
        assert_eq!(read.drawing.foreign.len(), foreign, "{row}");
        let entry_ids: Vec<&str> = read
            .layout
            .text_entries
            .iter()
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(entry_ids, entries, "{row}");
        assert_eq!(read.layout.tombstones.len(), tombstones, "{row}");
        assert_eq!(editable(&read.drawing), is_editable, "{row}");
        assert_eq!(read.layout.eol, eol, "{row}");
        assert_eq!(read.layout.bytes, bytes, "{row}");
        assert!(
            read.layout.scene_from > 0 && read.layout.scene_from <= read.layout.scene_to,
            "{row}"
        );
        assert!(read.layout.scene_to <= bytes.len(), "{row}");
        // Through the one API too.
        let f = read_drawing_file(&bytes).expect(row);
        assert_eq!(f.format, FileFormat::ExcalidrawMarkdown, "{row}");
        assert_eq!(f.writable, encoding != legacy, "{row}");
        assert!(f.markdown.is_some(), "{row}");
        assert_eq!(stroke_ids(&f.drawing), stroke_ids(&read.drawing), "{row}");
        assert_eq!(
            read_drawing(&bytes).expect(row).strokes.len(),
            strokes,
            "{row}"
        );
        if encoding == legacy {
            assert!(write_file(&f, &f.drawing, 1).is_empty(), "{row}");
        }
        if encoding == compressed {
            // The block as make-fixtures.py's port of lz-string wrote it: decompressed and
            // compressed again by Brulion's, the same characters.
            let block: Vec<u8> = bytes[read.layout.scene_from..read.layout.scene_to]
                .iter()
                .copied()
                .filter(|&c| c != b'\r' && c != b'\n')
                .collect();
            let block = String::from_utf8(block).expect(row); // (base64: ASCII)
            let scene = lzstring::decompress_from_base64(&block, lzstring::MAX_SCENE_BYTES);
            assert!(scene.is_some(), "{row}");
            let scene = scene.unwrap_or_default();
            assert!(
                scene.starts_with("{\n\t\"type\": \"excalidraw\",\n"),
                "{row}"
            );
            assert_eq!(lzstring::compress_to_base64(&scene), block, "{row}");
        }
    }
}

#[test]
fn text_entries_and_pressures() {
    let bytes = fixture("obsidian_mixed.excalidraw.md");
    let read = read_md(&bytes);
    let raw_of = |i: usize| {
        let e = &read.layout.text_entries[i];
        show(&bytes[e.from..e.to])
    };
    assert_eq!(raw_of(0), "Zażółć gęślą jaźń");
    assert_eq!(raw_of(1), "Pierwsza linia\nDruga: ąćęłńóśźż");
    // The entry's end: after " ^id" and the empty line.
    let last = &read.layout.text_entries[1];
    assert!(bytes[last.end..].starts_with(b"## Element Links\n"));
    // The elements: the freehand line with its pressures, the text with its text.
    let pen = &read.drawing.strokes[0];
    assert_eq!(pen.r#type, ElementType::Freedraw);
    assert!(!pen.simulate_pressure);
    assert_eq!(pen.points.len(), 24);
    assert_eq!(pen.points[1].pressure, 0.23);
    let text = &read.drawing.strokes[2];
    assert_eq!(text.r#type, ElementType::Text);
    assert_eq!(text.id, "Zt8xQw1a");
    assert_eq!(text.text, "Zażółć gęślą jaźń");
    assert_eq!(read.drawing.strokes[4].r#type, ElementType::Image);
    assert_eq!(read.drawing.strokes[4].file_id, "a1b2c3d4e5f60718");
    assert_eq!(read.drawing.paper, "#ffffff");
    assert_eq!(
        read.drawing.scene.value("source").to_qstring(),
        "https://github.com/zsviczian/obsidian-excalidraw-plugin/releases/tag/2.2.5"
    );
}

#[test]
fn write_keeps_the_rest() {
    let rows = [
        ("freedraw", "obsidian_freedraw.excalidraw.md"),
        ("json", "obsidian_json.excalidraw.md"),
        ("crlf", "obsidian_crlf.excalidraw.md"),
        ("commented", "obsidian_commented.excalidraw.md"),
        ("mixed", "obsidian_mixed.excalidraw.md"),
    ];
    for (row, file) in rows {
        let bytes = fixture(file);
        let read = read_md(&bytes);
        let layout = &read.layout;
        let mut d = read.drawing.clone();
        d.strokes.push(new_stroke("ż-nowa"));
        let now = 1761700000000;
        let out = write_excalidraw_markdown(layout, &d, now);
        // Every byte around the block as it was.
        assert_eq!(
            left(&out, layout.scene_from),
            left(&bytes, layout.scene_from),
            "{row}"
        );
        let tail = bytes.len() - layout.scene_to;
        assert_eq!(right(&out, tail), right(&bytes, tail), "{row}");
        // The block holds the drawing: the new stroke and every element as read.
        let again = read_md(&out);
        assert_eq!(again.layout.encoding, layout.encoding, "{row}");
        assert_eq!(stroke_ids(&again.drawing), stroke_ids(&d), "{row}");
        for i in 0..read.drawing.strokes.len() {
            assert!(
                object_eq(
                    &again.drawing.strokes[i].element,
                    &read.drawing.strokes[i].element
                ),
                "{row}: element {i}"
            );
        }
        assert_eq!(
            again.drawing.strokes.last().map(|s| &s.points),
            d.strokes.last().map(|s| &s.points),
            "{row}"
        );
        assert!(
            array_eq(&again.layout.tombstones, &layout.tombstones),
            "{row}"
        );
        assert!(
            object_eq(&again.drawing.scene, &read.drawing.scene),
            "{row}"
        );
        assert!(
            object_eq(&again.drawing.app_state, &read.drawing.app_state),
            "{row}"
        );
        let block = block_of(&out);
        if layout.encoding == Encoding::CompressedJson {
            // Lines of 256 characters with an empty line between, the file's line breaks.
            let lines: Vec<&[u8]> = block.split(|&c| c == b'\n').collect();
            assert!(lines.len() >= 3, "{row}");
            assert!(lines.last().is_some_and(|l| l.is_empty()), "{row}"); // (the line break before the closing fence)
            for i in 0..lines.len() - 1 {
                let mut line = lines[i];
                if layout.eol == b"\r\n" {
                    assert!(line.ends_with(b"\r"), "{row}: line {i}");
                    line = &line[..line.len() - 1];
                }
                if i % 2 == 1 {
                    assert!(line.is_empty(), "{row}: line {i}");
                } else {
                    assert!(!line.is_empty(), "{row}: line {i}");
                    assert!(line.len() <= 256, "{row}: line {i}");
                    if i + 2 < lines.len() {
                        assert_eq!(line.len(), 256, "{row}: line {i}");
                    }
                }
            }
        } else {
            assert!(
                contains(&block, b"\n\t\"type\": \"excalidraw\",\n"),
                "{row}"
            );
            assert!(block.starts_with(b"{\n\t\""), "{row}");
            assert!(block.ends_with(b"\n}\n"), "{row}");
        }
        // Written again without changes: the same bytes.
        assert_eq!(
            write_excalidraw_markdown(&again.layout, &again.drawing, now + 5000),
            out,
            "{row}"
        );
        // Through the one API: the same file.
        let f = read_drawing_file(&bytes).expect(row);
        assert_eq!(write_file(&f, &d, now), out, "{row}");
    }
}

#[test]
fn write_tombstones() {
    let bytes = fixture("obsidian_freedraw.excalidraw.md");
    let read = read_md(&bytes);
    let mut d = read.drawing.clone();
    let erased = d.strokes.remove(0);
    let now = 1761700000000;
    let out = write_excalidraw_markdown(&read.layout, &d, now);
    let again = read_md(&out);
    assert_eq!(stroke_ids(&again.drawing), stroke_ids(&d));
    assert_eq!(again.layout.tombstones.len(), 2);
    // The file's own tombstone is kept as it was.
    assert!(object_eq(
        &element_by_id(&again.layout.tombstones, "deleted_stroke_0000001"),
        &element_by_id(&read.layout.tombstones, "deleted_stroke_0000001")
    ));
    let buried = element_by_id(&again.layout.tombstones, &erased.id);
    assert!(buried.value("isDeleted").to_bool());
    assert_eq!(
        buried.value("version").to_integer(),
        i64::from(erased.version) + 1
    );
    assert_eq!(buried.value("updated").to_integer(), now);
    assert_ne!(
        buried.value("versionNonce").to_integer(),
        i64::from(erased.version_nonce)
    );
    assert!(value_eq(
        buried.value("points"),
        erased.element.value("points")
    ));
    // Written again: the tombstone stays as it is (no second version).
    let twice = write_excalidraw_markdown(&again.layout, &again.drawing, now + 1000);
    assert_eq!(twice, out);
    // The element back (undo, another device): no tombstone for it any more.
    let mut back = again.drawing.clone();
    back.strokes.insert(0, erased);
    let revived = read_md(&write_excalidraw_markdown(&again.layout, &back, now + 2000));
    assert_eq!(revived.layout.tombstones.len(), 1);
    assert_eq!(stroke_ids(&revived.drawing), stroke_ids(&back));
}

fn index_in(d: &Drawing, id: &str) -> usize {
    d.strokes
        .iter()
        .position(|s| s.id == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

#[test]
fn text_entries_follow_edits() {
    let bytes = fixture("obsidian_mixed.excalidraw.md");
    let read = read_md(&bytes);
    let now = 1761700000000;
    let second = "Pierwsza linia\nDruga: ąćęłńóśźż ^Dw2Lin3s\n\n";
    let links = "## Element Links\nRr5Kd9mq: [[Plan ogrodu]]\n\n## Embedded Files\n\
                 a1b2c3d4e5f60718: [[Pasted Image 20261028143205.png]]\n\n%%\n## Drawing\n";
    assert!(contains(&bytes, second.as_bytes()));
    assert!(contains(&bytes, links.as_bytes()));

    // Edited: the entry and rawText follow.
    let mut edited = read.drawing.clone();
    let i = index_in(&edited, "Zt8xQw1a");
    let text = &mut edited.strokes[i];
    text.text = "Żółw".into();
    text.original_text = "Żółw".into();
    text.version += 1;
    let out = write_excalidraw_markdown(&read.layout, &edited, now);
    assert!(contains(
        &out,
        format!("## Text Elements\nŻółw ^Zt8xQw1a\n\n{second}{links}").as_bytes()
    ));
    assert!(!contains(&out, "Zażółć gęślą jaźń ^Zt8xQw1a".as_bytes()));
    assert!(out.starts_with(left(PLUGIN_FRONTMATTER.as_bytes(), 60)));
    assert!(contains(
        &out,
        "Notatka z tyłu: Zażółć gęślą jaźń\n\n# Excalidraw Data\n\n## Text Elements\n".as_bytes()
    ));
    let again = read_md(&out);
    assert_eq!(
        element_by_id(&again.layout.elements, "Zt8xQw1a")
            .value("rawText")
            .to_qstring(),
        "Żółw"
    );
    assert_eq!(
        element_by_id(&again.layout.elements, "Dw2Lin3s")
            .value("rawText")
            .to_qstring(),
        "Pierwsza linia\nDruga: ąćęłńóśźż"
    );
    assert_eq!(again.layout.text_entries.len(), 2);
    // Written again unchanged: the same bytes.
    assert_eq!(
        write_excalidraw_markdown(&again.layout, &again.drawing, now + 1),
        out
    );

    // A multi-line text edited.
    let mut lines = read.drawing.clone();
    let i = index_in(&lines, "Dw2Lin3s");
    let two = &mut lines.strokes[i];
    two.text = "Jedna\nDwie\nTrzy".into();
    two.original_text = two.text.clone();
    two.version += 1;
    let lines_out = write_excalidraw_markdown(&read.layout, &lines, now);
    assert!(contains(
        &lines_out,
        format!("Zażółć gęślą jaźń ^Zt8xQw1a\n\nJedna\nDwie\nTrzy ^Dw2Lin3s\n\n{links}").as_bytes()
    ));

    // Removed: its entry goes, a tombstone is written.
    let mut removed = read.drawing.clone();
    removed.strokes.remove(index_in(&removed, "Zt8xQw1a"));
    let removed_out = write_excalidraw_markdown(&read.layout, &removed, now);
    assert!(!contains(&removed_out, b"^Zt8xQw1a"));
    assert!(contains(
        &removed_out,
        format!("## Text Elements\n{second}{links}").as_bytes()
    ));
    let again = read_md(&removed_out);
    assert!(
        element_by_id(&again.layout.tombstones, "Zt8xQw1a")
            .value("isDeleted")
            .to_bool()
    );
    assert_eq!(again.layout.text_entries.len(), 1);

    // New: no entry (the plugin adds it with its own id), its rawText set.
    let mut added = read.drawing.clone();
    let fresh = Element {
        r#type: ElementType::Text,
        id: "NowyTekst-123456789012".into(),
        r#box: Rect::new(10.0, 10.0, 80.0, 25.0),
        text: "Nowy ąę".into(),
        original_text: "Nowy ąę".into(),
        ..Element::default()
    };
    added.strokes.push(fresh.clone());
    let added_out = write_excalidraw_markdown(&read.layout, &added, now);
    assert!(!contains(&added_out, b"^NowyTekst"));
    assert!(left(&added_out, read.layout.scene_from) == left(&bytes, read.layout.scene_from));
    let again = read_md(&added_out);
    assert_eq!(
        element_by_id(&again.layout.elements, &fresh.id)
            .value("rawText")
            .to_qstring(),
        "Nowy ąę"
    );

    // A rectangle moved: its element link (an entry of "Element Links") stays.
    let mut moved = read.drawing.clone();
    let i = index_in(&moved, "Rr5Kd9mq");
    let rect = &mut moved.strokes[i];
    rect.r#box.translate(Point::new(30.0, 0.0));
    rect.version += 1;
    let moved_out = write_excalidraw_markdown(&read.layout, &moved, now);
    assert_eq!(
        left(&moved_out, read.layout.scene_from),
        left(&bytes, read.layout.scene_from)
    );
    let again = read_md(&moved_out);
    assert_eq!(
        element_by_id(&again.layout.elements, "Rr5Kd9mq")
            .value("link")
            .to_qstring(),
        "[[Plan ogrodu]]"
    );
}

#[test]
fn crlf_entries_follow_edits() {
    let bytes = fixture("obsidian_crlf.excalidraw.md");
    let read = read_md(&bytes);
    let mut d = read.drawing.clone();
    let last = d.strokes.len() - 1;
    {
        let text = &mut d.strokes[last];
        assert_eq!(text.id, "Zt8xQw1a");
        text.text = "Żółw".into();
        text.original_text = "Żółw".into();
        text.version += 1;
    }
    let out = write_excalidraw_markdown(&read.layout, &d, 1761700000000);
    assert!(contains(
        &out,
        "## Text Elements\r\nŻółw ^Zt8xQw1a\r\n\r\n%%\r\n## Drawing\r\n```compressed-json\r\n"
            .as_bytes()
    ));
    // Every line break still CRLF, also in a text of two lines.
    for (i, &c) in out.iter().enumerate() {
        if c == b'\n' {
            assert!(i > 0 && out[i - 1] == b'\r', "at {i}");
        }
    }
    {
        let text = &mut d.strokes[last];
        text.text = "Dwie\nlinie".into();
        text.original_text = "Dwie\nlinie".into();
        text.version += 1;
    }
    let two_lines = write_excalidraw_markdown(&read.layout, &d, 1761700000000);
    assert!(contains(
        &two_lines,
        b"## Text Elements\r\nDwie\r\nlinie ^Zt8xQw1a\r\n\r\n%%"
    ));
    let back = read_md(&two_lines);
    assert_eq!(back.layout.text_entries.len(), 1);
    assert_eq!(
        back.drawing.strokes.last().map(|s| s.text.as_str()),
        Some("Dwie\nlinie")
    );
}

#[test]
fn not_a_plugin_file() {
    let no_scene = ReadError::NoScene;
    let corrupt = ReadError::Corrupt;
    let block = "%%\n## Drawing\n```compressed-json\n";
    let rows: Vec<(&str, Vec<u8>, ReadError)> = vec![
        (
            "a note quoting a drawing",
            b"---\ntitle: Notatka\n---\n## Drawing\n```json\n{\"type\":\"excalidraw\"}\n```\n"
                .to_vec(),
            no_scene,
        ),
        (
            "no frontmatter",
            b"excalidraw-plugin: parsed\n## Drawing\n```json\n{\"type\":\"excalidraw\"}\n```\n"
                .to_vec(),
            no_scene,
        ),
        ("empty", Vec::new(), no_scene),
        (
            "the key but no block",
            plugin("# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n%%"),
            corrupt,
        ),
        ("no drawing heading", plugin("Zwykły tekst ąę\n"), corrupt),
        (
            "broken base64",
            plugin(&format!("{block}N4Ig!gngDg\n```\n%%")),
            corrupt,
        ),
        (
            "non-ASCII in base64",
            plugin(&format!("{block}N4Igążć\n```\n%%")),
            corrupt,
        ),
        (
            "no end mark",
            plugin(&format!("{block}AAAA\n```\n%%")),
            corrupt,
        ),
        (
            "not JSON",
            plugin(&format!("{block}BYUwNmD2Q===\n```\n%%")),
            corrupt,
        ),
        (
            "not a scene",
            plugin(&format!("{block}N4IgLgngDgpiBcID2YAWMBOIC+Q=\n```\n%%")),
            corrupt,
        ),
        (
            "no closing fence",
            plugin("%%\n## Drawing\n```json\n{\"type\":\"excalidraw\",\"elements\":[]}\n"),
            corrupt,
        ),
        (
            "json not a scene",
            plugin("%%\n## Drawing\n```json\n{\"type\":\"other\"}\n```\n%%"),
            corrupt,
        ),
        (
            "json elements not an array",
            plugin("%%\n## Drawing\n```json\n{\"type\":\"excalidraw\",\"elements\":7}\n```\n%%"),
            corrupt,
        ),
        (
            "json without a brace",
            plugin("%%\n## Drawing\n```json\nnic\n```\n%%"),
            corrupt,
        ),
    ];
    for (row, bytes, error) in rows {
        assert_eq!(read_excalidraw_markdown(&bytes).err(), Some(error), "{row}");
        assert_eq!(read_drawing_file(&bytes).err(), Some(error), "{row}");
    }
}

#[test]
fn smallest_plugin_files() {
    // The plugin's own empty drawing: no text, no elements; and the json form with CRLF.
    let compressed = plugin(
        "# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```compressed-json\n\
         N4IgLgngDgpiBcIYA8DGBDANgSwCYCd0B3EAGhADcZ8BnbAewDsEAmcmTGAWxkbBoQBtALrl0UKAGUw6M\
         HHjAAvuQBm2TgIWLFQA\n```\n%%",
    );
    let read = read_md(&compressed);
    assert!(read.drawing.strokes.is_empty());
    assert!(editable(&read.drawing));
    // A first stroke: the block rewritten, the rest as it was.
    let mut d = read.drawing.clone();
    d.strokes.push(new_stroke("pierwsza"));
    let out = write_excalidraw_markdown(&read.layout, &d, 1);
    assert!(out.starts_with(&plugin(
        "# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```compressed-json\n"
    )));
    assert!(out.ends_with(b"\n```\n%%"));
    assert_eq!(read_drawing(&out).map(|d| d.strokes.len()), Ok(1));

    let json = replace(
        &plugin(
            "%%\n## Drawing\n```json\n{\"type\":\"excalidraw\",\
             \"elements\":[]}  trailing garbage\n```\n%%",
        ),
        b"\n",
        b"\r\n",
    );
    let crlf = read_md(&json);
    assert_eq!(crlf.layout.encoding, Encoding::Json);
    assert_eq!(crlf.layout.eol, b"\r\n");
    let crlf_out = write_excalidraw_markdown(&crlf.layout, &d, 1);
    assert!(crlf_out.ends_with(b"\r\n}\r\n```\r\n%%"));
    assert!(!contains(&crlf_out, b"trailing garbage"));
    assert_eq!(read_drawing(&crlf_out).map(|d| d.strokes.len()), Ok(1));
    // The tab-indented JSON in the file's line breaks too.
    assert!(contains(&crlf_out, b"\r\n```json\r\n{\r\n\t\""));
    for (i, &c) in crlf_out.iter().enumerate() {
        if c == b'\n' {
            assert_eq!(crlf_out[i - 1], b'\r', "at {i}");
        }
    }
}

#[test]
fn headings_in_text() {
    // A text element "# Drawing" before the real one: the first heading followed by the block.
    let bytes = plugin(
        "# Excalidraw Data\n\n## Text Elements\n# Drawing ^Ab12Cd34\n\n%%\n## Drawing\n\
         ```compressed-json\nN4IgLgngDgpiBcIYA8DGBDANgSwCYCd0B3EAGhADcZ8BnbAewDsEAmcmTGAW\
         xkbBoQBtALrl0UKAGUw6MHHjAAvuQBm2TgIWLFQA\n```\n%%",
    );
    let read = read_md(&bytes);
    assert_eq!(read.layout.text_entries.len(), 1);
    assert_eq!(read.layout.text_entries[0].id, "Ab12Cd34");
    assert!(bytes[read.layout.scene_from..].starts_with(b"N4Ig"));
}

#[test]
fn head_checks() {
    let svg = fixture("excalidraw_freedraw.svg");
    let rows: Vec<(&str, Vec<u8>, bool, bool)> = vec![
        ("plugin frontmatter", plugin(""), true, false),
        (
            "raw mode",
            b"---\nexcalidraw-plugin: raw\n---\n".to_vec(),
            true,
            false,
        ),
        (
            "BOM",
            cat(&[b"\xEF\xBB\xBF", PLUGIN_FRONTMATTER.as_bytes()]),
            true,
            false,
        ),
        ("CRLF", replace(&plugin(""), b"\n", b"\r\n"), true, false),
        (
            "quoted key",
            b"---\n\"excalidraw-plugin\": parsed\n---\n".to_vec(),
            true,
            false,
        ),
        (
            "single-quoted key",
            b"---\n'excalidraw-plugin' : parsed\n---\n".to_vec(),
            true,
            false,
        ),
        (
            "after other keys",
            "---\ntitle: Szkic ćwiczeń\naliases: [a, b]\nexcalidraw-plugin: parsed\n---\n"
                .as_bytes()
                .to_vec(),
            true,
            false,
        ),
        (
            "cut inside the frontmatter",
            b"---\ntags: [x]\nexcalidraw-plugin: par".to_vec(),
            true,
            false,
        ),
        (
            "the key in the body",
            b"---\ntitle: x\n---\nexcalidraw-plugin: parsed\n".to_vec(),
            false,
            false,
        ),
        (
            "a longer key",
            b"---\nexcalidraw-plugin-x: parsed\n---\n".to_vec(),
            false,
            false,
        ),
        (
            "an indented key",
            b"---\nmeta:\n  excalidraw-plugin: parsed\n---\n".to_vec(),
            false,
            false,
        ),
        (
            "no colon",
            b"---\nexcalidraw-plugin\n---\n".to_vec(),
            false,
            false,
        ),
        (
            "no frontmatter",
            b"excalidraw-plugin: parsed\n".to_vec(),
            false,
            false,
        ),
        (
            "four dashes",
            b"----\nexcalidraw-plugin: parsed\n---\n".to_vec(),
            false,
            false,
        ),
        ("empty", Vec::new(), false, false),
        (
            "scene",
            b"{\n  \"type\": \"excalidraw\",\n  \"version\": 2".to_vec(),
            false,
            true,
        ),
        (
            "scene after BOM and spaces",
            b"\xEF\xBB\xBF \r\n{\"type\":\"excalidraw\"}".to_vec(),
            false,
            true,
        ),
        ("other JSON", b"{\"type\":\"other\"}".to_vec(), false, false),
        ("array", b"[\"excalidraw\"]".to_vec(), false, false),
        ("svg", left(&svg, HEAD_BYTES).to_vec(), false, false),
    ];
    for (row, head, markdown, json) in rows {
        assert_eq!(looks_like_excalidraw_markdown(&head), markdown, "{row}");
        assert_eq!(looks_like_excalidraw_json(&head), json, "{row}");
    }
}

#[test]
fn drawing_file_dispatch() {
    let rows = [
        ("svg", "excalidraw_freedraw.svg", FileFormat::Svg, "svg"),
        (
            "excalidraw",
            "excalidraw_freedraw.excalidraw",
            FileFormat::Excalidraw,
            "excalidraw",
        ),
        (
            "shapes excalidraw",
            "excalidraw_shapes.excalidraw",
            FileFormat::Excalidraw,
            "excalidraw",
        ),
        (
            "plugin",
            "obsidian_freedraw.excalidraw.md",
            FileFormat::ExcalidrawMarkdown,
            "excalidrawMd",
        ),
    ];
    for (row, file, format, name) in rows {
        let bytes = fixture(file);
        let f = read_drawing_file(&bytes).expect(row);
        assert_eq!(f.format, format, "{row}");
        assert_eq!(format_name(f.format), name, "{row}");
        assert!(f.writable, "{row}");
        assert_eq!(
            f.markdown.is_some(),
            f.format == FileFormat::ExcalidrawMarkdown,
            "{row}"
        );
        assert_eq!(
            stroke_ids(&read_drawing(&bytes).expect(row)),
            stroke_ids(&f.drawing),
            "{row}"
        );
        // By name and start.
        let head = left(&bytes, HEAD_BYTES);
        assert!(looks_like_drawing_file(file, head), "{row}");
        assert!(looks_like_drawing_file(&file.to_uppercase(), head), "{row}");
        assert!(
            !looks_like_drawing_file(&format!("{file}.txt"), head),
            "{row}"
        );
        // Written in its own format, read back the same.
        let written = write_file(&f, &f.drawing, 1761700000000);
        assert!(!written.is_empty(), "{row}");
        let back = read_drawing_file(&written).expect(row);
        assert_eq!(back.format, f.format, "{row}");
        assert_eq!(stroke_ids(&back.drawing), stroke_ids(&f.drawing), "{row}");
        for (b, s) in back.drawing.strokes.iter().zip(&f.drawing.strokes) {
            assert_eq!(b.points, s.points, "{row}: {}", s.id);
            assert_eq!(b.r#box, s.r#box, "{row}: {}", s.id);
        }
        if f.format == FileFormat::Excalidraw {
            // Excalidraw's layout: two spaces, its keys in serializeAsJSON's order, a line break
            // at the end.
            assert!(
                written.starts_with(
                    b"{\n  \"type\": \"excalidraw\",\n  \"version\": 2,\n  \"source\": \""
                ),
                "{row}"
            );
            assert!(
                contains(&written, b"\n  \"elements\": [\n    {\n      \""),
                "{row}"
            );
            let at = |needle: &[u8]| index_of(&written, needle, 0);
            assert!(
                at(b"\n  \"elements\": [") < at(b"\n  \"appState\": {\n    \""),
                "{row}"
            );
            assert!(at(b"\n  \"appState\": {") < at(b"\n  \"files\": "), "{row}");
            assert!(written.ends_with(b"\n}\n"), "{row}");
            assert_eq!(write_file(&back, &back.drawing, 1), written, "{row}");
        }
        if f.format == FileFormat::Svg {
            assert_eq!(written, to_svg(&f.drawing, &SvgOptions::default()), "{row}");
        }
    }
}

#[test]
fn large_excalidraw_file_stays_a_drawing() {
    // Written larger than HEAD_BYTES: "type": "excalidraw" still opens it, so the file is still
    // a drawing by its start (embeds, the picture view, sync's guard).
    let bytes = fixture("excalidraw_freedraw.excalidraw");
    let f = read_drawing_file(&bytes).expect("read");
    let mut d = f.drawing.clone();
    for i in 0..20 {
        d.strokes.push(new_stroke(&format!("kreska-ż-{i}")));
    }
    d.scene.insert("prevTextMode", "parsed"); // a key of the plugin's own: after the others
    let written = write_file(&f, &d, 1761700000000);
    assert!(written.len() > 4 * HEAD_BYTES, "{}", written.len());
    assert!(looks_like_excalidraw_json(left(&written, HEAD_BYTES)));
    assert!(looks_like_drawing_file(
        "Szkic ćwiczeń.excalidraw",
        left(&written, HEAD_BYTES)
    ));
    assert!(
        written.starts_with(b"{\n  \"type\": \"excalidraw\",\n  \"version\": 2,\n  \"source\": ")
    );
    assert!(written.ends_with(b"\n  \"files\": {},\n  \"prevTextMode\": \"parsed\"\n}\n"));
    let back = read_drawing_file(&written).expect("read back");
    assert_eq!(back.format, FileFormat::Excalidraw);
    assert_eq!(stroke_ids(&back.drawing), stroke_ids(&d));
    assert_eq!(
        back.drawing.scene.value("prevTextMode").to_qstring(),
        "parsed"
    );
    // The same as JSON as the scene written compact.
    let object = |json: &[u8]| {
        parse(json)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    };
    assert!(object_eq(&object(&written), &object(&scene_json(&d))));
}

#[test]
fn text_moved_keeps_its_markdown() {
    // The plugin reads a text's entry (its Markdown: links, transclusions) before the scene's
    // text. A text only moved, recoloured or carried by its shape keeps its entry and rawText;
    // only a text changed in Brulion gets its new text as both.
    let rows = [
        ("text moved", "move text", false),
        ("shape moved with its label", "move shape", false),
        ("recoloured", "recolour", false),
        ("to the front", "front", false),
        ("changed and changed back", "same text", false),
        ("text changed", "change text", true),
    ];
    for (row, edit, changes_text) in rows {
        let bytes = linked_plugin_file();
        let read = read_md(&bytes);
        assert_eq!(read.layout.encoding, Encoding::Json, "{row}");
        assert_eq!(read.layout.text_entries.len(), 2, "{row}");
        assert!(editable(&read.drawing), "{row}");
        let mut d = read.drawing.clone();
        let stamp = EditStamp::at(1761700000000);
        let metrics = TextMetrics::default();
        let changed = "Nowy tekst: źdźbło";
        match edit {
            "move text" => {
                move_elements(&mut d, &ids(&["Tx12Ab34"]), Point::new(30.0, 0.0), &stamp)
            }
            "move shape" => move_elements(
                &mut d,
                &ids(&["Rr5Kd9mq", "Lb34Cd56"]),
                Point::new(0.0, -40.0),
                &stamp,
            ),
            "recolour" => {
                recolor_elements(&mut d, &ids(&["Tx12Ab34", "Lb34Cd56"]), "#e03131", &stamp);
            }
            "front" => reorder_elements(&mut d, &ids(&["Tx12Ab34"]), Reorder::ToFront, &stamp),
            "same text" => {
                set_text(&mut d, "Tx12Ab34", "Inny tekst", &metrics, &stamp);
                set_text(
                    &mut d,
                    "Tx12Ab34",
                    "Zobacz Plan ogrodu i dom",
                    &metrics,
                    &stamp,
                );
            }
            _ => set_text(&mut d, "Tx12Ab34", changed, &metrics, &stamp),
        }
        let out = write_excalidraw_markdown(&read.layout, &d, stamp.now);
        assert!(
            d.strokes[index_in(&d, "Tx12Ab34")].version > 3
                || d.strokes[index_in(&d, "Lb34Cd56")].version > 3,
            "{row}"
        );
        let again = read_md(&out);
        let text = element_by_id(&again.layout.elements, "Tx12Ab34");
        let label = element_by_id(&again.layout.elements, "Lb34Cd56");
        assert_eq!(label.value("rawText").to_qstring(), LABEL_RAW, "{row}");
        assert!(
            contains(&out, format!("{LABEL_RAW} ^Lb34Cd56\n").as_bytes()),
            "{row}"
        );
        if !changes_text {
            // Every byte before the block as it was: both entries untouched.
            assert_eq!(
                left(&out, read.layout.scene_from),
                left(&bytes, read.layout.scene_from),
                "{row}"
            );
            assert_eq!(text.value("rawText").to_qstring(), LINKED_RAW, "{row}");
            assert_eq!(
                text.value("originalText").to_qstring(),
                "Zobacz Plan ogrodu i dom",
                "{row}"
            );
        } else {
            assert!(
                contains(
                    &out,
                    format!("## Text Elements\n{changed} ^Tx12Ab34\n\n{LABEL_RAW}").as_bytes()
                ),
                "{row}"
            );
            assert!(!contains(&out, b"[[Plan ogrodu]]"), "{row}");
            assert_eq!(text.value("rawText").to_qstring(), changed, "{row}");
        }
        // Written again from the file just written: the same bytes.
        assert_eq!(
            write_excalidraw_markdown(&again.layout, &again.drawing, stamp.now + 1),
            out,
            "{row}"
        );
    }
}

#[test]
fn raw_text_across_saves() {
    // The editor keeps its elements (with the element each was read with) across saves; after
    // a save the file written is the layout of the next one (DrawingCanvas::markSaved). The
    // raw text written once stays in later saves.
    let bytes = linked_plugin_file();
    let read = read_md(&bytes);
    let stamp = EditStamp::at(1761700000000);
    let metrics = TextMetrics::default();
    // The first save after `edit`, and the second: another stroke, against the file written.
    let save_twice = |edit: &dyn Fn(&mut Drawing)| -> (Vec<u8>, Vec<u8>) {
        let mut d = read.drawing.clone();
        edit(&mut d);
        let first = write_excalidraw_markdown(&read.layout, &d, stamp.now);
        let Ok(saved) = read_excalidraw_markdown(&first) else {
            return (first, Vec::new());
        };
        d.strokes.push(new_stroke("potem"));
        let second = write_excalidraw_markdown(&saved.layout, &d, stamp.now + 1000);
        (first, second)
    };
    let raw_of = |file: &[u8], id: &str| -> Value {
        match read_excalidraw_markdown(file) {
            Ok(r) => element_by_id(&r.layout.elements, id)
                .value("rawText")
                .clone(),
            Err(_) => Value::Null,
        }
    };

    // A text changed in Brulion: its new text (not the one read) in the second save too.
    let (first, second) =
        save_twice(&|d| set_text(d, "Tx12Ab34", "Żółw i [[link]]?", &metrics, &stamp));
    assert_eq!(raw_of(&first, "Tx12Ab34").to_qstring(), "Żółw i [[link]]?");
    assert_eq!(raw_of(&second, "Tx12Ab34").to_qstring(), "Żółw i [[link]]?");
    assert!(contains(
        &second,
        "## Text Elements\nŻółw i [[link]]? ^Tx12Ab34\n\n".as_bytes()
    ));
    assert_eq!(raw_of(&second, "Lb34Cd56").to_qstring(), LABEL_RAW);

    // A text new in Brulion: its rawText in the second save too.
    let (first, second) = save_twice(&|d| {
        let style = TextStyle::default();
        d.strokes.push(new_text(
            Point::new(40.0, 200.0),
            "Nowy ąę",
            &style,
            &metrics,
            &stamp,
        ));
    });
    let first_read = read_md(&first);
    let new_id = first_read
        .drawing
        .strokes
        .last()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    assert_eq!(raw_of(&first, &new_id).to_qstring(), "Nowy ąę");
    assert_eq!(raw_of(&second, &new_id).to_qstring(), "Nowy ąę");
    assert!(!contains(&second, format!(" ^{new_id}").as_bytes()));

    // A text moved after the first save: its links stay.
    let (_, second) = save_twice(&|d| {
        move_elements(d, &ids(&["Tx12Ab34"]), Point::new(5.0, 5.0), &stamp);
    });
    assert_eq!(raw_of(&second, "Tx12Ab34").to_qstring(), LINKED_RAW);
    assert!(contains(
        &second,
        format!("## Text Elements\n{LINKED_RAW} ^Tx12Ab34\n").as_bytes()
    ));

    // The file changed meanwhile (another device wrote another text), this text moved here and
    // kept as it is here (DrawingCanvas::takeExternal, "changed here wins"): the entry gets this
    // text's own Markdown back, its links included.
    let mut theirs = read.drawing.clone();
    set_text(&mut theirs, "Tx12Ab34", "Inny tekst", &metrics, &stamp);
    let other = read_md(&write_excalidraw_markdown(&read.layout, &theirs, stamp.now));
    let mut mine = read.drawing.clone();
    move_elements(
        &mut mine,
        &ids(&["Tx12Ab34"]),
        Point::new(30.0, 0.0),
        &stamp,
    );
    let merged = write_excalidraw_markdown(&other.layout, &mine, stamp.now + 2000);
    assert_eq!(raw_of(&merged, "Tx12Ab34").to_qstring(), LINKED_RAW);
    assert!(contains(
        &merged,
        format!("## Text Elements\n{LINKED_RAW} ^Tx12Ab34\n").as_bytes()
    ));
    assert!(!contains(&merged, b"Inny tekst"));
}

#[test]
fn crafted_files_read_in_linear_time() {
    // Many "%%" lines in "Text Elements", many "# Drawing" headings before a far backtick: each
    // made the reader scan to the end again (quadratic — minutes for a few MB). Read on the GUI
    // thread (embeds, the picture view, the editor): it must stay linear.
    //
    // Checked as the C++ does, by a generous time bound on the read (wall clock here, the C++
    // measures CPU time): 1500 ms, ten times that in an unoptimised build. Linear reads take a
    // few ms (some tens unoptimised); the quadratic ones took seconds to minutes in either.
    let scene = "```json\n{\"type\":\"excalidraw\",\"elements\":[]}\n```\n%%";
    let rows: [(&str, Vec<u8>, bool); 3] = [
        (
            "%% lines",
            plugin(&format!(
                "# Excalidraw Data\n## Text Elements\n{}%%\n## Drawing\n{scene}",
                "%%\n".repeat(300_000)
            )),
            true,
        ),
        (
            "headings before a backtick",
            plugin(&format!("{}`", "# Drawing\nx\n".repeat(300_000))),
            false,
        ),
        (
            "headings before an unclosed block",
            plugin(&format!(
                "{}## Drawing\n```json\n{{\"type\":\"excalidraw\",\"elements\":[]}}\n",
                "## Drawing\nż\n".repeat(300_000)
            )),
            false,
        ),
    ];
    let bound_ms: u128 = if cfg!(debug_assertions) { 15_000 } else { 1500 };
    for (row, bytes, readable) in rows {
        let timer = Instant::now();
        let read = read_excalidraw_markdown(&bytes);
        let ms = timer.elapsed().as_millis();
        assert_eq!(read.is_ok(), readable, "{row}");
        assert_eq!(
            read.err().unwrap_or(ReadError::None),
            if readable {
                ReadError::None
            } else {
                ReadError::Corrupt
            },
            "{row}"
        );
        println!("{row}: {ms} ms");
        assert!(ms < bound_ms, "{row}: {ms} ms");
    }
}

#[test]
fn preview_drawing_boxes() {
    let f = read_drawing_file(&fixture("obsidian_frame.excalidraw.md")).expect("frame");
    assert!(!editable(&f.drawing));
    let preview = preview_drawing(&f.drawing);
    assert!(editable(&preview));
    assert_eq!(preview.strokes.len(), f.drawing.strokes.len() + 1);
    let b = preview.strokes.last().expect("a box");
    assert_eq!(b.r#type, ElementType::Rectangle);
    assert_eq!(b.r#box, Rect::new(360.0, 180.0, 400.0, 300.0));
    assert_eq!(b.stroke_style, StrokeStyle::Dashed);
    assert_eq!(b.color, FOREIGN_BOX_COLOR);
    assert!(rect_contains(
        &bounds(&preview),
        &Rect::new(360.0, 180.0, 400.0, 300.0)
    ));
    // An editable drawing as it is; foreign elements without a box left out.
    let plain = preview_drawing(
        &read_drawing(&fixture("obsidian_freedraw.excalidraw.md")).expect("freedraw"),
    );
    assert_eq!(plain.strokes.len(), 2);
    let frame = |pairs: &[(&str, Value)]| {
        let mut o = Object::new();
        o.insert("type", "frame");
        for (k, v) in pairs {
            o.insert(*k, v.clone());
        }
        Value::Object(o)
    };
    let mut odd = Drawing::default();
    odd.foreign.push(frame(&[("x", Value::from("zero"))]));
    odd.foreign.push(frame(&[
        ("x", qt_double(1e12)),
        ("y", Value::from(0)),
        ("width", Value::from(1)),
        ("height", Value::from(1)),
    ]));
    odd.foreign.push(frame(&[
        ("x", Value::from(50)),
        ("y", Value::from(40)),
        ("width", Value::from(-20)),
        ("height", Value::from(10)),
    ]));
    odd.foreign.push(Value::from(7));
    let odd_preview = preview_drawing(&odd);
    assert_eq!(odd_preview.strokes.len(), 1);
    assert_eq!(
        odd_preview.strokes[0].r#box,
        Rect::new(30.0, 40.0, 20.0, 10.0)
    );
}

#[test]
fn stringify_json_layout() {
    let object = |pairs: Vec<(&str, Value)>| {
        let mut o = Object::new();
        for (k, v) in pairs {
            o.insert(k, v);
        }
        Value::Object(o)
    };
    let rows: Vec<(&str, Value, &[u8], &[u8])> =
        vec![
        ("empty object", object(vec![]), b"\t", b"{}"),
        ("empty array", Value::Array(vec![]), b"\t", b"[]"),
        (
            "nested",
            object(vec![
                (
                    "a",
                    Value::Array(vec![
                        Value::from(1),
                        object(vec![("b", Value::Array(vec![]))]),
                    ]),
                ),
                ("c", object(vec![])),
                ("d", Value::from("Zażółć gęślą jaźń")),
                ("e", Value::Null),
                ("f", Value::from(true)),
                ("g", qt_double(2.5)),
            ]),
            b"\t",
            "{\n\t\"a\": [\n\t\t1,\n\t\t{\n\t\t\t\"b\": []\n\t\t}\n\t],\n\t\"c\": {},\n\t\"d\": \
             \"Zażółć gęślą jaźń\",\n\t\"e\": null,\n\t\"f\": true,\n\t\"g\": 2.5\n}"
                .as_bytes(),
        ),
        (
            "escapes",
            object(vec![("s", Value::from("a\u{1}\"\\\n{[,:]}"))]),
            b"  ",
            b"{\n  \"s\": \"a\\u0001\\\"\\\\\\n{[,:]}\"\n}",
        ),
        (
            "array of arrays",
            Value::Array(vec![
                Value::Array(vec![Value::from(0), Value::from(0)]),
                Value::Array(vec![qt_double(1.5), Value::from(-2)]),
            ]),
            b"  ",
            b"[\n  [\n    0,\n    0\n  ],\n  [\n    1.5,\n    -2\n  ]\n]",
        ),
        ("number", Value::from(5), b"\t", b"5"),
        ("string", Value::from("ą\"b"), b"\t", "\"ą\\\"b\"".as_bytes()),
    ];
    for (row, value, indent, expected) in rows {
        let out = stringify_json(&value, indent);
        assert_eq!(show(&out), show(expected), "{row}");
        match &value {
            Value::Object(o) => {
                let back = parse(&out).ok().and_then(|v| v.as_object().cloned());
                assert!(back.is_some_and(|b| object_eq(&b, o)), "{row}");
            }
            Value::Array(a) => {
                let back = parse(&out).ok().and_then(|v| v.as_array().cloned());
                assert!(back.is_some_and(|b| array_eq(&b, a)), "{row}");
            }
            _ => {}
        }
    }
}

#[test]
fn random_input_never_crashes() {
    // (A seeded generator, the C++'s counts; not QRandomGenerator's sequence.)
    let mut rng = rand::rngs::StdRng::seed_from_u64(11);
    let fences: [&[u8]; 5] = [
        b"%%\n## Drawing\n```compressed-json\n",
        b"%%\n## Drawing\n```json\n",
        b"# Drawing\n",
        b"## Text Elements\n",
        b" ^abcdefgh\n\n",
    ];
    let alphabet: &[u8] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=\n `{}[]\":,^#%";
    let mut read = 0;
    for round in 0..400 {
        let mut bytes = plugin("");
        let parts = 1 + rng.random_range(0..6);
        for _ in 0..parts {
            bytes.extend_from_slice(fences[rng.random_range(0..fences.len())]);
            let n = rng.random_range(0..400);
            for _ in 0..n {
                bytes.push(if round % 2 == 1 {
                    rng.random_range(0..=255u8)
                } else {
                    alphabet[rng.random_range(0..alphabet.len())]
                });
            }
            if rng.random_range(0..2) == 1 {
                bytes.extend_from_slice(b"\n```\n");
            }
        }
        if round % 4 < 2 {
            // A real block after the noise: the file reads, its entries are wherever the noise
            // put them.
            bytes.extend_from_slice(
                b"\n%%\n## Drawing\n```compressed-json\nN4IgLgngDgpiBcIYA8DGBDANgSwCYCd0B3EAGhADcZ8Bnb\
                  AewDsEAmcmTGAWxkbBoQBtALrl0UKAGUw6MHHjAAvuQBm2TgIWLFQA\n```\n%%",
            );
        }
        let Ok(f) = read_drawing_file(&bytes) else {
            continue;
        };
        read += 1;
        let mut d = f.drawing.clone();
        d.strokes.push(new_stroke("losowa"));
        let out = write_file(&f, &d, 1);
        if f.writable {
            let back = read_drawing_file(&out);
            assert!(back.is_ok(), "round {round}");
            assert_eq!(
                back.map(|b| b.drawing.strokes.len()).unwrap_or_default(),
                d.strokes.len(),
                "round {round}"
            );
        }
    }
    // Random base64 into LZ-String: never a crash, at most the limit.
    for _ in 0..400 {
        let n = rng.random_range(0..200);
        let s: String = (0..n)
            .map(|_| char::from(alphabet[rng.random_range(0..64)]))
            .collect();
        if let Some(out) = lzstring::decompress_from_base64_units(&s, 4096) {
            assert!(out.len() <= 4096);
        }
    }
    println!("{read} of 400 random files read as drawings");
}

#[test]
fn embedded_files_of_the_fixture() {
    // The plugin keeps a pasted picture in its own file: listed, never written into the scene.
    let bytes = fixture("obsidian_mixed.excalidraw.md");
    let files = embedded_files(&bytes);
    assert_eq!(
        files,
        vec![EmbeddedFile {
            file_id: "a1b2c3d4e5f60718".into(),
            link: "Pasted Image 20261028143205.png".into()
        }]
    );
    let read = read_drawing_file(&bytes).expect("mixed");
    assert!(!read.drawing.files.contains_key("a1b2c3d4e5f60718"));
    // Shown: the app puts the picture in (marked); written back, the scene has no such file.
    let png = brulion_drawing::base64::decode_strict(
        b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNgAAIAAAUAAen63NgAAAAASUVORK5CYII=",
    )
    .expect("base64");
    let entry = embedded_file_entry("a1b2c3d4e5f60718", &png).expect("an entry");
    assert_eq!(entry.value("mimeType").to_qstring(), "image/png");
    assert!(entry.value(EMBEDDED_FILE_KEY).to_bool());
    let mut one = Object::new();
    one.insert("a1b2c3d4e5f60718", entry.clone());
    assert!(!safe_data_url(&one, "a1b2c3d4e5f60718").is_empty());
    let mut shown = read.drawing.clone();
    shown.files.insert("a1b2c3d4e5f60718", entry);
    assert_eq!(
        write_file(&read, &shown, 1790000000000),
        write_file(&read, &read.drawing, 1790000000000)
    );
    // The picture Brulion draws in its SVG (an export of it) is there.
    assert!(contains(
        &to_svg(&shown, &SvgOptions::default()),
        b"data:image/png;base64,"
    ));
}

#[test]
fn embedded_files_section() {
    let rows: [(&str, &str, &[&str]); 10] = [
        (
            "one",
            "## Embedded Files\nabc123: [[Obraz.png]]\n\n%%\n",
            &["abc123=Obraz.png"],
        ),
        (
            "alias and heading",
            "## Embedded Files\na1: [[Zdjęcia/Źrebak ąę.jpg|mały]]\nb2: [[Plan.svg#warstwa]]\n",
            &["a1=Zdjęcia/Źrebak ąę.jpg", "b2=Plan.svg"],
        ),
        (
            "colour map of an SVG",
            "## Embedded Files\nc3: [[ikona.svg]] {\"#000\":\"red\"}\n",
            &["c3=ikona.svg"],
        ),
        (
            "CRLF, old heading",
            "# Embedded Files\r\nd4: [[a.png]]\r\ne5: [[b.png]]\r\n",
            &["d4=a.png", "e5=b.png"],
        ),
        (
            "LaTeX, a URL, Mermaid: none",
            "## Embedded Files\nf6: $$\\sum_i x_i$$\ng7: https://example.com/a.png\nh8: [[ok.png]]\n",
            &["h8=ok.png"],
        ),
        (
            "ends at the next heading",
            "## Embedded Files\ni9: [[a.png]]\n## Drawing\nj0: [[b.png]]\n",
            &["i9=a.png"],
        ),
        (
            "the same id twice: the first",
            "## Embedded Files\nk1: [[a.png]]\nk1: [[b.png]]\n",
            &["k1=a.png"],
        ),
        (
            "empty and broken",
            "## Embedded Files\nl2: [[]]\nm3: [[nie zamknięty\n: [[bez id.png]]\nn4 [[brak dwukropka.png]]\n",
            &[],
        ),
        ("no section", "## Text Elements\nTekst ^abc\n", &[]),
        (
            "a heading in the text, not at a line's start",
            "Tekst ## Embedded Files\no5: [[a.png]]\n",
            &[],
        ),
    ];
    for (row, section, expected) in rows {
        let file = plugin(&format!("# Excalidraw Data\n## Text Elements\n{section}"));
        let got: Vec<String> = embedded_files(&file)
            .iter()
            .map(|f| format!("{}={}", f.file_id, f.link))
            .collect();
        assert_eq!(got, expected, "{row}");
    }
}

#[test]
fn embedded_file_entries() {
    let rows: [(&str, &[u8], &str); 8] = [
        ("png", b"\x89PNG\r\n\x1a\nreszta", "image/png"),
        ("jpeg", b"\xff\xd8\xff\xe0reszta", "image/jpeg"),
        ("gif", b"GIF89a....", "image/gif"),
        ("webp", b"RIFF\0\0\0\0WEBPVP8 ", "image/webp"),
        (
            "svg",
            b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            "image/svg+xml",
        ),
        ("text", "Zażółć gęślą jaźń".as_bytes(), ""),
        ("empty", b"", ""),
        ("a PDF", b"%PDF-1.4", ""),
    ];
    for (row, bytes, mime) in rows {
        let entry = embedded_file_entry("id1", bytes);
        assert_eq!(entry.is_some(), !mime.is_empty(), "{row}");
        if let Some(entry) = entry {
            assert_eq!(entry.value("id").to_qstring(), "id1", "{row}");
            assert_eq!(entry.value("mimeType").to_qstring(), mime, "{row}");
            assert!(
                entry
                    .value("dataURL")
                    .to_qstring()
                    .starts_with(&format!("data:{mime};base64,")),
                "{row}"
            );
        }
        assert!(embedded_file_entry("", bytes).is_none(), "{row}");
    }
}
