#![forbid(unsafe_code)]

//! A file shared into a page is saved only when the page can take its link (`forPageId`).

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::json;

#[test]
fn a_file_for_a_page_that_takes_no_link_is_not_saved() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    fs.write_file("/vault/Stara.md", b"\xaf\xf3\xb3w\r\n", None);
    fs.write_file("/vault/Sejf.mdenc", b"{}", None);
    fs.write_file("/vault/Jawna.md", "- żółć\n".as_bytes(), None);
    let clock = FixedClock::new(
        jiff::civil::date(2026, 12, 24).at(17, 30, 0, 0),
        1_798_133_400_000,
    );
    let config = ShellConfig {
        platform: PlatformKind::Android,
        vault_path: Some("/vault".into()),
        ..ShellConfig::default()
    };
    let mut shell = AppShell::new(Arc::new(fs.clone()), Arc::new(clock), config);
    let mut save = |page: &str| {
        let file =
            json!({ "filename": "żaba.png", "base64Data": "iVBORw0KGgo=", "forPageId": page });
        shell.handle_rpc("page.saveAttachment", file)
    };
    for page in ["Stara.md", "Sejf.mdenc", "Usunięta.md"] {
        save(page).expect_err(page);
        assert!(fs.files_below("/vault/assets").is_empty(), "{page}");
    }
    // A day that is not written yet takes one, and the link is the caller's to add.
    for page in ["journals/2026-12-24.md", "Jawna.md"] {
        save(page).expect(page);
    }
    assert_eq!(fs.files_below("/vault/assets").len(), 2);
    assert_eq!(fs.file("/vault/Jawna.md").unwrap(), "- żółć\n".as_bytes());
}
