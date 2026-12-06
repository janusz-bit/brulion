//! `QUrlQuery` as the acp module uses it: the items of a URL's query read back (`QUrlQuery(url)`,
//! `queryItemValue`, `hasQueryItem`), items added (`addQueryItem`) and written
//! (`query(FullyEncoded)`), with the delimiters `&` and `=`.

use brulion_qt::percent_decoded;

use crate::url::{Url, pretty_component};

/// A value as `QUrlQuery::addQueryItem()` takes it and `toString(QUrl::FullyEncoded)` writes it:
/// when every `%` already starts an escape, the escapes stay (upper-case, an unreserved
/// character's decoded); else every `%` is a character. Control characters, space,
/// `"#%&<=>\^`{|}`, DEL and everything beyond ASCII (as UTF-8) are escaped.
pub fn encode_query_value(value: &str) -> String {
    let bytes = value.as_bytes();
    let hex = |c: u8| c.is_ascii_hexdigit();
    let encoded = bytes
        .iter()
        .enumerate()
        .filter(|&(_, &c)| c == b'%')
        .all(|(i, _)| {
            bytes.get(i + 1).is_some_and(|&c| hex(c)) && bytes.get(i + 2).is_some_and(|&c| hex(c))
        });
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'%' && encoded {
            let byte = u8::from_str_radix(
                std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("00"),
                16,
            )
            .unwrap_or(0);
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                out.push(char::from(byte));
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
            i += 3;
            continue;
        }
        let escape = !(0x20..0x7f).contains(&c)
            || matches!(
                c,
                b' ' | b'"'
                    | b'#'
                    | b'%'
                    | b'&'
                    | b'<'
                    | b'='
                    | b'>'
                    | b'\\'
                    | b'^'
                    | b'`'
                    | b'{'
                    | b'|'
                    | b'}'
            );
        if escape {
            out.push_str(&format!("%{c:02X}"));
        } else {
            out.push(char::from(c));
        }
        i += 1;
    }
    out
}

/// A `QUrlQuery`: the items of a query in the order they were read or added.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UrlQuery {
    /// Each item as the query text has it (`"key"`, `"value"`: percent-encoded as stored).
    items: Vec<(String, Option<String>)>,
}

impl UrlQuery {
    pub fn new() -> Self {
        Self::default()
    }

    /// `QUrlQuery(url)`: the items of the URL's query (none when it has no query).
    pub fn from_url(url: &Url) -> Self {
        match url.query_pretty() {
            Some(text) => Self::from_query(&text),
            None => Self::default(),
        }
    }

    /// `QUrlQuery(queryString)`: pairs split at `&`, key and value at the first `=`; empty
    /// pairs are skipped.
    pub fn from_query(text: &str) -> Self {
        let mut items = Vec::new();
        for pair in text.split('&') {
            if pair.is_empty() {
                continue;
            }
            match pair.split_once('=') {
                Some((k, v)) => items.push((k.to_owned(), Some(v.to_owned()))),
                None => items.push((pair.to_owned(), None)),
            }
        }
        Self { items }
    }

    /// `addQueryItem(key, value)` (value and key as [`encode_query_value`] writes them).
    pub fn add_query_item(&mut self, key: &str, value: &str) {
        self.items
            .push((encode_query_value(key), Some(encode_query_value(value))));
    }

    /// `hasQueryItem(key)`.
    pub fn has_query_item(&self, key: &str) -> bool {
        self.items.iter().any(|(k, _)| key_matches(k, key))
    }

    /// `queryItemValue(key)` (PrettyDecoded): the first item's value, "" when there is none.
    pub fn query_item_value(&self, key: &str) -> String {
        match self.items.iter().find(|(k, _)| key_matches(k, key)) {
            Some((_, Some(v))) => pretty_component(v),
            _ => String::new(),
        }
    }

    /// `queryItemValue(key, QUrl::FullyDecoded)`: every escape decoded (as UTF-8).
    pub fn query_item_value_decoded(&self, key: &str) -> String {
        match self.items.iter().find(|(k, _)| key_matches(k, key)) {
            Some((_, Some(v))) => percent_decoded(v),
            _ => String::new(),
        }
    }

    /// `query(QUrl::FullyEncoded)`: the items joined with `&`.
    pub fn query(&self) -> String {
        self.items
            .iter()
            .map(|(k, v)| match v {
                Some(v) => format!("{k}={v}"),
                None => k.clone(),
            })
            .collect::<Vec<_>>()
            .join("&")
    }
}

fn key_matches(stored: &str, key: &str) -> bool {
    stored == key || stored == encode_query_value(key)
}
