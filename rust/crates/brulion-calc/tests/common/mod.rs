//! Shared helpers of the calc tests (`tests/core/calc/calctest.h`).
#![allow(dead_code)]

use brulion_calc::{CalcLineResult, CalcLocale, Scope, evaluate_calc, evaluate_inline};

pub const PL: CalcLocale = CalcLocale::Polish;
pub const EN: CalcLocale = CalcLocale::English;
pub const DE: CalcLocale = CalcLocale::German;

/// "value", "!error" or "" (nothing shown) for one result.
pub fn show(r: &CalcLineResult) -> String {
    if r.has_error() {
        format!("!{}", r.error)
    } else {
        r.value.clone()
    }
}

/// show() of every line of a calc block (fresh scope).
pub fn results_in(source: &str, locale: CalcLocale) -> Vec<String> {
    let mut scope = Scope::default();
    evaluate_calc(source, &mut scope, locale)
        .iter()
        .map(show)
        .collect()
}

pub fn results(source: &str) -> Vec<String> {
    results_in(source, PL)
}

/// show() of the last line of a calc block.
pub fn last_in(source: &str, locale: CalcLocale) -> String {
    results_in(source, locale).pop().unwrap_or_default()
}

pub fn last(source: &str) -> String {
    last_in(source, PL)
}

/// show() of an inline calculation.
pub fn inl_with(expression: &str, locale: CalcLocale, scope: &Scope) -> String {
    show(&evaluate_inline(expression, scope, locale))
}

pub fn inl_in(expression: &str, locale: CalcLocale) -> String {
    inl_with(expression, locale, &Scope::default())
}

pub fn inl(expression: &str) -> String {
    inl_in(expression, PL)
}

/// '_' replaced by a no-break space (expected Polish groupings: "24_691").
pub fn nb(s: &str) -> String {
    s.replace('_', "\u{00A0}")
}

/// A list of strings.
pub fn sl(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}
