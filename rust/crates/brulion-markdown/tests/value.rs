//! `Value`'s conversions against what Qt 6.12's `QVariant` gives (an oracle program's output).

use brulion_markdown::{Value, qt_number};
use jiff::civil::{date, datetime};

#[test]
fn qt_number_rows() {
    let rows: &[(f64, &str)] = &[
        (0.1, "0.1"),
        (1e20, "1e+20"),
        (100000.0, "1e+05"),
        (10000.0, "10000"),
        (1234567.0, "1234567"),
        (1e-5, "1e-05"),
        (0.0001, "0.0001"),
        (3.0, "3"),
        (1e16, "1e+16"),
        (123456789012345678.0, "123456789012345680"),
        (-2.5, "-2.5"),
        (0.0, "0"),
        (1.5e300, "1.5e+300"),
        (f64::INFINITY, "inf"),
    ];
    for &(d, want) in rows {
        assert_eq!(qt_number(d), want, "{d}");
    }
}

#[test]
fn to_qstring_like_qvariant() {
    let rows: Vec<(Value, &str)> = vec![
        (Value::Null, ""),
        (Value::Bool(true), "true"),
        (Value::Int(42), "42"),
        (Value::String("a,b".into()), "a,b"),
        (Value::StringList(vec!["a".into()]), "a"),
        (Value::StringList(vec!["a".into(), "b".into()]), ""),
        (Value::List(vec![Value::String("a".into())]), ""),
        (Value::Date(date(2026, 1, 2)), "2026-01-02"),
        (
            Value::DateTime(datetime(2026, 1, 2, 3, 4, 5, 600_000_000)),
            "2026-01-02T03:04:05.600",
        ),
    ];
    for (v, want) in rows {
        assert_eq!(v.to_qstring(), want, "{v:?}");
    }
}

#[test]
fn to_string_list_like_qvariant() {
    let s = |x: &str| x.to_string();
    let rows: Vec<(Value, Vec<String>)> = vec![
        (Value::Null, vec![]),
        (Value::Bool(true), vec![]),
        (Value::String(s("a,b")), vec![s("a,b")]),
        (
            Value::StringList(vec![s("a"), s("b")]),
            vec![s("a"), s("b")],
        ),
        (
            Value::List(vec![
                Value::String(s("a")),
                Value::Int(3),
                Value::Bool(true),
                Value::Null,
            ]),
            vec![s("a"), s("3"), s("true"), s("")],
        ),
        (
            Value::List(vec![Value::List(vec![Value::String(s("a"))])]),
            vec![],
        ),
    ];
    for (v, want) in rows {
        assert_eq!(v.to_string_list(), want, "{v:?}");
    }
}
