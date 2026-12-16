//! Numeric robustness and hostile text, across every chart kind (bar — one series or grouped —,
//! line, pie): any values (NaN, infinities, subnormals, `f64::MAX`, values a few ULPs apart near
//! ±1e15, empty, single, equal, many) lay out a scene whose every coordinate is finite and inside
//! the scene, with no "NaN" or "∞" on an axis; the SVG export is well-formed XML with only finite
//! numbers. Hostile titles, series names, labels and table cells come out escaped — no script, no
//! event attribute, no link — with Polish letters and emoji kept.
//!
//! The scene is checked as well as the SVG: the SVG writer prints a non-finite coordinate as "0",
//! which would hide a broken layout from a check of the SVG alone (the app paints the scene).

use brulion_calc::CalcLocale;
use brulion_chart::*;
use brulion_diagram::{ItemKind, PathOpKind, Scene, dark_palette, light_palette, svg};
use proptest::prelude::*;
use quick_xml::events::Event;

/// How far a Bézier control point may stand outside the scene (the curve itself stays inside).
const CURVE_SLACK: f64 = 16.0;

const KINDS: [Type; 3] = [Type::Bar, Type::Line, Type::Pie];

fn data(series: &[&[f64]]) -> Data {
    let n = series.iter().map(|s| s.len()).max().unwrap_or(0);
    Data {
        labels: (0..n).map(|i| format!("p{i}")).collect(),
        series: series
            .iter()
            .enumerate()
            .map(|(i, v)| Series {
                name: format!("s{i}"),
                values: v
                    .iter()
                    .copied()
                    .chain(std::iter::repeat(f64::NAN))
                    .take(n)
                    .collect(),
            })
            .collect(),
        ..Data::default()
    }
}

fn lay(t: Type, d: &Data, width: f64) -> Scene {
    let spec = Spec {
        chart_type: t,
        title: "Wykres".into(),
        ..Spec::default()
    };
    let options = LayoutOptions {
        width,
        ..LayoutOptions::default()
    };
    layout_chart(&spec, d, &options)
}

fn svg_of(scene: &Scene) -> String {
    let dark = dark_palette();
    svg::to_svg(
        scene,
        &light_palette(),
        Some(&dark),
        &svg::SvgOptions::default(),
    )
}

/// Every number of the scene finite, every point inside it, no axis label "NaN" or "∞".
fn assert_scene_sound(scene: &Scene, what: &str) {
    let (w, h) = (scene.size.width, scene.size.height);
    assert!(
        h.is_finite() && (limits::MIN_WIDTH..=limits::MAX_WIDTH).contains(&w),
        "{what}: size {w}×{h}"
    );
    assert!(h > 0.0 && h < 100_000.0, "{what}: height {h}");
    let near = |x: f64, y: f64, slack: f64| {
        x.is_finite()
            && y.is_finite()
            && x >= -slack
            && y >= -slack
            && x <= w + slack
            && y <= h + slack
    };
    let inside = |x: f64, y: f64| near(x, y, 1.0);
    for (k, it) in scene.items.iter().enumerate() {
        for op in &it.path {
            let p = op.p;
            assert!(
                inside(p.x, p.y),
                "{what}: item {k} point {p:?} outside {w}×{h}"
            );
            // A quarter arc's control points stand off the circle by up to 9 % of its radius.
            for c in [op.c1, op.c2] {
                assert!(
                    near(c.x, c.y, CURVE_SLACK),
                    "{what}: item {k} control point {c:?} outside {w}×{h}"
                );
            }
        }
        let r = it.rect;
        assert!(
            r.x.is_finite() && r.y.is_finite() && r.width.is_finite() && r.height.is_finite(),
            "{what}: item {k} rect {r:?}"
        );
        assert!(it.stroke_width.is_finite() && it.font_size.is_finite());
        if it.kind == ItemKind::Text {
            let (x, y) = (r.center().x, r.center().y);
            assert!(inside(x, y), "{what}: text {k} {:?} at {r:?}", it.lines);
            for l in &it.lines {
                assert!(
                    !l.contains("NaN") && !l.contains('∞') && !l.contains("inf"),
                    "{what}: label {l:?}"
                );
            }
        }
    }
}

/// The numbers of an SVG attribute (`d`, `viewBox` or a single number): plain decimals only
/// ("NaN", "inf" or an exponent fail).
fn numbers(value: &str) -> Vec<f64> {
    assert!(
        value
            .chars()
            .all(|c| c.is_ascii_digit() || " .-MLCZ".contains(c)),
        "not plain numbers: {value:?}"
    );
    value
        .split(|c: char| c.is_ascii_alphabetic() || c == ' ' || c == ',')
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<f64>()
                .unwrap_or_else(|_| panic!("not a number: {s:?} in {value:?}"))
        })
        .collect()
}

/// What `svg` holds, checked: it is well-formed XML of known elements, has no active content
/// (`<script>`, `on…` attributes, links), every geometric number is finite and inside the
/// viewBox. Returns the text of its `<text>` and `<title>` elements, unescaped.
fn check_svg(svg: &str, what: &str) -> Vec<String> {
    const NUMERIC: [&str; 8] = [
        "x",
        "y",
        "width",
        "height",
        "font-size",
        "stroke-width",
        "fill-opacity",
        "stroke-opacity",
    ];
    let lower = svg.to_lowercase();
    assert!(!lower.contains("<script"), "{what}: {svg}");
    assert!(!lower.contains("<foreignobject"), "{what}");
    let mut reader = quick_xml::Reader::from_str(svg);
    let mut texts = Vec::new();
    let mut current: Option<String> = None;
    let mut view = (f64::NAN, f64::NAN);
    loop {
        let event = reader
            .read_event()
            .unwrap_or_else(|e| panic!("{what}: not well-formed ({e}): {svg}"));
        match event {
            Event::Start(e) | Event::Empty(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                assert!(
                    ["svg", "title", "style", "path", "rect", "text"].contains(&name.as_str()),
                    "{what}: element <{name}>"
                );
                for a in e.attributes() {
                    let a = a.unwrap_or_else(|e| panic!("{what}: bad attribute ({e})"));
                    let key = String::from_utf8_lossy(a.key.as_ref()).to_lowercase();
                    let raw = String::from_utf8_lossy(&a.value).into_owned();
                    let value = quick_xml::escape::unescape(&raw)
                        .unwrap_or_else(|e| panic!("{what}: {key}={raw:?} ({e})"))
                        .into_owned();
                    assert!(!key.starts_with("on"), "{what}: event attribute {key}");
                    assert!(!key.ends_with("href"), "{what}: link {key}");
                    assert!(!value.to_lowercase().contains("javascript"), "{what}");
                    if key == "viewbox" {
                        let v = numbers(&value);
                        assert_eq!(v.len(), 4, "{what}: viewBox {value}");
                        assert!(v.iter().all(|n| n.is_finite()), "{what}: viewBox {value}");
                        view = (v[2], v[3]);
                    } else if key == "d" {
                        let v = numbers(&value);
                        assert!(v.len().is_multiple_of(2), "{what}: d {value}");
                        for p in v.chunks(2) {
                            assert!(
                                p[0] >= -CURVE_SLACK
                                    && p[1] >= -CURVE_SLACK
                                    && p[0] <= view.0 + CURVE_SLACK
                                    && p[1] <= view.1 + CURVE_SLACK,
                                "{what}: point {p:?} outside {view:?}"
                            );
                        }
                    } else if NUMERIC.contains(&key.as_str()) {
                        let v = numbers(&value);
                        assert_eq!(v.len(), 1, "{what}: {key}={value}");
                        assert!(
                            v[0].is_finite() && v[0].abs() < 1e6,
                            "{what}: {key}={value}"
                        );
                    }
                }
                if name == "text" || name == "title" {
                    current = Some(String::new());
                }
            }
            Event::Text(t) => {
                if let Some(c) = current.as_mut() {
                    c.push_str(&t.decode().expect("UTF-8"));
                }
            }
            Event::GeneralRef(r) => {
                if let Some(c) = current.as_mut() {
                    let ch = match r.resolve_char_ref().expect("char ref") {
                        Some(ch) => ch,
                        None => match r.decode().expect("UTF-8").as_ref() {
                            "amp" => '&',
                            "lt" => '<',
                            "gt" => '>',
                            "quot" => '"',
                            "apos" => '\'',
                            other => panic!("{what}: entity &{other};"),
                        },
                    };
                    c.push(ch);
                }
            }
            Event::End(e) => {
                let name = e.name();
                if (name.as_ref() == b"text" || name.as_ref() == b"title")
                    && let Some(c) = current.take()
                {
                    texts.push(c);
                }
            }
            Event::DocType(_) | Event::PI(_) | Event::CData(_) => {
                panic!("{what}: unexpected markup in {svg}")
            }
            Event::Eof => break,
            _ => {}
        }
    }
    assert!(view.0.is_finite(), "{what}: no viewBox");
    texts
}

/// Lays `d` out as every kind, at a phone's and a desktop's width, and checks scene and SVG.
fn assert_all_kinds_sound(d: &Data, what: &str) {
    for t in KINDS {
        for width in [limits::MIN_WIDTH, 412.0, 640.0, limits::MAX_WIDTH] {
            let what = format!("{what} {t:?} {width}");
            let scene = lay(t, d, width);
            assert_scene_sound(&scene, &what);
            check_svg(&svg_of(&scene), &what);
        }
    }
}

/// The ULP-sized neighbour of `v` towards zero.
fn toward_zero(v: f64) -> f64 {
    f64::from_bits(v.to_bits() - 1)
}

#[test]
fn values_a_few_ulps_apart_near_the_magnitude_bound() {
    // Two values one ULP apart near 1e15: the nice step (~0.02) is below the ULP (0.125), so the
    // axis' `lo` and `hi` rounded to the same number and `y_of` divided by zero (NaN and ±inf
    // points in the line).
    let a = 999_999_999_999_954.5;
    let b = toward_zero(a);
    for (x, y) in [
        (a, b),
        (-a, -b),
        (1e15, toward_zero(1e15)),
        (-1e15, toward_zero(-1e15)),
        (1e15 - 0.125, 1e15),
        (123_456_789_012_345.6, toward_zero(123_456_789_012_345.6)),
    ] {
        assert!(x.abs() <= limits::MAX_MAGNITUDE && y.abs() <= limits::MAX_MAGNITUDE);
        for values in [vec![x, y], vec![y, x, y], vec![x, f64::NAN, y]] {
            assert_all_kinds_sound(&data(&[&values]), &format!("{values:?}"));
        }
    }
    // Every neighbour pair in a run of ULPs just under the bound, both signs (lines: the kind
    // whose axis does not start at zero).
    let mut x: f64 = 1e15;
    for k in 0..600u64 {
        let y = f64::from_bits(x.to_bits() - 1 - k % 5);
        for (p, q) in [(x, y), (-x, -y)] {
            let scene = lay(Type::Line, &data(&[&[p, q]]), 640.0);
            assert_scene_sound(&scene, &format!("line {p} {q}"));
        }
        x = y;
    }
}

#[test]
fn values_near_1e15_from_a_table() {
    // The same through a real page: the numbers in a table, drawn as a line.
    let page = concat!(
        "| Dzień | Saldo |\n|---|---|\n",
        "| Pon | 999999999999954,5 |\n| Wt | 999999999999954,375 |\n| Śr | 999999999999954,5 |\n\n"
    );
    let content = format!("{page}```chart\ntype: line\n```\n");
    let r = render(
        "type: line",
        &page_sources(&content, page.matches('\n').count(), CalcLocale::Polish),
        &LayoutOptions::default(),
    );
    assert!(r.ok(), "{:?}", r.error);
    let v = &r.data.series[0].values;
    assert_eq!(
        v,
        &vec![
            999_999_999_999_954.5,
            toward_zero(999_999_999_999_954.5),
            999_999_999_999_954.5
        ]
    );
    assert_scene_sound(&r.scene, "table near 1e15");
    // The line has its three points, at two different heights (the axis spans both values).
    let line = r
        .scene
        .items
        .iter()
        .find(|it| it.kind == ItemKind::Path && it.path.len() == 3)
        .expect("the line");
    assert_eq!(line.path[0].p.y, line.path[2].p.y);
    assert_ne!(line.path[0].p.y, line.path[1].p.y);
    check_svg(&svg_of(&r.scene), "table near 1e15");
}

#[test]
fn values_beyond_the_magnitude_bound_are_gaps() {
    // `layout_chart` takes any `Data`: a value `resolve_data` would have made a gap (beyond
    // ±1e15) is one in the layout too — `f64::MAX` overflowed the axis' range into "NaN" and "∞"
    // tick labels and a pie of `f64::MAX`s into slices of zero.
    for values in [
        vec![f64::MAX, 1.0],
        vec![f64::MAX, -f64::MAX],
        vec![-f64::MAX, f64::MAX, 3.0],
        vec![1e300, 2.0],
        vec![1e15 * 1.0000001, 4.0],
    ] {
        assert_all_kinds_sound(&data(&[&values]), &format!("{values:?}"));
        // Drawn as if the huge values were missing.
        let finite: Vec<f64> = values
            .iter()
            .map(|&v| {
                if v.abs() <= limits::MAX_MAGNITUDE {
                    v
                } else {
                    f64::NAN
                }
            })
            .collect();
        for t in KINDS {
            assert_eq!(
                lay(t, &data(&[&values]), 640.0),
                lay(t, &data(&[&finite]), 640.0),
                "{t:?} {values:?}"
            );
        }
    }
    // Pie: `f64::MAX` twice no longer sums to infinity (slices of 0 %).
    let pie = lay(Type::Pie, &data(&[&[f64::MAX, f64::MAX, 1.0, 3.0]]), 640.0);
    let texts: Vec<&String> = pie.items.iter().flat_map(|it| &it.lines).collect();
    assert!(texts.iter().any(|t| *t == "75%"), "{texts:?}");
}

#[test]
fn degenerate_values_every_kind() {
    let sub = 5e-324;
    let mp = f64::MIN_POSITIVE;
    #[allow(clippy::type_complexity)]
    let cases: &[(&str, &[&[f64]])] = &[
        ("all NaN", &[&[f64::NAN, f64::NAN, f64::NAN]]),
        (
            "NaN and infinities",
            &[&[f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 2.0, f64::NAN]],
        ),
        ("only infinities", &[&[f64::INFINITY, f64::NEG_INFINITY]]),
        ("single value", &[&[42.0]]),
        ("single negative", &[&[-42.0]]),
        ("single zero", &[&[0.0]]),
        ("negative zero", &[&[-0.0, 0.0]]),
        ("equal zeros", &[&[0.0; 5]]),
        ("equal negative", &[&[-7.5; 5]]),
        ("equal positive", &[&[7.5; 5]]),
        ("equal at the bound", &[&[1e15; 4]]),
        ("equal at the negative bound", &[&[-1e15; 4]]),
        ("the bound both ways", &[&[-1e15, 1e15]]),
        ("subnormals", &[&[sub, 2.0 * sub, sub]]),
        ("negative subnormals", &[&[-sub, -sub]]),
        ("min positive", &[&[mp, 0.0, -mp]]),
        ("subnormal and huge", &[&[sub, 1e15]]),
        ("all negative", &[&[-1.0, -20.0, -300.0]]),
        ("mixed signs", &[&[-5.0, 3.0, -1.0, 8.0]]),
        ("tiny range", &[&[1.0, 1.0 + f64::EPSILON]]),
        (
            "grouped with gaps",
            &[&[1.0, f64::NAN, 3.0], &[f64::NAN, -2.0, f64::INFINITY]],
        ),
        ("grouped all NaN", &[&[f64::NAN; 3], &[f64::NAN; 3]]),
        (
            "grouped near 1e15",
            &[&[1e15, 1e15 - 0.125], &[1e15 - 0.25, 1e15]],
        ),
    ];
    for (what, series) in cases {
        assert_all_kinds_sound(&data(series), what);
    }
}

#[test]
fn empty_data_draws_only_the_title() {
    for d in [
        Data::default(),
        data(&[]),
        Data {
            labels: vec!["a".into()],
            ..Data::default()
        },
        Data {
            series: vec![Series::default()],
            ..Data::default()
        },
    ] {
        for t in KINDS {
            let scene = lay(t, &d, 640.0);
            assert_scene_sound(&scene, &format!("{t:?} empty"));
            assert_eq!(scene.items.len(), 1, "{t:?}: only the title");
            check_svg(&svg_of(&scene), "empty");
        }
    }
}

#[test]
fn pie_slices() {
    let shares = |values: &[f64]| -> Vec<String> {
        let scene = lay(Type::Pie, &data(&[values]), 640.0);
        assert_scene_sound(&scene, &format!("pie {values:?}"));
        check_svg(&svg_of(&scene), "pie");
        scene
            .items
            .iter()
            .filter(|it| it.kind == ItemKind::Text)
            .flat_map(|it| it.lines.clone())
            .collect()
    };
    // One slice: a whole circle, 100 %.
    let one = shares(&[5.0]);
    assert!(one.contains(&"100%".to_owned()), "{one:?}");
    // Zero sum, only negatives, only zeros: nothing to draw but the title.
    for values in [
        &[0.0, 0.0][..],
        &[-1.0, -2.0],
        &[3.0, -3.0, 0.0],
        &[f64::NAN, -0.0],
    ] {
        let scene = lay(Type::Pie, &data(&[values]), 640.0);
        assert_scene_sound(&scene, &format!("pie {values:?}"));
        if !values.iter().any(|v| *v > 0.0) {
            assert_eq!(scene.items.len(), 1, "{values:?}");
        }
    }
    // Negative slices are left out of the total: 3 of 4 is 75 %.
    let mixed = shares(&[3.0, -10.0, 1.0]);
    assert!(mixed.contains(&"75%".to_owned()), "{mixed:?}");
    // Subnormal slices still split by their shares.
    let tiny = shares(&[5e-324, 1.5e-323]);
    assert!(tiny.contains(&"75%".to_owned()), "{tiny:?}");
    // The bound: 64 slices, the last tiny; at the narrowest width too.
    let mut many: Vec<f64> = (1..=limits::MAX_SLICES).map(|i| i as f64).collect();
    many[63] = 1e-12;
    let d = data(&[&many]);
    assert_all_kinds_sound(&d, "64 slices");
    let scene = lay(Type::Pie, &d, 640.0);
    let slices = scene
        .items
        .iter()
        .filter(|it| it.path.iter().any(|op| op.kind == PathOpKind::Cubic))
        .count();
    assert_eq!(slices, limits::MAX_SLICES);
}

#[test]
fn many_points_and_series() {
    // 12 series × 400 points, gaps and signs mixed, including near the bound.
    let series: Vec<Vec<f64>> = (0..limits::MAX_SERIES)
        .map(|s| {
            (0..limits::MAX_POINTS)
                .map(|i| match (i + s) % 9 {
                    0 => f64::NAN,
                    1 => 1e15,
                    2 => -1e15 + 0.125,
                    3 => 5e-324,
                    _ => ((i * 7 + s * 13) % 101) as f64 - 50.0,
                })
                .collect()
        })
        .collect();
    let refs: Vec<&[f64]> = series.iter().map(|s| s.as_slice()).collect();
    assert_all_kinds_sound(&data(&refs), "12×400");
    // 65 points of one series with long labels.
    let d = Data {
        labels: (0..65).map(|i| format!("Etykieta ąćęłńóśźż {i}")).collect(),
        series: vec![Series {
            name: "Żółw".into(),
            values: (0..65).map(|i| f64::from(i) - 32.0).collect(),
        }],
        ..Data::default()
    };
    assert_all_kinds_sound(&d, "65 labelled points");
}

fn any_value() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::NEG_INFINITY),
        Just(0.0),
        Just(-0.0),
        Just(5e-324),
        Just(f64::MIN_POSITIVE),
        Just(f64::MAX),
        Just(1e15),
        Just(-1e15),
        Just(1e15 - 0.125),
        prop::num::f64::ANY,
        -1e15..1e15f64,
        // Close to the bound, a few ULPs apart.
        (0u64..64).prop_map(|k| f64::from_bits(1e15f64.to_bits() - k)),
        (0u64..64).prop_map(|k| -f64::from_bits(999_999_999_999_954.5f64.to_bits() - k)),
        -10.0..10.0f64,
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(384))]

    #[test]
    fn any_values_lay_out_soundly(
        series in proptest::collection::vec(proptest::collection::vec(any_value(), 0..24), 0..4),
        kind in 0usize..3,
        width in prop_oneof![Just(1.0), 200.0f64..4000.0, Just(f64::NAN), Just(f64::INFINITY)],
    ) {
        let refs: Vec<&[f64]> = series.iter().map(|s| s.as_slice()).collect();
        let d = data(&refs);
        let scene = lay(KINDS[kind], &d, width);
        assert_scene_sound(&scene, &format!("{:?} {series:?}", KINDS[kind]));
        check_svg(&svg_of(&scene), "proptest");
    }
}

// ---- Hostile text -------------------------------------------------------------------------------

const HOSTILE: [&str; 9] = [
    "<>&\"'",
    "</text><script>alert(1)</script>",
    "\" onload=\"alert(1)",
    "x onload=alert(1)",
    "<a href=\"javascript:alert(1)\">klik</a>",
    "<![CDATA[ x ]]> &amp; &#60;",
    "<svg/onload=alert(1)>",
    "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ",
    "Żółw 🦕👩‍👩‍👧 ✓",
];

/// The SVG of a scene laid out of hostile text: active content none, the text kept.
fn assert_text_kept(scene: &Scene, expected: &[&str], what: &str) {
    assert_scene_sound(scene, what);
    let svg = svg_of(scene);
    let texts = check_svg(&svg, what);
    for e in expected {
        assert!(
            texts.iter().any(|t| t.contains(e)),
            "{what}: {e:?} not among {texts:?}"
        );
    }
    // Nothing of the hostile text left as markup.
    for tag in ["<a ", "<a>", "<svg/", "<![cdata["] {
        assert!(!svg.to_lowercase().contains(tag), "{what}: {tag}");
    }
}

#[test]
fn hostile_text_in_every_place_is_escaped() {
    for (n, h) in HOSTILE.iter().enumerate() {
        // Title, series names and labels straight into the layout.
        let d = Data {
            labels: vec![h.to_string(), format!("{h}2"), "c".into()],
            series: vec![
                Series {
                    name: h.to_string(),
                    values: vec![1.0, 2.0, 3.0],
                },
                Series {
                    name: format!("2{h}"),
                    values: vec![3.0, 1.0, 2.0],
                },
            ],
            labels_name: h.to_string(),
        };
        for t in KINDS {
            let spec = Spec {
                chart_type: t,
                title: h.to_string(),
                ..Spec::default()
            };
            let options = LayoutOptions {
                width: limits::MAX_WIDTH,
                ..LayoutOptions::default()
            };
            let scene = layout_chart(&spec, &d, &options);
            assert_eq!(scene.title, *h);
            let mut expected = vec![*h];
            if t != Type::Pie {
                expected.push(&d.series[1].name); // the legend
            }
            assert_text_kept(&scene, &expected, &format!("{n} {t:?}"));
        }
    }
}

#[test]
fn hostile_table_cells_and_title_through_a_page() {
    // Table cells cannot hold "|" or a line break; everything else goes through the parser, the
    // layout and the SVG as text.
    let cells = [
        "&lt;b&gt;",
        "</text><script>alert(1)</script>",
        "<img src=x onerror=alert(1)>",
        "a\" onclick=\"alert(1)",
        "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ 🦕",
    ];
    let mut page = String::from("| Etykieta <i> | Wartość \" onload=\"x |\n|---|---|\n");
    for (i, c) in cells.iter().enumerate() {
        page += &format!("| {c} | {} |\n", i + 1);
    }
    page += "\n";
    for t in ["bar", "line", "pie"] {
        let chart = format!("type: {t}\ntitle: </title><script>alert('ż')</script> & ]]>");
        let content = format!("{page}```chart\n{chart}\n```\n");
        let r = render(
            &chart,
            &page_sources(&content, page.matches('\n').count(), CalcLocale::Polish),
            &LayoutOptions {
                width: limits::MAX_WIDTH,
                ..LayoutOptions::default()
            },
        );
        assert!(r.ok(), "{t}: {:?}", r.error);
        assert_eq!(r.data.labels.len(), cells.len());
        // The labels as they show (the table's inline markup rendered to text).
        assert!(
            r.data.labels.iter().any(|l| l.contains("</text><script>")),
            "{:?}",
            r.data.labels
        );
        assert!(r.data.labels.iter().any(|l| l == "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ 🦕"));
        let mut expected: Vec<&str> = vec!["</title><script>alert('ż')</script> & ]]>"];
        if t != "pie" {
            expected.extend(r.data.labels.iter().map(|s| s.as_str()));
        } else {
            expected.push("ąćęłńóśźżĄĆĘŁŃÓŚŹŻ 🦕");
        }
        assert_text_kept(&r.scene, &expected, t);
        // The text alternative keeps the letters (it is plain text, escaped by whoever shows it).
        let text = describe_chart(&r.spec, &r.data, CalcLocale::Polish, 2000, &english);
        assert!(text.contains("ąćęłńóśźżĄĆĘŁŃÓŚŹŻ 🦕"), "{text}");
    }
}

#[test]
fn control_characters_are_left_out() {
    // Characters XML 1.0 forbids (controls but tab, U+FFFE, U+FFFF) would make the SVG
    // ill-formed: they are left out, the rest kept.
    let hostile = "a\u{1}b\u{8}c\u{b}d\u{c}e\u{1b}f\u{fffe}g\u{ffff}h\u{7f}i";
    let d = Data {
        labels: vec![hostile.into(), "y".into()],
        series: vec![
            Series {
                name: hostile.into(),
                values: vec![1.0, 2.0],
            },
            Series {
                name: "z".into(),
                values: vec![2.0, 1.0],
            },
        ],
        ..Data::default()
    };
    for t in KINDS {
        let spec = Spec {
            chart_type: t,
            title: hostile.into(),
            ..Spec::default()
        };
        let scene = layout_chart(
            &spec,
            &d,
            &LayoutOptions {
                width: limits::MAX_WIDTH,
                ..LayoutOptions::default()
            },
        );
        assert_text_kept(&scene, &["abcdefgh\u{7f}i"], &format!("{t:?}"));
    }
}
