//! Comprehensive tests for the pure-Rust SSRF-guarded OpenGraph / oEmbed link-preview parser,
//! fetcher, and device-local cache in `brulion-webpicture`.

use std::collections::{BTreeMap, HashMap};

use brulion_webpicture::*;
use sha2::{Digest as _, Sha256};

// ---------------------------------------------------------------------------
// Mock PictureHttp & CacheFs harnesses
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct MockNet {
    next: u64,
    requests: Vec<(u64, PictureRequest)>,
    aborted: Vec<u64>,
}

impl PictureHttp for MockNet {
    fn start(&mut self, request: &PictureRequest) -> u64 {
        self.next += 1;
        self.requests.push((self.next, request.clone()));
        self.next
    }

    fn abort(&mut self, id: u64) {
        self.aborted.push(id);
    }
}

impl MockNet {
    fn last_id(&self) -> u64 {
        self.requests.last().expect("at least one request").0
    }
}

fn ok_html(body: impl AsRef<[u8]>) -> Finished {
    Finished {
        status: 200,
        data: body.as_ref().to_vec(),
        content_type: "text/html; charset=utf-8".into(),
        ..Finished::default()
    }
}

fn ok_json(body: impl AsRef<[u8]>) -> Finished {
    Finished {
        status: 200,
        data: body.as_ref().to_vec(),
        content_type: "application/json; charset=utf-8".into(),
        ..Finished::default()
    }
}

#[derive(Debug, Default)]
struct MemFolder {
    files: BTreeMap<String, (Vec<u8>, i64, Option<i64>)>,
    now: i64,
}

impl MemFolder {
    fn at(now: i64) -> Self {
        Self {
            files: BTreeMap::new(),
            now,
        }
    }
}

impl CacheFs for MemFolder {
    fn file_names(&self, dir: &str) -> Vec<String> {
        let prefix = if dir.ends_with('/') {
            dir.to_owned()
        } else {
            format!("{dir}/")
        };
        self.files
            .keys()
            .filter_map(|p| {
                p.strip_prefix(&prefix)
                    .filter(|n| !n.contains('/'))
                    .map(str::to_owned)
            })
            .collect()
    }

    fn exists(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }

    fn make_path(&mut self, _dir: &str) -> bool {
        true
    }

    fn write(&mut self, path: &str, data: &[u8]) -> bool {
        self.files
            .insert(path.into(), (data.to_vec(), self.now, None));
        true
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path).map(|f| f.0.clone())
    }

    fn remove(&mut self, path: &str) -> bool {
        self.files.remove(path).is_some()
    }

    fn size(&self, path: &str) -> i64 {
        self.files.get(path).map_or(0, |f| f.0.len() as i64)
    }

    fn modified(&self, path: &str) -> i64 {
        self.files.get(path).map_or(0, |f| f.1)
    }

    fn last_read(&self, path: &str) -> Option<i64> {
        self.files.get(path).and_then(|f| f.2)
    }

    fn set_modified(&mut self, path: &str, time: i64) {
        if let Some(f) = self.files.get_mut(path) {
            f.1 = time;
        }
    }
}

const NOW: i64 = 1_790_000_000;

// ---------------------------------------------------------------------------
// 1. SHA-256 & URL normalization
// ---------------------------------------------------------------------------

#[test]
fn sha256_matches_rustcrypto_and_fips_vectors() {
    let cases: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"abc".to_vec(),
        b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq".to_vec(),
        "Zażółć gęślą jaźń — ąćęłńóśźżĄĆĘŁŃÓŚŹŻ".as_bytes().to_vec(),
        vec![b'a'; 55],
        vec![b'a'; 56],
        vec![b'a'; 63],
        vec![b'a'; 64],
        vec![b'a'; 65],
        vec![b'x'; 128],
        (0u8..=255).cycle().take(4099).collect(),
    ];
    for input in &cases {
        let got = link_preview::sha256_hex(input);
        let expected: String = Sha256::digest(input)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(got, expected, "mismatch for len={}", input.len());
    }
    assert_eq!(
        link_preview::sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn preview_cache_key_normalizes_fragment_default_port_and_empty_path() {
    let a = Url::new("https://example.com");
    let b = Url::new("https://EXAMPLE.COM:443/#sekcja");
    let c = Url::new("https://example.com/");
    assert_eq!(preview_cache_key(&a), preview_cache_key(&b));
    assert_eq!(preview_cache_key(&a), preview_cache_key(&c));
    assert_eq!(preview_cache_key(&a).len(), 64);

    let http_default = Url::new("http://example.com:80/post?id=1#top");
    let http_plain = Url::new("http://example.com/post?id=1");
    assert_eq!(
        preview_cache_key(&http_default),
        preview_cache_key(&http_plain)
    );

    let custom_port = Url::new("https://example.com:8443/");
    assert_ne!(preview_cache_key(&a), preview_cache_key(&custom_port));
}

// ---------------------------------------------------------------------------
// 2. HTML entity decoding & OpenGraph / Twitter Card / <title> / oEmbed parser
// ---------------------------------------------------------------------------

#[test]
fn decodes_html_entities_and_preserves_polish_diacritics() {
    assert_eq!(
        decode_html_entities("A &amp; B &lt;C&gt; &quot;D&quot; &#39;E&#x27; &apos;F&apos;"),
        "A & B <C> \"D\" 'E' 'F'"
    );
    // Polish diacritics as raw UTF-8 and numeric decimal/hex entities.
    assert_eq!(
        decode_html_entities("&#261;&#x107;ę&#322;&#x144;óśź&#380; ĄĆĘŁŃÓŚŹŻ"),
        "ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ"
    );
    // Must never double-decode.
    assert_eq!(
        decode_html_entities("&amp;lt;script&amp;gt;"),
        "&lt;script&gt;"
    );
    // NUL, surrogates, out-of-range, and unterminated entities stay safe.
    assert_eq!(
        decode_html_entities("a&#0;b&#xD800;c&#x110000;d&unknown;e&"),
        "a&#0;b&#xD800;c&#x110000;d&unknown;e&"
    );
}

#[test]
fn parses_opengraph_with_polish_diacritics_and_relative_urls() {
    let base = Url::new("https://blog.przyklad.pl/wpisy/zolw");
    let html = r#"<!doctype html>
<html lang="pl">
<head>
  <meta charset="utf-8">
  <title>Fallback tytuł &mdash; ignorowany</title>
  <meta property="og:title" content="Zażółć gęślą jaźń &amp; &quot;Brulion&quot; &#39;2026&#39;">
  <meta property="og:description" content="Krótki opis: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ &lt;bezpieczny&gt;">
  <meta property="og:site_name" content="Blog Źdźbło">
  <meta property="og:url" content="https://blog.przyklad.pl/wpisy/zolw-kanoniczny">
  <meta property="og:image" content="/obrazy/okladka.png">
  <link rel="shortcut icon" href="/ikona.ico">
  <link rel="alternate" type="application/json+oembed" href="https://blog.przyklad.pl/oembed?url=https%3A%2F%2Fblog.przyklad.pl%2Fwpisy%2Fzolw&amp;format=json">
</head>
<body>
  <meta property="og:title" content="IGNORED BODY META">
</body>
</html>"#;

    let preview = parse_html_link_preview(&base, html.as_bytes());
    assert_eq!(
        preview.url,
        "https://blog.przyklad.pl/wpisy/zolw-kanoniczny"
    );
    assert_eq!(
        preview.title.as_deref(),
        Some("Zażółć gęślą jaźń & \"Brulion\" '2026'")
    );
    assert_eq!(
        preview.description.as_deref(),
        Some("Krótki opis: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ <bezpieczny>")
    );
    assert_eq!(preview.site_name.as_deref(), Some("Blog Źdźbło"));
    assert_eq!(
        preview.image_url.as_deref(),
        Some("https://blog.przyklad.pl/obrazy/okladka.png")
    );
    assert_eq!(
        preview.favicon_url.as_deref(),
        Some("https://blog.przyklad.pl/ikona.ico")
    );
    assert_eq!(
        preview.oembed_url.as_deref(),
        Some(
            "https://blog.przyklad.pl/oembed?url=https%3A%2F%2Fblog.przyklad.pl%2Fwpisy%2Fzolw&format=json"
        )
    );
}

#[test]
fn parses_twitter_card_and_title_fallbacks_and_ignores_scripts_and_comments() {
    let base = Url::new("https://docs.example.org/guide");
    let twitter_html = r#"<html><head>
      <!-- <meta property="og:title" content="Commented out title"> -->
      <script>
        var fake = "<meta property='og:title' content='Injected from script'></head>";
      </script>
      <style>/* <meta property="og:description" content="Injected from style"> */</style>
      <meta name="twitter:title" content="Twitter Card Tytuł — łąka">
      <meta name="twitter:description" content="Opis z Twittera &#x2014; żółw">
      <meta name="twitter:image" content="//cdn.example.org/thumb.webp">
      <link rel="canonical" href="/guide/canonical">
      <title>HTML Title Fallback</title>
    </head></html>"#;

    let preview = parse_html_link_preview(&base, twitter_html.as_bytes());
    assert_eq!(preview.url, "https://docs.example.org/guide/canonical");
    assert_eq!(preview.title.as_deref(), Some("Twitter Card Tytuł — łąka"));
    assert_eq!(
        preview.description.as_deref(),
        Some("Opis z Twittera — żółw")
    );
    assert_eq!(
        preview.image_url.as_deref(),
        Some("https://cdn.example.org/thumb.webp")
    );

    // Pure <title> + <meta name="description"> fallback.
    let title_only = r#"<html><head>
      <title>  Prosty   tytuł
      z   nową   linią  </title>
      <meta name="description" content="Zwykły opis strony">
      <meta name="application-name" content="Moja Aplikacja">
    </head></html>"#;
    let fallback = parse_html_link_preview(&base, title_only.as_bytes());
    assert_eq!(fallback.title.as_deref(), Some("Prosty tytuł z nową linią"));
    assert_eq!(fallback.description.as_deref(), Some("Zwykły opis strony"));
    assert_eq!(fallback.site_name.as_deref(), Some("Moja Aplikacja"));
}

#[test]
fn parser_rejects_second_order_ssrf_and_unsafe_schemes_in_metadata() {
    let base = Url::new("https://public.example.com/article");
    let hostile_html = r#"<html><head>
      <meta property="og:title" content="Legit Title">
      <meta property="og:url" content="http://127.0.0.1/admin">
      <link rel="canonical" href="javascript:alert(1)">
      <meta property="og:image" content="http://127.0.0.1:8080/internal.png">
      <meta name="twitter:image" content="javascript:alert(1)">
      <link rel="icon" href="data:image/svg+xml,<svg onload=alert(1)>">
      <link rel="alternate" type="application/json+oembed" href="http://169.254.169.254/latest/meta-data">
    </head></html>"#;

    let preview = parse_html_link_preview(&base, hostile_html.as_bytes());
    // Canonical falls back safely to base URL.
    assert_eq!(preview.url, "https://public.example.com/article");
    assert_eq!(preview.title.as_deref(), Some("Legit Title"));
    assert_eq!(preview.image_url, None);
    assert_eq!(preview.favicon_url, None);
    assert_eq!(preview.oembed_url, None);

    // Also test private IPv6, RFC1918, CGNAT, .local, .internal, userinfo in og:image.
    for bad_img in [
        "http://[::1]/a.png",
        "http://10.0.0.1/a.png",
        "http://172.16.0.1/a.png",
        "http://192.168.1.1/a.png",
        "http://100.64.0.1/a.png",
        "http://[fe80::1]/a.png",
        "http://[fd00::1]/a.png",
        "http://[::ffff:127.0.0.1]/a.png",
        "http://printer.local/a.png",
        "http://secret.internal/a.png",
        "http://localhost/a.png",
        "https://user:pass@public.example.com/a.png",
        "file:///etc/passwd",
        "data:image/png;base64,iVBORw0KGgo=",
    ] {
        let html = format!(
            r#"<html><head><meta property="og:title" content="T"><meta property="og:image" content="{bad_img}"></head></html>"#
        );
        let parsed = parse_html_link_preview(&base, html.as_bytes());
        assert_eq!(
            parsed.image_url, None,
            "must reject hostile og:image: {bad_img}"
        );
    }
}

#[test]
fn parser_enforces_field_length_caps_and_html_scan_cap() {
    let base = Url::new("https://example.com/long");
    let long_title: String = "ż".repeat(MAX_TITLE_CHARS + 100);
    let long_desc: String = "ą".repeat(MAX_DESCRIPTION_CHARS + 200);
    let long_site: String = "ł".repeat(MAX_SITE_NAME_CHARS + 50);
    let html = format!(
        r#"<html><head>
          <meta property="og:title" content="{long_title}">
          <meta property="og:description" content="{long_desc}">
          <meta property="og:site_name" content="{long_site}">
        </head></html>"#
    );
    let preview = parse_html_link_preview(&base, html.as_bytes());
    assert_eq!(
        preview.title.as_deref().unwrap().chars().count(),
        MAX_TITLE_CHARS
    );
    assert_eq!(
        preview.description.as_deref().unwrap().chars().count(),
        MAX_DESCRIPTION_CHARS
    );
    assert_eq!(
        preview.site_name.as_deref().unwrap().chars().count(),
        MAX_SITE_NAME_CHARS
    );

    // Metadata placed past MAX_HTML_SCAN_BYTES must not be scanned.
    let mut padded = b"<html><head>".to_vec();
    padded.extend(vec![b' '; MAX_HTML_SCAN_BYTES + 1024]);
    padded.extend_from_slice(br#"<meta property="og:title" content="Too Far"></head></html>"#);
    let truncated = parse_html_link_preview(&base, &padded);
    assert_eq!(truncated.title, None);
}

#[test]
fn oembed_json_parser_handles_unicode_nested_objects_and_blocks_private_thumbnails() {
    let base = Url::new("https://oembed.example.com/v1");
    let valid = r#"{
      "version": "1.0",
      "type": "link",
      "title": "Artyku\u0142 o \u017c\u00f3\u0142wiu — \u0105\u0107\u0119",
      "provider_name": "Przyk\u0142ad.pl",
      "author_name": "Jan \u015aliwi\u0144ski",
      "thumbnail_url": "https://cdn.example.com/thumb.jpg",
      "html": "<script>alert(1)</script>",
      "nested": {"a": [1, 2, {"b": true}]}
    }"#
    .as_bytes();
    let parsed = parse_oembed_json(&base, valid).expect("valid oEmbed");
    assert_eq!(parsed.title.as_deref(), Some("Artykuł o żółwiu — ąćę"));
    assert_eq!(parsed.provider_name.as_deref(), Some("Przykład.pl"));
    assert_eq!(parsed.author_name.as_deref(), Some("Jan Śliwiński"));
    assert_eq!(
        parsed.thumbnail_url.as_deref(),
        Some("https://cdn.example.com/thumb.jpg")
    );

    // Private thumbnail_url must be stripped.
    let hostile = br#"{
      "type": "link",
      "title": "Safe Title",
      "thumbnail_url": "http://127.0.0.1/secret.png"
    }"#;
    let parsed_hostile = parse_oembed_json(&base, hostile).expect("parsed");
    assert_eq!(parsed_hostile.title.as_deref(), Some("Safe Title"));
    assert_eq!(parsed_hostile.thumbnail_url, None);

    // Deeply nested JSON must not stack overflow and returns None.
    let mut deep = Vec::new();
    deep.extend_from_slice(br#"{"a":"#);
    deep.extend(vec![b'['; 200]);
    deep.extend(vec![b']'; 200]);
    deep.push(b'}');
    assert_eq!(parse_oembed_json(&base, &deep), None);
}

// ---------------------------------------------------------------------------
// 3. LinkPreviewFetcher SSRF guards, redirects, byte caps, headers, oEmbed
// ---------------------------------------------------------------------------

#[test]
fn fetcher_fetches_public_opengraph_and_strips_cookies_and_referer() {
    let mut net = MockNet::default();
    let mut fetcher = LinkPreviewFetcher::new();
    let url = Url::new("https://example.com/artykul");

    assert!(fetcher.fetch(&mut net, &url).is_empty());
    assert!(fetcher.is_fetching(&url));
    assert_eq!(net.requests.len(), 1);

    let id = net.requests[0].0;
    let req = &net.requests[0].1;
    assert_eq!(req.max_redirects, MAX_REDIRECTS);
    let headers: HashMap<&str, &str> = req.headers.iter().copied().collect();
    for forbidden in ["Cookie", "cookie", "Referer", "referer", "Authorization"] {
        assert!(
            !headers.contains_key(forbidden),
            "must never send {forbidden}"
        );
    }
    assert!(headers["Accept"].contains("text/html"));

    let html = r#"<html><head>
      <meta property="og:title" content="Cześć ąćęłńóśźż">
      <meta property="og:description" content="Opis">
      <meta property="og:image" content="https://cdn.example.com/og.png">
    </head></html>"#;
    let events = fetcher.on_finished(&mut net, id, ok_html(html));
    assert!(!fetcher.is_fetching(&url));
    assert_eq!(events.len(), 1);
    let LinkPreviewEvent::Fetched {
        url: got_url,
        preview,
    } = &events[0]
    else {
        panic!("expected Fetched, got {events:?}");
    };
    assert_eq!(got_url, &url);
    assert_eq!(preview.title.as_deref(), Some("Cześć ąćęłńóśźż"));
    assert_eq!(
        preview.image_url.as_deref(),
        Some("https://cdn.example.com/og.png")
    );
}

#[test]
fn fetcher_rejects_private_hosts_schemes_and_userinfo_before_network() {
    let mut net = MockNet::default();
    let mut fetcher = LinkPreviewFetcher::new();

    let blocked = [
        "http://127.0.0.1/secret",
        "http://127.255.0.1:8080/a",
        "http://[::1]/a",
        "http://[::ffff:127.0.0.1]/a",
        "http://10.0.0.5/internal",
        "http://172.16.4.2/internal",
        "http://192.168.1.1/router",
        "http://169.254.169.254/latest/meta-data",
        "http://[fe80::1]/a",
        "http://[fc00::1]/a",
        "http://[fd12:3456::1]/a",
        "http://100.64.0.1/tailscale",
        "http://100.100.100.100/a",
        "http://localhost/admin",
        "http://app.localhost/admin",
        "http://printer.local/status",
        "http://db.internal/metrics",
        "http://intranet/home",
        "file:///etc/passwd",
        "ftp://example.com/readme.txt",
        "javascript:alert(1)",
        "data:text/html,<h1>hi</h1>",
        "https://user:secret@example.com/page",
        "https://user@example.com/page",
    ];

    for raw in blocked {
        let u = Url::new(raw);
        let events = fetcher.fetch(&mut net, &u);
        assert_eq!(events.len(), 1, "expected immediate failure for {raw}");
        assert!(
            matches!(
                events[0],
                LinkPreviewEvent::Failed {
                    error: LinkPreviewError::InvalidUrl,
                    ..
                }
            ),
            "expected InvalidUrl for {raw}, got {:?}",
            events[0]
        );
    }
    assert!(
        net.requests.is_empty(),
        "no network request may start for blocked URLs"
    );
}

#[test]
fn fetcher_rejects_redirect_to_loopback_private_downgrade_userinfo_and_overflow() {
    // 1. Redirect to loopback / RFC1918 / link-local / .local / https->http / userinfo
    for target in [
        "https://127.0.0.1/secret",
        "https://[::1]/secret",
        "https://192.168.0.1/admin",
        "https://169.254.169.254/latest/meta-data",
        "https://100.64.0.1/x",
        "https://nas.local/x",
        "https://svc.internal/x",
        "http://example.com/downgrade",
        "https://user:pass@example.com/creds",
        "file:///etc/passwd",
    ] {
        let mut net = MockNet::default();
        let mut fetcher = LinkPreviewFetcher::new();
        let start = Url::new("https://example.com/start");
        fetcher.fetch(&mut net, &start);
        let id = net.last_id();
        assert!(
            !fetcher.on_redirected(&mut net, id, &Url::new(target)),
            "redirect to {target} must be refused"
        );
        assert_eq!(net.aborted, [id]);
        let events = fetcher.on_finished(
            &mut net,
            id,
            Finished {
                error: NetworkError::OperationCanceled,
                status: 302,
                ..Finished::default()
            },
        );
        assert!(
            matches!(
                events.as_slice(),
                [LinkPreviewEvent::Failed {
                    error: LinkPreviewError::Redirect,
                    ..
                }]
            ),
            "target={target}, events={events:?}"
        );
    }

    // 2. Exceeding MAX_REDIRECTS via on_redirected
    let mut net = MockNet::default();
    let mut fetcher = LinkPreviewFetcher::new();
    let start = Url::new("https://example.com/hop/0");
    fetcher.fetch(&mut net, &start);
    let id = net.last_id();
    for hop in 1..=MAX_REDIRECTS {
        assert!(fetcher.on_redirected(
            &mut net,
            id,
            &Url::new(&format!("https://example.com/hop/{hop}"))
        ));
    }
    assert!(!fetcher.on_redirected(&mut net, id, &Url::new("https://example.com/hop/too-many")));
    let events = fetcher.on_finished(
        &mut net,
        id,
        Finished {
            error: NetworkError::OperationCanceled,
            status: 302,
            ..Finished::default()
        },
    );
    assert!(matches!(
        events.as_slice(),
        [LinkPreviewEvent::Failed {
            error: LinkPreviewError::Redirect,
            ..
        }]
    ));
}

#[test]
fn fetcher_fetches_oembed_and_blocks_second_order_ssrf() {
    // Happy-path oEmbed enrichment
    let mut net = MockNet::default();
    let mut fetcher = LinkPreviewFetcher::new();
    let page = Url::new("https://example.com/video/42");
    fetcher.fetch(&mut net, &page);
    let html_id = net.last_id();

    let html = r#"<html><head>
      <title>Generic Page</title>
      <link rel="alternate" type="application/json+oembed" href="https://oembed.example.com/json?id=42">
    </head></html>"#;
    let intermediate = fetcher.on_finished(&mut net, html_id, ok_html(html));
    assert!(intermediate.is_empty(), "waiting for oEmbed follow-up");
    assert!(fetcher.is_fetching(&page));
    assert_eq!(net.requests.len(), 2);
    let oembed_id = net.requests[1].0;
    let oembed_req = &net.requests[1].1;
    assert_eq!(
        oembed_req.url.to_encoded(),
        "https://oembed.example.com/json?id=42"
    );
    let headers: HashMap<&str, &str> = oembed_req.headers.iter().copied().collect();
    assert!(!headers.contains_key("Cookie") && !headers.contains_key("Referer"));
    assert!(headers["Accept"].contains("application/json"));

    let oembed_json = r#"{
      "type": "video",
      "title": "Film o żółwiu",
      "provider_name": "Kino",
      "thumbnail_url": "https://cdn.example.com/frame.jpg"
    }"#;
    let events = fetcher.on_finished(&mut net, oembed_id, ok_json(oembed_json));
    assert!(!fetcher.is_fetching(&page));
    let LinkPreviewEvent::Fetched { preview, .. } = &events[0] else {
        panic!("expected Fetched, got {events:?}");
    };
    assert_eq!(preview.title.as_deref(), Some("Film o żółwiu"));
    assert_eq!(preview.site_name.as_deref(), Some("Kino"));
    assert_eq!(
        preview.image_url.as_deref(),
        Some("https://cdn.example.com/frame.jpg")
    );

    // Second-order SSRF: HTML points oEmbed directly at loopback -> ZERO second request!
    let mut net2 = MockNet::default();
    let mut fetcher2 = LinkPreviewFetcher::new();
    let page2 = Url::new("https://evil.example.com/page");
    fetcher2.fetch(&mut net2, &page2);
    let id2 = net2.last_id();
    let evil_html = r#"<html><head>
      <title>Safe Fallback</title>
      <meta property="og:image" content="http://127.0.0.1/secret.png">
      <link rel="alternate" type="application/json+oembed" href="http://127.0.0.1:9999/oembed">
    </head></html>"#;
    let events2 = fetcher2.on_finished(&mut net2, id2, ok_html(evil_html));
    assert_eq!(
        net2.requests.len(),
        1,
        "must not make second request to private oEmbed endpoint"
    );
    let LinkPreviewEvent::Fetched { preview: p2, .. } = &events2[0] else {
        panic!("expected Fetched fallback, got {events2:?}");
    };
    assert_eq!(p2.title.as_deref(), Some("Safe Fallback"));
    assert_eq!(p2.image_url, None);
    assert_eq!(p2.oembed_url, None);

    // Second-order SSRF: public oEmbed URL redirects to metadata service -> aborted & dropped!
    let mut net3 = MockNet::default();
    let mut fetcher3 = LinkPreviewFetcher::new();
    let page3 = Url::new("https://evil.example.com/redirect-oembed");
    fetcher3.fetch(&mut net3, &page3);
    let id3 = net3.last_id();
    let html3 = r#"<html><head>
      <meta property="og:title" content="HTML Title">
      <link rel="alternate" type="application/json+oembed" href="https://oembed.example.com/bounce">
    </head></html>"#;
    assert!(
        fetcher3
            .on_finished(&mut net3, id3, ok_html(html3))
            .is_empty()
    );
    let oembed_id3 = net3.last_id();
    assert!(!fetcher3.on_redirected(
        &mut net3,
        oembed_id3,
        &Url::new("https://169.254.169.254/latest/meta-data")
    ));
    assert!(net3.aborted.contains(&oembed_id3));
    let events3 = fetcher3.on_finished(
        &mut net3,
        oembed_id3,
        Finished {
            error: NetworkError::OperationCanceled,
            status: 302,
            data: br#"{"title":"LEAKED"}"#.to_vec(),
            content_type: "application/json".into(),
            ..Finished::default()
        },
    );
    let LinkPreviewEvent::Fetched { preview: p3, .. } = &events3[0] else {
        panic!("expected safe HTML fallback, got {events3:?}");
    };
    assert_eq!(p3.title.as_deref(), Some("HTML Title"));
    assert_eq!(p3.oembed_url, None);
}

#[test]
fn fetcher_enforces_oversized_body_and_content_type_rejections() {
    // Oversized Content-Length
    let mut net = MockNet::default();
    let mut fetcher = LinkPreviewFetcher::new();
    fetcher.set_max_html_bytes(1024);
    let url = Url::new("https://example.com/huge");
    fetcher.fetch(&mut net, &url);
    let id = net.last_id();
    fetcher.on_content_length(&mut net, id, 2048);
    assert_eq!(net.aborted, [id]);
    let events = fetcher.on_finished(
        &mut net,
        id,
        Finished {
            error: NetworkError::OperationCanceled,
            ..Finished::default()
        },
    );
    assert!(matches!(
        events.as_slice(),
        [LinkPreviewEvent::Failed {
            error: LinkPreviewError::TooLarge,
            ..
        }]
    ));

    // Oversized body without Content-Length
    let mut net2 = MockNet::default();
    let mut fetcher2 = LinkPreviewFetcher::new();
    fetcher2.set_max_html_bytes(128);
    fetcher2.fetch(&mut net2, &url);
    let id2 = net2.last_id();
    let big_html = vec![b'a'; 256];
    let events2 = fetcher2.on_finished(&mut net2, id2, ok_html(big_html));
    assert!(matches!(
        events2.as_slice(),
        [LinkPreviewEvent::Failed {
            error: LinkPreviewError::TooLarge,
            ..
        }]
    ));

    // Unsupported Content-Type
    for bad_ct in [
        "image/png",
        "application/pdf",
        "application/octet-stream",
        "text/plain; charset=utf-8",
        "application/javascript",
        "",
    ] {
        let mut net3 = MockNet::default();
        let mut fetcher3 = LinkPreviewFetcher::new();
        fetcher3.fetch(&mut net3, &url);
        let id3 = net3.last_id();
        let events3 = fetcher3.on_finished(
            &mut net3,
            id3,
            Finished {
                status: 200,
                data: b"<html><head><title>Trick</title></head></html>".to_vec(),
                content_type: bad_ct.into(),
                ..Finished::default()
            },
        );
        assert!(
            matches!(
                events3.as_slice(),
                [LinkPreviewEvent::Failed {
                    error: LinkPreviewError::UnsupportedContentType,
                    ..
                }]
            ),
            "bad_ct={bad_ct:?}, events={events3:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 4. Device-local LinkPreviewCache (MemFolder & real StdCacheFs)
// ---------------------------------------------------------------------------

fn sample_preview(url: &str, title: &str) -> LinkPreview {
    LinkPreview {
        url: url.into(),
        title: Some(title.into()),
        description: Some("Opis artykułu z polskimi znakami: ąćęłńóśźż".into()),
        site_name: Some("Przykład.pl".into()),
        image_url: Some("https://cdn.example.com/og.png".into()),
        favicon_url: Some("https://example.com/favicon.ico".into()),
        oembed_url: None,
    }
}

#[test]
fn cache_hit_miss_persistence_roundtrip_and_ttl_expiry() {
    let mut cache = LinkPreviewCache::new(MemFolder::at(NOW), "/cache/link-previews");
    cache.set_ttl_secs(3600);
    let url = Url::new("https://example.com/artykul#sekcja");
    let same_url = Url::new("https://EXAMPLE.COM:443/artykul");
    let preview = sample_preview("https://example.com/artykul", "Zażółć gęślą jaźń");

    assert!(cache.lookup(&url, NOW).is_none());
    let stored_path = cache.store(&url, &preview, NOW).expect("stored");
    assert!(stored_path.ends_with(".json"));
    assert!(stored_path.contains(&preview_cache_key(&url)));

    // Hit with normalized equivalent URL.
    assert_eq!(cache.lookup(&same_url, NOW + 100), Some(preview.clone()));
    assert!(cache.contains(&same_url, NOW + 3599));

    // Persistence round-trip into a brand-new LinkPreviewCache over the same files.
    let files = std::mem::take(&mut cache.fs_mut().files);
    let mut reloaded = LinkPreviewCache::new(
        MemFolder {
            files,
            now: NOW + 500,
        },
        "/cache/link-previews",
    );
    let entry = reloaded
        .lookup_entry(&same_url, NOW + 500)
        .expect("persisted entry");
    assert_eq!(entry.preview, preview);
    assert_eq!(entry.cached_at, NOW);
    assert_eq!(entry.expires_at, NOW + 3600);

    // TTL expiry evicts the file.
    assert!(reloaded.lookup(&same_url, NOW + 3600).is_none());
    assert!(!reloaded.fs().exists(&stored_path));
}

#[test]
fn cache_evicts_lru_on_byte_and_entry_caps_and_clears() {
    let mut cache = LinkPreviewCache::new(MemFolder::at(NOW), "/cache/lp");
    cache.set_ttl_secs(86_400);

    let mut urls = Vec::new();
    for i in 0..5 {
        let u = Url::new(&format!("https://example.com/page-{i}"));
        let p = sample_preview(&u.to_encoded(), &format!("Tytuł {i}"));
        let when = NOW + i * 100;
        cache.fs_mut().now = when;
        let path = cache.store(&u, &p, when).expect("store");
        cache.fs_mut().set_modified(&path, when);
        cache.fs_mut().files.get_mut(&path).unwrap().2 = Some(when);
        urls.push(u);
    }

    // Touch page-0 so it becomes newest (past TOUCH_INTERVAL_SECS).
    let touch_now = NOW + PREVIEW_TOUCH_INTERVAL_SECS + 500;
    assert!(cache.lookup(&urls[0], touch_now).is_some());

    // Prune to at most 3 entries -> page-1 and page-2 are oldest and evicted; page-0 survives.
    let removed = cache.prune(DEFAULT_PREVIEW_CACHE_BYTES, 3, touch_now);
    assert_eq!(removed, 2);
    assert!(cache.contains(&urls[0], touch_now));
    assert!(!cache.contains(&urls[1], touch_now));
    assert!(!cache.contains(&urls[2], touch_now));
    assert!(cache.contains(&urls[3], touch_now));
    assert!(cache.contains(&urls[4], touch_now));

    // Prune by tight byte cap keeps only 1 entry.
    let one_size = cache
        .fs()
        .size(&format!("/cache/lp/{}.json", preview_cache_key(&urls[0])));
    cache.prune(one_size, 100, touch_now);
    assert!(cache.contains(&urls[0], touch_now));
    assert!(!cache.contains(&urls[3], touch_now));
    assert!(!cache.contains(&urls[4], touch_now));

    // Foreign file is left untouched by clear().
    cache.fs_mut().write("/cache/lp/notes.txt", b"keep me");
    let cleared = cache.clear();
    assert_eq!(cleared, 1);
    assert!(!cache.contains(&urls[0], touch_now));
    assert!(cache.fs().exists("/cache/lp/notes.txt"));
}

#[test]
fn cache_rejects_private_urls_and_sanitizes_tampered_entries() {
    let mut cache = LinkPreviewCache::new(MemFolder::at(NOW), "/cache/lp");
    let private_url = Url::new("http://127.0.0.1/secret");
    let p = sample_preview("http://127.0.0.1/secret", "Secret");
    assert!(cache.store(&private_url, &p, NOW).is_none());

    // Tampered cache file on disk with private image_url -> image_url stripped on read.
    let pub_url = Url::new("https://example.com/ok");
    let path = format!("/cache/lp/{}.json", preview_cache_key(&pub_url));
    let tampered = format!(
        r#"{{"v":1,"cached_at":{NOW},"expires_at":{},"url":"https://example.com/ok","title":"OK","image_url":"http://127.0.0.1/evil.png","oembed_url":"javascript:alert(1)"}}"#,
        NOW + 1000
    );
    cache.fs_mut().write(&path, tampered.as_bytes());
    let loaded = cache.lookup(&pub_url, NOW + 10).expect("loaded");
    assert_eq!(loaded.title.as_deref(), Some("OK"));
    assert_eq!(loaded.image_url, None);
    assert_eq!(loaded.oembed_url, None);
}

#[test]
fn std_cache_fs_persists_atomically_on_real_filesystem() {
    let dir =
        std::env::temp_dir().join(format!("brulion-link-preview-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dir_str = dir.to_string_lossy().to_string();

    let url = Url::new("https://example.com/dysk");
    let preview = sample_preview("https://example.com/dysk", "Na dysku — żółw");

    {
        let mut cache = LinkPreviewCache::new(StdCacheFs::new(), &dir_str);
        let path = cache.store(&url, &preview, NOW).expect("store on disk");
        assert!(std::path::Path::new(&path).is_file());
    }
    {
        let mut reopened = LinkPreviewCache::new(StdCacheFs::new(), &dir_str);
        assert_eq!(reopened.lookup(&url, NOW + 5), Some(preview));
        assert_eq!(reopened.clear(), 1);
        assert!(reopened.lookup(&url, NOW + 6).is_none());
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parser_handles_multibyte_utf8_at_tag_cap_and_quoted_gt_without_panicking() {
    let base = Url::new("https://example.com/edge");
    // Construct a tag exceeding MAX_TAG_BYTES (8192) right on a multi-byte Polish char boundary.
    let mut big_attr = String::from(r#"<html><head><meta property="og:title" content=""#);
    // Pad so the 8192-byte mark falls mid-character of 'ż' (2 bytes).
    while big_attr.len() < 8180 {
        big_attr.push('a');
    }
    for _ in 0..20 {
        big_attr.push('ż');
    }
    big_attr.push_str(r#""><meta property="og:description" content="2 > 1 &amp; 3 > 2"><meta property=og:site_name content=Brulion></HEAD></html>"#);
    let preview = parse_html_link_preview(&base, big_attr.as_bytes());
    assert_eq!(preview.description.as_deref(), Some("2 > 1 & 3 > 2"));
    assert_eq!(preview.site_name.as_deref(), Some("Brulion"));
}

#[test]
fn fetcher_blocks_obfuscated_loopback_allows_public_ipv6_and_resolves_post_redirect() {
    let mut net = MockNet::default();
    let mut fetcher = LinkPreviewFetcher::new();

    for obfuscated in [
        "http://2130706433/secret",
        "http://0x7f000001/secret",
        "http://127.1/secret",
        "http://[fe80::1%25eth0]/secret",
        "http://0.0.0.0/secret",
        "http://[::]/secret",
    ] {
        let evs = fetcher.fetch(&mut net, &Url::new(obfuscated));
        assert!(
            matches!(
                evs.as_slice(),
                [LinkPreviewEvent::Failed {
                    error: LinkPreviewError::InvalidUrl,
                    ..
                }]
            ),
            "must block obfuscated/private {obfuscated}: {evs:?}"
        );
    }
    assert!(net.requests.is_empty());

    // Public IPv6 is allowed.
    let pub_v6 = Url::new("https://[2606:2800:220:1::1]/page");
    assert!(fetcher.fetch(&mut net, &pub_v6).is_empty());
    let id = net.last_id();
    let evs = fetcher.on_finished(
        &mut net,
        id,
        ok_html(r#"<html><head><title>Public IPv6</title></head></html>"#),
    );
    assert!(matches!(
        evs.as_slice(),
        [LinkPreviewEvent::Fetched { preview, .. }] if preview.title.as_deref() == Some("Public IPv6")
    ));

    // Post-redirect relative image resolves against final hop URL.
    let start = Url::new("https://short.example.com/go");
    fetcher.fetch(&mut net, &start);
    let rid = net.last_id();
    assert!(fetcher.on_redirected(
        &mut net,
        rid,
        &Url::new("https://target.example.org/blog/post")
    ));
    let evs = fetcher.on_finished(
        &mut net,
        rid,
        ok_html(r#"<html><head><meta property="og:title" content="Post"><meta property="og:image" content="/img/hero.png"></head></html>"#),
    );
    let LinkPreviewEvent::Fetched { preview, .. } = &evs[0] else {
        panic!("expected Fetched, got {evs:?}");
    };
    assert_eq!(
        preview.image_url.as_deref(),
        Some("https://target.example.org/img/hero.png")
    );
}

#[test]
fn fetcher_handles_progress_cap_oembed_downgrade_queue_cancel_and_errors() {
    // 1. on_progress abort on HTML and oEmbed
    let mut net = MockNet::default();
    let mut fetcher = LinkPreviewFetcher::new();
    fetcher.set_max_html_bytes(500);
    let u = Url::new("https://example.com/stream");
    fetcher.fetch(&mut net, &u);
    let id = net.last_id();
    fetcher.on_progress(&mut net, id, 501);
    assert!(net.aborted.contains(&id));
    let evs = fetcher.on_finished(
        &mut net,
        id,
        Finished {
            error: NetworkError::OperationCanceled,
            ..Finished::default()
        },
    );
    assert!(matches!(
        evs.as_slice(),
        [LinkPreviewEvent::Failed {
            error: LinkPreviewError::TooLarge,
            ..
        }]
    ));

    // 2. HTTPS page advertising HTTP oEmbed must NOT downgrade to HTTP
    let mut net2 = MockNet::default();
    let mut fetcher2 = LinkPreviewFetcher::new();
    let page = Url::new("https://secure.example.com/post");
    fetcher2.fetch(&mut net2, &page);
    let id2 = net2.last_id();
    let html = r#"<html><head>
      <title>Bezpieczna strona</title>
      <link rel="alternate" type="application/json+oembed" href="http://insecure.example.com/oembed">
    </head></html>"#;
    let evs2 = fetcher2.on_finished(&mut net2, id2, ok_html(html));
    assert_eq!(
        net2.requests.len(),
        1,
        "must not downgrade HTTPS->HTTP for oEmbed"
    );
    assert!(matches!(
        evs2.as_slice(),
        [LinkPreviewEvent::Fetched { preview, .. }] if preview.title.as_deref() == Some("Bezpieczna strona")
    ));

    // 3. HTTP 404, Timeout, NetworkError::TooManyRedirects, NoMetadata
    for (reply, want) in [
        (
            Finished {
                status: 404,
                error: NetworkError::Other,
                ..Finished::default()
            },
            LinkPreviewError::Http,
        ),
        (
            Finished {
                error: NetworkError::Timeout,
                ..Finished::default()
            },
            LinkPreviewError::Timeout,
        ),
        (
            Finished {
                status: 301,
                error: NetworkError::TooManyRedirects,
                ..Finished::default()
            },
            LinkPreviewError::Redirect,
        ),
        (
            ok_html("<html><head></head><body>No meta</body></html>"),
            LinkPreviewError::NoMetadata,
        ),
    ] {
        let mut n = MockNet::default();
        let mut f = LinkPreviewFetcher::new();
        f.fetch(&mut n, &page);
        let req_id = n.last_id();
        let ev = f.on_finished(&mut n, req_id, reply);
        assert!(
            matches!(ev.as_slice(), [LinkPreviewEvent::Failed { error, .. }] if *error == want),
            "want={want:?}, got={ev:?}"
        );
        assert!(!link_preview_error_name(want).is_empty());
    }

    // 4. Deduplication, MAX_PARALLEL queue, and cancel during oEmbed follow-up
    let mut net3 = MockNet::default();
    let mut fetcher3 = LinkPreviewFetcher::new();
    let dup = Url::new("https://example.com/dup");
    fetcher3.fetch(&mut net3, &dup);
    fetcher3.fetch(&mut net3, &dup);
    assert_eq!(net3.requests.len(), 1);
    for i in 0..MAX_PARALLEL {
        fetcher3.fetch(&mut net3, &Url::new(&format!("https://example.com/q/{i}")));
    }
    assert_eq!(net3.requests.len(), MAX_PARALLEL);
    fetcher3.cancel_all(&mut net3);
    assert!(!fetcher3.is_fetching(&dup));
    assert_eq!(net3.aborted.len(), MAX_PARALLEL);
}
