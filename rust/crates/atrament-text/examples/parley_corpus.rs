//! The text decision's measurement (docs/RUST.md "Text"): the C++ oracle's corpus
//! (`tests/data/paragraphs.txt`, written by `oracle/run.sh` — 1000 paragraphs of Polish text with
//! numbers, punctuation, URLs and emoji) laid out by parley 0.14 with the same fonts (Inter
//! Regular, Brulion Emoji and Math as fallbacks) at 15 px: wrapped at 320, then at 180 again
//! (parley's re-break, without shaping) — timed as the oracle times layoutParagraph and
//! rewrapParagraph — and its lines compared with the C++ engine's.
//! `cargo run --release -p atrament-text --example parley_corpus`.

use std::sync::Arc;
use std::time::Instant;

use parley::fontique::Blob;
use parley::{FontContext, FontFamily, Layout, LayoutContext, StyleProperty};

/// A paragraph and, for each width, the C++ engine's lines (start, next) in UTF-16 units.
type Expected = (String, Vec<Vec<(usize, usize)>>);

fn utf16_offset(text: &str, byte: usize) -> usize {
    text[..byte].encode_utf16().count()
}

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let data = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/paragraphs.txt"),
    )
    .expect("oracle/run.sh's paragraphs.txt");
    // The corpus (C), then 200 paragraphs (P) with the C++ lines at 320 and 180 (W, L).
    let mut paragraphs: Vec<Expected> = Vec::new();
    let mut corpus: Vec<String> = Vec::new();
    for line in data.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[0] {
            "C" => corpus.push(fields[1].to_string()),
            "P" => paragraphs.push((fields[1].replace("\\n", "\n"), Vec::new())),
            "W" => paragraphs.last_mut().unwrap().1.push(Vec::new()),
            "L" => paragraphs
                .last_mut()
                .unwrap()
                .1
                .last_mut()
                .unwrap()
                .push((fields[1].parse().unwrap(), fields[3].parse().unwrap())),
            _ => {}
        }
    }

    let mut font_cx = FontContext::new();
    let mut families = Vec::new();
    for file in [
        "assets/fonts/ui/BrulionInter-Regular.ttf",
        "assets/fonts/BrulionEmoji.ttf",
        "assets/fonts/BrulionMath.otf",
    ] {
        let bytes = std::fs::read(root.join(file)).expect("a bundled font");
        for (id, _) in font_cx
            .collection
            .register_fonts(Blob::new(Arc::new(bytes)), None)
        {
            families.push(
                font_cx
                    .collection
                    .family_name(id)
                    .unwrap_or("?")
                    .to_string(),
            );
        }
    }
    let stack = families.join(", ");
    println!("parley families: {stack}");
    let mut layout_cx = LayoutContext::new();
    let mut build = |text: &str| -> Layout<()> {
        let mut builder = layout_cx.ranged_builder(&mut font_cx, text, 1.0, true);
        builder.push_default(StyleProperty::FontSize(15.0));
        builder.push_default(StyleProperty::FontFamily(FontFamily::Source(
            stack.clone().into(),
        )));
        builder.build(text)
    };

    // Lines against the C++ engine's (starts of lines and where the next starts, in UTF-16).
    let (mut same, mut total) = (0, 0);
    for (text, widths) in &paragraphs {
        for (w, cpp) in [320.0f32, 180.0].iter().zip(widths) {
            let mut layout = build(text);
            layout.break_all_lines(Some(*w));
            let lines: Vec<(usize, usize)> = layout
                .lines()
                .map(|l| {
                    let r = l.text_range();
                    (utf16_offset(text, r.start), utf16_offset(text, r.end))
                })
                .collect();
            total += 1;
            let starts: Vec<usize> = lines.iter().map(|l| l.0).collect();
            let cpp_starts: Vec<usize> = cpp.iter().map(|l| l.0).collect();
            if starts == cpp_starts {
                same += 1;
            } else if total - same <= 3 {
                println!("differs at {w}: {text:?}\n  parley {starts:?}\n  C++    {cpp_starts:?}");
            }
        }
    }
    println!("parley: {same} of {total} paragraph layouts break into the C++ engine's lines");

    // The times on the whole corpus, the oracle's 1000 paragraphs: the best of ROUNDS (default 5)
    // rounds of each PART (layout, rewrap; both by default), as the oracle measures.
    let units: usize = corpus.iter().map(|t| t.encode_utf16().count()).sum();
    let rounds: usize = std::env::var("ROUNDS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(5);
    let part = std::env::var("PART").ok();
    let wants = |p: &str| part.as_deref().is_none_or(|w| w == p);
    let layout_all = |build: &mut dyn FnMut(&str) -> Layout<()>| -> Vec<Layout<()>> {
        corpus
            .iter()
            .map(|t| {
                let mut l = build(t);
                l.break_all_lines(Some(320.0));
                l
            })
            .collect()
    };
    let (mut layout_ms, mut rewrap_ms, mut lines) = (0.0f64, 0.0f64, 0);
    if wants("layout") {
        layout_ms = f64::MAX;
        for _ in 0..rounds {
            let t0 = Instant::now();
            let layouts = layout_all(&mut build);
            layout_ms = layout_ms.min(t0.elapsed().as_secs_f64() * 1e3);
            drop(layouts);
        }
    }
    if wants("rewrap") {
        rewrap_ms = f64::MAX;
        let mut layouts = layout_all(&mut build);
        for _ in 0..rounds {
            let t0 = Instant::now();
            lines = 0;
            for l in &mut layouts {
                l.break_all_lines(Some(180.0));
                lines += l.len();
            }
            rewrap_ms = rewrap_ms.min(t0.elapsed().as_secs_f64() * 1e3);
        }
    }
    println!(
        "parley text: {} paragraphs ({units} UTF-16 units): layout {layout_ms:.3} ms, rewrap {rewrap_ms:.3} ms ({lines} lines at 180)",
        corpus.len()
    );
}
