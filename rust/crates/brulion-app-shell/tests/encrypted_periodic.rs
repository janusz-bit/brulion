//! Weekly and monthly notes whose page is encrypted (`journals/2026-W52.mdenc`,
//! `journals/2026-12.mdenc`, case/NFD/legacy `.encrypted` spellings): `periodic.list`,
//! `periodic.open`, `page.read`, `page.write`, `page.append`, `editor.command`, and unwritten
//! periods whose encrypted file arrives meanwhile.

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_crypto::SecureBytes;
use brulion_encryption::meld;
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::{Value, json};

const WEEK_ENC: &str = "journals/2026-W52.mdenc";
const WEEK_PLAIN: &str = "journals/2026-W52.md";
const MONTH_ENC: &str = "journals/2026-12.mdenc";
const MONTH_PLAIN: &str = "journals/2026-12.md";
const PASSWORD: &str = "Źdźbło trawy";
const WEEK_TEXT: &str = "- Plan tygodnia: zażółć gęślą jaźń\n";
const MONTH_TEXT: &str = "- Plan miesiąca: ąćęłńóśźż\n";

struct App {
    shell: AppShell,
    fs: MemFs,
}

fn encrypt(text: &str) -> Vec<u8> {
    meld::write_note_file(
        text,
        &SecureBytes::from_utf8(PASSWORD),
        "trawa",
        None,
        1_000,
    )
    .into_bytes()
}

fn app_with(files: &[(&str, Vec<u8>)]) -> App {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    for (path, bytes) in files {
        fs.write_file(&format!("/vault/{path}"), bytes, None);
    }
    // Thursday 2026-12-24 17:30 -> ISO week 2026-W52, month 2026-12.
    let start = jiff::civil::date(2026, 12, 24).at(17, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(start, 1_798_133_400_000));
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
    App { shell, fs }
}

impl App {
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.shell
            .handle_rpc(method, params)
            .unwrap_or_else(|e| panic!("{method}: {e:?}"))
    }

    fn unlock(&mut self, page_id: &str) {
        let done = self.rpc(
            "encryption.unlockNote",
            json!({ "pageId": page_id, "password": PASSWORD }),
        );
        assert_eq!(done["ok"], true, "{done}");
        self.shell.drain_events();
    }

    fn raw(&self, path: &str) -> Vec<u8> {
        self.fs
            .file(&format!("/vault/{path}"))
            .unwrap_or_else(|| panic!("missing {path}"))
    }

    fn decrypted(&self, path: &str) -> String {
        let raw = String::from_utf8(self.raw(path)).expect("UTF-8 ciphertext");
        meld::decrypt_note(&raw, &SecureBytes::from_utf8(PASSWORD))
            .expect("decrypts with password")
            .as_str()
            .to_owned()
    }

    fn assert_nowhere(&self, words: &[&str], what: &str) {
        for path in self.fs.files_below("/") {
            let bytes = self.fs.file(&format!("/{path}")).expect("file");
            for word in words {
                assert!(
                    !bytes.windows(word.len()).any(|w| w == word.as_bytes()),
                    "{what}: “{word}” leaked into {path}"
                );
            }
        }
    }
}

#[test]
fn periodic_list_and_open_return_encrypted_notes() {
    let mut app = app_with(&[
        (WEEK_ENC, encrypt(WEEK_TEXT)),
        (MONTH_ENC, encrypt(MONTH_TEXT)),
    ]);

    for unlocked in [false, true] {
        if unlocked {
            app.unlock(WEEK_ENC);
            app.unlock(MONTH_ENC);
        }
        let listed = app.rpc("periodic.list", json!({}));
        assert_eq!(listed["currentWeekly"]["path"], WEEK_ENC, "{listed}");
        assert_eq!(listed["currentWeekly"]["pageId"], WEEK_ENC, "{listed}");
        assert_eq!(listed["currentWeekly"]["exists"], true, "{listed}");
        assert_eq!(listed["currentMonthly"]["path"], MONTH_ENC, "{listed}");
        assert_eq!(listed["currentMonthly"]["pageId"], MONTH_ENC, "{listed}");
        assert_eq!(listed["currentMonthly"]["exists"], true, "{listed}");
        let weekly_paths: Vec<&str> = listed["weekly"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["path"].as_str())
            .collect();
        let monthly_paths: Vec<&str> = listed["monthly"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["path"].as_str())
            .collect();
        assert_eq!(weekly_paths, vec![WEEK_ENC], "{listed}");
        assert_eq!(monthly_paths, vec![MONTH_ENC], "{listed}");
        assert!(
            !listed.to_string().contains("zażółć"),
            "plaintext leaked in periodic.list"
        );
        assert!(
            !listed.to_string().contains("ąćęłńóśźż"),
            "plaintext leaked in periodic.list"
        );
    }

    let week = app.rpc("periodic.open", json!({ "period": "weekly" }));
    assert_eq!(week["path"], WEEK_ENC);
    assert_eq!(week["pageId"], WEEK_ENC);
    assert_eq!(week["created"], false);

    let month = app.rpc("periodic.open", json!({ "period": "monthly" }));
    assert_eq!(month["path"], MONTH_ENC);
    assert_eq!(month["pageId"], MONTH_ENC);
    assert_eq!(month["created"], false);

    assert_eq!(app.fs.file(&format!("/vault/{WEEK_PLAIN}")), None);
    assert_eq!(app.fs.file(&format!("/vault/{MONTH_PLAIN}")), None);
}

#[test]
fn encrypted_week_and_month_locked_and_unlocked_round_trip() {
    for (period, enc_path, plain_path, initial, locked_word, unlocked_word) in [
        (
            "weekly",
            WEEK_ENC,
            WEEK_PLAIN,
            WEEK_TEXT,
            "zablokowanytydzień",
            "świątecznytydzień",
        ),
        (
            "monthly",
            MONTH_ENC,
            MONTH_PLAIN,
            MONTH_TEXT,
            "zablokowanymiesiąc",
            "grudniowymiesiąc",
        ),
    ] {
        let mut app = app_with(&[(enc_path, encrypt(initial))]);
        let opened = app.rpc("periodic.open", json!({ "period": period }));
        let page_id = opened["pageId"].as_str().expect("pageId").to_owned();
        assert_eq!(page_id, enc_path, "{period}");

        // Locked: read shows lock, writes refuse with note_locked and leave no plain sibling.
        let read_locked = app.rpc("page.read", json!({ "pageId": page_id }));
        assert_eq!(read_locked["encrypted"], true, "{period}: {read_locked}");
        assert_eq!(read_locked["unlocked"], false, "{period}: {read_locked}");
        assert_eq!(read_locked["content"], "", "{period}: {read_locked}");
        let before = app.raw(enc_path);
        for (method, params) in [
            (
                "page.write",
                json!({ "pageId": page_id, "content": format!("- {locked_word}\n") }),
            ),
            (
                "page.append",
                json!({ "pageId": page_id, "text": format!("- {locked_word}") }),
            ),
            (
                "editor.command",
                json!({ "pageId": page_id, "command": { "type": "appendBlock", "text": locked_word } }),
            ),
        ] {
            let err = app.shell.handle_rpc(method, params).expect_err(method);
            assert_eq!(err.code, "note_locked", "{period} {method}: {err:?}");
            assert!(
                err.message.to_lowercase().contains("lock")
                    || err.message.to_lowercase().contains("zablok")
                    || err.message.to_lowercase().contains("odblok"),
                "{period} {method}: error should name the lock: {err:?}"
            );
            assert_eq!(app.raw(enc_path), before, "{period} {method}");
            assert_eq!(
                app.fs.file(&format!("/vault/{plain_path}")),
                None,
                "{period} {method}: plain sibling written"
            );
            app.assert_nowhere(&[locked_word], method);
        }

        // Unlocked: read returns decrypted Polish text; writes update the encrypted file.
        app.unlock(&page_id);
        let read_open = app.rpc("page.read", json!({ "pageId": page_id }));
        assert_eq!(read_open["encrypted"], true, "{period}: {read_open}");
        assert_eq!(read_open["unlocked"], true, "{period}: {read_open}");
        assert_eq!(read_open["content"], initial, "{period}: {read_open}");

        app.rpc(
            "page.append",
            json!({ "pageId": page_id, "text": format!("- dopisane: {unlocked_word}") }),
        );
        let after_append = app.decrypted(&page_id);
        assert!(after_append.contains(unlocked_word), "{after_append}");
        assert_eq!(app.fs.file(&format!("/vault/{plain_path}")), None);
        app.assert_nowhere(&[unlocked_word], "page.append");

        let editor_word = format!("{unlocked_word}-edytor");
        app.rpc(
            "editor.command",
            json!({ "pageId": page_id, "command": { "type": "appendBlock", "text": editor_word } }),
        );
        let after_cmd = app.decrypted(&page_id);
        assert!(after_cmd.contains(&editor_word), "{after_cmd}");
        assert_eq!(app.fs.file(&format!("/vault/{plain_path}")), None);
        app.assert_nowhere(&[&editor_word], "editor.command");

        let write_word = format!("{unlocked_word}-zapis-ąćęłńóśźż");
        let next_content = format!("{after_cmd}- {write_word}\n");
        app.rpc(
            "page.write",
            json!({ "pageId": page_id, "content": next_content }),
        );
        assert_eq!(app.decrypted(&page_id), next_content);
        assert_eq!(app.fs.file(&format!("/vault/{plain_path}")), None);
        app.assert_nowhere(&[&write_word], "page.write");
    }
}

#[test]
fn encrypted_period_variants_case_nfd_and_legacy_ext() {
    for (config, period, arrived, expected, plain_sibling) in [
        (
            "{}",
            "weekly",
            "journals/2026-W52.MDENC",
            "journals/2026-W52.MDENC",
            "journals/2026-W52.md",
        ),
        (
            "{}",
            "weekly",
            "Journals/2026-W52.encrypted",
            "Journals/2026-W52.encrypted",
            "journals/2026-W52.md",
        ),
        (
            r#"{"weeklyFolder": "Świąteczny/Tygodnie"}"#,
            "weekly",
            "S\u{301}wia\u{328}teczny/Tygodnie/2026-W52.mdenc",
            "Świąteczny/Tygodnie/2026-W52.mdenc",
            "Świąteczny/Tygodnie/2026-W52.md",
        ),
        (
            "{}",
            "monthly",
            "journals/2026-12.MDENC",
            "journals/2026-12.MDENC",
            "journals/2026-12.md",
        ),
        (
            "{}",
            "monthly",
            "Journals/2026-12.encrypted",
            "Journals/2026-12.encrypted",
            "journals/2026-12.md",
        ),
        (
            r#"{"monthlyFolder": "Świąteczny/Miesiące"}"#,
            "monthly",
            "S\u{301}wia\u{328}teczny/Miesia\u{328}ce/2026-12.mdenc",
            "Świąteczny/Miesiące/2026-12.mdenc",
            "Świąteczny/Miesiące/2026-12.md",
        ),
    ] {
        let mut app = app_with(&[(".brulion/config.json", config.as_bytes().to_vec())]);
        // Write behind the shell's back, simulating sync arrival before watcher rescan.
        app.fs
            .write_file(&format!("/vault/{arrived}"), &encrypt(WEEK_TEXT), None);

        let opened = app.rpc("periodic.open", json!({ "period": period }));
        assert_eq!(opened["path"], expected, "{arrived}");
        assert_eq!(opened["pageId"], expected, "{arrived}");
        assert_eq!(opened["created"], false, "{arrived}");

        let read = app.rpc("page.read", json!({ "pageId": expected }));
        assert_eq!(read["encrypted"], true, "{arrived}: {read}");
        assert_eq!(read["unlocked"], false, "{arrived}: {read}");
        assert_eq!(app.fs.file(&format!("/vault/{plain_sibling}")), None);
    }
}

#[test]
fn period_opened_before_encrypted_file_arrives_refuses_plain_writes() {
    for (period, plain, enc) in [
        ("weekly", "journals/2026-W53.md", "journals/2026-W53.mdenc"),
        ("monthly", "journals/2027-01.md", "journals/2027-01.mdenc"),
    ] {
        let date = if period == "weekly" {
            "2026-12-30"
        } else {
            "2027-01-15"
        };
        for method in [
            "editor.command",
            "page.write",
            "page.write_with_base",
            "page.append",
        ] {
            let mut app = app_with(&[]);
            let opened = app.rpc("periodic.open", json!({ "period": period, "date": date }));
            assert_eq!(opened["path"], plain);
            let page = app.rpc("page.read", json!({ "pageId": plain }));
            assert_eq!(page["unwritten"], true);

            app.fs
                .write_file(&format!("/vault/{enc}"), &encrypt(WEEK_TEXT), None);

            let (rpc_method, params) = match method {
                "editor.command" => (
                    "editor.command",
                    json!({
                        "pageId": plain,
                        "command": { "type": "appendBlock", "text": "tajneźdźbło" },
                    }),
                ),
                "page.write" => (
                    "page.write",
                    json!({ "pageId": plain, "content": "- tajneźdźbło\n" }),
                ),
                "page.write_with_base" => (
                    "page.write",
                    json!({ "pageId": plain, "content": "- tajneźdźbło\n", "baseContent": "" }),
                ),
                _ => (
                    "page.append",
                    json!({ "pageId": plain, "text": "- tajneźdźbło" }),
                ),
            };
            let err = app
                .shell
                .handle_rpc(rpc_method, params)
                .expect_err(&format!("{period} {method}"));
            assert_eq!(err.code, "note_encrypted", "{period} {method}: {err:?}");
            assert!(err.message.contains(enc), "{period} {method}: {err:?}");
            assert_eq!(
                app.fs.file(&format!("/vault/{plain}")),
                None,
                "{period} {method}"
            );
            app.assert_nowhere(&["tajneźdźbło"], method);
        }
    }
}

#[test]
fn periodic_list_prefers_plain_when_both_exist() {
    let mut app = app_with(&[
        (WEEK_ENC, encrypt(WEEK_TEXT)),
        (WEEK_PLAIN, b"- jawny tydzien\n".to_vec()),
        (MONTH_ENC, encrypt(MONTH_TEXT)),
        (MONTH_PLAIN, b"- jawny miesiac\n".to_vec()),
    ]);
    let listed = app.rpc("periodic.list", json!({}));
    assert_eq!(listed["currentWeekly"]["path"], WEEK_PLAIN);
    assert_eq!(listed["currentMonthly"]["path"], MONTH_PLAIN);
    let weekly_paths: Vec<&str> = listed["weekly"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["path"].as_str())
        .collect();
    let monthly_paths: Vec<&str> = listed["monthly"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["path"].as_str())
        .collect();
    assert_eq!(weekly_paths, vec![WEEK_PLAIN]);
    assert_eq!(monthly_paths, vec![MONTH_PLAIN]);
}
