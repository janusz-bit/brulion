//! Tests for search precision (no fuzzy false positives when literal/folded matches exist,
//! fuzzy fallback preserved for genuine typos) and Logseq-style parent-block breadcrumbs.

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, SearchQueryResult, ShellConfig, UiLanguage};
use brulion_host::Clock;
use brulion_vault::memfs::MemFs;
use jiff::civil::{DateTime, date};
use serde_json::json;

struct FixedClock;

impl Clock for FixedClock {
    fn now_utc_ms(&self) -> i64 {
        1_797_163_200_000
    }

    fn now_local(&self) -> DateTime {
        date(2026, 12, 13).at(9, 0, 0, 0)
    }

    fn monotonic_ms(&self) -> u64 {
        10_000
    }
}

fn open_shell(fs: &MemFs) -> AppShell {
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::new(FixedClock),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            backups_folder: Some("/backups".into()),
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");
    shell
}

fn search(shell: &mut AppShell, query: &str) -> SearchQueryResult {
    serde_json::from_value(
        shell
            .handle_rpc("search.query", json!({ "query": query }))
            .expect("search.query"),
    )
    .expect("SearchQueryResult")
}

#[test]
fn search_zolc_drops_fuzzy_zolw_false_positive_and_matches_all_three_zolc_pages() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.mkdir_p("/backups");

    fs.write_file(
        "/vault/Remont domu.md",
        "# Remont domu\n- Odcień farby: Żółć\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/2026-12-13.md",
        "- Poranny przegląd dnia\n  - Test czcionki: zażółć gęślą jaźń\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Żółw.md",
        "# Żółw\n- Notatka o żółwiu i frazie zażółć.\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Pomysły.md",
        "# Pomysły\n- Zobacz też [[Żółw]] w ogrodzie.\n".as_bytes(),
        None,
    );

    let mut shell = open_shell(&fs);
    let res = search(&mut shell, "zolc");

    let page_ids: Vec<&str> = res.results.iter().map(|r| r.page_id.as_str()).collect();
    assert_eq!(
        page_ids.len(),
        3,
        "expected exactly the 3 żółć/zażółć pages, got: {page_ids:?}"
    );
    assert_eq!(
        page_ids[0], "Remont domu.md",
        "exact literal BM25+ match should rank first"
    );
    assert!(page_ids.contains(&"2026-12-13.md"));
    assert!(page_ids.contains(&"Żółw.md"));
    assert!(
        !page_ids.contains(&"Pomysły.md"),
        "Pomysły.md only mentions [[Żółw]] and must never match 'zolc'"
    );

    let journal_hit = res
        .results
        .iter()
        .find(|r| r.page_id == "2026-12-13.md")
        .expect("2026-12-13.md hit");
    assert!(
        journal_hit.snippet.starts_with("Poranny przegląd dnia › "),
        "expected parent-block breadcrumb on 2026-12-13.md hit, got: {:?}",
        journal_hit.snippet
    );
}

#[test]
fn search_typo_remnot_still_finds_remont_domu_via_fuzzy_fallback() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.mkdir_p("/backups");

    fs.write_file(
        "/vault/Remont domu.md",
        "# Remont domu\n- Odcień farby: Żółć\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Pomysły.md",
        "# Pomysły\n- Zobacz też [[Żółw]]\n".as_bytes(),
        None,
    );

    let mut shell = open_shell(&fs);
    let res = search(&mut shell, "remnot");

    assert!(
        res.results.iter().any(|r| r.page_id == "Remont domu.md"),
        "genuine typo 'remnot' must still find 'Remont domu.md', got: {:?}",
        res.results.iter().map(|r| &r.page_id).collect::<Vec<_>>()
    );
}

#[test]
fn search_nested_blocks_prepend_logseq_parent_breadcrumbs_across_bm25_fuzzy_and_operator_paths() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    fs.mkdir_p("/backups");

    fs.write_file(
        "/vault/journals/2026-12-13.md",
        concat!(
            "---\n",
            "tags: [dziennik]\n",
            "---\n",
            "- Poranny przegląd dnia\n",
            "  - Zadzwonić do hurtowni w Łodzi po płytki\n",
            "- Poziom zero bardzo ogólny\n",
            "  - **Logistyka** [[Remont]] etap pierwszy\n",
            "    - Bardzo długi nagłówek bloku nadrzędnego przekraczający limit czterdziestu ośmiu znaków\n",
            "      - Konkretna faktura kwartalna nr 9912\n",
            "- Samodzielny blok główny bez rodzica z hasłem kwantowym\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = open_shell(&fs);

    // 1. Exact/diacritic BM25+ search on nested child block ("Łodzi")
    let exact = search(&mut shell, "Łodzi");
    assert_eq!(exact.results.len(), 1);
    assert!(
        exact.results[0]
            .snippet
            .starts_with("Poranny przegląd dnia › "),
        "expected breadcrumb prefix for 'Łodzi', got: {:?}",
        exact.results[0].snippet
    );
    assert!(exact.results[0].snippet.contains("Łodzi"));

    // 2. Fuzzy typo fallback ("hurtwoni" -> "hurtowni") preserves parent-block breadcrumb
    let fuzzy = search(&mut shell, "hurtwoni");
    assert_eq!(fuzzy.results.len(), 1);
    assert!(
        fuzzy.results[0]
            .snippet
            .starts_with("Poranny przegląd dnia › "),
        "expected breadcrumb prefix for fuzzy 'hurtwoni', got: {:?}",
        fuzzy.results[0].snippet
    );
    assert!(fuzzy.results[0].snippet.contains("hurtowni"));

    // 3. Operator engine path (`line:Łodzi`) also prepends parent-block breadcrumbs
    let op = search(&mut shell, "line:Łodzi");
    assert_eq!(op.results.len(), 1);
    assert!(
        op.results[0]
            .snippet
            .starts_with("Poranny przegląd dnia › "),
        "expected breadcrumb prefix for operator query 'line:Łodzi', got: {:?}",
        op.results[0].snippet
    );

    // 4. Deeply nested block keeps at most 2 closest ancestors, strips inline markup, and caps
    //    overlong labels to 48 chars with '…'.
    let deep = search(&mut shell, "9912");
    assert_eq!(deep.results.len(), 1);
    let parts: Vec<&str> = deep.results[0].snippet.split(" › ").collect();
    assert_eq!(
        parts.len(),
        3,
        "expected 2 ancestor breadcrumbs + snippet, got: {:?}",
        deep.results[0].snippet
    );
    assert_eq!(parts[0], "Logistyka Remont etap pierwszy");
    assert!(
        parts[1].ends_with('…') && parts[1].chars().count() <= 48,
        "expected truncated second ancestor <= 48 chars ending in '…', got: {:?}",
        parts[1]
    );
    assert!(parts[2].contains("9912"));

    // 5. Top-level block without a parent gets no breadcrumb separator.
    let root = search(&mut shell, "kwantowym");
    assert_eq!(root.results.len(), 1);
    assert!(
        !root.results[0].snippet.contains(" › "),
        "top-level block should not have breadcrumbs, got: {:?}",
        root.results[0].snippet
    );
}

#[test]
fn malformed_regex_in_search_returns_invalid_params_matching_replace() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.mkdir_p("/backups");
    fs.write_file(
        "/vault/Notatka.md",
        "# Notatka\n- Żółw nad łąką — ąćęłńóśźż\n".as_bytes(),
        None,
    );
    let mut shell = open_shell(&fs);

    // 1. Regex toggle enabled with an unclosed character class returns INVALID_PARAMS with
    //    the same "Invalid regular expression: …" wording as `replace.preview`.
    let replace_err = shell
        .handle_rpc(
            "replace.preview",
            json!({ "find": "[unclosed", "replace": "x", "regex": true }),
        )
        .expect_err("replace.preview should reject malformed regex");
    let search_err = shell
        .handle_rpc(
            "search.query",
            json!({ "query": "[unclosed", "regex": true }),
        )
        .expect_err("search.query with regex:true should reject malformed regex");
    assert_eq!(search_err.code, replace_err.code);
    assert!(
        search_err
            .message
            .starts_with("Invalid regular expression: "),
        "expected Replace-style error prefix, got: {}",
        search_err.message
    );

    // 2. Inline `/…/` regex operator without the toggle also returns INVALID_PARAMS.
    let inline_err = shell
        .handle_rpc("search.query", json!({ "query": "/(unclosed/" }))
        .expect_err("inline malformed /regex/ should reject");
    assert_eq!(inline_err.code, replace_err.code);
    assert!(
        inline_err
            .message
            .starts_with("Invalid regular expression: "),
        "expected Replace-style error prefix for inline regex, got: {}",
        inline_err.message
    );

    // 3. Valid regex (with Polish diacritics) still matches normally.
    let ok: SearchQueryResult = serde_json::from_value(
        shell
            .handle_rpc(
                "search.query",
                json!({ "query": "(Żółw|łąką)", "regex": true }),
            )
            .expect("valid regex should succeed"),
    )
    .expect("SearchQueryResult");
    assert_eq!(ok.results.len(), 1);
    assert_eq!(ok.results[0].page_id, "Notatka.md");
}
