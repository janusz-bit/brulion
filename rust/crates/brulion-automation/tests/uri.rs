//! `tst_automation_uri`: brulion:// addresses — every spelling of the scheme and the action, the
//! query read as a form ("+" a space, %XX UTF-8 — Polish text both encoded and typed as it is),
//! the common parameters taken out, line breaks and control characters, the limits, malformed
//! addresses refused rather than guessed at, building an address back (round trip), the key
//! masked for logs, callback addresses.

use brulion_automation::{
    Action, MAX_PARAMETERS, MAX_URI_LENGTH, MAX_VALUE_LENGTH, Request, UriError, action_from_name,
    action_name, all_actions, build_uri, encode_value, is_automation_uri, parse_uri, redacted_uri,
    uri_error_code, with_query,
};
use proptest::prelude::*;

type Params = Vec<(String, String)>;

fn params(pairs: &[(&str, &str)]) -> Params {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// "p1=1&p2=1&…": `count` parameters of different names.
fn many_parameters(count: usize) -> String {
    (1..=count)
        .map(|i| format!("p{i}=1"))
        .collect::<Vec<_>>()
        .join("&")
}

#[test]
fn parses() {
    let rows: Vec<(&str, &str, &str, Params)> = vec![
        (
            "open",
            "brulion://open?page=Dom",
            "open",
            params(&[("page", "Dom")]),
        ),
        (
            "no slashes",
            "brulion:open?page=Dom",
            "open",
            params(&[("page", "Dom")]),
        ),
        (
            "scheme in capitals",
            "BRULION://Open?Page=Dom",
            "open",
            params(&[("page", "Dom")]),
        ),
        (
            "browser scheme",
            "web+brulion://daily?date=wczoraj",
            "daily",
            params(&[("date", "wczoraj")]),
        ),
        (
            "browser scheme, no slashes",
            "web+brulion:search?q=%C5%BC%C3%B3%C5%82w",
            "search",
            params(&[("q", "żółw")]),
        ),
        (
            "x-callback-url",
            "brulion://x-callback-url/append?text=a",
            "append",
            params(&[("text", "a")]),
        ),
        (
            "path after the action",
            "brulion://open/Projekty/Dom%20i%20ogr%C3%B3d",
            "open",
            params(&[("page", "Projekty/Dom i ogród")]),
        ),
        (
            "path names the new page's title",
            "brulion://new/Pomys%C5%82y?folder=Inbox",
            "new",
            params(&[("title", "Pomysły"), ("folder", "Inbox")]),
        ),
        (
            "Polish encoded",
            "brulion://append?page=Zakupy&text=Kupi%C4%87%20%C5%BC%C3%B3%C5%82ty%20ser",
            "append",
            params(&[("page", "Zakupy"), ("text", "Kupić żółty ser")]),
        ),
        (
            "Polish typed as it is",
            "brulion://append?page=Zakupy&text=Kupić żółty ser",
            "append",
            params(&[("page", "Zakupy"), ("text", "Kupić żółty ser")]),
        ),
        (
            "plus is a space",
            "brulion://capture?text=Zadzwo%C5%84+jutro+o+18",
            "capture",
            params(&[("text", "Zadzwoń jutro o 18")]),
        ),
        (
            "encoded plus",
            "brulion://capture?text=C%2B%2B+i+2%2B2",
            "capture",
            params(&[("text", "C++ i 2+2")]),
        ),
        (
            "hash is part of the value",
            "brulion://open?page=Dom#Zakupy",
            "open",
            params(&[("page", "Dom#Zakupy")]),
        ),
        (
            "line breaks",
            "brulion://append?text=a%0D%0Ab%0Dc%0Ad",
            "append",
            params(&[("text", "a\nb\nc\nd")]),
        ),
        (
            "control characters dropped",
            "brulion://append?text=a%00b%1B%5B31mc%7F%09d",
            "append",
            params(&[("text", "ab[31mc\td")]),
        ),
        (
            "bare key",
            "brulion://task?text=x&alarm",
            "task",
            params(&[("text", "x"), ("alarm", "")]),
        ),
        (
            "empty pairs skipped",
            "brulion://open?&&page=Dom&",
            "open",
            params(&[("page", "Dom")]),
        ),
        (
            "leading BOM of a value",
            "brulion://append?text=%EF%BB%BFtekst",
            "append",
            params(&[("text", "tekst")]),
        ),
        (
            "emoji",
            "brulion://append?text=%F0%9F%8E%89%20urodziny",
            "append",
            params(&[("text", "🎉 urodziny")]),
        ),
        ("alias journal", "brulion://journal", "daily", params(&[])),
        ("alias today", "brulion://today", "daily", params(&[])),
        (
            "alias create",
            "brulion://create?title=A",
            "new",
            params(&[("title", "A")]),
        ),
        (
            "alias command",
            "brulion://command?extension=silownia&command=rekord",
            "run",
            params(&[("extension", "silownia"), ("command", "rekord")]),
        ),
        ("spaces around", "  brulion://daily  ", "daily", params(&[])),
    ];
    for (name, uri, action, expected) in rows {
        let parsed = parse_uri(uri);
        let request = parsed.request.unwrap_or_else(|| {
            panic!(
                "{name}: {}: {}",
                uri_error_code(parsed.error),
                parsed.detail
            )
        });
        assert_eq!(action_name(request.action), action, "{name}");
        assert_eq!(request.params, expected, "{name}");
    }
}

#[test]
fn common_parameters() {
    let parsed = parse_uri(concat!(
        "brulion://append?text=a&notebook=Praca&key=ABC123&x-source=Tasker&id=42",
        "&x-success=tasker%3A%2F%2Fok&x-error=https%3A%2F%2Fexample.org%2Ferr%3Fa%3D1&x-cancel=x%3Ac"
    ));
    let r = parsed.request.expect("an address");
    assert_eq!(r.params, params(&[("text", "a")]));
    assert_eq!(r.vault, "Praca");
    assert_eq!(r.key, "ABC123");
    assert_eq!(r.source, "Tasker");
    assert_eq!(r.id, "42");
    assert_eq!(r.x_success, "tasker://ok");
    assert_eq!(r.x_error, "https://example.org/err?a=1");
    assert_eq!(r.x_cancel, "x:c");
    assert_eq!(r.scheme, "brulion");
    assert_eq!(
        parse_uri("web+brulion://daily")
            .request
            .expect("an address")
            .scheme,
        "web+brulion"
    );
    // A caller's name is shown, so it is kept short.
    let long = format!("brulion://daily?x-source={}", "a".repeat(200));
    assert_eq!(
        parse_uri(&long).request.expect("an address").source.len(),
        80
    );
}

#[test]
fn refuses() {
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "other scheme",
            "https://example.org/open?page=Dom".into(),
            "not_brulion",
        ),
        ("look-alike scheme", "brulionx://open".into(), "not_brulion"),
        ("empty", String::new(), "not_brulion"),
        ("no action", "brulion://".into(), "no_action"),
        ("only a query", "brulion://?page=Dom".into(), "no_action"),
        (
            "unknown action",
            "brulion://delete?page=Dom".into(),
            "unknown_action",
        ),
        (
            "bad percent",
            "brulion://append?text=50%".into(),
            "bad_encoding",
        ),
        (
            "bad hex",
            "brulion://append?text=%G1".into(),
            "bad_encoding",
        ),
        (
            "invalid UTF-8",
            "brulion://append?text=%C5".into(),
            "bad_encoding",
        ),
        (
            "overlong UTF-8",
            "brulion://append?text=%C0%AF".into(),
            "bad_encoding",
        ),
        (
            "bad action encoding",
            "brulion://%E2%28open".into(),
            "bad_encoding",
        ),
        (
            "key without a name",
            "brulion://append?=x".into(),
            "bad_encoding",
        ),
        (
            "twice",
            "brulion://append?text=a&TEXT=b".into(),
            "duplicate",
        ),
        (
            "alias twice",
            "brulion://append?vault=a&notebook=b&text=c".into(),
            "duplicate",
        ),
        (
            "key twice",
            "brulion://append?key=a&key=b&text=c".into(),
            "duplicate",
        ),
        (
            "path and page",
            "brulion://open/Dom?page=Inny".into(),
            "duplicate",
        ),
        (
            "too many parameters",
            format!("brulion://open?{}", many_parameters(MAX_PARAMETERS + 1)),
            "too_long",
        ),
        (
            "value too long",
            format!("brulion://append?text={}", "a".repeat(MAX_VALUE_LENGTH + 1)),
            "too_long",
        ),
        (
            "address too long",
            format!("brulion://open?page={}", "a".repeat(MAX_URI_LENGTH)),
            "too_long",
        ),
    ];
    for (name, uri, error) in rows {
        let parsed = parse_uri(&uri);
        assert!(parsed.request.is_none(), "{name}");
        assert_eq!(uri_error_code(parsed.error), error, "{name}");
    }
}

#[test]
fn limits() {
    // At the limit is fine (a value is counted once decoded).
    let at_limit = parse_uri(&format!(
        "brulion://append?text={}",
        "ż".repeat(MAX_VALUE_LENGTH)
    ));
    let request = at_limit.request.expect("an address at the limit");
    assert_eq!(request.value(&["text"]).chars().count(), MAX_VALUE_LENGTH);
    assert_ne!(
        parse_uri(&format!(
            "brulion://open?{}",
            many_parameters(MAX_PARAMETERS)
        ))
        .error,
        UriError::TooLong
    );
}

#[test]
fn recognises_automation_uris() {
    let rows = [
        ("brulion", "brulion://open", true),
        ("capitals", "Brulion:daily", true),
        ("web", "web+brulion://daily", true),
        ("file", "/home/ala/Notatki/Dom.md", false),
        ("file url", "file:///home/ala/Dom.md", false),
        ("a file named like it", "brulion.md", false),
        ("windows path", "C:\\Notatki\\brulion.md", false),
    ];
    for (name, text, expected) in rows {
        assert_eq!(is_automation_uri(text), expected, "{name}");
    }
}

#[test]
fn round_trip() {
    let rows: Vec<(&str, Action, Params)> = vec![
        (
            "append",
            Action::Append,
            params(&[
                ("page", "Projekty/Dom i ogród"),
                ("heading", "## Do zrobienia"),
                ("text", "Kupić farbę 50% taniej & szybko\nDruga linia"),
            ]),
        ),
        (
            "task",
            Action::Task,
            params(&[("text", "Zadzwonić do mamy"), ("remind", "jutro o 18")]),
        ),
        (
            "symbols",
            Action::Capture,
            params(&[("text", "a+b=c #tag [[Link]] ?x/y 🎉")]),
        ),
        ("no params", Action::Daily, params(&[])),
    ];
    for (name, action, params) in rows {
        let r = Request {
            action,
            params,
            vault: "Mój notatnik".into(),
            key: "abcdefghijklmnopqrstuvwxyz234567".into(),
            source: "Skrypt".into(),
            x_success: "tasker://ok?a=1".into(),
            ..Request::default()
        };
        let uri = build_uri(&r);
        assert!(
            uri.starts_with(&format!("brulion://{}", action_name(r.action))),
            "{name}"
        );
        assert!(
            !uri.contains(' ') && !uri.contains('+') && !uri.contains('\n'),
            "{name}: {uri}"
        );
        // The key comes last (easy to cut off before sharing an address).
        assert!(
            uri.ends_with("&key=abcdefghijklmnopqrstuvwxyz234567"),
            "{name}"
        );
        let back = parse_uri(&uri).request.expect("the address reads back");
        assert_eq!(back.action, r.action, "{name}");
        assert_eq!(back.params, r.params, "{name}");
        assert_eq!(back.vault, r.vault, "{name}");
        assert_eq!(back.key, r.key, "{name}");
        assert_eq!(back.source, r.source, "{name}");
        assert_eq!(back.x_success, r.x_success, "{name}");
    }
}

#[test]
fn encodes_values() {
    assert_eq!(
        encode_value("Kupić mleko 2+2/3"),
        "Kupi%C4%87%20mleko%202%2B2/3"
    );
    assert_eq!(encode_value("a-b_c.d~e"), "a-b_c.d~e");
}

#[test]
fn redacts() {
    let rows = [
        (
            "last",
            "brulion://append?text=a&key=sekret",
            "brulion://append?text=a&key=•••",
        ),
        (
            "first",
            "brulion://append?key=sekret&text=a",
            "brulion://append?key=•••&text=a",
        ),
        (
            "capitals",
            "brulion://append?KEY=sekret",
            "brulion://append?KEY=•••",
        ),
        (
            "twice",
            "brulion://a?key=1&x=2&key=3",
            "brulion://a?key=•••&x=2&key=•••",
        ),
        (
            "no key",
            "brulion://append?text=a",
            "brulion://append?text=a",
        ),
        (
            "key-like name",
            "brulion://a?monkey=1",
            "brulion://a?monkey=1",
        ),
        ("empty key", "brulion://a?key=", "brulion://a?key="),
    ];
    for (name, uri, expected) in rows {
        assert_eq!(redacted_uri(uri), expected, "{name}");
    }
}

#[test]
fn adds_a_query() {
    let rows = [
        (
            "none",
            "tasker://done",
            "tasker://done?path=Dziennik/2026-11-20.md&line=3",
        ),
        (
            "query",
            "https://example.org/cb?a=1",
            "https://example.org/cb?a=1&path=Dziennik/2026-11-20.md&line=3",
        ),
        (
            "open query",
            "x://cb?",
            "x://cb?path=Dziennik/2026-11-20.md&line=3",
        ),
        (
            "fragment",
            "x://cb#top",
            "x://cb?path=Dziennik/2026-11-20.md&line=3#top",
        ),
    ];
    let added = params(&[("path", "Dziennik/2026-11-20.md"), ("line", "3")]);
    for (name, base, expected) in rows {
        assert_eq!(with_query(base, &added), expected, "{name}");
    }
}

#[test]
fn actions() {
    for a in all_actions() {
        assert_eq!(action_from_name(action_name(a)), Some(a));
    }
    assert_eq!(action_from_name("  APPEND "), Some(Action::Append));
    assert_eq!(action_from_name("remove"), None);
    assert_eq!(action_from_name(""), None);
}

// ---- Beyond the C++ rows: what the Rust port pins itself ----

#[test]
fn a_value_is_counted_in_utf16_units() {
    // "😀" is two UTF-16 units: half the limit's characters are over it.
    let over = format!(
        "brulion://append?text={}",
        "😀".repeat(MAX_VALUE_LENGTH / 2 + 1)
    );
    assert_eq!(parse_uri(&over).error, UriError::TooLong);
    let at = format!(
        "brulion://append?text={}",
        "😀".repeat(MAX_VALUE_LENGTH / 2)
    );
    assert!(parse_uri(&at).request.is_some());
}

#[test]
fn a_second_byte_order_mark_is_dropped_too() {
    let two = parse_uri("brulion://append?text=%EF%BB%BF%EF%BB%BFa%EF%BB%BF")
        .request
        .expect("an address");
    assert_eq!(two.value(&["text"]), "a\u{feff}");
}

proptest! {
    #[test]
    fn garbage_never_panics(text in "\\PC{0,200}") {
        let _ = parse_uri(&text);
        let _ = redacted_uri(&text);
        let _ = is_automation_uri(&text);
    }

    #[test]
    fn built_addresses_read_back(
        key in "[a-z]{1,8}",
        value in "\\PC{0,60}",
        vault in "[\\p{L} ]{0,12}",
    ) {
        prop_assume!(!matches!(key.as_str(), "vault" | "notebook" | "key" | "id")
            && !key.starts_with("x-"));
        let cleaned: String = value
            .chars()
            .filter(|c| !c.is_control() && *c != '\u{feff}')
            .collect();
        let cleaned_vault = vault.trim().to_owned();
        let r = Request {
            action: Action::Append,
            params: vec![(key, cleaned.clone())],
            vault: cleaned_vault.clone(),
            ..Request::default()
        };
        let back = parse_uri(&build_uri(&r)).request.expect("reads back");
        prop_assert_eq!(back.params, r.params);
        prop_assert_eq!(back.vault, cleaned_vault);
    }
}
