//! Property tests: what is written is read back, whatever the text.

use brulion_qsettings::ini::{
    escaped_string, escaped_value, unescape_string_list, unescaped_key, unescaped_value,
};
use brulion_qsettings::{LineEnding, Settings, Value};
use proptest::prelude::*;

fn any_text() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            // U+FEFF is left out: `QString::fromUtf8` drops a BOM at the start of each run of
            // plain text, so Qt itself does not give it back (tests/escape.rs, case `value_bom`).
            4 => any::<char>().prop_filter("no BOM", |c| *c != '\u{feff}'),
            3 => prop::sample::select(vec![' ', ',', ';', '=', '"', '\\', '@', '\n', '\r', '\t', '\0', 'a', 'f', '1', 'ł', '😀', '[', ']', '%', '/']),
        ],
        0..24,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn key_segment() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            3 => prop::sample::select(vec!['a', 'B', 'z', '0', '-', '_', '.']),
            2 => any::<char>().prop_filter("no slash", |c| *c != '/'),
        ],
        1..8,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn a_string_comes_back(text in any_text()) {
        let mut escaped = String::new();
        escaped_string(&text, &mut escaped);
        let read = unescape_string_list(escaped.as_bytes());
        prop_assert!(!read.is_list);
        prop_assert_eq!(read.string, text);
    }

    #[test]
    fn a_string_value_comes_back(text in any_text()) {
        let value = Value::String(text);
        prop_assert_eq!(unescaped_value(escaped_value(&value).as_bytes()), value);
    }

    #[test]
    fn a_string_list_comes_back(items in prop::collection::vec(any_text().prop_filter("no NUL", |s| !s.contains('\0')), 2..6)) {
        let value = Value::StringList(items);
        prop_assert_eq!(unescaped_value(escaped_value(&value).as_bytes()), value);
    }

    #[test]
    fn a_byte_array_comes_back(bytes in prop::collection::vec(any::<u8>(), 0..40)) {
        let value = Value::ByteArray(bytes);
        prop_assert_eq!(unescaped_value(escaped_value(&value).as_bytes()), value);
    }

    #[test]
    fn typed_values_come_back_as_variants(
        n in any::<i32>(),
        u in any::<u32>(),
        l in any::<i64>(),
        b in any::<bool>(),
        d in -1e12f64..1e12,
        s in any_text(),
    ) {
        let value = Value::List(vec![Value::map([
            ("int", Value::Int(n)),
            ("uint", Value::UInt(u)),
            ("long", Value::LongLong(l)),
            ("bool", Value::Bool(b)),
            ("double", Value::Double(d)),
            ("text", Value::String(s)),
            ("list", Value::List(vec![Value::Int(1), Value::Invalid])),
            ("strings", Value::StringList(vec!["a".into(), "ł".into()])),
        ])]);
        prop_assert_eq!(unescaped_value(escaped_value(&value).as_bytes()), value);
    }

    #[test]
    fn a_key_comes_back(segments in prop::collection::vec(key_segment(), 1..4)) {
        let key = segments.join("/");
        let escaped = brulion_qsettings::ini::escaped_key(&key);
        prop_assert!(escaped.is_ascii());
        prop_assert_eq!(unescaped_key(escaped.as_bytes()), key);
    }

    #[test]
    fn a_file_comes_back(
        rows in prop::collection::vec((prop::collection::vec(key_segment(), 1..4), any_text()), 0..8),
    ) {
        let mut settings = Settings::new();
        let mut expected: Vec<(String, String)> = Vec::new();
        for (segments, text) in &rows {
            let key = segments.join("/");
            settings.set(&key, Value::String(text.clone()));
            let lower = brulion_util::unicode::to_lower(&key);
            match expected.iter_mut().find(|(k, _)| *k == lower) {
                Some(slot) => slot.1 = text.clone(),
                None => expected.push((lower, text.clone())),
            }
        }
        let bytes = settings.to_bytes(LineEnding::Lf);
        let back = Settings::parse(&bytes);
        prop_assert!(!back.format_error());
        for (key, text) in &expected {
            prop_assert_eq!(back.value(key), Some(&Value::String(text.clone())));
        }
        prop_assert_eq!(back.keys().len(), expected.len());
        prop_assert_eq!(back.to_bytes(LineEnding::Lf), bytes);
    }

    #[test]
    fn garbage_is_read_without_a_panic(data in prop::collection::vec(any::<u8>(), 0..200)) {
        let settings = Settings::parse(&data);
        let _ = settings.to_bytes(LineEnding::Lf);
        let _ = unescaped_value(&data);
    }
}
