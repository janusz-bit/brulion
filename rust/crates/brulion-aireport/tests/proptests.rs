//! Property tests: a link fits its limit and reads back as the report, a fence is longer than any
//! run of backticks in it.

use brulion_aireport::{Reason, Report, body, email_link, fenced, issue_link};
use brulion_qt::percent_decoded;
use proptest::prelude::*;

fn text(max: usize) -> impl Strategy<Value = String> {
    proptest::string::string_regex(&format!("[a-zżółć ĄĘ😀`~#&+%\n\r.-]{{0,{max}}}"))
        .expect("a pattern")
}

fn reason() -> impl Strategy<Value = Reason> {
    prop_oneof![
        Just(Reason::Offensive),
        Just(Reason::Sexual),
        Just(Reason::Violent),
        Just(Reason::Harassment),
        Just(Reason::Misleading),
        Just(Reason::Other),
    ]
}

fn query_value(encoded: &str, key: &str) -> String {
    let query = encoded.split_once('?').map_or("", |(_, q)| q);
    query
        .split('&')
        .find_map(|item| {
            item.split_once('=')
                .filter(|(k, _)| *k == key)
                .map(|(_, v)| percent_decoded(v))
        })
        .unwrap_or_default()
}

proptest! {
    #[test]
    fn a_link_fits_and_reads_back(
        reason in reason(),
        comment in text(300),
        response in text(3000),
        question in text(800),
        max in 3000usize..9000,
        email in any::<bool>(),
    ) {
        let r = Report { reason, comment, response, question, ..Report::default() };
        let l = if email {
            email_link(&r, "a@example.com", max)
        } else {
            issue_link(&r, max)
        };
        let encoded = l.url.to_encoded();
        prop_assert!(l.url.is_valid());
        prop_assert!(encoded.len() <= max, "{} > {}", encoded.len(), max);
        prop_assert!(encoded.is_ascii());
        let expected = if email { l.body.replace('\n', "\r\n") } else { l.body.clone() };
        prop_assert_eq!(query_value(&encoded, "body"), expected);
        if !l.cut {
            prop_assert_eq!(l.body, body(&r, -1));
        }
    }

    #[test]
    fn a_fence_is_longer_than_any_run_inside(content in text(200)) {
        let f = fenced(&content);
        let first = f.lines().next().unwrap_or("");
        prop_assert!(first.len() >= 3 && first.chars().all(|c| c == '`'));
        let inner = &f[first.len() + 1..f.len() - first.len() - 1];
        let longest = inner.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        prop_assert!(first.len() > longest);
        prop_assert!(f.ends_with(first));
    }
}
