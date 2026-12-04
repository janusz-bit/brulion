//! `tests/core/markdown/tst_markdown_mathsafety.cpp`: `render_math` / `find_math_spans` against
//! hostile notes: whatever a note writes between `$`, `render_math` emits only the tags and
//! attributes it builds itself (a synced or imported note must never get an `<img>`, `<a>` or
//! `<script>` into the editor's rich text or the HTML export), deep nesting needs a bounded stack
//! and time, and `find_math_spans` stays linear with well-formed spans.
//!
//! Carries every C++ function: injection, everyDelimiterCharacterIsEscaped,
//! randomFormulasEmitOnlyOwnMarkup, deepNesting, deepNestingInANote,
//! nestingPastTheLimitShowsTheSource, spansAreOrderedAndInRange, spansInLinearTime and
//! injectionThroughTheEditor (the renderings of the InlineRenderer through the render-parity
//! check, `render_common`).
//!
//! Differences: the random tests draw from their own generator (not `QRandomGenerator`'s
//! sequence), and the C++'s lone surrogate tokens (U+D800, U+DC00) cannot exist in Rust text —
//! U+FFFD stands in for them.

use std::time::{Duration, Instant};

use brulion_markdown::{InlineRenderer, find_math_spans, render_math};

mod render_common;

mod math_common;
use math_common::foreign_markup;

fn nested(open: &str, inner: &str, close: &str, levels: usize) -> String {
    open.repeat(levels) + inner + &close.repeat(levels)
}

/// `work` on a thread with half the stack of an Android thread (about 1 MB); its result. (Debug
/// builds fit too.)
fn run_on_a_small_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(work)
        .expect("a thread")
        .join()
        .expect("no panic")
}

/// Commands followed by a delimiter character: `\left`, `\right`, `\middle` and the size commands.
const DELIMITER_COMMANDS: &[&str] = &[
    "\\left", "\\right", "\\middle", "\\big", "\\Big", "\\bigg", "\\Bigg", "\\bigl", "\\bigr",
    "\\bigm", "\\Bigl", "\\Bigr", "\\Bigm", "\\biggl", "\\biggr", "\\biggm", "\\Biggl", "\\Biggr",
    "\\Biggm",
];

/// A small deterministic generator (SplitMix64) for the random formulas.
struct Rng(u64);

impl Rng {
    fn bounded(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z % n as u64) as usize
    }
}

#[test]
fn injection() {
    // Only tags built by the renderer come out: the delimiter after \left, \right, \middle or
    // \big… is escaped (or drawn as ⟨ ⟩) like every other character of a note. `None`: only
    // checked for foreign markup.
    let rows: &[(&str, &str, Option<&str>)] = &[
        (
            "left right image",
            "\\left<\\text{img src=https://example.invalid/p.png}\\right>",
            Some("⟨img src=https://example.invalid/p.png⟩"),
        ),
        (
            "left right onerror",
            "\\left<\\text{img src=x onerror=alert(1)}\\right>",
            Some("⟨img src=x onerror=alert(1)⟩"),
        ),
        (
            "bigl bigr anchor",
            "\\bigl<\\text{a href=task:toggle}\\bigr>KLIK",
            Some("⟨a href=task:toggle⟩<i>KLIK</i>"),
        ),
        ("Bigl lt", "\\Bigl<", Some("⟨")),
        ("Big gt", "\\Big>", Some("⟩")),
        ("middle quote", "\\middle\"", Some("&quot;")),
        ("middle gt", "\\middle>", Some("⟩")),
        ("big ampersand", "\\big&", Some("&amp;")),
        (
            "inner product",
            "\\left< a, b \\right>",
            Some("⟨<i>a</i>, <i>b</i>⟩"),
        ),
        (
            "script element",
            "\\mathrm{\\left<script\\right>alert(1)\\left</script\\right>}",
            None,
        ),
        ("closing tag", "\\left<\\text{/a}\\right>", Some("⟨/a⟩")),
        ("entity", "\\left&\\text{lt;img}", Some("&amp;lt;img")),
        ("text", "\\text{<b>x</b>}", Some("&lt;b&gt;x&lt;/b&gt;")),
        ("textbf lt", "\\textbf{<}", Some("<b>&lt;</b>")),
        (
            "texttt quote",
            "\\texttt{\" onmouseover=\"x}",
            Some("<span style=\"font-family:monospace\">&quot; onmouseover=&quot;x</span>"),
        ),
        (
            "operatorname entity",
            "\\operatorname{&amp;}",
            Some("&amp;amp;"),
        ),
        ("unknown command", "\\foo<bar>", None),
        ("raw characters", "<>&\"' &lt; &#60;", None),
        ("escaped characters", "\\< \\> \\& \\\" \\'", None),
        ("not lt", "\\not<", Some("≮")),
        ("hat of gt", "\\hat{>}", None),
        (
            "matrix",
            "\\begin{matrix} \\& & < \\\\ > \\end{matrix}",
            None,
        ),
        ("environment name", "\\begin{<b>} x \\end{<b>}", None),
        ("root index", "\\sqrt[<]{&}", None),
        (
            "colour",
            "\\color{red\" onload=\"x}{y} \\textcolor{<b>}{z}",
            None,
        ),
        ("href", "\\href{javascript:alert(1)}{x} \\url{<x>}", None),
    ];
    for &(name, input, expected) in rows {
        for display in [false, true] {
            let html = render_math(input, display);
            assert_eq!(foreign_markup(&html), None, "{name}: {html}");
            assert!(
                !html.contains("<img") && !html.contains("<a ") && !html.contains("<script"),
                "{name}: {html}"
            );
        }
        if let Some(expected) = expected {
            assert_eq!(render_math(input, false), expected, "{name}");
        }
    }
}

#[test]
fn every_delimiter_character_is_escaped() {
    // Every printable ASCII character (also after a backslash) as the delimiter of every
    // delimiter command, alone, before more text and around tag-like text.
    let mut checked = 0;
    for command in DELIMITER_COMMANDS {
        for u in 0x21u8..0x7f {
            let c = u as char;
            let inputs = [
                format!("{command}{c}"),
                format!("{command}\\{c}"),
                format!("{command} {c}img src=x"),
                format!("{command}{c}\\text{{img src=x}}{command}{c}"),
            ];
            for input in &inputs {
                for display in [false, true] {
                    let html = render_math(input, display);
                    assert_eq!(foreign_markup(&html), None, "{input} -> {html}");
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, DELIMITER_COMMANDS.len() * 94 * 4 * 2);
}

#[test]
fn random_formulas_emit_only_own_markup() {
    // A deterministic fuzz over the constructs that take arguments, delimiters and raw text.
    // Space-separated tokens, then the ones that are spaces or need a character of their own.
    let mut tokens: Vec<&str> =
        "{ } { } ^ _ \\frac \\sqrt [ ] \\left \\right \\middle \\big \\Bigl \
         \\biggr \\bigcup \\bigstar < > & ' \\text{ \\operatorname{ \\mathrm{ \\mathbb{ \\textbf{ \
         \\texttt{ \\textsc{ \\mathbf{ \\begin{matrix} \\end{matrix} \\begin{cases} \\end{cases} \
         \\begin{array}{c \\\\ \\ \\{ \\} \\& \\< \\| \\. x ą Ż 1 2 + - = \\not \\hat \\vec \
         \\overline \\alpha \\foo $ ~ , ; \\overset \\genfrac \\binom \\color{ \\textcolor{ \
         \\tag{ \\' \\, \\limits 😀 𝔸 \\sqrt[ \\cfrac[ \\left\\{ \\right\\} \\left. \\left< \
         \\right>"
            .split(' ')
            .filter(|t| !t.is_empty())
            .collect();
    // (The C++ adds lone surrogates U+D800 and U+DC00; U+FFFD stands in for them.)
    tokens.extend([
        "\"",
        " ",
        "\n",
        "img src=x",
        "a href=y",
        "\u{FFFD}",
        "\u{FFFD}",
        "\u{0328}",
    ]);
    let mut rng = Rng(20261021);
    for _ in 0..20000 {
        let mut input = String::new();
        let length = 1 + rng.bounded(30);
        for _ in 0..length {
            input.push_str(tokens[rng.bounded(tokens.len())]);
        }
        let display = rng.bounded(2) == 1;
        let html = render_math(&input, display);
        assert_eq!(foreign_markup(&html), None, "{input:?} -> {html}");
    }
}

#[test]
fn deep_nesting() {
    // A note nesting tens of thousands of levels renders on a small stack in bounded time; the
    // part deeper than the limit shows as its source.
    let rows: Vec<(&str, String)> = vec![
        ("braces", nested("{", "x", "}", 100_000)),
        ("fractions", nested("\\frac{", "x", "}{y}", 100_000)),
        ("denominators", nested("\\frac{1}{", "x", "}", 20_000)),
        ("roots", nested("\\sqrt{", "x", "}", 20_000)),
        ("root indices", nested("\\sqrt[", "x", "]{y}", 20_000)),
        ("superscripts", nested("x^{", "y", "}", 20_000)),
        ("subscripts", nested("x_{", "ż", "}", 20_000)),
        ("bold", nested("\\mathbf{", "x", "}", 20_000)),
        (
            "matrices",
            nested("\\begin{matrix}", "x", "\\end{matrix}", 10_000),
        ),
        ("unclosed matrices", "\\begin{pmatrix}a&".repeat(10_000)),
        (
            "cases in fractions",
            nested("\\frac{\\begin{cases}", "x", "\\end{cases}}{y}", 10_000),
        ),
        ("delimiters", nested("\\left(", "x", "\\right)", 20_000)),
        (
            "spaces in text",
            format!("\\text{{{}a}}", " ".repeat(200_000)),
        ),
        // Not nested, but each optional argument without a `]` once searched the rest of the
        // formula: seconds for a few hundred kilobytes.
        ("unclosed root indices", "\\sqrt[".repeat(300_000)),
        ("unclosed fraction options", "\\cfrac[x".repeat(300_000)),
        (
            "root indices closed at the end",
            "\\sqrt[".repeat(300_000) + "]{x}",
        ),
    ];
    for (name, latex) in rows {
        let (html, elapsed) = run_on_a_small_stack(move || {
            let start = Instant::now();
            let html = render_math(&latex, true);
            (html, start.elapsed())
        });
        assert!(!html.is_empty(), "{name}");
        assert_eq!(foreign_markup(&html), None, "{name}");
        assert!(elapsed < budget(5), "{name}: {elapsed:?}");
    }
}

#[test]
fn nesting_past_the_limit_shows_the_source() {
    let braces = |levels| nested("{", "x^2", "}", levels);
    assert_eq!(render_math(&braces(20), false), "<i>x</i><sup>2</sup>");
    assert_eq!(
        render_math(&nested("\\frac{", "x", "}{y}", 8), false)
            .matches("&#8260;")
            .count(),
        8
    );
    let deep = render_math(&braces(1000), false);
    assert!(deep.contains("{{{x^2}}}"), "{}", &deep[..200]);
    assert!(!deep.contains("<sup>"));
}

#[test]
fn spans_are_ordered_and_in_range() {
    // Random text of delimiters, escapes and line breaks: spans never overlap, always start at a
    // `$`, and hold non-empty content.
    let tokens = [
        "$", "$", "$$", "\\", "\\(", "\\)", "\\[", "\\]", "\\$", "x", "ą", "1", " ", "\n", "\n\n",
        "(", ".",
    ];
    let mut rng = Rng(7);
    for _ in 0..20000 {
        let mut text = String::new();
        let length = 1 + rng.bounded(25);
        for _ in 0..length {
            text.push_str(tokens[rng.bounded(tokens.len())]);
        }
        let mut last = 0;
        for s in find_math_spans(&text) {
            assert!(
                s.from >= last
                    && s.from < s.content_from
                    && s.content_from < s.content_to
                    && s.content_to < s.to
                    && s.to <= text.len()
                    && text.as_bytes()[s.from] == b'$'
                    && !text[s.content_from..s.content_to].trim().is_empty(),
                "{text:?}"
            );
            last = s.to;
        }
    }
}

#[test]
fn spans_in_linear_time() {
    let rows: Vec<(&str, String)> = vec![
        ("openings", "$a ".repeat(100_000)),
        ("prices", "1$ $2 ".repeat(50_000)),
        ("lone display", "$$".to_string() + &"$a ".repeat(100_000)),
        ("display", "$$x ".repeat(100_000)),
        ("escapes", "\\(".repeat(100_000) + "$x$"),
        ("blank lines", "$x\n \n".repeat(60_000)),
        ("line of spaces", format!("$x\n{}$", " ".repeat(300_000))),
    ];
    for (name, text) in rows {
        let start = Instant::now();
        let spans = find_math_spans(&text);
        let elapsed = start.elapsed();
        assert!(elapsed < budget(1), "{name}: {elapsed:?}");
        assert!(spans.len() <= text.len(), "{name}");
    }
}

#[test]
fn deep_nesting_in_a_note() {
    // The same through the editor's renderer: a journal note opened at start must not crash.
    let note = format!(
        "Notatka $${}$$ koniec",
        nested("\\frac{", "x", "}{y}", 20_000)
    );
    let html = run_on_a_small_stack(move || InlineRenderer::default().render(&note));
    assert!(
        html.starts_with("Notatka ") && html.ends_with(" koniec"),
        "{}",
        html.chars().take(100).collect::<String>()
    );
    // (The parity check on the default stack.)
    let note = format!(
        "Notatka $${}$$ koniec",
        nested("\\frac{", "x", "}{y}", 20_000)
    );
    assert_eq!(
        render_common::render(&InlineRenderer::default(), &note),
        html
    );
}

#[test]
fn injection_through_the_editor() {
    // The same formula in a note's text, as the editor renders it: no element of the note's own,
    // so nothing is loaded and no link is made.
    let html = render_common::render(
        &InlineRenderer::default(),
        "Wzór: $\\left<\\text{img src=https://example.invalid/ślad.png}\\right>$ koniec",
    );
    assert!(!html.contains("<img"), "{html}");
    assert!(
        html.contains("⟨img src=https://example.invalid/ślad.png⟩"),
        "{html}"
    );
}

/// The C++'s time limit (CPU seconds of an optimised build), here in wall-clock time: ten times as
/// much in unoptimised builds (a debug build renders about 12 times slower) on a shared machine.
fn budget(secs: u64) -> Duration {
    Duration::from_secs(secs * if cfg!(debug_assertions) { 10 } else { 2 })
}
