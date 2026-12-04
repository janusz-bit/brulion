//! Page scopes and calc block discovery (`tests/core/calc/tst_calc_pagescope.cpp`).

mod common;

use std::time::{Duration, Instant};

use brulion_calc::{CalcBlock, PageCalc, Scope, Value, find_calc_blocks, page_scope};
use common::{EN, PL, inl_with};

const PAGE: &str = concat!(
    "---\n",                   // 0
    "title: Budżet domowy\n",  // 1
    "vat: 23%\n",              // 2
    "kurs-eur: 4,30\n",        // 3
    "tags: [dom]\n",           // 4
    "---\n",                   // 5
    "cena:: 100 zł\n",         // 6
    "- ilość:: 3\n",           // 7
    "```calc\n",               // 8
    "razem = cena * ilość\n",  // 9
    "```\n",                   // 10
    "Tekst `= razem + vat`\n", // 11
    "```js\n",                 // 12
    "x:: 5\n",                 // 13
    "```\n",                   // 14
    "```calc\n",               // 15
    "po = 1\n",                // 16
    "```",                     // 17
);

fn scope(page: &str) -> Scope {
    page_scope(page, None, PL)
}

fn scope_upto(page: &str, line: usize) -> Scope {
    page_scope(page, Some(line), PL)
}

fn num(s: &Scope, name: &str) -> Option<f64> {
    s.number(name)
}

#[test]
fn collects_everything() {
    let scope = scope(PAGE);
    assert_eq!(num(&scope, "vat"), Some(0.23));
    assert_eq!(num(&scope, "kurs_eur"), Some(4.3));
    assert_eq!(num(&scope, "cena"), Some(100.0));
    assert_eq!(num(&scope, "ilość"), Some(3.0));
    assert_eq!(num(&scope, "razem"), Some(300.0));
    assert_eq!(num(&scope, "po"), Some(1.0));
    assert!(!scope.contains("title"));
    assert!(!scope.contains("tags"));
    assert!(!scope.contains("x"));
}

#[test]
fn feeds_inline_calculations() {
    let scope = scope_upto(PAGE, 11);
    assert_eq!(inl_with("razem + vat", PL, &scope), "369 zł");
    assert_eq!(inl_with("kurs_eur * 10", PL, &scope), "43");
    assert_eq!(scope.formatted("vat", PL), "23%");
    assert_eq!(scope.formatted("cena", PL), "100 zł");
}

#[test]
fn only_blocks_ending_before_the_line() {
    assert!(!scope_upto(PAGE, 11).contains("po"));
    assert!(!scope_upto(PAGE, 10).contains("razem"));
    assert_eq!(num(&scope_upto(PAGE, 11), "razem"), Some(300.0));
    assert!(!scope_upto(PAGE, 7).contains("ilość"));
    assert_eq!(num(&scope_upto(PAGE, 0), "vat"), Some(0.23));
}

#[test]
fn document_order_later_wins() {
    let scope = scope("a:: 1\n```calc\nb = a + 1\na = 10\n```\n```calc\nc = a + b\n```");
    assert_eq!(num(&scope, "a"), Some(10.0));
    assert_eq!(num(&scope, "b"), Some(2.0));
    assert_eq!(num(&scope, "c"), Some(12.0));
}

#[test]
fn unclosed_fences() {
    assert_eq!(num(&scope("```calc\na = 1"), "a"), Some(1.0));
    assert!(!scope_upto("```calc\na = 1", 1).contains("a"));
    assert!(!scope_upto("```calc\na = 1", 100).contains("a"));
}

#[test]
fn fence_variants() {
    assert_eq!(num(&scope("- ```calc\n  a = 2\n  ```"), "a"), Some(2.0));
    assert_eq!(num(&scope("~~~calc\nb = 3\n~~~"), "b"), Some(3.0));
    assert_eq!(num(&scope("```Calc title\nc = 4\n```"), "c"), Some(4.0));
    assert_eq!(
        num(&scope("````calc\nd = 5\n```\nd = 6\n````"), "d"),
        Some(6.0)
    );
    assert_eq!(num(&scope("1. ```calc\n   e = 7\n   ```"), "e"), Some(7.0));
    assert_eq!(num(&scope("```calc\r\nf = 8\r\n```\r\n"), "f"), Some(8.0));
}

#[test]
fn other_fences_and_broken_lines() {
    let scope = scope("```python\nx = 1\n```\n```calc\ny = 1\nbad +\nz = y + 1\n```");
    assert!(!scope.contains("x"));
    assert_eq!(num(&scope, "y"), Some(1.0));
    assert_eq!(num(&scope, "z"), Some(2.0));
}

#[test]
fn property_values() {
    let scope = scope(
        "---\nkwota: \"1 234,50 zł\"\nliczba: 7\nnazwa: abc\n---\nstawka-godzinowa:: 85,5\nopis:: tekst",
    );
    assert_eq!(num(&scope, "kwota"), Some(1234.5));
    assert_eq!(scope.formatted("kwota", PL), "1234,50 zł");
    assert_eq!(num(&scope, "liczba"), Some(7.0));
    assert_eq!(num(&scope, "stawka_godzinowa"), Some(85.5));
    assert!(!scope.contains("nazwa"));
    assert!(!scope.contains("opis"));
}

#[test]
fn locale() {
    assert_eq!(num(&page_scope("x:: 1,500", None, EN), "x"), Some(1500.0));
    assert_eq!(num(&page_scope("x:: 1,500", None, PL), "x"), Some(1.5));
}

#[test]
fn unterminated_frontmatter() {
    let scope = scope("---\na: 1\nb:: 2");
    assert_eq!(num(&scope, "b"), Some(2.0));
    assert!(!scope.contains("a"));
}

#[test]
fn never_throws() {
    for page in [
        "",
        "---",
        "```calc",
        "```calc\n```",
        "a:: ",
        "::",
        "- ```calc\n  1 +\n  ```",
        "---\n---",
        "```\n```calc\n```",
        "x::5",
        "żółć:: 3,5 zł",
    ] {
        scope(page);
    }
    assert_eq!(num(&scope("żółć:: 3,5 zł"), "żółć"), Some(3.5));
}

#[test]
fn lower_case_aliases() {
    let s = scope("Cena:: 5\nVAT-Stawka:: 23%");
    assert_eq!(num(&s, "Cena"), Some(5.0));
    assert_eq!(num(&s, "cena"), Some(5.0));
    assert_eq!(num(&s, "VAT_Stawka"), Some(0.23));
    assert_eq!(num(&s, "vat_stawka"), Some(0.23));
    assert_eq!(inl_with("cena * (1 + vat_stawka)", PL, &s), "6,15");
    let both = scope("cena:: 1\nCena:: 2");
    assert_eq!(num(&both, "cena"), Some(1.0));
    assert_eq!(num(&both, "Cena"), Some(2.0));
    let updated = scope("Cena:: 1\nCena:: 2");
    assert_eq!(num(&updated, "cena"), Some(2.0));
}

#[test]
fn every_line_matches_a_fresh_evaluation() {
    let page = [
        "a:: 1",
        "```calc",
        "b = a + 1",
        "```",
        "c:: 3",
        "```calc",
        "a = 10",
        "d = a + b",
        "```",
        "```calc",
        "e = 5",
    ]
    .join("\n");
    assert!(scope_upto(&page, 0).names().is_empty());
    assert_eq!(scope_upto(&page, 1).names(), ["a"]);
    assert_eq!(scope_upto(&page, 3).names(), ["a"]);
    assert_eq!(scope_upto(&page, 4).names(), ["a", "ans", "b"]);
    assert_eq!(scope_upto(&page, 5).names(), ["a", "ans", "b", "c"]);
    let at9 = scope_upto(&page, 9);
    assert_eq!(at9.names(), ["a", "ans", "b", "c", "d"]);
    assert_eq!(num(&at9, "a"), Some(10.0));
    assert_eq!(num(&at9, "ans"), Some(12.0));
    assert_eq!(scope_upto(&page, 100), at9);
    let all = scope(&page);
    assert_eq!(num(&all, "ans"), Some(5.0));
    assert_eq!(num(&all, "e"), Some(5.0));
    // The same through PageCalc directly.
    let calc = PageCalc::new(&page, PL);
    assert_eq!(calc.scope_at(Some(9)), at9);
    assert_eq!(calc.scope_at(None), all);
}

#[test]
fn cached_pages_are_independent() {
    let page = "```calc\nx = 2 zł\n```";
    let mut a = scope(page);
    a.set("x", Value::number(99.0));
    let b = scope(page);
    assert_eq!(num(&b, "x"), Some(2.0));
    assert_eq!(inl_with("x * 2", PL, &b), "4 zł");
    assert!(!scope_upto(page, 0).contains("x"));
    assert_eq!(num(&page_scope(page, None, EN), "x"), Some(2.0));
}

#[test]
fn many_inline_positions_are_cheap() {
    let mut parts = Vec::new();
    for b in 0..40 {
        parts.push("```calc".to_string());
        for k in 0..8 {
            parts.push(format!("v{b}_{k} = {k} * 2 + {b}"));
        }
        parts.push("```".into());
        parts.push("tekst `= v0_1`".into());
    }
    let page = parts.join("\n");
    let started = Instant::now();
    scope_upto(&page, 5);
    let first = started.elapsed();
    let started = Instant::now();
    for line in 0..parts.len() {
        scope_upto(&page, line);
    }
    let all = started.elapsed();
    assert!(
        all < first * 20 + Duration::from_millis(500),
        "first {first:?}, all {all:?}"
    );
    let scope = scope_upto(&page, parts.len());
    assert_eq!(num(&scope, "v39_7"), Some(53.0));
    assert_eq!(num(&scope, "v0_1"), Some(2.0));
}

fn property_lines() -> Vec<String> {
    (0..5000)
        .flat_map(|i| [format!("- blok {i}"), format!("  wartosc_{i}:: {i}")])
        .collect()
}

#[test]
fn thousands_of_properties() {
    let page = property_lines().join("\n");
    let started = Instant::now();
    let calc = PageCalc::new(&page, PL);
    assert_eq!(calc.scope_at(None).number("wartosc_4999"), Some(4999.0));
    assert_eq!(calc.scope_at(Some(3)).names(), ["wartosc_0"]);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn many_blocks_and_properties_scale() {
    // Each block end records only what the block assigned (not every variable of the page).
    let mut lines = property_lines();
    for b in 0..1000 {
        lines.push("```calc".into());
        lines.push(format!("v{b} = {b} * 2; w{b} = 1"));
        lines.push("```".into());
    }
    let page = lines.join("\n");
    let started = Instant::now();
    let calc = PageCalc::new(&page, PL);
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    let all = calc.scope_at(None);
    assert_eq!(all.number("v999"), Some(1998.0));
    assert_eq!(all.number("w999"), Some(1.0)); // not only the last assignment
    assert_eq!(all.number("ans"), Some(1.0));
    assert_eq!(all.len(), 5000 + 2000 + 1);
    let early = calc.scope_at(Some(10000 + 4)); // after the first block
    assert_eq!(early.number("w0"), Some(1.0));
    assert!(!early.contains("v1"));
}

#[test]
fn concurrent_calls_are_safe() {
    // The page cache is shared by all threads (e.g. rendering on a worker thread).
    let pages: Vec<String> = (0..24)
        .map(|p| format!("cena:: {p}\n```calc\nx = cena * 2\nf(a) = a + x\n```\n`= f(1)`"))
        .collect();
    let wrong = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for t in 0..4 {
            let (pages, wrong) = (&pages, &wrong);
            s.spawn(move || {
                for i in 0..300 {
                    let p = (i * 7 + t) % pages.len();
                    let scope = scope_upto(&pages[p], 5);
                    if inl_with("f(1)", PL, &scope) != (2 * p + 1).to_string() {
                        wrong.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            });
        }
    });
    assert_eq!(wrong.into_inner(), 0);
}

// --- find_calc_blocks ---------------------------------------------------------------------------

fn block(
    start_line: usize,
    end_line: usize,
    content_start_line: usize,
    source: &str,
    closed: bool,
) -> CalcBlock {
    CalcBlock {
        start_line,
        end_line,
        content_start_line,
        source: source.into(),
        closed,
    }
}

#[test]
fn finds_blocks() {
    let blocks = find_calc_blocks(PAGE);
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0], block(8, 10, 9, "razem = cena * ilość", true));
    assert_eq!(blocks[1], block(15, 17, 16, "po = 1", true));
}

#[test]
fn removes_fence_indentation() {
    assert_eq!(
        find_calc_blocks("- ```calc\n  a = 1\n    b = 2\n  ```")[0].source,
        "a = 1\n  b = 2"
    );
}

#[test]
fn reports_unclosed_blocks() {
    let blocks = find_calc_blocks("x\n```calc\n1 + 1\n");
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0], block(1, 3, 2, "1 + 1\n", false));
}

#[test]
fn ignores_inline_backticks_and_other_languages() {
    assert!(find_calc_blocks("```calc` nope\n```js\n```calc\n```").is_empty());
    assert!(find_calc_blocks("``calc\n1\n``").is_empty());
    assert!(find_calc_blocks("```calculator\n1\n```").is_empty());
}
