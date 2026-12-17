//! `page.create` answers with a note already there when the title differs from it only in letter
//! case, and says so (`existing`), so that no caller writes over it believing it is new.

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::{Value, json};

const ZAKUPY: &str = "- jabłka\r\n";
const ZOLC: &str = "- żółta farba\n";

fn make_shell() -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Zakupy.md", ZAKUPY.as_bytes(), None);
    fs.write_file("/vault/Żółć.md", ZOLC.as_bytes(), None);
    let dt = jiff::civil::date(2026, 12, 7).at(10, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_796_639_400_000));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

fn create(shell: &mut AppShell, title: &str) -> Value {
    shell
        .handle_rpc("page.create", json!({ "title": title }))
        .unwrap_or_else(|e| panic!("page.create {title}: {e:?}"))
}

#[test]
fn a_case_twin_is_answered_as_existing_and_left_alone() {
    let (mut shell, fs) = make_shell();
    for (asked, id, content) in [
        ("zakupy", "Zakupy.md", ZAKUPY),
        ("żółć", "Żółć.md", ZOLC),
        ("ŻÓŁĆ", "Żółć.md", ZOLC),
    ] {
        let page = create(&mut shell, asked);
        assert_eq!(page["id"], id, "{asked}");
        assert_eq!(page["existing"], true, "{asked}");
        assert_eq!(page["content"], content, "{asked}");
        assert_eq!(
            fs.file(&format!("/vault/{id}")).unwrap(),
            content.as_bytes()
        );
    }
}

#[test]
fn a_note_made_by_the_call_is_not_marked_existing() {
    let (mut shell, fs) = make_shell();
    // A new name, and a taken one in the same letter case (numbered).
    for (asked, id) in [
        ("Łódź", "Łódź.md"),
        ("Zakupy", "Zakupy 2.md"),
        ("Żółć", "Żółć 2.md"),
    ] {
        let page = create(&mut shell, asked);
        assert_eq!(page["id"], id, "{asked}");
        assert_eq!(page.get("existing"), None, "{asked}");
    }
    assert_eq!(fs.file("/vault/Zakupy.md").unwrap(), ZAKUPY.as_bytes());
}
