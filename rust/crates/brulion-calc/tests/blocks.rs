//! Calc blocks and inline calculations (docs/SYNTAX.md §9; `tests/core/calc/tst_calc_blocks.cpp`).

mod common;

use std::time::{Duration, Instant};

use brulion_calc::{Scope, Value, evaluate_calc, evaluate_inline};
use common::{EN, PL, inl, inl_in, inl_with, last, last_in, nb, results, results_in, show};

// --- spec example -----------------------------------------------------------------------

#[test]
fn spec_example() {
    let src = "cena = 12.50\nilość = 4\ncena * ilość\nrabat = 15%\nans - rabat\n5 km to mi\n20% of 150\nsum";
    assert_eq!(
        results(src),
        ["12,5", "4", "50", "15%", "42,5", "3,11 mi", "30", "139"]
    );
}

#[test]
fn reports_assigned_and_numeric() {
    let mut scope = Scope::default();
    let lines = evaluate_calc("ilość = 4\n5 km to mi\n10% + 5%", &mut scope, PL);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].line, 0);
    assert_eq!(lines[0].input, "ilość = 4");
    assert_eq!(lines[0].value, "4");
    assert_eq!(lines[0].assigned, "ilość");
    assert_eq!(lines[0].numeric, Some(4.0));
    assert!((lines[1].numeric.unwrap() - 3.1068559611866697).abs() < 1e-12);
    assert!((lines[2].numeric.unwrap() - 0.15).abs() < 1e-12);
    assert!(lines[1].assigned.is_empty());
}

#[test]
fn one_per_line_any_line_ending() {
    let mut scope = Scope::default();
    let lines = evaluate_calc("1 + 1\r\n\r\n# c\r2\n", &mut scope, PL);
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[0].value, "2");
    assert_eq!(lines[1].input, "");
    assert_eq!(lines[2].input, "# c");
    assert!(lines[2].value.is_empty() && lines[2].error.is_empty());
    assert_eq!(lines[3].value, "2");
    assert_eq!(lines[3].line, 3);
    assert_eq!(lines[4].input, "");
}

#[test]
fn empty_source() {
    let mut scope = Scope::default();
    let lines = evaluate_calc("", &mut scope, PL);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].line, 0);
    assert!(!lines[0].has_value() && !lines[0].has_error());
    assert!(scope.is_empty());
}

// --- variables ----------------------------------------------------------------------------

#[test]
fn unicode_identifiers() {
    assert_eq!(
        results("ilość = 4\nżółć = 3\nżółć * ilość"),
        ["4", "3", "12"]
    );
    assert_eq!(last("цена = 5\nцена * 2"), "10");
    assert_eq!(last("α = 2\nα^3"), "8");
    assert_eq!(last("cena_netto = 100\ncena_netto * 1,23"), "123");
    assert_eq!(last("ZAŻÓŁĆ = 1\nzażółć = 2\nZAŻÓŁĆ + zażółć * 10"), "21");
    // NFC: a decomposed name is the same variable as the composed one.
    assert_eq!(last("ilość = 7\nilość"), "7");
}

#[test]
fn scope_is_updated() {
    let mut scope = Scope::default();
    evaluate_calc("ilość = 4\nżółć = ilość * 2", &mut scope, PL);
    assert_eq!(scope.number("ilość"), Some(4.0));
    assert_eq!(scope.number("żółć"), Some(8.0));
    assert_eq!(scope.number("ans"), Some(8.0));
    assert_eq!(scope.names(), ["ans", "ilość", "żółć"]);
}

#[test]
fn unknown_variables() {
    assert_eq!(
        last("brak_zmiennej + 1"),
        "!Nieznana zmienna: brak_zmiennej"
    );
    assert_eq!(last("zażółć + 1"), "!Nieznana zmienna: zażółć");
    assert_eq!(last_in("zażółć + 1", EN), "!Unknown variable: zażółć");
}

#[test]
fn uses_given_scope() {
    let mut scope = Scope::default();
    scope.set("x", Value::number(21.0));
    scope.set("cena_netto", Value::number(10.0));
    let mut copy = scope.clone();
    let lines = evaluate_calc("x * 2\ncena_netto + 1\nx = 1", &mut copy, PL);
    assert_eq!(lines[0].value, "42");
    assert_eq!(lines[1].value, "11");
    assert_eq!(lines[2].value, "1");
    assert_eq!(scope.number("x"), Some(21.0)); // copies are independent
    assert_eq!(copy.number("x"), Some(1.0));
}

#[test]
fn ans() {
    assert_eq!(
        results("2 + 3\nans * 2\nrate = 10%\nans + 1"),
        ["5", "10", "10%", "11"]
    );
    assert_eq!(last("ans"), "!Nieznana zmienna: ans");
    assert_eq!(
        results("2\nbłąd +\nans"),
        ["2", "!Niedokończone wyrażenie", "2"]
    );
}

#[test]
fn user_functions() {
    let mut scope = Scope::default();
    let lines = evaluate_calc(
        "f(x) = x^2\nf(4)\nbrutto(netto) = netto * 1,23\nbrutto(100)\ng(a; b) = a - b\ng(5; 2)",
        &mut scope,
        PL,
    );
    let values: Vec<String> = lines.iter().map(show).collect();
    assert_eq!(
        values,
        ["f(x)", "16", "brutto(netto)", "123", "g(a, b)", "3"]
    );
    assert_eq!(lines[0].assigned, "f");
    assert!(scope.value("f").is_function());
    assert_eq!(last("f(x) = x\nf(1, 2)"), "!Za dużo argumentów funkcji f");
    assert_eq!(last("f(x, y) = x\nf(1)"), "!Za mało argumentów funkcji f");
    assert_eq!(last("stała() = 42\nstała()"), "42");
    assert_eq!(last("k = 3\nf(x) = x * k\nk = 4\nf(2)"), "8"); // globals are read at call time
    assert_eq!(last("f(x) = x * 2\ng = f\ng(21)"), "42");
}

#[test]
fn several_statements() {
    let mut scope = Scope::default();
    let lines = evaluate_calc("a = 1; b = 2\na + b\nc = round(2,5; 0)", &mut scope, PL);
    assert_eq!(show(&lines[0]), "2");
    assert_eq!(lines[0].assigned, "b");
    assert_eq!(show(&lines[1]), "3");
    assert_eq!(show(&lines[2]), "3");
    assert_eq!(scope.number("a"), Some(1.0));
    assert_eq!(scope.number("c"), Some(3.0));
}

#[test]
fn variables_shadow_keywords() {
    assert_eq!(results("total = 100\ntotal"), ["100", "100"]);
    assert_eq!(results("h = 2\nm = 3\nh * m"), ["2", "3", "6"]); // not hour·metre
    assert_eq!(last("pi = 3\npi * 2"), "6");
    assert_eq!(last("to = 5"), "!Nie można przypisać do „to”");
    assert_eq!(last("mod(x) = x"), "!Nie można przypisać do „mod”");
}

// --- labels and comments ------------------------------------------------------------------

#[test]
fn labels() {
    let mut scope = Scope::default();
    let lines = evaluate_calc(
        "Czynsz: 1800 zł\nPrąd i gaz: 245,50 zł\nRazem:",
        &mut scope,
        PL,
    );
    assert_eq!(lines[0].label, "Czynsz");
    assert_eq!(lines[0].value, "1800 zł");
    assert_eq!(lines[1].label, "Prąd i gaz");
    assert_eq!(lines[1].value, "245,50 zł");
    assert_eq!(lines[2].label, "Razem");
    assert_eq!(lines[2].value, "2045,50 zł");
}

#[test]
fn labels_with_apostrophes() {
    let mut scope = Scope::default();
    let lines = evaluate_calc("Jan's share: 50\nMom's gift: 20 zł\nRazem:", &mut scope, PL);
    assert_eq!(lines[0].label, "Jan's share");
    assert_eq!(lines[0].value, "50");
    assert_eq!(lines[1].label, "Mom's gift");
    assert_eq!(lines[1].value, "20 zł");
    assert_eq!(lines[2].value, "70 zł"); // the only currency in the group labels the sum
}

#[test]
fn labels_starting_with_supplementary_letters() {
    // UTF-16: a letter outside the BMP is a surrogate pair (v1 matched \p{L} by code point).
    let mut scope = Scope::default();
    let lines = evaluate_calc("𝒜: 5\n𝒜 = 2\n𝒜 * 3", &mut scope, PL);
    assert_eq!(lines[0].label, "𝒜");
    assert_eq!(lines[0].value, "5");
    assert_eq!(lines[1].assigned, "𝒜");
    assert_eq!(lines[2].value, "6");
}

#[test]
fn labels_with_assignments_and_keywords() {
    let mut scope = Scope::default();
    let lines = evaluate_calc(
        "Koszt (stały): k = 50\nWynik: k * 2\nSuma: sum",
        &mut scope,
        PL,
    );
    assert_eq!(lines[0].label, "Koszt (stały)");
    assert_eq!(lines[0].value, "50");
    assert_eq!(lines[0].assigned, "k");
    assert_eq!(lines[1].label, "Wynik");
    assert_eq!(lines[1].value, "100");
    assert!(lines[1].assigned.is_empty());
    assert_eq!(lines[2].label, "Suma");
    assert_eq!(lines[2].value, "150");
}

#[test]
fn not_labels() {
    assert_eq!(last("a = 5\na > 1 ? 2 : 3"), "2");
    assert_eq!(last("a = 0\nWynik: a > 1 ? 2 : 3"), "3");
    let mut scope = Scope::default();
    assert!(evaluate_calc("2026: 1", &mut scope, PL)[0].label.is_empty());
    assert!(
        evaluate_calc("x == 1 : 2", &mut scope, PL)[0]
            .label
            .is_empty()
    );
    assert!(
        evaluate_calc("\"a: b\"", &mut scope, PL)[0]
            .label
            .is_empty()
    );
}

#[test]
fn label_without_expression() {
    let mut scope = Scope::default();
    let lines = evaluate_calc("Notatka:", &mut scope, PL);
    assert_eq!(lines[0].label, "Notatka");
    assert!(!lines[0].has_value() && !lines[0].has_error());
}

#[test]
fn comments() {
    assert_eq!(
        results("# Rachunki\n// Notatka\n2 + 2 # cztery\n3 * 3 // dziewięć\nconcat(\"#\", \"x\")"),
        ["", "", "4", "9", "#x"]
    );
    assert_eq!(results("  # wcięty komentarz\n5"), ["", "5"]);
}

// --- aggregates ---------------------------------------------------------------------------

#[test]
fn aggregates() {
    assert_eq!(
        results("10\n20\nsuma\navg\nrazem\nŚrednia\ntotal\naverage\nmean"),
        ["10", "20", "30", "15", "30", "15", "30", "15", "15"]
    );
}

#[test]
fn groups_reset_at_blank_lines() {
    assert_eq!(results("10\n20\n\n5\nsum"), ["10", "20", "", "5", "5"]);
    assert_eq!(results("10\n   \n5\nsum"), ["10", "", "5", "5"]);
}

#[test]
fn aggregates_inside_expressions() {
    assert_eq!(
        results("100\n200\nvat = suma * 23%\nsum"),
        ["100", "200", "69", "369"]
    );
}

#[test]
fn empty_groups() {
    assert_eq!(last("sum"), "0");
    assert_eq!(last("avg"), "!Brak wartości liczbowych");
    assert_eq!(last("# x\nśrednia"), "!Brak wartości liczbowych");
    assert_eq!(last_in("avg", EN), "!No numeric values");
}

#[test]
fn aggregates_skip_non_results() {
    assert_eq!(last("10\nnope\n5%\ntrue\n\"x\"\n20\nsum"), "30");
    assert_eq!(last("10\nf(x) = x\n20\nsum"), "30");
}

#[test]
fn aggregates_with_units() {
    assert_eq!(last("1 km\n500 m\nsum"), "1,5 km");
    assert_eq!(last("1 km\n2\n3\nsum"), "5");
    assert_eq!(last("1 km\n2 kg\nsum"), "!Niezgodne jednostki");
    assert_eq!(last("2 h\n30 min\navg"), "1,25 h");
}

#[test]
fn aggregates_with_currencies() {
    assert_eq!(last("12 zł\n5,50 zł\n2\nsuma"), "19,50 zł");
    assert_eq!(last("12 zł\n5 EUR\nsuma"), "17");
    assert_eq!(last("12 zł\n5 EUR\n3 zł\nsuma"), "20"); // once mixed, always mixed
}

#[test]
fn aggregates_are_metered() {
    // Every `sum` line adds up the whole group above it: quadratic work that must be bounded
    // by the block's work budget (a synced note must not freeze the app).
    let block = "1\nsum\n".repeat(6000);
    let mut scope = Scope::default();
    let started = Instant::now();
    let lines = evaluate_calc(&block, &mut scope, PL);
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "aggregates must be charged to the work budget"
    );
    assert_eq!(lines[1].value, "1");
    assert_eq!(lines[199].value, "100");
    assert_eq!(lines[lines.len() - 2].error, "Obliczenie jest zbyt złożone");
    let mut fresh = Scope::default();
    assert_eq!(evaluate_calc("1\n2\nsum", &mut fresh, PL)[2].value, "3"); // a new call has a new budget
}

#[test]
fn assigned_aggregate() {
    let mut scope = Scope::default();
    let lines = evaluate_calc("1\n2\nx = sum\nx * 10\nsum", &mut scope, PL);
    let values: Vec<String> = lines.iter().map(show).collect();
    assert_eq!(values, ["1", "2", "3", "30", "33"]);
    assert_eq!(scope.number("x"), Some(3.0));
}

// --- numbers and locales ------------------------------------------------------------------

#[test]
fn decimal_commas() {
    assert_eq!(
        results("12,5 * 2\nmax(1, 5)\n(12,5 + 1) * 2\nround(2,3456; 2)\nmax(1,5; 2,5)\nsqrt(2,25)"),
        ["25", "5", "27", "2,35", "2,5", "1,5"]
    );
    // 1.5 or 1 and 5? Never a guess (tst_calc_engine: decimalCommaInCalls).
    assert_eq!(
        last("max(1,5)"),
        "!Niejednoznaczny przecinek w max(…): ułamek zapisz z kropką, a argumenty rozdziel średnikiem"
    );
}

#[test]
fn thousands_separators() {
    assert_eq!(
        results("1 000 + 1\n12 345,5 * 2\n1 000 000,5"),
        ["1001".to_string(), nb("24_691"), nb("1_000_000,5")]
    );
    assert_eq!(last(&nb("12_345 + 0")), nb("12_345"));
    assert_eq!(last("12 345 + 0"), nb("12_345")); // thin space
    assert_eq!(last("2 3"), "!Nieoczekiwany fragment „3”");
}

#[test]
fn english_formatting() {
    assert_eq!(
        results_in("1,000 + 0.5\n12345.5 * 2\n5 > 3\n12,5 * 2", EN),
        ["1,000.5", "24,691", "true", "25"]
    );
    assert_eq!(last_in("1,000,000.5 * 2", EN), "2,000,001");
    assert_eq!(last_in("max(1, 000)", EN), "1"); // ',' separates arguments
    assert_eq!(
        last_in("max(1,000)", EN), // 1000, or 1 and 0?
        "!Ambiguous comma in max(…): write decimals with a dot or separate arguments with “;”"
    );
}

#[test]
fn special_values() {
    assert_eq!(
        results("1/3\n1/0\n0.1 + 0.2\n1e21\n5 > 3\n5 < 3\n\"abc\"\n-1/0"),
        [
            "0,3333333333",
            "∞",
            "0,3",
            "1e21",
            "prawda",
            "fałsz",
            "abc",
            "-∞"
        ]
    );
    assert_eq!(last("sqrt(-4)"), "!Argument poza dziedziną funkcji sqrt");
    assert_eq!(last("0/0"), "NaN");
}

#[test]
fn unicode_math() {
    assert_eq!(
        results("2 × 3\n6 ÷ 4\n5 − 2\n√16\n2³\nπ\n2 ≤ 3\n3 ≠ 3\n5 m²\n10⁻¹\n2 · 4\n∞"),
        [
            "6",
            "1,5",
            "3",
            "4",
            "8",
            "3,141592654",
            "prawda",
            "fałsz",
            "5 m²",
            "0,1",
            "8",
            "∞"
        ]
    );
}

// --- percentages --------------------------------------------------------------------------

#[test]
fn percentages() {
    let rows: &[(&str, String)] = &[
        ("100 + 10%", "110".to_string()),
        ("100 - 10%", "90".to_string()),
        ("100 + 5% + 5%", "110,25".to_string()),
        ("20% of 150", "30".to_string()),
        ("20% z 150", "30".to_string()),
        ("20% od 150", "30".to_string()),
        ("200 * 10%", "20".to_string()),
        ("15%", "15%".to_string()),
        ("10% + 5%", "15%".to_string()),
        ("50 as % of 200", "25%".to_string()),
        ("50 jako % z 200", "25%".to_string()),
        ("10 % 3", "1".to_string()),
        ("mod(10, 3)", "1".to_string()),
        ("x = 80\nx + (25%)", "100".to_string()),
        ("-10% of 50", "-5".to_string()),
        ("12,5%", "12,5%".to_string()),
        ("20% of 100 + 5", "25".to_string()),
        ("-10 % 3", "2".to_string()),
        ("100 + 10% - 5", "105".to_string()),
        ("5 km + 10%", "5,5 km".to_string()),
    ];
    for (source, expected) in rows {
        assert_eq!(last(source), *expected, "{source:?}");
    }
}

#[test]
fn percent_variables() {
    assert_eq!(
        results("vat = 23%\nnetto = 100\nnetto + vat\nvat of netto\nvat z netto\nnetto - vat"),
        ["23%", "100", "123", "23", "23", "77"]
    );
}

#[test]
fn percent_of_needs_a_percentage() {
    // `of`/`z`/`od` only follow a percentage (as in v1): "5 z 10" is not 50.
    assert_eq!(last("5 z 10"), "!Nieoczekiwany fragment „z”");
    assert_eq!(last("0.2 of 150"), "!Nieoczekiwany fragment „of”");
    assert_eq!(last("x = 2\nx od 3"), "!Nieoczekiwany fragment „od”");
    assert_eq!(last("(10% + 5%) of 200"), "30");
    assert_eq!(last("rabat = 15%\n-rabat z 200 zł"), "-30 zł");
    assert_eq!(last("z = 2\n3 z"), "6"); // a variable named z
}

// --- units --------------------------------------------------------------------------------

#[test]
fn units() {
    let rows: &[(&str, String)] = &[
        ("5 km to mi", "3,11 mi".to_string()),
        ("3 h + 20 min", "3,33 h".to_string()),
        ("2 kg in lb", "4,41 lb".to_string()),
        ("90 min to h", "1,5 h".to_string()),
        ("1500 m", "1500 m".to_string()),
        ("2 kg * 3 m / s^2", "6 N".to_string()),
        ("5 km na mi", "3,11 mi".to_string()),
        ("5 km w mi", "3,11 mi".to_string()),
        ("20°C to °F", "68°F".to_string()),
        ("3 godz + 30 minut", "3,5 h".to_string()),
        ("2 dni to godz", "48 h".to_string()),
        ("1 tydzień to dni", "7 d".to_string()),
        ("100 km / 2 h", "50 km/h".to_string()),
        ("10 m / 2 m", "5".to_string()),
        ("5 km + 2 kg", "!Niezgodne jednostki".to_string()),
        ("2 km + 3 m to cm", nb("200_300 cm")),
        ("120 km/h to m/s", "33,33 m/s".to_string()),
        ("60 mph to km/h", "96,56 km/h".to_string()),
        ("1 GiB to MB", "1073,74 MB".to_string()),
        ("2 kW * 3 h", "6 kWh".to_string()),
        ("1 kWh to kJ", "3600 kJ".to_string()),
        ("2 l + 500 ml", "2,5 l".to_string()),
        ("3 m * 4 m", "12 m²".to_string()),
        ("1 ha to m2", nb("10_000 m²")),
        ("300 K to °C", "26,85°C".to_string()),
        ("100 °F to C", "37,78°C".to_string()),
        ("20°C + 5°C", "25°C".to_string()),
        ("1 rok to dni", "365,25 d".to_string()),
        ("5 km to kg", "!Niezgodne jednostki".to_string()),
        ("5 to km", "!Niezgodne jednostki".to_string()),
        ("5 km to foo", "!„foo” nie jest jednostką".to_string()),
        ("5 cm in in", "1,97 in".to_string()),
        ("1 dag + 1 dkg", "2 dag".to_string()),
        ("sqrt(16 m²)", "4 m".to_string()),
        ("(3 m)^2", "9 m²".to_string()),
        ("2 km * 3 m", "0,006 km²".to_string()),
        ("1 m to km", "0,001 km".to_string()),
        ("4,2 m to km", "0,0042 km".to_string()),
        ("1 cm to km", "0,00001 km".to_string()),
        ("20 min to h", "0,33 h".to_string()),
        ("1 min to h", "0,017 h".to_string()),
        ("12345,678 m", nb("12_345,68 m")),
        ("2,005 kg", "2 kg".to_string()),
        ("-5 km to mi", "-3,11 mi".to_string()),
        ("1 GB / (10 MB/s)", "100 s".to_string()),
        ("5 a to m2", "500 m²".to_string()),
        ("1 ha to a", "100 a".to_string()),
        ("3 ar + 1 a", "4 a".to_string()),
        ("-2 a", "-2 a".to_string()),
        ("a + 1", "!Nieznana zmienna: a".to_string()),
        ("a = 2\n5 a", "10".to_string()),
        ("2 ha na a", "200 a".to_string()),
    ];
    for (source, expected) in rows {
        assert_eq!(last(source), *expected, "{source:?}");
    }
}

#[test]
fn english_units() {
    assert_eq!(last_in("5 km to mi", EN), "3.11 mi");
    assert_eq!(last_in("3 h + 20 min", EN), "3.33 h");
    assert_eq!(last_in("14 d to week", EN), "2 wk");
    assert_eq!(last_in("14 d to week", PL), "2 tydz.");
}

// --- currencies ---------------------------------------------------------------------------

#[test]
fn currencies() {
    let rows: &[(&str, String)] = &[
        ("12 zł + 5 zł", "17 zł".to_string()),
        ("12,50 zł * 3", "37,50 zł".to_string()),
        ("12 PLN + 5 PLN", "17 PLN".to_string()),
        ("12 zł + 5 PLN", "17 zł".to_string()),
        ("12 zł + 5 EUR", "17".to_string()),
        ("$12 + $5", "$17".to_string()),
        ("€10 * 1,5", "€15".to_string()),
        ("10 € + 2 €", "12 €".to_string()),
        ("£3 - £5", "-£2".to_string()),
        ("100 PLN - 10%", "90 PLN".to_string()),
        ("20% of 150 zł", "30 zł".to_string()),
        ("12 zł / kg * 2 kg", "24 zł".to_string()),
        ("12 zł/kg", "12 zł/kg".to_string()),
        (
            "100 USD to PLN",
            "!Przeliczanie walut nie jest obsługiwane".to_string(),
        ),
        (
            "5 zł in EUR",
            "!Przeliczanie walut nie jest obsługiwane".to_string(),
        ),
        ("1 000 zł * 12", nb("12_000 zł")),
        ("100 zł / 4 zł", "25".to_string()),
        ("PLN 12 + 3", "15 PLN".to_string()),
        ("10 CHF * 2", "20 CHF".to_string()),
        ("(1/3) zł", "0,33 zł".to_string()),
        ("1/3 zł", "0,33 zł".to_string()),
        ("1 / (3 zł)", "0,3333333333".to_string()),
    ];
    for (source, expected) in rows {
        assert_eq!(last(source), *expected, "{source:?}");
    }
}

#[test]
fn currencies_through_variables() {
    assert_eq!(
        results("x = 10 zł\nx * 3\ny = 2\nx * y"),
        ["10 zł", "30 zł", "2", "20 zł"]
    );
}

#[test]
fn currency_code_as_variable() {
    assert_eq!(last("EUR = 4,30\n100 EUR"), "430");
    assert_eq!(last("EUR = 4,30\nEUR 100"), "430");
}

// --- errors -------------------------------------------------------------------------------

#[test]
fn errors_never_throw() {
    for source in [
        "1 +", "(1", "2 3", ")", "@", "\"abc", "f(", "sin()", "1 = 2", "[1, 2", "{", "%", "√", "°",
        "$", "::", "to", "zł", "((((((", "]]]", "\\", "\u{0000}", "😀", "1e999", "x =", "= 5",
        "f(x) =", "a ? b", "1 ? 2 :", "km to", "[", "ąęść", "5 mod", "10 % % 3", "!", "2 ^ ^ 3",
        "--5", "jako % z", "20% z",
    ] {
        let mut scope = Scope::default();
        let lines = evaluate_calc(source, &mut scope, PL);
        assert_eq!(lines.len(), 1, "{source:?}");
        evaluate_inline(source, &Scope::default(), PL);
    }
}

#[test]
fn readable_syntax_errors() {
    assert_eq!(
        results("1 +\n(1\n2 3\nfoo(1)\n\"a\" * 2\n\"abc\n)\n@"),
        [
            "!Niedokończone wyrażenie",
            "!Brakuje nawiasu „)”",
            "!Nieoczekiwany fragment „3”",
            "!Nieznana funkcja: foo",
            "!Nie można zamienić „a” na liczbę",
            "!Brakuje cudzysłowu zamykającego",
            "!Nieoczekiwany fragment „)”",
            "!Nieoczekiwany fragment „@”"
        ]
    );
    assert_eq!(
        results_in("1 +\n(1", EN),
        ["!Unexpected end of expression", "!Missing “)”"]
    );
}

#[test]
fn continues_after_errors() {
    assert_eq!(
        results("x = 1\nbad +\nx + 1"),
        ["1", "!Niedokończone wyrażenie", "2"]
    );
}

#[test]
fn bare_units_show_nothing() {
    assert_eq!(results("zł\nkm\n$\nPLN"), ["", "", "", ""]);
}

#[test]
fn not_a_function() {
    assert_eq!(last("x = 2\nx(3)"), "!„x” nie jest funkcją");
    assert_eq!(last_in("x = 2\nx(3)", EN), "!“x” is not a function");
}

#[test]
fn strings_keep_whitespace() {
    assert_eq!(inl("\"a  b\""), "a  b");
    assert_eq!(last("s = \"zażółć   gęślą\"\ns"), "zażółć   gęślą");
    assert_eq!(inl("concat(\"x\", \"  \", \"y\")"), "x  y");
    assert_eq!(inl("concat(\"a\"; 1,5; \" \"; 2 km)"), "a1,5 2 km");
    assert_eq!(inl("concat(\"a\", 1, 5)"), "a15"); // ',' separates arguments without ';'
    assert_eq!(inl("'pojedyncze'"), "pojedyncze");
    assert_eq!(inl("\"cytat \\\" w środku\""), "cytat \" w środku");
    assert_eq!(inl("\"12\" * 2"), "24");
    assert_eq!(
        inl("\"$ffffff$\" + 1"),
        "!Nie można zamienić „$ffffff$” na liczbę"
    );
}

#[test]
fn lists() {
    assert_eq!(inl_in("[1000, 2500.5]", EN), "[1000, 2500.5]");
    assert_eq!(inl_in("[1000, 2500.5]", PL), "[1000; 2500,5]");
    assert_eq!(inl_in("[10000, 2]", PL), nb("[10_000; 2]"));
    assert_eq!(inl_in("12345", EN), "12,345");
    assert_eq!(inl("sum([1, 2, 3])"), "6");
    assert_eq!(
        inl("[1, 2] * 2"),
        "!Zakres lub lista może być tylko argumentem funkcji"
    );
    assert_eq!(inl("[]"), "[]");
}

// --- inline -------------------------------------------------------------------------------

#[test]
fn inline_with_scope() {
    let mut scope = Scope::default();
    scope.set("cena", Value::number(12.5));
    scope.set("ilość", Value::number(3.0));
    assert_eq!(inl_with("cena * 2", PL, &scope), "25");
    assert_eq!(inl("= 2 + 2"), "4");
    assert_eq!(inl_with("ilość * 2", EN, &scope), "6");
    assert_eq!(evaluate_inline("cena * 2", &scope, PL).numeric, Some(25.0));
}

#[test]
fn inline_empty() {
    for s in ["", "=", "   ", "= # komentarz"] {
        let r = evaluate_inline(s, &Scope::default(), PL);
        assert!(!r.has_value());
        assert!(!r.has_error());
    }
}

#[test]
fn inline_errors() {
    assert_eq!(inl("nope * 2"), "!Nieznana zmienna: nope");
    assert_eq!(inl_in("1 +", EN), "!Unexpected end of expression");
}

#[test]
fn inline_does_not_modify_scope() {
    let mut scope = Scope::default();
    scope.set("x", Value::number(1.0));
    let r = evaluate_inline("x = 5", &scope, PL);
    assert_eq!(r.value, "5");
    assert_eq!(r.assigned, "x");
    assert_eq!(inl_with("g(a) = a", PL, &scope), "g(a)");
    assert_eq!(scope.names(), ["x"]);
    assert_eq!(scope.number("x"), Some(1.0));
}

#[test]
fn inline_keeps_percent_and_currency() {
    let mut scope = Scope::default();
    evaluate_calc("rabat = 15%\nkwota = 10 zł", &mut scope, PL);
    assert_eq!(inl_with("100 - rabat", PL, &scope), "85");
    assert_eq!(inl_with("rabat", PL, &scope), "15%");
    assert_eq!(inl_with("kwota * 2", PL, &scope), "20 zł");
    let copy = scope.clone();
    assert_eq!(inl_with("kwota * 2", PL, &copy), "20 zł");
    assert_eq!(scope.formatted("rabat", PL), "15%");
    assert_eq!(scope.number("rabat"), Some(0.15));
}

#[test]
fn inline_has_no_aggregates() {
    let mut scope = Scope::default();
    scope.set("suma", Value::number(7.0));
    assert_eq!(inl_with("suma", PL, &scope), "7");
    assert_eq!(inl("sum(1, 2, 3)"), "6");
    assert_eq!(inl("sum"), "!Nieznana zmienna: sum");
}
