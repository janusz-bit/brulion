//! tst_atrament_text_layout ported: Atrament's paragraph layout — shaping, itemization with
//! fallback, wrapping, line metrics and the editing queries (carets, hit tests, selections, ↑/↓).
//!
//! The rows keep the C++ test's UTF-16 offsets, turned into byte offsets by `b()` (docs/RUST.md
//! R5); runs' lengths are bytes. Loops over every code unit loop over char boundaries. Left out:
//! the lone surrogates of `malformed` (a `&str` cannot hold one), negative offsets and run lengths
//! (a `usize` cannot be one), and the parts that ask the text system's cache (`TextSystem` not
//! ported yet).

mod support;

use std::sync::Arc;

use std::time::Instant;

use atrament_base::{Rect, Size, TextRange, pt};
use atrament_text::*;
use support::{BundledFonts, assert_fuzzy, b};

const POLISH: &str = "Zażółć gęślą jaźń";
const D: CaretAffinity = CaretAffinity::Downstream;
const U: CaretAffinity = CaretAffinity::Upstream;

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

/// C++ `ParagraphStyle{width, 0}`.
fn wrapped(width: Option<f32>) -> ParagraphStyle {
    ParagraphStyle {
        wrap_width: width,
        ..ParagraphStyle::default()
    }
}

fn layout_sized(f: &BundledFonts, text: &str, width: Option<f32>, size: f32) -> TextLayout {
    let runs = [run(text.len(), f.inter_regular, size, 0)];
    layout_paragraph(&f.fonts, text, &runs, &wrapped(width))
}

fn layout(f: &BundledFonts, text: &str, width: Option<f32>) -> TextLayout {
    layout_sized(f, text, width, 16.0)
}

fn width_of(f: &BundledFonts, text: &str) -> f32 {
    layout(f, text, None).max_content_width()
}

fn line_text<'a>(l: &'a TextLayout, line: &TextLine) -> &'a str {
    &l.text()[line.start..line.next]
}

fn line_texts(l: &TextLayout) -> Vec<&str> {
    l.lines().iter().map(|line| line_text(l, line)).collect()
}

/// `from` moved on by `units` UTF-16 code units of `text`.
fn adv(text: &str, from: usize, units: usize) -> usize {
    from + b(&text[from..], units)
}

/// The character at a byte offset.
fn char_at(text: &str, offset: usize) -> char {
    text[offset..].chars().next().unwrap_or('\0')
}

/// Invariants every layout keeps.
#[track_caller]
fn check_layout(l: &TextLayout) {
    let lines = l.lines();
    assert!(!lines.is_empty());
    assert_eq!(lines[0].start, 0);
    let mut top = 0.0f32;
    let mut glyphs = 0u32;
    for (i, line) in lines.iter().enumerate() {
        assert!(line.start <= line.end, "line {i}: {line:?}");
        assert!(line.end <= line.next, "line {i}: {line:?}");
        if i + 1 < lines.len() {
            assert_eq!(lines[i + 1].start, line.next, "line {i}");
        } else {
            assert_eq!(line.next, l.len(), "line {i}");
        }
        assert_fuzzy(line.top, top, &format!("line {i}'s top"));
        top += line.height;
        assert!(line.baseline >= line.top - 1e-3, "line {i}: {line:?}");
        assert_eq!(line.first_glyph, glyphs, "line {i}");
        glyphs += line.glyph_count;
        assert!(is_grapheme_boundary(l.text(), line.start), "line {i}");
        assert!(is_grapheme_boundary(l.text(), line.end), "line {i}");
        for g in line.first_glyph..line.first_glyph + line.glyph_count {
            let glyph = &l.glyphs()[g as usize];
            assert!(
                glyph.cluster >= line.start && glyph.cluster < line.next.max(line.start + 1),
                "line {i}, glyph {g}: {glyph:?}"
            );
        }
    }
    assert_eq!(glyphs as usize, l.glyphs().len());
    assert_fuzzy(l.size().height, top, "height");
    let all: String = lines.iter().map(|line| line_text(l, line)).collect();
    assert_eq!(all, l.text());
}

#[track_caller]
fn compare_layouts(a: &TextLayout, b: &TextLayout) {
    assert_eq!(a.lines().len(), b.lines().len());
    for (i, (x, y)) in a.lines().iter().zip(b.lines()).enumerate() {
        assert_eq!(x.start, y.start, "line {i}");
        assert_eq!(x.end, y.end, "line {i}");
        assert_eq!(x.next, y.next, "line {i}");
        assert_fuzzy(x.top, y.top, &format!("line {i}'s top"));
        assert_fuzzy(x.height, y.height, &format!("line {i}'s height"));
        assert_fuzzy(x.baseline, y.baseline, &format!("line {i}'s baseline"));
        assert_fuzzy(x.width, y.width, &format!("line {i}'s width"));
        assert_fuzzy(x.x, y.x, &format!("line {i}'s x"));
        assert_eq!(x.first_glyph, y.first_glyph, "line {i}");
        assert_eq!(x.glyph_count, y.glyph_count, "line {i}");
    }
    assert_eq!(a.glyphs().len(), b.glyphs().len());
    for (i, (x, y)) in a.glyphs().iter().zip(b.glyphs()).enumerate() {
        assert_eq!(x.glyph, y.glyph, "glyph {i}");
        assert_eq!(x.face, y.face, "glyph {i}");
        assert_eq!(x.cluster, y.cluster, "glyph {i}");
        assert!(
            (x.position.x - y.position.x).abs() < 1e-3,
            "glyph {i}: {x:?} {y:?}"
        );
        assert!(
            (x.position.y - y.position.y).abs() < 1e-3,
            "glyph {i}: {x:?} {y:?}"
        );
    }
    assert_eq!(a.size(), b.size());
    assert_fuzzy(a.min_content_width(), b.min_content_width(), "min-content");
    assert_fuzzy(a.max_content_width(), b.max_content_width(), "max-content");
}

fn polish_paragraph(i: usize) -> String {
    const WORDS: [&str; 18] = [
        "zażółć",
        "gęślą",
        "jaźń",
        "Źdźbło",
        "pięćdziesiąt",
        "chrząszcz",
        "brzmi",
        "w",
        "trzcinie",
        "Łódź",
        "żółwiątko",
        "ćma",
        "mówią,",
        "że",
        "ŚWIĘTOKRZYSKIE",
        "ńaś",
        "Gżegżółka.",
        "ósmy",
    ];
    let mut out = String::new();
    let mut k = 0;
    // (200 UTF-16 code units, as the C++ QString's size.)
    while out.encode_utf16().count() < 200 {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(WORDS[(i * 7 + k * 5) % WORDS.len()]);
        k += 1;
    }
    out
}

#[test]
fn init_test_case() {
    assert!(BundledFonts::new().all_loaded());
}

#[test]
fn shaping_polish() {
    let f = fonts();
    let text = "Zażółć";
    let l = layout(&f, text, None);
    check_layout(&l);
    assert_eq!(l.glyphs().len(), 6);
    for (i, g) in l.glyphs().iter().enumerate() {
        assert_eq!(g.cluster, b(text, i));
        assert_eq!(g.face, f.inter_regular);
        assert_ne!(g.glyph, 0); // no .notdef
        assert_fuzzy(g.font_size, 16.0, "font size");
    }
    assert_eq!(l.lines().len(), 1);
    let line = &l.lines()[0];
    assert_fuzzy(line.ascent, 1984.0 / 2048.0 * 16.0, "ascent");
    assert_fuzzy(line.descent, 494.0 / 2048.0 * 16.0, "descent");
    assert_fuzzy(line.baseline, line.ascent, "baseline");
    assert_fuzzy(line.height, line.ascent + line.descent, "height");
    // Glyphs sit on the baseline, left to right.
    for w in l.glyphs().windows(2) {
        assert!(w[1].position.x > w[0].position.x);
    }
    for g in l.glyphs() {
        assert_fuzzy(g.position.y, line.baseline, "glyph y");
    }
    assert_fuzzy(l.glyphs()[0].position.x, 0.0, "first glyph x");
    assert!(l.size().width > 30.0 && l.size().width < 70.0);
}

#[test]
fn decomposed_composes() {
    let f = fonts();
    let composed = layout(&f, "ą", None);
    let decomposed = layout(&f, "a\u{0328}", None);
    assert_eq!(composed.glyphs().len(), 1);
    assert_eq!(decomposed.glyphs().len(), 1); // HarfBuzz composes it for Inter
    assert_eq!(decomposed.glyphs()[0].glyph, composed.glyphs()[0].glyph);
    assert_eq!(decomposed.glyphs()[0].cluster, 0);
    assert_fuzzy(decomposed.size().width, composed.size().width, "width");
    // The caret inside the cluster stays at its start; after it, at its end.
    let t = "a\u{0328}";
    assert_fuzzy(decomposed.caret_x(b(t, 1), D), 0.0, "inside");
    assert_fuzzy(
        decomposed.caret_x(b(t, 2), D),
        decomposed.size().width,
        "after",
    );
}

#[test]
fn kerning() {
    let f = fonts();
    let av = width_of(&f, "AV");
    let a = width_of(&f, "A");
    let v = width_of(&f, "V");
    assert!(av < a + v - 0.5, "{av} vs {}", a + v);
    // Kerning across a run boundary of the same face: the runs shape apart.
    let split = [
        run(1, f.inter_regular, 16.0, 0),
        run(1, f.inter_regular, 16.0, 0),
    ];
    let apart = layout_paragraph(&f.fonts, "AV", &split, &ParagraphStyle::default());
    assert_fuzzy(apart.size().width, a + v, "apart");
}

#[test]
fn features() {
    let f = fonts();
    let text = "AV 10";
    let mut r = run(text.len(), f.inter_regular, 16.0, 0);
    let shaped = |r: &FontRun| {
        layout_paragraph(
            &f.fonts,
            text,
            std::slice::from_ref(r),
            &ParagraphStyle::default(),
        )
    };
    let kerned = shaped(&r).size().width;
    r.features = "-kern".into();
    let unkerned = shaped(&r).size().width;
    assert!(unkerned > kerned + 0.5);
    r.features = "kern=0, tnum".into();
    let tnum = shaped(&r);
    assert!(tnum.size().width >= kerned); // kern=0 parsed
    r.features = "garbage!!, ąę, =".into();
    let garbage = shaped(&r).size().width;
    assert_fuzzy(garbage, kerned, "garbage");
    r.language = "pl".into();
    assert_eq!(shaped(&r).glyphs().len(), 5);
}

#[test]
fn fallback_runs() {
    let f = fonts();
    let text = "Hej 👍🏽 ⨆ ż";
    let l = layout(&f, text, None);
    check_layout(&l);
    for g in l.glyphs() {
        let c = char_at(l.text(), g.cluster);
        if ('\u{1F400}'..='\u{1F7FF}').contains(&c) {
            // the emoji and its modifier (the C++ tells them by their high surrogate, 0xD83D),
            // from the emoji face
            assert_eq!(g.face, f.emoji, "{c}");
        } else if c == '\u{2A06}' {
            assert_eq!(g.face, f.math, "{c}");
        } else {
            assert_eq!(g.face, f.inter_regular, "{c}");
        }
        assert_ne!(g.glyph, 0, "{c}");
    }
    // A fallback never makes the line taller: Inter's metrics.
    assert_fuzzy(
        l.lines()[0].height,
        (1984.0 + 494.0) / 2048.0 * 16.0,
        "height",
    );
    // A whole ZWJ sequence goes to the face of its first character (🧑 ZWJ 💻).
    let t = "a🧑\u{200D}💻b";
    let zwj = layout(&f, t, None);
    assert_eq!(zwj.glyphs().len(), 4); // a, 🧑, 💻 (the ZWJ hidden or merged), b
    for g in zwj.glyphs() {
        let expected = if g.cluster >= b(t, 1) && g.cluster < b(t, 6) {
            f.emoji
        } else {
            f.inter_regular
        };
        assert_eq!(g.face, expected, "{g:?}");
    }
    // Nobody has 👨: it stays in the run's face (.notdef), with its sequence.
    let family = layout(&f, "👨\u{200D}👩", None);
    for g in family.glyphs() {
        assert_eq!(g.face, f.inter_regular);
    }
}

#[test]
fn ligature_carets() {
    let f = fonts();
    // JetBrains Mono's "->" ligature (calt): carets inside it are spread over its advance.
    let text = "a->b";
    let r = [run(text.len(), f.mono_regular, 16.0, 0)];
    let l = layout_paragraph(&f.fonts, text, &r, &ParagraphStyle::default());
    check_layout(&l);
    for i in 1..=text.len() {
        assert!(l.caret_x(i, D) > l.caret_x(i - 1, D), "offset {i}");
    }
    // A monospaced font: every character as wide.
    let cell = l.caret_x(1, D);
    for i in 1..=text.len() {
        assert!(
            (l.caret_x(i, D) - cell * i as f32).abs() < 0.01,
            "offset {i}"
        );
    }
}

#[test]
fn wrap_polish() {
    let f = fonts();
    let all = width_of(&f, POLISH);
    let two = width_of(&f, "Zażółć gęślą");
    let one = width_of(&f, "Zażółć");
    let rows: &[(&str, f32, &[&str])] = &[
        ("unlimited", 1000.0, &[POLISH]),
        ("exactly", all, &[POLISH]),
        ("a bit less", all - 0.1, &["Zażółć gęślą ", "jaźń"]),
        ("two words", two + 1.0, &["Zażółć gęślą ", "jaźń"]),
        ("one word", one + 1.0, &["Zażółć ", "gęślą ", "jaźń"]),
        (
            "narrower than a word",
            one - 1.0,
            &["Zażół", "ć ", "gęślą ", "jaźń"],
        ),
    ];
    for &(name, width, lines) in rows {
        let l = layout(&f, POLISH, Some(width));
        check_layout(&l);
        assert_eq!(line_texts(&l), lines, "{name}");
        assert_eq!(l.wrap_width(), Some(width), "{name}");
        for line in l.lines() {
            assert!(
                line.width <= width + 1e-3,
                "{name}: {} > {width}",
                line.width
            );
            assert_ne!(char_at(l.text(), line.start), ' ', "{name}");
            assert_eq!(line.end, line.next, "{name}"); // soft wraps: the spaces hang on the line
        }
        assert!(l.size().width <= width + 1e-3, "{name}");
        // Glyphs of a line start at its left edge.
        for line in l.lines() {
            assert_fuzzy(l.glyphs()[line.first_glyph as usize].position.x, 0.0, name);
        }
    }
}

#[test]
fn wrap_long_word() {
    let f = fonts();
    let word = "Konstantynopolitańczykówna\u{0328}ę"; // with a decomposed ą near the end
    let l = layout(&f, &format!("Ala {word} ma"), Some(60.0));
    check_layout(&l);
    assert!(l.lines().len() >= 4);
    assert_eq!(line_text(&l, &l.lines()[0]), "Ala ");
    for line in l.lines() {
        assert!(line.width <= 60.0 + 1e-3);
        assert!(line.end > line.start);
    }
    // The combining ogonek never starts a line.
    for line in l.lines() {
        assert_ne!(char_at(l.text(), line.start), '\u{0328}');
    }
    assert!(line_text(&l, l.lines().last().unwrap()).ends_with(" ma")); // the word's tail fits with "ma"
    // min-content is the whole word: the widest unbreakable piece.
    assert_fuzzy(l.min_content_width(), width_of(&f, word), "min-content");
}

#[test]
fn wrap_narrower_than_a_grapheme() {
    let f = fonts();
    let l = layout(&f, "ab c👍", Some(1.0));
    check_layout(&l);
    assert_eq!(line_texts(&l), ["a", "b ", "c", "👍"]);
    let zero = layout(&f, "ab", Some(0.0));
    assert_eq!(line_texts(&zero), ["a", "b"]);
    let negative = layout(&f, "ab", Some(-5.0));
    assert_eq!(line_texts(&negative), ["a", "b"]);
    assert_eq!(negative.wrap_width(), Some(0.0));
    let nan = layout(&f, "a b", Some(f32::NAN));
    assert_eq!(nan.lines().len(), 1);
    assert!(nan.wrap_width().is_none());
}

#[test]
fn mandatory_breaks() {
    let f = fonts();
    // (U+2028, a line separator, between "d" and "e": the C++ source has it as a character.)
    let text = "ab\nc\r\nd\u{2028}e";
    let l = layout(&f, text, Some(1000.0));
    check_layout(&l);
    let lines = l.lines();
    assert_eq!(lines.len(), 4);
    let ends = |i: usize| [lines[i].start, lines[i].end, lines[i].next];
    let bs = |us: [usize; 3]| us.map(|u| b(text, u));
    assert_eq!(ends(0), bs([0, 2, 3]));
    assert_eq!(ends(1), bs([3, 4, 6]));
    assert_eq!(ends(2), bs([6, 7, 8]));
    assert_eq!(ends(3), bs([8, 9, 9]));
    // The break characters draw nothing.
    for g in l.glyphs() {
        let c = char_at(l.text(), g.cluster);
        assert!(c != '\n' && c != '\r' && c != '\u{2028}', "{g:?}");
    }
    assert_eq!(l.glyphs().len(), 5);
    assert_fuzzy(lines[0].width, width_of(&f, "ab"), "width");
    // A mandatory break also ends a line that would fit more.
    let unwrapped = layout(&f, "a\nb", None);
    assert_eq!(unwrapped.lines().len(), 2);
    assert_fuzzy(
        unwrapped.max_content_width(),
        width_of(&f, "a").max(width_of(&f, "b")),
        "max-content",
    );
    // Spaces before a break hang too.
    let spaces = layout(&f, "ab   \ncd", None);
    assert_fuzzy(spaces.lines()[0].width, width_of(&f, "ab"), "width");
    assert_eq!(spaces.lines()[0].end, 5);
}

#[test]
fn trailing_newline() {
    let f = fonts();
    let l = layout(&f, "abc\n", None);
    check_layout(&l);
    assert_eq!(l.lines().len(), 2);
    let last = &l.lines()[1];
    assert_eq!(last.start, 4);
    assert_eq!(last.end, 4);
    assert_eq!(last.next, 4);
    assert_fuzzy(last.height, l.lines()[0].height, "height");
    assert_fuzzy(last.top, l.lines()[0].height, "top");
    assert_eq!(last.glyph_count, 0);
    assert_eq!(l.line_index(4, D), 1);
    assert_eq!(l.line_index(3, D), 0);
    assert_fuzzy(l.caret_rect(4, D).top(), last.top, "caret top");
    assert_fuzzy(l.caret_x(4, D), 0.0, "caret x");
    assert_eq!(l.offset_at(pt(100.0, last.top + 2.0)).0, 4);
    let two = layout(&f, "\n", None);
    check_layout(&two);
    assert_eq!(two.lines().len(), 2);
    assert!(two.lines()[0].height > 0.0);
    assert_fuzzy(two.size().width, 0.0, "width");
    let crlf = layout(&f, "x\r\n", None);
    assert_eq!(crlf.lines().len(), 2);
    assert_eq!(crlf.lines()[0].end, 1);
    assert_eq!(crlf.lines()[0].next, 3);
}

#[test]
fn content_widths() {
    let f = fonts();
    let l = layout(&f, POLISH, None);
    let widest = POLISH
        .split(' ')
        .map(|word| width_of(&f, word))
        .fold(0.0f32, f32::max);
    assert_fuzzy(l.min_content_width(), widest, "min-content");
    assert_fuzzy(l.max_content_width(), l.size().width, "max-content");
    assert_fuzzy(l.max_content_width(), width_of(&f, POLISH), "max-content");
    // At its min-content width it wraps at every space, never inside a word.
    let narrow = layout(&f, POLISH, Some(l.min_content_width()));
    assert_eq!(line_texts(&narrow), ["Zażółć ", "gęślą ", "jaźń"]);
    assert_fuzzy(
        narrow.min_content_width(),
        l.min_content_width(),
        "min-content",
    );
    // At its max-content width it does not wrap.
    assert_eq!(
        layout(&f, POLISH, Some(l.max_content_width()))
            .lines()
            .len(),
        1
    );
    // Trailing spaces count for neither.
    assert_fuzzy(
        layout(&f, "ab   ", None).max_content_width(),
        width_of(&f, "ab"),
        "max-content",
    );
    assert_fuzzy(
        layout(&f, "ab   ", None).min_content_width(),
        width_of(&f, "ab"),
        "min-content",
    );
    // Lines between mandatory breaks: the widest.
    assert_fuzzy(
        layout(&f, "ab\nabcd\nabc", None).max_content_width(),
        width_of(&f, "abcd"),
        "max-content",
    );
}

#[test]
fn carets() {
    let f = fonts();
    let l = layout(&f, "Zażółć gęślą jaźń 👍🏽 e\u{0301} 🇵🇱 koniec", Some(90.0));
    check_layout(&l);
    assert!(l.lines().len() > 2);
    let text = l.text();
    for (li, line) in l.lines().iter().enumerate() {
        let mut previous = -1.0f32;
        // (Every char boundary; the C++ goes through every UTF-16 code unit.)
        for o in (line.start..=line.end).filter(|&o| text.is_char_boundary(o)) {
            let affinity = if o == line.end { U } else { D };
            let x = l.caret_x(o, affinity);
            assert!(x >= previous, "line {li} offset {o}");
            previous = x;
            let r = l.caret_rect(o, affinity);
            assert_fuzzy(r.width(), 0.0, "caret width");
            assert_fuzzy(r.left(), x, "caret left");
            assert_fuzzy(r.top(), line.top, "caret top");
            assert_fuzzy(r.height(), line.height, "caret height");
        }
        assert_fuzzy(l.caret_x(line.start, D), 0.0, "line start");
    }
    // Inside a character's bytes (the C++: a surrogate pair) or a cluster: the cluster's start.
    // "a👍🏽b": 👍 at bytes 1..5, 🏽 at 5..9, b at 9.
    let emoji = layout(&f, "a👍🏽b", None);
    assert_fuzzy(emoji.caret_x(2, D), emoji.caret_x(1, D), "inside 👍");
    assert_fuzzy(
        emoji.caret_x(5, D),
        emoji.caret_x(1, D),
        "between 👍 and 🏽",
    );
    assert_fuzzy(emoji.caret_x(7, D), emoji.caret_x(1, D), "inside 🏽");
    assert!(emoji.caret_x(9, D) > emoji.caret_x(1, D));
    // Out of range: clamped. (The C++ row at -3 is left out: a usize cannot be negative.)
    assert_fuzzy(emoji.caret_x(1000, D), emoji.size().width, "past the end");
}

#[test]
fn hit_tests_round_trip() {
    let f = fonts();
    let rows: &[(&str, &str, Option<f32>)] = &[
        ("Polish wrapped", POLISH, Some(60.0)),
        (
            "mixed",
            "Zażółć gęślą jaźń 👍🏽 e\u{0301} 🇵🇱 ⨆ koniec, ĄĆĘŁŃÓŚŹŻ.",
            Some(90.0),
        ),
        ("mandatory", "raz\ndwa\r\n\ntrzy cztery pięć", Some(50.0)),
        ("unwrapped", POLISH, None),
        ("long word", "Konstantynopolitańczykówna", Some(40.0)),
    ];
    for &(name, text, width) in rows {
        let l = layout(&f, text, width);
        check_layout(&l);
        let t = l.text();
        let mut i = 0;
        loop {
            for affinity in [D, U] {
                let r = l.caret_rect(i, affinity);
                let (hit, got) = l.offset_at(r.center());
                assert_eq!(hit, i, "{name}: offset {i} → {hit}");
                assert_eq!(
                    l.line_index(hit, got),
                    l.line_index(i, affinity),
                    "{name}: offset {i}"
                );
            }
            if i == t.len() {
                break;
            }
            i = next_grapheme_boundary(t, i);
        }
    }
}

#[test]
fn hit_tests_outside() {
    let f = fonts();
    let l = layout(&f, POLISH, Some(60.0));
    let lines = l.lines();
    assert_eq!(l.offset_at(pt(-10.0, -10.0)).0, 0);
    assert_eq!(l.offset_at(pt(1000.0, -10.0)).0, lines[0].end);
    assert_eq!(
        l.offset_at(pt(-10.0, 1000.0)).0,
        lines.last().unwrap().start
    );
    assert_eq!(l.offset_at(pt(1000.0, 1000.0)).0, l.len());
    let (offset, affinity) = l.offset_at(pt(1000.0, lines[0].top + 1.0));
    assert_eq!(offset, lines[0].end);
    assert_eq!(affinity, U);
    let (offset, affinity) = l.offset_at(pt(-5.0, lines[1].top + 1.0));
    assert_eq!(offset, lines[1].start);
    assert_eq!(affinity, D);
    // Between two characters: the nearer boundary.
    let x1 = l.caret_x(1, D);
    let x2 = l.caret_x(2, D);
    assert_eq!(l.offset_at(pt(x1 + (x2 - x1) * 0.4, 1.0)).0, 1);
    assert_eq!(l.offset_at(pt(x1 + (x2 - x1) * 0.6, 1.0)).0, 2);
}

#[test]
fn selection() {
    let f = fonts();
    let l = layout(&f, POLISH, Some(60.0));
    let lines = l.lines();
    assert_eq!(lines.len(), 3);
    // Within one line.
    let (from, to) = (b(POLISH, 1), b(POLISH, 4));
    let rects = l.selection_rects(TextRange::new(from, to));
    assert_eq!(rects.len(), 1);
    assert_fuzzy(rects[0].left(), l.caret_x(from, D), "left");
    assert_fuzzy(rects[0].right(), l.caret_x(to, D), "right");
    assert_fuzzy(rects[0].top(), lines[0].top, "top");
    assert_fuzzy(rects[0].height(), lines[0].height, "height");
    // Reversed ranges are the same.
    assert_eq!(l.selection_rects(TextRange::new(to, from)), rects);
    // Everything: one rectangle per line, over its hanging spaces.
    let rects = l.selection_rects(TextRange::new(0, l.len()));
    assert_eq!(rects.len(), lines.len());
    for (i, (rect, line)) in rects.iter().zip(lines).enumerate() {
        assert_fuzzy(rect.left(), 0.0, "left");
        assert_fuzzy(rect.top(), line.top, "top");
        assert_fuzzy(rect.height(), line.height, "height");
        if i + 1 < lines.len() {
            assert!(rect.right() > line.width, "line {i}"); // the hanging space
        } else {
            assert_fuzzy(rect.right(), line.width, "right");
        }
    }
    // Ending exactly at a wrap point: the next line is untouched.
    assert_eq!(
        l.selection_rects(TextRange::new(0, lines[1].start)).len(),
        1
    );
    // Starting at a wrap point: only the next line.
    let rects = l.selection_rects(TextRange::new(
        lines[1].start,
        adv(POLISH, lines[1].start, 2),
    ));
    assert_eq!(rects.len(), 1);
    assert_fuzzy(rects[0].top(), lines[1].top, "top");
    // Empty and out of range. (The C++ starts at -100: a usize cannot, so 0.)
    let three = b(POLISH, 3);
    assert!(l.selection_rects(TextRange::new(three, three)).is_empty());
    assert_eq!(l.selection_rects(TextRange::new(0, 100)).len(), lines.len());
}

#[test]
fn selection_across_breaks() {
    let f = fonts();
    let l = layout(&f, "ab\n\ncd", None);
    let lines = l.lines();
    assert_eq!(lines.len(), 3);
    let space = width_of(&f, "a b") - width_of(&f, "ab");
    let rects = l.selection_rects(TextRange::new(1, 6));
    assert_eq!(rects.len(), 3);
    assert_fuzzy(rects[0].left(), l.caret_x(1, D), "left");
    assert!((rects[0].right() - (lines[0].width + space)).abs() < 0.5); // the break: a space
    assert_fuzzy(rects[1].left(), 0.0, "left"); // the empty line: just its break
    assert!((rects[1].right() - space).abs() < 0.5);
    assert_fuzzy(rects[2].right(), lines[2].width, "right");
    // Only the line break selected.
    let newline = l.selection_rects(TextRange::new(2, 3));
    assert_eq!(newline.len(), 1);
    assert_fuzzy(newline[0].left(), lines[0].width, "left");
    assert!(newline[0].width() > 0.0);
}

#[test]
fn up_down() {
    let f = fonts();
    let l = layout(&f, POLISH, Some(60.0));
    let lines = l.lines();
    let three = b(POLISH, 3);
    assert_eq!(l.offset_above(three, l.caret_x(three, D)), None);
    assert_eq!(
        l.offset_below(adv(POLISH, lines.last().unwrap().start, 1), 0.0),
        None
    );
    assert_eq!(l.offset_below(0, 0.0), Some(lines[1].start));
    assert_eq!(l.offset_above(lines[1].start, 0.0), Some(0));
    // The nearest boundary at the same x on the next line.
    let o1 = adv(POLISH, lines[1].start, 2);
    let x = l.caret_x(o1, D);
    assert_eq!(
        l.offset_below(o1, x),
        Some(l.offset_at(pt(x, lines[2].top + 1.0)).0)
    );
    let o2 = adv(POLISH, lines[2].start, 2);
    assert_eq!(
        l.offset_above(o2, l.caret_x(o2, D)),
        Some(l.offset_at(pt(l.caret_x(o2, D), lines[1].top + 1.0)).0)
    );
    // Far right: the last position before the wrap (the caret stays on that line).
    let below = l.offset_below(0, 1000.0).expect("a line below");
    assert!(below < lines[1].next);
    assert_eq!(l.line_index(below, D), 1);
    let bottom = l.offset_below(lines[1].start, 1000.0);
    assert_eq!(bottom, Some(l.len())); // the last line has no wrap at its end
    assert_eq!(l.offset_above(l.len(), 1000.0), Some(below));
}

#[test]
fn affinity_at_wrap() {
    let f = fonts();
    let l = layout(&f, POLISH, Some(60.0));
    let wrap = l.lines()[1].start;
    assert_eq!(l.line_index(wrap, D), 1);
    assert_eq!(l.line_index(wrap, U), 0);
    assert_fuzzy(l.caret_x(wrap, D), 0.0, "downstream");
    assert!(l.caret_x(wrap, U) > l.lines()[0].width); // after the hanging space
    assert_fuzzy(
        l.caret_rect(wrap, U).top(),
        l.lines()[0].top,
        "upstream top",
    );
    assert_fuzzy(
        l.caret_rect(wrap, D).top(),
        l.lines()[1].top,
        "downstream top",
    );
    // Not at a wrap point: the affinity changes nothing.
    assert_eq!(l.line_index(b(POLISH, 3), U), 0);
    assert_eq!(l.line_index(0, U), 0);
    // After a mandatory break: always the next line.
    let hard = layout(&f, "ab\ncd", None);
    assert_eq!(hard.line_index(3, U), 1);
    assert_eq!(hard.line_index(2, U), 0);
    assert_eq!(hard.line_index(2, D), 0);
}

#[test]
fn rewrap_matches() {
    let f = fonts();
    let rows: Vec<(&str, String, Option<f32>, Option<f32>)> = vec![
        ("Polish", POLISH.into(), Some(1000.0), Some(60.0)),
        ("narrow to wide", POLISH.into(), Some(20.0), Some(100.0)),
        (
            "mixed",
            "Zażółć 👍🏽 ⨆ gęślą\njaźń\n".into(),
            Some(80.0),
            Some(30.0),
        ),
        ("unwrapped", polish_paragraph(3), None, Some(150.0)),
        ("to unwrapped", polish_paragraph(5), Some(150.0), None),
        ("empty", String::new(), Some(10.0), Some(20.0)),
    ];
    for (name, text, first, second) in rows {
        // The first run over half the text's UTF-16 code units, the second (longer than the
        // rest: clipped) over the rest.
        let half = b(&text, text.encode_utf16().count() / 2);
        let runs = [
            run(half, f.inter_regular, 16.0, 1),
            run(text.len(), f.literata_italic, 20.0, 2),
        ];
        let a = layout_paragraph(&f.fonts, &text, &runs, &wrapped(first));
        let rewrapped = rewrap_paragraph(&f.fonts, &a, &runs, &wrapped(second));
        let direct = layout_paragraph(&f.fonts, &text, &runs, &wrapped(second));
        eprintln!("row {name}"); // (names the row in a failure's output)
        check_layout(&rewrapped);
        compare_layouts(&rewrapped, &direct);
        // Back again.
        compare_layouts(
            &rewrap_paragraph(&f.fonts, &rewrapped, &runs, &wrapped(first)),
            &a,
        );
        // A default-constructed layout is shaped from scratch.
        compare_layouts(
            &rewrap_paragraph(&f.fonts, &TextLayout::default(), &runs, &wrapped(second)),
            &layout_paragraph(&f.fonts, "", &runs, &wrapped(second)),
        );
    }
}

/// Lines aligned in the paragraph's box: everything the layout gives moves with its line.
#[test]
fn aligned() {
    let f = fonts();
    let rows: &[(&str, TextAlign, Option<f32>, Option<f32>)] = &[
        ("right, wrapped", TextAlign::Right, Some(90.0), None),
        ("centre, wrapped", TextAlign::Center, Some(90.0), None),
        (
            "right, in a wider box",
            TextAlign::Right,
            Some(90.0),
            Some(140.0),
        ),
        (
            "centre, unwrapped in a box",
            TextAlign::Center,
            None,
            Some(400.0),
        ),
        (
            "right, unwrapped: the widest line",
            TextAlign::Right,
            None,
            None,
        ),
        (
            "right, a box narrower than a line",
            TextAlign::Right,
            None,
            Some(20.0),
        ),
    ];
    let near = |a: &Rect, b: &Rect| {
        (a.left() - b.left()).abs() < 1e-3
            && (a.right() - b.right()).abs() < 1e-3
            && (a.top() - b.top()).abs() < 1e-3
            && (a.bottom() - b.bottom()).abs() < 1e-3
    };
    let t = "Zażółć gęślą jaźń\nŁódź i \u{a0}\u{a0} ćma 👍🏽 koniec";
    let object = t.find('\u{a0}').unwrap();
    // The box over the two no-break spaces (2 bytes each).
    let boxed = FontRun {
        inline_box: Some(InlineBox {
            width: 18.0,
            ascent: 12.0,
            descent: 3.0,
        }),
        ..run(4, f.inter_regular, 16.0, 0)
    };
    let runs = [
        run(object, f.inter_regular, 16.0, 1),
        boxed,
        run(t.len() - object - 4, f.literata_italic, 18.0, 2),
    ];
    // (The C++ glyph range {2, length - 2} in UTF-16 code units.)
    let n16 = t.encode_utf16().count();
    let glyph_range = TextRange::new(b(t, 2), b(t, n16 - 2));
    for &(name, align, wrap, box_width) in rows {
        let plain = wrapped(wrap);
        let style = ParagraphStyle {
            align,
            align_width: box_width,
            ..plain.clone()
        };
        let left = layout_paragraph(&f.fonts, t, &runs, &plain);
        let l = layout_paragraph(&f.fonts, t, &runs, &style);
        check_layout(&l);
        assert_eq!(l.size(), left.size(), "{name}");
        assert_eq!(l.align(), align, "{name}");
        let expected_box = box_width.or(wrap).unwrap_or(left.size().width);
        assert_fuzzy(l.box_width(), expected_box, name);
        assert!(l.lines().len() >= 2, "{name}");
        assert_eq!(l.lines().len(), left.lines().len(), "{name}");
        for (a, b) in l.lines().iter().zip(left.lines()) {
            assert_eq!(a.start, b.start, "{name}");
            assert_eq!(a.end, b.end, "{name}");
            assert_fuzzy(a.width, b.width, name);
            assert_fuzzy(b.x, 0.0, name);
            let room = (expected_box - a.width).max(0.0);
            let expected_x = if align == TextAlign::Center {
                room / 2.0
            } else {
                room
            };
            assert!((a.x - expected_x).abs() < 1e-3, "{name}: {a:?}");
            // Its glyphs, its carets.
            for g in a.first_glyph..a.first_glyph + a.glyph_count {
                let g = g as usize;
                assert!(
                    (l.glyphs()[g].position.x - (left.glyphs()[g].position.x + a.x)).abs() < 1e-3,
                    "{name}: glyph {g}"
                );
            }
            assert!((l.caret_x(a.start, D) - a.x).abs() < 1e-3, "{name}");
            assert!(
                (l.caret_x(a.end, U) - (left.caret_x(b.end, U) + a.x)).abs() < 1e-3,
                "{name}"
            );
        }
        let mut i = 0;
        loop {
            for affinity in [D, U] {
                let dx = l.lines()[l.line_index(i, affinity)].x;
                assert!(
                    (l.caret_x(i, affinity) - (left.caret_x(i, affinity) + dx)).abs() < 1e-3,
                    "{name}: offset {i}"
                );
                // A hit test where the caret is drawn finds it.
                let r = l.caret_rect(i, affinity);
                let (hit, got) = l.offset_at(r.center());
                assert_eq!(hit, i, "{name}: offset {i}");
                assert_eq!(
                    l.line_index(i, got),
                    l.line_index(i, affinity),
                    "{name}: offset {i}"
                );
            }
            if i == t.len() {
                break;
            }
            i = l.next_caret_stop(i);
        }
        // Selection and glyph rectangles, the inline box.
        let sel = l.selection_rects(TextRange::new(0, l.len()));
        let sel_left = left.selection_rects(TextRange::new(0, l.len()));
        assert_eq!(sel.len(), sel_left.len(), "{name}");
        for (i, (s, s_left)) in sel.iter().zip(&sel_left).enumerate() {
            assert!(
                near(s, &s_left.translated(pt(l.lines()[i].x, 0.0))),
                "{name}: selection {i}"
            );
        }
        let glyphs = l.glyph_rects(glyph_range);
        let glyphs_left = left.glyph_rects(glyph_range);
        assert_eq!(glyphs.len(), glyphs_left.len(), "{name}");
        for (i, (g, g_left)) in glyphs.iter().zip(&glyphs_left).enumerate() {
            assert!(
                near(
                    &g.rect,
                    &g_left.rect.translated(pt(l.lines()[g.line].x, 0.0))
                ),
                "{name}: glyph rectangle {i}"
            );
        }
        assert_eq!(l.inline_boxes().len(), 1, "{name}");
        let placed = &l.inline_boxes()[0];
        assert!(
            near(
                &placed.bounds,
                &left.inline_boxes()[0]
                    .bounds
                    .translated(pt(l.lines()[placed.line].x, 0.0))
            ),
            "{name}"
        );
        assert!(
            (placed.bounds.left() - l.caret_x(object, D)).abs() < 1e-3,
            "{name}"
        );
        // ↑/↓ by the drawn x: from the last line's start to the line above, at the same place.
        let last = l.lines().len() - 1;
        let start = l.lines()[last].start;
        let x = l.caret_x(start, D);
        let above = l.offset_above(start, x).expect("a line above");
        let up = &l.lines()[last - 1];
        assert!(above >= up.start && above <= up.end, "{name}");
        // (A wrapped line's end is the next line's start: ↑ stops before it.)
        let stop = if up.end == up.next {
            l.previous_caret_stop(up.end)
        } else {
            up.end
        };
        let mut o = up.start;
        loop {
            assert!(
                (l.caret_x(o, D) - x).abs() >= (l.caret_x(above, D) - x).abs() - 1e-3,
                "{name}: offset {o}"
            );
            if o == stop {
                break;
            }
            o = l.next_caret_stop(o);
        }
        // Rewrapped to another alignment and back: as laid out directly.
        compare_layouts(&rewrap_paragraph(&f.fonts, &l, &runs, &plain), &left);
        compare_layouts(&rewrap_paragraph(&f.fonts, &left, &runs, &style), &l);
        // The text system keeps them apart.
        let mut system = TextSystem::new(fonts().fonts);
        let cached_left = system.layout(t, &runs, &plain);
        let cached = system.layout(t, &runs, &style);
        assert!(!Arc::ptr_eq(&cached_left, &cached), "{name}");
        assert_eq!(cached.lines()[0].x, l.lines()[0].x, "{name}");
        assert!(
            Arc::ptr_eq(&system.layout(t, &runs, &style), &cached),
            "{name}"
        );
    }
}

/// At most `max_lines` lines, the last one ending with an ellipsis that fits.
#[test]
fn max_lines() {
    let f = fonts();
    let rows: Vec<(&str, String, Option<f32>, usize, TextAlign)> = vec![
        (
            "one line of a paragraph",
            polish_paragraph(2),
            Some(120.0),
            1,
            TextAlign::Left,
        ),
        (
            "two lines of a paragraph",
            polish_paragraph(4),
            Some(150.0),
            2,
            TextAlign::Left,
        ),
        (
            "right-aligned",
            polish_paragraph(6),
            Some(120.0),
            1,
            TextAlign::Right,
        ),
        (
            "lines of their own",
            "raz dwa\ntrzy cztery\npięć".into(),
            None,
            2,
            TextAlign::Left,
        ),
        (
            "a word longer than the line",
            "Konstantynopolitańczykówna".into(),
            Some(60.0),
            1,
            TextAlign::Left,
        ),
        (
            "an empty line last",
            "raz\n\ntrzy".into(),
            None,
            2,
            TextAlign::Left,
        ),
    ];
    for (name, t, wrap, max_lines, align) in rows {
        let t = t.as_str();
        let runs = [run(t.len(), f.inter_regular, 16.0, 3)];
        let all = ParagraphStyle {
            align,
            ..wrapped(wrap)
        };
        let clamped = ParagraphStyle {
            max_lines,
            ..all.clone()
        };
        let full = layout_paragraph(&f.fonts, t, &runs, &all);
        let l = layout_paragraph(&f.fonts, t, &runs, &clamped);
        assert!(full.lines().len() > max_lines, "{name}");
        assert!(!full.truncated(), "{name}");
        check_layout(&l);
        assert!(l.truncated(), "{name}");
        assert_eq!(l.lines().len(), max_lines, "{name}");
        // The lines before the last as they were; the last one shortened, its rest left out.
        for i in 0..max_lines - 1 {
            assert_eq!(l.lines()[i].start, full.lines()[i].start, "{name}");
            assert_eq!(l.lines()[i].end, full.lines()[i].end, "{name}");
        }
        let last = l.lines().last().unwrap();
        let was = &full.lines()[max_lines - 1];
        assert_eq!(last.start, was.start, "{name}");
        assert!(last.end <= was.end, "{name}");
        assert_eq!(last.next, l.len(), "{name}");
        assert!(
            last.end == last.start || !t[..last.end].ends_with(' '),
            "{name}"
        );
        if let Some(wrap) = wrap {
            assert!(last.width <= wrap + 0.01, "{name}: {}", last.width);
        }
        assert_fuzzy(l.size().height, last.top + last.height, name);
        // The ellipsis: the last glyph, at the line's end, as the text before it is styled.
        assert!(!l.glyphs().is_empty(), "{name}");
        let mark = l.glyphs().last().unwrap();
        assert_eq!(mark.cluster, last.end, "{name}");
        assert_eq!(mark.style_index, 3, "{name}");
        assert!(
            (mark.position.x - l.caret_x(last.end, U)).abs() < 1e-3,
            "{name}"
        );
        for g in last.first_glyph..(last.first_glyph + last.glyph_count).saturating_sub(1) {
            assert!(l.glyphs()[g as usize].cluster < last.end, "{name}");
        }
        if align == TextAlign::Right {
            assert!(
                (last.x + last.width - wrap.unwrap_or(-1.0)).abs() < 1e-3,
                "{name}"
            );
        }
        // The text left out is at the line's end for carets and hit tests.
        assert!(
            (l.caret_x(l.len(), D) - l.caret_x(last.end, U)).abs() < 1e-3,
            "{name}"
        );
        assert!(
            l.offset_at(pt(last.x + last.width + 50.0, last.top + last.height / 2.0))
                .0
                <= last.end,
            "{name}"
        );
        // Rewrapped without the limit: the whole text again; the text system keeps them apart.
        compare_layouts(&rewrap_paragraph(&f.fonts, &l, &runs, &all), &full);
        compare_layouts(&rewrap_paragraph(&f.fonts, &full, &runs, &clamped), &l);
        let mut system = TextSystem::new(fonts().fonts);
        let (unclamped, cut) = (
            system.layout(t, &runs, &all),
            system.layout(t, &runs, &clamped),
        );
        assert!(!Arc::ptr_eq(&unclamped, &cut), "{name}");
        assert!(cut.truncated(), "{name}");
        // Text that fits: nothing changes.
        let roomy = ParagraphStyle {
            max_lines: full.lines().len(),
            ..all.clone()
        };
        let fits = layout_paragraph(&f.fonts, t, &runs, &roomy);
        assert!(!fits.truncated(), "{name}");
        compare_layouts(&fits, &full);
    }
}

/// Not wrapping, each line wider than `ellipsis_width` ends with an ellipsis that fits it, where it
/// is cut; the lines that fit stay as they were, and so does every line's place in the text.
#[test]
fn ellipsis_width() {
    let f = fonts();
    let rows: &[(&str, &str, f32, TextAlign)] = &[
        (
            "one line",
            "Zażółć gęślą jaźń, raz dwa trzy cztery pięć",
            120.0,
            TextAlign::Left,
        ),
        (
            "a word longer than the box",
            "Konstantynopolitańczykówna",
            60.0,
            TextAlign::Left,
        ),
        (
            "lines of their own",
            "krótka\nZażółć gęślą jaźń, raz dwa trzy cztery\nteż krótka",
            100.0,
            TextAlign::Left,
        ),
        (
            "right-aligned",
            "Zażółć gęślą jaźń, raz dwa trzy cztery pięć",
            120.0,
            TextAlign::Right,
        ),
        (
            "a box narrower than the mark",
            "Zażółć",
            4.0,
            TextAlign::Left,
        ),
    ];
    for &(name, t, width, align) in rows {
        let runs = [run(t.len(), f.inter_regular, 16.0, 3)];
        let all = ParagraphStyle {
            align,
            align_width: (align != TextAlign::Left).then_some(width),
            ..ParagraphStyle::default()
        };
        let cut = ParagraphStyle {
            ellipsis_width: Some(width),
            ..all.clone()
        };
        let full = layout_paragraph(&f.fonts, t, &runs, &all);
        let l = layout_paragraph(&f.fonts, t, &runs, &cut);
        check_layout(&l);
        assert!(l.truncated(), "{name}");
        assert_eq!(l.lines().len(), full.lines().len(), "{name}");
        let mut marks = 0;
        for (line, was) in l.lines().iter().zip(full.lines()) {
            assert_eq!(line.start, was.start, "{name}");
            assert_eq!(line.next, was.next, "{name}");
            if was.width <= width {
                assert_eq!(line.end, was.end, "{name}");
                assert_fuzzy(line.width, was.width, name);
                assert_eq!(line.glyph_count, was.glyph_count, "{name}"); // (none of its glyphs taken by a cut line before it)
                continue;
            }
            // Shortened, no space before the mark, the mark its line's last glyph at the cut. (A
            // box narrower than the mark: nothing but the mark.)
            assert!(line.end < was.end, "{name}");
            assert!(
                line.end == line.start || !t[..line.end].ends_with(' '),
                "{name}"
            );
            if line.end > line.start {
                assert!(line.width <= width + 0.01, "{name}: {}", line.width);
            }
            assert!(line.glyph_count > 0, "{name}");
            let mark = &l.glyphs()[(line.first_glyph + line.glyph_count - 1) as usize];
            assert_eq!(mark.cluster, line.end, "{name}");
            assert_eq!(mark.style_index, 3, "{name}");
            // (On the line's baseline, as the line's glyphs.)
            assert_fuzzy(mark.position.y, line.baseline, name);
            for g in line.first_glyph..(line.first_glyph + line.glyph_count).saturating_sub(1) {
                assert!(l.glyphs()[g as usize].cluster < line.end, "{name}");
            }
            if align == TextAlign::Right {
                assert!((line.x + line.width - width).abs() < 1e-3, "{name}");
            }
            marks += 1;
        }
        assert!(marks > 0, "{name}");
        // The text system keeps them apart; a box wide enough cuts nothing.
        let mut system = TextSystem::new(fonts().fonts);
        let (whole, cut_lines) = (system.layout(t, &runs, &all), system.layout(t, &runs, &cut));
        assert!(!Arc::ptr_eq(&whole, &cut_lines), "{name}");
        let roomy = ParagraphStyle {
            ellipsis_width: Some(full.size().width + 1.0),
            ..all.clone()
        };
        let fits = layout_paragraph(&f.fonts, t, &runs, &roomy);
        assert!(!fits.truncated(), "{name}");
        compare_layouts(&fits, &full);
    }
}

/// A cut line's mark is in the style of the text before it, not of the next line's run.
#[test]
fn ellipsis_in_its_lines_style() {
    let f = fonts();
    let (first, second) = ("Zażółć gęślą jaźń, raz dwa trzy\n", "krótka");
    let t = format!("{first}{second}");
    let runs = [
        run(first.len(), f.inter_regular, 16.0, 3),
        run(second.len(), f.inter_regular, 16.0, 4),
    ];
    let cut = ParagraphStyle {
        ellipsis_width: Some(80.0),
        ..ParagraphStyle::default()
    };
    let l = layout_paragraph(&f.fonts, &t, &runs, &cut);
    assert!(l.truncated());
    let line = &l.lines()[0];
    let mark = &l.glyphs()[(line.first_glyph + line.glyph_count - 1) as usize];
    assert_eq!(mark.cluster, line.end);
    assert_eq!(mark.style_index, 3);
    assert_eq!(
        l.glyphs()[l.lines().last().unwrap().first_glyph as usize].style_index,
        4
    );
}

#[test]
fn empty_text() {
    let f = fonts();
    let r = [run(0, f.inter_regular, 20.0, 0)];
    let l = layout_paragraph(&f.fonts, "", &r, &ParagraphStyle::default());
    check_layout(&l);
    assert_eq!(l.lines().len(), 1);
    let line = &l.lines()[0];
    assert_eq!(line.start, 0);
    assert_eq!(line.end, 0);
    assert_eq!(line.next, 0);
    assert_fuzzy(line.height, (1984.0 + 494.0) / 2048.0 * 20.0, "height");
    assert_eq!(
        l.size(),
        Size {
            width: 0.0,
            height: line.height
        }
    );
    assert!(l.glyphs().is_empty());
    assert_fuzzy(l.caret_rect(0, D).height(), line.height, "caret height");
    assert_eq!(l.offset_at(pt(50.0, 50.0)).0, 0);
    assert!(l.selection_rects(TextRange::new(0, 5)).is_empty());
    assert_eq!(l.offset_above(0, 0.0), None);
    assert_eq!(l.offset_below(0, 0.0), None);
    assert_fuzzy(l.min_content_width(), 0.0, "min-content");
    assert_fuzzy(l.max_content_width(), 0.0, "max-content");
    // Without runs: the collection's first face at the default size.
    let no_runs = layout_paragraph(&f.fonts, "", &[], &ParagraphStyle::default());
    assert_fuzzy(
        no_runs.lines()[0].height,
        (1984.0 + 494.0) / 2048.0 * 14.0,
        "height",
    );
    // A default TextLayout answers too.
    let none = TextLayout::default();
    assert_fuzzy(none.caret_x(3, D), 0.0, "caret");
    assert_eq!(none.offset_at(pt(1.0, 1.0)).0, 0);
    assert_eq!(none.line_index(2, D), 0);
    assert!(none.selection_rects(TextRange::new(0, 1)).is_empty());
    assert_eq!(none.offset_below(0, 0.0), None);
}

#[test]
fn several_fonts() {
    let f = fonts();
    let text = "mały DUŻY tekst";
    // Five UTF-16 code units each.
    let (five, ten) = (b(text, 5), b(text, 10));
    let runs = [
        run(five, f.inter_regular, 12.0, 7),
        run(ten - five, f.inter_bold, 24.0, 8),
        run(text.len() - ten, f.literata_regular, 16.0, 9),
    ];
    let l = layout_paragraph(&f.fonts, text, &runs, &ParagraphStyle::default());
    check_layout(&l);
    assert_eq!(l.lines().len(), 1);
    let line = &l.lines()[0];
    let inter = f.fonts.metrics(f.inter_bold);
    let literata = f.fonts.metrics(f.literata_regular);
    let ascent = (inter.ascent * 24.0).max(literata.ascent * 16.0);
    let descent = (inter.descent * 24.0).max(literata.descent * 16.0);
    assert_fuzzy(line.ascent, ascent, "ascent");
    assert_fuzzy(line.descent, descent, "descent");
    let tallest = ((inter.ascent + inter.descent + inter.line_gap) * 24.0)
        .max((literata.ascent + literata.descent + literata.line_gap) * 16.0);
    assert_fuzzy(line.height, tallest.max(ascent + descent), "height");
    // One baseline for all; sizes and style indices from the runs.
    for g in l.glyphs() {
        assert_fuzzy(g.position.y, line.baseline, "glyph y");
        let (style, size, face) = if g.cluster < five {
            (7, 12.0, f.inter_regular)
        } else if g.cluster < ten {
            (8, 24.0, f.inter_bold)
        } else {
            (9, 16.0, f.literata_regular)
        };
        assert_eq!(g.style_index, style, "{g:?}");
        assert_fuzzy(g.font_size, size, "font size");
        assert_eq!(g.face, face, "{g:?}");
    }
    // Wrapped: each line as tall as its own runs.
    let narrow = layout_paragraph(&f.fonts, text, &runs, &wrapped(Some(l.min_content_width())));
    check_layout(&narrow);
    assert_eq!(narrow.lines().len(), 3);
    assert_fuzzy(
        narrow.lines()[0].height,
        (1984.0 + 494.0) / 2048.0 * 12.0,
        "first line",
    );
    assert_fuzzy(
        narrow.lines()[1].height,
        (inter.ascent + inter.descent) * 24.0,
        "second line",
    );
}

#[test]
fn line_height_override() {
    let f = fonts();
    let text = "Zażółć\ngęślą";
    let r = [run(text.len(), f.inter_regular, 16.0, 0)];
    let lines_of = |height: f32| ParagraphStyle {
        line_height: height,
        ..ParagraphStyle::default()
    };
    let l = layout_paragraph(&f.fonts, text, &r, &lines_of(40.0));
    check_layout(&l);
    let ascent = 1984.0f32 / 2048.0 * 16.0;
    let descent = 494.0f32 / 2048.0 * 16.0;
    for (i, line) in l.lines().iter().enumerate() {
        assert_fuzzy(line.height, 40.0, "height");
        assert_fuzzy(line.top, 40.0 * i as f32, "top");
        assert_fuzzy(
            line.baseline,
            line.top + (40.0 - (ascent + descent)) / 2.0 + ascent,
            "baseline",
        );
    }
    assert_fuzzy(l.size().height, 80.0, "height");
    // Smaller than the font: the half-leading is negative, the line exactly that tall.
    let tight = layout_paragraph(&f.fonts, text, &r, &lines_of(10.0));
    assert_fuzzy(tight.lines()[0].height, 10.0, "height");
    assert_fuzzy(
        tight.lines()[0].baseline,
        (10.0 - (ascent + descent)) / 2.0 + ascent,
        "baseline",
    );
    assert_fuzzy(tight.caret_rect(0, D).height(), 10.0, "caret height");
}

#[test]
fn tabs() {
    let f = fonts();
    let space = width_of(&f, "a b") - width_of(&f, "ab");
    let l = layout(&f, "a\tb", None);
    assert!(((l.caret_x(2, D) - l.caret_x(1, D)) - 4.0 * space).abs() < 0.01);
    // A tab hangs at a wrap like a space and is a break opportunity.
    let narrow = layout(&f, "abc\tdef", Some(width_of(&f, "abc") + 1.0));
    assert_eq!(line_texts(&narrow), ["abc\t", "def"]);
}

#[test]
fn malformed() {
    let f = fonts();
    // (The C++ row of lone surrogates, u"a\xD800b\xDC00\xD83D", is left out: a &str cannot hold
    // one.)
    let replacement = layout(&f, "a�b", None);
    check_layout(&replacement);
    assert_eq!(replacement.glyphs().len(), 3);

    // A zero font size: nothing has a size, nothing crashes.
    let zero = layout_sized(&f, POLISH, Some(100.0), 0.0);
    check_layout(&zero);
    assert_eq!(
        zero.size(),
        Size {
            width: 0.0,
            height: 0.0
        }
    );
    assert_eq!(zero.offset_at(pt(5.0, 5.0)).0, 0);
    let nan = layout_sized(&f, POLISH, Some(100.0), f32::NAN);
    check_layout(&nan);
    assert_fuzzy(nan.size().width, 0.0, "width");
    let negative = layout_sized(&f, POLISH, Some(100.0), -12.0);
    assert_fuzzy(negative.size().width, 0.0, "width");

    let text = POLISH;
    let reference = layout(&f, POLISH, None);
    // Runs longer than the text: clipped.
    let longer = [
        run(1000, f.inter_regular, 16.0, 0),
        run(5, f.literata_bold, 16.0, 0),
    ];
    let l1 = layout_paragraph(&f.fonts, text, &longer, &ParagraphStyle::default());
    check_layout(&l1);
    compare_layouts(&l1, &reference);
    // Runs shorter than the text: the rest in the first face, at the last run's size.
    let three = b(text, 3);
    let shorter = [run(three, f.literata_bold, 20.0, 4)];
    let l2 = layout_paragraph(&f.fonts, text, &shorter, &ParagraphStyle::default());
    check_layout(&l2);
    for g in l2.glyphs() {
        let face = if g.cluster < three {
            f.literata_bold
        } else {
            f.inter_regular
        };
        assert_eq!(g.face, face, "{g:?}");
        assert_fuzzy(g.font_size, 20.0, "font size");
        assert_eq!(g.style_index, 4);
    }
    // NO_FACE and faces that do not exist: the first face.
    let no_face = [run(text.len(), NO_FACE, 16.0, 0)];
    compare_layouts(
        &layout_paragraph(&f.fonts, text, &no_face, &ParagraphStyle::default()),
        &reference,
    );
    let bogus = [run(text.len(), 4242, 16.0, 0)];
    compare_layouts(
        &layout_paragraph(&f.fonts, text, &bogus, &ParagraphStyle::default()),
        &reference,
    );
    // Zero lengths are skipped. (The C++ also gives a run of length -4: a usize cannot be
    // negative, so that one is 0 too.)
    let odd = [
        run(0, f.literata_bold, 16.0, 0),
        run(0, f.mono_bold, 16.0, 0),
        run(text.len(), 0, 16.0, 0),
    ];
    compare_layouts(
        &layout_paragraph(&f.fonts, text, &odd, &ParagraphStyle::default()),
        &reference,
    );
    // A run boundary inside a character (the C++: inside a surrogate pair): no crash. "a👍b":
    // the first run ends inside 👍's four bytes.
    let emoji = "a👍b";
    let split = [run(2, f.inter_regular, 16.0, 0), run(4, f.emoji, 16.0, 0)];
    check_layout(&layout_paragraph(
        &f.fonts,
        emoji,
        &split,
        &ParagraphStyle::default(),
    ));
    // Characters no face has: the run's .notdef, one glyph each.
    let missing = layout(&f, "\u{10FFFD}\u{0378}", None);
    check_layout(&missing);
    assert_eq!(missing.glyphs().len(), 2);
    assert_eq!(missing.glyphs()[0].glyph, 0);
    // Controls draw nothing.
    assert!(layout(&f, "\x01\x7F", None).glyphs().is_empty());
}

#[test]
fn empty_collection() {
    let none = FontCollection::new();
    let text = POLISH;
    let r = [run(text.len(), 0, 16.0, 0)];
    let l = layout_paragraph(&none, text, &r, &wrapped(Some(30.0)));
    check_layout(&l);
    assert!(l.glyphs().is_empty());
    assert_eq!(
        l.size(),
        Size {
            width: 0.0,
            height: 0.0
        }
    );
    assert_eq!(l.offset_at(pt(10.0, 10.0)).0, 0);
    let empty = layout_paragraph(&none, "", &[], &ParagraphStyle::default());
    assert_eq!(empty.lines().len(), 1);
}

/// The C++ prints how long 1000 paragraphs take to lay out and to rewrap; here the time is only
/// printed (`--nocapture`), never asserted, so the test cannot be flaky.
#[test]
fn timing() {
    let f = fonts();
    let paragraphs: Vec<String> = (0..1000).map(polish_paragraph).collect();
    let characters: usize = paragraphs.iter().map(|p| p.chars().count()).sum();
    let timer = Instant::now();
    let layouts: Vec<TextLayout> = paragraphs
        .iter()
        .map(|p| {
            let r = [run(p.len(), f.inter_regular, 15.0, 0)];
            layout_paragraph(&f.fonts, p, &r, &wrapped(Some(320.0)))
        })
        .collect();
    let layout_time = timer.elapsed();
    let timer = Instant::now();
    let mut lines = 0;
    for (l, p) in layouts.iter().zip(&paragraphs) {
        let r = [run(p.len(), f.inter_regular, 15.0, 0)];
        lines += rewrap_paragraph(&f.fonts, l, &r, &wrapped(Some(250.0)))
            .lines()
            .len();
    }
    let rewrap_time = timer.elapsed();
    eprintln!(
        "1000 paragraphs, {characters} characters: layout (shaping + wrapping) {:.1} ms, rewrap \
         {:.1} ms ({lines} lines)",
        layout_time.as_secs_f64() * 1e3,
        rewrap_time.as_secs_f64() * 1e3
    );
    for l in &layouts {
        assert!(l.lines().len() >= 4);
    }
}
