//! GFM tables: parsing, serialisation, locating, row and column edits
//! (`tests/core/calc/tst_calc_table.cpp`).

mod common;

use brulion_calc::{
    ERROR_MARKER, Scope, TableAlign, TableEval, TableModel, TableSpan, Value, cell_name,
    column_index, column_name, display_width, evaluate_table, find_tables, insert_table_column,
    insert_table_row, move_table_column, move_table_row, parse_delimiter_row, parse_table,
    remove_table_column, remove_table_row, replace_table, serialize_table, split_table_row,
};
use common::{EN, PL, sl};

const N: TableAlign = TableAlign::None;
const L: TableAlign = TableAlign::Left;
const C: TableAlign = TableAlign::Center;
const R: TableAlign = TableAlign::Right;

fn slice<'a>(content: &'a str, t: &TableSpan) -> &'a str {
    &content[t.from..t.to]
}

fn parse(markdown: &str) -> TableModel {
    parse_table(markdown).expect("a table")
}

fn rows(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter().map(|r| sl(r)).collect()
}

fn model(header: &[&str], aligns: &[TableAlign], body: &[&[&str]]) -> TableModel {
    TableModel {
        header: sl(header),
        aligns: aligns.to_vec(),
        rows: rows(body),
    }
}

fn shop() -> TableModel {
    model(
        &["Pozycja", "Cena", "Ilość"],
        &[L, R, C],
        &[
            &["Płytki", "89", "2"],
            &["Żółta farba", "40", "1"],
            &["Wałek", "12,50", "3"],
        ],
    )
}

fn line_ranges(tables: &[TableSpan]) -> Vec<(usize, usize)> {
    tables.iter().map(|t| (t.start_line, t.end_line)).collect()
}

fn eval(m: &TableModel) -> TableEval {
    evaluate_table(m, PL, &Scope::default())
}

#[test]
fn split_row() {
    let rows: &[(&str, &str, &[&str])] = &[
        ("pipes", "| a | b |", &["a", "b"]),
        ("no outer pipes", "a | b", &["a", "b"]),
        ("no spaces", "|a|b", &["a", "b"]),
        ("escaped pipe", "| a \\| b | c |", &["a | b", "c"]),
        ("empty cell", "||  x |", &["", "x"]),
        ("polish", "| zażółć | gęślą |", &["zażółć", "gęślą"]),
        ("indented", "  | indented |  ", &["indented"]),
        // A `|` directly after a `\` is escaped, whatever precedes that backslash (markdown-it's rule).
        (
            "escaped backslash then pipe",
            "| \\\\| | b |",
            &["\\|", "b"],
        ),
        (
            "backslash at the end of a cell",
            "| a\\ | b |",
            &["a\\", "b"],
        ),
        ("double backslash", "| \\\\ | b |", &["\\\\", "b"]),
        (
            "three backslashes then pipe",
            "| a \\\\\\| b | c |",
            &["a \\\\| b", "c"],
        ),
        (
            "escaped pipe, polish",
            "| zażółć \\| gęślą | ż |",
            &["zażółć | gęślą", "ż"],
        ),
    ];
    for (name, line, cells) in rows {
        assert_eq!(split_table_row(line), sl(cells), "{name}");
    }
}

#[test]
fn delimiter_row() {
    // Expected alignments as letters: N(one), L(eft), C(enter), R(ight); "-" = not a delimiter row.
    let rows = [
        ("plain", "|---|---|", "NN"),
        ("aligned", "| :-- | --: | :-: | - |", "LRCN"),
        ("no outer pipes", "---|---", "NN"),
        ("single", ":---", "L"),
        ("one dash", "| - |", "N"),
        ("list item", "- foo", "-"),
        ("list with pipe", "- | -", "-"),
        ("letter", "|---|x|", "-"),
        ("empty middle", "| --- | | --- |", "-"),
        ("empty", "", "-"),
        ("pipe", "|", "-"),
        ("dash", "-", "-"),
        ("colons only", "|:|", "-"),
    ];
    for (name, line, aligns) in rows {
        let actual = match parse_delimiter_row(line) {
            None => "-".to_string(),
            Some(parsed) => parsed
                .iter()
                .map(|a| match a {
                    TableAlign::Left => 'L',
                    TableAlign::Center => 'C',
                    TableAlign::Right => 'R',
                    TableAlign::None => 'N',
                })
                .collect(),
        };
        assert_eq!(actual, aligns, "{name}");
    }
}

#[test]
fn parse_table_cells() {
    let t = parse(
        "| Produkt | Cena | Ilość |\n|:--|--:|:-:|\n| Jabłka | 3,50 zł | 4 |\n| Gruszki | 5 zł | 2 |",
    );
    assert_eq!(t.header, ["Produkt", "Cena", "Ilość"]);
    assert_eq!(t.aligns, [L, R, C]);
    assert_eq!(
        t.rows,
        rows(&[&["Jabłka", "3,50 zł", "4"], &["Gruszki", "5 zł", "2"]])
    );
}

#[test]
fn ragged_rows() {
    let t = parse("a | b | c\n--|--|--\n1\n1 | 2 | 3 | 4");
    assert_eq!(t.rows, rows(&[&["1", "", ""], &["1", "2", "3"]]));
}

#[test]
fn escaped_pipes_and_empty_cells() {
    assert_eq!(
        parse("| x | y |\n|---|---|\n| a \\| b | |").rows,
        rows(&[&["a | b", ""]])
    );
}

#[test]
fn table_without_body() {
    let t = parse("\n\n| a |\r\n| --- |\r\n");
    assert_eq!(t.header, ["a"]);
    assert_eq!(t.aligns, [N]);
    assert!(t.rows.is_empty());
}

#[test]
fn stops_at_blank_line() {
    assert_eq!(parse("| a |\n|---|\n| 1 |\n\n| 2 |").rows, rows(&[&["1"]]));
}

// Rows are padded to the header, so a table holds only as many body cells as its lines have
// characters, or 65 536 when that is more: a 23 KB note of `|` lines once made 4 million cells.
#[test]
fn size_limit() {
    let table = |header: &str, delimiter: &str, row: &str, count: usize, indent: &str| {
        format!(
            "{header}\n{indent}{delimiter}{}\n\npo tabeli",
            format!("\n{indent}{row}").repeat(count)
        )
    };
    let wide = "|".repeat(2001); // 2000 empty header cells
    let wide_delimiter = format!("|{}", "-|".repeat(2000));
    let twenty = format!("|{}", " Kolumna |".repeat(20));
    let twenty_delimiter = format!("|{}", "---|".repeat(20));
    let cases = [
        // 2000 × 32 = 64 000 cells, a 33rd row would make 66 000.
        (
            "2000 columns, empty rows",
            table(&wide, &wide_delimiter, "|", 40, ""),
            32,
        ),
        (
            "Logseq list item",
            table(&format!("- {wide}"), &wide_delimiter, "|", 40, "  "),
            32,
        ),
        (
            "20 columns, one cell a row",
            table(&twenty, &twenty_delimiter, "| łódź |", 4000, ""),
            3276,
        ),
        (
            "within the allowance",
            table(&twenty, &twenty_delimiter, "| łódź |", 3000, ""),
            3000,
        ),
        // 90 000 cells, each of them written: as many as the rows need.
        (
            "written out in full",
            table(
                &format!("|{}", " Zażółć |".repeat(300)),
                &format!("|{}", "---|".repeat(300)),
                &format!("|{}", " ż |".repeat(300)),
                300,
                "",
            ),
            300,
        ),
    ];
    for (name, content, rows) in cases {
        let tables = find_tables(&content);
        assert_eq!(tables.len(), 1, "{name}");
        assert_eq!(tables[0].end_line, 1 + rows, "{name}");
        let model = parse(slice(&content, &tables[0]));
        assert_eq!(model.rows.len(), rows, "{name}");
        assert!(
            model.rows.iter().all(|r| r.len() == model.header.len()),
            "{name}"
        );
        // The text from the header on (an editor block's body, a chart's table) ends there too.
        assert_eq!(
            parse(&content[content.find('|').unwrap()..]).rows,
            model.rows,
            "{name}"
        );
        assert_eq!(eval(&model).values.len(), rows, "{name}");
    }
}

#[test]
fn rejects() {
    for (name, markdown) in [
        ("no pipe in header", "a\n---"),
        ("cell count mismatch", "| a | b |\n|---|\n| 1 | 2 |"),
        ("no delimiter", "| a | b |\n| 1 | 2 |"),
        ("empty", ""),
        ("paragraph", "Zwykły tekst"),
        ("header only", "| a |"),
    ] {
        assert_eq!(parse_table(markdown), None, "{name}");
    }
}

#[test]
fn display_widths() {
    let rows = [
        ("ascii", "abc", 3),
        ("polish", "zażółć", 6),
        ("decomposed", "ilos\u{301}c\u{301}", 5),
        ("cjk", "日本語", 6),
        ("coffee", "☕", 2),
        ("alarm", "⏰ 9:00", 7),
        ("family", "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", 2),
        ("flag", "\u{1F1F5}\u{1F1F1}", 2),
        ("copyright", "©", 1),
        ("heart vs16", "\u{2764}\u{FE0F}", 2),
        ("zero width", "a\u{200B}b", 2),
        ("empty", "", 0),
    ];
    for (name, text, width) in rows {
        assert_eq!(display_width(text), width, "{name}");
    }
}

#[test]
fn serialize_aligned() {
    let m = model(
        &["Produkt", "Cena", "Ilość", "X"],
        &[L, R, C, N],
        &[
            &["Jabłka", "3,50 zł", "4", ""],
            &["Kawa ☕", "20 zł", "10", "x"],
        ],
    );
    assert_eq!(
        serialize_table(&m),
        [
            "| Produkt |    Cena | Ilość | X   |",
            "| :------ | ------: | :---: | --- |",
            "| Jabłka  | 3,50 zł |   4   |     |",
            "| Kawa ☕ |   20 zł |  10   | x   |",
        ]
        .join("\n")
    );
}

#[test]
fn serialize_escapes() {
    let m = model(&["a|b"], &[N], &[&["x\ny"], &["p\r\nq"]]);
    assert_eq!(
        serialize_table(&m),
        "| a\\|b   |\n| ------ |\n| x<br>y |\n| p<br>q |"
    );
}

#[test]
fn serialize_extends_header() {
    let m = model(&["a"], &[], &[&["1", "2"]]);
    assert_eq!(
        serialize_table(&m),
        "| a   |     |\n| --- | --- |\n| 1   | 2   |"
    );
    assert_eq!(serialize_table(&TableModel::default()), "");
}

#[test]
fn round_trip() {
    let m = model(
        &["Zadanie", "Koszt | netto", "日本"],
        &[N, R, C],
        &[&["Malowanie", "1 200 zł", "=B1*2"], &["Żółć", "", "✅"]],
    );
    assert_eq!(parse(&serialize_table(&m)), m);
    assert_eq!(
        serialize_table(&parse(&serialize_table(&m))),
        serialize_table(&m)
    );
}

#[test]
fn round_trip_backslashes() {
    // The writer escapes `|` as `\|` and leaves a backslash before it: `\|` becomes `\\|`, which the
    // readers (calc's, the block structure's) read back as the cell `\|`.
    let m = model(
        &["\\|", "a\\", "\\\\", "x \\| y", "zażółć\\|ę"],
        &[N, N, N, N, N],
        &[&["\\\\|", "b\\", "|\\", "\\| \\|", "Gęś | ż"]],
    );
    let text = serialize_table(&m);
    assert!(text.starts_with("| \\\\|"), "{text}");
    assert_eq!(parse(&text), m);
    assert_eq!(serialize_table(&parse(&text)), text);
}

#[test]
fn serializes_many_rows() {
    let m = TableModel {
        header: sl(&["n"]),
        aligns: vec![N],
        rows: (0..100000).map(|i| vec![i.to_string()]).collect(),
    };
    let text = serialize_table(&m);
    let lines: Vec<&str> = text.split('\n').collect();
    assert_eq!(lines.len(), 100002);
    assert_eq!(lines[2], "| 0     |"); // widest cell: "99999"
}

// --- find_tables --------------------------------------------------------------------------------

#[test]
fn finds_tables() {
    let content = "Tekst\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\npo";
    let tables = find_tables(content);
    assert_eq!(tables.len(), 1);
    assert_eq!(
        tables[0],
        TableSpan {
            start_line: 2,
            end_line: 4,
            from: 7,
            to: 36,
            indent: String::new()
        }
    );
    assert_eq!(
        slice(content, &tables[0]),
        "| a | b |\n|---|---|\n| 1 | 2 |"
    );
}

#[test]
fn crlf_offsets() {
    let content = "x\r\n| a |\r\n| - |\r\n| 1 |\r\n\r\nend";
    let tables = find_tables(content);
    assert_eq!(tables.len(), 1);
    assert_eq!(slice(content, &tables[0]), "| a |\r\n| - |\r\n| 1 |");
    assert_eq!(line_ranges(&tables), [(1, 3)]);
}

#[test]
fn skips_code_and_frontmatter() {
    let content = "---\na: | b |\n---\n```\n| a | b |\n|---|---|\n```\n~~~md\n| c |\n|---|\n~~~\n| real |\n|------|";
    let tables = find_tables(content);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].start_line, 11);
}

#[test]
fn indented_in_list_items() {
    let tables = find_tables("- lista\n  | x | y |\n  |---|---|\n  | 1 | 2 |\n- dalej");
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].start_line, 1);
    assert_eq!(tables[0].end_line, 3);
    assert_eq!(tables[0].indent, "  ");
}

#[test]
fn ends_at_blocks() {
    assert_eq!(
        line_ranges(&find_tables(
            "| a |\n|---|\n| 1 |\ntekst\n# Nagłówek\n| b |\n|---|\n- item"
        )),
        [(0, 3), (5, 6)]
    );
    assert_eq!(
        line_ranges(&find_tables("| a |\n|---|\n| 1 |\n> cytat")),
        [(0, 2)]
    );
    assert_eq!(
        line_ranges(&find_tables("| a |\n|---|\n| 1 |\n***")),
        [(0, 2)]
    );
}

#[test]
fn several_tables() {
    assert_eq!(
        line_ranges(&find_tables(
            "| a |\n|---|\n\n| b | c |\n|:-|-:|\n| 1 | 2 |"
        )),
        [(0, 1), (3, 5)]
    );
}

#[test]
fn not_tables() {
    assert!(find_tables("Tytuł | x\n---").is_empty());
    assert!(find_tables("a | b\n").is_empty());
    assert!(find_tables("").is_empty());
    assert!(find_tables("- a | b\n- c | d").is_empty());
    assert!(find_tables("- | a |\n- |---|").is_empty());
    assert_eq!(
        find_tables("1. | a | b |\n   |---|---|\n   | 1 | 2 |").len(),
        1
    );
}

#[test]
fn logseq_tables() {
    let content = "- zakupy\n- | Produkt | Cena |\n  |---|---|\n  | Chleb | 4 zł |\n- dalej";
    let tables = find_tables(content);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].start_line, 1);
    assert_eq!(tables[0].end_line, 3);
    assert_eq!(tables[0].indent, "  ");
    assert_eq!(
        slice(content, &tables[0]),
        "| Produkt | Cena |\n  |---|---|\n  | Chleb | 4 zł |"
    );
    assert_eq!(
        parse(slice(content, &tables[0])).rows,
        rows(&[&["Chleb", "4 zł"]])
    );
}

#[test]
fn tab_indented_list_tables() {
    let content = "- rodzic\n\t- | a | b |\n\t  | - | - |\n\t  | 1 | 2 |";
    let tables = find_tables(content);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].start_line, 1);
    assert_eq!(tables[0].end_line, 3);
    assert_eq!(tables[0].indent, "\t  ");
    assert_eq!(
        slice(content, &tables[0]),
        "| a | b |\n\t  | - | - |\n\t  | 1 | 2 |"
    );
}

#[test]
fn replace_keeps_indentation() {
    let content = "- lista\n  | x | y |\n  |---|---|\n  | 1 | 2 |";
    let t = find_tables(content).remove(0);
    let pretty =
        serialize_table(&parse(slice(content, &t))).replace('\n', &format!("\n{}", t.indent));
    assert_eq!(
        format!("{}{pretty}{}", &content[..t.from], &content[t.to..]),
        "- lista\n  | x   | y   |\n  | --- | --- |\n  | 1   | 2   |"
    );
    assert_eq!(
        replace_table(content, &t, &parse(slice(content, &t))),
        "- lista\n  | x   | y   |\n  | --- | --- |\n  | 1   | 2   |"
    );
}

#[test]
fn replace_table_keeps_line_endings() {
    // CRLF notes stay CRLF (the project preserves line endings); untouched text is kept.
    let crlf = "Tekst\r\n| a | b |\r\n|---|---|\r\n| 1 | 2 |\r\n\r\nkoniec";
    let t = find_tables(crlf).remove(0);
    let m = parse(slice(crlf, &t));
    assert_eq!(
        replace_table(crlf, &t, &m),
        "Tekst\r\n| a   | b   |\r\n| --- | --- |\r\n| 1   | 2   |\r\n\r\nkoniec"
    );

    let item = "- lista\r\n  | x | y |\r\n  |---|---|\r\n  | 1 | 2 |";
    let it = find_tables(item).remove(0);
    assert_eq!(
        replace_table(item, &it, &parse(slice(item, &it))),
        "- lista\r\n  | x   | y   |\r\n  | --- | --- |\r\n  | 1   | 2   |"
    );

    let lf = "- lista\n  | x | y |\n  |---|---|\n  | 1 | 2 |\n";
    let l = find_tables(lf).remove(0);
    let mut edited = parse(slice(lf, &l));
    edited.rows.push(sl(&["żółw", "3"]));
    assert_eq!(
        replace_table(lf, &l, &edited),
        "- lista\n  | x    | y   |\n  | ---- | --- |\n  | 1    | 2   |\n  | żółw | 3   |\n"
    );

    let cr = "| a |\r|---|\r| 1 |";
    assert_eq!(
        replace_table(cr, &find_tables(cr)[0], &parse(cr)),
        "| a   |\r| --- |\r| 1   |"
    );
}

#[test]
fn column_helpers() {
    for (name, index) in [("A", 0), ("Z", 25), ("AA", 26), ("AZ", 51), ("BA", 52)] {
        assert_eq!(column_index(name), Some(index));
        assert_eq!(column_name(i64::from(index)), name);
    }
    assert_eq!(column_index("ab"), Some(27));
    assert_eq!(cell_name(0, 1), "B1");
    assert_eq!(cell_name(9, 27), "AB10");
}

#[test]
fn column_helpers_reject_invalid_input() {
    assert_eq!(column_index(""), None);
    assert_eq!(column_index("A1"), None);
    assert_eq!(column_index("Ż"), None);
    assert_eq!(column_index("A B"), None);
    assert_eq!(column_index("ZZZZZZ"), Some(321272405));
    assert_eq!(column_index("FXSHRXX"), Some(i32::MAX));
    assert_eq!(column_index("FXSHRXY"), None); // would overflow an int
    assert_eq!(column_index(&"A".repeat(40)), None);
    assert_eq!(column_name(i64::from(i32::MAX)), "FXSHRXX");
    assert_eq!(column_name(-1), "");
    assert_eq!(cell_name(i64::from(i32::MAX), 0), "A2147483648");
}

// --- rows and columns added, deleted and moved ----------------------------------------------

#[test]
fn row_edits() {
    let mut m = shop();
    assert!(insert_table_row(&mut m, 1));
    assert_eq!(m.rows.len(), 4);
    assert_eq!(m.rows[0][0], "Płytki");
    assert_eq!(m.rows[1], ["", "", ""]);
    assert_eq!(m.rows[2][0], "Żółta farba");
    assert!(insert_table_row(&mut m, 4)); // at the end
    assert_eq!(m.rows.len(), 5);
    assert!(remove_table_row(&mut m, 4));
    assert!(remove_table_row(&mut m, 1));
    assert_eq!(m, shop());
    assert!(move_table_row(&mut m, 0, 2));
    assert_eq!(m.rows[0][0], "Żółta farba");
    assert_eq!(m.rows[2][0], "Płytki");
    assert!(move_table_row(&mut m, 2, 0));
    assert_eq!(m, shop());
}

#[test]
fn column_edits() {
    let mut m = shop();
    assert!(insert_table_column(&mut m, 1, "Sklep"));
    assert_eq!(m.header, ["Pozycja", "Sklep", "Cena", "Ilość"]);
    assert_eq!(m.aligns, [L, N, R, C]);
    assert_eq!(m.rows[0], ["Płytki", "", "89", "2"]);
    assert!(remove_table_column(&mut m, 1));
    assert_eq!(m, shop());
    assert!(move_table_column(&mut m, 2, 0));
    assert_eq!(m.header, ["Ilość", "Pozycja", "Cena"]);
    assert_eq!(m.aligns, [C, L, R]);
    assert_eq!(m.rows[1], ["1", "Żółta farba", "40"]);
    assert!(move_table_column(&mut m, 0, 2));
    assert_eq!(m, shop());
}

#[test]
fn edits_out_of_range_change_nothing() {
    let mut m = shop();
    let before = m.clone();
    assert!(!insert_table_row(&mut m, -1));
    assert!(!insert_table_row(&mut m, 4));
    assert!(!remove_table_row(&mut m, -1));
    assert!(!remove_table_row(&mut m, 3));
    assert!(!move_table_row(&mut m, 0, 0));
    assert!(!move_table_row(&mut m, -1, 0));
    assert!(!move_table_row(&mut m, 0, 3));
    assert!(!insert_table_column(&mut m, -1, "x"));
    assert!(!insert_table_column(&mut m, 4, "x"));
    assert!(!remove_table_column(&mut m, 3));
    assert!(!move_table_column(&mut m, 1, 1));
    assert!(!move_table_column(&mut m, 0, 3));
    assert_eq!(m, before);
}

#[test]
fn table_edits_preserve_formulas() {
    // Text the edit does not touch keeps its bytes: decomposed Polish ("a" + U+0328 ogonek)
    // is not recomposed to "ą" when a reference beside it moves.
    let decomposed = "za\u{0307}o\u{0301}\u{0142}c\u{0301} ge\u{0328}s\u{0301}la\u{0328}";
    let formula = |a: &str, b: &str| {
        format!("=if({a} > 0; \"{decomposed}\"; {b}) & \"a\u{0328}\" & ce\u{0328}na")
    };
    let fresh = || {
        let mut m = model(&["Cena", "Ilość", "Razem"], &[N, N, N], &[]);
        for r in 0..3 {
            m.rows
                .push(vec![r.to_string(), r.to_string(), String::new()]);
        }
        m.rows
            .push(vec![String::new(), String::new(), formula("A1", "B2")]);
        m
    };
    type Edit = fn(&mut TableModel) -> bool;
    // The edit, the formula's place after it and its two references there.
    type Case = (
        &'static str,
        Edit,
        (usize, usize),
        &'static str,
        &'static str,
    );
    let edits: [Case; 6] = [
        (
            "row inserted",
            |m| insert_table_row(m, 0),
            (4, 2),
            "A2",
            "B3",
        ),
        (
            "row deleted",
            |m| remove_table_row(m, 2),
            (2, 2),
            "A1",
            "B2",
        ),
        ("row moved", |m| move_table_row(m, 0, 1), (3, 2), "A2", "B1"),
        (
            "column inserted",
            |m| insert_table_column(m, 1, "Nowa"),
            (3, 3),
            "A1",
            "C2",
        ),
        (
            "column deleted",
            |m| remove_table_column(m, 0),
            (3, 1),
            "REF!",
            "A2",
        ),
        (
            "column moved",
            |m| move_table_column(m, 0, 1),
            (3, 2),
            "B1",
            "A2",
        ),
    ];
    for (name, edit, (row, column), a, b) in edits {
        let mut m = fresh();
        assert!(edit(&mut m), "{name}");
        assert_eq!(m.rows[row][column], formula(a, b), "{name}");
    }
    // A formula whose references stay keeps every byte, too.
    let mut m = fresh();
    assert!(insert_table_row(&mut m, 4));
    assert_eq!(m.rows[3][2], formula("A1", "B2"));

    // A compatibility character that NFC turns into a reference ("\u{212A}" KELVIN SIGN → "K")
    // is rewritten with that reference; the rest still keeps its bytes.
    let mut m = model(&["A"], &[N], &[&["1"], &["=(\u{212A}1) & \"a\u{0328}\""]]);
    assert!(insert_table_row(&mut m, 0));
    assert_eq!(m.rows[2][0], "=(K2) & \"a\u{0328}\"");
}

#[test]
fn the_only_column_stays_the_last_row_goes() {
    let mut m = model(&["Jedna"], &[N], &[&["ą"]]);
    assert!(!remove_table_column(&mut m, 0));
    assert!(remove_table_row(&mut m, 0));
    assert!(m.rows.is_empty());
    let read =
        parse_table(&serialize_table(&m)).expect("still a table: a header and its delimiter row");
    assert_eq!(read.header, m.header);
    assert!(insert_table_row(&mut m, 0));
    assert_eq!(m.rows, rows(&[&[""]]));
}

#[test]
fn short_rows_are_filled_before_an_edit() {
    let mut m = model(&["A", "B"], &[], &[&["1"]]);
    assert!(insert_table_column(&mut m, 1, "C"));
    assert_eq!(m.rows[0], ["1", "", ""]);
    assert_eq!(m.aligns.len(), 3);
}

#[derive(Clone, Copy)]
enum Op {
    InsertRow,
    RemoveRow,
    MoveRow,
    InsertColumn,
    RemoveColumn,
    MoveColumn,
}

#[test]
fn formulas_follow_their_cells() {
    // The table has 3 columns; the formula stands in row 5, column C, away from every edit (rows
    // 1-4 are numbers), so only what it names changes.
    use Op::*;
    let rows: &[(&str, Op, i32, i32, &str, &str)] = &[
        (
            "row inserted above a cell",
            InsertRow,
            1,
            0,
            "=A2*2",
            "=A3*2",
        ),
        (
            "row inserted below a cell",
            InsertRow,
            2,
            0,
            "=A2*2",
            "=A2*2",
        ),
        (
            "row inserted at a cell moves it",
            InsertRow,
            0,
            0,
            "=A1+B4",
            "=A2+B5",
        ),
        (
            "row inserted inside a range grows it",
            InsertRow,
            1,
            0,
            "=sum(A1:A3)",
            "=sum(A1:A4)",
        ),
        (
            "row inserted before a range moves it",
            InsertRow,
            0,
            0,
            "=sum(A1:A3)",
            "=sum(A2:A4)",
        ),
        (
            "row inserted after a range: as written",
            InsertRow,
            3,
            0,
            "=sum( A1 : A3 )",
            "=sum( A1 : A3 )",
        ),
        (
            "row and a whole column",
            InsertRow,
            0,
            0,
            "=sum(A:B)+1",
            "=sum(A:B)+1",
        ),
        ("row deleted above a cell", RemoveRow, 0, 0, "=A3", "=A2"),
        (
            "the cell's row deleted",
            RemoveRow,
            1,
            0,
            "=1+A2*B3",
            "=1+REF!*B2",
        ),
        (
            "row deleted inside a range",
            RemoveRow,
            1,
            0,
            "=sum(A1:A3)",
            "=sum(A1:A2)",
        ),
        (
            "a range's first row deleted",
            RemoveRow,
            0,
            0,
            "=sum(A1:A3)",
            "=sum(A1:A2)",
        ),
        (
            "a range's last row deleted",
            RemoveRow,
            2,
            0,
            "=sum(A1:A3)",
            "=sum(A1:A2)",
        ),
        (
            "a range of one row deleted",
            RemoveRow,
            1,
            0,
            "=sum(A2:B2)",
            "=sum(REF!)",
        ),
        (
            "a row moved: a cell follows",
            MoveRow,
            0,
            2,
            "=A1+A2+A3+A4",
            "=A3+A1+A2+A4",
        ),
        (
            "a row moved up: a cell follows",
            MoveRow,
            2,
            0,
            "=A1+A2+A3+A4",
            "=A2+A3+A1+A4",
        ),
        (
            "a row moved: a range over several stays",
            MoveRow,
            0,
            1,
            "=sum(A1:A3)",
            "=sum(A1:A3)",
        ),
        (
            "a row moved: a range in it follows",
            MoveRow,
            0,
            1,
            "=sum(A1:B1)",
            "=sum(A2:B2)",
        ),
        (
            "column inserted",
            InsertColumn,
            1,
            0,
            "=A1+B1+[Cena]",
            "=A1+C1+[Cena]",
        ),
        (
            "column inserted inside a range",
            InsertColumn,
            1,
            0,
            "=sum(A1:B2)",
            "=sum(A1:C2)",
        ),
        (
            "column inserted: a whole column",
            InsertColumn,
            0,
            0,
            "=sum(B:B)",
            "=sum(C:C)",
        ),
        ("column deleted", RemoveColumn, 0, 0, "=A1+B1", "=REF!+A1"),
        (
            "a whole column deleted",
            RemoveColumn,
            1,
            0,
            "=sum(B:B)+sum(A:B)",
            "=sum(REF!)+sum(A:A)",
        ),
        (
            "a column moved: all follow",
            MoveColumn,
            0,
            1,
            "=A1+B1+sum(A:A)+sum(B1:B2)",
            "=B1+A1+sum(B:B)+sum(A1:A2)",
        ),
        (
            "a column moved: a range over several stays",
            MoveColumn,
            0,
            1,
            "=sum(A1:B2)",
            "=sum(A1:B2)",
        ),
        (
            "a reversed range is put in order",
            InsertRow,
            0,
            0,
            "=sum(A3:A1)",
            "=sum(A2:A4)",
        ),
        (
            "already deleted stays deleted",
            InsertRow,
            0,
            0,
            "=REF!+A1",
            "=REF!+A2",
        ),
        (
            "a string is no reference",
            InsertRow,
            0,
            0,
            r#"=if(A1 > 0, "A1", "ą")"#,
            r#"=if(A2 > 0, "A1", "ą")"#,
        ),
        (
            "a function is no reference",
            InsertRow,
            0,
            0,
            "=LOG10(A1)",
            "=LOG10(A2)",
        ),
        (
            "lower case is no reference",
            InsertRow,
            0,
            0,
            "=a1*2",
            "=a1*2",
        ),
        (
            "a header named like a cell",
            InsertRow,
            0,
            0,
            "=[D1]+A1",
            "=[D1]+A2",
        ),
        (
            "relative words stay",
            InsertRow,
            0,
            0,
            "=sum(above)+left",
            "=sum(above)+left",
        ),
        (
            "a comment stays",
            InsertRow,
            0,
            0,
            "=A1 # A1 tu",
            "=A2 # A1 tu",
        ),
        ("up to a syntax error", InsertRow, 0, 0, "=A1+", "=A2+"),
        ("decimal comma stays", InsertRow, 0, 0, "=A1*1,5", "=A2*1,5"),
        (
            "Polish variable next to a cell",
            InsertRow,
            0,
            0,
            "=A1*cenaŻ",
            "=A2*cenaŻ",
        ),
    ];
    for &(name, op, a, b, formula, expected) in rows {
        let mut m = model(&["Cena", "D1", "Razem"], &[N, N, N], &[]);
        for r in 0..4 {
            m.rows.push(vec![
                (r + 1).to_string(),
                (10 * (r + 1)).to_string(),
                String::new(),
            ]);
        }
        m.rows
            .push(vec![String::new(), String::new(), formula.to_string()]);
        // The formula's own place, after the edit (a column edit in the last column would touch it).
        let (mut formula_row, mut formula_column) = (4, 2);
        let done = match op {
            InsertRow => {
                formula_row += 1;
                insert_table_row(&mut m, a)
            }
            RemoveRow => {
                formula_row -= 1;
                remove_table_row(&mut m, a)
            }
            MoveRow => move_table_row(&mut m, a, b),
            InsertColumn => {
                formula_column += 1;
                insert_table_column(&mut m, a, "Nowa")
            }
            RemoveColumn => {
                formula_column -= 1;
                remove_table_column(&mut m, a)
            }
            MoveColumn => move_table_column(&mut m, a, b),
        };
        assert!(done, "{name}");
        assert_eq!(m.rows[formula_row][formula_column], expected, "{name}");
    }
}

#[test]
fn results_stay_the_same_after_edits() {
    let mut m = model(
        &["Cena", "Ilość", "Razem"],
        &[N, N, N],
        &[
            &["10", "2", "=A1*B1"],
            &["5", "3", "=A2*B2"],
            &["", "", "=sum(C1:C2)"],
        ],
    );
    let total = |t: &TableModel, row: usize, column: usize| {
        eval(t).values[row][column].clone().unwrap_or_default()
    };
    assert_eq!(total(&m, 2, 2), "35");
    assert!(insert_table_row(&mut m, 1));
    assert_eq!(m.rows[2][2], "=A3*B3");
    assert_eq!(total(&m, 3, 2), "35");
    assert!(move_table_row(&mut m, 0, 2)); // over the new row and the second one: inside the sum
    assert_eq!(total(&m, 3, 2), "35");
    assert!(insert_table_column(&mut m, 0, "Nowa"));
    assert_eq!(total(&m, 3, 3), "35");
    assert!(move_table_column(&mut m, 0, 2));
    assert_eq!(total(&m, 3, 3), "35");
}

#[test]
fn a_deleted_reference_shows_an_error() {
    let mut m = model(
        &["Cena", "Razem"],
        &[N, N],
        &[&["10", ""], &["5", "=A1+A2"]],
    );
    assert!(remove_table_row(&mut m, 0));
    assert_eq!(m.rows[0][1], "=REF!+A1");
    let e = evaluate_table(&m, PL, &Scope::default());
    assert_eq!(e.values[0][1].as_deref(), Some(ERROR_MARKER));
    assert_eq!(
        e.errors[0][1].as_deref(),
        Some("Odwołanie do usuniętego wiersza lub kolumny")
    );
    assert_eq!(
        evaluate_table(&m, EN, &Scope::default()).errors[0][1].as_deref(),
        Some("Reference to a deleted row or column")
    );
}

#[test]
fn a_header_reference_to_a_deleted_column_is_an_error() {
    // [Header] names a column, not a place (docs/SYNTAX.md §9): it is never rewritten, and once
    // its column is deleted it names nothing, so the formula shows an error, not another column.
    let mut m = model(
        &["Cena", "Ilość", "Razem"],
        &[N, N, N],
        &[&["10", "2", "=[Cena]*[Ilość]"]],
    );
    assert_eq!(eval(&m).values[0][2].as_deref(), Some("20"));
    assert!(remove_table_column(&mut m, 0));
    assert_eq!(m.rows[0][1], "=[Cena]*[Ilość]");
    let e = eval(&m);
    assert_eq!(e.values[0][1].as_deref(), Some(ERROR_MARKER));
    assert!(e.errors[0][1].is_some());
}

#[test]
fn a_page_variable_called_ref_stays_a_variable() {
    let m = model(&["A"], &[N], &[&["=REF*2"], &["=REF!"]]);
    let mut scope = Scope::default();
    scope.set("REF", Value::number(3.0));
    let e = evaluate_table(&m, PL, &scope);
    assert_eq!(e.values[0][0].as_deref(), Some("6"));
    assert_eq!(e.values[1][0].as_deref(), Some(ERROR_MARKER));
}
