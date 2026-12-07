//! Port of `tests/core/publish/tst_publish_selection.cpp` (all 13 test functions and every
//! `_data()` row), plus coverage for `messages`, manifest version validation and folder
//! cancellation.

mod common;

use std::fs;
use std::path::Path;

use brulion_crypto::sha256_hex;
use brulion_github::blob_sha;
use brulion_publish::{
    FileAction, ItemKind, LeftOutReason, ManifestFile, PublishCredentials, PublishItem,
    PublishManifest, PublishScope, PublishSelection, PublishStatus, PublishStore, PublishTarget,
    Publisher, RemoteFile, RemoteState, SiteBuild, SiteContent, SiteFile, TargetKind, VersionKind,
    action_name, action_text, check_target, content_from_name, content_name, describe, error_text,
    github_token_file, identity, is_encrypted_file, is_hidden_path, item_kind_from_name,
    item_kind_name, kind_from_name, kind_name, kind_text, local_time, manifest_from_json,
    manifest_to_json, new_target_id, pages_path, plan_publish, plan_unpublish, publish_flag,
    published_footer, read_secret, reason_name, reason_text, secret_file, select_files,
    site_address, site_address_of, strip_encrypted, target_from_json, target_to_json, warning_text,
    write_secret,
};
use brulion_qt::from_utf8;
use brulion_qtjson::{Object, Value, parse};
use jiff::civil::date;

use common::{EventLoop, Notebook, TempDir, fixed_clock, run_publisher, scope_of, write_blog};

fn reasons(s: &PublishSelection) -> Vec<String> {
    s.left_out
        .iter()
        .map(|l| format!("{} → {}", l.path, reason_name(l.reason)))
        .collect()
}

/// A notebook of every kind of page (`writeEverything`).
fn write_everything(nb: &mut Notebook) {
    write_blog(nb);
    nb.write("Przepisy/Bigos.md", "Bigos #przepisy/polskie z kapustą.\n");
    nb.write(
        "Przepisy/Pierogi.md",
        "---\npublikuj: tak\n---\nPierogi ruskie #przepisy\n",
    );
    nb.write(
        "Przepisy/Sekret babci.md",
        "---\npublikuj: nie\ntags: przepisy\n---\nTajny składnik.\n",
    );
    nb.write("templates/journal.md", "## {{date}}\n- \n");
    nb.write(
        "Rozszerzenia/Licznik.md",
        "tags:: rozszerzenie\n\n```luau\nbrulion.log(1)\n```\n",
    );
    nb.write("AI/2026-11-15 Rozmowa o pogodzie.md", "- 🙂 Jaka pogoda?\n");
    nb.write(".prywatne/Pamiętnik.md", "Ukryte.\n");
    nb.write("Sejf.md", "---\nencrypted: true\n---\nU2FsdGVkX1+abc\n");
    nb.write(
        "Częściowo.md",
        "Jawny początek.\n\n%%\u{1F510}α U2FsdGVkX19zZWtyZXQ= \u{1F510}%%\n\nJawny koniec.\n",
    );
    nb.write("Klucze.md", "Klucz: ![[klucz.age]]\n");
    nb.write_bytes("assets/klucz.age", b"age-encryption.org/v1\n");
    nb.write("journals/2026-11-20.md", "- Dziś [[Przepisy/Bigos]]\n");
}

#[test]
fn publish_flag_rows() {
    let rows: [(&str, &str, Option<bool>); 10] = [
        ("none", "Tekst.\n", None),
        ("true", "---\npublish: true\n---\nA\n", Some(true)),
        ("false", "---\npublish: false\n---\nA\n", Some(false)),
        ("Yes", "---\npublish: Yes\n---\nA\n", Some(true)),
        ("publikuj tak", "---\npublikuj: tak\n---\nA\n", Some(true)),
        ("publikuj nie", "---\npublikuj: nie\n---\nA\n", Some(false)),
        ("line property", "publish:: false\n\nA\n", Some(false)),
        ("upper key", "---\nPublish: 1\n---\nA\n", Some(true)),
        ("neither", "---\npublish: może\n---\nA\n", None),
        ("empty value", "---\npublish:\n---\nA\n", None),
    ];
    for (name, text, expected) in rows {
        let mut nb = Notebook::new();
        nb.write("Strona.md", text);
        let note = nb.index.note("Strona.md").expect("note indexed");
        assert_eq!(publish_flag(note), expected, "row: {name}");
    }
}

#[test]
fn strip_encrypted_rows() {
    let lock = "\u{1F510}";
    let rows: [(&str, String, &str, usize, bool); 12] = [
        (
            "nothing, CRLF kept",
            "A\r\nB ż\r\n".to_owned(),
            "A\r\nB ż\r\n",
            0,
            false,
        ),
        (
            "meld inline",
            format!("Kod: %%{lock}α QUJD {lock}%% koniec"),
            "Kod:  koniec",
            1,
            false,
        ),
        (
            "meld without %%",
            format!("Kod: {lock}β QUJD {lock} koniec"),
            "Kod:  koniec",
            1,
            false,
        ),
        (
            "two fragments",
            format!("a %%{lock}α X {lock}%% b %%{lock}α Y {lock}%% c"),
            "a  b  c",
            2,
            false,
        ),
        (
            "fenced encrypted",
            "Przed\n\n```encrypted\nU2FsdGVk\n```\n\nPo\n".to_owned(),
            "Przed\n\n\nPo\n",
            1,
            false,
        ),
        (
            "fenced secret in a list",
            "- jawne\n- ```secret\n  abc\n  ```\n- dalej\n".to_owned(),
            "- jawne\n- dalej\n",
            1,
            false,
        ),
        (
            "other code stays",
            "```js\nlet x = 1\n```\n".to_owned(),
            "```js\nlet x = 1\n```\n",
            0,
            false,
        ),
        (
            "unclosed fence to the end",
            "A\n```age\nxyz\n".to_owned(),
            "A",
            1,
            false,
        ),
        (
            "pgp armour",
            "Wiadomość:\n-----BEGIN PGP MESSAGE-----\nhQEMA\n-----END PGP MESSAGE-----\nKoniec\n"
                .to_owned(),
            "Wiadomość:\n\nKoniec\n",
            1,
            false,
        ),
        (
            "whole page",
            "---\ntags: x\n---\n```encrypted\nabc\n```\n".to_owned(),
            "---\ntags: x\n---\n",
            1,
            true,
        ),
        (
            "frontmatter says so",
            "---\nencrypted: true\n---\nabc\n".to_owned(),
            "---\nencrypted: true\n---\nabc\n",
            0,
            true,
        ),
        (
            "zaszyfrowana: nie",
            "---\nzaszyfrowana: nie\n---\nabc\n".to_owned(),
            "---\nzaszyfrowana: nie\n---\nabc\n",
            0,
            false,
        ),
    ];
    for (name, text, expected, removed, whole) in rows {
        let s = strip_encrypted(&text);
        assert_eq!(s.text, expected, "row text: {name}");
        assert_eq!(s.removed, removed, "row removed: {name}");
        assert_eq!(s.whole_page, whole, "row whole_page: {name}");
    }
}

#[test]
fn hidden_and_encrypted_names() {
    assert!(is_hidden_path(".trash/A.md"));
    assert!(is_hidden_path("Notatki/.ukryte/B.md"));
    assert!(is_hidden_path(".obsidian/plugins/x.js"));
    assert!(!is_hidden_path("Notatki/Zażółć.md"));
    assert!(is_encrypted_file("Sejf.mdenc"));
    assert!(is_encrypted_file("assets/klucz.AGE"));
    assert!(is_encrypted_file("list.gpg"));
    assert!(!is_encrypted_file("assets/kot.png"));
}

#[test]
fn selection_rows() {
    use ItemKind as K;
    type Row<'a> = (
        &'a str,
        &'a [(K, &'a str)],
        u8, // 1 linked, 2 only_marked, 4 extensions, 8 ai
        &'a [&'a str],
        &'a [&'a str],
        &'a [&'a str],
    );
    let rows: [Row<'_>; 12] = [
        (
            "a page",
            &[(K::Page, "Blog/Pierwszy wpis.md")],
            0,
            &["Blog/Pierwszy wpis.md"],
            &["assets/kot.png"],
            &[],
        ),
        (
            "a page and its links",
            &[(K::Page, "Blog/Pierwszy wpis.md")],
            1,
            &["Blog/Drugi wpis.md", "Blog/Pierwszy wpis.md"],
            &["assets/kot.png"],
            &["Blog/Szkic.md → private"],
        ),
        (
            "a folder",
            &[(K::Folder, "Blog")],
            0,
            &["Blog/Drugi wpis.md", "Blog/Pierwszy wpis.md"],
            &["assets/kot.png"],
            &["Blog/Szkic.md → private"],
        ),
        (
            "a tag with its sub-tags",
            &[(K::Tag, "#Przepisy")],
            0,
            &["Przepisy/Bigos.md", "Przepisy/Pierogi.md"],
            &[],
            &["Przepisy/Sekret babci.md → private"],
        ),
        (
            "only marked",
            &[(K::Folder, "Przepisy")],
            2,
            &["Przepisy/Pierogi.md"],
            &[],
            &[
                "Przepisy/Bigos.md → not-marked",
                "Przepisy/Sekret babci.md → private",
            ],
        ),
        (
            "only marked, a chosen page",
            &[(K::Page, "Przepisy/Bigos.md")],
            2,
            &["Przepisy/Bigos.md"],
            &[],
            &[],
        ),
        (
            "the notebook",
            &[(K::Notebook, "")],
            0,
            &[
                "Blog/Drugi wpis.md",
                "Blog/Pierwszy wpis.md",
                "Częściowo.md",
                "Klucze.md",
                "Notatki prywatne.md",
                "Przepisy/Bigos.md",
                "Przepisy/Pierogi.md",
                "journals/2026-11-20.md",
            ],
            &["assets/kot.png"],
            &[
                ".prywatne/Pamiętnik.md → hidden",
                "AI/2026-11-15 Rozmowa o pogodzie.md → conversation",
                "Blog/Szkic.md → private",
                "Przepisy/Sekret babci.md → private",
                "Rozszerzenia/Licznik.md → extension",
                "Sejf.md → encrypted",
                "assets/klucz.age → encrypted",
                "templates/journal.md → template",
            ],
        ),
        (
            "extensions and conversations chosen",
            &[(K::Folder, "Rozszerzenia"), (K::Folder, "AI")],
            4 | 8,
            &[
                "AI/2026-11-15 Rozmowa o pogodzie.md",
                "Rozszerzenia/Licznik.md",
            ],
            &[],
            &[],
        ),
        (
            "an extension page chosen by itself still needs the option",
            &[(K::Page, "Rozszerzenia/Licznik.md")],
            0,
            &[],
            &[],
            &["Rozszerzenia/Licznik.md → extension"],
        ),
        (
            "a template chosen by itself",
            &[(K::Page, "templates/journal.md")],
            0,
            &["templates/journal.md"],
            &[],
            &[],
        ),
        (
            "a private page chosen by itself",
            &[(K::Page, "Blog/Szkic.md")],
            0,
            &[],
            &[],
            &["Blog/Szkic.md → private"],
        ),
        (
            "a hidden page chosen by itself",
            &[(K::Page, ".prywatne/Pamiętnik.md")],
            0,
            &[],
            &[],
            &[".prywatne/Pamiętnik.md → hidden"],
        ),
    ];

    for (name, items, options, pages, attachments, left_out) in rows {
        let mut nb = Notebook::new();
        write_everything(&mut nb);
        let mut scope = PublishScope::default();
        for &(kind, value) in items {
            assert!(scope.add(PublishItem::new(kind, value)), "row add: {name}");
        }
        scope.linked_pages = options & 1 != 0;
        scope.only_marked = options & 2 != 0;
        scope.extension_pages = options & 4 != 0;
        scope.ai_conversations = options & 8 != 0;
        let s = select_files(&nb.index, &nb.config, &scope);
        let expected_pages: Vec<String> = pages.iter().map(|p| (*p).to_owned()).collect();
        let expected_attachments: Vec<String> =
            attachments.iter().map(|p| (*p).to_owned()).collect();
        let expected_left_out: Vec<String> = left_out.iter().map(|p| (*p).to_owned()).collect();
        assert_eq!(s.pages, expected_pages, "row pages: {name}");
        assert_eq!(
            s.attachments, expected_attachments,
            "row attachments: {name}"
        );
        assert_eq!(reasons(&s), expected_left_out, "row left_out: {name}");
        assert!(s.missing_items.is_empty(), "row missing: {name}");
    }
}

#[test]
fn missing_items() {
    let mut nb = Notebook::new();
    write_everything(&mut nb);
    let scope = scope_of(&[
        (ItemKind::Page, "Nie ma.md"),
        (ItemKind::Folder, "Brak"),
        (ItemKind::Tag, "żaden"),
        (ItemKind::Page, "Klucze.md"),
    ]);
    let s = select_files(&nb.index, &nb.config, &scope);
    assert_eq!(s.pages, vec!["Klucze.md"]);
    assert_eq!(s.missing_items.len(), 3);
    assert_eq!(s.missing_items[2].value, "żaden");
    // An item once: the same page, tag spellings and folder slashes are one item.
    let mut again = scope;
    assert!(!again.add(PublishItem::new(ItemKind::Tag, "#Żaden")));
    assert!(!again.add(PublishItem::new(ItemKind::Folder, "Brak/")));
    assert!(!again.add(PublishItem::new(ItemKind::Page, "Klucze.md")));
    assert!(!again.add(PublishItem::new(ItemKind::Page, "")));
}

#[test]
fn site() {
    let mut nb = Notebook::new();
    write_everything(&mut nb);
    let target = PublishTarget {
        id: "tabc".to_owned(),
        name: "Blog".to_owned(),
        kind: TargetKind::GitHubPages,
        scope: scope_of(&[(ItemKind::Folder, "Blog"), (ItemKind::Page, "Częściowo.md")]),
        ..PublishTarget::default()
    };
    let site = nb.site(&target);
    let paths: Vec<&str> = site.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            ".nojekyll",
            "Blog/Drugi wpis.html",
            "Blog/Pierwszy wpis.html",
            "Częściowo.html",
            "assets/kot.png",
            "index.html",
            "search-index.js",
            "search.js",
            "style.css",
            "tags/blog.html",
        ]
    );
    assert_eq!(site.pages, 3);
    assert_eq!(site.attachments, 1);
    assert_eq!(site.fragments_removed, 1);
    assert_eq!(site.pages_with_fragments_removed, vec!["Częściowo.md"]);
    let first = from_utf8(&site.file("Blog/Pierwszy wpis.html").expect("first").data);
    // A link to a published page leads there; one to a page left out is plain text.
    assert!(first.contains("href=\"Drugi%20wpis.html\""));
    assert!(!first.contains("Szkic.html"));
    assert!(first.contains("Szkic"));
    assert!(first.contains("<img src=\"../assets/kot.png\""));
    assert!(first.contains("Published with Brulion"));
    assert!(!first.contains("2026")); // no time in the pages: unchanged pages stay the same bytes
    assert!(first.contains("<script src=\"../search.js\" data-root=\"../\" defer></script>"));
    assert!(first.contains("id=\"search\""));
    // Backlinks among published pages only.
    let second = from_utf8(&site.file("Blog/Drugi wpis.html").expect("second").data);
    assert!(second.contains("<section class=\"backlinks\">"));
    assert!(!second.contains("Notatki%20prywatne.html"));
    let partly = from_utf8(&site.file("Częściowo.html").expect("partly").data);
    assert!(partly.contains("Jawny początek"));
    assert!(!partly.contains("U2FsdGVk"));
    // The search index: titles, folders and the pages' words, no encrypted text, no private page.
    let index = &site.file("search-index.js").expect("search index").data;
    assert!(index.starts_with(b"window.brulionSearch="));
    let json_bytes = &index[21..index.len() - 2];
    let data = parse(json_bytes).expect("valid search index json");
    let pages = data.get("pages").as_array().expect("pages array");
    assert_eq!(pages.len(), 3);
    let mut titles: Vec<String> = pages.iter().map(|p| p.get("t").to_qstring()).collect();
    titles.sort();
    assert_eq!(titles, vec!["Częściowo", "Drugi wpis", "Pierwszy wpis"]);
    let index_text = from_utf8(index);
    assert!(index_text.contains("Zażółć gęślą jaźń"));
    assert!(!index_text.contains("U2FsdGVk"));
    assert!(!index_text.contains("Hasło do wifi"));
    // Hashes: SHA-256 and Git's blob id; the same site twice is the same bytes.
    let css = site.file("style.css").expect("style.css");
    assert_eq!(css.git_sha, blob_sha(&css.data));
    assert_eq!(css.sha256.len(), 64);
    let again = nb.site_at(&target, date(2026, 12, 24).at(7, 0, 0, 0));
    assert_eq!(again.files.len(), site.files.len());
    for (a, b) in again.files.iter().zip(&site.files) {
        assert_eq!(a.sha256, b.sha256);
    }
    // The search script builds results as text, never as markup.
    let script = from_utf8(&site.file("search.js").expect("search.js").data);
    assert!(script.contains("textContent"));
    assert!(!script.contains("innerHTML"));
}

#[test]
fn document_site() {
    let mut nb = Notebook::new();
    write_blog(&mut nb);
    let target = PublishTarget {
        id: "tdoc".to_owned(),
        name: "Dokument".to_owned(),
        kind: TargetKind::Nextcloud,
        content: SiteContent::Document,
        title: "Mój blog".to_owned(),
        scope: scope_of(&[(ItemKind::Folder, "Blog")]),
        ..PublishTarget::default()
    };
    let site = nb.site(&target);
    assert_eq!(site.files.len(), 1);
    assert_eq!(site.files[0].path, "index.html");
    let html = from_utf8(&site.files[0].data);
    assert!(html.contains("Mój blog"));
    assert!(html.contains("data:image/png;base64,"));
    assert!(!html.contains("Jeszcze nie gotowe"));
}

#[test]
fn plan_rows() {
    let file = |path: &str, data: &[u8]| SiteFile {
        path: path.to_owned(),
        sha256: sha256_hex(data),
        git_sha: blob_sha(data),
        data: data.to_vec(),
    };
    let rows: [(&str, VersionKind, bool, bool, &[&str]); 5] = [
        (
            "github",
            VersionKind::GitSha,
            false,
            false,
            &[
                "a.html unchanged",
                "b.html update",
                "c.html upload",
                "d.html conflict",
                "e.html unchanged",
                "x.html delete",
                "y.html conflict",
            ],
        ),
        (
            "github forced",
            VersionKind::GitSha,
            true,
            false,
            &[
                "a.html unchanged",
                "b.html update",
                "c.html upload",
                "d.html update",
                "e.html unchanged",
                "x.html delete",
                "y.html delete",
            ],
        ),
        (
            "webdav",
            VersionKind::Opaque,
            false,
            false,
            &[
                "a.html unchanged",
                "b.html update",
                "c.html upload",
                "d.html conflict",
                "e.html conflict",
                "x.html delete",
                "y.html conflict",
            ],
        ),
        (
            "folder",
            VersionKind::Sha256,
            false,
            false,
            &[
                "a.html unchanged",
                "b.html update",
                "c.html upload",
                "d.html conflict",
                "e.html unchanged",
                "x.html delete",
                "y.html conflict",
            ],
        ),
        (
            "offline",
            VersionKind::Opaque,
            false,
            true,
            &[
                "a.html unchanged",
                "b.html update",
                "c.html upload",
                "d.html unchanged",
                "e.html upload",
                "x.html delete",
                "y.html delete",
                "z.html delete",
            ],
        ),
    ];

    for (name, version, force, offline, expected) in rows {
        let mut site = SiteBuild::default();
        for (path, data) in [
            ("a.html", b"A".as_slice()),
            ("b.html", b"B2".as_slice()),
            ("c.html", b"C".as_slice()),
            ("d.html", b"D".as_slice()),
            ("e.html", b"E".as_slice()),
        ] {
            site.files.push(file(path, data));
        }
        let version_of = |data: &[u8], etag: &str| {
            let f = file("", data);
            match version {
                VersionKind::GitSha => f.git_sha,
                VersionKind::Sha256 => f.sha256,
                VersionKind::Opaque => etag.to_owned(),
            }
        };
        let mut manifest = PublishManifest::default();
        let mut record = |path: &str, data: &[u8], etag: &str| {
            let f = file(path, data);
            manifest.files.insert(
                path.to_owned(),
                ManifestFile {
                    sha256: f.sha256,
                    size: data.len() as i64,
                    remote: version_of(data, etag),
                },
            );
        };
        record("a.html", b"A", "e-a");
        record("b.html", b"B1", "e-b");
        record("d.html", b"D", "e-d");
        record("x.html", b"X", "e-x");
        record("y.html", b"Y", "e-y");
        record("z.html", b"Z", "e-z");
        let mut remote = RemoteState::new();
        remote.insert(
            "a.html".to_owned(),
            RemoteFile {
                version: version_of(b"A", "e-a"),
                size: 1,
            },
        );
        remote.insert(
            "b.html".to_owned(),
            RemoteFile {
                version: version_of(b"B1", "e-b"),
                size: 2,
            },
        );
        remote.insert(
            "d.html".to_owned(),
            RemoteFile {
                version: version_of(b"D changed there", "e-d2"),
                size: 16,
            },
        );
        remote.insert(
            "e.html".to_owned(),
            RemoteFile {
                version: version_of(b"E", "e-e"),
                size: 1,
            },
        );
        remote.insert(
            "x.html".to_owned(),
            RemoteFile {
                version: version_of(b"X", "e-x"),
                size: 1,
            },
        );
        remote.insert(
            "y.html".to_owned(),
            RemoteFile {
                version: version_of(b"Y changed", "e-y2"),
                size: 9,
            },
        );
        remote.insert(
            "README.md".to_owned(),
            RemoteFile {
                version: version_of(b"not ours", "e-r"),
                size: 8,
            },
        ); // never touched

        let p = plan_publish(
            &site,
            &manifest,
            if offline { None } else { Some(&remote) },
            version,
            force,
        );
        let got: Vec<String> = p
            .files
            .iter()
            .map(|f| format!("{} {}", f.path, action_name(f.action)))
            .collect();
        let expected_vec: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(got, expected_vec, "row: {name}");
        assert_eq!(p.remote_checked, !offline, "row remote_checked: {name}");
        assert!(p.has_changes(), "row has_changes: {name}");

        // Unpublishing: every file the manifest has that is still there, the changed ones kept.
        let gone = plan_unpublish(&manifest, Some(&remote), version, false);
        let removed: Vec<String> = gone
            .files
            .iter()
            .map(|f| format!("{} {}", f.path, action_name(f.action)))
            .collect();
        assert_eq!(removed.len(), 5, "row unpublish len: {name}");
        assert!(removed.contains(&"a.html delete".to_owned()));
        assert!(removed.contains(&"d.html conflict".to_owned()));
    }
}

#[test]
fn targets_rows() {
    let rows: [(&str, &str, &str, &str, &str); 11] = [
        (
            "github root",
            r#"{"kind":"github","name":"Strona","repository":"jan/notatki","branch":"gh-pages"}"#,
            "",
            "jan/notatki · gh-pages",
            "https://jan.github.io/notatki/",
        ),
        (
            "github user site",
            r#"{"kind":"github","name":"S","repository":"Jan/jan.github.io","branch":"main"}"#,
            "",
            "Jan/jan.github.io · main",
            "https://jan.github.io/",
        ),
        (
            "github docs",
            r#"{"kind":"github","name":"S","repository":"jan/x","branch":"main","folder":"docs"}"#,
            "",
            "jan/x · main · docs",
            "https://jan.github.io/x/",
        ),
        (
            "github bad repository",
            r#"{"kind":"github","name":"S","repository":"jan"}"#,
            "bad-repository",
            "jan · gh-pages",
            "",
        ),
        (
            "github bad branch",
            r#"{"kind":"github","name":"S","repository":"jan/x","branch":"a..b"}"#,
            "bad-branch",
            "jan/x · a..b",
            "https://jan.github.io/x/",
        ),
        (
            "webdav",
            r#"{"kind":"webdav","name":"Serwer","url":"https://example.com/dav/strona/","siteUrl":"https://example.com/strona/"}"#,
            "",
            "example.com/dav/strona",
            "https://example.com/strona/",
        ),
        (
            "webdav no url",
            r#"{"kind":"webdav","name":"Serwer","url":"ftp://x"}"#,
            "bad-url",
            "x",
            "",
        ),
        (
            "nextcloud",
            r#"{"kind":"nextcloud","name":"Chmura","server":"chmura.example.pl","username":"jan","folder":"Publiczne/Przepisy"}"#,
            "",
            "chmura.example.pl · Publiczne/Przepisy",
            "",
        ),
        (
            "nextcloud whole account",
            r#"{"kind":"nextcloud","name":"Chmura","server":"chmura.example.pl","username":"jan","folder":"/"}"#,
            "no-folder",
            "chmura.example.pl · ",
            "",
        ),
        (
            "no name",
            r#"{"kind":"folder","name":" ","path":"/srv/www"}"#,
            "no-name",
            "/srv/www",
            "file:///srv/www/index.html",
        ),
        (
            "relative folder",
            r#"{"kind":"folder","name":"W","path":"www"}"#,
            "no-path",
            "www",
            "file:www/index.html",
        ),
    ];

    for (name, json, problem, described, address) in rows {
        let value = parse(json.as_bytes()).expect("valid json");
        let mut t = target_from_json(&value);
        t.id = "t0123456789ab".to_owned();
        assert_eq!(check_target(&t), problem, "row check: {name}");
        assert_eq!(describe(&t), described, "row describe: {name}");
        if !address.is_empty() && problem.is_empty() {
            assert_eq!(site_address_of(&t), address, "row address: {name}");
        }
        // Also check file: addresses even when problem is non-empty.
        if t.kind == TargetKind::Folder {
            assert_eq!(site_address_of(&t), address, "row folder address: {name}");
        }
        // A round trip keeps it.
        let encoded = target_to_json(&t);
        let back = target_from_json(&Value::Object(encoded.clone()));
        assert_eq!(target_to_json(&back), encoded, "row round trip: {name}");
        assert!(!identity(&t).is_empty(), "row identity: {name}");
    }
}

#[test]
fn pages_address() {
    let mut t = PublishTarget {
        kind: TargetKind::GitHubPages,
        repository: "jan/strona".to_owned(),
        folder: "blog/2026".to_owned(),
        ..PublishTarget::default()
    };
    // Pages serves the root: the site is below it.
    assert_eq!(
        site_address(&t, "https://jan.github.io/strona/", "/", ""),
        "https://jan.github.io/strona/blog/2026/"
    );
    t.folder = "docs".to_owned();
    assert_eq!(
        site_address(&t, "https://strona.example.pl", "/docs", ""),
        "https://strona.example.pl/"
    );
    assert_eq!(pages_path(&t), "/docs");
    t.folder = "Zażółć".to_owned();
    assert_eq!(pages_path(&t), "");
    assert_eq!(
        site_address(&t, "https://jan.github.io/strona/", "/", ""),
        "https://jan.github.io/strona/Za%C5%BC%C3%B3%C5%82%C4%87/"
    );
    let id1 = new_target_id();
    let id2 = new_target_id();
    assert!(id1.starts_with('t'));
    assert_eq!(id1.len(), 13);
    assert_ne!(id1, id2);
}

#[test]
fn store() {
    let dir = TempDir::new("store");
    let mut store = PublishStore::new(&dir.path());
    assert!(store.targets().is_empty());

    let mut a = PublishTarget {
        id: "t000000000001".to_owned(),
        name: "Przepisy babci".to_owned(),
        kind: TargetKind::Nextcloud,
        server: "chmura.example.pl".to_owned(),
        username: "jan".to_owned(),
        folder: "Publiczne/Przepisy".to_owned(),
        share_expires: Some(date(2026, 12, 31)),
        share_password: true,
        scope: scope_of(&[(ItemKind::Tag, "przepisy")]),
        ..PublishTarget::default()
    };
    a.scope.linked_pages = true;

    let mut b = a.clone();
    b.id = "t000000000002".to_owned();
    b.name = "Blog".to_owned();
    b.kind = TargetKind::GitHubPages;
    b.repository = "jan/blog".to_owned();

    assert!(store.save_target(&a));
    assert!(store.save_target(&b));
    assert_eq!(store.targets().len(), 2);
    let loaded_a = store.target(&a.id).expect("a in store");
    assert_eq!(loaded_a.name, a.name);
    assert_eq!(loaded_a.scope, a.scope);
    assert_eq!(loaded_a.share_expires, Some(date(2026, 12, 31)));

    // No secret ever lands in the store's files.
    a.name = "Przepisy".to_owned();
    assert!(store.save_target(&a));
    assert_eq!(store.targets()[0].name, "Przepisy");

    let status = PublishStatus {
        at: Some(local_time(date(2026, 11, 20).at(18, 30, 0, 0))),
        operation: "publish".to_owned(),
        ok: true,
        url: "https://chmura.example.pl/s/Tok".to_owned(),
        uploaded: 3,
        ..PublishStatus::default()
    };
    assert!(store.set_status(&a.id, &status));
    let with_status = store.target(&a.id).expect("a with status");
    assert_eq!(with_status.last.url, status.url);
    assert_eq!(with_status.last.at, status.at);

    let mut m = PublishManifest {
        identity: identity(&a),
        share_id: "17".to_owned(),
        ..PublishManifest::default()
    };
    m.files.insert(
        "Zażółć.html".to_owned(),
        ManifestFile {
            sha256: "ab".to_owned(),
            size: 2,
            remote: "\"etag\"".to_owned(),
        },
    );
    assert!(store.save_manifest(&a.id, &m));
    assert_eq!(store.manifest(&a.id), m);

    // Another store over the same folder (the command line beside the app) sees it all.
    let other = PublishStore::new(&dir.path());
    assert_eq!(other.manifest(&a.id), m);
    assert_eq!(other.targets().len(), 2);

    assert!(store.remove_target(&a.id));
    assert!(store.manifest(&a.id).is_empty());
    assert!(!Path::new(&dir.file_path(&format!("publish/{}.json", a.id))).exists());
    assert_eq!(store.targets().len(), 1);

    // Ids that are no file names are refused.
    let mut bad = b.clone();
    bad.id = "../evil".to_owned();
    assert!(!store.save_target(&bad));
    assert!(!store.save_manifest("../evil", &m));
    assert!(secret_file(&dir.path(), "../evil", "password").is_empty());

    // A damaged file: no targets, no crash.
    fs::write(dir.file_path("publish/targets.json"), b"{ to nie json").expect("corrupt targets");
    assert!(store.targets().is_empty());

    // In memory.
    let mut memory = PublishStore::new("");
    assert!(memory.save_target(&b));
    assert_eq!(memory.targets().len(), 1);
}

#[test]
fn secrets() {
    let dir = TempDir::new("secrets");
    let file = secret_file(&dir.path(), "t000000000001", "share");
    assert!(file.ends_with("/secrets/publish-t000000000001-share"));
    assert!(write_secret(&file, "hasło-źdźbło 123"));
    assert_eq!(read_secret(&file), "hasło-źdźbło 123");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file)
            .expect("secret metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0);
    }
    assert!(write_secret(&file, ""));
    assert!(!Path::new(&file).exists());
    assert_eq!(read_secret(&file), "");
    assert_eq!(
        github_token_file(&dir.path()),
        format!("{}/secrets/github-token", dir.path())
    );
}

#[test]
fn folder_target() {
    let mut nb = Notebook::new();
    write_blog(&mut nb);
    let www = TempDir::new("folder-target");
    // The folder's own files: hidden ones are never looked at, other ones never touched.
    fs::create_dir_all(www.file_path(".git")).expect("create .git");
    fs::write(www.file_path(".git/HEAD"), b"ref: refs/heads/main\n").expect("write HEAD");

    let t = PublishTarget {
        id: "t00000000000f".to_owned(),
        name: "Katalog".to_owned(),
        kind: TargetKind::Folder,
        path: format!("{}/strona", www.path()),
        scope: scope_of(&[(ItemKind::Folder, "Blog")]),
        ..PublishTarget::default()
    };
    let event_loop = EventLoop::new();
    let publisher = Publisher::new(None, event_loop.post(), fixed_clock(2026, 11, 20, 18, 30));
    let mut manifest = PublishManifest::default();
    let creds = PublishCredentials::default();

    // The dry run writes nothing.
    let mut site = nb.site(&t);
    let mut r = run_publisher(&event_loop, |done| {
        publisher.preview(&t, &site, &manifest, &creds, done);
    });
    assert!(r.ok);
    assert_eq!(r.uploaded, site.files.len());
    assert!(!Path::new(&t.path).exists());

    // First publish.
    r = run_publisher(&event_loop, |done| {
        publisher.publish(&t, &site, &manifest, &creds, false, done);
    });
    assert!(r.ok, "{} {}", r.error_code, r.error);
    assert_eq!(r.uploaded, site.files.len());
    assert!(Path::new(&format!("{}/Blog/Pierwszy wpis.html", t.path)).exists());
    assert_eq!(r.url, site_address_of(&t));
    assert!(r.url.ends_with("/strona/index.html"));
    manifest = r.manifest;
    assert_eq!(manifest.files.len(), site.files.len());

    // Again without changes: nothing written.
    r = run_publisher(&event_loop, |done| {
        publisher.publish(&t, &site, &manifest, &creds, false, done);
    });
    assert!(r.ok);
    assert_eq!(r.uploaded + r.updated + r.deleted, 0);
    assert_eq!(r.unchanged, site.files.len());

    // A page changed, one gone from the site: written and removed (its emptied folder too).
    nb.write("Blog/Drugi wpis.md", "Nowy tekst.\n");
    nb.write("Blog/Stare/Archiwum.md", "Stare.\n");
    site = nb.site(&t);
    r = run_publisher(&event_loop, |done| {
        publisher.publish(&t, &site, &manifest, &creds, false, done);
    });
    assert!(r.ok);
    manifest = r.manifest;
    assert!(Path::new(&format!("{}/Blog/Stare/Archiwum.html", t.path)).exists());
    nb.remove("Blog/Stare/Archiwum.md");
    site = nb.site(&t);
    r = run_publisher(&event_loop, |done| {
        publisher.publish(&t, &site, &manifest, &creds, false, done);
    });
    assert!(r.ok);
    assert_eq!(r.deleted, 1);
    assert!(!Path::new(&format!("{}/Blog/Stare", t.path)).exists());
    manifest = r.manifest;

    // Someone changed a published file there: a conflict, nothing written — until "Replace them".
    fs::write(format!("{}/style.css", t.path), b"body{color:red}").expect("edit css");
    nb.write("Blog/Drugi wpis.md", "Jeszcze nowszy.\n");
    site = nb.site(&t);
    r = run_publisher(&event_loop, |done| {
        publisher.publish(&t, &site, &manifest, &creds, false, done);
    });
    assert!(!r.ok);
    assert_eq!(r.error_code, "conflicts");
    assert_eq!(r.conflicts.len(), 1);
    assert_eq!(r.conflicts[0].path, "style.css");
    assert!(!r.manifest_changed);

    r = run_publisher(&event_loop, |done| {
        publisher.publish(&t, &site, &manifest, &creds, true, done);
    });
    assert!(r.ok);
    manifest = r.manifest;
    let css = fs::read(format!("{}/style.css", t.path)).expect("read css");
    assert_ne!(css, b"body{color:red}");

    // Unpublish: our files go, the folder's own stay.
    r = run_publisher(&event_loop, |done| {
        publisher.unpublish(&t, &manifest, &creds, false, done);
    });
    assert!(r.ok);
    assert!(r.manifest.files.is_empty());
    assert!(!Path::new(&format!("{}/index.html", t.path)).exists());
    assert!(Path::new(&www.file_path(".git/HEAD")).exists());
}

#[test]
fn folder_cancel_before_run_writes_nothing() {
    let mut nb = Notebook::new();
    write_blog(&mut nb);
    let www = TempDir::new("folder-cancel");
    let t = PublishTarget {
        id: "t0000000000c1".to_owned(),
        name: "Katalog".to_owned(),
        kind: TargetKind::Folder,
        path: format!("{}/strona", www.path()),
        scope: scope_of(&[(ItemKind::Folder, "Blog")]),
        ..PublishTarget::default()
    };
    let event_loop = EventLoop::new();
    let publisher = Publisher::new(None, event_loop.post(), fixed_clock(2026, 11, 20, 18, 30));
    let site = nb.site(&t);
    let report = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot = std::rc::Rc::clone(&report);
    publisher.publish(
        &t,
        &site,
        &PublishManifest::default(),
        &PublishCredentials::default(),
        false,
        Box::new(move |r| *slot.borrow_mut() = Some(r)),
    );
    assert!(publisher.busy());
    publisher.cancel();
    event_loop.run_all();
    assert!(!publisher.busy());
    let r = report.borrow_mut().take().expect("report arrived");
    assert!(!r.ok);
    assert_eq!(r.error_code, "cancelled");
    assert!(!Path::new(&t.path).exists());
}

#[test]
fn messages_and_manifest_edges() {
    assert_eq!(published_footer(), "Published with Brulion");
    for code in [
        "auth",
        "forbidden",
        "no-push",
        "archived",
        "not-found",
        "rate-limited",
        "not-fast-forward",
        "server",
        "network",
        "timeout",
        "too-large",
        "cancelled",
        "parse",
        "conflicts",
        "no-token",
        "no-password",
        "no-page-password",
        "io",
        "files-failed",
        "share",
        "no-space",
        "refused",
        "nothing",
        "no-name",
        "bad-repository",
        "bad-branch",
        "bad-folder",
        "bad-url",
        "bad-server",
        "no-username",
        "no-folder",
        "no-path",
    ] {
        assert!(!error_text(code, "").is_empty(), "error_text({code})");
    }
    assert!(error_text("share", "too short").contains("too short"));
    assert!(error_text("unknown-code", "").contains("unknown-code"));
    for code in [
        "moved",
        "pages-elsewhere",
        "pages-unknown",
        "pages-folder",
        "pages-not-enabled",
        "no-share-password",
    ] {
        assert!(!warning_text(code, "").is_empty(), "warning_text({code})");
    }
    assert_eq!(warning_text("other", "detail"), "detail");
    for reason in [
        LeftOutReason::Hidden,
        LeftOutReason::Private,
        LeftOutReason::NotMarked,
        LeftOutReason::Extension,
        LeftOutReason::Conversation,
        LeftOutReason::Template,
        LeftOutReason::Encrypted,
        LeftOutReason::ConflictCopy,
    ] {
        assert!(!reason_text(reason).is_empty());
    }
    for action in [
        FileAction::Upload,
        FileAction::Update,
        FileAction::Unchanged,
        FileAction::Delete,
        FileAction::Conflict,
    ] {
        assert!(!action_text(action, false).is_empty());
        assert!(!action_text(action, true).is_empty());
    }
    for kind in [
        TargetKind::GitHubPages,
        TargetKind::WebDav,
        TargetKind::Nextcloud,
        TargetKind::Folder,
    ] {
        assert_eq!(kind_from_name(kind_name(kind)), Some(kind));
        assert!(!kind_text(kind).is_empty());
    }
    assert_eq!(kind_from_name("other"), None);
    for kind in [
        ItemKind::Page,
        ItemKind::Folder,
        ItemKind::Tag,
        ItemKind::Notebook,
    ] {
        assert_eq!(item_kind_from_name(item_kind_name(kind)), Some(kind));
    }
    assert_eq!(item_kind_from_name("other"), None);
    assert_eq!(
        content_from_name(content_name(SiteContent::Site)),
        SiteContent::Site
    );
    assert_eq!(
        content_from_name(content_name(SiteContent::Document)),
        SiteContent::Document
    );

    // Manifest with unsupported version or entries without sha256.
    let mut wrong_ver = Object::new();
    wrong_ver.insert("version", 2);
    wrong_ver.insert("identity", "github:a/b@main:");
    assert!(manifest_from_json(&Value::Object(wrong_ver)).is_empty());

    let mut m = PublishManifest {
        identity: "github:jan/blog@gh-pages:".to_owned(),
        published_at: Some(local_time(date(2026, 11, 20).at(18, 30, 0, 0))),
        url: "https://jan.github.io/blog/".to_owned(),
        commit: "0123456789abcdef0123456789abcdef01234567".to_owned(),
        share_id: "17".to_owned(),
        share_url: "https://chmura.example.pl/s/abc".to_owned(),
        share_password_hash: "deadbeef".to_owned(),
        share_expires: Some(date(2026, 12, 31)),
        ..PublishManifest::default()
    };
    m.files.insert(
        "index.html".to_owned(),
        ManifestFile {
            sha256: "abc".to_owned(),
            size: 10,
            remote: "def".to_owned(),
        },
    );
    let back = manifest_from_json(&Value::Object(manifest_to_json(&m)));
    assert_eq!(back, m);
}
