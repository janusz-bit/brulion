//! Sorting and filtering GFM tables (`tests/core/calc/tst_calc_tablesort.cpp`): column kinds,
//! Polish order, dates, stable order, empty cells last, summary rows in place, rows kept byte for
//! byte, references following their rows, filters, malformed and huge input.

mod common;

use brulion_calc::{
    CalcLocale, MAX_SORT_ROWS, Scope, SortKind, SortOrder, TableAlign, TableEval, TableModel,
    TableSortOptions, evaluate_table, parse_table, permute_table_rows, sort_table_text,
    table_column_kind, table_rows_shown, table_value_matches,
};
use brulion_dates::Date;
use common::{EN, PL, sl};

fn options_in(locale: CalcLocale) -> TableSortOptions {
    TableSortOptions {
        locale,
        today: Some(Date::constant(2026, 11, 3)),
    }
}

fn options() -> TableSortOptions {
    options_in(PL)
}

fn sort(table: &str, column: usize, order: SortOrder) -> Option<String> {
    sort_table_text(table, column, order, options(), &Scope::default())
}

fn eval(m: &TableModel) -> TableEval {
    evaluate_table(m, PL, &Scope::default())
}

/// The first cells of the rows of `table` after sorting by `column` (as they were when nothing
/// changed).
fn first_cells(table: &str, column: usize, order: SortOrder, locale: CalcLocale) -> Vec<String> {
    let sorted = sort_table_text(table, column, order, options_in(locale), &Scope::default());
    let Some(model) = parse_table(sorted.as_deref().unwrap_or(table)) else {
        return Vec::new();
    };
    model
        .rows
        .iter()
        .map(|row| row.first().cloned().unwrap_or_default())
        .collect()
}

fn table(rows: &[&str]) -> String {
    format!("| Nazwa | Wartość |\n|---|---|\n{}", rows.join("\n"))
}

#[test]
fn kinds() {
    let rows: &[(&str, &[&str], SortKind)] = &[
        ("numbers", &["12", "3,5", "-1"], SortKind::Number),
        (
            "money and percent",
            &["12,50 zł", "23%", "1 200"],
            SortKind::Number,
        ),
        (
            "empty cells do not count",
            &["1", "", "2"],
            SortKind::Number,
        ),
        (
            "iso dates",
            &["2026-10-15", "2025-01-01 09:30"],
            SortKind::Date,
        ),
        (
            "polish dates",
            &["15.10.2026", "3 listopada 2025", "[[2026-01-02]]"],
            SortKind::Date,
        ),
        ("text", &["żółw", "12"], SortKind::Text),
        ("words are no dates", &["jutro", "piątek"], SortKind::Text),
        ("all empty", &["", ""], SortKind::Text),
    ];
    for (name, values, kind) in rows {
        let m = TableModel {
            header: sl(&["A"]),
            aligns: vec![TableAlign::None],
            rows: values.iter().map(|v| vec![v.to_string()]).collect(),
        };
        assert_eq!(
            table_column_kind(&m, &eval(&m), 0, options()),
            *kind,
            "{name}"
        );
    }
}

/// name, body rows, column, descending, the first cells after sorting
type SortRow<'a> = (&'a str, &'a [&'a str], usize, bool, &'a [&'a str]);

#[test]
fn sort_rows() {
    let rows: &[SortRow] = &[
        (
            "polish alphabet",
            &[
                "| żaba | 1 |",
                "| zebra | 2 |",
                "| łódź | 3 |",
                "| lis | 4 |",
                "| Ćma | 5 |",
                "| cebula | 6 |",
                "| ąbc | 7 |",
                "| azot | 8 |",
            ],
            0,
            false,
            &[
                "azot", "ąbc", "cebula", "Ćma", "lis", "łódź", "zebra", "żaba",
            ],
        ),
        (
            "polish descending",
            &["| łódź | 1 |", "| lis | 2 |", "| mak | 3 |"],
            0,
            true,
            &["mak", "łódź", "lis"],
        ),
        (
            "digit runs by value",
            &["| Pokój 10 | |", "| Pokój 2 | |", "| Pokój 1 | |"],
            0,
            false,
            &["Pokój 1", "Pokój 2", "Pokój 10"],
        ),
        (
            "numbers, not text",
            &["| a | 10 |", "| b | 9 |", "| c | 100 |", "| d | -2,5 |"],
            1,
            false,
            &["d", "b", "a", "c"],
        ),
        (
            "money",
            &["| a | 12,50 zł |", "| b | 1 200 zł |", "| c | 5 zł |"],
            1,
            true,
            &["b", "a", "c"],
        ),
        (
            "dates",
            &[
                "| a | 15.10.2026 |",
                "| b | 2026-01-02 |",
                "| c | 3 listopada 2025 |",
                "| d | 2026-01-02 08:00 |",
            ],
            1,
            false,
            &["c", "b", "d", "a"],
        ),
        (
            "stable",
            &["| a | 1 |", "| b | 0 |", "| c | 1 |", "| d | 0 |"],
            1,
            false,
            &["b", "d", "a", "c"],
        ),
        (
            "stable descending",
            &["| a | 1 |", "| b | 0 |", "| c | 1 |", "| d | 0 |"],
            1,
            true,
            &["a", "c", "b", "d"],
        ),
        (
            "empty last ascending",
            &["| a | |", "| b | 2 |", "| c | 1 |"],
            1,
            false,
            &["c", "b", "a"],
        ),
        (
            "empty last descending",
            &["| a | |", "| b | 2 |", "| c | 1 |"],
            1,
            true,
            &["b", "c", "a"],
        ),
        (
            "links by their text",
            &[
                "| [[Zebra]] | |",
                "| [[Ala\\|Bartek]] | |",
                "| **Celina** | |",
            ],
            0,
            false,
            &["[[Ala|Bartek]]", "**Celina**", "[[Zebra]]"],
        ),
        (
            "formula results",
            &["| a | =2*5 |", "| b | =1 |", "| c | 3 |"],
            1,
            false,
            &["b", "c", "a"],
        ),
        (
            "summary row stays at the end",
            &["| b | 2 |", "| a | 1 |", "| Suma | =sum(above) |"],
            0,
            false,
            &["a", "b", "Suma"],
        ),
        (
            "summary by a range",
            &["| b | 2 |", "| a | 1 |", "| Razem | =sum(B1:B2) |"],
            1,
            true,
            &["b", "a", "Razem"],
        ),
        (
            "summary by a column, polish",
            &["| b | 2 |", "| a | 1 |", "| Razem | =suma(powyżej) |"],
            0,
            false,
            &["a", "b", "Razem"],
        ),
        (
            "leading row reading below",
            &["| Ogółem | =sum(below) |", "| b | 2 |", "| a | 1 |"],
            0,
            false,
            &["Ogółem", "a", "b"],
        ),
        (
            "english numbers",
            &["| a | 1,200.5 |", "| b | 99.5 |"],
            1,
            false,
            &["b", "a"],
        ),
    ];
    for (name, body, column, descending, expected) in rows {
        let locale = if name.starts_with("english") { EN } else { PL };
        let order = if *descending {
            SortOrder::Descending
        } else {
            SortOrder::Ascending
        };
        assert_eq!(
            first_cells(&table(body), *column, order, locale),
            *expected,
            "{name}"
        );
    }
}

#[test]
fn lines_kept_byte_for_byte() {
    // Odd padding, escaped pipes, a centred column, CRLF and a last row without a line break.
    let t = "|  Kto | Ile \\| razy |\r\n|:--:|---:|\r\n| Żaneta |  3 \\| x |\r\n|Adam|1|\r\n| Łucja | 2 |";
    let sorted = sort(t, 0, SortOrder::Ascending).unwrap();
    assert_eq!(
        sorted,
        "|  Kto | Ile \\| razy |\r\n|:--:|---:|\r\n|Adam|1|\r\n| Łucja | 2 |\r\n| Żaneta |  3 \\| x |"
    );
    // In order already: nothing to do.
    assert_eq!(sort(&sorted, 0, SortOrder::Ascending), None);
    // Back.
    let back = sort(&sorted, 0, SortOrder::Descending).unwrap();
    assert_eq!(
        back,
        "|  Kto | Ile \\| razy |\r\n|:--:|---:|\r\n| Żaneta |  3 \\| x |\r\n| Łucja | 2 |\r\n|Adam|1|"
    );
}

#[test]
fn text_around_kept() {
    // Blank lines before the table and lines after it (parse_table() stops at a blank line).
    let t = "\n| a |\n|---|\n| 2 |\n| 1 |\n\nreszta\n";
    assert_eq!(
        sort(t, 0, SortOrder::Ascending).unwrap(),
        "\n| a |\n|---|\n| 1 |\n| 2 |\n\nreszta\n"
    );
}

#[test]
fn references_follow_rows() {
    // =B1*2 names row 1 by address: after the sort it names the same row, now row 2.
    let t = "| x | y | z |\n|---|---|---|\n| b | 5 | =B1*2 |\n| a | 7 | =B2*2 |";
    let sorted = sort(t, 0, SortOrder::Ascending).unwrap();
    let m = parse_table(&sorted).unwrap();
    assert_eq!(m.rows[0], ["a", "7", "=B1*2"]);
    assert_eq!(m.rows[1], ["b", "5", "=B2*2"]);
    // The results are the same as before for each row.
    let e = eval(&m);
    assert_eq!(e.values[0][2].as_deref(), Some("14"));
    assert_eq!(e.values[1][2].as_deref(), Some("10"));
    // Header references and relative ones need nothing: the lines move as they are.
    let relative = "| x | y | z |\n|---|---|---|\n| b | 5 |  =[y]*2 |\n| a | 7 | =[y]*2 |";
    assert_eq!(
        sort(relative, 0, SortOrder::Ascending).unwrap(),
        "| x | y | z |\n|---|---|---|\n| a | 7 | =[y]*2 |\n| b | 5 |  =[y]*2 |"
    );
}

#[test]
fn permute() {
    let mut m = TableModel {
        header: sl(&["A", "B"]),
        aligns: vec![TableAlign::None, TableAlign::None],
        rows: vec![
            sl(&["1", "=A3"]),
            sl(&["2", "=sum(A1:A3)"]),
            sl(&["3", "=A1+A2"]),
        ],
    };
    assert!(!permute_table_rows(&mut m, &[0, 1, 2])); // nothing moves
    assert!(!permute_table_rows(&mut m, &[0, 0, 2])); // no permutation
    assert!(!permute_table_rows(&mut m, &[0, 1])); // too short
    assert!(!permute_table_rows(&mut m, &[0, 1, 3])); // out of range
    assert!(permute_table_rows(&mut m, &[2, 0, 1]));
    assert_eq!(m.rows[0], ["3", "=A2+A3"]);
    assert_eq!(m.rows[1], ["1", "=A1"]);
    assert_eq!(m.rows[2], ["2", "=sum(A1:A3)"]); // a range keeps its place
}

#[test]
fn malformed() {
    let rows = [
        ("empty", "", 0),
        ("no table", "zwykły tekst", 0),
        ("no delimiter", "| a | b |\n| 1 | 2 |", 0),
        ("column out of range", "| a |\n|---|\n| 2 |\n| 1 |", 1),
        ("negative column", "| a |\n|---|\n| 2 |\n| 1 |", usize::MAX), // (no negative usize)
        ("one row", "| a |\n|---|\n| 1 |", 0),
        ("only a header", "| a |\n|---|", 0),
        ("broken formula", "| a |\n|---|\n| =((( |\n| =1/0 |", 0),
    ];
    for (name, text, column) in rows {
        // Only a reordering, never a crash.
        if let Some(sorted) = sort(text, column, SortOrder::Ascending) {
            assert!(parse_table(&sorted).is_some(), "{name}");
        }
    }
}

#[test]
fn short_rows_and_nan() {
    // Short rows are padded; "nan" and "inf" are no numbers (text order).
    let t = "| a | b |\n|---|---|\n| x |\n| y | 1 |\n| z | nan |";
    let sorted = sort(t, 1, SortOrder::Ascending).unwrap();
    assert_eq!(parse_table(&sorted).unwrap().rows[2][0], "x"); // the empty one last
}

#[test]
fn huge_table() {
    // A table past the bound is not sorted (and does not take long to refuse).
    let mut t = String::from("| a |\n|---|");
    for i in (1..=MAX_SORT_ROWS + 1).rev() {
        t += &format!("\n| {i} |");
    }
    assert_eq!(sort(&t, 0, SortOrder::Ascending), None);
    // A big one inside it is.
    let mut big = String::from("| a | b |\n|---|---|");
    for i in (1..=3000).rev() {
        big += &format!("\n| {i} | Wiersz {i} |");
    }
    let sorted = sort(&big, 1, SortOrder::Ascending).unwrap();
    assert_eq!(parse_table(&sorted).unwrap().rows[2999][0], "3000");
}

#[test]
fn filter() {
    let rows = [
        ("empty filter", "x", "  ", true),
        ("contains", "Żółta farba", "farb", true),
        ("no diacritics", "Żółta farba", "zolta", true),
        ("case", "żółw", "ŻÓŁW", true),
        ("not contained", "Wałek", "farba", false),
        ("negated", "Wałek", "!farba", true),
        ("negated contained", "Żółta farba", "!FARBA", false),
        ("greater", "120 zł", "> 100", true),
        ("greater not", "12,50 zł", ">100", false),
        ("greater or equal", "100", ">= 100", true),
        ("less with comma", "2,5", "< 2,75", true),
        ("unicode operator", "3", "≤ 3", true),
        ("number equal", "1 000", "= 1000", true),
        ("number not equal", "7", "<> 7", false),
        ("greater on text", "dużo", "> 100", false),
        ("date after", "15.10.2026", "> 2026-10-01", true),
        ("date before", "2026-10-15", "< 1 października 2026", false),
        ("date on text", "wkrótce", ">= 2026-01-01", false),
        ("text equal", "Łódź", "= lodz", true),
        ("text not equal", "Łódź", "!= Kraków", true),
        ("text alphabetical", "Łódź", "> Lublin", true),
        ("empty cells", "", "=", true),
        ("empty cells not", "x", "=", false),
        ("cells with text", "x", "!=", true),
        ("operator being typed", "x", ">", true),
        ("lone exclamation", "x", "!", false),
    ];
    for (name, value, filter, matches) in rows {
        assert_eq!(
            table_value_matches(value, filter, options()),
            matches,
            "{name}"
        );
    }
}

#[test]
fn rows_shown() {
    let m = parse_table(
        "| Pozycja | Cena |\n|---|---|\n| Płytki | 89 |\n| Żółta farba | 40 |\n| Wałek | 12,50 |\n| Suma | =sum(above) |",
    )
    .unwrap();
    let e = eval(&m);
    let none: [&str; 0] = [];
    assert_eq!(
        table_rows_shown(&m, &e, &none, options()),
        [true, true, true, true]
    );
    assert_eq!(
        table_rows_shown(&m, &e, &["", "> 20"], options()),
        [true, true, false, true]
    );
    assert_eq!(
        table_rows_shown(&m, &e, &["a", "< 50"], options()),
        [false, true, true, true]
    );
    // More filters than columns: the extra ones are ignored.
    assert_eq!(
        table_rows_shown(&m, &e, &["wał", "", "x"], options()),
        [false, false, true, true]
    );
    // A formula column filters by its results.
    let f = parse_table("| a | b |\n|---|---|\n| x | =2*3 |\n| y | =1 |").unwrap();
    assert_eq!(
        table_rows_shown(&f, &eval(&f), &["", ">= 6"], options()),
        [true, false]
    );
}
