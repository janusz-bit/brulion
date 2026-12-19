//! tst_index_query.cpp's tests that run queries: run_query over the fixture vault and the
//! QueryCache.

mod common_query;

use brulion_index::query::{Query, QueryItem, QueryOptions, QueryResult, QueryType, parse_query};
use brulion_index::{QueryCache, VaultIndex, query_resolves_names, run_query};
use common_query::{TODAY, block_text, built};
use jiff::civil::{Time, Weekday, date, time};

fn parsed(source: &str) -> Query {
    match parse_query(source) {
        Ok(q) => q,
        Err(e) => panic!("unexpected query error for {source:?}: {}", e.english()),
    }
}

/// "path" of a page item, the first line of the block's text otherwise.
fn describe(index: &VaultIndex, result: &QueryResult) -> Vec<String> {
    result
        .items
        .iter()
        .map(|item| match item.block {
            None => item.path.to_string(),
            Some(_) => block_text(index, &item.path, item.block)
                .split('\n')
                .next()
                .unwrap_or("")
                .to_owned(),
        })
        .collect()
}

/// Everything of a result, for comparing a QueryCache with run_query().
fn full(r: &QueryResult) -> Vec<String> {
    let item = |i: &QueryItem| {
        format!(
            "{}#{}|{}|{}|{}",
            i.path,
            i.block.map_or(-1, |b| b as i64),
            i.task.as_ref().map_or("-".to_owned(), |t| t.text.clone()),
            i.task
                .as_ref()
                .map_or("-".to_owned(), |t| format!("{:?}", t.status)),
            i.reminder
                .as_ref()
                .map_or("-".to_owned(), |r| r.at.to_string())
        )
    };
    let mut out = vec![format!("type {:?} total {}", r.kind, r.total)];
    out.extend(r.items.iter().map(item));
    for g in &r.groups {
        out.push(format!("group {}|{}", g.key, g.label));
        out.extend(g.items.iter().map(|i| format!("  {}", item(i))));
    }
    out
}

/// The pages of the items, in order (each once).
fn pages_of(r: &QueryResult) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in &r.items {
        if out.last().is_none_or(|l| **l != *item.path) {
            out.push(item.path.to_string());
        }
    }
    out
}

struct Fixture {
    index: VaultIndex,
}

impl Fixture {
    fn new() -> Self {
        Fixture { index: built() }
    }
    fn run_with(&self, source: &str, options: &QueryOptions, week: Weekday) -> QueryResult {
        run_query(&parsed(source), &self.index, TODAY, week, options)
    }
    fn run(&self, source: &str) -> QueryResult {
        self.run_with(source, &QueryOptions::default(), Weekday::Monday)
    }
    fn texts(&self, source: &str) -> Vec<String> {
        describe(&self.index, &self.run(source))
    }
    fn texts_with(&self, source: &str, options: &QueryOptions) -> Vec<String> {
        describe(
            &self.index,
            &self.run_with(source, options, Weekday::Monday),
        )
    }
}

fn run_in(index: &VaultIndex, source: &str) -> QueryResult {
    run_query(
        &parsed(source),
        index,
        TODAY,
        Weekday::Monday,
        &QueryOptions::default(),
    )
}

#[test]
fn task_filters() {
    let f = Fixture::new();
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "open",
            "status:open",
            &[
                "Bez daty #praca",
                "Kupić płytki #zakupy",
                "Zamówić ekipę",
                "Wybrać baterię",
                "Mleko",
                "Chleb",
                "Wysłać ofertę",
                "Kupić farbę #zakupy",
                "Pisanie raportu #praca/raporty",
                "Odebrać paczkę",
                "Malowanie salonu #dom",
            ],
        ),
        (
            "closed",
            "status:closed",
            &["Anulowane zadanie", "Zadzwonić do hydraulika"],
        ),
        (
            "doing",
            "status:doing",
            &["Pisanie raportu #praca/raporty", "Malowanie salonu #dom"],
        ),
        (
            "overdue",
            "due:overdue",
            &["Kupić płytki #zakupy", "Wysłać ofertę"],
        ),
        ("today", "due:today", &["Odebrać paczkę"]),
        ("polish today", "termin:dziś", &["Odebrać paczkę"]),
        (
            "within a week",
            "due:<=+7d sort:due",
            &[
                "Anulowane zadanie",
                "Kupić płytki #zakupy",
                "Wysłać ofertę",
                "Zadzwonić do hydraulika",
                "Odebrać paczkę",
                "Malowanie salonu #dom",
                "Zamówić ekipę",
                "Pisanie raportu #praca/raporty",
            ],
        ),
        (
            "no due date",
            "due:none",
            &["Bez daty #praca", "Mleko", "Chleb", "Kupić farbę #zakupy"],
        ),
        (
            "after",
            "due:>2026-10-18",
            &["Wybrać baterię", "Pisanie raportu #praca/raporty"],
        ),
        (
            "on or after",
            "due:>=2026-10-18",
            &[
                "Zamówić ekipę",
                "Wybrać baterię",
                "Pisanie raportu #praca/raporty",
            ],
        ),
        (
            "before",
            "due:<2026-10-13",
            &["Kupić płytki #zakupy", "Anulowane zadanie"],
        ),
        (
            "range",
            "due:2026-10-13..2026-10-16",
            &[
                "Wysłać ofertę",
                "Zadzwonić do hydraulika",
                "Odebrać paczkę",
                "Malowanie salonu #dom",
            ],
        ),
        (
            "either date",
            "due:today,2026-10-25",
            &["Wybrać baterię", "Odebrać paczkę"],
        ),
        (
            "scheduled tomorrow",
            "scheduled:tomorrow",
            &["Kupić farbę #zakupy"],
        ),
        ("start today", "start:today", &["Malowanie salonu #dom"]),
        (
            "done this week",
            "done:this-week",
            &["Zadzwonić do hydraulika"],
        ),
        ("created before", "created:<today", &["Zamówić ekipę"]),
        (
            "high priority",
            "priority:high",
            &["Kupić płytki #zakupy", "Pisanie raportu #praca/raporty"],
        ),
        (
            "no priority, closed",
            "priority:none status:closed",
            &["Anulowane zadanie", "Zadzwonić do hydraulika"],
        ),
        (
            "tag incl. ancestors and nested",
            "type:tasks tag:praca",
            &[
                "Bez daty #praca",
                "Wysłać ofertę",
                "Pisanie raportu #praca/raporty",
            ],
        ),
        (
            "nested tag only",
            "type:tasks tag:praca/raporty",
            &["Pisanie raportu #praca/raporty"],
        ),
        (
            "page tag via tags::",
            "type:tasks tag:zakupy",
            &[
                "Kupić płytki #zakupy",
                "Mleko",
                "Chleb",
                "Kupić farbę #zakupy",
            ],
        ),
        (
            "frontmatter page tag",
            "type:tasks #projekt status:open",
            &["Kupić płytki #zakupy", "Zamówić ekipę", "Wybrać baterię"],
        ),
        (
            "tag case-insensitive",
            "type:tasks tag:REMONT/łazienka",
            &["Wybrać baterię"],
        ),
        (
            "excluded tag",
            "status:open -tag:praca -tag:zakupy",
            &[
                "Zamówić ekipę",
                "Wybrać baterię",
                "Odebrać paczkę",
                "Malowanie salonu #dom",
            ],
        ),
        (
            "text, diacritic-insensitive",
            "type:tasks kupic",
            &["Kupić płytki #zakupy", "Kupić farbę #zakupy"],
        ),
        (
            "excluded text",
            "status:open -kupić -\"Bez daty\" path:Projekty",
            &["Zamówić ekipę", "Wybrać baterię"],
        ),
        (
            "path prefix",
            "type:tasks path:journals/2026-10-14",
            &["Odebrać paczkę", "Malowanie salonu #dom"],
        ),
        ("path glob", "type:tasks path:*/2026-10-1[3]", &[]),
        (
            "path glob star",
            "type:tasks path:journals/*-13",
            &[
                "Zadzwonić do hydraulika",
                "Kupić farbę #zakupy",
                "Pisanie raportu #praca/raporty",
            ],
        ),
        (
            "page by title",
            "type:tasks page:Zakupy",
            &["Mleko", "Chleb"],
        ),
        (
            "page by alias",
            "type:tasks page:remont status:cancelled",
            &["Anulowane zadanie"],
        ),
        ("page glob", "type:tasks page:*akup*", &["Mleko", "Chleb"]),
        (
            "page by path",
            "type:tasks page:journals/2026-10-14",
            &["Odebrać paczkę", "Malowanie salonu #dom"],
        ),
        (
            "negated page",
            "type:tasks -page:Dom -path:journals status:open",
            &["Bez daty #praca", "Mleko", "Chleb"],
        ),
        (
            "sort priority then due",
            "status:open sort:priority,due limit:4",
            &[
                "Kupić płytki #zakupy",
                "Pisanie raportu #praca/raporty",
                "Kupić farbę #zakupy",
                "Wysłać ofertę",
            ],
        ),
        (
            "sort descending, missing last",
            "type:tasks sort:-due path:Zakupy,Notatki",
            &["Bez daty #praca", "Mleko", "Chleb"],
        ),
        (
            "sort -due",
            "status:open sort:-due limit:3",
            &[
                "Wybrać baterię",
                "Pisanie raportu #praca/raporty",
                "Zamówić ekipę",
            ],
        ),
        (
            "sort status",
            "type:tasks path:journals/2026-10-13 sort:status",
            &[
                "Pisanie raportu #praca/raporty",
                "Kupić farbę #zakupy",
                "Zadzwonić do hydraulika",
            ],
        ),
        (
            "sort page",
            "status:open path:Projekty,Zakupy sort:-page,due",
            &[
                "Mleko",
                "Chleb",
                "Kupić płytki #zakupy",
                "Zamówić ekipę",
                "Wybrać baterię",
            ],
        ),
        (
            "sort created",
            "type:tasks sort:created limit:1",
            &["Zamówić ekipę"],
        ),
        (
            "limit",
            "status:open limit:2",
            &["Bez daty #praca", "Kupić płytki #zakupy"],
        ),
    ];
    for (name, source, expected) in rows {
        let got: Vec<String> = f
            .run(source)
            .items
            .iter()
            .map(|i| i.task.as_ref().expect("a task").text.clone())
            .collect();
        assert_eq!(got, *expected, "{name}");
    }
}

#[test]
fn total_counts_before_limit() {
    let f = Fixture::new();
    let r = f.run("status:open limit:3");
    assert_eq!(r.kind, QueryType::Tasks);
    assert_eq!(r.items.len(), 3);
    assert_eq!(r.total, 11);
    let options = QueryOptions {
        default_limit: 5,
        ..Default::default()
    };
    let capped = f.run_with("status:open", &options, Weekday::Monday);
    assert_eq!(capped.items.len(), 5);
    assert_eq!(capped.total, 11);
}

#[test]
fn week_start_matters() {
    let f = Fixture::new();
    let o = QueryOptions::default();
    assert_eq!(
        f.run_with("due:this-week status:open", &o, Weekday::Monday)
            .total,
        4
    );
    assert_eq!(
        f.run_with("due:this-week status:open", &o, Weekday::Sunday)
            .total,
        3
    );
}

#[test]
fn blocks() {
    let f = Fixture::new();
    assert_eq!(
        f.texts("tag:praca"),
        vec![
            "Bez daty #praca",
            "Spotkanie z [[Jan Kowalski]] w sprawie [[Projekty/Dom|domu]] #praca",
            "Pisanie raportu #praca/raporty"
        ]
    );
    assert_eq!(
        f.texts("\"żółw\""),
        vec!["Żółw dla dzieci", "notatka o żółwiu i zółwiach"]
    );
    assert_eq!(f.texts("ŻÓŁW dzieci"), vec!["Żółw dla dzieci"]);
    assert_eq!(
        f.texts("[[Jan Kowalski]]"),
        vec![
            "Zobacz [[dom]], [[Remont]] i [[Janek]]",
            "Spotkanie z [[Jan Kowalski]] w sprawie [[Projekty/Dom|domu]] #praca"
        ]
    );
    assert_eq!(
        f.texts("ref:[[Nieistniejąca strona]]"),
        vec![
            "Kolejny link do [[Nieistniejąca strona]]",
            "Lista: [[Budżet]] i [[Nieistniejąca strona]]"
        ]
    );
    assert_eq!(
        f.texts("ref:Dom path:journals"),
        vec![
            "Spotkanie z [[Jan Kowalski]] w sprawie [[Projekty/Dom|domu]] #praca",
            "Pomysł na ((plan01))",
            "Malowanie salonu #dom",
            "Kod: `Dom` oraz https://example.com/Dom i #Dom"
        ]
    );
    assert_eq!(
        f.texts("farba path:Projekty"),
        vec!["farba = 120", "Farba: [lista](../Zakupy.md)"]
    );
    assert!(f.texts("aliases").is_empty());
}

#[test]
fn ref_matches_tags() {
    let f = Fixture::new();
    assert_eq!(
        f.texts("ref:praca"),
        vec![
            "Bez daty #praca",
            "Spotkanie z [[Jan Kowalski]] w sprawie [[Projekty/Dom|domu]] #praca"
        ]
    );
    assert_eq!(f.texts("tag:praca").len(), 3);
    assert!(f.texts("ref:zolw").is_empty());
    assert_eq!(
        f.texts("type:pages ref:Zakupy"),
        vec![
            "journals/2026-10-13.md",
            "Projekty/Budżet.md",
            "Projekty/Dom.md",
            "Zakupy.md"
        ]
    );
    assert!(
        f.texts("type:pages ref:Dom")
            .contains(&"journals/2026-10-14.md".to_owned())
    );
    assert!(
        !f.texts("type:pages -ref:Dom")
            .contains(&"journals/2026-10-14.md".to_owned())
    );
    let mut index = VaultIndex::default();
    index.update("Projekt.md", "# Projekt");
    index.update("A.md", "---\ntags: [projekt]\n---\n- treść");
    index.update("B.md", "- zadanie #Projekt\n  - dziecko");
    let in_index = |source: &str, options: &QueryOptions| {
        describe(
            &index,
            &run_query(&parsed(source), &index, TODAY, Weekday::Monday, options),
        )
    };
    let none = QueryOptions::default();
    assert_eq!(
        in_index("type:pages ref:Projekt", &none),
        vec!["A.md", "B.md"]
    );
    assert_eq!(in_index("ref:Projekt", &none), vec!["zadanie #Projekt"]);
    let here = QueryOptions {
        current_path: "Projekt.md".into(),
        ..Default::default()
    };
    assert_eq!(in_index("type:pages ref:this", &here), vec!["A.md", "B.md"]);
    assert!(in_index("ref:this", &none).is_empty());
}

#[test]
fn query_blocks_do_not_match_themselves() {
    let mut index = VaultIndex::default();
    index.update(
        "Q.md",
        "```query\n\"wyjątkowe słowo\"\n```\n\n- wyjątkowe słowo tutaj",
    );
    let r = run_in(&index, "\"wyjątkowe słowo\"");
    assert_eq!(describe(&index, &r), vec!["wyjątkowe słowo tutaj"]);
}

#[test]
fn workout_exercises_are_no_tasks() {
    let mut index = VaultIndex::default();
    index.update(
        "journals/2026-10-14.md",
        "- Trening A #trening\n  plan:: [[Trening A]]\n  - [x] [[Przysiad]] 100 kg 5×5\n  \
         - [ ] [[Wyciskanie leżąc]] 60 kg 3×8\n    - [ ] [[Dipy]] 3×8\n- [ ] Kupić karnet #trening\n\
         - Bieganie #Workout\n  - [ ] [[Bieg]] 5 km\n- [ ] Zadzwonić do Ewy\n",
    );
    index.update(
        "Plan.md",
        "- Trening #trening\n  - [ ] [[Martwy ciąg]] 3×5\n",
    );
    let tasks = |source: &str| describe(&index, &run_in(&index, source));
    assert_eq!(
        tasks("type:tasks"),
        vec![
            "[[Martwy ciąg]] 3×5",
            "Kupić karnet #trening",
            "Zadzwonić do Ewy"
        ]
    );
    assert_eq!(tasks("type:tasks status:open").len(), 3);
    assert_eq!(tasks("type:tasks tag:trening").len(), 5);
    assert_eq!(tasks("type:tasks #workout"), vec!["[[Bieg]] 5 km"]);
    assert_eq!(tasks("type:tasks -tag:trening"), vec!["Zadzwonić do Ewy"]);
    assert_eq!(tasks("Przysiad").len(), 1);
}

#[test]
fn ignored_pages_hold_no_tasks() {
    let mut index = VaultIndex::default();
    index.update(
        "Lista.md",
        "Zadania:: Ignoruj\n\n- [ ] mleko 📅 2026-10-15\n- [x] chleb\n",
    );
    index.update(
        "Szablony/Zadanie.md",
        "---\ntasks: Ignore\n---\n- [ ] coś z szablonu\n",
    );
    index.update("Dom.md", "- [ ] Zapłacić czynsz\n");
    index.update("Inna.md", "zadania:: wszystkie\n\n- [ ] Podlać kwiaty\n");
    let tasks = |index: &VaultIndex, source: &str| describe(index, &run_in(index, source));
    assert_eq!(
        tasks(&index, "type:tasks"),
        vec!["Zapłacić czynsz", "Podlać kwiaty"]
    );
    assert!(tasks(&index, "type:tasks due:any").is_empty());
    assert_eq!(tasks(&index, "type:tasks -page:Dom"), vec!["Podlać kwiaty"]);
    assert_eq!(
        tasks(&index, "type:tasks page:Lista"),
        vec!["mleko", "chleb"]
    );
    assert_eq!(
        tasks(&index, "type:tasks path:Szablony/"),
        vec!["coś z szablonu"]
    );
    assert_eq!(tasks(&index, "mleko").len(), 1);
    assert_eq!(index.tasks().len(), 2);
    assert!(index.tasks_of("Lista.md").is_empty());
    assert_eq!(index.tasks_of("Dom.md").len(), 1);
    index.update("Lista.md", "- [ ] mleko 📅 2026-10-15\n- [x] chleb\n");
    assert_eq!(index.tasks().len(), 4);
    assert_eq!(tasks(&index, "type:tasks due:any"), vec!["mleko"]);
    index.update("Lista.md", "tasks:: ignore\n\n- [ ] mleko 📅 2026-10-15\n");
    assert_eq!(index.tasks().len(), 2);
    assert!(tasks(&index, "type:tasks due:any").is_empty());
}

#[test]
fn page_this_in_german() {
    let f = Fixture::new();
    let options = QueryOptions {
        current_path: "Zakupy.md".into(),
        ..Default::default()
    };
    for word in ["diese", "DIESER", "aktuelle", "hier", "Hier"] {
        assert_eq!(
            f.texts_with(&format!("art:aufgaben seite:{word}"), &options),
            f.texts_with("type:tasks page:this", &options),
            "{word}"
        );
        assert_eq!(
            f.texts_with(&format!("verweis:{word}"), &options),
            f.texts_with("ref:this", &options),
            "{word}"
        );
    }
    assert_eq!(
        f.texts_with("art:aufgaben seite:diese", &options),
        vec!["Mleko", "Chleb"]
    );
    // Without a page of its own the query finds nothing, as `page:this` does.
    assert!(f.texts("art:aufgaben seite:diese").is_empty());
}

#[test]
fn page_this() {
    let f = Fixture::new();
    let options = QueryOptions {
        current_path: "Zakupy.md".into(),
        ..Default::default()
    };
    assert_eq!(
        f.texts_with("type:tasks page:this", &options),
        vec!["Mleko", "Chleb"]
    );
    assert!(f.texts("type:tasks page:this").is_empty());
    assert_eq!(
        f.texts_with("ref:this", &options),
        vec![
            "Farba: [lista](../Zakupy.md)",
            "Kupić płytki #zakupy",
            "Kupić farbę #zakupy"
        ]
    );
}

#[test]
fn pages() {
    let f = Fixture::new();
    assert_eq!(
        f.texts("type:pages path:Projekty/"),
        vec!["Projekty/Budżet.md", "Projekty/Dom.md"]
    );
    assert_eq!(f.texts("type:pages tag:projekt"), vec!["Projekty/Dom.md"]);
    assert_eq!(f.texts("type:pages page:Remont"), vec!["Projekty/Dom.md"]);
    assert_eq!(
        f.texts("type:pages page:dom"),
        vec!["Archiwum/Stare/Dom.md", "Projekty/Dom.md"]
    );
    assert_eq!(
        f.texts("type:pages date:today"),
        vec!["journals/2026-10-14.md"]
    );
    assert_eq!(
        f.texts("type:pages date:any sort:-date"),
        vec![
            "journals/2026-10-14.md",
            "journals/2026-10-13.md",
            "journals/2026-10-12.md"
        ]
    );
    assert_eq!(
        f.texts("type:pages \"Stary dom\""),
        vec!["Archiwum/Stare/Dom.md"]
    );
    assert_eq!(
        f.texts("type:pages kowalski"),
        vec![
            "journals/2026-10-12.md",
            "journals/2026-10-14.md",
            "Ludzie/Jan Kowalski.md"
        ]
    );
    assert_eq!(
        f.texts("type:pages ref:Janek"),
        vec!["journals/2026-10-12.md", "Notatki.md"]
    );
    assert_eq!(f.run("type:pages").total, 9);
}

#[test]
fn reminders() {
    let f = Fixture::new();
    let all = f.run("type:reminders");
    assert_eq!(all.kind, QueryType::Reminders);
    assert_eq!(all.total, 3);
    let at = |r: &QueryResult, i: usize| r.items[i].reminder.as_ref().unwrap().at;
    assert_eq!(at(&all, 0).date, date(2026, 10, 13));
    assert_eq!(at(&all, 0).time, Some(time(8, 0, 0, 0)));
    assert_eq!(at(&all, 1).date, date(2026, 10, 14));
    assert_eq!(at(&all, 1).time, Some(time(17, 30, 0, 0)));
    assert!(all.items[1].task.is_some());
    assert!(all.items[2].reminder.as_ref().unwrap().alarm);
    assert_eq!(f.run("remind:today").total, 1);
    assert_eq!(f.run("remind:>=today").total, 2);
    assert_eq!(f.run("remind:overdue").total, 1);
    let evening = QueryOptions {
        now: Some(time(18, 0, 0, 0)),
        ..Default::default()
    };
    assert_eq!(
        f.run_with("remind:overdue", &evening, Weekday::Monday)
            .total,
        2
    );
    assert_eq!(f.run("type:reminders status:open").total, 1);
    assert!(
        f.run("type:reminders sort:-remind").items[0]
            .reminder
            .as_ref()
            .unwrap()
            .alarm
    );
    assert_eq!(f.run("type:tasks remind:today").total, 1);
    assert_eq!(f.run("type:tasks remind:none status:open").total, 10);
}

#[test]
fn groups() {
    let f = Fixture::new();
    let by_page = f.run("status:open group:page path:journals");
    assert_eq!(by_page.groups.len(), 3);
    assert_eq!(by_page.groups[0].label, "2026-10-12");
    assert_eq!(by_page.groups[0].key, "journals/2026-10-12.md");
    assert_eq!(by_page.groups[1].items.len(), 2);

    let by_status = f.run("type:tasks group:status path:journals");
    let keys: Vec<&str> = by_status.groups.iter().map(|g| g.key.as_str()).collect();
    assert_eq!(keys, vec!["doing", "todo", "done"]);
    assert_eq!(by_status.groups[0].label, "In progress");
    assert!(by_status.groups[0].label_tr.is_some());

    let by_due = f.run("type:tasks path:Zakupy,journals/2026-10-14 group:due");
    assert_eq!(by_due.groups.len(), 3);
    assert_eq!(by_due.groups[0].key, "2026-10-14");
    assert_eq!(by_due.groups[1].key, "2026-10-16");
    assert_eq!(by_due.groups[2].key, "");
    assert_eq!(by_due.groups[2].label, "No date");
    assert_eq!(by_due.groups[2].items.len(), 2);

    let by_tag = f.run("type:tasks path:Projekty/Dom group:tag");
    let tag_keys: Vec<String> = by_tag
        .groups
        .iter()
        .map(|g| format!("{}={}", g.key, g.items.len()))
        .collect();
    assert_eq!(tag_keys, vec!["projekt=4", "remont/łazienka=1", "zakupy=1"]);
    assert_eq!(by_tag.groups[0].label, "#projekt");

    let by_priority = f.run("status:open group:priority path:Projekty,Zakupy");
    let prio: Vec<&str> = by_priority.groups.iter().map(|g| g.key.as_str()).collect();
    assert_eq!(prio, vec!["high", "none", "low"]);
    assert_eq!(by_priority.groups[1].label, "Normal");

    let blocks_by_status = f.run("type:blocks path:Zakupy group:status");
    assert_eq!(blocks_by_status.groups.last().unwrap().label, "No status");

    let limited = f.run("status:open group:page limit:1");
    assert_eq!(limited.groups.len(), 1);
    assert_eq!(limited.total, 11);
}

#[test]
fn wildcards_are_linear() {
    let mut index = VaultIndex::default();
    for i in 0..300 {
        let name = format!("{}x{}{i}y", "a".repeat(20), "a".repeat(40));
        index.update(&format!("Strony/{name}.md"), &format!("- [ ] zadanie {i}"));
    }
    let stars = "*a".repeat(16);
    let start = std::time::Instant::now();
    assert_eq!(
        run_in(&index, &format!("type:tasks page:{stars}*x*y")).total,
        300
    );
    assert_eq!(
        run_in(&index, &format!("type:tasks path:strony/{stars}*x")).total,
        300
    );
    assert_eq!(
        run_in(&index, &format!("type:tasks page:{stars}*z")).total,
        0
    );
    assert_eq!(
        run_in(&index, &format!("type:pages path:{stars}*z")).total,
        0
    );
    let ms = start.elapsed().as_millis();
    assert!(ms < 20000, "wildcard queries took {ms} ms");
}

#[test]
fn sorts_by_page_names() {
    let titles = [
        "Strona 10",
        "strona 2",
        "Łódź",
        "Lublin",
        "Żywiec",
        "Źródło",
        "Z\u{0307}ywiec",
        "Zakopane",
        "ćma",
        "Cyrk",
        "éclair",
        "Ecz",
        "dom",
        "Dom",
        "Strona 007",
        "Strona 8",
        "İstanbul",
        "istanbul",
        "ŁÓDŹ kaliska",
        "zażółć",
    ];
    let mut index = VaultIndex::default();
    for t in titles {
        index.update(
            &format!("{t}.md"),
            "- [ ] zadanie #lista\n- [ ] drugie #lista",
        );
    }
    let mut expected: Vec<String> = titles.iter().map(|s| s.to_string()).collect();
    expected.sort_by(|a, b| {
        brulion_index::textutil::compare_names(a, b)
            .then_with(|| brulion_util::strings::utf16_cmp(a, b))
    });
    let pages = |r: &QueryResult| {
        let mut out: Vec<String> = Vec::new();
        for item in &r.items {
            let page = item.path[..item.path.len() - 3].to_owned();
            if out.last() != Some(&page) {
                out.push(page);
            }
        }
        out
    };
    assert_eq!(pages(&run_in(&index, "type:pages tag:lista")), expected);
    assert_eq!(
        pages(&run_in(&index, "type:pages tag:lista sort:page")),
        expected
    );
    assert_eq!(pages(&run_in(&index, "type:tasks sort:page")), expected);
    let reversed: Vec<String> = expected.iter().rev().cloned().collect();
    assert_eq!(pages(&run_in(&index, "type:tasks sort:-page")), reversed);
    let groups: Vec<String> = run_in(&index, "type:tasks group:page")
        .groups
        .iter()
        .map(|g| g.key[..g.key.len() - 3].to_owned())
        .collect();
    assert_eq!(groups, expected);
}

#[test]
fn reminder_overdue_is_wall_clock() {
    // Reminders are local wall-clock times: in a DST gap (2026-03-29 02:00 → 03:00 in Poland)
    // "02:30" is still before "03:15". (No time zone enters a run here at all.)
    let mut index = VaultIndex::default();
    index.update(
        "N.md",
        "- nocna zmiana ⏰ 2026-03-29 02:30\n- później ⏰ 2026-03-29 03:20",
    );
    let options = QueryOptions {
        now: Some(Time::new(3, 15, 0, 0).unwrap()),
        ..Default::default()
    };
    let overdue = run_query(
        &parsed("remind:overdue"),
        &index,
        date(2026, 3, 29),
        Weekday::Monday,
        &options,
    )
    .total;
    assert_eq!(overdue, 1);
}

#[test]
fn empty_index_and_empty_query() {
    let empty = VaultIndex::default();
    let r = run_in(&empty, "status:open");
    assert_eq!(r.total, 0);
    assert!(r.items.is_empty());
    assert!(r.groups.is_empty());
    assert!(Fixture::new().run("").total > 20);
}

#[test]
fn query_resolves_names_rows() {
    let rows: &[(&str, &str, bool)] = &[
        ("page", "page:Łódź", true),
        (
            "strona, negated",
            "-strona:\"Żółta łódź\" status:open",
            true,
        ),
        ("page:this", "page:this", true),
        ("ref", "ref:[[Zażółć gęślą jaźń]]", true),
        (
            "linki among others",
            "tag:praca linki:[[Ćma]] sort:due",
            true,
        ),
        ("tag", "tag:praca", false),
        ("path", "path:Projekty/ status:todo", false),
        ("dates and text", "due:<today \"źdźbło\" group:page", false),
        ("empty", "", false),
    ];
    for (name, source, resolves) in rows {
        assert_eq!(query_resolves_names(&parsed(source)), *resolves, "{name}");
    }
}

#[test]
fn query_cache_follows_edits() {
    let mut index = VaultIndex::default();
    index.update(
        "A.md",
        "- [ ] pierwsze 📅 2026-10-15 #praca\n- [ ] drugie #praca",
    );
    index.update("Łódź.md", "- [ ] w Łodzi 📅 2026-10-14 #praca");
    index.update("Lodz.md", "- [ ] w Lodz #praca\n- [x] zrobione #praca");
    index.update("Zebra.md", "- [ ] zebra #praca\n- [ ] bez tagu");
    let q = parsed("tag:praca sort:page");
    let mon = Weekday::Monday;
    let none = QueryOptions::default();
    let mut cache = QueryCache::new();
    assert_eq!(full(&cache.result(&index)), full(&QueryResult::default()));
    assert_eq!(
        full(&cache.run(&q, &index, TODAY, mon, &none)),
        full(&run_query(&q, &index, TODAY, mon, &none))
    );
    assert!(cache.last_sync().full);
    assert_eq!(
        pages_of(&cache.result(&index)),
        vec!["A.md", "Lodz.md", "Łódź.md", "Zebra.md"]
    );
    assert_eq!(cache.total(), 6);

    index.update(
        "A.md",
        "- [ ] pierwsze zmienione #praca\n- [ ] trzecie #praca\n- [ ] czwarte",
    );
    assert_eq!(
        full(&cache.run(&q, &index, TODAY, mon, &none)),
        full(&run_query(&q, &index, TODAY, mon, &none))
    );
    assert!(!cache.last_sync().full);
    let changed: Vec<&str> = cache.last_sync().changed.iter().map(|p| &**p).collect();
    assert_eq!(changed, vec!["A.md"]);
    assert_eq!(cache.items_of_path("A.md", &index).len(), 2);
    assert!(
        cache.items_of_path("A.md", &index)[0]
            .task
            .as_ref()
            .unwrap()
            .text
            .starts_with("pierwsze zmienione")
    );
    assert!(cache.items_of_path("Nie ma.md", &index).is_empty());
    assert_eq!(cache.total(), 6);
    #[expect(
        clippy::disallowed_types,
        reason = "tests public QueryCache::items_of(&HashSet<&str>) membership-filter API"
    )]
    {
        use std::collections::HashSet;
        let some: HashSet<&str> = HashSet::from(["Zebra.md", "A.md", "Łódź.md", "Nie ma.md"]);
        let mut expected = run_query(&q, &index, TODAY, mon, &none);
        expected.items.retain(|i| some.contains(&*i.path));
        let got = QueryResult {
            kind: expected.kind,
            total: expected.total,
            items: cache.items_of(&some, &index),
            groups: Vec::new(),
        };
        assert_eq!(full(&got), full(&expected));
        assert_eq!(got.items.len(), 4);
        assert_eq!(pages_of(&got), vec!["A.md", "Łódź.md", "Zebra.md"]);
        assert!(cache.items_of(&HashSet::new(), &index).is_empty());
        assert!(
            cache
                .items_of(&HashSet::from(["Nie ma.md"]), &index)
                .is_empty()
        );
        assert!(QueryCache::new().items_of(&some, &index).is_empty());
    }

    cache.update(&q, &index, TODAY, mon, &none);
    assert!(!cache.last_sync().any());

    index.update("Ćma.md", "- [ ] ćma #praca/dom");
    assert_eq!(
        full(&cache.run(&q, &index, TODAY, mon, &none)),
        full(&run_query(&q, &index, TODAY, mon, &none))
    );
    assert!(!cache.last_sync().full);

    index.rename(
        "Zebra.md",
        "Archiwum/Zebra.md",
        "- [ ] zebra #praca\n- [ ] bez tagu",
    );
    let renamed = cache.run(&q, &index, TODAY, mon, &none);
    assert_eq!(
        full(&renamed),
        full(&run_query(&q, &index, TODAY, mon, &none))
    );
    let changed: Vec<&str> = cache.last_sync().changed.iter().map(|p| &**p).collect();
    assert_eq!(changed, vec!["Archiwum/Zebra.md", "Zebra.md"]);
    assert!(pages_of(&renamed).contains(&"Archiwum/Zebra.md".to_owned()));
    assert!(!pages_of(&renamed).contains(&"Zebra.md".to_owned()));

    let tomorrow = TODAY.tomorrow().unwrap();
    cache.update(&q, &index, tomorrow, mon, &none);
    assert!(cache.last_sync().full);
    cache.update(&q, &index, tomorrow, Weekday::Sunday, &none);
    assert!(cache.last_sync().full);
    let here = QueryOptions {
        current_path: "A.md".into(),
        ..Default::default()
    };
    cache.update(&q, &index, tomorrow, Weekday::Sunday, &here);
    assert!(cache.last_sync().full);
    cache.update(&q, &index, tomorrow, Weekday::Sunday, &here);
    assert!(!cache.last_sync().any());
    let other = parsed("tag:praca sort:-page");
    cache.update(&other, &index, tomorrow, Weekday::Sunday, &here);
    assert!(cache.last_sync().full);
    let mut copy = VaultIndex::default();
    for p in index.paths().iter() {
        copy.update(p, &index.content(p).unwrap());
    }
    assert_eq!(
        full(&cache.run(&other, &copy, TODAY, mon, &none)),
        full(&run_query(&other, &copy, TODAY, mon, &none))
    );
    assert!(cache.last_sync().full);
    cache.clear();
    assert_eq!(cache.total(), 0);
    cache.update(&other, &copy, TODAY, mon, &none);
    assert!(cache.last_sync().full);
    let moved = cache;
    assert_eq!(
        full(&moved.result(&copy)),
        full(&run_query(&other, &copy, TODAY, mon, &none))
    );
}

#[test]
fn query_cache_names_and_clock() {
    let mut index = VaultIndex::default();
    index.update("Notatka.md", "- [ ] o [[Jan]] #osoba\n- [ ] inne");
    index.update(
        "Dziennik.md",
        "- dzwonić ⏰ 2026-10-13 09:00\n- jutro ⏰ 2026-10-15 09:00",
    );
    let mon = Weekday::Monday;
    let mut ref_cache = QueryCache::new();
    let mut tag = QueryCache::new();
    let mut remind = QueryCache::new();
    let ref_query = parsed("ref:[[Jan]]");
    let tag_query = parsed("#osoba");
    let remind_query = parsed("remind:overdue");
    let mut options = QueryOptions {
        now: Some(time(12, 0, 0, 0)),
        ..Default::default()
    };
    ref_cache.update(&ref_query, &index, TODAY, mon, &options);
    tag.update(&tag_query, &index, TODAY, mon, &options);
    remind.update(&remind_query, &index, TODAY, mon, &options);
    index.update("Ludzie/Jan.md", "- osoba");
    assert_eq!(
        full(&ref_cache.run(&ref_query, &index, TODAY, mon, &options)),
        full(&run_query(&ref_query, &index, TODAY, mon, &options))
    );
    assert!(ref_cache.last_sync().full);
    tag.update(&tag_query, &index, TODAY, mon, &options);
    assert!(!tag.last_sync().full);
    index.update("Inna.md", "- spotkanie #jan");
    assert_eq!(
        full(&ref_cache.run(&ref_query, &index, TODAY, mon, &options)),
        full(&run_query(&ref_query, &index, TODAY, mon, &options))
    );
    assert_eq!(ref_cache.total(), 2);
    assert_eq!(
        remind
            .run(&remind_query, &index, TODAY, mon, &options)
            .total,
        1
    );
    assert!(remind.last_sync().full);
    options.now = Some(time(8, 0, 0, 0));
    assert_eq!(
        full(&remind.run(&remind_query, &index, TODAY, mon, &options)),
        full(&run_query(&remind_query, &index, TODAY, mon, &options))
    );
    assert!(remind.last_sync().full);
}

#[test]
fn query_cache_ties_and_groups() {
    let mut index = VaultIndex::default();
    index.update(
        "b.md",
        "- dwa razy ⏰ 2026-10-14 08:00 i ⏰ 2026-10-14 08:00 #a\n- [ ] zadanie #a #b\n  - [ ] podzadanie #c",
    );
    index.update("a.md", "- rano ⏰ 2026-10-14 08:00 #b\n- [ ] też #b");
    index.update("c.md", "- [ ] bez tagu ⏰ 2026-10-14 07:00");
    let here = QueryOptions {
        current_path: "b.md".into(),
        ..Default::default()
    };
    let mon = Weekday::Monday;
    for source in [
        "type:reminders sort:remind",
        "type:reminders",
        "group:tag",
        "group:page limit:2",
        "page:this",
        "type:blocks tag:a",
        "group:status sort:-page",
    ] {
        let q = parsed(source);
        let mut cache = QueryCache::new();
        assert_eq!(
            full(&cache.run(&q, &index, TODAY, mon, &here)),
            full(&run_query(&q, &index, TODAY, mon, &here)),
            "{source}"
        );
        index.update(
            "a.md",
            "- rano ⏰ 2026-10-14 08:00 #b\n- [ ] też #b #c\n- znów ⏰ 2026-10-14 08:00",
        );
        let b = index.content("b.md").unwrap().to_string();
        index.update("b.md", &(b + "\n- [ ] dopisane #a"));
        assert_eq!(
            full(&cache.run(&q, &index, TODAY, mon, &here)),
            full(&run_query(&q, &index, TODAY, mon, &here)),
            "{source}"
        );
        assert!(!cache.last_sync().full, "{source}");
        index.update("a.md", "- rano ⏰ 2026-10-14 08:00 #b\n- [ ] też #b");
        let b = index.content("b.md").unwrap().to_string();
        let cut = b.split("\n- [ ] dopisane").next().unwrap().to_owned();
        index.update("b.md", &cut);
    }
    let mut cache = QueryCache::new();
    let r = cache.run(
        &parsed("type:reminders sort:remind"),
        &index,
        TODAY,
        mon,
        &QueryOptions::default(),
    );
    assert_eq!(r.total, 4);
    let paths: Vec<&str> = r.items.iter().map(|i| &*i.path).collect();
    assert_eq!(paths, vec!["c.md", "a.md", "b.md", "b.md"]);
}

#[test]
fn german_date_filters_match_english() {
    let f = Fixture::new();
    let pairs: &[(&str, &str, &str)] = &[
        ("due:heute", "due:heute", "due:today"),
        ("fällig:heute", "fällig:heute", "due:today"),
        ("fällig:überfällig", "fällig:überfällig", "due:overdue"),
        (
            "faellig:ueberfaellig",
            "faellig:ueberfaellig",
            "due:overdue",
        ),
        ("FÄLLIG:ÜBERFÄLLIG", "FÄLLIG:ÜBERFÄLLIG", "due:overdue"),
        (
            "fällig:diese-woche",
            "fällig:diese-woche status:offen",
            "due:this-week status:open",
        ),
        (
            "termin:nächste-woche",
            "termin:nächste-woche",
            "due:next-week",
        ),
        (
            "termin:naechste-woche",
            "termin:naechste-woche",
            "due:next-week",
        ),
        (
            "fällig:letzte-woche",
            "fällig:letzte-woche",
            "due:last-week",
        ),
        (
            "fällig:dieser-monat",
            "fällig:dieser-monat",
            "due:this-month",
        ),
        ("fällig:keine", "fällig:keine", "due:none"),
        ("fällig:ohne", "fällig:ohne", "due:none"),
        ("fällig:beliebig", "fällig:beliebig", "due:any"),
        ("fällig:vorhanden", "fällig:vorhanden", "due:any"),
        ("geplant:morgen", "geplant:morgen", "scheduled:tomorrow"),
        ("beginn:heute", "beginn:heute", "start:today"),
        (
            "erledigt:diese-woche",
            "erledigt:diese-woche",
            "done:this-week",
        ),
        ("erstellt:<heute", "erstellt:<heute", "created:<today"),
        (
            "within 7 days (German units)",
            "fällig:<=+7tage sortieren:fällig",
            "due:<=+7d sort:due",
        ),
        (
            "range with German day words",
            "fällig:gestern..übermorgen",
            "due:2026-10-13..2026-10-16",
        ),
        ("weekday freitag", "fällig:freitag", "due:2026-10-16"),
        ("weekday sonntag", "fällig:sonntag", "due:2026-10-18"),
        ("weekday dienstag", "fällig:dienstag", "due:2026-10-20"),
        (
            "mixed languages",
            "stan:offen fällig:heute..+7tage sortuj:due",
            "status:open due:today..+7d sort:due",
        ),
        (
            "reminders overdue",
            "erinnerung:überfällig",
            "remind:overdue",
        ),
        ("reminders today", "erinnerung:heute", "remind:today"),
        ("reminders >= today", "erinnerung:>=heute", "remind:>=today"),
        (
            "journal date today",
            "art:seiten datum:heute",
            "type:pages date:today",
        ),
        (
            "journal date range",
            "art:seiten datum:gestern..heute sortieren:-datum",
            "type:pages date:yesterday..today sort:-date",
        ),
    ];
    for &(name, german, english) in pairs {
        assert_eq!(f.texts(german), f.texts(english), "{name}");
    }

    // Sanity check exact items for key German queries.
    assert_eq!(f.texts("due:heute"), vec!["Odebrać paczkę"]);
    assert_eq!(
        f.texts("fällig:überfällig"),
        vec!["Kupić płytki #zakupy", "Wysłać ofertę"]
    );
    assert_eq!(f.texts("fällig:freitag"), vec!["Malowanie salonu #dom"]);

    // Week start affects `fällig:diese-woche` just like `due:this-week`.
    let o = QueryOptions::default();
    assert_eq!(
        f.run_with("fällig:diese-woche status:offen", &o, Weekday::Monday)
            .total,
        4
    );
    assert_eq!(
        f.run_with("fällig:diese-woche status:offen", &o, Weekday::Sunday)
            .total,
        3
    );

    // Property date filters also accept German date expressions.
    let mut index = VaultIndex::default();
    index.update("A.md", "---\nfrist: 2026-10-10\n---\n# A\n");
    index.update("B.md", "---\nfrist: 2026-10-14\n---\n# B\n");
    index.update("C.md", "---\nfrist: 2026-10-16\n---\n# C\n");
    index.update("D.md", "---\nfrist: 2026-10-25\n---\n# D\n");
    let pages = |source: &str| describe(&index, &run_in(&index, source));
    assert_eq!(pages("art:seiten frist::heute"), vec!["B.md"]);
    assert_eq!(pages("art:seiten frist::überfällig"), vec!["A.md"]);
    assert_eq!(pages("art:seiten frist::freitag"), vec!["C.md"]);
    assert_eq!(pages("art:seiten frist::diese-woche"), vec!["B.md", "C.md"]);
    assert_eq!(
        pages("art:seiten frist::heute..+7tage"),
        vec!["B.md", "C.md"]
    );
}
