//! The `QString`/`QUrlQuery` behaviours only this module uses, as Qt 6.12 has them (checked against
//! the Qt oracle, `rust/tools/qt-oracle`); the ones it shares with the other ports are
//! `brulion-qt`'s and `brulion-util`'s.

/// `QString::section(sep, 0, 0)`: what comes before the first `sep`.
pub(crate) fn first_section(s: &str, sep: char) -> &str {
    s.split(sep).next().unwrap_or_default()
}

/// A value as `QUrlQuery::addQueryItem()` takes it (`brulion-qurl`'s: it lived here first).
pub(crate) use brulion_qurl::encode_query_value;
