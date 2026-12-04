// tests/core/markdown/tst_markdown_tokens.cpp — the functions on inline masking
// (`maskInlineCode` of inline.h and the `maskInline` it is): maskCodeSpans, maskLeavesUnmatched,
// maskComments, maskPairsRuns, maskIsLinear. The token functions of that file are in tokens.rs.
//
// A masked multi-byte character becomes one space per byte (the C++: per UTF-16 unit), so the
// lengths of masked non-ASCII text are bytes here.

use std::time::{Duration, Instant};

use brulion_markdown::lines::{MaskOptions, mask_inline};
use brulion_markdown::mask_inline_code;

fn sp(n: usize) -> String {
    " ".repeat(n)
}

fn mask(s: &str) -> String {
    mask_inline(s, MaskOptions::default())
}

#[test]
fn mask_code_spans() {
    let s = "a `#x` b ``c ` d`` e";
    let m = mask(s);
    assert_eq!(m.len(), s.len());
    assert_eq!(m, format!("a {} b {} e", sp(4), sp(9)));
}

#[test]
fn mask_leaves_unmatched() {
    assert_eq!(mask("a ` b #tag"), "a ` b #tag");
    assert_eq!(mask("50%% off #sale"), "50%% off #sale");
    assert_eq!(mask("<!-- open"), "<!-- open");
}

#[test]
fn mask_comments() {
    assert_eq!(mask("x %%[[hidden]]%% y"), format!("x {} y", sp(14)));
    assert_eq!(mask("a <!-- #c --> b"), format!("a {} b", sp(11)));
    assert_eq!(
        mask("a %%one\ntwo%% b"),
        format!("a {}\n{} b", sp(5), sp(5))
    );
    assert_eq!(
        mask_inline(
            "x %%c%% `y`",
            MaskOptions {
                comments: false,
                html_comments: true
            }
        ),
        format!("x %%c%% {}", sp(3))
    );
    assert_eq!(
        mask("\\`not code\\` `code`"),
        format!("\\`not code\\` {}", sp(6))
    );
    assert_eq!(mask("`%%` real %%c%%"), format!("{} real {}", sp(4), sp(5)));
    // The C++ expects "ą     ł" (`ę` masked to 3 units); ę is 2 bytes: 4 spaces for the span.
    assert_eq!(mask_inline_code("ą `ę` ł"), format!("ą {} ł", sp(4)));
}

#[test]
fn mask_pairs_runs() {
    assert_eq!(
        mask("`a` ``b`` `c`` d`"),
        format!("{} {} {}", sp(3), sp(5), sp(7))
    );
    assert_eq!(mask("``x` y``"), sp(8));
}

#[test]
fn mask_is_linear() {
    let s = format!("`{}``{}", " x ".repeat(20000), " y".repeat(20000));
    let mut runs = String::new();
    for k in 0..1500 {
        if k > 0 {
            runs.push_str(" x ");
        }
        runs.push_str(&"`".repeat(k + 1));
    }
    let t = Instant::now();
    mask(&s);
    let m = mask(&runs);
    let limit = Duration::from_millis(if cfg!(debug_assertions) { 20000 } else { 4000 });
    assert!(t.elapsed() < limit, "{:?}", t.elapsed());
    assert_eq!(m, runs); // no run has a partner of the same length
}
