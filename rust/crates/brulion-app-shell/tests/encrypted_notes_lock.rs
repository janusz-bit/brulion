//! Encrypted notes lock by themselves once they were not used for the time set
//! (`encryptionKeyTimeoutMinutes`): every request locks them and says so with one
//! `encryption.locked`, only what the user does counts as a use, and what was typed before is still
//! saved for a few seconds.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, EditorStateResult, EncryptionStatusResult, LockStatus, PageDetail, PlatformKind,
    ShellConfig, ShellEvent, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const MINUTE: i64 = 60_000;
/// The shell's `SAVE_AFTER_LOCK_MS`.
const SAVE_AFTER_LOCK: i64 = 10_000;
const NOTE: &str = "Sejf.mdenc";
const SECRET: &str = "Zażółć gęślą jaźń";
const PASSWORD: &str = "Źdźbło trawy";

struct App {
    shell: AppShell,
    clock: Arc<FixedClock>,
    fs: MemFs,
}

impl App {
    /// A notebook with an encrypted note, open since now, and a page of its own.
    fn with_open_note() -> Self {
        let fs = MemFs::new();
        fs.mkdir_p("/vault");
        fs.write_file("/vault/Sejf.md", format!("- {SECRET}\n").as_bytes(), None);
        fs.write_file("/vault/Zwykła.md", b"- nic tajnego\n", None);
        let start = jiff::civil::date(2026, 12, 23).at(10, 0, 0, 0);
        let clock = Arc::new(FixedClock::new(start, 1_798_020_000_000));
        let shell = AppShell::new(
            Arc::new(fs.clone()),
            Arc::<FixedClock>::clone(&clock),
            ShellConfig {
                platform: PlatformKind::Linux,
                language: UiLanguage::Pl,
                vault_path: Some("/vault".to_string()),
                ..ShellConfig::default()
            },
        );
        let mut app = Self { shell, clock, fs };
        let done: Value = app.rpc(
            "encryption.encryptNote",
            json!({ "pageId": "Sejf.md", "password": PASSWORD }),
        );
        assert_eq!(done["pageId"], NOTE);
        app.shell.drain_events();
        app
    }

    fn rpc<T: DeserializeOwned>(&mut self, method: &str, params: Value) -> T {
        let value = self
            .shell
            .handle_rpc(method, params)
            .unwrap_or_else(|e| panic!("{method}: {e:?}"));
        serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: {e}"))
    }

    fn set_minutes(&mut self, minutes: i32) {
        let _: Value = self.rpc(
            "settings.set",
            json!({ "patch": { "encryptionKeyTimeoutMinutes": minutes } }),
        );
    }

    fn tick(&mut self, used_ms_ago: Option<i64>) -> LockStatus {
        let mut params = json!({ "event": "tick" });
        if let Some(ms) = used_ms_ago {
            params["encryptedNotesUsedMsAgo"] = json!(ms);
        }
        self.rpc("lock.activity", params)
    }

    fn page(&mut self) -> PageDetail {
        self.rpc("page.read", json!({ "pageId": NOTE }))
    }

    fn unlock(&mut self) {
        let done: Value = self.rpc(
            "encryption.unlockNote",
            json!({ "pageId": NOTE, "password": PASSWORD }),
        );
        assert_eq!(done["ok"], true);
    }

    /// How many times the window was told that the notes are locked, since the last time asked.
    fn locked_events(&mut self) -> usize {
        self.shell
            .drain_events()
            .iter()
            .filter(|e| matches!(e, ShellEvent::EncryptionLocked { page_id: None }))
            .count()
    }

    fn first_block(&mut self) -> String {
        let state: EditorStateResult = self.rpc("editor.open", json!({ "pageId": NOTE }));
        state.blocks[0].id.clone()
    }

    fn save_block(&mut self, block: &str, text: &str) -> Result<Value, String> {
        self.shell
            .handle_rpc(
                "editor.command",
                json!({ "pageId": NOTE, "command": {
                    "type": "updateBlock", "blockId": block, "text": text, "baseText": SECRET,
                } }),
            )
            .map_err(|e| e.code)
    }
}

#[test]
fn a_note_not_used_for_the_time_set_locks_and_says_so_once() {
    let mut app = App::with_open_note();
    assert_eq!(app.tick(None).encrypted_notes_check_in_ms, Some(5 * MINUTE));

    app.clock.advance(5 * MINUTE - 1);
    assert_eq!(app.tick(None).encrypted_notes_check_in_ms, Some(1));
    assert!(app.page().content.contains(SECRET));
    assert_eq!(app.locked_events(), 0, "not before the time");

    app.clock.advance(1);
    let status = app.tick(None);
    assert_eq!(status.keyring_count, 0);
    assert!(!status.locked, "the app itself stays open");
    assert_eq!(app.locked_events(), 1);

    let page = app.page();
    assert_eq!(page.unlocked, Some(false));
    assert!(page.content.is_empty() && page.blocks.is_empty());
    app.clock.advance(MINUTE);
    assert_eq!(app.tick(None).encrypted_notes_check_in_ms, None);
    assert_eq!(app.locked_events(), 0, "once");
}

#[test]
fn any_request_finds_the_time_over() {
    for (method, params) in [
        ("page.read", json!({ "pageId": NOTE })),
        ("page.outline", json!({ "pageId": NOTE })),
        ("lock.status", json!({})),
        ("tree.list", json!({})),
    ] {
        let mut app = App::with_open_note();
        app.clock.advance(5 * MINUTE);
        let answer: Value = app.rpc(method, params);
        assert!(!answer.to_string().contains("gęślą"), "{method}");
        assert_eq!(app.locked_events(), 1, "{method}");
    }
}

#[test]
fn typing_and_saving_count_as_a_use_and_the_app_reading_a_page_does_not() {
    let mut app = App::with_open_note();
    app.clock.advance(4 * MINUTE);
    // Typed a minute ago.
    let status = app.tick(Some(MINUTE));
    assert_eq!(status.encrypted_notes_check_in_ms, Some(4 * MINUTE));
    // An older use than the one known changes nothing.
    let status = app.tick(Some(3 * MINUTE));
    assert_eq!(status.encrypted_notes_check_in_ms, Some(4 * MINUTE));

    let block = app.first_block();
    app.save_block(&block, "Zapisane").unwrap();
    app.clock.advance(4 * MINUTE);
    // A sync reads the page again and again.
    assert_eq!(app.page().unlocked, Some(true));
    let _: EncryptionStatusResult = app.rpc("encryption.status", json!({ "pageId": NOTE }));
    app.clock.advance(MINUTE);
    app.tick(None);
    assert_eq!(app.page().unlocked, Some(false));
    assert_eq!(app.locked_events(), 1);
}

#[test]
fn a_key_pressed_after_the_time_was_over_does_not_open_the_note_again() {
    let mut app = App::with_open_note();
    app.clock.advance(6 * MINUTE);
    app.tick(Some(0));
    assert_eq!(app.locked_events(), 1);
    assert_eq!(app.page().unlocked, Some(false));
}

#[test]
fn a_computer_that_slept_locks_the_note_and_a_clock_set_back_does_not_keep_it_open() {
    // Asleep: only the wall clock goes on (the monotonic one stands still on Linux and macOS).
    let mut app = App::with_open_note();
    app.clock.sleep(60 * MINUTE);
    app.tick(None);
    assert_eq!(app.page().unlocked, Some(false));

    let mut app = App::with_open_note();
    app.clock.advance(-60 * MINUTE);
    app.clock.advance(5 * MINUTE);
    app.tick(None);
    assert_eq!(app.page().unlocked, Some(false));
}

#[test]
fn what_was_typed_before_is_saved_after_the_lock_for_a_few_seconds() {
    let mut app = App::with_open_note();
    let block = app.first_block();
    app.clock.advance(5 * MINUTE);
    let status = app.tick(None);
    assert_eq!(status.encrypted_notes_check_in_ms, Some(SAVE_AFTER_LOCK));
    // The window reads the locked page before the open field hands its text over.
    assert_eq!(app.page().unlocked, Some(false));

    app.clock.advance(SAVE_AFTER_LOCK - 1);
    app.save_block(&block, "Dopisane tuż przed blokadą")
        .unwrap();
    assert_eq!(app.page().unlocked, Some(false), "a save opens nothing");
    let on_disk = String::from_utf8(app.fs.file("/vault/Sejf.mdenc").unwrap()).unwrap();
    assert!(!on_disk.contains("Dopisane"));

    // The Source editor writes the whole page, and gets a locked one back.
    let whole = "- Dopisane tuż przed blokadą\n- Drugi wiersz\n";
    let written: PageDetail = app.rpc("page.write", json!({ "pageId": NOTE, "content": whole }));
    assert_eq!(written.unlocked, Some(false));
    assert!(written.content.is_empty() && written.blocks.is_empty());

    app.clock.advance(1);
    assert_eq!(
        app.save_block(&block, "Za późno").unwrap_err(),
        "note_locked"
    );
    app.unlock();
    assert_eq!(app.page().content, whole);
}

#[test]
fn locking_by_hand_leaves_no_time_to_save() {
    let mut app = App::with_open_note();
    let block = app.first_block();
    app.clock.advance(5 * MINUTE);
    app.tick(None);
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    assert_eq!(app.save_block(&block, "x").unwrap_err(), "note_locked");
}

#[test]
fn every_window_hears_of_a_lock_by_hand() {
    let told = |app: &mut App| -> Vec<Option<String>> {
        app.shell
            .drain_events()
            .into_iter()
            .filter_map(|e| match e {
                ShellEvent::EncryptionLocked { page_id } => Some(page_id),
                _ => None,
            })
            .collect()
    };
    let mut app = App::with_open_note();
    assert!(app.tick(None).encrypted_notes_open);
    let _: Value = app.rpc("encryption.lockNote", json!({ "pageId": NOTE }));
    assert_eq!(told(&mut app), [Some(NOTE.to_string())]);
    assert!(!app.tick(None).encrypted_notes_open);

    app.unlock();
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    assert_eq!(told(&mut app), [None]);
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    assert!(told(&mut app).is_empty(), "nothing was open");

    app.unlock();
    let _: Value = app.rpc("lock.lock", json!({}));
    assert_eq!(told(&mut app), [None], "with the app");
}

#[test]
fn a_note_opened_again_at_once_keeps_its_editor_when_the_old_keys_go() {
    let mut app = App::with_open_note();
    app.clock.advance(5 * MINUTE);
    app.tick(None);
    app.unlock();
    let block = app.first_block();
    app.clock.advance(SAVE_AFTER_LOCK);
    let status = app.tick(None);
    assert_eq!(
        status.encrypted_notes_check_in_ms,
        Some(5 * MINUTE - SAVE_AFTER_LOCK)
    );
    app.save_block(&block, "Dalej ten sam blok").unwrap();
    assert_eq!(app.page().content, "- Dalej ten sam blok\n");
}

#[test]
fn the_setting_counts_from_the_start_and_when_it_is_changed() {
    // Never: open until the notebook is locked.
    let mut app = App::with_open_note();
    app.set_minutes(-1);
    app.clock.advance(24 * 60 * MINUTE);
    assert_eq!(app.tick(None).encrypted_notes_check_in_ms, None);
    assert_eq!(app.page().unlocked, Some(true));

    // An hour.
    app.set_minutes(60);
    app.clock.advance(MINUTE);
    app.tick(None);
    assert_eq!(app.page().unlocked, Some(false), "last used a day ago");
    app.unlock();
    app.clock.advance(59 * MINUTE);
    assert_eq!(app.page().unlocked, Some(true));

    // "Every time": what is open locks now, and a note opened later after five minutes, though no
    // password is remembered.
    app.shell.drain_events();
    app.set_minutes(0);
    assert_eq!(app.locked_events(), 1);
    assert_eq!(app.page().unlocked, Some(false));
    app.unlock();
    app.set_minutes(0);
    assert_eq!(app.page().unlocked, Some(true), "the same setting again");
    let status = app.tick(None);
    assert_eq!(status.keyring_count, 0);
    assert_eq!(status.encrypted_notes_check_in_ms, Some(5 * MINUTE));
    app.clock.advance(5 * MINUTE);
    app.tick(None);
    assert_eq!(app.page().unlocked, Some(false));
    assert_eq!(app.locked_events(), 1);
}

#[test]
fn a_revealed_passage_is_hidden_when_the_time_is_over() {
    let mut app = App::with_open_note();
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    let _: Value = app.rpc(
        "encryption.encryptInline",
        json!({ "pageId": "Zwykła.md", "text": SECRET, "password": PASSWORD }),
    );
    let shown = |app: &mut App| {
        let status: EncryptionStatusResult =
            app.rpc("encryption.status", json!({ "pageId": "Zwykła.md" }));
        status.inline_spans[0].decrypted_text.clone()
    };
    app.shell.drain_events();
    app.clock.advance(5 * MINUTE - 1);
    assert_eq!(shown(&mut app).as_deref(), Some(SECRET));
    app.clock.advance(1);
    assert_eq!(shown(&mut app), None);
    assert_eq!(app.locked_events(), 1);
}
