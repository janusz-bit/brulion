//! The port of `tests/core/appupdate/tst_appupdate.cpp`: plain versions and their order, GitHub's
//! answer about a release (drafts, pre-releases, malformed answers) and the checker — here its
//! state machine fed with the replies the C++ test's tiny HTTP server gave (R7: no network).

use brulion_appupdate::*;

#[test]
fn normalized() {
    let rows = [
        ("plain", "0.6.3", "0.6.3"),
        ("tag", "v0.6.3", "0.6.3"),
        ("leading zeros", "v01.02.003", "1.2.3"),
        ("pre-release", "v0.7.0-rc.1", ""),
        ("two parts", "1.2", ""),
        ("four parts", "1.2.3.4", ""),
        ("empty", "", ""),
        ("words", "najnowsza", ""),
        ("capital v", "V1.2.3", ""),
        ("spaces", " 1.2.3", ""),
        ("new line", "1.2.3\n", ""),
        ("path", "1.2.3/../../evil", ""),
        ("too long", "1.2.1234567890", ""),
        ("arabic digits", "١.٢.٣", ""),
    ];
    for (name, text, expected) in rows {
        assert_eq!(normalized_version(text), expected, "{name}");
    }
    // (Nine digits a part fit: the largest is kept as written.)
    assert_eq!(
        normalized_version("v999999999.0.000000001"),
        "999999999.0.1"
    );
    assert_eq!(normalized_version("vv1.2.3"), "");
    assert_eq!(normalized_version("1..3"), "");
    assert_eq!(normalized_version("+1.2.3"), "");
}

#[test]
fn newer() {
    let rows = [
        ("patch", "0.6.4", "0.6.3", true),
        ("minor", "0.7.0", "0.6.9", true),
        ("major", "1.0.0", "0.99.99", true),
        ("numbers, not text", "0.10.0", "0.9.0", true),
        ("same", "0.6.3", "0.6.3", false),
        ("older", "0.6.2", "0.6.3", false),
        ("no candidate", "", "0.6.3", false),
        ("no current", "0.6.3", "", false),
        ("pre-release", "0.7.0-rc.1", "0.6.3", false),
    ];
    for (name, candidate, current, expected) in rows {
        assert_eq!(is_newer_version(candidate, current), expected, "{name}");
    }
}

#[test]
fn from_release() {
    let rows: &[(&str, &[u8], &str)] = &[
        (
            "release",
            br#"{"tag_name":"v0.7.0","draft":false,"prerelease":false}"#,
            "0.7.0",
        ),
        ("draft", br#"{"tag_name":"v0.7.0","draft":true}"#, ""),
        (
            "pre-release",
            br#"{"tag_name":"v0.7.0","prerelease":true}"#,
            "",
        ),
        ("pre-release tag", br#"{"tag_name":"v0.7.0-rc.1"}"#, ""),
        ("no tag", br#"{"name":"Brulion"}"#, ""),
        ("tag not text", br#"{"tag_name":7}"#, ""),
        ("list", br#"[{"tag_name":"v0.7.0"}]"#, ""),
        ("not JSON", "<html>Zażółć</html>".as_bytes(), ""),
        ("cut", br#"{"tag_name":"v0.7"#, ""),
        ("empty", b"", ""),
    ];
    for &(name, json, expected) in rows {
        assert_eq!(version_from_release(json), expected, "{name}");
    }
}

#[test]
fn from_release_qt_specifics() {
    // QJsonValue::toBool(): only JSON true is true.
    assert_eq!(
        version_from_release(br#"{"tag_name":"v1.2.3","draft":"yes","prerelease":1}"#),
        "1.2.3"
    );
    // White space around the document is JSON's; anything after it is not.
    assert_eq!(
        version_from_release(b" \n{\"tag_name\":\"v1.2.3\"}\t\r\n"),
        "1.2.3"
    );
    assert_eq!(version_from_release(br#"{"tag_name":"v1.2.3"} x"#), "");
    // Qt reads a lone surrogate escape elsewhere in the answer, a byte order mark before it, and
    // keeps the last of a key written twice.
    assert_eq!(
        version_from_release(br#"{"tag_name":"v1.2.3","name":"\ud800"}"#),
        "1.2.3"
    );
    assert_eq!(
        version_from_release(b"\xef\xbb\xbf{\"tag_name\":\"v1.2.3\"}"),
        "1.2.3"
    );
    assert_eq!(
        version_from_release(br#"{"tag_name":"v1.2.3","tag_name":"v2.0.0"}"#),
        "2.0.0"
    );
}

#[test]
fn page_comes_from_the_version() {
    assert_eq!(
        release_page_url("0.7.0"),
        "https://github.com/janusz-bit/brulion/releases/tag/v0.7.0"
    );
    assert_eq!(
        latest_release_api_url(),
        "https://api.github.com/repos/janusz-bit/brulion/releases/latest"
    );
}

fn ok(body: &[u8]) -> Reply {
    Reply {
        status: 200,
        body: body.to_vec(),
        ..Reply::default()
    }
}

#[test]
fn checks() {
    let mut checker = UpdateChecker::new("http://127.0.0.1:1/latest");
    let request = checker.check().expect("a request");
    assert_eq!(request.url, "http://127.0.0.1:1/latest");
    assert!(
        request
            .headers
            .contains(&("User-Agent".to_owned(), "Brulion".to_owned()))
    );
    assert!(
        request
            .headers
            .contains(&("Accept-Language".to_owned(), "*".to_owned()))
    );
    assert_eq!(request.timeout_ms, TIMEOUT_MS);
    assert!(checker.is_checking());
    assert_eq!(checker.check(), None); // ignored: one request
    assert_eq!(
        checker.finish(&ok(br#"{"tag_name":"v9.8.7"}"#)),
        Ok("9.8.7".to_owned())
    );
    assert!(!checker.is_checking());
    assert!(checker.check().is_some()); // (the next one may go)
}

#[test]
fn fails() {
    // Not JSON, with room to spare.
    let mut checker = UpdateChecker::new("http://127.0.0.1:1/latest");
    checker.set_max_bytes(1000);
    checker.check();
    assert_eq!(
        checker.finish(&ok("<html>Zażółć</html>".as_bytes())),
        Err("no version in the answer".to_owned())
    );
    assert!(!checker.is_checking());
    // Too large: the host aborts when told to, and the check fails with the limit.
    let mut checker = UpdateChecker::new("http://127.0.0.1:1/latest");
    checker.set_max_bytes(100);
    checker.check();
    assert!(!checker.exceeds_limit(100));
    assert!(checker.exceeds_limit(200));
    let aborted = Reply {
        too_large: true,
        error: Some("Operation canceled".to_owned()),
        ..ok(&[b' '; 150])
    };
    assert_eq!(
        checker.finish(&aborted),
        Err("more than 100 bytes".to_owned())
    );
    assert!(!checker.is_checking());
    assert!(!UpdateChecker::new("x").exceeds_limit(MAX_BYTES));
}

#[test]
fn fails_on_an_http_error() {
    let mut checker = UpdateChecker::new("http://127.0.0.1:1/latest");
    checker.check();
    let not_found = Reply {
        status: 404,
        error: Some("Error transferring … - server replied: Not Found".to_owned()),
        ..Reply::default()
    };
    assert_eq!(checker.finish(&not_found), Err("HTTP 404".to_owned()));
    // A network error before any status: its text.
    checker.check();
    let refused = Reply {
        error: Some("Connection refused".to_owned()),
        ..Reply::default()
    };
    assert_eq!(
        checker.finish(&refused),
        Err("Connection refused".to_owned())
    );
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn versions_order_as_numbers(a in proptest::array::uniform3(0u32..1000), b in proptest::array::uniform3(0u32..1000)) {
            let text = |v: [u32; 3]| format!("v{}.{}.{}", v[0], v[1], v[2]);
            prop_assert_eq!(is_newer_version(&text(a), &text(b)), a > b);
            prop_assert_eq!(normalized_version(&text(a)), format!("{}.{}.{}", a[0], a[1], a[2]));
        }

        #[test]
        fn anything_is_safe(text in "\\PC{0,30}") {
            let v = normalized_version(&text);
            prop_assert!(v.bytes().all(|b| b.is_ascii_digit() || b == b'.'));
            let _ = version_from_release(text.as_bytes());
        }
    }
}
