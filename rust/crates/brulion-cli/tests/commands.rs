//! The commands that open a notebook (`brulion-cli-rs` as a process, a private HOME / XDG
//! folders): the rows of `tests/cli/tst_cli_process.cpp` that exercise pages, folders, journals,
//! weekly and monthly notes, capture, the index commands, tasks and reminders — the JSON envelope
//! and exit code of each command on temporary notebooks with Polish text, the files they write
//! byte for byte (line endings, BOM), refusals and dry runs.
//!
//! Not ported yet (they wait for their commands or for the settings file, docs/RUST.md Phase 6):
//! `calendars`, `calendarInvites`, `calendarChanges*`, `cardFit`, `cardNotes`, `comments`,
//! `habits`, `gym`, `obsidianVaultSettings`, `searchAttachments` (needs the app's text cache
//! written by `brulion-attachments`' writer), `searchSemantic` (no model plugin), `blockLink*`,
//! `notebookAndLanguageAsTheApp`, `outsideFolderLinksAsTheApp`,
//! `documentationOfEitherLanguageIsNoNotebook` and the settings half of
//! `notebookFromTheEnvironmentAndTheAppSettings` (the app's settings file), `extensions*`,
//! `messagesInTheSystemLanguage`, `polishMessagesKeepTheMachineFieldsEnglish` (the catalogs),
//! `app*`, `uriCommands`, `mcp`, `remoteMcpServe`, `publishing`, `protectedPublishing`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use brulion_qtjson::{Object, Value, parse};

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
    let r = sandbox.run(&dir, &["base", "Strona z bazą"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("kind"), "list");
    let r = sandbox.run(&dir, &["base", "Brak.base"]);
    assert_eq!(r.code, 3);
    let r = sandbox.run(&dir, &["query", "view:table columns:\"Zła = (\""]);
    assert_eq!(r.code, 6);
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
