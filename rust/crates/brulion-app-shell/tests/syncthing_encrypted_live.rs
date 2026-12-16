//! An encrypted note (`.mdenc`) edited on two devices that Syncthing keeps in sync — the app's
//! side of `scripts/syncthing-conflict-test.sh` (docs/MANUAL_CHECKS.md had it as a manual check).
//!
//! The script starts two real Syncthing daemons and runs these `#[ignore]` tests against their
//! folders, each time as one device's app: [`encrypted_note_edit_on_device`] writes the note as the
//! app does (the first time `encryption.encryptNote` of a plain note, then `encryption.unlockNote`,
//! `page.write` and `encryption.lockNote`), over the real disk (`StdFs`) with the device state in
//! the device's own app data folder; [`encrypted_conflict_keeps_both_versions`] checks what the
//! app makes of the `*.sync-conflict-*.mdenc` copy Syncthing left: both versions there, each opened
//! with the password to that device's text, listed as a conflict whose versions are never merged
//! as text (a merge of two ciphertexts would destroy both), and resolved by keeping one version:
//! the other moved to `.trash/` as it was. The script itself then looks through every file of
//! both devices for the plaintext.
//!
//! The plaintexts come in environment variables, never in a file: nothing of them may reach the
//! disk but as ciphertext.

use std::path::Path;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use brulion_app_shell::{
    AppShell, ConflictsListResult, ConflictsResolveResult, DeviceStateConfig,
    EncryptionLockNoteResult, EncryptionNoteTransformResult, EncryptionUnlockNoteResult,
    PlatformKind, ShellConfig, UiLanguage,
};
use brulion_crypto::SecureBytes;
use brulion_host::Clock;
use brulion_vault::StdFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// The machine's clock (History stamps, conflict times).
struct SystemClock {
    started: Instant,
}

impl Clock for SystemClock {
    fn now_local(&self) -> jiff::civil::DateTime {
        jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now())
    }

    fn now_utc_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64)
    }

    fn monotonic_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
}

fn env(name: &str) -> String {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => value,
        _ => panic!("{name} is not set (run scripts/syncthing-conflict-test.sh)"),
    }
}

/// One device's app over its Syncthing folder.
fn open_device() -> (AppShell, String) {
    let vault = env("BRULION_SYNCTHING_VAULT_DIR");
    let app_data = env("BRULION_SYNCTHING_APP_DATA_DIR");
    let shell = AppShell::new(
        Arc::new(StdFs::new()),
        Arc::new(SystemClock {
            started: Instant::now(),
        }),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some(vault.clone()),
            device_state: Some(DeviceStateConfig::in_app_data(app_data)),
            ..ShellConfig::default()
        },
    );
    assert_eq!(
        shell.active_vault_path(),
        Some(vault.as_str()),
        "the notebook opened"
    );
    (shell, vault)
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: {e}"))
}

/// The note's text as the app opens it with `password` (and locks it again).
fn unlocked(shell: &mut AppShell, page: &str, password: &str) -> String {
    let opened: EncryptionUnlockNoteResult = rpc(
        shell,
        "encryption.unlockNote",
        json!({ "pageId": page, "password": password }),
    );
    assert!(opened.ok, "{page} did not open: {:?}", opened.error);
    let text = opened.page.expect("the unlocked page").content;
    let locked: EncryptionLockNoteResult =
        rpc(shell, "encryption.lockNote", json!({ "pageId": page }));
    assert!(locked.ok, "{page} was not locked again");
    text
}

/// The file's text opened by `brulion-encryption` itself, without the app.
fn decrypted(path: &Path, password: &str) -> String {
    let file = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{} unreadable: {e}", path.display()));
    let text = brulion_encryption::decrypt_note(&file, &SecureBytes::from_utf8(password))
        .unwrap_or_else(|e| panic!("{} does not decrypt: {e:?}", path.display()));
    text.as_str().to_owned()
}

/// The lines of `text` a file of the vault may not hold in the clear.
fn secret_lines(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|l| l.len() >= 8)
        .collect()
}

/// Writes `BRULION_SYNCTHING_ENC_TEXT` into `BRULION_SYNCTHING_ENC_PAGE` as the device's app does:
/// a note not yet encrypted is written as plain Markdown and encrypted with `encryption.encryptNote`
/// (which purges its plaintext history), an encrypted one is unlocked, rewritten and locked.
#[test]
#[ignore = "requires live Syncthing; run scripts/syncthing-conflict-test.sh"]
fn encrypted_note_edit_on_device() {
    let page = env("BRULION_SYNCTHING_ENC_PAGE");
    let password = env("BRULION_SYNCTHING_ENC_PASSWORD");
    let text = env("BRULION_SYNCTHING_ENC_TEXT");
    let plain_page = page
        .strip_suffix(".mdenc")
        .map(|stem| format!("{stem}.md"))
        .expect("an .mdenc page");
    let vault = env("BRULION_SYNCTHING_VAULT_DIR");
    let encrypted_file = Path::new(&vault).join(&page);

    if encrypted_file.exists() {
        let (mut shell, _) = open_device();
        let before = unlocked(&mut shell, &page, &password);
        assert_ne!(before, text, "the edit changes the note");
        let opened: EncryptionUnlockNoteResult = rpc(
            &mut shell,
            "encryption.unlockNote",
            json!({ "pageId": page, "password": password }),
        );
        assert!(opened.ok);
        shell
            .handle_rpc("page.write", json!({ "pageId": page, "content": text }))
            .unwrap_or_else(|e| panic!("page.write {page}: {e:?}"));
        let locked: EncryptionLockNoteResult =
            rpc(&mut shell, "encryption.lockNote", json!({ "pageId": page }));
        assert!(locked.ok);
    } else {
        // A note the user then encrypts: on disk in the clear until `encryptNote` replaces it.
        let plain_file = Path::new(&vault).join(&plain_page);
        std::fs::create_dir_all(plain_file.parent().expect("a folder")).expect("the note's folder");
        std::fs::write(&plain_file, "- szkic\n").expect("the plain note");
        let (mut shell, _) = open_device();
        shell
            .handle_rpc(
                "page.write",
                json!({ "pageId": plain_page, "content": text }),
            )
            .unwrap_or_else(|e| panic!("page.write {plain_page}: {e:?}"));
        let encrypted: EncryptionNoteTransformResult = rpc(
            &mut shell,
            "encryption.encryptNote",
            json!({ "pageId": plain_page, "password": password, "hint": "trawa" }),
        );
        assert!(encrypted.ok, "the note was not encrypted");
        assert_eq!(encrypted.page_id, page);
        assert!(!plain_file.exists(), "the plain note is gone");
        let locked: EncryptionLockNoteResult =
            rpc(&mut shell, "encryption.lockNote", json!({ "pageId": page }));
        assert!(locked.ok);
    }

    // Read back by a fresh start of the app and by the format's own reader; on disk only ciphertext.
    let (mut shell, _) = open_device();
    assert_eq!(unlocked(&mut shell, &page, &password), text);
    assert_eq!(decrypted(&encrypted_file, &password), text);
    let on_disk = std::fs::read_to_string(&encrypted_file).expect("the encrypted note");
    for line in secret_lines(&text) {
        assert!(
            !on_disk.contains(line),
            "{page} holds a line of its text in the clear"
        );
    }
}

/// After Syncthing met both devices' edits: the note and one `*.sync-conflict-*` copy of it, one
/// holding `BRULION_SYNCTHING_ENC_TEXT_A`, the other `…_B`, both opened with the password, listed
/// by the app as a conflict that it refuses to merge as text.
#[test]
#[ignore = "requires live Syncthing; run scripts/syncthing-conflict-test.sh"]
fn encrypted_conflict_keeps_both_versions() {
    let page = env("BRULION_SYNCTHING_ENC_PAGE");
    let password = env("BRULION_SYNCTHING_ENC_PASSWORD");
    let text_a = env("BRULION_SYNCTHING_ENC_TEXT_A");
    let text_b = env("BRULION_SYNCTHING_ENC_TEXT_B");
    let (mut shell, vault) = open_device();

    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    let ours: Vec<_> = listed.conflicts.iter().filter(|c| c.path == page).collect();
    assert_eq!(
        ours.len(),
        1,
        "one conflict copy of {page}: {:?}",
        listed
            .conflicts
            .iter()
            .map(|c| (&c.path, &c.id))
            .collect::<Vec<_>>()
    );
    let copy = ours[0].id.clone();
    assert!(
        copy.contains(".sync-conflict-") && copy.ends_with(".mdenc"),
        "{copy}"
    );
    // What the conflict view shows of an encrypted note is its ciphertext, never its text.
    for line in secret_lines(&text_a)
        .into_iter()
        .chain(secret_lines(&text_b))
    {
        for shown in [
            &ours[0].local_content,
            &ours[0].remote_content,
            &ours[0].local_preview,
            &ours[0].remote_preview,
        ] {
            assert!(!shown.contains(line), "the conflict list shows the text");
        }
    }

    let original_file = Path::new(&vault).join(&page);
    let copy_file = Path::new(&vault).join(&copy);
    let original_bytes = std::fs::read(&original_file).expect("the note");
    let copy_bytes = std::fs::read(&copy_file).expect("the conflict copy");

    let texts_by_file = [
        unlocked(&mut shell, &page, &password),
        unlocked(&mut shell, &copy, &password),
    ];
    assert_eq!(texts_by_file[0], decrypted(&original_file, &password));
    assert_eq!(texts_by_file[1], decrypted(&copy_file, &password));
    let mut texts = texts_by_file.to_vec();
    texts.sort();
    let mut expected = vec![text_a, text_b];
    expected.sort();
    assert!(
        texts == expected,
        "the note and its conflict copy are not the two devices' versions"
    );

    // Two ciphertexts cannot be merged: "keep both" and a merged text are refused, both files
    // stay as they were.
    for (choice, merged) in [("both", None), ("merged", Some("# scalone\n"))] {
        let mut params = json!({ "conflictId": copy, "choice": choice });
        if let Some(merged) = merged {
            params["mergedContent"] = json!(merged);
        }
        let refused = shell.handle_rpc("conflicts.resolve", params);
        assert!(
            refused.is_err(),
            "conflicts.resolve {choice} of an encrypted note: {refused:?}"
        );
    }
    assert_eq!(std::fs::read(&original_file).unwrap(), original_bytes);
    assert_eq!(std::fs::read(&copy_file).unwrap(), copy_bytes);

    // Keeping one version (this device's): the note untouched, the copy moved to `.trash/` as it
    // was — ciphertext, still opened with the password.
    let kept: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({ "conflictId": copy, "choice": "local" }),
    );
    assert!(kept.resolved, "the copy of {page} was not resolved");
    assert!(!copy_file.exists(), "the copy is still beside the note");
    assert_eq!(std::fs::read(&original_file).unwrap(), original_bytes);
    let trashed: Vec<_> = walk(&Path::new(&vault).join(".trash"))
        .into_iter()
        .filter(|p| std::fs::read(p).is_ok_and(|b| b == copy_bytes))
        .collect();
    assert_eq!(trashed.len(), 1, "the copy is not in the trash as it was");
    assert_eq!(decrypted(&trashed[0], &password), texts_by_file[1]);
    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert!(listed.conflicts.iter().all(|c| c.path != page));
}

/// Every file below `dir`.
fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(walk(&path));
            } else {
                out.push(path);
            }
        }
    }
    out
}
