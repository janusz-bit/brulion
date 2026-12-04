//! Table formulas (`tests/core/calc/tst_calc_tableeval.cpp`).

mod common;

use std::time::{Duration, Instant};

use brulion_calc::{
    CYCLE_MARKER, CalcLocale, ERROR_MARKER, Scope, TableAlign, TableEval, TableModel,
    evaluate_calc, evaluate_table, parse_table,
};
use common::{EN, PL, nb, sl};

fn evaluate_with(markdown: &str, locale: CalcLocale, scope: &Scope) -> TableEval {
    evaluate_table(&parse_table(markdown).expect("a table"), locale, scope)
}

fn evaluate_in(markdown: &str, locale: CalcLocale) -> TableEval {
    evaluate_with(markdown, locale, &Scope::default())
}

fn evaluate(markdown: &str) -> TableEval {
    evaluate_in(markdown, PL)
}

fn eval_model(model: &TableModel) -> TableEval {
    evaluate_table(model, PL, &Scope::default())
}

fn cell(v: &Option<String>) -> String {
    v.clone().unwrap_or_else(|| "-".into())
}

/// Values with non-formula cells as "-" (None).
fn shown(e: &TableEval) -> Vec<Vec<String>> {
    e.values
        .iter()
        .map(|row| row.iter().map(cell).collect())
        .collect()
}

fn column(e: &TableEval, c: usize) -> Vec<String> {
    e.values.iter().map(|row| cell(&row[c])).collect()
}

fn grid(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter().map(|r| sl(r)).collect()
}

fn value(e: &TableEval, r: usize, c: usize) -> &str {
    e.values[r][c].as_deref().unwrap_or("-")
}

fn error(e: &TableEval, r: usize, c: usize) -> &str {
    e.errors[r][c].as_deref().unwrap_or("-")
}

const SHOP: &str = "| Produkt | Cena | Ilość | Wartość |\n\
                    |:--|--:|:-:|--:|\n\
                    | Jabłka | 3,50 zł | 4 | =[Cena]*[Ilość] |\n\
                    | Gruszki | 5 zł | 2 | =B2*C2 |\n\
                    | Kawa | 20 zł | 1 | =[cena] * [ILOŚĆ] + 10% |\n\
                    | Suma | =sum(above) | =count(above) | =sum(D1:D3) |";

fn one_column(cells: &[String]) -> TableModel {
    TableModel {
        header: sl(&["n"]),
        aligns: vec![TableAlign::None],
        rows: cells.iter().map(|c| vec![c.clone()]).collect(),
    }
}

#[test]
fn references() {
    let e = evaluate(SHOP);
    assert_eq!(
        shown(&e),
        grid(&[
            &["-", "-", "-", "14 zł"],
            &["-", "-", "-", "10 zł"],
            &["-", "-", "-", "22 zł"],
            &["-", "28,50 zł", "3", "46 zł"]
        ])
    );
    assert!(e.errors.iter().flatten().all(Option::is_none));
}

#[test]
fn directions() {
    let md = "| a | b | c | d |\n|---|---|---|---|\n| 1 | 2 | 3 | =sum(left) |\n| =sum(right) | 5 | 6 | =sum(powyżej) |\n\
              | =sum(below) | x | | |\n| 7 | | | =count(poniżej) |";
    assert_eq!(
        shown(&evaluate(md)),
        grid(&[
            &["-", "-", "-", "6"],
            &["17", "-", "-", "6"],
            &["7", "-", "-", "-"],
            &["-", "-", "-", "0"]
        ])
    );
}

#[test]
fn whole_columns() {
    let md = "| x | y |\n|---|---|\n| 1 | 10 |\n| 2 | 20 |\n| =sum(A:A) | =sum(A:B) |";
    assert_eq!(
        evaluate(md).values[2],
        [Some("3".to_string()), Some("36".to_string())]
    );
}

#[test]
fn clamped_and_reversed_ranges() {
    let md = "| x | y |\n|---|---|\n| 1 | =sum(A1:A99) |\n| 2 | =sum(A2:A1) |";
    assert_eq!(column(&evaluate(md), 1), ["3", "3"]);
    assert_eq!(
        value(
            &evaluate("| a | b |\n|---|---|\n| 1 | =sum(A1:A9999999) |\n| 2 | |"),
            0,
            1
        ),
        "3"
    );
}

#[test]
fn later_formulas() {
    let md = "| a | b |\n|---|---|\n| =B1 * 2 | =B2 + 1 |\n| 5 | =A2 * 10 |";
    assert_eq!(shown(&evaluate(md)), grid(&[&["102", "51"], &["-", "50"]]));
}

#[test]
fn header_matching() {
    let md = "| **Ilość** | Cena netto | Wartość |\n|---|---|---|\n| 2 | 50 | =[ilość] * [CENA  NETTO] |";
    assert_eq!(value(&evaluate(md), 0, 2), "100");
}

#[test]
fn headers_with_brackets() {
    let md = "| Cena (zł) | Ilość [szt] | Wartość |\n|---|---|---|\n| 12,50 | 4 | =[Cena (zł)] * [Ilość [szt]] |";
    assert_eq!(value(&evaluate(md), 0, 2), "50");
}

#[test]
fn implicit_multiplication_with_headers() {
    // As in v1 (header references were plain identifiers there): `0,5 [Cena]` multiplies.
    let md = "| Cena | Ilość | a | b | c |\n|---|---|---|---|---|\n\
              | 10 | 3 | =0,5 [Cena] | =[Cena] [Ilość] | =1/2 [Cena] |\n| 4 | 2 | =2 [x] | =2 [1, 2] | |";
    let e = evaluate(md);
    assert_eq!(shown(&e)[0], ["-", "-", "5", "30", "5"]);
    assert_eq!(value(&e, 1, 2), ERROR_MARKER); // [x] names no column: not a factor
    assert_eq!(value(&e, 1, 3), ERROR_MARKER);
}

#[test]
fn headers_with_apostrophes_and_decomposed_letters() {
    assert_eq!(
        value(
            &evaluate("| Jan's | b |\n|---|---|\n| 5 | =[Jan's] * 2 |"),
            0,
            1
        ),
        "10"
    );
    // NFD letters in the reference match the NFC header (and vice versa).
    let nfd = "ilos\u{301}c\u{301}";
    assert_eq!(
        value(
            &evaluate(&format!(
                "| **Ilość** | b |\n|---|---|\n| 2 | =[{nfd}] * 3 |"
            )),
            0,
            1
        ),
        "6"
    );
    assert_eq!(
        value(
            &evaluate(&format!("| {nfd} | b |\n|---|---|\n| 2 | =[Ilość] * 3 |")),
            0,
            1
        ),
        "6"
    );
}

#[test]
fn list_literals_that_are_not_headers() {
    assert_eq!(
        value(&evaluate("| a |\n|---|\n| =sum([1, 2, 3]) |"), 0, 0),
        "6"
    );
    assert_eq!(
        value(
            &evaluate("| a | b |\n|---|---|\n| 1 | =sum([1, (2)]) |"),
            0,
            1
        ),
        "3"
    );
}

#[test]
fn locale_numbers_currencies_percentages() {
    let md = "| kwota | vat | brutto |\n|---|---|---|\n| 1 234,50 zł | 23% | =[kwota] + [vat] |\n\
              | **100** | 8 % | =A2 * (1 + B2) |";
    assert_eq!(column(&evaluate(md), 2), ["1518,44 zł", "108"]);
}

#[test]
fn english_numbers() {
    assert_eq!(
        value(
            &evaluate_in("| a | b |\n|---|---|\n| 1,500.5 | =A1 * 2 |", EN),
            0,
            1
        ),
        "3,001"
    );
}

#[test]
fn empty_cells_and_text() {
    let md = "| a | b | c |\n|---|---|---|\n| 5 | | =[a] + [b] |\n| tekst | 2 | =sum(A1:B2) |\n\
              | =count(A1:B2) | =avg(A1:B2) | |";
    assert_eq!(
        shown(&evaluate(md)),
        grid(&[&["-", "-", "5"], &["-", "-", "7"], &["2", "3,5", "-"]])
    );
}

#[test]
fn currencies_only_when_they_agree() {
    let md = "| a |\n|---|\n| 10 zł |\n| 5 EUR |\n| =sum(above) |\n| =A1 * 2 |";
    assert_eq!(column(&evaluate(md), 0), ["-", "-", "15", "20 zł"]);
}

#[test]
fn large_results() {
    let md = "| a |\n|---|\n| 12 000 |\n| =A1 * 2 |";
    assert_eq!(value(&evaluate(md), 1, 0), nb("24_000"));
    assert_eq!(value(&evaluate_in(md, EN), 1, 0), "24,000");
}

#[test]
fn not_formulas() {
    let md = "| a | b | c | d |\n|---|---|---|---|\n| 1 | \\=A1 | = | =  |";
    assert_eq!(shown(&evaluate(md)), grid(&[&["-", "-", "-", "-"]]));
}

#[test]
fn functions() {
    let rows = [
        ("=sum(A1:A3)", "6"),
        ("=SUM(A1:A3)", "6"),
        ("=suma(A1:A3; 4)", "10"),
        ("=avg(A1:A3)", "2"),
        ("=average(A1:A3)", "2"),
        ("=średnia(A1:A3)", "2"),
        ("=mean(A1:A3)", "2"),
        ("=min(A1:A3)", "1"),
        ("=max(A1:A3, 10)", "10"),
        ("=count(A1:A3)", "3"),
        ("=ile(A1:A3)", "3"),
        ("=round(A1 / 3, 2)", "0,33"),
        ("=zaokr(2,345; 1)", "2,3"),
        ("=abs(A1 - A3)", "2"),
        ("=if(A3 > 2, \"duże\", \"małe\")", "duże"),
        ("=jeżeli(A1 > 2; 1; 0)", "0"),
        ("=sqrt(A3^2)", "3"),
        ("=1,5 * 2", "3"),
        ("=A1 + 10%", "1,1"),
        ("=sum(A1:A3) # komentarz", "6"),
        ("=A1 = 1", "prawda"),
        ("=LOG10(100)", "2"),
        ("=median(A1:A3)", "2"),
        ("=A1:A3", "[1; 2; 3]"),
    ];
    for (formula, expected) in rows {
        let model = TableModel {
            header: sl(&["a", "b"]),
            aligns: Vec::new(),
            rows: grid(&[&["1", ""], &["2", ""], &["3", formula]]),
        };
        assert_eq!(value(&eval_model(&model), 2, 1), expected, "{formula}");
    }
}

#[test]
fn ambiguous_decimal_comma() {
    // `=zaokr(netto * 1,23)` never shows the net amount silently (2 places, or 1.23?).
    let md = "| Cena | Brutto |\n|---|---|\n| 100 | =zaokr([Cena] * 1,23) |\n| 100 | =zaokr([Cena] * 1,23; 2) |";
    let e = evaluate(md);
    assert_eq!(
        value(&evaluate("| a |\n|---|\n| =sqrt(2,25) |"), 0, 0),
        "1,5"
    );
    assert_eq!(value(&e, 0, 1), ERROR_MARKER);
    assert_eq!(
        error(&e, 0, 1),
        "Niejednoznaczny przecinek w zaokr(…): ułamek zapisz z kropką, a argumenty rozdziel średnikiem"
    );
    assert_eq!(value(&e, 1, 1), "123");
}

#[test]
fn page_scope_variables() {
    let mut scope = Scope::default();
    evaluate_calc("vat = 23%\nkurs = 4,30", &mut scope, PL);
    let md = "| netto | brutto | eur |\n|---|---|---|\n| 100 | =[netto] + vat | =A1 / kurs |";
    assert_eq!(
        shown(&evaluate_with(md, PL, &scope))[0],
        ["-", "123", "23,25581395"]
    );
    assert_eq!(
        error(&evaluate("| a |\n|---|\n| =x = 5 |"), 0, 0),
        "Nieznana zmienna: x"
    );
}

#[test]
fn cycles() {
    let md = "| a | b | c |\n|---|---|---|\n| =B1 + 1 | =A1 * 2 | =C1 |\n| =A2 | 1 | =A1 + 1 |";
    let e = evaluate(md);
    assert_eq!(
        shown(&e),
        grid(&[&["#CYCLE", "#CYCLE", "#CYCLE"], &["#CYCLE", "-", "#ERR"]])
    );
    assert_eq!(error(&e, 0, 0), "Cykliczne odwołanie");
    assert_eq!(error(&e, 1, 2), "Błąd w komórce A1");
}

#[test]
fn own_column_header_is_a_cycle() {
    assert_eq!(
        value(&evaluate("| a |\n|---|\n| =[a] + 1 |"), 0, 0),
        CYCLE_MARKER
    );
}

#[test]
fn errors_per_cell() {
    let md = "| a | b |\n|---|---|\n| tekst | =A1 * 2 |\n| =A99 | =nope + 1 |\n| =1 + | =B1 + 1 |\n\
              | =avg(C1:C3) | =Z1 |";
    let e = evaluate(md);
    assert_eq!(
        shown(&e),
        grid(&[
            &["-", "#ERR"],
            &["#ERR", "#ERR"],
            &["#ERR", "#ERR"],
            &["#ERR", "#ERR"]
        ])
    );
    let errors: Vec<Vec<String>> = e
        .errors
        .iter()
        .map(|row| row.iter().map(cell).collect())
        .collect();
    assert_eq!(
        errors,
        grid(&[
            &["-", "Nie można zamienić „tekst” na liczbę"],
            &["Odwołanie poza tabelą: A99", "Nieznana zmienna: nope"],
            &["Niedokończone wyrażenie", "Błąd w komórce B1"],
            &["Brak wartości liczbowych", "Odwołanie poza tabelą: Z1"],
        ])
    );
}

#[test]
fn english_errors() {
    let e = evaluate_in("| a |\n|---|\n| =A1 |\n| =A9 |", EN);
    assert_eq!(error(&e, 0, 0), "Circular reference");
    assert_eq!(error(&e, 1, 0), "Reference outside the table: A9");
}

#[test]
fn no_script_functions() {
    let e = evaluate("| a |\n|---|\n| =import(1) |\n| =evaluate(\"1\") |");
    assert_eq!(column(&e, 0), ["#ERR", "#ERR"]);
    assert_eq!(error(&e, 0, 0), "Nieznana funkcja: import");
}

#[test]
fn ragged_and_empty_models() {
    let empty = TableModel {
        header: sl(&["a"]),
        ..TableModel::default()
    };
    let e = eval_model(&empty);
    assert!(e.values.is_empty() && e.errors.is_empty());
    let ragged = TableModel {
        header: sl(&["a"]),
        aligns: Vec::new(),
        rows: grid(&[&["1", "=A1 + 1"]]),
    };
    assert_eq!(shown(&eval_model(&ragged)), grid(&[&["-", "2"]]));
    assert!(eval_model(&TableModel::default()).values.is_empty());
}

#[test]
fn conditionals_are_not_ranges() {
    assert_eq!(
        column(
            &evaluate(
                "| a | b | c |\n|---|---|---|\n| 1 | 2 | =A1 > 0 ? A1 : B1 |\n| -1 | 2 | =A2 > 0 ? A2 : B2 |"
            ),
            2
        ),
        ["1", "2"]
    );
    assert_eq!(
        value(
            &evaluate("| a | b |\n|---|---|\n| 1 | =A1 > 0 ? sum(A1:A1) : 0 |"),
            0,
            1
        ),
        "1"
    );
    assert_eq!(
        value(
            &evaluate("| a | b | c |\n|---|---|---|\n| 1 | 7 | =A1 ? (A1 > 0 ? A1 : 0) : B1 |"),
            0,
            2
        ),
        "1"
    );
    assert_eq!(
        value(
            &evaluate("| a | b | c |\n|---|---|---|\n| 0 | 7 | =A1 ? A1 : B1 |"),
            0,
            2
        ),
        "7"
    );
}

#[test]
fn mean_flattens_and_skips_text() {
    let e = evaluate(
        "| a | b | c |\n|---|---|---|\n| 1 | 4 | =mean(A1:A2, B1) |\n| 3 | x | =mean(A2, B2) |",
    );
    assert_eq!(column(&e, 2), ["2,666666667", "3"]);
}

#[test]
fn units_in_cells() {
    let e = evaluate(
        "| dystans | czas | tempo |\n|---|---|---|\n| =12 km | =1,5 h | =[dystans] / [czas] |",
    );
    assert_eq!(value(&e, 0, 2), "8 km/h");
}

// --- large tables -------------------------------------------------------------------------------

#[test]
fn many_rows() {
    let mut cells: Vec<String> = (0..100000).map(|i: i32| i.to_string()).collect();
    cells[0] = "=1 + 1".into();
    let e = eval_model(&one_column(&cells));
    assert_eq!(e.values.len(), 100000);
    assert_eq!(value(&e, 0, 0), "2");
    assert!(e.values[1][0].is_none());
}

#[test]
fn long_reference_chain() {
    let mut cells = vec!["1".to_string()];
    for i in 1..40000 {
        cells.push(format!("=A{i} + 1"));
    }
    let e = eval_model(&one_column(&cells));
    assert_eq!(value(&e, 39999, 0), nb("40_000"));
    assert!(e.errors.iter().all(|row| row[0].is_none()));
}

#[test]
fn cycles_and_independent_cells() {
    let e = evaluate("| a | b |\n|---|---|\n| =B1 | =A1 |\n| =A3 + 1 | 5 |\n| =B2 | =B1 |");
    assert_eq!(
        shown(&e),
        grid(&[&["#CYCLE", "#CYCLE"], &["6", "-"], &["5", "#ERR"]])
    );
}

#[test]
fn work_limits() {
    let model = TableModel {
        header: sl(&["n", "suma"]),
        aligns: Vec::new(),
        rows: (0..5000)
            .map(|i| vec![i.to_string(), format!("=sum(A1:A{})", i + 1)])
            .collect(),
    };
    let started = Instant::now();
    let e = eval_model(&model);
    assert_eq!(value(&e, 99, 1), "4950");
    assert_eq!(value(&e, 4999, 1), ERROR_MARKER);
    assert_eq!(error(&e, 4999, 1), "Obliczenie jest zbyt złożone");
    assert!(started.elapsed() < Duration::from_secs(60));
}

#[test]
fn dense_chains_in_both_directions() {
    for dir in ["above", "below"] {
        let model = TableModel {
            header: sl(&["n", "x"]),
            aligns: Vec::new(),
            rows: (0..8000)
                .map(|i| vec![i.to_string(), format!("=sum({dir}) + 1")])
                .collect(),
        };
        let e = eval_model(&model);
        let ok = e
            .values
            .iter()
            .filter(|row| row[1].as_deref() != Some(ERROR_MARKER))
            .count();
        assert!(ok > 1000 && ok < 8000, "{dir}: {ok} cells evaluated");
    }
}
