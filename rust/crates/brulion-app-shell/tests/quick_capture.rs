//! Quick capture over RPC (`journal.capture`): the line the quick capture window, the tray and
//! the palette take down. A date phrase in it makes the line a task — with a time a reminder,
//! without one a due date — as `brulion-cli capture` and the remote control do
//! (docs/SYNTAX.md §8, `brulion_notebook::build_capture_line`).

use std::io::Read;
use std::sync::{Arc, Mutex};

use brulion_app_shell::{
    AppShell, PlatformKind, QuickCaptureResult, RpcError, ShellConfig, ShellEvent, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{CreateError, FsWriter, MemFs, Meta, Replaced, VaultFs};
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

const TODAY: &str = "/vault/journals/2026-12-13.md";

#[test]
fn a_journal_day_that_cannot_be_read_is_not_written_over() {
    let (mut shell, fs) = make_shell(UiLanguage::Pl);
    let day = "# 13 grudnia\r\n- Ważny wpis: zażółć gęślą jaźń\r\n";
    fs.write_file(TODAY, day.as_bytes(), None);
    shell.open_vault("/vault").unwrap();
    assert!(fs.set_permissions(TODAY, false, true, false));
    let _ = shell.drain_events();

    let err: RpcError = shell
        .handle_rpc("journal.capture", json!({ "text": "Kupić chleb żytni" }))
        .expect_err("an unreadable day refuses the capture");
    assert_eq!(err.code, "io_error", "{err:?}");
    assert!(
        !shell
            .drain_events()
            .iter()
            .any(|event| matches!(event, ShellEvent::VaultChanged { .. })),
        "nothing changed, so the views hear of nothing"
    );

    assert!(fs.set_permissions(TODAY, true, true, false));
    assert_eq!(today_note(&fs), day, "the day's file is untouched");

    // Readable again, the capture lands after what was there, the CRLF and every byte kept.
    let res = capture(&mut shell, "Kupić chleb żytni");
    assert_eq!(res.kind, "note");
    assert_eq!(res.line, 2);
    assert_eq!(
        today_note(&fs),
        format!("{day}- Kupić chleb żytni\r\n"),
        "appended, the rest byte for byte"
    );
}

/// [`MemFs`] where another program (a sync) writes a file right after the notebook has read it:
/// between the capture's read of the day and its write.
struct SyncAfterRead {
    fs: MemFs,
    /// The file and the text the other program writes after the next read of it.
    pending: Mutex<Option<(String, Vec<u8>)>>,
}

impl VaultFs for SyncAfterRead {
    fn metadata(&self, path: &str) -> Option<Meta> {
        self.fs.metadata(path)
    }
    fn canonical_path(&self, path: &str) -> Option<String> {
        self.fs.canonical_path(path)
    }
    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
        self.fs.read_dir(path)
    }
    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        let read = self.fs.read(path, limit);
        let mut pending = self.pending.lock().unwrap();
        if pending.as_ref().is_some_and(|(p, _)| p == path) {
            let (p, bytes) = pending.take().unwrap();
            assert!(self.fs.rewrite_in_place(&p, &bytes));
        }
        read
    }
    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        self.fs.open_read(path)
    }
    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
        self.fs.create_new(path)
    }
    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
        self.fs.create_truncate(path)
    }
    fn sync_file(&self, path: &str) -> Result<(), String> {
        self.fs.sync_file(path)
    }
    fn copy_permissions(&self, from: &str, to: &str) {
        self.fs.copy_permissions(from, to);
    }
    fn rename(&self, from: &str, to: &str) -> bool {
        self.fs.rename(from, to)
    }
    fn replace(&self, from: &str, to: &str) -> Replaced {
        self.fs.replace(from, to)
    }
    fn remove_file(&self, path: &str) -> bool {
        self.fs.remove_file(path)
    }
    fn remove_dir(&self, path: &str) -> bool {
        self.fs.remove_dir(path)
    }
    fn remove_dir_all(&self, path: &str) -> bool {
        self.fs.remove_dir_all(path)
    }
    fn create_dir(&self, path: &str) -> bool {
        self.fs.create_dir(path)
    }
    fn create_dir_all(&self, path: &str) -> bool {
        self.fs.create_dir_all(path)
    }
    fn storage_id(&self, path: &str) -> String {
        self.fs.storage_id(path)
    }
    fn syncs(&self) -> bool {
        self.fs.syncs()
    }
    fn monotonic_ns(&self) -> u64 {
        self.fs.monotonic_ns()
    }
    fn sleep_ms(&self, ms: u64) {
        self.fs.sleep_ms(ms);
    }
}

#[test]
fn a_day_written_by_another_program_between_read_and_write_keeps_its_text() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    let day = "# 13 grudnia\r\n- jabłka\r\n";
    fs.write_file(TODAY, day.as_bytes(), None);
    let racing = Arc::new(SyncAfterRead {
        fs: fs.clone(),
        pending: Mutex::new(None),
    });
    let dt = jiff::civil::date(2026, 12, 13).at(17, 30, 0, 0);
    let mut shell = AppShell::new(
        racing.clone(),
        Arc::new(FixedClock::new(dt, 1_797_183_000_000)),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    // The sync brings a line written on the phone right after the capture has read the day.
    let synced = format!("{day}- z telefonu: śliwki\r\n");
    *racing.pending.lock().unwrap() = Some((TODAY.to_string(), synced.clone().into_bytes()));

    let res = capture(&mut shell, "Zażółć gęślą jaźń");
    assert!(
        racing.pending.lock().unwrap().is_none(),
        "the other program wrote"
    );
    assert_eq!(
        today_note(&fs),
        format!("{synced}- Zażółć gęślą jaźń\r\n"),
        "the capture goes after the other program's line, which is kept"
    );
    assert_eq!(res.line, 3);
}
