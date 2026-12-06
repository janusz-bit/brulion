//! What the acp module needed of `QUrl` beyond parsing: the setters of the path, the query and
//! the fragment, and `QUrlQuery`'s items read and added.

use brulion_qurl::{ParsingMode, Url, UrlQuery, encode_query_value};

#[test]
fn the_path_is_set_as_a_decoded_text() {
    let mut url = Url::new("https://example.pl/brulion?x=1#f");
    url.set_path_decoded("/brulion/acp/v1/sessions/sesja ą 1/turn");
    assert_eq!(
        url.path_decoded(),
        "/brulion/acp/v1/sessions/sesja ą 1/turn"
    );
    assert_eq!(
        url.to_encoded(),
        "https://example.pl/brulion/acp/v1/sessions/sesja%20%C4%85%201/turn?x=1#f"
    );
    // A '%' is a character (QUrl::setPath's DecodedMode).
    url.set_path_decoded("/100%");
    assert_eq!(url.to_encoded(), "https://example.pl/100%25?x=1#f");
    assert_eq!(url.path_pretty(), "/100%25");
    url.set_path_decoded("");
    assert_eq!(url.to_display_string(), "https://example.pl?x=1#f");
}

#[test]
fn the_query_and_the_fragment() {
    let mut url = Url::new("https://example.pl/a");
    assert!(!url.has_query());
    assert_eq!(url.query_pretty(), None);
    url.set_query("after=3&wait=25");
    assert!(url.has_query());
    assert_eq!(url.query_pretty().as_deref(), Some("after=3&wait=25"));
    assert_eq!(
        url.to_display_string(),
        "https://example.pl/a?after=3&wait=25"
    );
    url.set_query("");
    assert!(url.has_query()); // (an empty query is one)
    assert!(!url.has_fragment());
    url.set_fragment(Some("device=dev_1"));
    assert!(url.has_fragment());
    assert_eq!(url.fragment_pretty(), "device=dev_1");
    url.set_fragment(None);
    assert!(!url.has_fragment());
    assert_eq!(url.fragment_pretty(), "");
}

#[test]
fn user_info_is_empty_without_a_user_or_password() {
    assert!(Url::new("https://example.pl/").user_info_is_empty());
    assert!(!Url::parse("https://jan:haslo@example.pl", ParsingMode::Strict).user_info_is_empty());
    assert!(!Url::new("https://jan@example.pl").user_info_is_empty());
}

#[test]
fn query_items() {
    let url = Url::new(
        "https://example.pl/chats?since=40&wait=25&path=AI%2F2026-11-26%20Popraw%20%C5%BC%C3%B3%C5%82wia.md&flag",
    );
    let query = UrlQuery::from_url(&url);
    assert_eq!(query.query_item_value("since"), "40");
    assert_eq!(query.query_item_value("wait"), "25");
    assert_eq!(
        query.query_item_value_decoded("path"),
        "AI/2026-11-26 Popraw żółwia.md"
    );
    assert!(query.has_query_item("flag"));
    assert_eq!(query.query_item_value("flag"), "");
    assert!(!query.has_query_item("device"));
    assert_eq!(query.query_item_value("device"), "");
    assert!(!UrlQuery::from_url(&Url::new("https://example.pl/")).has_query_item("since"));

    let mut query = UrlQuery::from_url(&Url::new("https://example.pl/x?since=-1"));
    query.add_query_item("device", "dev_7f3a");
    assert_eq!(query.query(), "since=-1&device=dev_7f3a");
    query.add_query_item("name", "a b&c=d");
    assert_eq!(query.query_item_value_decoded("name"), "a b&c=d");
    assert_eq!(query.query(), "since=-1&device=dev_7f3a&name=a%20b%26c%3Dd");
}

#[test]
fn query_values_are_encoded_as_qt_does() {
    assert_eq!(encode_query_value("a b"), "a%20b");
    assert_eq!(encode_query_value("100%"), "100%25");
    assert_eq!(encode_query_value("%41"), "A");
    assert_eq!(encode_query_value("ż"), "%C5%BC");
}
