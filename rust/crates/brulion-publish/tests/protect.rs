//! Port of `tests/core/publish/tst_publish_protect.cpp` (all 8 test functions and every `_data()`
//! row): ciphertext-only output, independent decryption from the scheme in `protect.rs` using
//! `brulion-crypto` primitives (PBKDF2, HMAC, AES-GCM), wrong passwords and tampered ciphertext,
//! rewritten links and sealed binary files, determinism for incremental publishes, missing
//! password refusal, 600 000 default iterations + WebCrypto script invariants, target salt and
//! secret storage, and migrating a plain folder target to a protected one.

mod common;

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use brulion_crypto::{Base64Mode, Hash, aesgcm, decode_base64, encode_base64, hmac, pbkdf2};
use brulion_publish::{
    ItemKind, PROTECT_FILE_MAGIC, PROTECT_ITERATIONS, PROTECT_SALT_SIZE, PublishCredentials,
    PublishManifest, PublishStore, PublishTarget, Publisher, SiteBuild, SiteContent, SiteFile,
    TargetKind, build_site, ensure_protect_salt, error_text, read_secret, secret_file,
    site_input_for, target_from_json, target_to_json, write_secret,
};
use brulion_qt::from_utf8;
use brulion_qtjson::{Value, parse};
use brulion_vault::config::VaultConfig;
use jiff::civil::date;
use regex::Regex;

use common::{EventLoop, Notebook, TempDir, fixed_clock, run_publisher, scope_of, write_blog};

const PASSWORD: &str = "Źdźbło trawy na łące";
const FAST_ITERATIONS: u32 = 1000;

fn protected_target(content: SiteContent) -> PublishTarget {
    PublishTarget {
        id: "t0000000000aa".to_owned(),
        name: "Rodzina".to_owned(),
        kind: TargetKind::GitHubPages,
        repository: "jan/rodzina".to_owned(),
        title: "Sekretny dziennik Zosi".to_owned(),
        content,
        protect: true,
        protect_salt: encode_base64(b"0123456789abcdef"),
        scope: scope_of(&[(ItemKind::Folder, "Blog")]),
        ..PublishTarget::default()
    }
}

fn build_protected(
    nb: &Notebook,
    target: &PublishTarget,
    password: &str,
    iterations: u32,
) -> SiteBuild {
    let mut input = nb.prepare(target, date(2026, 11, 23).at(9, 0, 0, 0)).input;
    input.protection.password = password.to_owned();
    input.protection.iterations = iterations;
    build_site(&input)
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

// ---- Independent decryption, from the scheme alone -------------------------------------------

struct LockPage {
    sealed: Value,
    html: String,
}

fn lock_page(data: &[u8]) -> Option<LockPage> {
    static JSON: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"<script type="application/json" id="brulion-sealed">([^<]*)</script>"#)
            .expect("valid regex")
    });
    let html = from_utf8(data);
    let caps = JSON.captures(&html)?;
    let sealed = parse(caps.get(1)?.as_str().as_bytes()).ok()?;
    Some(LockPage { sealed, html })
}

fn b64(o: &Value, key: &str) -> Vec<u8> {
    decode_base64(&o.get(key).to_qstring(), Base64Mode::Strict).unwrap_or_default()
}

/// K of the site whose lock page holds `sealed`.
fn site_key(sealed: &Value, password: &str) -> Vec<u8> {
    let iterations = u32::try_from(sealed.get("iterations").to_integer()).unwrap_or(0);
    pbkdf2(
        Hash::Sha256,
        password.as_bytes(),
        &b64(sealed, "salt"),
        iterations,
        32,
    )
    .as_slice()
    .to_vec()
}

fn open_sealed(k: &[u8], salt: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let key = hmac(Hash::Sha256, k, salt);
    aesgcm::open(&key, iv, &[], data).map(|plain| plain.as_slice().to_vec())
}

/// The page's HTML, `None` for a wrong password.
fn open_page(data: &[u8], password: &str) -> Option<String> {
    let page = lock_page(data)?;
    let s = &page.sealed;
    let plain = open_sealed(
        &site_key(s, password),
        &b64(s, "page"),
        &b64(s, "iv"),
        &b64(s, "data"),
    )?;
    Some(from_utf8(&plain))
}

struct OpenedFile {
    head: Value,
    bytes: Vec<u8>,
}

fn open_file(data: &[u8], k: &[u8]) -> Option<OpenedFile> {
    if !data.starts_with(PROTECT_FILE_MAGIC) || data.len() < 4 + 16 + 12 + 16 {
        return None;
    }
    let plain = open_sealed(k, &data[4..20], &data[20..32], &data[32..])?;
    let nl = plain.iter().position(|&b| b == b'\n')?;
    let head = parse(&plain[..nl]).ok()?;
    Some(OpenedFile {
        head,
        bytes: plain[nl + 1..].to_vec(),
    })
}

fn paths_of(site: &SiteBuild) -> Vec<String> {
    site.files.iter().map(|f| f.path.clone()).collect()
}

/// The page whose decrypted text holds `text`.
fn page_with<'a>(site: &'a SiteBuild, text: &str) -> Option<&'a SiteFile> {
    for f in &site.files {
        if !f.path.ends_with(".html") {
            continue;
        }
        if open_page(&f.data, PASSWORD).is_some_and(|html| html.contains(text)) {
            return Some(f);
        }
    }
    None
}

// ---- Tests -----------------------------------------------------------------------------------

#[test]
fn names_and_plaintext() {
    let shape =
        Regex::new(r"^(index\.html|style\.css|\.nojekyll|p/[0-9a-f]{20}\.html|f/[0-9a-f]{20})$")
            .expect("valid shape regex");

    for (row_name, content) in [
        ("web pages", SiteContent::Site),
        ("one document", SiteContent::Document),
    ] {
        let mut nb = Notebook::new();
        write_blog(&mut nb);
        let site = build_protected(&nb, &protected_target(content), PASSWORD, FAST_ITERATIONS);
        assert!(
            site.error_code.is_empty(),
            "{row_name}: {}",
            site.error_code
        );
        assert!(site.protected_pages, "{row_name}");
        assert_eq!(site.pages, 2, "{row_name}");
        let paths = paths_of(&site);
        assert!(paths.iter().any(|p| p == "index.html"), "{row_name}");
        for p in &paths {
            assert!(shape.is_match(p), "{row_name}: unexpected path {p}");
        }
        assert!(!paths.iter().any(|p| p == "search.js"), "{row_name}");
        assert!(!paths.iter().any(|p| p == "search-index.js"), "{row_name}");
        if content == SiteContent::Site {
            // index, 2 pages, the tag page, the picture, style.css, .nojekyll
            assert_eq!(paths.len(), 7, "{row_name}");
            assert_eq!(
                paths.iter().filter(|p| p.starts_with("f/")).count(),
                1,
                "{row_name}"
            );
        } else {
            assert_eq!(paths, vec!["index.html"], "{row_name}");
        }

        let secrets = [
            "Zażółć gęślą jaźń",
            "Pierwszy wpis",
            "Drugi tekst o łąkach",
            "Pierwszy%20wpis",
            "Sekretny dziennik Zosi",
            "Zeszyt",
            "kot.png",
            "Blog/",
            "tags/blog",
            PASSWORD,
        ];
        for f in &site.files {
            for secret in secrets {
                assert!(
                    !contains_bytes(&f.data, secret.as_bytes()),
                    "{row_name}: {} leaked {secret}",
                    f.path
                );
            }
            assert!(!contains_bytes(&f.data, b"\x89PNG"), "{row_name}");
            if !f.path.ends_with(".html") {
                continue;
            }
            let html = from_utf8(&f.data);
            // The lock page: a generic title, never indexed, its script inline and without eval.
            assert!(html.contains("<title>Protected page</title>"), "{row_name}");
            assert!(
                html.contains("<meta name=\"robots\" content=\"noindex, nofollow, noarchive\">"),
                "{row_name}"
            );
            assert!(!html.contains("og:"), "{row_name}");
            assert!(!html.contains("eval("), "{row_name}");
            assert!(!html.contains("<script src"), "{row_name}");
            assert!(
                !html.contains("http://") && !html.contains("https://"),
                "{row_name}"
            );
            assert!(
                !html.contains(" onclick=") && !html.contains(" onsubmit="),
                "{row_name}"
            );
            let page = lock_page(&f.data).expect("lock page json");
            assert_eq!(page.sealed.get("v").to_int(), 1, "{row_name}");
            assert_eq!(
                page.sealed.get("hash").to_qstring(),
                "SHA-256",
                "{row_name}"
            );
            assert_eq!(
                page.sealed.get("iterations").to_integer(),
                i64::from(FAST_ITERATIONS),
                "{row_name}"
            );
            assert_eq!(b64(&page.sealed, "salt"), b"0123456789abcdef", "{row_name}");
            assert_eq!(b64(&page.sealed, "page").len(), 16, "{row_name}");
            assert_eq!(b64(&page.sealed, "iv").len(), 12, "{row_name}");
        }

        // Opened with the password: the notes' text, the real title.
        let document = content == SiteContent::Document;
        let first = if document {
            site.file("index.html")
        } else {
            page_with(&site, "<title>Pierwszy wpis")
        }
        .expect("first page");
        let html = open_page(&first.data, PASSWORD).expect("decrypt first");
        assert!(html.contains("Zażółć gęślą jaźń"), "{row_name}");
        let expected_title = if document {
            "<title>Sekretny dziennik Zosi</title>"
        } else {
            "<title>Pierwszy wpis – Sekretny dziennik Zosi</title>"
        };
        assert!(html.contains(expected_title), "{row_name}: {html}");
        if document {
            assert!(html.contains("data:image/png;base64,"), "{row_name}");
        }
        assert!(!html.contains("Jeszcze nie gotowe"), "{row_name}");
    }
}

#[test]
fn wrong_password() {
    let rows = [
        ("another", "Źdźbło trawy na łąc"),
        ("letter case", "źdźbło trawy na łące"),
        ("no diacritics", "Zdzblo trawy na lace"),
        ("empty", ""),
        ("a space more", "Źdźbło trawy na łące "),
    ];
    let mut nb = Notebook::new();
    write_blog(&mut nb);
    let site = build_protected(
        &nb,
        &protected_target(SiteContent::Site),
        PASSWORD,
        FAST_ITERATIONS,
    );
    for (row_name, password) in rows {
        for f in &site.files {
            if f.path.ends_with(".html") {
                assert!(
                    open_page(&f.data, password).is_none(),
                    "{row_name}: {} should not open",
                    f.path
                );
            }
        }
    }
    let index = site.file("index.html").expect("index.html");
    assert!(open_page(&index.data, PASSWORD).is_some());
    // A changed byte of the ciphertext: no page either.
    let mut tampered = index.data.clone();
    let marker = b"\"data\":\"";
    let at = tampered
        .windows(marker.len())
        .position(|w| w == marker)
        .expect("data field")
        + 12;
    tampered[at] = if tampered[at] == b'A' { b'B' } else { b'A' };
    assert!(open_page(&tampered, PASSWORD).is_none());
}

#[test]
fn links_and_files() {
    let mut nb = Notebook::new();
    write_blog(&mut nb);
    nb.write(
        "Blog/Drugi wpis.md",
        "Drugi tekst o łąkach, link do [[Pierwszy wpis#Rozdział]] i [[Notatki prywatne]].\n\n\
         [Plan](../plan.pdf)\n",
    );
    nb.write_bytes("plan.pdf", "%PDF-1.4 źródło".as_bytes());
    let site = build_protected(
        &nb,
        &protected_target(SiteContent::Site),
        PASSWORD,
        FAST_ITERATIONS,
    );
    let first = page_with(&site, "<title>Pierwszy wpis").expect("first page");
    let second = page_with(&site, "<title>Drugi wpis").expect("second page");
    let first_name = first.path.strip_prefix("p/").expect("p/ prefix on first");
    let second_name = second.path.strip_prefix("p/").expect("p/ prefix on second");
    let one = open_page(&first.data, PASSWORD).expect("open first");
    let two = open_page(&second.data, PASSWORD).expect("open second");
    assert!(one.contains(&format!("href=\"{second_name}\"")), "{one}");
    assert!(one.contains("href=\"../style.css\""));
    assert!(one.contains("href=\"../index.html\""));
    assert!(two.contains(&format!("href=\"{first_name}#")), "{two}");
    assert!(!one.contains("assets/kot.png"));

    let sealed_src =
        Regex::new(r#"<img data-sealed-src="\.\./(f/[0-9a-f]{20})""#).expect("valid regex");
    let picture = sealed_src.captures(&one).expect("sealed picture");
    let pic_path = picture.get(1).expect("capture 1").as_str();
    let k = site_key(&lock_page(&first.data).expect("lock").sealed, PASSWORD);
    let kot = open_file(&site.file(pic_path).expect("sealed file").data, &k).expect("open kot");
    assert_eq!(kot.bytes, b"\x89PNG\r\n\x1a\nkot");
    assert_eq!(kot.head.get("name").to_qstring(), "kot.png");
    assert_eq!(kot.head.get("type").to_qstring(), "image/png");

    // A link to a file: data-sealed-href, its name and type inside.
    let sealed_href =
        Regex::new(r#"data-sealed-href="\.\./(f/[0-9a-f]{20})""#).expect("valid regex");
    let pdf = sealed_href.captures(&two).expect("sealed pdf");
    let pdf_path = pdf.get(1).expect("capture 1").as_str();
    let plan =
        open_file(&site.file(pdf_path).expect("sealed pdf file").data, &k).expect("open plan.pdf");
    assert_eq!(plan.bytes, "%PDF-1.4 źródło".as_bytes());
    assert_eq!(plan.head.get("name").to_qstring(), "plan.pdf");
    assert_eq!(plan.head.get("type").to_qstring(), "application/pdf");
    let wrong_k = site_key(&lock_page(&first.data).expect("lock").sealed, "zle");
    assert!(open_file(&site.file(pdf_path).expect("pdf").data, &wrong_k).is_none());

    // The index leads to both pages.
    let index =
        open_page(&site.file("index.html").expect("index").data, PASSWORD).expect("open index");
    assert!(index.contains(&format!("href=\"{}\"", first.path)));
    assert!(index.contains(&format!("href=\"{}\"", second.path)));
    assert!(index.contains("href=\"style.css\""));
}

#[test]
fn deterministic() {
    let mut nb = Notebook::new();
    write_blog(&mut nb);
    nb.write("Blog/Trzeci.md", "Trzeci, osobny — bez linków.\n");
    let target = protected_target(SiteContent::Site);
    let site = build_protected(&nb, &target, PASSWORD, FAST_ITERATIONS);
    let again = build_protected(&nb, &target, PASSWORD, FAST_ITERATIONS);
    assert_eq!(paths_of(&again), paths_of(&site));
    for (a, b) in again.files.iter().zip(&site.files) {
        assert_eq!(a.sha256, b.sha256);
    }

    let third_path = page_with(&site, "<title>Trzeci")
        .expect("third page")
        .path
        .clone();
    nb.write("Blog/Trzeci.md", "Trzeci, osobny — zmieniony.\n");
    let changed = build_protected(&nb, &target, PASSWORD, FAST_ITERATIONS);
    assert_eq!(paths_of(&changed), paths_of(&site));
    for f in &changed.files {
        let prev = site.file(&f.path).expect("previous file");
        if f.path == third_path {
            assert_ne!(f.sha256, prev.sha256);
        } else {
            assert_eq!(f.sha256, prev.sha256, "unchanged file differed: {}", f.path);
        }
    }
    assert!(
        open_page(&changed.file(&third_path).expect("third").data, PASSWORD)
            .expect("open third")
            .contains("zmieniony")
    );

    // Another password: other names, and the old one opens nothing.
    let other = build_protected(&nb, &target, "inne hasło", FAST_ITERATIONS);
    assert_ne!(paths_of(&other), paths_of(&site));
    assert!(open_page(&other.file("index.html").expect("index").data, PASSWORD).is_none());
    assert!(open_page(&other.file("index.html").expect("index").data, "inne hasło").is_some());

    // Another salt: other names too.
    let mut salted = protected_target(SiteContent::Site);
    salted.protect_salt = encode_base64(b"fedcba9876543210");
    assert_ne!(
        paths_of(&build_protected(&nb, &salted, PASSWORD, FAST_ITERATIONS)),
        paths_of(&changed)
    );
}

#[test]
fn no_password() {
    let mut nb = Notebook::new();
    write_blog(&mut nb);
    let site = build_protected(
        &nb,
        &protected_target(SiteContent::Site),
        "",
        FAST_ITERATIONS,
    );
    assert_eq!(site.error_code, "no-page-password");
    assert!(site.files.is_empty());
    assert!(!error_text(&site.error_code, "").is_empty());
    assert_ne!(
        error_text(&site.error_code, ""),
        error_text("something-else", "")
    );
}

#[test]
fn defaults_and_script() {
    let mut nb = Notebook::new();
    nb.write("Blog/Jedna.md", "Jedna strona — żółć.\n");
    let site = build_protected(
        &nb,
        &protected_target(SiteContent::Site),
        PASSWORD,
        PROTECT_ITERATIONS,
    );
    let index = site.file("index.html").expect("index.html");
    let page = lock_page(&index.data).expect("lock page");
    assert_eq!(page.sealed.get("iterations").to_integer(), 600_000);
    assert!(
        open_page(&index.data, PASSWORD)
            .expect("open with default iterations")
            .contains("Jedna")
    );
    for call in [
        "deriveBits",
        "\"PBKDF2\"",
        "\"AES-GCM\"",
        "\"HMAC\"",
        "sessionStorage",
        "DOMParser",
        "data-sealed-",
    ] {
        assert!(page.html.contains(call), "missing WebCrypto piece: {call}");
    }
    assert!(!page.html.contains("innerHTML"));
    assert!(!page.html.contains("document.write"));
    assert!(!page.html.contains("localStorage"));
}

#[test]
fn target_and_secrets() {
    let mut t = protected_target(SiteContent::Site);
    t.protect_salt.clear();
    assert!(ensure_protect_salt(&mut t));
    assert_eq!(
        decode_base64(&t.protect_salt, Base64Mode::Strict)
            .expect("valid salt b64")
            .len(),
        PROTECT_SALT_SIZE
    );
    assert!(!ensure_protect_salt(&mut t));

    let encoded = target_to_json(&t);
    let back = target_from_json(&Value::Object(encoded));
    assert!(back.protect);
    assert_eq!(back.protect_salt, t.protect_salt);

    let mut plain = PublishTarget::default();
    assert!(!ensure_protect_salt(&mut plain));
    let plain_json = target_to_json(&plain);
    assert!(!plain_json.contains_key("protect"));
    assert!(!plain_json.contains_key("protectSalt"));

    // The store gives a protected target its salt; the password is never in it.
    let mut store = PublishStore::new("");
    t.protect_salt.clear();
    assert!(store.save_target(&t));
    let stored = store.target(&t.id).expect("stored target");
    assert_eq!(
        decode_base64(&stored.protect_salt, Base64Mode::Strict)
            .expect("stored salt")
            .len(),
        PROTECT_SALT_SIZE
    );

    let state = TempDir::new("protect-state");
    let mut on_disk = PublishStore::new(&state.path());
    assert!(on_disk.save_target(&t));
    let json = fs::read(format!("{}/targets.json", on_disk.folder())).expect("read targets.json");
    assert!(contains_bytes(&json, b"\"protect\": true"));
    assert!(!contains_bytes(&json, PASSWORD.as_bytes()));

    // Its own secret file, beside the others.
    let data = TempDir::new("protect-secrets");
    let file = secret_file(&data.path(), &t.id, "pages");
    assert_eq!(
        file,
        format!("{}/secrets/publish-{}-pages", data.path(), t.id)
    );
    assert_ne!(file, secret_file(&data.path(), &t.id, "share"));
    assert_ne!(file, secret_file(&data.path(), &t.id, "password"));
    assert!(write_secret(&file, PASSWORD));
    assert_eq!(read_secret(&file), PASSWORD);

    // The input of a protected target: its salt, never a password of its own.
    let input = site_input_for(&stored, Vec::new(), &VaultConfig::default(), "Zeszyt", None);
    assert!(input.protect);
    assert!(input.protection.password.is_empty());
    assert_eq!(
        input.protection.salt,
        decode_base64(&stored.protect_salt, Base64Mode::Strict).unwrap_or_default()
    );
    assert_eq!(input.protection.iterations, PROTECT_ITERATIONS);
}

#[test]
fn folder_turned_protected() {
    let mut nb = Notebook::new();
    write_blog(&mut nb);
    let www = TempDir::new("folder-protected");
    let mut t = protected_target(SiteContent::Site);
    t.kind = TargetKind::Folder;
    t.path = format!("{}/strona", www.path());
    t.protect = false;

    let event_loop = EventLoop::new();
    let publisher = Publisher::new(None, event_loop.post(), fixed_clock(2026, 11, 20, 18, 30));
    let creds = PublishCredentials::default();
    let mut manifest = PublishManifest::default();

    let mut site = nb.site(&t);
    let mut r = run_publisher(&event_loop, |done| {
        publisher.publish(&t, &site, &manifest, &creds, false, done);
    });
    assert!(r.ok, "{}", r.error_code);
    manifest = r.manifest;
    assert!(Path::new(&format!("{}/Blog/Pierwszy wpis.html", t.path)).exists());

    t.protect = true;
    site = build_protected(&nb, &t, PASSWORD, FAST_ITERATIONS);
    r = run_publisher(&event_loop, |done| {
        publisher.publish(&t, &site, &manifest, &creds, false, done);
    });
    assert!(r.ok, "{}", r.error_code);
    manifest = r.manifest;
    assert!(!Path::new(&format!("{}/Blog/Pierwszy wpis.html", t.path)).exists());
    assert!(!Path::new(&format!("{}/Blog", t.path)).exists());
    assert!(!Path::new(&format!("{}/assets/kot.png", t.path)).exists());
    assert!(!Path::new(&format!("{}/search-index.js", t.path)).exists());

    let lock = fs::read(format!("{}/index.html", t.path)).expect("read lock index.html");
    assert!(!contains_bytes(&lock, "Pierwszy wpis".as_bytes()));
    assert!(
        open_page(&lock, PASSWORD)
            .expect("open lock")
            .contains("Pierwszy wpis")
    );

    site = build_protected(&nb, &t, PASSWORD, FAST_ITERATIONS);
    r = run_publisher(&event_loop, |done| {
        publisher.publish(&t, &site, &manifest, &creds, false, done);
    });
    assert!(r.ok);
    assert_eq!(r.uploaded + r.updated + r.deleted, 0);
    assert_eq!(r.unchanged, site.files.len());
}
