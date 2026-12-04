//! `inlineexpr.h`: the inline expressions of a note (`` `= …` `` code spans), replacing them and
//! escaping plain text as Markdown. No `tst_markdown_*.cpp` tests these functions directly (the
//! C++ reaches them through the exporter's tests): the expected values below are what the C++
//! (`findInlineExpressions`, `replaceInlineExpressions`, `escapedMarkdownText`) gives for the same
//! notes — offsets converted to bytes.

use brulion_markdown::{
    InlineExpression, escaped_markdown_text, find_inline_expressions, replace_inline_expressions,
};

/// The expressions as "from..to line [expression]" lines.
fn found(note: &str) -> Vec<String> {
    find_inline_expressions(note)
        .iter()
        .map(|e| format!("{}..{} {} [{}]", e.from, e.to, e.line, e.expression))
        .collect()
}

/// Every other expression (the first, third…) replaced by `<expression>`; the others kept.
fn replaced(note: &str) -> String {
    let mut n = 0;
    replace_inline_expressions(note, |e: &InlineExpression| {
        n += 1;
        (n % 2 == 1).then(|| format!("<{}>", e.expression))
    })
}

#[test]
fn finds_and_replaces_inline_expressions() {
    let rows: &[(&str, &str, &[&str], &str)] = &[
        (
            "one expression",
            "Cena: `= cena * 2` zł",
            &["6..18 0 [cena * 2]"],
            "Cena: <cena * 2> zł",
        ),
        (
            "empty and plain code spans are none",
            "Zażółć `=gęślą` i `= ` i `x = 1`\n- `= suma(ą)` 😀 `=b`",
            &["11..22 0 [gęślą]", "42..54 1 [suma(ą)]", "60..64 1 [b]"],
            "Zażółć <gęślą> i `= ` i `x = 1`\n- `= suma(ą)` 😀 <b>",
        ),
        (
            "fenced code",
            "```\n`= w kodzie`\n```\n`= po kodzie`",
            &["21..34 3 [po kodzie]"],
            "```\n`= w kodzie`\n```\n<po kodzie>",
        ),
        (
            "a list item's tilde fence",
            "- ~~~\n`= a`\n  ~~~  \n`= b`",
            &["20..25 3 [b]"],
            "- ~~~\n`= a`\n  ~~~  \n<b>",
        ),
        (
            "comment",
            "%% `= w komentarzu` %% `= c`",
            &["23..28 0 [c]"],
            "%% `= w komentarzu` %% <c>",
        ),
        (
            "double backticks",
            "``= x ` y`` i `=   `",
            &["0..11 0 [x ` y]"],
            "<x ` y> i `=   `",
        ),
        (
            "CRLF line endings",
            "a\r\n`= d`\r\n",
            &["3..8 1 [d]"],
            "a\r\n<d>\r\n",
        ),
        (
            "none",
            "Plain *text* [link](x) #tag $5 <b> ~x~ =y | ! {z} %%\nnowa\rlinia\\",
            &[],
            "Plain *text* [link](x) #tag $5 <b> ~x~ =y | ! {z} %%\nnowa\rlinia\\",
        ),
        ("empty note", "", &[], ""),
    ];
    for &(name, note, expressions, replacement) in rows {
        assert_eq!(found(note), expressions, "{name}");
        assert_eq!(replaced(note), replacement, "{name}");
        // Nothing replaced: the note byte for byte.
        assert_eq!(replace_inline_expressions(note, |_| None), note, "{name}");
    }
}

#[test]
fn escapes_markdown_text() {
    let rows: &[(&str, &str)] = &[
        ("Cena: `= cena * 2` zł", "Cena: \\`\\= cena \\* 2\\` zł"),
        (
            "Plain *text* [link](x) #tag $5 <b> ~x~ =y | ! {z} %%\nnowa\rlinia\\",
            "Plain \\*text\\* \\[link\\](x) \\#tag \\$5 \\<b\\> \\~x\\~ \\=y \\| \\! \\{z\\} \\%\\% nowa linia\\\\",
        ),
        ("a\r\n`= d`\r\n", "a  \\`\\= d\\`  "),
        ("_ąę_ 😀", "\\_ąę\\_ 😀"),
        ("", ""),
    ];
    for &(text, expected) in rows {
        assert_eq!(escaped_markdown_text(text), expected, "{text:?}");
    }
}
