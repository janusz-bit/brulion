//! A rectangle of a table's cells (`tst_io_tablecells.cpp`): copied as TSV and as Markdown,
//! pasted from TSV, CSV, Markdown and lines, cleared — Polish text, formulas as results, quoting,
//! line breaks, bounds and malformed input.

mod common;

use brulion_calc::{
    CalcLocale, Scope, TableEval, TableModel, evaluate_table, parse_table, serialize_table,
};
use brulion_io::{
    MAX_CSV_CELL_LENGTH, MAX_CSV_COLUMNS, MAX_CSV_ROWS, MAX_CSV_TEXT_LENGTH, PasteTarget,
    TableCells, clear_table_cells, parse_pasted_cells, paste_table_cells, records_to_tsv,
    table_cells_to_markdown, table_cells_to_tsv,
};
use common::strings;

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

fn grid(items: &[&[&str]]) -> Vec<Vec<String>> {
    items.iter().map(|r| strings(r)).collect()
}

#[test]
fn tsv() {
    let rows: Vec<(&str, Vec<i32>, i32, i32, &str)> = vec![
        ("one cell is its text", vec![0], 0, 0, "Płytki"),
        ("one formula cell is its result", vec![0], 3, 3, "77"),
        ("a block", vec![0, 2], 1, 2, "2\t38,5\n1\t12"),
        (
            "with the header",
            vec![-1, 0],
            0,
            1,
            "Pozycja\tIlość\nPłytki\t2",
        ),
        (
            "a line break is quoted",
            vec![1],
            0,
            1,
            "\"Żółć \n druga\"\t4",
        ),
        ("a pipe is unescaped", vec![2], 0, 0, "Wałek | duży"),
        ("rows out of range left out", vec![0, 9], 0, 1, "Płytki\t2"),
        ("columns clamped", vec![0], 2, 9, "38,5\t77"),
        ("no rows", vec![], 0, 1, ""),
        ("a reversed range names nothing", vec![0], 2, 1, ""),
    ];
    for (name, r, first, last, tsv) in rows {
        let model = sample();
        assert_eq!(
            table_cells_to_tsv(&model, &evaluated(&model), &cells(&r, first, last)),
            tsv,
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
    assert_eq!(records_to_tsv(&grid(&[&["Łąka"]])), "Łąka");
    assert_eq!(records_to_tsv(&grid(&[&["a\tb"]])), "a\tb"); // (one cell: as it is)
    assert_eq!(
        records_to_tsv(&grid(&[&["Dom", "100"], &["Ogród", "zakupy \"tanie\""]])),
        "Dom\t100\nOgród\t\"zakupy \"\"tanie\"\"\""
    );
    assert_eq!(
        records_to_tsv(&grid(&[&["dwie\nlinie", "x"]])),
        "\"dwie\nlinie\"\tx"
    );
    assert_eq!(records_to_tsv(&grid(&[&["a"], &["b"]])), "a\nb");
    assert_eq!(records_to_tsv::<String>(&[]), "");
}

#[test]
fn markdown() {
    let rows: Vec<(&str, Vec<i32>, i32, i32, &str)> = vec![
        (
            "a block names its columns",
            vec![0, 2],
            1,
            3,
            "| Ilość | Cena | Razem |\n| ----: | ---: | ----: |\n|     2 | 38,5 |    77 |\n|     1 |   12 |    12 |",
        ),
        (
            "the header row adds nothing but itself",
            vec![-1, 0],
            0,
            1,
            "| Pozycja | Ilość |\n| :------ | ----: |\n| Płytki  |     2 |",
        ),
        (
            "only the header",
            vec![-1],
            0,
            0,
            "| Pozycja |\n| :------ |",
        ),
        (
            "a pipe and a line break stay valid",
            vec![1, 2],
            0,
            0,
            "| Pozycja         |\n| :-------------- |\n| Żółć <br> druga |\n| Wałek \\| duży   |",
        ),
        ("nothing", vec![], 0, 0, ""),
    ];
    for (name, r, first, last, markdown) in rows {
        let model = sample();
        let out = table_cells_to_markdown(&model, &evaluated(&model), &cells(&r, first, last));
        assert_eq!(out, markdown, "{name}");
        if !out.is_empty() {
            assert!(parse_table(&out).is_some(), "{name}");
        }
    }
}

#[test]
fn parse() {
    let rows: Vec<(&str, &str, Vec<Vec<String>>)> = vec![
        ("one value", "  Żółć  ", grid(&[&["Żółć"]])),
        (
            "a single formula stays a formula",
            "=sum(above)",
            grid(&[&["=sum(above)"]]),
        ),
        ("empty", "", Vec::new()),
        (
            "TSV, LF",
            "a\tb\nżó\tłć\n",
            grid(&[&["a", "b"], &["żó", "łć"]]),
        ),
        (
            "TSV, CRLF, a BOM",
            "\u{FEFF}a\tb\r\nc\td\r\n",
            grid(&[&["a", "b"], &["c", "d"]]),
        ),
        (
            "TSV with empty cells",
            "a\t\tc\n\t\t\n",
            grid(&[&["a", "", "c"], &["", "", ""]]),
        ),
        (
            "TSV quoted line break",
            "\"linia 1\nlinia 2\"\tb\n",
            grid(&[&["linia 1\nlinia 2", "b"]]),
        ),
        (
            "TSV formulas stay text",
            "=1+2\t=HYPERLINK(\"x\")\n",
            grid(&[&["\\=1+2", "\\=HYPERLINK(\"x\")"]]),
        ),
        (
            "CSV with commas",
            "a,b\nc,d\n",
            grid(&[&["a", "b"], &["c", "d"]]),
        ),
        (
            "CSV with semicolons and decimal commas",
            "Płytki;12,50\nWałek;3,00\n",
            grid(&[&["Płytki", "12,50"], &["Wałek", "3,00"]]),
        ),
        (
            "lines are rows of one column",
            "jeden\ndwa\ntrzy",
            grid(&[&["jeden"], &["dwa"], &["trzy"]]),
        ),
        (
            "a Markdown table, its delimiter row left out",
            "| Imię | Miasto |\n| --- | :-: |\n| Żaneta | Łódź |\n| Ćwiek | Gdańsk \\| port |\n",
            grid(&[
                &["Imię", "Miasto"],
                &["Żaneta", "Łódź"],
                &["Ćwiek", "Gdańsk | port"],
            ]),
        ),
        (
            "a pipe in prose is no table",
            "a | b\nc | d",
            grid(&[&["a | b"], &["c | d"]]),
        ),
        (
            "unclosed quote is read leniently",
            "a\t\"b\nc\td\n",
            grid(&[&["a", "b\nc\td"]]),
        ),
    ];
    for (name, text, expected) in rows {
        let pasted = parse_pasted_cells(text);
        assert_eq!(pasted.grid, expected, "{name}");
        assert!(!pasted.truncated, "{name}");
    }
}

#[test]
fn parse_bounds() {
    let rows = "x\ty\n".repeat(MAX_CSV_ROWS + 50);
    let mut pasted = parse_pasted_cells(&rows);
    assert_eq!(pasted.grid.len(), MAX_CSV_ROWS + 1);
    assert!(pasted.truncated);

    let wide = vec!["c"; MAX_CSV_COLUMNS + 5].join("\t");
    pasted = parse_pasted_cells(&wide);
    assert_eq!(pasted.grid[0].len(), MAX_CSV_COLUMNS);
    assert!(pasted.truncated);

    pasted = parse_pasted_cells(&format!("{}\tb", "ż".repeat(MAX_CSV_CELL_LENGTH + 20)));
    assert_eq!(pasted.grid[0][0].chars().count(), MAX_CSV_CELL_LENGTH);
    assert!(pasted.grid[0][0].ends_with('…'));
    assert!(pasted.truncated);

    assert!(
        parse_pasted_cells(&"a".repeat(MAX_CSV_TEXT_LENGTH + 1))
            .grid
            .is_empty()
    );
}

struct PasteRow {
    name: &'static str,
    rows: Vec<i32>,
    column: i32,
    selected_rows: i32,
    selected_columns: i32,
    grid: Vec<Vec<String>>,
    cells_changed: i32,
    rows_added: i32,
    columns_cut: i32,
    after: &'static str, // the table's TSV after the paste, from the header down
}

#[test]
fn paste() {
    let all = vec![-1, 0, 1, 2];
    let rows = vec![
        PasteRow {
            name: "a block inside",
            rows: vec![0, 1, 2],
            column: 1,
            selected_rows: 1,
            selected_columns: 1,
            grid: grid(&[&["7", "8"], &["9", "10"]]),
            cells_changed: 4,
            rows_added: 0,
            columns_cut: 0,
            after: "Pozycja\tIlość\tCena\tRazem\nPłytki\t7\t8\t56\n\"Żółć \n druga\"\t9\t10\t90\nWałek | duży\t1\t12\t12",
        },
        PasteRow {
            name: "from a body cell down, the rest appended",
            rows: vec![1, 2],
            column: 0,
            selected_rows: 1,
            selected_columns: 1,
            grid: grid(&[&["a"], &["b"], &["c"], &["ć"]]),
            cells_changed: 4,
            rows_added: 2,
            columns_cut: 0,
            after: "Pozycja\tIlość\tCena\tRazem\nPłytki\t2\t38,5\t77\na\t4\t45\t180\nb\t1\t12\t12\nc\t\t\t\nć\t\t\t",
        },
        PasteRow {
            name: "columns past the last are left out",
            rows: vec![0, 1],
            column: 2,
            selected_rows: 1,
            selected_columns: 1,
            grid: grid(&[&["x", "y", "z"]]),
            cells_changed: 2,
            rows_added: 0,
            columns_cut: 1,
            after: "Pozycja\tIlość\tCena\tRazem\nPłytki\t2\tx\ty\n\"Żółć \n druga\"\t4\t45\t180\nWałek | duży\t1\t12\t12",
        },
        PasteRow {
            name: "one value fills the selection",
            rows: vec![0, 1, 2],
            column: 1,
            selected_rows: 2,
            selected_columns: 2,
            grid: grid(&[&["0"]]),
            cells_changed: 4,
            rows_added: 0,
            columns_cut: 0,
            after: "Pozycja\tIlość\tCena\tRazem\nPłytki\t0\t0\t0\n\"Żółć \n druga\"\t0\t0\t0\nWałek | duży\t1\t12\t12",
        },
        PasteRow {
            name: "a grid over a bigger selection is placed once",
            rows: vec![0, 1, 2],
            column: 0,
            selected_rows: 3,
            selected_columns: 1,
            grid: grid(&[&["a"], &["b"]]),
            cells_changed: 2,
            rows_added: 0,
            columns_cut: 0,
            after: "Pozycja\tIlość\tCena\tRazem\na\t2\t38,5\t77\nb\t4\t45\t180\nWałek | duży\t1\t12\t12",
        },
        PasteRow {
            name: "the header row can be pasted over",
            rows: all.clone(),
            column: 0,
            selected_rows: 1,
            selected_columns: 1,
            grid: grid(&[&["Nazwa", "Szt."], &["Fuga", "5"]]),
            cells_changed: 4,
            rows_added: 0,
            columns_cut: 0,
            // [Ilość] is gone
            after: "Nazwa\tSzt.\tCena\tRazem\nFuga\t5\t38,5\t#ERR\n\"Żółć \n druga\"\t4\t45\t#ERR\nWałek | duży\t1\t12\t#ERR",
        },
        PasteRow {
            name: "the same text changes nothing",
            rows: all,
            column: 0,
            selected_rows: 1,
            selected_columns: 1,
            grid: grid(&[&["Pozycja", "Ilość"]]),
            cells_changed: 0,
            rows_added: 0,
            columns_cut: 0,
            after: "Pozycja\tIlość\tCena\tRazem\nPłytki\t2\t38,5\t77\n\"Żółć \n druga\"\t4\t45\t180\nWałek | duży\t1\t12\t12",
        },
    ];
    for row in rows {
        let mut model = sample();
        let target = PasteTarget {
            rows: row.rows.clone(),
            column: row.column,
            selected_rows: row.selected_rows,
            selected_columns: row.selected_columns,
        };
        let r = paste_table_cells(&mut model, &target, &row.grid);
        assert_eq!(r.cells, row.cells_changed, "{}", row.name);
        assert_eq!(r.rows_added, row.rows_added, "{}", row.name);
        assert_eq!(r.columns_cut, row.columns_cut, "{}", row.name);
        assert_eq!(
            r.changed(),
            row.cells_changed > 0 || row.rows_added > 0,
            "{}",
            row.name
        );
        // The table's text (formulas as results) from the header down, whatever it grew to.
        let mut every = vec![-1];
        every.extend(0..model.rows.len() as i32);
        let last = model.header.len() as i32 - 1;
        assert_eq!(
            table_cells_to_tsv(&model, &evaluated(&model), &cells(&every, 0, last)),
            row.after,
            "{}",
            row.name
        );
    }
}

fn target(rows: &[i32], column: i32) -> PasteTarget {
    PasteTarget {
        rows: rows.to_vec(),
        column,
        selected_rows: 1,
        selected_columns: 1,
    }
}

#[test]
fn paste_refusals() {
    let mut model = sample();
    let before = model.clone();
    let x = grid(&[&["x"]]);
    assert!(!paste_table_cells(&mut model, &target(&[0], 9), &x).changed()); // no such column
    assert!(!paste_table_cells(&mut model, &target(&[], 0), &x).changed()); // no row
    assert!(!paste_table_cells(&mut model, &target(&[0], 0), &[]).changed()); // nothing
    assert!(!paste_table_cells(&mut model, &target(&[0], 0), &[Vec::new()]).changed()); // an empty record
    assert!(!paste_table_cells(&mut model, &target(&[77], 0), &x).changed()); // a row that is gone
    assert_eq!(model, before);
}

#[test]
fn paste_growth_is_bounded() {
    let mut model = sample();
    let grid: Vec<Vec<String>> = (0..MAX_CSV_ROWS + 100)
        .map(|_| vec!["x".to_owned()])
        .collect();
    let r = paste_table_cells(&mut model, &target(&[2], 0), &grid);
    assert_eq!(r.rows_added as usize, MAX_CSV_ROWS);
    assert_eq!(model.rows.len(), 3 + MAX_CSV_ROWS);
}

#[test]
fn paste_short_rows() {
    let mut model = sample();
    model.rows[0] = strings(&["Płytki"]);
    assert!(paste_table_cells(&mut model, &target(&[0], 2), &grid(&[&["5"]])).changed());
    assert_eq!(model.rows[0].get(2).map(String::as_str), Some("5"));
}

#[test]
fn paste_is_written_as_a_table() {
    // The text of the page: what serialize_table writes, a line break as <br>, a pipe escaped.
    let mut model = sample();
    let pasted = parse_pasted_cells("Żółw | wielki\t\"a\nb\"\n");
    assert_eq!(
        paste_table_cells(&mut model, &target(&[0], 0), &pasted.grid).cells,
        2
    );
    let text = serialize_table(&model);
    assert!(text.contains("Żółw \\| wielki"));
    assert!(text.contains("a<br>b"));
    assert_eq!(parse_table(&text).unwrap().rows[0][0], "Żółw | wielki");
}

#[test]
fn clear() {
    let rows: Vec<(&str, Vec<i32>, i32, i32, i32)> = vec![
        ("a block", vec![0, 1], 1, 2, 4),
        ("empty cells are not counted", vec![0], 0, 3, 4),
        ("with the header", vec![-1], 0, 3, 4),
        ("out of range", vec![9], 0, 1, 0),
        ("a reversed range", vec![0], 3, 1, 0),
    ];
    for (name, r, first, last, cleared) in rows {
        let mut model = sample();
        assert_eq!(
            clear_table_cells(&mut model, &cells(&r, first, last)),
            cleared,
            "{name}"
        );
        assert_eq!(
            clear_table_cells(&mut model, &cells(&r, first, last)),
            0,
            "{name}"
        ); // twice: nothing left
        if cleared > 0 {
            assert!(parse_table(&serialize_table(&model)).is_some(), "{name}");
        }
    }
}
