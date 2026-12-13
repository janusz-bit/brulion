//! Quick capture over RPC (`journal.capture`): the line the quick capture window, the tray and
//! the palette take down. A date phrase in it makes the line a task — with a time a reminder,
//! without one a due date — as `brulion-cli capture` and the remote control do
//! (docs/SYNTAX.md §8, `brulion_notebook::build_capture_line`).

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, PlatformKind, QuickCaptureResult, RpcError, ShellConfig, ShellEvent, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::json;

/// Sunday 2026-12-13, 17:30, in a notebook with one page.
fn make_shell(language: UiLanguage) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Plan.md", "- Zażółć gęślą jaźń\n".as_bytes(), None);
    let dt = jiff::civil::date(2026, 12, 13).at(17, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_797_183_000_000));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

fn capture(shell: &mut AppShell, text: &str) -> QuickCaptureResult {
    let value = shell
        .handle_rpc("journal.capture", json!({ "text": text }))
        .unwrap_or_else(|e| panic!("journal.capture failed: {e:?}"));
    serde_json::from_value(value).expect("a QuickCaptureResult")
}

fn today_note(fs: &MemFs) -> String {
    String::from_utf8(
        fs.file("/vault/journals/2026-12-13.md")
            .expect("today's journal"),
    )
    .expect("UTF-8")
}

#[test]
fn a_date_with_a_time_makes_a_task_with_a_reminder() {
    let (mut shell, fs) = make_shell(UiLanguage::Pl);
    let _ = shell.drain_events();

    let res = capture(&mut shell, "Kupić chleb żytni jutro o 18");
    assert_eq!(res.kind, "reminder");
    assert_eq!(res.text, "Kupić chleb żytni");
    assert_eq!(res.when, "2026-12-14 18:00");
    assert_eq!(res.path, "journals/2026-12-13.md");
    assert!(
        today_note(&fs).contains("- [ ] Kupić chleb żytni ⏰ 2026-12-14 18:00"),
        "{}",
        today_note(&fs)
    );
    // The views hear of it.
    assert!(
        shell
            .drain_events()
            .iter()
            .any(|event| matches!(event, ShellEvent::VaultChanged { .. }))
    );
}

#[test]
fn a_date_without_a_time_is_a_due_date_and_a_plain_line_stays_a_note() {
    let (mut shell, fs) = make_shell(UiLanguage::Pl);

    let due = capture(&mut shell, "Oddać książkę w piątek");
    assert_eq!(due.kind, "due");
    assert_eq!(due.when, "2026-12-18");

    let note = capture(&mut shell, "Pomysł na prezent: zażółć gęślą jaźń");
    assert_eq!(note.kind, "note");
    assert_eq!(note.when, "");

    let text = today_note(&fs);
    assert!(text.contains("- [ ] Oddać książkę 📅 2026-12-18"), "{text}");
    assert!(
        text.contains("- Pomysł na prezent: zażółć gęślą jaźń"),
        "{text}"
    );
    // The second line landed after the first.
    assert_eq!(note.line, due.line + 1);
}

#[test]
fn english_phrases_are_read_with_the_english_ui_and_empty_text_is_refused() {
    let (mut shell, fs) = make_shell(UiLanguage::En);

    let res = capture(&mut shell, "Call the plumber tomorrow at 9");
    assert_eq!(res.kind, "reminder");
    assert_eq!(res.when, "2026-12-14 09:00");
    assert!(
        today_note(&fs).contains("- [ ] Call the plumber ⏰ 2026-12-14 09:00"),
        "{}",
        today_note(&fs)
    );

    let refused: RpcError = shell
        .handle_rpc("journal.capture", json!({ "text": "   " }))
        .expect_err("empty text");
    assert_eq!(refused.code, "invalid_params");
    let missing: RpcError = shell
        .handle_rpc("journal.capture", json!({}))
        .expect_err("no text");
    assert_eq!(missing.code, "invalid_params");
}
