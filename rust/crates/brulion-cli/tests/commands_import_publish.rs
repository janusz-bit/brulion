//! Integration and property tests for `import`, `import formats`, and `publish *`
//! (`tests/cli/tst_cli_import.cpp`, `tests/cli/tst_cli_process.cpp`'s `publishing` and
//! `protectedPublishing`, plus in-process cloud import over `FakeHttp`).

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use brulion_cli::context::{Context, HttpDriver, NoSettings};
use brulion_cli::run::{Streams, run as run_cli};
use brulion_host::testing::FakeHttp;
use brulion_host::{Header, Http, HttpResponse};
use brulion_qtjson::{Object, Value, parse};
use proptest::prelude::*;

const NOW: &str = "2026-11-20 18:30";
const TIME_LIMIT: Duration = Duration::from_secs(30);

struct Sandbox {
    root: PathBuf,
    notebooks: usize,
}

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

    fn describe(&self) -> String {
        format!("exit {}: {}", self.code, self.out)
    }
}

static SANDBOX_SEQ: AtomicU64 = AtomicU64::new(0);

impl Sandbox {
    fn new(name: &str) -> Self {
        let seq = SANDBOX_SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "brulion-cli-rs-b4-ip-{}-{seq}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home/run")).expect("private home");
        Sandbox { root, notebooks: 0 }
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn vault(&mut self, files: &[(&str, &[u8])]) -> PathBuf {
        self.notebooks += 1;
        let dir = self.root.join(format!("Notatnik {}", self.notebooks));
        std::fs::create_dir_all(&dir).expect("vault dir");
        for (rel, bytes) in files {
            write_bytes(&dir.join(rel), bytes);
        }
        dir
    }

    fn spawn(&self, args: &[&str], input: &[u8], extra: &[(&str, &str)]) -> Run {
        let home = self.home();
        let mut command = Command::new(env!("CARGO_BIN_EXE_brulion-cli-rs"));
        command
            .args(args)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("APPDATA", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("XDG_RUNTIME_DIR", home.join("run"))
            .env("LANG", "C.UTF-8")
            .env("TZ", "Europe/Warsaw")
            .env_remove("PROGRAMDATA")
            .env_remove("BRULION_VAULT")
            .env_remove("BRULION_PROFILE")
            .env_remove("BRULION_IMPORT_TOKEN")
            .env_remove("BRULION_GITHUB_TOKEN")
            .env_remove("BRULION_PUBLISH_PASSWORD")
            .env_remove("BRULION_PUBLISH_SHARE_PASSWORD")
            .env_remove("BRULION_PUBLISH_PAGES_PASSWORD")
            .env_remove("LC_ALL")
            .env_remove("LC_MESSAGES")
            .env_remove("LANGUAGE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (name, value) in extra {
            command.env(name, value);
        }
        let mut child = command.spawn().expect("binary starts");
        let writer = child.stdin.take().map(|mut stdin| {
            let input = input.to_vec();
            std::thread::spawn(move || {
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
            if let Some(status) = child.try_wait().expect("child status") {
                break status;
            }
            if started.elapsed() > TIME_LIMIT {
                timed_out = true;
                let _ = child.kill();
                break child.wait().expect("killed child exits");
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        if let Some(writer) = writer {
            let _ = writer.join();
        }
        let stdout = reader.map(|r| r.join().unwrap_or_default());
        let out = String::from_utf8_lossy(&stdout.unwrap_or_default()).into_owned();
        assert!(!timed_out, "timed out after {TIME_LIMIT:?}: {out}");
        let json = parse(out.as_bytes())
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        Run {
            code: status.code().unwrap_or(-1),
            json,
            out,
        }
    }

    fn run(&self, vault: &Path, args: &[&str]) -> Run {
        self.run_with_input(vault, args, b"")
    }

    fn run_with_input(&self, vault: &Path, args: &[&str], input: &[u8]) -> Run {
        let vault_str = vault.to_string_lossy().into_owned();
        let mut full = vec!["--vault", &vault_str, "--now", NOW];
        full.extend_from_slice(args);
        self.spawn(&full, input, &[])
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn write_bytes(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent dir");
    }
    std::fs::write(path, bytes).expect("write file");
}

fn read_text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|_| format!("<missing {}>", path.display()))
}

/// Runs `brulion_cli::run` in-process with a custom `HttpDriver` and private folders.
fn run_in_process(
    sandbox: &Sandbox,
    vault: &Path,
    args: &[&str],
    stdin_bytes: &[u8],
    driver: HttpDriver,
) -> Run {
    let env_home = sandbox.home().to_string_lossy().into_owned();
    let vault_str = vault.to_string_lossy().into_owned();
    let input_vec = stdin_bytes.to_vec();
    let ctx = Context::new()
        .with_settings(Box::new(NoSettings))
        .with_http(driver)
        .with_environment(Box::new(move |name| match name {
            "HOME" | "USERPROFILE" => Some(env_home.clone()),
            "XDG_CONFIG_HOME" | "APPDATA" => Some(format!("{env_home}/config")),
            "XDG_DATA_HOME" => Some(format!("{env_home}/data")),
            "XDG_CACHE_HOME" => Some(format!("{env_home}/cache")),
            "XDG_RUNTIME_DIR" => Some(format!("{env_home}/run")),
            _ => None,
        }))
        .with_stdin_source(Box::new(move || input_vec.clone()));
    let mut argv = vec![
        "brulion-cli".to_owned(),
        "--vault".to_owned(),
        vault_str,
        "--now".to_owned(),
        NOW.to_owned(),
    ];
    argv.extend(args.iter().map(|s| (*s).to_owned()));
    let mut stdin = Cursor::new(stdin_bytes.to_vec());
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut streams = Streams {
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        stdout_is_terminal: false,
        stderr_is_terminal: false,
    };
    let code = run_cli(&argv, ctx, &mut streams);
    let out = String::from_utf8_lossy(&stdout).into_owned();
    let json = parse(out.as_bytes())
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    Run { code, json, out }
}

// ---- Import tests (tst_cli_import.cpp) ----------------------------------------------------------

#[test]
fn import_csv_with_mapping_dry_run_and_no_overwrite() {
    let mut sandbox = Sandbox::new("csv");
    let v = sandbox.vault(&[]);
    let csv = sandbox.root.join("Książki.csv");
    // "Tytuł;Rok;Uwagi" in Windows-1250, as Excel on Polish Windows saves it.
    write_bytes(
        &csv,
        b"Tytu\xb3;Rok;Uwagi\r\nPan Tadeusz;1834;epopeja\r\n\xa3\xf3d\x9f;2026;miasto\r\n",
    );
    let csv_str = csv.to_string_lossy().into_owned();

    // Dry run: plan and CSV analysis, nothing written.
    let r = sandbox.run(
        &v,
        &[
            "import",
            &csv_str,
            "--dry-run",
            "--columns",
            "Rok=text:Rok wydania; Uwagi=skip",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("importer"), "csv");
    assert!(r.flag("dryRun"));
    assert_eq!(r.int("pages"), 2);
    let csv_files = r.array("csv");
    assert_eq!(csv_files.len(), 1);
    assert_eq!(csv_files[0].get("encoding").to_qstring(), "windows-1250");
    assert_eq!(csv_files[0].get("separator").to_qstring(), ";");
    assert_eq!(csv_files[0].get("titleColumn").to_qstring(), "Tytuł");
    assert!(!v.join("Import/CSV/Pan Tadeusz.md").exists());

    // Real import.
    let r = sandbox.run(
        &v,
        &[
            "import",
            &csv_str,
            "--columns",
            "Rok=text:Rok wydania; Uwagi=skip",
            "--folder",
            "Biblioteka",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("written"), 3);
    assert_eq!(
        read_text(&v.join("Biblioteka/Łódź.md")),
        "---\nRok wydania: \"2026\"\n---\n"
    );
    assert!(v.join("Biblioteka/Książki.base").exists());

    // Re-importing in table mode does not overwrite existing pages.
    let r = sandbox.run(
        &v,
        &[
            "import",
            &csv_str,
            "--folder",
            "Biblioteka",
            "--csv-mode",
            "table",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(v.join("Biblioteka/Książki.md").exists());
    assert_eq!(
        read_text(&v.join("Biblioteka/Łódź.md")),
        "---\nRok wydania: \"2026\"\n---\n"
    );
}

#[test]
fn import_daily_notes_appended_under_import_heading() {
    let mut sandbox = Sandbox::new("ics");
    let v = sandbox.vault(&[("journals/2026-11-21.md", "- Rano bieganie\n".as_bytes())]);
    let ics = sandbox.root.join("kalendarz.ics");
    write_bytes(
        &ics,
        b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:1\r\nDTSTART:20261121T090000\r\nSUMMARY:Dentysta\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    );
    let ics_str = ics.to_string_lossy().into_owned();
    let r = sandbox.run(&v, &["import", &ics_str]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("importer"), "ics");
    assert_eq!(r.int("appended"), 1);
    let day = read_text(&v.join("journals/2026-11-21.md"));
    assert!(
        day.starts_with("- Rano bieganie\n\n## Import (iCalendar)\n") && day.contains("Dentysta"),
        "{day}"
    );
}

#[test]
fn import_apple_notes_fixture() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/data/io/fixtures/applenotes/group.com.apple.notes");
    assert!(fixture.is_dir(), "missing fixture: {}", fixture.display());
    let mut sandbox = Sandbox::new("applenotes");
    let v = sandbox.vault(&[]);
    let fixture_str = fixture.to_string_lossy().into_owned();
    let r = sandbox.run(&v, &["import", &fixture_str]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("importer"), "applenotes");
    assert_eq!(r.int("pages"), 5);
    assert!(
        read_text(&v.join("Import/Apple Notes/Lista zakupów.md")).contains("- [x] Mleko 2%"),
        "expected shopping list item"
    );
    let warnings = r
        .json
        .value("warnings")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(warnings.len() >= 3, "warnings: {warnings:?}");
}

#[test]
fn import_formats_lists_builtin_importers() {
    let mut sandbox = Sandbox::new("formats");
    let v = sandbox.vault(&[]);
    let r = sandbox.run(&v, &["import", "formats"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let ids: Vec<String> = r
        .array("formats")
        .iter()
        .map(|f| f.get("id").to_qstring())
        .collect();
    for expected in ["csv", "airtable", "todoist", "onenote", "applenotes", "ics"] {
        assert!(
            ids.iter().any(|id| id == expected),
            "missing {expected} in {ids:?}"
        );
    }
    let text = sandbox.run(&v, &["--format", "text", "import", "formats"]);
    assert_eq!(text.code, 0, "{}", text.describe());
    assert!(text.out.contains("csv") && text.out.contains("applenotes"));
}

#[test]
fn import_refusals_and_unrecognised_files() {
    let mut sandbox = Sandbox::new("refusals");
    let v = sandbox.vault(&[]);
    let rows: &[(&[&str], i32, &str)] = &[
        (&["import"], 2, "path_required"),
        (&["import", "/nie/ma/takiego.csv"], 3, "not_found"),
        (&["import", "x", "--from", "lotus"], 2, ""),
        (&["--read-only", "import", "x"], 7, ""),
        (
            &["import", "--from", "csv", "--token-file", "-"],
            2,
            "bad_format",
        ),
        (&["import", "--from", "todoist"], 2, "token_required"),
    ];
    for &(args, exit, code) in rows {
        let r = sandbox.run(&v, args);
        assert_eq!(r.code, exit, "{args:?}: {}", r.describe());
        if !code.is_empty() {
            assert_eq!(r.error_code(), code, "{args:?}: {}", r.describe());
        }
    }
    let junk = sandbox.root.join("dane.bin");
    write_bytes(&junk, b"\x00\x01\x02 binarne");
    let junk_str = junk.to_string_lossy().into_owned();
    let r = sandbox.run(&v, &["import", &junk_str]);
    assert_eq!((r.code, r.error_code()), (6, "not_recognised".to_owned()));
}

/// An imported day is no page beside the encrypted one: it is skipped, and a warning names it.
#[test]
fn an_import_makes_no_plain_page_beside_an_encrypted_day() {
    const CIPHER: &str = r#"{"version": "2.0", "encodedData": "AAAA"}"#;
    let mut sandbox = Sandbox::new("encrypted-import");
    let dir = sandbox.vault(&[("journals/2026-10-14.mdenc", CIPHER.as_bytes())]);
    let graph = sandbox.root.join("graf");
    for (file, text) in [
        ("logseq/config.edn", "{}"),
        ("journals/2026_10_14.md", "- tajne z Logseq\n"),
        ("journals/2026_10_13.md", "- jawne z Logseq\n"),
    ] {
        std::fs::create_dir_all(graph.join(file).parent().expect("a folder")).expect("mkdir");
        write_bytes(&graph.join(file), text.as_bytes());
    }
    let graph = graph.to_string_lossy().into_owned();
    for dry_run in [true, false] {
        let mut args = vec!["import", graph.as_str(), "--from", "logseq"];
        if dry_run {
            args.insert(0, "--dry-run");
        }
        let r = sandbox.run(&dir, &args);
        assert_eq!(r.code, 0, "{}", r.describe());
        assert_eq!(r.int("skipped"), 1, "{}", r.describe());
        assert_eq!(r.int("journals"), 1, "{}", r.describe());
        let warnings = r.describe();
        assert!(warnings.contains("note_encrypted"), "{warnings}");
        assert!(warnings.contains("journals/2026-10-14.mdenc"), "{warnings}");
        assert!(!dir.join("journals/2026-10-14.md").exists());
        assert_eq!(dir.join("journals/2026-10-13.md").exists(), !dry_run);
    }
}

fn encrypted_warnings(r: &Run) -> Vec<(String, String)> {
    r.json
        .value("warnings")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|w| w.get("code").to_qstring() == "note_encrypted")
        .map(|w| {
            (
                w.get("details").get("path").to_qstring(),
                w.get("message").to_qstring(),
            )
        })
        .collect()
}

/// An imported weekly or monthly note is no plain sibling beside its encrypted counterpart: it is
/// skipped in both normal import and `--dry-run`, counted in `skipped`, and warned with
/// `note_encrypted` naming the encrypted file (and the right period wording).
#[test]
fn an_import_makes_no_plain_page_beside_encrypted_periodic_notes() {
    const CIPHER: &str = r#"{"version": "2.0", "encodedData": "AAAA"}"#;
    let mut sandbox = Sandbox::new("encrypted-periodic-import");

    // 1. Default `journals/` folder with `.mdenc` weekly and monthly notes plus a normal page.
    let dir = sandbox.vault(&[
        ("journals/2026-W52.mdenc", CIPHER.as_bytes()),
        ("journals/2026-12.mdenc", CIPHER.as_bytes()),
    ]);
    let src = sandbox.root.join("md-default");
    for (file, text) in [
        ("2026-W52.md", "# Tydzień\nZażółć gęślą jaźń — tydzień\n"),
        ("2026-12.md", "# Miesiąc\nZażółć gęślą jaźń — miesiąc\n"),
        ("Notatka.md", "# Notatka\nZażółć gęślą jaźń — zwykła\n"),
    ] {
        write_bytes(&src.join(file), text.as_bytes());
    }
    let src_str = src.to_string_lossy().into_owned();
    for dry_run in [true, false] {
        let mut args = vec![
            "import",
            src_str.as_str(),
            "--from",
            "markdown",
            "--folder",
            "journals",
        ];
        if dry_run {
            args.insert(0, "--dry-run");
        }
        let r = sandbox.run(&dir, &args);
        assert_eq!(r.code, 0, "dry_run={dry_run}: {}", r.describe());
        assert_eq!(r.int("skipped"), 2, "dry_run={dry_run}: {}", r.describe());
        assert_eq!(r.int("pages"), 1, "dry_run={dry_run}: {}", r.describe());
        assert_eq!(
            r.int("written"),
            if dry_run { 0 } else { 1 },
            "dry_run={dry_run}: {}",
            r.describe()
        );
        let listed: Vec<String> = r
            .array("files")
            .iter()
            .map(|f| f.get("path").to_qstring())
            .collect();
        assert_eq!(
            listed,
            vec!["journals/Notatka.md".to_owned()],
            "dry_run={dry_run}: {}",
            r.describe()
        );
        let warns = encrypted_warnings(&r);
        assert_eq!(warns.len(), 2, "dry_run={dry_run}: {warns:?}");
        for (enc_path, expected_word) in [
            ("journals/2026-W52.mdenc", "that week"),
            ("journals/2026-12.mdenc", "that month"),
        ] {
            let msg = warns
                .iter()
                .find(|(p, _)| p == enc_path)
                .map(|(_, m)| m.as_str())
                .unwrap_or_else(|| panic!("missing warning for {enc_path}: {warns:?}"));
            assert!(
                msg.contains(expected_word) && !msg.contains("that day"),
                "unexpected warning wording for {enc_path}: {msg}"
            );
        }
        assert!(!dir.join("journals/2026-W52.md").exists());
        assert!(!dir.join("journals/2026-12.md").exists());
        assert_eq!(read_text(&dir.join("journals/2026-W52.mdenc")), CIPHER);
        assert_eq!(read_text(&dir.join("journals/2026-12.mdenc")), CIPHER);
        assert_eq!(dir.join("journals/Notatka.md").exists(), !dry_run);
        if !dry_run {
            assert!(
                read_text(&dir.join("journals/Notatka.md")).contains("Zażółć gęślą jaźń"),
                "non-periodic note lost UTF-8 text"
            );
        }
    }

    // 2. Legacy `.encrypted` extension and folder/file letter-case variants.
    let dir_variants = sandbox.vault(&[
        ("Journals/2026-W52.encrypted", CIPHER.as_bytes()),
        ("journals/2026-12.ENCRYPTED", CIPHER.as_bytes()),
    ]);
    let src_variants = sandbox.root.join("md-variants");
    for (file, text) in [
        ("2026-w52.md", "Zażółć gęślą jaźń — week ci\n"),
        ("2026-12.md", "Zażółć gęślą jaźń — month ci\n"),
    ] {
        write_bytes(&src_variants.join(file), text.as_bytes());
    }
    let src_variants_str = src_variants.to_string_lossy().into_owned();
    let r = sandbox.run(
        &dir_variants,
        &[
            "import",
            src_variants_str.as_str(),
            "--from",
            "markdown",
            "--folder",
            "journals",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("skipped"), 2, "{}", r.describe());
    assert_eq!(r.int("written"), 0, "{}", r.describe());
    let warns = encrypted_warnings(&r);
    let warn_paths: Vec<&str> = warns.iter().map(|(p, _)| p.as_str()).collect();
    assert!(
        warn_paths.contains(&"Journals/2026-W52.encrypted"),
        "{warns:?}"
    );
    assert!(
        warn_paths.contains(&"journals/2026-12.ENCRYPTED"),
        "{warns:?}"
    );
    assert!(!dir_variants.join("journals/2026-w52.md").exists());
    assert!(!dir_variants.join("journals/2026-W52.md").exists());
    assert!(!dir_variants.join("journals/2026-12.md").exists());

    // 3. NFD folder/filename variants with custom periodic settings and month name format.
    let nfd_week = "S\u{301}wia\u{328}teczny/Dziennik/2026-W52.mdenc";
    let nfd_month = "S\u{301}wia\u{328}teczny/Miesia\u{328}ce/grudzien\u{301} 2026.mdenc";
    let dir_nfd = sandbox.vault(&[
        (
            ".brulion/config.json",
            r#"{"weeklyFolder":"Świąteczny/Dziennik","monthlyFolder":"Świąteczny/Miesiące","monthlyFileFormat":"MMMM yyyy"}"#.as_bytes(),
        ),
        (nfd_week, CIPHER.as_bytes()),
        (nfd_month, CIPHER.as_bytes()),
    ]);
    let src_nfd = sandbox.root.join("md-nfd");
    for (file, text) in [
        ("Dziennik/2026-W52.md", "Zażółć gęślą jaźń — nfd week\n"),
        (
            "Miesiące/December 2026.md",
            "Zażółć gęślą jaźń — nfd month\n",
        ),
    ] {
        write_bytes(&src_nfd.join(file), text.as_bytes());
    }
    let src_nfd_str = src_nfd.to_string_lossy().into_owned();
    let r = sandbox.run(
        &dir_nfd,
        &[
            "import",
            src_nfd_str.as_str(),
            "--from",
            "markdown",
            "--folder",
            "Świąteczny",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("skipped"), 2, "{}", r.describe());
    assert_eq!(r.int("written"), 0, "{}", r.describe());
    assert!(!dir_nfd.join("Świąteczny/Dziennik/2026-W52.md").exists());
    assert!(
        !dir_nfd
            .join("Świąteczny/Miesiące/December 2026.md")
            .exists()
    );
    let warns = encrypted_warnings(&r);
    assert_eq!(warns.len(), 2, "{warns:?}");
    assert!(
        warns.iter().any(|(_, m)| m.contains("that week")),
        "{warns:?}"
    );
    assert!(
        warns.iter().any(|(_, m)| m.contains("that month")),
        "{warns:?}"
    );

    // 4. Coexistence: when a plain periodic note already exists beside the encrypted one,
    // `encrypted_periodic_at` returns `None` and the import proceeds without skipping/warning.
    let dir_coexist = sandbox.vault(&[
        ("journals/2026-W52.md", "- istniejąca jawna\n".as_bytes()),
        ("journals/2026-W52.mdenc", CIPHER.as_bytes()),
    ]);
    let src_coexist = sandbox.root.join("md-coexist");
    write_bytes(
        &src_coexist.join("2026-W52.md"),
        "Zażółć gęślą jaźń — obok jawnej\n".as_bytes(),
    );
    let src_coexist_str = src_coexist.to_string_lossy().into_owned();
    let r = sandbox.run(
        &dir_coexist,
        &[
            "import",
            src_coexist_str.as_str(),
            "--from",
            "markdown",
            "--folder",
            "journals",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("skipped"), 0, "{}", r.describe());
    assert_eq!(r.int("written"), 1, "{}", r.describe());
    assert!(encrypted_warnings(&r).is_empty(), "{}", r.describe());
    assert_eq!(
        read_text(&dir_coexist.join("journals/2026-W52.md")),
        "- istniejąca jawna\n"
    );
    assert_eq!(
        read_text(&dir_coexist.join("journals/2026-W52.mdenc")),
        CIPHER
    );
}

#[test]
fn import_cloud_todoist_and_airtable_over_fake_http() {
    let mut sandbox = Sandbox::new("cloud");

    // 1. Todoist Sync API download through FakeHttp.
    let v_todo = sandbox.vault(&[]);
    let todo_http = Rc::new(FakeHttp::new(|req| {
        if req.url.contains("api.todoist.com/api/v1/sync") {
            let body = br#"{"projects":[{"id":"p1","name":"Dom"}],"items":[{"id":"i1","project_id":"p1","content":"Kup mleko","checked":false}],"sections":[],"labels":[],"notes":[],"project_notes":[],"reminders":[]}"#;
            Ok(HttpResponse {
                status: 200,
                headers: vec![Header::new("content-type", "application/json")],
                body: body.to_vec(),
            })
        } else {
            Ok(HttpResponse {
                status: 404,
                headers: Vec::new(),
                body: Vec::new(),
            })
        }
    }));
    let todo_step = Rc::clone(&todo_http);
    let r = run_in_process(
        &sandbox,
        &v_todo,
        &["import", "--from", "todoist", "--token-file", "-"],
        b"tok-secret-123\n",
        HttpDriver {
            http: Rc::clone(&todo_http) as Rc<dyn Http>,
            step: Box::new(move || todo_step.run_pending() > 0),
        },
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("importer"), "todoist");
    assert!(r.int("written") >= 1, "{}", r.describe());
    assert!(read_text(&v_todo.join("Import/Todoist/Dom.md")).contains("Kup mleko"));

    // 2. Airtable REST API download by base name through FakeHttp.
    let v_air = sandbox.vault(&[]);
    let air_http = Rc::new(FakeHttp::new(|req| {
        let body: &[u8] = if req.url.ends_with("/v0/meta/bases") {
            r#"{"bases":[{"id":"app123","name":"Katalog"}]}"#.as_bytes()
        } else if req.url.ends_with("/v0/meta/bases/app123/tables") {
            r#"{"tables":[{"id":"tbl1","name":"Rośliny","primaryFieldId":"fld1","fields":[{"id":"fld1","name":"Nazwa","type":"singleLineText"}]}]}"#.as_bytes()
        } else if req.url.contains("/v0/app123/tbl1") {
            r#"{"records":[{"id":"rec1","fields":{"Nazwa":"Monstera"}}]}"#.as_bytes()
        } else {
            b"{}"
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![Header::new("content-type", "application/json")],
            body: body.to_vec(),
        })
    }));
    let air_step = Rc::clone(&air_http);
    let r = run_in_process(
        &sandbox,
        &v_air,
        &[
            "import",
            "--from",
            "airtable",
            "--base",
            "katalog",
            "--token-file",
            "-",
        ],
        b"pat-secret\n",
        HttpDriver {
            http: Rc::clone(&air_http) as Rc<dyn Http>,
            step: Box::new(move || air_step.run_pending() > 0),
        },
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("importer"), "airtable");
    assert!(r.int("pages") >= 1, "{}", r.describe());
}

// ---- Publish tests (tst_cli_process.cpp::publishing & protectedPublishing) ----------------------

#[test]
fn publishing_folder_target_lifecycle() {
    let mut sandbox = Sandbox::new("publish");
    let dir = sandbox.vault(&[
        (
            "Blog/Pierwszy wpis.md",
            "# Wpis\nZażółć gęślą jaźń, [[Szkic]] ![[kot.png]]\n".as_bytes(),
        ),
        (
            "Blog/Szkic.md",
            "---\npublish: false\n---\nTajne.\n".as_bytes(),
        ),
        ("assets/kot.png", b"\x89PNG kot"),
        ("Prywatne.md", "Hasło.\n".as_bytes()),
    ]);
    let state_dir = PathBuf::from(sandbox.run(&dir, &["info"]).text("stateDir"));
    let www = sandbox.root.join("www łąka");
    let www_str = www.to_string_lossy().into_owned();

    let r = sandbox.run(&dir, &["publish", "targets"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.array("targets").is_empty());

    let r = sandbox.run(
        &dir,
        &[
            "publish",
            "add",
            "folder",
            "Strona łąkowa",
            "--path",
            &www_str,
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let id = r.text("id");
    assert!(id.starts_with('t'), "{id}");

    // Duplicate name (case-insensitive Polish) and bad GitHub repo.
    assert_eq!(
        sandbox
            .run(
                &dir,
                &[
                    "publish",
                    "add",
                    "folder",
                    "strona ŁĄKOWA",
                    "--path",
                    &www_str
                ],
            )
            .error_code(),
        "target_exists"
    );
    assert_eq!(
        sandbox
            .run(
                &dir,
                &["publish", "add", "github", "Zła", "--repository", "jan"]
            )
            .error_code(),
        "bad_target"
    );

    // Nothing included yet.
    let r = sandbox.run(&dir, &["publish", "run", "Strona łąkowa"]);
    assert_eq!(
        (r.code, r.error_code()),
        (3, "nothing_to_publish".to_owned())
    );

    assert_eq!(
        sandbox
            .run(
                &dir,
                &["publish", "include", "Strona łąkowa", "--folder", "Blog"],
            )
            .code,
        0
    );

    // Preview and dry-run write nothing.
    let r = sandbox.run(&dir, &["publish", "preview", "Strona łąkowa"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.result("counts").get("upload").to_integer(), 6);
    let left_out = r.array("leftOut");
    assert_eq!(left_out.len(), 1);
    assert_eq!(left_out[0].get("reason").to_qstring(), "private");
    assert!(!www.exists());

    let r = sandbox.run(&dir, &["--dry-run", "publish", "run", &id]);
    assert_eq!(r.text("operation"), "preview");
    assert!(!www.exists());

    // Read-only refuses publish run.
    assert_eq!(
        sandbox
            .run(&dir, &["--read-only", "publish", "run", &id])
            .code,
        7
    );

    // Real publish.
    let r = sandbox.run(&dir, &["publish", "run", "Strona łąkowa"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.result("done").get("uploaded").to_integer(), 6);
    assert!(read_text(&www.join("Blog/Pierwszy wpis.html")).contains("Zażółć gęślą jaźń"));
    assert!(!www.join("Blog/Szkic.html").exists());
    assert!(!www.join("Prywatne.html").exists());
    assert!(r.text("url").starts_with("file://"), "{}", r.text("url"));

    // Unchanged second run.
    let r = sandbox.run(&dir, &["publish", "run", &id]);
    assert_eq!(r.result("counts").get("unchanged").to_integer(), 6);
    assert_eq!(r.result("done").get("uploaded").to_integer(), 0);

    // Last status & manifest in device state.
    let r = sandbox.run(&dir, &["publish", "targets"]);
    let target = &r.array("targets")[0];
    assert!(target.get("last").get("ok").to_bool());
    assert!(state_dir.join(format!("publish/{id}.json")).exists());

    // Modified file at target triggers conflict (exit 4) until --force + --allow-destructive.
    write_bytes(&www.join("style.css"), b"body{}");
    write_bytes(
        &dir.join("Blog/Pierwszy wpis.md"),
        "Nowy tekst.\n".as_bytes(),
    );
    let r = sandbox.run(&dir, &["publish", "run", &id]);
    assert_eq!((r.code, r.error_code()), (4, "conflicts".to_owned()));
    assert_eq!(
        sandbox.run(&dir, &["publish", "run", &id, "--force"]).code,
        7
    );
    assert_eq!(
        sandbox
            .run(
                &dir,
                &["--allow-destructive", "publish", "run", &id, "--force"],
            )
            .code,
        0
    );
    assert!(read_text(&www.join("Blog/Pierwszy wpis.html")).contains("Nowy tekst"));

    // `publish set` and `publish exclude`.
    let r = sandbox.run(&dir, &["publish", "set", &id, "--title", "Mój Blog"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("title"), "Mój Blog");

    // Secrets from stdin kept out of targets.json.
    assert_eq!(
        sandbox
            .run(
                &dir,
                &[
                    "publish",
                    "add",
                    "webdav",
                    "Serwer",
                    "--url",
                    "https://dav.example.pl/strona",
                ],
            )
            .code,
        0
    );
    assert_eq!(
        sandbox
            .run_with_input(
                &dir,
                &["publish", "secret", "Serwer", "--stdin"],
                "hasło-źdźbło\n".as_bytes(),
            )
            .code,
        0
    );
    assert!(!read_text(&state_dir.join("publish/targets.json")).contains("hasło"));
    let r = sandbox.run(&dir, &["publish", "targets"]);
    assert!(r.array("targets")[1].get("hasPassword").to_bool());

    // Unpublish requires --allow-destructive and keeps the folder's own files.
    write_bytes(&www.join(".htaccess"), b"Options -Indexes\n");
    assert_eq!(sandbox.run(&dir, &["publish", "unpublish", &id]).code, 7);
    let r = sandbox.run(&dir, &["--allow-destructive", "publish", "unpublish", &id]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(!www.join("index.html").exists());
    assert!(www.join(".htaccess").exists());

    // Exclude & remove.
    let r = sandbox.run(&dir, &["publish", "exclude", &id, "--folder", "Blog"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("changed"), 1);
    assert_eq!(
        sandbox
            .run(
                &dir,
                &["--allow-destructive", "publish", "remove", "Serwer"]
            )
            .code,
        0
    );
    assert_eq!(
        sandbox
            .run(&dir, &["publish", "targets"])
            .array("targets")
            .len(),
        1
    );
}

#[test]
fn protected_publishing_encrypts_pages_and_keeps_password_out_of_store() {
    let mut sandbox = Sandbox::new("protected");
    let dir = sandbox.vault(&[
        (
            "Blog/Pierwszy wpis.md",
            "# Wpis\nZażółć gęślą jaźń, ![[kot.png]]\n".as_bytes(),
        ),
        ("assets/kot.png", b"\x89PNG kot"),
    ]);
    let state_dir = PathBuf::from(sandbox.run(&dir, &["info"]).text("stateDir"));
    let www = sandbox.root.join("www chroniona");
    let www_str = www.to_string_lossy().into_owned();

    let r = sandbox.run(
        &dir,
        &[
            "publish",
            "add",
            "folder",
            "Rodzina",
            "--path",
            &www_str,
            "--protect",
            "on",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("protect"));
    assert!(!r.flag("hasPagesPassword"));
    assert_eq!(
        sandbox
            .run(&dir, &["publish", "include", "Rodzina", "--folder", "Blog"])
            .code,
        0
    );

    // Missing pages password -> exit 5 no_page_password.
    let r = sandbox.run(&dir, &["publish", "run", "Rodzina"]);
    assert_eq!((r.code, r.error_code()), (5, "no_page_password".to_owned()));
    assert!(!www.exists());

    // --share and --pages conflict -> exit 2.
    assert_eq!(
        sandbox
            .run_with_input(
                &dir,
                &[
                    "publish", "secret", "Rodzina", "--share", "--pages", "--stdin"
                ],
                b"x\n",
            )
            .code,
        2
    );

    let r = sandbox.run_with_input(
        &dir,
        &["publish", "secret", "Rodzina", "--pages", "--stdin"],
        "Źdźbło łąki\n".as_bytes(),
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("which"), "pages");

    let r = sandbox.run(&dir, &["publish", "run", "Rodzina"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("protected"));
    let index = read_text(&www.join("index.html"));
    assert!(index.contains("brulion-sealed"));
    for secret in ["Zażółć", "Pierwszy wpis", "kot.png", "Źdźbło łąki"] {
        assert!(!index.contains(secret), "leaked {secret}");
    }
    assert!(!www.join("Blog").exists());
    assert!(!www.join("search-index.js").exists());
    assert_eq!(std::fs::read_dir(www.join("p")).expect("p dir").count(), 1);
    assert_eq!(std::fs::read_dir(www.join("f")).expect("f dir").count(), 1);
    let targets = read_text(&state_dir.join("publish/targets.json"));
    assert!(targets.contains("protectSalt"));
    assert!(!targets.contains("Źdźbło łąki"));

    let r = sandbox.run(&dir, &["publish", "targets"]);
    assert!(r.array("targets")[0].get("hasPagesPassword").to_bool());

    let r = sandbox.run(&dir, &["publish", "run", "Rodzina"]);
    assert_eq!(r.result("done").get("uploaded").to_integer(), 0);
}

// ---- Property tests -----------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn prop_import_csv_never_overwrites_existing_page(
        title in "[A-Za-z][A-Za-z0-9]{2,12}",
        note in "[A-Za-z0-9 ]{3,20}",
    ) {
        let mut sandbox = Sandbox::new(&format!("prop-csv-{title}"));
        let original = "Oryginał — nie nadpisuj!\n";
        let existing_rel = format!("Import/CSV/{title}.md");
        let v = sandbox.vault(&[(existing_rel.as_str(), original.as_bytes())]);
        let csv = sandbox.root.join("dane.csv");
        let body = format!("Title,Opis\n{title},{note}\n");
        write_bytes(&csv, body.as_bytes());
        let csv_str = csv.to_string_lossy().into_owned();
        let r = sandbox.run(&v, &["import", &csv_str, "--no-base"]);
        prop_assert_eq!(r.code, 0);
        prop_assert_eq!(read_text(&v.join(&existing_rel)), original);
        prop_assert!(r.int("written") >= 1);
    }

    #[test]
    fn prop_publish_folder_always_excludes_private_pages(
        pub_title in "[A-Za-z][A-Za-z0-9]{2,10}",
        priv_title in "[A-Za-z][A-Za-z0-9]{2,10}",
    ) {
        prop_assume!(!pub_title.eq_ignore_ascii_case(&priv_title));
        let mut sandbox = Sandbox::new(&format!("prop-pub-{pub_title}"));
        let pub_path = format!("Blog/{pub_title}.md");
        let priv_path = format!("Blog/{priv_title}.md");
        let dir = sandbox.vault(&[
            (pub_path.as_str(), "Public content.\n".as_bytes()),
            (priv_path.as_str(), "---\npublish: false\n---\nSecret.\n".as_bytes()),
        ]);
        let www = sandbox.root.join("site");
        let www_str = www.to_string_lossy().into_owned();
        let r = sandbox.run(&dir, &["publish", "add", "folder", "Site", "--path", &www_str]);
        prop_assert_eq!(r.code, 0);
        let r = sandbox.run(&dir, &["publish", "include", "Site", "--folder", "Blog"]);
        prop_assert_eq!(r.code, 0);
        let r = sandbox.run(&dir, &["publish", "run", "Site"]);
        prop_assert_eq!(r.code, 0);
        let pub_exists = www.join(format!("Blog/{pub_title}.html")).exists();
        let priv_exists = www.join(format!("Blog/{priv_title}.html")).exists();
        prop_assert!(pub_exists);
        prop_assert!(!priv_exists);
        let left_out = r.array("leftOut");
        prop_assert_eq!(left_out.len(), 1);
        prop_assert_eq!(left_out[0].get("reason").to_qstring(), "private");
    }
}
