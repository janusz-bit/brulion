//! Encrypted notes lock by themselves once they were not used for the time set
//! (`encryptionKeyTimeoutMinutes`): every request locks them and says so with one
//! `encryption.locked`, only what the user does counts as a use, and what was typed before is still
//! saved for a few seconds.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, EditorStateResult, EncryptionStatusResult, LockStatus, PageDetail, PlatformKind,
    ShellConfig, ShellEvent, SpellSuggestPlan, SpellSuggestResult, UiLanguage, VimFeedResult,
};
use brulion_crypto::SecureBytes;
use brulion_encryption::fragments::encrypt_fragment;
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
        let mut params = json!({ "event": "encryptedNotes" });
        if let Some(ms) = used_ms_ago {
            params["encryptedNotesIdleMs"] = json!(ms);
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
            .filter(|e| {
                matches!(
                    e,
                    ShellEvent::EncryptionLocked {
                        page_id: None,
                        time_over: true,
                        by_hand: false,
                    }
                )
            })
            .count()
    }

    /// The locks by hand, with the app or the notebook the window was told of since the last time
    /// asked, by their page, and whether it was by hand.
    fn told_of_locks(&mut self) -> Vec<(Option<String>, bool)> {
        self.shell
            .drain_events()
            .into_iter()
            .filter_map(|e| match e {
                ShellEvent::EncryptionLocked {
                    page_id,
                    time_over: false,
                    by_hand,
                } => Some((page_id, by_hand)),
                _ => None,
            })
            .collect()
    }

    /// The keys pressed one after another at the start of `text`; the last answer.
    /// Keys that do not say of which page the text is.
    fn vim(&mut self, text: &str, keys: &[&str]) -> VimFeedResult {
        self.vim_in(None, text, keys)
    }

    fn vim_in(&mut self, page: Option<&str>, text: &str, keys: &[&str]) -> VimFeedResult {
        let mut at: VimFeedResult = self.rpc(
            "vim.feed",
            json!({ "text": text, "line": 0, "column": 0, "key": keys[0], "pageId": page }),
        );
        for key in &keys[1..] {
            at = self.rpc(
                "vim.feed",
                json!({
                    "text": at.text, "line": at.line, "column": at.column, "key": key,
                    "pageId": page,
                }),
            );
        }
        at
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
    let written: PageDetail = app.rpc(
        "page.write",
        json!({
            "pageId": NOTE,
            "content": whole,
            "baseContent": "- Dopisane tuż przed blokadą\n",
        }),
    );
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

/// The changes hold text too: they are told of an open note, and not once it is locked.
#[test]
fn an_answer_names_the_changes_of_an_open_note_and_none_of_a_locked_one() {
    let mut app = App::with_open_note();
    let block = app.first_block();
    let answer = app.save_block(&block, "Żółw").unwrap();
    let changes = json!([{ "blockId": block, "from": SECRET, "to": "Żółw" }]);
    assert_eq!(answer["changes"], changes);

    app.clock.advance(5 * MINUTE);
    app.tick(None);
    let answer = app.save_block(&block, "Dopisane").unwrap();
    assert_eq!(answer["locked"], true);
    assert_eq!(answer.get("changes"), None);
}

/// A window shows an empty page once the note is locked. A text for the whole note made of that one
/// (a dictation, a template) would replace all the note holds.
#[test]
fn a_whole_text_made_of_the_emptied_page_is_refused_while_the_note_closes() {
    let mut app = App::with_open_note();
    app.clock.advance(5 * MINUTE);
    app.tick(None);
    let shown = app.page().content;
    assert_eq!(shown, "");
    let dictated = format!("{shown}\npodyktowane\n");
    for (method, params) in [
        (
            "page.write",
            json!({ "pageId": NOTE, "content": dictated, "title": "Sejf" }),
        ),
        (
            "page.write",
            json!({ "pageId": NOTE, "content": dictated, "baseContent": shown }),
        ),
        (
            "editor.command",
            json!({ "pageId": NOTE, "command": { "type": "replaceSource", "source": dictated } }),
        ),
    ] {
        let answer = app.shell.handle_rpc(method, params.clone());
        assert_eq!(
            answer.map_err(|e| e.code),
            Err("note_locked".to_owned()),
            "{params}"
        );
    }
    app.unlock();
    assert_eq!(app.page().content, format!("- {SECRET}\n"));
}

/// The last saves are taken, but no answer to them, and no refusal, holds the note's text.
#[test]
fn no_answer_holds_the_text_once_the_time_is_over() {
    let mut app = App::with_open_note();
    let whole = format!(
        "---\nnastrój: żwawy\n---\n- {SECRET}\n\n| Kto | Ile |\n| --- | --- |\n| Ćma | 1 |\n"
    );
    let _: PageDetail = app.rpc("page.write", json!({ "pageId": NOTE, "content": whole }));
    let block = app.first_block();
    app.clock.advance(5 * MINUTE);
    app.tick(None);

    let requests = [
        json!(["editor.command", { "pageId": NOTE, "command": {
            "type": "updateBlock", "blockId": block, "text": "Dopisane: gęś", "baseText": SECRET } }]),
        json!(["editor.command", { "pageId": NOTE, "command": { "type": "undo" } }]),
        json!(["editor.open", { "pageId": NOTE }]),
        json!(["page.setProperty", { "pageId": NOTE, "key": "pora", "value": "świt" }]),
        json!(["page.setProperty", { "pageId": NOTE, "key": "nastrój", "value": "zły", "baseValue": "inny" }]),
        json!(["page.deleteProperty", { "pageId": NOTE, "key": "nastrój", "baseValue": "inny" }]),
        json!(["page.write", { "pageId": NOTE, "content": "- nowe\n", "baseContent": "- stare\n" }]),
        json!(["table.mutate", { "pageId": NOTE, "tableIndex": 0, "op": {
            "type": "setCell", "row": 0, "col": 1, "value": "2",
            "base": { "headers": ["Inna", "Tabela"], "rows": [["x", "y"]] } } }]),
        json!(["page.unappend", { "pageId": NOTE, "appended": "- tego nie ma\n" }]),
    ];
    let mut saved = 0;
    for request in requests {
        let method = request[0].as_str().unwrap();
        let answer = match app.shell.handle_rpc(method, request[1].clone()) {
            Ok(value) => {
                saved += 1;
                value.to_string()
            }
            Err(err) => {
                assert_eq!(err.code, "note_locked", "{method}: {err:?}");
                format!("{err:?}")
            }
        };
        for word in ["jaźń", "żwawy", "Ćma"] {
            assert!(!answer.contains(word), "{method} answered {answer}");
        }
    }
    assert!(saved >= 4, "the saves themselves are taken: {saved}");
    // What is added to the note from outside is no save of what was typed in it.
    let append = json!({ "pageId": NOTE, "text": "Dopisek" });
    let refused = app.shell.handle_rpc("page.append", append).unwrap_err();
    assert_eq!(refused.code, "note_locked");
    app.unlock();
    let content = app.page().content;
    assert!(!content.contains("Dopisek"), "{content}");
    for kept in ["nastrój: żwawy", "pora: świt", "| Ćma | 1 |"] {
        assert!(content.contains(kept), "{kept}: {content}");
    }
}

/// Notes A and B were open; A is opened again, and closes again while B can still be saved.
#[test]
fn a_second_lock_takes_no_time_from_the_first_ones_last_saves() {
    let mut app = App::with_open_note();
    let _: Value = app.rpc("page.create", json!({ "title": "Drugi" }));
    let _: Value = app.rpc(
        "encryption.encryptNote",
        json!({ "pageId": "Drugi.md", "password": PASSWORD }),
    );
    let second: PageDetail = app.rpc("page.read", json!({ "pageId": "Drugi.mdenc" }));
    app.clock.advance(5 * MINUTE);
    app.tick(None);
    app.clock.advance(SAVE_AFTER_LOCK / 2);
    app.unlock();
    app.set_minutes(0);
    let write = |app: &mut App, base: &str| {
        app.shell
            .handle_rpc(
                "page.write",
                json!({
                    "pageId": "Drugi.mdenc",
                    "content": "- Dopisane\n",
                    "baseContent": base,
                }),
            )
            .map(|_| ())
            .map_err(|e| e.code)
    };
    assert_eq!(write(&mut app, &second.content), Ok(()));
    app.clock.advance(SAVE_AFTER_LOCK / 2);
    assert_eq!(
        write(&mut app, "- Dopisane\n"),
        Err("note_locked".to_owned())
    );
    let first: PageDetail = app.rpc(
        "page.write",
        json!({
            "pageId": NOTE,
            "content": "- Też\n",
            "baseContent": format!("- {SECRET}\n"),
        }),
    );
    assert_eq!(
        first.unlocked,
        Some(false),
        "the second one has its own time"
    );
}

/// The windows' questions about the notes are none about App Lock: a window that knows nothing of
/// typing in another one does not lock the app under it, nor keep it open.
#[test]
fn a_question_about_the_notes_leaves_app_lock_alone() {
    let mut app = App::with_open_note();
    app.set_minutes(60);
    let _: LockStatus = app.rpc(
        "lock.configure",
        json!({ "newPassphrase": "1234", "idleTimeoutMinutes": 5 }),
    );
    let _: LockStatus = app.rpc("lock.activity", json!({ "event": "activity" }));
    app.clock.advance(5 * MINUTE - 1);
    assert!(!app.tick(Some(0)).locked);
    app.clock.advance(1);
    assert!(!app.tick(Some(0)).locked, "asked about the notes only");
    let status: LockStatus = app.rpc("lock.activity", json!({ "event": "tick" }));
    assert!(status.locked, "typing in a note was reported as that alone");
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
    let mut app = App::with_open_note();
    assert!(app.tick(None).encrypted_notes_open);
    let _: Value = app.rpc("encryption.lockNote", json!({ "pageId": NOTE }));
    assert_eq!(app.told_of_locks(), [(Some(NOTE.to_string()), true)]);
    assert!(!app.tick(None).encrypted_notes_open);

    app.unlock();
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    assert_eq!(app.told_of_locks(), [(None, true)]);
    let _: Value = app.rpc("encryption.lockNote", json!({}));
    assert!(app.told_of_locks().is_empty(), "nothing was open");

    app.unlock();
    let _: Value = app.rpc("vault.open", json!({ "path": "/vault" }));
    assert!(
        app.told_of_locks().is_empty(),
        "the same notebook, read again"
    );
    let _: Value = app.rpc("vault.close", json!({}));
    assert_eq!(
        app.told_of_locks(),
        [(None, false)],
        "a closed notebook leaves none open"
    );

    let _: Value = app.rpc("vault.open", json!({ "path": "/vault" }));
    app.unlock();
    let _: Value = app.rpc("lock.lock", json!({}));
    assert_eq!(app.told_of_locks(), [(None, false)], "with the app");
}

/// Every window has what it hid for the note back once it was decrypted with its password.
#[test]
fn every_window_hears_of_a_note_decrypted_for_good() {
    let mut app = App::with_open_note();
    app.shell.drain_events();
    let mut told_after = |password: &str| -> Vec<String> {
        let params = json!({ "pageId": NOTE, "password": password });
        let _: Value = app.rpc("encryption.decryptNotePermanently", params);
        let events = app.shell.drain_events().into_iter();
        events
            .filter_map(|e| match e {
                ShellEvent::EncryptionDecrypted { page_id } => Some(page_id),
                _ => None,
            })
            .collect()
    };
    assert!(told_after("nie to").is_empty());
    assert_eq!(told_after(PASSWORD), [NOTE]);
}

/// Once the time was over the windows keep, hidden, what could not be saved. The lock that drops it
/// is told though nothing is open any more, and a change of files in the notebook is none.
#[test]
fn a_lock_by_hand_after_the_time_was_over_is_told_too() {
    for (method, params) in [
        ("encryption.lockNote", json!({})),
        ("lock.lock", json!({})),
        ("lock.activity", json!({ "event": "tick" })),
        ("vault.close", json!({})),
        ("vault.open", json!({ "path": "/drugi" })),
    ] {
        let mut app = App::with_open_note();
        app.fs.mkdir_p("/drugi");
        let _: LockStatus = app.rpc(
            "lock.configure",
            json!({ "newPassphrase": "1234", "idleTimeoutMinutes": 6 }),
        );
        app.clock.advance(5 * MINUTE);
        app.tick(None);
        assert_eq!(app.locked_events(), 1);
        app.clock.advance(MINUTE);
        let _: Value = app.rpc("vault.open", json!({ "path": "/vault" }));
        assert!(app.told_of_locks().is_empty(), "a sync drops nothing");

        let _: Value = app.rpc(method, params.clone());
        let by_hand = method == "encryption.lockNote";
        assert_eq!(app.told_of_locks(), [(None, by_hand)], "{method}");
        let _: Value = app.rpc("lock.lock", json!({}));
        assert!(app.told_of_locks().is_empty(), "{method}: once");
    }
}

/// The app's lock and another notebook hide the draft of a quick capture in its window: a lock by
/// hand after them still tells it to drop that, once.
#[test]
fn a_lock_by_hand_is_told_after_one_that_was_not() {
    for (method, params) in [
        ("lock.lock", json!({})),
        ("vault.close", json!({})),
        ("vault.open", json!({ "path": "/drugi" })),
    ] {
        let mut app = App::with_open_note();
        app.fs.mkdir_p("/drugi");
        app.shell.drain_events();
        let _: Value = app.rpc(method, params);
        assert_eq!(app.told_of_locks(), [(None, false)], "{method}");
        if method == "lock.lock" {
            let _: Value = app.rpc("lock.unlock", json!({ "passphrase": "" }));
        }
        let _: Value = app.rpc("encryption.lockNote", json!({}));
        assert_eq!(app.told_of_locks(), [(None, true)], "{method}");
        let _: Value = app.rpc("encryption.lockNote", json!({}));
        assert!(app.told_of_locks().is_empty(), "{method}: once");
    }
}

/// What Vim's keys took from the note is not put into another one after a lock: neither from a
/// register, nor as the last search, nor by an undo of the change that was being made.
#[test]
fn vim_keeps_nothing_of_the_note_after_a_lock() {
    let locks = [
        ("lock.activity", json!({ "event": "encryptedNotes" })),
        ("encryption.lockNote", json!({ "pageId": NOTE })),
        ("encryption.lockNote", json!({})),
        ("lock.lock", json!({})),
    ];
    let other = "- nic tajnego";
    for (method, params) in locks {
        let name = format!("{method} {params}");
        let mut app = App::with_open_note();
        let secret = format!("{SECRET}\n{SECRET}");
        // A line yanked, a line into "a, a word searched for, and a new line being typed.
        let found = app.vim(&secret, &["y", "y", "\"", "a", "y", "y", "*", "o"]);
        assert_eq!((found.line, found.mode.as_str()), (2, "insert"));
        if method == "lock.activity" {
            app.clock.advance(5 * MINUTE);
        }
        let _: Value = app.rpc(method, params);
        let _: Value = app.rpc("lock.unlock", json!({ "passphrase": "" }));

        let left = app.vim(other, &["Escape"]);
        assert_eq!(left.mode, "normal");
        for keys in [
            &["u"][..],
            &["p"],
            &["\"", "a", "p"],
            &["\"", "/", "p"],
            &["n"],
        ] {
            let answer = app.vim(other, keys);
            assert_eq!(answer.text, other, "{name}: {keys:?}");
            assert!(
                !format!("{answer:?}").contains("Zażółć"),
                "{name}: {keys:?}"
            );
        }
    }
}

/// A window sends Vim the text it still shows. The key that finds the time over, one that comes
/// after it and one that was on its way at a lock by hand leave nothing of it either.
#[test]
fn vim_keeps_nothing_of_a_key_that_comes_after_the_time() {
    let secret = format!("{SECRET}\n{SECRET}");
    let time_over = |app: &mut App| app.clock.advance(5 * MINUTE);
    let locked = |app: &mut App| {
        app.clock.advance(5 * MINUTE);
        app.tick(None);
    };
    let by_hand = |app: &mut App| {
        let _: Value = app.rpc("encryption.lockNote", json!({}));
    };
    let cases = [
        ("finds the time over", Some(NOTE), time_over as fn(&mut App)),
        ("finds the time over, no page", None, time_over),
        ("after the time", Some(NOTE), locked),
        ("after a lock by hand", Some(NOTE), by_hand),
    ];
    for (name, page, lock) in cases {
        for key in ["D", "x", "o", "*"] {
            let mut app = App::with_open_note();
            lock(&mut app);
            // The key itself still works: the window saves what it made of the text.
            let answer = app.vim_in(page, &secret, &[key]);
            assert_eq!(answer.text == secret, key == "*", "{name}: {key}");
            assert_vim_is_empty(&mut app, &format!("{name}: {key}"));
        }
    }
}

/// A key that names no page may come after the lock too. Whose text it is nobody knows, so it stays
/// while the last saves are waited for, and goes with their keys.
#[test]
fn vim_keeps_nothing_of_a_key_without_a_page_once_the_last_saves_are_over() {
    let mut app = App::with_open_note();
    app.clock.advance(5 * MINUTE);
    app.tick(None);
    assert_eq!(app.vim(SECRET, &["D"]).text, "");
    app.clock.advance(SAVE_AFTER_LOCK);
    app.tick(None);
    assert_vim_is_empty(&mut app, "no page");
}

/// What a key brings while the note is open stays: also in one opened again at once, when the keys
/// of another one go.
#[test]
fn vim_keeps_the_text_of_an_open_note() {
    let mut app = App::with_open_note();
    let _: Value = app.rpc(
        "encryption.encryptNote",
        json!({ "pageId": "Zwykła.md", "password": PASSWORD }),
    );
    app.clock.advance(5 * MINUTE);
    app.tick(None);
    app.unlock();
    let cut = app.vim_in(Some(NOTE), SECRET, &["D"]);
    app.clock.advance(SAVE_AFTER_LOCK);
    app.tick(None);
    assert_eq!(app.vim_in(Some(NOTE), &cut.text, &["p"]).text, SECRET);
}

/// Neither a register, the last search and change nor an undo puts the note's text elsewhere.
fn assert_vim_is_empty(app: &mut App, name: &str) {
    let plain = Some("Zwykła.md");
    let other = "- nic tajnego";
    app.vim_in(plain, other, &["Escape"]);
    for keys in [
        &["u"][..],
        &["p"],
        &["\"", "-", "p"],
        &["\"", "/", "p"],
        &["n"],
        &["."],
    ] {
        let answer = app.vim_in(plain, other, keys);
        assert_eq!(answer.text, other, "{name}: {keys:?}");
        assert!(!format!("{answer:?}").contains("ażół"), "{name}: {keys:?}");
    }
}

/// A line cut in a plain note can be put back after a lock, unless Vim was used in a note that was
/// open: its registers do not say what is from where.
#[test]
fn a_lock_leaves_vim_what_is_from_plain_notes_alone() {
    let plain = Some("Strony/Zwykła.md");
    let text = "pierwszy\ndrugi\ntrzeci";
    let lock = |app: &mut App| {
        app.clock.advance(5 * MINUTE);
        app.tick(None);
        assert_eq!(app.locked_events(), 1);
    };
    let mut app = App::with_open_note();
    let cut = app.vim_in(plain, text, &["d", "d"]);
    assert_eq!(cut.text, "drugi\ntrzeci");
    lock(&mut app);
    assert_eq!(
        app.vim_in(plain, &cut.text, &["p"]).text,
        "drugi\npierwszy\ntrzeci"
    );

    for page in [Some(NOTE), None] {
        let mut app = App::with_open_note();
        app.vim_in(page, SECRET, &["y", "y"]);
        // The plain note came last, and its text is over the note's in most places.
        let cut = app.vim_in(plain, text, &["\"", "a", "d", "d"]);
        lock(&mut app);
        for keys in [&["p"][..], &["\"", "0", "p"], &["\"", "a", "p"], &["u"]] {
            let after = app.vim_in(plain, &cut.text, keys);
            assert_eq!(after.text, cut.text, "{page:?} {keys:?}");
        }
    }
}

/// The time of the notes may be over while another one is typed in.
#[test]
fn a_lock_leaves_vim_in_the_mode_somebody_types_in() {
    let lock = |app: &mut App| {
        app.clock.advance(5 * MINUTE);
        app.tick(None);
        assert_eq!(app.locked_events(), 1);
    };
    let mut app = App::with_open_note();
    assert_eq!(app.vim("- nic", &["2", "i"]).mode, "insert");
    lock(&mut app);
    // The insert ends in the text it was typed into, and is undone to it.
    let typed: VimFeedResult = app.rpc(
        "vim.feed",
        json!({ "text": "ą- nic", "line": 0, "column": 1, "key": "Escape" }),
    );
    assert_eq!(
        (typed.mode.as_str(), typed.text.as_str()),
        ("normal", "ąą- nic")
    );
    assert_eq!(app.vim(&typed.text, &["u"]).text, "ą- nic");

    // A selection cannot stay without its text: the next key deletes nothing.
    let mut app = App::with_open_note();
    assert_eq!(app.vim("- nic tajnego", &["v", "w"]).mode, "visual");
    lock(&mut app);
    let after = app.vim("- nic tajnego", &["d"]);
    assert_eq!(
        (after.mode.as_str(), after.text.as_str()),
        ("normal", "- nic tajnego")
    );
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

/// The save of a drawing can be the first request past the time: the notes lock with it, and the
/// drawing goes into its note, whose passage stays encrypted.
#[test]
fn a_drawing_saved_past_the_time_locks_the_notes_and_goes_into_its_note() {
    let mut app = App::with_open_note();
    let _: Value = app.rpc(
        "encryption.encryptInline",
        json!({ "pageId": "Zwykła.md", "text": SECRET, "password": PASSWORD }),
    );
    let text = |app: &App| {
        String::from_utf8(app.fs.file("/vault/Zwykła.md").expect("note")).expect("UTF-8")
    };
    let before = text(&app);
    app.shell.drain_events();
    app.clock.advance(5 * MINUTE);
    let saved: Value = app.rpc(
        "drawing.save",
        json!({
            "path": "assets/Żółw.svg", "onlyNew": true, "insertIntoPageId": "Zwykła.md",
            "width": 200.0, "height": 100.0,
            "elements": [{
                "id": "a", "kind": "rect", "x": 1.0, "y": 2.0, "width": 30.0, "height": 40.0,
                "points": [], "strokeColor": "#112233", "strokeWidth": 2.0,
            }],
        }),
    );
    assert_eq!(saved["insertError"], Value::Null);
    assert_eq!(app.locked_events(), 1);
    assert!(app.fs.file("/vault/assets/Żółw.svg").is_some());
    assert!(!before.contains("gęślą"), "{before}");
    assert_eq!(text(&app), format!("{before}- ![[assets/Żółw.svg]]\n"));
}

/// A page with a passage is on the screen and another device changes the passage again and again:
/// the app opens it with the password it remembers, and nobody uses anything.
#[test]
fn a_passage_that_comes_by_sync_is_no_use() {
    let mut app = App::with_open_note();
    app.clock.advance(4 * MINUTE);
    let password = SecureBytes::from_utf8(PASSWORD);
    let passage = encrypt_fragment("z telefonu", &password, "", false, None).unwrap();
    app.fs.write_file(
        "/vault/Zwykła.md",
        format!("- {passage}\n").as_bytes(),
        None,
    );
    let _: Value = app.rpc("vault.open", json!({ "path": "/vault" }));
    let status: EncryptionStatusResult =
        app.rpc("encryption.status", json!({ "pageId": "Zwykła.md" }));
    assert_eq!(
        status.inline_spans[0].decrypted_text.as_deref(),
        Some("z telefonu")
    );
    app.clock.advance(MINUTE);
    app.tick(None);
    assert_eq!(app.locked_events(), 1);
    assert_eq!(app.page().unlocked, Some(false));
}

/// As a plain note's: `a_command_that_cannot_be_written_leaves_the_blocks_and_the_undo_as_they_were`
/// (editor_outliner.rs).
#[test]
fn a_change_of_an_encrypted_note_that_cannot_be_written_leaves_its_blocks_and_undo_as_they_were() {
    let mut app = App::with_open_note();
    let command = |command: Value| json!({ "pageId": NOTE, "command": command });
    let row = |indent: u32, old: Option<&str>| {
        let instead_of = old.map(|id| json!({ "blockId": id, "reads": "żółw" }));
        command(json!({
            "type": "appendBlock", "text": "żółw", "indent": indent, "insteadOf": instead_of,
        }))
    };
    let saved: EditorStateResult = app.rpc("editor.command", row(0, None));
    let old = saved.focus.clone().expect("the new block").block_id;

    app.fs.set_syncs(true);
    app.fs.set_fail_syncs(true);
    let refused = app.shell.handle_rpc("editor.command", row(1, Some(&old)));
    assert_eq!(refused.unwrap_err().code, "io_error");
    app.fs.set_fail_syncs(false);

    let read: EditorStateResult = app.rpc("editor.open", json!({ "pageId": NOTE }));
    let ids = |state: &EditorStateResult| -> Vec<String> {
        state.blocks.iter().map(|block| block.id.clone()).collect()
    };
    assert_eq!(ids(&read), ids(&saved));
    let moved: EditorStateResult = app.rpc("editor.command", row(1, Some(&old)));
    assert_eq!(moved.source, format!("- {SECRET}\n\t- żółw\n"));
    let undone: EditorStateResult = app.rpc("editor.command", command(json!({ "type": "undo" })));
    assert_eq!(undone.source, saved.source);
}

#[test]
fn a_lock_clears_a_half_typed_vim_command_line_from_an_encrypted_note() {
    for prefix in [":", "/"] {
        for mode in ["time_over", "lock_note", "lock_all", "app_lock"] {
            let mut app = App::with_open_note();
            let typed = app.vim_in(Some(NOTE), SECRET, &[prefix, "t", "a", "j", "n", "e"]);
            assert_eq!(typed.command_buffer, format!("{prefix}tajne"));
            assert_eq!(typed.status_text, format!("{prefix}tajne"));

            match mode {
                "time_over" => {
                    app.clock.advance(5 * MINUTE);
                    app.tick(None);
                    assert_eq!(app.locked_events(), 1);
                }
                "lock_note" => {
                    let _: Value = app.rpc("encryption.lockNote", json!({ "pageId": NOTE }));
                }
                "lock_all" => {
                    let _: Value = app.rpc("encryption.lockNote", json!({}));
                }
                "app_lock" => {
                    let _: Value =
                        app.rpc("lock.configure", json!({ "newPassphrase": "hasło-1234" }));
                    let _: Value = app.rpc("lock.lock", json!({}));
                    let _: Value = app.rpc("lock.unlock", json!({ "passphrase": "hasło-1234" }));
                }
                _ => unreachable!(),
            }

            let after = app.vim_in(Some("Zwykła.md"), "- nic tajnego", &["a"]);
            assert_eq!(
                (after.mode.as_str(), after.command_buffer.as_str()),
                ("insert", ""),
                "prefix={prefix} mode={mode}: command line lingered as {:?}",
                after.command_buffer
            );
            assert_eq!(after.status_text, "-- INSERT --");
        }
    }

    // A keystroke that itself discovers the time is over also leaves no half-typed command line.
    let mut app = App::with_open_note();
    let typed = app.vim_in(Some(NOTE), SECRET, &[":", "w"]);
    assert_eq!(typed.command_buffer, ":w");
    app.clock.advance(5 * MINUTE);
    let after_q = app.vim_in(Some(NOTE), SECRET, &["q"]);
    assert!(
        !after_q.command_buffer.contains(":w"),
        "expected :w to be cleared before handling 'q', got {:?}",
        after_q.command_buffer
    );
    let after = app.vim_in(Some("Zwykła.md"), "- nic tajnego", &["a"]);
    assert_eq!(after.mode, "insert");
    assert_eq!(after.command_buffer, "");
}

#[test]
fn spell_suggest_clears_cached_corrections_on_lock_including_direct_host_calls() {
    struct TempDir(std::path::PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = TempDir(
        std::env::temp_dir().join(format!("brulion-spell-lock-test-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&dir.0);
    std::fs::create_dir_all(&dir.0).unwrap();
    std::fs::write(
        dir.0.join("pl_PL.aff"),
        "SET UTF-8\nTRY aąbcćdeęfghijklłmnńoópqrsśtuvwxyzźż\n",
    )
    .unwrap();
    std::fs::write(dir.0.join("pl_PL.dic"), "2\nkomputer\ntajne\n").unwrap();

    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Sejf.md", format!("- {SECRET}\n").as_bytes(), None);
    let start = jiff::civil::date(2026, 12, 23).at(10, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(start, 1_798_020_000_000));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::<FixedClock>::clone(&clock),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            spell_dictionary_dirs: vec![dir.0.to_string_lossy().into_owned()],
            ..ShellConfig::default()
        },
    );
    let mut app = App { shell, clock, fs };
    let _: Value = app.rpc(
        "encryption.encryptNote",
        json!({ "pageId": "Sejf.md", "password": PASSWORD }),
    );
    app.shell.drain_events();

    let plan_and_expect_compute = |shell: &mut AppShell, word: &str| match shell
        .plan_spell_suggest(json!({ "word": word, "languages": ["pl"] }))
        .unwrap()
    {
        SpellSuggestPlan::Compute(job) => job,
        SpellSuggestPlan::Ready(res) => {
            panic!("expected cache miss for {word:?}, got Ready({res:?})")
        }
    };

    // 1. Populate cache for a word; verify cache hit before lock.
    let job = plan_and_expect_compute(&mut app.shell, "komputrze");
    let found = job.run();
    let res: SpellSuggestResult =
        serde_json::from_value(app.shell.finish_spell_suggest(job, found).unwrap()).unwrap();
    assert!(!res.suggestions.is_empty());
    assert!(matches!(
        app.shell
            .plan_spell_suggest(json!({ "word": "komputrze", "languages": ["pl"] }))
            .unwrap(),
        SpellSuggestPlan::Ready(_)
    ));

    // 2. Advance past expiry WITHOUT calling dispatch_rpc: direct plan_spell_suggest expires secrets
    //    and clears the suggestion cache (returns Compute, not Ready).
    app.clock.advance(5 * MINUTE);
    let job_after_expiry = plan_and_expect_compute(&mut app.shell, "komputrze");
    assert_eq!(app.locked_events(), 1);
    let found_after_expiry = job_after_expiry.run();
    let _ = app
        .shell
        .finish_spell_suggest(job_after_expiry, found_after_expiry)
        .unwrap();

    // 3. Re-unlock, start a suggest job, let the note expire while the job runs, and finish directly:
    //    the stale in-flight job must NOT repopulate the cache.
    app.unlock();
    let in_flight = plan_and_expect_compute(&mut app.shell, "tajnne");
    let in_flight_found = in_flight.run();
    app.clock.advance(5 * MINUTE);
    let _ = app
        .shell
        .finish_spell_suggest(in_flight, in_flight_found)
        .unwrap();
    assert_eq!(app.locked_events(), 1);
    let _ = plan_and_expect_compute(&mut app.shell, "tajnne");

    // 4. Locking a note by hand also clears cached suggestions.
    app.unlock();
    let before_hand = plan_and_expect_compute(&mut app.shell, "komputrze");
    let found_hand = before_hand.run();
    let _ = app
        .shell
        .finish_spell_suggest(before_hand, found_hand)
        .unwrap();
    let _: Value = app.rpc("encryption.lockNote", json!({ "pageId": NOTE }));
    let _ = plan_and_expect_compute(&mut app.shell, "komputrze");
}
