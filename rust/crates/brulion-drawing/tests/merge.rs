//! The rows of `tests/core/drawing/tst_drawing_merge.cpp`: two versions of a drawing merged
//! element by element (a known base and the sync center's union), how two versions relate
//! (merge_counts, same_drawing, contains_drawing), Nextcloud's merge of drawing files (SVG,
//! `.excalidraw`, the Obsidian Excalidraw plugin's Markdown kept around the scene; everything it
//! refuses), and random merges keeping their invariants. Property tests for what `merge.h`
//! promises: deterministic, a union of a drawing with itself is itself, merge(base, x, x) is x,
//! the key of an element without an id survives a round trip, theirs never reordered.

use std::collections::HashSet;

use brulion_drawing::drawingfile::*;
use brulion_drawing::edit::{EditStamp, move_elements};
use brulion_drawing::excalidraw::{parse_scene, scene_json};
use brulion_drawing::excalidrawmd::TextEntry;
use brulion_drawing::geom::{Point, Rect};
use brulion_drawing::merge::*;
use brulion_drawing::svgwrite::{SvgOptions, to_svg};
use brulion_drawing::*;
use brulion_qtjson::{Object, Value};
use proptest::prelude::*;
use rand::{Rng, SeedableRng};

// ---- helpers (the C++'s file-local ones) ----------------------------------------------------------

/// `QString::toInt()` of test data (0 when it is no number).
fn to_int(text: &str) -> i32 {
    text.parse().unwrap_or(0)
}

/// A drawing of "id:version" elements (a trailing "L": locked) — rectangles in a row.
fn scene(spec: &str) -> Drawing {
    let mut d = Drawing::default();
    for (i, token) in spec.split(' ').filter(|t| !t.is_empty()).enumerate() {
        let parts: Vec<&str> = token.split(':').collect();
        let mut version = parts.get(1).copied().unwrap_or("1");
        let locked = version.ends_with('L');
        if locked {
            version = &version[..version.len() - 1];
        }
        d.strokes.push(Element {
            r#type: ElementType::Rectangle,
            id: parts[0].to_owned(),
            locked,
            version: to_int(version),
            r#box: Rect::new(i as f64 * 50.0, 0.0, 40.0, 40.0),
            ..Element::default()
        });
    }
    d
}

fn describe(d: &Drawing) -> String {
    d.strokes
        .iter()
        .map(|s| format!("{}:{}", s.id, s.version))
        .collect::<Vec<_>>()
        .join(" ")
}

fn fixture(name: &str) -> Vec<u8> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tests/data/drawing/");
    std::fs::read(format!("{path}{name}")).unwrap_or_else(|e| panic!("missing fixture {name}: {e}"))
}

/// A freehand line `id` (version `version`) at a height of its own — the same id lies at the
/// same place in every drawing.
fn line(id: &str, version: i32) -> Element {
    let sum: u32 = id.encode_utf16().map(u32::from).sum();
    let y = 40.0 + 30.0 * f64::from(sum % 40);
    let p = |x: f64, y: f64| StrokePoint {
        x,
        y,
        pressure: 0.5,
    };
    Element {
        id: id.to_owned(),
        version,
        points: vec![p(100.0, y), p(200.0, y + 5.0), p(300.0, y)],
        ..Element::default()
    }
}

/// A drawing of freehand lines ("id" or "id:version").
fn lines_with(spec: &str, background: Background) -> Drawing {
    let mut d = Drawing {
        background,
        ..Drawing::default()
    };
    for token in spec.split(' ').filter(|t| !t.is_empty()) {
        let parts: Vec<&str> = token.split(':').collect();
        d.strokes
            .push(line(parts[0], to_int(parts.get(1).copied().unwrap_or("1"))));
    }
    d
}

fn lines_of(spec: &str) -> Drawing {
    lines_with(spec, Background::Plain)
}

fn svg(d: &Drawing) -> Vec<u8> {
    to_svg(d, &SvgOptions::default())
}

fn svg_of(spec: &str) -> Vec<u8> {
    svg(&lines_of(spec))
}

fn ids_of(d: &Drawing) -> String {
    d.strokes
        .iter()
        .map(|s| s.id.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The ids of the drawing in a file (`None`: none read).
fn ids_of_file(bytes: &[u8]) -> Option<String> {
    read_drawing_file(bytes).ok().map(|f| ids_of(&f.drawing))
}

/// A `.excalidraw` file of `spec`.
fn excalidraw_of(spec: &str) -> Vec<u8> {
    let file = DrawingFile {
        format: FileFormat::Excalidraw,
        ..DrawingFile::default()
    };
    write_drawing_file(&file, &lines_of(spec), 0, &SvgOptions::default())
}

fn write(file: &DrawingFile, d: &Drawing, now: i64) -> Vec<u8> {
    write_drawing_file(file, d, now, &SvgOptions::default())
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    find(haystack, needle.as_bytes()).is_some()
}

/// `QByteArray::replace(from, to)`: every occurrence.
fn replaced(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
    let (from, to) = (from.as_bytes(), to.as_bytes());
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at..].starts_with(from) {
            out.extend_from_slice(to);
            at += from.len();
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    out
}

fn ids_set(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

fn base_of(spec: &str) -> MergeBase {
    if spec == "?" {
        MergeBase::default()
    } else {
        merge_base(&scene(spec))
    }
}

const NOW: i64 = 1761650000000;

// ---- merge -----------------------------------------------------------------------------------------

#[test]
fn merge_rows() {
    // (name, base ("?": none known), ours, theirs, merged)
    let rows = [
        (
            "new here: on top",
            "a b",
            "a b n",
            "a b c",
            "a:1 b:1 c:1 n:1",
        ),
        (
            "new here: in ours' order",
            "a",
            "x a y",
            "a c",
            "a:1 c:1 x:1 y:1",
        ),
        ("changed here wins", "a b", "a:2 b", "a b:3", "a:2 b:3"),
        ("changed on both sides: ours", "a", "a:2", "a:5", "a:2"),
        ("deleted here", "a b", "b", "a b", "b:1"),
        ("deleted here, changed there", "a b", "b", "a:4 b", "b:1"),
        ("deleted there stays deleted", "a b", "a b:2", "a", "a:1"),
        (
            "both added different ones",
            "a",
            "a x",
            "a y",
            "a:1 y:1 x:1",
        ),
        ("nothing changed here", "a", "a", "a c", "a:1 c:1"),
        ("their order kept", "a b", "a b", "b a", "b:1 a:1"),
        // drawbg's backdrop: a locked element new here under everything; the rest on top.
        (
            "a backdrop new here: at the bottom",
            "a",
            "B:1L n a",
            "a c",
            "B:1 a:1 c:1 n:1",
        ),
        (
            "a locked element not leading: on top",
            "a",
            "a B:1L",
            "a c",
            "a:1 c:1 B:1",
        ),
        // No common ancestor (the sync center): a union, the higher version of each.
        (
            "unknown base: union",
            "?",
            "a:3 b x",
            "a:2 b:4 y",
            "a:3 b:4 y:1 x:1",
        ),
        ("unknown base: nothing deleted", "?", "b", "a b", "a:1 b:1"),
        ("erased here, new there", "a b", "b", "a b c", "b:1 c:1"),
        ("erased there, new here", "a b", "a b x", "b", "b:1 x:1"),
        ("erased on both sides", "a b", "b", "b", "b:1"),
        (
            "unknown base: union in their order",
            "?",
            "a b x",
            "a c",
            "a:1 c:1 b:1 x:1",
        ),
        (
            "unknown base: union of equal ones",
            "?",
            "a b",
            "a b",
            "a:1 b:1",
        ),
        (
            "Polish ids",
            "ż łódź-1",
            "ż łódź-1:2 Ćma",
            "ż łódź-1 źdźbło",
            "ż:1 łódź-1:2 źdźbło:1 Ćma:1",
        ),
        (
            "an id twice there: kept as it is",
            "a",
            "a x",
            "a b a",
            "a:1 b:1 a:1 x:1",
        ),
        ("empty drawings", "", "", "", ""),
        ("everything erased here", "a b", "", "a b", ""),
    ];
    for (name, base, ours, theirs, merged) in rows {
        let b = base_of(base);
        assert_eq!(b.known, base != "?", "{name}");
        let result = merge(&b, &scene(ours), scene(theirs));
        assert_eq!(describe(&result), merged, "{name}");
        // The same inputs, the same result.
        assert_eq!(
            describe(&merge(&b, &scene(ours), scene(theirs))),
            merged,
            "{name}"
        );
    }
}

#[test]
fn merge_versions() {
    // One element "a" on both sides: which one the merge keeps (ours red, theirs green).
    // (name, base (0: none known), ours, theirs, ours kept)
    let rows = [
        ("unknown base: ours newer", 0, 3, 2, true),
        ("unknown base: theirs newer", 0, 2, 3, false),
        ("unknown base: a tie keeps theirs", 0, 2, 2, false),
        ("changed here", 1, 2, 1, true),
        ("changed there", 1, 1, 3, false),
        ("changed on both sides: ours", 1, 2, 3, true),
    ];
    for (name, base, ours, theirs, ours_kept) in rows {
        let mut mine = scene(&format!("a:{ours}"));
        mine.strokes[0].color = "#e03131".into();
        let mut other = scene(&format!("a:{theirs}"));
        other.strokes[0].color = "#2f9e44".into();
        let b = if base != 0 {
            merge_base(&scene(&format!("a:{base}")))
        } else {
            MergeBase::default()
        };
        let merged = merge(&b, &mine, other);
        assert_eq!(merged.strokes.len(), 1, "{name}");
        assert_eq!(
            merged.strokes[0].color,
            if ours_kept { "#e03131" } else { "#2f9e44" },
            "{name}"
        );
        assert_eq!(
            merged.strokes[0].version,
            if ours_kept { ours } else { theirs },
            "{name}"
        );
    }
}

#[test]
fn merge_is_deterministic() {
    let b = merge_base(&lines_of("a b c"));
    let ours = lines_with("a c:2 x y", Background::Lines);
    let theirs = lines_with("b c a z", Background::Grid);
    let first = scene_json(&merge(&b, &ours, theirs.clone()));
    assert_eq!(scene_json(&merge(&b, &ours, theirs.clone())), first);
    assert_eq!(ids_of(&merge(&b, &ours, theirs)), "c a z x y");
}

#[test]
fn a_tie_keeps_theirs() {
    let mut ours = scene("a:2");
    ours.strokes[0].color = "#e03131".into();
    let mut theirs = scene("a:2");
    theirs.strokes[0].color = "#2f9e44".into();
    assert_eq!(
        merge(&MergeBase::default(), &ours, theirs).strokes[0].color,
        "#2f9e44"
    );
}

#[test]
fn a_rectangle_moved_on_each_side() {
    // Here "a" moved right, there "b" moved down: both moves are in the merge.
    let base = scene("a b");
    let mut ours = base.clone();
    let mut theirs = base.clone();
    let stamp = EditStamp {
        now: 1761600000000,
        ..EditStamp::default()
    };
    move_elements(&mut ours, &ids_set(&["a"]), Point::new(100.0, 0.0), &stamp);
    move_elements(
        &mut theirs,
        &ids_set(&["b"]),
        Point::new(0.0, 100.0),
        &stamp,
    );
    let merged = merge(&merge_base(&base), &ours, theirs);
    assert_eq!(merged.strokes.len(), 2);
    assert_eq!(merged.strokes[0].r#box, Rect::new(100.0, 0.0, 40.0, 40.0));
    assert_eq!(merged.strokes[1].r#box, Rect::new(50.0, 100.0, 40.0, 40.0));
    // And as the files of both devices: read back the same.
    let back = parse_scene(&scene_json(&merged)).expect("the merge reads back");
    assert_eq!(back.strokes[0].r#box, Rect::new(100.0, 0.0, 40.0, 40.0));
}

#[test]
fn pattern_and_theme() {
    // (name, known, our background, their background, merged)
    let rows = [
        (
            "changed here",
            true,
            Background::Grid,
            Background::Lines,
            Background::Grid,
        ),
        (
            "changed there",
            true,
            Background::Plain,
            Background::Lines,
            Background::Lines,
        ),
        (
            "unknown base: theirs",
            false,
            Background::Grid,
            Background::Lines,
            Background::Lines,
        ),
    ];
    for (name, known, our_background, their_background, merged) in rows {
        let base = scene("a");
        let b = if known {
            merge_base(&base)
        } else {
            MergeBase::default()
        };
        let mut ours = base.clone();
        ours.background = our_background;
        ours.theme = if our_background == Background::Grid {
            PaperTheme::Dark
        } else {
            PaperTheme::Auto
        };
        let mut theirs = base.clone();
        theirs.background = their_background;
        theirs.theme = PaperTheme::Light;
        theirs.paper = "#fffdf5".into();
        let result = merge(&b, &ours, theirs);
        assert_eq!(result.background, merged, "{name}");
        // The theme by the same rule; the paper's colour theirs.
        let theme = if merged == our_background && known {
            ours.theme
        } else {
            PaperTheme::Light
        };
        assert_eq!(result.theme, theme, "{name}");
        assert_eq!(result.paper, "#fffdf5", "{name}");
    }
}

#[test]
fn paper_color() {
    let white = "#ffffff";
    // (name, known, ours, theirs, merged)
    let rows = [
        ("changed here", true, "#fff9db", white, "#fff9db"),
        ("changed there", true, white, "#dbe4ff", "#dbe4ff"),
        (
            "changed on both: ours",
            true,
            "#fff9db",
            "#dbe4ff",
            "#fff9db",
        ),
        ("case does not count", true, "#FFFFFF", "#dbe4ff", "#dbe4ff"),
        ("no base: theirs", false, "#fff9db", "#dbe4ff", "#dbe4ff"),
    ];
    for (name, known, ours, theirs, merged) in rows {
        let base = scene("a");
        let mut our = base.clone();
        our.paper = ours.into();
        let mut their = base.clone();
        their.paper = theirs.into();
        let b = if known {
            merge_base(&base)
        } else {
            MergeBase::default()
        };
        assert_eq!(merge(&b, &our, their).paper, merged, "{name}");
    }
}

fn object(members: &[(&str, &str)]) -> Object {
    let mut o = Object::new();
    for (k, v) in members {
        o.insert(*k, *v);
    }
    o
}

#[test]
fn files_of_both() {
    let mut ours = scene("a");
    ours.files.insert(
        "zdjęcie",
        object(&[("dataURL", "data:image/png;base64,AAAA")]),
    );
    ours.files.insert("wspólne", object(&[("id", "nasze")]));
    let mut theirs = scene("a");
    theirs.files.insert("wspólne", object(&[("id", "ich")]));
    theirs.app_state.insert("gridSize", 20);
    let merged = merge(&merge_base(&scene("a")), &ours, theirs);
    assert_eq!(merged.files.len(), 2);
    assert_eq!(merged.files.value("wspólne").get("id").to_qstring(), "ich");
    assert!(merged.files.contains_key("zdjęcie"));
    assert_eq!(merged.app_state.value("gridSize").to_int(), 20);
}

#[test]
fn elements_without_ids() {
    // Hand-made scenes: elements without ids are matched by their content.
    let p = |x: f64, y: f64| StrokePoint {
        x,
        y,
        pressure: 0.5,
    };
    let a = Element {
        points: vec![p(0.0, 0.0), p(10.0, 10.0)],
        ..Element::default()
    };
    let mut b = a.clone();
    b.points.push(p(20.0, 0.0));
    assert!(merge_key(&a).starts_with('~'));
    assert_eq!(merge_key(&a), merge_key(&a.clone()));
    assert_ne!(merge_key(&a), merge_key(&b));
    let ours = Drawing {
        strokes: vec![a.clone(), b],
        ..Drawing::default()
    };
    let theirs = Drawing {
        strokes: vec![a.clone()],
        ..Drawing::default()
    };
    let merged = merge(&MergeBase::default(), &ours, theirs);
    assert_eq!(merged.strokes.len(), 2);
    let mut named = a;
    named.id = "źdźbło".into();
    assert_eq!(merge_key(&named), "źdźbło");
}

// ---- How two versions relate -----------------------------------------------------------------------

#[test]
fn counts() {
    let original = lines_of("a b c");
    let copy = lines_of("a b d");
    let merged = merge(&MergeBase::default(), &copy, original.clone());
    assert_eq!(ids_of(&merged), "a b c d");
    let c = merge_counts(&original, &copy, &merged);
    assert_eq!(c.ours, 3);
    assert_eq!(c.theirs, 3);
    assert_eq!(c.common, 2);
    assert_eq!(c.only_ours, 1);
    assert_eq!(c.only_theirs, 1);
    assert_eq!(c.merged, 4);
    // Versions do not matter, keys do; an empty side.
    let d = merge_counts(&lines_of("a:3 ż"), &Drawing::default(), &lines_of("a ż"));
    assert_eq!(d.ours, 2);
    assert_eq!(d.theirs, 0);
    assert_eq!(d.common, 0);
    assert_eq!(d.only_ours, 2);
    assert_eq!(d.only_theirs, 0);
    assert_eq!(d.merged, 2);
}

#[test]
fn relations() {
    let plain = Background::Plain;
    // (name, a, b, b's background, same, a contains b)
    let rows = [
        ("equal", "a b", "a b", plain, true, true),
        ("a subset", "a b c", "a b", plain, false, true),
        ("a superset", "a b", "a b c", plain, false, false),
        ("an older version", "a:3 b", "a:2 b", plain, false, true),
        ("a newer version", "a:2 b", "a:3 b", plain, false, false),
        ("another order", "a b", "b a", plain, false, true),
        (
            "another pattern",
            "a b",
            "a b",
            Background::Lines,
            false,
            false,
        ),
        ("empty in a drawing", "a", "", plain, false, true),
        ("Polish ids", "żółw łódź", "łódź", plain, false, true),
    ];
    for (name, a, b, b_background, same, a_contains_b) in rows {
        let x = lines_of(a);
        let y = lines_with(b, b_background);
        assert_eq!(same_drawing(&x, &y), same, "{name}");
        assert_eq!(same_drawing(&y, &x), same, "{name}");
        assert_eq!(contains_drawing(&x, &y), a_contains_b, "{name}");
    }
}

#[test]
fn relations_look_at_the_content() {
    // The same scene written by another program (other bytes around it): the same drawing.
    let file = svg_of("a b");
    let other = replaced(
        &file,
        "</svg>",
        "<!-- zapisane gdzie indziej: zażółć --></svg>",
    );
    let x = read_drawing(&file).expect("the file reads");
    let y = read_drawing(&other).expect("the other file reads");
    assert_ne!(file, other);
    assert!(same_drawing(&x, &y));
    // The same version with other points: changed by hand — neither the same nor contained.
    let mut moved = lines_of("a b");
    moved.strokes[1].points[0].x += 40.0;
    assert!(!same_drawing(&lines_of("a b"), &moved));
    assert!(!contains_drawing(&lines_of("a b c"), &moved));
    // A pattern, a theme or a paper only the copy has is not contained; the defaults are.
    let grid = lines_with("a", Background::Grid);
    assert!(contains_drawing(&grid, &lines_of("a")));
    let mut dark = lines_of("a");
    dark.theme = PaperTheme::Dark;
    assert!(!contains_drawing(&lines_of("a"), &dark));
    assert!(contains_drawing(&dark, &lines_of("a")));
    assert!(!same_drawing(&dark, &lines_of("a")));
    let mut cream = lines_of("a");
    cream.paper = "#FFFDF5".into();
    assert!(!contains_drawing(&lines_of("a"), &cream));
    cream.paper = "#ffffff".to_uppercase();
    assert!(same_drawing(&cream, &lines_of("a")));
    // Elements Brulion does not draw count too.
    let mut framed = lines_of("a");
    framed
        .foreign
        .push(Value::from(object(&[("id", "ramka"), ("type", "frame")])));
    assert!(!same_drawing(&framed, &lines_of("a")));
    assert!(!contains_drawing(&lines_of("a"), &framed));
    assert!(contains_drawing(&framed, &lines_of("a")));
}

// ---- Nextcloud: files merged against the version both had ----------------------------------------

/// (name, base, local, remote, merged ("-": no merge, both kept)).
type FilesRow = (&'static str, Vec<u8>, Vec<u8>, Vec<u8>, &'static str);

#[test]
fn merge_drawing_files_rows() {
    let mut broken = svg_of("s1");
    let start = find(&broken, b"<!-- payload-start -->").expect("a payload") + 22;
    broken.splice(start..start + 12, "@@@ zepsute ąę".bytes());
    // A line moved without a new version (by hand, in a text editor): versions say nothing.
    let mut moved = lines_of("s1 s2");
    moved.strokes[0].points[1].y += 30.0;
    let rows: Vec<FilesRow> = vec![
        (
            "both drew",
            svg_of("s1"),
            svg_of("s1 s3"),
            svg_of("s1 s2"),
            "s1 s2 s3",
        ),
        (
            "erased here, drawn there",
            svg_of("s1 s2"),
            svg_of("s2"),
            svg_of("s1 s2 s3"),
            "s2 s3",
        ),
        (
            "erased there, drawn here",
            svg_of("s1 s2"),
            svg_of("s1 s2 s4"),
            svg_of("s2"),
            "s2 s4",
        ),
        (
            "changed here and there",
            svg_of("s1 s2"),
            svg_of("s1:2 s2"),
            svg_of("s1 s2:5 ż"),
            "s1 s2 ż",
        ),
        (
            "only one side changed",
            svg_of("s1"),
            svg_of("s1"),
            svg_of("s1 łódź"),
            "s1 łódź",
        ),
        (
            ".excalidraw",
            excalidraw_of("s1"),
            excalidraw_of("s1 s3"),
            excalidraw_of("s1 s2"),
            "s1 s2 s3",
        ),
        (
            "a frame there: not editable",
            svg_of("s1"),
            svg_of("s1 s3"),
            fixture("excalidraw_frame.svg"),
            "-",
        ),
        (
            "a frame here",
            svg_of("s1"),
            fixture("excalidraw_frame.svg"),
            svg_of("s1 s2"),
            "-",
        ),
        (
            "a broken base",
            broken.clone(),
            svg_of("s1 s3"),
            svg_of("s1 s2"),
            "-",
        ),
        ("a broken side", svg_of("s1"), broken, svg_of("s1 s2"), "-"),
        (
            "a plain picture",
            svg_of("s1"),
            svg_of("s1 s3"),
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(),
            "-",
        ),
        ("no base", Vec::new(), svg_of("s1 s3"), svg_of("s1 s2"), "-"),
        (
            "formats differ",
            svg_of("s1"),
            svg_of("s1 s3"),
            excalidraw_of("s1 s2"),
            "-",
        ),
        (
            "not a drawing at all",
            "# Notatka\n".into(),
            "# Notatka ż\n".into(),
            "# Notatka ź\n".into(),
            "-",
        ),
        (
            "changed without a new version here",
            svg_of("s1 s2"),
            svg(&moved),
            svg_of("s1 s2 s3"),
            "-",
        ),
        (
            "changed without a new version there",
            svg_of("s1 s2"),
            svg_of("s1 s2 s3"),
            svg(&moved),
            "-",
        ),
    ];
    for (name, base, local, remote, merged) in rows {
        let out = merge_drawing_files(&base, &local, &remote, NOW);
        if merged == "-" {
            assert!(out.is_none(), "{name}");
            continue;
        }
        let out = out.unwrap_or_else(|| panic!("{name}: no merge"));
        assert_eq!(ids_of_file(&out).as_deref(), Some(merged), "{name}");
        // In the remote's format; read back as a drawing by every reader.
        assert_eq!(
            read_drawing_file(&out).map(|f| f.format),
            read_drawing_file(&remote).map(|f| f.format),
            "{name}"
        );
        assert!(read_drawing(&out).is_ok(), "{name}");
        // The same inputs, the same bytes.
        assert_eq!(
            merge_drawing_files(&base, &local, &remote, NOW),
            Some(out),
            "{name}"
        );
    }
}

#[test]
fn merge_plugin_files() {
    // An Obsidian Excalidraw plugin file ("```json"): a line drawn here, one erased there.
    let base = fixture("obsidian_json.excalidraw.md");
    let file = read_drawing_file(&base).expect("the plugin file reads");
    assert_eq!(file.format, FileFormat::ExcalidrawMarkdown);
    assert_eq!(file.drawing.strokes.len(), 2);
    let kept = file.drawing.strokes[0].id.clone();
    let mut mine = file.drawing.clone();
    mine.strokes.push(line("tutaj-ż", 1));
    let local = write(&file, &mine, NOW);
    let mut theirs = file.drawing.clone();
    theirs.strokes.pop();
    let remote = write(&file, &theirs, NOW);
    let merged = merge_drawing_files(&base, &local, &remote, NOW).expect("a merge");
    let expected = format!("{kept} tutaj-ż");
    assert_eq!(ids_of_file(&merged), Some(expected.clone()));
    // The Markdown before the scene (frontmatter, the back of the card) byte for byte.
    let scene = find(&base, b"## Drawing").expect("a drawing section");
    assert!(scene > 0);
    assert!(merged.starts_with(&base[..scene]));
    assert!(contains(&merged, "Notatka z tyłu: Zażółć gęślą jaźń"));

    // The back of the card changed here only: this side's Markdown, the merged scene in it.
    let noted = replaced(
        &local,
        "Notatka z tyłu:",
        "Notatka z tyłu (dopisane tutaj, ąę):",
    );
    let with_note = merge_drawing_files(&base, &noted, &remote, NOW).expect("a merge");
    assert!(contains(&with_note, "dopisane tutaj, ąę"));
    assert_eq!(ids_of_file(&with_note), Some(expected.clone()));
    // … there only: theirs.
    let noted_there = replaced(
        &remote,
        "Notatka z tyłu:",
        "Notatka z tyłu (dopisane tam, źż):",
    );
    let their_note = merge_drawing_files(&base, &local, &noted_there, NOW).expect("a merge");
    assert!(contains(&their_note, "dopisane tam, źż"));
    assert_eq!(ids_of_file(&their_note), Some(expected));
    // … on both sides, differently: no merge of the notes — both versions are kept.
    assert!(merge_drawing_files(&base, &noted, &noted_there, NOW).is_none());
    // … on both sides the same way: fine.
    let same_note = replaced(
        &remote,
        "Notatka z tyłu:",
        "Notatka z tyłu (dopisane tutaj, ąę):",
    );
    assert!(merge_drawing_files(&base, &noted, &same_note, NOW).is_some());
    // The plugin's oldest form is never written.
    let legacy = fixture("obsidian_legacy.excalidraw.md");
    assert!(merge_drawing_files(&legacy, &legacy, &legacy, NOW).is_none());
}

#[test]
fn merge_compressed_plugin_files() {
    // "```compressed-json" with a text element: the merged file keeps its encoding and text.
    let base = fixture("obsidian_crlf.excalidraw.md");
    let file = read_drawing_file(&base).expect("the plugin file reads");
    let mut mine = file.drawing.clone();
    mine.strokes.push(line("tu", 1));
    let mut theirs = file.drawing.clone();
    theirs.strokes.push(line("tam", 1));
    let merged = merge_drawing_files(
        &base,
        &write(&file, &mine, NOW),
        &write(&file, &theirs, NOW),
        NOW,
    )
    .expect("a merge");
    assert!(contains(&merged, "```compressed-json\r\n"));
    assert!(contains(&merged, "Zażółć gęślą jaźń ^Zt8xQw1a"));
    let back = read_drawing_file(&merged).expect("the merge reads back");
    let n = back.drawing.strokes.len();
    assert_eq!(n, file.drawing.strokes.len() + 2);
    assert_eq!(back.drawing.strokes[n - 2].id, "tam");
    assert_eq!(back.drawing.strokes[n - 1].id, "tu");
}

// ---- The sync center: the Markdown around a plugin file's scene ---------------------------------

#[test]
fn keeps_markdown_of_rows() {
    // `into` is the original (written with the merge), `other` the conflict copy — both from
    // obsidian_mixed.excalidraw.md: two text entries, an element link, an embedded file.
    let base = fixture("obsidian_mixed.excalidraw.md");
    let file = read_drawing_file(&base).expect("the plugin file reads");
    assert!(contains(&base, "Zażółć gęślą jaźń ^Zt8xQw1a"));
    let with_text = |id: &str, text: &str, raise: i32| {
        let mut d = file.drawing.clone();
        for s in &mut d.strokes {
            if s.id == id {
                s.text = text.into();
                s.original_text = text.into();
                s.version += raise;
            }
        }
        write(&file, &d, NOW)
    };
    let mut drawn = file.drawing.clone();
    drawn.strokes.push(line("kreska-ż", 1));
    let with_line = write(&file, &drawn, NOW);

    let mut rows: Vec<(&str, Vec<u8>, Vec<u8>, bool)> = vec![
        ("the same file", base.clone(), base.clone(), true),
        ("a line drawn there", base.clone(), with_line.clone(), true),
        ("a line drawn here", with_line.clone(), base.clone(), true),
        (
            "the back of the card changed there",
            base.clone(),
            replaced(
                &with_line,
                "Notatka z tyłu:",
                "Notatka z tyłu (z laptopa, ąę):",
            ),
            false,
        ),
        (
            "the back of the card changed here",
            replaced(&base, "Notatka z tyłu:", "Notatka z tyłu (tutaj):"),
            base.clone(),
            false,
        ),
        (
            "the frontmatter changed there",
            base.clone(),
            replaced(&base, "tags: [excalidraw]", "tags: [excalidraw, szkic]"),
            false,
        ),
        (
            "an element link changed there",
            base.clone(),
            replaced(&base, "[[Plan ogrodu]]", "[[Plan ogródka]]"),
            false,
        ),
        (
            "an embedded file added there",
            base.clone(),
            replaced(
                &base,
                "## Embedded Files\n",
                "## Embedded Files\nffff0000ffff0000: [[Zdjęcie.png]]\n",
            ),
            false,
        ),
        (
            "CRLF there",
            base.clone(),
            replaced(&base, "\n", "\r\n"),
            false,
        ),
    ];
    // Text entries follow their elements.
    let newer_there = with_text("Zt8xQw1a", "Źdźbło trawy", 1);
    assert!(contains(&newer_there, "Źdźbło trawy ^Zt8xQw1a"));
    let by_hand = replaced(
        &base,
        "Zażółć gęślą jaźń ^Zt8xQw1a",
        "Zażółć [[gęślą]] jaźń ^Zt8xQw1a",
    );
    rows.push((
        "a text changed there",
        base.clone(),
        newer_there.clone(),
        true,
    ));
    rows.push(("a text changed here", newer_there, base.clone(), true));
    rows.push((
        "a text edited by hand there (the same version)",
        base.clone(),
        by_hand.clone(),
        false,
    ));
    rows.push(("a text edited by hand here", by_hand, base.clone(), false));
    // A newer version of the text with only its entry changed (a link added): the writer keeps
    // the original's entry, so the copy's is lost.
    let mut raised = file.drawing.clone();
    for s in &mut raised.strokes {
        if s.id == "Zt8xQw1a" {
            s.version += 1;
        }
    }
    let linked = replaced(
        &write(&file, &raised, NOW),
        "Zażółć gęślą jaźń ^Zt8xQw1a",
        "Zażółć [[gęślą]] jaźń ^Zt8xQw1a",
    );
    assert!(contains(&linked, "[[gęślą]]"));
    rows.push(("only a link added there", base.clone(), linked, false));
    // A text element only the copy has, with its entry (ids of 8 characters, as the plugin's):
    // its text is in the scene as well.
    let mut texted = file.drawing.clone();
    texted.strokes.push(Element {
        r#type: ElementType::Text,
        id: "nowyTkst".into(),
        text: "Nowy tekst ąę".into(),
        original_text: "Nowy tekst ąę".into(),
        r#box: Rect::new(40.0, 400.0, 160.0, 25.0),
        ..Element::default()
    });
    let new_text = replaced(
        &write(&file, &texted, NOW),
        "## Element Links",
        "Nowy tekst ąę ^nowyTkst\n\n## Element Links",
    );
    let with_new_text = read_drawing_file(&new_text).expect("the copy reads");
    let entries: &[TextEntry] = &with_new_text
        .markdown
        .as_ref()
        .expect("a plugin file")
        .text_entries;
    assert!(entries.iter().any(|e| e.id == "nowyTkst"));
    rows.push(("a text new there", base.clone(), new_text, true));
    // Other formats have nothing around their scene.
    rows.push(("an SVG copy", base.clone(), svg_of("a"), true));
    rows.push((
        "an SVG original, a plugin copy",
        svg_of("a"),
        base.clone(),
        false,
    ));
    rows.push(("two SVGs", svg_of("a"), svg_of("b"), true));

    for (name, into, other, keeps) in rows {
        let a = read_drawing_file(&into).unwrap_or_else(|e| panic!("{name}: into {e:?}"));
        let b = read_drawing_file(&other).unwrap_or_else(|e| panic!("{name}: other {e:?}"));
        assert_eq!(keeps_markdown_of(&a, &b), keeps, "{name}");
    }
}

#[test]
fn markdown_around_scene_of_files() {
    let base = fixture("obsidian_mixed.excalidraw.md");
    let file = read_drawing_file(&base).expect("the plugin file reads");
    let around = markdown_around_scene(&file);
    let drawing_at = find(&base, b"## Drawing").expect("a drawing section");
    assert!(around.starts_with(&base[..drawing_at]));
    assert!(contains(&around, "Notatka z tyłu: Zażółć gęślą jaźń"));
    assert!(contains(&around, "```compressed-json\n```"));
    let m = file.markdown.as_ref().expect("a plugin file");
    let mut expected = base[..m.scene_from].to_vec();
    expected.extend_from_slice(&base[m.scene_to..]);
    assert_eq!(around, expected);
    let svg_file = read_drawing_file(&svg_of("a")).expect("the SVG reads");
    assert_eq!(markdown_around_scene(&svg_file), Vec::<u8>::new());
    let json_file = read_drawing_file(&excalidraw_of("a")).expect("the .excalidraw reads");
    assert_eq!(markdown_around_scene(&json_file), Vec::<u8>::new());
}

// ---- Random merges ---------------------------------------------------------------------------------

/// `QStringList::removeDuplicates()`: the first of each kept.
fn remove_duplicates(list: &mut Vec<&str>) {
    let mut seen = HashSet::new();
    list.retain(|id| seen.insert(*id));
}

#[test]
fn random_merges_keep_their_invariants() {
    // Random versions of a drawing (ids from a small pool, Polish ones too): whatever is merged,
    // theirs not erased here stays in their order, what is new here is added, no key twice.
    let mut random = rand::rngs::StdRng::seed_from_u64(42);
    let pool = ["a", "b", "c", "ż", "łódź", "Ćma", "x", "y", "z"];
    fn pick(
        random: &mut rand::rngs::StdRng,
        from: &[&'static str],
        chance: u32,
    ) -> Vec<&'static str> {
        from.iter()
            .copied()
            .filter(|_| random.random_range(0..100) < chance)
            .collect()
    }
    for _round in 0..500 {
        let base = pick(&mut random, &pool, 50);
        let mut ours = pick(&mut random, &base, 70);
        ours.extend(pick(&mut random, &pool, 20));
        let mut theirs = pick(&mut random, &base, 70);
        theirs.extend(pick(&mut random, &pool, 20));
        remove_duplicates(&mut ours);
        remove_duplicates(&mut theirs);
        let known = random.random_range(0..2) == 0;
        let b = if known {
            merge_base(&lines_of(&base.join(" ")))
        } else {
            MergeBase::default()
        };
        let merged = merge(&b, &lines_of(&ours.join(" ")), lines_of(&theirs.join(" ")));
        let result: Vec<&str> = merged.strokes.iter().map(|s| s.id.as_str()).collect();
        let what = format!(
            "base {}, ours {}, theirs {} → {}",
            base.join(","),
            ours.join(","),
            theirs.join(","),
            result.join(",")
        );
        let unique: HashSet<&str> = result.iter().copied().collect();
        assert_eq!(unique.len(), result.len(), "{what}");
        let mut at = 0;
        for id in &theirs {
            let erased_here = known && base.contains(id) && !ours.contains(id);
            if erased_here {
                assert!(!result.contains(id), "{what}");
                continue;
            }
            let found = result[at..].iter().position(|r| r == id);
            assert!(found.is_some(), "{what}"); // in their order
            at += found.unwrap_or(0) + 1;
        }
        for id in &ours {
            let erased_there = known && base.contains(id) && !theirs.contains(id);
            assert_eq!(result.contains(id), !erased_there, "{what}");
        }
    }
}

// ---- Property tests --------------------------------------------------------------------------------

/// Ids of the generated drawings ("": an element without an id, keyed by its content).
const POOL: [&str; 10] = ["a", "b", "c", "ż", "łódź", "Ćma", "x", "y", "z", ""];

/// An element of the pool: a rectangle at a place of its own (a version, maybe locked).
fn pooled(index: usize, version: i32, locked: bool) -> Element {
    let at = index as f64 * 50.0;
    Element {
        r#type: if index.is_multiple_of(2) {
            ElementType::Rectangle
        } else {
            ElementType::Freedraw
        },
        id: POOL[index].to_owned(),
        version,
        locked,
        r#box: Rect::new(at, 0.0, 40.0, 40.0),
        points: if index.is_multiple_of(2) {
            Vec::new()
        } else {
            vec![
                StrokePoint {
                    x: at,
                    y: 10.0,
                    pressure: 0.5,
                },
                StrokePoint {
                    x: at + 30.0,
                    y: 20.0,
                    pressure: 0.5,
                },
            ]
        },
        ..Element::default()
    }
}

fn drawing_strategy() -> impl Strategy<Value = Drawing> {
    (
        prop::collection::vec((0..POOL.len(), 1i32..4, prop::bool::weighted(0.15)), 0..8),
        prop::sample::select(vec![Background::Plain, Background::Lines, Background::Grid]),
        prop::sample::select(vec!["#ffffff", "#FFFFFF", "#fff9db"]),
    )
        .prop_map(|(elements, background, paper)| Drawing {
            strokes: elements
                .into_iter()
                .map(|(i, v, locked)| pooled(i, v, locked))
                .collect(),
            background,
            paper: paper.into(),
            ..Drawing::default()
        })
}

/// The drawing with each key once (the first kept).
fn unique_keys(mut d: Drawing) -> Drawing {
    let mut seen = HashSet::new();
    d.strokes.retain(|s| seen.insert(merge_key(s)));
    d
}

fn element_strategy() -> impl Strategy<Value = Element> {
    let types = vec![
        ElementType::Freedraw,
        ElementType::Rectangle,
        ElementType::Ellipse,
        ElementType::Diamond,
        ElementType::Line,
        ElementType::Arrow,
    ];
    (
        prop::sample::select(types),
        prop::collection::vec((-100000i32..100000, -100000i32..100000, 0i32..=1000), 2..6),
        (
            -100000i32..100000,
            -100000i32..100000,
            0i32..50000,
            0i32..50000,
        ),
        1i32..20,
        any::<bool>(),
        prop::sample::select(vec!["#1f2430", "#e03131", "#2f9e44"]),
    )
        .prop_map(
            |(t, points, (x, y, w, h), version, locked, color)| Element {
                r#type: t,
                points: if has_points(t) {
                    points
                        .into_iter()
                        .map(|(px, py, pressure)| StrokePoint {
                            x: f64::from(px) / 100.0,
                            y: f64::from(py) / 100.0,
                            pressure: f64::from(pressure) / 1000.0,
                        })
                        .collect()
                } else {
                    Vec::new()
                },
                r#box: Rect::new(
                    f64::from(x) / 100.0,
                    f64::from(y) / 100.0,
                    f64::from(w) / 100.0,
                    f64::from(h) / 100.0,
                ),
                version,
                locked,
                color: color.into(),
                ..Element::default()
            },
        )
}

fn keys(d: &Drawing) -> Vec<String> {
    d.strokes.iter().map(merge_key).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// The same inputs, the same merge (and the same scene bytes).
    #[test]
    fn a_merge_is_deterministic(base in drawing_strategy(), ours in drawing_strategy(),
                                theirs in drawing_strategy(), known in any::<bool>()) {
        let b = if known { merge_base(&base) } else { MergeBase::default() };
        let first = merge(&b, &ours, theirs.clone());
        let second = merge(&b, &ours, theirs);
        prop_assert_eq!(scene_json(&first), scene_json(&second));
        prop_assert_eq!(first, second);
    }

    /// No base known: a drawing merged with itself is itself (each key once: of a key twice,
    /// ours' first stands for both, as in the C++).
    #[test]
    fn a_union_with_itself_is_itself(x in drawing_strategy()) {
        let x = unique_keys(x);
        prop_assert_eq!(merge(&MergeBase::default(), &x, x.clone()), x);
    }

    /// Both sides the same: the merge is that side, whatever the base.
    #[test]
    fn both_sides_the_same_keep_it(base in drawing_strategy(), x in drawing_strategy()) {
        let x = unique_keys(x);
        let merged = merge(&merge_base(&base), &x, x.clone());
        prop_assert_eq!(&merged.strokes, &x.strokes);
        prop_assert_eq!(merged, x);
    }

    /// The key of an element without an id stays the same when its scene is read, written and
    /// read again.
    #[test]
    fn keys_without_ids_survive_a_round_trip(e in element_strategy()) {
        let d = Drawing { strokes: vec![e], ..Drawing::default() };
        let first = parse_scene(&scene_json(&d));
        prop_assert!(first.is_some());
        let first = first.unwrap_or_default();
        prop_assert_eq!(first.strokes.len(), 1);
        let second = parse_scene(&scene_json(&first));
        prop_assert!(second.is_some());
        let second = second.unwrap_or_default();
        let (k1, k2) = (keys(&first), keys(&second));
        prop_assert!(k1[0].starts_with('~'));
        prop_assert_eq!(k1, k2);
    }

    /// Theirs' elements in the merge stay in their order.
    #[test]
    fn theirs_never_reordered(base in drawing_strategy(), ours in drawing_strategy(),
                              theirs in drawing_strategy(), known in any::<bool>()) {
        let theirs = unique_keys(theirs);
        let b = if known { merge_base(&base) } else { MergeBase::default() };
        let merged = keys(&merge(&b, &ours, theirs.clone()));
        let mut at = 0;
        for k in keys(&theirs) {
            if let Some(found) = merged[at..].iter().position(|m| *m == k) {
                at += found + 1;
            } else {
                prop_assert!(!merged.contains(&k), "{} out of their order in {:?}", k, merged);
            }
        }
    }
}
