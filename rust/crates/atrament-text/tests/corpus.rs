//! The C++ engine as the oracle (oracle/paragraphs.cpp → tests/data/paragraphs.txt): 200
//! paragraphs of Polish text with numbers, punctuation, URLs and emoji, laid out with the bundled
//! fonts at 320 and 180 px — every line's start, end and next, width, baseline and height, glyph
//! count and the sum of its glyphs' x — and the same paragraphs rewrapped.

mod support;

use atrament_text::*;
use support::b;

struct Line {
    start: usize,
    end: usize,
    next: usize,
    width: f32,
    baseline: f32,
    height: f32,
    glyphs: u32,
    sum_x: f32,
}

struct Expected {
    text: String,
    widths: Vec<(f32, f32, f32, Vec<Line>)>,
}

fn expected() -> Vec<Expected> {
    let data = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/paragraphs.txt"),
    )
    .expect("oracle/run.sh's paragraphs.txt");
    let mut out: Vec<Expected> = Vec::new();
    for line in data.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let num = |i: usize| f[i].parse::<f32>().unwrap();
        match f[0] {
            "P" => out.push(Expected {
                text: f[1].replace("\\n", "\n").replace("\\t", "\t"),
                widths: Vec::new(),
            }),
            "W" => out
                .last_mut()
                .unwrap()
                .widths
                .push((num(1), num(2), num(3), Vec::new())),
            "L" => {
                let p = out.last_mut().unwrap();
                let text = p.text.clone();
                p.widths.last_mut().unwrap().3.push(Line {
                    start: b(&text, f[1].parse().unwrap()),
                    end: b(&text, f[2].parse().unwrap()),
                    next: b(&text, f[3].parse().unwrap()),
                    width: num(4),
                    baseline: num(5),
                    height: num(6),
                    glyphs: f[7].parse().unwrap(),
                    sum_x: num(8),
                })
            }
            _ => {}
        }
    }
    out
}

fn close(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance * (1.0 + b.abs().max(a.abs()) * 1e-5)
}

fn check(
    name: &str,
    l: &TextLayout,
    width: f32,
    height: f32,
    lines: &[Line],
) -> Result<(), String> {
    if !close(l.size().width, width, 1e-2) || !close(l.size().height, height, 1e-2) {
        return Err(format!(
            "{name}: size {:?} against {width}×{height}",
            l.size()
        ));
    }
    if l.lines().len() != lines.len() {
        return Err(format!(
            "{name}: {} lines against {}",
            l.lines().len(),
            lines.len()
        ));
    }
    for (i, (got, want)) in l.lines().iter().zip(lines).enumerate() {
        let sum_x: f32 = l.glyphs()
            [got.first_glyph as usize..(got.first_glyph + got.glyph_count) as usize]
            .iter()
            .map(|g| g.position.x)
            .sum();
        if (got.start, got.end, got.next) != (want.start, want.end, want.next)
            || !close(got.width, want.width, 1e-3)
            || !close(got.baseline, want.baseline, 1e-3)
            || !close(got.height, want.height, 1e-3)
            || got.glyph_count != want.glyphs
            || !close(sum_x, want.sum_x, 1e-2)
        {
            return Err(format!(
                "{name}: line {i}: ({}, {}, {}) w {} b {} h {} glyphs {} Σx {} against ({}, {}, {}) w {} b {} h {} glyphs {} Σx {}",
                got.start,
                got.end,
                got.next,
                got.width,
                got.baseline,
                got.height,
                got.glyph_count,
                sum_x,
                want.start,
                want.end,
                want.next,
                want.width,
                want.baseline,
                want.height,
                want.glyphs,
                want.sum_x
            ));
        }
    }
    Ok(())
}

#[test]
fn the_cpp_engines_lines() {
    let mut fonts = FontCollection::new();
    let inter = support::load_face(&mut fonts, "ui/BrulionInter-Regular.ttf");
    support::load_face(&mut fonts, "BrulionEmoji.ttf");
    support::load_face(&mut fonts, "BrulionMath.otf");
    fonts.set_fallback_families(&["Brulion Emoji", "Brulion Math"]);
    let paragraphs = expected();
    assert_eq!(paragraphs.len(), 200);
    let mut failures = Vec::new();
    let mut compared = 0;
    for (p, e) in paragraphs.iter().enumerate() {
        let runs = [FontRun {
            length: e.text.len(),
            face: inter,
            font_size: 15.0,
            ..Default::default()
        }];
        let mut first: Option<TextLayout> = None;
        for (wrap, width, height, lines) in &e.widths {
            let style = ParagraphStyle {
                wrap_width: Some(*wrap),
                ..Default::default()
            };
            let l = layout_paragraph(&fonts, &e.text, &runs, &style);
            compared += 1;
            if let Err(f) = check(
                &format!("paragraph {p} at {wrap}"),
                &l,
                *width,
                *height,
                lines,
            ) {
                failures.push(f);
            }
            // Rewrapped from the first width: the same lines.
            if let Some(shaped) = &first {
                let r = rewrap_paragraph(&fonts, shaped, &runs, &style);
                if let Err(f) = check(
                    &format!("paragraph {p} rewrapped at {wrap}"),
                    &r,
                    *width,
                    *height,
                    lines,
                ) {
                    failures.push(f);
                }
            }
            first.get_or_insert(l);
        }
    }
    assert_eq!(compared, 400);
    assert!(
        failures.is_empty(),
        "{} of {compared} layouts differ from the C++ engine's:\n{}",
        failures.len(),
        failures
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
