//! The text decision's other measurement (docs/RUST.md "Text"): the oracle's corpus shaped with
//! HarfRust 0.16 alone — runs of one face found by the fonts' character maps (Inter, else the
//! emoji or the math font), each run shaped — the part of a paragraph's layout that HarfBuzz did
//! in the C++ engine, to set against the oracle's HarfBuzz-only time (parley's example, measured
//! with it, is in commit 42d5e64f7).
//! `cargo run --release -p atrament-text --example harfrust_corpus`.

use std::time::Instant;

use std::collections::HashMap;

use harfrust::{Buffer, Direction, Font, Script, ShapeOptions, ShapePlan, ShaperFont, shape};

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let data = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/paragraphs.txt"),
    )
    .expect("oracle/run.sh's paragraphs.txt");
    let corpus: Vec<&str> = data.lines().filter_map(|l| l.strip_prefix("C\t")).collect();
    let fonts: Vec<Font> = [
        "assets/fonts/ui/BrulionInter-Regular.ttf",
        "assets/fonts/BrulionEmoji.ttf",
        "assets/fonts/BrulionMath.otf",
    ]
    .iter()
    .map(|f| Font::new(std::fs::read(root.join(f)).expect("a font"), 0).expect("a font"))
    .collect();
    let shapers: Vec<ShaperFont> = fonts.iter().map(ShaperFont::new).collect();
    let face_for = |c: char| {
        (0..shapers.len())
            .find(|&i| shapers[i].nominal_glyph(c as u32).is_some())
            .unwrap_or(0)
    };
    let mut buffer = Buffer::new();
    // A plan per face and script, as HarfBuzz keeps one cached on the face.
    let mut plans: HashMap<(usize, Option<Script>), ShapePlan> = HashMap::new();
    let (mut best, mut glyphs, mut advance) = (f64::MAX, 0usize, 0i64);
    let rounds: usize = std::env::var("ROUNDS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(5);
    for _ in 0..rounds {
        let t0 = Instant::now();
        glyphs = 0;
        advance = 0;
        for text in &corpus {
            // Runs of one face (a variation selector, a ZWJ or a skin tone stays with its base).
            let mut start = 0;
            let mut face = usize::MAX;
            let mut runs = Vec::new();
            for (i, c) in text.char_indices() {
                let joins = matches!(c as u32, 0xFE00..=0xFE0F | 0x200D | 0x1F3FB..=0x1F3FF);
                let f = if joins && face != usize::MAX {
                    face
                } else {
                    face_for(c)
                };
                if f != face {
                    if face != usize::MAX {
                        runs.push((start, i, face));
                    }
                    start = i;
                    face = f;
                }
            }
            runs.push((start, text.len(), face));
            for (a, b, f) in runs {
                buffer.clear();
                buffer.push_str(&text[a..b]);
                buffer.set_direction(Direction::LeftToRight);
                buffer.guess_segment_properties();
                let plan = plans.entry((f, buffer.script())).or_insert_with(|| {
                    ShapePlan::new(&fonts[f], buffer.direction(), buffer.script(), None, &[])
                });
                shape(
                    &shapers[f],
                    &mut buffer,
                    ShapeOptions::new().plan(Some(plan)),
                )
                .expect("shaped");
                glyphs += buffer.len();
                advance += buffer
                    .glyph_positions()
                    .iter()
                    .map(|p| p.x_advance as i64)
                    .sum::<i64>();
            }
        }
        best = best.min(t0.elapsed().as_secs_f64() * 1e3);
    }
    println!(
        "harfrust: {} paragraphs shaped in {best:.3} ms ({glyphs} glyphs, {advance} font units of advance)",
        corpus.len()
    );
}
