//! Property tests: LZ-String round-trips any units; outlines of any points stay finite and their
//! paths well formed; dark colours are colours.

use brulion_drawing::lzstring::*;
use brulion_drawing::palette::*;
use brulion_drawing::*;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn lz_round_trips(units in prop::collection::vec(any::<u16>(), 0..300)) {
        let b64 = compress_to_base64_units(&units);
        prop_assert_eq!(b64.len() % 4, 0);
        prop_assert_eq!(decompress_from_base64_units(&b64, MAX_SCENE_BYTES), Some(units));
    }

    #[test]
    fn lz_takes_anything(text in "\\PC{0,60}", max in 0usize..100) {
        let _ = decompress_from_base64(&text, max);
    }

    #[test]
    fn outlines_stay_finite(points in prop::collection::vec((-1e4f64..1e4, -1e4f64..1e4, -1.0f64..2.0), 0..60),
                            width in 0.0f64..10.0, simulate in any::<bool>(), last in any::<bool>()) {
        let points: Vec<StrokePoint> = points.into_iter().map(|(x, y, pressure)| StrokePoint { x, y, pressure }).collect();
        let outline = stroke_outline(&points, &outline_options(width, simulate, last));
        prop_assert!(outline.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
        let d = outline_to_svg_path(&outline, 0.0, 0.0);
        prop_assert!(d.is_empty() || (d.starts_with('M') && d.ends_with(" Z")));
    }

    #[test]
    fn dark_colors_are_colors(r in 0i32..256, g in 0i32..256, b in 0i32..256, a in 0i32..256) {
        let dark = dark_rgba(Rgba::new(r, g, b, a));
        prop_assert!((0..256).contains(&dark.r) && (0..256).contains(&dark.g) && (0..256).contains(&dark.b));
        prop_assert_eq!(dark.a, a);
        prop_assert_eq!(parse_color(&color_name(dark)), Some(dark));
    }
}

// ---- Round trips the C++ promises: what a writer writes reads back as the same drawing, and
// writing what was read writes the same bytes (an element read and not changed is written as it
// was read). ----

use brulion_drawing::drawingfile::*;
use brulion_drawing::excalidraw::{parse_scene, scene_json};
use brulion_drawing::excalidrawmd::Encoding;
use brulion_drawing::geom::Rect;
use brulion_drawing::svgwrite::*;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

const TEXTS: [&str; 6] = [
    "Zażółć gęślą jaźń",
    "ĄĆĘŁŃÓŚŹŻ\nzażółć",
    "",
    "a \"quoted\" <b> & 'x'",
    "🦕 emoji",
    "line\r\nbreaks",
];

/// A drawing of every element kind with random fields (within what Brulion writes).
fn random_drawing(seed: u64) -> Drawing {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut d = Drawing::default();
    let n = rng.random_range(0..8);
    let coord = |rng: &mut StdRng| f64::from(rng.random_range(-200_000..200_000)) / 100.0;
    for i in 0..n {
        let kind = [
            ElementType::Freedraw,
            ElementType::Rectangle,
            ElementType::Ellipse,
            ElementType::Diamond,
            ElementType::Line,
            ElementType::Arrow,
            ElementType::Text,
            ElementType::Image,
        ][rng.random_range(0..8)];
        let mut e = Element {
            r#type: kind,
            id: format!("ełement-{i}"),
            angle: [0.0, 0.5, -1.25, 3.0][rng.random_range(0..4)],
            color: ["#1f2430", "#e03131", "#ABC", "#12345678"][rng.random_range(0..4)].into(),
            fill: ["transparent", "#ffd43b", "#2f9e44"][rng.random_range(0..3)].into(),
            fill_style: [
                FillStyle::Solid,
                FillStyle::Hachure,
                FillStyle::CrossHatch,
                FillStyle::Zigzag,
            ][rng.random_range(0..4)],
            width: [0.5, 1.0, 2.0, 4.0][rng.random_range(0..4)],
            stroke_style: [StrokeStyle::Solid, StrokeStyle::Dashed, StrokeStyle::Dotted]
                [rng.random_range(0..3)],
            opacity: rng.random_range(0..=100),
            roundness: rng.random_range(0..=3),
            locked: rng.random_bool(0.1),
            seed: rng.random_range(1..1_000_000),
            version: rng.random_range(1..50),
            version_nonce: rng.random_range(0..i32::MAX),
            updated: rng.random_range(0..2_000_000_000_000i64),
            ..Element::default()
        };
        if rng.random_bool(0.3) {
            e.group_ids = vec![format!("grupa-{}", rng.random_range(0..3))];
        }
        match kind {
            ElementType::Freedraw | ElementType::Line | ElementType::Arrow => {
                let count = rng.random_range(2..12);
                let (mut x, mut y) = (coord(&mut rng), coord(&mut rng));
                for _ in 0..count {
                    x += f64::from(rng.random_range(-500..500)) / 100.0;
                    y += f64::from(rng.random_range(-500..500)) / 100.0;
                    e.points.push(StrokePoint {
                        x: (x * 100.0).round() / 100.0,
                        y: (y * 100.0).round() / 100.0,
                        pressure: f64::from(rng.random_range(0..=1000)) / 1000.0,
                    });
                }
                e.simulate_pressure = rng.random_bool(0.5);
                e.tool = if rng.random_bool(0.2) {
                    Tool::Highlighter
                } else {
                    Tool::Pen
                };
                if kind == ElementType::Arrow {
                    e.end_arrowhead = Arrowhead::Triangle;
                    e.elbowed = rng.random_bool(0.2);
                }
                if kind == ElementType::Line && rng.random_bool(0.3) {
                    let first = e.points[0];
                    e.points.push(first);
                    e.polygon = true;
                }
            }
            _ => {
                e.r#box = Rect::new(
                    coord(&mut rng),
                    coord(&mut rng),
                    f64::from(rng.random_range(0..40_000)) / 100.0,
                    f64::from(rng.random_range(0..40_000)) / 100.0,
                );
            }
        }
        if kind == ElementType::Text {
            e.text = TEXTS[rng.random_range(0..TEXTS.len())].replace('\r', "");
            e.original_text = e.text.clone();
            e.font_size = [12.0, 20.0, 36.5][rng.random_range(0..3)];
        }
        if kind == ElementType::Image {
            e.file_id = "plik".into();
            e.flip_x = rng.random_bool(0.3);
        }
        d.strokes.push(e);
    }
    d.background = [Background::Plain, Background::Lines, Background::Grid][rng.random_range(0..3)];
    d.theme = [PaperTheme::Auto, PaperTheme::Light, PaperTheme::Dark][rng.random_range(0..3)];
    d
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn scene_reads_back_and_writes_the_same(seed in any::<u64>()) {
        let d = random_drawing(seed);
        let json = scene_json(&d);
        let back = parse_scene(&json).expect("a scene");
        prop_assert_eq!(back.strokes.len(), d.strokes.len());
        prop_assert!(editable(&back));
        prop_assert_eq!(scene_json(&back), json.clone());
        // An element read and not changed is written as it was read (also from a second read).
        let again = parse_scene(&scene_json(&back)).expect("a scene");
        prop_assert_eq!(scene_json(&again), json);
    }

    #[test]
    fn every_format_reads_back(seed in any::<u64>()) {
        let d = random_drawing(seed);
        let json = scene_json(&d);
        for format in [FileFormat::Svg, FileFormat::Excalidraw] {
            let file = DrawingFile { format, ..DrawingFile::default() };
            let bytes = write_drawing_file(&file, &d, 0, &SvgOptions::default());
            let read = read_drawing_file(&bytes).expect("reads back");
            prop_assert_eq!(read.format, format);
            prop_assert_eq!(scene_json(&read.drawing), json.clone());
            // Written again from what was read, and so on: the same bytes from then on (the
            // first picture may differ in the last digit of a curve: a point read is the scene's
            // x + its relative x, as in the C++).
            let again = write_drawing_file(&read, &read.drawing, 0, &SvgOptions::default());
            let read2 = read_drawing_file(&again).expect("reads back");
            prop_assert_eq!(scene_json(&read2.drawing), json.clone());
            prop_assert_eq!(write_drawing_file(&read2, &read2.drawing, 0, &SvgOptions::default()), again);
        }
    }

    #[test]
    fn plugin_files_write_what_they_read(seed in any::<u64>(), json in any::<bool>(), crlf in any::<bool>()) {
        let d = random_drawing(seed);
        let eol = if crlf { "\r\n" } else { "\n" };
        let fence = if json { "```json" } else { "```compressed-json" };
        let empty = r#"{"type":"excalidraw","version":2,"elements":[]}"#;
        let block = if json {
            empty.to_owned()
        } else {
            brulion_drawing::lzstring::compress_to_base64(empty)
        };
        let file = format!(
            "---{eol}excalidraw-plugin: parsed{eol}tags: [excalidraw]{eol}---{eol}Notatka{eol}# Excalidraw Data{eol}## Text Elements{eol}%%{eol}## Drawing{eol}{fence}{eol}{block}{eol}```{eol}%%{eol}"
        );
        let read = read_drawing_file(file.as_bytes()).expect("a plugin file");
        prop_assert_eq!(read.format, FileFormat::ExcalidrawMarkdown);
        let written = write_drawing_file(&read, &d, 1_761_600_000_000, &SvgOptions::default());
        let back = read_drawing_file(&written).expect("reads back");
        prop_assert_eq!(back.drawing.strokes.len(), d.strokes.len());
        // Its text elements carry their raw text now; written again, nothing changes.
        let twice = write_drawing_file(&back, &back.drawing, 1_761_600_000_000, &SvgOptions::default());
        prop_assert_eq!(&twice, &written);
        let layout = back.markdown.as_ref().expect("a layout");
        prop_assert_eq!(layout.encoding, if json { Encoding::Json } else { Encoding::CompressedJson });
        let head = format!("---{eol}excalidraw-plugin: parsed");
        prop_assert!(written.starts_with(head.as_bytes()));
    }
}
