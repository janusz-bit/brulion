//! The differential test: every input of `qt_oracle.txt.gz` (written by `oracle/generate.py` from
//! what the C++ chart module answered: chart blocks read; pages of tables and calc blocks and
//! query results drawn at many widths, locales and font sizes) gives the same answer here — the
//! spec, the data, the description, every item of the scene to the last bit and its SVG,
//! compared by the SHA-256 of the answer written in the format `oracle/oracle.cpp` writes. Set
//! BRULION_CHART_DUMP to a folder to have the answers that differ written there (`NNNNN.txt`).

use std::io::{BufRead, BufReader};

use brulion_calc::CalcLocale;
use brulion_chart::*;
use brulion_diagram::{
    Align, Dash, ItemKind, Paint, PathOpKind, PointF, Scene, approximate_metrics, dark_palette,
    light_palette, svg,
};
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';
const R: char = '\u{1e}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn d(v: f64) -> String {
    brulion_qt::number_g(v, 17)
}

fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

fn paint(p: &Paint) -> String {
    format!("{}/{}", p.role.0, p.color)
}

fn pt(p: PointF) -> String {
    format!("{},{}", d(p.x), d(p.y))
}

fn scene_text(s: &Scene) -> String {
    let mut out = format!("{}{F}{}{F}{}", d(s.size.width), d(s.size.height), s.title);
    for it in &s.items {
        out.push(R);
        if it.kind == ItemKind::Path {
            let dash = match it.dash {
                Dash::Solid => 0,
                Dash::Dotted => 1,
                Dash::Dashed => 2,
            };
            out += &format!(
                "P{F}{}{F}{}{F}{}{F}{dash}",
                paint(&it.fill),
                paint(&it.stroke),
                d(it.stroke_width)
            );
            for op in &it.path {
                let kind = match op.kind {
                    PathOpKind::Move => 0,
                    PathOpKind::Line => 1,
                    PathOpKind::Cubic => 2,
                    PathOpKind::Close => 3,
                };
                out += &format!("{F}{kind}:{}:{}:{}", pt(op.p), pt(op.c1), pt(op.c2));
            }
        } else {
            let align = match it.align {
                Align::Left => 1,
                Align::Right => 2,
                Align::HCenter => 4,
            };
            out += &format!(
                "T{F}{},{},{},{}{F}{}{F}{align}{F}{}{F}{}{F}{}{F}{}{F}{}",
                d(it.rect.x),
                d(it.rect.y),
                d(it.rect.width),
                d(it.rect.height),
                it.lines.join("|"),
                d(it.font_size),
                d(it.line_height),
                b(it.bold),
                paint(&it.color),
                paint(&it.background)
            );
        }
    }
    out
}

fn spec_text(s: &Spec) -> String {
    [
        (s.chart_type as i32).to_string(),
        (s.source as i32).to_string(),
        s.source_index.to_string(),
        s.query.clone(),
        s.x.clone(),
        s.y.join("|"),
        s.title.clone(),
        s.x_line.to_string(),
        s.y_line.to_string(),
        s.source_line.to_string(),
    ]
    .join(&F.to_string())
}

fn error_text(e: &Error) -> String {
    format!(
        "E{F}{}{F}{}{F}{}{F}{}",
        e.code as i32,
        e.line,
        e.detail,
        e.message(&english)
    )
}

fn data_text(data: &Data) -> String {
    let mut out = format!("{}{F}{}", data.labels.join("|"), data.labels_name);
    for s in &data.series {
        out += &format!("{F}{}:", s.name);
        for &v in &s.values {
            out += &format!("{};", d(v));
        }
    }
    out
}

fn locale_of(s: &str) -> CalcLocale {
    match s {
        "1" => CalcLocale::English,
        "2" => CalcLocale::German,
        _ => CalcLocale::Polish,
    }
}

/// `QString::toDouble()` (0 when it is no number).
fn to_double(s: &str) -> f64 {
    brulion_qt::to_double(s).unwrap_or(0.0)
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let at = |i: usize| f.get(i).copied().unwrap_or("");
    if mode == "spec" {
        let r = parse_spec(input);
        return r
            .error
            .as_ref()
            .map_or_else(|| spec_text(&r.spec), error_text);
    }
    let page = match mode {
        "render" => page_sources(at(0), at(1).parse().unwrap(), locale_of(at(4))),
        "query" => {
            let groups: Vec<(String, f64)> = at(0)
                .split(R)
                .filter(|g| !g.is_empty())
                .map(|g| {
                    let eq = g.rfind('=').unwrap();
                    (g[..eq].to_owned(), to_double(&g[eq + 1..]))
                })
                .collect();
            let counts = QueryCounts {
                groups,
                error: at(1).to_owned(),
            };
            PageSources {
                run_query: Some(Box::new(move |_: &str| counts.clone())),
                locale: locale_of(at(4)),
                ..PageSources::default()
            }
        }
        _ => return "?".into(),
    };
    let source = at(2);
    let options = LayoutOptions {
        width: to_double(at(3)),
        locale: locale_of(at(4)),
        metrics: approximate_metrics(to_double(at(5))),
        ..LayoutOptions::default()
    };
    let r = render(source, &page, &options);
    if let Some(e) = &r.error {
        return format!("{}{R}{}", error_text(e), spec_text(&r.spec));
    }
    let dark = dark_palette();
    let svg = svg::to_svg(
        &r.scene,
        &light_palette(),
        Some(&dark),
        &svg::SvgOptions::default(),
    );
    let bound: usize = at(6).parse().unwrap();
    format!(
        "{}{R}{}{R}{}{R}{}{R}{}",
        spec_text(&r.spec),
        data_text(&r.data),
        describe_chart(&r.spec, &r.data, options.locale, bound, &english),
        scene_text(&r.scene),
        svg
    )
}

// The C++'s answers hash full-precision doubles from the platform's libm (sin, cos, tan, log10, powf: the axes and the pies): dumped on
// Linux, 23 of 5903 rows differ on Windows, whose MSVC runtime rounds them differently in the last digit
// (CI, 2026-12-05) — as the C++'s own would there.
#[cfg_attr(windows, ignore = "dumped with Linux's libm (full-precision doubles)")]
#[test]
fn answers_as_the_cpp_module() {
    let file = std::fs::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/qt_oracle.txt.gz"
    ))
    .expect("fixture");
    let dump = std::env::var_os("BRULION_CHART_DUMP");
    let (mut rows, mut failures) = (0, Vec::new());
    for (i, line) in BufReader::new(flate2::read::GzDecoder::new(file))
        .lines()
        .enumerate()
    {
        let line = line.unwrap();
        let mut parts = line.split('\t');
        let (mode, input, expected) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        let input = String::from_utf8(unhex(input)).expect("UTF-8 input");
        let got = answer(mode, &input);
        rows += 1;
        if hex(&Sha256::digest(got.as_bytes())) != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(std::path::Path::new(dir).join(format!("{i:05}.txt")), &got)
                    .unwrap();
            }
            failures.push(format!("{i} {mode}"));
        }
    }
    assert!(rows > 5000, "{rows} rows");
    assert!(
        failures.is_empty(),
        "{} of {rows} differ: {:?}",
        failures.len(),
        &failures[..failures.len().min(30)]
    );
}
