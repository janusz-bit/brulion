//! tst_sync_url: URLs, path encoding, hrefs, ETags, Basic auth, error codes and conflict copies
//! (the job pool's rows are in `pool.rs`).

use brulion_sync::*;
use brulion_vault::types::FileStat;
use jiff::civil::date;
use unicode_normalization::UnicodeNormalization;

const NC: &str = "https://cloud.example.com/remote.php/dav/files/";

#[test]
fn nextcloud_dav_url_rows() {
    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "https://cloud.example.com",
            "jan",
            "Notatki",
            format!("{NC}jan/Notatki"),
        ),
        (
            "cloud.example.com/",
            "jan",
            "Notatki/",
            format!("{NC}jan/Notatki"),
        ),
        (
            "  cloud.example.com///  ",
            "jan",
            "/Notatki",
            format!("{NC}jan/Notatki"),
        ),
        (
            "http://192.168.1.10:8080/nextcloud/",
            "jan",
            "N",
            "http://192.168.1.10:8080/nextcloud/remote.php/dav/files/jan/N".into(),
        ),
        (
            "cloud.example.com",
            "jan",
            "Dokumenty/Moje notatki/Zażółć",
            format!("{NC}jan/Dokumenty/Moje%20notatki/Za%C5%BC%C3%B3%C5%82%C4%87"),
        ),
        (
            "cloud.example.com",
            "jan.kowalski@poczta.pl",
            "N",
            format!("{NC}jan.kowalski%40poczta.pl/N"),
        ),
        (
            "cloud.example.com",
            "Łukasz Ż",
            "N",
            format!("{NC}%C5%81ukasz%20%C5%BB/N"),
        ),
        ("cloud.example.com", "jan", "", format!("{NC}jan")),
        ("cloud.example.com", "jan", "/", format!("{NC}jan")),
        (
            "https://cloud.example.com/remote.php/dav/files/jan/",
            "jan",
            "N",
            format!("{NC}jan/N"),
        ),
        (
            "https://cloud.example.com/nc/index.php/apps/files/?dir=/",
            "jan",
            "N",
            "https://cloud.example.com/nc/remote.php/dav/files/jan/N".into(),
        ),
        (
            "https://cloud.example.com/apps/files/",
            "jan",
            "N",
            format!("{NC}jan/N"),
        ),
        (
            "https://cloud.example.com/login",
            "jan",
            "N",
            format!("{NC}jan/N"),
        ),
        (
            "h.pl",
            "jan",
            "./a/../b//c",
            "https://h.pl/remote.php/dav/files/jan/b/c".into(),
        ),
        (
            "https://jan:Zażółć-tajne@cloud.example.com/",
            "jan",
            "N",
            format!("{NC}jan/N"),
        ),
        (
            "jan:tajne@cloud.example.com",
            "jan",
            "N",
            format!("{NC}jan/N"),
        ),
        (
            "http://jan@192.168.1.10:8080/nc",
            "jan",
            "N",
            "http://192.168.1.10:8080/nc/remote.php/dav/files/jan/N".into(),
        ),
    ];
    for (server, user, folder, expected) in rows {
        assert_eq!(
            nextcloud_dav_url(server, user, folder),
            expected,
            "{server}"
        );
    }
}

#[test]
fn encode_path_cases() {
    assert_eq!(encode_path("a b/ż#?.md"), "a%20b/%C5%BC%23%3F.md");
    assert_eq!(encode_path("/a//b/"), "a/b");
    assert_eq!(encode_path(""), "");
    assert_eq!(encode_path("100%.md"), "100%25.md");
}

#[test]
fn join_url_cases() {
    assert_eq!(
        join_url("https://h/dav/", "Zeszyt/Notatka.md", false),
        "https://h/dav/Zeszyt/Notatka.md"
    );
    assert_eq!(join_url("https://h/dav", "", true), "https://h/dav/");
    assert_eq!(
        join_url("https://h/dav", "folder", true),
        "https://h/dav/folder/"
    );
    assert_eq!(
        join_url("https://h/dav//", "ą ę.md", false),
        "https://h/dav/%C4%85%20%C4%99.md"
    );
}

#[test]
fn decode_segment_rows() {
    for (segment, expected) in [
        ("%C5%BC", "ż"),
        ("abc", "abc"),
        ("100%", "100%"),
        ("a%zzb", "a%zzb"),
        ("%FF%FE", "%FF%FE"),
        ("Moje%20notatki", "Moje notatki"),
        ("a%2Fb", "a/b"),
    ] {
        assert_eq!(decode_segment(segment), expected, "{segment}");
    }
}

#[test]
fn trim_trailing_slashes_cases() {
    assert_eq!(trim_trailing_slashes("https://h/a//"), "https://h/a");
    assert_eq!(trim_trailing_slashes("///"), "");
    assert_eq!(trim_trailing_slashes("a"), "a");
}

#[test]
fn url_pathname_cases() {
    assert_eq!(url_pathname("https://h/a%20b/%C5%BC.md?x=1"), "/a b/ż.md");
    assert_eq!(url_pathname("/a%20b/"), "/a b/");
    assert_eq!(url_pathname("https://h/a/../b/x.md#frag"), "/b/x.md");
    assert_eq!(url_pathname("https://h"), "");
}

#[test]
fn href_pathname_cases() {
    assert_eq!(
        href_pathname("notatka.md", "https://h/dav/folder/"),
        "/dav/folder/notatka.md"
    );
    assert_eq!(
        href_pathname("https://other/dav/x.md", "https://h/dav/"),
        "/dav/x.md"
    );
    assert_eq!(href_pathname("/dav/%C5%BC/", "https://h/dav/"), "/dav/ż/");
    assert_eq!(
        href_pathname("  sub/%C4%87.md  ", "https://h/dav/"),
        "/dav/sub/ć.md"
    );
}

#[test]
fn relative_to_rows() {
    let rows = [
        ("/dav/files/jan/N/a.md", "/dav/files/jan/N", Some("a.md")),
        ("/dav/files/jan/N/", "/dav/files/jan/N", Some("")),
        ("/dav/files/jan/N//sub/", "/dav/files/jan/N/", Some("sub")),
        ("/DAV/files/jan/N/a.md", "/dav/files/jan/N", Some("a.md")),
        ("/dav/files/jan/Other/a.md", "/dav/files/jan/N", None),
        ("/dav/files/jan/N/../x", "/dav/files/jan/N", None),
        ("/dav", "/dav/files", None),
        ("/dav/N/Łódź/Ćma.md", "/dav/N", Some("Łódź/Ćma.md")),
    ];
    for (pathname, base, expected) in rows {
        assert_eq!(
            relative_to(pathname, base).as_deref(),
            expected,
            "{pathname}"
        );
    }
}

#[test]
fn relative_to_compares_nfc_and_nfd() {
    let nfd: String = "/dav/Zażół/a.md".nfd().collect();
    assert_ne!(nfd, nfd.nfc().collect::<String>());
    assert_eq!(relative_to(&nfd, "/dav/Zażół").as_deref(), Some("a.md"));
    let base_nfd: String = "/dav/Zażół".nfd().collect();
    assert_eq!(
        relative_to("/dav/Zażół/b.md", &base_nfd).as_deref(),
        Some("b.md")
    );
}

#[test]
fn normalize_etag_rows() {
    for (etag, expected) in [
        ("\"abc\"", "abc"),
        ("W/\"abc\"", "abc"),
        ("w/\"abc\"", "abc"),
        (" &quot;abc&quot; ", "abc"),
        ("", ""),
        ("plain", "plain"),
        ("\"", "\""),
    ] {
        assert_eq!(normalize_etag(etag), expected, "{etag}");
    }
}

#[test]
fn quote_etag_cases() {
    assert_eq!(quote_etag("abc"), "\"abc\"");
    assert_eq!(quote_etag("\"abc\""), "\"abc\"");
}

#[test]
fn basic_auth_is_utf8() {
    assert_eq!(basic_auth("jan", "hasło"), "Basic amFuOmhhc8WCbw==");
    assert_eq!(basic_auth("", ""), "Basic Og==");
}

#[test]
fn code_for_status_rows() {
    for (status, name) in [
        (401, "auth"),
        (403, "forbidden"),
        (404, "not-found"),
        (405, "not-allowed"),
        (409, "conflict"),
        (410, "not-found"),
        (412, "precondition"),
        (413, "too-large"),
        (423, "locked"),
        (507, "insufficient-storage"),
        (500, "server"),
        (502, "server"),
        (400, "http"),
        (418, "http"),
    ] {
        assert_eq!(web_dav_error_code_name(code_for_status(status)), name);
    }
}

#[test]
fn error_helpers() {
    let precondition = WebDavError::from_status(412, "PUT failed", "");
    assert!(precondition.is_error());
    assert!(precondition.is(WebDavErrorCode::Precondition));
    assert!(!precondition.is_fatal());
    for code in [
        WebDavErrorCode::Auth,
        WebDavErrorCode::Network,
        WebDavErrorCode::Timeout,
    ] {
        assert!(WebDavError::make(code, "x", "").is_fatal());
    }
    assert!(!WebDavError::make(WebDavErrorCode::Server, "x", "").is_fatal());
    assert!(!WebDavError::default().is_error());
    assert_eq!(web_dav_error_code_name(WebDavErrorCode::None), "");
    assert_eq!(web_dav_error_code_name(WebDavErrorCode::Timeout), "timeout");
    assert_eq!(web_dav_error_code_name(WebDavErrorCode::Parse), "parse");
    assert_eq!(
        web_dav_error_code_name(WebDavErrorCode::Oversized),
        "oversized"
    );
    assert!(!WebDavError::make(WebDavErrorCode::Oversized, "x", "").is_fatal());
    assert_eq!(
        sync_error_code_name(SyncErrorCode::RemoteEmpty),
        "remote-empty"
    );
    assert_eq!(
        sync_error_code_name(SyncErrorCode::LocalEmpty),
        "local-empty"
    );
    assert!(SyncError::new(SyncErrorCode::RemoteBusy, "zajęty").is(SyncErrorCode::RemoteBusy));
    assert!(!SyncError::default().is_error());
}

fn t() -> jiff::civil::DateTime {
    date(2026, 10, 14).at(9, 5, 7, 0)
}

#[test]
fn conflict_stamp_format() {
    assert_eq!(conflict_stamp(t()), "20261014-090507");
}

#[test]
fn conflict_copy_path_rows() {
    for (path, device, expected) in [
        (
            "Notatka.md",
            "laptop",
            "Notatka.conflict-laptop-20261014-090507.md",
        ),
        (
            "journals/2026-10-14.md",
            "Telefon",
            "journals/2026-10-14.conflict-Telefon-20261014-090507.md",
        ),
        (
            "assets/zdjęcie.png",
            "pc",
            "assets/zdjęcie.conflict-pc-20261014-090507.png",
        ),
        ("README", "pc", "README.conflict-pc-20261014-090507"),
        (
            "a.b/.hidden",
            "pc",
            "a.b/.hidden.conflict-pc-20261014-090507",
        ),
        (
            "Plan.md",
            "Mój laptop",
            "Plan.conflict-Mój-laptop-20261014-090507.md",
        ),
    ] {
        assert_eq!(conflict_copy_path(path, device, t()), expected);
    }
}

#[test]
fn conflict_copies_are_recognised_by_paths() {
    assert!(brulion_util::paths::is_conflict_copy(&conflict_copy_path(
        "Strona.md",
        "Mój laptop",
        t()
    )));
}

#[test]
fn sanitize_device_name_rows() {
    for (device, expected) in [
        ("Mój laptop", "Mój-laptop"),
        ("  Pixel 8 / Łukasz  ", "Pixel-8-Łukasz"),
        ("a.b:c", "a-b-c"),
        ("///", "urzadzenie"),
        ("", "urzadzenie"),
        ("moj_pc-2", "moj_pc-2"),
    ] {
        assert_eq!(sanitize_device_name(device), expected, "{device}");
    }
}

#[test]
fn sanitize_device_name_is_bounded() {
    assert_eq!(sanitize_device_name(&"x".repeat(100)).len(), 40);
    let x39 = "x".repeat(39);
    assert_eq!(sanitize_device_name(&format!("{x39} y")), x39);
    let cjk = "𠀀";
    assert_eq!(sanitize_device_name(&format!("{x39}{cjk}{cjk}")), x39);
    let x38 = "x".repeat(38);
    assert_eq!(
        sanitize_device_name(&format!("{x38}{cjk}y")),
        format!("{x38}{cjk}")
    );
    assert_eq!(
        sanitize_device_name(&format!("{cjk} telefon")),
        format!("{cjk}-telefon")
    );
}

#[test]
fn parse_brulion_conflict_cases() {
    let parsed =
        parse_brulion_conflict("dir/Zażółć.conflict-Mój-laptop-20261014-090507.md").unwrap();
    assert_eq!(parsed.original, "dir/Zażółć.md");
    assert_eq!(parsed.device, "Mój-laptop");
    assert_eq!(parsed.time, "2026-10-14T09:05:07");
    let original = |p: &str| parse_brulion_conflict(p).unwrap().original;
    assert_eq!(original("a.conflict-pc-20261014-090507 2.md"), "a.md");
    assert_eq!(original("img.conflict-pc-20261014-090507.png"), "img.png");
    assert_eq!(original("README.conflict-pc-20261014-090507"), "README");
}

#[test]
fn parse_brulion_conflict_round_trip() {
    let copy = conflict_copy_path("Projekty/Plan.md", "Telefon Ani", t());
    assert_eq!(
        parse_brulion_conflict(&copy),
        Some(BrulionConflict {
            original: "Projekty/Plan.md".into(),
            time: "2026-10-14T09:05:07".into(),
            device: "Telefon-Ani".into()
        })
    );
}

#[test]
fn parse_brulion_conflict_rejects_other_names() {
    for path in [
        "Notatka.md",
        "Notatka.conflict-.md",
        ".conflict-pc-20261014-090507.md",
        "Notatka.conflict-pc-2026101-090507.md",
        "a.sync-conflict-20261014-101010-ABCDEFG.md",
    ] {
        assert!(parse_brulion_conflict(path).is_none(), "{path}");
    }
}

#[test]
fn find_conflicts_sorted() {
    let file = |p: &str| FileStat::new(p, false, 1, 0);
    let files = vec![
        file("b.md"),
        file("b.conflict-Telefon-20261015-080000.md"),
        file("a.sync-conflict-20261014-101010-ABCDEFG.md"),
        file("a.md"),
        file("a.conflict-pc-20261013-120000.md"),
        file("zdjęcia/kot.sync-conflict-20261014-101010-XYZ1234.jpg"),
        FileStat::new("x.sync-conflict-20261014-101010-ABCDEFG", true, 0, 0),
    ];
    let c = |o: &str, copy: &str, time: &str, device: &str, source| ConflictCopy {
        original: o.into(),
        copy: copy.into(),
        time: time.into(),
        device: device.into(),
        source,
    };
    use ConflictSource::*;
    assert_eq!(
        find_conflicts(&files),
        vec![
            c(
                "a.md",
                "a.conflict-pc-20261013-120000.md",
                "2026-10-13T12:00:00",
                "pc",
                Brulion
            ),
            c(
                "a.md",
                "a.sync-conflict-20261014-101010-ABCDEFG.md",
                "2026-10-14T10:10:10",
                "ABCDEFG",
                Syncthing
            ),
            c(
                "b.md",
                "b.conflict-Telefon-20261015-080000.md",
                "2026-10-15T08:00:00",
                "Telefon",
                Brulion
            ),
            c(
                "zdjęcia/kot.jpg",
                "zdjęcia/kot.sync-conflict-20261014-101010-XYZ1234.jpg",
                "2026-10-14T10:10:10",
                "XYZ1234",
                Syncthing
            ),
        ]
    );
    assert!(find_conflicts(&[file("a.md"), file("b/c.md")]).is_empty());
    assert!(find_conflicts(&[]).is_empty());
}
