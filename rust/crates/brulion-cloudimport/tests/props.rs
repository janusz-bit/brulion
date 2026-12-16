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

proptest! {
    /// The download and the importer find an attachment under the same path, whatever its
    /// address and name.
    #[test]
    fn attachment_path_agrees_with_brulion_io(
        url in prop_oneof![
            ".*",
            "https://[a-z.]{1,20}/[a-zA-Z0-9%?&=#/._ ąćęłńóśźż-]{0,30}",
            Just("  https://example.pl/zażółć  ".to_owned()),
        ],
        name in prop_oneof![
            ".*",
            "[a-z./\\\\ ąćęłńóśźżĄĆĘŁŃÓŚŹŻ\u{0}-\u{1f}%]{0,20}",
            Just("zażółć/gęślą ąćęłńóśźż.png".to_owned()),
            Just("a/../b".to_owned()),
            Just("..".to_owned()),
        ],
    ) {
        let ours = attachment_input_path(&url, &name);
        prop_assert_eq!(
            &ours,
            &brulion_io::csvmap::csv_attachment_input_path(&url, &name)
        );
        // Always exactly `_attachments/<hash>/<file>`: the name's folders are dropped.
        let parts: Vec<&str> = ours.split('/').collect();
        prop_assert_eq!(parts.len(), 3);
        prop_assert_eq!(parts[0], "_attachments");
        prop_assert!(!parts[2].is_empty());
        let last = name.trim().rsplit('/').next().unwrap_or("");
        if !last.is_empty() {
            prop_assert_eq!(parts[2], last);
        }
    }

    /// A host that merely starts or ends like the service's, or any user info, port or scheme
    /// trick, is never the service's.
    #[test]
    fn host_guards_reject_lookalike_hosts(
        prefix in "[a-z0-9]([a-z0-9-]{0,10}[a-z0-9])?",
        suffix in "[a-z0-9]([a-z0-9-]{0,10}[a-z0-9])?",
        path in "[a-zA-Z0-9/._%-]{0,20}",
    ) {
        for url in [
            format!("https://{prefix}todoist.com/{path}"),
            format!("https://todoist.com.{suffix}/{path}"),
            format!("https://todoist.com{suffix}/{path}"),
            format!("https://todoist.com@{suffix}.com/{path}"),
            format!("https://{prefix}:{suffix}@todoist.com/{path}"),
        ] {
            prop_assert!(!is_https_domain(&Url::new(&url), "todoist.com"), "{}", url);
        }
        let sub = format!("https://{prefix}.todoist.com/{path}");
        prop_assert!(is_https_domain(&Url::new(&sub), "todoist.com"), "{}", sub);
        for url in [
            format!("https://{prefix}graph.microsoft.com/{path}"),
            format!("https://{prefix}.graph.microsoft.com/{path}"),
            format!("https://graph.microsoft.com.{suffix}/{path}"),
            format!("https://graph.microsoft.com@{suffix}.com/{path}"),
        ] {
            prop_assert!(!is_https_host(&Url::new(&url), "graph.microsoft.com"), "{}", url);
        }
    }
}
