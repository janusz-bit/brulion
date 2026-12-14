//! tst_index_query.cpp's and tst_index_propquery.cpp's parsing and query-name tests (running
//! queries lives with the index).

use brulion_index::query::*;
use brulion_markdown::{Priority, TaskStatus, VaultConfig, parse_note};

fn parsed(source: &str) -> Query {
    match parse_query(source) {
        Ok(q) => q,
        Err(e) => panic!("unexpected query error for {source:?}: {}", e.english()),
    }
}

#[test]
fn parse_valid() {
    use QueryType::*;
    let rows: &[(&str, &str, QueryType, usize)] = &[
        (
            "spec example",
            "type:tasks status:todo,doing tag:praca due:<=+7d sort:due limit:20",
            Tasks,
            3,
        ),
        ("inferred tasks", "status:open", Tasks, 1),
        ("inferred by sort", "sort:priority", Tasks, 0),
        ("inferred by group", "group:status", Tasks, 0),
        ("inferred reminders", "remind:today", Reminders, 1),
        ("inferred blocks", "tag:praca \"lista zakupów\"", Blocks, 2),
        (
            "pages",
            "type:pages tag:projekt sort:page group:tag",
            Pages,
            1,
        ),
        (
            "multi-line with comments",
            "// moje zadania\ntype:tasks\nstatus:open // otwarte\n",
            Tasks,
            1,
        ),
        (
            "polish keys and values",
            "typ:zadania stan:otwarte termin:jutro priorytet:wysoki",
            Tasks,
            3,
        ),
        (
            "polish diacritics optional",
            "ścieżka:Projekty/ STATUS:Zrobione",
            Tasks,
            2,
        ),
        (
            "hash tag and wiki ref",
            "#praca [[Jan Kowalski]]",
            Blocks,
            2,
        ),
        ("negations", "-tag:praca -kupić -\"dwa słowa\"", Blocks, 3),
        ("polish quotes", "„dokładna fraza” “inna fraza”", Blocks, 2),
        ("url is text", "https://example.com/a", Blocks, 1),
        ("time is text", "10:30", Blocks, 1),
        ("lone minus ignored", "- kawa", Blocks, 1),
        ("empty", "", Blocks, 0),
        ("date range", "due:today..+7d", Tasks, 1),
        (
            "date keywords",
            "due:overdue scheduled:none start:any",
            Tasks,
            3,
        ),
        ("explicit equals", "done:=this-week", Tasks, 1),
        ("unclosed brackets are text", "[[bez końca", Blocks, 2),
        ("empty phrase ignored", "\"\" „”", Blocks, 0),
        ("colons are text", "::::", Blocks, 1),
        ("lone hash is a comment", "#", Blocks, 0),
        (
            "hash comment",
            "# Moje zadania: otwarte\nstatus:open",
            Tasks,
            1,
        ),
        (
            "indented hash comment",
            "  #\ttytuł: x\r\n#praca",
            Blocks,
            1,
        ),
        ("hash comment, lone cr", "# a: b\rtag:praca", Blocks, 1),
        ("hash mid-line is text", "kawa # mleko", Blocks, 3),
        ("whitespace only", " \t\n ", Blocks, 0),
        ("comment only", "// nic", Blocks, 0),
        ("comment, lone cr", "// nic: x\rstatus:open", Tasks, 1),
        ("nfd key", "s\u{0301}ciez\u{0307}ka:x", Blocks, 1),
    ];
    for &(name, source, type_, filters) in rows {
        let q = parse_query(source).unwrap_or_else(|e| panic!("{name}: {}", e.english()));
        assert_eq!(q.kind, type_, "{name}");
        assert_eq!(q.filters.len(), filters, "{name}");
        assert_eq!(q.source, source, "{name}");
    }
}

#[test]
fn parse_details() {
    let q = parsed(
        "type:tasks status:open,deferred -tag:#Praca,[[Dom Jana]] due:<=+7d,none priority:high,brak sort:due,-priority group:page limit:20 \"a b\"",
    );
    assert!(q.explicit_type);
    assert_eq!(q.filters.len(), 5);
    assert_eq!(q.filters[0].kind, QueryFilterKind::Status);
    assert_eq!(
        q.filters[0].statuses,
        [TaskStatus::Todo, TaskStatus::Doing, TaskStatus::Deferred]
    );
    assert_eq!(q.filters[1].kind, QueryFilterKind::Tag);
    assert!(q.filters[1].negate);
    assert_eq!(q.filters[1].values, ["praca", "dom jana"]);
    assert_eq!(q.filters[2].kind, QueryFilterKind::Date);
    assert_eq!(q.filters[2].field, QueryDateField::Due);
    assert_eq!(
        q.filters[2].dates,
        [
            QueryDateCondition {
                op: QueryDateOp::OnOrBefore,
                expr: "+7d".into()
            },
            QueryDateCondition {
                op: QueryDateOp::Within,
                expr: "none".into()
            }
        ]
    );
    assert_eq!(q.filters[3].priorities, [Priority::High, Priority::None]);
    assert_eq!(q.filters[4].kind, QueryFilterKind::Text);
    assert_eq!(q.filters[4].values, ["a b"]);
    assert_eq!(q.sort.len(), 2);
    assert_eq!(q.sort[0].key, QuerySortKey::Due);
    assert!(!q.sort[0].descending);
    assert_eq!(q.sort[1].key, QuerySortKey::Priority);
    assert!(q.sort[1].descending);
    assert_eq!(q.group, QueryGroupKey::Page);
    assert_eq!(q.limit, Some(20));

    let ops = parsed("due:<2026-10-15 due:>today due:>=-2w scheduled:<=tomorrow");
    assert_eq!(ops.filters[0].dates[0].op, QueryDateOp::Before);
    assert_eq!(ops.filters[0].dates[0].expr, "2026-10-15");
    assert_eq!(ops.filters[1].dates[0].op, QueryDateOp::After);
    assert_eq!(ops.filters[2].dates[0].op, QueryDateOp::OnOrAfter);
    assert_eq!(ops.filters[3].field, QueryDateField::Scheduled);

    let refs = parsed("ref:[[Jan Kowalski]],\"Dom Jana\" page:this path:\"Moje notatki/\"");
    assert_eq!(refs.filters[0].values, ["Jan Kowalski", "Dom Jana"]);
    assert_eq!(refs.filters[1].values, ["this"]);
    assert_eq!(refs.filters[2].values, ["Moje notatki/"]);
}

fn check_errors(rows: &[(&str, &str, &str)]) {
    for &(name, source, fragment) in rows {
        match parse_query(source) {
            Ok(_) => panic!("{name}: {source:?} parsed"),
            Err(e) => {
                let text = e.english();
                assert!(text.contains(fragment), "{name}: {text}");
                assert_eq!(e.context, "brulion::Query");
            }
        }
    }
}

#[test]
fn parse_errors() {
    check_errors(&[
        ("unknown key", "foo:bar", "Unknown filter “foo:”"),
        ("empty value", "status:", "needs a value"),
        ("empty tag", "tag:#", "needs a value"),
        ("bad status", "status:maybe", "Invalid value “maybe”"),
        ("bad priority", "priority:urgent", "Invalid value “urgent”"),
        ("bad type", "type:files", "Invalid value “files”"),
        ("two types", "type:tasks,pages", "Invalid value"),
        (
            "bad date",
            "due:someday",
            "Cannot understand the date “someday”",
        ),
        ("bad date in list", "due:today,nigdy", "“nigdy”"),
        ("operator without date", "due:<=", "needs a value"),
        (
            "operator with keyword",
            "due:<overdue",
            "Operator “<” cannot be combined",
        ),
        (
            "limit zero",
            "limit:0",
            "Limit must be a number from 1 to 10000",
        ),
        ("limit text", "limit:dużo", "(got “dużo”)"),
        ("limit too big", "limit:10001", "Limit must be"),
        ("limit negative", "limit:-5", "Limit must be"),
        ("unclosed quote", "\"bez końca", "Missing closing quote."),
        (
            "unclosed polish quote",
            "„bez końca",
            "Missing closing quote.",
        ),
        ("negated sort", "-sort:due", "cannot be negated"),
        ("negated limit", "-limit:5", "cannot be negated"),
        (
            "pages with task filter",
            "type:pages status:todo",
            "“status:todo” does not work with type:pages",
        ),
        (
            "pages with remind",
            "type:pages remind:today",
            "does not work with type:pages",
        ),
        (
            "duplicate type",
            "type:tasks typ:bloki",
            "may appear only once",
        ),
        (
            "duplicate group",
            "group:page group:tag",
            "may appear only once",
        ),
        ("empty quoted value", "tag:\"\"", "needs a value"),
        (
            "unknown key with underscore",
            "_x:1",
            "Unknown filter “_x:”",
        ),
        ("comma only", "status:,", "needs a value"),
    ]);
}

#[test]
fn prop_parse_properties() {
    use QueryPropertyOp as O;
    type Row<'a> = (&'a str, &'a str, &'a str, O, &'a str, &'a str, bool, bool);
    let rows: &[Row] = &[
        (
            "plain",
            "status::done",
            "status",
            O::Equals,
            "done",
            "",
            false,
            false,
        ),
        (
            "quoted value",
            "status::\"w toku\"",
            "status",
            O::Equals,
            "w toku",
            "",
            true,
            false,
        ),
        (
            "Polish quotes",
            "status::„w toku”",
            "status",
            O::Equals,
            "w toku",
            "",
            true,
            false,
        ),
        (
            "greater",
            "koszt::>100",
            "koszt",
            O::Greater,
            "100",
            "",
            false,
            false,
        ),
        (
            "at most",
            "koszt::<=1200",
            "koszt",
            O::LessOrEqual,
            "1200",
            "",
            false,
            false,
        ),
        (
            "spaced operator",
            "koszt::\">= 5\"",
            "koszt",
            O::Equals,
            ">= 5",
            "",
            true,
            false,
        ),
        (
            "range",
            "koszt::100..200",
            "koszt",
            O::Range,
            "100",
            "200",
            false,
            false,
        ),
        (
            "date range",
            "termin::today..+7d",
            "termin",
            O::Range,
            "today",
            "+7d",
            false,
            false,
        ),
        (
            "none",
            "termin::none",
            "termin",
            O::None,
            "",
            "",
            false,
            false,
        ),
        (
            "Polish none",
            "termin::brak",
            "termin",
            O::None,
            "",
            "",
            false,
            false,
        ),
        (
            "any",
            "ocena::dowolna",
            "ocena",
            O::Any,
            "",
            "",
            false,
            false,
        ),
        (
            "negated",
            "-status::zrobione",
            "status",
            O::Equals,
            "zrobione",
            "",
            false,
            true,
        ),
        (
            "glob",
            "nazwa::*dom*",
            "nazwa",
            O::Glob,
            "*dom*",
            "",
            false,
            false,
        ),
        (
            "link",
            "właściciel::[[Jan Kowalski]]",
            "wlasciciel",
            O::Equals,
            "[[Jan Kowalski]]",
            "",
            false,
            false,
        ),
        (
            "Polish key folded",
            "Budżet::>=100",
            "budzet",
            O::GreaterOrEqual,
            "100",
            "",
            false,
            false,
        ),
        (
            "quoted key",
            "\"Termin oddania\"::2026-11-01",
            "termin-oddania",
            O::Equals,
            "2026-11-01",
            "",
            false,
            false,
        ),
        (
            "key with a dash",
            "termin-oddania::any",
            "termin-oddania",
            O::Any,
            "",
            "",
            false,
            false,
        ),
        (
            "quoted none is text",
            "status::\"none\"",
            "status",
            O::Equals,
            "none",
            "",
            true,
            false,
        ),
        (
            "equals sign",
            "koszt::=99.5",
            "koszt",
            O::Equals,
            "99.5",
            "",
            false,
            false,
        ),
    ];
    for &(name, source, key, op, value, to, quoted, negate) in rows {
        let q = parsed(source);
        assert_eq!(q.filters.len(), 1, "{name}");
        let f = &q.filters[0];
        assert_eq!(f.kind, QueryFilterKind::Property, "{name}");
        assert_eq!(f.property, key, "{name}");
        assert_eq!(f.negate, negate, "{name}");
        assert_eq!(f.conditions.len(), 1, "{name}");
        let c = &f.conditions[0];
        assert_eq!(c.op, op, "{name}");
        assert_eq!(c.value, value, "{name}");
        assert_eq!(c.to, to, "{name}");
        assert_eq!(c.quoted, quoted, "{name}");
        assert_eq!(q.kind, QueryType::Blocks, "{name}");
    }
}

#[test]
fn prop_parse_or_values() {
    let q = parsed("status::\"w toku\",planowany koszt::<100,>1000");
    assert_eq!(q.filters.len(), 2);
    assert_eq!(q.filters[0].conditions.len(), 2);
    assert_eq!(q.filters[0].conditions[1].value, "planowany");
    assert_eq!(q.filters[1].conditions.len(), 2);
    assert_eq!(q.filters[1].conditions[0].op, QueryPropertyOp::Less);
    assert_eq!(q.filters[1].conditions[1].op, QueryPropertyOp::Greater);
}

#[test]
fn prop_parse_errors() {
    check_errors(&[
        ("empty value", "status::", "needs a value"),
        ("operator only", "koszt::>", "needs a value"),
        (
            "operator and keyword",
            "termin::<none",
            "cannot be combined",
        ),
        ("open range", "koszt::100..", "needs both ends"),
        ("range without start", "koszt::..5", "needs both ends"),
        ("bad view", "view:mapa", "Invalid value “mapa”"),
        ("two views", "view:table widok:tablica", "only once"),
        ("view negated", "-view:table", "cannot be negated"),
        (
            "empty column label",
            "columns:\" = koszt\"",
            "Invalid column",
        ),
        ("empty formula", "columns:\"Brutto =\"", "Invalid column"),
        ("bad summary", "summary:koszt=suma2", "Invalid value"),
        ("summary without function", "summary:koszt", "Invalid value"),
        ("two groups", "group:status group:etap", "only once"),
        (
            "unclosed quoted key",
            "\"termin::5",
            "Missing closing quote",
        ),
    ]);
}

#[test]
fn prop_parse_views() {
    let q = parsed(
        "type:pages view:tabela kolumny:tytuł,status,Budżet,\"Brutto = koszt * 1.23\",\"Koszt (zł) = koszt\",due summary:koszt=suma,Brutto=średnia sort:-koszt group:status",
    );
    assert_eq!(q.view, QueryView::Table);
    assert_eq!(q.columns.len(), 6);
    assert_eq!(q.columns[0].kind, QueryColumnKind::Title);
    assert_eq!(q.columns[1].kind, QueryColumnKind::Property);
    assert_eq!(q.columns[1].property, "status");
    assert_eq!(q.columns[2].kind, QueryColumnKind::Property);
    assert_eq!(q.columns[2].property, "budzet");
    assert_eq!(q.columns[2].name, "Budżet");
    assert_eq!(q.columns[3].kind, QueryColumnKind::Formula);
    assert_eq!(q.columns[3].label, "Brutto");
    assert_eq!(q.columns[3].formula, "koszt * 1.23");
    assert_eq!(q.columns[4].kind, QueryColumnKind::Property);
    assert_eq!(q.columns[4].label, "Koszt (zł)");
    assert_eq!(q.columns[4].property, "koszt");
    assert_eq!(q.columns[5].kind, QueryColumnKind::Property);
    assert_eq!(q.columns[5].property, "due");
    assert_eq!(q.summaries.len(), 2);
    assert_eq!(q.summaries[0].column, "koszt");
    assert_eq!(q.summaries[0].function, "sum");
    assert_eq!(q.summaries[1].column, "brutto");
    assert_eq!(q.summaries[1].function, "average");
    assert_eq!(q.sort.len(), 1);
    assert_eq!(q.sort[0].key, QuerySortKey::Property);
    assert_eq!(q.sort[0].property, "koszt");
    assert!(q.sort[0].descending);
    assert_eq!(q.group, QueryGroupKey::Property);
    assert_eq!(q.group_property, "status");

    let t = parsed("view:board group:status sort:due,priorytet::");
    assert_eq!(t.kind, QueryType::Tasks);
    assert_eq!(t.view, QueryView::Board);
    assert_eq!(t.group, QueryGroupKey::Status);
    assert_eq!(t.sort[0].key, QuerySortKey::Due);
    assert_eq!(t.sort[1].key, QuerySortKey::Property);
    assert_eq!(t.sort[1].property, "priorytet");
    let g = parsed("type:tasks group:status::");
    assert_eq!(g.group, QueryGroupKey::Property);
    assert_eq!(g.group_property, "status");
    let u = parsed("sort:size,-ocena");
    assert_eq!(u.sort[0].key, QuerySortKey::Property);
    assert_eq!(u.sort[1].property, "ocena");
    assert!(u.sort[1].descending);
    assert_eq!(u.kind, QueryType::Blocks);
    for view in [
        "widok:kalendarz",
        "view:galeria",
        "view:cards",
        "view:lista",
        "view:kanban",
    ] {
        assert_ne!(parsed(view).view, QueryView::None, "{view}");
    }
}

#[test]
fn prop_key_and_summary_helpers() {
    assert_eq!(query_property_key("Termin Oddania"), "termin-oddania");
    assert_eq!(query_property_key("budżet_roczny::"), "budzet-roczny");
    assert_eq!(query_summary_function("Średnia"), "average");
    assert_eq!(query_summary_function("najpóźniej"), "latest");
    assert_eq!(query_summary_function("bogus"), "");
}

#[test]
fn prop_malformed_values_never_crash() {
    for s in [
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
    ] {
        let _ = parse_query(s);
    }
}

#[test]
fn prop_property_links_are_rename_names() {
    let note = "```query\ntype:pages projekt::[[Projekty/Dom]],[[Ogród]] -szef::=[[Jan]]\nstatus::done koszt::[[a]]..[[b]]\n```";
    let names = find_query_names(note, None);
    let mut values = Vec::new();
    for n in &names {
        assert_eq!(n.kind, QueryFilterKind::Ref);
        assert!(n.bracketed);
        values.push(n.value.clone());
        assert_eq!(&note[n.from..n.to], n.value);
    }
    assert_eq!(values, ["Projekty/Dom", "Ogród", "Jan"]);
    let (renamed, _) = retarget_query_names(
        note,
        &[QueryNameEdit {
            from: names[0].from,
            to: names[0].to,
            value: "Archiwum/Dom".into(),
        }],
    );
    assert!(renamed.contains("projekt::[[Archiwum/Dom]],[[Ogród]]"));
}

fn kind_name(k: QueryFilterKind) -> &'static str {
    match k {
        QueryFilterKind::Tag => "tag",
        QueryFilterKind::Ref => "ref",
        QueryFilterKind::Page => "page",
        _ => "path",
    }
}

#[test]
fn find_query_names_rows() {
    let q = |body: &str| format!("Wstęp\n\n```query\n{body}\n```\n");
    let rows: Vec<(&str, String, Vec<&str>)> = vec![
        (
            "every key",
            q("type:tasks tag:praca ref:Dom page:Zakupy path:Projekty/ status:open"),
            vec!["tag praca", "ref Dom", "page Zakupy", "path Projekty/"],
        ),
        (
            "shorthands and negation",
            q("#dom -#prywatne [[Jan Kowalski]] -[[Stare]] -tag:x"),
            vec!["tag dom", "tag prywatne", "ref Jan Kowalski", "ref Stare", "tag x"],
        ),
        (
            "Polish and folded keys",
            q("tagi:ogród Strona:Łąka ŚCIEŻKA:Działka/ odnośnik:[[Żółw]] folder:a/ linki:b"),
            vec!["tag ogród", "page Łąka", "path Działka/", "ref Żółw", "path a/", "ref b"],
        ),
        (
            "comma lists, quotes, brackets",
            q("tag:praca,#dom,[[Mój tag]] page:\"Lista zakupów\",„Plan”,Inne ref:[[A, B]],C"),
            vec![
                "tag praca",
                "tag dom",
                "tag Mój tag",
                "page Lista zakupów",
                "page Plan",
                "page Inne",
                "ref A, B",
                "ref C",
            ],
        ),
        (
            "comments, phrases, URLs and text are no names",
            q("# tag:komentarz\nref:Dom // tag:też-komentarz\n\"tag:fraza\" słowo ref://adres tag:"),
            vec!["ref Dom"],
        ),
        (
            "only inside query fences",
            "tag:tekst ref:Dom\n```js\ntag:kod\n```\n~~~query\ntag:tylda\n~~~\n```Query\nref:Duże\n```\n"
                .into(),
            vec!["tag tylda", "ref Duże"],
        ),
        (
            "in a list item (Logseq, the outline)",
            "- notatka\n- ```query\n  tag:lista\n  ```\n\t- dziecko tag:nie\n- tekst\n  ~~~query\n  ref:Dalej\n  ~~~\n  ```js\n  tag:kod\n  ```\n1. ```query\n   page:Numer\n   ```\n".into(),
            vec!["tag lista", "ref Dalej", "page Numer"],
        ),
        (
            "CRLF, an unclosed fence",
            "```query\r\ntag:a\r\nref:B\r\n".into(),
            vec!["tag a", "ref B"],
        ),
        (
            "an unclosed quote: the names before it",
            q("tag:przed \"bez końca ref:po"),
            vec!["tag przed"],
        ),
        (
            "blanks inside brackets",
            q("ref:[[ Dom ]] tag:[[ x ]]"),
            vec!["ref Dom", "tag x"],
        ),
        ("no query", "- zwykła notatka #tag [[Link]]\n".into(), vec![]),
        (
            "two backticks or tildes are no fence",
            "``query\ntag:a\n``\n~~query\nref:B\n~~\n".into(),
            vec![],
        ),
        (
            "the word query without a fence",
            "- query tag:x ref:[[Dom]]\n- `query` i ``query``\n".into(),
            vec![],
        ),
        ("empty values", q("tag: ref:[[]] page:\"\""), vec![]),
    ];
    for (name, content, names) in rows {
        let mut got = Vec::new();
        let found = find_query_names(&content, None);
        for n in &found {
            got.push(format!("{} {}", kind_name(n.kind), n.value));
            assert_eq!(&content[n.from..n.to], n.value, "{name}");
        }
        assert_eq!(got, names, "{name}");
        let parsed = parse_note(
            "Zapytania/Łąka.md",
            &content,
            &VaultConfig::default(),
            &jiff::tz::TimeZone::UTC,
        );
        assert_eq!(find_query_names(&content, Some(&parsed)), found, "{name}");
    }
}

#[test]
fn format_query_name_rows() {
    let q = |body: &str| format!("```query\n{body}\n```");
    let rows: &[(&str, String, &str, &str)] = &[
        ("bare", q("tag:dom"), "Mieszkanie", "Mieszkanie"),
        ("bare with a space", q("tag:dom"), "Mój dom", "[[Mój dom]]"),
        ("bare with a comma", q("ref:dom"), "A, B", "[[A, B]]"),
        (
            "bare with a quote",
            q("page:dom"),
            "Dom „Pod lasem”",
            "[[Dom „Pod lasem”]]",
        ),
        ("bare starting with //", q("path:a/"), "//x", "[[//x]]"),
        ("bracketed", q("ref:[[Dom]]"), "Mój dom", "Mój dom"),
        ("quoted", q("page:\"Dom\""), "Mój dom", "Mój dom"),
        (
            "quoted, its closing quote inside",
            q("page:\"Dom\""),
            "a\"b",
            "",
        ),
        ("brackets inside brackets", q("ref:[[Dom]]"), "a]]b", ""),
        ("a line break", q("ref:Dom"), "a\nb", ""),
        ("empty", q("ref:Dom"), " ", ""),
        (
            "the tag shorthand",
            q("#dom"),
            "Projekty/Mój dom",
            "[[Projekty/Mój dom]]",
        ),
    ];
    for (name, content, value, written) in rows {
        let names = find_query_names(content, None);
        assert_eq!(names.len(), 1, "{name}");
        assert_eq!(format_query_name(&names[0], value), *written, "{name}");
    }
}

#[test]
fn retarget_query_names_rows() {
    let content = "\u{FEFF}# Zapytania\r\n\r\n```query\r\n# Moje zadania\r\ntype:tasks -tag:dom,praca #dom\r\nref:[[Dom]] page:\"Dom\" // tag:dom\r\n```\r\ntag:dom poza zapytaniem\r\n";
    let names = find_query_names(content, None);
    assert_eq!(names.len(), 5);
    let mut edits = Vec::new();
    for n in &names {
        if n.value.eq_ignore_ascii_case("dom") {
            edits.push(QueryNameEdit {
                from: n.from,
                to: n.to,
                value: if n.kind == QueryFilterKind::Tag {
                    "Mój dom".into()
                } else {
                    "Projekty/Mój dom".into()
                },
            });
        }
    }
    assert_eq!(edits.len(), 4);
    edits.push(QueryNameEdit {
        from: 0,
        to: 3,
        value: "x".into(),
    });
    edits.push(QueryNameEdit {
        from: names[0].from,
        to: names[0].to,
        value: "y".into(),
    });
    let (out, applied) = retarget_query_names(content, &edits);
    assert_eq!(applied, 4);
    assert_eq!(
        out,
        "\u{FEFF}# Zapytania\r\n\r\n```query\r\n# Moje zadania\r\ntype:tasks -tag:[[Mój dom]],praca #[[Mój dom]]\r\nref:[[Projekty/Mój dom]] page:\"Projekty/Mój dom\" // tag:dom\r\n```\r\ntag:dom poza zapytaniem\r\n"
    );
    let after = find_query_names(&out, None);
    assert_eq!(after[0].value, "Mój dom");
    assert_eq!(after[2].value, "Mój dom");
    assert_eq!(after[3].value, "Projekty/Mój dom");
    let body = out
        .split("```query\r\n")
        .nth(1)
        .unwrap()
        .split("\r\n```")
        .next()
        .unwrap();
    let query = parsed(body);
    assert_eq!(query.filters[0].values, ["mój dom", "praca"]);
    assert_eq!(query.filters[1].values, ["mój dom"]);
    assert_eq!(query.filters[2].values, ["Projekty/Mój dom"]);
    assert_eq!(query.filters[3].values, ["Projekty/Mój dom"]);
    assert_eq!(retarget_query_names(content, &[]), (content.to_owned(), 0));
    assert_eq!(
        retarget_query_names(
            content,
            &[QueryNameEdit {
                from: names[0].from,
                to: names[0].to,
                value: "dom".into()
            }]
        ),
        (content.to_owned(), 0)
    );
}

#[test]
fn key_tokens() {
    let src = "-sort:due  „a b” kolumny:x,y status::done \"Termin oddania\"::5 foo:bar https://x ż";
    let toks = query_key_tokens(src);
    let keys: Vec<&str> = toks.iter().map(|t| t.key.as_str()).collect();
    assert_eq!(keys, ["sort", "columns", "::", "::"]);
    let t = &toks[0];
    assert!(t.negated);
    assert_eq!(&src[t.from..t.to], "-sort:due");
    assert_eq!(&src[t.value_from..t.to], "due");
    let c = &toks[1];
    assert_eq!(&src[c.from..c.to], "kolumny:x,y");
    assert_eq!(&src[c.value_from..c.to], "x,y");
    assert_eq!(&src[toks[3].value_from..toks[3].to], "5");
    assert!(query_key_tokens("\"bez końca sort:due").is_empty());
}

#[test]
fn labels() {
    assert_eq!(
        query_status_label(TaskStatus::Doing).english(),
        "In progress"
    );
    assert_eq!(query_priority_label(Priority::None).english(), "Normal");
    assert_eq!(messages::no_date().english(), "No date");
    assert_eq!(
        messages::bad_limit("dużo", 10000).english(),
        "Limit must be a number from 1 to 10000 (got “dużo”)."
    );
}

#[test]
fn has_query_blocks_rows() {
    for (content, expected) in [
        ("```query\ntag:a\n```\n", true),
        ("- ```query\n  tag:a\n  ```\n", true),
        ("```js\nquery\n```\n", false),
        ("zwykła notatka o query\n", false),
        ("```query\n```\n", false),
    ] {
        let note = parse_note(
            "a.md",
            content,
            &VaultConfig::default(),
            &jiff::tz::TimeZone::UTC,
        );
        assert_eq!(has_query_blocks(content, &note), expected, "{content:?}");
    }
}

/// What a query means, without what was written: its source and the names typed in `sort:` and
/// `columns:` (kept for display). Two spellings of one query give the same.
fn meaning(source: &str) -> Query {
    let mut q = parsed(source);
    q.source.clear();
    for s in &mut q.sort {
        s.name.clear();
    }
    for c in &mut q.columns {
        c.name.clear();
    }
    q
}

#[test]
fn german_aliases() {
    // (name, German, English)
    let rows: &[(&str, &str, &str)] = &[
        (
            "keys and values",
            "art:aufgaben zustand:offen priorität:hoch fällig:today",
            "type:tasks status:open priority:high due:today",
        ),
        (
            "umlauts written out (ae, oe, ue)",
            "prioritaet:hoechste faellig:today",
            "priority:highest due:today",
        ),
        (
            "upper case",
            "PRIORITÄT:HÖCHSTE FÄLLIG:today STATUS:Erledigt",
            "priority:highest due:today status:done",
        ),
        (
            "decomposed umlauts (NFD)",
            "fa\u{0308}llig:today prioritat\u{0308}:ho\u{0308}chste",
            "due:today priority:highest",
        ),
        ("status todo", "status:zu-erledigen", "status:todo"),
        (
            "status todo, quoted",
            "status:\"Zu erledigen\"",
            "status:todo",
        ),
        ("status doing", "status:in-arbeit", "status:doing"),
        ("status doing, quoted", "status:„In Arbeit”", "status:doing"),
        ("status done", "status:erledigt,fertig", "status:done"),
        (
            "status cancelled",
            "status:abgebrochen,storniert",
            "status:cancelled",
        ),
        (
            "status deferred",
            "status:zurückgestellt,zurueckgestellt,verschoben,wartet",
            "status:deferred",
        ),
        ("status open", "status:offen", "status:open"),
        (
            "status closed",
            "status:geschlossen,abgeschlossen",
            "status:closed",
        ),
        ("status all", "status:alle", "status:all"),
        (
            "negated status list",
            "-status:erledigt,abgebrochen",
            "-status:done,cancelled",
        ),
        (
            "priorities",
            "priorität:höchste,hoch,mittel,niedrig,niedrigste,keine",
            "priority:highest,high,medium,low,lowest,none",
        ),
        ("type tasks", "art:aufgabe", "type:tasks"),
        ("type blocks", "art:blöcke", "type:blocks"),
        ("type blocks, oe", "art:bloecke", "type:blocks"),
        ("type pages", "art:seiten", "type:pages"),
        ("type pages as notes", "typ:notizen", "type:pages"),
        ("type reminders", "art:erinnerungen", "type:reminders"),
        ("is blocked", "ist:blockiert", "is:blocked"),
        ("is blocking", "ist:blockierend", "is:blocking"),
        ("is running", "ist:läuft,laufend", "is:running"),
        ("is tracked", "-ist:erfasst", "-is:tracked"),
        (
            "names",
            "seite:Haus pfad:Projekte/ verweis:[[Müller Straße]] ordner:Küche/",
            "page:Haus path:Projekte/ ref:[[Müller Straße]] path:Küche/",
        ),
        (
            "task dates",
            "frist:<=+7d geplant:today beginn:today erledigt:this-week erstellt:>=-7d",
            "due:<=+7d scheduled:today start:today done:this-week created:>=-7d",
        ),
        ("reminders", "erinnerung:this-week", "remind:this-week"),
        (
            "journal date",
            "art:seiten datum:this-month",
            "type:pages date:this-month",
        ),
        (
            "sort of tasks",
            "sortieren:fällig,-priorität,geplant,beginn,erledigt,erstellt,status",
            "sort:due,-priority,scheduled,start,done,created,status",
        ),
        (
            "sort of tasks, written out",
            "sortierung:faellig,-prioritaet,frist",
            "sort:due,-priority,due",
        ),
        ("sort of reminders", "sortieren:erinnerung", "sort:remind"),
        (
            "sort of pages",
            "art:seiten sortieren:seite,pfad,-datum,titel",
            "type:pages sort:page,path,-date,title",
        ),
        ("group by page", "gruppieren:seite", "group:page"),
        ("group by due", "gruppieren:fällig", "group:due"),
        ("group by due, deadline", "gruppierung:frist", "group:due"),
        (
            "group by scheduled",
            "gruppieren:geplant",
            "group:scheduled",
        ),
        ("group by date", "gruppieren:datum", "group:date"),
        (
            "group by priority",
            "gruppieren:priorität",
            "group:priority",
        ),
        ("view list", "ansicht:liste", "view:list"),
        ("view table", "ansicht:tabelle", "view:table"),
        ("view board", "ansicht:board", "view:board"),
        ("view gallery", "ansicht:galerie", "view:gallery"),
        ("view gallery as cards", "ansicht:karten", "view:gallery"),
        ("view calendar", "ansicht:kalender", "view:calendar"),
        (
            "columns",
            "art:aufgaben spalten:titel,pfad,ordner,tags,geändert,größe,datum,aufgabe,zustand,priorität,fällig,geplant,beginn,erledigt,erstellt",
            "type:tasks columns:title,path,folder,tags,modified,size,date,text,status,priority,due,scheduled,start,done,created",
        ),
        (
            "columns, other spellings",
            "art:seiten spalte:datei,GRÖSSE,groesse,grösse,geaendert,änderung",
            "type:pages columns:file,size,size,size,modified,modified",
        ),
        (
            "summaries",
            "zusammenfassung:a=summe,b=durchschnitt,c=mittelwert,d=spanne,e=standardabweichung,f=anzahl,g=leer,h=gefüllt,i=eindeutig,j=angehakt,k=nicht-angehakt,l=früheste,m=späteste",
            "summary:a=sum,b=average,c=average,d=range,e=stddev,f=count,g=empty,h=filled,i=unique,j=checked,k=unchecked,l=earliest,m=latest",
        ),
        (
            "property keywords",
            "frist::keine gebühr::leer bewertung::beliebig größe::vorhanden",
            "frist::none gebühr::empty bewertung::any größe::exists",
        ),
        (
            "limit and a phrase",
            "art:aufgaben limit:5 \"süße Grüße\"",
            "type:tasks limit:5 \"süße Grüße\"",
        ),
        (
            "German, Polish and English in one query",
            "stan:offen priorität:najwyższy,low ścieżka:Öl/ sortuj:fällig",
            "status:open priority:highest,low path:Öl/ sort:due",
        ),
    ];
    for &(name, german, english) in rows {
        assert_eq!(meaning(german), meaning(english), "{name}");
    }
}

#[test]
fn german_aliases_keep_what_is_not_a_keyword() {
    // `tag:` stays the tag filter ("Tag", the day, is `datum:`).
    let q = parsed("tag:arbeit");
    assert_eq!(q.filters[0].kind, QueryFilterKind::Tag);
    assert_eq!(q.kind, QueryType::Blocks);

    // A name that is no keyword is a property, and `name::` is always one.
    let q = parsed("art:seiten sortieren:-kosten,fällig::,größe gruppieren:phase");
    let keys: Vec<(QuerySortKey, &str, bool)> = q
        .sort
        .iter()
        .map(|s| (s.key, s.property.as_str(), s.descending))
        .collect();
    assert_eq!(
        keys,
        [
            (QuerySortKey::Property, "kosten", true),
            (QuerySortKey::Property, "fallig", false),
            (QuerySortKey::Property, "große", false),
        ]
    );
    assert_eq!(q.group, QueryGroupKey::Property);
    assert_eq!(q.group_property, "phase");

    // On pages the task words name properties, as their English spellings do.
    let q = parsed("art:seiten sortieren:fällig spalten:titel,priorität,erledigt");
    assert_eq!(q.sort[0].key, QuerySortKey::Property);
    let kinds: Vec<QueryColumnKind> = q.columns.iter().map(|c| c.kind).collect();
    assert_eq!(
        kinds,
        [
            QueryColumnKind::Title,
            QueryColumnKind::Property,
            QueryColumnKind::Property
        ]
    );

    // A property's value is text unless it is a keyword; in quotes it is always text.
    let q = parsed("status::erledigt frist::\"keine\"");
    assert_eq!(q.kind, QueryType::Blocks);
    assert_eq!(q.filters[0].conditions[0].op, QueryPropertyOp::Equals);
    assert_eq!(q.filters[0].conditions[0].value, "erledigt");
    assert_eq!(q.filters[1].conditions[0].op, QueryPropertyOp::Equals);

    // Words of neither language are still errors.
    for source in [
        "status:kaputt",
        "priorität:dringend",
        "art:zettel",
        "ansicht:wand",
        "ist:müde",
        "fälligkeit:today",
        "zusammenfassung:a=irgendwas",
    ] {
        assert!(parse_query(source).is_err(), "{source}");
    }
}

#[test]
fn german_key_tokens() {
    let src = "fällig:today -ANSICHT:tabelle sortieren:frist gebühr::5";
    let keys: Vec<String> = query_key_tokens(src).into_iter().map(|t| t.key).collect();
    assert_eq!(keys, ["due", "view", "sort", "::"]);
}

#[test]
fn german_date_expressions_parse() {
    for source in [
        "due:heute",
        "fällig:überfällig",
        "faellig:ueberfaellig",
        "FÄLLIG:ÜBERFÄLLIG",
        "fällig:diese-woche",
        "fällig:\"diese Woche\"",
        "termin:nächste-woche",
        "termin:naechste-woche",
        "frist:nächsten-monat",
        "frist:dieses-jahr",
        "geplant:morgen",
        "beginn:übermorgen",
        "erledigt:letzte-woche",
        "erstellt:<gestern",
        "due:vorgestern",
        "due:montag",
        "fällig:<=freitag",
        "fällig:nächsten-freitag",
        "fällig:<=+7tage",
        "fällig:heute..+7tage",
        "fällig:heute..nächste-woche",
        "fällig:+1j",
        "fällig:keine",
        "fällig:ohne",
        "fällig:beliebig",
        "fällig:vorhanden",
        "erinnerung:diese-woche",
        "art:seiten datum:dieser-monat",
        "stan:offen fällig:heute..+7tage sortieren:termin",
    ] {
        assert!(
            parse_query(source).is_ok(),
            "expected valid query: {source}"
        );
    }

    // Special keywords still cannot combine with comparison operators.
    for source in [
        "fällig:<überfällig",
        "faellig:<=ueberfaellig",
        "due:>keine",
        "fällig:>=ohne",
        "due:<beliebig",
        "due:>vorhanden",
    ] {
        let err = parse_query(source).unwrap_err();
        assert!(
            err.english().contains("cannot be combined"),
            "{source}: {}",
            err.english()
        );
    }

    // Invalid German date words, plurals, and bare abbreviations still fail.
    for source in ["fällig:irgendwann", "fällig:montags", "due:do", "due:so"] {
        assert!(parse_query(source).is_err(), "expected error: {source}");
    }
}
