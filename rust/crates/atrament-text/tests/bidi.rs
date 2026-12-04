//! Bidirectional text (UAX #9 through unicode-bidi): a Polish paragraph with a Hebrew phrase in
//! it, a Hebrew paragraph with Polish words in it — the runs in visual order, a right-to-left
//! run's glyphs mirrored in its place, carets moving leftwards in it, hit tests finding the
//! offsets back, selections cut at the runs, wrapping in the text's order; a paragraph all left
//! to right untouched. (No bundled font has Hebrew: its letters are .notdef boxes, with widths.)

mod support;

use atrament_base::{TextRange, pt};
use atrament_text::*;
use support::BundledFonts;

const D: CaretAffinity = CaretAffinity::Downstream;
const U: CaretAffinity = CaretAffinity::Upstream;

fn layout(f: &BundledFonts, text: &str, wrap: Option<f32>) -> TextLayout {
    layout_paragraph(
        &f.fonts,
        text,
        &[FontRun {
            length: text.len(),
            face: f.inter_regular,
            font_size: 16.0,
            ..FontRun::default()
        }],
        &ParagraphStyle {
            wrap_width: wrap,
            ..Default::default()
        },
    )
}

/// The x of each caret stop of `range`, in the text's order.
fn carets(l: &TextLayout, range: std::ops::Range<usize>, affinity: CaretAffinity) -> Vec<f32> {
    let mut out = Vec::new();
    let mut o = range.start;
    loop {
        out.push(l.caret_x(o, affinity));
        if o >= range.end {
            return out;
        }
        o = l.next_caret_stop(o).min(range.end);
    }
}

#[test]
fn polish_alone_is_untouched() {
    let f = BundledFonts::new();
    let l = layout(&f, "Zażółć gęślą jaźń, pchnąć w tę łódź jeża.", Some(120.0));
    assert!(!l.is_bidi());
    for i in 0..l.lines().len() {
        assert!(l.visual_runs(i).is_empty());
    }
}

#[test]
fn a_hebrew_phrase_in_a_polish_line() {
    let f = BundledFonts::new();
    let text = "Zażółć שלום עולם gęślą";
    let l = layout(&f, text, None);
    assert!(l.is_bidi());
    let he = text.find('ש').unwrap();
    let he_end = text.find(" gęślą").unwrap();
    let runs = l.visual_runs(0);
    assert_eq!(runs.len(), 3, "{runs:?}");
    // Left to right: the Polish, the Hebrew (right to left), the Polish.
    assert!(!runs[0].rtl && runs[1].rtl && !runs[2].rtl);
    assert_eq!((runs[1].start, runs[1].end), (he, he_end));
    assert!(runs[0].x < runs[1].x && runs[1].x < runs[2].x);
    // Inside the Hebrew, carets go leftwards as the text goes on.
    let xs = carets(&l, he..he_end, D);
    for w in xs.windows(2).take(xs.len() - 2) {
        assert!(w[1] < w[0], "{xs:?}");
    }
    // Its first letter's glyph at the run's right end, its last at the left.
    let g = |cluster: usize| {
        l.glyphs()
            .iter()
            .find(|g| g.cluster == cluster)
            .unwrap()
            .position
            .x
    };
    let last_letter = text[..he_end].char_indices().last().unwrap().0;
    assert!(g(he) > g(last_letter));
    assert!(
        (g(last_letter) - runs[1].x).abs() < 0.5,
        "{} {}",
        g(last_letter),
        runs[1].x
    );
    // At the boundary before the Hebrew: Upstream after "Zażółć ", Downstream at the Hebrew's
    // right end.
    assert!((l.caret_x(he, U) - runs[1].x).abs() < 0.01);
    assert!((l.caret_x(he, D) - (runs[1].x + runs[1].width)).abs() < 0.01);
    // The Polish after it starts right of it.
    assert!(l.caret_x(he_end + 1, D) > runs[1].x + runs[1].width);
}

#[test]
fn hit_tests_find_the_offsets_back() {
    let f = BundledFonts::new();
    let text = "ab שלום cd";
    let l = layout(&f, text, None);
    let line = l.lines()[0];
    let mid = line.top + line.height / 2.0;
    let mut o = 0;
    loop {
        for affinity in [D, U] {
            let x = l.caret_x(o, affinity);
            let (back, _) = l.offset_at(pt(x, mid));
            // Two offsets may share a place (a run's boundary): the caret there is the same.
            let same = [D, U]
                .iter()
                .any(|&a| (l.caret_x(back, a) - x).abs() < 0.01);
            assert!(same, "{o} at {x} came back as {back}");
        }
        if o >= text.len() {
            break;
        }
        o = l.next_caret_stop(o);
    }
}

#[test]
fn selections_are_cut_at_the_runs() {
    let f = BundledFonts::new();
    let text = "ab שלום cd";
    let l = layout(&f, text, None);
    let runs = l.visual_runs(0).to_vec();
    let he = text.find('ש').unwrap();
    let he_end = text.find(" cd").unwrap();
    // The Hebrew alone: one rectangle, the run.
    let r = l.selection_rects(TextRange::new(he, he_end));
    assert_eq!(r.len(), 1);
    let rtl = runs.iter().find(|r| r.rtl).unwrap();
    assert!((r[0].left() - rtl.x).abs() < 0.01 && (r[0].width() - rtl.width).abs() < 0.01);
    // "b" and the first two Hebrew letters: two pieces, the second at the Hebrew's right end.
    let two = text[he..].char_indices().nth(2).unwrap().0 + he;
    let r = l.selection_rects(TextRange::new(1, two));
    assert_eq!(r.len(), 2, "{r:?}");
    assert!((r[1].right() - (rtl.x + rtl.width)).abs() < 0.01);
    assert!(r[1].left() > rtl.x);
    // The glyph rectangles of a background over the same range: as many pieces.
    assert_eq!(l.glyph_rects(TextRange::new(1, two)).len(), 2);
}

#[test]
fn a_hebrew_paragraph_with_polish_words() {
    let f = BundledFonts::new();
    let text = "שלום Zażółć עולם";
    let l = layout(&f, text, None);
    let runs = l.visual_runs(0);
    // Right to left as a whole: the first word at the right, the Polish in the middle, the last
    // Hebrew word at the left.
    let first = runs.iter().find(|r| r.start == 0).unwrap();
    let polish = runs.iter().find(|r| !r.rtl).unwrap();
    assert!(first.rtl);
    assert!(polish.x < first.x);
    assert_eq!(&text[polish.start..polish.end], "Zażółć");
    let last = runs.iter().find(|r| r.end == text.len()).unwrap();
    assert!(last.x < polish.x);
    // The Polish word reads left to right in its place (its end, Upstream, its right end).
    let mut xs = carets(&l, polish.start..polish.end, D);
    *xs.last_mut().unwrap() = l.caret_x(polish.end, U);
    for w in xs.windows(2) {
        assert!(w[1] >= w[0], "{xs:?}");
    }
}

#[test]
fn wrapping_in_the_texts_order() {
    let f = BundledFonts::new();
    let text = "Ala ma kota שלום עולם ומלואו i psa";
    let wide = layout(&f, text, None);
    let narrow = layout(&f, text, Some(120.0));
    assert!(narrow.lines().len() >= 3);
    // Every line's runs cover exactly its shown text, and every glyph of a line is inside it.
    for (i, line) in narrow.lines().iter().enumerate() {
        let runs = narrow.visual_runs(i);
        if runs.is_empty() {
            continue;
        }
        let mut covered: Vec<(usize, usize)> = runs.iter().map(|r| (r.start, r.end)).collect();
        covered.sort();
        assert_eq!(covered.first().unwrap().0, line.start);
        assert!(covered.windows(2).all(|w| w[0].1 == w[1].0));
        let right = line.x + line.width + 0.5;
        let first = line.first_glyph as usize;
        for g in &narrow.glyphs()[first..first + line.glyph_count as usize] {
            if g.cluster < line.end {
                assert!(
                    g.position.x >= line.x - 0.5 && g.position.x <= right,
                    "{g:?} in {line:?}"
                );
            }
        }
    }
    // Rewrapping keeps it right (shaped again).
    let again = rewrap_paragraph(
        &f.fonts,
        &wide,
        &[FontRun {
            length: text.len(),
            face: f.inter_regular,
            font_size: 16.0,
            ..FontRun::default()
        }],
        &ParagraphStyle {
            wrap_width: Some(120.0),
            ..Default::default()
        },
    );
    assert_eq!(again.lines(), narrow.lines());
}
