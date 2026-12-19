//! Property tests (`proptest`) for `brulion-publish`: `strip_encrypted` (no panics, monotone
//! shrinking, plain text preservation, secret removal), `manifest` and `target` JSON round-trips,
//! `plan_publish` / `plan_unpublish` invariants, `protect_site` determinism + round-trip
//! decryption + non-leakage, and `select_files` privacy invariants.

mod common;

use std::collections::BTreeSet;

use brulion_crypto::{Base64Mode, Hash, aesgcm, decode_base64, hmac, pbkdf2, sha256_hex};
use brulion_github::blob_sha;
use brulion_io::FileEntry;
use brulion_publish::{
    FileAction, ItemKind, ManifestFile, PROTECT_FILE_MAGIC, PublishItem, PublishManifest,
    PublishScope, PublishStatus, PublishTarget, RemoteFile, RemoteState, SiteBuild, SiteContent,
    SiteFile, SiteProtection, TargetKind, VersionKind, is_encrypted_file, is_hidden_path,
    local_time, lock_texts, manifest_from_json, manifest_to_json, plan_publish, plan_unpublish,
    protect_site, select_files, strip_encrypted, target_from_json, target_to_json,
};
use brulion_qt::from_utf8;
use brulion_qtjson::{Value, parse};
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use jiff::civil::{Date, date};
use proptest::prelude::*;

use common::Notebook;

fn safe_segment() -> impl Strategy<Value = String> {
    prop::string::string_regex("[A-Za-z0-9_ąęółśżźćń]{1,8}").expect("valid regex")
}

fn site_path() -> impl Strategy<Value = String> {
    prop::collection::vec(safe_segment(), 1..=3)
        .prop_map(|parts| format!("{}.html", parts.join("/")))
}

fn civil_date() -> impl Strategy<Value = Date> {
    (2000i16..=2099, 1i8..=12, 1i8..=28).prop_map(|(y, m, d)| date(y, m, d))
}

fn opt_local_time() -> impl Strategy<Value = Option<brulion_qt::IsoDateTime>> {
    prop::option::of(
        (civil_date(), 0i8..=23, 0i8..=59, 0i8..=59)
            .prop_map(|(d, h, m, s)| local_time(d.at(h, m, s, 0))),
    )
}

fn hex_str(len: usize) -> impl Strategy<Value = String> {
    prop::string::string_regex(&format!("[0-9a-f]{{{len}}}")).expect("valid regex")
}

fn manifest_strategy() -> impl Strategy<Value = PublishManifest> {
    (
        prop::string::string_regex("[a-z0-9:/._@-]{0,40}").expect("valid regex"),
        opt_local_time(),
        prop::string::string_regex("(https://[a-z]+\\.example\\.com/[a-z]*)?")
            .expect("valid regex"),
        prop::string::string_regex("([0-9a-f]{40})?").expect("valid regex"),
        prop::string::string_regex("[0-9]{0,6}").expect("valid regex"),
        prop::string::string_regex("(https://cloud\\.example\\.com/s/[A-Za-z0-9]+)?")
            .expect("valid regex"),
        prop::string::string_regex("([0-9a-f]{64})?").expect("valid regex"),
        prop::option::of(civil_date()),
        prop::collection::btree_map(
            site_path(),
            (
                hex_str(16),
                0i64..=100_000,
                prop::string::string_regex("[A-Za-z0-9_-]{0,12}").expect("valid regex"),
            )
                .prop_map(|(sha256, size, remote)| ManifestFile {
                    sha256,
                    size,
                    remote,
                }),
            0..=6,
        ),
    )
        .prop_map(
            |(
                identity,
                published_at,
                url,
                commit,
                share_id,
                share_url,
                share_password_hash,
                share_expires,
                files,
            )| PublishManifest {
                identity,
                published_at,
                url,
                commit,
                share_id,
                share_url,
                share_password_hash,
                share_expires,
                files,
            },
        )
}

fn target_kind_strategy() -> impl Strategy<Value = TargetKind> {
    prop_oneof![
        Just(TargetKind::GitHubPages),
        Just(TargetKind::WebDav),
        Just(TargetKind::Nextcloud),
        Just(TargetKind::Folder),
    ]
}

fn scope_strategy() -> impl Strategy<Value = PublishScope> {
    let item = prop_oneof![
        safe_segment().prop_map(|s| PublishItem::new(ItemKind::Page, format!("{s}.md"))),
        safe_segment().prop_map(|s| PublishItem::new(ItemKind::Folder, s)),
        safe_segment().prop_map(|s| PublishItem::new(ItemKind::Tag, s)),
        Just(PublishItem::new(ItemKind::Notebook, "")),
    ];
    (
        prop::collection::vec(item, 0..=5),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(items, linked_pages, only_marked, extension_pages, ai_conversations)| {
                let mut scope = PublishScope {
                    linked_pages,
                    only_marked,
                    extension_pages,
                    ai_conversations,
                    ..PublishScope::default()
                };
                for item in items {
                    scope.add(item);
                }
                scope
            },
        )
}

fn target_strategy() -> impl Strategy<Value = PublishTarget> {
    let status = (
        opt_local_time(),
        prop_oneof![Just("publish".to_owned()), Just("unpublish".to_owned())],
        any::<bool>(),
        0i32..=50,
        0i32..=50,
        0i32..=50,
        0i32..=50,
        0i32..=10,
    )
        .prop_map(
            |(at, operation, ok, pages, uploaded, deleted, unchanged, conflicts)| PublishStatus {
                at,
                operation,
                ok,
                url: if ok {
                    "https://example.com/site/".to_owned()
                } else {
                    String::new()
                },
                pages,
                uploaded,
                deleted,
                unchanged,
                conflicts,
                commit: String::new(),
                error_code: if ok {
                    String::new()
                } else {
                    "network".to_owned()
                },
                error: String::new(),
            },
        );
    (
        hex_str(12).prop_map(|h| format!("t{h}")),
        safe_segment(),
        target_kind_strategy(),
        prop_oneof![Just(SiteContent::Site), Just(SiteContent::Document)],
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        prop::option::of(civil_date()),
        scope_strategy(),
        status,
    )
        .prop_map(
            |(
                id,
                name,
                kind,
                content,
                protect,
                share,
                share_password,
                share_expires,
                scope,
                last,
            )| PublishTarget {
                id,
                name,
                kind,
                repository: "jan/notatki".to_owned(),
                branch: "gh-pages".to_owned(),
                folder: "docs".to_owned(),
                url: "https://example.com/dav/site".to_owned(),
                server: "cloud.example.com".to_owned(),
                share,
                share_expires,
                share_password,
                username: "jan".to_owned(),
                path: "/srv/www".to_owned(),
                site_url: String::new(),
                title: "Strona".to_owned(),
                content,
                protect,
                protect_salt: if protect {
                    "MDEyMzQ1Njc4OWFiY2RlZg==".to_owned()
                } else {
                    String::new()
                },
                scope,
                last,
            },
        )
}

fn version_kind_strategy() -> impl Strategy<Value = VersionKind> {
    prop_oneof![
        Just(VersionKind::GitSha),
        Just(VersionKind::Sha256),
        Just(VersionKind::Opaque),
    ]
}

fn extract_sealed_json(html: &str) -> Option<Value> {
    let start_tag = r#"<script type="application/json" id="brulion-sealed">"#;
    let start = html.find(start_tag)? + start_tag.len();
    let end = html[start..].find("</script>")? + start;
    parse(&html.as_bytes()[start..end]).ok()
}

fn open_page_fast(data: &[u8], password: &str) -> Option<String> {
    let html = from_utf8(data);
    let sealed = extract_sealed_json(&html)?;
    let salt = decode_base64(&sealed.get("salt").to_qstring(), Base64Mode::Strict)?;
    let page = decode_base64(&sealed.get("page").to_qstring(), Base64Mode::Strict)?;
    let iv = decode_base64(&sealed.get("iv").to_qstring(), Base64Mode::Strict)?;
    let cipher = decode_base64(&sealed.get("data").to_qstring(), Base64Mode::Strict)?;
    let iterations = u32::try_from(sealed.get("iterations").to_integer()).ok()?;
    let k = pbkdf2(Hash::Sha256, password.as_bytes(), &salt, iterations, 32);
    let key = hmac(Hash::Sha256, k.as_slice(), &page);
    let plain = aesgcm::open(&key, &iv, &[], &cipher)?;
    Some(from_utf8(plain.as_slice()))
}

fn open_file_fast(data: &[u8], k: &[u8]) -> Option<(Value, Vec<u8>)> {
    if !data.starts_with(PROTECT_FILE_MAGIC) || data.len() < 4 + 16 + 12 + 16 {
        return None;
    }
    let key = hmac(Hash::Sha256, k, &data[4..20]);
    let plain = aesgcm::open(&key, &data[20..32], &[], &data[32..])?;
    let bytes = plain.as_slice();
    let nl = bytes.iter().position(|&b| b == b'\n')?;
    let head = parse(&bytes[..nl]).ok()?;
    Some((head, bytes[nl + 1..].to_vec()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn strip_encrypted_never_panics_and_shrinks(
        chunks in prop::collection::vec(
            prop_oneof![
                Just("---\n".to_owned()),
                Just("encrypted: true\n".to_owned()),
                Just("```encrypted\n".to_owned()),
                Just("```js\n".to_owned()),
                Just("```\n".to_owned()),
                Just("~~~secret\n".to_owned()),
                Just("~~~\n".to_owned()),
                Just("%%\u{1F510}α ".to_owned()),
                Just(" \u{1F510}%%".to_owned()),
                Just("-----BEGIN PGP MESSAGE-----\n".to_owned()),
                Just("-----END PGP MESSAGE-----\n".to_owned()),
                prop::string::string_regex("[A-Za-z0-9 ąęółśżźćń\n\r-]{0,16}").expect("valid regex"),
            ],
            0..=12,
        )
    ) {
        let input = chunks.concat();
        let s = strip_encrypted(&input);
        prop_assert!(s.text.len() <= input.len());
        if s.removed == 0 {
            prop_assert_eq!(s.text, input);
        }
    }

    #[test]
    fn strip_encrypted_plain_text_unchanged(
        text in prop::string::string_regex("[A-Za-z0-9 ąęółśżźćń.,!?\r\n]{0,120}")
            .expect("valid regex")
    ) {
        let s = strip_encrypted(&text);
        prop_assert_eq!(s.text, text);
        prop_assert_eq!(s.removed, 0);
        prop_assert!(!s.whole_page);
    }

    #[test]
    fn strip_encrypted_removes_secrets_and_preserves_plain(
        prefix in prop::string::string_regex("[A-Za-ząęółśżźćń]{3,16}").expect("valid regex"),
        secret in prop::string::string_regex("SECRET[0-9]{4,10}").expect("valid regex"),
        suffix in prop::string::string_regex("[A-Za-ząęółśżźćń]{3,16}").expect("valid regex"),
        use_armour in any::<bool>(),
    ) {
        let doc = if use_armour {
            format!(
                "{prefix}\n-----BEGIN PGP MESSAGE-----\n{secret}\n-----END PGP MESSAGE-----\n{suffix}\n"
            )
        } else {
            format!("{prefix}\n\n```encrypted\n{secret}\n```\n\n{suffix}\n")
        };
        let s = strip_encrypted(&doc);
        prop_assert!(s.removed >= 1);
        prop_assert!(!s.text.contains(&secret));
        prop_assert!(s.text.contains(&prefix));
        prop_assert!(s.text.contains(&suffix));
        let again = strip_encrypted(&s.text);
        prop_assert_eq!(again.text, s.text);
        prop_assert_eq!(again.removed, 0);
    }

    #[test]
    fn manifest_json_round_trip(m in manifest_strategy()) {
        let encoded = Value::Object(manifest_to_json(&m));
        let back = manifest_from_json(&encoded);
        prop_assert_eq!(back, m);
    }

    #[test]
    fn target_json_round_trip(t in target_strategy()) {
        let encoded = target_to_json(&t);
        let back = target_from_json(&Value::Object(encoded.clone()));
        prop_assert_eq!(target_to_json(&back), encoded);
    }

    #[test]
    fn plan_invariants(
        site_entries in prop::collection::btree_map(
            site_path(),
            prop::collection::vec(any::<u8>(), 0..=32),
            0..=8,
        ),
        manifest_entries in prop::collection::btree_map(
            site_path(),
            (
                prop::collection::vec(any::<u8>(), 0..=32),
                prop::string::string_regex("[a-z0-9]{1,8}").expect("valid regex"),
            ),
            0..=8,
        ),
        remote_entries in prop::collection::btree_map(
            site_path(),
            (
                prop::collection::vec(any::<u8>(), 0..=32),
                prop::string::string_regex("[a-z0-9]{1,8}").expect("valid regex"),
            ),
            0..=8,
        ),
        version in version_kind_strategy(),
        force in any::<bool>(),
        online in any::<bool>(),
    ) {
        let mut site = SiteBuild::default();
        for (path, data) in &site_entries {
            site.files.push(SiteFile {
                path: path.clone(),
                sha256: sha256_hex(data),
                git_sha: blob_sha(data),
                data: data.clone(),
            });
        }
        let ver = |data: &[u8], tag: &str| match version {
            VersionKind::GitSha => blob_sha(data),
            VersionKind::Sha256 => sha256_hex(data),
            VersionKind::Opaque => tag.to_owned(),
        };
        let mut manifest = PublishManifest::default();
        for (path, (data, tag)) in &manifest_entries {
            manifest.files.insert(
                path.clone(),
                ManifestFile {
                    sha256: sha256_hex(data),
                    size: data.len() as i64,
                    remote: ver(data, tag),
                },
            );
        }
        let mut remote = RemoteState::new();
        for (path, (data, tag)) in &remote_entries {
            remote.insert(
                path.clone(),
                RemoteFile {
                    version: ver(data, tag),
                    size: data.len() as i64,
                },
            );
        }

        let plan = plan_publish(
            &site,
            &manifest,
            if online { Some(&remote) } else { None },
            version,
            force,
        );
        prop_assert_eq!(plan.remote_checked, online);

        // Strictly sorted in UTF-16 order without duplicates.
        for pair in plan.files.windows(2) {
            prop_assert_eq!(utf16_cmp(&pair[0].path, &pair[1].path), std::cmp::Ordering::Less);
        }

        // Counts partition plan.files.
        let total = plan.count(FileAction::Upload)
            + plan.count(FileAction::Update)
            + plan.count(FileAction::Unchanged)
            + plan.count(FileAction::Delete)
            + plan.count(FileAction::Conflict);
        prop_assert_eq!(total, plan.files.len());
        prop_assert_eq!(
            plan.has_changes(),
            plan.count(FileAction::Upload)
                + plan.count(FileAction::Update)
                + plan.count(FileAction::Delete)
                > 0
        );

        // Every site file appears exactly once.
        let planned_paths: BTreeSet<&str> = plan.files.iter().map(|f| f.path.as_str()).collect();
        for path in site_entries.keys() {
            prop_assert!(planned_paths.contains(path.as_str()));
        }

        // Force or offline never leaves conflicts.
        if force || !online {
            prop_assert_eq!(plan.count(FileAction::Conflict), 0);
        }

        // Unpublish invariants.
        let gone = plan_unpublish(&manifest, Some(&remote), version, force);
        prop_assert_eq!(gone.count(FileAction::Upload), 0);
        prop_assert_eq!(gone.count(FileAction::Update), 0);
        prop_assert_eq!(gone.count(FileAction::Unchanged), 0);
        if force {
            prop_assert_eq!(gone.count(FileAction::Conflict), 0);
        }
        for f in &gone.files {
            prop_assert!(manifest.files.contains_key(&f.path));
            prop_assert!(remote.contains_key(&f.path));
        }
    }

    #[test]
    fn protect_site_round_trip_and_non_leakage(
        password in prop::string::string_regex("[A-Za-z0-9ąęółśżźćń]{4,16}").expect("valid regex"),
        salt in prop::collection::vec(any::<u8>(), 16..=16),
        secret_word in prop::string::string_regex("TAJNE_[0-9]{6}").expect("valid regex"),
        blob in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let entries = [
            FileEntry::new(
                "index.html",
                format!(
                    "<!DOCTYPE html><html><body><a href=\"Sub/Note.html\">{secret_word}</a></body></html>"
                )
                .into_bytes(),
            ),
            FileEntry::new(
                "Sub/Note.html",
                format!(
                    "<!DOCTYPE html><html><body><img src=\"../assets/pic.png\"><p>{secret_word}</p></body></html>"
                )
                .into_bytes(),
            ),
            FileEntry::new("assets/pic.png", blob.clone()),
            FileEntry::new("style.css", b"body{}".to_vec()),
        ];
        let protection = SiteProtection {
            password: password.clone(),
            salt: salt.clone(),
            iterations: 1,
            random: None,
        };
        let texts = lock_texts();
        let a = protect_site(&entries, &protection, &texts);
        let b = protect_site(&entries, &protection, &texts);
        prop_assert!(a.error_code.is_empty());
        prop_assert_eq!(&a.files, &b.files);

        // No secret text or original path leaks into any file.
        let k = pbkdf2(Hash::Sha256, password.as_bytes(), &salt, 1, 32);
        let mut saw_blob = false;
        let wrong_pw = format!("{password}!");
        for f in &a.files {
            prop_assert!(
                !f.data
                    .windows(secret_word.len())
                    .any(|w| w == secret_word.as_bytes())
            );
            prop_assert!(!f.path.contains("Note"));
            prop_assert!(!f.path.contains("pic.png"));
            if f.path.ends_with(".html") {
                let opened = open_page_fast(&f.data, &password);
                prop_assert!(opened.is_some());
                prop_assert!(opened.expect("opened").contains(&secret_word));
                prop_assert!(open_page_fast(&f.data, &wrong_pw).is_none());
            } else if f.path.starts_with("f/") {
                let (head, bytes) = open_file_fast(&f.data, k.as_slice()).expect("open sealed file");
                prop_assert_eq!(head.get("name").to_qstring(), "pic.png");
                prop_assert_eq!(bytes.as_slice(), blob.as_slice());
                saw_blob = true;
            }
        }
        prop_assert!(saw_blob);
    }

    #[test]
    fn selection_privacy_invariants(
        normal_names in prop::collection::btree_set(safe_segment(), 1..=4),
        linked_pages in any::<bool>(),
        only_marked in any::<bool>(),
        extension_pages in any::<bool>(),
        ai_conversations in any::<bool>(),
    ) {
        let mut nb = Notebook::new();
        for name in &normal_names {
            nb.write(
                &format!("Public/{name}.md"),
                "Public [[Private/Secret]] ![[assets/key.age]]\n",
            );
        }
        nb.write("Private/Secret.md", "---\npublish: false\n---\nNever.\n");
        nb.write(".hidden/Diary.md", "Hidden.\n");
        let conflict = "Public/Note.conflict-phone-20261120.md";
        prop_assert!(paths::is_conflict_copy(conflict));
        nb.write(conflict, "Conflict copy.\n");
        nb.write("Vault.mdenc", "encrypted\n");
        nb.write_bytes("assets/key.age", b"age-encryption.org/v1\n");

        let mut scope = PublishScope {
            linked_pages,
            only_marked,
            extension_pages,
            ai_conversations,
            ..PublishScope::default()
        };
        scope.add(PublishItem::new(ItemKind::Notebook, ""));
        let sel = select_files(&nb.index, &nb.config, &scope);

        for p in sel.pages.iter().chain(&sel.attachments) {
            prop_assert!(!is_hidden_path(p));
            prop_assert!(!is_encrypted_file(p));
            prop_assert!(!paths::is_conflict_copy(p));
            prop_assert_ne!(p, "Private/Secret.md");
        }
        for pair in sel.pages.windows(2) {
            prop_assert_eq!(utf16_cmp(&pair[0], &pair[1]), std::cmp::Ordering::Less);
        }
        for pair in sel.attachments.windows(2) {
            prop_assert_eq!(utf16_cmp(&pair[0], &pair[1]), std::cmp::Ordering::Less);
        }
    }
}
