//! tst_atrament_text_boxes ported: inline boxes and glyph rectangles in Atrament's paragraph
//! layout (docs/ATRAMENT.md "Text"): `TextLayout::glyph_rects` (what a background shape is drawn
//! around: one rectangle per line, the caret positions in x, the runs' own fonts' ascent and
//! descent in y), and runs laid out as one box of a given size (`FontRun::inline_box`) — the room
//! reserved, the line's metrics, wrapping as one unit, caret stops and hit tests that see one
//! cluster, rewrapping, malformed boxes.
//!
//! The rows keep the C++ test's UTF-16 offsets, turned into byte offsets by `b()` (docs/RUST.md
//! R5); runs' lengths are bytes. Left out: negative offsets (a `usize` cannot be one).

mod support;

use std::sync::Arc;

use atrament_base::{TextRange, pt};
use atrament_text::*;
use support::{BundledFonts, b};

const D: CaretAffinity = CaretAffinity::Downstream;

fn fonts() -> BundledFonts {
    let f = BundledFonts::new();
    assert!(f.all_loaded());
    f
}

fn run(length: usize, face: FaceId, size: f32, style: u32) -> FontRun {
    FontRun {
        length,
        face,
        font_size: size,
        style_index: style,
        ..FontRun::default()
    }
}

/// The C++ `box()`.
fn boxed(length: usize, face: FaceId, size: InlineBox, style: u32) -> FontRun {
    FontRun {
        inline_box: Some(size),
        ..run(length, face, 16.0, style)
    }
}

fn inline_box(width: f32, ascent: f32, descent: f32) -> InlineBox {
    InlineBox {
        width,
        ascent,
        descent,
    }
}

/// Cut points of `text` (byte offsets) into runs: [0, cuts[0]), [cuts[0], cuts[1]), … up to the
/// text's end; `box_at` the run that is a box.
fn runs_of(
    text: &str,
    cuts: &[usize],
    face: FaceId,
    box_at: Option<usize>,
    size: InlineBox,
) -> Vec<FontRun> {
    let mut runs = Vec::new();
    let mut at = 0;
    for (index, &end) in cuts.iter().chain([text.len()].iter()).enumerate() {
        runs.push(if Some(index) == box_at {
            boxed(end - at, face, size, index as u32)
        } else {
            run(end - at, face, 16.0, index as u32)
        });
        at = end;
    }
    runs
}

/// C++ `ParagraphStyle{width, lineHeight}`.
fn style(wrap_width: Option<f32>, line_height: f32) -> ParagraphStyle {
    ParagraphStyle {
        wrap_width,
        line_height,
        ..ParagraphStyle::default()
    }
}

fn near(a: f32, b: f32) -> bool {
    near_within(a, b, 0.01)
}

fn near_within(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}

#[test]
fn init_test_case() {
    assert!(BundledFonts::new().all_loaded());
}

#[test]
fn glyph_rects_around_glyphs() {
    let f = fonts();
    // A word in the middle of a line 30 px tall: the rectangle hugs the font's ascent and descent
    // around the baseline, not the line box; x from caret to caret.
    let t = "Zażółć gęślą jaźń";
    let from = t.find("gęślą").unwrap();
    let to = from + "gęślą".len();
    let runs = runs_of(t, &[from, to], f.inter_regular, None, InlineBox::default());
    let l = layout_paragraph(&f.fonts, t, &runs, &style(None, 30.0));
    assert_eq!(l.lines().len(), 1);
    let line = &l.lines()[0];
    let rects = l.glyph_rects(TextRange::new(from, to));
    assert_eq!(rects.len(), 1);
    let m = f.fonts.metrics(f.inter_regular);
    let r = rects[0].rect;
    assert_eq!(rects[0].line, 0);
    assert!(near(r.left(), l.caret_x(from, D)));
    assert!(near(r.right(), l.caret_x(to, D)));
    assert!(near(r.top(), line.baseline - m.ascent * 16.0));
    assert!(near(r.bottom(), line.baseline + m.descent * 16.0));
    assert!(r.height() < line.height - 5.0); // the line is 30 px, Inter's extent ≈ 19 px
    // The same range reversed; an empty range; a range past the end, clipped.
    assert_eq!(l.glyph_rects(TextRange::new(to, from)).len(), 1);
    assert!(l.glyph_rects(TextRange::new(from, from)).is_empty());
    let tail = l.glyph_rects(TextRange::new(from, 1000));
    assert_eq!(tail.len(), 1);
    assert!(near(tail[0].rect.right(), line.width));
    // The runs as laid out: the caller's three, in order, with their style indices.
    assert_eq!(l.runs().len(), 3);
    assert_eq!(l.runs()[1].start, from);
    assert_eq!(l.runs()[1].end, to);
    assert_eq!(l.runs()[1].style_index, 1);
    assert!(!l.runs()[1].inline_box);
    assert!(near(l.runs()[1].ascent, m.ascent * 16.0));
}

#[test]
fn glyph_rects_across_lines() {
    let f = fonts();
    // A long range wrapped over several lines: one rectangle per line, the first ending at the
    // line's visible end (no hanging space), the next starting at the line's start.
    let t = "Pchnąć w tę łódź jeża lub ośm skrzyń fig, zażółć gęślą jaźń";
    let from = t.find("łódź").unwrap();
    let to = t.find("gęślą").unwrap() + "gęślą".len();
    let runs = [run(t.len(), f.inter_regular, 16.0, 0)];
    let l = layout_paragraph(&f.fonts, t, &runs, &style(Some(120.0), 0.0));
    assert!(l.lines().len() >= 3);
    let rects = l.glyph_rects(TextRange::new(from, to));
    let touched = l
        .lines()
        .iter()
        .filter(|line| from < line.end && to > line.start)
        .count();
    assert_eq!(rects.len(), touched);
    for (i, r) in rects.iter().enumerate() {
        let line = &l.lines()[r.line];
        if i > 0 {
            assert_eq!(r.line, rects[i - 1].line + 1);
            assert!(near(r.rect.left(), 0.0));
        }
        if i + 1 < rects.len() {
            assert!(near(r.rect.right(), line.width), "{}", &t[line.start..]);
        }
        assert!(r.rect.right() <= line.width + 0.01);
        assert!(r.rect.top() >= line.top - 0.01);
        assert!(r.rect.bottom() <= line.top + line.height + 0.01);
    }
    // Only the space a line hangs at its end: nothing to draw.
    let first = &l.lines()[0];
    assert_eq!(t.as_bytes()[first.next - 1], b' ');
    assert!(
        l.glyph_rects(TextRange::new(first.next - 1, first.next))
            .is_empty()
    );
    // Polish over a mandatory break: the break's character is no piece.
    let broken = "źdźbło\nżółw";
    let r2 = [run(broken.len(), f.inter_regular, 16.0, 0)];
    let bl = layout_paragraph(&f.fonts, broken, &r2, &ParagraphStyle::default());
    let two = bl.glyph_rects(TextRange::new(0, broken.len()));
    assert_eq!(two.len(), 2);
    assert!(near(two[0].rect.right(), bl.lines()[0].width));
    assert!(
        bl.glyph_rects(TextRange::new(b(broken, 6), b(broken, 7)))
            .is_empty()
    ); // the "\n" alone
}

#[test]
fn glyph_rects_tallest_run() {
    let f = fonts();
    // Two sizes on one line: a range over both reaches as far as the larger; one over the small
    // run only keeps the small run's extent, though the line is taller.
    let t = "mały DUŻY mały";
    let (five, nine) = (b(t, 5), b(t, 9));
    let runs = [
        run(five, f.inter_regular, 14.0, 0),
        run(nine - five, f.inter_regular, 28.0, 1),
        run(t.len() - nine, f.inter_regular, 14.0, 2),
    ];
    let l = layout_paragraph(&f.fonts, t, &runs, &ParagraphStyle::default());
    let m = f.fonts.metrics(f.inter_regular);
    let baseline = l.lines()[0].baseline;
    let small = l.glyph_rects(TextRange::new(0, b(t, 4)));
    assert_eq!(small.len(), 1);
    assert!(near(small[0].rect.top(), baseline - m.ascent * 14.0));
    assert!(near(small[0].rect.bottom(), baseline + m.descent * 14.0));
    let both = l.glyph_rects(TextRange::new(0, nine));
    assert_eq!(both.len(), 1);
    assert!(near(both[0].rect.top(), baseline - m.ascent * 28.0));
    assert!(near(both[0].rect.bottom(), baseline + m.descent * 28.0));
}

#[test]
fn glyph_rects_own_fonts_not_fallbacks() {
    let f = fonts();
    // An emoji in an Inter run is drawn from the emoji face, but the shape around it keeps Inter's
    // extent (the run's own font), as the line's metrics do.
    let t = "ok \u{1F680} start";
    let runs = [run(t.len(), f.inter_regular, 16.0, 0)];
    let l = layout_paragraph(&f.fonts, t, &runs, &ParagraphStyle::default());
    assert!(l.glyphs().iter().any(|g| g.face == f.emoji));
    let m = f.fonts.metrics(f.inter_regular);
    let rects = l.glyph_rects(TextRange::new(b(t, 3), b(t, 5)));
    assert_eq!(rects.len(), 1);
    assert!(near(rects[0].rect.height(), (m.ascent + m.descent) * 16.0));
}

#[test]
fn glyph_rects_edges() {
    let f = fonts();
    // Empty text, a collection without fonts: no rectangles, no crash.
    let none = [run(0, f.inter_regular, 16.0, 0)];
    let empty = layout_paragraph(&f.fonts, "", &none, &ParagraphStyle::default());
    assert!(empty.glyph_rects(TextRange::new(0, 10)).is_empty());
    let nothing = FontCollection::new();
    let t = "żółć";
    let r = [run(t.len(), NO_FACE, 16.0, 0)];
    let bare = layout_paragraph(&nothing, t, &r, &ParagraphStyle::default());
    assert!(bare.glyph_rects(TextRange::new(0, b(t, 4))).is_empty()); // no advances: nothing is half a pixel wide
    // (The C++ range starts at -5: a usize cannot, so 0.)
    assert!(bare.glyph_rects(TextRange::new(0, b(t, 2))).is_empty());
}

#[test]
fn box_reserves_room() {
    let f = fonts();
    // "Zadanie \u{FFFC} gotowe": U+FFFC (3 bytes) laid out as a 20 × (12 + 4) box.
    let t = "Zadanie \u{FFFC} gotowe";
    let at = 8;
    let end = at + '\u{FFFC}'.len_utf8();
    let size = inline_box(20.0, 12.0, 4.0);
    let runs = runs_of(t, &[at, end], f.inter_regular, Some(1), size);
    let l = layout_paragraph(&f.fonts, t, &runs, &ParagraphStyle::default());
    assert!(near(l.caret_x(end, D) - l.caret_x(at, D), 20.0));
    for g in l.glyphs() {
        assert_ne!(g.cluster, at); // no glyph for the box
    }
    assert_eq!(l.inline_boxes().len(), 1);
    let bx = &l.inline_boxes()[0];
    assert_eq!(bx.start, at);
    assert_eq!(bx.end, end);
    assert_eq!(bx.line, 0);
    assert_eq!(bx.style_index, 1);
    let baseline = l.lines()[0].baseline;
    assert!(near(bx.bounds.left(), l.caret_x(at, D)));
    assert!(near(bx.bounds.width(), 20.0));
    assert!(near(bx.bounds.top(), baseline - 12.0));
    assert!(near(bx.bounds.bottom(), baseline + 4.0));
    assert!(l.runs()[1].inline_box);
    assert!(near(l.runs()[1].ascent, 12.0));
    // The text around it is where it would be with a 20 px gap.
    let plain = [run(at, f.inter_regular, 16.0, 0)];
    let before =
        layout_paragraph(&f.fonts, &t[..at], &plain, &ParagraphStyle::default()).caret_x(at, D); // with its space
    assert!(near_within(l.caret_x(at, D), before, 0.5));
    let rest = &t[end..];
    let rest_run = [run(rest.len(), f.inter_regular, 16.0, 0)];
    let after =
        layout_paragraph(&f.fonts, rest, &rest_run, &ParagraphStyle::default()).max_content_width();
    assert!(near_within(
        l.max_content_width(),
        before + 20.0 + after,
        0.5
    ));
    // A box around glyph rectangles: the box's own extent.
    let rects = l.glyph_rects(TextRange::new(at, end));
    assert_eq!(rects.len(), 1);
    assert!(near(rects[0].rect.top(), baseline - 12.0));
    assert!(near(rects[0].rect.height(), 16.0));
}

#[test]
fn box_raises_the_line() {
    let f = fonts();
    // A box taller than the text makes its line taller (its ascent and descent count as a
    // font's); a fixed line height stays fixed, the baseline moving to keep the box inside.
    let t = "ą\u{FFFC}ę";
    let cuts = [b(t, 1), b(t, 2)];
    let tall = inline_box(10.0, 40.0, 10.0);
    let runs = runs_of(t, &cuts, f.inter_regular, Some(1), tall);
    let l = layout_paragraph(&f.fonts, t, &runs, &ParagraphStyle::default());
    let line = &l.lines()[0];
    assert!(near(line.ascent, 40.0));
    assert!(near(line.descent, 10.0));
    assert!(line.height >= 50.0);
    let fixed = layout_paragraph(&f.fonts, t, &runs, &style(None, 24.0));
    assert!(near(fixed.lines()[0].height, 24.0));
    // A small box changes nothing of the line.
    let small_runs = runs_of(
        t,
        &cuts,
        f.inter_regular,
        Some(1),
        inline_box(8.0, 6.0, 1.0),
    );
    let plain = [run("ąxę".len(), f.inter_regular, 16.0, 0)];
    let small = layout_paragraph(&f.fonts, t, &small_runs, &ParagraphStyle::default());
    let text = layout_paragraph(&f.fonts, "ąxę", &plain, &ParagraphStyle::default());
    support::assert_fuzzy(small.lines()[0].height, text.lines()[0].height, "height");
    support::assert_fuzzy(
        small.lines()[0].baseline,
        text.lines()[0].baseline,
        "baseline",
    );
}

#[test]
fn box_wraps_as_one_unit() {
    let f = fonts();
    // A page icon as Brulion's renderer writes it: three no-break spaces reserved for the icon, a
    // fourth gluing it to the link's text. At every width the box stays whole, on the line of the
    // word it is glued to.
    let t = "Zobacz też stronę \u{a0}\u{a0}\u{a0}\u{a0}Dom i ogród, potem źródła";
    let at = t.find('\u{a0}').unwrap();
    let box_end = at + 3 * '\u{a0}'.len_utf8();
    let word = t.find("Dom").unwrap();
    let size = inline_box(14.0, 12.0, 2.0);
    let runs = runs_of(t, &[at, box_end], f.inter_regular, Some(1), size);
    let unwrapped = layout_paragraph(&f.fonts, t, &runs, &ParagraphStyle::default());
    // (Down to the widest unbreakable piece: narrower, a word breaks anywhere.)
    let mut moved = 0;
    let mut width = unwrapped.max_content_width() + 10.0;
    while width >= unwrapped.min_content_width() {
        let l = layout_paragraph(&f.fonts, t, &runs, &style(Some(width), 0.0));
        for line in l.lines() {
            assert!(!(line.start > at && line.start < box_end), "width {width}");
            assert!(!(line.end > at && line.end < box_end), "width {width}");
        }
        assert_eq!(l.inline_boxes().len(), 1, "width {width}");
        let box_line = l.inline_boxes()[0].line;
        assert_eq!(l.line_index(word, D), box_line, "width {width}"); // glued to "Dom"
        if box_line > 0 && l.lines()[box_line].start == at {
            moved += 1;
        }
        width -= 3.0;
    }
    assert!(moved > 0); // at some widths the box starts a line of its own
    // The box is part of the widest unbreakable piece ("stronę" ends before it: a space).
    let glued = layout_paragraph(
        &f.fonts,
        &t[at..],
        &[
            boxed(box_end - at, f.inter_regular, size, 0),
            run(t.len() - box_end, f.inter_regular, 16.0, 0),
        ],
        &style(Some(0.0), 0.0),
    )
    .lines()[0]
        .width;
    assert!(unwrapped.min_content_width() >= glued - 0.01);
}

#[test]
fn box_narrower_line_keeps_it_whole() {
    let f = fonts();
    // A line narrower than the box: the box is never split (a word's emergency break goes by
    // graphemes, the box is one).
    let t = "\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}";
    let runs = [boxed(
        t.len(),
        f.inter_regular,
        inline_box(50.0, 10.0, 2.0),
        0,
    )];
    let l = layout_paragraph(&f.fonts, t, &runs, &style(Some(10.0), 0.0));
    assert_eq!(l.lines().len(), 1);
    assert!(near(l.lines()[0].width, 50.0));
    // A box glued to the letters around it (a no-break space between "ż" and "ź"), narrower than
    // all of them: the piece breaks by graphemes, the box one of them — a line of its own.
    let glued = "ż\u{a0}ź";
    let (one, two) = (b(glued, 1), b(glued, 2));
    let g = layout_paragraph(
        &f.fonts,
        glued,
        &runs_of(
            glued,
            &[one, two],
            f.inter_regular,
            Some(1),
            inline_box(30.0, 10.0, 2.0),
        ),
        &style(Some(5.0), 0.0),
    );
    assert_eq!(g.lines().len(), 3);
    assert_eq!(g.lines()[1].start, one);
    assert_eq!(g.lines()[1].end, two);
    assert!(near(g.lines()[1].width, 30.0));
}

#[test]
fn object_replacement_breaks() {
    let f = fonts();
    // U+FFFC breaks like an ideograph (UAX #14 CB: a break before and after), except where the
    // neighbours forbid one (no break before a comma, none after a no-break space).
    let text = "ab\u{FFFC}cd";
    let breaks = line_breaks(text);
    assert_eq!(breaks[b(text, 2)], BreakKind::Allowed);
    assert_eq!(breaks[b(text, 3)], BreakKind::Allowed);
    let text = "ab\u{FFFC},d";
    let comma = line_breaks(text);
    assert_eq!(comma[b(text, 3)], BreakKind::None);
    let text = "ab\u{a0}\u{FFFC}d";
    let glue = line_breaks(text);
    assert_eq!(glue[b(text, 3)], BreakKind::None);
    // So a narrow line puts the object alone on a line.
    let t = "zażółć\u{FFFC}gęślą";
    let (six, seven) = (b(t, 6), b(t, 7));
    let l = layout_paragraph(
        &f.fonts,
        t,
        &runs_of(
            t,
            &[six, seven],
            f.inter_regular,
            Some(1),
            inline_box(16.0, 12.0, 3.0),
        ),
        &style(Some(20.0), 0.0),
    );
    assert!(l.lines().len() >= 3);
    assert!(
        l.lines()
            .iter()
            .any(|line| line.start == six && line.end == seven)
    );
}

#[test]
fn caret_stops() {
    let f = fonts();
    // "ź" written decomposed (z + U+0301) is one grapheme; the box over three no-break spaces is
    // one stop.
    let t = "z\u{0301}a\u{a0}\u{a0}\u{a0}b";
    let o = |u: usize| b(t, u);
    let runs = runs_of(
        t,
        &[o(3), o(6)],
        f.inter_regular,
        Some(1),
        inline_box(18.0, 12.0, 2.0),
    );
    let l = layout_paragraph(&f.fonts, t, &runs, &ParagraphStyle::default());
    assert_eq!(l.next_caret_stop(o(0)), o(2));
    assert_eq!(l.next_caret_stop(o(2)), o(3));
    assert_eq!(l.next_caret_stop(o(3)), o(6)); // over the box
    assert_eq!(l.next_caret_stop(o(4)), o(6)); // from inside it: to its end
    assert_eq!(l.next_caret_stop(o(6)), o(7));
    assert_eq!(l.next_caret_stop(o(7)), o(7));
    assert_eq!(l.previous_caret_stop(o(7)), o(6));
    assert_eq!(l.previous_caret_stop(o(6)), o(3)); // over the box
    assert_eq!(l.previous_caret_stop(o(5)), o(3));
    assert_eq!(l.previous_caret_stop(o(3)), o(2));
    assert_eq!(l.previous_caret_stop(o(2)), o(0));
    assert_eq!(l.previous_caret_stop(o(0)), o(0));
    // (The C++ also asks for the stop before -4: a usize cannot be negative.)
    assert_eq!(l.next_caret_stop(99), o(7));
    // Offsets inside the box are at its start.
    support::assert_fuzzy(l.caret_x(o(4), D), l.caret_x(o(3), D), "inside the box");
    support::assert_fuzzy(l.caret_x(o(5), D), l.caret_x(o(3), D), "inside the box");
    assert!(near(l.caret_x(o(6), D) - l.caret_x(o(3), D), 18.0));
    // Without boxes the stops are the grapheme boundaries. (Every char boundary; the C++ goes
    // through every UTF-16 code unit.)
    let plain = [run(t.len(), f.inter_regular, 16.0, 0)];
    let p = layout_paragraph(&f.fonts, t, &plain, &ParagraphStyle::default());
    for (i, c) in t.char_indices() {
        let next = i + c.len_utf8();
        assert_eq!(p.next_caret_stop(i), next_grapheme_boundary(t, i), "{i}");
        assert_eq!(
            p.previous_caret_stop(next),
            previous_grapheme_boundary(t, next),
            "{next}"
        );
    }
    // A box at the very start and one at the very end; two boxes side by side.
    let two = "\u{FFFC}\u{FFFC}";
    let bl = layout_paragraph(
        &f.fonts,
        two,
        &[
            boxed(3, f.inter_regular, inline_box(10.0, 8.0, 2.0), 0),
            boxed(3, f.inter_regular, inline_box(12.0, 8.0, 2.0), 1),
        ],
        &ParagraphStyle::default(),
    );
    assert_eq!(bl.inline_boxes().len(), 2);
    assert_eq!(bl.next_caret_stop(b(two, 0)), b(two, 1));
    assert_eq!(bl.next_caret_stop(b(two, 1)), b(two, 2));
    assert_eq!(bl.previous_caret_stop(b(two, 2)), b(two, 1));
    assert_eq!(bl.previous_caret_stop(b(two, 1)), b(two, 0));
    assert!(near(bl.caret_x(b(two, 2), D), 22.0));
}

#[test]
fn hit_tests_see_one_cluster() {
    let f = fonts();
    let t = "ćma\u{a0}\u{a0}\u{a0}ślę";
    let (three, six) = (b(t, 3), b(t, 6));
    let runs = runs_of(
        t,
        &[three, six],
        f.inter_regular,
        Some(1),
        inline_box(30.0, 12.0, 2.0),
    );
    let l = layout_paragraph(&f.fonts, t, &runs, &ParagraphStyle::default());
    let x0 = l.caret_x(three, D);
    let y = l.lines()[0].baseline - 4.0;
    // Left half of the box: before it; right half: after it; never inside.
    assert_eq!(l.offset_at(pt(x0 + 2.0, y)).0, three);
    assert_eq!(l.offset_at(pt(x0 + 14.0, y)).0, three);
    assert_eq!(l.offset_at(pt(x0 + 16.0, y)).0, six);
    assert_eq!(l.offset_at(pt(x0 + 29.0, y)).0, six);
    let mut x = 0.0f32;
    while x < l.max_content_width() + 5.0 {
        let o = l.offset_at(pt(x, y)).0;
        assert!(o <= three || o >= six, "x {x} → {o}");
        x += 0.5;
    }
    // A selection over the box covers its width.
    let sel = l.selection_rects(TextRange::new(three, six));
    assert_eq!(sel.len(), 1);
    assert!(near(sel[0].width(), 30.0));
}

#[test]
fn up_down_skip_boxes() {
    let f = fonts();
    // ↑/↓ land on a caret stop: never inside a box on the other line.
    let t = "\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}\u{a0} dół\nżółw";
    let six = b(t, 6);
    let runs = runs_of(
        t,
        &[six],
        f.inter_regular,
        Some(0),
        inline_box(60.0, 12.0, 2.0),
    );
    let l = layout_paragraph(&f.fonts, t, &runs, &ParagraphStyle::default());
    assert_eq!(l.lines().len(), 2);
    let below = t.find("żółw").unwrap();
    // (Every char boundary; the C++ goes through every UTF-16 code unit.)
    for o in (below..=t.len()).filter(|&o| t.is_char_boundary(o)) {
        let up = l.offset_above(o, l.caret_x(o, D));
        assert!(up == Some(0) || up >= Some(six), "{o} → {up:?}");
    }
}

/// The text system's cache keys a layout by its runs' boxes too.
#[test]
fn cache_knows_boxes() {
    let f = fonts();
    let mut system = TextSystem::new(fonts().fonts);
    let t = "Zażółć \u{FFFC} jaźń";
    let cuts = [b(t, 7), b(t, 8)];
    let a = runs_of(
        t,
        &cuts,
        f.inter_regular,
        Some(1),
        inline_box(20.0, 12.0, 3.0),
    );
    let bx = runs_of(
        t,
        &cuts,
        f.inter_regular,
        Some(1),
        inline_box(40.0, 12.0, 3.0),
    );
    let mut c = a.clone();
    c[1].inline_box = None;
    let unwrapped = ParagraphStyle::default();
    let la = system.layout(t, &a, &unwrapped);
    let lb = system.layout(t, &bx, &unwrapped);
    let lc = system.layout(t, &c, &unwrapped);
    assert!(!Arc::ptr_eq(&la, &lb) && !Arc::ptr_eq(&la, &lc) && !Arc::ptr_eq(&lb, &lc));
    assert!(near(lb.max_content_width() - la.max_content_width(), 20.0));
    assert!(lc.inline_boxes().is_empty());
    assert!(Arc::ptr_eq(&system.layout(t, &a, &unwrapped), &la));
    // Another width rewraps the shaped layout with its boxes.
    let narrow = system.layout(t, &bx, &style(Some(60.0), 0.0));
    assert_eq!(narrow.inline_boxes().len(), 1);
    assert!(near(narrow.inline_boxes()[0].bounds.width(), 40.0));
}

#[test]
fn rewrap_keeps_boxes() {
    let f = fonts();
    let t = "Pchnąć w tę \u{FFFC} łódź jeża lub \u{a0}\u{a0}\u{a0}\u{a0}ośm skrzyń fig";
    let first = t.find('\u{FFFC}').unwrap();
    let second = t.find('\u{a0}').unwrap();
    let (object, three_spaces) = ('\u{FFFC}'.len_utf8(), 3 * '\u{a0}'.len_utf8());
    let runs = [
        run(first, f.inter_regular, 16.0, 0),
        boxed(object, f.inter_regular, inline_box(16.0, 12.0, 3.0), 1),
        run(second - first - object, f.inter_regular, 16.0, 2),
        boxed(
            three_spaces,
            f.inter_regular,
            inline_box(14.0, 11.0, 2.0),
            3,
        ),
        run(t.len() - second - three_spaces, f.inter_regular, 16.0, 4),
    ];
    let wide = layout_paragraph(&f.fonts, t, &runs, &ParagraphStyle::default());
    for width in [200.0f32, 140.0, 90.0, 40.0] {
        let fresh = layout_paragraph(&f.fonts, t, &runs, &style(Some(width), 0.0));
        let re = rewrap_paragraph(&f.fonts, &wide, &runs, &style(Some(width), 0.0));
        assert_eq!(re.lines().len(), fresh.lines().len(), "width {width}");
        for (r, fr) in re.lines().iter().zip(fresh.lines()) {
            assert_eq!(r.start, fr.start, "width {width}");
            assert_eq!(r.next, fr.next, "width {width}");
        }
        assert_eq!(re.inline_boxes().len(), 2, "width {width}");
        for i in 0..2 {
            assert_eq!(
                re.inline_boxes()[i].line,
                fresh.inline_boxes()[i].line,
                "width {width}"
            );
            assert_eq!(
                re.inline_boxes()[i].bounds,
                fresh.inline_boxes()[i].bounds,
                "width {width}"
            );
        }
    }
}

#[test]
fn malformed_boxes() {
    let f = fonts();
    // Sizes that are not numbers or negative count as 0; an empty box run is skipped; a box past
    // the text is clipped; a box over all of the text is the whole line.
    let (nan, inf) = (f32::NAN, f32::INFINITY);
    let t = "ab\u{FFFC}cd";
    let (two, three, four) = (b(t, 2), b(t, 3), b(t, 4));
    for bad in [
        inline_box(nan, nan, nan),
        inline_box(-5.0, -1.0, -2.0),
        inline_box(inf, inf, inf),
    ] {
        let l = layout_paragraph(
            &f.fonts,
            t,
            &runs_of(t, &[two, three], f.inter_regular, Some(1), bad),
            &ParagraphStyle::default(),
        );
        assert_eq!(l.inline_boxes().len(), 1, "{bad:?}");
        support::assert_fuzzy(l.caret_x(three, D), l.caret_x(two, D), "after the box");
        assert!(
            l.size().width.is_finite() && l.size().height.is_finite(),
            "{bad:?}"
        );
    }
    let empty = layout_paragraph(
        &f.fonts,
        t,
        &[
            run(two, f.inter_regular, 16.0, 0),
            boxed(0, f.inter_regular, inline_box(10.0, 5.0, 5.0), 0),
            run(t.len() - two, f.inter_regular, 16.0, 0),
        ],
        &ParagraphStyle::default(),
    );
    assert!(empty.inline_boxes().is_empty());
    let past = layout_paragraph(
        &f.fonts,
        t,
        &[
            run(four, f.inter_regular, 16.0, 0),
            boxed(10, f.inter_regular, inline_box(10.0, 5.0, 5.0), 0),
        ],
        &ParagraphStyle::default(),
    );
    assert_eq!(past.inline_boxes().len(), 1);
    assert_eq!(past.inline_boxes()[0].end, t.len());
    assert_eq!(past.next_caret_stop(four), t.len());
    let all = layout_paragraph(
        &f.fonts,
        t,
        &[boxed(
            t.len(),
            f.inter_regular,
            inline_box(33.0, 9.0, 3.0),
            0,
        )],
        &style(Some(1.0), 0.0),
    );
    assert_eq!(all.lines().len(), 1);
    assert!(near(all.size().width, 33.0));
    assert!(all.glyphs().is_empty());
    // Without fonts at all.
    let nothing = FontCollection::new();
    let bare = layout_paragraph(
        &nothing,
        t,
        &runs_of(
            t,
            &[two, three],
            NO_FACE,
            Some(1),
            inline_box(10.0, 5.0, 5.0),
        ),
        &ParagraphStyle::default(),
    );
    assert_eq!(bare.inline_boxes().len(), 1);
    assert!(near(bare.caret_x(three, D) - bare.caret_x(two, D), 10.0));
}
