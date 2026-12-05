//! tst_sync_xml: WebDAV multistatus parsing (namespace prefixes, propstat variants, garbage)
//! and HTTP dates.

use brulion_sync::*;
fn utc(y: i64, m: i64, d: i64, h: i64, min: i64, s: i64) -> i64 {
    // Days from the civil date (Howard Hinnant's algorithm).
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    ((days * 24 + h) * 60 + min) * 60_000 + s * 1000
}

fn resource(href: &str, collection: bool, etag: &str, mtime: i64, size: i64) -> DavResource {
    DavResource {
        href: href.into(),
        is_collection: collection,
        etag: etag.into(),
        mtime,
        size,
        ..DavResource::default()
    }
}

const NEXTCLOUD: &str = "<?xml version=\"1.0\"?>\n\
<d:multistatus xmlns:d=\"DAV:\" xmlns:s=\"http://sabredav.org/ns\" xmlns:oc=\"http://owncloud.org/ns\" xmlns:nc=\"http://nextcloud.org/ns\">\n\
 <d:response>\n\
  <d:href>/remote.php/dav/files/jan/Notatki/</d:href>\n\
  <d:propstat>\n\
   <d:prop>\n\
    <d:getlastmodified>Tue, 14 Oct 2026 08:00:00 GMT</d:getlastmodified>\n\
    <d:resourcetype><d:collection/></d:resourcetype>\n\
    <d:getetag>&quot;5f1a&quot;</d:getetag>\n\
   </d:prop>\n\
   <d:status>HTTP/1.1 200 OK</d:status>\n\
  </d:propstat>\n\
  <d:propstat>\n\
   <d:prop><d:getcontentlength/></d:prop>\n\
   <d:status>HTTP/1.1 404 Not Found</d:status>\n\
  </d:propstat>\n\
 </d:response>\n\
 <d:response>\n\
  <d:href>/remote.php/dav/files/jan/Notatki/Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85.md</d:href>\n\
  <d:propstat>\n\
   <d:prop>\n\
    <d:getlastmodified>Tue, 14 Oct 2026 09:30:00 GMT</d:getlastmodified>\n\
    <d:getcontentlength>1234</d:getcontentlength>\n\
    <d:resourcetype/>\n\
    <d:getetag>\"0012ab\"</d:getetag>\n\
    <oc:size>1234</oc:size>\n\
   </d:prop>\n\
   <d:status>HTTP/1.1 200 OK</d:status>\n\
  </d:propstat>\n\
 </d:response>\n\
</d:multistatus>";

fn parse(xml: &str) -> MultistatusResult {
    parse_multistatus(xml.as_bytes())
}

#[test]
fn nextcloud_response() {
    let r = parse(NEXTCLOUD);
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        r.resources,
        vec![
            resource(
                "/remote.php/dav/files/jan/Notatki/",
                true,
                "5f1a",
                utc(2026, 10, 14, 8, 0, 0),
                0
            ),
            resource(
                "/remote.php/dav/files/jan/Notatki/Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85.md",
                false,
                "0012ab",
                utc(2026, 10, 14, 9, 30, 0),
                1234
            ),
        ]
    );
}

#[test]
fn apache_prefix_and_mixed_prefixes() {
    let xml = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:multistatus xmlns:D=\"DAV:\" xmlns:lp1=\"DAV:\">\n<D:response><D:href>http://h/dav/a.md</D:href><D:propstat><D:prop>\n<lp1:getlastmodified>Wed, 15 Oct 2026 10:00:00 GMT</lp1:getlastmodified><lp1:getcontentlength>5</lp1:getcontentlength>\n<lp1:resourcetype/><lp1:getetag>W/\"77-abc\"</lp1:getetag></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>\n</D:multistatus>";
    let r = parse(xml);
    assert!(r.ok());
    assert_eq!(
        r.resources,
        vec![resource(
            "http://h/dav/a.md",
            false,
            "77-abc",
            utc(2026, 10, 15, 10, 0, 0),
            5
        )]
    );
}

#[test]
fn default_namespace() {
    let r = parse(
        "<multistatus xmlns=\"DAV:\"><response><href>/dav/x/</href><propstat><prop><resourcetype><collection></collection></resourcetype></prop><status>HTTP/1.1 200 OK</status></propstat></response></multistatus>",
    );
    assert!(r.ok());
    assert_eq!(r.resources, vec![resource("/dav/x/", true, "", 0, 0)]);
}

#[test]
fn undeclared_prefix_is_tolerated() {
    let r = parse(
        "<d:multistatus><d:response><d:href>/a.md</d:href><d:propstat><d:prop><d:getetag>\"x\"</d:getetag></d:prop></d:propstat></d:response></d:multistatus>",
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(r.resources.len(), 1);
    assert_eq!(r.resources[0].etag, "x");
}

#[test]
fn numeric_looking_etags_stay_strings() {
    let r = parse(
        "<d:multistatus xmlns:d=\"DAV:\"><d:response><d:href>/a</d:href><d:propstat><d:prop><d:getetag>00123</d:getetag><d:resourcetype/></d:prop></d:propstat></d:response></d:multistatus>",
    );
    assert_eq!(r.resources[0].etag, "00123");
}

#[test]
fn error_statuses_and_failed_propstats() {
    let xml = "<d:multistatus xmlns:d=\"DAV:\">\n<d:response><d:href>/gone</d:href><d:status>HTTP/1.1 404 Not Found</d:status></d:response>\n<d:response><d:href>/ok</d:href><d:propstat><d:prop><d:getetag>\"x\"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>\n<d:propstat><d:prop><d:getcontentlength>99</d:getcontentlength></d:prop><d:status>HTTP/1.1 403 Forbidden</d:status></d:propstat></d:response>\n</d:multistatus>";
    assert_eq!(
        parse(xml).resources,
        vec![resource("/ok", false, "x", 0, 0)]
    );
}

#[test]
fn garbage_values_and_missing_hrefs() {
    let xml = "<d:multistatus xmlns:d=\"DAV:\">\n<d:response><d:propstat><d:prop><d:getetag>\"x\"</d:getetag></d:prop></d:propstat></d:response>\n<d:response><d:href>/a</d:href><d:propstat><d:prop><d:getlastmodified>wczoraj</d:getlastmodified><d:getcontentlength>-5</d:getcontentlength></d:prop></d:propstat></d:response>\n<d:response><d:href>/b</d:href><d:propstat><d:prop><d:getcontentlength>12.7</d:getcontentlength></d:prop></d:propstat></d:response>\n<d:response><d:href>/c</d:href><d:propstat><d:prop><d:getcontentlength>dużo</d:getcontentlength></d:prop></d:propstat></d:response>\n</d:multistatus>";
    assert_eq!(
        parse(xml).resources,
        vec![
            resource("/a", false, "", 0, 0),
            resource("/b", false, "", 0, 12),
            resource("/c", false, "", 0, 0)
        ]
    );
}

#[test]
fn out_of_range_sizes_count_as_invalid() {
    for (length, size) in [
        ("5000000000", 5_000_000_000),
        ("9007199254740993", 9_007_199_254_740_993),
        ("9223372036854775807", i64::MAX),
        ("9223372036854775808", 0),
        ("99999999999999999999", 0),
        ("1e30", 0),
        ("inf", 0),
        ("nan", 0),
        ("  42 ", 42),
    ] {
        let xml = format!(
            "<d:multistatus xmlns:d=\"DAV:\"><d:response><d:href>/a</d:href><d:propstat><d:prop><d:getcontentlength>{length}</d:getcontentlength></d:prop></d:propstat></d:response></d:multistatus>"
        );
        let r = parse(&xml);
        assert_eq!(r.resources.len(), 1);
        assert_eq!(r.resources[0].size, size, "{length}");
    }
}

#[test]
fn empty_multistatus() {
    for xml in [
        "<d:multistatus xmlns:d=\"DAV:\"></d:multistatus>",
        "<d:multistatus xmlns:d=\"DAV:\"/>",
    ] {
        let r = parse(xml);
        assert!(r.ok());
        assert!(r.resources.is_empty());
    }
}

#[test]
fn unknown_elements_are_skipped() {
    let xml = "<d:multistatus xmlns:d=\"DAV:\" xmlns:x=\"urn:x\"><x:sync-token>7</x:sync-token>\n<d:response><d:href>/n.md</d:href><x:extra><d:href>/nie-ten</d:href></x:extra>\n<d:propstat><d:prop><x:owner><d:getetag>\"zły\"</d:getetag></x:owner><d:getetag>\"dobry\"</d:getetag></d:prop></d:propstat></d:response>\n</d:multistatus>";
    let r = parse(xml);
    assert!(r.ok());
    assert_eq!(r.resources, vec![resource("/n.md", false, "dobry", 0, 0)]);
}

#[test]
fn not_a_multistatus() {
    for xml in [
        "",
        "<html><body>Login</body></html>",
        "not xml at all",
        "<a><b></a>",
        "<d:multistatus xmlns:d=\"DAV:\"><d:response><d:href>/a",
        "{\"error\":\"Unauthorized\"}",
    ] {
        let r = parse(xml);
        assert!(!r.ok(), "{xml}");
        assert!(r.resources.is_empty());
    }
}

#[test]
fn parse_status_line_cases() {
    assert_eq!(parse_status_line("HTTP/1.1 207 Multi-Status"), Some(207));
    assert_eq!(parse_status_line("HTTP/1.1 404 Not Found"), Some(404));
    assert_eq!(parse_status_line("garbage"), None);
    assert_eq!(parse_status_line(""), None);
}

#[test]
fn propfind_body_asks_for_the_needed_properties() {
    let body = String::from_utf8(propfind_body().to_vec()).unwrap();
    for p in [
        "getetag",
        "getlastmodified",
        "getcontentlength",
        "resourcetype",
    ] {
        assert!(body.contains(&format!("<d:{p}/>")));
    }
    assert!(body.contains("xmlns:d=\"DAV:\""));
    assert!(body.contains("<oc:fileid/>"));
    assert!(body.contains("xmlns:oc=\"http://owncloud.org/ns\""));
}

#[test]
fn file_ids() {
    let head = "<d:multistatus xmlns:d=\"DAV:\" xmlns:oc=\"http://owncloud.org/ns\"><d:response><d:href>/Zażółć.md</d:href>";
    let tail = "</d:response></d:multistatus>";
    let rows = [
        (
            format!("{head}<d:propstat><d:prop><d:getetag>\"x\"</d:getetag><oc:fileid>00000123ocabc</oc:fileid></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>{tail}"),
            "00000123ocabc",
        ),
        (
            format!("{head}<d:propstat><d:prop><OC:fileid xmlns:OC=\"http://owncloud.org/ns\"> 42 </OC:fileid></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>{tail}"),
            "42",
        ),
        (
            "<multistatus xmlns=\"DAV:\"><response><href>/a.md</href><propstat><prop><fileid xmlns=\"http://owncloud.org/ns\">7</fileid></prop><status>HTTP/1.1 200 OK</status></propstat></response></multistatus>".to_owned(),
            "7",
        ),
        (
            format!("{head}<d:propstat><d:prop><d:getetag>\"x\"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat><d:propstat><d:prop><oc:fileid/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>{tail}"),
            "",
        ),
        (
            format!("{head}<d:propstat><d:prop><d:getetag>\"x\"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>{tail}"),
            "",
        ),
    ];
    for (xml, expected) in rows {
        let r = parse(&xml);
        assert!(r.ok(), "{}", r.error);
        assert_eq!(r.resources.len(), 1);
        assert_eq!(r.resources[0].file_id, expected);
    }
}

#[test]
fn http_dates() {
    let rows = [
        ("Tue, 14 Oct 2026 08:00:00 GMT", utc(2026, 10, 14, 8, 0, 0)),
        ("Sun, 6 Nov 1994 08:49:37 GMT", utc(1994, 11, 6, 8, 49, 37)),
        (
            "Sunday, 06-Nov-94 08:49:37 GMT",
            utc(1994, 11, 6, 8, 49, 37),
        ),
        ("Sun Nov  6 08:49:37 1994", utc(1994, 11, 6, 8, 49, 37)),
        (
            "Tue, 14 Oct 2026 10:00:00 +0200",
            utc(2026, 10, 14, 8, 0, 0),
        ),
        ("Tue, 14 Oct 2026 08:00:00 UTC", utc(2026, 10, 14, 8, 0, 0)),
        ("14 Oct 2026 08:00:00", utc(2026, 10, 14, 8, 0, 0)),
        ("2026-10-14T08:00:00Z", utc(2026, 10, 14, 8, 0, 0)),
        ("2026-10-14T10:00:00+02:00", utc(2026, 10, 14, 8, 0, 0)),
        ("2026-10-14T08:00:00", utc(2026, 10, 14, 8, 0, 0)),
        ("wczoraj", 0),
        ("", 0),
        ("Tue, 14 Paź 2026 08:00:00 GMT", 0),
        ("Tue, 31 Feb 2026 08:00:00 GMT", 0),
        ("Tue, 14 Oct 2026 25:00:00 GMT", 0),
    ];
    for (text, expected) in rows {
        assert_eq!(parse_http_date(text), expected, "{text}");
    }
}

#[test]
fn written_listings_read_back() {
    let folder = DavResource {
        href: "/remote.php/dav/files/jan/Notatki/%C5%81%C3%B3d%C5%BA/".into(),
        is_collection: true,
        etag: "d1".into(),
        mtime: 1_790_000_000_000,
        ..DavResource::default()
    };
    let file = DavResource {
        href: "/remote.php/dav/files/jan/Notatki/a%26b%20%3Cx%3E.md".into(),
        etag: "e&<\"1".into(),
        size: 12345,
        file_id: "00000042oc".into(),
        ..DavResource::default()
    };
    let unknown_time = DavResource {
        href: "/x.bin".into(),
        ..DavResource::default()
    };
    let all = vec![folder, file, unknown_time];
    let parsed = parse_multistatus(&write_multistatus(&all));
    assert!(parsed.ok());
    assert_eq!(parsed.resources, all);
    assert!(parse_multistatus(&write_multistatus(&[])).ok());
    assert_eq!(
        http_date(1_790_000_000_000),
        "Mon, 21 Sep 2026 14:13:20 GMT"
    );
}
