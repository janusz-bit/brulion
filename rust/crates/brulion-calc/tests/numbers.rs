//! Number formatting and parsing (`tests/core/calc/tst_calc_numbers.cpp`).

mod common;

use brulion_calc::{
    Currency, NumberFormatOptions, Scope, currency_code, evaluate_calc, format_fixed, format_money,
    format_number, format_unit_number, parse_locale_number, strip_inline_markup,
};
use common::{DE, EN, PL, nb};

const GROUPED: NumberFormatOptions = NumberFormatOptions { grouping: true };

fn currency(code: &str, symbol: &str, prefix: bool) -> Currency {
    Currency {
        code: code.into(),
        symbol: symbol.into(),
        prefix,
    }
}

#[test]
fn format_number_rows() {
    let rows: &[(&str, f64, String, &str)] = &[
        ("0", 0.0, "0".into(), "0"),
        ("-0", -0.0, "0".into(), "0"),
        ("5", 5.0, "5".into(), "5"),
        ("0.5", 0.5, "0,5".into(), "0.5"),
        ("1/3", 1.0 / 3.0, "0,3333333333".into(), "0.3333333333"),
        ("2/3", 2.0 / 3.0, "0,6666666667".into(), "0.6666666667"),
        ("0.1+0.2", 0.1 + 0.2, "0,3".into(), "0.3"),
        ("1.1*3", 1.1 * 3.0, "3,3".into(), "3.3"),
        ("1234", 1234.0, "1234".into(), "1,234"),
        ("9999", 9999.0, "9999".into(), "9,999"),
        ("10000", 10000.0, nb("10_000"), "10,000"),
        ("12345.678", 12345.678, nb("12_345,678"), "12,345.678"),
        (
            "-1234567.891",
            -1234567.891,
            nb("-1_234_567,891"),
            "-1,234,567.891",
        ),
        (
            "123456789012",
            123456789012.0,
            nb("123_456_789_012"),
            "123,456,789,012",
        ),
        (
            "mile",
            3.1068559611866697,
            "3,106855961".into(),
            "3.106855961",
        ),
        ("9.99999999999", 9.99999999999, "10".into(), "10"),
        ("1e-6", 0.000001, "0,000001".into(), "0.000001"),
        ("0.05", 0.05, "0,05".into(), "0.05"),
        ("1000", 1000.0, "1000".into(), "1,000"),
        ("1e-7", 1e-7, "1e-7".into(), "1e-7"),
        ("-1.25e-7", -1.25e-7, "-1,25e-7".into(), "-1.25e-7"),
        ("1e15", 1e15, "1e15".into(), "1e15"),
        ("1.5e21", 1.5e21, "1,5e21".into(), "1.5e21"),
        (
            "999999999999999",
            999999999999999.0,
            nb("999_999_999_999_999"),
            "999,999,999,999,999",
        ),
    ];
    for (name, value, pl, en) in rows {
        assert_eq!(format_number(*value, PL, GROUPED), *pl, "{name} pl");
        assert_eq!(format_number(*value, EN, GROUPED), *en, "{name} en");
        assert_eq!(format_number(*value, DE, GROUPED), *pl, "{name} de"); // a decimal comma, grouped by spaces
    }
}

#[test]
fn format_non_finite() {
    assert_eq!(format_number(f64::NAN, PL, GROUPED), "NaN");
    assert_eq!(format_number(f64::INFINITY, PL, GROUPED), "∞");
    assert_eq!(format_number(f64::NEG_INFINITY, EN, GROUPED), "-∞");
}

#[test]
fn format_without_grouping() {
    let plain = NumberFormatOptions { grouping: false };
    assert_eq!(format_number(12345.5, EN, plain), "12345.5");
    assert_eq!(format_number(12345.5, PL, plain), "12345,5");
}

#[test]
fn format_fixed_values() {
    assert_eq!(format_fixed(12.5, 2, PL, GROUPED), "12,50");
    assert_eq!(format_fixed(12345.5, 2, PL, GROUPED), nb("12_345,50"));
    assert_eq!(format_fixed(-0.001, 2, PL, GROUPED), "0,00");
    assert_eq!(format_fixed(f64::INFINITY, 2, PL, GROUPED), "∞");
    assert_eq!(format_fixed(0.125, 2, EN, GROUPED), "0.13"); // ties round up like JS toFixed
}

#[test]
fn format_unit_number_rows() {
    let rows: &[(&str, f64, String, &str)] = &[
        ("miles", 3.106855961, "3,11".into(), "3.11"),
        ("hours", 10.0 / 3.0, "3,33".into(), "3.33"),
        ("trimmed", 1.5, "1,5".into(), "1.5"),
        ("integer", 48.0, "48".into(), "48"),
        ("rounds to integer", 2.999, "3".into(), "3"),
        ("negative", -3.106855961, "-3,11".into(), "-3.11"),
        ("grouped", 12345.678, nb("12_345,68"), "12,345.68"),
        ("below one", 1.0 / 3.0, "0,33".into(), "0.33"),
        ("small", 0.0042, "0,0042".into(), "0.0042"),
        ("small rounded", 0.0166666, "0,017".into(), "0.017"),
        ("zero", 0.0, "0".into(), "0"),
        ("negative zero", -0.001 * 0.0, "0".into(), "0"),
        ("huge", 1.5e21, "1,5e21".into(), "1.5e21"),
    ];
    for (name, value, pl, en) in rows {
        assert_eq!(format_unit_number(*value, PL, GROUPED), *pl, "{name} pl");
        assert_eq!(format_unit_number(*value, EN, GROUPED), *en, "{name} en");
    }
}

#[test]
fn unit_values_keep_precision() {
    // Only the display is rounded: 5 km to mi and back is 5 km again.
    let mut scope = Scope::default();
    let lines = evaluate_calc("d = 5 km to mi\nd\nd to km", &mut scope, PL);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[1].value, "3,11 mi");
    assert_eq!(lines[2].value, "5 km");
}

#[test]
fn format_money_values() {
    let pln = currency("PLN", "zł", false);
    let usd = currency("USD", "$", true);
    let eur = currency("EUR", "€", false);
    assert_eq!(format_money(17.0, &pln, PL, GROUPED), "17 zł");
    assert_eq!(format_money(12.5, &pln, PL, GROUPED), "12,50 zł");
    assert_eq!(format_money(1.0 / 3.0, &pln, PL, GROUPED), "0,33 zł");
    assert_eq!(format_money(17.0, &usd, EN, GROUPED), "$17");
    assert_eq!(format_money(-5.5, &usd, EN, GROUPED), "-$5.50");
    assert_eq!(format_money(1234.5, &eur, EN, GROUPED), "1,234.50 €");
    assert_eq!(format_money(25000.0, &pln, PL, GROUPED), nb("25_000 zł"));
    assert_eq!(format_money(0.999, &pln, PL, GROUPED), "1 zł");
}

#[test]
fn half_a_grosz_rounds_as_written() {
    // 20,70 zł · 5 % is 1,035 zł; the double is a hair below it (1.03499999999999992): the
    // grosz must not go, and what is shown agrees with round().
    let pln = currency("PLN", "zł", false);
    let usd = currency("USD", "$", true);
    let eur = currency("EUR", "€", false);
    assert_eq!(format_money(1.035, &pln, PL, GROUPED), "1,04 zł");
    assert_eq!(format_money(1.005, &pln, PL, GROUPED), "1,01 zł");
    assert_eq!(format_money(8.325, &pln, PL, GROUPED), "8,33 zł");
    assert_eq!(format_money(10.075, &pln, PL, GROUPED), "10,08 zł");
    assert_eq!(format_money(1.0349, &pln, PL, GROUPED), "1,03 zł");
    // A product one unit in the last place below its decimal value: 0.22499999999999998.
    assert_eq!(format_money(0.75 * 0.3, &pln, PL, GROUPED), "0,23 zł");
    // Away from zero, as round() rounds a negative half.
    assert_eq!(format_money(-1.035, &pln, PL, GROUPED), "-1,04 zł");
    assert_eq!(format_money(-0.125, &usd, EN, GROUPED), "-$0.13");
    // The same in every number format.
    assert_eq!(format_money(1.035, &usd, EN, GROUPED), "$1.04");
    assert_eq!(format_money(1.035, &eur, DE, GROUPED), "1,04 €");
    assert_eq!(
        format_money(12345.675, &pln, PL, GROUPED),
        nb("12_345,68 zł")
    );
    assert_eq!(format_money(12345.675, &usd, EN, GROUPED), "$12,345.68");
    assert_eq!(
        format_money(12345.675, &eur, DE, GROUPED),
        nb("12_345,68 €")
    );
    // A whole amount, or whole cents, a hair off in binary stays as written: 110.00000000000001,
    // 434.99999999999994, 0.30000000000000004, 0.19999999999999998.
    assert_eq!(format_money(100.0 * 1.1, &pln, PL, GROUPED), "110 zł");
    assert_eq!(format_money(4.35 * 100.0, &pln, PL, GROUPED), "435 zł");
    assert_eq!(format_money(0.1 + 0.2, &pln, PL, GROUPED), "0,30 zł");
    assert_eq!(format_money(0.3 - 0.1, &pln, PL, GROUPED), "0,20 zł");

    let values = |source: &str, locale| -> Vec<String> {
        evaluate_calc(source, &mut Scope::default(), locale)
            .into_iter()
            .map(|line| line.value)
            .collect()
    };
    assert_eq!(
        values(
            "20,70 zł * 5%\n4,30 zł + 5%\n5% z 2,90 zł\n42,30 zł * 5%\n0,75 zł * 0,3\n\
             -20,70 zł * 5%\nround(20,70 zł * 5%; 2)\n100 zł + 10%\n4,35 zł * 100",
            PL
        ),
        [
            "1,04 zł",
            "4,52 zł",
            "0,15 zł",
            "2,12 zł",
            "0,23 zł",
            "-1,04 zł",
            "1,04 zł",
            "110 zł",
            "435 zł"
        ]
    );
    assert_eq!(
        values("$20.70 * 5%\n$0.75 * 0.3\n-$0.125", EN),
        ["$1.04", "$0.23", "-$0.13"]
    );
    assert_eq!(
        values("20,70 € * 5%\n0,75 € * 0,3", DE),
        ["1,04 €", "0,23 €"]
    );
}

#[test]
fn round_rounds_the_number_shown() {
    // 0,75 · 0,3 is 0.22499999999999998 and shows as 0,225; 1,15 · 3 is 3.4499999999999997 and
    // shows as 3,45: round() rounds what is shown, in every language's words.
    let values = |source: &str, locale| -> Vec<String> {
        evaluate_calc(source, &mut Scope::default(), locale)
            .into_iter()
            .map(|line| line.value)
            .collect()
    };
    assert_eq!(
        values(
            "0,75 * 0,3\nround(0,75 * 0,3; 2)\nround(-0,75 * 0,3; 2)\n1,15 * 3\n\
             zaokr(1,15 * 3; 1)\nround(0,75 zł * 0,3; 2)",
            PL
        ),
        ["0,225", "0,23", "-0,23", "3,45", "3,5", "0,23 zł"]
    );
    assert_eq!(values("round(0.75 * 0.3, 2)", EN), ["0.23"]);
    assert_eq!(values("runden(0,75 * 0,3; 2)", DE), ["0,23"]);
    // A sum a hair above its decimal value: round() gives that value itself, at any place.
    let lines = evaluate_calc(
        "round(0,1 + 0,2; 2)\nround(0,1 + 0,2; 15)\nround(4,35 * 100; 2)",
        &mut Scope::default(),
        PL,
    );
    let numbers: Vec<Option<f64>> = lines.iter().map(|line| line.numeric).collect();
    assert_eq!(numbers, [Some(0.3), Some(0.3), Some(435.0)]);
}

#[test]
fn parse_rows() {
    let rows: &[(&str, String, f64)] = &[
        ("int", "12".into(), 12.0),
        ("comma", "12,5".into(), 12.5),
        ("dot", "12.5".into(), 12.5),
        ("minus", "-3".into(), -3.0),
        ("unicode minus", "−5".into(), -5.0),
        ("plus", "+7".into(), 7.0),
        (",5", ",5".into(), 0.5),
        ("1e3", "1e3".into(), 1000.0),
        ("1,5e3", "1,5e3".into(), 1500.0),
        ("space group", "12 000".into(), 12000.0),
        ("nbsp group", nb("12_000"), 12000.0),
        ("group + decimals", "12 000,25".into(), 12000.25),
        ("dot groups + comma", "1.234,56".into(), 1234.56),
        ("dot groups", "1.000.000".into(), 1000000.0),
        ("bold", "**12**".into(), 12.0),
        ("code", "`7`".into(), 7.0),
    ];
    for (name, text, value) in rows {
        let parsed = parse_locale_number(text, PL);
        assert_eq!(parsed.map(|p| p.value), Some(*value), "{name}");
    }
}

#[test]
fn parse_by_locale() {
    let value = |text: &str, locale| parse_locale_number(text, locale).map(|p| p.value);
    assert_eq!(value("1,234", PL), Some(1.234));
    assert_eq!(value("1,234", DE), Some(1.234));
    assert_eq!(value("1,234", EN), Some(1234.0));
    assert_eq!(value("1,234.56", EN), Some(1234.56));
    assert_eq!(value("1,234,567", EN), Some(1234567.0));
    assert_eq!(value("12,5", EN), Some(12.5));
}

#[test]
fn parse_currencies() {
    let p = parse_locale_number("1 234,50 zł", PL).unwrap();
    assert_eq!(p.value, 1234.5);
    assert_eq!(p.currency, currency("PLN", "zł", false));
    let p = parse_locale_number("€12.50", PL).unwrap();
    assert_eq!(p.value, 12.5);
    assert_eq!(p.currency, currency("EUR", "€", true));
    assert_eq!(
        parse_locale_number("12 PLN", PL).unwrap().currency.code,
        "PLN"
    );
    assert_eq!(
        parse_locale_number("PLN 12", PL).unwrap().currency,
        currency("PLN", "PLN", true)
    );
    assert_eq!(parse_locale_number("-12,50 zł", PL).unwrap().value, -12.5);
    let p = parse_locale_number("-$5", PL).unwrap();
    assert_eq!(p.value, -5.0);
    assert_eq!(p.currency, currency("USD", "$", true));
    assert_eq!(parse_locale_number("$-5", PL).unwrap().value, -5.0);
    assert_eq!(
        parse_locale_number("7 CHF", PL).unwrap().currency.code,
        "CHF"
    );
    assert_eq!(parse_locale_number("£3", PL).unwrap().currency.code, "GBP");
}

#[test]
fn parse_percent() {
    let p = parse_locale_number("23%", PL).unwrap();
    assert!(p.percent);
    assert_eq!(p.value, 0.23);
    assert!(!p.currency.is_valid());
    let v = parse_locale_number("12,5 %", PL).unwrap().value;
    assert!((v - 0.125).abs() < 1e-12);
}

#[test]
fn parse_rejects() {
    for text in [
        "", "   ", "abc", "12 abc", "1 2", "5 zł 3", "zł", "1,2,3", "12..5", "--5", "1 0000",
        "0x1F", "ąę", "1e", "%", ".",
    ] {
        assert_eq!(parse_locale_number(text, PL), None, "{text:?}");
    }
}

#[test]
fn strip_markup() {
    assert_eq!(strip_inline_markup("**_12_**"), "12");
    assert_eq!(strip_inline_markup("~~usunięte~~"), "usunięte");
    assert_eq!(strip_inline_markup("a*b"), "a*b");
    assert_eq!(strip_inline_markup("  **żółć**  "), "żółć");
    assert_eq!(strip_inline_markup("**"), "**");
}

#[test]
fn currency_codes() {
    assert_eq!(currency_code("zł"), "PLN");
    assert_eq!(currency_code("€"), "EUR");
    assert_eq!(currency_code("$"), "USD");
    assert_eq!(currency_code("£"), "GBP");
    assert_eq!(currency_code("CHF"), "CHF");
    assert!(currency_code("zl").is_empty());
    assert!(currency_code("pln").is_empty());
}
