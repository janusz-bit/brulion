//! Tests for `http`, `oauth`, and `authserver` pure primitives (ported from
//! `tests/cli/tst_cli_http.cpp`).

use std::cell::RefCell;
use std::rc::Rc;

use brulion_qt::{HostAddress, base64};
use brulion_qtjson::Object;
use brulion_qurl::Url;

use brulion_cli_serve::authserver::{
    is_allowed_redirect_uri, is_metadata_client_id, is_public_address, max_age_of,
    parse_metadata_document, redirect_matches, same_resource,
};
use brulion_cli_serve::host::MemStateFs;
use brulion_cli_serve::http::{
    ParserLimits, ParserState, Request, RequestParser, Response, Server, ServerAction,
    ServerLimits, form_encode, html_escape, is_loopback_peer, origin_of, parse_form,
    preferred_language,
};
use brulion_cli_serve::oauth::{
    Grant, State, Store, Token, constant_time_equals, hash_password, is_password_hash,
    is_pkce_challenge, pkce_matches, random_token, token_hash, verify_password,
};

struct Parsed {
    state: ParserState,
    status: u16,
    requests: usize,
    request: Request,
}

fn parse_all(bytes: &[u8], body_limit: i64, byte_by_byte: bool) -> Parsed {
    let mut parser = RequestParser::new(ParserLimits::default());
    let mut requests = 0usize;
    let mut last = Request::default();

    let mut step = |chunk: &[u8]| -> Option<ParserState> {
        let mut st = parser.feed(chunk);
        loop {
            match st {
                ParserState::HeadersDone => {
                    parser.set_body_limit(body_limit);
                    if parser.state() == ParserState::Failed {
                        return Some(ParserState::Failed);
                    }
                    st = parser.parse();
                }
                ParserState::Done => {
                    requests += 1;
                    last = parser.request().clone();
                    parser.next();
                    st = parser.parse();
                }
                ParserState::Failed => return Some(ParserState::Failed),
                ParserState::Incomplete => return None,
            }
        }
    };

    if byte_by_byte {
        for b in bytes {
            if let Some(failed) = step(std::slice::from_ref(b)) {
                return Parsed {
                    state: failed,
                    status: parser.error_status(),
                    requests,
                    request: last,
                };
            }
        }
    } else if let Some(failed) = step(bytes) {
        return Parsed {
            state: failed,
            status: parser.error_status(),
            requests,
            request: last,
        };
    }

    Parsed {
        state: parser.state(),
        status: parser.error_status(),
        requests,
        request: last,
    }
}

fn decode_hex(hex: &str) -> Vec<u8> {
    let bytes = hex.as_bytes();
    assert!(bytes.len().is_multiple_of(2));
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| {
            let s = std::str::from_utf8(c).expect("ascii hex");
            u8::from_str_radix(s, 16).expect("valid hex")
        })
        .collect()
}

#[test]
fn well_formed_requests() {
    struct RequestCase<'a> {
        name: &'a str,
        raw: &'a [u8],
        method: &'a str,
        path: &'a str,
        query: &'a str,
        body: &'a [u8],
        count: usize,
    }
    let cases = [
        RequestCase {
            name: "GET",
            raw: b"GET /mcp HTTP/1.1\r\nHost: a\r\n\r\n",
            method: "GET",
            path: "/mcp",
            query: "",
            body: b"",
            count: 1,
        },
        RequestCase {
            name: "query",
            raw: b"GET /authorize?client_id=x&state=%C5%BC HTTP/1.1\r\nHost: a\r\n\r\n",
            method: "GET",
            path: "/authorize",
            query: "client_id=x&state=%C5%BC",
            body: b"",
            count: 1,
        },
        RequestCase {
            name: "POST with Content-Length",
            raw: "POST /token HTTP/1.1\r\nHost: a\r\nContent-Length: 10\r\n\r\nzażółć".as_bytes(),
            method: "POST",
            path: "/token",
            query: "",
            body: "zażółć".as_bytes(),
            count: 1,
        },
        RequestCase {
            name: "chunked, extensions and trailers",
            raw: "POST /mcp HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n4;ext=1\r\nżó\r\n4\r\nłw!\r\n0\r\nX-Trailer: t\r\n\r\n"
                .as_bytes(),
            method: "POST",
            path: "/mcp",
            query: "",
            body: "żółw!".as_bytes(),
            count: 1,
        },
        RequestCase {
            name: "bare LF line ends",
            raw: b"GET / HTTP/1.1\nHost: a\n\n",
            method: "GET",
            path: "/",
            query: "",
            body: b"",
            count: 1,
        },
        RequestCase {
            name: "empty lines before",
            raw: b"\r\n\r\nGET / HTTP/1.1\r\nHost: a\r\n\r\n",
            method: "GET",
            path: "/",
            query: "",
            body: b"",
            count: 1,
        },
        RequestCase {
            name: "HTTP/1.0 without Host",
            raw: b"GET / HTTP/1.0\r\n\r\n",
            method: "GET",
            path: "/",
            query: "",
            body: b"",
            count: 1,
        },
        RequestCase {
            name: "absolute form",
            raw: b"GET http://a:8780/mcp?x HTTP/1.1\r\nHost: a\r\n\r\n",
            method: "GET",
            path: "/mcp",
            query: "x",
            body: b"",
            count: 1,
        },
        RequestCase {
            name: "pipelined",
            raw: b"GET /a HTTP/1.1\r\nHost: a\r\n\r\nPOST /b HTTP/1.1\r\nHost: a\r\nContent-Length: 2\r\n\r\nok",
            method: "POST",
            path: "/b",
            query: "",
            body: b"ok",
            count: 2,
        },
        RequestCase {
            name: "OPTIONS *",
            raw: b"OPTIONS * HTTP/1.1\r\nHost: a\r\n\r\n",
            method: "OPTIONS",
            path: "*",
            query: "",
            body: b"",
            count: 1,
        },
        RequestCase {
            name: "value with obs-text and tabs",
            raw: b"GET / HTTP/1.1\r\nHost: a\r\nX-Name:\t\xc5\xbc\xc3\xb3\xc5\x82w \t\r\n\r\n",
            method: "GET",
            path: "/",
            query: "",
            body: b"",
            count: 1,
        },
    ];

    for c in cases {
        for byte_by_byte in [false, true] {
            let p = parse_all(c.raw, 1024 * 1024, byte_by_byte);
            assert_eq!(
                p.state,
                ParserState::Incomplete,
                "{} (byte_by_byte={byte_by_byte})",
                c.name
            );
            assert_eq!(p.requests, c.count, "{}", c.name);
            assert_eq!(p.request.method, c.method, "{}", c.name);
            assert_eq!(p.request.path, c.path, "{}", c.name);
            assert_eq!(p.request.query, c.query, "{}", c.name);
            assert_eq!(p.request.body, c.body, "{}", c.name);
        }
    }
}

#[test]
fn header_values() {
    let raw = b"GET / HTTP/1.1\r\nHost: a\r\nAccept: application/json,  text/event-stream\r\naccept: */*\r\nX-Name:\t\xc5\xbc\xc3\xb3\xc5\x82w \t\r\n\r\n";
    let p = parse_all(raw, 1024 * 1024, false);
    assert_eq!(
        p.request.headers.value("ACCEPT"),
        "application/json,  text/event-stream"
    );
    assert_eq!(
        p.request.headers.tokens("accept"),
        vec!["application/json", "text/event-stream", "*/*"]
    );
    assert_eq!(p.request.headers.value("x-name"), "żółw");
    assert_eq!(p.request.headers.count("Accept"), 2);
}

#[test]
fn malformed_requests() {
    let long_target = format!("GET /{} HTTP/1.1\r\n", "a".repeat(9000)).into_bytes();
    let huge_header = format!(
        "GET / HTTP/1.1\r\nHost: a\r\nX: {}\r\n\r\n",
        "a".repeat(70_000)
    )
    .into_bytes();
    let mut too_many_headers = b"GET / HTTP/1.1\r\nHost: a\r\n".to_vec();
    for i in 0..120 {
        too_many_headers.extend_from_slice(format!("X-{i}: 1\r\n").as_bytes());
    }
    too_many_headers.extend_from_slice(b"\r\n");

    let cases: &[(&str, &[u8], u16)] = &[
        ("no Host", b"GET / HTTP/1.1\r\n\r\n", 400),
        ("two Hosts", b"GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n", 400),
        (
            "Content-Length and chunked",
            b"POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n",
            400,
        ),
        (
            "two Content-Lengths",
            b"POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 3\r\nContent-Length: 3\r\n\r\nabc",
            400,
        ),
        (
            "negative Content-Length",
            b"POST / HTTP/1.1\r\nHost: a\r\nContent-Length: -1\r\n\r\n",
            400,
        ),
        (
            "Content-Length with sign",
            b"POST / HTTP/1.1\r\nHost: a\r\nContent-Length: +5\r\n\r\n",
            400,
        ),
        (
            "huge Content-Length",
            b"POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 99999999999999999999\r\n\r\n",
            400,
        ),
        (
            "over body limit",
            b"POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 2000000\r\n\r\n",
            413,
        ),
        (
            "chunked over limit",
            b"POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n1FFFFF\r\n",
            413,
        ),
        (
            "folded header",
            b"GET / HTTP/1.1\r\nHost: a\r\nX: 1\r\n 2\r\n\r\n",
            400,
        ),
        (
            "space before colon",
            b"GET / HTTP/1.1\r\nHost : a\r\n\r\n",
            400,
        ),
        ("no colon", b"GET / HTTP/1.1\r\nHost a\r\n\r\n", 400),
        (
            "NUL in value",
            b"GET / HTTP/1.1\r\nHost: a\r\nX: a\0b\r\n\r\n",
            400,
        ),
        (
            "bare CR in value",
            b"GET / HTTP/1.1\r\nHost: a\r\nX: a\rb\r\n\r\n",
            400,
        ),
        (
            "escape in value",
            b"GET / HTTP/1.1\r\nHost: a\r\nX: \x1b[2J\r\n\r\n",
            400,
        ),
        (
            "method with slash",
            b"GE/T / HTTP/1.1\r\nHost: a\r\n\r\n",
            400,
        ),
        ("two spaces", b"GET  / HTTP/1.1\r\nHost: a\r\n\r\n", 400),
        ("tab separator", b"GET\t/ HTTP/1.1\r\nHost: a\r\n\r\n", 400),
        ("HTTP/2.0", b"GET / HTTP/2.0\r\nHost: a\r\n\r\n", 505),
        ("HTTP/1.2", b"GET / HTTP/1.2\r\nHost: a\r\n\r\n", 505),
        ("not HTTP", b"GET / FTP/1.1\r\nHost: a\r\n\r\n", 400),
        (
            "binary garbage",
            b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03\r\n",
            400,
        ),
        (
            "fragment in target",
            b"GET /mcp#x HTTP/1.1\r\nHost: a\r\n\r\n",
            400,
        ),
        (
            "authority form",
            b"CONNECT a:443 HTTP/1.1\r\nHost: a\r\n\r\n",
            400,
        ),
        (
            "non-ASCII target",
            "GET /żółw HTTP/1.1\r\nHost: a\r\n\r\n".as_bytes(),
            400,
        ),
        ("request line too long", &long_target, 414),
        ("header fields too large", &huge_header, 431),
        ("too many header fields", &too_many_headers, 431),
        (
            "gzip, chunked",
            b"POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: gzip, chunked\r\n\r\n",
            501,
        ),
        (
            "identity",
            b"POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: identity\r\n\r\n",
            400,
        ),
        (
            "chunked in HTTP/1.0",
            b"POST / HTTP/1.0\r\nTransfer-Encoding: chunked\r\n\r\n",
            400,
        ),
        (
            "chunk size not hex",
            b"POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
            400,
        ),
        (
            "chunk size too long",
            b"POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n00000000000000001\r\n",
            400,
        ),
        (
            "chunk without CRLF",
            b"POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nabXX\r\n",
            400,
        ),
        (
            "Expect other than 100-continue",
            b"GET / HTTP/1.1\r\nHost: a\r\nExpect: 200-ok\r\n\r\n",
            417,
        ),
        (
            "many empty lines",
            b"\r\n\r\n\r\n\r\nGET / HTTP/1.1\r\nHost: a\r\n\r\n",
            400,
        ),
    ];

    for &(name, raw, expected) in cases {
        for byte_by_byte in [false, true] {
            let p = parse_all(raw, 1024 * 1024, byte_by_byte);
            assert_eq!(
                p.state,
                ParserState::Failed,
                "{name} (byte_by_byte={byte_by_byte})"
            );
            assert_eq!(p.status, expected, "{name} (byte_by_byte={byte_by_byte})");
        }
    }
}

#[test]
fn incomplete_stays_incomplete() {
    let whole = b"POST /token HTTP/1.1\r\nHost: a\r\nContent-Length: 5\r\n\r\nabcde";
    for n in 0..whole.len() {
        let p = parse_all(&whole[..n], 1024 * 1024, false);
        assert_eq!(p.state, ParserState::Incomplete, "prefix len {n}");
        assert_eq!(p.requests, 0, "prefix len {n}");
    }
}

#[test]
fn body_is_not_kept_before_limit() {
    let mut parser = RequestParser::default();
    let st = parser.feed(
        b"POST /mcp HTTP/1.1\r\nHost: a\r\nContent-Length: 4\r\nExpect: 100-continue\r\n\r\nabcd",
    );
    assert_eq!(st, ParserState::HeadersDone);
    assert!(parser.expects_continue());
    assert!(parser.has_body());
    assert_eq!(parser.content_length(), 4);
    assert!(parser.request().body.is_empty());
    assert_eq!(parser.parse(), ParserState::HeadersDone);
    parser.set_body_limit(3);
    assert_eq!(parser.state(), ParserState::Failed);
    assert_eq!(parser.error_status(), 413);
}

#[test]
fn response_serialization_and_splitting_protection() {
    let mut obj = Object::new();
    obj.insert("a", "żółw");
    let mut r = Response::json(201, &obj);
    r.headers.set("X-Evil", "a\r\nSet-Cookie: x=1");
    r.close = true;
    let out = r.serialize(false);
    let text = String::from_utf8(out.clone()).expect("utf8");
    assert!(text.starts_with("HTTP/1.1 201 Created\r\n"));
    assert!(text.contains(&format!("Content-Length: {}\r\n", r.body.len())));
    assert!(text.contains("Connection: close\r\n"));
    assert!(text.contains("Cache-Control: no-store\r\n"));
    assert!(!text.contains("\r\nSet-Cookie"));
    assert!(text.ends_with("\r\n\r\n{\"a\":\"żółw\"}"));

    let r204 = String::from_utf8(Response::empty(204).serialize(false)).expect("utf8");
    assert!(!r204.contains("Content-Length"));
    let head = String::from_utf8(Response::text(200, "abc").serialize(true)).expect("utf8");
    assert!(!head.ends_with("abc"));
}

#[test]
fn form_parsing_and_encoding() {
    struct FormCase<'a> {
        raw: &'a [u8],
        expected: &'a [(&'a str, &'a str)],
    }
    let valid = [
        FormCase {
            raw: b"a=1&b=2",
            expected: &[("a", "1"), ("b", "2")],
        },
        FormCase {
            raw: b"x=Ala+ma+%C5%BC%C3%B3%C5%82wia&y=%2B%26%3D",
            expected: &[("x", "Ala ma żółwia"), ("y", "+&=")],
        },
        FormCase {
            raw: b"&&a&b=&",
            expected: &[("a", ""), ("b", "")],
        },
    ];
    for c in valid {
        let got = parse_form(c.raw).expect("valid form");
        let expected_owned: Vec<(String, String)> = c
            .expected
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        assert_eq!(got, expected_owned);
    }
    for bad in [
        b"a=%G1".as_slice(),
        b"a=%C",
        b"a=%C5",
        b"a=%C0%AF",
        b"a=1%0A2",
        b"a=%00",
    ] {
        assert!(parse_form(bad).is_none(), "expected failure for {bad:?}");
    }
    assert_eq!(form_encode("a b+ż/?"), "a%20b%2B%C5%BC%2F%3F");
}

#[test]
fn preferred_language_matching() {
    let cases = [
        ("pl-PL,pl;q=0.9,en-US;q=0.8,en;q=0.7", "pl"),
        ("en-US,en;q=0.9,pl;q=0.8", "en"),
        ("en;q=0.5, pl;q=0.6", "pl"),
        ("de-DE,de;q=0.9", "de"),
        ("fr-FR,fr;q=0.9,de;q=0.5", "de"),
        ("fr-FR,fr;q=0.9", "en"),
        ("", "en"),
        ("pl;q=0, en", "en"),
        (";;;q=x,,", "en"),
    ];
    for (accept, lang) in cases {
        let mut r = Request::default();
        if !accept.is_empty() {
            r.headers.add("Accept-Language", accept);
        }
        assert_eq!(preferred_language(&r), lang, "Accept-Language: {accept}");
    }
}

#[test]
fn html_escape_and_origin_and_loopback() {
    assert_eq!(
        html_escape("<script>\"x\" & 'y'</script>\u{0007}ż"),
        "&lt;script&gt;&quot;x&quot; &amp; &#39;y&#39;&lt;/script&gt;ż"
    );
    assert_eq!(
        origin_of(&Url::new("HTTPS://Notes.Example.com:443/mcp")),
        "https://notes.example.com"
    );
    assert_eq!(
        origin_of(&Url::new("http://127.0.0.1:8780/x")),
        "http://127.0.0.1:8780"
    );
    assert!(is_loopback_peer(&HostAddress::parse("127.0.0.1")));
    assert!(is_loopback_peer(&HostAddress::parse("::1")));
    assert!(!is_loopback_peer(&HostAddress::parse("192.168.1.5")));
}

#[test]
fn pbkdf2_vectors_and_password_hashes() {
    let vectors = [
        (
            "password",
            b"salt".as_slice(),
            1u32,
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b",
        ),
        (
            "password",
            b"salt".as_slice(),
            2u32,
            "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43",
        ),
        (
            "password",
            b"salt".as_slice(),
            4096u32,
            "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a",
        ),
        (
            "Password",
            b"NaCl".as_slice(),
            80_000u32,
            "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56",
        ),
    ];
    for (password, salt, iterations, hex_key) in vectors {
        let key = decode_hex(hex_key);
        let stored = format!(
            "pbkdf2-sha256${iterations}${}${}",
            base64::encode(salt),
            base64::encode(&key)
        );
        assert!(is_password_hash(&stored));
        assert!(verify_password(&stored, password));
        assert!(!verify_password(&stored, &format!("{password}x")));
    }

    let hash = hash_password("Zażółć gęślą jaźń", 1000);
    assert!(hash.starts_with("pbkdf2-sha256$1000$"));
    assert!(verify_password(&hash, "Zażółć gęślą jaźń"));
    assert!(!verify_password(&hash, "Zazolc gesla jazn"));
    assert!(!verify_password(&hash, ""));
    assert_ne!(hash_password("x", 1000), hash_password("x", 1000));

    for bad in [
        "",
        "plain",
        "pbkdf2-sha256$0$c2FsdHNhbHQ=$AA==",
        "pbkdf2-sha256$99999999999$c2FsdHNhbHQ=$AA==",
        "md5$1$a$b",
        "pbkdf2-sha256$1000$!!!$AA==",
        "pbkdf2-sha256$1000$c2FsdA==$c2hvcnQ=",
    ] {
        assert!(!is_password_hash(bad), "unexpected valid hash: {bad}");
        assert!(!verify_password(bad, "plain"));
    }
}

#[test]
fn pkce_and_secrets() {
    assert!(pkce_matches(
        "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    ));
    assert!(is_pkce_challenge(
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    ));
    assert!(!pkce_matches(
        "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXl",
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    ));
    assert!(!pkce_matches(
        "short",
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    ));
    assert!(!pkce_matches(
        &"a".repeat(129),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    ));
    assert!(!pkce_matches(
        "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXż",
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    ));
    assert!(!is_pkce_challenge("plain"));
    assert!(!is_pkce_challenge(
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-c="
    ));

    let a = random_token("bat_", 32);
    assert!(a.starts_with("bat_"));
    assert_eq!(a.len(), 4 + 43);
    assert_ne!(a, random_token("bat_", 32));
    assert_eq!(
        token_hash("abc"),
        "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0"
    );
    assert!(constant_time_equals(b"abc", b"abc"));
    assert!(!constant_time_equals(b"abc", b"abd"));
    assert!(!constant_time_equals(b"abc", b"abcd"));
}

#[test]
fn oauth_security_checks() {
    let client_ids = [
        ("https://claude.ai/oauth/mcp-oauth-client-metadata", true),
        ("https://chatgpt.com/oauth/client.json", true),
        ("https://example.com:443/c.json", true),
        ("http://example.com/c.json", false),
        ("https://example.com", false),
        ("https://example.com/", false),
        ("https://example.com:8443/c.json", false),
        ("https://10.0.0.1/c.json", false),
        ("https://[::1]/c.json", false),
        ("https://a@example.com/c.json", false),
        ("https://example.com/c.json#x", false),
        ("https://example.com/a/../c.json", false),
        ("bcl_abcdef", false),
    ];
    for (id, valid) in client_ids {
        assert_eq!(is_metadata_client_id(id), valid, "client_id: {id}");
    }

    let redirects = [
        ("https://claude.ai/api/mcp/auth_callback", true),
        (
            "https://chatgpt.com/connector_platform_oauth_redirect",
            true,
        ),
        ("http://127.0.0.1:33418/callback", true),
        ("http://localhost/callback", true),
        ("http://[::1]:5000/cb", true),
        ("http://evil.example/cb", false),
        ("javascript:alert(1)", false),
        ("cursor://anysphere/cb", false),
        ("https://a.example/cb#x", false),
        ("https://u:p@a.example/cb", false),
        ("/cb", false),
        ("https://a.example/c b", false),
        ("https://a.example/c\"b", false),
        ("https://żółw.example/cb", false),
    ];
    for (uri, valid) in redirects {
        assert_eq!(is_allowed_redirect_uri(uri), valid, "redirect: {uri}");
    }

    let matches = [
        (
            "https://claude.ai/api/mcp/auth_callback",
            "https://claude.ai/api/mcp/auth_callback",
            true,
        ),
        (
            "https://claude.ai/api/mcp/auth_callback",
            "https://claude.ai/api/mcp/auth_callback/",
            false,
        ),
        (
            "https://claude.ai/api/mcp/auth_callback",
            "https://claude.ai/api/MCP/auth_callback",
            false,
        ),
        ("https://claude.ai/cb", "https://claude.ai/cb?x=1", false),
        (
            "http://127.0.0.1/callback",
            "http://127.0.0.1:41234/callback",
            true,
        ),
        (
            "http://localhost/callback",
            "http://localhost:3118/callback",
            true,
        ),
        (
            "http://127.0.0.1/callback",
            "http://127.0.0.1:4/other",
            false,
        ),
        (
            "http://localhost/callback",
            "http://127.0.0.1:4/callback",
            false,
        ),
        ("https://a.example/cb", "https://a.example:444/cb", false),
    ];
    for (reg, pres, ok) in matches {
        assert_eq!(redirect_matches(reg, pres), ok, "{reg} vs {pres}");
    }

    let resources = [
        (
            "https://notes.example.com/mcp",
            "https://notes.example.com/mcp",
            true,
        ),
        (
            "HTTPS://Notes.Example.com/mcp",
            "https://notes.example.com/mcp",
            true,
        ),
        (
            "https://notes.example.com/mcp/",
            "https://notes.example.com/mcp",
            true,
        ),
        (
            "https://notes.example.com:443/mcp",
            "https://notes.example.com/mcp",
            true,
        ),
        (
            "https://notes.example.com/",
            "https://notes.example.com/mcp",
            false,
        ),
        (
            "https://evil.example/mcp",
            "https://notes.example.com/mcp",
            false,
        ),
        (
            "https://notes.example.com:8443/mcp",
            "https://notes.example.com/mcp",
            false,
        ),
        (
            "http://notes.example.com/mcp",
            "https://notes.example.com/mcp",
            false,
        ),
        (
            "https://notes.example.com/mcp#x",
            "https://notes.example.com/mcp",
            false,
        ),
    ];
    for (a, b, same) in resources {
        assert_eq!(same_resource(a, b), same, "{a} vs {b}");
    }

    for public in [
        "8.8.8.8",
        "160.79.104.10",
        "104.18.32.47",
        "2606:4700::6810:84e5",
    ] {
        assert!(
            is_public_address(&HostAddress::parse(public)),
            "expected public: {public}"
        );
    }
    for non_public in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.100.1.1",
        "0.0.0.0",
        "255.255.255.255",
        "224.0.0.1",
        "192.0.2.1",
        "198.18.0.1",
        "240.0.0.1",
        "::1",
        "::",
        "fe80::1",
        "fd00::1",
        "fc00::1",
        "ff02::1",
        "::ffff:10.0.0.1",
        "::ffff:127.0.0.1",
        "64:ff9b::a00:1",
        "2001:db8::1",
    ] {
        assert!(
            !is_public_address(&HostAddress::parse(non_public)),
            "expected non-public: {non_public}"
        );
    }

    assert_eq!(max_age_of("public, max-age=120"), 120);
    assert_eq!(max_age_of("no-store, max-age=9999"), 60);
    assert_eq!(max_age_of("max-age=999999"), 86400);
    assert!(parse_metadata_document(br#"{"client_name":"Test"}"#).is_ok());
    assert!(parse_metadata_document(&[b' '; 70_000]).is_err());
}

#[test]
fn oauth_store_persistence_and_pruning() {
    let mem = Rc::new(RefCell::new(MemStateFs::new()));
    let path = "/stan/mcp-remote.json";
    let mut a = Store::with_fs(path, mem.clone());
    assert!(a.refresh().is_ok());
    assert!(a.state().grants.is_empty());

    let now_ms = 1_760_000_000_000_i64;
    let grant = Grant {
        id: "bgr_1".to_owned(),
        client_name: "Żółw".to_owned(),
        scopes: vec!["notes:read".to_owned()],
        access: vec![
            Token {
                hash: token_hash("bat_x"),
                expires: Some(now_ms + 60_000),
            },
            Token {
                hash: token_hash("bat_old"),
                expires: Some(now_ms - 1_000),
            },
        ],
        refresh: Token {
            hash: token_hash("brt_x"),
            expires: Some(now_ms + 10 * 86_400_000),
        },
        ..Grant::default()
    };
    let mut expired = grant.clone();
    expired.id = "bgr_2".to_owned();
    expired.access = vec![Token {
        hash: token_hash("bat_z"),
        expires: Some(now_ms + 60_000),
    }];
    expired.refresh = Token {
        hash: token_hash("brt_z"),
        expires: Some(now_ms - 5_000),
    };

    a.update(|s: &mut State| {
        s.password = hash_password("hasło", 1000);
        s.grants = vec![grant.clone(), expired.clone()];
        true
    })
    .expect("write state");

    assert!(mem.borrow().is_private(path));
    let on_disk =
        String::from_utf8(mem.borrow().file_bytes(path).expect("bytes").to_vec()).expect("utf8");
    assert!(!on_disk.contains("bat_x"));
    assert!(!on_disk.contains("brt_x"));
    assert!(!on_disk.contains("hasło"));
    assert!(a.grant_by_access_token("bat_x").is_some());
    assert!(a.grant_by_access_token("bat_y").is_none());

    let mut b = Store::with_fs(path, mem.clone());
    b.update(|s| {
        s.grants.retain(|g| g.id != "bgr_1");
        true
    })
    .expect("revoke");
    a.refresh().expect("refresh");
    assert!(a.grant_by_access_token("bat_x").is_none());
    assert_eq!(a.state().grants.len(), 1);

    let mut pruned = a.state().clone();
    pruned.prune(now_ms);
    assert!(pruned.grants.is_empty());
    assert!(verify_password(&a.state().password, "hasło"));

    mem.borrow_mut()
        .insert_file("/inny.json", br#"{"format":"something else"}"#.to_vec());
    let mut c = Store::with_fs("/inny.json", mem.clone());
    assert!(c.refresh().is_err());
    assert!(c.update(|_| true).is_err());
    assert_eq!(
        mem.borrow().file_bytes("/inny.json"),
        Some(br#"{"format":"something else"}"#.as_slice())
    );
}

#[test]
fn http_server_connection_limits_and_timeouts() {
    let limits = ServerLimits {
        max_connections: 1,
        idle_timeout_ms: 500,
        ..ServerLimits::default()
    };
    let mut server = Server::new(limits);
    server.accept(1, HostAddress::parse("127.0.0.1"), 50000, 1000);
    server.accept(2, HostAddress::parse("127.0.0.1"), 50001, 1000);

    let actions = server.take_actions();
    let refused_bytes = actions.iter().find_map(|a| match a {
        ServerAction::Write { conn: 2, bytes } => Some(bytes.clone()),
        _ => None,
    });
    let text = String::from_utf8(refused_bytes.expect("503 response")).expect("utf8");
    assert!(text.starts_with("HTTP/1.1 503 "));

    // Idle connection times out at 1500 ms.
    assert_eq!(server.next_wakeup(), Some(1500));
    server.poll(1500);
    let _ = server.take_actions();
    server.poll(7000);
    let closed = server.take_actions().into_iter().any(|a| {
        matches!(
            a,
            ServerAction::Disconnect { conn: 1 } | ServerAction::Abort { conn: 1 }
        )
    });
    assert!(closed);
}

/// Drives raw request bytes through the real `http::Server` into an `AuthServer` (OAuth
/// endpoints) or its Bearer check (every other path, e.g. `/mcp`) and returns the bytes written.
fn serve_through_auth_server(raw: &[u8]) -> Vec<u8> {
    use brulion_cli_serve::authserver::{AuthOutcome, AuthServer, ServerConfig};

    let fs = Rc::new(RefCell::new(MemStateFs::new()));
    let store = Store::with_fs("/state/oauth.json", fs);
    let config = ServerConfig {
        issuer: "https://notatki.example.pl".to_owned(),
        resource: "https://notatki.example.pl/mcp".to_owned(),
        password_hash: hash_password("Hasło właściciela 1", 100),
        ..ServerConfig::default()
    };
    let mut auth = AuthServer::new(config, store);
    let mut server = Server::new(ServerLimits::default());
    server.accept(1, HostAddress::parse("127.0.0.1"), 50000, 0);
    server.receive(1, raw, 0);
    let mut written = Vec::new();
    loop {
        let actions = server.take_actions();
        if actions.is_empty() {
            break;
        }
        for action in actions {
            match action {
                ServerAction::Write { bytes, .. } => written.extend_from_slice(&bytes),
                ServerAction::CheckHeaders { conn, request } => {
                    server.headers_decision(conn, auth.body_limit(&request.path), None, 0);
                }
                ServerAction::Request { reply, request } => {
                    let response = if auth.owns(&request.path) {
                        match auth.handle(&request) {
                            AuthOutcome::Respond(r) => r,
                            AuthOutcome::FetchMetadata { .. } => Response::text(502, "fetch"),
                        }
                    } else {
                        match auth.authenticate(&request) {
                            Ok(_) => Response::text(200, "ok"),
                            Err(r) => r,
                        }
                    };
                    server.respond(reply, response, 0);
                }
                _ => {}
            }
        }
    }
    written
}

#[test]
fn non_ascii_basic_authorization_is_refused_without_panicking() {
    let body = b"grant_type=authorization_code&code=x&redirect_uri=https%3A%2F%2Fclaude.ai%2Fcb&code_verifier=y&token=t";
    let values: [&[u8]; 5] = [
        "Basąą".as_bytes(),
        "Basąąąą".as_bytes(),
        b"Ba\xff\xff\xff",
        b"Basic\xff\xff",
        "Basicą".as_bytes(),
    ];
    for path in ["/token", "/revoke"] {
        for value in values {
            let mut raw = format!(
                "POST {path} HTTP/1.1\r\nHost: notatki.example.pl\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nAuthorization: ",
                body.len()
            )
            .into_bytes();
            raw.extend_from_slice(value);
            raw.extend_from_slice(b"\r\nConnection: close\r\n\r\n");
            raw.extend_from_slice(body);
            let written = serve_through_auth_server(&raw);
            let text = String::from_utf8_lossy(&written);
            assert!(
                text.starts_with("HTTP/1.1 400 ") || text.starts_with("HTTP/1.1 401 "),
                "{path} {value:?}: {text}"
            );
            assert!(
                text.contains("\"error\":\"invalid_client\"")
                    || text.contains("\"error\":\"invalid_request\""),
                "{path} {value:?}: {text}"
            );
        }
    }
}
