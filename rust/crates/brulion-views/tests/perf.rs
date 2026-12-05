//! tst_views_perf.cpp ported: database views on a large notebook (docs/PERFORMANCE.md "Database
//! views") — property filters, a board's groups and a base over 4000 notes stay within their
//! budgets, and a QueryCache brings a property query up to date after one edit for a fraction of
//! a full run. Medians of wall-clock times (Rust has no portable CPU clock); the budgets are the
//! C++'s, so a loaded machine still passes.

mod common;

use std::time::Instant;

use brulion_dataview::English;
use brulion_index::query::{DEFAULT_QUERY_LIMIT, QueryOptions, parse_query};
use brulion_index::{QueryCache, VaultConfig, VaultIndex, run_query};
use brulion_views::*;
use common::TODAY;
use jiff::civil::{Weekday, datetime};

const NOTES: usize = 4000;

fn note(i: usize) -> String {
    const STATUSES: [&str; 4] = ["planowany", "w toku", "zrobione", "wstrzymany"];
    format!(
        "---\nstatus: {}\nkoszt: {}\ntermin: 2026-{:02}-{:02}\ntags: [{}]\nwłaściciel: \"[[Osoba {}]]\"\n---\n\
         # Notatka {i}\n\n- [ ] Zadanie {i} 📅 2026-10-{:02}\n  etap:: {}\n- Treść o żółwiach i #dom\n",
        STATUSES[i % 4],
        i * 7 % 1000,
        10 + i % 3,
        1 + i % 28,
        if i.is_multiple_of(5) {
            "projekt"
        } else {
            "notatka"
        },
        i % 20,
        1 + i % 28,
        if i % 2 == 1 { "zakupy" } else { "montaż" },
    )
}

fn notebook() -> VaultIndex {
    let mut index = VaultIndex::new(VaultConfig::default());
    for i in 0..NOTES {
        index.update(&format!("Notatki/{i:05}.md"), &note(i));
    }
    for i in 0..20 {
        index.update(&format!("Ludzie/Osoba {i}.md"), "Osoba.");
    }
    index
}

fn ms(work: &mut dyn FnMut(), runs: usize) -> u128 {
    let mut samples: Vec<u128> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            work();
            t.elapsed().as_micros()
        })
        .collect();
    samples.sort_unstable();
    samples[samples.len() / 2] / 1000
}

fn run(q: &brulion_index::query::Query, index: &VaultIndex) -> brulion_index::query::QueryResult {
    run_query(q, index, TODAY, Weekday::Monday, &QueryOptions::default())
}

#[test]
fn property_filters_stay_close() {
    let index = notebook();
    let plain = parse_query("type:pages tag:projekt").expect("query");
    let props = parse_query(
        "type:pages koszt::>500 status::\"w toku\",planowany właściciel::[[Osoba 1]] sort:-koszt",
    )
    .expect("query");
    let mut total = 0;
    let plain_ms = ms(&mut || total = run(&plain, &index).total, 3);
    assert_eq!(total, NOTES / 5);
    let props_ms = ms(&mut || total = run(&props, &index).total, 3);
    assert!(total > 0);
    println!(
        "tag filter {plain_ms} ms, three property filters and a property sort {props_ms} ms ({NOTES} notes)"
    );
    assert!(props_ms <= 4000, "{props_ms}");
    assert!(
        props_ms <= plain_ms.max(10) * 12,
        "{props_ms} vs {plain_ms}"
    );
}

#[test]
fn cache_follows_one_edit() {
    let mut index = notebook();
    let q = parse_query("type:tasks etap::zakupy koszt::<300 group:status::").expect("query");
    let options = QueryOptions::default();
    let mut cache = QueryCache::new();
    cache.update(&q, &index, TODAY, Weekday::Monday, &options);
    let mut edits = Vec::new();
    for round in 0..5 {
        let extra = if round % 2 == 1 { "\nDopisek." } else { "" };
        index.update("Notatki/00007.md", &(note(7) + extra));
        let t = Instant::now();
        cache.update(&q, &index, TODAY, Weekday::Monday, &options);
        edits.push(t.elapsed().as_micros());
    }
    edits.sort_unstable();
    let edit = edits[edits.len() / 2];
    let full = ms(
        &mut || {
            run(&q, &index);
        },
        3,
    ) * 1000;
    println!("after one edit {edit} µs, a full run {full} µs");
    assert_eq!(cache.result(&index).total, run(&q, &index).total);
    assert!(edit <= full / 4 + 2000, "{edit} vs {full}");
}

#[test]
fn board_and_base_stay_within_budget() {
    let index = notebook();
    let board = parse_query("type:pages view:board group:status sort:-koszt").expect("query");
    let o = ViewOptions {
        today: TODAY,
        now: Some(datetime(2026, 10, 14, 10, 0, 0, 0)),
        ..ViewOptions::default()
    };
    let mut rows = 0;
    let board_ms = ms(
        &mut || {
            let r = run(&board, &index);
            rows = build_query_view(&board, &r, &index, &o)
                .expect("view")
                .rows
                .len();
        },
        3,
    );
    assert_eq!(rows, DEFAULT_QUERY_LIMIT);
    let base = parse_base(
        "filters:\n  and:\n    - file.hasTag(\"projekt\")\n    - 'status != \"zrobione\"'\nformulas:\n\
         \x20 brutto: \"koszt * 1.23\"\nviews:\n  - type: table\n    order: [file.name, status, koszt, \
         formula.brutto]\n    sort:\n      - property: koszt\n        direction: DESC\n    summaries:\n\
         \x20     koszt: Sum\n",
        &English,
    )
    .expect("base");
    let mut total = 0;
    let base_ms = ms(
        &mut || {
            let v = run_base(&base, 0, &index, &o).expect("view");
            rows = v.rows.len();
            total = v.total;
        },
        3,
    );
    assert_eq!(total, NOTES / 5 * 3 / 4);
    assert_eq!(rows, DEFAULT_QUERY_LIMIT);
    println!("a board of {NOTES} notes {board_ms} ms, a base over {NOTES} notes {base_ms} ms");
    assert!(board_ms <= 6000, "{board_ms}");
    assert!(base_ms <= 12000, "{base_ms}");
}
