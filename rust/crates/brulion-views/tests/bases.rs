//! tst_views_bases.cpp ported: Obsidian Bases — the fixtures of tests/fixtures read, run over a
//! small Polish notebook of books, and written back (order, sort) byte for byte elsewhere.

mod common;

use brulion_dataview::{English, canonical_key};
use brulion_index::{VaultConfig, VaultIndex};
use brulion_markdown::Value;
use brulion_views::*;
use common::*;
use jiff::civil::datetime;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("fixture")
}

fn build() -> VaultIndex {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update(
        "Książki/Lalka.md",
        &lines(&[
            "---",
            "autor: \"[[Bolesław Prus]]\"",
            "cena: 39.9",
            "strony: 680",
            "stan: czytam",
            "okladka: \"[[lalka.jpg]]\"",
            "tags: [książka]",
            "---",
            "Powieść.",
        ]),
    );
    index.update(
        "Książki/Quo vadis.md",
        &lines(&[
            "---",
            "autor: \"[[Henryk Sienkiewicz]]\"",
            "cena: 25",
            "strony: 600",
            "stan: do przeczytania",
            "tags: [książka]",
            "---",
            "Powieść.",
        ]),
    );
    index.update(
        "Książki/Ferdydurke.md",
        &lines(&[
            "---",
            "autor: \"[[Witold Gombrowicz]]\"",
            "cena: 45",
            "strony: 300",
            "stan: przeczytana",
            "tags: [książka/polska]",
            "---",
            "Powieść.",
        ]),
    );
    index.update(
        "Inne/Tygrys.md",
        &lines(&["---", "cena: 10", "tags: [książka]", "---", "Inna."]),
    );
    index.update("Ludzie/Bolesław Prus.md", "Pisarz.");
    index.update("Książki/lalka.jpg", "");
    index.update("Książki/okładka.png", "");
    index.update(
        "Czytelnia.md",
        &lines(&["```base", "views:", "  - type: table", "```"]),
    );
    index
}

fn options(current: &str) -> ViewOptions {
    ViewOptions {
        today: TODAY,
        now: Some(datetime(2026, 10, 14, 10, 0, 0, 0)),
        current_path: current.to_owned(),
        new_pages_folder: "Nowe".to_owned(),
        ..ViewOptions::default()
    }
}

fn books() -> Base {
    parse_base(&fixture("ksiazki.base"), &English).expect("base")
}

fn run(index: &VaultIndex, base: &Base, view: usize, current: &str) -> ViewResult {
    match run_base(base, view, index, &options(current)) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("base error: {e}");
            ViewResult::default()
        }
    }
}

const BASE: &str = "Książki/Książki.base";

fn parse(yaml: &str) -> Base {
    parse_base(yaml, &English).expect("base")
}

#[test]
fn reads_the_base() {
    let b = books();
    assert_eq!(b.views.len(), 5);
    assert_eq!(b.views[0].kind, ViewKind::Table);
    assert_eq!(b.views[1].kind, ViewKind::Gallery);
    assert_eq!(b.views[2].kind, ViewKind::Board);
    assert_eq!(b.views[3].kind, ViewKind::List);
    assert_eq!(b.views[4].kind, ViewKind::Map);
    assert!(b.views[4].notice.is_empty());
    assert_eq!(b.views[0].name, "Wszystkie");
    assert_eq!(b.views[0].sort.len(), 1);
    assert!(b.views[0].sort[0].descending);
    assert_eq!(b.views[2].group_order.as_ref().map(Vec::len), Some(3));
    assert_eq!(b.views[3].limit, 1);
    assert_eq!(b.display_names["note.autor"], "Autor");
    assert_eq!(b.display_names["file.name"], "Tytuł");
    // A formula comes after those it reads. (Formula names are canonical keys, as Dataview's
    // fields: "cena_brutto" -> "cenabrutto".)
    let names: Vec<&str> = b.formulas.iter().map(|(n, _)| n.as_str()).collect();
    let brutto = names
        .iter()
        .position(|n| *n == canonical_key("cena_brutto"))
        .expect("brutto");
    let na_strone = names
        .iter()
        .position(|n| *n == canonical_key("na_strone"))
        .expect("na_strone");
    assert!(brutto < na_strone);
    assert_eq!(names.len(), 3);
    assert!(b.problems.is_empty(), "{}", b.problems.join("\n"));
    assert_eq!(base_view_named(&b, "stan"), 2);
    assert_eq!(base_view_named(&b, "nie ma"), 0);
    assert_eq!(base_property("autor"), "note.autor");
    assert_eq!(base_property("file.name"), "file.name");
}

#[test]
fn table() {
    let index = build();
    let v = run(&index, &books(), 0, BASE);
    // In Książki/ with the tag (a nested tag too), by price, highest first.
    assert_eq!(
        paths(&v),
        s(&[
            "Książki/Ferdydurke.md",
            "Książki/Lalka.md",
            "Książki/Quo vadis.md"
        ])
    );
    assert_eq!(
        labels(&v),
        s(&["Tytuł", "Autor", "cena", "Cena brutto", "strony"])
    );
    let lalka = &v.rows[1];
    assert_eq!(lalka.cells[0].markdown, "[[Lalka]]");
    assert_eq!(lalka.cells[1].markdown, "[[Bolesław Prus]]");
    assert_eq!(lalka.cells[2].value, Value::Double(39.9));
    assert_eq!(lalka.cells[3].markdown, "49.077");
    assert!(v.columns[1].editable);
    assert_eq!(v.columns[1].property, "autor");
    assert!(!v.columns[3].editable);
    assert_eq!(v.columns[2].summary_text, "109.9");
    assert_eq!(v.columns[4].summary_text, "526.7"); // the custom summary
    assert_eq!(v.columns[2].sort_key, "note.cena");
    // New rows go where the filters say: the folder and the tag.
    assert_eq!(v.new_row.folder, "Książki");
    assert_eq!(v.new_row.tags, s(&["książka"]));
}

#[test]
fn cards() {
    let index = build();
    let v = run(&index, &books(), 1, BASE);
    assert_eq!(v.kind, ViewKind::Gallery);
    let lalka = v
        .rows
        .iter()
        .find(|r| r.path == "Książki/Lalka.md")
        .expect("lalka");
    assert_eq!(lalka.cover, "Książki/lalka.jpg");
    assert_eq!(lalka.cover_kind, "file");
}

#[test]
fn kanban() {
    let index = build();
    let v = run(&index, &books(), 2, BASE);
    assert_eq!(v.kind, ViewKind::Board);
    assert_eq!(v.group_kind, "property");
    assert_eq!(v.group_property, "stan");
    let groups: Vec<String> = v
        .groups
        .iter()
        .map(|g| format!("{}={}", g.label, g.rows.len()))
        .collect();
    assert_eq!(
        groups,
        s(&["do przeczytania=1", "czytam=1", "przeczytana=1"])
    );
    let quo = &v.rows[v.groups[0].rows[0]];
    assert_eq!(quo.path, "Książki/Quo vadis.md");
    let e = move_edit(&v, quo, Some(0), 1).expect("edit");
    let r = apply_row_edit(
        &index.content(&quo.path).expect("content"),
        &e,
        TODAY,
        &English,
    );
    assert!(r.content.contains("stan: czytam"));
    assert!(new_page_content(&v, Some(2), None).contains("stan: przeczytana"));
}

#[test]
fn list_with_its_own_filter_and_limit() {
    let index = build();
    let v = run(&index, &books(), 3, BASE);
    assert_eq!(v.kind, ViewKind::List);
    assert_eq!(paths(&v), s(&["Książki/Quo vadis.md"]));
    assert_eq!(v.total, 1);
    // The map view is now a real ViewKind::Map without a table fallback notice.
    let map = run(&index, &books(), 4, BASE);
    assert_eq!(map.kind, ViewKind::Map);
    assert!(map.notice.is_empty());
}

#[test]
fn problems_are_shown_not_fatal() {
    let index = build();
    let bad = parse(&fixture("zle.base"));
    let problems = bad.problems.join("\n");
    assert!(problems.contains("Regular expressions"), "{problems}");
    assert!(problems.contains("unknownFunction"), "{problems}");
    assert!(
        problems.contains("“a”") && problems.contains("“b”") && problems.contains("“c”"),
        "{problems}"
    );
    assert!(problems.contains("“d”"), "{problems}");
    assert_eq!(bad.formulas.len(), 1); // ok
    let kanban = run(&index, &bad, 0, "Zle.base");
    assert_eq!(kanban.kind, ViewKind::Table);
    assert!(!kanban.notice.is_empty());
    let plugin = run(&index, &bad, 1, "Zle.base");
    assert!(plugin.notice.contains("timeline"));
    assert_eq!(plugin.rows.len(), 4); // the books (the tag); statements that do not parse match nothing
    let tygrys = plugin
        .rows
        .iter()
        .find(|r| r.path == "Inne/Tygrys.md")
        .expect("tygrys");
    assert_eq!(tygrys.cells[1].markdown, "20");
    assert!(tygrys.cells[2].empty);
}

#[test]
fn every_file_without_filters() {
    let index = build();
    let all = parse("");
    assert_eq!(all.views.len(), 1);
    let v = run(&index, &all, 0, "Czytelnia.md");
    // Notes and attachments, the page showing it included (a base does not list only itself).
    assert!(paths(&v).contains(&"Książki/okładka.png".to_owned()));
    assert!(paths(&v).contains(&"Czytelnia.md".to_owned()));
    assert_eq!(v.rows.len(), 8); // six notes, two pictures
    // An attachment row: its file name, no properties.
    let files = parse(&lines(&[
        "filters: 'file.ext == \"png\"'",
        "views:",
        "  - type: table",
        "    order: [file.name, file.ext, cena]",
    ]));
    let png = run(&index, &files, 0, BASE);
    assert_eq!(paths(&png), s(&["Książki/okładka.png"]));
    assert_eq!(png.rows[0].cells[1].markdown, "png");
    assert!(png.rows[0].cells[2].empty);
}

#[test]
fn this_is_the_page_showing_it() {
    let index = build();
    let b = parse(&lines(&[
        "filters: file.hasLink(this.file)",
        "views:",
        "  - type: list",
    ]));
    let v = run(&index, &b, 0, "Ludzie/Bolesław Prus.md");
    assert_eq!(paths(&v), s(&["Książki/Lalka.md"]));
    let folder = parse("filters: file.inFolder(this.file.folder)\n");
    assert_eq!(run(&index, &folder, 0, BASE).rows.len(), 5); // books and pictures
}

#[test]
fn not_yaml() {
    assert!(parse_base("to nie jest YAML", &English).is_err());
    assert!(parse_base(&"a".repeat(MAX_BASE_BYTES + 1), &English).is_err());
    // Filters nested too deep are left out with a problem, never a crash.
    let mut deep = "filters:\n".to_owned();
    for i in 0..80 {
        deep += &" ".repeat(2 * i + 2);
        deep += "and:\n";
        deep += &" ".repeat(2 * i + 2);
        deep += "  -\n";
    }
    let _ = parse_base(&deep, &English);
}

#[test]
fn order_written_back() {
    let yaml = fixture("ksiazki.base");
    let out =
        set_base_view_order(&yaml, 0, &s(&["file.name", "cena", "Data zakupu"])).expect("order");
    // Only the order lines changed.
    assert!(out.contains(
        "    order:\n      - file.name\n      - cena\n      - \"Data zakupu\"\n    sort:\n"
    ));
    let expected = yaml.replace(
        "      - autor\n      - cena\n      - formula.cena_brutto\n      - strony\n",
        "      - cena\n      - \"Data zakupu\"\n",
    );
    assert_eq!(out, expected);
    // A flow list becomes a block list; the comment on the type line stays.
    let cards = set_base_view_order(&yaml, 1, &s(&["file.name"])).expect("cards");
    assert!(cards.contains("  - type: cards   # a gallery\n"));
    assert!(
        cards.contains("    image: note.okladka\n    order:\n      - file.name\n  - type: kanban")
    );
    // A view without order gets one.
    let kanban = set_base_view_order(&yaml, 4, &s(&["file.name", "stan"])).expect("kanban");
    assert!(kanban.ends_with("    order:\n      - file.name\n      - stan\n"));
    // It reads back.
    let back = parse(&out);
    assert_eq!(
        back.views[0].order,
        s(&["file.name", "cena", "Data zakupu"])
    );
}

#[test]
fn sort_written_back() {
    let yaml = fixture("ksiazki.base");
    let sort = vec![
        BaseSort {
            property: "note.cena".into(),
            descending: false,
        },
        BaseSort {
            property: "file.name".into(),
            descending: true,
        },
    ];
    let out = set_base_view_sort(&yaml, 1, &sort).expect("sort");
    assert!(out.contains(
        "    sort:\n      - property: note.cena\n        direction: ASC\n      - property: file.name\n        direction: DESC\n"
    ));
    let back = parse(&out);
    assert_eq!(back.views[1].sort, sort);
    // Removed.
    let none = set_base_view_sort(&yaml, 0, &[]).expect("none");
    assert!(!none.contains("direction: DESC"));
    assert!(none.contains("      - strony\n    summaries:"));
    // CRLF stays.
    let crlf = yaml.replace('\n', "\r\n");
    let c = set_base_view_sort(
        &crlf,
        0,
        &[BaseSort {
            property: "cena".into(),
            descending: false,
        }],
    )
    .expect("crlf");
    assert_eq!(c.matches('\n').count(), c.matches("\r\n").count());
}

#[test]
fn unsafe_yaml_is_refused() {
    let a = s(&["a"]);
    assert!(set_base_view_order("views: [{type: table}]\n", 0, &a).is_none());
    assert!(
        set_base_view_order("views:\n  - {type: table, order: [a]}\n", 0, &s(&["b"])).is_none()
    );
    assert!(set_base_view_order("filters: x\n", 0, &a).is_none());
    assert!(set_base_view_order("views:\n  - type: table\n", 3, &a).is_none());
    assert!(set_base_view_order("views:\n- type: table\n  name: T\n", 0, &a).is_some());
}

#[test]
fn scalar_order_string_is_treated_as_single_column() {
    let yaml = "views:\n  - type: table\n    name: Zadania\n    order: status\n  - type: list\n    name: Polskie\n    order: kategoria_żółć\n";
    let base = parse(yaml);
    assert_eq!(base.views.len(), 2);
    assert_eq!(base.views[0].order, s(&["status"]));
    assert_eq!(base.views[1].order, s(&["kategoria_żółć"]));
}

fn grouped(notes: &[(&str, &str)]) -> ViewResult {
    let mut index = VaultIndex::new(VaultConfig::default());
    for (path, front) in notes {
        index.update(path, &lines(&["---", front, "---", "Treść."]));
    }
    let base = parse("views:\n  - type: table\n    groupBy:\n      property: kategoria\n");
    run_base(&base, 0, &index, &options("Zadania.base")).expect("view")
}

fn group_rows(v: &ViewResult) -> Vec<(String, Vec<String>)> {
    v.groups
        .iter()
        .map(|g| {
            (
                g.label.clone(),
                g.rows.iter().map(|&r| v.rows[r].path.clone()).collect(),
            )
        })
        .collect()
}

#[test]
fn a_note_is_in_a_group_once_whatever_the_case_of_its_items() {
    let v = grouped(&[
        ("Zadanie.md", "kategoria: [Pilne, pilne, PILNE]"),
        ("Inne.md", "kategoria: [a, a]"),
        ("Żółw.md", "kategoria: [Żółć, żółć, b]"),
    ]);
    let groups = group_rows(&v);
    for (label, rows) in &groups {
        let mut unique = rows.clone();
        unique.dedup();
        assert_eq!(&unique, rows, "group {label}: {rows:?}");
    }
    let pilne = groups
        .iter()
        .find(|(l, _)| l == "Pilne")
        .expect("Pilne group");
    assert_eq!(pilne.1, s(&["Zadanie.md"]));
    let a = groups.iter().find(|(l, _)| l == "a").expect("a group");
    assert_eq!(a.1, s(&["Inne.md"]));
    assert_eq!(v.rows.len(), 3);
}

#[test]
fn empty_list_and_null_form_one_no_value_group_last_in_either_order() {
    for notes in [
        [
            ("A.md", "kategoria: []"),
            ("B.md", "kategoria:"),
            ("C.md", "kategoria: pilne"),
            ("D.md", "kategoria: ąę"),
            ("E.md", "kategoria: \"\""),
        ],
        [
            ("A.md", "kategoria:"),
            ("B.md", "kategoria: []"),
            ("C.md", "kategoria: pilne"),
            ("D.md", "kategoria: ąę"),
            ("E.md", "kategoria: \"\""),
        ],
        [
            ("A.md", "kategoria: \"\""),
            ("B.md", "kategoria: []"),
            ("C.md", "kategoria: pilne"),
            ("D.md", "kategoria: ąę"),
            ("E.md", "kategoria:"),
        ],
    ] {
        let v = grouped(&notes);
        let groups = group_rows(&v);
        let labels: Vec<&str> = groups.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["ąę", "pilne", "No value"], "{notes:?}");
        let last = &v.groups[2];
        assert_eq!(last.key, "");
        assert!(last.value.is_empty(), "{notes:?}: {:?}", last.value);
        let mut rows = groups[2].1.clone();
        rows.sort();
        assert_eq!(rows, s(&["A.md", "B.md", "E.md"]), "{notes:?}");
    }
}
