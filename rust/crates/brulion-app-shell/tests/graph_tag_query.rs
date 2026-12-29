//! Graph view query filtering for `tag:name` and `#name` (including tag nodes themselves,
//! case-insensitivity, NFC/NFD normalization, Polish diacritics, hierarchical subtags, negation,
//! and color groups).

use std::collections::BTreeSet;
use std::sync::Arc;

use brulion_app_shell::{AppShell, GraphDataResult, PlatformKind, ShellConfig, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::json;

fn make_graph_shell(notes: &[(&str, &str)]) -> AppShell {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    for &(path, text) in notes {
        fs.write_file(&format!("/vault/{path}"), text.as_bytes(), None);
    }
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 8).at(10, 0, 0, 0),
        1_796_724_000_000,
    ));
    AppShell::new(
        Arc::new(fs),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            time_zone: TimeZone::UTC,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    )
}

fn graph_query(shell: &mut AppShell, query: &str) -> GraphDataResult {
    serde_json::from_value(
        shell
            .handle_rpc("graph.data", json!({ "includeTags": true, "query": query }))
            .expect("graph.data"),
    )
    .expect("GraphDataResult")
}

fn node_ids(graph: &GraphDataResult) -> BTreeSet<&str> {
    graph.nodes.iter().map(|n| n.id.as_str()).collect()
}

fn edges_set(graph: &GraphDataResult) -> BTreeSet<(&str, &str)> {
    graph
        .edges
        .iter()
        .map(|e| (e.source.as_str(), e.target.as_str()))
        .collect()
}

#[test]
fn tag_query_keeps_tag_nodes_and_subtags_without_unrelated_prefixes() {
    // Filenames intentionally differ from tag names so `VaultIndex::tag_targets` emits true tag
    // nodes (`#praca`, `#pracownik`, `#inne`) instead of resolving them to same-named pages.
    let mut shell = make_graph_shell(&[
        ("Zadanie.md", "- Zadanie #praca\n"),
        ("Pilne.md", "- Termin #praca/pilne\n"),
        ("Osoba.md", "- Osoba #pracownik\n"),
        ("Notatka.md", "- Notatka #inne\n"),
        // Note whose filename starts with `#praca` but carries only `#inne`.
        ("#praca.md", "- Zwykła notatka #inne\n"),
    ]);

    for query in [
        "tag:praca",
        "TAG:praca",
        "#praca",
        "tag:#praca",
        r#"tag:"praca""#,
    ] {
        let graph = graph_query(&mut shell, query);
        let ids = node_ids(&graph);
        assert_eq!(
            ids,
            BTreeSet::from(["Zadanie.md", "Pilne.md", "#praca", "#praca/pilne"]),
            "query={query:?}, nodes={:?}",
            graph.nodes
        );
        for tag_id in ["#praca", "#praca/pilne"] {
            let node = graph
                .nodes
                .iter()
                .find(|n| n.id == tag_id)
                .unwrap_or_else(|| panic!("missing tag node {tag_id} for query={query:?}"));
            assert_eq!(node.kind.as_deref(), Some("tag"), "query={query:?}");
        }
        let edges = edges_set(&graph);
        assert!(
            edges.contains(&("Zadanie.md", "#praca")),
            "missing edge Zadanie.md -> #praca for query={query:?}: {edges:?}"
        );
        assert!(
            edges.contains(&("Pilne.md", "#praca/pilne")),
            "missing edge Pilne.md -> #praca/pilne for query={query:?}: {edges:?}"
        );
    }
}

#[test]
fn tag_query_handles_polish_diacritics_case_and_nfc_nfd_without_ascii_folding() {
    let mut shell = make_graph_shell(&[
        ("Zolw.md", "- Opis #żółw\n"),
        ("Morski.md", "- Gatunek #żółw/morski\n"),
        ("Alfabet.md", "- Znaki #ąćęłńóśźż\n"),
        ("Notatka.md", "- Zwykła #inne\n"),
    ]);

    let nfd_query = "tag:z\u{0307}o\u{0301}łw";
    for query in ["tag:żółw", "tag:ŻÓŁW", nfd_query, "#Żółw"] {
        let graph = graph_query(&mut shell, query);
        assert_eq!(
            node_ids(&graph),
            BTreeSet::from(["Zolw.md", "Morski.md", "#żółw", "#żółw/morski"]),
            "query={query:?}, nodes={:?}",
            graph.nodes
        );
        let edges = edges_set(&graph);
        assert!(edges.contains(&("Zolw.md", "#żółw")), "query={query:?}");
        assert!(
            edges.contains(&("Morski.md", "#żółw/morski")),
            "query={query:?}"
        );
    }

    let alphabet = graph_query(&mut shell, "tag:ĄĆĘŁŃÓŚŹŻ");
    assert_eq!(
        node_ids(&alphabet),
        BTreeSet::from(["Alfabet.md", "#ąćęłńóśźż"]),
        "nodes={:?}",
        alphabet.nodes
    );

    // Diacritic-stripped ASCII query must NOT match `#żółw`.
    let ascii = graph_query(&mut shell, "tag:zolw");
    assert!(
        ascii.nodes.is_empty(),
        "expected tag:zolw not to match #żółw, got: {:?}",
        ascii.nodes
    );
}

#[test]
fn negated_tag_query_excludes_matching_pages_and_tag_nodes() {
    let mut shell = make_graph_shell(&[
        ("Zadanie.md", "- Zadanie #praca\n"),
        ("Pilne.md", "- Termin #praca/pilne\n"),
        ("Osoba.md", "- Osoba #pracownik\n"),
        ("Notatka.md", "- Notatka #inne\n"),
    ]);

    let graph = graph_query(&mut shell, "-tag:praca");
    assert_eq!(
        node_ids(&graph),
        BTreeSet::from(["Osoba.md", "#pracownik", "Notatka.md", "#inne"]),
        "nodes={:?}",
        graph.nodes
    );
}

#[test]
fn color_group_tag_query_colors_notes_and_matching_tag_nodes() {
    let mut shell = make_graph_shell(&[
        ("Zolw.md", "- Opis #żółw\n"),
        ("Morski.md", "- Gatunek #żółw/morski\n"),
        ("Notatka.md", "- Zwykła #inne\n"),
    ]);

    shell
        .handle_rpc(
            "graph.saveConfig",
            json!({
                "config": {
                    "colorGroups": [{ "query": "tag:żółw", "color": "#ff7a66" }],
                    "showTags": true,
                    "showAttachments": false,
                    "showOrphans": true,
                    "showArrows": false,
                    "centerStrength": 0.45,
                    "repelStrength": 10.0,
                    "linkStrength": 0.8,
                    "linkDistance": 140.0
                }
            }),
        )
        .expect("graph.saveConfig");

    let graph: GraphDataResult = serde_json::from_value(
        shell
            .handle_rpc("graph.data", json!({}))
            .expect("graph.data"),
    )
    .expect("GraphDataResult");

    let color_of = |id: &str| {
        graph
            .nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap_or_else(|| panic!("missing node {id} in {:?}", graph.nodes))
            .group_color
            .as_deref()
    };
    assert_eq!(color_of("Zolw.md"), Some("#ff7a66"));
    assert_eq!(color_of("Morski.md"), Some("#ff7a66"));
    assert_eq!(color_of("#żółw"), Some("#ff7a66"));
    assert_eq!(color_of("#żółw/morski"), Some("#ff7a66"));
    assert_eq!(color_of("Notatka.md"), None);
    assert_eq!(color_of("#inne"), None);
}
