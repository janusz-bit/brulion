//! Property tests of the public API: percent-encoding both ways, query values, and URL parsing
//! that never panics, whatever the text (Polish letters, emoji, hostile or truncated escapes).

use brulion_qurl::{ParsingMode, Url, UrlQuery, encode_query_value, from_percent_encoding};
use proptest::prelude::*;

/// Text with what URLs trip over: escapes (whole, truncated, not hex), delimiters, Polish
/// letters, emoji, controls, and anything else.
fn hostile() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just("%".to_owned()),
            "%[0-9a-fA-F]",
            "%[0-9a-fA-F]{2}",
            "%[g-zG-Z]{2}",
            Just("%e2%82".to_owned()),
            Just("%00".to_owned()),
            Just("%ff%fe".to_owned()),
            "[:/?#\\[\\]@!$&'()*+,;=.~ _-]",
            "[a-zA-Z0-9]{1,4}",
            "[ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]",
            "[\\u{1f600}-\\u{1f64f}]",
            "[\\u{0}-\\u{1f}\\u{7f}-\\u{9f}]",
            any::<char>().prop_map(String::from),
        ],
        0..20,
    )
    .prop_map(|parts| parts.concat())
}

/// Whether every '%' of `text` starts a "%XX" escape — then `encode_query_value` keeps them.
fn all_escapes(text: &str) -> bool {
    let b = text.as_bytes();
    b.contains(&b'%')
        && b.iter()
            .enumerate()
            .filter(|&(_, &c)| c == b'%')
            .all(|(i, _)| {
                b.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                    && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
            })
}

/// Everything a parsed URL hands out, read once (none of it may panic).
fn read_all(u: &Url) {
    let _ = (
        u.is_valid(),
        u.scheme(),
        u.host(),
        u.port(),
        u.user_name(),
        u.password(),
    );
    let _ = (u.path_decoded(), u.path_fully_encoded(), u.path_pretty());
    let _ = (u.normalized_path_fully_encoded(), u.path_ends_with_slash());
    let _ = (u.query_pretty(), u.fragment_decoded(), u.fragment_pretty());
    let _ = (u.to_encoded(), u.to_display_string(), u.to_local_file());
    let _ = u.to_string_removing(true, true, true);
    let _ = (
        u.is_relative(),
        u.is_local_file(),
        u.has_user_info(),
        u.user_info_is_empty(),
    );
    let _ = UrlQuery::from_url(u).query();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn percent_encoding_round_trips(text in "(\\PC|[ąćęłńóśźż%\\u{1f600}-\\u{1f64f}])*") {
        // (A leading U+FEFF is dropped by the decoder, as QString::fromUtf8 drops it.)
        prop_assume!(!text.starts_with('\u{feff}'));
        let encoded = brulion_qt::percent_encoded(&text);
        prop_assert!(encoded.is_ascii());
        prop_assert_eq!(from_percent_encoding(&encoded), text);
    }

    #[test]
    fn percent_decoding_never_panics(text in hostile()) {
        let _ = from_percent_encoding(&text);
    }

    #[test]
    fn query_value_encoding_is_idempotent_ascii_and_decodes_back(text in hostile()) {
        let once = encode_query_value(&text);
        prop_assert!(once.is_ascii(), "{:?} -> {:?}", text, once);
        prop_assert!(!once.contains(['&', '=', '#', ' ']), "{:?} -> {:?}", text, once);
        prop_assert_eq!(encode_query_value(&once), once.clone());
        // (A leading U+FEFF is dropped by the decoder, as QString::fromUtf8 drops it.)
        if !all_escapes(&text) && !text.starts_with('\u{feff}') {
            prop_assert_eq!(from_percent_encoding(&once), text.clone());
            let mut query = UrlQuery::new();
            query.add_query_item("klucz ż", &text);
            query.add_query_item("next", "x");
            prop_assert_eq!(query.query_item_value_decoded("klucz ż"), text.clone());
            prop_assert_eq!(query.query_item_value_decoded("next"), "x");
            let url = Url::new(&format!("https://przykład.pl/ścieżka?{}", query.query()));
            prop_assert_eq!(UrlQuery::from_url(&url).query_item_value_decoded("klucz ż"), text);
        }
    }

    #[test]
    fn parsing_any_text_never_panics(text in hostile()) {
        for mode in [ParsingMode::Tolerant, ParsingMode::Strict] {
            let u = Url::parse(&text, mode);
            read_all(&u);
            for base in ["http://a/b/c/d;p?q", "file:///home/ż/", "https://[::1]:8080/x/"] {
                read_all(&Url::new(base).resolved(&u));
            }
        }
    }

    #[test]
    fn parsing_urls_with_hostile_parts_never_panics(
        scheme in "[a-zA-Z][a-zA-Z0-9+.-]{0,6}",
        user in hostile(),
        host in hostile(),
        port in "(:[0-9]{0,12})?",
        path in hostile(),
        query in hostile(),
        fragment in hostile(),
    ) {
        let text = format!("{scheme}://{user}@{host}{port}/{path}?{query}#{fragment}");
        for mode in [ParsingMode::Tolerant, ParsingMode::Strict] {
            let u = Url::parse(&text, mode);
            read_all(&u);
            // What a valid URL writes reads back as the same URL.
            if u.is_valid() {
                let encoded = u.to_encoded();
                prop_assert_eq!(Url::new(&encoded).to_encoded(), encoded.clone(), "{:?}", text);
            }
        }
    }

    #[test]
    fn parsing_bracketed_and_numeric_hosts_never_panics(
        inner in "(v[0-9a-fA-F]?\\.?)?[0-9a-fA-FxX:.%25zż]{0,40}",
        numeric in "[0-9xXa-f.]{0,24}",
    ) {
        read_all(&Url::new(&format!("http://[{inner}]/")));
        read_all(&Url::parse(&format!("http://[{inner}]/"), ParsingMode::Strict));
        read_all(&Url::new(&format!("http://{numeric}:80/")));
    }

    #[test]
    fn parsing_any_bytes_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..64)) {
        let text = String::from_utf8_lossy(&bytes);
        read_all(&Url::new(&text));
        read_all(&Url::parse(&text, ParsingMode::Strict));
        let _ = from_percent_encoding(&text);
        let _ = encode_query_value(&text);
    }
}
