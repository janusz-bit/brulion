//! `page.saveAttachment` never overwrites a file already in the notebook, reports a link it
//! could not append (a missing note) as an error instead of pretending it was written, saves a
//! name with `#`, `|`, `[`, `]` or a line break so the returned embed resolves to the saved file,
//! and refuses `..` only as a whole name (a `Raport..final.pdf` is a fine file name).

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, AttachmentsListResult, PageSaveAttachmentResult, PlatformKind, ShellConfig,
    UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// "hi!"
const B64: &str = "aGkh";
const NOTE: &str = "Notatki/Zażółć gęślą jaźń.md";

fn make_shell(fs: &MemFs) -> AppShell {
    AppShell::new(
        Arc::new(fs.clone()),
        Arc::new(FixedClock::new(
            civil::date(2026, 12, 16).at(10, 0, 0, 0),
            1_797_415_200_000,
        )),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    )
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let val = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("RPC {method} failed: {e}"));
    serde_json::from_value(val).unwrap_or_else(|e| panic!("RPC {method} decode failed: {e}"))
}

fn polish_vault() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Notatki");
    fs.write_file(
        &format!("/vault/{NOTE}"),
        "- Pierwszy punkt ąćęłńóśźż\n".as_bytes(),
        None,
    );
    fs
}

fn note_text(fs: &MemFs) -> String {
    String::from_utf8(fs.file(&format!("/vault/{NOTE}")).expect("note")).expect("utf-8")
}

/// The pages whose links the notebook's index resolves to the attachment at `path`.
fn referenced_by(shell: &mut AppShell, path: &str) -> Vec<String> {
    let list: AttachmentsListResult = rpc(shell, "attachments.list", json!({}));
    list.items
        .into_iter()
        .find(|item| item.path == path)
        .unwrap_or_else(|| panic!("attachment {path} is not listed"))
        .referenced_by
        .into_iter()
        .map(|r| r.page_id)
        .collect()
}

#[test]
fn a_full_collision_budget_never_overwrites_the_last_candidate() {
    let fs = polish_vault();
    fs.mkdir_p("/vault/assets");
    fs.write_file("/vault/assets/foto.png", b"oryginal", None);
    for i in 1..=998 {
        fs.write_file(&format!("/vault/assets/foto-{i}.png"), b"kopia", None);
    }
    fs.write_file("/vault/assets/foto-999.png", b"WARTOWNIK-999", None);
    let mut shell = make_shell(&fs);

    let res = shell.handle_rpc(
        "page.saveAttachment",
        json!({ "filename": "foto.png", "base64Data": B64 }),
    );

    assert_eq!(
        fs.file("/vault/assets/foto-999.png").as_deref(),
        Some(&b"WARTOWNIK-999"[..]),
        "foto-999.png was overwritten"
    );
    assert_eq!(
        fs.file("/vault/assets/foto.png").as_deref(),
        Some(&b"oryginal"[..])
    );
    let saved: PageSaveAttachmentResult =
        serde_json::from_value(res.expect("a free name is found past -999")).expect("decode");
    assert_eq!(saved.path, "assets/foto-1000.png");
    assert_eq!(
        fs.file("/vault/assets/foto-1000.png").as_deref(),
        Some(&b"hi!"[..])
    );
}

#[test]
fn a_missing_target_note_is_reported_and_leaves_no_orphan_attachment() {
    let fs = polish_vault();
    let mut shell = make_shell(&fs);

    let err = shell
        .handle_rpc(
            "page.saveAttachment",
            json!({ "filename": "zdjęcie.png", "base64Data": B64, "pageId": "Brak notatki ż.md" }),
        )
        .expect_err("a link that could not be appended must not be reported as done");
    assert_eq!(err.code, "not_found", "{err}");
    assert!(fs.file("/vault/assets/zdjęcie.png").is_none());
    assert!(fs.file("/vault/Brak notatki ż.md").is_none());

    // No page given: the attachment alone is saved, as before.
    let saved: PageSaveAttachmentResult = rpc(
        &mut shell,
        "page.saveAttachment",
        json!({ "filename": "zdjęcie.png", "base64Data": B64, "pageId": "  " }),
    );
    assert_eq!(saved.path, "assets/zdjęcie.png");
}

#[test]
fn link_syntax_in_a_name_is_cleaned_so_the_embed_resolves_to_the_file() {
    for name in [
        "Raport #3 | [kopia]] — zażółć.pdf",
        "Notatka\n#1.png",
        "  .ukryty^blok#^x.png. ",
    ] {
        let fs = polish_vault();
        let mut shell = make_shell(&fs);
        let saved: PageSaveAttachmentResult = rpc(
            &mut shell,
            "page.saveAttachment",
            json!({ "filename": name, "base64Data": B64, "pageId": NOTE }),
        );
        let file = saved.path.rsplit('/').next().unwrap();
        assert!(
            !file.contains(['#', '|', '[', ']', '\n', '\r', '^'])
                && !file.starts_with(['.', ' '])
                && !file.ends_with(['.', ' ']),
            "{name:?} saved as {:?}",
            saved.path
        );
        assert_eq!(saved.embed_markdown, format!("![[{}]]", saved.path));
        assert_eq!(
            fs.file(&format!("/vault/{}", saved.path)).as_deref(),
            Some(&b"hi!"[..]),
            "{name:?}"
        );
        assert!(note_text(&fs).ends_with(&format!("{}\n", saved.embed_markdown)));
        assert_eq!(
            referenced_by(&mut shell, &saved.path),
            vec![NOTE.to_string()],
            "{name:?}: the embed {} does not resolve to the saved file",
            saved.embed_markdown
        );
    }

    let fs = polish_vault();
    let mut shell = make_shell(&fs);
    let saved: PageSaveAttachmentResult = rpc(
        &mut shell,
        "page.saveAttachment",
        json!({ "filename": "Raport #3 | [kopia]] — zażółć.pdf", "base64Data": B64 }),
    );
    assert_eq!(saved.path, "assets/Raport 3 kopia — zażółć.pdf");
}

#[test]
fn double_dots_inside_a_name_are_fine_but_dot_dot_segments_are_refused() {
    let fs = polish_vault();
    let mut shell = make_shell(&fs);
    for name in ["Raport..final.pdf", "Zażółć..gęślą.png"] {
        let saved: PageSaveAttachmentResult = rpc(
            &mut shell,
            "page.saveAttachment",
            json!({ "filename": name, "base64Data": B64 }),
        );
        assert_eq!(saved.path, format!("assets/{name}"));
        assert_eq!(saved.embed_markdown, format!("![[assets/{name}]]"));
        assert_eq!(
            fs.file(&format!("/vault/assets/{name}")).as_deref(),
            Some(&b"hi!"[..])
        );
    }
    for name in [
        "..",
        ".",
        "../secret.png",
        "a/../b.png",
        "..\\x.png",
        "a/b.png",
        "",
        "  ",
        "#|[]",
    ] {
        let err = shell
            .handle_rpc(
                "page.saveAttachment",
                json!({ "filename": name, "base64Data": B64 }),
            )
            .expect_err(name);
        assert_eq!(err.code, "invalid_params", "{name:?}");
    }
    assert!(fs.file("/secret.png").is_none());
    assert!(fs.file("/vault/secret.png").is_none());
}

#[test]
fn a_plain_save_appends_to_the_polish_note_as_before() {
    let fs = polish_vault();
    let mut shell = make_shell(&fs);
    let saved: PageSaveAttachmentResult = rpc(
        &mut shell,
        "page.saveAttachment",
        json!({ "filename": "Łąka o świcie.jpg", "base64Data": "data:image/jpeg;base64,aGkh", "pageId": NOTE }),
    );
    assert_eq!(saved.path, "assets/Łąka o świcie.jpg");
    assert_eq!(saved.embed_markdown, "![[assets/Łąka o świcie.jpg]]");
    assert_eq!(saved.size_bytes, 3);
    assert_eq!(
        note_text(&fs),
        "- Pierwszy punkt ąćęłńóśźż\n![[assets/Łąka o świcie.jpg]]\n"
    );
    assert_eq!(
        referenced_by(&mut shell, &saved.path),
        vec![NOTE.to_string()]
    );

    // A second file of the same name gets a suffix; the first one keeps its bytes.
    let again: PageSaveAttachmentResult = rpc(
        &mut shell,
        "page.saveAttachment",
        json!({ "filename": "Łąka o świcie.jpg", "base64Data": "b2sh", "pageId": NOTE }),
    );
    assert_eq!(again.path, "assets/Łąka o świcie-1.jpg");
    assert_eq!(
        fs.file("/vault/assets/Łąka o świcie.jpg").as_deref(),
        Some(&b"hi!"[..])
    );
    assert_eq!(
        fs.file("/vault/assets/Łąka o świcie-1.jpg").as_deref(),
        Some(&b"ok!"[..])
    );
}
