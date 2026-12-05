//! tst_views.cpp ported: views of queries (docs/SYNTAX.md §10 "Views"): columns, cells, boards,
//! galleries, calendars, summaries, formulas and new rows over a small Polish notebook. "Today" is
//! Wednesday 2026-10-14.

mod common;

use std::rc::Rc;

use brulion_dataview::English;
use brulion_index::indexcache::FileStat;
use brulion_index::query::{QueryOptions, parse_query};
use brulion_index::{VaultConfig, VaultIndex, run_query};
use brulion_markdown::Value;
use brulion_views::*;
use common::*;
use jiff::civil::{Weekday, date, datetime};

fn build() -> VaultIndex {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update(
        "Projekty/Dom.md",
        &lines(&[
            "---",
            "status: w toku",
            "koszt: 1200",
            "Budżet: 5000",
            "termin: 2026-10-20",
            "właściciel: \"[[Jan Kowalski]]\"",
            "etykiety: [remont, łazienka]",
            "pilne: true",
            "banner: \"![[góry.jpg]]\"",
            "tags: [projekt]",
            "---",
            "# Dom",
            "",
            "- [ ] Kupić płytki 📅 2026-10-15",
            "  etap:: zakupy",
            "- [/] Malowanie salonu ⏫",
            "- [x] Wybrać ekipę ✅ 2026-10-01",
            "- [-] Anulowane",
        ]),
    );
    index.update(
        "Projekty/Ogród.md",
        &lines(&[
            "---",
            "status: planowany",
            "koszt: 300",
            "Budżet: 800",
            "termin: 2026-11-02",
            "pilne: false",
            "tags: [projekt]",
            "---",
            "Zdjęcie: ![[tulipany.png]]",
            "",
            "- [ ] Posadzić tulipany 📅 2026-10-30",
        ]),
    );
    index.update(
        "Projekty/Garaż.md",
        &lines(&[
            "status:: zrobione",
            "koszt:: 99.5",
            "tags:: projekt",
            "",
            "Bez zadań.",
        ]),
    );
    index.update(
        "Projekty/Strych.md",
        &lines(&[
            "---",
            "status: w toku",
            "tags: [projekt]",
            "---",
            "Notatki.",
        ]),
    );
    index.update("Ludzie/Jan Kowalski.md", "Hydraulik.");
    index.update("Zapytania.md", "Strona z zapytaniami.");
    index.update("assets/góry.jpg", "");
    index.update("assets/tulipany.png", "");
    index.update("journals/2026-10-12.md", "- [ ] Zadzwonić 📅 2026-10-12");
    index
}

fn options() -> ViewOptions {
    let mtime = jiff::tz::TimeZone::UTC
        .to_ambiguous_timestamp(datetime(2026, 10, 10, 8, 0, 0, 0))
        .compatible()
        .expect("time")
        .as_millisecond();
    ViewOptions {
        today: TODAY,
        now: Some(datetime(2026, 10, 14, 10, 0, 0, 0)),
        current_path: "Zapytania.md".to_owned(),
        new_pages_folder: "Nowe".to_owned(),
        stat: Some(Rc::new(move |_: &str| {
            Some(FileStat {
                size: 2048,
                mtime_ms: mtime,
            })
        })),
        ..ViewOptions::default()
    }
}

fn view(index: &VaultIndex, source: &str) -> ViewResult {
    view_with(index, source, &options())
}

fn view_with(index: &VaultIndex, source: &str, o: &ViewOptions) -> ViewResult {
    match view_of(index, source, o) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("view error: {e}");
            ViewResult::default()
        }
    }
}

fn view_error(index: &VaultIndex, source: &str) -> String {
    let q = parse_query(source).expect("query");
    let r = run_query(&q, index, TODAY, Weekday::Monday, &QueryOptions::default());
    build_query_view(&q, &r, index, &options())
        .err()
        .unwrap_or_default()
}

#[test]
fn default_columns_of_pages() {
    let index = build();
    let v = view(&index, "type:pages tag:projekt view:table sort:page");
    assert_eq!(v.kind, ViewKind::Table);
    assert_eq!(v.rows.len(), 4);
    // The title, then the properties most results have (as most notes spell them).
    let l = labels(&v);
    assert_eq!(l[0], "Title");
    assert!(
        l.contains(&"status".to_owned()) && l.contains(&"koszt".to_owned()),
        "{l:?}"
    );
    assert!(!l.contains(&"tags".to_owned()) && !l.contains(&"banner".to_owned()));
    assert_eq!(
        column(&v, 0),
        s(&["[[Dom]]", "[[Garaż]]", "[[Ogród]]", "[[Strych]]"])
    );
}

#[test]
fn columns_and_cells() {
    let index = build();
    let v = view(
        &index,
        "type:pages tag:projekt view:table sort:-koszt \
         columns:title,status,Budżet,koszt,termin,pilne,etykiety,właściciel,\
         \"Brutto = koszt * 1.23\",\"Koszt (zł) = koszt\",path,mtime,size",
    );
    assert_eq!(
        labels(&v),
        s(&[
            "Title",
            "status",
            "Budżet",
            "koszt",
            "termin",
            "pilne",
            "etykiety",
            "właściciel",
            "Brutto",
            "Koszt (zł)",
            "Path",
            "Modified",
            "Size"
        ])
    );
    assert_eq!(
        column(&v, 0),
        s(&["[[Dom]]", "[[Ogród]]", "[[Garaż]]", "[[Strych]]"])
    );
    let dom = &v.rows[0];
    assert_eq!(dom.cells[1].markdown, "w toku");
    assert_eq!(dom.cells[2].value, Value::Double(5000.0));
    assert_eq!(dom.cells[4].value, Value::String("2026-10-20".into()));
    assert_eq!(dom.cells[5].value, Value::Bool(true));
    assert_eq!(
        dom.cells[6].value,
        Value::StringList(s(&["remont", "łazienka"]))
    );
    assert_eq!(dom.cells[6].markdown, "remont, łazienka");
    assert_eq!(dom.cells[7].markdown, "[[Jan Kowalski]]");
    assert_eq!(dom.cells[8].markdown, "1476");
    assert_eq!(dom.cells[9].markdown, "1200");
    assert_eq!(dom.cells[10].markdown, "Projekty/Dom.md");
    assert_eq!(dom.cells[11].markdown, "2026-10-10 08:00");
    assert_eq!(dom.cells[12].markdown, "2.0 KB");
    // Column types and what may be edited.
    assert_eq!(v.columns[2].type_name, "number");
    assert_eq!(v.columns[2].property, "Budżet");
    assert_eq!(v.columns[5].type_name, "checkbox");
    assert_eq!(v.columns[4].type_name, "date");
    assert_eq!(v.columns[6].type_name, "list");
    assert!(v.columns[1].editable);
    assert!(!v.columns[0].editable);
    assert!(!v.columns[8].editable);
    assert_eq!(v.columns[1].sort_key, "status::"); // a built-in key needs the property mark
    assert_eq!(v.columns[3].sort_key, "koszt");
    assert_eq!(v.columns[8].sort_key, "");
    // A Logseq page's values are typed the same.
    let garaz = &v.rows[2];
    assert_eq!(garaz.cells[3].value, Value::Double(99.5));
    assert_eq!(garaz.cells[1].markdown, "zrobione");
    // An empty cell.
    let strych = &v.rows[3];
    assert!(strych.cells[3].empty);
    assert!(strych.cells[8].empty);
}

#[test]
fn summaries() {
    let index = build();
    let v = view(
        &index,
        "type:pages tag:projekt view:table columns:title,koszt,termin,pilne,status \
         summary:koszt=suma,termin=najwcześniej,pilne=zaznaczone,status=unikalne",
    );
    assert_eq!(v.columns[1].summary_text, "1599.5");
    assert_eq!(v.columns[1].summary_label, "Sum");
    assert_eq!(v.columns[2].summary_text, "2026-10-20");
    assert_eq!(v.columns[3].summary_text, "1");
    assert_eq!(v.columns[4].summary_text, "3");
    let tz = jiff::tz::TimeZone::UTC;
    let sum = |f: &str, values: &[Value]| summarize(f, values, &English, &tz);
    assert_eq!(
        sum(
            "average",
            &[
                Value::Double(1.0),
                Value::Double(2.0),
                Value::String("3,5".into()),
                Value::Null
            ]
        ),
        "2.17"
    );
    assert_eq!(
        sum(
            "median",
            &[
                Value::Double(5.0),
                Value::Double(1.0),
                Value::Double(3.0),
                Value::Double(10.0)
            ]
        ),
        "4"
    );
    assert_eq!(
        sum(
            "range",
            &[
                Value::String("2026-10-01".into()),
                Value::String("2026-10-15".into())
            ]
        ),
        "14 day(s)"
    );
    let devs: Vec<Value> = [2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]
        .into_iter()
        .map(Value::Double)
        .collect();
    assert_eq!(sum("stddev", &devs), "2");
    assert_eq!(
        sum(
            "empty",
            &[
                Value::Null,
                Value::String(String::new()),
                Value::StringList(Vec::new()),
                Value::Double(1.0)
            ]
        ),
        "3"
    );
    assert_eq!(sum("count", &[Value::Null, Value::Double(1.0)]), "2");
    assert_eq!(sum("sum", &[Value::String("abc".into())]), "");
    assert!(
        view_error(
            &index,
            "type:pages view:table columns:title summary:koszt=sum"
        )
        .contains("koszt")
    );
}

#[test]
fn formulas() {
    let index = build();
    let v = view(
        &index,
        "type:pages tag:projekt sort:page view:table \
         columns:title,\"Rok = termin.year\",\"Tekst = upper(status)\",\"Zła = koszt + (\"",
    );
    assert!(v.columns.is_empty()); // a formula that does not parse is the view's error
    assert!(
        view_error(&index, "type:pages view:table columns:\"Zła = koszt + (\"")
            .starts_with("Column “Zła”")
    );
    let ok = view(
        &index,
        "type:pages tag:projekt sort:page view:table \
         columns:title,\"Rok = termin.year\",\"Tekst = upper(status)\",\"Pętla = reduce(list(1,2,3), (a, b) => a + b)\"",
    );
    assert_eq!(column(&ok, 1), s(&["2026", "", "2026", ""]));
    assert_eq!(column(&ok, 2)[0], "W TOKU");
    assert_eq!(column(&ok, 3)[0], "6");
    // A formula too costly shows its message in the cell, the rest of the view stays.
    let tight = ViewOptions {
        max_steps: 200_000,
        ..options()
    };
    let costly = view_with(
        &index,
        "type:pages tag:projekt view:table columns:title,\"X = length(map(list(1,2,3,4,5,6,7,8,9,10), \
         (a) => map(list(1,2,3,4,5,6,7,8,9,10), (b) => map(list(1,2,3,4,5,6,7,8,9,10), (c) => \
         map(list(1,2,3,4,5,6,7,8,9,10), (d) => map(list(1,2,3,4,5,6,7,8,9,10), (e) => \
         map(list(1,2,3,4,5,6,7,8,9,10), (f) => map(list(1,2,3,4,5,6,7,8,9,10), (g) => a))))))))\"",
        &tight,
    );
    assert!(!costly.rows.is_empty());
    assert!(costly.rows[0].cells[1].error);
}

#[test]
fn task_board_by_status() {
    let index = build();
    let v = view(&index, "type:tasks path:Projekty/Dom view:board");
    assert_eq!(v.kind, ViewKind::Board);
    assert_eq!(v.group_kind, "status");
    let groups: Vec<String> = v
        .groups
        .iter()
        .map(|g| format!("{}={}", g.value, g.rows.len()))
        .collect();
    // To do, in progress and done always; cancelled because it holds a card.
    assert_eq!(groups, s(&["todo=1", "doing=1", "done=1", "cancelled=1"]));
    assert!(v.groups.iter().all(|g| g.droppable));
    assert_eq!(
        labels(&v),
        s(&["Text", "Status", "Due", "Priority", "Title"])
    );
    assert_eq!(v.group_column, Some(1));
    // An empty status column of a board without such tasks.
    let open = view(&index, "type:tasks status:todo path:Projekty/ view:board");
    assert_eq!(open.groups.len(), 3);
    assert_eq!(open.groups[1].rows.len(), 0);
    // Moving a card: its status.
    let card = &open.rows[0];
    let e = move_edit(&open, card, Some(0), 2).expect("edit");
    assert_eq!(e.field, EditField::Status);
    assert_eq!(e.value.to_qstring(), "done");
    assert!(move_edit(&open, card, Some(0), 0).is_none());
}

#[test]
fn page_board_by_property() {
    let index = build();
    let v = view(
        &index,
        "type:pages tag:projekt view:board group:status sort:page",
    );
    assert_eq!(v.group_kind, "property");
    assert_eq!(v.group_property, "status");
    let groups: Vec<String> = v
        .groups
        .iter()
        .map(|g| format!("{}={}|{}", g.label, g.rows.len(), g.value))
        .collect();
    assert_eq!(
        groups,
        s(&[
            "planowany=1|planowany",
            "w toku=2|w toku",
            "zrobione=1|zrobione",
            "No value=0|"
        ])
    );
    assert!(v.group_column.is_some());
    let garaz = v
        .rows
        .iter()
        .position(|r| r.path == "Projekty/Garaż.md")
        .expect("garaż");
    let e = move_edit(&v, &v.rows[garaz], Some(2), 0).expect("edit");
    assert_eq!(e.field, EditField::Property);
    assert_eq!(e.key, "status");
    assert_eq!(e.value.to_qstring(), "planowany");
    assert!(!e.block_row);
    // To "No value": the property goes.
    let none = move_edit(&v, &v.rows[garaz], Some(2), 3).expect("edit");
    assert!(none.value.is_null());
    // A board by a list property swaps the item.
    let by_tag = view(&index, "type:pages tag:projekt view:board group:etykiety");
    let lazienka = by_tag
        .groups
        .iter()
        .position(|g| g.label == "łazienka")
        .expect("łazienka");
    assert!(by_tag.groups.iter().any(|g| g.label == "remont"));
    let dom = by_tag.groups[lazienka].rows[0];
    let swap = move_edit(
        &by_tag,
        &by_tag.rows[dom],
        Some(lazienka),
        by_tag.groups.len() - 1,
    )
    .expect("swap");
    assert_eq!(swap.value.to_string_list(), s(&["remont"]));
}

#[test]
fn board_without_drops() {
    let index = build();
    let v = view(&index, "type:pages tag:projekt view:board group:page");
    assert!(v.group_kind.is_empty());
    assert!(v.groups.iter().all(|g| !g.droppable));
    assert!(move_edit(&v, &v.rows[0], Some(0), 1).is_none());
}

#[test]
fn gallery() {
    let index = build();
    let v = view(&index, "type:pages tag:projekt view:gallery sort:page");
    assert_eq!(v.kind, ViewKind::Gallery);
    assert_eq!(v.rows[0].cover, "assets/góry.jpg"); // the banner
    assert_eq!(v.rows[0].cover_kind, "file");
    assert_eq!(v.rows[2].cover, "assets/tulipany.png"); // the first picture
    assert!(v.rows[1].cover.is_empty());
}

#[test]
fn calendar() {
    let index = build();
    let mut o = options();
    o.month = Some(date(2026, 10, 1));
    let tasks = view_with(&index, "type:tasks view:calendar", &o);
    assert_eq!(tasks.kind, ViewKind::Calendar);
    assert_eq!(tasks.month, Some(date(2026, 10, 1)));
    assert_eq!(tasks.group_kind, "taskdate");
    let mut days: Vec<String> = tasks
        .rows
        .iter()
        .map(|r| brulion_dates::iso_date(r.date.expect("date")))
        .collect();
    days.sort();
    // The grid starts on Monday 2026-09-28 and ends on Sunday 2026-11-08.
    assert_eq!(days, s(&["2026-10-12", "2026-10-15", "2026-10-30"]));
    let (from, to) = calendar_range(date(2026, 10, 14), Weekday::Monday);
    assert_eq!(from, date(2026, 9, 28));
    assert_eq!(to, date(2026, 11, 8));
    let mv = date_edit(&tasks, &tasks.rows[0], date(2026, 10, 22)).expect("edit");
    assert_eq!(mv.field, EditField::TaskDate);
    assert_eq!(mv.key, "due");
    assert_eq!(mv.value.to_qstring(), "2026-10-22");
    // Pages by a date property (the first date column).
    let pages = view_with(
        &index,
        "type:pages tag:projekt view:calendar columns:title,termin",
        &o,
    );
    assert_eq!(pages.rows.len(), 2); // Dom (10-20) and Ogród (11-02, inside the grid)
    assert_eq!(pages.group_kind, "date");
    assert_eq!(pages.group_property, "termin");
    assert_eq!(pages.date_column, Some(1));
    o.month = Some(date(2026, 12, 1));
    assert_eq!(
        view_with(
            &index,
            "type:pages tag:projekt view:calendar columns:title,termin",
            &o
        )
        .rows
        .len(),
        0
    );
}

#[test]
fn new_rows() {
    let index = build();
    let pages = view(
        &index,
        "type:pages path:Projekty/ tag:projekt status::planowany view:table",
    );
    assert!(pages.new_row.possible);
    assert!(!pages.new_row.task);
    assert_eq!(pages.new_row.folder, "Projekty");
    assert_eq!(pages.new_row.tags, s(&["projekt"]));
    assert_eq!(pages.new_row.properties.len(), 1);
    let content = new_page_content(&pages, None, None);
    assert_eq!(
        content,
        lines(&[
            "---",
            "status: planowany",
            "tags:",
            "  - projekt",
            "---",
            ""
        ])
    );
    // Without a folder filter: the notebook's folder for new pages.
    assert_eq!(
        view(&index, "type:pages tag:projekt view:table")
            .new_row
            .folder,
        "Nowe"
    );
    // A board column's value.
    let board = view(
        &index,
        "type:pages tag:projekt view:board group:status sort:page",
    );
    assert!(new_page_content(&board, Some(1), None).contains("status: w toku"));
    // A task view: a task on the query's page.
    let tasks = view(&index, "type:tasks tag:zakupy view:board");
    assert!(tasks.new_row.task);
    assert_eq!(tasks.new_row.task_page, "Zapytania.md");
    assert_eq!(
        new_task_lines(&tasks, "Kupić farbę", Some(1), None, "\n"),
        "- [/] Kupić farbę #zakupy\n"
    );
    let cal = view(&index, "type:tasks view:calendar");
    assert_eq!(
        new_task_lines(&cal, "Odebrać", None, Some(date(2026, 10, 21)), "\n"),
        "- [ ] Odebrać 📅 2026-10-21\n"
    );
    // Blocks make no rows.
    assert!(
        !view(&index, "type:blocks view:table zakupy")
            .new_row
            .possible
    );
}

#[test]
fn block_rows() {
    let index = build();
    let v = view(
        &index,
        "type:tasks path:Projekty/Dom view:table columns:text,etap,status,due,priority",
    );
    assert_eq!(v.rows.len(), 4);
    assert_eq!(v.rows[0].cells[0].markdown, "Kupić płytki");
    assert_eq!(v.rows[0].cells[1].markdown, "zakupy");
    assert_eq!(v.rows[0].cells[1].target, "block");
    assert_eq!(v.rows[0].cells[2].value, Value::String("todo".into()));
    assert_eq!(v.rows[0].cells[3].markdown, "2026-10-15");
    assert_eq!(v.rows[1].cells[4].value, Value::String("high".into()));
    assert!(v.columns[1].editable); // an ASCII key: a `key::` line
    assert_eq!(v.columns[3].type_name, "taskdate");
    // A Polish key cannot be a block's line.
    let polish = view(
        &index,
        "type:tasks path:Projekty/Dom view:table columns:text,właściciel",
    );
    assert!(!polish.columns[1].editable);
    assert_eq!(polish.rows[0].cells[1].markdown, "[[Jan Kowalski]]"); // the page's value shows
}

#[test]
fn limits_rows() {
    let index = build();
    let v = view(&index, "type:pages tag:projekt view:table limit:2");
    assert_eq!(v.rows.len(), 2);
    assert_eq!(v.total, 4);
    assert!(v.limited);
}

#[test]
fn query_text_edits() {
    let source = "type:pages tag:projekt // projekty\nview:table columns:title,status\n";
    assert_eq!(
        set_query_option(
            source,
            "columns",
            &query_list(&s(&["title", "status", "termin oddania"]))
        ),
        "type:pages tag:projekt // projekty\nview:table columns:title,status,\"termin oddania\"\n"
    );
    assert_eq!(
        set_query_option(source, "sort", "-koszt"),
        "type:pages tag:projekt // projekty\nview:table columns:title,status\nsort:-koszt\n"
    );
    assert_eq!(
        set_query_option("a sortuj:x b sort:y", "sort", "z"),
        "a sortuj:z b"
    );
    assert_eq!(
        set_query_option("view:table kolumny:a", "columns", ""),
        "view:table"
    );
    assert_eq!(
        set_query_option("tag:x\r\n", "view", "board"),
        "tag:x\r\nview:board\r\n"
    );
    assert_eq!(set_query_option("", "view", "table"), "view:table");
    // A filter `-sort:` (not an option) and a phrase are left alone.
    assert_eq!(
        set_query_option("\"sort:x\" view:table", "sort", "page"),
        "\"sort:x\" view:table\nsort:page"
    );
    let q = parse_query(
        "type:pages view:table columns:title,\"Brutto = koszt * 1.23\",\"Koszt (zł) = koszt\"",
    )
    .expect("query");
    assert_eq!(
        column_names(&q, &ViewResult::default()),
        s(&["title", "Brutto = koszt * 1.23", "Koszt (zł) = koszt"])
    );
    assert_eq!(
        query_list(&s(&["a", "b c", "d,e", "Brutto = x"])),
        "a,\"b c\",\"d,e\",\"Brutto = x\""
    );
}
