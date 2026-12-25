//! What the app adds to a day whose journal page is encrypted (`journals/2026-12-24.mdenc`): into
//! that page while it is unlocked, encrypted as the editor saves it, and nowhere while it is
//! locked — the answer names the lock. No plain page appears beside it, and no file of the disk
//! holds a word of what was added.

#[path = "support/sync_after_read.rs"]
mod sync_after_read;

use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, RpcError, ShellConfig, ShellEvent, UiLanguage};
use brulion_crypto::SecureBytes;
use brulion_encryption::meld;
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use serde_json::{Value, json};
use sync_after_read::SyncAfterRead;

const TODAY: &str = "journals/2026-12-24.mdenc";
const PLAIN: &str = "journals/2026-12-24.md";
const TOMORROW: &str = "journals/2026-12-25.md";
const PASSWORD: &str = "Źdźbło trawy";
const DAY: &str = "- Wigilia u babci\r\n- Zażółć gęślą jaźń\r\n";
const PLAN: &str = "tags:: plan-treningowy\n\n- [[Przysiad]] 60 kg 3×5\n";

struct App {
    shell: AppShell,
    clock: Arc<FixedClock>,
    fs: MemFs,
    /// What the shell reads the disk through.
    sync: Arc<SyncAfterRead>,
}

/// `text` encrypted, as any device does it with the password: with a key of its own.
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

/// Thursday 2026-12-24, 17:30, in a notebook whose page of today is `DAY`, encrypted and locked.
fn app(files: &[(&str, &str)]) -> App {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(&format!("/vault/{TODAY}"), &encrypt(DAY), None);
    app_over(fs, files)
}

fn app_over(fs: MemFs, files: &[(&str, &str)]) -> App {
    fs.write_file("/vault/Plan.md", PLAN.as_bytes(), None);
    for (path, text) in files {
        fs.write_file(&format!("/vault/{path}"), text.as_bytes(), None);
    }
    let start = jiff::civil::date(2026, 12, 24).at(17, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(start, 1_798_133_400_000));
    let sync = Arc::new(SyncAfterRead::new(fs.clone()));
    let shell = AppShell::new(
        Arc::<SyncAfterRead>::clone(&sync),
        Arc::<FixedClock>::clone(&clock),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    App {
        shell,
        clock,
        fs,
        sync,
    }
}

impl App {
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.shell
            .handle_rpc(method, params)
            .unwrap_or_else(|e| panic!("{method}: {e:?}"))
    }

    fn unlock(&mut self) {
        let done = self.rpc(
            "encryption.unlockNote",
            json!({ "pageId": TODAY, "password": PASSWORD }),
        );
        assert_eq!(done["ok"], true, "{done}");
        self.shell.drain_events();
    }

    /// Friday 2026-12-25, 8:30.
    fn next_day(&self) {
        self.clock.advance(15 * 3_600_000);
    }

    /// The text of a plain file of the notebook.
    fn text(&self, path: &str) -> String {
        let bytes = self.fs.file(&format!("/vault/{path}"));
        String::from_utf8(bytes.unwrap_or_else(|| panic!("no {path}"))).expect("UTF-8")
    }

    fn encrypted(&self) -> Vec<u8> {
        self.fs
            .file(&format!("/vault/{TODAY}"))
            .expect("the encrypted page")
    }

    /// The day's page, decrypted from what the disk holds.
    fn day(&self) -> String {
        let raw = String::from_utf8(self.encrypted()).expect("UTF-8");
        meld::decrypt_note(&raw, &SecureBytes::from_utf8(PASSWORD))
            .expect("the day opens with its password")
            .as_str()
            .to_owned()
    }

    fn assert_no_plain_page(&self, what: &str) {
        let plain = self.fs.file(&format!("/vault/{PLAIN}"));
        assert_eq!(plain, None, "{what}: {PLAIN} was made");
        let days = self.fs.files_below("/vault/journals");
        let of_today = days.iter().filter(|name| name.contains("24")).count();
        assert_eq!(of_today, 1, "{what}: {days:?}");
    }

    /// No file on the disk holds one of `words`.
    fn assert_nowhere(&self, words: &[&str], what: &str) {
        for path in self.fs.files_below("/") {
            let bytes = self.fs.file(&format!("/{path}")).expect("a file");
            for word in words {
                assert!(
                    !bytes.windows(word.len()).any(|w| w == word.as_bytes()),
                    "{what}: “{word}” is in {path}"
                );
            }
        }
    }
}

/// A writer of a day: the request, what the day ends with after it, and the words of it to look
/// for on the disk.
struct Writer {
    method: &'static str,
    params: Value,
    added: &'static str,
    words: &'static [&'static str],
}

/// Every request that adds to a day by itself.
fn writers() -> Vec<Writer> {
    vec![
        Writer {
            method: "journal.capture",
            params: json!({ "text": "Prezent dla Łucji jutro o 18" }),
            added: "- [ ] Prezent dla Łucji ⏰ 2026-12-25 18:00\r\n",
            words: &["Łucji", "Prezent"],
        },
        Writer {
            method: "tasks.add",
            params: json!({ "text": "Kupić żłobek", "due": "2026-12-25", "journalDate": "2026-12-24" }),
            added: "- [ ] Kupić żłobek 📅 2026-12-25\r\n",
            words: &["żłobek"],
        },
        Writer {
            method: "gym.logSet",
            params: json!({ "exercise": "Podciąganie", "weight": 12.5, "reps": 5 }),
            added: "- Trening #trening\r\n  - [x] [[Podciąganie]] 12,5 kg × 5\r\n",
            words: &["Podciąganie", "12,5 kg"],
        },
        Writer {
            method: "gym.startPlan",
            params: json!({ "planPageId": "Plan.md" }),
            added: "- Plan #trening\r\n  plan:: [[Plan]]\r\n  - [ ] [[Przysiad]] 60 kg 3×5\r\n",
            words: &["plan:: [[Plan]]"],
        },
        Writer {
            method: "gym.logWeight",
            params: json!({ "weight": 81.5, "note": "po świętach" }),
            added: "- 81,5 kg po świętach #waga\r\n",
            words: &["81,5 kg", "świętach"],
        },
        Writer {
            method: "page.append",
            params: json!({ "pageId": TODAY, "text": "- z menu Udostępnij: śledź", "separator": "line" }),
            added: "- z menu Udostępnij: śledź\r\n",
            words: &["śledź"],
        },
        Writer {
            method: "editor.command",
            params: json!({ "pageId": TODAY, "command": { "type": "appendBlock", "text": "z zasobnika: piernik" } }),
            added: "- z zasobnika: piernik\r\n",
            words: &["piernik"],
        },
        Writer {
            method: "qr.receive",
            params: json!({ "text": "numer PIN 4321", "target": "journal" }),
            added: "\r\nnumer PIN 4321",
            words: &["PIN 4321"],
        },
    ]
}

/// A plan started in an encrypted day is ticked off there: its page is the day's encrypted one.
#[test]
fn an_exercise_is_ticked_in_the_encrypted_day() {
    let mut app = app(&[]);
    app.unlock();
    let started = app.rpc("gym.startPlan", json!({ "planPageId": "Plan.md" }));
    let page = started["pageId"].clone();
    assert_eq!(page, TODAY);
    let line = app.day().lines().position(|l| l.contains("[[Przysiad]]"));
    let tick = json!({ "pageId": page, "line": line.expect("the exercise"), "done": true });
    app.rpc("gym.toggleExercise", tick.clone());
    let day = app.day();
    assert!(day.contains("  - [x] [[Przysiad]] 60 kg 3×5"), "{day}");
    app.assert_no_plain_page("ticked");
    app.assert_nowhere(&["Przysiad]] 60 kg 3×5 ✅", "- [x]"], "ticked");

    app.rpc("encryption.lockNote", json!({ "pageId": TODAY }));
    let before = app.encrypted();
    let refused = app
        .shell
        .handle_rpc("gym.toggleExercise", tick)
        .unwrap_err();
    assert_eq!(refused.code, "note_locked");
    assert_eq!(app.encrypted(), before);
}

/// A scanned text goes to the day's note, whatever its file is called.
#[test]
fn a_scanned_text_makes_no_second_page_of_the_day() {
    let config = r#"{ "journalFileFormat": "yyyy_MM_dd" }"#;
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let day = "journals/2026_12_24.md";
    let mut app = app_over(fs, &[(".brulion/config.json", config), (day, "- jawne\n")]);
    let params = json!({ "text": "Zeskanowane źdźbło", "target": "journal" });
    let saved = app.rpc("qr.receive", params);
    assert_eq!(saved["path"], day);
    assert_eq!(saved["title"], "2026_12_24");
    assert_eq!(app.text(day), "- jawne\n\nZeskanowane źdźbło");
    assert_eq!(app.fs.files_below("/vault/journals"), ["2026_12_24.md"]);
}

/// An imported day is no page beside the encrypted one: it is skipped, and the warning names it.
#[test]
fn an_import_makes_no_plain_page_beside_the_encrypted_day() {
    for dry_run in [true, false] {
        let mut app = app(&[]);
        let content = |text: &str| brulion_crypto::encode_base64(text.as_bytes());
        let res = app.rpc(
            "io.importFiles",
            json!({
                "importerId": "logseq",
                "dryRun": dry_run,
                "files": [
                    { "path": "logseq/config.edn", "contentBase64": content("{}") },
                    { "path": "journals/2026_12_24.md", "contentBase64": content("- tajne z Logseq\n") },
                    { "path": "journals/2026_12_23.md", "contentBase64": content("- jawne z Logseq\n") },
                ],
            }),
        );
        let warnings = res["warnings"].to_string();
        assert!(warnings.contains(TODAY), "{dry_run}: {res}");
        assert_eq!(res["skipped"], 1, "{dry_run}: {res}");
        assert_eq!(res["importedPages"], 1, "{dry_run}: {res}");
        app.assert_no_plain_page("imported");
        app.assert_nowhere(&["tajne z Logseq"], "imported");
    }
}

#[test]
fn an_unlocked_day_takes_what_is_added_and_stays_encrypted() {
    for w in writers() {
        let mut app = app(&[]);
        app.unlock();
        let before = app.encrypted();

        app.rpc(w.method, w.params);

        assert_eq!(app.day(), format!("{DAY}{}", w.added), "{}", w.method);
        assert_ne!(app.encrypted(), before, "{}", w.method);
        app.assert_no_plain_page(w.method);
        app.assert_nowhere(w.words, w.method);
        app.assert_nowhere(&["Wigilia", "Zażółć"], w.method);
        let told = app.shell.drain_events();
        assert!(
            told.iter()
                .any(|e| matches!(e, ShellEvent::VaultChanged { .. })),
            "{}: the windows hear of it: {told:?}",
            w.method
        );
        // The open page shows it.
        let page = app.rpc("page.read", json!({ "pageId": TODAY }));
        assert_eq!(page["content"], app.day(), "{}", w.method);
    }
}

/// The index, which reminders come from, never has the text of an encrypted page: whoever adds a
/// reminder to one is told that it will not ring.
#[test]
fn a_reminder_that_will_not_ring_is_told() {
    let warnings = |app: &mut App| -> Vec<String> {
        let events = app.shell.drain_events();
        let told = events.into_iter().filter_map(|event| match event {
            ShellEvent::Toast { message, .. } => Some(message),
            _ => None,
        });
        told.collect()
    };
    let silent = ["Strona „2026-12-24” jest zaszyfrowana, więc przypomnienie nie zadzwoni."];
    let with_reminder = [
        ("journal.capture", json!({ "text": "Prezent jutro o 18" })),
        (
            "tasks.add",
            json!({ "text": "Prezent", "reminder": "2026-12-25 18:00", "alarm": true }),
        ),
        (
            "widgets.applyInbox",
            json!({ "actionsJson": r#"[{"id":"a1","kind":"task","text":"Prezent","date":"2026-12-25","time":"18:00"}]"# }),
        ),
        (
            "page.append",
            json!({ "pageId": TODAY, "text": "- [ ] Prezent ⏰ 2026-12-25 18:00", "separator": "line" }),
        ),
        (
            "qr.receive",
            json!({ "text": "- [ ] Prezent ⏰ 2026-12-25 18:00", "target": "journal" }),
        ),
    ];
    for (method, params) in with_reminder {
        let mut encrypted = app(&[]);
        encrypted.unlock();
        encrypted.rpc(method, params.clone());
        assert_eq!(warnings(&mut encrypted), silent, "{method}");
        // On a plain page it rings.
        let mut plain = app(&[(PLAIN, "- jawne\n")]);
        let _ = plain.shell.drain_events();
        let mut params = params;
        if params.get("pageId").is_some() {
            params["pageId"] = json!(PLAIN);
        }
        plain.rpc(method, params);
        assert_eq!(warnings(&mut plain), [""; 0], "{method}");
    }
    let mut app = app(&[]);
    app.unlock();
    app.rpc("journal.capture", json!({ "text": "Prezent w piątek" }));
    app.rpc("tasks.add", json!({ "text": "Prezent" }));
    assert_eq!(warnings(&mut app), [""; 0], "no reminder was added");
}

#[test]
fn a_locked_day_takes_nothing_and_the_answer_names_the_lock() {
    for w in writers() {
        let mut app = app(&[]);
        let _ = app.shell.drain_events();
        let before = app.encrypted();

        let refused: RpcError = app
            .shell
            .handle_rpc(w.method, w.params)
            .expect_err(w.method);

        assert_eq!(refused.code, "note_locked", "{}: {refused:?}", w.method);
        assert_eq!(
            refused.message,
            "Strona „2026-12-24” jest zaszyfrowana i zablokowana. Odblokuj ją, a potem spróbuj \
             ponownie.",
            "{}",
            w.method
        );
        assert_eq!(app.encrypted(), before, "{}", w.method);
        app.assert_no_plain_page(w.method);
        app.assert_nowhere(w.words, w.method);
        assert!(
            !app.shell
                .drain_events()
                .iter()
                .any(|e| matches!(e, ShellEvent::VaultChanged { .. })),
            "{}: nothing changed",
            w.method
        );
    }
}

/// A sync brings another version of the page between the read and the write: what the other device
/// added stays, and what is added here goes after it.
#[test]
fn a_version_that_comes_between_read_and_write_is_kept() {
    let file = format!("/vault/{TODAY}");
    let phone = format!("{DAY}- wpis z telefonu\r\n");
    for w in writers() {
        let mut app = app(&[]);
        app.unlock();
        let (at, bytes) = (file.clone(), encrypt(&phone));
        app.sync.after_reads(&file, 1, move |fs| {
            assert!(fs.write_file(&at, &bytes, None));
        });
        app.rpc(w.method, w.params);
        assert!(app.sync.is_done(), "{}", w.method);
        assert_eq!(app.day(), format!("{phone}{}", w.added), "{}", w.method);
    }

    // A text for the whole page was made of the one it had: the window joins the two.
    let mut app = app(&[]);
    app.unlock();
    for (method, params) in [
        (
            "page.write",
            json!({ "pageId": TODAY, "content": "- całkiem inaczej\n", "baseContent": DAY }),
        ),
        (
            "editor.command",
            json!({ "pageId": TODAY, "command": { "type": "replaceSource", "source": "- całkiem inaczej\n" } }),
        ),
    ] {
        app.fs.write_file(&file, &encrypt(DAY), None);
        let (at, bytes) = (file.clone(), encrypt(&phone));
        app.sync.after_reads(&file, 1, move |fs| {
            assert!(fs.write_file(&at, &bytes, None));
        });
        let refused = app.shell.handle_rpc(method, params).expect_err(method);
        assert_eq!(refused.code, "conflict", "{method}: {refused:?}");
        let conflict = refused.conflict.expect("the text of now");
        assert_eq!(conflict.current_content, phone, "{method}");
        assert_eq!(app.day(), phone, "{method}");
    }
}

/// A page that is written again at every look is given up on, with nothing written over it.
#[test]
fn a_page_that_keeps_changing_is_left_alone() {
    let file = format!("/vault/{TODAY}");
    for w in writers() {
        let mut app = app(&[]);
        app.unlock();
        let (at, mut n) = (file.clone(), 0);
        app.sync.after_reads(&file, 100, move |fs| {
            n += 1;
            let text = format!("{DAY}- wersja {n}\r\n");
            assert!(fs.write_file(&at, &encrypt(&text), None));
        });
        let refused = app
            .shell
            .handle_rpc(w.method, w.params)
            .expect_err(w.method);
        assert_eq!(refused.code, "conflict", "{}: {refused:?}", w.method);
        let day = app.day();
        assert!(day.starts_with(&format!("{DAY}- wersja ")), "{day}");
        app.assert_nowhere(w.words, w.method);
    }
}

/// A plain day that another device encrypts while something is added to it: its text does not come
/// back in plain beside the encrypted page.
#[test]
fn a_day_encrypted_between_read_and_write_does_not_come_back() {
    let plain = format!("/vault/{PLAIN}");
    let encrypted = format!("/vault/{TODAY}");
    let of_the_app = ["page.append", "editor.command"];
    for w in writers()
        .into_iter()
        .filter(|w| !of_the_app.contains(&w.method))
    {
        let fs = MemFs::new();
        fs.mkdir_p("/vault");
        let mut app = app_over(fs, &[(PLAIN, DAY)]);
        let (from, to) = (plain.clone(), encrypted.clone());
        app.sync.after_reads(&plain, 1, move |fs| {
            assert!(fs.remove_file(&from));
            assert!(fs.write_file(&to, &encrypt(DAY), None));
        });
        let refused = app
            .shell
            .handle_rpc(w.method, w.params)
            .expect_err(w.method);
        assert_eq!(refused.code, "note_locked", "{}: {refused:?}", w.method);
        app.assert_no_plain_page(w.method);
        assert_eq!(app.day(), DAY, "{}", w.method);
        app.assert_nowhere(w.words, w.method);
    }
}

/// The same for a text shared into the day's plain note.
#[test]
fn an_append_to_a_day_that_gets_encrypted_does_not_bring_it_back() {
    // (After the first read, or the second.)
    for skipped in 0..2 {
        let fs = MemFs::new();
        fs.mkdir_p("/vault");
        let mut app = app_over(fs, &[(PLAIN, DAY)]);
        let plain = format!("/vault/{PLAIN}");
        let (from, to) = (plain.clone(), format!("/vault/{TODAY}"));
        let mut left = skipped;
        app.sync.after_reads(&plain, skipped + 1, move |fs| {
            if left > 0 {
                left -= 1;
                return;
            }
            assert!(fs.remove_file(&from));
            assert!(fs.write_file(&to, &encrypt(DAY), None));
        });
        let params = json!({ "pageId": PLAIN, "text": "- śledź", "separator": "line" });
        app.shell
            .handle_rpc("page.append", params)
            .expect_err("page.append");
        app.assert_no_plain_page("page.append");
        assert_eq!(app.day(), DAY);
        app.assert_nowhere(&["śledź"], "page.append");
    }
}

/// The versions before are kept as they were on the disk, encrypted, also those the notebook met
/// when it was opened: the vault reads no such file by itself.
#[test]
fn a_changed_page_has_its_versions_in_the_history() {
    let mut app = app(&[]);
    let first = app.encrypted();
    app.unlock();
    app.rpc("journal.capture", json!({ "text": "Pierwsza zmiana" }));
    let second = app.encrypted();
    app.clock.advance(3_600_000);
    app.rpc(
        "editor.command",
        json!({ "pageId": TODAY, "command": { "type": "appendBlock", "text": "Druga zmiana" } }),
    );

    let listed = app.rpc("history.list", json!({ "pageId": TODAY }));
    let ids = listed["entries"].as_array().expect("versions").iter();
    let kept: Vec<Value> = ids
        .map(|entry| {
            let version = json!({ "pageId": TODAY, "snapshotId": entry["id"] });
            app.rpc("history.read", version)["content"].clone()
        })
        .collect();
    let as_on_disk = |bytes: Vec<u8>| Value::from(String::from_utf8(bytes).expect("UTF-8"));
    assert_eq!(kept, [as_on_disk(second), as_on_disk(first)]);
    app.assert_nowhere(&["Wigilia", "zmiana"], "the history");
}

/// A mark at the start of the file, which Windows' Notepad writes, is there once afterwards.
#[test]
fn a_byte_order_mark_stays_alone() {
    let mut app = app_over(MemFs::new(), &[(PLAIN, "\u{feff}- jawne\r\n")]);
    app.rpc("journal.capture", json!({ "text": "Prezent" }));
    let day = app.fs.file(&format!("/vault/{PLAIN}")).expect("the day");
    assert_eq!(
        String::from_utf8(day).unwrap(),
        "\u{feff}- jawne\r\n- Prezent\r\n"
    );
}

/// Where the note of a day is, is asked with every key of the calendar and by every widget: the
/// disk is not asked about each of the notes there are.
#[test]
fn a_day_without_a_note_asks_the_disk_little() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    let mut day = jiff::civil::date(2020, 1, 1);
    for _ in 0..2000 {
        fs.write_file(&format!("/vault/journals/{day}.md"), b"- a\n", None);
        day = day.tomorrow().unwrap();
    }
    let mut app = app_over(fs, &[]);
    app.rpc("journal.dayPage", json!({ "date": "2026-12-24" }));
    app.sync.questions();
    for (method, params) in [
        ("journal.dayPage", json!({ "date": "2026-12-24" })),
        ("widgets.snapshot", json!({ "locked": false })),
    ] {
        app.rpc(method, params);
        let asked = app.sync.questions();
        assert!(asked < 200, "{method}: the disk was asked {asked} times");
    }
}

/// A file system that ignores letter case (macOS, Windows), with the folder as another device
/// spelled it: the page is unlocked and written to under the one name.
#[test]
fn a_day_in_a_folder_of_another_letter_case_opens_and_takes() {
    let fs = MemFs::new();
    fs.set_case_insensitive(true);
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Journals/2026-12-24.mdenc", &encrypt(DAY), None);
    let mut app = app_over(fs, &[]);
    let day = app.rpc("journal.dayPage", json!({ "date": "2026-12-24" }));
    assert_eq!(day["pageId"], "Journals/2026-12-24.mdenc");
    let done = app.rpc(
        "encryption.unlockNote",
        json!({ "pageId": day["pageId"], "password": PASSWORD }),
    );
    assert_eq!(done["ok"], true);
    let captured = app.rpc("journal.capture", json!({ "text": "Prezent" }));
    assert_eq!(captured["path"], "Journals/2026-12-24.mdenc");
    assert_eq!(app.day(), format!("{DAY}- Prezent\r\n"));
}

/// A window that starts behind the app's lock is told that today is encrypted, and no more.
#[test]
fn a_locked_app_tells_that_today_is_encrypted() {
    let mut app = app(&[]);
    assert_eq!(app.rpc("app.bootstrap", json!({}))["todayEncrypted"], true);
    app.rpc(
        "lock.configure",
        json!({ "enabled": true, "passphrase": "4829" }),
    );
    app.rpc("lock.lock", json!({}));
    let boot = app.rpc("app.bootstrap", json!({}));
    assert_eq!(boot["todayEncrypted"], true);
    assert!(!boot.to_string().contains("Wigilia"));

    let mut plain = app_over(MemFs::new(), &[(PLAIN, "- jawne\n")]);
    let boot = plain.rpc("app.bootstrap", json!({}));
    assert_eq!(boot.get("todayEncrypted"), None);
}

/// Locked by hand again, and by its time: the host asks for a capture without a request, which
/// would have found the time over.
#[test]
fn a_day_that_got_locked_takes_nothing_more() {
    let mut by_hand = app(&[]);
    by_hand.unlock();
    by_hand.rpc("encryption.lockNote", json!({ "pageId": TODAY }));
    let refused = by_hand
        .shell
        .quick_capture("Prezent dla Łucji")
        .unwrap_err();
    assert_eq!(refused.code, "note_locked");
    assert_eq!(by_hand.day(), DAY);

    let mut by_time = app(&[]);
    by_time.rpc(
        "settings.set",
        json!({ "patch": { "encryptionKeyTimeoutMinutes": 1 } }),
    );
    by_time.unlock();
    by_time.clock.advance(60_000);
    let refused = by_time
        .shell
        .quick_capture("Prezent dla Łucji")
        .unwrap_err();
    assert_eq!(refused.code, "note_locked");
    assert_eq!(by_time.day(), DAY);
    by_time.assert_no_plain_page("time over");
}

#[test]
fn what_the_widgets_took_down_waits_until_the_day_is_unlocked() {
    let mut app = app(&[]);
    let inbox = json!({
        "vault": "/vault",
        "actionsJson": r#"[
            {"id":"a1","kind":"task","text":"Zadzwonić do Zośki","date":"2026-12-24"},
            {"id":"a2","kind":"note","text":"Żółta notatka"}
        ]"#,
    });

    let locked = app.rpc("widgets.applyInbox", inbox.clone());
    // The device removes only what is named in `appliedIds` from its queue.
    assert_eq!(locked["appliedIds"], json!([]));
    assert_eq!(locked["failedIds"], json!(["a1", "a2"]));
    assert_eq!(locked["modifiedPaths"], json!([]));
    let message = locked["message"].as_str().expect("a message");
    assert!(message.contains("zaszyfrowana i zablokowana"), "{message}");
    assert_eq!(app.day(), DAY);
    app.assert_no_plain_page("locked");
    app.assert_nowhere(&["Zośki", "Żółta"], "locked");

    app.unlock();
    let saved = app.rpc("widgets.applyInbox", inbox);
    assert_eq!(saved["appliedIds"], json!(["a1", "a2"]));
    assert_eq!(saved["failedIds"], json!([]));
    assert_eq!(saved["modifiedPaths"], json!([TODAY]));
    assert_eq!(
        app.day(),
        format!("{DAY}- [ ] Zadzwonić do Zośki 📅 2026-12-24\r\n- Żółta notatka\r\n")
    );
    app.assert_no_plain_page("unlocked");
    app.assert_nowhere(&["Zośki", "Żółta"], "unlocked");
}

/// An entry of the evening of the 24th, drained when the app is opened the next morning: it belongs to
/// the page it was refused by, which is still locked, and not to the plain page of the 25th.
#[test]
fn what_the_widgets_took_down_belongs_to_its_encrypted_day_after_midnight() {
    let evening = json!({ "id": "w-1", "kind": "note", "text": "Prezent dla Łucji", "added": "2026-12-24T21:40" });
    let morning = json!({ "id": "w-2", "kind": "note", "text": "Świąteczne śniadanie", "added": "2026-12-25T08:05" });
    let inbox = |entries: &[&Value]| json!({ "vault": "/vault", "actionsJson": json!(entries).to_string() });
    let mut app = app(&[]);
    let refused = app.rpc("widgets.applyInbox", inbox(&[&evening]));
    assert_eq!(refused["failedIds"], json!(["w-1"]));

    app.next_day();
    let locked = app.rpc("widgets.applyInbox", inbox(&[&evening]));
    assert_eq!(locked["appliedIds"], json!([]));
    assert_eq!(locked["failedIds"], json!(["w-1"]));
    assert_eq!(locked["modifiedPaths"], json!([]));
    let message = locked["message"].as_str().expect("a message");
    assert!(message.contains("„2026-12-24”"), "{message}");
    assert_eq!(app.fs.file(&format!("/vault/{TOMORROW}")), None);

    // One of today does not wait with it.
    let both = app.rpc("widgets.applyInbox", inbox(&[&evening, &morning]));
    assert_eq!(both["applied"], 1);
    assert_eq!(both["failed"], 1);
    assert_eq!(both["appliedIds"], json!(["w-2"]));
    assert_eq!(both["failedIds"], json!(["w-1"]));
    // It is still said what the other one waits for.
    assert_eq!(both["lockedMessage"], locked["message"]);
    assert_eq!(both["modifiedPaths"], json!([TOMORROW]));
    assert_eq!(app.text(TOMORROW), "- Świąteczne śniadanie\n");
    app.assert_nowhere(&["Łucji"], "the 24th is locked");

    app.unlock();
    let saved = app.rpc("widgets.applyInbox", inbox(&[&evening]));
    assert_eq!(saved["appliedIds"], json!(["w-1"]));
    assert_eq!(saved["modifiedPaths"], json!([TODAY]));
    assert_eq!(saved["lockedMessage"], Value::Null);
    assert_eq!(app.day(), format!("{DAY}- Prezent dla Łucji\r\n"));
    assert_eq!(app.text(TOMORROW), "- Świąteczne śniadanie\n");
    app.assert_no_plain_page("unlocked");
    app.assert_nowhere(&["Łucji"], "unlocked");
}

/// Entries go into today's page as ever when the day they were taken down on has no encrypted page
/// (any more), and when it is not known: `added` is what another program wrote. None is lost.
#[test]
fn an_entry_whose_day_is_not_encrypted_goes_to_today() {
    let apply = |app: &mut App, added: &Value| {
        let entry =
            json!([{ "id": "w-1", "kind": "note", "text": "Żółta notatka", "added": added }]);
        app.next_day();
        app.rpc(
            "widgets.applyInbox",
            json!({ "vault": "/vault", "actionsJson": entry.to_string() }),
        )
    };
    let evening = json!("2026-12-24T21:40");
    let assert_is_in_tomorrow = |app: &App, saved: &Value, what: &str| {
        assert_eq!(saved["appliedIds"], json!(["w-1"]), "{what}");
        assert_eq!(saved["modifiedPaths"], json!([TOMORROW]), "{what}");
        assert_eq!(app.text(TOMORROW), "- Żółta notatka\n", "{what}");
    };

    // The page was deleted.
    let mut gone = app(&[]);
    gone.fs.remove_file(&format!("/vault/{TODAY}"));
    let saved = apply(&mut gone, &evening);
    assert_is_in_tomorrow(&gone, &saved, "gone");

    // It was decrypted for good, or has a plain page beside it, which is the day's then.
    let mut decrypted = app(&[]);
    let done = decrypted.rpc(
        "encryption.decryptNotePermanently",
        json!({ "pageId": TODAY, "password": PASSWORD }),
    );
    assert_eq!(done["ok"], true, "{done}");
    let saved = apply(&mut decrypted, &evening);
    assert_is_in_tomorrow(&decrypted, &saved, "decrypted");
    assert_eq!(decrypted.text(PLAIN), DAY);
    let mut both = app(&[(PLAIN, "- jawne\n")]);
    let saved = apply(&mut both, &evening);
    assert_is_in_tomorrow(&both, &saved, "both files");
    assert_eq!(both.text(PLAIN), "- jawne\n");

    let odd = [
        json!(null),
        json!(""),
        json!(20_261_224),
        json!("wczoraj"),
        json!("żółć-żółć-żółć"),
        json!("2026-13-40T21:40"),
        json!("T21:40"),
        json!("2026-12-2"),
        json!({ "day": 24 }),
    ];
    for added in odd {
        let mut app = app(&[]);
        let saved = apply(&mut app, &added);
        assert_is_in_tomorrow(&app, &saved, &added.to_string());
    }
}

/// The widgets write into the day's file themselves when the app is not running: they are told the
/// encrypted file, which is no Markdown one, so they leave the entry to the app
/// (`JournalAppend.appendToFile`).
#[test]
fn the_widgets_are_told_that_the_day_is_no_plain_page() {
    let mut app = app(&[("templates/journal.md", "# {{date}}\n")]);
    let res = app.rpc("widgets.snapshot", json!({}));
    let snapshot: Value =
        serde_json::from_str(res["snapshotJson"].as_str().expect("JSON")).expect("JSON");
    let days = &snapshot["capture"]["days"];
    assert_eq!(days[0]["path"], TODAY);
    assert_eq!(days[0]["exists"], true);
    assert_eq!(days[1]["path"], "journals/2026-12-25.md");
    assert_eq!(days[1]["exists"], false);
}

#[test]
fn the_added_task_is_answered_though_the_list_never_has_it() {
    let mut app = app(&[("Dom.md", "- [ ] Jawne zadanie\n")]);
    app.unlock();
    let added = app.rpc("tasks.add", json!({ "text": "Kupić żłobek" }));
    assert_eq!(added["task"]["text"], "Kupić żłobek", "{added}");
    assert_eq!(added["task"]["pageId"], TODAY);
    assert_eq!(added["task"]["id"], format!("{TODAY}#L2"));
    let list = app.rpc("tasks.list", json!({ "filter": "all" }));
    let text = list.to_string();
    assert!(text.contains("Jawne zadanie"), "{text}");
    assert!(!text.contains("żłobek"), "{text}");
}

/// A page chosen for the task (`pageId`) can be an encrypted one, too: its file is no plain text a
/// line could go behind.
#[test]
fn a_task_for_an_encrypted_page_goes_into_its_text() {
    let mut app = app(&[]);
    let params = json!({ "text": "Kupić żłobek", "pageId": TODAY });
    let refused = app
        .shell
        .handle_rpc("tasks.add", params.clone())
        .expect_err("locked");
    assert_eq!(refused.code, "note_locked");
    app.unlock();
    app.rpc("tasks.add", params);
    assert_eq!(app.day(), format!("{DAY}- [ ] Kupić żłobek\r\n"));
}

/// The form of a set is not opened for a day that would refuse what is typed into it.
#[test]
fn the_form_of_a_set_is_not_asked_for_a_locked_day() {
    let mut app = app(&[]);
    let ask = json!({ "extension": "silownia", "id": "quick-log-set", "slot": "sidebar" });
    let refused = app
        .shell
        .handle_rpc("extensions.activateContribution", ask.clone())
        .expect_err("locked");
    assert_eq!(refused.code, "note_locked", "{refused:?}");
    app.unlock();
    let asked = app.rpc("extensions.activateContribution", ask);
    assert!(asked["question"].is_object(), "{asked}");
}

/// Today stands in the journal as its encrypted page: its text only there, and what is typed for
/// today goes to it.
#[test]
fn the_journal_leads_to_the_encrypted_page() {
    let mut app = app(&[("journals/2026-12-23.md", "- wczoraj\n")]);
    for open in [false, true] {
        if open {
            app.unlock();
        }
        let journal = app.rpc("journal.list", json!({}));
        let today = &journal["days"][0];
        assert_eq!(today["isToday"], true, "{journal}");
        assert_eq!(today["pageId"], TODAY);
        assert_eq!(today["encrypted"], true);
        assert_eq!(today["blocks"], json!([]));
        assert_eq!(journal["days"][1]["pageId"], "journals/2026-12-23.md");
        assert_eq!(journal["days"][1].get("encrypted"), None);
        assert!(!journal.to_string().contains("Wigilia"));
    }

    let day = app.rpc("journal.dayPage", json!({ "date": "2026-12-24" }));
    assert_eq!(day["pageId"], TODAY);
    assert_eq!(day["exists"], true);
    let link = app.rpc("page.followLink", json!({ "target": "2026-12-24" }));
    assert_eq!(link["pageId"], TODAY);
    assert_eq!(link["title"], "2026-12-24");
    let opened = app
        .shell
        .resolve_open_ref("2026-12-24", None, None, None)
        .expect("the day");
    assert_eq!(opened.path, TODAY);
    app.assert_no_plain_page("looking at a day makes no file");
}

/// A day that was open before it had a file, and whose encrypted page came from another device
/// meanwhile: what is typed into it is refused, not written beside that page.
#[test]
fn a_day_opened_before_its_encrypted_page_came_gets_no_plain_one() {
    for method in ["editor.command", "page.write", "page.append"] {
        let mut app = app(&[]);
        let cipher = app.encrypted();
        let tomorrow = "journals/2026-12-25.md";
        let page = app.rpc("page.read", json!({ "pageId": tomorrow }));
        assert_eq!(page["unwritten"], true);
        app.fs
            .write_file("/vault/journals/2026-12-25.mdenc", &cipher, None);

        let params = match method {
            "editor.command" => json!({
                "pageId": tomorrow,
                "command": { "type": "appendBlock", "text": "tajne" },
            }),
            "page.write" => json!({ "pageId": tomorrow, "content": "- tajne\n" }),
            _ => json!({ "pageId": tomorrow, "text": "- tajne" }),
        };
        let refused = app.shell.handle_rpc(method, params).expect_err(method);

        assert_eq!(refused.code, "note_encrypted", "{method}: {refused:?}");
        assert!(
            refused.message.contains("journals/2026-12-25.mdenc"),
            "{refused:?}"
        );
        assert_eq!(app.fs.file(&format!("/vault/{tomorrow}")), None);
        app.assert_nowhere(&["tajne"], method);
    }
}

/// Somebody who met the bug has both files. The plain one is the day the journal, the calendar and
/// the links show, so what is added goes there; the encrypted one stays as it is.
#[test]
fn a_day_with_both_files_takes_it_into_the_plain_one_the_app_shows() {
    let mut app = app(&[(PLAIN, "- jawne\n")]);
    let before = app.encrypted();
    app.unlock();
    let journal = app.rpc("journal.list", json!({}));
    assert_eq!(journal["days"][0]["pageId"], PLAIN);
    assert_eq!(journal["days"][0]["blocks"][0]["text"], "jawne");
    let day = app.rpc("journal.dayPage", json!({ "date": "2026-12-24" }));
    assert_eq!(day["pageId"], PLAIN);

    let captured = app.rpc("journal.capture", json!({ "text": "Prezent" }));

    assert_eq!(captured["path"], PLAIN);
    let plain = app.fs.file(&format!("/vault/{PLAIN}")).expect("plain");
    assert_eq!(String::from_utf8_lossy(&plain), "- jawne\n- Prezent\n");
    assert_eq!(app.encrypted(), before);
}

/// The host's own writers (a `brulion://` address) have no key: they ask the shell, for the
/// notebook they work in.
#[test]
fn the_host_changes_an_encrypted_note_of_the_open_notebook_only() {
    let mut app = app(&[]);
    let add = |app: &mut App, root: &str, path: &str| {
        app.shell
            .change_encrypted_note(root, path, |text| Ok(format!("{text}- z linku\r\n")))
            .map_err(|e| e.code)
    };
    assert_eq!(add(&mut app, "/vault", TODAY), Err("note_locked".into()));
    app.unlock();
    assert_eq!(add(&mut app, "/inny", TODAY), Err("other_vault".into()));
    assert_eq!(
        add(&mut app, "/vault", "Plan.md"),
        Err("invalid_params".into())
    );
    assert_eq!(app.day(), DAY);
    assert_eq!(add(&mut app, "/vault", TODAY), Ok(()));
    assert_eq!(app.day(), format!("{DAY}- z linku\r\n"));
    app.assert_nowhere(&["z linku"], "address");
}

/// Below a code block that is not closed a new task would be code. It is refused before anything is
/// written, so that another try does not add it again.
#[test]
fn a_task_that_would_be_code_is_not_written() {
    let text = "- [ ] Barszcz\n\n```\nkod\n";
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(&format!("/vault/{TODAY}"), &encrypt(text), None);
    let mut encrypted = app_over(fs, &[]);
    encrypted.unlock();
    let before = encrypted.encrypted();
    let mut plain = app_over(MemFs::new(), &[(PLAIN, text)]);
    let params = json!({ "text": "Kupić opłatek" });
    for app in [&mut encrypted, &mut plain] {
        let refused = app.shell.handle_rpc("tasks.add", params.clone());
        let message = refused.expect_err("no task").message;
        assert!(message.contains("was not added"), "{message}");
    }
    assert_eq!(encrypted.encrypted(), before);
    assert_eq!(plain.text(PLAIN), text);
}
