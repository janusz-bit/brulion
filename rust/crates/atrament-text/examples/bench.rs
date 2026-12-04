//! atrament-text against the C++ oracle's times (oracle/paragraphs.cpp): the corpus's 1000
//! paragraphs laid out at 320 (shaped and wrapped), each rewrapped at 180 — the best of ROUNDS
//! (default 5) rounds of each PART (layout, rewrap; both by default).
//! `cargo run --release -p atrament-text --example bench`; under `perf stat`, ROUNDS=11 minus
//! ROUNDS=1 gives ten rounds' instructions.

use std::time::Instant;

use atrament_text::*;

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let data = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/paragraphs.txt"),
    )
    .expect("oracle/run.sh's paragraphs.txt");
    let corpus: Vec<&str> = data.lines().filter_map(|l| l.strip_prefix("C\t")).collect();
    let mut fonts = FontCollection::new();
    let mut add = |f: &str| fonts.add_font_file(root.join("assets/fonts").join(f))[0];
    let inter = add("ui/BrulionInter-Regular.ttf");
    add("BrulionEmoji.ttf");
    add("BrulionMath.otf");
    fonts.set_fallback_families(&["Brulion Emoji", "Brulion Math"]);
    let runs: Vec<[FontRun; 1]> = corpus
        .iter()
        .map(|t| {
            [FontRun {
                length: t.len(),
                face: inter,
                font_size: 15.0,
                ..Default::default()
            }]
        })
        .collect();
    let wide = ParagraphStyle {
        wrap_width: Some(320.0),
        ..Default::default()
    };
    let narrow = ParagraphStyle {
        wrap_width: Some(180.0),
        ..Default::default()
    };
    let rounds: usize = std::env::var("ROUNDS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(5);
    let part = std::env::var("PART").ok();
    let wants = |p: &str| part.as_deref().is_none_or(|w| w == p);
    let (mut layout_ms, mut rewrap_ms, mut lines) = (0.0f64, 0.0f64, 0);
    if wants("layout") {
        layout_ms = f64::MAX;
        for _ in 0..rounds {
            let t0 = Instant::now();
            let layouts: Vec<TextLayout> = corpus
                .iter()
                .zip(&runs)
                .map(|(t, r)| layout_paragraph(&fonts, t, r, &wide))
                .collect();
            layout_ms = layout_ms.min(t0.elapsed().as_secs_f64() * 1e3);
            drop(layouts);
        }
    }
    if wants("rewrap") {
        rewrap_ms = f64::MAX;
        let layouts: Vec<TextLayout> = corpus
            .iter()
            .zip(&runs)
            .map(|(t, r)| layout_paragraph(&fonts, t, r, &wide))
            .collect();
        for _ in 0..rounds {
            let t0 = Instant::now();
            lines = 0;
            for (l, r) in layouts.iter().zip(&runs) {
                lines += rewrap_paragraph(&fonts, l, r, &narrow).lines().len();
            }
            rewrap_ms = rewrap_ms.min(t0.elapsed().as_secs_f64() * 1e3);
        }
    }
    let bytes: usize = corpus.iter().map(|t| t.len()).sum();
    println!(
        "atrament-text: {} paragraphs ({bytes} bytes): layout {layout_ms:.3} ms, rewrap {rewrap_ms:.3} ms ({lines} lines at 180)",
        corpus.len()
    );
}
