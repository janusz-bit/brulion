//! Property tests of the calc parsers: numbers and tables round-trip, and no input (notes come
//! from anywhere) makes the engine panic or disagree with itself.

mod common;

use brulion_calc::{
    NumberFormatOptions, Scope, SortOrder, TableAlign, TableModel, TableSortOptions, evaluate_calc,
    evaluate_inline, evaluate_table, find_calc_blocks, find_tables, format_fixed, format_number,
    page_scope, parse_locale_number, parse_table, serialize_table, sort_table_text,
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
}
