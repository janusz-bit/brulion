//! tst_dataview.cpp ported: parse_query and run_query over a small Polish vault. "Today" is
//! Wednesday 2026-10-14, 10:00 (weeks start on Monday).

use std::rc::Rc;

use brulion_dataview::*;
use brulion_index::indexcache::FileStat;
use brulion_index::{VaultConfig, VaultIndex};
use jiff::civil::{date, datetime};

fn lines(l: &[&str]) -> String {
    l.join("\n")
}

fn build() -> VaultIndex {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update(
        "Projekty/Dom.md",
        &lines(&[
            "---",
            "status: w toku",
            "budżet: 12000",
            "termin: 2026-10-20",
            "tags: [projekt, dom]",
            "właściciel: \"[[Jan Kowalski]]\"",
            "---",
            "# Dom",
            "",
            "Remont łazienki. [priorytet:: wysoki]",
            "",
            "- [ ] Kupić płytki 📅 2026-10-10 #zakupy",
            "- [x] Zamówić ekipę ✅ 2026-10-01",
            "- [ ] Wybrać baterię [due:: 2026-10-25]",
            "  - [ ] Porównać ceny",
        ]),
    );
    index.update(
        "Projekty/Ogród.md",
        &lines(&[
            "---",
            "status: planowany",
            "budżet: 3000",
            "tags: projekt",
            "---",
            "koszt:: 250",
            "",
            "- [ ] Posadzić tuje 📅 2026-10-15",
            "- Link do [[Dom]].",
        ]),
    );
    index.update(
        "Projekty/Archiwum/Garaż.md",
        &lines(&[
            "---",
            "status: zrobione",
            "budżet: 8000",
            "tags: [projekt]",
            "---",
            "- [x] Pomalować drzwi",
        ]),
    );
    index.update(
        "Ludzie/Jan Kowalski.md",
        &lines(&[
            "telefon:: 123",
            "rola:: [[Projekty/Dom]], [[Ogród]]",
            "",
            "- Pracuje przy [[Dom]] #praca",
        ]),
    );
    index.update(
        "journals/2026-10-14.md",
        &lines(&[
            "- Spotkanie z [[Jan Kowalski]] #praca",
            "- [ ] Zadzwonić do hydraulika 📅 2026-10-14 ⏫",
            "- nastrój:: 7",
        ]),
    );
    index.update(
        "Zapytania.md",
        &lines(&["```dataview", "LIST FROM #projekt", "```"]),
    );
    index
}

fn options() -> Options {
    Options {
        current_path: "Zapytania.md".to_owned(),
        now: datetime(2026, 10, 14, 10, 0, 0, 0),
        ..Options::default()
    }
}

fn run_with(index: &VaultIndex, source: &str, o: &Options) -> QueryResult {
    let q = parse_query(source).unwrap_or_else(|e| panic!("parse error: {e}"));
    run_query(&q, index, o).unwrap_or_else(|e| panic!("run error: {e}"))
}

fn run(index: &VaultIndex, source: &str) -> QueryResult {
    run_with(index, source, &options())
}

fn failure_with(index: &VaultIndex, source: &str, o: &Options) -> String {
    match parse_query(source) {
        Err(e) => e.english(),
        Ok(q) => run_query(&q, index, o)
            .err()
            .map_or_else(String::new, |e| e.english()),
    }
}

fn failure(index: &VaultIndex, source: &str) -> String {
    failure_with(index, source, &options())
}

/// `work` on a thread with a small stack (half an Android thread's in a release build; debug
/// frames are many times larger).
fn run_on_a_small_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let size = if cfg!(debug_assertions) {
        64 << 20
    } else {
        512 << 10
    };
    std::thread::Builder::new()
        .stack_size(size)
        .spawn(work)
        .expect("thread")
        .join()
        .expect("finished")
}

const LETTERS: &str = "split(padleft(\"\", 10000, \"ż\"), \"\")";

fn first_cells(r: &QueryResult) -> Vec<String> {
    r.rows
        .iter()
        .map(|row| {
            row.cells
                .first()
                .cloned()
                .unwrap_or_else(|| row.path.clone())
        })
        .collect()
}

fn groups(r: &QueryResult) -> Vec<String> {
    r.groups
        .iter()
        .map(|g| {
            let items: Vec<String> = g
                .rows
                .iter()
                .map(|row| match &row.task {
                    Some(t) => t.text.clone(),
                    None => row.cells.first().cloned().unwrap_or_default(),
                })
                .collect();
            format!("{}: {}", g.label, items.join(", "))
        })
        .collect()
}

fn v(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn parse_errors() {
    let d = MAX_EXPRESSION_DEPTH as usize;
    let n = MAX_EXPRESSION_NESTING as usize;
    let rows: Vec<(String, &str)> = vec![
        ("  \n // tylko komentarz".into(), "Write a query"),
        (
            "SELECT x".into(),
            "starts with LIST, TABLE, TASK or CALENDAR, not “SELECT”",
        ),
        ("CALENDAR\nWHERE x".into(), "CALENDAR needs the date"),
        ("CALENDAR WITHOUT ID file.day".into(), "has no WITHOUT ID"),
        ("CALENDAR termin +".into(), "An expression is missing"),
        ("LIST\nWHERE".into(), "Line 2: An expression is missing"),
        ("LIST FROM 12".into(), "Cannot read the source “12”"),
        (
            "TABLE x FROM csv(\"dane.csv\")".into(),
            "csv() sources are not supported",
        ),
        (
            "LIST WHERE regextest(\"a+\", file.name)".into(),
            "“regextest” is not supported",
        ),
        ("LIST WHERE żółw(1)".into(), "Unknown function “żółw”"),
        (
            "LIST WHERE length(1, 2)".into(),
            "Wrong number of arguments for “length”",
        ),
        ("LIST LIMIT 0".into(), "LIMIT needs a whole number"),
        ("LIST LIMIT dużo".into(), "not “dużo”"),
        (
            "LIST WHERE status = \"w toku".into(),
            "A string is not closed",
        ),
        ("LIST FROM [[Dom".into(), "A link is not closed"),
        (
            "LIST WHERE x\nFROM #projekt".into(),
            "Line 2: FROM comes once",
        ),
        ("LIST FROM #a\nGRUPUJ x".into(), "Unknown command “GRUPUJ”"),
        ("LIST WHERE a ; b".into(), "Unexpected “;”"),
        ("LIST WHERE (a = 1".into(), "“)” is missing at the end"),
        ("TABLE x AS".into(), "A name is missing after AS"),
        (
            "LIST WHERE file.day = date(2026-13-45)".into(),
            "Cannot read the date “2026-13-45”",
        ),
        (
            "LIST WHERE dur(3 lata świetlne) > 0".into(),
            "Cannot read the duration",
        ),
        (
            format!("LIST WHERE {}1{}", "(".repeat(200), ")".repeat(200)),
            "nested too deeply",
        ),
        (
            format!("LIST\nWHERE 1{}", " + 1".repeat(10000)),
            "Line 2: The expression is too long: at most 256 operators",
        ),
        (
            format!("LIST WHERE 1{}", " + 1".repeat(d)),
            "Line 1: The expression is too long",
        ),
        (
            format!("TASK WHERE completed{}", " OR !completed".repeat(10000)),
            "too long",
        ),
        (
            format!("LIST WHERE file{}", ".name".repeat(10000)),
            "too long",
        ),
        (
            format!("LIST WHERE file.tasks{}", "[0]".repeat(10000)),
            "too long",
        ),
        (
            format!("LIST FROM #projekt{}", " OR #dom".repeat(10000)),
            "too long",
        ),
        (
            format!("LIST\nFROM \"Projekty\"{}", " AND -#zakupy".repeat(10000)),
            "Line 2: The expression is too long",
        ),
        (
            format!("LIST WHERE {}1{}", "(".repeat(n), ")".repeat(n)),
            "nested too deeply",
        ),
        (
            format!("LIST WHERE {}completed", "!".repeat(10000)),
            "nested too deeply",
        ),
        (
            format!("LIST WHERE {}1", "-".repeat(10000)),
            "nested too deeply",
        ),
        (
            format!("LIST WHERE {}", "[ ".repeat(10000)),
            "nested too deeply",
        ),
        (
            format!("LIST WHERE {}", "lower(".repeat(10000)),
            "nested too deeply",
        ),
        (
            format!("LIST WHERE {}", "a[".repeat(10000)),
            "nested too deeply",
        ),
        (
            format!("LIST WHERE map(list(1), {}", "(x) => ".repeat(10000)),
            "nested too deeply",
        ),
        (
            format!("LIST FROM {}#projekt", "(".repeat(10000)),
            "nested too deeply",
        ),
        (
            format!("LIST FROM {}#projekt", "-".repeat(10000)),
            "nested too deeply",
        ),
    ];
    for (source, message) in rows {
        let error = parse_query(&source)
            .err()
            .unwrap_or_else(|| panic!("{source}"))
            .english();
        assert!(
            error.contains(message),
            "{error} (for {})",
            &source[..source.len().min(60)]
        );
    }
}

#[test]
fn parses() {
    let q = parse_query(
        "table without id file.link AS \"Strona\", status\n// komentarz\nfrom #Projekt or \"Ludzie\"\nwhere budżet > 1000\nsort budżet desc, file.name\nlimit 5",
    )
    .expect("parses");
    assert_eq!(q.kind, QueryType::Table);
    assert!(q.without_id);
    assert_eq!(q.columns.len(), 2);
    assert_eq!(q.columns[0].1, "Strona");
    assert_eq!(q.columns[1].1, "status");
    assert!(q.from.is_some());
    assert_eq!(q.commands.len(), 3);
}

#[test]
fn list_from_tag() {
    let index = build();
    let r = run(&index, "LIST FROM #projekt");
    assert_eq!(r.kind, QueryType::List);
    assert_eq!(first_cells(&r), v(&["[[Garaż]]", "[[Dom]]", "[[Ogród]]"]));
    assert_eq!(r.total, 3);
    assert_eq!(first_cells(&run(&index, "list from #PROJEKT")).len(), 3);
    assert_eq!(
        first_cells(&run(&index, "LIST FROM #praca")),
        v(&["[[Jan Kowalski]]", "[[2026-10-14]]"])
    );
}

#[test]
fn sources() {
    let index = build();
    let mut tags = String::new();
    for i in 0..MAX_EXPRESSION_DEPTH - 1 {
        tags += &format!("#żadna-{i} OR ");
    }
    let long = format!("LIST FROM {tags}(#projekt AND -#dom)");
    let rows: Vec<(&str, Vec<String>)> = vec![
        (
            "LIST FROM \"Projekty\"",
            v(&["[[Garaż]]", "[[Dom]]", "[[Ogród]]"]),
        ),
        (
            "LIST FROM \"Projekty\" AND -\"Projekty/Archiwum\"",
            v(&["[[Dom]]", "[[Ogród]]"]),
        ),
        ("LIST FROM \"Projekty/Dom\"", v(&["[[Dom]]"])),
        ("LIST FROM \"Projekty/Dom.md\"", v(&["[[Dom]]"])),
        ("LIST FROM \"ludzie/\"", v(&["[[Jan Kowalski]]"])),
        ("LIST FROM [[Dom]]", v(&["[[Jan Kowalski]]", "[[Ogród]]"])),
        ("LIST FROM [[]]", v(&[])),
        (
            "LIST FROM outgoing([[Jan Kowalski]])",
            v(&["[[Dom]]", "[[Ogród]]"]),
        ),
        (
            "LIST FROM #dom OR \"Ludzie\"",
            v(&["[[Jan Kowalski]]", "[[Dom]]"]),
        ),
        (
            "LIST FROM \"Projekty\" AND !#dom",
            v(&["[[Garaż]]", "[[Ogród]]"]),
        ),
        (
            "LIST FROM (#praca OR #dom) AND -\"journals\"",
            v(&["[[Jan Kowalski]]", "[[Dom]]"]),
        ),
        ("LIST FROM [[Nie ma takiej]]", v(&[])),
        (long.as_str(), v(&["[[Garaż]]", "[[Ogród]]"])),
    ];
    for (source, pages) in rows {
        assert_eq!(first_cells(&run(&index, source)), pages, "{source}");
    }
}

#[test]
fn table() {
    let index = build();
    let r = run(
        &index,
        "TABLE status, budżet AS \"Budżet\" FROM #projekt WHERE budżet > 5000 SORT budżet DESC",
    );
    assert_eq!(r.headers, v(&["File", "status", "Budżet"]));
    assert_eq!(r.rows.len(), 2);
    assert_eq!(r.rows[0].cells, v(&["[[Dom]]", "w toku", "12000"]));
    assert_eq!(r.rows[1].cells, v(&["[[Garaż]]", "zrobione", "8000"]));
    assert_eq!(r.rows[0].path, "Projekty/Dom.md");
    let without = run(
        &index,
        "TABLE WITHOUT ID file.name, termin FROM \"Projekty/Dom\"",
    );
    assert_eq!(without.headers, v(&["file.name", "termin"]));
    assert_eq!(without.rows[0].cells, v(&["Dom", "2026-10-20"]));
    assert_eq!(
        run(&index, "TABLE koszt FROM \"Projekty/Dom\"").rows[0].cells[1],
        "–"
    );
}

#[test]
fn inline_fields() {
    let index = build();
    assert_eq!(
        first_cells(&run(&index, "LIST WHERE koszt")),
        v(&["[[Ogród]]"])
    );
    assert_eq!(
        first_cells(&run(&index, "LIST WHERE priorytet = \"wysoki\"")),
        v(&["[[Dom]]"])
    );
    assert_eq!(
        first_cells(&run(
            &index,
            "LIST WITHOUT ID nastrój + 1 FROM \"journals\""
        )),
        v(&["8"])
    );
    assert_eq!(
        first_cells(&run(&index, "LIST WITHOUT ID telefon FROM \"Ludzie\"")),
        v(&["123"])
    );
}

#[test]
fn links() {
    let index = build();
    assert_eq!(
        first_cells(&run(&index, "LIST WHERE właściciel = [[Jan Kowalski]]")),
        v(&["[[Dom]]"])
    );
    assert_eq!(
        first_cells(&run(&index, "LIST WHERE contains(rola, [[Ogród]])")),
        v(&["[[Jan Kowalski]]"])
    );
    assert_eq!(
        first_cells(&run(&index, "LIST rola FROM \"Ludzie\"")),
        v(&["[[Jan Kowalski]]: [[Dom]], [[Ogród]]"])
    );
    assert_eq!(
        first_cells(&run(&index, "LIST WHERE contains(file.outlinks, [[Dom]])")),
        v(&["[[Jan Kowalski]]", "[[Ogród]]"])
    );
    assert_eq!(
        first_cells(&run(
            &index,
            "LIST WITHOUT ID length(file.inlinks) FROM \"Projekty/Dom\""
        )),
        v(&["2"])
    );
}

#[test]
fn tasks() {
    let index = build();
    let r = run(&index, "TASK FROM #projekt WHERE !completed");
    assert_eq!(r.kind, QueryType::Task);
    assert_eq!(
        groups(&r),
        v(&[
            "Dom: Kupić płytki #zakupy, Wybrać baterię [due:: 2026-10-25], Porównać ceny",
            "Ogród: Posadzić tuje"
        ])
    );
    assert_eq!(r.groups[0].key, "Projekty/Dom.md");
    assert_eq!(r.total, 4);
    let first = &r.groups[0].rows[0];
    assert_eq!(first.task.as_ref().expect("task").line, 11);
    assert!(first.block.is_some());
    assert_eq!(
        groups(&run(
            &index,
            "TASK WHERE due AND due <= date(today) AND !completed"
        )),
        v(&[
            "Dom: Kupić płytki #zakupy",
            "2026-10-14: Zadzwonić do hydraulika"
        ])
    );
    assert_eq!(
        groups(&run(&index, "TASK WHERE due = date(2026-10-25)")),
        v(&["Dom: Wybrać baterię [due:: 2026-10-25]"])
    );
    assert_eq!(
        groups(&run(&index, "TASK WHERE status = \"x\"")),
        v(&["Garaż: Pomalować drzwi", "Dom: Zamówić ekipę"])
    );
    assert_eq!(
        groups(&run(&index, "TASK WHERE contains(tags, \"#zakupy\")")),
        v(&["Dom: Kupić płytki #zakupy"])
    );
    assert_eq!(
        groups(&run(&index, "TASK WHERE file.name = \"Ogród\"")),
        v(&["Ogród: Posadzić tuje"])
    );
    assert_eq!(
        groups(&run(&index, "TASK WHERE completion = date(2026-10-01)")),
        v(&["Dom: Zamówić ekipę"])
    );
    assert_eq!(
        groups(&run(&index, "TASK WHERE length(children) > 0")),
        v(&["Dom: Wybrać baterię [due:: 2026-10-25]"])
    );
    assert_eq!(
        groups(&run(
            &index,
            "TASK FROM \"Projekty\" WHERE !completed GROUP BY file.folder"
        )),
        v(&[
            "Projekty: Kupić płytki #zakupy, Wybrać baterię [due:: 2026-10-25], Porównać ceny, Posadzić tuje"
        ])
    );
}

#[test]
fn group_by() {
    let index = build();
    let t = run(
        &index,
        "TABLE length(rows) AS Liczba, sum(rows.budżet) AS Razem FROM #projekt GROUP BY status",
    );
    assert_eq!(t.headers, v(&["status", "Liczba", "Razem"]));
    assert_eq!(t.rows.len(), 3);
    assert_eq!(t.rows[0].cells, v(&["planowany", "1", "3000"]));
    assert_eq!(t.rows[2].cells, v(&["zrobione", "1", "8000"]));
    assert_eq!(t.rows[0].path, "");
    let l = run(
        &index,
        "LIST FROM \"Projekty\" GROUP BY file.folder AS Folder SORT Folder DESC",
    );
    assert_eq!(
        groups(&l),
        v(&[
            "Projekty/Archiwum: [[Garaż]]",
            "Projekty: [[Dom]], [[Ogród]]"
        ])
    );
    let with_value = run(
        &index,
        "LIST length(rows) FROM #projekt GROUP BY budżet > 5000",
    );
    assert_eq!(first_cells(&with_value), v(&["false: 1", "true: 2"]));
    let named = run(
        &index,
        "TABLE rows.file.link AS Strony FROM #projekt GROUP BY budżet > 5000 AS Duże",
    );
    assert_eq!(named.headers[0], "Duże");
    assert_eq!(named.rows[1].cells[1], "[[Garaż]], [[Dom]]");
}

#[test]
fn flatten() {
    let index = build();
    let r = run(
        &index,
        "TABLE T.text AS Zadanie FROM \"Projekty/Dom\" FLATTEN file.tasks AS T WHERE !T.completed",
    );
    assert_eq!(r.rows.len(), 3);
    assert_eq!(r.rows[0].cells, v(&["[[Dom]]", "Kupić płytki #zakupy"]));
    let tags = run(
        &index,
        "LIST WITHOUT ID file.etags FROM \"Projekty/Dom\" FLATTEN file.etags SORT file.etags",
    );
    assert_eq!(first_cells(&tags), v(&["#dom", "#projekt", "#zakupy"]));
    assert_eq!(
        run(&index, "LIST FROM #projekt FLATTEN status").rows.len(),
        3
    );
}

#[test]
fn expressions() {
    let index = build();
    let d = MAX_EXPRESSION_DEPTH as usize;
    let n = MAX_EXPRESSION_NESTING as usize;
    let nested = |levels: i32| {
        format!(
            "reduce(split(padleft(\"\", {}, \"ż\"), \"\"), (a, b) => list(a))",
            levels + 1
        )
    };
    let mut names = String::new();
    for i in 0..100 {
        names += &format!("file.name = \"Strona {i}\" OR ");
    }
    let rows: Vec<(String, String)> = [
        ("length(file.tasks)", "4"),
        ("length(file.lists)", "4"),
        ("lower(\"ĄĆĘŁŃÓŚŹŻ\")", "ąćęłńóśźż"),
        ("upper(list(\"ż\", \"ó\"))", "Ż, Ó"),
        ("join(sort(file.etags), \" \")", "#dom #projekt #zakupy"),
        ("round(budżet / 7, 2)", "1714.29"),
        ("choice(budżet > 10000, \"duży\", \"mały\")", "duży"),
        ("default(brak, \"—\")", "—"),
        ("typeof(termin)", "date"),
        ("typeof(budżet)", "number"),
        ("typeof(właściciel)", "link"),
        ("typeof(file.tags)", "array"),
        ("map(list(1, 2, 3), (x) => x * 2)", "2, 4, 6"),
        (
            "filter(file.tasks.text, (t) => contains(t, \"Kupić\"))",
            "Kupić płytki #zakupy",
        ),
        ("length(filter(file.tasks, (t) => !t.completed))", "3"),
        ("reduce(list(1, 2, 3), (a, b) => a + b)", "6"),
        ("reduce(list(2, 3, 4), \"*\")", "24"),
        ("dateformat(termin, \"dd.MM.yyyy\")", "20.10.2026"),
        (
            "dateformat(termin, \"EEEE, d MMMM 'r.'\")",
            "Tuesday, 20 October r.",
        ),
        ("termin - date(2026-10-14)", "6 day(s)"),
        ("termin - dur(3 days)", "2026-10-17"),
        ("dur(1h 30m)", "1 hour(s), 30 minute(s)"),
        ("dur(\"2 tygodnie\")", "14 day(s)"),
        ("(termin - date(today)).days", "6"),
        ("date(today) + dur(1 week)", "2026-10-21"),
        ("date(now)", "2026-10-14 10:00"),
        ("striptime(date(now))", "2026-10-14"),
        ("date(sow)", "2026-10-12"),
        ("date(eom)", "2026-10-31"),
        ("date(\"2026-10-15 09:30\").hour", "9"),
        ("date(\"15.10.2026\", \"dd.MM.yyyy\")", "2026-10-15"),
        ("date([[2026-10-14]])", "2026-10-14"),
        ("termin.weekday", "2"),
        ("\"a\" + 1", "a1"),
        ("contains(file.name, \"Do\")", "true"),
        ("contains(file.name, \"do\")", "false"),
        ("icontains(file.name, \"do\")", "true"),
        ("contains(list(\"abc\"), \"b\")", "true"),
        ("econtains(list(\"abc\"), \"b\")", "false"),
        ("containsword(\"Remont łazienki\", \"łazienki\")", "true"),
        ("sum(list(1, 2, 3.5))", "6.5"),
        ("average(list(1, 2, 3))", "2"),
        ("min(3, 1, 2)", "1"),
        ("max(list(3, 7, 2))", "7"),
        ("string(file.link)", "[[Dom]]"),
        ("padleft(\"7\", 3, \"0\")", "007"),
        ("truncate(\"Remont łazienki\", 8)", "Remon..."),
        ("split(\"a,b,c\", \",\")[1]", "b"),
        ("replace(\"żółw\", \"ó\", \"o\")", "żołw"),
        ("substring(\"Kraków\", 0, 3)", "Kra"),
        ("startswith(file.path, \"Projekty/\")", "true"),
        ("meta([[Dom#Dom]]).type", "header"),
        ("this.file.name", "Zapytania"),
        ("file.frontmatter.status", "w toku"),
        ("row[\"budżet\"]", "12000"),
        ("[[Jan Kowalski]].telefon", "123"),
        ("właściciel.rola", "[[Dom]], [[Ogród]]"),
        ("null", "–"),
        ("[1, 2][0]", "1"),
        ("-budżet", "-12000"),
        ("5 % 3", "2"),
        ("!true", "false"),
        ("any(list(0, 1))", "true"),
        ("all(list(2, 4), (x) => x % 2 = 0)", "true"),
        ("none(list(0, false))", "true"),
        ("nonnull(1, null, 2)", "1, 2"),
        ("flat(list(1, list(2, list(3))))", "1, 2, 3"),
        ("slice(list(1, 2, 3, 4), -2)", "3, 4"),
        ("unique(list(1, 1, 2))", "1, 2"),
        ("reverse(\"żółw\")", "włóż"),
        (
            "minby(file.tasks, (t) => t.line).text",
            "Kupić płytki #zakupy",
        ),
        (
            "sort(list(\"bb\", \"a\", \"ccc\"), (s) => length(s))",
            "a, bb, ccc",
        ),
        ("number(\"ok. 12,5 zł\")", "12"),
        ("extract(file, \"name\").name", "Dom"),
        ("object(\"a\", 1).a", "1"),
        ("display(właściciel)", "Jan Kowalski"),
        (
            "elink(\"https://example.com\", \"strona\")",
            "[strona](https://example.com)",
        ),
        ("termin > date(today)", "true"),
        ("brak < 1", "true"),
        ("file.day", "–"),
        ("file.folder", "Projekty"),
        ("file.ext", "md"),
        ("file.size > 100", "true"),
        ("file.tasks[0].section", "[[Dom#Dom|Dom > Dom]]"),
        ("file.tasks[0].due", "2026-10-10"),
    ]
    .iter()
    .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
    .chain([
        (format!("1{}", " + 1".repeat(d - 1)), d.to_string()),
        (
            format!("{}2 * 3{}", "(".repeat(n - 1), ")".repeat(n - 1)),
            "6".to_owned(),
        ),
        (
            format!("{}\"ŻÓŁW\"{}", "lower(".repeat(n - 1), ")".repeat(n - 1)),
            "żółw".to_owned(),
        ),
        (format!("{names}file.name = \"Dom\""), "true".to_owned()),
        (nested(MAX_VALUE_DEPTH), "ż".to_owned()),
        (
            format!(
                "length(unique(list({0}, {0})))",
                nested(MAX_VALUE_DEPTH - 1)
            ),
            "1".to_owned(),
        ),
        (
            format!("string({}) + \"!\"", nested(MAX_VALUE_DEPTH)),
            "ż!".to_owned(),
        ),
        (
            "typeof(reduce(split(padleft(\"\", 60, \"ż\"), \"\"), (a, b) => (x) => a))".to_owned(),
            "function".to_owned(),
        ),
        (
            format!(
                "length(reduce(map(slice({LETTERS}, 0, 11), (x) => list(x)), (a, b) => a + a))"
            ),
            "1024".to_owned(),
        ),
    ])
    .collect();
    for (expr, value) in rows {
        let r = run(
            &index,
            &format!("LIST WITHOUT ID {expr}\nFROM \"Projekty/Dom\""),
        );
        assert_eq!(
            first_cells(&r),
            vec![value],
            "{}",
            &expr[..expr.len().min(80)]
        );
    }
}

#[test]
fn journal_day() {
    let index = build();
    assert_eq!(
        first_cells(&run(&index, "LIST WHERE file.day = date(today)")),
        v(&["[[2026-10-14]]"])
    );
    assert_eq!(
        first_cells(&run(
            &index,
            "LIST WHERE file.day >= date(sow) AND file.day <= date(eow)"
        )),
        v(&["[[2026-10-14]]"])
    );
}

#[test]
fn sort_and_limit() {
    let index = build();
    assert_eq!(
        first_cells(&run(
            &index,
            "LIST FROM #projekt SORT file.name DESC LIMIT 2"
        )),
        v(&["[[Ogród]]", "[[Garaż]]"])
    );
    assert_eq!(
        first_cells(&run(
            &index,
            "LIST FROM #projekt LIMIT 2 SORT file.name DESC"
        )),
        v(&["[[Garaż]]", "[[Dom]]"])
    );
    assert_eq!(
        first_cells(&run(&index, "LIST FROM \"Projekty\" SORT koszt DESC"))[0],
        "[[Ogród]]"
    );
}

#[test]
fn default_limit() {
    let index = build();
    let o = Options {
        default_limit: 2,
        ..options()
    };
    let r = run_with(&index, "LIST FROM #projekt", &o);
    assert_eq!(r.rows.len(), 2);
    assert_eq!(r.total, 3);
    let t = run_with(&index, "TASK", &o);
    assert_eq!(t.groups.iter().map(|g| g.rows.len()).sum::<usize>(), 2);
    assert_eq!(t.total, 7);
}

#[test]
fn too_costly() {
    let index = build();
    let o = Options {
        max_steps: 50,
        ..options()
    };
    let error = failure_with(
        &index,
        "LIST WHERE length(filter(file.tasks, (t) => !t.completed)) >= 0",
        &o,
    );
    assert!(error.contains("takes too long"), "{error}");
}

#[test]
fn too_many_rows() {
    let index = build();
    let error = failure(
        &index,
        "LIST FLATTEN map(slice(list(0,0,0,0,0,0,0,0,0,0), 0), (x) => 1) AS a FLATTEN list(1,2,3,4,5,6,7,8,9,10) AS b FLATTEN list(1,2,3,4,5,6,7,8,9,10) AS c FLATTEN list(1,2,3,4,5,6,7,8,9,10) AS d FLATTEN list(1,2,3,4,5,6,7,8,9,10) AS e",
    );
    assert!(error.contains("more than"), "{error}");
}

#[test]
fn value_limits() {
    let index = build();
    let rows: Vec<(String, &str)> = vec![
        (
            format!("length(reduce(map({LETTERS}, (x) => list(x)), (a, b) => a + a))"),
            "A value is too large: more than 1000000 items or 10000000 characters.",
        ),
        (
            format!("length(reduce({LETTERS}, (a, b) => a + a))"),
            "too large",
        ),
        (
            format!("length(reduce({LETTERS}, (a, b) => list(a)))"),
            "A list, object or lambda is nested more than 64 levels deep.",
        ),
        (
            format!("length(reduce({LETTERS}, (a, b) => list(a, a)))"),
            "too large",
        ),
        (
            format!("reduce({LETTERS}, (a, b) => object(\"klucz\", a)).klucz"),
            "nested more than 64 levels",
        ),
        (
            format!("typeof(reduce({LETTERS}, (a, b) => (x) => a))"),
            "nested more than 64 levels",
        ),
        (
            format!("join({LETTERS}, padleft(\"\", 10000, \"ą\"))"),
            "too large",
        ),
        (
            format!("length(split(reduce(slice({LETTERS}, 0, 24), (a, b) => a + a), \"\"))"),
            "too large",
        ),
        (
            format!("length(string(map({LETTERS}, (x) => row)))"),
            "too large",
        ),
        (
            "reduce(list((f) => map(list(f), f), 0), (g, x) => map(list(g), g))".to_owned(),
            "nested too deeply",
        ),
    ];
    for (expr, message) in rows {
        let error = failure(
            &index,
            &format!("LIST WITHOUT ID {expr}\nFROM \"Projekty/Dom\""),
        );
        assert!(
            error.contains(message),
            "{error} for {}",
            &expr[..expr.len().min(60)]
        );
    }
}

#[test]
fn copying_is_work() {
    let index = build();
    let many = format!("flat(map(slice({LETTERS}, 0, 10), (x) => {LETTERS}))");
    let lists = format!("map({many}, (x) => list(x))");
    let all = Options::default().max_steps;
    let tenth = all / 10;
    let rows = [
        (format!("length(reduce({lists}, (a, b) => a + b))"), all),
        (
            format!("length(reduce({lists}, (a, b) => sort(a + b)))"),
            tenth,
        ),
        (
            format!("length(reduce({lists}, (a, b) => slice(a + b, 0)))"),
            tenth,
        ),
        (
            format!("length(reduce({lists}, (a, b) => reverse(a + b)))"),
            tenth,
        ),
        (format!("length(reduce({many}, (a, b) => a + b))"), tenth),
        (
            format!("length(reduce({many}, (a, b) => join(split(a + b, \"\"), \"\")))"),
            tenth,
        ),
        (
            format!("length(reduce({many}, (a, b) => upper(a + b)))"),
            tenth,
        ),
    ];
    for (expr, max_steps) in rows {
        let o = Options {
            max_steps,
            ..options()
        };
        let started = std::time::Instant::now();
        let error = failure_with(
            &index,
            &format!("LIST WITHOUT ID {expr}\nFROM \"Projekty/Dom\""),
            &o,
        );
        assert!(error.contains("takes too long"), "{error}");
        let limit = if cfg!(debug_assertions) { 120 } else { 5 };
        assert!(
            started.elapsed().as_secs() < limit,
            "{:?}",
            started.elapsed()
        );
    }
}

#[test]
fn kept_values_stay_bounded() {
    let mut index = VaultIndex::new(VaultConfig::default());
    for i in 0..150 {
        index.update(
            &format!("Strona {i}.md"),
            &format!("# Strona {i}\n\nTreść ąę."),
        );
    }
    let big = "split(padleft(\"\", 10000, \"ą\"), \"\")";
    let sources = [
        format!("LIST WITHOUT ID length(map({LETTERS}, (x) => {big}))"),
        format!("LIST WITHOUT ID length(sort({LETTERS}, (x) => {big}))"),
        format!("LIST SORT list(file.name, {big})"),
        format!("LIST GROUP BY list(file.name, {big})"),
    ];
    for source in sources {
        let error = failure(&index, &source);
        assert!(
            error.contains("A value is too large"),
            "{}: {error}",
            &source[..40]
        );
    }
}

#[test]
fn result_size_is_bounded() {
    let mut index = VaultIndex::new(VaultConfig::default());
    let mut tasks = String::new();
    for i in 0..200 {
        tasks += &format!("- [ ] zadanie {i} ąćęłńóśźż\n");
    }
    index.update("Duża.md", &tasks);
    let o = Options {
        current_path: "Duża.md".to_owned(),
        ..options()
    };
    let rows = " FLATTEN split(padleft(\"\", 50, \"x\"), \"\") AS x";
    assert_eq!(
        failure_with(&index, &format!("TABLE this, this, this{rows}"), &o),
        "The results are too large: more than 1000000 items or 10000000 characters."
    );
    assert_eq!(
        failure_with(
            &index,
            &format!("TABLE this, this, this{rows} LIMIT 10"),
            &o
        ),
        ""
    );
    let r = run_with(
        &index,
        "TABLE WITHOUT ID padleft(x, 10000, \"ż\") FLATTEN split(padleft(\"\", 3000, \"x\"), \"\") AS x",
        &o,
    );
    assert_eq!(r.rows.len(), DEFAULT_ROW_LIMIT as usize);
    assert_eq!(r.total, 3000);
}

#[test]
fn many_fields_stay_fast() {
    let mut note = "# Pola\n\n".to_owned();
    for i in 0..50000 {
        note += &format!("nastrój:: {}\n", i % 10);
    }
    note += "\n";
    for i in 0..10000 {
        note += &format!("klucz-{i}:: ż{i}\n");
    }
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update("Pola.md", &note);
    let started = std::time::Instant::now();
    let r = run(
        &index,
        "TABLE WITHOUT ID length(nastrój), nastrój[49999], klucz-9999",
    );
    assert_eq!(r.rows.len(), 1);
    assert_eq!(r.rows[0].cells, v(&["50000", "9", "ż9999"]));
    assert!(started.elapsed().as_secs() < if cfg!(debug_assertions) { 60 } else { 3 });
}

#[test]
fn field_of_a_list_stays_bounded() {
    let numbers: Vec<String> = (0..10000).map(|i| i.to_string()).collect();
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update(
        "Liczby.md",
        &format!("---\nliczby: [{}]\n---\n# Liczby", numbers.join(", ")),
    );
    assert_eq!(
        first_cells(&run(&index, "LIST WITHOUT ID length(liczby)")),
        v(&["10000"])
    );
    let error = failure(
        &index,
        &format!("LIST WITHOUT ID length(map({LETTERS}, (x) => row).liczby)"),
    );
    assert!(error.contains("too large"), "{error}");
}

#[test]
fn deep_outline_stays_bounded() {
    let mut note = String::new();
    for i in 0..1000 {
        note += &format!("{}- [ ] zadanie {i} ąę\n", "\t".repeat(i));
    }
    let cells = run_on_a_small_stack(move || {
        let mut index = VaultIndex::new(VaultConfig::default());
        index.update("Głęboka.md", &note);
        let r = run(
            &index,
            "TABLE WITHOUT ID file.tasks[0], string(file.tasks[0]), display(file.tasks[0]), file.tasks[0].fullyCompleted, length(unique(list(file.tasks[0], file.tasks[0])))",
        );
        assert_eq!(r.rows.len(), 1);
        r.rows[0].cells.clone()
    });
    for shown in &cells[..3] {
        assert!(
            shown.contains("zadanie 31 ąę") && shown.contains('…'),
            "{}",
            &shown[..200]
        );
        assert!(!shown.contains("zadanie 32 ąę"));
    }
    assert_eq!(cells[3..], v(&["false", "1"])[..]);
}

#[test]
fn limits_fit_a_small_stack() {
    let (cells, errors) = run_on_a_small_stack(|| {
        let index = build();
        let query = |expr: &str| format!("LIST WITHOUT ID {expr}\nFROM \"Projekty/Dom\"");
        let value = format!(
            "reduce(split(padleft(\"\", {}, \"ż\"), \"\"), (a, b) => list(a))",
            MAX_VALUE_DEPTH
        );
        let deepest = format!("length(string({value})) + length(unique(list({value}, {value})))")
            + &" + 1".repeat(MAX_EXPRESSION_DEPTH as usize - 8);
        let mut tags = String::new();
        for i in 0..MAX_EXPRESSION_DEPTH - 1 {
            tags += &format!("#żadna-{i} OR ");
        }
        let n = MAX_EXPRESSION_NESTING as usize - 1;
        let calls = format!("{}\"Ż\"{}", "lower(".repeat(n), ")".repeat(n));
        let mut cells = first_cells(&run(&index, &query(&deepest)));
        cells.extend(first_cells(&run(
            &index,
            &format!("LIST FROM {tags}#projekt"),
        )));
        cells.extend(first_cells(&run(&index, &query(&calls))));
        let errors = vec![
            failure(&index, &query(&format!("{deepest} + 1"))),
            failure(
                &index,
                &query("reduce(list((f) => map(list(f), f), 0), (g, x) => map(list(g), g))"),
            ),
        ];
        (cells, errors)
    });
    assert_eq!(cells, v(&["250", "[[Garaż]]", "[[Dom]]", "[[Ogród]]", "ż"]));
    assert!(errors[0].contains("too long"), "{}", errors[0]);
    assert!(errors[1].contains("nested too deeply"), "{}", errors[1]);
}

#[test]
fn calendar_rows() {
    let index = build();
    let rows: Vec<(&str, Vec<&str>)> = vec![
        ("CALENDAR termin", vec!["Projekty/Dom.md@2026-10-20"]),
        (
            "CALENDAR file.day",
            vec!["journals/2026-10-14.md@2026-10-14"],
        ),
        ("CALENDAR file.day FROM #projekt", vec![]),
        ("CALENDAR termin WHERE status != \"w toku\"", vec![]),
        (
            "CALENDAR termin - dur(1 week)",
            vec!["Projekty/Dom.md@2026-10-13"],
        ),
        ("CALENDAR budżet FROM #projekt", vec![]),
        (
            "CALENDAR date(\"2026-10-15 23:30\") FROM \"Projekty\"",
            vec![
                "Projekty/Archiwum/Garaż.md@2026-10-15",
                "Projekty/Dom.md@2026-10-15",
                "Projekty/Ogród.md@2026-10-15",
            ],
        ),
        (
            "calendar termin\n// tylko projekty\nFROM \"Projekty\"",
            vec!["Projekty/Dom.md@2026-10-20"],
        ),
        (
            "CALENDAR date(today) FROM \"Projekty\" SORT file.name DESC LIMIT 2",
            vec![
                "Projekty/Ogród.md@2026-10-14",
                "Projekty/Archiwum/Garaż.md@2026-10-14",
            ],
        ),
        ("CALENDAR date(today) GROUP BY status", vec![]),
    ];
    for (source, expected) in rows {
        assert_eq!(failure(&index, source), "");
        let r = run(&index, source);
        assert_eq!(r.kind, QueryType::Calendar);
        let mut got = Vec::new();
        for row in &r.rows {
            got.push(format!("{}@{}", row.path, row.date.expect("date")));
            assert_eq!(row.cells.len(), 1);
            assert!(row.cells[0].starts_with("[["));
        }
        assert_eq!(got, expected, "{source}");
        assert_eq!(r.total as usize, expected.len());
    }
}

#[test]
fn calendar_keeps_every_row() {
    let index = build();
    let o = Options {
        default_limit: 1,
        ..options()
    };
    let r = run_with(&index, "CALENDAR date(today) FROM \"Projekty\"", &o);
    assert_eq!(r.rows.len(), 3);
    assert_eq!(r.date_field, "date(today)");
    assert_eq!(r.rows[1].cells[0], "[[Dom]]");
}

#[test]
fn is_calendar_query_rows() {
    let rows = [
        ("CALENDAR file.day", true),
        ("  calendar termin", true),
        ("// Spotkania\n\n  // i terminy\nCalendar termin", true),
        ("calendar", true),
        ("CALENDARZ termin", false),
        ("calendar_x", false),
        ("LIST FROM #projekt", false),
        ("TABLE calendar", false),
        ("", false),
        ("// CALENDAR file.day", false),
    ];
    for (source, calendar) in rows {
        assert_eq!(is_calendar_query(source), calendar, "{source}");
    }
}

#[test]
fn file_times() {
    let index = build();
    let tz = jiff::tz::TimeZone::get("Europe/Warsaw").expect("zone");
    let mtime = tz
        .to_ambiguous_timestamp(datetime(2026, 10, 13, 18, 45, 0, 0))
        .compatible()
        .expect("time")
        .as_millisecond();
    let o = Options {
        time_zone: tz,
        stat: Some(Rc::new(move |path: &str| {
            (path == "Projekty/Dom.md").then_some(FileStat {
                size: 4321,
                mtime_ms: mtime,
            })
        })),
        ..options()
    };
    let r = run_with(
        &index,
        "TABLE WITHOUT ID file.mtime, file.mday, file.size, file.ctime FROM \"Projekty/Dom\"",
        &o,
    );
    assert_eq!(
        r.rows[0].cells,
        v(&["2026-10-13 18:45", "2026-10-13", "4321", "2026-10-13 18:45"])
    );
    assert_eq!(
        first_cells(&run_with(
            &index,
            "LIST WHERE file.mtime > date(today) - dur(2 days)",
            &o
        )),
        v(&["[[Dom]]"])
    );
}

#[test]
fn malformed_input() {
    let index = build();
    for source in [
        "TABLE",
        "LIST WHERE brak.cokolwiek.dalej = 1",
        "LIST WHERE budżet[3]",
        "TABLE budżet / 0",
        "LIST WHERE map(file.tasks, (t) => t.nic.nic)",
        "TABLE 📅",
        "LIST WHERE dv",
        "TABLE date(status), dur(status), number(status)",
    ] {
        let q = parse_query(source).unwrap_or_else(|e| panic!("{source}: {e}"));
        assert!(run_query(&q, &index, &options()).is_ok(), "{source}");
    }
}

#[test]
fn long_lines_stay_fast() {
    let mut index = VaultIndex::new(VaultConfig::default());
    let line = "[a:: ".repeat(40000);
    index.update(
        "Długa.md",
        &format!("{line}\nklucz:: {}x", " ".repeat(100000)),
    );
    let started = std::time::Instant::now();
    let r = run(&index, "TABLE WITHOUT ID klucz, a");
    assert_eq!(r.rows.len(), 1);
    assert_eq!(r.rows[0].cells[0], "x");
    assert!(started.elapsed().as_secs() < if cfg!(debug_assertions) { 30 } else { 3 });
}

#[test]
fn values() {
    let index = VaultIndex::new(VaultConfig::default());
    let mut e = Evaluator::new(&index, Options::default());
    let ctx = e.context();
    assert!(!Value::Null.truthy(ctx).unwrap());
    assert!(!Value::string("").truthy(ctx).unwrap());
    assert!(Value::Number(-1.0).truthy(ctx).unwrap());
    assert!(
        compare(&Value::Null, &Value::Number(0.0), ctx)
            .unwrap()
            .is_lt()
    );
    assert!(
        compare(&Value::string("ala"), &Value::string("Bartek"), ctx)
            .unwrap()
            .is_lt()
    );
    assert!(equals(&Value::Number(2.0), &Value::Number(2.0), ctx).unwrap());
    assert!(!equals(&Value::Number(2.0), &Value::string("2"), ctx).unwrap());
    assert_eq!(canonical_key(" **Termin Oddania** "), "termin-oddania");
    assert_eq!(
        parse_duration("3 dni 2 godziny").expect("duration").ms,
        (3 * 24 + 2) * 3_600_000
    );
    assert_eq!(parse_duration("1 rok").expect("duration").months, 12);
    assert!(parse_duration("trzy dni").is_none());
    assert!(parse_duration("3 dni i").is_none());
    assert!(parse_date("2026-10-15T09:30:15Z").expect("date").has_time);
    assert!(parse_date("2026-02-30").is_none());
    assert!(parse_date("15.10.2026").is_none());
    let _ = date(2026, 1, 1);
}
