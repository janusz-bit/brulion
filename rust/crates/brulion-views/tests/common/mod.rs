//! Shared helpers of the views tests.
#![allow(dead_code)]

use brulion_index::query::{MAX_QUERY_LIMIT, QueryOptions, QueryView, parse_query};
use brulion_index::{VaultIndex, run_query};
use brulion_views::*;
use jiff::civil::{Date, date};

pub const TODAY: Date = date(2026, 10, 14);

pub fn lines(l: &[&str]) -> String {
    l.join("\n")
}

pub fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| (*x).to_owned()).collect()
}

/// A query's view as the app builds it (a calendar's query run with the largest limit).
pub fn view_of(index: &VaultIndex, source: &str, o: &ViewOptions) -> Result<ViewResult, String> {
    let q = parse_query(source).map_err(|e| e.english())?;
    let qo = QueryOptions {
        current_path: o.current_path.clone(),
        default_limit: if q.view == QueryView::Calendar {
            MAX_QUERY_LIMIT
        } else {
            o.default_limit
        },
        ..QueryOptions::default()
    };
    let r = run_query(&q, index, o.today, o.week_start, &qo);
    build_query_view(&q, &r, index, o)
}

pub fn labels(v: &ViewResult) -> Vec<String> {
    v.columns.iter().map(|c| c.label.clone()).collect()
}

pub fn column(v: &ViewResult, c: usize) -> Vec<String> {
    v.rows.iter().map(|r| r.cells[c].markdown.clone()).collect()
}

pub fn paths(v: &ViewResult) -> Vec<String> {
    v.rows.iter().map(|r| r.path.clone()).collect()
}
