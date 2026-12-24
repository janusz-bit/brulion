//! Wave 8 end-to-end integration tests over `MemFs` + `FixedClock` covering:
//! - Real cryptographic App Lock (`brulion-applock` + `brulion-crypto` PBKDF2-SHA512 PIN/passphrase
//!   hashing, exponential retry backoff, idle timeout, background lock, `.brulion/state/applock.json`
//!   persistence, a wall clock set back never skipping the wait, and zero plaintext
//!   storage/Debug leakage).
//! - Real `.mdenc` full-note encryption (`brulion-encryption` Meld Encrypt v3.0): encrypt, tree
//!   visibility, zero ciphertext leakage while locked, unlock/edit/re-encrypt, keyring wipe on
//!   `lock.lock`, and permanent decryption back to `.md`.
//! - Real inline `%%🔐...🔐%%` Meld Encrypt fragments: encrypt selection, status inspection,
//!   temporary reveal, keyring reuse, and permanent in-place decryption.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, CleanupScanResult, EditorStateResult, EncryptionDecryptInlineParams,
    EncryptionDecryptInlineResult, EncryptionDecryptNoteParams, EncryptionEncryptInlineParams,
    EncryptionEncryptInlineResult, EncryptionEncryptNoteParams, EncryptionLockNoteResult,
    EncryptionNoteTransformResult, EncryptionStatusResult, EncryptionUnlockNoteParams,
    EncryptionUnlockNoteResult, LockConfigureParams, LockLockResult, LockStatus, LockUnlockParams,
    LockUnlockResult, PageDetail, PageOutlineResult, PlatformKind, SearchQueryResult, ShellConfig,
    ShellEvent, TreeListResult, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn make_clock() -> Arc<FixedClock> {
    let dt = jiff::civil::date(2026, 12, 8).at(10, 0, 0, 0);
    Arc::new(FixedClock::new(dt, 1_796_724_000_000))
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let val = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(val)
        .unwrap_or_else(|e| panic!("failed to decode response for {method}: {e}"))
}

#[test]
fn applock_pin_hashing_exponential_backoff_idle_and_background_autolock() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Start.md", b"- Hello\n", None);
    let clock = make_clock();

    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::<FixedClock>::clone(&clock),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // 1. Configure numeric PIN + idle timeout + lock on background.
    let configured: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({
            "newPassphrase": "4829",
            "idleTimeoutMinutes": 5,
            "lockOnBackground": true,
            "hint": "Four digits"
        }),
    );
    assert!(configured.enabled);
    assert!(configured.configured);
    assert!(configured.pin_configured);
    assert!(!configured.locked);
    assert_eq!(configured.idle_timeout_minutes, 5);
    assert_eq!(configured.auto_lock_minutes, 5);
    assert!(configured.lock_on_background);
    assert_eq!(configured.hint.as_deref(), Some("Four digits"));

    // Verify persisted applock.json stores ONLY salted PBKDF2-SHA512 hash, NEVER plaintext PIN.
    let raw_bytes = fs
        .file("/vault/.brulion/state/applock.json")
        .expect("applock.json must be persisted via VaultFs");
    let raw_text = String::from_utf8(raw_bytes).expect("applock.json is UTF-8");
    assert!(raw_text.contains("pbkdf2-sha512$210000$"));
    assert!(
        !raw_text.contains("4829"),
        "plaintext PIN must NEVER be written to disk"
    );

    // 2. Lock manually, then verify exponential backoff after 5 failed attempts.
    let lock_res: LockLockResult = rpc(&mut shell, "lock.lock", json!({}));
    assert!(lock_res.locked);

    for attempt in 1..=4 {
        let res: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "0000" }));
        assert!(!res.unlocked);
        assert_eq!(res.failed_attempts, attempt);
        assert_eq!(res.retry_after_ms, 0);
        assert!(res.error.is_some());
    }

    // 5th failed attempt triggers 30s backoff.
    let fifth: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "0000" }));
    assert!(!fifth.unlocked);
    assert_eq!(fifth.failed_attempts, 5);
    assert_eq!(fifth.retry_after_ms, 30_000);

    // Even the correct PIN is refused while cooldown is active.
    let blocked: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(!blocked.unlocked);
    assert!(blocked.retry_after_ms > 0);

    // Advance past 30s backoff and unlock with the right PIN.
    clock.advance(31_000);
    let ok: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(ok.unlocked);
    assert_eq!(ok.failed_attempts, 0);
    assert_eq!(ok.retry_after_ms, 0);
    assert!(ok.error.is_none());

    // 3. Idle timeout auto-lock via `lock.activity("tick")`.
    let active_status: LockStatus =
        rpc(&mut shell, "lock.activity", json!({ "event": "activity" }));
    assert!(!active_status.locked);

    clock.advance(4 * 60 * 1000);
    let still_open: LockStatus = rpc(&mut shell, "lock.activity", json!({ "event": "tick" }));
    assert!(!still_open.locked);

    clock.advance(2 * 60 * 1000);
    let idle_locked: LockStatus = rpc(&mut shell, "lock.activity", json!({ "event": "tick" }));
    assert!(idle_locked.locked);

    // Unlock and verify background -> foreground auto-lock.
    let relocked_ok: LockUnlockResult =
        rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(relocked_ok.unlocked);
    let _: LockStatus = rpc(
        &mut shell,
        "lock.activity",
        json!({ "event": "background" }),
    );
    let fg_status: LockStatus = rpc(
        &mut shell,
        "lock.activity",
        json!({ "event": "foreground" }),
    );
    assert!(fg_status.locked);

    // 4. Cold-open a new shell against the same MemFs: policy & hash persist and lock on start.
    let mut reopened = AppShell::new(
        Arc::new(fs.clone()),
        Arc::<FixedClock>::clone(&clock),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    let reopened_status: LockStatus = rpc(&mut reopened, "lock.status", json!({}));
    assert!(reopened_status.pin_configured);
    assert!(reopened_status.locked);
    assert_eq!(reopened_status.idle_timeout_minutes, 5);
    assert!(reopened_status.lock_on_background);
    assert_eq!(reopened_status.hint.as_deref(), Some("Four digits"));

    let unlocked_reopened: LockUnlockResult = rpc(
        &mut reopened,
        "lock.unlock",
        json!({ "passphrase": "4829" }),
    );
    assert!(unlocked_reopened.unlocked);

    // 5. Switch from numeric PIN to a longer passphrase, verifying old PIN is rejected.
    let changed: LockStatus = rpc(
        &mut reopened,
        "lock.configure",
        json!({
            "currentPassphrase": "4829",
            "newPassphrase": "alpha-bravo-pass"
        }),
    );
    assert!(changed.pin_configured);
    let raw_after = String::from_utf8(
        fs.file("/vault/.brulion/state/applock.json")
            .expect("applock.json"),
    )
    .unwrap();
    assert!(!raw_after.contains("alpha-bravo-pass"));

    let _: LockLockResult = rpc(&mut reopened, "lock.lock", json!({}));
    let old_pin_fail: LockUnlockResult = rpc(
        &mut reopened,
        "lock.unlock",
        json!({ "passphrase": "4829" }),
    );
    assert!(!old_pin_fail.unlocked);
    let new_pass_ok: LockUnlockResult = rpc(
        &mut reopened,
        "lock.unlock",
        json!({ "passphrase": "alpha-bravo-pass" }),
    );
    assert!(new_pass_ok.unlocked);

    // 6. Remove PIN completely.
    let disabled: LockStatus = rpc(
        &mut reopened,
        "lock.configure",
        json!({
            "currentPassphrase": "alpha-bravo-pass",
            "removePin": true
        }),
    );
    assert!(!disabled.pin_configured);
    assert!(!disabled.locked);

    // 7. Verify redacted Debug output across every secret-bearing type.
    let secret_needle = "TOP-SECRET-9911";
    let debug_dump = format!(
        "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        LockUnlockParams {
            passphrase: secret_needle.to_string(),
            biometric_verified: false,
        },
        LockConfigureParams {
            current_passphrase: Some(secret_needle.to_string()),
            new_passphrase: Some(secret_needle.to_string()),
            ..LockConfigureParams::default()
        },
        EncryptionUnlockNoteParams {
            page_id: "Secret.mdenc".to_string(),
            password: secret_needle.to_string(),
        },
        EncryptionEncryptNoteParams {
            page_id: "Plain.md".to_string(),
            password: secret_needle.to_string(),
            hint: None,
        },
        EncryptionDecryptNoteParams {
            page_id: "Secret.mdenc".to_string(),
            password: secret_needle.to_string(),
        },
        EncryptionEncryptInlineParams {
            page_id: "Plain.md".to_string(),
            text: secret_needle.to_string(),
            password: secret_needle.to_string(),
            hint: None,
            hidden: Some(true),
            start: None,
            end: None,
        },
        EncryptionDecryptInlineParams {
            page_id: "Plain.md".to_string(),
            span_index: 0,
            password: Some(secret_needle.to_string()),
            permanent: Some(false),
        },
        EncryptionDecryptInlineResult {
            ok: true,
            plaintext: Some(secret_needle.to_string()),
            page: None,
            error: None,
        },
        ShellConfig {
            lock_passphrase: Some(secret_needle.to_string()),
            ..ShellConfig::default()
        },
    );
    assert!(
        !debug_dump.contains(secret_needle),
        "Debug formatting must redact all secrets: {debug_dump}"
    );
}

fn lock_shell(fs: &MemFs, clock: &Arc<FixedClock>) -> AppShell {
    AppShell::new(
        Arc::new(fs.clone()),
        Arc::<FixedClock>::clone(clock),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    )
}

fn stored_last_failure(fs: &MemFs) -> i64 {
    let raw = fs
        .file("/vault/.brulion/state/applock.json")
        .expect("applock.json");
    let json: Value = serde_json::from_slice(&raw).expect("applock.json is JSON");
    json["lastFailureMs"].as_i64().expect("lastFailureMs")
}

#[test]
fn applock_clock_set_back_never_skips_the_wrong_pin_wait() {
    const MINUTE: i64 = 60 * 1000;
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Start.md", "- Zażółć gęślą jaźń\n".as_bytes(), None);
    let clock = make_clock();
    let mut shell = lock_shell(&fs, &clock);
    let _: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "newPassphrase": "4829" }),
    );
    let _: LockLockResult = rpc(&mut shell, "lock.lock", json!({}));
    for _ in 0..5 {
        let res: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "0000" }));
        assert!(!res.unlocked);
    }
    let t0 = stored_last_failure(&fs);

    // The clock is set back a minute: still waiting (the wait starts again), even the right PIN.
    clock.advance(-MINUTE);
    let status: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert!(status.locked);
    assert_eq!(status.retry_after_ms, 30_000);
    let blocked: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(!blocked.unlocked);
    assert_eq!(blocked.retry_after_ms, 30_000);
    assert_eq!(blocked.failed_attempts, 5);
    // The moved anchor is stored at once.
    assert_eq!(stored_last_failure(&fs), t0 - MINUTE);

    // Set back again before every try: never let through.
    for _ in 0..10 {
        clock.advance(20_000);
        clock.advance(-MINUTE);
        let res: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
        assert!(!res.unlocked);
        assert!((1..=30_000).contains(&res.retry_after_ms));
    }
    let lowest = t0 - MINUTE - 10 * 40_000;
    assert_eq!(stored_last_failure(&fs), lowest);

    // A restart with the clock still set back keeps the stored anchor.
    drop(shell);
    let mut shell = lock_shell(&fs, &clock);
    clock.advance(29_999);
    let status: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert!(status.locked);
    assert_eq!(status.failed_attempts, 5);
    assert_eq!(status.retry_after_ms, 1);
    let res: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(!res.unlocked);
    clock.advance(1);
    let ok: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(ok.unlocked);

    // Changing or removing the PIN (unlocked) is throttled the same way.
    for _ in 0..5 {
        let err = shell
            .handle_rpc(
                "lock.configure",
                json!({ "currentPassphrase": "0000", "newPassphrase": "1111" }),
            )
            .expect_err("wrong current PIN");
        assert_eq!(err.code, "invalid_passphrase");
    }
    clock.advance(-MINUTE);
    for params in [
        json!({ "currentPassphrase": "4829", "newPassphrase": "1111" }),
        json!({ "currentPassphrase": "4829", "removePin": true }),
    ] {
        let err = shell
            .handle_rpc("lock.configure", params)
            .expect_err("rate limited after the clock went back");
        assert_eq!(err.code, "rate_limited");
    }
    clock.advance(30_000);
    let changed: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "currentPassphrase": "4829", "newPassphrase": "1111" }),
    );
    assert!(changed.pin_configured);
}

/// Every window shows the lock and opens with it, so each hears of a change whoever made it, and
/// of nothing that left the lock as it was.
#[test]
fn a_change_of_the_app_lock_is_told_once() {
    fn told(shell: &mut AppShell) -> Vec<bool> {
        shell
            .drain_events()
            .into_iter()
            .filter_map(|event| match event {
                ShellEvent::LockChanged { locked } => Some(locked),
                _ => None,
            })
            .collect()
    }

    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Zażółć.md", "- gęślą jaźń\n".as_bytes(), None);
    let clock = make_clock();
    let mut shell = lock_shell(&fs, &clock);
    let _: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "newPassphrase": "4829", "idleTimeoutMinutes": 5, "lockOnBackground": true }),
    );
    assert!(told(&mut shell).is_empty(), "a PIN set locks nothing");

    let _: LockLockResult = rpc(&mut shell, "lock.lock", json!({}));
    assert_eq!(told(&mut shell), [true]);
    let _: LockLockResult = rpc(&mut shell, "lock.lock", json!({}));
    let _: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "0000" }));
    shell
        .handle_rpc("page.read", json!({ "pageId": "Zażółć.md" }))
        .expect_err("locked");
    assert!(told(&mut shell).is_empty(), "still locked");
    let _: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert_eq!(told(&mut shell), [false]);

    // The time the app was not used, and the way back to its window.
    clock.advance(6 * 60 * 1000);
    let _: LockStatus = rpc(&mut shell, "lock.activity", json!({ "event": "tick" }));
    assert_eq!(told(&mut shell), [true]);
    let _: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    let _: LockStatus = rpc(
        &mut shell,
        "lock.activity",
        json!({ "event": "background" }),
    );
    assert_eq!(told(&mut shell), [false]);
    let _: LockStatus = rpc(
        &mut shell,
        "lock.activity",
        json!({ "event": "foreground" }),
    );
    assert_eq!(told(&mut shell), [true]);

    assert_eq!(
        serde_json::to_value(ShellEvent::LockChanged { locked: true }).unwrap(),
        json!({ "type": "lock.changed", "locked": true })
    );
}

/// The notebook opened instead has a PIN of its own (or none), and the windows show what it says.
#[test]
fn opening_a_notebook_with_a_pin_tells_that_the_app_is_locked() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.mkdir_p("/zwykły");
    let clock = make_clock();
    let mut shell = lock_shell(&fs, &clock);
    let _: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "newPassphrase": "4829" }),
    );
    let _: Value = rpc(&mut shell, "vault.open", json!({ "path": "/zwykły" }));
    let _ = shell.drain_events();

    let _: Value = rpc(&mut shell, "vault.open", json!({ "path": "/vault" }));
    let status: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert!(status.locked);
    assert!(
        shell
            .drain_events()
            .contains(&ShellEvent::LockChanged { locked: true })
    );
}

#[test]
fn encrypted_mdenc_note_full_lifecycle_and_zero_ciphertext_leakage() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Tajna notatka.md",
        b"# Tajna\n\n- Poufny wpis: KRYPTON-99\n",
        None,
    );
    let clock = make_clock();

    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::<FixedClock>::clone(&clock),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // 1. Encrypt plain `.md` note into `.mdenc` (Meld Encrypt 3.0).
    let encrypted: EncryptionNoteTransformResult = rpc(
        &mut shell,
        "encryption.encryptNote",
        json!({
            "pageId": "Tajna notatka.md",
            "password": "sekret-123",
            "hint": "Moja podpowiedz"
        }),
    );
    assert!(encrypted.ok);
    assert_eq!(encrypted.page_id, "Tajna notatka.mdenc");
    let detail = encrypted.page.expect("unlocked detail returned");
    assert_eq!(detail.encrypted, Some(true));
    assert_eq!(detail.unlocked, Some(true));
    assert_eq!(detail.encryption_hint.as_deref(), Some("Moja podpowiedz"));
    assert!(detail.content.contains("KRYPTON-99"));

    // Plaintext `.md` is removed permanently; `.mdenc` on disk contains ONLY Meld v3.0 ciphertext.
    assert!(fs.file("/vault/Tajna notatka.md").is_none());
    let disk_text = String::from_utf8(
        fs.file("/vault/Tajna notatka.mdenc")
            .expect(".mdenc must exist on disk"),
    )
    .unwrap();
    assert!(disk_text.contains("\"version\": \"3.0\""));
    assert!(disk_text.contains("Moja podpowiedz"));
    assert!(!disk_text.contains("KRYPTON-99"));
    assert!(!disk_text.contains("sekret-123"));

    // Tree lists the `.mdenc` note cleanly; cleanup ignores it; search NEVER indexes it.
    let tree: TreeListResult = rpc(&mut shell, "tree.list", json!({}));
    let all_pages: Vec<_> = tree.folders.iter().flat_map(|f| f.pages.iter()).collect();
    let enc_ref = all_pages
        .iter()
        .find(|p| p.id == "Tajna notatka.mdenc")
        .expect(".mdenc note appears in tree.list");
    assert_eq!(enc_ref.title, "Tajna notatka");
    assert_eq!(enc_ref.encrypted, Some(true));

    let cleanup: CleanupScanResult = rpc(&mut shell, "cleanup.scan", json!({}));
    assert!(
        !cleanup
            .items
            .iter()
            .any(|item| item.path == "Tajna notatka.mdenc")
    );

    let search: SearchQueryResult = rpc(&mut shell, "search.query", json!({ "query": "KRYPTON" }));
    assert!(search.results.is_empty());

    // 2. Editing an unlocked `.mdenc` note transparently re-encrypts on disk.
    let edited: PageDetail = rpc(
        &mut shell,
        "page.write",
        json!({
            "pageId": "Tajna notatka.mdenc",
            "content": "# Tajna\n\n- Poufny wpis: KRYPTON-99\n- Druga linia: ORION-77\n"
        }),
    );
    assert!(edited.content.contains("ORION-77"));
    let disk_after_edit =
        String::from_utf8(fs.file("/vault/Tajna notatka.mdenc").unwrap()).unwrap();
    assert!(!disk_after_edit.contains("ORION-77"));
    assert!(!disk_after_edit.contains("KRYPTON-99"));

    // 3. Lock the note and verify zero ciphertext leakage across read/editor/outline/write.
    let locked_note: EncryptionLockNoteResult = rpc(
        &mut shell,
        "encryption.lockNote",
        json!({ "pageId": "Tajna notatka.mdenc" }),
    );
    assert!(locked_note.ok);
    assert_eq!(locked_note.keyring_count, 0);

    let locked_read: PageDetail = rpc(
        &mut shell,
        "page.read",
        json!({ "pageId": "Tajna notatka.mdenc" }),
    );
    assert_eq!(locked_read.encrypted, Some(true));
    assert_eq!(locked_read.unlocked, Some(false));
    assert!(locked_read.content.is_empty());
    assert!(locked_read.blocks.is_empty());
    assert_eq!(
        locked_read.encryption_hint.as_deref(),
        Some("Moja podpowiedz")
    );

    let locked_editor: EditorStateResult = rpc(
        &mut shell,
        "editor.open",
        json!({ "pageId": "Tajna notatka.mdenc" }),
    );
    assert!(locked_editor.source.is_empty());
    assert!(locked_editor.blocks.is_empty());

    let locked_outline: PageOutlineResult = rpc(
        &mut shell,
        "page.outline",
        json!({ "pageId": "Tajna notatka.mdenc" }),
    );
    assert!(locked_outline.items.is_empty());

    let write_err = shell
        .handle_rpc(
            "page.write",
            json!({ "pageId": "Tajna notatka.mdenc", "content": "overwrite" }),
        )
        .expect_err("writing locked .mdenc must fail");
    assert_eq!(write_err.code, "note_locked");

    // 4. Unlock fails on wrong password, succeeds on right password.
    let wrong_pw: EncryptionUnlockNoteResult = rpc(
        &mut shell,
        "encryption.unlockNote",
        json!({ "pageId": "Tajna notatka.mdenc", "password": "wrong" }),
    );
    assert!(!wrong_pw.ok);
    assert!(wrong_pw.page.is_none());
    assert!(wrong_pw.error.is_some());

    let right_pw: EncryptionUnlockNoteResult = rpc(
        &mut shell,
        "encryption.unlockNote",
        json!({ "pageId": "Tajna notatka.mdenc", "password": "sekret-123" }),
    );
    assert!(right_pw.ok);
    assert_eq!(right_pw.keyring_count, 1);
    assert!(right_pw.page.as_ref().unwrap().content.contains("ORION-77"));

    // 5. `lock.lock` engages App Lock (gating vault/encryption RPCs) AND wipes the session keyring.
    let _: LockLockResult = rpc(&mut shell, "lock.lock", json!({}));
    let locked_err = shell
        .handle_rpc(
            "encryption.status",
            json!({ "pageId": "Tajna notatka.mdenc" }),
        )
        .expect_err("encryption.status must be blocked while app is locked");
    assert_eq!(locked_err.code, "locked");

    // 6. After unlocking App Lock, verify the session keyring was wiped and permanently decrypt back to `.md`.
    let _: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "" }));
    let status_after_app_lock: EncryptionStatusResult = rpc(
        &mut shell,
        "encryption.status",
        json!({ "pageId": "Tajna notatka.mdenc" }),
    );
    assert!(status_after_app_lock.is_encrypted_note);
    assert!(!status_after_app_lock.is_unlocked);
    assert_eq!(status_after_app_lock.keyring_count, 0);
    let bad_perm: EncryptionNoteTransformResult = rpc(
        &mut shell,
        "encryption.decryptNotePermanently",
        json!({ "pageId": "Tajna notatka.mdenc", "password": "bad" }),
    );
    assert!(!bad_perm.ok);

    let decrypted_perm: EncryptionNoteTransformResult = rpc(
        &mut shell,
        "encryption.decryptNotePermanently",
        json!({ "pageId": "Tajna notatka.mdenc", "password": "sekret-123" }),
    );
    assert!(decrypted_perm.ok);
    assert_eq!(decrypted_perm.page_id, "Tajna notatka.md");
    assert!(fs.file("/vault/Tajna notatka.mdenc").is_none());
    let plain_disk = String::from_utf8(fs.file("/vault/Tajna notatka.md").unwrap()).unwrap();
    assert!(plain_disk.contains("ORION-77"));
}

#[test]
fn inline_meld_encrypt_fragments_encrypt_reveal_and_decrypt_in_place() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let original = "Public line\nSecret token here\nEnd line\n";
    fs.write_file("/vault/Dziennik.md", original.as_bytes(), None);
    let clock = make_clock();

    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::<FixedClock>::clone(&clock),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    let start = original.find("Secret token here").unwrap();
    let end = start + "Secret token here".len();

    // 1. Encrypt inline selection into hidden `%%🔐γ 💡Vault key💡... 🔐%%` fragment.
    let enc_res: EncryptionEncryptInlineResult = rpc(
        &mut shell,
        "encryption.encryptInline",
        json!({
            "pageId": "Dziennik.md",
            "text": "Secret token here",
            "password": "inline-pass",
            "hint": "Vault key",
            "hidden": true,
            "start": start,
            "end": end
        }),
    );
    assert!(enc_res.ok);
    assert!(
        enc_res
            .fragment
            .starts_with("%%\u{1F510}γ \u{1F4A1}Vault key\u{1F4A1}")
    );
    assert!(enc_res.fragment.ends_with(" \u{1F510}%%"));

    let disk_text = String::from_utf8(fs.file("/vault/Dziennik.md").unwrap()).unwrap();
    assert!(disk_text.contains("Public line"));
    assert!(disk_text.contains("End line"));
    assert!(!disk_text.contains("Secret token here"));

    // 2. Status detects the inline span and returns cached decrypted text while keyring is warm.
    let warm_status: EncryptionStatusResult = rpc(
        &mut shell,
        "encryption.status",
        json!({ "pageId": "Dziennik.md" }),
    );
    assert!(!warm_status.is_encrypted_note);
    assert_eq!(warm_status.inline_spans.len(), 1);
    assert_eq!(warm_status.inline_spans[0].version, "v3");
    assert!(warm_status.inline_spans[0].hidden);
    assert_eq!(warm_status.inline_spans[0].hint, "Vault key");
    assert_eq!(
        warm_status.inline_spans[0].decrypted_text.as_deref(),
        Some("Secret token here")
    );

    // 3. Clearing the keyring drops cached decrypted text.
    let cleared: EncryptionLockNoteResult = rpc(&mut shell, "encryption.lockNote", json!({}));
    assert!(cleared.ok);
    assert_eq!(cleared.keyring_count, 0);

    let cold_status: EncryptionStatusResult = rpc(
        &mut shell,
        "encryption.status",
        json!({ "pageId": "Dziennik.md" }),
    );
    assert_eq!(cold_status.inline_spans.len(), 1);
    assert!(cold_status.inline_spans[0].decrypted_text.is_none());

    // 4. Decrypt fails with wrong password, succeeds temporarily with right password.
    let wrong: EncryptionDecryptInlineResult = rpc(
        &mut shell,
        "encryption.decryptInline",
        json!({
            "pageId": "Dziennik.md",
            "spanIndex": 0,
            "password": "nope",
            "permanent": false
        }),
    );
    assert!(!wrong.ok);
    assert!(wrong.plaintext.is_none());

    let revealed: EncryptionDecryptInlineResult = rpc(
        &mut shell,
        "encryption.decryptInline",
        json!({
            "pageId": "Dziennik.md",
            "spanIndex": 0,
            "password": "inline-pass",
            "permanent": false
        }),
    );
    assert!(revealed.ok);
    assert_eq!(revealed.plaintext.as_deref(), Some("Secret token here"));
    assert!(revealed.page.is_none());

    // Disk still keeps the ciphertext after temporary reveal.
    let disk_still_enc = String::from_utf8(fs.file("/vault/Dziennik.md").unwrap()).unwrap();
    assert!(!disk_still_enc.contains("Secret token here"));

    // 5. Permanent in-place decrypt reuses session keyring (no password arg needed!) and restores plaintext.
    let perm: EncryptionDecryptInlineResult = rpc(
        &mut shell,
        "encryption.decryptInline",
        json!({
            "pageId": "Dziennik.md",
            "spanIndex": 0,
            "permanent": true
        }),
    );
    assert!(perm.ok);
    assert_eq!(perm.plaintext.as_deref(), Some("Secret token here"));
    let updated_page = perm.page.expect("permanent inline decrypt returns page");
    assert_eq!(updated_page.content, original);

    let final_status: EncryptionStatusResult = rpc(
        &mut shell,
        "encryption.status",
        json!({ "pageId": "Dziennik.md" }),
    );
    assert!(final_status.inline_spans.is_empty());
}
