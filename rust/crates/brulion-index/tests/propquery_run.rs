//! tst_index_propquery.cpp's tests that run queries: property filters, sorting and grouping by
//! properties over a notebook of projects written in YAML frontmatter, Logseq `key:: value` lines
//! and block properties; the QueryCache after edits.

use brulion_index::query::{Query, QueryOptions, QueryResult, parse_query};
use brulion_index::{QueryCache, VaultIndex, query_resolves_names, run_query};
use brulion_util::strings::utf16_cmp;
use jiff::civil::{Date, Weekday, date};

const TODAY: Date = date(2026, 10, 14); // a Wednesday

fn notebook() -> Vec<(&'static str, String)> {
    let l = |lines: &[&str]| lines.join("\n");
    vec![
        (
            "Projekty/Dom.md",
            l(&[
                "---",
                "status: w toku",
                "koszt: 1200",
                "Budżet: 5000.5",
                "termin: 2026-10-20",
                "właściciel: \"[[Jan Kowalski]]\"",
                "etykiety: [remont, łazienka]",
                "pilne: true",
                "tags: [projekt]",
                "Termin oddania: 2026-11-01",
                "---",
                "# Dom",
                "",
                "- [ ] Kupić płytki 📅 2026-10-15",
                "  etap:: zakupy",
                "- [x] Wybrać ekipę",
                "  etap:: [[Ekipa]]",
                "  - [ ] Podpisać umowę",
                "- [ ] Bez etapu",
            ]),
        ),
        (
            "Projekty/Ogród.md",
            l(&[
                "---",
                "status: planowany",
                "koszt: 300",
                "Budżet: 800",
                "termin: 2026-10-10",
                "właściciel: \"[[Anna]]\"",
                "etykiety: [ogród]",
                "pilne: false",
                "tags: [projekt]",
                "---",
                "- [ ] Posadzić tulipany",
            ]),
        ),
        (
            "Projekty/Garaż.md",
            l(&[
                "status:: zrobione",
                "koszt:: 99.5",
                "wlasciciel:: [[Jan Kowalski]]",
                "tags:: projekt",
                "",
                "- [ ] Pomalować drzwi",
            ]),
        ),
        (
            "Projekty/Strych.md",
            l(&[
                "---",
                "status: \"W toku\"",
                "koszt: \"3,5\"",
                "tags: [projekt]",
                "---",
                "Notatki.",
            ]),
        ),
        (
            "Ludzie/Jan Kowalski.md",
            l(&["---", "aliases: [Janek]", "---", "Hydraulik."]),
        ),
        ("Ludzie/Anna.md", "Ogrodniczka.".into()),
        ("Ekipa.md", "Ekipa remontowa.".into()),
        ("Inne.md", "Bez właściwości.".into()),
    ]
}

fn parsed(source: &str) -> Query {
    match parse_query(source) {
        Ok(q) => q,
        Err(e) => panic!("unexpected query error for {source:?}: {}", e.english()),
    }
}

fn describe(index: &VaultIndex, result: &QueryResult) -> Vec<String> {
    result
        .items
        .iter()
        .map(|item| match item.block {
            None => item.path.to_string(),
            Some(b) => index.note(&item.path).map_or(String::new(), |n| {
                n.blocks[b]
                    .text
                    .as_str()
                    .split('\n')
                    .next()
                    .unwrap_or("")
                    .to_owned()
            }),
        })
        .collect()
}

fn built() -> VaultIndex {
    let mut index = VaultIndex::default();
    for (path, content) in notebook() {
        index.update(path, &content);
    }
    index
}

fn run(index: &VaultIndex, source: &str) -> QueryResult {
    run_query(
        &parsed(source),
        index,
        TODAY,
        Weekday::Monday,
        &QueryOptions::default(),
    )
}

#[test]
fn page_filters() {
    let index = built();
    let p = "type:pages path:Projekty/ ";
    let rows: &[(&str, String, &[&str])] = &[
        (
            "text equality, case and diacritics",
            format!("{p}status::\"W TOKU\""),
            &["Projekty/Dom.md", "Projekty/Strych.md"],
        ),
        (
            "bare words need quotes",
            format!("{p}status::planowany"),
            &["Projekty/Ogród.md"],
        ),
        (
            "folded value",
            format!("{p}status::\"w toku\",planowany"),
            &["Projekty/Dom.md", "Projekty/Ogród.md", "Projekty/Strych.md"],
        ),
        (
            "negated",
            format!("{p}-status::zrobione"),
            &["Projekty/Dom.md", "Projekty/Ogród.md", "Projekty/Strych.md"],
        ),
        (
            "number greater",
            format!("{p}koszt::>100"),
            &["Projekty/Dom.md", "Projekty/Ogród.md"],
        ),
        (
            "number less (decimal comma read)",
            format!("{p}koszt::<100"),
            &["Projekty/Garaż.md", "Projekty/Strych.md"],
        ),
        (
            "number equal",
            format!("{p}koszt::99.5"),
            &["Projekty/Garaż.md"],
        ),
        (
            "number range",
            format!("{p}koszt::99..1000"),
            &["Projekty/Garaż.md", "Projekty/Ogród.md"],
        ),
        (
            "Polish key, diacritics folded",
            format!("{p}budzet::>1000"),
            &["Projekty/Dom.md"],
        ),
        (
            "date before",
            format!("{p}termin::<today"),
            &["Projekty/Ogród.md"],
        ),
        (
            "date within a week",
            format!("{p}termin::today..+7d"),
            &["Projekty/Dom.md"],
        ),
        (
            "date this month",
            format!("{p}termin::this-month"),
            &["Projekty/Dom.md", "Projekty/Ogród.md"],
        ),
        (
            "date exact",
            format!("{p}termin::2026-10-20"),
            &["Projekty/Dom.md"],
        ),
        (
            "date none",
            format!("{p}termin::none"),
            &["Projekty/Garaż.md", "Projekty/Strych.md"],
        ),
        (
            "any",
            format!("{p}termin::any"),
            &["Projekty/Dom.md", "Projekty/Ogród.md"],
        ),
        (
            "not none",
            format!("{p}-termin::brak"),
            &["Projekty/Dom.md", "Projekty/Ogród.md"],
        ),
        (
            "link by page",
            format!("{p}właściciel::[[Jan Kowalski]]"),
            &["Projekty/Dom.md", "Projekty/Garaż.md"],
        ),
        (
            "link by alias",
            format!("{p}wlasciciel::[[Janek]]"),
            &["Projekty/Dom.md", "Projekty/Garaż.md"],
        ),
        (
            "link by bare name",
            format!("{p}właściciel::anna"),
            &["Projekty/Ogród.md"],
        ),
        (
            "list item",
            format!("{p}etykiety::łazienka"),
            &["Projekty/Dom.md"],
        ),
        (
            "list item folded",
            format!("{p}etykiety::lazienka,ogrod"),
            &["Projekty/Dom.md", "Projekty/Ogród.md"],
        ),
        ("checkbox", format!("{p}pilne::tak"), &["Projekty/Dom.md"]),
        (
            "checkbox false",
            format!("{p}pilne::false"),
            &["Projekty/Ogród.md"],
        ),
        (
            "glob",
            format!("{p}status::*tok*"),
            &["Projekty/Dom.md", "Projekty/Strych.md"],
        ),
        (
            "quoted key with blank",
            format!("{p}\"termin oddania\"::2026-11-01"),
            &["Projekty/Dom.md"],
        ),
        (
            "text compare",
            format!("{p}status::>r"),
            &["Projekty/Dom.md", "Projekty/Strych.md", "Projekty/Garaż.md"],
        ),
        ("number vs text never", format!("{p}status::>5"), &[]),
        (
            "tags key",
            "type:pages tags::projekt".into(),
            &[
                "Projekty/Dom.md",
                "Projekty/Garaż.md",
                "Projekty/Ogród.md",
                "Projekty/Strych.md",
            ],
        ),
        (
            "two filters AND",
            format!("{p}koszt::>100 pilne::true"),
            &["Projekty/Dom.md"],
        ),
        (
            "unknown key none",
            format!("{p}nieznany::none"),
            &[
                "Projekty/Dom.md",
                "Projekty/Garaż.md",
                "Projekty/Ogród.md",
                "Projekty/Strych.md",
            ],
        ),
    ];
    for (name, source, expected) in rows {
        let mut got = describe(&index, &run(&index, &format!("{source} sort:path")));
        got.sort_by(|a, b| utf16_cmp(a, b));
        let mut expected: Vec<String> = expected.iter().map(|s| s.to_string()).collect();
        expected.sort_by(|a, b| utf16_cmp(a, b));
        assert_eq!(got, expected, "{name}");
    }
}

#[test]
fn block_filters() {
    let index = built();
    let d = |s: &str| describe(&index, &run(&index, s));
    assert_eq!(d("type:tasks etap::zakupy"), vec!["Kupić płytki"]);
    assert_eq!(
        d("type:tasks etap::[[Ekipa]]"),
        vec!["Wybrać ekipę", "Podpisać umowę"]
    );
    assert_eq!(
        d("type:tasks etap::none path:Projekty/Dom"),
        vec!["Bez etapu"]
    );
    assert_eq!(d("type:tasks status::zrobione"), vec!["Pomalować drzwi"]);
    assert_eq!(
        d("type:tasks koszt::<500 sort:path"),
        vec!["Pomalować drzwi", "Posadzić tulipany"]
    );
    assert_eq!(d("status:open koszt::300"), vec!["Posadzić tulipany"]);
}

#[test]
fn sort_by_property() {
    let index = built();
    let d = |s: &str| describe(&index, &run(&index, s));
    assert_eq!(
        d("type:pages path:Projekty/ sort:koszt"),
        vec![
            "Projekty/Strych.md",
            "Projekty/Garaż.md",
            "Projekty/Ogród.md",
            "Projekty/Dom.md"
        ]
    );
    assert_eq!(
        d("type:pages path:Projekty/ sort:-termin"),
        vec![
            "Projekty/Dom.md",
            "Projekty/Ogród.md",
            "Projekty/Garaż.md",
            "Projekty/Strych.md"
        ]
    );
    assert_eq!(
        d("type:pages path:Projekty/ sort:status,page"),
        vec![
            "Projekty/Ogród.md",
            "Projekty/Dom.md",
            "Projekty/Strych.md",
            "Projekty/Garaż.md"
        ]
    );
    assert_eq!(
        d("type:tasks path:Projekty/Dom sort:etap::"),
        vec![
            "Wybrać ekipę",
            "Podpisać umowę",
            "Kupić płytki",
            "Bez etapu"
        ]
    );
}

#[test]
fn group_by_property() {
    let index = built();
    let r = run(&index, "type:pages path:Projekty/ group:status");
    let groups: Vec<String> = r
        .groups
        .iter()
        .map(|g| format!("{}={}|{}", g.label, g.items.len(), g.value))
        .collect();
    assert_eq!(
        groups,
        vec![
            "planowany=1|planowany",
            "w toku=2|w toku",
            "zrobione=1|zrobione"
        ]
    );

    let numbers = run(&index, "type:pages path:Projekty/ group:koszt");
    let keys: Vec<&str> = numbers.groups.iter().map(|g| g.label.as_str()).collect();
    assert_eq!(keys, vec!["3,5", "99.5", "300", "1200"]);

    let owners = run(&index, "type:pages group:właściciel");
    let owned: Vec<String> = owners
        .groups
        .iter()
        .map(|g| format!("{}={}", g.label, g.items.len()))
        .collect();
    assert_eq!(owned[0], "Anna=1");
    assert_eq!(owned[1], "Jan Kowalski=2");
    assert_eq!(owners.groups.last().unwrap().key, "");
    assert_eq!(owners.groups[1].key, "Ludzie/Jan Kowalski.md");

    let labels = run(&index, "type:pages path:Projekty/ group:etykiety");
    let tags: Vec<&str> = labels.groups.iter().map(|g| g.label.as_str()).collect();
    assert_eq!(tags, vec!["łazienka", "ogród", "remont", "No value"]);

    let stages = run(&index, "type:tasks path:Projekty/Dom group:etap");
    let stage_groups: Vec<String> = stages
        .groups
        .iter()
        .map(|g| format!("{}={}|{}", g.label, g.items.len(), g.value))
        .collect();
    assert_eq!(
        stage_groups,
        vec!["Ekipa=2|Ekipa", "zakupy=1|zakupy", "No value=1|"]
    );
}

#[test]
fn cache_equals_run_after_edits() {
    let mut index = built();
    let queries = [
        "type:pages koszt::>100 sort:-koszt",
        "type:pages group:status",
        "type:tasks etap::[[Ekipa]]",
        "type:pages właściciel::[[Jan Kowalski]]",
    ];
    let mut caches: Vec<QueryCache> = queries.iter().map(|_| QueryCache::new()).collect();
    let mut check = |index: &VaultIndex, step: &str| {
        for (i, source) in queries.iter().enumerate() {
            let q = parsed(source);
            let o = QueryOptions::default();
            let cached = caches[i].run(&q, index, TODAY, Weekday::Monday, &o);
            let fresh = run_query(&q, index, TODAY, Weekday::Monday, &o);
            assert_eq!(
                describe(index, &cached),
                describe(index, &fresh),
                "{step}: {source}"
            );
            assert_eq!(cached.groups.len(), fresh.groups.len(), "{step}: {source}");
            for (a, b) in cached.groups.iter().zip(&fresh.groups) {
                assert_eq!(a.key, b.key, "{step}: {source}");
            }
        }
    };
    check(&index, "start");
    index.update(
        "Projekty/Strych.md",
        "---\nstatus: zrobione\nkoszt: 5000\nwłaściciel: \"[[Janek]]\"\n---\nNotatki.",
    );
    check(&index, "edit");
    index.remove("Ludzie/Jan Kowalski.md");
    index.update(
        "Ludzie/Jan Nowak.md",
        "---\naliases: [Janek]\n---\nHydraulik.",
    );
    check(&index, "rename");
}

#[test]
fn names_resolve() {
    assert!(query_resolves_names(&parsed("status::done")));
    assert!(query_resolves_names(&parsed("type:pages group:etap")));
    assert!(!query_resolves_names(&parsed("type:pages sort:koszt")));
}

#[test]
fn malformed_values_never_crash_when_run() {
    let index = built();
    let sources = [
        "a::[[",
        "a::]]",
        "a::\"",
        "a::„x",
        "a::<<<5",
        "a::..",
        "a::*",
        "a::[[x]]..",
        "::x",
        "a:: ",
        "a::,,,",
        "a::>=[[x]]",
        "a::9999999999999999999999999",
        "a::-1e400",
        "a::2026-13-45",
        "\"\"::x",
        "a::b::c",
    ];
    for s in sources {
        if let Ok(q) = parse_query(s) {
            run_query(&q, &index, TODAY, Weekday::Monday, &QueryOptions::default());
        }
    }
}
