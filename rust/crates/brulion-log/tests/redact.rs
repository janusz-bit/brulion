//! The rows of `tests/core/log/tst_log_redact.cpp`: the pattern table, registered live secrets,
//! idempotence, malformed input, hostile input in linear time and concurrent use.

use std::time::Instant;

use brulion_log::*;

fn registry() -> &'static SecretRegistry {
    Box::leak(Box::new(SecretRegistry::new()))
}

const PATTERNS: &[(&str, &str, &str)] = &[
    (
        "url user info",
        "PUT https://jan:tajne@chmura.example.pl/remote.php/dav/files/jan/Brulion/Zażółć.md failed: HTTP 500",
        "PUT https://***@chmura.example.pl/remote.php/dav/files/jan/Brulion/Zażółć.md failed: HTTP 500",
    ),
    (
        "url ipv6, empty user",
        "GET http://:hasło@[::1]:8080/dav ok",
        "GET http://***@[::1]:8080/dav ok",
    ),
    (
        "url encoded user info",
        "https://user%40firma:p%C3%B3l@host/",
        "https://***@host/",
    ),
    (
        "url user only",
        "webdav://jan@host/x",
        "webdav://***@host/x",
    ),
    (
        "authorization header",
        "Authorization: Basic amFuOnRham5l",
        "Authorization: ***",
    ),
    (
        "authorization lower case",
        "authorization:Bearer abc.def",
        "authorization:***",
    ),
    (
        "header in a multi-line text",
        "PROPFIND /dav\nAuthorization: Basic amFuOnRham5l\nDepth: 1",
        "PROPFIND /dav\nAuthorization: ***\nDepth: 1",
    ),
    (
        "qdebug pairs",
        "QList(std::pair(\"Authorization\",\"Basic amFuOnRham5l\"), std::pair(\"X-Requested-With\",\"XMLHttpRequest\"))",
        "QList(std::pair(\"Authorization\",\"***\"), std::pair(\"X-Requested-With\",\"XMLHttpRequest\"))",
    ),
    (
        "json authorization",
        "{\"authorization\":\"Bearer eyJhbGciOi.eyJzdWIi.c2lnbmF0dXJl\"}",
        "{\"authorization\":\"***\"}",
    ),
    (
        "api key header",
        "X-API-Key: k3yS3cr3t-Syncthing",
        "X-API-Key: ***",
    ),
    (
        "cookie",
        "Cookie: oc_sessionPassphrase=abc; nc_session_id=def",
        "Cookie: ***",
    ),
    (
        "set-cookie",
        "Set-Cookie: nc_token=xyz; path=/; HttpOnly",
        "Set-Cookie: ***",
    ),
    (
        "bearer in prose",
        "sent Bearer abcdefghijkl to the server",
        "sent Bearer *** to the server",
    ),
    (
        "basic in prose",
        "token Basic amFuOnRham5l==, then",
        "token Basic ***, then",
    ),
    (
        "query",
        "GET https://host/index.php?token=abc&x=1&access_token=q failed",
        "GET https://host/index.php?token=***&x=1&access_token=*** failed",
    ),
    (
        "query oauth code",
        "https://host/cb?code=12345&state=ok",
        "https://host/cb?code=***&state=ok",
    ),
    (
        "json app password",
        "{\"appPassword\":\"AbCdE-FgHiJ-KlMnO-PqRsT-UvWxY\"}",
        "{\"appPassword\":\"***\"}",
    ),
    (
        "app password shape",
        "użyj AbCdE-FgHiJ-KlMnO-PqRsT-UvWxY w Brulionie",
        "użyj *** w Brulionie",
    ),
    ("key=value polish", "password=Zażółć gęślą", "password=***"),
    (
        "key=value then more",
        "user=jan, password=Zażółć gęślą, folder=Brulion",
        "user=jan, password=***, folder=Brulion",
    ),
    (
        "json password polish",
        "{\"password\": \"Zażółć\", \"user\": \"jan\"}",
        "{\"password\": \"***\", \"user\": \"jan\"}",
    ),
    (
        "json escaped quote",
        "{\"secret\":\"a\\\"b\",\"x\":1}",
        "{\"secret\":\"***\",\"x\":1}",
    ),
    (
        "prefixed keys",
        "app_password=abc nc_session_id=def",
        "app_password=***",
    ),
    ("spaces around =", "api_key = abcdef", "api_key = ***"),
    ("short key", "sid=12345", "sid=***"),
    (
        "jwt",
        "token eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U done",
        "token *** done",
    ),
    (
        "polish prose kept",
        "hasło aplikacji: nie zapisano",
        "hasło aplikacji: nie zapisano",
    ),
];

#[test]
fn patterns() {
    for (name, input, expected) in PATTERNS {
        let once = redact_patterns(input);
        assert_eq!(&once, expected, "{name}");
        assert_eq!(redact_patterns(&once), once, "{name}: idempotent");
    }
}

#[test]
fn unchanged() {
    let rows = [
        "Notatka: Zakupy na jutro",
        "keyboard=pl",
        "monkey=1",
        "passage of time",
        "author=Jan Kowalski",
        "Dziennik/2026-10-18.md",
        "ab-cd",
        "12345-6789-abcde",
        "#42 ok in 14.2 s (edit): up 3, down 1 | remote 8.4 s (41 folders, 3120 files, 1.4 MB) · PROPFIND 41",
        "PROPFIND https://chmura.example.pl/remote.php/dav/files/jan/ -> 207",
        "kontakt: jan@example.com",
        "=== session start: Brulion 0.2.1 (linux), pid 12, UTC+02:00 ===",
        "Basic auth failed",
        "",
    ];
    for input in rows {
        assert_eq!(redact_patterns(input), input);
    }
}

/// Automation deep links carry the notebook's key as a bare `key` query parameter
/// (`brulion-automation/src/uri.rs`): its value is masked, the rest of the link stays.
#[test]
fn automation_key_query_parameter() {
    const KEY: &str = "abcdefghijklmnopqrstuvwxyz234567";
    let rows = [
        (
            format!("brulion://task?text=Zażółć&key={KEY}"),
            "brulion://task?text=Zażółć&key=***".to_owned(),
        ),
        (
            format!("brulion://capture?key={KEY}&text=gęślą"),
            "brulion://capture?key=***&text=gęślą".to_owned(),
        ),
        (
            format!("brulion://task?text=jaźń;key={KEY}&other=1"),
            "brulion://task?text=jaźń;key=***&other=1".to_owned(),
        ),
        (
            format!("brulion://open?page=Żółw&KEY={KEY}#sekcja"),
            "brulion://open?page=Żółw&KEY=***#sekcja".to_owned(),
        ),
        (
            format!("handling brulion://task?Key={KEY} done"),
            "handling brulion://task?Key=*** done".to_owned(),
        ),
        (
            format!("a\nbrulion://task?key={KEY}\nb"),
            "a\nbrulion://task?key=***\nb".to_owned(),
        ),
    ];
    for (input, expected) in rows {
        let once = redact_patterns(&input);
        assert_eq!(once, expected, "{input}");
        assert!(!once.contains(KEY), "{input}");
        assert_eq!(redact_patterns(&once), once, "{input}: idempotent");
    }
    for kept in [
        "brulion://open?keyboard=pl",
        "brulion://open?monkey=1",
        "brulion://open?api_keyboard=1",
        "brulion://open?donkey=żółw",
        "brulion://open?page=a&keyboard=pl&monkey=1;donkey=żółw",
        "keyboard=pl",
        "monkey=1",
        "api_keyboard=1",
        "donkey=żółw",
    ] {
        assert_eq!(redact_patterns(kept), kept);
    }
}

fn percent(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() {
                char::from(A[((n >> (18 - 6 * i)) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

#[test]
fn registered_secrets() {
    let r = registry();
    let secret = "Zażółć-Gęślą-Jaźń-42!";
    r.add(secret);
    assert_eq!(r.count(), 1);
    let encoded = percent(secret);
    let lower = encoded.to_lowercase();
    let b64 = base64(secret.as_bytes());
    let text = format!("a {secret} b {encoded} c {lower} d {b64}");
    let out = r.redact(&text);
    assert!(
        !out.contains(secret)
            && !out.contains(&encoded)
            && !out.contains(&lower)
            && !out.contains(&b64)
    );
    assert_eq!(out, "a *** b *** c *** d ***");
    // The Basic token of user:secret, registered as a secret of its own (the WebDAV client does).
    let token = base64(format!("jan:{secret}").as_bytes());
    r.add(&token);
    assert_eq!(r.redact(&format!("x-token {token}")), "x-token ***");
}

#[test]
fn short_secret_ignored() {
    let r = registry();
    r.add("abc");
    assert_eq!(r.count(), 0);
    assert_eq!(r.redact("abc abc"), "abc abc");
}

#[test]
fn reference_counting() {
    let r = registry();
    r.add("sekret-1234");
    r.add("sekret-1234");
    r.remove("sekret-1234");
    assert_eq!(r.redact("sekret-1234"), "***");
    r.remove("sekret-1234");
    assert_eq!(r.redact("sekret-1234"), "sekret-1234");
    r.remove("never-added"); // harmless
    assert_eq!(r.count(), 0);
}

#[test]
fn scoped_secret() {
    let r = registry();
    {
        let a = ScopedSecret::in_registry(r, "pierwszy-sekret");
        let mut b = a; // moved
        assert_eq!(r.redact("pierwszy-sekret"), "***");
        b.reset("drugi-sekret");
        assert_eq!(b.value(), "drugi-sekret");
        assert_eq!(r.redact("pierwszy-sekret"), "pierwszy-sekret");
        assert_eq!(r.redact("drugi-sekret"), "***");
    }
    assert_eq!(r.count(), 0);
}

#[test]
fn process_registry() {
    // The only test of the process's registry (the others would race with it).
    clear_secrets();
    add_secret("sekret-procesu");
    {
        let _s = ScopedSecret::new("drugi-sekret-procesu");
        assert_eq!(secret_count(), 2);
        assert_eq!(redact("sekret-procesu drugi-sekret-procesu"), "*** ***");
    }
    remove_secret("sekret-procesu");
    assert_eq!(secret_count(), 0);
    assert_eq!(secrets().count(), 0);
}

#[test]
fn malformed_input() {
    // A lone surrogate is U+FFFD by the time it is Rust text.
    let broken = "password=\u{fffd} ab\u{0}cd";
    let out = redact_patterns(broken);
    assert!(out.starts_with("password=***"));
    assert_eq!(redact_patterns(&out), out);
    assert_eq!(redact_patterns("="), "=");
    assert_eq!(redact_patterns("://@"), "://@");
    assert_eq!(redact_patterns("\"password\":\""), "\"password\":\""); // unterminated value stays
}

#[test]
fn large_input() {
    let unit = "Dziennik/2026-10-18.md zażółć gęślą jaźń; ";
    let units = unit.encode_utf16().count();
    let big = unit.repeat((1024 * 1024usize).div_ceil(units));
    let big = big + "password=tajne";
    let out = redact_patterns(&big);
    assert!(out.ends_with("password=***"));
    assert_eq!(out.len(), big.len() - 2);
}

#[test]
fn hostile_input_stays_linear() {
    let rows: [(&str, &str, &str); 24] = [
        ("dots", "a.", ""),
        ("hyphens", "a-", ""),
        ("pluses", "a+", ""),
        ("schemes without an end", "ab+cd.ef-", ""),
        ("addresses without a user", "x://a ", ""),
        ("addresses in a row", "x://a", ""),
        ("tokens without a dot", "eyJab-", ""),
        ("tokens with one dot", "eyJabcd.abcd-", ""),
        ("keys without a value", "token-", ""),
        ("keys in a query", "&token", ""),
        ("quoted keys", "\"token\"", ""),
        ("quotes and backslashes", "\"token\":\"\\", ""),
        ("header names", "cookie ", ""),
        ("groups of five", "abcde-", ""),
        ("Basic without a token", "Basic ", ""),
        ("at signs", "@", ""),
        ("equals signs", "=", ""),
        (
            "dots, then an address without a user",
            "a.",
            "b://serwer/ścieżka",
        ),
        (
            "hyphens, then an address without a user",
            "a-",
            "b://serwer",
        ),
        ("tokens, then one dot", "eyJab-", ".abcd"),
        ("tokens, then two dots and a space", "eyJab-", ".abcd. x"),
        ("keys, then no equals sign", "token.", " x"),
        ("quoted keys, then no value", "\"a.token.", "\" x"),
        ("a query without a value", "&a.token.", " x"),
    ];
    let secrets = "\nhttps://jan:tajne1@chmura.pl/dav\nAuthorization: Basic dGFqbmUyOnRham5l\n\
                   {\"appPassword\":\"tajne3\"} wysłano Bearer dGFqbmU0dGFqbmU0 na /x?code=tajne5&y=1\n\
                   password=tajne6 hasło abcde-fghij-klmno-pqrst-uvwxy i eyJhbGciOiJ.eyJzdWIiOiI.dGFqbmU3";
    let masked = redact_patterns(secrets);
    assert!(
        !masked.contains("tajne")
            && !masked.contains("dGFqbmU")
            && !masked.contains("abcde-fghij")
            && !masked.contains("eyJ"),
        "{masked}"
    );
    // Debug builds are some ten times slower than the C++ test's optimised ones.
    let limit_ms = if cfg!(debug_assertions) { 15_000 } else { 1500 };
    for (name, unit, tail) in rows {
        let hostile = unit.repeat(200_000 / unit.len()) + tail;
        let started = Instant::now();
        let out = redact_patterns(&(hostile + secrets));
        let elapsed = started.elapsed().as_millis();
        assert!(
            out.ends_with(&masked),
            "{name}: {}",
            &out[out.len() - 300..]
        );
        assert!(elapsed < limit_ms, "{name}: {elapsed} ms");
    }
}

#[test]
fn concurrent() {
    let r = registry();
    let failures = std::sync::atomic::AtomicI32::new(0);
    std::thread::scope(|s| {
        for t in 0..8 {
            let failures = &failures;
            s.spawn(move || {
                let secret = format!("sekret-wątku-{t}");
                for _ in 0..200 {
                    r.add(&secret);
                    if r.redact(&format!("x {secret} y password=abc")) != "x *** y password=***" {
                        failures.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    r.remove(&secret);
                }
            });
        }
    });
    assert_eq!(failures.load(std::sync::atomic::Ordering::Relaxed), 0);
    assert_eq!(r.count(), 0);
}
