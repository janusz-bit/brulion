//! Property tests of `brulion-cloudimport`'s pure helpers: host guards, `Retry-After` parsing and
//! `_attachments/<hash>/<name>` paths never panic and always uphold their invariants.

use brulion_cloudimport::{
    attachment_input_path, is_https_domain, is_https_host, retry_delay_seconds,
};
use brulion_qurl::Url;
use proptest::prelude::*;

proptest! {
    #[test]
    fn retry_delay_always_in_bounds(
        header in ".*",
        attempt in -10_i32..40,
        max_seconds in -10_i32..5000,
        now_ms in any::<i64>(),
    ) {
        let s = retry_delay_seconds(&header, attempt, max_seconds, now_ms);
        prop_assert!(s >= 1);
        prop_assert!(s <= max_seconds.max(1));
    }

    #[test]
    fn host_guards_reject_non_https_and_userinfo(
        scheme in "(http|ftp|file|ws|javascript)",
        host in "[a-z0-9.-]{1,30}",
        user in "[a-zA-Z0-9]{1,10}",
        port in 1_u16..65535,
    ) {
        let plain = Url::new(&format!("{scheme}://{host}/path"));
        prop_assert!(!is_https_host(&plain, &host));
        prop_assert!(!is_https_domain(&plain, &host));

        let with_user = Url::new(&format!("https://{user}@{host}/path"));
        prop_assert!(!is_https_host(&with_user, &host));
        prop_assert!(!is_https_domain(&with_user, &host));

        if port != 443 {
            let with_port = Url::new(&format!("https://{host}:{port}/path"));
            prop_assert!(!is_https_host(&with_port, &host));
            prop_assert!(!is_https_domain(&with_port, &host));
        }
    }

    #[test]
    fn host_guards_never_panic_on_arbitrary_input(text in ".*", target in ".*") {
        let u = Url::new(&text);
        let _ = is_https_host(&u, &target);
        let _ = is_https_domain(&u, &target);
    }

    #[test]
    fn attachment_path_format_holds(url in ".*", name in ".*") {
        let p = attachment_input_path(&url, &name);
        let rest = p.strip_prefix("_attachments/").expect("prefix");
        let (hex, file) = rest.split_once('/').expect("hash/file");
        prop_assert_eq!(hex.len(), 16);
        prop_assert!(hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert!(!file.is_empty());
        prop_assert!(!file.contains('/'));
        // Trimming whitespace around the URL keeps the exact same hash.
        let p2 = attachment_input_path(&format!("  {url}\t"), &name);
        prop_assert_eq!(p, p2);
    }
}
