//! `tests/core/markdown/tst_markdown_math.cpp`: where a note's text holds a formula
//! (`find_math_spans`: `$…$`, `$$…$$` — what only looks like one is not, `\(` and `\[` are
//! escapes) and how a formula's LaTeX becomes Qt rich text (`render_math`: Unicode symbols,
//! `<sup>`/`<sub>`, fractions, radicals, matrices, `\text`; everything else escaped). Exact
//! strings: the tests are the specification of the dialect (SYNTAX §11).
//!
//! Carries every C++ function: spans, renderSymbols, renderFractions, renderRadicalsAndText,
//! renderEnvironments, unknownStaysAsWritten, displayKeepsLines.

use brulion_markdown::{find_math_spans, render_math};
use brulion_text_offsets::utf8_offset;

/// The spans of `text` as "from..to contentFrom..contentTo inline|display" items, joined.
fn spans_of(text: &str) -> String {
    find_math_spans(text)
        .iter()
        .map(|s| {
            format!(
                "{}..{} {}..{} {}",
                s.from,
                s.to,
                s.content_from,
                s.content_to,
                if s.display { "display" } else { "inline" }
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The C++'s expected spans (UTF-16 offsets) with every offset converted to bytes of `text`.
fn in_bytes(text: &str, expected: &str) -> String {
    let mut out = String::new();
    let mut number = String::new();
    for c in expected.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        if !number.is_empty() {
            let utf16: usize = number.parse().unwrap();
            out.push_str(&utf8_offset(text, utf16).to_string());
            number.clear();
        }
        out.push(c);
    }
    out.pop();
    out
}

fn math(latex: &str) -> String {
    render_math(latex, false)
}

fn display_math(latex: &str) -> String {
    render_math(latex, true)
}

fn check_rendering(rows: &[(&str, &str, &str)]) {
    for &(name, input, expected) in rows {
        assert_eq!(math(input), expected, "{name}: {input:?}");
    }
}

#[test]
fn spans() {
    let rows: &[(&str, &str, &str)] = &[
        ("inline dollars", "$x$", "0..3 1..2 inline"),
        ("display dollars", "$$x$$", "0..5 2..3 display"),
        (
            "in a sentence",
            "Pole koła: $\\pi r^2$, prawda?",
            "11..20 12..19 inline",
        ),
        (
            "two formulas",
            "$x$ i $y$",
            "0..3 1..2 inline; 6..9 7..8 inline",
        ),
        ("display lines", "$$\na = b\n$$", "0..11 2..9 display"),
        ("after an escape", "\\$5 i $x$", "6..9 7..8 inline"),
        ("power", "$x^2$", "0..5 1..4 inline"),
        (
            "sum and a letter",
            "$a+b$ i $c$",
            "0..5 1..4 inline; 8..11 9..10 inline",
        ),
        ("in parentheses", "($x$)", "1..4 2..3 inline"),
        ("before a full stop", "$x$.", "0..3 1..2 inline"),
        ("command before a comma", "$\\alpha$,", "0..8 1..7 inline"),
        (
            "in a Polish sentence",
            "wzór $E=mc^2$ działa",
            "5..13 6..12 inline",
        ),
        (
            "over a line break",
            "Wzór $a +\nb$ w dwóch liniach",
            "5..12 6..11 inline",
        ),
        (
            "dollar after a space",
            "$5 a wzór $x$",
            "10..13 11..12 inline",
        ),
        ("after a blank line", "$x\n\n$y$", "4..7 5..6 inline"),
        (
            "lone display before",
            "Drogo $$ i wzór $x^2$",
            "16..21 17..20 inline",
        ),
        (
            "escaped bracket before",
            "\\[1] przypis, wzór $x^2$",
            "19..24 20..23 inline",
        ),
        (
            "escaped paren before",
            "Uwaga \\( i wzór $x^2$",
            "16..21 17..20 inline",
        ),
        (
            "escaped footnote before",
            "Zobacz \\[^1\\] i $x$ potem",
            "16..19 17..18 inline",
        ),
        ("between emoji", "😀$x$😀", "2..5 3..4 inline"),
        ("prices", "kosztuje $5 i $10", ""),
        ("prices after the number", "Netflix 15$, Spotify 10$", ""),
        ("hourly rates", "Stawka 10$/h, w weekend 15$/h.", ""),
        ("shell variables", "$PATH:$HOME", ""),
        ("shell command", "export PATH=$PATH:$HOME/bin", ""),
        ("glued to a word", "Niech$x$ będzie", ""),
        ("letter after closing", "$x$y", ""),
        ("double-struck letter before", "𝔸$x$ i", ""),
        ("double-struck letter after", "i $x$𝔸", ""),
        ("space after opening", "$ x $", ""),
        ("space before closing", "$x $", ""),
        ("digit after closing", "$x$5", ""),
        ("unclosed", "cena $x", ""),
        ("escaped", "\\$100", ""),
        ("empty", "$$", ""),
        ("empty content", "$ $", ""),
        ("empty display", "$$ $$", ""),
        ("across a blank line", "Koszt $x\n\ny$", ""),
        ("across a line of spaces", "Koszt $x\r\n \t\r\ny$", ""),
        ("escaped parens", "\\(x\\)", ""),
        ("escaped brackets", "\\[x\\]", ""),
        (
            "importer brackets",
            "Indeks\\[2\\] i \\[\\[Nie link\\]\\]",
            "",
        ),
        ("importer link label", "[\\[1\\]](https://example.org)", ""),
        ("importer parens", "\\((x))", ""),
        ("no delimiters", "zwykły tekst 2 * 3", ""),
        ("backslash alone", "C:\\Users", ""),
        ("code span not skipped here", "`$x$`", "1..4 2..3 inline"),
    ];
    for &(name, input, expected) in rows {
        assert_eq!(
            spans_of(input),
            in_bytes(input, expected),
            "{name}: {input:?}"
        );
    }
}

#[test]
fn render_symbols() {
    check_rendering(&[
        ("empty", "", ""),
        ("variables italic", "x + y", "<i>x</i> + <i>y</i>"),
        ("letter run", "mc^2", "<i>mc</i><sup>2</sup>"),
        ("equation", "E = mc^2", "<i>E</i> = <i>mc</i><sup>2</sup>"),
        ("numbers", "2,5 * 10^{3}", "2,5 ∗ 10<sup>3</sup>"),
        ("minus", "a - b", "<i>a</i> − <i>b</i>"),
        ("unary minus", "-x", "−<i>x</i>"),
        (
            "subscript and superscript",
            "x_i^2",
            "<i>x</i><sub><i>i</i></sub><sup>2</sup>",
        ),
        (
            "braced scripts",
            "x^{n+1}_{k}",
            "<i>x</i><sub><i>k</i></sub><sup><i>n</i> + 1</sup>",
        ),
        ("command script", "x^\\alpha", "<i>x</i><sup><i>α</i></sup>"),
        ("prime", "f'", "<i>f</i><sup>′</sup>"),
        (
            "greek",
            "\\alpha + \\beta = \\gamma",
            "<i>α</i> + <i>β</i> = <i>γ</i>",
        ),
        ("uppercase greek upright", "\\Delta \\Omega", "ΔΩ"),
        (
            "comparisons",
            "a \\leq b \\neq c \\approx d",
            "<i>a</i> ≤ <i>b</i> ≠ <i>c</i> ≈ <i>d</i>",
        ),
        (
            "arrows",
            "A \\to B \\implies C",
            "<i>A</i> → <i>B</i> ⟹ <i>C</i>",
        ),
        (
            "sets",
            "x \\in A \\cup B, A \\subset B",
            "<i>x</i> ∈ <i>A</i> ∪ <i>B</i>, <i>A</i> ⊂ <i>B</i>",
        ),
        (
            "sum",
            "\\sum_{i=1}^{n} i",
            "∑<sub><i>i</i> = 1</sub><sup><i>n</i></sup> <i>i</i>",
        ),
        (
            "integral",
            "\\int_0^1 x \\, dx",
            "∫<sub>0</sub><sup>1</sup> <i>x</i>&#8201;<i>dx</i>",
        ),
        (
            "infinity",
            "\\lim_{x \\to \\infty} \\frac{1}{x} = 0",
            "lim<sub><i>x</i> → ∞</sub> <sup>1</sup>&#8260;<sub><i>x</i></sub> = 0",
        ),
        (
            "functions",
            "\\sin x + \\log_2 y",
            "sin <i>x</i> + log<sub>2</sub> <i>y</i>",
        ),
        ("delimiters", "\\langle x \\rangle", "⟨<i>x</i>⟩"),
        (
            "left right",
            "\\left( \\frac{a}{b} \\right)",
            "(<sup><i>a</i></sup>&#8260;<sub><i>b</i></sub>)",
        ),
        ("spaces", "a \\quad b", "<i>a</i>&#8195;<i>b</i>"),
        (
            "left brace",
            "\\left\\{ x \\in \\mathbb{R} : x > 0 \\right\\}",
            "{<i>x</i> ∈ ℝ : <i>x</i> &gt; 0}",
        ),
        ("left norm", "\\left\\| v \\right\\|", "‖<i>v</i>‖"),
        (
            "left angle",
            "\\left< a, b \\right>",
            "⟨<i>a</i>, <i>b</i>⟩",
        ),
        ("left dot", "\\left. x \\right\\}", "<i>x</i>}"),
        (
            "left brackets",
            "\\left\\lbrack x \\right\\rbrack",
            "[<i>x</i>]",
        ),
        ("left unknown", "\\left\\foo x \\right)", "\\foo<i>x</i>)"),
        ("big braces", "\\bigl\\{ a \\bigr\\}", "{<i>a</i>}"),
        ("big brace", "\\big\\{ a \\big\\}", "{<i>a</i>}"),
        (
            "sizes",
            "\\bigl( x \\bigr) \\Big[ y \\Big] \\biggl\\langle z \\biggr\\rangle",
            "(<i>x</i>)[<i>y</i>]⟨<i>z</i>⟩",
        ),
        ("emoji delimiter", "\\left😀 x \\right)", "😀<i>x</i>)"),
        (
            "bigcup",
            "\\bigcup_{i=1}^{n} A_i",
            "⋃<sub><i>i</i> = 1</sub><sup><i>n</i></sup> <i>A</i><sub><i>i</i></sub>",
        ),
        (
            "bigcap",
            "\\bigcap_i B_i",
            "⋂<sub><i>i</i></sub> <i>B</i><sub><i>i</i></sub>",
        ),
        (
            "bigoplus",
            "\\bigoplus_k V_k",
            "⨁<sub><i>k</i></sub> <i>V</i><sub><i>k</i></sub>",
        ),
        (
            "bigvee bigwedge",
            "\\bigvee_i p_i \\bigwedge_j q_j",
            "⋁<sub><i>i</i></sub> <i>p</i><sub><i>i</i></sub>⋀<sub><i>j</i></sub> <i>q</i><sub><i>j</i></sub>",
        ),
        (
            "bigotimes bigodot",
            "\\bigotimes \\bigodot \\biguplus \\bigsqcup",
            "⨂⨀⨄⨆",
        ),
        ("bigstar", "\\bigstar", "★"),
        (
            "limits",
            "\\sum\\limits_{i=1}^{n} i",
            "∑<sub><i>i</i> = 1</sub><sup><i>n</i></sup> <i>i</i>",
        ),
        (
            "nolimits",
            "\\int\\nolimits_0^1 x",
            "∫<sub>0</sub><sup>1</sup> <i>x</i>",
        ),
        (
            "lim limits",
            "\\lim\\limits_{x \\to 0} f(x)",
            "lim<sub><i>x</i> → 0</sub> <i>f</i>(<i>x</i>)",
        ),
        (
            "displaystyle",
            "\\displaystyle\\int_0^1 x \\, dx",
            "∫<sub>0</sub><sup>1</sup> <i>x</i>&#8201;<i>dx</i>",
        ),
        (
            "textstyle",
            "\\textstyle \\frac{1}{2} \\scriptstyle x",
            "½<i>x</i>",
        ),
        ("emoji superscript", "x^😀", "<i>x</i><sup>😀</sup>"),
        (
            "double-struck subscript",
            "x_𝔸 + y^\\😀",
            "<i>x</i><sub>𝔸</sub> + <i>y</i><sup>😀</sup>",
        ),
    ]);
}

#[test]
fn render_fractions() {
    check_rendering(&[
        ("vulgar half", "\\frac{1}{2}", "½"),
        (
            "vulgar in text",
            "\\frac{1}{2} \\pi r^2",
            "½<i>π</i><i>r</i><sup>2</sup>",
        ),
        (
            "letters",
            "\\frac{a}{b}",
            "<sup><i>a</i></sup>&#8260;<sub><i>b</i></sub>",
        ),
        (
            "derivative",
            "\\frac{d}{dx}",
            "<sup><i>d</i></sup>&#8260;<sub><i>dx</i></sub>",
        ),
        (
            "commands",
            "\\frac{\\alpha}{\\beta}",
            "<sup><i>α</i></sup>&#8260;<sub><i>β</i></sub>",
        ),
        (
            "long numerator",
            "\\frac{x + 1}{y}",
            "(<i>x</i> + 1)&#8260;<i>y</i>",
        ),
        (
            "nested fraction",
            "\\frac{1}{x^2}",
            "1&#8260;(<i>x</i><sup>2</sup>)",
        ),
        ("dfrac", "\\dfrac{3}{4}", "¾"),
        (
            "binom",
            "\\binom{n}{k}",
            "(<sup><i>n</i></sup>&#8260;<sub><i>k</i></sub>)",
        ),
    ]);
}

#[test]
fn render_radicals_and_text() {
    check_rendering(&[
        (
            "square root",
            "\\sqrt{x}",
            "√<span style=\"text-decoration:overline\"><i>x</i></span>",
        ),
        (
            "cube root",
            "\\sqrt[3]{x}",
            "∛<span style=\"text-decoration:overline\"><i>x</i></span>",
        ),
        (
            "nth root",
            "\\sqrt[n]{x}",
            "√<sup><i>n</i></sup><span style=\"text-decoration:overline\"><i>x</i></span>",
        ),
        (
            "root of a fraction",
            "\\sqrt{\\frac{1}{2}}",
            "√<span style=\"text-decoration:overline\">½</span>",
        ),
        ("text", "\\text{jeśli } x > 0", "jeśli <i>x</i> &gt; 0"),
        (
            "text escapes",
            "\\text{<b>albo</b>}",
            "&lt;b&gt;albo&lt;/b&gt;",
        ),
        (
            "text escaped characters",
            "\\text{100\\% \\& \\$5 \\{ż\\}}",
            "100% &amp; $5 {ż}",
        ),
        (
            "operatorname",
            "\\operatorname{argmax} f",
            "argmax <i>f</i>",
        ),
        ("mathbf", "\\mathbf{v}", "<b>v</b>"),
        ("mathbb", "\\mathbb{R}^n", "ℝ<sup><i>n</i></sup>"),
        (
            "overline",
            "\\overline{AB}",
            "<span style=\"text-decoration:overline\"><i>AB</i></span>",
        ),
        ("vector", "\\vec{v}", "<i>v\u{20d7}</i>"),
        ("hat", "\\hat{x}", "<i>x\u{0302}</i>"),
        ("not equal", "\\not=", "≠"),
    ]);
}

#[test]
fn render_environments() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "pmatrix",
            "\\begin{pmatrix} 1 & 2 \\\\ 3 & 4 \\end{pmatrix}",
            "( 1&nbsp;&nbsp;2; 3&nbsp;&nbsp;4 )",
        ),
        (
            "bmatrix",
            "\\begin{bmatrix} a \\\\ b \\end{bmatrix}",
            "[ <i>a</i>; <i>b</i> ]",
        ),
        (
            "cases",
            "\\begin{cases} x & \\text{gdy } y > 0 \\\\ 0 \\end{cases}",
            "{ <i>x</i>, gdy <i>y</i> &gt; 0; 0 }",
        ),
        (
            "aligned display",
            "\\begin{aligned} a &= b \\\\ c &= d \\end{aligned}",
            "<i>a</i> = <i>b</i><br/><i>c</i> = <i>d</i>",
        ),
        (
            "array",
            "\\begin{array}{cc} 1 & 2 \\end{array}",
            "1&nbsp;&nbsp;2",
        ),
        (
            "array column braces",
            "\\begin{array}{@{}cc@{}} 1 & 2 \\end{array}",
            "1&nbsp;&nbsp;2",
        ),
        (
            "piecewise",
            "f(x) = \\left\\{ \\begin{array}{ll} 1 & x > 0 \\\\ 0 & x \\le 0 \\end{array} \\right.",
            "<i>f</i>(<i>x</i>) = {1&nbsp;&nbsp;<i>x</i> &gt; 0; 0&nbsp;&nbsp;<i>x</i> ≤ 0",
        ),
        (
            "escaped ampersand",
            "\\begin{matrix} a \\& b & c \\end{matrix}",
            "<i>a</i>&amp;<i>b</i>&nbsp;&nbsp;<i>c</i>",
        ),
        (
            "ampersand in text",
            "\\begin{matrix} \\text{A \\& B} & c \\end{matrix}",
            "A &amp; B&nbsp;&nbsp;<i>c</i>",
        ),
        (
            "nested matrix",
            "\\begin{matrix} \\begin{matrix} a \\end{matrix} & b \\end{matrix}",
            "<i>a</i>&nbsp;&nbsp;<i>b</i>",
        ),
        (
            "nested rows",
            "\\begin{pmatrix} \\begin{matrix} a \\\\ b \\end{matrix} & c \\\\ d & e \\end{pmatrix}",
            "( <i>a</i>; <i>b</i>&nbsp;&nbsp;<i>c</i>; <i>d</i>&nbsp;&nbsp;<i>e</i> )",
        ),
    ];
    for &(name, input, expected) in rows {
        let display = input.contains("aligned");
        assert_eq!(render_math(input, display), expected, "{name}: {input:?}");
    }
}

#[test]
fn unknown_stays_as_written() {
    // Nothing a note says may be lost: an unknown command, a stray brace and hostile
    // markup all come out as text, and only tags built by the renderer are emitted.
    assert_eq!(math("\\foo{1}"), "\\foo1");
    assert_eq!(math("a \\} b"), "<i>a</i>}<i>b</i>");
    // A stray brace vanishes, spaces as in LaTeX.
    assert_eq!(math("a } b"), "<i>a</i><i>b</i>");
    assert_eq!(
        math("<script>alert(1)</script>"),
        "&lt; <i>script</i> &gt; <i>alert</i>(1) &lt; /<i>script</i> &gt;"
    );
    assert_eq!(
        math("\\text{<img src=x onerror=y>}"),
        "&lt;img src=x onerror=y&gt;"
    );
    assert_eq!(math("100\\%"), "100%");
    // A command that only starts like \big is not a size command: it keeps the next character.
    assert_eq!(math("\\bigfoo x"), "\\bigfoo<i>x</i>");
}

#[test]
fn display_keeps_lines() {
    // A display formula may hold lines of its own; an inline one joins them.
    assert_eq!(
        display_math("a = b \\\\ c = d"),
        "<i>a</i> = <i>b</i><br/><i>c</i> = <i>d</i>"
    );
    assert_eq!(
        math("a = b \\\\ c = d"),
        "<i>a</i> = <i>b</i> <i>c</i> = <i>d</i>"
    );
}
