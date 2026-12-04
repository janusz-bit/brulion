//! The rows of `tests/core/drawing/tst_drawing.cpp` and `tst_drawing_exmd.cpp` this crate's
//! layers cover: numbers, the freehand outline, the dark theme's colours, inks, paper and rules,
//! contrast; LZ-String against lz-string's own vectors (`tests/data/drawing/lzstring`), its
//! malformed input and random round trips.

#![allow(clippy::approx_constant)] // (the C++ row is 3.14159, not π)

use brulion_drawing::lzstring::*;
use brulion_drawing::palette::*;
use brulion_drawing::*;
use rand::{Rng, SeedableRng};

fn extent(outline: &[(f64, f64)], horizontal: bool) -> f64 {
    if outline.is_empty() {
        return 0.0;
    }
    let values: Vec<f64> = outline
        .iter()
        .map(|p| if horizontal { p.0 } else { p.1 })
        .collect();
    values.iter().cloned().fold(f64::MIN, f64::max)
        - values.iter().cloned().fold(f64::MAX, f64::min)
}

fn p(x: f64, y: f64, pressure: f64) -> StrokePoint {
    StrokePoint { x, y, pressure }
}

#[test]
fn format_numbers() {
    let rows = [
        (12.0, "12"),
        (3.14159, "3.14"),
        (2.5, "2.5"),
        (-0.126, "-0.13"),
        (-0.001, "0"),
        (123456.789, "123456.79"),
        (f64::NAN, "0"),
        (f64::INFINITY, "0"),
    ];
    for (value, text) in rows {
        assert_eq!(format_number(value, 2), text, "{value}");
    }
}

#[test]
fn outline_of_few_points() {
    let rows: [(Vec<StrokePoint>, bool); 6] = [
        (vec![], false),
        (vec![p(10.0, 10.0, 0.5)], true),
        (vec![p(10.0, 10.0, 0.5), p(10.0, 10.0, 0.5)], true),
        (vec![p(0.0, 0.0, 0.5), p(40.0, 0.0, 0.5)], true),
        (vec![p(f64::NAN, 1.0, 0.5)], false),
        (
            vec![
                p(0.0, 0.0, 0.5),
                p(f64::INFINITY, 3.0, 0.5),
                p(30.0, 0.0, 0.5),
            ],
            true,
        ),
    ];
    for (points, drawn) in rows {
        let outline = stroke_outline(&points, &outline_options(1.0, true, true));
        assert_eq!(!outline.is_empty(), drawn, "{points:?}");
        assert!(outline.iter().all(|q| q.0.is_finite() && q.1.is_finite()));
        let d = outline_to_svg_path(&outline, 0.0, 0.0);
        if drawn {
            assert!(d.starts_with('M') && d.contains(" Q ") && d.ends_with(" Z"));
        } else {
            assert_eq!(d, "");
        }
    }
}

#[test]
fn dot_is_round() {
    let outline = stroke_outline(&[p(100.0, 50.0, 0.5)], &outline_options(2.0, true, true));
    assert!(outline.len() >= 10);
    let (w, h) = (extent(&outline, true), extent(&outline, false));
    assert!(w > 4.0 && w < 25.0, "{w}");
    assert!((w - h).abs() < 3.0);
}

#[test]
fn pressure_changes_width() {
    let line = |pressure: f64| {
        let points: Vec<StrokePoint> = (0..=40)
            .map(|i| p(f64::from(i) * 5.0, 0.0, pressure))
            .collect();
        extent(
            &stroke_outline(&points, &outline_options(2.0, false, true)),
            false,
        )
    };
    let (light, middle, hard) = (line(0.0), line(0.5), line(1.0));
    assert!(light < middle && middle < hard, "{light} {middle} {hard}");
    assert!((middle - 2.0 * 8.5 * (std::f64::consts::PI / 4.0).sin()).abs() < 1.5);
    assert_eq!(line(7.0), hard);
}

#[test]
fn highlighter_has_even_width() {
    // (The outline's extent: the C++ test asks strokeBounds, which is it for a freehand line.)
    let points: Vec<StrokePoint> = (0..=30).map(|i| p(f64::from(i) * 6.0, 0.0, 0.5)).collect();
    let h = extent(
        &stroke_outline(&points, &outline_options(4.0, false, true)),
        false,
    );
    assert!(h > 20.0 && h < 30.0, "{h}");
}

#[test]
fn outline_path_moves() {
    let outline = [(1.0, 2.0), (3.0, 4.0), (5.5, 6.0)];
    assert_eq!(
        outline_to_svg_path(&outline, 0.0, 0.0),
        "M1,2 Q 1,2 2,3 3,4 4.25,5 5.5,6 3.25,4 L1,2 Z"
    );
    assert!(outline_to_svg_path(&outline, 10.0, -2.0).starts_with("M11,0 Q 11,0"));
}

#[test]
fn dark_colors() {
    let rows = [
        ("#ffffff", "#121212"),
        ("#000000", "#ededed"),
        ("#1f2430", "#caced8"),
        ("#1e1e1e", "#d3d3d3"),
        ("#2f6fdd", "#6198f7"),
        ("#e03131", "#ff8383"),
        ("#2f9e44", "#39994b"),
        ("#f08c00", "#b86200"),
        ("#7048e8", "#af8dff"),
        ("#c9d3e0", "#323a45"),
        ("#ffd43b", "#5f3a00"),
        ("#535a6a", "#9ba1af"),
        ("#f8f9fa", "#161718"),
        ("#fff", "#121212"),
        ("#1F2430", "#caced8"),
        (" #1f2430 ", "#caced8"),
        ("#1f243080", "#caced880"),
        ("#1f2430ff", "#caced8"),
        ("red", "brak"),
        ("#12", "brak"),
        ("", "brak"),
        ("#gggggg", "brak"),
        ("#1f24", "brak"),
        ("url(javascript:x)", "brak"),
        ("#ffffff;fill:red", "brak"),
        ("#żółć12", "brak"),
    ];
    for (color, dark) in rows {
        assert_eq!(dark_color(color, "brak"), dark, "{color}");
        let rgba = parse_color(color);
        assert_eq!(rgba.is_some(), dark != "brak");
        if let Some(c) = rgba {
            assert_eq!(color_name(dark_rgba(c)), dark);
        }
    }
}

#[test]
fn color_names() {
    assert_eq!(parse_color("#abc"), Some(Rgba::new(0xaa, 0xbb, 0xcc, 255)));
    assert_eq!(parse_color("#0a0B0c80"), Some(Rgba::new(10, 11, 12, 128)));
    assert_eq!(color_name(Rgba::new(10, 11, 12, 255)), "#0a0b0c");
    assert_eq!(color_name(Rgba::new(10, 11, 12, 0)), "#0a0b0c00");
    assert_eq!(color_name(Rgba::new(-5, 300, 12, 255)), "#00ff0c");
    assert_eq!(display_paper("#FFF9DB", false), "#fff9db");
    assert_eq!(display_paper("transparent", false), "#ffffff");
    assert_eq!(display_paper("transparent", true), "#121212");
    assert_eq!(display_paper("#fff9db", true), "#1e1900");
    assert_eq!(display_paper("#ffffff80", false), "#ffffff");
    assert_eq!(display_paper("#ffffff80", true), "#121212");
    assert_eq!(display_paper("#FFFFFF00", true), "#121212");
    assert_eq!(display_paper("#1f243080", false), "#8f9197");
    assert_eq!(display_paper("#1f243080", true), dark_color("#8f9197", ""));
    assert_eq!(display_paper(" #1F2430ff ", false), "#1f2430");
    for paper in ["#ffffff80", "#00000001", "#fff", "żółty", "", "#12345"] {
        for dark in [false, true] {
            assert_eq!(display_paper(paper, dark).len(), 7);
        }
    }
    assert_eq!(display_rule(false, DEFAULT_PAPER), RULE_COLOR);
    assert_eq!(display_rule(true, DEFAULT_PAPER), "#323a45");
    assert!(is_dark_shade(Rgba::new(0x12, 0x12, 0x12, 255)));
    assert!(is_dark_shade(Rgba::new(0x1f, 0x24, 0x30, 255)));
    assert!(!is_dark_shade(Rgba::new(255, 255, 255, 255)));
    assert!(!is_dark_shade(Rgba::new(0xff, 0xf9, 0xdb, 255)));
    assert!(!renders_dark(PaperTheme::Auto, false));
    assert!(renders_dark(PaperTheme::Auto, true));
    assert!(!renders_dark(PaperTheme::Light, true));
    assert!(renders_dark(PaperTheme::Dark, false));
}

#[test]
fn display_inks() {
    let short_dark = dark_color("#aabbcc", "");
    let rows: Vec<(&str, bool, i32, &str, i32, &str, i32)> = vec![
        ("#1f2430", false, 100, "#1f2430", 100, "#caced8", 100),
        ("#2f6fdd", false, 60, "#2f6fdd", 60, "#6198f7", 60),
        ("#ffd43b", true, 40, "#ffd43b", 40, "#ffd43b", 50),
        ("#8ce99a", true, 30, "#8ce99a", 30, "#8ce99a", 38),
        ("#74c0fc", true, 90, "#74c0fc", 90, "#74c0fc", 100),
        ("#1f2430", true, 40, "#1f2430", 40, "#1f2430", 50),
        ("#ABC", false, 100, "#aabbcc", 100, &short_dark, 100),
        ("czerwony", false, 100, "#1e1e1e", 100, "#d3d3d3", 100),
        ("#1f2430", false, 250, "#1f2430", 100, "#caced8", 100),
        ("#ffd43b", true, -20, "#ffd43b", 0, "#ffd43b", 0),
    ];
    for (color, highlighter, opacity, light, light_opacity, dark, dark_opacity) in rows {
        let tool = if highlighter {
            Tool::Highlighter
        } else {
            Tool::Pen
        };
        assert_eq!(
            display_ink(color, opacity, tool, false),
            Ink {
                color: light.into(),
                opacity: light_opacity
            }
        );
        assert_eq!(
            display_ink(color, opacity, tool, true),
            Ink {
                color: dark.into(),
                opacity: dark_opacity
            }
        );
    }
}

#[test]
fn dark_ink_contrast() {
    let mut rows: Vec<(&str, f64)> = [
        "#1f2430", "#2f6fdd", "#e03131", "#2f9e44", "#f08c00", "#7048e8",
    ]
    .iter()
    .map(|c| (*c, 4.2))
    .collect();
    rows.push((RULE_COLOR, 1.5));
    for (color, minimum) in rows {
        let paper = parse_color(&display_paper(DEFAULT_PAPER, true)).unwrap();
        let ink = if color == RULE_COLOR {
            parse_color(&display_rule(true, DEFAULT_PAPER)).unwrap()
        } else {
            parse_color(&display_ink(color, 100, Tool::Pen, true).color).unwrap()
        };
        let ratio = contrast(ink, paper);
        assert!(ratio >= minimum, "{color}: {ratio}");
        let light = parse_color(&if color == RULE_COLOR {
            display_rule(false, DEFAULT_PAPER)
        } else {
            display_ink(color, 100, Tool::Pen, false).color
        })
        .unwrap();
        assert!(contrast(light, parse_color(DEFAULT_PAPER).unwrap()) >= 1.5);
    }
}

#[test]
fn highlighter_in_dark() {
    for color in ["#ffd43b", "#8ce99a", "#faa2c1", "#74c0fc", "#ffa94d"] {
        let ink = display_ink(color, 40, Tool::Highlighter, true);
        assert_eq!(ink.opacity, 50);
        let paper = parse_color(&display_paper(DEFAULT_PAPER, true)).unwrap();
        let seen = over(parse_color(&ink.color).unwrap(), ink.opacity, paper);
        assert!(contrast(seen, paper) >= 3.2, "{color}");
        let dark_ink = parse_color(&dark_color("#1f2430", "")).unwrap();
        assert!(contrast(dark_ink, seen) >= 2.9);
        assert!(
            contrast(
                over(dark_rgba(parse_color(color).unwrap()), 40, paper),
                paper
            ) < 3.2
        );
    }
}

#[test]
fn contrast_helpers() {
    assert_eq!(
        (contrast(Rgba::new(0, 0, 0, 255), Rgba::new(255, 255, 255, 255)) * 100.0).round(),
        2100.0
    );
    assert_eq!(
        contrast(Rgba::new(18, 18, 18, 255), Rgba::new(18, 18, 18, 255)),
        1.0
    );
    assert_eq!(
        over(Rgba::new(255, 255, 255, 255), 50, Rgba::new(0, 0, 0, 255)),
        Rgba::new(128, 128, 128, 255)
    );
    assert_eq!(
        over(Rgba::new(255, 255, 255, 128), 100, Rgba::new(0, 0, 0, 255)),
        Rgba::new(128, 128, 128, 255)
    );
    assert_eq!(
        over(Rgba::new(255, 0, 0, 255), 0, Rgba::new(1, 2, 3, 255)),
        Rgba::new(1, 2, 3, 255)
    );
    assert_eq!(
        over(Rgba::new(255, 0, 0, 255), 400, Rgba::new(1, 2, 3, 255)),
        Rgba::new(255, 0, 0, 255)
    );
}

#[test]
fn rules_show_on_any_paper() {
    for paper in [
        "#fff9db", "#c9d3e0", "#dbe4ff", "#868e96", "#1a2a4a", "#000000",
    ] {
        for dark in [false, true] {
            let rule = display_rule(dark, paper);
            let shown = contrast(
                parse_color(&rule).unwrap(),
                parse_color(&display_paper(paper, dark)).unwrap(),
            );
            assert!(shown >= 1.2, "{rule} {shown}");
            assert_eq!(rule.len(), 7);
        }
    }
    assert_eq!(display_rule(false, "zielony"), RULE_COLOR);
    assert_eq!(display_rule(false, "transparent"), RULE_COLOR);
}

/// A vector file of lz-string's tests: big-endian UTF-16 units.
fn lz_vector(name: &str, kind: &str) -> Vec<u16> {
    let path = format!(
        "{}/../../../tests/data/drawing/lzstring/{name}.{kind}.bin",
        env!("CARGO_MANIFEST_DIR")
    );
    let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut out: Vec<u16> = data
        .chunks(2)
        .map(|c| u16::from(c[0]) << 8 | u16::from(*c.get(1).unwrap_or(&0)))
        .collect();
    if data.len() % 2 == 1 {
        let last = out.len() - 1;
        out[last] = u16::from(data[data.len() - 1]) << 8;
    }
    out
}

#[test]
fn lz_known_vectors() {
    for name in ["hello_world", "repeated", "all_ascii", "tattoo"] {
        let data = lz_vector(name, "data");
        let base64 = String::from_utf16(&lz_vector(name, "base64")).unwrap();
        assert!(!data.is_empty());
        assert_eq!(compress_to_base64_units(&data), base64, "{name}");
        assert_eq!(
            decompress_from_base64_units(&base64, MAX_SCENE_BYTES),
            Some(data),
            "{name}"
        );
    }
}

#[test]
fn lz_known_values() {
    assert_eq!(
        compress_to_base64_units(&lz_vector("hello_world", "data")),
        "qYShsbQE9o9u6DZOgAJkA==="
    );
    assert_eq!(
        compress_to_base64_units(&lz_vector("repeated", "data")),
        "oaGNfGV09hGRgxTktW9H2GNjHu/4MKOJOMBMTCyq6m2u+h+oA==="
    );
}

#[test]
fn lz_vectors() {
    let rows: Vec<(Vec<u16>, &str)> = vec![
        (vec![], "Q==="),
        ("a".encode_utf16().collect(), "IZA="),
        ("aaaaaaaaaa".encode_utf16().collect(), "IY1o"),
        ("hello".encode_utf16().collect(), "BYUwNmD2Q==="),
        ("Hello, world!".encode_utf16().collect(), "BIUwNmD2A0AEDukBOYAmBCIA"),
        ("abababababababababab".encode_utf16().collect(), "IYI17SIo"),
        ("Zażółć gęślą jaźń".encode_utf16().collect(), "FoQ0PoAM+EKAjggABAc0JiAhtQADaFBAOArEgvQEBFAIA==="),
        (
            "ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ".encode_utf16().collect(),
            "qCAnBASYgIQoCCKADPjagIL0BA+gAAkCCAgwQEBiAhBQEMKAAy4FqAgnoCDegEA=",
        ),
        ("😀 Brulion 👍".encode_utf16().collect(), "rwbgA9gEBCBOCuA2BLA9gOzMQsjtA==="),
        (vec![0xD83D], "rwbQ"),
        (
            "{\"type\":\"excalidraw\",\"version\":2,\"elements\":[],\"appState\":{\"viewBackgroundColor\":\"#ffffff\"},\"files\":{}}"
                .encode_utf16()
                .collect(),
            "N4IgLgngDgpiBcIYA8DGBDANgSwCYCd0B3EAGhADcZ8BnbAewDsEAmcmTGAWxkbBoQBtALrl0UKAGUw6MHHigK2GEQBC6VAGsA5vnoBXRrgDC9TPXwIQAYgBm9hyAC+5W9k4CFTp0A==",
        ),
        ("{\"type\":\"other\"}".encode_utf16().collect(), "N4IgLgngDgpiBcID2YAWMBOIC+Q="),
    ];
    for (input, base64) in rows {
        assert_eq!(compress_to_base64_units(&input), base64);
        assert_eq!(
            decompress_from_base64_units(base64, MAX_SCENE_BYTES),
            Some(input)
        );
    }
}

#[test]
fn lz_malformed() {
    let hello = lz_vector("hello_world", "data");
    let tattoo = String::from_utf16(&lz_vector("tattoo", "base64")).unwrap();
    let max = MAX_SCENE_BYTES;
    let rows: Vec<(&str, usize, Option<Vec<u16>>)> = vec![
        ("", max, None),
        (" \n\r\n\t", max, None),
        ("A", max, None),
        ("AAAA", max, None),
        ("====", max, None),
        ("Zm9vYmFy", max, Some(vec![])),
        ("qYShsbQE9o9u6DZOgAJk", max, Some(hello.clone())),
        ("qYShsbQE9o9u6DZOgAJkA===x", max, Some(hello.clone())),
        (
            "qYShsbQE\n\n9o9u6DZO\n\ngAJkA===\n",
            max,
            Some(hello.clone()),
        ),
        (
            "qYShsbQE\r\n\r\n9o9u6DZO\r\n\r\ngAJkA===",
            max,
            Some(hello.clone()),
        ),
        ("qYShsbQE9o9u6D-ZOgAJkA===", max, None),
        ("qYShsbQE9o9u6DZOgAJkA===!", max, None),
        ("qYShsbQEą9o9u6DZOgAJkA===", max, None),
        ("qYShsbQE9o9u", max, None),
        (&tattoo, 5, None),
        ("qYShsbQE9o9u6DZOgAJkA===", hello.len(), Some(hello.clone())),
    ];
    for (input, max_units, expected) in rows {
        assert_eq!(
            decompress_from_base64_units(input, max_units),
            expected,
            "{input:?}"
        );
    }
}

#[test]
fn lz_random_round_trip() {
    let mut rng = rand::rngs::StdRng::seed_from_u64(7);
    for round in 0..500u32 {
        let length = rng.random_range(0..=5000);
        let alphabet: u32 = match round % 3 {
            0 => 65536,
            1 => 4,
            _ => 300,
        };
        let s: Vec<u16> = (0..length)
            .map(|i| {
                if round % 3 == 2 && i % 7 == 0 {
                    0xD800 + rng.random_range(0..0x800u16)
                } else {
                    rng.random_range(0..alphabet) as u16
                }
            })
            .collect();
        let b64 = compress_to_base64_units(&s);
        assert_eq!(b64.len() % 4, 0);
        assert_eq!(
            decompress_from_base64_units(&b64, MAX_SCENE_BYTES),
            Some(s),
            "round {round}"
        );
    }
    let mut scene = String::from("{\"type\":\"excalidraw\",\"version\":2,\"elements\":[");
    let mut e = 0;
    while scene.len() < 1024 * 1024 {
        if e > 0 {
            scene.push(',');
        }
        scene += &format!("{{\"id\":\"stroke-{e}\",\"type\":\"freedraw\",\"points\":[");
        for p in 0..40 {
            scene += &format!(
                "{}[{},{}]",
                if p > 0 { "," } else { "" },
                f64::from(p) * 1.25 + f64::from(e % 17),
                (f64::from(p + e).sin() * 1000.0).round() / 100.0
            );
        }
        scene += "]}";
        e += 1;
    }
    scene += "],\"appState\":{},\"files\":{}}";
    let b64 = compress_to_base64(&scene);
    assert_eq!(
        decompress_from_base64(&b64, MAX_SCENE_BYTES).as_deref(),
        Some(scene.as_str())
    );
}
