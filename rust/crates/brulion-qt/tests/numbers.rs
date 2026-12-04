//! Rows printed by Qt 6.12 (through the Qt oracle) that `brulion-diagram` and `brulion-calc` checked
//! their numbers with, before the functions moved here.

use brulion_qt::{number_e, number_f, number_g, string_to_i32, to_double};

#[test]
fn numbers_as_qt_writes_them() {
    // From the Qt oracle (QString::number).
    let g = [
        (1.5, "1.5"),
        (100.0, "100"),
        (1234567890125.0, "1.23456789013e+12"),
        (1234567890135.0, "1.23456789014e+12"),
        (0.0001, "0.0001"),
        (0.00001, "1e-05"),
        (1e12, "1e+12"),
        (1e11, "100000000000"),
        (123456789012.5, "123456789013"),
        (0.1, "0.1"),
        (33.333333333333336, "33.3333333333"),
        (-0.0, "0"),
        (2e-7, "2e-07"),
    ];
    for (v, text) in g {
        assert_eq!(number_g(v, 12), text, "{v}");
    }
    let f = [
        (0.25, 1, "0.3"),
        (0.75, 1, "0.8"),
        (12.35, 1, "12.3"),
        (12.5, 0, "13"),
        (13.5, 0, "14"),
        (-0.4, 0, "-0"),
        (-0.04, 1, "-0.0"),
        (0.0, 1, "0.0"),
        (-0.0, 2, "0.00"),
        (99.95, 1, "100.0"),
        (0.005, 2, "0.01"),
    ];
    for (v, p, text) in f {
        assert_eq!(number_f(v, p), text, "{v} {p}");
    }
}

#[test]
fn strings_to_numbers_as_qt_reads_them() {
    let ok = [
        ("42", 42.0),
        (" 42 ", 42.0),
        ("1e3", 1000.0),
        ("+5", 5.0),
        ("-.5", -0.5),
        ("5.", 5.0),
        ("\u{a0}42", 42.0),
    ];
    for (text, v) in ok {
        assert_eq!(to_double(text), Some(v), "{text}");
    }
    assert!(to_double("inf").is_some_and(f64::is_infinite));
    assert!(to_double("nan").is_some_and(f64::is_nan));
    for text in [
        "Infinity", "0x10", "1,5", "1 000", "١٢", "1e400", "1e-400", "12abc", "", "4.2e", "--1",
    ] {
        assert_eq!(to_double(text), None, "{text}");
    }
    let ints = [
        ("42", Some(42)),
        (" 42 ", Some(42)),
        ("+7", Some(7)),
        ("-3", Some(-3)),
        ("4x", None),
        ("", None),
        ("99999999999", None),
        ("0x10", None),
        ("012", Some(12)),
        ("١", None),
    ];
    for (text, v) in ints {
        assert_eq!(string_to_i32(text), v, "{text}");
    }
}

#[test]
fn calc_rows_fixed_and_exponential() {
    let rows: &[(f64, usize, &str, &str)] = &[
        (0.125, 0, "0", "1e-01"),
        (0.125, 1, "0.1", "1.3e-01"),
        (0.125, 2, "0.13", "1.25e-01"),
        (0.125, 9, "0.125000000", "1.250000000e-01"),
        (2.5, 0, "3", "3e+00"),
        (2.5, 2, "2.50", "2.50e+00"),
        (0.5, 0, "1", "5e-01"),
        (1.5, 0, "2", "2e+00"),
        (3.5, 0, "4", "4e+00"),
        (0.0625, 1, "0.1", "6.3e-02"),
        (0.0625, 3, "0.063", "6.250e-02"),
        (1.005, 2, "1.00", "1.00e+00"),
        (2.675, 2, "2.67", "2.67e+00"),
        (1e-7, 9, "0.000000100", "1.000000000e-07"),
        (123456789.125, 2, "123456789.13", "1.23e+08"),
        (123456789.125, 9, "123456789.125000000", "1.234567891e+08"),
        (9.5, 0, "10", "1e+01"),
        (99.95, 1, "100.0", "1.0e+02"),
        (-2.5, 0, "-3", "-3e+00"),
    ];
    for &(v, p, f, e) in rows {
        assert_eq!(number_f(v, p), f, "{v} f {p}");
        assert_eq!(number_e(v, p), e, "{v} e {p}");
    }
    assert_eq!(to_double("1e400"), None);
    assert_eq!(to_double("1e-400"), None);
    assert_eq!(to_double(" 12"), Some(12.0));
    assert_eq!(to_double("12."), Some(12.0));
    assert_eq!(to_double(".5"), Some(0.5));
    assert_eq!(to_double("0e5"), Some(0.0));
    // (brulion-calc's own copy refused "inf"; Qt reads it — the oracle says so — and calc never
    // passes it one.)
    assert!(to_double("inf").is_some_and(f64::is_infinite));
}
