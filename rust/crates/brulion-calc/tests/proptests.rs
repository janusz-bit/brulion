//! Property tests of the calc parsers: numbers and tables round-trip, and no input (notes come
//! from anywhere) makes the engine panic or disagree with itself.

mod common;

use brulion_calc::{
    NumberFormatOptions, Scope, SortOrder, TableAlign, TableModel, TableSortOptions, evaluate_calc,
    evaluate_inline, evaluate_table, find_calc_blocks, find_tables, format_fixed, format_number,
    insert_table_column, insert_table_row, move_table_column, move_table_row, page_scope,
    parse_locale_number, parse_table, remove_table_column, remove_table_row, serialize_table,
    sort_table_text,
};
use common::{DE, EN, PL};
use proptest::prelude::*;

const GROUPED: NumberFormatOptions = NumberFormatOptions { grouping: true };

/// Text made of the pieces calc input is made of, so random input reaches deep into the parser.
fn calc_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        Just("1".to_string()),
        Just("12,5".to_string()),
        Just("1 000".to_string()),
        Just(" ".to_string()),
        Just("\n".to_string()),
        Just("+".to_string()),
        Just("*".to_string()),
        Just("^".to_string()),
        Just("(".to_string()),
        Just(")".to_string()),
        Just("[".to_string()),
        Just("]".to_string()),
        Just(",".to_string()),
        Just(";".to_string()),
        Just("%".to_string()),
        Just("!".to_string()),
        Just("=".to_string()),
        Just("?".to_string()),
        Just(":".to_string()),
        Just("\"".to_string()),
        Just("km".to_string()),
        Just("zł".to_string()),
        Just("$".to_string()),
        Just("to".to_string()),
        Just("of".to_string()),
        Just("sum".to_string()),
        Just("f(x)".to_string()),
        Just("x".to_string()),
        Just("ilość".to_string()),
        Just("²".to_string()),
        Just("#".to_string()),
        "[a-zżół0-9 ]{0,3}",
    ];
    prop::collection::vec(piece, 0..40).prop_map(|pieces| pieces.concat())
}

/// Any printable text mixed with the operators, symbols and spaces notes are written with.
fn unicode_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        "\\PC{0,300}",
        Just("×".to_string()),
        Just("÷".to_string()),
        Just("−".to_string()),
        Just("√".to_string()),
        Just("≤".to_string()),
        Just("∞".to_string()),
        Just("€".to_string()),
        Just("zł".to_string()),
        Just("ąćęłńóśźż".to_string()),
        Just("a\u{0328}".to_string()),
        Just("\u{00A0}".to_string()),
        Just("\r\n".to_string()),
        Just("0/0".to_string()),
        Just("A1".to_string()),
        Just(";".to_string()),
        Just("(".to_string()),
        Just(")".to_string()),
        Just("max(".to_string()),
        Just("median(".to_string()),
    ];
    prop::collection::vec(piece, 0..12).prop_map(|pieces| pieces.concat())
}

/// An argument of min/max/median: NaN, an integer or a fraction (Polish decimal comma).
fn extreme_argument() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("0/0".to_string()),
        (-50i32..50).prop_map(|n| n.to_string()),
        (-50i32..50).prop_map(|n| format!("{n},5")),
    ]
}

fn cell() -> impl Strategy<Value = String> {
    // Trimmed, no line breaks: what a parsed cell can be ("|" is escaped when written).
    "[a-zA-Z0-9ąęłżź|*=+ ,.:]{0,8}".prop_map(|s| s.trim().to_string())
}

fn align() -> impl Strategy<Value = TableAlign> {
    prop_oneof![
        Just(TableAlign::None),
        Just(TableAlign::Left),
        Just(TableAlign::Center),
        Just(TableAlign::Right)
    ]
}

fn model() -> impl Strategy<Value = TableModel> {
    (1usize..5, 0usize..6).prop_flat_map(|(columns, rows)| {
        (
            prop::collection::vec(cell(), columns),
            prop::collection::vec(align(), columns),
            prop::collection::vec(prop::collection::vec(cell(), columns), rows),
        )
            .prop_map(|(header, aligns, rows)| TableModel {
                header,
                aligns,
                rows,
            })
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 500, ..ProptestConfig::default() })]

    #[test]
    fn integers_round_trip(n in -999_999_999_999_999i64..=999_999_999_999_999) {
        for locale in [PL, EN, DE] {
            let shown = format_number(n as f64, locale, GROUPED);
            prop_assert_eq!(parse_locale_number(&shown, locale).map(|p| p.value), Some(n as f64), "{}", shown);
        }
    }

    #[test]
    fn fixed_decimals_round_trip(cents in -10_000_000_000i64..10_000_000_000) {
        let value = cents as f64 / 100.0;
        for locale in [PL, EN, DE] {
            let shown = format_fixed(value, 2, locale, GROUPED);
            let read = parse_locale_number(&shown, locale).map(|p| p.value);
            prop_assert!(read.is_some_and(|r| (r - value).abs() < 1e-6), "{} → {:?}", shown, read);
        }
    }

    #[test]
    fn calculations_never_panic(text in calc_text()) {
        let mut scope = Scope::default();
        let lines = evaluate_calc(&text, &mut scope, PL);
        prop_assert_eq!(lines.len(), text.split('\n').count().max(1));
        for line in &lines {
            prop_assert!(line.value.is_empty() || line.error.is_empty());
        }
        evaluate_inline(&text, &scope, EN);
        page_scope(&format!("```calc\n{text}\n```"), None, DE);
        find_calc_blocks(&text);
    }

    #[test]
    fn tables_round_trip(m in model()) {
        let text = serialize_table(&m);
        let parsed = parse_table(&text);
        prop_assert_eq!(parsed.as_ref(), Some(&m), "{}", text);
        prop_assert_eq!(serialize_table(parsed.as_ref().unwrap()), text.clone());
        let spans = find_tables(&text);
        prop_assert_eq!(spans.len(), 1);
        prop_assert_eq!(&text[spans[0].from..spans[0].to], text.as_str());
    }

    #[test]
    fn sorting_only_reorders_rows(m in model(), column in 0usize..5, descending: bool) {
        let text = serialize_table(&m);
        let order = if descending { SortOrder::Descending } else { SortOrder::Ascending };
        let options = TableSortOptions::default();
        let scope = Scope::default();
        if let Some(sorted) = sort_table_text(&text, column, order, options, &scope) {
            let after = parse_table(&sorted).expect("still a table");
            prop_assert_eq!(&after.header, &m.header);
            prop_assert_eq!(after.rows.len(), m.rows.len());
            // Sorting again in the same order changes nothing.
            prop_assert_eq!(sort_table_text(&sorted, column, order, options, &scope), None);
        }
        evaluate_table(&m, PL, &scope);
    }

    #[test]
    fn table_finding_never_panics(text in "[|\\-: a1\n\t`~>#*]{0,200}") {
        for span in find_tables(&text) {
            prop_assert!(span.from <= span.to && span.to <= text.len());
            prop_assert!(parse_table(&text[span.from..span.to]).is_some());
        }
    }

    #[test]
    fn extremes_ignore_argument_order(
        (items, shuffled) in prop::collection::vec(extreme_argument(), 1..45)
            .prop_flat_map(|items| (Just(items.clone()), Just(items).prop_shuffle()))
    ) {
        let has_nan = items.iter().any(|i| i == "0/0");
        for function in ["min", "max", "median"] {
            let a = common::inl(&format!("{function}({})", items.join("; ")));
            let b = common::inl(&format!("{function}({})", shuffled.join("; ")));
            prop_assert_eq!(&a, &b, "{}", function);
            prop_assert_eq!(a == "NaN", has_nan, "{} {:?}", function, items);
        }
    }

    #[test]
    fn calculations_never_panic_unicode(text in unicode_text()) {
        let mut scope = Scope::default();
        let lines = evaluate_calc(&text, &mut scope, PL);
        for line in &lines {
            prop_assert!(line.value.is_empty() || line.error.is_empty());
        }
        evaluate_inline(&text, &scope, EN);
        evaluate_inline(&text, &scope, PL);
        page_scope(&format!("```calc\n{text}\n```"), None, DE);
        find_calc_blocks(&text);
        let formula = format!("={}", text.replace(['\r', '\n', '|'], " "));
        let mut m = TableModel {
            header: vec!["Cena".into(), "Ilość".into()],
            aligns: vec![TableAlign::None; 2],
            rows: vec![vec!["1".into(), formula.clone()], vec![formula, "2".into()]],
        };
        evaluate_table(&m, PL, &scope);
        insert_table_row(&mut m, 0);
        insert_table_column(&mut m, 1, "Nowa");
        move_table_column(&mut m, 0, 2);
        move_table_row(&mut m, 0, 2);
        remove_table_row(&mut m, 1);
        remove_table_column(&mut m, 0);
        evaluate_table(&m, EN, &scope);
    }
}
