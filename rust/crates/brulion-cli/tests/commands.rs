//! The commands that open a notebook (`brulion-cli-rs` as a process, a private HOME / XDG
//! folders): the rows of `tests/cli/tst_cli_process.cpp` that exercise pages, folders, journals,
//! weekly and monthly notes, capture, the index commands (including `search --attachments` and
//! `search --semantic`), Obsidian vault settings, tasks and reminders, comments, flashcards
//! (`card list|due|show|review|grade|notes|review-note|stats|fit`), habits, gym, extensions
//! (`docs`, `list`, `show`, `check`, `run`, `eval`, `write`, `diff`, `settings`, `copy`),
//! `brulion://` URI commands (`build`, `parse`, `run`, `open`), `calc page`, `block link` and the
//! version history — the JSON envelope and exit code of each command on temporary notebooks with
//! Polish text, the files they write byte for byte (line endings, BOM), refusals and dry runs.
//!
//! Not ported yet (they wait for their commands or for the settings file, docs/RUST.md Phase 6):
//! `calendars`, `calendarInvites`, `calendarChanges*` (they need `brulion-caldav`),
//! `notebookAndLanguageAsTheApp` and the settings half of
//! `notebookFromTheEnvironmentAndTheAppSettings` (the app's settings file `brulion-qsettings`),
//! `messagesInTheSystemLanguage`, `polishMessagesKeepTheMachineFieldsEnglish` (the catalogs),
//! `app*` (`brulion-ipc`), `remoteMcpServe`, `publishing`, `protectedPublishing`
//! (`brulion-publish`), `import` (`brulion-io` full merge).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use brulion_qtjson::{Object, Value, parse};
use jiff::ToSpan;
use jiff::civil::date;

const NOW: &str = "2026-10-14 10:30"; // a Wednesday

/// A run of the binary that lasts longer is killed and fails its test with what it said.
const TIME_LIMIT: Duration = Duration::from_secs(20);

/// A private home and the notebooks in it; removed when dropped.
struct Sandbox {
    root: PathBuf,
    notebooks: usize,
}

/// What a run said.
struct Run {
    code: i32,
    json: Object,
    out: String,
}

impl Run {
    fn result(&self, key: &str) -> &Value {
        self.json.value("result").get(key)
    }

    fn text(&self, key: &str) -> String {
        self.result(key).to_qstring()
    }

    fn int(&self, key: &str) -> i64 {
        self.result(key).to_integer()
    }

    fn flag(&self, key: &str) -> bool {
        self.result(key).to_bool()
    }

    fn array(&self, key: &str) -> Vec<Value> {
        self.result(key).as_array().cloned().unwrap_or_default()
    }

    fn error_code(&self) -> String {
        self.json.value("error").get("code").to_qstring()
    }

    fn warnings(&self) -> Vec<String> {
        self.json
            .value("warnings")
            .as_array()
            .map(|list| list.iter().map(|w| w.get("code").to_qstring()).collect())
            .unwrap_or_default()
    }

    fn warned(&self, code: &str) -> bool {
        self.warnings().iter().any(|w| w == code)
    }

    /// What it said, for a failure's message.
    fn describe(&self) -> String {
        format!("exit {}: {}", self.code, self.out)
    }
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("brulion-cli-rs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home/run")).expect("a private home");
        Sandbox { root, notebooks: 0 }
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn app_data_dir(&self) -> String {
        self.home()
            .join("data/Brulion/Brulion")
            .to_string_lossy()
            .into_owned()
    }

    fn cache_dir(&self) -> String {
        self.home()
            .join("cache/Brulion/Brulion")
            .to_string_lossy()
            .into_owned()
    }

    fn state_dir_of(&self, vault: &str) -> String {
        brulion_notebook::device_state_path(
            &brulion_vault::StdFs::new(),
            &self.app_data_dir(),
            vault,
        )
    }

    /// Runs the binary with a private home; `extra` environment variables on top.
    fn spawn(&self, args: &[&str], input: &[u8], extra: &[(&str, &str)]) -> Run {
        let home = self.home();
        let mut command = Command::new(env!("CARGO_BIN_EXE_brulion-cli-rs"));
        command
            .args(args)
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("XDG_RUNTIME_DIR", home.join("run"))
            .env("LANG", "C.UTF-8")
            .env_remove("BRULION_VAULT")
            .env_remove("BRULION_PROFILE")
            .env_remove("BRULION_APP_TOKEN")
            .env_remove("BRULION_APP_SOCKET")
            .env_remove("LC_ALL")
            .env_remove("LC_MESSAGES")
            .env_remove("LANGUAGE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (name, value) in extra {
            command.env(name, value);
        }
        let mut child = command.spawn().expect("the binary starts");
        // Input and output go through threads, so a child that reads nothing (or stops reading)
        // cannot block the test, and a child that never ends is killed after `TIME_LIMIT`.
        let writer = child.stdin.take().map(|mut stdin| {
            let input = input.to_vec();
            std::thread::spawn(move || {
                // (A command that reads no input may exit before it: the pipe is then closed.)
                let _ = stdin.write_all(&input);
            })
        });
        let reader = child.stdout.take().map(|mut stdout| {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = stdout.read_to_end(&mut bytes);
                bytes
            })
        });
        let started = Instant::now();
        let mut timed_out = false;
        let status = loop {
            if let Some(status) = child.try_wait().expect("the binary's state") {
                break status;
            }
            if started.elapsed() > TIME_LIMIT {
                timed_out = true;
                let _ = child.kill();
                break child.wait().expect("the killed binary ends");
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        if let Some(writer) = writer {
            let _ = writer.join();
        }
        let stdout = reader.map(|r| r.join().unwrap_or_default());
        let out = String::from_utf8_lossy(&stdout.unwrap_or_default()).into_owned();
        assert!(
            !timed_out,
            "{args:?} ran longer than {TIME_LIMIT:?} and was killed; its output so far: {out}"
        );
        let json = match parse(out.as_bytes()) {
            Ok(Value::Object(o)) => o,
            _ => Object::new(),
        };
        Run {
            code: status.code().unwrap_or(-2),
            json,
            out,
        }
    }

    fn cli(&self, args: &[&str]) -> Run {
        self.spawn(args, b"", &[])
    }

    /// `cli` with `--vault` and the fixed clock.
    fn run(&self, vault: &str, args: &[&str]) -> Run {
        self.run_with(vault, args, b"")
    }

    fn run_with(&self, vault: &str, args: &[&str], input: &[u8]) -> Run {
        let mut all = vec!["--vault", vault, "--now", NOW];
        all.extend_from_slice(args);
        self.spawn(&all, input, &[])
    }

    /// A notebook folder with `files`.
    fn vault(&mut self, files: &[(&str, &str)]) -> String {
        self.notebooks += 1;
        let dir = self.root.join(format!("Notatnik {}", self.notebooks));
        std::fs::create_dir_all(&dir).expect("a notebook folder");
        for (name, text) in files {
            write_file(&dir.join(name), text.as_bytes());
        }
        dir.to_string_lossy().into_owned()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn write_file(file: &Path, bytes: &[u8]) {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).expect("a folder");
    }
    std::fs::write(file, bytes).expect("a file");
}

fn read(dir: &str, name: &str) -> Vec<u8> {
    std::fs::read(Path::new(dir).join(name)).unwrap_or_default()
}

fn read_text(dir: &str, name: &str) -> String {
    String::from_utf8_lossy(&read(dir, name)).into_owned()
}

fn exists(dir: &str, name: &str) -> bool {
    Path::new(dir).join(name).exists()
}

#[test]
fn a_missing_notebook() {
    let sandbox = Sandbox::new("missing");
    // No notebook anywhere.
    let r = sandbox.cli(&["info"]);
    assert_eq!(
        (r.code, r.error_code()),
        (5, "no_vault".to_owned()),
        "{}",
        r.describe()
    );
    // A mistyped folder is never created.
    let missing = sandbox
        .root
        .join("brak/Notatki")
        .to_string_lossy()
        .into_owned();
    let r = sandbox.cli(&["--vault", &missing, "capture", "x"]);
    assert_eq!(r.code, 5);
    assert_eq!(r.error_code(), "vault_missing");
    assert!(!Path::new(&missing).exists());
    assert!(!sandbox.root.join("brak").exists());
    let file = sandbox.root.join("plik.txt");
    write_file(&file, b"x");
    let r = sandbox.cli(&["--vault", &file.to_string_lossy(), "info"]);
    assert_eq!(r.error_code(), "vault_not_a_folder");
    // init creates one.
    let r = sandbox.cli(&["init", &missing]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("created"));
    assert!(Path::new(&missing).is_dir());
    let r = sandbox.cli(&["--vault", &missing, "info"]);
    assert_eq!(r.code, 0, "{}", r.describe());
}

/// The index cache in the device state folder: the first `info` parses and leaves the cache, the
/// second reads every note from it; `BRULION_NO_INDEX_CACHE` turns it off. (Every worker runs on
/// the calling thread here: `workers` is 0.)
#[test]
fn the_index_cache_across_calls() {
    let mut sandbox = Sandbox::new("cache");
    let mut files: Vec<(String, &str)> = Vec::new();
    for i in 0..210 {
        files.push((format!("Strony/Strona {i}.md"), "- [[Strona 0]] żółw #t\n"));
    }
    let refs: Vec<(&str, &str)> = files.iter().map(|(n, t)| (n.as_str(), *t)).collect();
    let dir = sandbox.vault(&refs);
    let state = sandbox.root.join("stan").to_string_lossy().into_owned();
    let r = sandbox.run(&dir, &["--state-dir", &state, "info"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let index = r.result("index");
    assert_eq!(index.get("notes").to_integer(), 210);
    assert_eq!(index.get("parsed").to_integer(), 210);
    assert_eq!(index.get("cache").to_qstring(), "absent");
    assert!(Path::new(&state).join("index-cache.bin").exists());
    let r = sandbox.run(&dir, &["--state-dir", &state, "info"]);
    let index = r.result("index");
    assert_eq!(index.get("cache").to_qstring(), "used");
    assert_eq!(index.get("fromCache").to_integer(), 210);
    assert_eq!(index.get("parsed").to_integer(), 0);
    let r = sandbox.spawn(
        &["--vault", &dir, "--now", NOW, "--state-dir", &state, "info"],
        b"",
        &[("BRULION_NO_INDEX_CACHE", "1")],
    );
    let index = r.result("index");
    assert_eq!(index.get("cache").to_qstring(), "disabled");
    assert_eq!(index.get("parsed").to_integer(), 210);
}

#[test]
fn the_notebook_from_the_environment() {
    let mut sandbox = Sandbox::new("env");
    let dir = sandbox.vault(&[("Dom.md", "- dom\n")]);
    let r = sandbox.spawn(&["info"], b"", &[("BRULION_VAULT", dir.as_str())]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.result("vault").get("source").to_qstring(), "environment");
    assert_eq!(r.json.value("vault").to_qstring(), dir);
    assert_eq!(r.result("counts").get("pages").to_integer(), 1);
    // No settings file is ever created by a run.
    assert!(!sandbox.home().join("config/Brulion/Brulion.ini").exists());
}

#[test]
fn weekly_and_monthly_notes() {
    // NOW is Wednesday 2026-10-14: ISO week 42.
    let mut sandbox = Sandbox::new("periods");
    let dir = sandbox.vault(&[
        (
            "templates/weekly.md",
            "# Tydzień {{week}}: {{date:d.MM}}–{{end:d.MM}}\n- \n",
        ),
        ("journals/2026-10.md", "- październik\n"),
    ]);
    let r = sandbox.run(&dir, &["week", "path"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "journals/2026-W42.md");
    assert_eq!(r.text("start"), "2026-10-12");
    assert_eq!(r.text("end"), "2026-10-18");
    assert_eq!(r.int("week"), 42);
    assert!(!r.flag("exists"));
    // Week 53 belongs to its week-year.
    let r = sandbox.run(&dir, &["week", "path", "2027-01-01"]);
    assert_eq!(r.text("path"), "journals/2026-W53.md");
    assert_eq!(r.int("weekYear"), 2026);
    let r = sandbox.run(&dir, &["week", "path", "next", "week"]);
    assert_eq!(r.text("path"), "journals/2026-W43.md");
    // Appending creates it from the weekly template.
    let r = sandbox.run(&dir, &["week", "append", "Przegląd celów — żółw"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        read_text(&dir, "journals/2026-W42.md"),
        "# Tydzień 42: 12.10–18.10\n- Przegląd celów — żółw\n"
    );
    assert_eq!(r.int("line"), 1);
    // The month's note exists: read it; another month by name.
    let r = sandbox.run(&dir, &["month"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("content"), "- październik\n");
    assert!(r.flag("exists"));
    let r = sandbox.run(&dir, &["month", "path", "listopad"]);
    assert_eq!(r.text("path"), "journals/2026-11.md");
    let r = sandbox.run(
        &dir,
        &["month", "append", "Plan", "--when", "następny miesiąc"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read_text(&dir, "journals/2026-11.md"), "- Plan\n");
    // Not a week: an error with examples.
    let r = sandbox.run(&dir, &["week", "path", "2027-W53"]);
    assert_ne!(r.code, 0);
    assert_eq!(r.error_code(), "week_not_understood");
    let r = sandbox.run(&dir, &["month", "żółw"]);
    assert_eq!(r.error_code(), "month_not_understood");
    assert_eq!(
        r.json
            .value("error")
            .get("details")
            .get("examples")
            .as_array()
            .map(Vec::len),
        Some(5)
    );
}

/// A day whose page the app encrypted: the command line has no key, so every command that writes
/// into the day or reads it says that the page is encrypted, and makes no plain one beside it.
#[test]
fn an_encrypted_day_is_refused_by_name() {
    const CIPHER: &str = r#"{"version": "2.0", "encodedData": "AAAA"}"#;
    let mut sandbox = Sandbox::new("encrypted-day");
    for encrypted in ["journals/2026-10-14.mdenc", "journals/2026_10_14.mdenc"] {
        let dir = sandbox.vault(&[
            (encrypted, CIPHER),
            ("templates/journal.md", "## {{weekday}}\n- \n"),
            ("Nawyki.md", "- Medytacja\n  habit:: codziennie\n"),
        ]);
        for args in [
            &["capture", "tajne jutro o 9"][..],
            &["journal", "append", "tajne"],
            &["journal", "append", "tajne", "--date", "dzisiaj"],
            &["--dry-run", "journal", "append", "tajne"],
            &["journal", "read"],
            &["task", "add", "tajne"],
            &["task", "add", "tajne", "--page", "today"],
            &["remind", "add", "tajne", "--at", "jutro o 9"],
            &["page", "append", "today", "tajne"],
            &["page", "append", "2026-10-14", "tajne"],
            &["page", "append", "journals/2026-10-14", "tajne"],
            &["page", "append", "journals/2026-10-14.md", "tajne"],
            &["page", "read", "today"],
            &["habit", "tick", "Medytacja"],
            &["habit", "skip", "Medytacja", "--date", "2026-10-14"],
            &["gym", "weigh", "81,5 kg"],
            &["gym", "weigh", "81,5 kg", "--date", "2026-10-14"],
            &["uri", "run", "brulion://append?text=tajne"],
        ] {
            let r = sandbox.run(&dir, args);
            assert_eq!(r.code, 4, "{args:?}: {}", r.describe());
            assert_eq!(r.error_code(), "note_encrypted", "{args:?}");
            let path = r
                .json
                .value("error")
                .get("details")
                .get("path")
                .to_qstring();
            assert_eq!(path, encrypted, "{args:?}: {}", r.describe());
            assert!(
                !exists(&dir, "journals/2026-10-14.md"),
                "{args:?}: a plain page"
            );
            assert_eq!(read_text(&dir, encrypted), CIPHER, "{args:?}");
        }
        // Where the day is can be asked.
        let r = sandbox.run(&dir, &["journal", "path"]);
        assert_eq!(r.code, 0, "{}", r.describe());
        assert_eq!(r.text("path"), encrypted);
        assert!(r.flag("exists"));
        assert!(r.flag("encrypted"));
        // Another day is no business of that page.
        let r = sandbox.run(&dir, &["journal", "append", "jawne", "--date", "jutro"]);
        assert_eq!(r.code, 0, "{}", r.describe());
        assert_eq!(
            read_text(&dir, "journals/2026-10-15.md"),
            "## Thursday\n- jawne\n"
        );
    }

    // Both files: the plain page is the day, as in the app.
    let dir = sandbox.vault(&[
        ("journals/2026-10-14.mdenc", CIPHER),
        ("journals/2026-10-14.md", "- jawne\n"),
    ]);
    let r = sandbox.run(&dir, &["journal", "append", "dopisane"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        read_text(&dir, "journals/2026-10-14.md"),
        "- jawne\n- dopisane\n"
    );
    assert_eq!(read_text(&dir, "journals/2026-10-14.mdenc"), CIPHER);
}

#[test]
fn an_encrypted_week_and_month_are_refused_by_name() {
    const CIPHER: &str = r#"{"version": "2.0", "encodedData": "AAAA"}"#;
    let mut sandbox = Sandbox::new("encrypted-periodic");

    for (kind, when, config, encrypted, plain) in [
        (
            "week",
            "2026-W52",
            "{}",
            "journals/2026-W52.mdenc",
            "journals/2026-W52.md",
        ),
        (
            "week",
            "2026-W52",
            "{}",
            "journals/2026-W52.MDENC",
            "journals/2026-W52.md",
        ),
        (
            "week",
            "2026-W52",
            "{}",
            "Journals/2026-W52.encrypted",
            "journals/2026-W52.md",
        ),
        (
            "week",
            "2026-W52",
            r#"{"weeklyFolder": "Świąteczny/Dziennik"}"#,
            "S\u{301}wia\u{328}teczny/Dziennik/2026-W52.mdenc",
            "Świąteczny/Dziennik/2026-W52.md",
        ),
        (
            "month",
            "2026-12",
            "{}",
            "journals/2026-12.mdenc",
            "journals/2026-12.md",
        ),
        (
            "month",
            "2026-12",
            "{}",
            "journals/2026-12.MDENC",
            "journals/2026-12.md",
        ),
        (
            "month",
            "2026-12",
            "{}",
            "Journals/2026-12.encrypted",
            "journals/2026-12.md",
        ),
        (
            "month",
            "2026-12",
            r#"{"monthlyFolder": "Świąteczny/Dziennik"}"#,
            "S\u{301}wia\u{328}teczny/Dziennik/2026-12.mdenc",
            "Świąteczny/Dziennik/2026-12.md",
        ),
    ] {
        let dir = sandbox.vault(&[
            (".brulion/config.json", config),
            (encrypted, CIPHER),
            ("templates/weekly.md", "# Tydzień {{week}}\n- \n"),
            ("templates/monthly.md", "# {{month}}\n- \n"),
        ]);
        let expected_path = brulion_util::paths::normalize(encrypted);
        let r = sandbox.run(&dir, &[kind, "path", when]);
        assert_eq!(r.code, 0, "{kind} {encrypted}: {}", r.describe());
        assert_eq!(r.text("path"), expected_path, "{kind} {encrypted}");
        assert!(r.flag("exists"), "{kind} {encrypted}");
        assert!(r.flag("encrypted"), "{kind} {encrypted}");

        for args in [
            vec![kind, "read", when],
            vec![kind, "append", "tajne ąćęłńóśźż", "--when", when],
            vec![
                "--dry-run",
                kind,
                "append",
                "tajne ąćęłńóśźż",
                "--when",
                when,
            ],
        ] {
            let r = sandbox.run(&dir, &args);
            assert_eq!(r.code, 4, "{args:?} ({encrypted}): {}", r.describe());
            assert_eq!(r.error_code(), "note_encrypted", "{args:?} ({encrypted})");
            let detail_path = r
                .json
                .value("error")
                .get("details")
                .get("path")
                .to_qstring();
            assert_eq!(detail_path, expected_path, "{args:?}: {}", r.describe());
            assert!(
                !exists(&dir, plain),
                "{args:?}: plain sibling {plain} was created"
            );
            assert_eq!(read_text(&dir, encrypted), CIPHER, "{args:?}");
        }
    }

    // Plain + encrypted: plain wins, encrypted untouched.
    let dir = sandbox.vault(&[
        ("journals/2026-W52.mdenc", CIPHER),
        ("journals/2026-W52.md", "- jawny\n"),
        ("journals/2026-12.mdenc", CIPHER),
        ("journals/2026-12.md", "- jawny\n"),
    ]);
    for (kind, when, plain, enc) in [
        (
            "week",
            "2026-W52",
            "journals/2026-W52.md",
            "journals/2026-W52.mdenc",
        ),
        (
            "month",
            "2026-12",
            "journals/2026-12.md",
            "journals/2026-12.mdenc",
        ),
    ] {
        let r = sandbox.run(&dir, &[kind, "append", "dopisane", "--when", when]);
        assert_eq!(r.code, 0, "{kind}: {}", r.describe());
        assert_eq!(read_text(&dir, plain), "- jawny\n- dopisane\n");
        assert_eq!(read_text(&dir, enc), CIPHER);
    }
}

#[test]
fn an_encrypted_week_and_month_are_refused_by_plain_path() {
    const CIPHER: &str = r#"{"version": "2.0", "encodedData": "AAAA"}"#;
    let mut sandbox = Sandbox::new("encrypted-periodic-plain-path");

    for (config, encrypted, plain, plain_no_ext, alt_plain) in [
        (
            "{}",
            "journals/2026-W52.mdenc",
            "journals/2026-W52.md",
            "journals/2026-W52",
            "Journals/2026-w52.md",
        ),
        (
            "{}",
            "journals/2026-W52.MDENC",
            "journals/2026-W52.md",
            "journals/2026-W52",
            "JOURNALS/2026-W52.md",
        ),
        (
            "{}",
            "Journals/2026-W52.encrypted",
            "journals/2026-W52.md",
            "journals/2026-W52",
            "Journals/2026-W52.md",
        ),
        (
            r#"{"weeklyFolder": "Świąteczny/Dziennik"}"#,
            "S\u{301}wia\u{328}teczny/Dziennik/2026-W52.mdenc",
            "Świąteczny/Dziennik/2026-W52.md",
            "Świąteczny/Dziennik/2026-W52",
            "S\u{301}wia\u{328}teczny/Dziennik/2026-W52.md",
        ),
        (
            "{}",
            "journals/2026-12.mdenc",
            "journals/2026-12.md",
            "journals/2026-12",
            "Journals/2026-12.md",
        ),
        (
            "{}",
            "journals/2026-12.MDENC",
            "journals/2026-12.md",
            "journals/2026-12",
            "JOURNALS/2026-12.md",
        ),
        (
            "{}",
            "Journals/2026-12.encrypted",
            "journals/2026-12.md",
            "journals/2026-12",
            "Journals/2026-12.md",
        ),
        (
            r#"{"monthlyFolder": "Świąteczny/Dziennik"}"#,
            "S\u{301}wia\u{328}teczny/Dziennik/2026-12.mdenc",
            "Świąteczny/Dziennik/2026-12.md",
            "Świąteczny/Dziennik/2026-12",
            "S\u{301}wia\u{328}teczny/Dziennik/2026-12.md",
        ),
    ] {
        let dir = sandbox.vault(&[
            (".brulion/config.json", config),
            (encrypted, CIPHER),
            ("templates/weekly.md", "# Tydzień {{week}}\n- \n"),
            ("templates/monthly.md", "# {{month}}\n- \n"),
        ]);
        let expected_path = brulion_util::paths::normalize(encrypted);
        for args in [
            vec!["page", "append", plain, "Zażółć gęślą"],
            vec!["--dry-run", "page", "append", plain, "Zażółć gęślą"],
            vec!["page", "append", plain_no_ext, "Zażółć gęślą"],
            vec!["page", "append", alt_plain, "Zażółć gęślą"],
            vec!["task", "add", "tajne ąćęłńóśźż", "--page", plain],
        ] {
            let r = sandbox.run(&dir, &args);
            assert_eq!(r.code, 4, "{args:?} ({encrypted}): {}", r.describe());
            assert_eq!(r.error_code(), "note_encrypted", "{args:?} ({encrypted})");
            let detail_path = r
                .json
                .value("error")
                .get("details")
                .get("path")
                .to_qstring();
            assert_eq!(detail_path, expected_path, "{args:?}: {}", r.describe());
            assert!(
                !exists(&dir, plain),
                "{args:?}: plain sibling {plain} was created"
            );
            assert!(
                !exists(&dir, alt_plain),
                "{args:?}: plain sibling {alt_plain} was created"
            );
            assert_eq!(read_text(&dir, encrypted), CIPHER, "{args:?}");
        }
        // `page read` and `page write` pass `must_exist: true` to `resolve_page`, so they refuse
        // with `page_not_found` (3) before `Call::is_encrypted` (same as encrypted daily notes),
        // leaving no plain `.md` sibling on disk.
        for args in [
            vec!["page", "read", plain],
            vec![
                "--allow-destructive",
                "page",
                "write",
                plain,
                "--content",
                "Zażółć gęślą",
                "--expect-hash",
                "0000000000000000",
            ],
        ] {
            let r = sandbox.run(&dir, &args);
            assert_eq!(r.code, 3, "{args:?} ({encrypted}): {}", r.describe());
            assert_eq!(r.error_code(), "page_not_found", "{args:?} ({encrypted})");
            assert!(
                !exists(&dir, plain),
                "{args:?}: plain sibling {plain} was created"
            );
            assert_eq!(read_text(&dir, encrypted), CIPHER, "{args:?}");
        }
    }

    // Both plain and encrypted exist: plain wins on page append/read/write, encrypted untouched.
    let dir = sandbox.vault(&[
        ("journals/2026-W52.mdenc", CIPHER),
        ("journals/2026-W52.md", "- jawny\n"),
        ("journals/2026-12.mdenc", CIPHER),
        ("journals/2026-12.md", "- jawny\n"),
    ]);
    for (plain, enc) in [
        ("journals/2026-W52.md", "journals/2026-W52.mdenc"),
        ("journals/2026-12.md", "journals/2026-12.mdenc"),
    ] {
        let r = sandbox.run(&dir, &["page", "append", plain, "dopisane ąćęłńóśźż"]);
        assert_eq!(r.code, 0, "append {plain}: {}", r.describe());
        assert_eq!(read_text(&dir, plain), "- jawny\n- dopisane ąćęłńóśźż\n");
        assert_eq!(read_text(&dir, enc), CIPHER);

        let r = sandbox.run(&dir, &["page", "read", plain]);
        assert_eq!(r.code, 0, "read {plain}: {}", r.describe());
        assert_eq!(r.text("content"), "- jawny\n- dopisane ąćęłńóśźż\n");
        let hash = r.text("hash");

        let r = sandbox.run(
            &dir,
            &[
                "--allow-destructive",
                "page",
                "write",
                plain,
                "--content",
                "- nowe ąćęłńóśźż\n",
                "--expect-hash",
                &hash,
            ],
        );
        assert_eq!(r.code, 0, "write {plain}: {}", r.describe());
        assert_eq!(read_text(&dir, plain), "- nowe ąćęłńóśźż\n");
        assert_eq!(read_text(&dir, enc), CIPHER);
    }
}

/// `history restore` on an explicit plain path of a periodic note that was later encrypted
/// calls `Call::read_note` -> `Call::is_encrypted` -> `Call::edit(may_create: true)`.
/// Without `encrypted_periodic_at` in `Call::is_encrypted`, it succeeds and recreates the plain
/// `.md` sibling beside the `.mdenc` file.
#[test]
fn history_restore_refuses_encrypted_week_and_month() {
    const CIPHER: &str = r#"{"version": "2.0", "encodedData": "AAAA"}"#;
    let mut sandbox = Sandbox::new("encrypted-periodic-history-restore");
    for (plain, enc) in [
        ("journals/2026-W52.md", "journals/2026-W52.mdenc"),
        ("journals/2026-12.md", "journals/2026-12.mdenc"),
    ] {
        let dir = sandbox.vault(&[(plain, "- przed szyfrowaniem\n")]);
        let r = sandbox.run(&dir, &["page", "append", plain, "Zażółć gęślą"]);
        assert_eq!(r.code, 0, "{plain}: {}", r.describe());
        let r = sandbox.run(&dir, &["history", "list", plain]);
        assert_eq!(r.code, 0, "{plain}: {}", r.describe());
        let versions = r.array("versions");
        assert!(!versions.is_empty(), "{plain}: {}", r.describe());
        let version_id = versions[0].get("id").to_qstring();

        // Replace the plain periodic note with its encrypted counterpart.
        std::fs::remove_file(Path::new(&dir).join(plain)).expect("remove plain");
        write_file(&Path::new(&dir).join(enc), CIPHER.as_bytes());

        let r = sandbox.run(
            &dir,
            &[
                "--allow-destructive",
                "history",
                "restore",
                plain,
                &version_id,
            ],
        );
        assert_eq!(r.code, 4, "history restore {plain}: {}", r.describe());
        assert_eq!(r.error_code(), "note_encrypted", "history restore {plain}");
        let detail_path = r
            .json
            .value("error")
            .get("details")
            .get("path")
            .to_qstring();
        assert_eq!(
            detail_path,
            enc,
            "history restore {plain}: {}",
            r.describe()
        );
        assert!(
            !exists(&dir, plain),
            "history restore {plain}: plain sibling was created"
        );
        assert_eq!(read_text(&dir, enc), CIPHER);
    }
}

#[test]
fn capture_and_journals() {
    let mut sandbox = Sandbox::new("capture");
    let dir = sandbox.vault(&[("templates/journal.md", "## {{weekday}}\n- \n")]);
    let r = sandbox.run(&dir, &["capture", "Zadzwonić do Łukasza jutro o 9"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("kind"), "reminder");
    assert_eq!(r.result("when").get("date").to_qstring(), "2026-10-15");
    assert_eq!(r.text("path"), "journals/2026-10-14.md");
    assert_eq!(
        read_text(&dir, "journals/2026-10-14.md"),
        "## Wednesday\n- [ ] Zadzwonić do Łukasza ⏰ 2026-10-15 09:00\n"
    );
    assert!(r.text("ref").starts_with("journals/2026-10-14.md#L2@"));
    let r = sandbox.run(&dir, &["capture", "Oddać książkę w piątek"]);
    assert_eq!(r.text("kind"), "due");
    let r = sandbox.run(&dir, &["capture", "wczoraj byłem u lekarza"]);
    assert_eq!(r.text("kind"), "note");
    let r = sandbox.run(&dir, &["capture", "   "]);
    assert_eq!(r.code, 2, "{}", r.describe());
    // journal append on another day, journal read, journal path.
    let r = sandbox.run(
        &dir,
        &[
            "journal",
            "append",
            "Notatka z wczoraj",
            "--date",
            "wczoraj",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("date"), "2026-10-13");
    assert_eq!(
        read_text(&dir, "journals/2026-10-13.md"),
        "## Tuesday\n- Notatka z wczoraj\n"
    );
    let r = sandbox.run(&dir, &["journal"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.text("content").contains("Łukasza"));
    let r = sandbox.run(&dir, &["journal", "path", "2026-10-20"]);
    assert_eq!(r.text("path"), "journals/2026-10-20.md");
    assert!(!r.flag("exists"));
    let r = sandbox.run(&dir, &["journal", "read", "32.13"]);
    assert_eq!(r.code, 6);
    assert_eq!(r.error_code(), "date_not_understood");
    // CRLF and a BOM stay.
    write_file(
        &Path::new(&dir).join("journals/2026-10-12.md"),
        b"\xEF\xBB\xBF- a\r\n- b\r\n",
    );
    let r = sandbox.run(&dir, &["journal", "append", "--date", "2026-10-12", "ż"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        read(&dir, "journals/2026-10-12.md"),
        "\u{feff}- a\r\n- b\r\n- ż\r\n".as_bytes()
    );
}

/// A day that is there and cannot be read is never taken for an empty one the capture replaces:
/// `capture` and `journal append` fail with `io_error` and write nothing.
#[cfg(unix)]
#[test]
fn capture_into_an_unreadable_day_writes_nothing() {
    use std::os::unix::fs::PermissionsExt;

    let mut sandbox = Sandbox::new("capture-unreadable");
    let day = "# 14 października\r\n- Ważny wpis: zażółć gęślą jaźń\r\n";
    let dir = sandbox.vault(&[("journals/2026-10-14.md", day)]);
    let file = Path::new(&dir).join("journals/2026-10-14.md");
    let set_mode = |mode: u32| {
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).expect("chmod");
    };
    set_mode(0o200);
    if std::fs::read(&file).is_ok() {
        // (root reads it anyway: nothing to check)
        set_mode(0o644);
        return;
    }
    let r = sandbox.run(&dir, &["capture", "Kupić chleb żytni jutro o 18"]);
    let appended = sandbox.run(&dir, &["journal", "append", "Dopisek źdźbła"]);
    set_mode(0o644);
    for r in [&r, &appended] {
        assert_ne!(r.code, 0, "{}", r.describe());
        assert_eq!(r.error_code(), "io_error", "{}", r.describe());
    }
    assert_eq!(read(&dir, "journals/2026-10-14.md"), day.as_bytes());
}

/// Writes into a note that is there and cannot be read (`chmod 200`) fail with `io_error`, never
/// `not_found` or `concurrent_change`, and leave every byte of it as it was.
#[cfg(unix)]
#[test]
fn writes_into_an_unreadable_page_fail_and_change_nothing() {
    use std::os::unix::fs::PermissionsExt;

    let mut sandbox = Sandbox::new("page-unreadable");
    let page = "# Środa\r\n- [ ] Zażółć gęślą jaźń\r\n";
    let dir = sandbox.vault(&[("Środa.md", page)]);
    let file = Path::new(&dir).join("Środa.md");
    let set_mode = |mode: u32| {
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).expect("chmod");
    };
    set_mode(0o200);
    if std::fs::read(&file).is_ok() {
        // (root reads it anyway: nothing to check)
        set_mode(0o644);
        return;
    }
    let runs = [
        sandbox.run(&dir, &["page", "append", "Środa", "Dopisek źdźbła"]),
        sandbox.run(&dir, &["task", "add", "Kupić żółty ser", "--page", "Środa"]),
        sandbox.run(
            &dir,
            &["remind", "add", "Leki", "--at", "jutro", "--page", "Środa"],
        ),
    ];
    set_mode(0o644);
    for r in &runs {
        assert_ne!(r.code, 0, "{}", r.describe());
        assert_eq!(r.error_code(), "io_error", "{}", r.describe());
        assert!(r.out.contains("Środa.md"), "{}", r.describe());
    }
    assert_eq!(read(&dir, "Środa.md"), page.as_bytes());
}

/// Reads of a note that is there and cannot be read (`chmod 200`) fail with `io_error` naming the
/// note, never `page_not_found` or an empty note in its place (`page read`, `journal read`,
/// `calc page`, `app open` of a line, `extension write` over it), and leave every byte as it was.
#[cfg(unix)]
#[test]
fn reads_of_an_unreadable_page_fail_with_io_error() {
    use std::os::unix::fs::PermissionsExt;

    let mut sandbox = Sandbox::new("read-unreadable");
    let page = "# Środa\r\n- Zażółć gęślą jaźń\r\n```calc\r\nx = 2 + 3\r\n```\r\n";
    let day = "# 14 października\r\n- Ważny wpis: źdźbło\r\n";
    let extension = "# Łąka\r\n- notatka bez tagu\r\n";
    let dir = sandbox.vault(&[
        ("Środa.md", page),
        ("journals/2026-10-14.md", day),
        ("Rozszerzenia/Łąka.md", extension),
    ]);
    let files = ["Środa.md", "journals/2026-10-14.md", "Rozszerzenia/Łąka.md"];
    let set_mode = |mode: u32| {
        for name in files {
            let file = Path::new(&dir).join(name);
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).expect("chmod");
        }
    };
    set_mode(0o200);
    if std::fs::read(Path::new(&dir).join("Środa.md")).is_ok() {
        // (root reads it anyway: nothing to check)
        set_mode(0o644);
        return;
    }
    let code = r#"brulion.command("hej", function() return "Cześć" end, { label = "Hej" })"#;
    let runs = [
        ("Środa.md", sandbox.run(&dir, &["page", "read", "Środa"])),
        (
            "Środa.md",
            sandbox.run(&dir, &["page", "read", "Środa", "--blocks"]),
        ),
        ("Środa.md", sandbox.run(&dir, &["calc", "page", "Środa"])),
        (
            "Środa.md",
            sandbox.run(&dir, &["app", "open", "Środa.md#L2"]),
        ),
        (
            "journals/2026-10-14.md",
            sandbox.run(&dir, &["journal", "read", "2026-10-14"]),
        ),
        (
            "journals/2026-10-14.md",
            sandbox.run(&dir, &["journal", "read", "2026-10-14", "--blocks"]),
        ),
        (
            "Rozszerzenia/Łąka.md",
            sandbox.run(
                &dir,
                &["--lang", "pl", "extension", "write", "Łąka", "--code", code],
            ),
        ),
    ];
    set_mode(0o644);
    for (path, r) in &runs {
        assert_ne!(r.code, 0, "{}", r.describe());
        assert_eq!(r.error_code(), "io_error", "{}", r.describe());
        let error = r.json.value("error");
        assert_eq!(
            error.get("details").get("path").to_qstring(),
            *path,
            "{}",
            r.describe()
        );
        assert!(
            error.get("message").to_qstring().contains(path),
            "{}",
            r.describe()
        );
    }
    assert_eq!(read(&dir, "Środa.md"), page.as_bytes());
    assert_eq!(read(&dir, "journals/2026-10-14.md"), day.as_bytes());
    assert_eq!(read(&dir, "Rozszerzenia/Łąka.md"), extension.as_bytes());
    // Readable again, the same commands read them.
    let r = sandbox.run(&dir, &["page", "read", "Środa"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("content"), page);
    let r = sandbox.run(&dir, &["journal", "read", "2026-10-14"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("content"), day);
}

/// German query keys (`art:` = `type:`, any case, negated too) name the query's type, so
/// `task list --query` adds no `type:tasks` of its own; German priority and status words work in
/// `task add` / `task set`, and the errors list them.
#[test]
fn tasks_in_german() {
    let mut sandbox = Sandbox::new("tasks-german");
    let dir = sandbox.vault(&[(
        "Haus.md",
        "# Haus\n- [ ] Zaun streichen 📅 2026-10-20\n- [x] Blumen gießen ✅ 2026-10-01\n",
    )]);
    for query in [
        "art:aufgaben status:offen",
        "Art:Aufgaben status:offen",
        "ART:aufgaben status:offen",
    ] {
        let r = sandbox.run(&dir, &["task", "list", "--query", query]);
        assert_eq!(r.code, 0, "{query}: {}", r.describe());
        assert_eq!(r.int("total"), 1, "{query}: {}", r.describe());
    }
    // A negated type is the parser's own error, not a second type the CLI put in front.
    let r = sandbox.run(&dir, &["task", "list", "--query", "-art:aufgaben"]);
    assert_eq!(r.code, 6, "{}", r.describe());
    assert_eq!(r.error_code(), "query_error");
    let error = r.json.value("error");
    assert_eq!(
        error.get("details").get("query").to_qstring(),
        "-art:aufgaben"
    );
    let message = error.get("message").to_qstring();
    assert!(message.contains("cannot be negated"), "{}", r.describe());
    for (status, total) in [("offen", 1), ("erledigt", 1), ("alle", 2)] {
        let r = sandbox.run(&dir, &["task", "list", "--status", status]);
        assert_eq!(r.code, 0, "{status}: {}", r.describe());
        assert_eq!(r.int("total"), total, "{status}: {}", r.describe());
    }

    for (word, emoji) in [("höchste", "🔺"), ("hoechste", "🔺"), ("Niedrigste", "⏬")] {
        let r = sandbox.run(
            &dir,
            &[
                "task",
                "add",
                "Fenster putzen",
                "--priority",
                word,
                "--page",
                "Haus",
            ],
        );
        assert_eq!(r.code, 0, "{word}: {}", r.describe());
        assert_eq!(r.text("written"), format!("- [ ] Fenster putzen {emoji}"));
    }
    let r = sandbox.run(&dir, &["task", "add", "x", "--priority", "dringend"]);
    assert_eq!(r.code, 2, "{}", r.describe());
    assert_eq!(r.error_code(), "bad_argument");
    assert!(r.out.contains("höchste"), "{}", r.describe());

    let r = sandbox.run(&dir, &["task", "set", "Haus.md#L2", "in Arbeit"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(read_text(&dir, "Haus.md").contains("- [/] Zaun streichen"));
    let r = sandbox.run(&dir, &["task", "set", "Haus.md#L2", "keine"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(read_text(&dir, "Haus.md").contains("\n- Zaun streichen"));
    let r = sandbox.run(&dir, &["task", "set", "Haus.md#L3", "vielleicht"]);
    assert_eq!(r.code, 2, "{}", r.describe());
    assert!(r.out.contains("zurückgestellt"), "{}", r.describe());
}

#[test]
fn tasks() {
    let mut sandbox = Sandbox::new("tasks");
    let dir = sandbox.vault(&[(
        "Dom.md",
        "# Dom\n- [ ] Pomalować płot 📅 2026-10-20\n- [ ] Podlać kwiaty 🔁 every week 📅 2026-10-14\n- [x] Zrobione ✅ 2026-10-01\n",
    )]);
    let r = sandbox.run(
        &dir,
        &[
            "task",
            "add",
            "Kupić żółte jabłka",
            "--remind",
            "jutro 9:00",
            "--every",
            "co tydzień",
            "--priority",
            "wysoki",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.text("written"),
        "- [ ] Kupić żółte jabłka ⏫ ⏰ 2026-10-15 09:00 🔁 every week"
    );
    let r = sandbox.run(
        &dir,
        &["task", "add", "Stare", "--due", "wczoraj", "--page", "Dom"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.warned("date_in_past"));
    assert_eq!(r.text("path"), "Dom.md");
    let r = sandbox.run(&dir, &["task", "add", "x", "--due", "blablabla"]);
    assert_eq!(r.code, 6);
    let r = sandbox.run(&dir, &["task", "add", "x", "--every", "czasami"]);
    assert_eq!(r.code, 6);
    assert_eq!(r.error_code(), "recurrence_not_understood");
    // List open tasks with their refs; complete the recurring one.
    let r = sandbox.run(&dir, &["task", "list", "--page", "Dom.md"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let items = r.array("items");
    assert_eq!(items.len(), 3);
    let weekly = items
        .iter()
        .find(|v| v.get("text").to_qstring().contains("Podlać"))
        .map(|v| v.get("ref").to_qstring())
        .unwrap_or_default();
    assert!(weekly.starts_with("Dom.md#L3@"), "{weekly}");
    let r = sandbox.run(&dir, &["task", "done", &weekly]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("status"), "done");
    let dom = read_text(&dir, "Dom.md");
    assert!(
        dom.contains("- [ ] Podlać kwiaty 🔁 every week 📅 2026-10-21"),
        "{dom}"
    );
    assert!(
        dom.contains("- [x] Podlać kwiaty 🔁 every week 📅 2026-10-14 ✅ 2026-10-14\n"),
        "{dom}"
    );
    assert_eq!(r.int("line"), 3); // the completed line, below its next occurrence
    assert!(
        r.json
            .value("result")
            .as_object()
            .is_some_and(|o| o.contains_key("next"))
    );
    // The same ref again: that line now holds other text → stale.
    let r = sandbox.run(&dir, &["task", "set", &weekly, "zrobione"]);
    assert_eq!(r.code, 4, "{}", r.describe());
    assert_eq!(r.error_code(), "stale_ref");
    // A Polish status word, a line ref without a hash, a bad status, a page without a line.
    let r = sandbox.run(&dir, &["task", "set", "Dom.md#L2", "w toku"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(read_text(&dir, "Dom.md").contains("- [/] Pomalować płot"));
    let r = sandbox.run(&dir, &["task", "set", "Dom.md#L2", "gotowe"]);
    assert_eq!(r.code, 2);
    let r = sandbox.run(&dir, &["task", "done", "Dom.md"]);
    assert_eq!(r.error_code(), "item_ref_required");
    let r = sandbox.run(&dir, &["task", "done", "Dom.md#L99@0000aaaa"]);
    assert!(r.code == 4 || r.code == 3, "{}", r.describe());
    // Queries in Polish; a broken one.
    let r = sandbox.run(&dir, &["query", "typ:zadania status:otwarte termin:<=+7d"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("type"), "tasks");
    assert!(r.int("total") >= 2);
    let r = sandbox.run(&dir, &["query", "status:jutrzejsze"]);
    assert_eq!(r.code, 6);
    assert_eq!(r.error_code(), "query_error");
}

/// The German examples the help and the `recurrence_not_understood` error show are read for real:
/// every example of the error is a recurrence `task add --every` accepts, the German rules of the
/// `--every` help become their canonical English, and the German date phrases of `capture` and
/// `date parse` are read with `--lang de` (`tests/args.rs`, `date_and_recurrence_help_name_german`).
#[test]
fn german_date_and_recurrence_examples() {
    let mut sandbox = Sandbox::new("german-hints");
    let dir = sandbox.vault(&[("Haus.md", "# Haus\n")]);
    let r = sandbox.run(&dir, &["task", "add", "Zaun", "--every", "manchmal"]);
    assert_eq!(r.code, 6, "{}", r.describe());
    assert_eq!(r.error_code(), "recurrence_not_understood");
    let examples: Vec<String> = r
        .json
        .value("error")
        .get("details")
        .get("examples")
        .as_array()
        .map(|list| list.iter().map(Value::to_qstring).collect())
        .unwrap_or_default();
    for german in ["jede Woche", "jeden Werktag"] {
        assert!(examples.iter().any(|e| e == german), "{examples:?}");
    }
    for polish in ["co tydzień", "co miesiąc 15."] {
        assert!(examples.iter().any(|e| e == polish), "{examples:?}");
    }
    assert!(
        examples.iter().any(|e| e == "every weekday"),
        "{examples:?}"
    );
    for example in &examples {
        let r = sandbox.run(
            &dir,
            &[
                "task",
                "add",
                "Żółty Zaun",
                "--every",
                example,
                "--page",
                "Haus",
            ],
        );
        assert_eq!(r.code, 0, "{example}: {}", r.describe());
        assert!(
            r.text("written").contains(" 🔁 "),
            "{example}: {}",
            r.describe()
        );
    }
    for (german, canonical) in [
        ("jede Woche", "every week"),
        ("jeden Werktag", "every weekday"),
        ("monatlich am 15.", "every month on the 15th"),
    ] {
        let r = sandbox.run(
            &dir,
            &[
                "task",
                "add",
                "Müll rausbringen",
                "--every",
                german,
                "--page",
                "Haus",
            ],
        );
        assert_eq!(r.code, 0, "{german}: {}", r.describe());
        assert_eq!(
            r.text("written"),
            format!("- [ ] Müll rausbringen 🔁 {canonical}"),
            "{german}"
        );
    }
    // The German date phrases of the help, in a German language (2026-10-14 is a Wednesday).
    for (phrase, date, time) in [
        ("morgen um 9", "2026-10-15", "09:00"),
        ("nächsten Freitag", "2026-10-23", ""),
    ] {
        let r = sandbox.run(&dir, &["--lang", "de", "date", "parse", phrase]);
        assert_eq!(r.code, 0, "{phrase}: {}", r.describe());
        assert_eq!(
            (r.text("date"), r.text("time")),
            (date.to_owned(), time.to_owned())
        );
    }
    let r = sandbox.run(
        &dir,
        &[
            "--lang",
            "de",
            "capture",
            "Zahnarzt morgen um 18 Uhr anrufen",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.text("written"),
        "- [ ] Zahnarzt anrufen ⏰ 2026-10-15 18:00"
    );
}

/// Database views (docs/SYNTAX.md §10 "Views", "Obsidian Bases"): a query with view: prints its
/// table, `base` runs a .base file and a page's ```base block.
#[test]
fn views_and_bases() {
    let mut sandbox = Sandbox::new("views");
    let dir = sandbox.vault(&[
        (
            "Projekty/Dom.md",
            "---\nstatus: w toku\nkoszt: 1200\ntags: [projekt]\n---\nDom.\n",
        ),
        (
            "Projekty/Ogród.md",
            "---\nstatus: planowany\nkoszt: 300\ntags: [projekt]\n---\nOgród.\n",
        ),
        (
            "Projekty.base",
            "filters: file.hasTag(\"projekt\")\nviews:\n  - type: table\n    name: Drogie\n    filters: 'koszt > 500'\n    order: [file.name, koszt]\n  - type: kanban\n    name: Stan\n    groupBy: {property: status, direction: ASC}\n",
        ),
        ("Strona z bazą.md", "Tekst.\n\n```base\nviews:\n  - type: list\n```\n"),
    ]);
    let r = sandbox.run(
        &dir,
        &[
            "query",
            "type:pages tag:projekt widok:tabela kolumny:tytuł,status,koszt sortuj:-koszt podsumowanie:koszt=suma",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("kind"), "table");
    let rows = r.array("rows");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get("path").to_qstring(), "Projekty/Dom.md");
    assert_eq!(
        r.array("columns")[2].get("summaryText").to_qstring(),
        "1500"
    );
    let r = sandbox.run(
        &dir,
        &[
            "--format",
            "text",
            "query",
            "type:pages tag:projekt view:board group:status",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(
        r.out.contains("## planowany (1)") && r.out.contains("## w toku (1)"),
        "{}",
        r.out
    );
    // A base file: its first view, a view by name and by number; a page's block.
    let r = sandbox.run(&dir, &["base", "Projekty.base"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("rows").len(), 1);
    assert_eq!(r.array("views").len(), 2);
    let r = sandbox.run(&dir, &["base", "Projekty.base", "--view", "stan"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("kind"), "board");
    assert_eq!(r.array("groups").len(), 2);
    let r = sandbox.run(&dir, &["base", "Projekty.base", "--view", "2"]);
    assert_eq!(r.int("view"), 1);
    let r = sandbox.run(&dir, &["base", "Projekty.base", "--view", "DROGIE"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("view"), 0);
    // A view the base does not have is an error with the views there are, never the first
    // view's rows under the name that was asked for.
    let r = sandbox.run(&dir, &["base", "Projekty.base", "--view", "Nie ma"]);
    assert_eq!(r.code, 3, "{}", r.describe());
    assert_eq!(r.error_code(), "view_not_found");
    let details = r.json.value("error").get("details");
    assert_eq!(details.get("view").to_qstring(), "Nie ma");
    let names: Vec<String> = details
        .get("views")
        .as_array()
        .map(|views| views.iter().map(Value::to_qstring).collect())
        .unwrap_or_default();
    assert_eq!(names, ["Drogie", "Stan"], "{}", r.describe());
    let r = sandbox.run(&dir, &["base", "Projekty.base", "--view", "3"]);
    assert_eq!(r.code, 3, "{}", r.describe());
    assert_eq!(r.error_code(), "view_not_found");
    // A page's block has one view, without a name.
    let r = sandbox.run(&dir, &["base", "Strona z bazą", "--view", "1"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let r = sandbox.run(&dir, &["base", "Strona z bazą", "--view", "Żółw"]);
    assert_eq!(r.code, 3, "{}", r.describe());
    let r = sandbox.run(&dir, &["base", "Strona z bazą"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("kind"), "list");
    let r = sandbox.run(&dir, &["base", "Brak.base"]);
    assert_eq!(r.code, 3);
    let r = sandbox.run(&dir, &["query", "view:table columns:\"Zła = (\""]);
    assert_eq!(r.code, 6);
}

/// `task list` tells the dependency problems of open tasks (docs/SYNTAX.md §5): `cycle`, `missingIds`.
#[test]
fn task_list_flags_cycles_and_missing_ids() {
    let mut sandbox = Sandbox::new("deps-flags");
    let dir = sandbox.vault(&[(
        "Zależności.md",
        "- [ ] Kura 🆔 kura ⛔ jajko\n\
         - [ ] Jajko 🆔 jajko ⛔ kura\n\
         - [ ] Nieznane ⛔ brak\n\
         - [ ] Sam 🆔 sam ⛔ sam\n",
    )]);
    let r = sandbox.run(&dir, &["task", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let items = r.array("items");
    let by_text = |text: &str| {
        items
            .iter()
            .find(|i| i.get("text").to_qstring().contains(text))
            .unwrap_or_else(|| panic!("no task {text}"))
            .clone()
    };
    assert!(by_text("Kura").get("cycle").to_bool());
    assert!(by_text("Jajko").get("cycle").to_bool());
    assert!(by_text("Sam").get("cycle").to_bool());
    // Its own id is there, so it is not missing (and it waits for no other task).
    assert_eq!(by_text("Sam").get("missingIds").at(0).to_qstring(), "");
    let unknown = by_text("Nieznane");
    assert!(!unknown.get("cycle").to_bool());
    assert_eq!(unknown.get("missingIds").at(0).to_qstring(), "brak");
}

/// Dependencies (⛔ / 🆔), the :LOGBOOK: clock (one at a time, local time) and time summaries.
#[test]
fn task_dependencies_and_clock() {
    let mut sandbox = Sandbox::new("clock");
    let dir = sandbox.vault(&[(
        "Budowa.md",
        "- [ ] Wylać fundament\n- [ ] Postawić ściany 📅 2026-10-20\n",
    )]);
    let at = |now: &str, args: &[&str]| {
        let mut all = vec!["--vault", dir.as_str(), "--now", now];
        all.extend_from_slice(args);
        sandbox.cli(&all)
    };
    let r = sandbox.run(
        &dir,
        &["task", "depend", "Budowa.md#L2", "--on", "Budowa.md#L1"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let id = r.text("id");
    assert_eq!(id.chars().count(), 6);
    let mut budowa = read_text(&dir, "Budowa.md");
    assert_eq!(
        budowa,
        format!("- [ ] Wylać fundament 🆔 {id}\n- [ ] Postawić ściany ⛔ {id} 📅 2026-10-20\n")
    );
    // Blocked: the flag, the JSON and the text form.
    let r = sandbox.run(&dir, &["task", "list", "--blocked"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let items = r.array("items");
    assert_eq!(items.len(), 1);
    assert!(items[0].get("blocked").to_bool());
    assert_eq!(
        items[0].get("blockedBy").at(0).get("text").to_qstring(),
        "Wylać fundament"
    );
    let r = sandbox.run(&dir, &["--format", "text", "task", "list"]);
    assert!(r.out.contains("[todo] ⛔ Postawi"), "{}", r.out);
    // Removing it again.
    let r = sandbox.run(
        &dir,
        &[
            "task",
            "depend",
            "Budowa.md#L2",
            "--on",
            "Budowa.md#L1",
            "--remove",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!read_text(&dir, "Budowa.md").contains('⛔'));

    // The clock: start one, start another (the first stops), stop.
    let r = at("2026-10-14 10:00", &["task", "start", "Budowa.md#L1"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(
        read_text(&dir, "Budowa.md")
            .contains("  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 10:00:00]\n  :END:\n")
    );
    let r = at("2026-10-14 10:05", &["task", "start", "Budowa.md#L1"]);
    assert!(r.warned("already_running"), "{}", r.describe());
    let r = sandbox.run(&dir, &["task", "list", "--query", "is:running"]);
    assert_eq!(r.int("total"), 1);
    let r = at("2026-10-14 10:25", &["task", "start", "Budowa.md#L5"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("stopped").len(), 1);
    assert_eq!(r.array("stopped")[0].get("seconds").to_integer(), 25 * 60);
    budowa = read_text(&dir, "Budowa.md");
    assert!(
        budowa.contains("CLOCK: [2026-10-14 Wed 10:00:00]--[2026-10-14 Wed 10:25:00] =>  00:25:00"),
        "{budowa}"
    );
    assert!(
        budowa.contains(
            "- [ ] Postawić ściany 📅 2026-10-20\n  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 10:25:00]\n"
        ),
        "{budowa}"
    );
    let r = at("2026-10-14 11:00", &["task", "stop"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("stopped")[0].get("seconds").to_integer(), 35 * 60);
    let r = at("2026-10-14 11:05", &["task", "stop", "Budowa.md#L1"]);
    assert!(r.warned("not_running"), "{}", r.describe());
    let r = sandbox.run(&dir, &["task", "start", "Budowa.md"]);
    assert_eq!(r.error_code(), "item_ref_required");

    // Summaries.
    let r = sandbox.run(&dir, &["task", "time", "--by", "task"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("total"), 60 * 60);
    let rows = r.array("rows");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get("label").to_qstring(), "Postawić ściany");
    assert_eq!(rows[0].get("duration").to_qstring(), "00:35:00");
    let r = sandbox.run(&dir, &["task", "time", "--from", "jutro"]);
    assert_eq!(r.int("total"), 0);
    let r = sandbox.run(&dir, &["task", "time", "--by", "miesiąc"]);
    assert_eq!(r.error_code(), "bad_argument");

    // The status history: doing starts the clock, done stops it.
    let r = at(
        "2026-10-14 12:00",
        &["task", "set", "Budowa.md#L1", "doing", "--history"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let r = at(
        "2026-10-14 12:30",
        &["task", "set", "Budowa.md#L1", "done", "--history"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    budowa = read_text(&dir, "Budowa.md");
    assert!(
        budowa.contains(
            "  CLOCK: [2026-10-14 Wed 12:00:00]--[2026-10-14 Wed 12:30:00] =>  00:30:00\n  State \"DOING\"      from \"TODO\"       [2026-10-14 Wed 12:00]\n  State \"DONE\"       from \"DOING\"      [2026-10-14 Wed 12:30]\n  :END:\n"
        ),
        "{budowa}"
    );
}

/// `task set` / `task done` on a line that can never be a task — a heading, a table row, a line of
/// code, a rule — is refused: it used to answer ok, "done" and "it is one now" with nothing
/// changed. A plain line still becomes a task, with the warning.
#[test]
fn a_line_that_cannot_be_a_task_is_refused() {
    let mut sandbox = Sandbox::new("not-a-task");
    let text = "# Plan dnia\n\n| co | kiedy |\n|---|---|\n| pranie | dziś |\n\n```\nkod\n```\n\n---\n\nZażółć gęślą jaźń\n";
    let dir = sandbox.vault(&[("Plan.md", text)]);
    for line in ["Plan.md#L1", "Plan.md#L5", "Plan.md#L8", "Plan.md#L11"] {
        let r = sandbox.run(&dir, &["task", "done", line]);
        assert_eq!(
            (r.code, r.error_code()),
            (2, "not_a_task".to_owned()),
            "{line}: {}",
            r.describe()
        );
        assert_eq!(
            r.json.value("error").get("details").get("ref").to_qstring(),
            line
        );
        let r = sandbox.run(&dir, &["task", "set", line, "w toku"]);
        assert_eq!(r.error_code(), "not_a_task", "{line}: {}", r.describe());
    }
    assert_eq!(read_text(&dir, "Plan.md"), text);
    // "No status" for such a line changes nothing and is no error, as before.
    let r = sandbox.run(&dir, &["task", "set", "Plan.md#L1", "none"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.warnings().is_empty(), "{}", r.describe());
    // A plain line still becomes a task, with the warning.
    let r = sandbox.run(&dir, &["task", "done", "Plan.md#L13"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.warned("became_a_task"), "{}", r.describe());
    assert!(
        read_text(&dir, "Plan.md").ends_with("\n- [x] Zażółć gęślą jaźń ✅ 2026-10-14\n"),
        "{}",
        read_text(&dir, "Plan.md")
    );
}

#[test]
fn reminders() {
    let mut sandbox = Sandbox::new("remind");
    let dir = sandbox.vault(&[]);
    let r = sandbox.run(
        &dir,
        &[
            "remind",
            "add",
            "Leki",
            "--at",
            "dziś o 21",
            "--every",
            "codziennie",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("written"), "- Leki ⏰ 2026-10-14 21:00 🔁 every day");
    let r = sandbox.run(
        &dir,
        &[
            "remind",
            "add",
            "Pobudka",
            "--at",
            "jutro 6:30",
            "--alarm",
            "--task",
        ],
    );
    assert_eq!(r.text("written"), "- [ ] Pobudka ⏰! 2026-10-15 06:30");
    let pobudka = r.text("ref");
    let r = sandbox.run(&dir, &["remind", "list", "--upcoming", "2"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let items = r.array("items");
    assert!(items.len() >= 3); // today 21:00, tomorrow 06:30, tomorrow 21:00
    assert_eq!(items[0].get("at").to_qstring(), "2026-10-14 21:00");
    let r = sandbox.run(&dir, &["remind", "snooze", &pobudka, "--minutes", "30"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("at"), "2026-10-14 11:00");
    assert!(
        read_text(&dir, "journals/2026-10-14.md").contains("- [ ] Pobudka ⏰! 2026-10-14 11:00")
    );
}

/// `task depend X --on X` is refused before anything is written (it used to give the task an id
/// and make it wait for that id — its own —, which `task list` then flagged as an id no task
/// carries); any line of the task names it. A dependency on itself that someone wrote by hand can
/// still be removed.
#[test]
fn a_task_cannot_wait_for_itself() {
    let mut sandbox = Sandbox::new("self-dependency");
    let text = "- [ ] Zażółć gęślą jaźń\n  dalszy ciąg\n- [ ] Drugie\n- [ ] Sam 🆔 sam ⛔ sam\n";
    let dir = sandbox.vault(&[("Dom.md", text)]);
    for on in ["Dom.md#L1", "Dom.md#L2"] {
        let r = sandbox.run(&dir, &["task", "depend", "Dom.md#L1", "--on", on]);
        assert_eq!(
            (r.code, r.error_code()),
            (2, "self_dependency".to_owned()),
            "{on}: {}",
            r.describe()
        );
    }
    assert_eq!(read_text(&dir, "Dom.md"), text);
    // Removing one that is there, and waiting for another task, work as before.
    let r = sandbox.run(
        &dir,
        &[
            "task",
            "depend",
            "Dom.md#L4",
            "--on",
            "Dom.md#L4",
            "--remove",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let r = sandbox.run(&dir, &["task", "depend", "Dom.md#L1", "--on", "Dom.md#L3"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let id = r.text("id");
    assert_eq!(
        read_text(&dir, "Dom.md"),
        format!(
            "- [ ] Zażółć gęślą jaźń ⛔ {id}\n  dalszy ciąg\n- [ ] Drugie 🆔 {id}\n- [ ] Sam 🆔 sam\n"
        )
    );
}

/// A reminder without a time rings at the notebook's default reminder time, so "today" after that
/// time is in the past as "today 9:00" is: `remind add --at dziś` and `task add --remind / --alarm
/// dziś` warn. A due day is not past before it ends, and the notebook's own time counts.
#[test]
fn a_reminder_for_today_after_the_default_time_is_past() {
    let mut sandbox = Sandbox::new("remind-today");
    let dir = sandbox.vault(&[("Dom.md", "# Dom\n")]);
    // Now is 10:30; the default reminder time is 09:00.
    let r = sandbox.run(
        &dir,
        &["remind", "add", "Leki", "--at", "dziś", "--page", "Dom"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("written"), "- Leki ⏰ 2026-10-14");
    assert!(r.warned("date_in_past"), "{}", r.describe());
    for option in ["--remind", "--alarm"] {
        let r = sandbox.run(
            &dir,
            &["task", "add", "Leki", option, "dziś", "--page", "Dom"],
        );
        assert_eq!(r.code, 0, "{}", r.describe());
        assert!(r.warned("date_in_past"), "{option}: {}", r.describe());
    }
    // A reminder for tomorrow, and a due day that has not ended: no warning.
    let r = sandbox.run(
        &dir,
        &["remind", "add", "Leki", "--at", "jutro", "--page", "Dom"],
    );
    assert!(!r.warned("date_in_past"), "{}", r.describe());
    let r = sandbox.run(
        &dir,
        &["task", "add", "Leki", "--due", "dziś", "--page", "Dom"],
    );
    assert!(!r.warned("date_in_past"), "{}", r.describe());
    // Before the default time today's reminder is still ahead…
    let r = sandbox.spawn(
        &[
            "--vault",
            &dir,
            "--now",
            "2026-10-14 08:00",
            "remind",
            "add",
            "Leki",
            "--at",
            "dziś",
            "--page",
            "Dom",
        ],
        b"",
        &[],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!r.warned("date_in_past"), "{}", r.describe());
    // …and so it is at 10:30 in a notebook whose reminders ring at noon.
    let noon = sandbox.vault(&[
        ("Dom.md", "# Dom\n"),
        (
            ".brulion/config.json",
            "{\"defaultReminderTime\": \"12:00\"}",
        ),
    ]);
    let r = sandbox.run(
        &noon,
        &["remind", "add", "Leki", "--at", "dziś", "--page", "Dom"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!r.warned("date_in_past"), "{}", r.describe());
}

/// `remind list` cuts its window in the machine's local time, whatever its zone is — on the
/// command line and through the MCP server: the reminders of the local day asked for, and the
/// ones ahead of the local "now" (cut in UTC, a zone east of it would list the evening before and
/// reminders already past; a zone west of it would lose the first hours of the day).
#[test]
fn remind_list_cuts_its_window_in_local_time() {
    let mut sandbox = Sandbox::new("remind-zone");
    let dir = sandbox.vault(&[(
        "Przypomnienia.md",
        "- [ ] Wczoraj późno ⏰ 2026-10-14 23:00\n- [ ] Tuż po północy ⏰ 2026-10-15 00:30\n- [ ] Rano ⏰ 2026-10-15 08:00\n- [ ] Późnym wieczorem ⏰ 2026-10-15 22:30\n- [ ] Już minęło ⏰ 2026-10-14 09:00\n- [ ] Jutro przed południem ⏰ 2026-10-15 10:15\n",
    )]);
    let titles = |items: &[Value]| -> Vec<String> {
        items.iter().map(|i| i.get("title").to_qstring()).collect()
    };
    let the_day = [
        "Tuż po północy",
        "Rano",
        "Jutro przed południem",
        "Późnym wieczorem",
    ];
    for zone in ["Europe/Warsaw", "America/New_York", "UTC"] {
        let run = |args: &[&str]| {
            let mut all = vec!["--vault", dir.as_str(), "--now", NOW];
            all.extend_from_slice(args);
            sandbox.spawn(&all, b"", &[("TZ", zone)])
        };
        let r = run(&[
            "remind",
            "list",
            "--from",
            "2026-10-15",
            "--to",
            "2026-10-15",
        ]);
        assert_eq!(r.code, 0, "{zone}: {}", r.describe());
        assert_eq!(
            titles(&r.array("items")),
            the_day,
            "{zone}: {}",
            r.describe()
        );
        // Now is 10:30: a day ahead ends at 10:30 tomorrow, and 09:00 today is over.
        let r = run(&["remind", "list", "--upcoming", "1"]);
        assert_eq!(
            titles(&r.array("items")),
            [
                "Wczoraj późno",
                "Tuż po północy",
                "Rano",
                "Jutro przed południem"
            ],
            "{zone}: {}",
            r.describe()
        );
    }
    // The MCP server's tool runs the same command over the same notebook.
    let input = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"brulion_remind_list\",\"arguments\":{\"from\":\"2026-10-15\",\"to\":\"2026-10-15\"}}}\n",
    );
    let r = sandbox.spawn(
        &["--vault", &dir, "--now", NOW, "mcp"],
        input.as_bytes(),
        &[("TZ", "Europe/Warsaw")],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let last = r.out.trim().lines().last().unwrap_or_default();
    let answer = parse(last.as_bytes()).expect("the tool's answer");
    let items = answer
        .get("result")
        .get("structuredContent")
        .get("result")
        .get("items")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(titles(&items), the_day, "{}", r.out);
}

#[test]
fn pages_and_safety() {
    let mut sandbox = Sandbox::new("pages");
    let dir = sandbox.vault(&[
        (
            "Projekty/Dom.md",
            "# Dom\n## Zakupy\n- farba\n## Plan\n- [ ] malowanie\n",
        ),
        ("Notatka.md", "- [[Dom]] i #dom\n"),
        (".brulion/config.json", "{}"),
    ]);
    let r = sandbox.run(&dir, &["page", "read", "Dom", "--blocks", "--backlinks"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Projekty/Dom.md");
    let hash = r.text("hash");
    assert_eq!(hash.chars().count(), 16);
    assert_eq!(r.array("backlinks").len(), 2); // the link and the tag
    assert!(r.array("blocks").len() >= 4);
    // Append under a heading; the dry run first changes nothing.
    let before = read(&dir, "Projekty/Dom.md");
    let r = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "page",
            "append",
            "Dom",
            "pędzel",
            "--under",
            "## Zakupy",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("dryRun"));
    assert!(r.text("diff").contains("+- pędzel"));
    assert_eq!(read(&dir, "Projekty/Dom.md"), before);
    let r = sandbox.run(
        &dir,
        &["page", "append", "Dom", "pędzel", "--under", "## Zakupy"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    // (BlockDocument separates the list from the heading after it, as the editor does)
    assert_eq!(
        read_text(&dir, "Projekty/Dom.md"),
        "# Dom\n## Zakupy\n- farba\n- pędzel\n\n## Plan\n- [ ] malowanie\n"
    );
    let r = sandbox.run(&dir, &["page", "append", "Dom", "x", "--under", "## Brak"]);
    assert_eq!(r.code, 3, "{}", r.describe());
    // Destructive commands need --allow-destructive; page write needs the current hash.
    let r = sandbox.run_with(
        &dir,
        &["page", "write", "Dom", "--stdin", "--expect-hash", &hash],
        b"nowe\n",
    );
    assert_eq!(r.code, 7, "{}", r.describe());
    assert_eq!(r.error_code(), "destructive_refused");
    let r = sandbox.run_with(
        &dir,
        &[
            "--allow-destructive",
            "page",
            "write",
            "Dom",
            "--stdin",
            "--expect-hash",
            &hash,
        ],
        b"nowe\n",
    );
    assert_eq!(r.code, 4, "{}", r.describe()); // the page changed since (the append)
    assert_eq!(r.error_code(), "hash_mismatch");
    let r = sandbox.run_with(
        &dir,
        &["--allow-destructive", "page", "write", "Dom", "--stdin"],
        b"nowe\n",
    );
    assert_eq!(r.code, 2, "{}", r.describe()); // --expect-hash is required
    let current = sandbox.run(&dir, &["page", "read", "Dom"]).text("hash");
    let r = sandbox.run_with(
        &dir,
        &[
            "--allow-destructive",
            "page",
            "write",
            "Dom",
            "--stdin",
            "--expect-hash",
            &current,
        ],
        b"# Dom\r\n- nowe\r\n",
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read_text(&dir, "Projekty/Dom.md"), "# Dom\r\n- nowe\r\n");
    // Rename and move keep links and tags.
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "page", "rename", "Dom", "Mieszkanie"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Projekty/Mieszkanie.md");
    assert_eq!(
        read_text(&dir, "Notatka.md"),
        "- [[Mieszkanie]] i #Mieszkanie\n"
    );
    assert_eq!(r.int("queries"), 0);
    // A query naming the page follows it too (counted as links and tags).
    write_file(
        &Path::new(&dir).join("Zapytanie.md"),
        "```query\ntag:mieszkanie ref:Mieszkanie path:Projekty/\n```\n".as_bytes(),
    );
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "page",
            "rename",
            "Mieszkanie",
            "Mieszkanie w bloku",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("queries"), 2);
    assert_eq!(
        read_text(&dir, "Zapytanie.md"),
        "```query\ntag:[[Mieszkanie w bloku]] ref:[[Mieszkanie w bloku]] path:Projekty/\n```\n"
    );
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "page",
            "rename",
            "Mieszkanie w bloku",
            "Mieszkanie",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "page",
            "move",
            "Mieszkanie",
            "Archiwum",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(exists(&dir, "Archiwum/Mieszkanie.md"));
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "page",
            "move",
            "Notatka",
            "Archiwum/Mieszkanie.md",
        ],
    );
    assert_eq!(r.code, 2, "{}", r.describe());
    assert_eq!(r.error_code(), "not_a_folder");
    // Outside the notebook, its settings and its trash are off limits.
    let r = sandbox.run(&dir, &["page", "read", "../poza.md"]);
    assert_eq!(r.code, 2);
    assert_eq!(r.error_code(), "outside_vault");
    let r = sandbox.run(&dir, &["page", "read", ".brulion/config.json"]);
    assert_eq!(r.code, 2);
    let r = sandbox.run(&dir, &["page", "append", "/etc/passwd", "x"]);
    assert_eq!(r.code, 2);
    // ...under every name storage has for the hidden folders (paths::is_ignored).
    for path in [
        ".Brulion/x.md",
        ".GIT/hooks/x.md",
        ".git./x.md",
        "GIT~1/x.md",
        ".Obsidian/plugins/x.md",
        "OBSIDI~1/x.md",
    ] {
        let r = sandbox.run(&dir, &["page", "read", path]);
        assert_eq!(r.code, 2, "{path}: {}", r.error_code());
    }
    // A page is not created where the notebook would not show it.
    let r = sandbox.run(&dir, &["page", "create", "GIT~1/x", "--content", "x"]);
    assert_eq!(r.code, 2, "{}", r.describe());
    assert_eq!(r.error_code(), "hidden_name");
    assert!(!exists(&dir, "GIT~1"));
    // Create (a case twin is that page), delete to the trash.
    let r = sandbox.run(
        &dir,
        &["page", "create", "Lista zakupów", "--content", "- chleb\n"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read_text(&dir, "Lista zakupów.md"), "- chleb\n");
    let r = sandbox.run(&dir, &["page", "create", "lista ZAKUPÓW"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("existing"));
    let r = sandbox.run(&dir, &["page", "delete", "Lista zakupów"]);
    assert_eq!(r.code, 7);
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "page", "delete", "Lista zakupów"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.text("trashPath").starts_with(".trash/"));
    assert!(!exists(&dir, "Lista zakupów.md"));
    // Read-only refuses every write.
    let r = sandbox.run(&dir, &["--read-only", "capture", "x"]);
    assert_eq!(r.code, 7);
    assert_eq!(r.error_code(), "read_only");
    // Ambiguous names.
    write_file(&Path::new(&dir).join("A/Plan.md"), b"a");
    write_file(&Path::new(&dir).join("B/Plan.md"), b"b");
    let r = sandbox.run(&dir, &["page", "read", "Plan"]);
    assert_eq!(r.code, 4, "{}", r.describe());
    assert_eq!(r.error_code(), "ambiguous_ref");
    assert_eq!(
        r.json
            .value("error")
            .get("details")
            .get("candidates")
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    let r = sandbox.run(&dir, &["page", "read", "Nie ma takiej"]);
    assert_eq!(r.code, 3);
}

#[test]
fn folders_and_settings() {
    let mut sandbox = Sandbox::new("folders");
    let dir = sandbox.vault(&[("journals/2026-10-13.md", "- [[Dom]]\n"), ("Dom.md", "x")]);
    let r = sandbox.run(&dir, &["folder", "create", "Archiwum/2026"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(Path::new(&dir).join("Archiwum/2026").is_dir());
    let r = sandbox.run(&dir, &["folder", "create", ".ukryty"]);
    assert_eq!(r.code, 2);
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "folder",
            "rename",
            "journals",
            "Dziennik",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("rebased")[0].get("value").to_qstring(), "Dziennik");
    assert!(read_text(&dir, ".brulion/config.json").contains("\"journalsFolder\": \"Dziennik\""));
    let r = sandbox.run(&dir, &["journal", "path", "wczoraj"]);
    assert_eq!(r.text("path"), "Dziennik/2026-10-13.md");
    let r = sandbox.run(&dir, &["folder", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.array("folders").len() >= 3);
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "folder", "delete", "Archiwum"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!exists(&dir, "Archiwum"));
}

/// `page create --dry-run` names the page the run makes — "Dom 2.md" for a taken name, with the
/// run's warning —, and a folder typed in another letter case takes no name.
#[test]
fn page_create_dry_run_names_the_page_it_would_make() {
    let mut sandbox = Sandbox::new("create-dry");
    let dir = sandbox.vault(&[("Dom.md", "dom\n"), ("Projekty/Plan.md", "plan\n")]);
    let dry = sandbox.run(
        &dir,
        &["--dry-run", "page", "create", "Dom", "--content", "nowy"],
    );
    assert_eq!(dry.code, 0, "{}", dry.describe());
    assert_eq!(dry.text("path"), "Dom 2.md", "{}", dry.describe());
    assert_eq!(
        dry.text("diff"),
        "--- a/Dom 2.md\n+++ b/Dom 2.md\n@@ -0,0 +1,1 @@\n+nowy\n"
    );
    assert!(dry.warned("name_taken"), "{}", dry.describe());
    assert!(!exists(&dir, "Dom 2.md"));
    let real = sandbox.run(&dir, &["page", "create", "Dom", "--content", "nowy"]);
    assert_eq!(real.text("path"), "Dom 2.md", "{}", real.describe());
    assert!(real.warned("name_taken"), "{}", real.describe());
    assert_eq!(read_text(&dir, "Dom.md"), "dom\n");
    // The next one, as the run would number it.
    let dry = sandbox.run(&dir, &["--dry-run", "page", "create", "Dom"]);
    assert_eq!(dry.text("path"), "Dom 3.md", "{}", dry.describe());
    // A folder spelled in another letter case takes no name: the notebook's spelling, no warning.
    let dry = sandbox.run(&dir, &["--dry-run", "page", "create", "projekty/Ogród"]);
    assert_eq!(dry.text("path"), "Projekty/Ogród.md", "{}", dry.describe());
    assert!(!dry.warned("name_taken"), "{}", dry.describe());
    let real = sandbox.run(&dir, &["page", "create", "projekty/Ogród"]);
    assert_eq!(
        real.text("path"),
        "Projekty/Ogród.md",
        "{}",
        real.describe()
    );
    assert!(!real.warned("name_taken"), "{}", real.describe());
}

/// `folder create --dry-run` refuses what the run refuses and names the folder the run makes.
#[test]
fn folder_create_dry_run_checks_as_the_real_run() {
    let mut sandbox = Sandbox::new("folder-dry");
    let dir = sandbox.vault(&[("Projekty/Dom.md", "dom\n"), ("plik", "x\n")]);
    for (typed, code) in [
        (".ukryty", "hidden_name"),
        ("logseq?", "hidden_name"),
        ("plik", "not_a_folder"),
    ] {
        let dry = sandbox.run(&dir, &["--dry-run", "folder", "create", typed]);
        assert_eq!(
            (dry.code, dry.error_code()),
            (2, code.to_owned()),
            "{typed}: {}",
            dry.describe()
        );
        let real = sandbox.run(&dir, &["folder", "create", typed]);
        assert_eq!(real.error_code(), code, "{typed}: {}", real.describe());
    }
    let typed = "projekty/Ważne: plan?";
    let dry = sandbox.run(&dir, &["--dry-run", "folder", "create", typed]);
    assert_eq!(dry.code, 0, "{}", dry.describe());
    assert!(dry.flag("dryRun"));
    assert_eq!(dry.text("path"), "Projekty/Ważne plan");
    assert!(!exists(&dir, "Projekty/Ważne plan"));
    let real = sandbox.run(&dir, &["folder", "create", typed]);
    assert_eq!(real.code, 0, "{}", real.describe());
    assert_eq!(real.text("path"), dry.text("path"));
    assert!(Path::new(&dir).join("Projekty/Ważne plan").is_dir());
    // A folder that is there: the dry run names it as it is spelled, as the run.
    let dry = sandbox.run(&dir, &["--dry-run", "folder", "create", "PROJEKTY"]);
    assert_eq!(dry.text("path"), "Projekty", "{}", dry.describe());
}

/// A long title of letters beyond ASCII still names a file: 255 bytes a name is what ext4, F2FS
/// and exFAT take, and 130 Polish letters are 260.
#[test]
fn long_titles_fit_a_file_name() {
    let mut sandbox = Sandbox::new("long-names");
    let dir = sandbox.vault(&[("A.md", "a\n")]);
    for (letter, kept) in [("ż", 100), ("漢", 66)] {
        let title = letter.repeat(130);
        let r = sandbox.run(&dir, &["page", "create", &title, "--content", "x"]);
        assert_eq!(r.code, 0, "{letter}: {}", r.describe());
        let path = format!("{}.md", letter.repeat(kept));
        assert_eq!(r.text("path"), path, "{}", r.describe());
        assert!(exists(&dir, &path), "{letter}");
    }
    let cyrillic = "я".repeat(180);
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "page", "rename", "A", &cyrillic],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), format!("{}.md", "я".repeat(100)));
    assert!(!exists(&dir, "A.md"));
}

/// A folder a command makes is named as `folder create` names one (docs/SYNTAX.md §1: `a:b?` →
/// `a b`, per segment), wherever the folder is typed.
#[test]
fn folders_made_by_a_move_or_a_new_page_are_sanitised() {
    let mut sandbox = Sandbox::new("folder-names");
    let dir = sandbox.vault(&[("Dom.md", "dom\n"), ("Projekty/Plan.md", "- [[Dom]]\n")]);
    let dry = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "--dry-run",
            "page",
            "move",
            "Dom",
            "Ważne: 2026?/a*b",
        ],
    );
    assert_eq!(
        dry.text("path"),
        "Ważne 2026/a b/Dom.md",
        "{}",
        dry.describe()
    );
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "page",
            "move",
            "Dom",
            "Ważne: 2026?/a*b",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Ważne 2026/a b/Dom.md");
    assert!(exists(&dir, "Ważne 2026/a b/Dom.md"));
    assert_eq!(read_text(&dir, "Projekty/Plan.md"), "- [[Dom]]\n");
    // In a folder that is there (spelled in another letter case): only the new part is named.
    let r = sandbox.run(
        &dir,
        &[
            "page",
            "create",
            "Nowa",
            "--folder",
            "projekty/Pod: folder?",
        ],
    );
    assert_eq!(
        r.text("path"),
        "Projekty/Pod folder/Nowa.md",
        "{}",
        r.describe()
    );
    let r = sandbox.run(
        &dir,
        &[
            "uri",
            "run",
            "brulion://new?title=Z%20linku&folder=Teczka%3A%20a%3Fb&text=x",
        ],
    );
    assert_eq!(r.text("path"), "Teczka a b/Z linku.md", "{}", r.describe());
    let r = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--url",
            "https://example.com/a",
            "--title",
            "Klip",
            "--html",
            "<p>żółw</p>",
            "--no-pictures",
            "--folder",
            "Czytelnia: 2026?",
        ],
    );
    assert_eq!(r.text("path"), "Czytelnia 2026/Klip.md", "{}", r.describe());
    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "write",
            "Moje",
            "--folder",
            "Ext: a?",
            "--code",
            "return 1",
        ],
    );
    assert_eq!(r.text("path"), "Ext a/Moje.md", "{}", r.describe());
    let source = sandbox.root.join("źródło");
    write_file(&source.join("Notatka.md"), "notatka\n".as_bytes());
    let source = source.to_string_lossy().into_owned();
    let r = sandbox.run(
        &dir,
        &[
            "import",
            &source,
            "--from",
            "markdown",
            "--folder",
            "Import: stary?",
        ],
    );
    assert_eq!(r.text("folder"), "Import stary", "{}", r.describe());
    assert!(exists(&dir, "Import stary/Notatka.md"), "{}", r.describe());
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "folder", "move", "Projekty", "x<y>z"],
    );
    assert_eq!(r.text("path"), "x y z/Projekty", "{}", r.describe());
    // A hidden name is still refused, never renamed into a visible one.
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "page", "move", "Nowa", ".ukryty"],
    );
    assert_eq!(r.error_code(), "hidden_name", "{}", r.describe());
    // No folder was made as it was typed.
    for typed in [
        "Ważne: 2026?",
        "Projekty/Pod: folder?",
        "Teczka: a?b",
        "Czytelnia: 2026?",
        "Ext: a?",
        "Import: stary?",
        "x<y>z",
        ".ukryty",
    ] {
        assert!(!exists(&dir, typed), "{typed}");
    }
}

/// A rename rewrites the links of the notes that are UTF-8; a note that is not keeps every byte
/// and is named in the result (docs/CLI.md "Writing safely").
#[test]
fn a_rename_leaves_notes_that_are_not_utf8() {
    let mut sandbox = Sandbox::new("rename-not-utf8");
    let dir = sandbox.vault(&[
        ("Dom.md", "dom\n"),
        ("Dobra.md", "\u{FEFF}- [[Dom]] zażółć\r\n- gęślą #Dom\r\n"),
        ("Inna.md", "- nic\n"),
    ]);
    // "Zażółć gęślą jaźń [[Dom]] #Dom" as old Notepad saved it on Polish Windows (windows-1250).
    let cp1250: &[u8] = b"Za\xbf\xf3\xb3\xe6 g\xea\x9cl\xb9 ja\x9f\xf1 [[Dom]] #Dom\r\n";
    write_file(&Path::new(&dir).join("Stara.md"), cp1250);
    let names = |list: Vec<Value>| -> Vec<String> { list.iter().map(Value::to_qstring).collect() };
    let dry = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "--allow-destructive",
            "page",
            "rename",
            "Dom",
            "Chata",
        ],
    );
    assert_eq!(dry.code, 0, "{}", dry.describe());
    assert_eq!(dry.int("notes"), 1, "{}", dry.describe());
    let changes = dry.array("changes");
    assert_eq!(changes.len(), 1, "{}", dry.describe());
    assert_eq!(changes[0].get("path").to_qstring(), "Dobra.md");
    assert_eq!(names(dry.array("notUtf8")), ["Stara.md"]);
    assert!(dry.warned("not_utf8"), "{}", dry.describe());
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "page", "rename", "Dom", "Chata"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Chata.md");
    assert_eq!(names(r.array("rewritten")), ["Dobra.md"]);
    assert_eq!(names(r.array("notUtf8")), ["Stara.md"]);
    assert_eq!((r.int("notes"), r.int("links"), r.int("tags")), (1, 1, 1));
    assert!(r.warned("not_utf8"), "{}", r.describe());
    // Not a byte of the windows-1250 note changed; the UTF-8 one follows, its BOM and CRLF kept.
    assert_eq!(read(&dir, "Stara.md"), cp1250);
    assert_eq!(
        read(&dir, "Dobra.md"),
        "\u{FEFF}- [[Chata]] zażółć\r\n- gęślą #Chata\r\n".as_bytes()
    );
    // A rename that leaves no note out says nothing of the kind.
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "page",
            "rename",
            "Inna",
            "Jeszcze inna",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.array("notUtf8").is_empty(), "{}", r.describe());
    assert!(!r.warned("not_utf8"), "{}", r.describe());
}

/// A link out of the notebook — to a file, or a folder the app does not follow — is not read
/// (docs/CLI.md "The notebook"); a notebook that is itself reached through a link is.
#[cfg(unix)]
#[test]
fn links_out_of_the_notebook_are_not_read() {
    use std::os::unix::fs::symlink;

    let mut sandbox = Sandbox::new("links-out");
    let dir = sandbox.vault(&[("Dom.md", "dom\n")]);
    let notebook = Path::new(&dir);
    let outside = sandbox.root.join("poza");
    let secret = "zażółć gęślą jaźń\n";
    write_file(&outside.join("sekret.md"), secret.as_bytes());
    symlink(outside.join("sekret.md"), notebook.join("link.md")).expect("a link to a file");
    symlink(&outside, notebook.join("teczka")).expect("a link to a folder");
    // Today's daily note (NOW is 2026-10-14) as a link out too.
    std::fs::create_dir_all(notebook.join("journals")).expect("the journal folder");
    symlink(
        outside.join("sekret.md"),
        notebook.join("journals/2026-10-14.md"),
    )
    .expect("a linked day");
    let r = sandbox.run(&dir, &["page", "list"]);
    assert_eq!(r.int("total"), 1, "{}", r.describe());
    for reference in ["link.md", "link", "teczka/sekret.md", "teczka/sekret"] {
        let r = sandbox.run(&dir, &["page", "read", reference]);
        assert_eq!(r.code, 3, "{reference}: {}", r.describe());
        assert!(!r.out.contains("zażółć"), "{reference}: {}", r.describe());
    }
    // A day whose note is not the notebook's reads as a day without one.
    let r = sandbox.run(&dir, &["journal", "read"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!r.flag("exists"), "{}", r.describe());
    assert_eq!(r.text("content"), "");
    assert!(!r.out.contains("zażółć"), "{}", r.describe());
    // Nothing is written through the link, and a dry run shows nothing of what it leads to.
    let writes: [&[&str]; 3] = [
        &["--dry-run", "journal", "append", "wpis"],
        &["journal", "append", "wpis"],
        &["--dry-run", "capture", "wpis"],
    ];
    for args in writes {
        let r = sandbox.run(&dir, args);
        assert_ne!(r.code, 0, "{args:?}: {}", r.describe());
        assert!(!r.out.contains("zażółć"), "{args:?}: {}", r.describe());
    }
    assert_eq!(
        std::fs::read_to_string(outside.join("sekret.md")).expect("the file outside"),
        secret
    );
    // The notebook reached through a link: its pages are read and written as ever.
    let linked = sandbox.root.join("skrót do notatnika");
    symlink(notebook, &linked).expect("a link to the notebook");
    let linked = linked.to_string_lossy().into_owned();
    let r = sandbox.run(&linked, &["page", "read", "Dom"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("content"), "dom\n");
    let r = sandbox.run(&linked, &["page", "append", "Dom", "żółw"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read_text(&dir, "Dom.md"), "dom\n- żółw\n");
    let r = sandbox.run(&linked, &["page", "read", "link.md"]);
    assert_eq!(r.code, 3, "{}", r.describe());
}

#[test]
fn the_index_commands() {
    let mut sandbox = Sandbox::new("index");
    let dir = sandbox.vault(&[
        (
            "Zwierzęta/Żółw.md",
            "- żółw je sałatę #zwierzęta\n- Kot też\n",
        ),
        (
            "Notatka.md",
            "- [[Żółw]] i kot\n- zadanie ⏰ 2026-10-15 09:00\n",
        ),
        ("Budżet.md", "```calc\ncena = 12,5 zł\ncena * 2\n```\n"),
    ]);
    let r = sandbox.run(&dir, &["search", "zolw"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.array("hits")[0].get("path").to_qstring(),
        "Zwierzęta/Żółw.md"
    );
    let r = sandbox.run(&dir, &["tags"]);
    assert_eq!(r.array("tags")[0].get("tag").to_qstring(), "zwierzęta");
    let r = sandbox.run(&dir, &["tag", "#zwierzęta"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("total"), 1);
    let r = sandbox.run(&dir, &["backlinks", "Żółw"]);
    assert_eq!(r.array("items").len(), 1);
    let r = sandbox.run(&dir, &["links", "Notatka"]);
    assert_eq!(
        r.array("links")[0].get("resolved").to_qstring(),
        "Zwierzęta/Żółw.md"
    );
    let r = sandbox.run(&dir, &["unlinked", "Notatka"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let r = sandbox.run(&dir, &["calendar", "--from", "dziś", "--to", "jutro"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("items")[0].get("kind").to_qstring(), "reminder");
    let r = sandbox.run(&dir, &["calc", "page", "Budżet"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let blocks = r.array("blocks");
    let lines = blocks[0]
        .get("lines")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        lines.last().map(|l| l.get("value").to_qstring()),
        Some("25 zł".to_owned())
    );
    let r = sandbox.run(&dir, &["calc", "2 + 2 * 3"]);
    assert_eq!(r.text("value"), "8");
    let r = sandbox.run(&dir, &["calc", "2 +"]);
    assert_eq!(r.code, 6);
    let r = sandbox.run(&dir, &["date", "parse", "w piątek o 18"]);
    assert_eq!(r.text("spec"), "2026-10-16 18:00");
    let r = sandbox.run(&dir, &["date", "parse", "nic"]);
    assert_eq!(r.code, 6);
    let r = sandbox.run(&dir, &["info"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.result("counts").get("tags").to_integer(), 1);
    assert!(!r.result("gui").get("running").to_bool());
}

/// `in:journals` / `in:pages` filter the hits after the search: the notes of the other kind that
/// rank above must not use the list up.
#[test]
fn search_filters_do_not_lose_hits_behind_other_notes() {
    let mut sandbox = Sandbox::new("search-filters");
    // Thirty pages that rank above the daily notes for "żółw" (the word is their title).
    let mut files: Vec<(String, String)> = (1..=30)
        .map(|i| {
            (
                format!("Strony/Żółw {i:02}.md"),
                format!("żółw żółw żółw strona {i}\n"),
            )
        })
        .collect();
    for day in 1..=5 {
        files.push((
            format!("journals/2026-10-{day:02}.md"),
            "- długi wpis o zakupach, pracy i domu, na końcu żółw\n".to_owned(),
        ));
    }
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let dir = sandbox.vault(&borrowed);
    let r = sandbox.run(&dir, &["search", "in:journals zolw", "--limit", "5"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let hits = r.array("hits");
    assert_eq!(hits.len(), 5, "{}", r.describe());
    for hit in &hits {
        assert!(
            hit.get("path").to_qstring().starts_with("journals/"),
            "{}",
            r.describe()
        );
    }
    // The Polish filter, and a list shorter than the hits.
    let r = sandbox.run(&dir, &["search", "w:dziennik żółw", "--limit", "3"]);
    assert_eq!(r.array("hits").len(), 3, "{}", r.describe());
    // Pages only: every page, no daily note.
    let r = sandbox.run(&dir, &["search", "in:pages żółw", "--limit", "40"]);
    let hits = r.array("hits");
    assert_eq!(hits.len(), 30, "{}", r.describe());
    assert!(
        hits.iter()
            .all(|hit| hit.get("path").to_qstring().starts_with("Strony/")),
        "{}",
        r.describe()
    );
    // Without a filter the list is the best hits of both kinds, as ever.
    let r = sandbox.run(&dir, &["search", "żółw", "--limit", "40"]);
    assert_eq!(r.array("hits").len(), 35, "{}", r.describe());
}

#[test]
fn more_commands() {
    let mut sandbox = Sandbox::new("more");
    let dir = sandbox.vault(&[
        ("Projekty/Dom.md", "- [ ] Malowanie #dom\n"),
        ("Projekty/Ogród.md", "- trawa\n"),
        ("journals/2026-10-13.md", "- wczoraj [[Dom]]\n"),
        ("Archiwum/.keep", ""),
    ]);
    let r = sandbox.run(
        &dir,
        &["page", "list", "--folder", "Projekty", "--sort", "title"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("total"), 2);
    assert_eq!(
        r.array("pages")[0].get("path").to_qstring(),
        "Projekty/Dom.md"
    );
    let r = sandbox.run(&dir, &["page", "list"]);
    assert_eq!(r.array("pages").len(), 3);
    let r = sandbox.run(&dir, &["page", "list", "--folder", "Brak"]);
    assert_eq!(r.code, 3);
    let r = sandbox.run(&dir, &["journal", "read", "wczoraj", "--blocks"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.array("blocks")[0].get("text").to_qstring(),
        "wczoraj [[Dom]]"
    );
    let r = sandbox.run(
        &dir,
        &[
            "remind",
            "add",
            "Spotkanie",
            "--at",
            "9:00",
            "--date",
            "jutro",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "journals/2026-10-15.md");
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "folder",
            "move",
            "Projekty",
            "Archiwum",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Archiwum/Projekty");
    // still unique
    assert_eq!(
        read_text(&dir, "journals/2026-10-13.md"),
        "- wczoraj [[Dom]]\n"
    );
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "folder",
            "move",
            "Archiwum",
            "Archiwum/Projekty",
        ],
    );
    assert_eq!(r.code, 2, "{}", r.describe());
    assert_eq!(r.error_code(), "into_itself");
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "folder", "move", "Nie ma", "."],
    );
    assert_eq!(r.code, 3);
    let r = sandbox.run_with(&dir, &["calc", "--stdin"], b"a = 2\nb = 3\na * b\n");
    assert_eq!(r.text("value"), "6");
    let r = sandbox.run(&dir, &["--diff", "journal", "append", "z diffem"]);
    assert!(r.text("diff").contains("+- z diffem"), "{}", r.describe());
    let r = sandbox.run(&dir, &["--format", "text", "task", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(
        r.out
            .starts_with("[todo] Malowanie #dom  Archiwum/Projekty/Dom.md#L1@"),
        "{}",
        r.out
    );
    let r = sandbox.run(&dir, &["search", "trawa", "--limit", "1"]);
    assert_eq!(r.array("hits").len(), 1);
    let r = sandbox.run(&dir, &["search", "x", "--limit", "dużo"]);
    assert_eq!(r.code, 2);
    // Under a block: its last child, indented like its children.
    write_file(
        &Path::new(&dir).join("Lista.md"),
        "- rodzic ^p1\n  - dziecko\n- inny\n".as_bytes(),
    );
    let r = sandbox.run(&dir, &["page", "append", "Lista", "nowe", "--under", "^p1"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        read_text(&dir, "Lista.md"),
        "- rodzic ^p1\n  - dziecko\n  - nowe\n- inny\n"
    );
    assert!(r.text("ref").starts_with("Lista.md#L3@"));
}

/// A page whose name reads as a date ("Poniedziałek", "Weekend", "Jutro") is that page, as
/// [[Poniedziałek]] opens it in the app; `today` and ISO dates stay the daily notes, and a date
/// phrase no page is called is the daily note too.
#[test]
fn page_names_win_over_date_phrases() {
    let mut sandbox = Sandbox::new("names");
    let dir = sandbox.vault(&[
        ("Plan/Poniedziałek.md", "- bieganie\n"),
        ("Projekty/Weekend.md", "- działka\n"),
        ("Notatka.md", "- [[Poniedziałek]] i [[Weekend]]\n"),
    ]);
    let r = sandbox.run(&dir, &["page", "read", "Poniedziałek"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Plan/Poniedziałek.md");
    assert!(r.warned("ref_also_a_date"));
    let r = sandbox.run(&dir, &["page", "append", "Poniedziałek", "rozciąganie"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Plan/Poniedziałek.md");
    assert_eq!(
        read_text(&dir, "Plan/Poniedziałek.md"),
        "- bieganie\n- rozciąganie\n"
    );
    let r = sandbox.run(&dir, &["task", "add", "Pompki", "--page", "poniedziałek"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Plan/Poniedziałek.md");
    let r = sandbox.run(&dir, &["backlinks", "Weekend"]);
    assert_eq!(r.text("path"), "Projekty/Weekend.md");
    assert_eq!(r.array("items").len(), 1);
    assert!(!exists(&dir, "journals")); // no daily note written by mistake
    // The daily notes: `today`, a date, a phrase no page has.
    let r = sandbox.run(&dir, &["page", "append", "today", "dziś"]);
    assert_eq!(r.text("path"), "journals/2026-10-14.md");
    let r = sandbox.run(&dir, &["page", "read", "2026-10-19"]);
    assert_eq!(r.text("path"), "journals/2026-10-19.md");
    let r = sandbox.run(&dir, &["page", "read", "wtorek"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "journals/2026-10-20.md");
    assert!(!r.warned("ref_also_a_date"));
    // Two pages of that name: ambiguous, never the daily note.
    write_file(
        &Path::new(&dir).join("Archiwum/Weekend.md"),
        "- stary\n".as_bytes(),
    );
    let r = sandbox.run(&dir, &["page", "read", "Weekend"]);
    assert_eq!(r.code, 4, "{}", r.describe());
    assert_eq!(r.error_code(), "ambiguous_ref");
}

#[test]
fn dry_runs_show_the_real_change() {
    let mut sandbox = Sandbox::new("dry");
    let dir = sandbox.vault(&[
        ("templates/journal.md", "## {{weekday}}\n### Plan\n- \n"),
        ("Projekty/Dom.md", "- farba\n"),
        ("Notatka.md", "- [[Dom]] i #Dom\n"),
    ]);
    let dry = sandbox.run(&dir, &["--dry-run", "capture", "Kupić mleko jutro o 18"]);
    assert_eq!(dry.code, 0, "{}", dry.describe());
    assert!(dry.flag("dryRun"));
    assert!(dry.flag("created"));
    assert_eq!(
        dry.text("diff"),
        "--- a/journals/2026-10-14.md\n+++ b/journals/2026-10-14.md\n@@ -0,0 +1,3 @@\n+## Wednesday\n+### Plan\n+- [ ] Kupić mleko ⏰ 2026-10-15 18:00\n"
    );
    assert!(!exists(&dir, "journals"));
    let real = sandbox.run(&dir, &["capture", "Kupić mleko jutro o 18"]);
    assert_eq!(real.code, 0, "{}", real.describe());
    assert!(real.flag("created"));
    assert_eq!(real.text("ref"), dry.text("ref"));
    assert_eq!(real.int("line"), 2);
    assert_eq!(
        read_text(&dir, "journals/2026-10-14.md"),
        "## Wednesday\n### Plan\n- [ ] Kupić mleko ⏰ 2026-10-15 18:00\n"
    );
    // The same for task add and page append into a day without a note.
    let dry = sandbox.run(
        &dir,
        &["--dry-run", "task", "add", "Pompki", "--date", "jutro"],
    );
    assert!(
        dry.text("diff")
            .contains("+## Thursday\n+### Plan\n+- [ ] Pompki\n"),
        "{}",
        dry.describe()
    );
    let dry = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "page",
            "append",
            "2026-10-16",
            "x",
            "--under",
            "### Plan",
        ],
    );
    assert_eq!(dry.code, 0, "{}", dry.describe());
    assert!(dry.text("diff").contains("+## Friday\n"));
    assert!(!exists(&dir, "journals/2026-10-15.md"));
    assert!(!exists(&dir, "journals/2026-10-16.md"));

    // page create: the new page's text.
    let dry = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "page",
            "create",
            "Lista",
            "--content",
            "- chleb\n",
        ],
    );
    assert_eq!(
        dry.text("diff"),
        "--- a/Lista.md\n+++ b/Lista.md\n@@ -0,0 +1,1 @@\n+- chleb\n"
    );
    assert!(!exists(&dir, "Lista.md"));
    // page rename / move: every note whose links or tags follow.
    let dry = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "--allow-destructive",
            "page",
            "rename",
            "Dom",
            "Mieszkanie",
        ],
    );
    assert_eq!(dry.code, 0, "{}", dry.describe());
    let changes = dry.array("changes");
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].get("path").to_qstring(), "Notatka.md");
    assert_eq!(
        changes[0].get("diff").to_qstring(),
        "--- a/Notatka.md\n+++ b/Notatka.md\n@@ -1,1 +1,1 @@\n-- [[Dom]] i #Dom\n+- [[Mieszkanie]] i #Mieszkanie\n"
    );
    assert_eq!(dry.text("diff"), changes[0].get("diff").to_qstring());
    assert_eq!(read_text(&dir, "Notatka.md"), "- [[Dom]] i #Dom\n");
    assert!(exists(&dir, "Projekty/Dom.md"));
    // page / folder delete: what would go to the trash.
    let dry = sandbox.run(
        &dir,
        &["--dry-run", "--allow-destructive", "page", "delete", "Dom"],
    );
    assert_eq!(dry.array("files").len(), 1);
    assert_eq!(dry.array("files")[0].to_qstring(), "Projekty/Dom.md");
    assert_eq!(
        dry.text("diff"),
        "--- a/Projekty/Dom.md\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-- farba\n"
    );
    let dry = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "--allow-destructive",
            "folder",
            "delete",
            "Projekty",
        ],
    );
    assert_eq!(dry.array("files").len(), 1);
    assert_eq!(dry.array("files")[0].to_qstring(), "Projekty/Dom.md");
    assert!(dry.flag("folder"));
    assert!(exists(&dir, "Projekty/Dom.md"));
}

/// The clean-up, by the same rules as the app's (`brulion-app-shell`'s `cleanup_unread.rs`).
#[test]
fn cleanup_list_and_trash() {
    let mut sandbox = Sandbox::new("cleanup");
    let board = "{\"nodes\":[{\"id\":\"a\",\"type\":\"file\",\"file\":\"assets/tło.png\",\"x\":0,\"y\":0,\"width\":9,\"height\":9}],\"edges\":[]}";
    let damaged = board.replace("\"nodes\":[", "\"nodes\":[1,");
    let dir = sandbox.vault(&[
        ("Dom.md", "- [[Łąka]]\n"),
        ("Łąka.md", "- trawa\n"),
        ("Sierota.md", "- [ ] nic\n"),
        ("assets/tło.png", "png"),
        ("assets/sierota.png", "png"),
        ("Plany/Ogród.canvas", &damaged),
    ]);
    let write = |name: &str, text: &str| write_file(&Path::new(&dir).join(name), text.as_bytes());
    let paths = |r: &Run| -> Vec<String> {
        r.array("items")
            .iter()
            .map(|i| i.to_object().value("path").to_qstring())
            .collect()
    };
    let r = sandbox.run(&dir, &["cleanup", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(paths(&r), ["Sierota.md", "assets/sierota.png"]);
    let first = r.array("items")[0].to_object();
    assert_eq!(first.value("kind").to_qstring(), "orphanPage");
    assert_eq!(first.value("openTasks").to_integer(), 1);
    let unread = r.array("unread")[0].to_object();
    assert_eq!(unread.value("path").to_qstring(), "Plany/Ogród.canvas");
    assert_eq!(unread.value("reason").to_qstring(), "damaged");
    assert_eq!(r.warnings(), ["unread_file"]);
    assert!(!r.flag("uncertain"));

    // Moved: what is listed, and nothing else.
    let trash = ["--allow-destructive", "cleanup", "trash"];
    let run = |sandbox: &Sandbox, path: &str| {
        let mut args = trash.to_vec();
        args.push(path);
        sandbox.run(&dir, &args)
    };
    let r = sandbox.run(&dir, &["cleanup", "trash", "Sierota.md"]);
    assert_ne!(r.code, 0, "destructive");
    let r = run(&sandbox, "assets/tło.png");
    assert_eq!((r.code, r.error_code().as_str()), (4, "may_be_used"));
    let r = run(&sandbox, "Łąka.md");
    assert_eq!((r.code, r.error_code().as_str()), (4, "in_use"));
    write("Plany/Ogród.canvas", board);
    for used in ["assets/tło.png", "Łąka.md", "Dom.md"] {
        let r = run(&sandbox, used);
        assert_eq!((r.code, r.error_code().as_str()), (4, "in_use"), "{used}");
        assert!(exists(&dir, used));
    }
    let r = run(&sandbox, "nie ma.png");
    assert_eq!((r.code, r.error_code().as_str()), (3, "file_not_found"));
    let r = run(&sandbox, "assets/sierota.png");
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read(&dir, &r.text("trashPath")), b"png");
    // A name that begins with a space is another file's.
    write(" Sierota.md", "- a\n");
    let r = run(&sandbox, " Sierota.md");
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!exists(&dir, " Sierota.md") && exists(&dir, "Sierota.md"));
    let mut dry = vec!["--dry-run"];
    dry.extend(trash);
    dry.push("Sierota.md");
    assert_eq!(sandbox.run(&dir, &dry).code, 0);
    assert!(exists(&dir, "Sierota.md"));

    // Half of the board: what its text names is kept, and the rest is told. A locked note is
    // counted, never named.
    let half = &board[..board.find(".png").expect("the picture") + 4];
    write("Plany/Ogród.canvas", half);
    let r = sandbox.run(&dir, &["cleanup", "list"]);
    assert_eq!(paths(&r), ["Sierota.md"]);
    assert!(r.flag("uncertain"));
    write("Plany/Ogród.canvas", board);
    write("Sejf.mdenc", "{\"version\":\"3.0\"}");
    let r = sandbox.run(&dir, &["cleanup", "list"]);
    assert_eq!(paths(&r), ["Sierota.md"]);
    assert!(r.flag("uncertain"));
    assert_eq!(r.warnings(), ["locked_notes"]);
    assert!(!r.describe().contains("Sejf"), "{}", r.describe());
}

/// Matching rows for `brulion-cli cleanup list`: inline queries, dataview, ```base blocks,
/// gallery covers (percent-encoded and YAML `\u` escapes), and bookmarks (flat and grouped) stay
/// protected, while an ordinary word `(Linux)` leaves `Linux.md` offered.
#[test]
fn cleanup_list_keeps_query_cover_and_bookmark_refs() {
    let mut sandbox = Sandbox::new("cleanup_refs");
    let bookmarks = r#"{"items":[{"id":"1","type":"file","path":"Zakładka.md"},{"id":"2","type":"group","title":"Grupa","items":[{"id":"3","type":"file","path":"W grupie.md"}]},{"id":"4","type":"search","query":"Linux"}]}"#;
    let dir = sandbox.vault(&[
        ("Góra.md", "h:: 2000\n"),
        ("Jezioro.md", "- woda\n"),
        ("Wody/Jezioro/Śniardwy.md", "- mazury\n"),
        ("BazaCel.md", "- cel\n"),
        ("Zakładka.md", "- z\n"),
        ("W grupie.md", "- w\n"),
        ("Linux.md", "- system\n"),
        ("Sierota.md", "- nic\n"),
        ("assets/Góry 1.png", "png"),
        ("assets/Żółć.png", "png"),
        ("assets/sierota.png", "png"),
        (
            "Widok.md",
            concat!(
                "---\n",
                "banner: \"[](assets/Góry%201.png)\"\n",
                "okladka: \"assets/\\u017b\\u00f3\\u0142\\u0107.png\"\n",
                "---\n",
                "W tekscie (Linux).\n",
                "- inline: `= [[Góra]].h`\n",
                "```dataview\nLIST FROM \"Jezioro\"\n```\n",
                "```dataview\nTABLE file.mtime FROM \"Wody/Jezioro/\"\n```\n",
                "```base\nfilters:\n  and:\n    - file.hasLink(\"BazaCel\")\nviews:\n  - type: table\n    name: \"Linux\"\n    order:\n      - linux\n```\n",
            ),
        ),
        (".brulion/bookmarks.json", bookmarks),
    ]);
    let r = sandbox.run(&dir, &["cleanup", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let mut paths: Vec<String> = r
        .array("items")
        .iter()
        .map(|i| i.to_object().value("path").to_qstring())
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        ["Linux.md", "Sierota.md", "Widok.md", "assets/sierota.png"]
    );
}

#[test]
fn file_delete() {
    let mut sandbox = Sandbox::new("files");
    let dir = sandbox.vault(&[
        ("Dom.md", "- ![[plan żółwia.pdf]]\n"),
        ("plan żółwia.pdf", "%PDF-1.4"),
        ("Załączniki/zdjęcie.png", "png"),
    ]);
    // `page delete` keeps refusing an attachment.
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "page", "delete", "plan żółwia.pdf"],
    );
    assert_eq!(r.code, 2, "{}", r.describe());
    assert_eq!(r.error_code(), "not_a_page");
    // Destructive: not without the flag.
    let r = sandbox.run(&dir, &["file", "delete", "plan żółwia.pdf"]);
    assert_ne!(r.code, 0);
    assert!(exists(&dir, "plan żółwia.pdf"));
    // A dry run names the file and leaves it.
    let r = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "--allow-destructive",
            "file",
            "delete",
            "plan żółwia.pdf",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("files").len(), 1);
    assert_eq!(r.array("files")[0].to_qstring(), "plan żółwia.pdf");
    assert!(exists(&dir, "plan żółwia.pdf"));
    // The real run: to the trash, bytes kept.
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "file", "delete", "plan żółwia.pdf"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let trash_path = r.text("trashPath");
    assert!(trash_path.starts_with(".trash/"));
    assert!(!exists(&dir, "plan żółwia.pdf"));
    assert_eq!(read(&dir, &trash_path), b"%PDF-1.4");
    // A page is a file too.
    assert_eq!(
        sandbox
            .run(&dir, &["--allow-destructive", "file", "delete", "Dom.md"])
            .code,
        0
    );
    assert!(!exists(&dir, "Dom.md"));
    // Neither a missing file, nor a folder, nor anything inside the trash.
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "file", "delete", "nie ma.pdf"],
    );
    assert_eq!(r.code, 3, "{}", r.describe());
    assert_eq!(r.error_code(), "file_not_found");
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "file", "delete", "Załączniki"],
    );
    assert_eq!(r.code, 2, "{}", r.describe());
    assert_eq!(r.error_code(), "not_a_file");
    assert!(exists(&dir, "Załączniki/zdjęcie.png"));
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "file", "delete", &trash_path],
    );
    assert_ne!(r.code, 0);
    assert!(exists(&dir, &trash_path));
}

#[test]
fn page_write_can_empty_a_page() {
    let mut sandbox = Sandbox::new("empty");
    let dir = sandbox.vault(&[("Dom.md", "- farba\n")]);
    let hash = sandbox.run(&dir, &["page", "read", "Dom"]).text("hash");
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "page",
            "write",
            "Dom",
            "--content",
            "",
            "--expect-hash",
            &hash,
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(exists(&dir, "Dom.md"));
    assert!(read(&dir, "Dom.md").is_empty());
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "page",
            "write",
            "Dom",
            "--expect-hash",
            &hash,
        ],
    );
    assert_eq!(r.code, 2, "{}", r.describe()); // no text at all
    assert_eq!(r.error_code(), "text_required");
}

#[test]
fn polish_argv_and_standard_input() {
    let mut sandbox = Sandbox::new("polish");
    let dir = sandbox.vault(&[]);
    // LANG=C: argv is still UTF-8.
    let r = sandbox.spawn(
        &[
            "--vault",
            &dir,
            "--now",
            NOW,
            "journal",
            "append",
            "ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ",
        ],
        b"",
        &[("LANG", "C"), ("LC_ALL", "C")],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        read_text(&dir, "journals/2026-10-14.md"),
        "- ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n"
    );
    // Standard input, several lines.
    let r = sandbox.run_with(
        &dir,
        &["journal", "append", "--stdin"],
        "Zakupy:\nmleko\nżółty ser\n".as_bytes(),
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(
        read_text(&dir, "journals/2026-10-14.md").ends_with("- Zakupy:\n  mleko\n  żółty ser\n")
    );
    // Invalid UTF-8 is replaced and said.
    let r = sandbox.run_with(
        &dir,
        &["journal", "append", "--stdin"],
        b"z\xc5\x82y \xff bajt\n",
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.warned("stdin_invalid_utf8"));
    // A byte order mark in front (PowerShell, Notepad) goes, and is no invalid text.
    let r = sandbox.run_with(
        &dir,
        &["page", "create", "Nota", "--stdin"],
        b"\xef\xbb\xbfza\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87 g\xc4\x99\xc5\x9bl\xc4\x85\n",
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!r.warned("stdin_invalid_utf8"), "{}", r.describe());
    assert_eq!(read_text(&dir, "Nota.md"), "zażółć gęślą\n");
    // A large text on stdin (5 MB).
    let mut big = vec![b'a'; 5 * 1024 * 1024];
    big.push(b'\n');
    let r = sandbox.run_with(&dir, &["page", "create", "Duża", "--stdin"], &big);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read(&dir, "Duża.md").len(), big.len());
}

#[test]
fn two_processes_appending_lose_nothing() {
    // Two writers at once, each running the binary 25 times in a row, as two shell loops would.
    let mut sandbox = Sandbox::new("race");
    let dir = sandbox.vault(&[]);
    let writers: Vec<_> = ["A", "B"]
        .iter()
        .map(|who| {
            let dir = dir.clone();
            let home = sandbox.home();
            let who = (*who).to_owned();
            std::thread::spawn(move || {
                let mut failures = 0;
                for i in 0..25 {
                    let status = Command::new(env!("CARGO_BIN_EXE_brulion-cli-rs"))
                        .args([
                            "--vault",
                            &dir,
                            "--now",
                            NOW,
                            "journal",
                            "append",
                            &format!("{who} {i}"),
                        ])
                        .env("HOME", &home)
                        .env("XDG_CONFIG_HOME", home.join("config"))
                        .env("XDG_DATA_HOME", home.join("data"))
                        .env("XDG_STATE_HOME", home.join("state"))
                        .env("XDG_CACHE_HOME", home.join("cache"))
                        .env_remove("BRULION_VAULT")
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                    if !status.is_ok_and(|s| s.success()) {
                        failures += 1;
                    }
                }
                failures
            })
        })
        .collect();
    for writer in writers {
        assert_eq!(writer.join().expect("a writer"), 0);
    }
    let journal = read_text(&dir, "journals/2026-10-14.md");
    for i in 0..25 {
        assert!(journal.contains(&format!("- A {i}\n")), "A {i}");
        assert!(journal.contains(&format!("- B {i}\n")), "B {i}");
    }
    assert_eq!(journal.matches('\n').count(), 50);
}

#[test]
fn no_reminder_state_and_no_settings_file() {
    // After writes with reminders, the device state holds no reminder state; the app's settings
    // are never created.
    let mut sandbox = Sandbox::new("state");
    let dir = sandbox.vault(&[]);
    let state = sandbox.root.join("stan").to_string_lossy().into_owned();
    assert_eq!(
        sandbox
            .run(&dir, &["--state-dir", &state, "capture", "Leki dziś o 21"])
            .code,
        0
    );
    assert_eq!(
        sandbox
            .run(&dir, &["--state-dir", &state, "remind", "list"])
            .code,
        0
    );
    let store = std::fs::read_to_string(Path::new(&state).join("store.json")).unwrap_or_default();
    assert!(!store.contains("reminders/"));
    assert!(!sandbox.home().join("config").exists());
}

#[test]
fn comments() {
    // A shared notebook's comments: added (a file of its own), answered, listed as threads;
    // --dry-run writes nothing; an author is required.
    let mut sandbox = Sandbox::new("comments");
    let dir = sandbox.vault(&[("Projekty/Dom.md", "- parter ^k3f9ab\n")]);
    let r = sandbox.run(
        &dir,
        &[
            "comment",
            "add",
            "Dom",
            "Czy parter zostaje?",
            "--author",
            "Ania",
            "--block",
            "k3f9ab",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let comment = r.result("comment").to_object();
    let id = comment.value("id").to_qstring();
    assert!(id.starts_with("20261014-103000-ania-"), "{id}");
    assert_eq!(comment.value("page").to_qstring(), "Projekty/Dom.md");
    assert_eq!(comment.value("author").to_qstring(), "Ania");
    assert_eq!(comment.value("created").to_qstring(), "2026-10-14T10:30:00");
    assert_eq!(comment.value("text").to_qstring(), "Czy parter zostaje?");
    assert_eq!(comment.value("block").to_qstring(), "k3f9ab");
    assert!(!comment.value("resolved").to_bool());
    assert!(!comment.contains_key("replyTo"));
    let file = read_text(&dir, &format!(".brulion/comments/{id}.md"));
    assert!(file.starts_with("---\n"), "{file}");
    assert!(file.ends_with("---\nCzy parter zostaje?\n"), "{file}");
    let r = sandbox.run(
        &dir,
        &[
            "comment",
            "add",
            "Dom",
            "Tak.",
            "--author",
            "Jan",
            "--reply-to",
            &id,
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.result("comment").get("replyTo").to_qstring(),
        id,
        "{}",
        r.describe()
    );
    // A dry run writes nothing and says so.
    let r = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "comment",
            "add",
            "Dom",
            "Na próbę",
            "--author",
            "Jan",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("dryRun"));
    assert_eq!(r.result("comment").get("text").to_qstring(), "Na próbę");
    let kept = std::fs::read_dir(Path::new(&dir).join(".brulion/comments"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(kept, 2);
    // No author, blank author, no text, no such page, read-only.
    let r = sandbox.run(&dir, &["comment", "add", "Dom", "Bez autora"]);
    assert_eq!((r.code, r.error_code()), (2, "missing_argument".to_owned()));
    let r = sandbox.run(
        &dir,
        &["comment", "add", "Dom", "Bez autora", "--author", "   "],
    );
    assert_eq!((r.code, r.error_code()), (2, "no_author".to_owned()));
    let r = sandbox.run(&dir, &["comment", "add", "Dom", "   ", "--author", "Jan"]);
    assert_eq!((r.code, r.error_code()), (2, "empty_text".to_owned()));
    let r = sandbox.run(&dir, &["comment", "add", "Brak", "x", "--author", "Jan"]);
    assert_eq!(r.code, 3, "{}", r.describe());
    let r = sandbox.run(
        &dir,
        &[
            "--read-only",
            "comment",
            "add",
            "Dom",
            "x",
            "--author",
            "Jan",
        ],
    );
    assert_eq!((r.code, r.error_code()), (7, "read_only".to_owned()));
    // The text can come from standard input.
    let r = sandbox.run_with(
        &dir,
        &["--stdin", "comment", "add", "Dom", "--author", "Zosia"],
        "z wejścia — żółw\n".as_bytes(),
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.result("comment").get("text").to_qstring(),
        "z wejścia — żółw"
    );
    // The threads: the first comment with its answers (Zosia's has no answer: a thread of its own).
    let r = sandbox.run(&dir, &["comment", "list", "Projekty/Dom.md"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("page"), "Projekty/Dom.md");
    let threads = r.array("threads");
    assert_eq!(threads.len(), 2);
    assert_eq!(threads[0].get("author").to_qstring(), "Ania");
    assert_eq!(threads[0].get("block").to_qstring(), "k3f9ab");
    assert_eq!(threads[0].get("id").to_qstring(), id);
    let replies = threads[0]
        .get("replies")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].get("text").to_qstring(), "Tak.");
    assert_eq!(replies[0].get("author").to_qstring(), "Jan");
    assert!(
        threads[1]
            .get("replies")
            .as_array()
            .is_some_and(|r| r.is_empty())
    );
    // The text for people: answers indented.
    let r = sandbox.run(&dir, &["--format", "text", "comment", "list", "Dom"]);
    assert_eq!(
        r.out,
        "Ania (2026-10-14 10:30): Czy parter zostaje?\n    Jan (2026-10-14 10:30): Tak.\n\
         Zosia (2026-10-14 10:30): z wejścia — żółw\n"
    );
    // A page without comments.
    let other = sandbox.vault(&[("Pusta.md", "- nic\n")]);
    let r = sandbox.run(&other, &["comment", "list", "Pusta"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.array("threads").is_empty());
    let r = sandbox.run(&other, &["--format", "text", "comment", "list", "Pusta"]);
    assert_eq!(r.out, "No comments on Pusta.md\n");
}

#[test]
fn card_fit() {
    // docs/SYNTAX.md "Fitting the parameters": the review log read back, FSRS fitted to it, saved
    // in the notebook's settings only with --save (and not by a dry run).
    let mut sandbox = Sandbox::new("fit");
    // A hundred cards all remembered twenty and forty days after a first Good: FSRS's defaults
    // expect much less.
    let mut log = String::from("Powtórki fiszek: 2026-10.\n\n");
    for i in 0..100 {
        let card = format!(" · Karta {i} <!--k{i}-->\n");
        log.push_str(&format!("- 2026-08-01 10:00 dobrze · nowa{card}"));
        log.push_str(&format!("- 2026-08-21 10:00 dobrze · powtórka{card}"));
        log.push_str(&format!("- 2026-09-30 10:00 dobrze · powtórka{card}"));
    }
    let dir = sandbox.vault(&[
        ("Fiszki/Powtórki 2026-10.md", log.as_str()),
        ("Nauka.md", "#fiszki\nA::B\n"),
    ]);
    let r = sandbox.run(&dir, &["card", "fit"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("fitted"), "{}", r.describe());
    assert_eq!(r.int("cards"), 100);
    assert_eq!(r.int("reviews"), 200);
    assert_eq!(r.int("needed"), 64);
    assert!(r.result("lossAfter").to_double() < r.result("lossBefore").to_double());
    assert_eq!(r.array("weights").len(), 21);
    assert!(!r.flag("saved"));
    assert!(!exists(&dir, ".brulion/config.json"));
    let r = sandbox.run(&dir, &["--dry-run", "card", "fit", "--save"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!r.flag("saved"));
    assert!(!exists(&dir, ".brulion/config.json"));
    let r = sandbox.run(&dir, &["card", "fit", "--save"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("saved"));
    let config = parse(&read(&dir, ".brulion/config.json")).expect("the settings file is JSON");
    assert_eq!(
        config.get("flashcards").get("fsrsWeights"),
        r.result("weights"),
        "{}",
        r.describe()
    );
    // The next fit starts from what is saved (--from-defaults: from FSRS's defaults again).
    let saved = r.result("lossAfter").to_double();
    let defaults = r.result("lossBefore").to_double();
    let r = sandbox.run(&dir, &["card", "fit"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!((r.result("lossBefore").to_double() - saved).abs() < 1e-9);
    let r = sandbox.run(&dir, &["card", "fit", "--from-defaults"]);
    assert!((r.result("lossBefore").to_double() - defaults).abs() < 1e-9);
    // The text for people.
    let r = sandbox.run(
        &dir,
        &["--format", "text", "card", "fit", "--from-defaults"],
    );
    assert!(
        r.out
            .starts_with("Fitted to 200 reviews of 100 cards: log loss "),
        "{}",
        r.out
    );
    assert!(r.out.ends_with("\n"));
    // Too few reviews: said, nothing fitted.
    let small = sandbox.vault(&[(
        "Flashcards/Reviews 2026-10.md",
        "- 2026-10-01 10:00 good · new · A\n- 2026-10-05 10:00 again · review · A\n",
    )]);
    let r = sandbox.run(&small, &["card", "fit", "--save"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!r.flag("fitted"));
    assert_eq!(r.int("reviews"), 1);
    assert!(!exists(&small, ".brulion/config.json"));
    let r = sandbox.run(&small, &["--format", "text", "card", "fit"]);
    assert_eq!(
        r.out,
        "Not enough reviews to fit FSRS: 1 of the 64 needed (reviews a day or more after the last, of cards first seen in the log)\n"
    );
}

#[test]
fn calc_page_blocks_and_inline_calculations() {
    let mut sandbox = Sandbox::new("calcpage");
    let dir = sandbox.vault(&[(
        "Budżet.md",
        "```calc\na = 2\nb = a * 3\n```\nTekst `=2 + 3 * 4` i `=2 +` oraz `x`.\n",
    )]);
    let r = sandbox.run(&dir, &["calc", "page", "Budżet"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Budżet.md");
    let blocks = r.array("blocks");
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].get("startLine").to_integer(), 0);
    assert_eq!(blocks[0].get("endLine").to_integer(), 3);
    let lines = blocks[0]
        .get("lines")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(lines.len(), 2);
    // The line numbers are the page's.
    assert_eq!(lines[0].get("line").to_integer(), 1);
    assert_eq!(lines[1].get("line").to_integer(), 2);
    assert_eq!(lines[1].get("input").to_qstring(), "b = a * 3");
    assert_eq!(lines[1].get("value").to_qstring(), "6");
    assert_eq!(lines[1].get("assigned").to_qstring(), "b");
    let inline = r.array("inline");
    assert_eq!(inline.len(), 2);
    assert_eq!(inline[0].get("line").to_integer(), 4);
    assert_eq!(inline[0].get("expression").to_qstring(), "2 + 3 * 4");
    assert_eq!(inline[0].get("value").to_qstring(), "14");
    assert!(
        inline[0]
            .as_object()
            .is_some_and(|o| !o.contains_key("error"))
    );
    assert_eq!(inline[1].get("expression").to_qstring(), "2 +");
    assert!(!inline[1].get("error").to_qstring().is_empty());
    // The text: one line per result.
    let r = sandbox.run(&dir, &["--format", "text", "calc", "page", "Budżet"]);
    assert!(r.out.starts_with("a = 2  =  "), "{}", r.out);
    assert!(r.out.ends_with("b = a * 3  =  6\n"), "{}", r.out);
    // A page without calculations.
    let plain = sandbox.vault(&[("Zwykła.md", "- nic\n")]);
    let r = sandbox.run(&plain, &["calc", "page", "Zwykła"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.array("blocks").is_empty());
    assert!(r.array("inline").is_empty());
    let r = sandbox.run(&plain, &["calc", "page", "Brak"]);
    assert_eq!(r.code, 3, "{}", r.describe());
}

/// `calc page`: a code span inside fenced code is no inline calculation of the page.
#[test]
fn calc_page_leaves_fenced_code_alone() {
    let mut sandbox = Sandbox::new("calcfence");
    let dir = sandbox.vault(&[(
        "Budżet.md",
        "cena:: 12,50 zł\n\nRazem: `= cena * 2`\n\n```markdown\nPrzykład: `= nieznana * 2`\n```\n\n~~~\n`= 1 + 1`\n~~~\n\n- ```\n  `= 2 + 2`\n  ````\n\nPo: `= cena * 4`\n",
    )]);
    let r = sandbox.run(&dir, &["--lang", "pl", "calc", "page", "Budżet"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let inline = r.array("inline");
    let lines: Vec<i64> = inline.iter().map(|i| i.get("line").to_integer()).collect();
    assert_eq!(lines, [2, 16], "{}", r.describe());
    assert_eq!(inline[0].get("value").to_qstring(), "25 zł");
    assert_eq!(inline[1].get("value").to_qstring(), "50 zł");
    // An unclosed fence is code to the end of the page.
    let open = sandbox.vault(&[("Otwarty.md", "`= 1 + 1`\n```\n`= 2 + 2`\n")]);
    let r = sandbox.run(&open, &["calc", "page", "Otwarty"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let inline = r.array("inline");
    assert_eq!(inline.len(), 1, "{}", r.describe());
    assert_eq!(inline[0].get("value").to_qstring(), "2");
}

#[test]
fn block_links_and_the_history() {
    let mut sandbox = Sandbox::new("history");
    let dir = sandbox.vault(&[("Dom.md", "# Dom\n- farba\n")]);
    let r = sandbox.run(&dir, &["page", "read", "Dom", "--blocks"]);
    let farba = r
        .array("blocks")
        .iter()
        .find(|b| b.get("text").to_qstring() == "farba")
        .map(|b| b.get("ref").to_qstring())
        .unwrap_or_default();
    assert!(!farba.is_empty(), "{}", r.describe());
    // A dry run shows the change and writes nothing.
    let r = sandbox.run(&dir, &["--dry-run", "block", "link", &farba]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("dryRun"));
    assert!(r.flag("added"));
    assert!(r.text("diff").contains("^"), "{}", r.describe());
    assert_eq!(read_text(&dir, "Dom.md"), "# Dom\n- farba\n");
    let r = sandbox.run(&dir, &["block", "link", &farba]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let id = r.text("id");
    assert_eq!(id.chars().count(), 6);
    assert_eq!(r.text("ref"), format!("(({id}))"));
    assert_eq!(r.text("wikiLink"), format!("[[Dom#^{id}]]"));
    assert_eq!(r.text("embed"), format!("!(({id}))"));
    assert!(r.flag("added"));
    assert!(r.flag("changed"));
    assert_eq!(r.int("line"), 1);
    assert!(r.result("headingLink").is_undefined());
    assert_eq!(read_text(&dir, "Dom.md"), format!("# Dom\n- farba ^{id}\n"));
    // The same block again: the same id, nothing written.
    let r = sandbox.run(&dir, &["block", "link", &format!("Dom.md#^{id}")]);
    assert_eq!(r.text("id"), id);
    assert!(!r.flag("changed"));
    assert!(!r.flag("added"));
    // The text for people: its two links.
    let r = sandbox.run(
        &dir,
        &[
            "--format",
            "text",
            "block",
            "link",
            &format!("Dom.md#^{id}"),
        ],
    );
    assert_eq!(r.out, format!("(({id}))\n[[Dom#^{id}]]\n"));
    // A heading: also its link.
    let r = sandbox.run(&dir, &["block", "link", "Dom.md#L1"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("headingLink"), "[[Dom#Dom]]");
    // Refusals: no block named, a ref taken from another text, no such line.
    let r = sandbox.run(&dir, &["block", "link", "Dom"]);
    assert_eq!(
        (r.code, r.error_code()),
        (2, "item_ref_required".to_owned())
    );
    let r = sandbox.run(&dir, &["block", "link", "Dom.md#L2@deadbeef"]);
    assert_eq!(
        (r.code, r.error_code()),
        (4, "stale_ref".to_owned()),
        "{}",
        r.describe()
    );
    let r = sandbox.run(&dir, &["block", "link", "Dom.md#L99"]);
    assert_eq!(
        (r.code, r.error_code()),
        (3, "line_not_found".to_owned()),
        "{}",
        r.describe()
    );
    let r = sandbox.run(&dir, &["--read-only", "block", "link", "Dom.md#L2"]);
    assert_eq!(r.code, 7);
    // History: every write of the command line is a version with the reason "cli".
    let r = sandbox.run(&dir, &["history", "list", "Dom"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Dom.md");
    let versions = r.array("versions");
    assert!(!versions.is_empty(), "{}", r.describe());
    assert_eq!(versions[0].get("reason").to_qstring(), "cli");
    let time = versions[0].get("time").to_qstring();
    assert!(looks_like_stamp(&time), "{time}");
    assert!(versions[0].get("size").to_integer() > 0);
    let oldest = versions[versions.len() - 1].get("id").to_qstring();
    let r = sandbox.run(&dir, &["history", "show", &oldest]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("content"), "# Dom\n- farba\n");
    assert_eq!(r.int("size"), 14);
    assert_eq!(r.text("id"), oldest);
    assert!(!r.text("hash").is_empty());
    let r = sandbox.run(&dir, &["--format", "text", "history", "show", &oldest]);
    assert_eq!(r.out, "# Dom\n- farba\n");
    // Restoring replaces the page: only with --allow-destructive.
    let r = sandbox.run(&dir, &["history", "restore", "Dom", &oldest]);
    assert_eq!(r.code, 7, "{}", r.describe());
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "history", "restore", "Dom", &oldest],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("restored"), oldest);
    assert_eq!(read_text(&dir, "Dom.md"), "# Dom\n- farba\n");
    // A version is of one page only.
    write_file(&Path::new(&dir).join("Inny.md"), b"- inny\n");
    let r = sandbox.run(
        &dir,
        &["--allow-destructive", "history", "restore", "Inny", &oldest],
    );
    assert_eq!(
        (r.code, r.error_code()),
        (4, "version_of_another_page".to_owned()),
        "{}",
        r.describe()
    );
    assert_eq!(read_text(&dir, "Inny.md"), "- inny\n");
    // No such version.
    let r = sandbox.run(&dir, &["history", "show", "nie-ma"]);
    assert_eq!(
        (r.code, r.error_code()),
        (3, "version_not_found".to_owned())
    );
    assert_eq!(
        r.json.value("error").get("details").get("id").to_qstring(),
        "nie-ma"
    );
    // A deleted page keeps its versions (named by its path) and comes back by one of them.
    let kept = sandbox
        .run(&dir, &["history", "list", "Dom.md"])
        .array("versions");
    let newest = kept[0].get("id").to_qstring();
    let text = sandbox
        .run(&dir, &["history", "show", &newest])
        .text("content");
    let r = sandbox.run(&dir, &["--allow-destructive", "page", "delete", "Dom"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!exists(&dir, "Dom.md"));
    let r = sandbox.run(&dir, &["history", "list", "Dom.md"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!r.array("versions").is_empty());
    let r = sandbox.run(
        &dir,
        &[
            "--allow-destructive",
            "history",
            "restore",
            "Dom.md",
            &newest,
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read_text(&dir, "Dom.md"), text);
    // Without the device's history.
    let r = sandbox.run(&dir, &["--no-history", "history", "list", "Dom"]);
    assert_eq!(
        (r.code, r.error_code()),
        (5, "no_history".to_owned()),
        "{}",
        r.describe()
    );
}

/// `history restore` writes the bytes a version recorded — also when they are not UTF-8 (their
/// decoded text has U+FFFD where the letters were), and over a page that is not UTF-8.
#[test]
fn history_restore_brings_back_the_bytes_of_a_version_that_is_not_utf8() {
    let mut sandbox = Sandbox::new("restore-bytes");
    // "- wpis: zażółć gęślą jaźń" in windows-1250 (an old Notepad file) is what the device's
    // history kept; the page holds what a rewrite of its decoded text left of it.
    let cp1250: &[u8] = b"- wpis: za\xbf\xf3\xb3\xe6 g\xea\x9cl\xb9 ja\x9f\xf1\r\n";
    let lossy = "- wpis: za\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD} g\u{FFFD}\u{FFFD}l\u{FFFD} ja\u{FFFD}\u{FFFD}\r\n";
    let dir = sandbox.vault(&[("Stara.md", lossy)]);
    let state = sandbox.root.join("stan").to_string_lossy().into_owned();
    let history = brulion_vault::History::new(
        std::sync::Arc::new(brulion_vault::StdFs::new()),
        std::sync::Arc::new(brulion_vault::SystemClock),
        &format!("{state}/history"),
    );
    // (Recorded the day before NOW: 2026-10-13 12:00 UTC.)
    assert!(
        history.snapshot_bytes_at("Stara.md", cp1250, "sync", 1_791_892_800_000),
        "{}",
        history.error_string()
    );
    drop(history);
    let r = sandbox.run(
        &dir,
        &["--state-dir", &state, "history", "list", "Stara.md"],
    );
    let versions = r.array("versions");
    assert_eq!(versions.len(), 1, "{}", r.describe());
    let id = versions[0].get("id").to_qstring();
    // A dry run writes nothing.
    let dry = sandbox.run(
        &dir,
        &[
            "--state-dir",
            &state,
            "--allow-destructive",
            "--dry-run",
            "history",
            "restore",
            "Stara.md",
            &id,
        ],
    );
    assert_eq!(dry.code, 0, "{}", dry.describe());
    assert!(
        dry.flag("dryRun") && !dry.flag("changed"),
        "{}",
        dry.describe()
    );
    assert_eq!(read(&dir, "Stara.md"), lossy.as_bytes());
    let restore = |id: &str| {
        sandbox.run(
            &dir,
            &[
                "--state-dir",
                &state,
                "--allow-destructive",
                "history",
                "restore",
                "Stara.md",
                id,
            ],
        )
    };
    let r = restore(&id);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("changed"), "{}", r.describe());
    assert_eq!(r.text("restored"), id);
    assert!(r.warned("invalid_utf8"), "{}", r.describe());
    assert_eq!(read(&dir, "Stara.md"), cp1250);
    // What the restore replaced is a version too…
    let r = sandbox.run(
        &dir,
        &["--state-dir", &state, "history", "list", "Stara.md"],
    );
    let versions = r.array("versions");
    assert_eq!(versions.len(), 2, "{}", r.describe());
    let replaced = versions[0].get("id").to_qstring();
    assert_ne!(replaced, id);
    // …and the page goes back to it, although an edit of a page that is not UTF-8 is refused.
    let r = restore(&replaced);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("changed"), "{}", r.describe());
    assert_eq!(read(&dir, "Stara.md"), lossy.as_bytes());
    // The version the page holds already: nothing to write.
    let r = restore(&replaced);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!r.flag("changed"), "{}", r.describe());
    assert_eq!(read(&dir, "Stara.md"), lossy.as_bytes());
}

/// "2026-10-14 10:30:00".
fn looks_like_stamp(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 19
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b' ',
            13 | 16 => *c == b':',
            _ => c.is_ascii_digit(),
        })
}

#[test]
fn block_links_name_a_page_by_its_shortest_path() {
    // A page whose title another page has too: the link names it by the shortest folder path that
    // tells them apart (the app's "Copy link" and page menu alike).
    let mut sandbox = Sandbox::new("samenames");
    let dir = sandbox.vault(&[
        ("Dom.md", "- główny\n"),
        (
            "Archiwum/Projekty/Dom.md",
            "## Zażółć gęślą jaźń\n- farba\n",
        ),
        ("journals/2026-10-14.md", "- dziś\n"),
        ("Stare/2026-10-14.md", "- kopia\n"),
    ]);
    let r = sandbox.run(&dir, &["block", "link", "Archiwum/Projekty/Dom.md#L2"]); // "- farba"
    assert_eq!(r.code, 0, "{}", r.describe());
    let id = r.text("id");
    assert_eq!(r.text("wikiLink"), format!("[[Projekty/Dom#^{id}]]"));
    let r = sandbox.run(&dir, &["block", "link", "Archiwum/Projekty/Dom.md#L1"]); // the heading
    assert_eq!(r.text("headingLink"), "[[Projekty/Dom#Zażółć gęślą jaźń]]");
    assert_eq!(r.text("embed"), "![[Projekty/Dom#Zażółć gęślą jaźń]]");
    // A daily note keeps its file name (it reads as the date).
    let r = sandbox.run(&dir, &["block", "link", "journals/2026-10-14.md#L1"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.text("wikiLink"),
        format!("[[2026-10-14#^{}]]", r.text("id"))
    );
    // A line that cannot carry an id (the frontmatter).
    let with_front = sandbox.vault(&[("Metadane.md", "---\ntytuł: x\n---\n- a\n")]);
    let r = sandbox.run(&with_front, &["block", "link", "Metadane.md#L2"]);
    assert_eq!(
        (r.code, r.error_code()),
        (4, "no_block".to_owned()),
        "{}",
        r.describe()
    );
    assert_eq!(
        read_text(&with_front, "Metadane.md"),
        "---\ntytuł: x\n---\n- a\n"
    );
}

// ---- Batch 3: cards (extension-backed), habits, gym, obsidian settings, attachments/semantic
// search, extensions, uri ----

#[test]
fn card_notes() {
    // card notes / card review-note (docs/SYNTAX.md §15 "Notes to review"): the notes tagged
    // #review as a whole, their state in the frontmatter, the plugin's scheduling (NOW is 2026-10-14).
    let mut sandbox = Sandbox::new("card-notes");
    let dir = sandbox.vault(&[
        (
            "A.md",
            "---\ntags: [review]\nsr-due: 2026-10-10\nsr-interval: 3\nsr-ease: 250\n---\nTreść\n",
        ),
        ("Nauka/Nowa.md", "#review\nżółw\n"),
        ("Inna.md", "Bez tagu\n"),
    ]);
    let r = sandbox.run(&dir, &["card", "notes"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let notes = r.array("notes");
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].get("path").to_qstring(), "A.md");
    assert_eq!(notes[0].get("status").to_qstring(), "due");
    assert_eq!(
        notes[0].get("next").get("good").get("due").to_qstring(),
        "2026-10-27"
    );
    assert_eq!(notes[1].get("status").to_qstring(), "new");
    assert_eq!(r.result("counts").get("due").to_integer(), 1);
    assert_eq!(r.result("counts").get("new").to_integer(), 1);
    // Another tag of the notebook's own.
    let r = sandbox.run(&dir, &["card", "notes", "--review-tags", "nic"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("notes").len(), 0);

    // Nothing written by a dry run; then the frontmatter of the note, the rest as it was.
    let before = read(&dir, "A.md");
    let r = sandbox.run(&dir, &["--dry-run", "card", "review-note", "A", "good"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read(&dir, "A.md"), before);
    let r = sandbox.run(&dir, &["card", "review-note", "A", "good"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.result("after").get("due").to_qstring(), "2026-10-27");
    assert_eq!(
        read_text(&dir, "A.md"),
        "---\ntags: [review]\nsr-due: 2026-10-27\nsr-interval: 13\nsr-ease: 250\n---\nTreść\n"
    );
    // A new note gets a frontmatter; by its path, the Polish grade.
    let r = sandbox.run(&dir, &["card", "review-note", "Nauka/Nowa.md", "łatwe"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        read_text(&dir, "Nauka/Nowa.md"),
        "---\nsr-due: 2026-10-18\nsr-interval: 4\nsr-ease: 270\n---\n#review\nżółw\n"
    );
    let r = sandbox.run(&dir, &["card", "notes", "--due"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("notes").len(), 0);
    // Mistakes: a grade that is none, a note without the tag, a note that does not exist.
    let r = sandbox.run(&dir, &["card", "review-note", "A", "again"]);
    assert_eq!((r.code, r.error_code()), (2, "bad_argument".to_owned()));
    let r = sandbox.run(&dir, &["card", "review-note", "Inna", "good"]);
    assert_eq!((r.code, r.error_code()), (2, "not_review_note".to_owned()));
    assert_eq!(read_text(&dir, "Inna.md"), "Bez tagu\n");
    let r = sandbox.run(&dir, &["card", "review-note", "Brak", "good"]);
    assert_eq!((r.code, r.error_code()), (3, "note_not_found".to_owned()));
}

#[test]
fn cards_list_due_show_review_stats() {
    let mut sandbox = Sandbox::new("cards-flow");
    let dir = sandbox.vault(&[(
        "Geografia.md",
        "#fiszki\nStolica Peru::Lima\nStolica Polski::Warszawa\n",
    )]);
    let r = sandbox.run(&dir, &["card", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let cards = r.array("cards");
    assert_eq!(cards.len(), 2);
    let id = cards[0].get("id").to_qstring();
    assert!(!id.is_empty());

    let r = sandbox.run(&dir, &["card", "due"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("cards").len(), 2);

    let r = sandbox.run(&dir, &["card", "show", &id]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("id"), id);
    assert!(r.result("next").is_object());

    // Dry-run review writes nothing; real review updates the page and card stats.
    let before = read(&dir, "Geografia.md");
    let r = sandbox.run(&dir, &["--dry-run", "card", "review", &id, "good"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read(&dir, "Geografia.md"), before);

    let r = sandbox.run(&dir, &["card", "grade", &id, "dobrze"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!r.result("after").get("due").to_qstring().is_empty());
    assert_ne!(read(&dir, "Geografia.md"), before);

    let r = sandbox.run(&dir, &["card", "stats"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("total"), 2);

    // Errors.
    let r = sandbox.run(&dir, &["card", "show", "nie-ma"]);
    assert_eq!((r.code, r.error_code()), (3, "card_not_found".to_owned()));
    let r = sandbox.run(&dir, &["card", "review", &id, "nieznana"]);
    assert_eq!((r.code, r.error_code()), (2, "bad_argument".to_owned()));
    let r = sandbox.run(&dir, &["--read-only", "card", "review", &id, "good"]);
    assert_eq!(r.code, 7, "{}", r.describe());
}

/// Ten daily habits checked for ten years: `habit list` reads every check, a tick only those of its
/// day.
#[test]
fn habits_of_a_long_history() {
    const NAMES: [&str; 10] = [
        "Medytacja",
        "Ćwiczenia żółwia",
        "Czytanie książek",
        "Bieg",
        "Zażółć gęślą jaźń",
        "Joga",
        "Leki",
        "Nauka języka",
        "Spacer z psem",
        "Wczesna pobudka",
    ];
    let mut sandbox = Sandbox::new("long-habits");
    let defined = NAMES.map(|name| format!("- {name}\n  habit:: codziennie\n"));
    // NOW is Wednesday 2026-10-14: up to the day before.
    let days = date(2016, 10, 16).series(1.day());
    let days = days.take_while(|day| *day < date(2026, 10, 14));
    let mut notes = vec![("Nawyki.md".to_owned(), defined.concat())];
    for day in days {
        // (Missed once, on New Year's Eve of 2025.)
        let done = |name: &&str| *name != "Bieg" || day != date(2025, 12, 31);
        let checks = NAMES.iter().filter(|name| done(name));
        let checks = checks.map(|name| format!("- [x] {name} #nawyk ✅ {day}\n"));
        notes.push((format!("journals/{day}.md"), checks.collect()));
    }
    let long = i64::try_from(notes.len()).unwrap() - 1;
    let notes: Vec<(&str, &str)> = notes.iter().map(|(p, t)| (&**p, &**t)).collect();
    let dir = sandbox.vault(&notes);

    let r = sandbox.run(&dir, &["habit", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let habits = r.array("habits");
    assert_eq!(habits.len(), NAMES.len());
    for (habit, name) in habits.iter().zip(NAMES) {
        assert_eq!(habit.get("name").to_qstring(), name);
        let done = habit.get("done").to_integer();
        let streak = habit.get("streak");
        let (current, longest) = (streak.get("current"), streak.get("longest"));
        let streak = (current.to_integer(), longest.to_integer());
        if name == "Bieg" {
            let since = 286; // from 2026-01-01
            assert_eq!((done, streak), (long - 1, (since, long - 1 - since)));
        } else {
            assert_eq!((done, streak), (long, (long, long)), "{name}");
        }
    }

    let r = sandbox.run(&dir, &["habit", "tick", "ćwiczenia ŻÓŁWIA"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let day = ["--date", "2017-03-01"];
    let r = sandbox.run(&dir, &["habit", "set", "Leki", "skipped", day[0], day[1]]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("before"), "done");
    assert!(read_text(&dir, "journals/2017-03-01.md").contains("- [-] Leki #nawyk"));
}

#[test]
fn habits() {
    // NOW is Wednesday 2026-10-14.
    let mut sandbox = Sandbox::new("habits");
    let dir = sandbox.vault(&[
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n- Czytanie książek\n  habit:: 3 razy w tygodniu\n- Coś\n  habit:: kiedy mi się zachce\n",
        ),
        ("templates/journal.md", "# Dzień\n- \n"),
        (
            "journals/2026-10-12.md",
            "- [x] Medytacja #nawyk\r\n- [x] Spacer #nawyk\r\n",
        ),
        (
            "journals/2026-10-13.md",
            "- [x] Medytacja #nawyk\n- [x] Czytanie książek #habit\n",
        ),
    ]);
    let r = sandbox.run(&dir, &["habit", "list", "--days", "3"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let list = r.array("habits");
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].get("name").to_qstring(), "Medytacja");
    assert_eq!(list[0].get("streak").get("current").to_integer(), 2);
    assert!(list[0].get("today").get("due").to_bool());
    assert_eq!(list[0].get("today").get("mark").to_qstring(), "");
    assert_eq!(list[0].get("days").as_array().map(Vec::len), Some(3));
    assert_eq!(list[0].get("days").at(2).get("state").to_qstring(), "due");
    assert!((list[0].get("rate").to_double() - 1.0).abs() < 1e-9);
    assert_eq!(list[1].get("period").get("done").to_integer(), 1);
    assert_eq!(list[1].get("period").get("target").to_integer(), 3);
    assert_eq!(
        list[2].get("problem").to_qstring(),
        "schedule_not_understood"
    );
    assert_eq!(r.array("undefined"), vec![Value::from("spacer")]);

    // Tick today: the note is created from the template; the rest of the notes stay.
    let r = sandbox.run(&dir, &["--lang", "pl", "habit", "tick", "medytacja"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("created"));
    assert_eq!(r.text("mark"), "done");
    assert_eq!(
        read_text(&dir, "journals/2026-10-14.md"),
        "# Dzień\n- [x] Medytacja #nawyk ✅ 2026-10-14\n"
    );
    let r = sandbox.run(&dir, &["habit", "list"]);
    assert_eq!(
        r.array("habits")[0]
            .get("streak")
            .get("current")
            .to_integer(),
        3
    );
    // Ticking again changes nothing; a past day next to its checks, CRLF kept; a multi-word name.
    let r = sandbox.run(&dir, &["habit", "tick", "Medytacja"]);
    assert!(!r.flag("changed"));
    let r = sandbox.run(
        &dir,
        &[
            "--lang",
            "pl",
            "habit",
            "set",
            "Czytanie książek",
            "pominięte",
            "--date",
            "przedwczoraj",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        read_text(&dir, "journals/2026-10-12.md"),
        "- [x] Medytacja #nawyk\r\n- [x] Spacer #nawyk\r\n- [-] Czytanie książek #nawyk ❌ 2026-10-14\r\n"
    );
    assert_eq!(r.int("line"), 2);
    let r = sandbox.run(
        &dir,
        &[
            "habit",
            "set",
            "Czytanie książek",
            "open",
            "--date",
            "2026-10-12",
        ],
    );
    assert_eq!(r.text("before"), "skipped");
    assert!(
        read_text(&dir, "journals/2026-10-12.md").ends_with("- [ ] Czytanie książek #nawyk\r\n")
    );
    // Open on a day without a note writes nothing; a dry run writes nothing.
    let r = sandbox.run(
        &dir,
        &["habit", "set", "Medytacja", "open", "--date", "2026-10-01"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!exists(&dir, "journals/2026-10-01.md"));
    let r = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "habit",
            "skip",
            "Medytacja",
            "--date",
            "2026-10-02",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!exists(&dir, "journals/2026-10-02.md"));
    // Errors.
    let r = sandbox.run(&dir, &["habit", "tick", "Pływanie"]);
    assert_eq!((r.code, r.error_code()), (3, "habit_not_found".to_owned()));
    assert_eq!(
        r.json
            .value("error")
            .get("details")
            .get("habits")
            .as_array()
            .map(Vec::len),
        Some(3)
    );
    let r = sandbox.run(&dir, &["habit", "set", "Medytacja", "może"]);
    assert_eq!(r.code, 2, "{}", r.describe());
    let r = sandbox.run(&dir, &["--read-only", "habit", "tick", "Medytacja"]);
    assert_eq!(r.code, 7, "{}", r.describe());
    let r = sandbox.run(&dir, &["--format", "text", "habit", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.out.contains("[x] Medytacja"), "{}", r.out);
}

#[test]
fn habits_german_state_words() {
    // NOW is Wednesday 2026-10-14.
    let mut sandbox = Sandbox::new("habits-de");
    let dir = sandbox.vault(&[
        (
            "Gewohnheiten.md",
            "- Ćwiczenia für Rücken\n  habit:: täglich\n- Lesen & Medytacja\n  habit:: codziennie\n",
        ),
        ("templates/journal.md", "# Tag\n- \n"),
    ]);

    // German words with umlauts (NFC and NFD), digraphs, stripped diacritics, and mixed case on
    // mixed Polish/German habit names.
    let cases = [
        ("Übersprungen", "skipped", "- [-]"),
        ("Erledigt", "done", "- [x]"),
        ("offen", "open", "- [ ]"),
        ("uebersprungen", "skipped", "- [-]"),
        ("fertig", "done", "- [x]"),
        ("keine", "open", "- [ ]"),
        ("U\u{0308}BERSPRUNGEN", "skipped", "- [-]"),
        ("JA", "done", "- [x]"),
        ("Rückgängig", "open", "- [ ]"),
        ("abgebrochen", "skipped", "- [-]"),
        ("erledigt", "done", "- [x]"),
        ("kein", "open", "- [ ]"),
        ("ubersprungen", "skipped", "- [-]"),
        ("nein", "open", "- [ ]"),
        ("Überspringen", "skipped", "- [-]"),
        ("rueckgaengig", "open", "- [ ]"),
    ];
    for (word, want_mark, want_prefix) in cases {
        let r = sandbox.run(
            &dir,
            &["--lang", "de", "habit", "set", "Ćwiczenia für Rücken", word],
        );
        assert_eq!(r.code, 0, "{word}: {}", r.describe());
        assert_eq!(r.text("mark"), want_mark, "{word}");
        assert!(
            read_text(&dir, "journals/2026-10-14.md")
                .contains(&format!("{want_prefix} Ćwiczenia für Rücken #habit")),
            "{word}: {}",
            read_text(&dir, "journals/2026-10-14.md")
        );
    }

    // German date phrase alongside German state word on a second mixed-language habit.
    let r = sandbox.run(
        &dir,
        &[
            "--lang",
            "de",
            "habit",
            "set",
            "Lesen & Medytacja",
            "übersprungen",
            "--date",
            "gestern",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("date"), "2026-10-13");
    assert_eq!(r.text("mark"), "skipped");
    assert_eq!(
        read_text(&dir, "journals/2026-10-13.md"),
        "# Tag\n- [-] Lesen & Medytacja #habit ❌ 2026-10-14\n"
    );

    // Invalid state word reports German words beside English and Polish.
    let r = sandbox.run(
        &dir,
        &[
            "--lang",
            "de",
            "habit",
            "set",
            "Ćwiczenia für Rücken",
            "vielleicht",
        ],
    );
    assert_eq!((r.code, r.error_code()), (2, "bad_argument".to_owned()));
    let message = r.json.value("error").get("message").to_qstring();
    for word in [
        "done",
        "skipped",
        "open",
        "zrobione",
        "pominięte",
        "brak",
        "erledigt",
        "übersprungen",
        "offen",
    ] {
        assert!(
            message.contains(word),
            "bad_argument message lacks {word:?}: {message}"
        );
    }
}

#[test]
fn gym() {
    // NOW is Wednesday 2026-10-14: the weeks of 2026-10-05 and 2026-10-12.
    let mut sandbox = Sandbox::new("gym");
    let dir = sandbox.vault(&[
        (
            "journals/2026-10-05.md",
            "- Trening A #trening\n  - [x] [[Przysiad]] 100 kg 5×5\n  - [x] [[Podciąganie]] MC × 10\n- 80 kg #waga\n",
        ),
        (
            "journals/2026-10-13.md",
            "- Trening B #trening\r\n  - [x] [[Martwy ciąg]] 140 kg 1×5\r\n- 81 kg 20 % #waga\r\n",
        ),
    ]);
    let r = sandbox.run(&dir, &["--lang", "pl", "gym", "volume", "--weeks", "2"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.array("weeks"),
        vec![Value::from("2026-10-05"), Value::from("2026-10-12")]
    );
    assert!((r.array("totals")[0].to_double() - 3300.0).abs() < 1e-6); // 2500 + 80 kg × 10
    assert!((r.array("totals")[1].to_double() - 700.0).abs() < 1e-6);
    assert_eq!(r.array("muscles")[0].get("id").to_qstring(), "quadriceps");
    assert_eq!(
        r.array("muscles")[0].get("name").to_qstring(),
        "czworogłowe uda"
    );
    // In pounds.
    let r = sandbox.run(&dir, &["gym", "volume", "--weeks", "2", "--unit", "lb"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("unit"), "lb");
    assert!((r.array("totals")[1].to_double() - 1543.2).abs() < 1e-6);

    // The log, a weigh-in written at the end of today's note, CRLF kept in another day's.
    let r = sandbox.run(&dir, &["gym", "weights"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("entries").len(), 2);
    assert!((r.result("fat").to_double() - 20.0).abs() < 1e-6);
    let r = sandbox.run(
        &dir,
        &[
            "--lang",
            "pl",
            "gym",
            "weigh",
            "82,5",
            "--fat",
            "18",
            "--note",
            "rano, na czczo",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("line"), "82,5 kg 18 % rano, na czczo #waga");
    assert_eq!(
        read_text(&dir, "journals/2026-10-14.md"),
        "- 82,5 kg 18 % rano, na czczo #waga\n"
    );
    let r = sandbox.run(
        &dir,
        &[
            "--lang", "pl", "gym", "weigh", "181 lb", "--date", "wczoraj",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        read_text(&dir, "journals/2026-10-13.md"),
        "- Trening B #trening\r\n  - [x] [[Martwy ciąg]] 140 kg 1×5\r\n- 81 kg 20 % #waga\r\n- 181 lb #waga\r\n"
    );
    let r = sandbox.run(
        &dir,
        &[
            "--lang",
            "en",
            "--dry-run",
            "gym",
            "weigh",
            "80.5",
            "--date",
            "2026-10-01",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!exists(&dir, "journals/2026-10-01.md"));
    let r = sandbox.run(&dir, &["gym", "weights", "--from", "2026-10-13"]);
    assert_eq!(r.array("entries").len(), 3);
    assert!((r.result("latest").to_double() - 82.5).abs() < 1e-6);

    // The catalog: names in either language, filters, one exercise with its instructions.
    let r = sandbox.run(
        &dir,
        &[
            "--lang",
            "pl",
            "gym",
            "exercises",
            "martwy",
            "ciąg",
            "--limit",
            "3",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("exercises").len(), 3);
    assert_eq!(r.array("exercises")[0].get("id").to_qstring(), "deadlift");
    let r = sandbox.run(
        &dir,
        &[
            "gym",
            "exercises",
            "--muscle",
            "biceps",
            "--equipment",
            "cable",
        ],
    );
    assert!(r.int("total") >= 5);
    let r = sandbox.run(&dir, &["gym", "exercise", "face-pull"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!r.array("instructions").is_empty());
    // Its free-exercise-db frames (start, end), and no media without an exercise note.
    let pictures = r.array("pictures");
    assert_eq!(pictures.len(), 2, "{}", r.describe());
    assert!(
        pictures[0]
            .to_qstring()
            .starts_with("https://raw.githubusercontent.com/yuhonas/free-exercise-db/")
    );
    assert!(r.array("media").is_empty());

    // Errors.
    let r = sandbox.run(&dir, &["gym", "exercise", "nie-ma"]);
    assert_eq!(
        (r.code, r.error_code()),
        (3, "exercise_not_found".to_owned())
    );
    let r = sandbox.run(&dir, &["gym", "exercises", "--muscle", "skrzydła"]);
    assert_eq!((r.code, r.error_code()), (2, "bad_argument".to_owned()));
    let r = sandbox.run(&dir, &["gym", "weigh", "dużo"]);
    assert_eq!(r.code, 2, "{}", r.describe());
    let r = sandbox.run(&dir, &["--read-only", "gym", "weigh", "80"]);
    assert_eq!(r.code, 7, "{}", r.describe());
    let r = sandbox.run(&dir, &["--format", "text", "--lang", "pl", "gym", "volume"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.out.contains("czworogłowe uda"), "{}", r.out);
}

#[test]
fn obsidian_vault_settings() {
    // An Obsidian vault without .brulion/config.json: its daily notes settings are used.
    let mut sandbox = Sandbox::new("obsidian-vault");
    let dir = sandbox.vault(&[
        (
            ".obsidian/daily-notes.json",
            r#"{"folder":"Dziennik","format":"DD.MM.YYYY"}"#,
        ),
        ("Dziennik/13.10.2026.md", "- wtorek\n"),
    ]);
    let r = sandbox.run(&dir, &["info"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.result("config").get("journalsFolder").to_qstring(),
        "Dziennik"
    );
    assert_eq!(
        r.array("configFromObsidian")[0].to_qstring(),
        "journalsFolder"
    );
    let r = sandbox.run(&dir, &["journal", "path", "2026-10-20"]);
    assert_eq!(r.text("path"), "Dziennik/20.10.2026.md");
    let r = sandbox.run(&dir, &["journal", "append", "Kupić żurek"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read_text(&dir, "Dziennik/14.10.2026.md"), "- Kupić żurek\n");
    assert!(!exists(&dir, ".brulion/config.json"));
}

#[test]
fn search_attachments() {
    use std::sync::Arc;

    use brulion_attachments::{
        Kind, Manifest, ManifestEntry, Page, PageSource, Record, encode_manifest, encode_record,
        manifest_file_name, record_file_name,
    };
    use brulion_vault::{StdFs, SystemClock, Vault, VaultClock, VaultFs};

    let mut sandbox = Sandbox::new("search-attachments");
    let dir = sandbox.vault(&[
        ("Notatka.md", "- żółw w notatce\n"),
        ("assets/Wykład 3.pdf", "%PDF-1.4 (bytes the app read)"),
        ("assets/Stary.pdf", "%PDF-1.4 (changed since)"),
    ]);
    let cache = PathBuf::from(sandbox.cache_dir()).join("attachment-text");
    std::fs::create_dir_all(cache.join("notebooks")).expect("cache dir");
    let lecture = Record {
        kind: Kind::Pdf,
        extractor: 0,
        page_count: 3,
        locked: false,
        unreadable: false,
        pages: vec![
            Page {
                source: PageSource::TextLayer,
                text: "Wstęp do kursu".into(),
                ..Page::default()
            },
            Page {
                source: PageSource::NeedsOcr,
                ..Page::default()
            },
            Page {
                source: PageSource::TextLayer,
                text: "Strona trzecia: żółw idzie powoli".into(),
                ..Page::default()
            },
        ],
    };
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&dir, "", fs.clone(), clock);
    let _ = vault.open();
    let mut manifest = Manifest::new();
    for path in ["assets/Wykład 3.pdf", "assets/Stary.pdf"] {
        let hash = brulion_crypto::sha256(path.as_bytes()).to_vec();
        let st = vault.stat(path).expect("file stat");
        // Stary.pdf: read when it was one byte shorter.
        manifest.insert(
            path.to_owned(),
            ManifestEntry {
                size: if path.contains("Stary") {
                    st.size - 1
                } else {
                    st.size
                },
                mtime: st.mtime,
                hash: hash.clone(),
            },
        );
        write_file(
            &cache.join(record_file_name(&hash)),
            &encode_record(&lecture),
        );
    }
    let vault_id = Vault::id_for_path(fs.as_ref(), &dir);
    write_file(
        &cache.join(manifest_file_name(&vault_id)),
        &encode_manifest(&manifest),
    );

    let r = sandbox.run(&dir, &["search", "zolw"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("hits").len(), 1);
    assert!(r.result("attachments").is_undefined());

    let r = sandbox.run(&dir, &["search", "--attachments", "zolw"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("hits").len(), 1);
    let found = r.array("attachments");
    assert_eq!(found.len(), 1); // not Stary.pdf: changed since
    assert_eq!(found[0].get("path").to_qstring(), "assets/Wykład 3.pdf");
    assert_eq!(found[0].get("kind").to_qstring(), "pdf");
    assert_eq!(found[0].get("page").to_integer(), 3);
    assert_eq!(found[0].get("pageCount").to_integer(), 3);
    assert!(found[0].get("excerpt").to_qstring().contains("żółw idzie"));
    assert_eq!(found[0].get("find").to_qstring(), "żółw");

    // Filters: in:pdf searches the attachments alone; in:notes never them.
    let r = sandbox.run(&dir, &["search", "in:pdf", "zolw"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.array("hits").is_empty());
    assert_eq!(r.array("attachments").len(), 1);
    let r = sandbox.run(&dir, &["search", "--attachments", "w:notatki zolw"]);
    assert_eq!(r.array("hits").len(), 1);
    assert!(r.result("attachments").is_undefined());
    let r = sandbox.run(&dir, &["search", "in:pdf"]);
    assert_ne!(r.code, 0);
}

#[test]
fn search_semantic() {
    // search --semantic runs real local hybrid vector search over brulion-semantic.
    let mut sandbox = Sandbox::new("search-semantic");
    let dir = sandbox.vault(&[
        ("Szarlotka babci.md", "- jabłka i kruszonka\n"),
        ("Notatka.md", "- żółw w notatce\n- żółw je sałatę\n"),
    ]);
    let plain = sandbox.run(&dir, &["search", "zolw"]);
    assert_eq!(plain.code, 0, "{}", plain.describe());
    let r = sandbox.run(&dir, &["search", "--semantic", "zolw"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(
        !r.array("hits").is_empty(),
        "expected semantic hits: {}",
        r.describe()
    );
    assert_eq!(
        r.array("hits")[0].get("path").to_qstring(),
        plain.array("hits")[0].get("path").to_qstring()
    );
    let semantic = r.result("semantic");
    assert!(semantic.get("used").to_bool_or(false));
    assert_eq!(semantic.get("engine").to_qstring(), "local-ngram-tfidf-v1");
    assert_eq!(semantic.get("indexedNotes").to_integer(), 2);
    assert!(!r.warned("semantic_unavailable"));
}

#[test]
fn extensions_for_agents() {
    let mut sandbox = Sandbox::new("extensions-agents");
    let r = sandbox.cli(&["extension", "docs"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.text("text").contains("## The API (`brulion`)"));
    assert!(
        r.array("sections")
            .iter()
            .any(|v| v.to_qstring() == "Hooks")
    );
    assert!(
        r.array("sections")
            .iter()
            .any(|v| v.to_qstring() == "Troubleshooting")
    );
    let r = sandbox.cli(&["extension", "docs", "hooks"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.text("text").starts_with("## Hooks\n"));
    assert!(!r.text("text").contains("## Questions"));
    let r = sandbox.cli(&["extension", "docs", "żółw"]);
    assert_eq!(r.code, 3, "{}", r.describe());

    let counter = "---\ntags: [rozszerzenie]\nopis: Liczy zakupy.\nuprawnienia: [zapis]\n---\n\
Liczy otwarte zakupy.\n\n```luau\n\
brulion.command(\"policz\", function(ctx)\n\
    local n = brulion.query(\"type:tasks status:open\").total\n\
    brulion.appendToJournal(brulion.today(), `- Zakupy: {n}`)\n\
    print(\"policzone\")\n\
    return `{ctx.page}: {n}`\n\
end, { label = \"Policz zakupy\" })\n\
brulion.command(\"pytaj\", function()\n\
    return \"Odpowiedź: \" .. brulion.ask(\"Co?\")\n\
end)\n\
brulion.view(\"lista\", function(p)\n\
    return brulion.ui.column({ brulion.ui.heading(p.tytul or \"Lista\") })\n\
end)\n\
brulion.on(\"save\", function(e) return \"zapisano \" .. e.page end)\n\
brulion.on(\"route\", function(e) return e.view .. \": \" .. e.path end)\n\
```\n";
    let dir = sandbox.vault(&[
        ("Rozszerzenia/Licznik.md", counter),
        ("Zakupy.md", "- [ ] mleko\n- [ ] chleb\n"),
    ]);
    let r = sandbox.run(&dir, &["extension", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let pages = r.array("pages");
    assert_eq!(pages.len(), 1);
    let code_hash = pages[0].get("codeHash").to_qstring();
    assert_eq!(pages[0].get("id").to_qstring(), "licznik");
    assert_eq!(pages[0].get("state").to_qstring(), "approval");
    assert_eq!(
        pages[0]
            .get("permissions")
            .as_array()
            .cloned()
            .unwrap_or_default(),
        vec![Value::from("write")]
    );
    assert_eq!(r.array("builtins").len(), 4);

    // Approved in the app (its device state): approved here too.
    let store_json = format!(r#"{{"extensions/approved":["{code_hash}"]}}"#);
    write_file(
        &PathBuf::from(sandbox.state_dir_of(&dir)).join("store.json"),
        store_json.as_bytes(),
    );
    let r = sandbox.run(&dir, &["extension", "list"]);
    assert_eq!(r.array("pages")[0].get("state").to_qstring(), "approved");

    let r = sandbox.run(&dir, &["extension", "check", "Licznik"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("loaded"));
    assert_eq!(r.array("commands").len(), 2);
    assert_eq!(r.array("views").len(), 1);
    assert_eq!(
        r.array("hooks"),
        vec![Value::from("save"), Value::from("route")]
    );

    // A text not saved yet; an error names the page's line.
    let r = sandbox.run_with(
        &dir,
        &["extension", "check", "Zepsute", "--stdin"],
        b"---\ntags: [extension]\n---\nText.\n\n```luau\nlocal x = = 1\n```\n",
    );
    assert_eq!((r.code, r.error_code()), (6, "extension_error".to_owned()));
    assert_eq!(
        r.json
            .value("error")
            .get("details")
            .get("error")
            .get("line")
            .to_integer(),
        7
    );
    assert!(!exists(&dir, "Rozszerzenia/Zepsute.md"));
    let r = sandbox.run(&dir, &["extension", "check", "Zakupy"]);
    assert_eq!((r.code, r.error_code()), (3, "not_an_extension".to_owned()));

    // Running: the command's message, the journal line it would append, what it printed.
    let r = sandbox.run(
        &dir,
        &["extension", "run", "licznik", "policz", "--page", "Zakupy"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("value"), "Zakupy: 2");
    assert_eq!(r.array("printed"), vec![Value::from("policzone")]);
    let writes = r.array("writes");
    assert_eq!(writes.len(), 1);
    assert!(writes[0].get("created").to_bool());
    assert!(writes[0].get("diff").to_qstring().contains("+- Zakupy: 2"));
    assert!(!exists(&dir, "journals"));

    // Questions: answered in order, or the run stops at one without an answer.
    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "run",
            "Licznik",
            "pytaj",
            "--answers",
            r#"["Żółw"]"#,
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("value"), "Odpowiedź: Żółw");
    let r = sandbox.run(&dir, &["extension", "run", "Licznik", "pytaj"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("status"), "waiting");
    assert!(r.warned("question_unanswered"));
    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "run",
            "Licznik",
            "pytaj",
            "--answers",
            "nie json",
        ],
    );
    assert_eq!(r.code, 2, "{}", r.describe());

    // A view's node tree, its params; a hook.
    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "run",
            "Licznik",
            "--view",
            "lista",
            "--args",
            r#"{"tytul": "Łąka"}"#,
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.out.contains("Łąka"), "{}", r.out);
    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "run",
            "Licznik",
            "--hook",
            "save",
            "--page",
            "Zakupy",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("values"), vec![Value::from("zapisano Zakupy")]);
    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "run",
            "Licznik",
            "--hook",
            "route",
            "--page",
            "Zakupy",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("values"), vec![Value::from("page: Zakupy.md")]);

    // Built-ins are compiled WASM plugins with no embedded Luau source: `extension run/check/show`
    // return explicit errors pointing to `brulion-cli wasm`.
    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "run",
            "nawyki",
            "schedule",
            "--args",
            r#"{"text": "3 razy w tygodniu"}"#,
        ],
    );
    assert_eq!((r.code, r.error_code()), (2, "builtin_is_wasm".to_owned()));
    let r = sandbox.run(&dir, &["extension", "check", "nawyki"]);
    assert_eq!(r.code, 6, "{}", r.describe());
    assert_eq!(
        r.json
            .value("error")
            .get("details")
            .get("error")
            .get("status")
            .to_qstring(),
        "builtin_is_wasm"
    );
    let r = sandbox.run(&dir, &["extension", "run", "Licznik", "brak"]);
    assert_eq!(r.code, 6, "{}", r.describe());
    let r = sandbox.run(&dir, &["extension", "run", "Licznik"]);
    assert_eq!(r.code, 2, "{}", r.describe());

    // The console.
    let r = sandbox.run(&dir, &["extension", "eval", "brulion.today()"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("value"), "2026-10-14");
    let r = sandbox.run_with(
        &dir,
        &["extension", "eval", "--stdin"],
        b"brulion.write(\"Zakupy\", \"- [x] mleko\\n\")\n",
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("writes").len(), 1);
    assert_eq!(read_text(&dir, "Zakupy.md"), "- [ ] mleko\n- [ ] chleb\n");
    let r = sandbox.run(&dir, &["extension", "eval", "error(\"ups\")"]);
    assert_eq!(r.code, 6, "{}", r.describe());
    assert_eq!(
        r.json
            .value("error")
            .get("details")
            .get("error")
            .get("line")
            .to_integer(),
        1
    );

    // Built-in `extension show` reports WASM runtime metadata and no embedded Luau source.
    let r = sandbox.run(&dir, &["extension", "show", "silownia"]);
    assert_eq!(
        (r.code, r.error_code()),
        (2, "builtin_no_luau_source".to_owned())
    );
    assert_eq!(
        r.json
            .value("error")
            .get("details")
            .get("runtime")
            .to_qstring(),
        "wasm"
    );
    assert!(
        r.json
            .value("error")
            .get("details")
            .get("data")
            .to_array()
            .iter()
            .any(|v| v.to_qstring() == "exercises")
    );

    // Writing: a new page around the code, in the notebook language's folder; checked first.
    let code = r#"brulion.command("hej", function() return "Cześć" end, { label = "Hej" })"#;
    let r = sandbox.run(
        &dir,
        &[
            "--lang",
            "pl",
            "extension",
            "write",
            "Powitanie",
            "--code",
            code,
            "--description",
            "Mówi: cześć",
            "--permissions",
            "zapis",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Rozszerzenia/Powitanie.md");
    assert!(!r.flag("approved"));
    assert!(r.warned("needs_approval"));
    assert_eq!(
        r.result("check").get("commands").as_array().map(Vec::len),
        Some(1)
    );
    let written = read_text(&dir, "Rozszerzenia/Powitanie.md");
    assert!(
        written.contains("opis: 'Mówi: cześć'") || written.contains("opis: \"Mówi: cześć\""),
        "{written}"
    );
    assert!(written.contains(code));
    let r = sandbox.run(&dir, &["extension", "show", "Powitanie"]);
    assert_eq!(r.text("description"), "Mówi: cześć");
    assert_eq!(r.array("permissions"), vec![Value::from("write")]);
    let hash = r.text("hash");

    // Replacing needs its hash; broken code is not written unless forced.
    let r = sandbox.run(
        &dir,
        &["extension", "write", "Powitanie", "--code", "return 1"],
    );
    assert_eq!((r.code, r.error_code()), (4, "hash_required".to_owned()));
    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "write",
            "Powitanie",
            "--code",
            "brulion.command((",
            "--expect-hash",
            &hash,
        ],
    );
    assert_eq!(r.code, 6, "{}", r.describe());
    assert_eq!(read_text(&dir, "Rozszerzenia/Powitanie.md"), written);
    let r = sandbox.run(
        &dir,
        &[
            "--lang",
            "pl",
            "extension",
            "write",
            "powitanie",
            "--code",
            r#"brulion.command("hej", function() return "Hej!" end)"#,
            "--expect-hash",
            &hash,
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.warned("page_replaced"));
    assert!(read_text(&dir, "Rozszerzenia/Powitanie.md").contains("opis: "));
    assert!(read_text(&dir, "Rozszerzenia/Powitanie.md").contains("Hej!"));
    let r = sandbox.run(
        &dir,
        &["extension", "write", "Zakupy", "--code", "return 1"],
    );
    assert_eq!((r.code, r.error_code()), (4, "not_an_extension".to_owned()));
    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "write",
            "Bez tagu",
            "--content",
            "```luau\nreturn 1\n```\n",
        ],
    );
    assert_eq!(
        (r.code, r.error_code()),
        (2, "not_an_extension_page".to_owned())
    );
    let r = sandbox.run(
        &dir,
        &[
            "--read-only",
            "extension",
            "write",
            "Inne",
            "--code",
            "return 1",
        ],
    );
    assert_eq!(r.code, 7, "{}", r.describe());
    let r = sandbox.run(&dir, &["--read-only", "extension", "check", "Powitanie"]);
    assert_eq!(r.code, 0, "{}", r.describe());
}

#[test]
fn extension_macros() {
    let mut sandbox = Sandbox::new("extension-macros");
    let page = "---\ntags: [rozszerzenie]\n---\n```luau\n\
brulion.macro(\"otwarte\", function(ctx)\n\
    local n = brulion.query(\"type:tasks status:open\").total\n\
    return { brulion.ui.heading(tostring(n)), ` na {ctx.page} ({table.concat(ctx.args, \"/\")})` }\n\
end, { description = \"Otwarte zadania\", args = { \"x\" }, example = \"a\" })\n\
brulion.variable(\"plan\", function(ctx) return `- plan {ctx.date or \"-\"}` end)\n\
```\n";
    let dir = sandbox.vault(&[
        ("Rozszerzenia/Makra.md", page),
        ("Zakupy.md", "- [ ] mleko\n- [ ] chleb\n"),
        ("journals/2026-10-14.md", "- dzień\n"),
    ]);
    let r = sandbox.run(&dir, &["extension", "check", "Makra"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("macros").len(), 1);
    assert_eq!(r.array("macros")[0].get("example").to_qstring(), "a");
    assert_eq!(r.array("variables")[0].get("name").to_qstring(), "plan");

    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "run",
            "Makra",
            "--macro",
            "otwarte",
            "--text",
            r#"żółw, "a, b""#,
            "--page",
            "Zakupy",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("shows"), "2 na Zakupy (żółw/a, b)");

    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "run",
            "Makra",
            "--variable",
            "plan",
            "--page",
            "2026-10-14",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("value"), "- plan 2026-10-14");

    let r = sandbox.run(&dir, &["extension", "run", "Makra", "--macro", "brak"]);
    assert_eq!(r.code, 6, "{}", r.describe());
    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "run",
            "Makra",
            "--macro",
            "otwarte",
            "--variable",
            "plan",
        ],
    );
    assert_eq!(r.code, 2, "{}", r.describe());
}

#[test]
fn extensions_approved_settings_and_copies() {
    use brulion_qtjson::{JsonFormat, to_json};

    let mut sandbox = Sandbox::new("extensions-approved");
    let shared = "---\ntags: [rozszerzenie]\n---\n```luau\nreturn { dwa = function(s) return s .. s end }\n```\n";
    let counter = "---\ntags: [rozszerzenie]\n---\n```luau\n\
local w = brulion.require(\"Wspólne\")\n\
brulion.settings({ { key = \"ile\", label = \"Ile\", value = 3, step = 1 }, { key = \"tryb\", label = \"Tryb\", options = { \"krótko\", \"długo\" } } })\n\
brulion.command(\"x\", function() return w.dwa(\"ż\") end)\n\
brulion.on(\"task\", function(e) return e.task .. e.previous end)\n\
```\n";
    let dir = sandbox.vault(&[
        ("Rozszerzenia/Licznik.md", counter),
        ("Rozszerzenia/Wspólne.md", shared),
        ("Zakupy.md", "- [ ] mleko\n"),
    ]);

    // Never approved here: all of its code is new.
    let r = sandbox.run(&dir, &["extension", "diff", "Licznik"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!r.flag("approvedBefore"));
    assert_eq!(r.int("added"), 4);
    assert!(r.warned("never_approved"));

    // Approved in the app with its code kept; a line changed since: one added, one removed.
    let shown = sandbox.run(&dir, &["extension", "show", "Licznik"]);
    let hash = shown.text("codeHash");
    let old_code = shown.text("code");
    let mut approved_entry = Object::new();
    approved_entry.insert("hash", hash.as_str());
    approved_entry.insert("code", old_code.as_str());
    approved_entry.insert("permissions", Vec::<Value>::new());
    let mut store_doc = Object::new();
    store_doc.insert("extensions/approved", vec![Value::from(hash.as_str())]);
    store_doc.insert("extensions/approvedCode/licznik", approved_entry);
    write_file(
        &PathBuf::from(sandbox.state_dir_of(&dir)).join("store.json"),
        to_json(&Value::Object(store_doc), JsonFormat::Indented).as_bytes(),
    );
    let changed = counter.replace("w.dwa(\"ż\")", "w.dwa(\"ł\")");
    write_file(
        &Path::new(&dir).join("Rozszerzenia/Licznik.md"),
        changed.as_bytes(),
    );
    let r = sandbox.run(&dir, &["extension", "diff", "Licznik"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("approvedBefore"));
    assert!(!r.flag("approved"));
    assert_eq!(r.int("added"), 1);
    assert_eq!(r.int("removed"), 1);
    assert!(r.array("lines").iter().any(|l| {
        l.get("kind").to_qstring() == "added" && l.get("text").to_qstring().contains("w.dwa(\"ł\")")
    }));

    // Its settings: declared, set, refused, back to the defaults.
    let r = sandbox.run(&dir, &["extension", "settings", "Licznik"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("settings").len(), 2);
    assert_eq!(r.array("settings")[0].get("current").to_integer(), 3);
    let r = sandbox.run(
        &dir,
        &["extension", "settings", "Licznik", "--set", "ile=7,5"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!((r.array("settings")[0].get("current").to_double() - 7.5).abs() < 1e-6);
    let r = sandbox.run(
        &dir,
        &["extension", "settings", "Licznik", "--set", "tryb=średnio"],
    );
    assert_eq!(r.code, 2, "{}", r.describe());
    let r = sandbox.run(
        &dir,
        &["extension", "settings", "Licznik", "--set", "nie-ma=1"],
    );
    assert_eq!(r.error_code(), "unknown_setting");
    let r = sandbox.run(
        &dir,
        &["extension", "settings", "Licznik", "--set", "tryb=długo"],
    );
    assert_eq!(r.array("settings")[1].get("current").to_qstring(), "długo");
    let r = sandbox.run(&dir, &["extension", "settings", "Licznik", "--reset"]);
    assert_eq!(r.array("settings")[0].get("current").to_integer(), 3);

    // A hook of the new events, with the event the app would give.
    let r = sandbox.run(
        &dir,
        &[
            "extension",
            "run",
            "Licznik",
            "--hook",
            "task",
            "--page",
            "Zakupy",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("values"), vec![Value::from("x ")]);

    // A copy: the page and the one it requires, at the same paths; a conflict, then replaced.
    let other = sandbox.vault(&[("Inne.md", "- coś\n")]);
    let r = sandbox.run(&dir, &["extension", "copy", "Licznik", "--to", &other]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read_text(&other, "Rozszerzenia/Licznik.md"), changed);
    assert_eq!(read_text(&other, "Rozszerzenia/Wspólne.md"), shared);
    assert!(r.warned("needs_approval"));
    let r = sandbox.run(&other, &["extension", "list"]);
    assert_eq!(r.array("pages")[0].get("state").to_qstring(), "approval");
    write_file(
        &Path::new(&other).join("Rozszerzenia/Wspólne.md"),
        b"zmienione tam\n",
    );
    let r = sandbox.run(&dir, &["extension", "copy", "Licznik", "--to", &other]);
    assert_eq!((r.code, r.error_code()), (4, "conflict".to_owned()));
    let r = sandbox.run(
        &dir,
        &["extension", "copy", "Licznik", "--to", &other, "--replace"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(read_text(&other, "Rozszerzenia/Wspólne.md"), shared);
}

#[test]
fn uri_commands() {
    use brulion_automation::KeyStore;
    use brulion_vault::{StdFs, Vault};

    let mut sandbox = Sandbox::new("uri-commands");
    let dir = sandbox.vault(&[
        ("Zakupy.md", "# Zakupy\n\n## Dziś\n- chleb\n"),
        ("templates/journal.md", "## Plan\n- \n"),
    ]);
    let r = sandbox.run(
        &dir,
        &[
            "uri",
            "build",
            "append",
            "--page",
            "Zakupy",
            "--heading",
            "Dziś",
            "--text",
            "Mleko 2% i żółty ser",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let built = r.text("uri");
    assert_eq!(
        built,
        "brulion://append?page=Zakupy&heading=Dzi%C5%9B&text=Mleko%202%25%20i%20%C5%BC%C3%B3%C5%82ty%20ser"
    );

    // No key yet: --with-key says so.
    let r = sandbox.run(
        &dir,
        &["uri", "build", "capture", "--text", "x", "--with-key"],
    );
    assert_eq!((r.code, r.error_code()), (3, "no_key".to_owned()));
    let mut keys = KeyStore::new(KeyStore::file_in(&sandbox.app_data_dir()));
    let key = keys.ensure_key(&Vault::id_for_path(&StdFs::new(), &dir));
    assert!(!key.is_empty());
    let r = sandbox.run(
        &dir,
        &["uri", "build", "capture", "--text", "x", "--with-key"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.text("uri").ends_with(&format!("&key={key}")));
    assert!(r.text("uri").contains("vault="));
    let r = sandbox.run(&dir, &["uri", "build", "open", "--text", "x"]);
    assert_eq!(
        (r.code, r.error_code()),
        (2, "unknown_parameter".to_owned())
    );

    // A prompt link: the text is its prompt, what nobody sees taken out (and counted).
    let r = sandbox.run(
        &dir,
        &[
            "uri",
            "build",
            "chat",
            "--text",
            "Streść\u{200B} „Zakupy”\u{E0068}",
            "--partner",
            "acp:claude",
            "--page",
            "Zakupy",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let chat_uri = r.text("uri");
    assert_eq!(
        chat_uri,
        "brulion://chat?page=Zakupy&prompt=Stre%C5%9B%C4%87%20%E2%80%9EZakupy%E2%80%9D&partner=acp%3Aclaude"
    );
    assert_eq!(r.int("hidden"), 2);
    let r = sandbox.run(&dir, &["uri", "run", &chat_uri]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.result("route").get("draft").to_qstring(),
        "Streść „Zakupy”"
    );
    assert_eq!(r.result("route").get("page").to_qstring(), "Zakupy");

    // parse: never shows the key.
    let with_secret = format!("{built}&key=tajny");
    let r = sandbox.cli(&["uri", "parse", &with_secret]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("action"), "append");
    assert_eq!(r.text("access"), "write");
    assert_eq!(
        r.result("params").get("text").to_qstring(),
        "Mleko 2% i żółty ser"
    );
    assert!(r.flag("hasKey"));
    assert!(!r.out.contains("tajny"));
    let r = sandbox.cli(&["uri", "parse", "brulion://append?text=%C5"]);
    assert_eq!((r.code, r.error_code()), (2, "bad_uri".to_owned()));

    // run: a dry run first, then for real.
    let r = sandbox.run(&dir, &["--dry-run", "uri", "run", &built]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.text("diff").contains("+- Mleko 2% i żółty ser"));
    assert_eq!(
        read_text(&dir, "Zakupy.md"),
        "# Zakupy\n\n## Dziś\n- chleb\n"
    );
    let r = sandbox.run(&dir, &["uri", "run", &built]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        read_text(&dir, "Zakupy.md"),
        "# Zakupy\n\n## Dziś\n- chleb\n- Mleko 2% i żółty ser\n"
    );
    assert_eq!(r.int("line"), 5);
    let r = sandbox.run(
        &dir,
        &[
            "uri",
            "run",
            "brulion://task?text=Zadzwoni%C4%87&remind=jutro+o+18",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        read_text(&dir, "journals/2026-10-14.md"),
        "## Plan\n- [ ] Zadzwonić ⏰ 2026-10-15 18:00\n"
    );
    assert_eq!(r.text("reminder"), "2026-10-15 18:00");
    let r = sandbox.run(&dir, &["uri", "run", "brulion://open?page=zakupy"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.result("route").get("path").to_qstring(), "Zakupy.md");
    let r = sandbox.run(&dir, &["--read-only", "uri", "run", &built]);
    assert_eq!(r.code, 7, "{}", r.describe());
    let r = sandbox.run(&dir, &["uri", "run", "brulion://append?page=Brak&text=x"]);
    assert_eq!((r.code, r.error_code()), (3, "page_not_found".to_owned()));
    let r = sandbox.run(&dir, &["uri", "run", "brulion://new?title=zakupy"]);
    assert_eq!((r.code, r.error_code()), (4, "exists".to_owned()));
    let r = sandbox.run(&dir, &["uri", "run", "brulion://append?vault=Inny&text=x"]);
    assert_eq!((r.code, r.error_code()), (3, "unknown_notebook".to_owned()));
    let r = sandbox.run(
        &dir,
        &["uri", "run", "brulion://task?text=x&due=kiedy%C5%9B"],
    );
    assert_eq!(r.code, 6, "{}", r.describe());
    let r = sandbox.run(&dir, &["uri", "run", "brulion://run?extension=a&command=b"]);
    assert_eq!((r.code, r.error_code()), (5, "needs_app".to_owned()));

    // open: dry-run succeeds; without a running desktop app it answers app_not_running.
    let r = sandbox.run(&dir, &["--dry-run", "uri", "open", &built]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("dryRun"));
    assert_eq!(r.text("sent"), "uri");
    let r = sandbox.run(&dir, &["uri", "open", &built]);
    assert_eq!((r.code, r.error_code()), (5, "app_not_running".to_owned()));
}

/// One device state folder with the app (docs/CLI.md "The notebook", docs/TAURI.md "Device
/// state"): `<app data>/vaults/<id>`, which the app resolves for the notebook too
/// (`brulion-app-shell`'s tests/device_state.rs, `src-tauri`'s index cache tests). The index
/// cache is of the zone its notes were parsed in, as the app's is — so each reads the cache the
/// other wrote and neither takes another zone's —, a version the app saved there is listed by
/// `history list` with no `--state-dir`, and the command line's own version lands beside it.
#[test]
fn the_device_state_folder_is_the_apps() {
    let mut sandbox = Sandbox::new("wspolny-stan");
    let mut files: Vec<(String, &str)> = vec![("Żółw.md".to_owned(), "- Druga wersja: źdźbło\n")];
    for i in 0..210 {
        files.push((format!("Strony/Strona {i}.md"), "- [[Strona 0]] żółw #t\n"));
    }
    let refs: Vec<(&str, &str)> = files.iter().map(|(n, t)| (n.as_str(), *t)).collect();
    let dir = sandbox.vault(&refs);
    let state = sandbox.state_dir_of(&dir);
    assert!(
        state.starts_with(&format!("{}/vaults/", sandbox.app_data_dir())),
        "{state}"
    );

    // The index cache is of one zone: a run leaves it, a run in the same zone uses it, a run in
    // another zone parses again.
    let info = |zone: &str| {
        let r = sandbox.spawn(
            &["--vault", &dir, "--now", NOW, "info"],
            b"",
            &[("TZ", zone)],
        );
        assert_eq!(r.code, 0, "{}", r.describe());
        (
            r.result("index").get("cache").to_qstring(),
            r.result("index").get("parsed").to_integer(),
        )
    };
    assert_eq!(info("Europe/Warsaw"), ("absent".to_owned(), 211));
    assert!(Path::new(&state).join("index-cache.bin").exists());
    assert_eq!(info("Europe/Warsaw"), ("used".to_owned(), 0));
    let (cache, parsed) = info("America/New_York");
    assert!(cache.starts_with("invalid"), "{cache}");
    assert_eq!(parsed, 211);

    // The app saved the page: what it replaced is a version in the shared folder.
    let history = brulion_vault::History::new(
        std::sync::Arc::new(brulion_vault::StdFs::new()),
        std::sync::Arc::new(brulion_vault::SystemClock),
        &format!("{state}/history"),
    );
    // (Recorded the day before NOW: 2026-10-13 12:00 UTC.)
    assert!(
        history.snapshot_bytes_at(
            "Żółw.md",
            "- Pierwsza wersja: zażółć gęślą jaźń\n".as_bytes(),
            "edit",
            1_791_892_800_000
        ),
        "{}",
        history.error_string()
    );
    drop(history);
    let reasons = || {
        let r = sandbox.run(&dir, &["history", "list", "Żółw.md"]);
        assert_eq!(r.code, 0, "{}", r.describe());
        r.array("versions")
            .iter()
            .map(|v| v.get("reason").to_qstring())
            .collect::<Vec<_>>()
    };
    assert_eq!(reasons(), ["edit"]);
    // The command line's own change is a version beside the app's.
    let r = sandbox.run(&dir, &["page", "append", "Żółw", "Dopisek: gęś"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(reasons(), ["cli", "edit"]);
}

/// The documents name the device state folder of each platform as the code computes it
/// (`brulion_ipc::profile::app_data_dir` and `brulion_notebook::device_state_path`: what
/// `Context::state_dir` gives the command line and what the app resolves on a computer):
/// docs/CLI.md, docs/TAURI.md and the guide's "File format" page in its three languages.
#[test]
fn the_documents_name_the_device_state_folder_of_each_platform() {
    use brulion_ipc::{Platform, app_data_dir};

    let fs = brulion_vault::MemFs::new();
    let vault = "/home/ala/Notatki żółwia";
    let id = brulion_vault::Vault::id_for_path(&fs, vault);
    let app_data = |platform: Platform, variable: &str, value: &str| {
        app_data_dir(
            platform,
            |name| (name == variable).then(|| value.to_owned()),
            "",
        )
    };
    let state =
        |data: &str| brulion_notebook::device_state_path(&fs, data, vault).replace(&id, "<id>");
    let linux = app_data(Platform::Linux, "HOME", "~");
    let macos = app_data(Platform::MacOs, "HOME", "~");
    let windows = app_data(Platform::Windows, "LOCALAPPDATA", "%LOCALAPPDATA%");
    assert_eq!(state(&linux), "~/.local/share/Brulion/Brulion/vaults/<id>");
    assert_eq!(
        state(&macos),
        "~/Library/Application Support/Brulion/Brulion/vaults/<id>"
    );
    assert_eq!(
        state(&windows),
        "%LOCALAPPDATA%/Brulion/Brulion/vaults/<id>"
    );
    assert_eq!(state("<app data>"), "<app data>/vaults/<id>");
    // (Windows paths are written with its separator.)
    let named = |path: &str, backslashes: bool| {
        if backslashes {
            format!("`{}`", path.replace('/', "\\"))
        } else {
            format!("`{path}`")
        }
    };
    let read = |doc: &str| {
        let path = format!("{}/../../../{doc}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    };

    // docs/CLI.md: the folder on Linux, its general form, and the app data of each platform.
    let cli = read("docs/CLI.md");
    for name in [
        named(&state(&linux), false),
        named(&state("<app data>"), false),
        named(&linux, false),
        named(&macos, false),
        named(&windows, true),
    ] {
        assert!(cli.contains(&name), "docs/CLI.md does not name {name}");
    }
    // docs/TAURI.md and the guide: the folder of each platform.
    for doc in [
        "docs/TAURI.md",
        "docs/guide/en/File format.md",
        "docs/guide/pl/Format plików.md",
        "docs/guide/de/Dateiformat.md",
    ] {
        let text = read(doc);
        for name in [
            named(&state(&linux), false),
            named(&state(&macos), false),
            named(&state(&windows), true),
        ] {
            assert!(text.contains(&name), "{doc} does not name {name}");
        }
    }
}
