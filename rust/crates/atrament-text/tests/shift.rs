//! tst_atrament_text_shift ported: baseline shifts in Atrament's paragraph layout
//! (docs/ATRAMENT.md "Text", `FontRun::baseline_shift`): a superscript's glyphs raised from the
//! line's baseline and a subscript's lowered, the run's ascent and descent moved with them (the
//! line grows to hold them, `glyph_rects` follow), carets and hit tests unchanged in x, rewrapping
//! keeping them, malformed shifts ignored. Polish text and a formula's symbols (Brulion Math's
//! fallback).
//!
//! The rows keep the C++ test's UTF-16 offsets, turned into byte offsets by `b()` (docs/RUST.md
//! R5); runs' lengths are bytes.

mod support;

use std::sync::Arc;

use atrament_base::{TextRange, pt};
use atrament_text::*;
use support::{BundledFonts, assert_fuzzy, b};

const D: CaretAffinity = CaretAffinity::Downstream;

fn run(length: usize, face: FaceId, size: f32, shift: f32, style: u32) -> FontRun {
    FontRun {
        length,
        face,
        font_size: size,
        baseline_shift: shift,
        style_index: style,
        ..FontRun::default()
    }
}

/// The y of the first glyph of cluster `offset`.
fn glyph_y(l: &TextLayout, offset: usize) -> f32 {
    l.glyphs()
        .iter()
        .find(|g| g.cluster == offset)
        .map_or(f32::NAN, |g| g.position.y)
}

#[test]
fn superscript_raised() {
    let f = BundledFonts::new();
    assert!(f.all_loaded());
    // "x² + gęś": the "2" a raised run at 0.7 of the size.
    let text = "x2 + gęś";
    let runs = [
        run(1, f.inter_italic, 16.0, 0.0, 0),
        run(1, f.inter_regular, 11.2, 6.4, 0),
        run(text.len() - 2, f.inter_regular, 16.0, 0.0, 0),
    ];
    let l = layout_paragraph(&f.fonts, text, &runs, &ParagraphStyle::default());
    assert_eq!(l.lines().len(), 1);
    let baseline = l.lines()[0].baseline;
    assert_fuzzy(glyph_y(&l, 0), baseline, "x");
    assert!((glyph_y(&l, 1) - (baseline - 6.4)).abs() < 1e-3);
    assert_fuzzy(glyph_y(&l, 3), baseline, "+");
    // The runs as laid out carry the shift; x is not moved by it.
    assert_fuzzy(l.runs()[1].baseline_shift, 6.4, "shift");
    let flat = layout_paragraph(
        &f.fonts,
        text,
        &[
            runs[0].clone(),
            run(1, f.inter_regular, 11.2, 0.0, 0),
            runs[2].clone(),
        ],
        &ParagraphStyle::default(),
    );
    assert_fuzzy(l.caret_x(2, D), flat.caret_x(2, D), "caret");
    assert_eq!(l.offset_at(pt(l.caret_x(2, D) + 0.1, baseline)).0, 2);
}

#[test]
fn subscript_lowered() {
    let f = BundledFonts::new();
    let text = "H2O, źdźbło";
    let runs = [
        run(1, f.inter_regular, 16.0, 0.0, 0),
        run(1, f.inter_regular, 11.2, -3.2, 0),
        run(text.len() - 2, f.inter_regular, 16.0, 0.0, 0),
    ];
    let l = layout_paragraph(&f.fonts, text, &runs, &ParagraphStyle::default());
    let baseline = l.lines()[0].baseline;
    assert!((glyph_y(&l, 1) - (baseline + 3.2)).abs() < 1e-3);
    assert_fuzzy(l.runs()[1].baseline_shift, -3.2, "shift");
}

#[test]
fn line_grows_to_hold_the_shift() {
    let f = BundledFonts::new();
    let m = f.fonts.metrics(f.inter_regular);
    let text = "ab";
    let plain = [
        run(1, f.inter_regular, 16.0, 0.0, 0),
        run(1, f.inter_regular, 8.0, 0.0, 0),
    ];
    let base = layout_paragraph(&f.fonts, text, &plain, &ParagraphStyle::default());
    // Raised by 20 px: the line's ascent is the raised run's (8 px Inter's ascent + 20).
    let up = [
        run(1, f.inter_regular, 16.0, 0.0, 0),
        run(1, f.inter_regular, 8.0, 20.0, 0),
    ];
    let raised = layout_paragraph(&f.fonts, text, &up, &ParagraphStyle::default());
    assert!((raised.lines()[0].ascent - (m.ascent * 8.0 + 20.0)).abs() < 1e-3);
    assert!(raised.size().height > base.size().height + 5.0);
    assert_fuzzy(
        raised.lines()[0].descent,
        base.lines()[0].descent,
        "descent",
    );
    // Lowered by 20 px: the descent grows.
    let down = [
        run(1, f.inter_regular, 16.0, 0.0, 0),
        run(1, f.inter_regular, 8.0, -20.0, 0),
    ];
    let lowered = layout_paragraph(&f.fonts, text, &down, &ParagraphStyle::default());
    assert!((lowered.lines()[0].descent - (m.descent * 8.0 + 20.0)).abs() < 1e-3);
    assert_fuzzy(lowered.lines()[0].ascent, base.lines()[0].ascent, "ascent");
    // A fixed line height keeps the line; the glyphs still move.
    let fixed = ParagraphStyle {
        line_height: 24.0,
        ..ParagraphStyle::default()
    };
    let tight = layout_paragraph(&f.fonts, text, &up, &fixed);
    assert_fuzzy(tight.lines()[0].height, 24.0, "height");
    assert!((glyph_y(&tight, 1) - (tight.lines()[0].baseline - 20.0)).abs() < 1e-3);
}

#[test]
fn glyph_rects_follow() {
    let f = BundledFonts::new();
    let text = "√x̄ i x²"; // ² at 7 (UTF-16), at byte 10
    assert_eq!(text.encode_utf16().count(), 8);
    let seven = b(text, 7);
    let runs = [
        run(seven, f.inter_regular, 16.0, 0.0, 0),
        run(text.len() - seven, f.inter_regular, 11.0, 6.0, 0),
    ];
    let l = layout_paragraph(&f.fonts, text, &runs, &ParagraphStyle::default());
    let plain = l.glyph_rects(TextRange::new(b(text, 4), b(text, 5)));
    let raised = l.glyph_rects(TextRange::new(seven, b(text, 8)));
    assert_eq!(raised.len(), 1);
    let m = f.fonts.metrics(f.inter_regular);
    // The raised run's box: its own font's ascent above the shifted baseline.
    assert!((raised[0].rect.top() - (l.lines()[0].baseline - 6.0 - m.ascent * 11.0)).abs() < 1e-3);
    assert!(raised[0].rect.bottom() < plain[0].rect.bottom());
    // The math sign comes from the fallback face, the shift stays the run's.
    assert!(glyph_y(&l, 0).is_finite());
}

/// The C++ asks the text system's cache, which tells layouts with other shifts apart (TextSystem
/// not ported yet: the cache's identities are left out) and rewraps a shaped layout at another
/// width; that rewrapping is asked of `rewrap_paragraph` here.
#[test]
fn cache_and_rewrap() {
    let f = BundledFonts::new();
    let inter = f.inter_regular;
    let mut system = TextSystem::new(f.fonts);
    let text = "a² b² c² d² e² f² gęś";
    let mut runs = Vec::new();
    for _ in 0..6 {
        runs.push(run(1, inter, 16.0, 0.0, 0));
        runs.push(run("² ".len(), inter, 11.0, 6.0, 0));
    }
    runs.push(run("gęś".len(), inter, 16.0, 0.0, 0));
    let mut style = ParagraphStyle::default();
    let a = system.layout(text, &runs, &style);
    // Another shift is another layout; the same runs give the cached one.
    let mut other = runs.clone();
    other[1].baseline_shift = 3.0;
    let b = system.layout(text, &other, &style);
    assert!(!Arc::ptr_eq(&a, &b));
    assert!(Arc::ptr_eq(&system.layout(text, &runs, &style), &a));
    // Wrapped narrower (reshaping nothing): the shifted glyphs stay raised on every line.
    style.wrap_width = Some(40.0);
    let narrow = system.layout(text, &runs, &style);
    assert!(narrow.lines().len() > 2);
    for line in narrow.lines() {
        for g in line.first_glyph..line.first_glyph + line.glyph_count {
            let glyph = &narrow.glyphs()[g as usize];
            let c = text[glyph.cluster..].chars().next().unwrap();
            let shifted = c == '²' || c == ' ';
            if c == '²' {
                assert!(
                    (glyph.position.y - (line.baseline - 6.0)).abs() < 1e-3,
                    "{glyph:?}"
                );
            } else if !shifted {
                assert_fuzzy(glyph.position.y, line.baseline, "unshifted glyph");
            }
        }
    }
}

#[test]
fn malformed_shift() {
    let f = BundledFonts::new();
    let text = "zażółć";
    for bad in [f32::NAN, f32::INFINITY] {
        let runs = [run(text.len(), f.inter_regular, 16.0, bad, 0)];
        let l = layout_paragraph(&f.fonts, text, &runs, &ParagraphStyle::default());
        assert_fuzzy(glyph_y(&l, 0), l.lines()[0].baseline, "glyph y");
        assert!(l.size().height.is_finite());
    }
}
