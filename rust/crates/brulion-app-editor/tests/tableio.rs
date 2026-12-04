//! `tableio` — the C++'s `tests/core/io/tst_io_tablecsv.cpp` and `tst_io_tablecells.cpp`, every
//! row: one Markdown table as CSV and back (separators, quotes, CRLF, BOM, Polish text, formulas
//! as results, escaping, bounds, malformed input), and a rectangle of its cells copied as TSV and
//! as Markdown, pasted from TSV, CSV, Markdown and lines, cleared. Property tests: CSV out and back
//! keeps the cells; a paste and a clear keep the table parseable.

use brulion_app_editor::tableio::*;
use brulion_calc::{
    CalcLocale, Scope, TableEval, TableModel, evaluate_table, parse_table, serialize_table,
};
use proptest::prelude::*;

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| (*x).to_owned()).collect()
}

fn grid(v: &[&[&str]]) -> Vec<Vec<String>> {
    v.iter().map(|r| s(r)).collect()
}

fn eval_default(model: &TableModel) -> TableEval {
    // (calc::evaluateTable(model)'s defaults: the Polish locale, an empty scope.)
    evaluate_table(model, CalcLocale::Polish, &Scope::default())
}

// --- tst_io_tablecsv ----------------------------------------------------------------------------

#[test]
fn separator() {
    let rows: &[(&str, &str, char)] = &[
        ("comma", "a,b,c\n1,2,3\n", ','),
        (
            "semicolon with decimal commas",
            "Nazwa;Cena\nPłytki;12,50\nWałek;3,00\n",
            ';',
        ),
        ("tab", "a\tb\n1\t2\n", '\t'),
        ("quoted separators", "\"a;b\",c\n\"x;y\",z\n", ','),
        ("excel sep line", "sep=;\r\na,b;c\r\n", ';'),
        ("excel sep after a BOM", "\u{feff}sep=\t\na\tb\n", '\t'),
        ("one column", "tylko\njedna\n", ','),
        ("empty", "", ','),
    ];
    for (name, text, sep) in rows {
        assert_eq!(detect_csv_separator(text), *sep, "{name}");
    }
}

#[test]
fn import() {
    type Row<'a> = (&'a str, &'a str, &'a [&'a str], &'a [&'a [&'a str]]);
    let rows: &[Row<'_>] = &[
        (
            "comma, LF",
            "Imię,Miasto\nŻaneta,Łódź\nĆwiek,Gdańsk\n",
            &["Imię", "Miasto"],
            &[&["Żaneta", "Łódź"], &["Ćwiek", "Gdańsk"]],
        ),
        (
            "semicolon, CRLF, BOM",
            "\u{feff}Pozycja;Cena\r\nPłytki;12,50 zł\r\n",
            &["Pozycja", "Cena"],
            &[&["Płytki", "12,50 zł"]],
        ),
        (
            "quotes and line breaks",
            "a,b\n\"x, \"\"y\"\"\",\"linia 1\nlinia 2\"\n",
            &["a", "b"],
            &[&["x, \"y\"", "linia 1\nlinia 2"]],
        ),
        (
            "ragged rows padded",
            "a,b,c\n1\n1,2,3,4\n",
            &["a", "b", "c", ""],
            &[&["1", "", "", ""], &["1", "2", "3", "4"]],
        ),
        (
            "formulas stay text",
            "a,b\n=1+2,=HYPERLINK(\"x\")\n",
            &["a", "b"],
            &[&["\\=1+2", "\\=HYPERLINK(\"x\")"]],
        ),
        (
            "blank records skipped",
            "a;b\n\n;;\n1;2\n",
            &["a", "b"],
            &[&["1", "2"]],
        ),
        ("only a header", "a,b\n", &["a", "b"], &[]),
        ("CR only", "a,b\r1,2\r", &["a", "b"], &[&["1", "2"]]),
        (
            "unclosed quote",
            "a,b\n\"x,y\n",
            &["a", "b"],
            &[&["x,y", ""]],
        ),
    ];
    for (name, csv, header, body) in rows {
        let t = table_from_csv(csv).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(t.model.header, s(header), "{name}");
        assert_eq!(t.model.rows, grid(body), "{name}");
        assert_eq!(t.model.aligns.len(), header.len(), "{name}");
        assert!(!t.truncated, "{name}");
        // Written as a table and read back: the same cells (pipes and line breaks escaped).
        let back = parse_table(&serialize_table(&t.model)).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(back.header, s(header), "{name}");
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
    for (name, csv) in [
        ("empty", ""),
        ("BOM only", "\u{feff}"),
        ("blank lines", "\n\r\n  \n"),
        ("separators only", ",,,\n , ,\n"),
        ("sep line only", "sep=;"),
    ] {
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
    assert_eq!(
        long_cell.model.rows[0][0].chars().count(),
        MAX_CSV_CELL_LENGTH
    ); // (BMP: units)
    assert!(long_cell.model.rows[0][0].ends_with('…'));
    // Far too large: not read at all.
    assert!(table_from_csv(&"a".repeat(MAX_CSV_TEXT_LENGTH + 1)).is_none());
}

#[test]
fn bounds_count_utf16_units() {
    // (Rust: a cell of emoji is cut in UTF-16 units and never inside a pair.)
    let t = table_from_csv(&format!("a\n{}", "😀".repeat(MAX_CSV_CELL_LENGTH))).unwrap();
    let cell = &t.model.rows[0][0];
    assert!(t.truncated && cell.ends_with('…'));
    // 9999 units kept: 4999 emoji (the 5000th would split), then "…".
    assert_eq!(cell.chars().count(), (MAX_CSV_CELL_LENGTH - 1) / 2 + 1);
}

#[test]
fn export_table() {
    let m = parse_table(
        "| Pozycja | Cena | Ilość | Razem |\n|---|--:|---|---|\n| Żółta farba | 12,50 zł | 2 | =[Cena]*[Ilość] |\n\
         | A \\| B | =nieznana_zmienna | | linia<br>druga |\n| =x | -5 | +48 600 | @kto |",
    )
    .unwrap();
    let eval = eval_default(&m);
    let csv = table_to_csv(&m, &eval, ',');
    let rows = parse_csv(&csv, ',');
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], s(&["Pozycja", "Cena", "Ilość", "Razem"]));
    assert_eq!(rows[1], s(&["Żółta farba", "12,50 zł", "2", "25 zł"]));
    assert_eq!(rows[2], s(&["A | B", "#ERR", "", "linia\ndruga"]));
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
    let csv = table_to_csv(&m, &eval_default(&m), ',');
    let back = table_from_csv(&csv).unwrap();
    assert_eq!(back.separator, ',');
    assert_eq!(back.model.header, m.header);
    assert_eq!(back.model.rows, m.rows);
}

#[test]
fn csv_helpers() {
    // (io/csv.h's functions these use.)
    assert_eq!(csv_field("a b", ','), "a b");
    assert_eq!(csv_field(" a", ','), "\" a\"");
    assert_eq!(csv_field("a,b", ','), "\"a,b\"");
    assert_eq!(csv_field("a;b", ','), "a;b");
    assert_eq!(csv_field("\"x\"", ','), "\"\"\"x\"\"\"");
    assert_eq!(csv_row(&["ą", "b,c", ""], ','), "ą,\"b,c\",");
    assert_eq!(csv_safe_text(""), "");
    assert_eq!(csv_safe_text("-5"), "-5");
    assert_eq!(csv_safe_text("+1e3"), "+1e3");
    assert_eq!(csv_safe_text("=1+1"), "'=1+1");
    assert_eq!(csv_safe_text("\tx"), "'\tx");
    assert_eq!(
        parse_csv("\u{feff}a,\"b\"\"c\"\r\n,\n", ','),
        grid(&[&["a", "b\"c"], &["", ""]])
    );
    assert_eq!(parse_csv("a\"b,c", ','), grid(&[&["a\"b", "c"]])); // a stray quote is text
    assert_eq!(parse_csv("", ','), Vec::<Vec<String>>::new());
}

// --- tst_io_tablecells --------------------------------------------------------------------------

fn sample() -> TableModel {
    parse_table(
        "| Pozycja | Ilość | Cena | Razem |\n\
         | :--- | ---: | ---: | ---: |\n\
         | Płytki | 2 | 38,5 | =[Ilość]*[Cena] |\n\
         | Żółć <br> druga | 4 | 45 | =[Ilość]*[Cena] |\n\
         | Wałek \\| duży | 1 | 12 | =[Ilość]*[Cena] |",
    )
    .unwrap()
}

fn evaluated(model: &TableModel) -> TableEval {
    evaluate_table(model, CalcLocale::Polish, &Scope::default())
}

fn cells(rows: &[i32], first: i32, last: i32) -> TableCells {
    TableCells {
        rows: rows.to_vec(),
        first_column: first,
        last_column: last,
    }
}

#[test]
fn tsv() {
    let rows: &[(&str, &[i32], i32, i32, &str)] = &[
        ("one cell is its text", &[0], 0, 0, "Płytki"),
        ("one formula cell is its result", &[0], 3, 3, "77"),
        ("a block", &[0, 2], 1, 2, "2\t38,5\n1\t12"),
        (
            "with the header",
            &[-1, 0],
            0,
            1,
            "Pozycja\tIlość\nPłytki\t2",
        ),
        ("a line break is quoted", &[1], 0, 1, "\"Żółć \n druga\"\t4"),
        ("a pipe is unescaped", &[2], 0, 0, "Wałek | duży"),
        ("rows out of range left out", &[0, 9], 0, 1, "Płytki\t2"),
        ("columns clamped", &[0], 2, 9, "38,5\t77"),
        ("no rows", &[], 0, 1, ""),
        ("a reversed range names nothing", &[0], 2, 1, ""),
    ];
    let model = sample();
    for (name, r, first, last, expected) in rows {
        assert_eq!(
            table_cells_to_tsv(&model, &evaluated(&model), &cells(r, *first, *last)),
            *expected,
            "{name}"
        );
    }
}

#[test]
fn tsv_quotes_tabs_and_quotes() {
    let mut model = sample();
    model.rows[0][0] = "a\tb \"c\"".to_owned();
    let tsv = table_cells_to_tsv(&model, &evaluated(&model), &cells(&[0], 0, 1));
    assert_eq!(tsv, "\"a\tb \"\"c\"\"\"\t2");
    // …and it reads back as the same cells.
    assert_eq!(parse_pasted_cells(&tsv).grid, grid(&[&["a\tb \"c\"", "2"]]));
}

#[test]
fn records_as_tsv() {
    // (A database view's cells copied: their plain text.)
    assert_eq!(records_to_tsv(&[s(&["Łąka"])]), "Łąka");
    assert_eq!(records_to_tsv(&[s(&["a\tb"])]), "a\tb"); // (one cell: as it is)
    assert_eq!(
        records_to_tsv(&[s(&["Dom", "100"]), s(&["Ogród", "zakupy \"tanie\""])]),
        "Dom\t100\nOgród\t\"zakupy \"\"tanie\"\"\""
    );
    assert_eq!(
        records_to_tsv(&[s(&["dwie\nlinie", "x"])]),
        "\"dwie\nlinie\"\tx"
    );
    assert_eq!(records_to_tsv(&[s(&["a"]), s(&["b"])]), "a\nb");
    assert_eq!(records_to_tsv::<String>(&[]), "");
}

#[test]
fn markdown() {
    let rows: &[(&str, &[i32], i32, i32, &str)] = &[
        (
            "a block names its columns",
            &[0, 2],
            1,
            3,
            "| Ilość | Cena | Razem |\n| ----: | ---: | ----: |\n|     2 | 38,5 |    77 |\n|     1 |   12 |    12 |",
        ),
        (
            "the header row adds nothing but itself",
            &[-1, 0],
            0,
            1,
            "| Pozycja | Ilość |\n| :------ | ----: |\n| Płytki  |     2 |",
        ),
        ("only the header", &[-1], 0, 0, "| Pozycja |\n| :------ |"),
        (
            "a pipe and a line break stay valid",
            &[1, 2],
            0,
            0,
            "| Pozycja         |\n| :-------------- |\n| Żółć <br> druga |\n| Wałek \\| duży   |",
        ),
        ("nothing", &[], 0, 0, ""),
    ];
    let model = sample();
    for (name, r, first, last, expected) in rows {
        let out = table_cells_to_markdown(&model, &evaluated(&model), &cells(r, *first, *last));
        assert_eq!(out, *expected, "{name}");
        if !out.is_empty() {
            assert!(parse_table(&out).is_some(), "{name}");
        }
    }
}

#[test]
fn parse() {
    let rows: &[(&str, &str, &[&[&str]])] = &[
        ("one value", "  Żółć  ", &[&["Żółć"]]),
        (
            "a single formula stays a formula",
            "=sum(above)",
            &[&["=sum(above)"]],
        ),
        ("empty", "", &[]),
        ("TSV, LF", "a\tb\nżó\tłć\n", &[&["a", "b"], &["żó", "łć"]]),
        (
            "TSV, CRLF, a BOM",
            "\u{feff}a\tb\r\nc\td\r\n",
            &[&["a", "b"], &["c", "d"]],
        ),
        (
            "TSV with empty cells",
            "a\t\tc\n\t\t\n",
            &[&["a", "", "c"], &["", "", ""]],
        ),
        (
            "TSV quoted line break",
            "\"linia 1\nlinia 2\"\tb\n",
            &[&["linia 1\nlinia 2", "b"]],
        ),
        (
            "TSV formulas stay text",
            "=1+2\t=HYPERLINK(\"x\")\n",
            &[&["\\=1+2", "\\=HYPERLINK(\"x\")"]],
        ),
        ("CSV with commas", "a,b\nc,d\n", &[&["a", "b"], &["c", "d"]]),
        (
            "CSV with semicolons and decimal commas",
            "Płytki;12,50\nWałek;3,00\n",
            &[&["Płytki", "12,50"], &["Wałek", "3,00"]],
        ),
        (
            "lines are rows of one column",
            "jeden\ndwa\ntrzy",
            &[&["jeden"], &["dwa"], &["trzy"]],
        ),
        (
            "a Markdown table, its delimiter row left out",
            "| Imię | Miasto |\n| --- | :-: |\n| Żaneta | Łódź |\n| Ćwiek | Gdańsk \\| port |\n",
            &[
                &["Imię", "Miasto"],
                &["Żaneta", "Łódź"],
                &["Ćwiek", "Gdańsk | port"],
            ],
        ),
        (
            "a pipe in prose is no table",
            "a | b\nc | d",
            &[&["a | b"], &["c | d"]],
        ),
        (
            "unclosed quote is read leniently",
            "a\t\"b\nc\td\n",
            &[&["a", "b\nc\td"]],
        ),
    ];
    for (name, text, expected) in rows {
        let c = parse_pasted_cells(text);
        assert_eq!(c.grid, grid(expected), "{name}");
        assert!(!c.truncated, "{name}");
    }
}

#[test]
fn parse_bounds() {
    let c = parse_pasted_cells(&"x\ty\n".repeat(MAX_CSV_ROWS + 50));
    assert_eq!(c.grid.len(), MAX_CSV_ROWS + 1);
    assert!(c.truncated);

    let c = parse_pasted_cells(&vec!["c"; MAX_CSV_COLUMNS + 5].join("\t"));
    assert_eq!(c.grid[0].len(), MAX_CSV_COLUMNS);
    assert!(c.truncated);

    let c = parse_pasted_cells(&format!("{}\tb", "ż".repeat(MAX_CSV_CELL_LENGTH + 20)));
    assert_eq!(c.grid[0][0].chars().count(), MAX_CSV_CELL_LENGTH);
    assert!(c.grid[0][0].ends_with('…'));
    assert!(c.truncated);

    assert!(
        parse_pasted_cells(&"a".repeat(MAX_CSV_TEXT_LENGTH + 1))
            .grid
            .is_empty()
    );
}

#[test]
fn paste() {
    type Row<'a> = (
        &'a str,
        &'a [i32],
        i32,
        i32,
        i32,
        &'a [&'a [&'a str]],
        usize,
        usize,
        usize,
        &'a str,
    );
    let all: &[i32] = &[-1, 0, 1, 2];
    let rows: &[Row<'_>] = &[
        (
            "a block inside",
            &[0, 1, 2],
            1,
            1,
            1,
            &[&["7", "8"], &["9", "10"]],
            4,
            0,
            0,
            "Pozycja\tIlość\tCena\tRazem\nPłytki\t7\t8\t56\n\"Żółć \n druga\"\t9\t10\t90\nWałek | duży\t1\t12\t12",
        ),
        (
            "from a body cell down, the rest appended",
            &[1, 2],
            0,
            1,
            1,
            &[&["a"], &["b"], &["c"], &["ć"]],
            4,
            2,
            0,
            "Pozycja\tIlość\tCena\tRazem\nPłytki\t2\t38,5\t77\na\t4\t45\t180\nb\t1\t12\t12\nc\t\t\t\nć\t\t\t",
        ),
        (
            "columns past the last are left out",
            &[0, 1],
            2,
            1,
            1,
            &[&["x", "y", "z"]],
            2,
            0,
            1,
            "Pozycja\tIlość\tCena\tRazem\nPłytki\t2\tx\ty\n\"Żółć \n druga\"\t4\t45\t180\nWałek | duży\t1\t12\t12",
        ),
        (
            "one value fills the selection",
            &[0, 1, 2],
            1,
            2,
            2,
            &[&["0"]],
            4,
            0,
            0,
            "Pozycja\tIlość\tCena\tRazem\nPłytki\t0\t0\t0\n\"Żółć \n druga\"\t0\t0\t0\nWałek | duży\t1\t12\t12",
        ),
        (
            "a grid over a bigger selection is placed once",
            &[0, 1, 2],
            0,
            3,
            1,
            &[&["a"], &["b"]],
            2,
            0,
            0,
            "Pozycja\tIlość\tCena\tRazem\na\t2\t38,5\t77\nb\t4\t45\t180\nWałek | duży\t1\t12\t12",
        ),
        (
            "the header row can be pasted over",
            all,
            0,
            1,
            1,
            &[&["Nazwa", "Szt."], &["Fuga", "5"]],
            4,
            0,
            0,
            "Nazwa\tSzt.\tCena\tRazem\nFuga\t5\t38,5\t#ERR\n\"Żółć \n druga\"\t4\t45\t#ERR\nWałek | duży\t1\t12\t#ERR",
        ),
        (
            "the same text changes nothing",
            all,
            0,
            1,
            1,
            &[&["Pozycja", "Ilość"]],
            0,
            0,
            0,
            "Pozycja\tIlość\tCena\tRazem\nPłytki\t2\t38,5\t77\n\"Żółć \n druga\"\t4\t45\t180\nWałek | duży\t1\t12\t12",
        ),
    ];
    for (name, r, column, sel_rows, sel_columns, g, changed, added, cut, after) in rows {
        let mut model = sample();
        let target = PasteTarget {
            rows: r.to_vec(),
            column: *column,
            selected_rows: *sel_rows,
            selected_columns: *sel_columns,
        };
        let res = paste_table_cells(&mut model, &target, &grid(g));
        assert_eq!(res.cells, *changed, "{name}");
        assert_eq!(res.rows_added, *added, "{name}");
        assert_eq!(res.columns_cut, *cut, "{name}");
        assert_eq!(res.changed(), *changed > 0 || *added > 0, "{name}");
        // The table's text (formulas as results) from the header down, whatever it grew to.
        let every: Vec<i32> = std::iter::once(-1)
            .chain(0..model.rows.len() as i32)
            .collect();
        let tsv = table_cells_to_tsv(
            &model,
            &evaluated(&model),
            &cells(&every, 0, model.header.len() as i32 - 1),
        );
        assert_eq!(tsv, *after, "{name}");
    }
}

#[test]
fn paste_refusals() {
    let mut model = sample();
    let before = model.clone();
    let target = |rows: &[i32], column| PasteTarget {
        rows: rows.to_vec(),
        column,
        selected_rows: 1,
        selected_columns: 1,
    };
    assert!(!paste_table_cells(&mut model, &target(&[0], 9), &grid(&[&["x"]])).changed()); // no such column
    assert!(!paste_table_cells(&mut model, &target(&[], 0), &grid(&[&["x"]])).changed()); // no row
    assert!(!paste_table_cells(&mut model, &target(&[0], 0), &[]).changed()); // nothing
    assert!(!paste_table_cells(&mut model, &target(&[0], 0), &[vec![]]).changed()); // an empty record
    assert!(!paste_table_cells(&mut model, &target(&[77], 0), &grid(&[&["x"]])).changed()); // a row that is gone
    assert!(!paste_table_cells(&mut model, &target(&[0], -1), &grid(&[&["x"]])).changed()); // (a negative column)
    assert_eq!(model, before);
}

#[test]
fn paste_growth_is_bounded() {
    let mut model = sample();
    let g: Vec<Vec<String>> = (0..MAX_CSV_ROWS + 100).map(|_| s(&["x"])).collect();
    let target = PasteTarget {
        rows: vec![2],
        column: 0,
        selected_rows: 1,
        selected_columns: 1,
    };
    let r = paste_table_cells(&mut model, &target, &g);
    assert_eq!(r.rows_added, MAX_CSV_ROWS);
    assert_eq!(model.rows.len(), 3 + MAX_CSV_ROWS);
}

#[test]
fn paste_short_rows() {
    let mut model = sample();
    model.rows[0] = s(&["Płytki"]);
    let target = PasteTarget {
        rows: vec![0],
        column: 2,
        selected_rows: 1,
        selected_columns: 1,
    };
    assert!(paste_table_cells(&mut model, &target, &grid(&[&["5"]])).changed());
    assert_eq!(model.rows[0][2], "5");
}

#[test]
fn paste_is_written_as_a_table() {
    // The text of the page: what serializeTable writes, a line break as <br>, a pipe escaped.
    let mut model = sample();
    let pasted = parse_pasted_cells("Żółw | wielki\t\"a\nb\"\n");
    let target = PasteTarget {
        rows: vec![0],
        column: 0,
        selected_rows: 1,
        selected_columns: 1,
    };
    assert_eq!(
        paste_table_cells(&mut model, &target, &pasted.grid).cells,
        2
    );
    let text = serialize_table(&model);
    assert!(text.contains("Żółw \\| wielki"));
    assert!(text.contains("a<br>b"));
    assert_eq!(parse_table(&text).unwrap().rows[0][0], "Żółw | wielki");
}

#[test]
fn clear() {
    let rows: &[(&str, &[i32], i32, i32, usize)] = &[
        ("a block", &[0, 1], 1, 2, 4),
        ("empty cells are not counted", &[0], 0, 3, 4),
        ("with the header", &[-1], 0, 3, 4),
        ("out of range", &[9], 0, 1, 0),
        ("a reversed range", &[0], 3, 1, 0),
    ];
    for (name, r, first, last, cleared) in rows {
        let mut model = sample();
        assert_eq!(
            clear_table_cells(&mut model, &cells(r, *first, *last)),
            *cleared,
            "{name}"
        );
        assert_eq!(
            clear_table_cells(&mut model, &cells(r, *first, *last)),
            0,
            "{name}"
        ); // twice: nothing left
        if *cleared > 0 {
            assert!(parse_table(&serialize_table(&model)).is_some(), "{name}");
        }
    }
}

// --- Properties ---------------------------------------------------------------------------------

fn cell_text() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[a-zA-Ząćęłńóśźż0-9 ,;\"|=😀\t\n-]{0,12}",
        Just("Żółć <br> gęś".to_owned()),
        Just("a \\| b".to_owned()),
        Just("=1+2".to_owned()),
    ]
}

proptest! {
    /// CSV out and back in: the same cells (trimmed, formulas escaped as text, `<br>` a line
    /// break, a leading `=` / `+` / `-` / `@` neutralised by an apostrophe).
    #[test]
    fn csv_round_trip_keeps_plain_cells(header in prop::collection::vec("[A-Za-ząćęłńóśźż]{1,6}", 1..5),
                                        body in prop::collection::vec(prop::collection::vec("[a-zA-Ząćęłńóśźż0-9 ,;\"😀]{0,10}", 5), 0..6)) {
        let columns = header.len();
        let rows: Vec<Vec<String>> = body.into_iter().map(|mut r| { r.truncate(columns); r.resize(columns, String::new()); r }).collect();
        let model = TableModel { aligns: vec![brulion_calc::TableAlign::None; columns], header, rows };
        let csv = table_to_csv(&model, &evaluated(&model), ',');
        let back = table_from_csv(&csv).unwrap();
        prop_assert_eq!(back.model.header, model.header.iter().map(|h| h.trim().to_owned()).collect::<Vec<_>>());
        let blank = |r: &Vec<String>| r.iter().all(|c| c.trim().is_empty());
        let expected: Vec<Vec<String>> = model.rows.iter().filter(|r| !blank(r))
            .map(|r| r.iter().map(|c| c.trim().to_owned()).collect()).collect();
        prop_assert_eq!(back.model.rows, expected);
    }

    /// Any paste into a table, then a clear of any rectangle: the model still writes a table that
    /// reads back as the same cells.
    #[test]
    fn paste_and_clear_keep_a_table(text in prop::collection::vec(cell_text(), 0..8),
                                    column in -1i32..6, first in -1i32..5, last in -1i32..5,
                                    rows in prop::collection::vec(-2i32..6, 0..5),
                                    sel_rows in 0i32..4, sel_columns in 0i32..4) {
        let mut model = sample();
        let pasted = parse_pasted_cells(&text.join("\t"));
        let target = PasteTarget { rows: rows.clone(), column, selected_rows: sel_rows, selected_columns: sel_columns };
        paste_table_cells(&mut model, &target, &pasted.grid);
        clear_table_cells(&mut model, &cells(&rows, first, last));
        let written = serialize_table(&model);
        let back = parse_table(&written).unwrap();
        prop_assert_eq!(back.header.len(), model.header.len());
        prop_assert_eq!(back.rows.len(), model.rows.len());
        let _ = table_cells_to_tsv(&model, &evaluated(&model), &cells(&rows, first, last));
        let _ = table_cells_to_markdown(&model, &evaluated(&model), &cells(&rows, first, last));
    }
}
