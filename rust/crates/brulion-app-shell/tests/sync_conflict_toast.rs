//! The toast of `sync.trigger` when the notebook holds sync-conflict copies: its noun follows the
//! language's plural rules (1 konflikt, 2 konflikty, 5 konfliktów, 22 konflikty).

use std::io::Write;
use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, ShellEvent, UiLanguage};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::json;

const VAULT: &str = "/vault";

fn write_mem(fs: &MemFs, path: &str, bytes: &[u8]) {
    fs.create_dir_all(VAULT);
    let mut w = fs.create_truncate(path).expect("create_truncate");
    w.write_all(bytes).expect("write_all");
    w.sync().expect("sync");
}

/// A notebook with `copies` pages, each with one sync-conflict copy beside it, opened in `language`.
fn shell_with_conflicts(language: UiLanguage, copies: usize) -> AppShell {
    let fs = MemFs::new();
    for i in 0..copies {
        write_mem(
            &fs,
            &format!("{VAULT}/Notatka {i}.md"),
            "# Żółw\n\n- zażółć gęślą jaźń\n".as_bytes(),
        );
        write_mem(
            &fs,
            &format!("{VAULT}/Notatka {i}.sync-conflict-20261214-101500-DEV{i}.md"),
            "# Żółw\n\n- zdalna wersja\n".as_bytes(),
        );
    }
    fs.create_dir_all(VAULT);
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 14).at(10, 30, 0, 0),
        1_797_244_200_000,
    ));
    let mut shell = AppShell::new(
        Arc::new(fs),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language,
            time_zone: TimeZone::UTC,
            vault_path: Some(VAULT.to_string()),
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": VAULT }))
        .expect("vault.open");
    let _ = shell.drain_events();
    shell
}

/// The message of the toast `sync.trigger` raises.
fn trigger_toast(shell: &mut AppShell) -> String {
    shell
        .handle_rpc("sync.trigger", json!({}))
        .expect("sync.trigger");
    shell
        .drain_events()
        .into_iter()
        .find_map(|event| match event {
            ShellEvent::Toast { message, .. } => Some(message),
            _ => None,
        })
        .expect("sync.trigger raises a toast")
}

#[test]
fn polish_toast_uses_one_few_and_many_forms() {
    for (copies, text) in [
        (1, "Wykryto 1 konflikt"),
        (2, "Wykryto 2 konflikty"),
        (5, "Wykryto 5 konfliktów"),
        (12, "Wykryto 12 konfliktów"),
        (22, "Wykryto 22 konflikty"),
    ] {
        let mut shell = shell_with_conflicts(UiLanguage::Pl, copies);
        assert_eq!(trigger_toast(&mut shell), text);
    }
}

#[test]
fn english_and_german_toasts_use_one_and_other_forms() {
    for (copies, en, de) in [
        (1, "Detected 1 conflict", "1 Konflikt erkannt"),
        (2, "Detected 2 conflicts", "2 Konflikte erkannt"),
        (5, "Detected 5 conflicts", "5 Konflikte erkannt"),
        (12, "Detected 12 conflicts", "12 Konflikte erkannt"),
        (22, "Detected 22 conflicts", "22 Konflikte erkannt"),
    ] {
        let mut shell = shell_with_conflicts(UiLanguage::En, copies);
        assert_eq!(trigger_toast(&mut shell), en);
        let mut shell = shell_with_conflicts(UiLanguage::De, copies);
        assert_eq!(trigger_toast(&mut shell), de);
    }
}
