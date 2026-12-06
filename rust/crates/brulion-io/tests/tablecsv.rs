//! One Markdown table as CSV and back (`tst_io_tablecsv.cpp`): separators, quotes, CRLF, BOM,
//! Polish text, formulas as results, escaping, bounds and malformed input.

mod common;

use brulion_calc::{CalcLocale, Scope, evaluate_table, parse_table, serialize_table};
use brulion_io::{
    MAX_CSV_CELL_LENGTH, MAX_CSV_COLUMNS, MAX_CSV_ROWS, MAX_CSV_TEXT_LENGTH, detect_csv_separator,
    parse_csv, table_from_csv, table_to_csv,
};
use common::strings;

/// (name, CSV text, header, body rows)
type CsvRow = (&'static str, &'static str, Vec<String>, Vec<Vec<String>>);

#[test]
fn separator() {
    let rows = [
        ("comma", "a,b,c\n1,2,3\n", ','),
        (
            "semicolon with decimal commas",
            "Nazwa;Cena\nPłytki;12,50\nWałek;3,00\n",
            ';',
        ),
        ("tab", "a\tb\n1\t2\n", '\t'),
        ("quoted separators", "\"a;b\",c\n\"x;y\",z\n", ','),
        ("excel sep line", "sep=;\r\na,b;c\r\n", ';'),
        ("excel sep after a BOM", "\u{FEFF}sep=\t\na\tb\n", '\t'),
        ("one column", "tylko\njedna\n", ','),
        ("empty", "", ','),
    ];
    for (name, text, separator) in rows {
        assert_eq!(detect_csv_separator(text), separator, "{name}");
    }
}

fn grid(items: &[&[&str]]) -> Vec<Vec<String>> {
    items.iter().map(|r| strings(r)).collect()
}

#[test]
fn import() {
    let rows: Vec<CsvRow> = vec![
        (
            "comma, LF",
            "Imię,Miasto\nŻaneta,Łódź\nĆwiek,Gdańsk\n",
            strings(&["Imię", "Miasto"]),
            grid(&[&["Żaneta", "Łódź"], &["Ćwiek", "Gdańsk"]]),
        ),
        (
            "semicolon, CRLF, BOM",
            "\u{FEFF}Pozycja;Cena\r\nPłytki;12,50 zł\r\n",
            strings(&["Pozycja", "Cena"]),
            grid(&[&["Płytki", "12,50 zł"]]),
        ),
        (
            "quotes and line breaks",
            "a,b\n\"x, \"\"y\"\"\",\"linia 1\nlinia 2\"\n",
            strings(&["a", "b"]),
            grid(&[&["x, \"y\"", "linia 1\nlinia 2"]]),
        ),
        (
            "ragged rows padded",
            "a,b,c\n1\n1,2,3,4\n",
            strings(&["a", "b", "c", ""]),
            grid(&[&["1", "", "", ""], &["1", "2", "3", "4"]]),
        ),
        (
            "formulas stay text",
            "a,b\n=1+2,=HYPERLINK(\"x\")\n",
            strings(&["a", "b"]),
            grid(&[&["\\=1+2", "\\=HYPERLINK(\"x\")"]]),
        ),
        (
            "blank records skipped",
            "a;b\n\n;;\n1;2\n",
            strings(&["a", "b"]),
            grid(&[&["1", "2"]]),
        ),
        ("only a header", "a,b\n", strings(&["a", "b"]), Vec::new()),
        (
            "CR only",
            "a,b\r1,2\r",
            strings(&["a", "b"]),
            grid(&[&["1", "2"]]),
        ),
        (
            "unclosed quote",
            "a,b\n\"x,y\n",
            strings(&["a", "b"]),
            grid(&[&["x,y", ""]]),
        ),
    ];
    for (name, csv, header, body) in rows {
        let t = table_from_csv(csv).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(t.model.header, header, "{name}");
        assert_eq!(t.model.rows, body, "{name}");
        assert_eq!(t.model.aligns.len(), header.len(), "{name}");
        assert!(!t.truncated, "{name}");
        // Written as a table and read back: the same cells (pipes and line breaks escaped).
        let back = parse_table(&serialize_table(&t.model)).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(back.header, header, "{name}");
    }
}

#[test]
fn pipes_and_breaks_escaped() {
    let t = table_from_csv("a|b,c\n\"x|y\",\"1\n2\"\n").unwrap();
    let md = serialize_table(&t.model);
    assert!(md.contains("a\\|b"));
    assert!(md.contains("x\\|y"));
    assert!(md.contains("1<br>2"));
    assert_eq!(md.matches('\n').count(), 2); // header, delimiter, one row
    let back = parse_table(&md).unwrap();
    assert_eq!(back.rows[0][0], "x|y");
}

#[test]
fn nothing() {
    let rows = [
        ("empty", ""),
        ("BOM only", "\u{FEFF}"),
        ("blank lines", "\n\r\n  \n"),
        ("separators only", ",,,\n , ,\n"),
        ("sep line only", "sep=;"),
    ];
    for (name, csv) in rows {
        assert!(table_from_csv(csv).is_none(), "{name}");
    }
}

#[test]
fn bounds() {
    // Too many rows and columns, a too long cell: cut and reported.
    let mut csv = String::new();
    for c in 0..MAX_CSV_COLUMNS + 5 {
        if c > 0 {
            csv.push(',');
        }
        csv.push_str(&format!("k{c}"));
    }
    csv.push('\n');
    for r in 0..MAX_CSV_ROWS + 10 {
        csv.push_str(&format!("{r}\n"));
    }
    csv.push_str(&"x".repeat(MAX_CSV_CELL_LENGTH + 10));
    csv.push('\n');
    let t = table_from_csv(&csv).unwrap();
    assert!(t.truncated);
    assert_eq!(t.model.header.len(), MAX_CSV_COLUMNS);
    assert_eq!(t.model.rows.len(), MAX_CSV_ROWS);
    let long_cell =
        table_from_csv(&format!("a\n{}", "ż".repeat(MAX_CSV_CELL_LENGTH + 10))).unwrap();
    assert!(long_cell.truncated);
    let cell = &long_cell.model.rows[0][0];
    assert_eq!(cell.chars().count(), MAX_CSV_CELL_LENGTH);
    assert!(cell.ends_with('…'));
    // Far too large: not read at all.
    assert!(table_from_csv(&"a".repeat(MAX_CSV_TEXT_LENGTH + 1)).is_none());
}

#[test]
fn export_table() {
    let m = parse_table(
        "| Pozycja | Cena | Ilość | Razem |\n|---|--:|---|---|\n\
         | Żółta farba | 12,50 zł | 2 | =[Cena]*[Ilość] |\n\
         | A \\| B | =nieznana_zmienna | | linia<br>druga |\n\
         | =x | -5 | +48 600 | @kto |",
    )
    .unwrap();
    let eval = evaluate_table(&m, CalcLocale::Polish, &Scope::default());
    let csv = table_to_csv(&m, &eval, ',');
    let rows = parse_csv(&csv, ',');
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], strings(&["Pozycja", "Cena", "Ilość", "Razem"]));
    assert_eq!(rows[1], strings(&["Żółta farba", "12,50 zł", "2", "25 zł"]));
    assert_eq!(rows[2], strings(&["A | B", "#ERR", "", "linia\ndruga"]));
    // Spreadsheet formulas neutralised; numbers kept.
    assert_eq!(rows[3][1], "-5");
    assert_eq!(rows[3][2], "'+48 600");
    assert_eq!(rows[3][3], "'@kto");
    assert!(csv.ends_with("\r\n"));
    assert!(csv.starts_with("Pozycja,Cena,"));
    // With a semicolon.
    assert!(table_to_csv(&m, &eval, ';').starts_with("Pozycja;Cena;"));
}

#[test]
fn round_trip() {
    let m = parse_table(
        "| Imię | Uwagi |\n|---|---|\n| Łucja | \"cytat\", przecinek; średnik |\n| Źdźbło | a \\| b |",
    )
    .unwrap();
    let csv = table_to_csv(
        &m,
        &evaluate_table(&m, CalcLocale::Polish, &Scope::default()),
        ',',
    );
    let back = table_from_csv(&csv).unwrap();
    assert_eq!(back.separator, ',');
    assert_eq!(back.model.header, m.header);
    assert_eq!(back.model.rows, m.rows);
}
