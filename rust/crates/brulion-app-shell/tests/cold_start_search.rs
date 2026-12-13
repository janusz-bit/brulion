//! Opening a notebook leaves its full-text index for later (a cold start waits for the open):
//! a search builds what is missing on the spot, and `AppShell::warm_search_index` builds the
//! rest in small steps once the app is up.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_app_shell::{AppShell, PlatformKind, SearchQueryResult, ShellConfig, UiLanguage};
use brulion_host::Clock;
use brulion_vault::memfs::MemFs;
use jiff::civil::{DateTime, date};
use serde_json::json;

/// Every read of the monotonic clock moves it on by a millisecond, so a time budget runs out.
struct TickingClock(AtomicU64);

impl Clock for TickingClock {
    fn now_utc_ms(&self) -> i64 {
        1_797_163_200_000
    }

    fn now_local(&self) -> DateTime {
        date(2026, 12, 13).at(9, 0, 0, 0)
    }

    fn monotonic_ms(&self) -> u64 {
        self.0.fetch_add(1, Ordering::Relaxed)
    }
}

const NOTES: usize = 40;

fn notebook() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    for i in 0..NOTES {
        fs.write_file(
            &format!("/vault/Notatka {i} zażółć.md"),
            format!("# Notatka {i}\n- Gęślą jaźń numer {i}\n- wspólne słowo kaczeńce\n").as_bytes(),
            None,
        );
    }
    fs
}

fn open_shell(fs: &MemFs) -> AppShell {
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::new(TickingClock(AtomicU64::new(10_000))),
        ShellConfig {
            platform: PlatformKind::Android,
            language: UiLanguage::Pl,
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");
    shell
}

fn pending(shell: &AppShell) -> usize {
    shell
        .active_index()
        .expect("a notebook is open")
        .pending_search_documents()
}

fn search_titles(shell: &mut AppShell, query: &str) -> Vec<String> {
    let res: SearchQueryResult = serde_json::from_value(
        shell
            .handle_rpc("search.query", json!({ "query": query }))
            .expect("search.query"),
    )
    .expect("SearchQueryResult");
    let mut titles: Vec<String> = res.results.into_iter().map(|r| r.page_title).collect();
    titles.sort();
    titles.dedup();
    titles
}

#[test]
fn opening_a_notebook_leaves_the_full_text_index_for_later() {
    let fs = notebook();
    let shell = open_shell(&fs);
    assert_eq!(
        pending(&shell),
        NOTES,
        "the open must not build every note's full-text document (cold start)"
    );
}

#[test]
fn a_search_right_after_opening_finds_every_note() {
    let fs = notebook();
    let mut shell = open_shell(&fs);
    let titles = search_titles(&mut shell, "kaczeńce");
    assert_eq!(titles.len(), NOTES, "{titles:?}");
    assert_eq!(pending(&shell), 0, "the search built what was missing");
    let titles = search_titles(&mut shell, "Notatka 7");
    assert_eq!(titles, vec!["Notatka 7 zażółć"]);
}

#[test]
fn warming_in_small_steps_completes_the_index_with_the_same_results() {
    let fs = notebook();
    let mut warmed = open_shell(&fs);
    let mut steps = 0;
    while warmed.warm_search_index(3) {
        steps += 1;
        assert!(steps <= NOTES, "every step builds at least one document");
    }
    assert!(
        steps > 1,
        "a small budget spreads the work over several steps"
    );
    assert_eq!(pending(&warmed), 0);
    assert!(!warmed.warm_search_index(3), "nothing left to do");

    let mut lazy = open_shell(&fs);
    for query in ["kaczeńce", "gęślą", "zażółć", "Notatka 12"] {
        assert_eq!(
            search_titles(&mut warmed, query),
            search_titles(&mut lazy, query),
            "{query}"
        );
    }
}

#[test]
fn warming_without_a_notebook_does_nothing() {
    let mut shell = AppShell::new(
        Arc::new(MemFs::new()),
        Arc::new(TickingClock(AtomicU64::new(0))),
        ShellConfig::default(),
    );
    assert!(!shell.warm_search_index(5));
}
