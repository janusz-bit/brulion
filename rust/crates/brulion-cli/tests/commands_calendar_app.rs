//! Integration and property tests for `brulion-qsettings` wiring, `calendar *`, and `app *`
//! (`tests/cli/tst_cli_process.cpp`: `notebookAndLanguageAsTheApp`,
//! `outsideFolderLinksAsTheApp`, `documentationOfEitherLanguageIsNoNotebook`, `calendars`,
//! `calendarInvites`, `calendarChanges`, `calendarEventsLimit`, `calendarChoice`,
//! `calendarChangesRefused`, `appOpen`, `appRemoteControl`, `appThroughATunnel`, `appChat`).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use brulion_cli::context::IniSettings;
use brulion_qsettings::{
    Environment as SettingsEnvironment, Platform as SettingsPlatform, Value as SettingsValue,
};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use proptest::prelude::*;

#[cfg(unix)]
use std::sync::atomic::AtomicBool;
#[cfg(unix)]
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::thread::JoinHandle;

#[cfg(unix)]
use brulion_ipc::transport::{
    ControlEvent, ControlSocketServer, SingleInstance, SingleInstanceEvent,
};
#[cfg(unix)]
use brulion_ipc::{ControlRequest, GrantScope, control_key_for, instance, parse_message};

const NOW: &str = "2026-10-14 10:30"; // a Wednesday
const TIME_LIMIT: Duration = Duration::from_secs(30);

static SANDBOX_SEQ: AtomicU64 = AtomicU64::new(0);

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

    #[cfg(unix)]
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

    #[cfg(unix)]
    fn error_message(&self) -> String {
        self.json.value("error").get("message").to_qstring()
    }

    fn error_detail(&self, key: &str) -> &Value {
        self.json.value("error").get("details").get(key)
    }

    fn describe(&self) -> String {
        format!("exit {}: {}", self.code, self.out)
    }
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let seq = SANDBOX_SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "brulion-cli-rs-b4-ca-{}-{seq}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let run_dir = root.join("home/run");
        std::fs::create_dir_all(&run_dir).expect("private home");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&run_dir, std::fs::Permissions::from_mode(0o700))
                .expect("private runtime dir mode 0700");
        }
        Sandbox { root, notebooks: 0 }
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn app_data_dir(&self) -> PathBuf {
        self.home().join("data/Brulion/Brulion")
    }

    #[cfg(unix)]
    fn runtime_dir(&self) -> PathBuf {
        self.home().join("run")
    }

    fn ini_settings(&self, profile: Option<&str>) -> IniSettings {
        let home = self.home().to_string_lossy().into_owned();
        let config = self.home().join("config").to_string_lossy().into_owned();
        let env = SettingsEnvironment {
            home: Some(home),
            xdg_config_home: Some(config.clone()),
            app_data: Some(config),
            program_data: None,
            android_files_dir: None,
        };
        let org = match profile {
            Some(p) if !p.is_empty() => format!("Brulion-{p}"),
            _ => "Brulion".to_owned(),
        };
        IniSettings::new(SettingsPlatform::current(), &env, &org, "Brulion")
    }

    fn vault(&mut self, files: &[(&str, &str)]) -> PathBuf {
        self.notebooks += 1;
        let dir = self.root.join(format!("Notatnik {}", self.notebooks));
        std::fs::create_dir_all(&dir).expect("vault dir");
        for (rel, content) in files {
            write_bytes(&dir.join(rel), content.as_bytes());
        }
        dir
    }

    fn state_dir_of(&self, vault: &Path) -> PathBuf {
        let r = self.run(vault, &["info"]);
        assert_eq!(r.code, 0, "{}", r.describe());
        PathBuf::from(r.text("stateDir"))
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
            .env_remove("PROGRAMDATA")
            .env_remove("BRULION_VAULT")
            .env_remove("BRULION_PROFILE")
            .env_remove("BRULION_APP_TOKEN")
            .env_remove("BRULION_APP_CLIENT")
            .env_remove("BRULION_APP_CHAT_TOKEN")
            .env_remove("BRULION_APP_SOCKET")
            .env_remove("BRULION_APP_INSTANCE")
            .env_remove("BRULION_APP_DEVICE")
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

    fn cli(&self, args: &[&str]) -> Run {
        self.spawn(args, b"", &[])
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

    /// Creates a notebook populated with the calendars of `calendarChanges()`.
    /// `mode`: `""` (one writable calendar "Praca"), `"two"` (also "Dom"), `"none"` (all read-only).
    fn calendar_notebook(&mut self, mode: &str) -> (PathBuf, PathBuf) {
        let dir = self.vault(&[("Notatka.md", "- x\n")]);
        let state_dir = self.state_dir_of(&dir);
        let folder = state_dir.join("calendars");
        let mut account = Object::new();
        account.insert("id", "a-1");
        account.insert("server", "https://dav.example.pl");
        account.insert("user", "jan");
        account.insert("addresses", vec![Value::from("jan@example.pl")]);

        let make_cal = |id: &str, name: &str, path: &str| {
            let mut o = Object::new();
            o.insert("id", id);
            o.insert("account", "a-1");
            o.insert("url", format!("https://dav.example.pl/dav/{path}/"));
            o.insert("name", name);
            o.insert("showEvents", true);
            o
        };
        let mut praca = make_cal("c-1", "Praca", "praca");
        if mode == "none" {
            praca.insert("readOnly", true);
        }
        let mut zadania = make_cal("c-2", "Tylko zadania", "zadania");
        zadania.insert("showEvents", false);
        let mut wspolny = make_cal("c-3", "Wspólny", "wspolny");
        wspolny.insert("readOnly", true);
        let mut cals = vec![
            Value::Object(praca),
            Value::Object(zadania),
            Value::Object(wspolny),
        ];
        if mode == "two" {
            cals.push(Value::Object(make_cal("c-4", "Dom", "dom")));
        }
        let mut feed = Object::new();
        feed.insert("id", "s-1");
        feed.insert("url", "https://example.pl/swieta.ics");
        feed.insert("name", "Święta");

        let mut settings = Object::new();
        settings.insert("version", 1);
        settings.insert("accounts", vec![Value::Object(account)]);
        settings.insert("calendars", cals);
        settings.insert("subscriptions", vec![Value::Object(feed)]);
        write_bytes(
            &folder.join("calendars.json"),
            to_json(&Value::Object(settings), JsonFormat::Compact).as_bytes(),
        );
        write_bytes(
            &folder.join("s-1.ics"),
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:s1\r\nDTSTART;VALUE=DATE:20261111\r\nSUMMARY:Święto Niepodległości\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n".as_bytes(),
        );

        let mut members = Object::new();
        let mut add_res = |name: &str, uid: &str, data: &str| {
            let mut r = Object::new();
            r.insert("etag", "\"1\"");
            r.insert("uid", uid);
            r.insert("kind", "VEVENT");
            r.insert("data", data);
            members.insert(format!("/dav/praca/{name}"), r);
        };
        add_res(
            "stand.ics",
            "stand",
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:stand\r\nDTSTART:20261014T080000\r\nDTEND:20261014T081500\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\nSUMMARY:Zażółć gęślą jaźń\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:stand\r\nRECURRENCE-ID:20261028T080000\r\nDTSTART:20261028T090000\r\nDTEND:20261028T091500\r\nSUMMARY:Zażółć (później)\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        );
        add_res(
            "dwa.ics",
            "dwa",
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:dwa\r\nDTSTART:20261215T100000\r\nRRULE:FREQ=HOURLY;COUNT=2\r\nSUMMARY:Dwa razy\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        );
        add_res(
            "rada.ics",
            "rada",
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:rada\r\nDTSTART:20261016T120000\r\nDTEND:20261016T133000\r\nSUMMARY:Rada pedagogiczna\r\nLOCATION:Pokój 12\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        );
        add_res(
            "zaproszenie.ics",
            "zaproszenie",
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:zaproszenie\r\nDTSTART:20270112T100000\r\nSUMMARY:Planowanie roku\r\nORGANIZER;CN=Łucja:mailto:lucja@example.pl\r\nATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:jan@example.pl\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        );
        let mut st = Object::new();
        st.insert("version", 1);
        st.insert("resources", members);
        write_bytes(
            &folder.join("c-1.state.json"),
            to_json(&Value::Object(st), JsonFormat::Compact).as_bytes(),
        );
        (dir, state_dir)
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

fn inbox_of(state_dir: &Path) -> Vec<Object> {
    let dir = state_dir.join("calendars/inbox");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut names: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
        .collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|p| {
            let bytes = std::fs::read(p).ok()?;
            parse(&bytes).ok()?.as_object().cloned()
        })
        .collect()
}

// ---- Unix stand-in servers for IPC & remote control tests ---------------------------------------

#[cfg(unix)]
struct StandInApp {
    stop: Arc<AtomicBool>,
    messages: Arc<Mutex<Vec<Vec<u8>>>>,
    handle: Option<JoinHandle<()>>,
}

#[cfg(unix)]
impl StandInApp {
    fn start(key: &str) -> Self {
        let mut server = SingleInstance::new(key);
        assert!(
            server.listen(),
            "SingleInstance::listen({key}) failed: {}",
            server.error_string()
        );
        let stop = Arc::new(AtomicBool::new(false));
        let messages = Arc::new(Mutex::new(Vec::new()));
        let stop_bg = Arc::clone(&stop);
        let msgs_bg = Arc::clone(&messages);
        let handle = std::thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                for ev in server.poll() {
                    if let SingleInstanceEvent::Message(msg) = ev {
                        msgs_bg.lock().unwrap_or_else(|e| e.into_inner()).push(msg);
                    }
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            // Final drain before dropping socket.
            for ev in server.poll() {
                if let SingleInstanceEvent::Message(msg) = ev {
                    msgs_bg.lock().unwrap_or_else(|e| e.into_inner()).push(msg);
                }
            }
        });
        Self {
            stop,
            messages,
            handle: Some(handle),
        }
    }

    fn messages(&self) -> Vec<Vec<u8>> {
        self.messages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

#[cfg(unix)]
impl Drop for StandInApp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(unix)]
enum ControlAnswer {
    Ok(Value),
    Fail(String, String, Object),
}

#[cfg(unix)]
type ControlHandler = Box<dyn Fn(&ControlRequest) -> ControlAnswer + Send>;

#[cfg(unix)]
struct StandInControl {
    stop: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<ControlRequest>>>,
    handle: Option<JoinHandle<()>>,
}

#[cfg(unix)]
impl StandInControl {
    fn start(
        key: &str,
        open: bool,
        grants: &[(&str, GrantScope)],
        handler: ControlHandler,
    ) -> (Self, Vec<String>) {
        let mut server = ControlSocketServer::new();
        assert!(
            server.listen(key),
            "ControlSocketServer::listen({key}) failed: {}",
            server.error_string()
        );
        server.set_open(open);
        let mut tokens = Vec::new();
        for &(client, scope) in grants {
            tokens.push(server.add_grant(client, scope));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop_bg = Arc::clone(&stop);
        let reqs_bg = Arc::clone(&requests);
        let handle = std::thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                for ev in server.poll() {
                    if let ControlEvent::Request { request, reply } = ev {
                        reqs_bg
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push((*request).clone());
                        match handler(&request) {
                            ControlAnswer::Ok(val) => {
                                let _ = server.answer_ok(&reply, &val);
                            }
                            ControlAnswer::Fail(code, message, details) => {
                                let _ = server.answer_fail(&reply, &code, &message, &details);
                            }
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        (
            Self {
                stop,
                requests,
                handle: Some(handle),
            },
            tokens,
        )
    }

    fn requests(&self) -> Vec<ControlRequest> {
        self.requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

#[cfg(unix)]
impl Drop for StandInControl {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

// ---- Settings tests (brulion-qsettings wiring) --------------------------------------------------

#[test]
fn settings_notebook_and_language_as_the_app() {
    use brulion_cli::context::Settings;

    let mut sandbox = Sandbox::new("settings-app");
    let dir = sandbox.vault(&[("Dom.md", "- dom\n")]);
    let dir_str = dir.to_string_lossy().replace('\\', "/");
    let docs = sandbox.app_data_dir().join("Dokumentacja Brulionu");
    std::fs::create_dir_all(&docs).expect("docs dir");
    let docs_str = docs.to_string_lossy().replace('\\', "/");

    let mut ini = sandbox.ini_settings(None);
    assert!(ini.set_variant("vaults/current", SettingsValue::String(docs_str.clone())));
    assert!(ini.set_variant(
        "vaults/recent",
        SettingsValue::List(vec![
            SettingsValue::map([("path", SettingsValue::String(docs_str.clone()))]),
            SettingsValue::map([("path", SettingsValue::String(dir_str.clone()))]),
        ]),
    ));

    // Current is docs -> falls back to the user's real recent notebook; docs is never written.
    let r = sandbox.cli(&["info"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.json.value("vault").to_qstring(), dir_str);
    let r = sandbox.cli(&["capture", "Leki jutro o 9", "--now", NOW]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(dir.join("journals/2026-10-14.md").exists());
    assert!(!docs.join("journals").exists());

    // Only docs in recent -> refused (exit 5 no_vault).
    assert!(ini.set_variant(
        "vaults/recent",
        SettingsValue::List(vec![SettingsValue::map([(
            "path",
            SettingsValue::String(docs_str.clone()),
        )])]),
    ));
    let r = sandbox.cli(&["capture", "x"]);
    assert_eq!((r.code, r.error_code()), (5, "no_vault".to_owned()));
    assert!(!docs.join("journals").exists());

    // ui/language unset -> "en" even under LANG=pl_PL.UTF-8.
    assert!(ini.set_variant("vaults/current", SettingsValue::String(dir_str.clone())));
    let r = sandbox.spawn(&["info"], b"", &[("LANG", "en_US.UTF-8")]);
    assert_eq!(r.text("language"), "en");
    let r = sandbox.spawn(
        &["date", "parse", "jutro o 9", "--now", NOW],
        b"",
        &[("LANG", "en_US.UTF-8")],
    );
    assert_eq!(r.text("human"), "tomorrow 09:00");
    let r = sandbox.spawn(&["info"], b"", &[("LANG", "pl_PL.UTF-8")]);
    assert_eq!(r.text("language"), "en");

    // Chosen in the app -> "pl".
    assert!(ini.set_variant("ui/language", SettingsValue::String("pl".to_owned())));
    let r = sandbox.spawn(&["info"], b"", &[("LANG", "pl_PL.UTF-8")]);
    assert_eq!(r.text("language"), "pl");

    // Separate profile reads its own INI file.
    let other = sandbox.vault(&[("Praca.md", "- praca\n")]);
    let other_str = other.to_string_lossy().replace('\\', "/");
    let mut work_ini = sandbox.ini_settings(Some("praca"));
    assert!(work_ini.set_variant("vaults/current", SettingsValue::String(other_str.clone())));
    let r = sandbox.cli(&["--profile", "praca", "info"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.json.value("vault").to_qstring(), other_str);
}

#[test]
fn settings_documentation_of_either_language_is_no_notebook() {
    use brulion_cli::context::Settings;

    let mut sandbox = Sandbox::new("settings-docs");
    let dir = sandbox.vault(&[("Dom.md", "- dom\n")]);
    let dir_str = dir.to_string_lossy().replace('\\', "/");
    let english = sandbox.app_data_dir().join("Brulion Documentation");
    let polish = sandbox.app_data_dir().join("Dokumentacja Brulionu");
    std::fs::create_dir_all(&english).expect("en docs");
    std::fs::create_dir_all(&polish).expect("pl docs");
    let en_str = english.to_string_lossy().replace('\\', "/");
    let pl_str = polish.to_string_lossy().replace('\\', "/");

    let mut ini = sandbox.ini_settings(None);
    assert!(ini.set_variant("vaults/current", SettingsValue::String(en_str.clone())));
    assert!(ini.set_variant(
        "vaults/recent",
        SettingsValue::List(vec![
            SettingsValue::map([("path", SettingsValue::String(pl_str.clone()))]),
            SettingsValue::map([("path", SettingsValue::String(en_str.clone()))]),
            SettingsValue::map([("path", SettingsValue::String(dir_str.clone()))]),
        ]),
    ));
    let r = sandbox.cli(&["info"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.json.value("vault").to_qstring(), dir_str);

    assert!(ini.set_variant(
        "vaults/current",
        SettingsValue::String(format!("{pl_str}/")),
    ));
    assert!(ini.set_variant(
        "vaults/recent",
        SettingsValue::List(vec![SettingsValue::map([(
            "path",
            SettingsValue::String(en_str),
        )])]),
    ));
    let r = sandbox.cli(&["capture", "x"]);
    assert_eq!((r.code, r.error_code()), (5, "no_vault".to_owned()));
    assert!(!english.join("journals").exists());
    assert!(!polish.join("journals").exists());
}

#[cfg(unix)]
#[test]
fn settings_outside_folder_links_as_the_app() {
    use brulion_cli::context::Settings;

    let mut sandbox = Sandbox::new("outside-links");
    let dir = sandbox.vault(&[("Dom.md", "- dom\n")]);
    let outside = sandbox.root.join("poza notatnikiem");
    write_bytes(&outside.join("Plan.md"), "- plan zażółć\n".as_bytes());
    std::os::unix::fs::symlink(&outside, dir.join("Dokumenty")).expect("symlink");

    // Default: outside symlinks are not followed.
    let r = sandbox.run(&dir, &["page", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("total"), 1);
    let r = sandbox.run(&dir, &["page", "append", "Dokumenty/Plan.md", "- dopisane"]);
    assert_ne!(r.code, 0);
    assert_eq!(
        std::fs::read_to_string(outside.join("Plan.md")).expect("outside file"),
        "- plan zażółć\n"
    );

    // Setting vaults/followOutsideLinks=true follows it.
    let mut ini = sandbox.ini_settings(None);
    assert!(ini.set_variant("vaults/followOutsideLinks", SettingsValue::Bool(true)));
    let r = sandbox.run(&dir, &["page", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.int("total"), 2);
}

// ---- Calendar tests -----------------------------------------------------------------------------

#[test]
fn calendar_list_and_events() {
    let mut sandbox = Sandbox::new("cal-list");
    let dir = sandbox.vault(&[("Notatka.md", "- x\n")]);
    let folder = sandbox.state_dir_of(&dir).join("calendars");

    let mut account = Object::new();
    account.insert("id", "a-1");
    account.insert("server", "https://tajny.example.pl");
    account.insert("user", "jan");
    account.insert("name", "jan @ chmura");

    let mut praca = Object::new();
    praca.insert("id", "c-1");
    praca.insert("account", "a-1");
    praca.insert("url", "https://tajny.example.pl/dav/praca/");
    praca.insert("name", "Praca");
    praca.insert("showEvents", true);
    praca.insert("syncTasks", true);
    praca.insert("alarms", false);

    let mut zadania = Object::new();
    zadania.insert("id", "c-2");
    zadania.insert("account", "a-1");
    zadania.insert("url", "https://tajny.example.pl/dav/zadania/");
    zadania.insert("name", "Tylko zadania");
    zadania.insert("showEvents", false);

    let mut feed = Object::new();
    feed.insert("id", "s-1");
    feed.insert("url", "https://tajny.example.pl/swieta.ics?token=sekret");
    feed.insert("name", "Święta");
    feed.insert("visible", true);
    feed.insert("refresh", 360);

    let mut settings = Object::new();
    settings.insert("version", 1);
    settings.insert("accounts", vec![Value::Object(account)]);
    settings.insert(
        "calendars",
        vec![Value::Object(praca), Value::Object(zadania)],
    );
    settings.insert("subscriptions", vec![Value::Object(feed)]);
    write_bytes(
        &folder.join("calendars.json"),
        to_json(&Value::Object(settings), JsonFormat::Compact).as_bytes(),
    );
    write_bytes(
        &folder.join("s-1.ics"),
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:s1\r\nDTSTART;VALUE=DATE:20261111\r\nSUMMARY:Święto Niepodległości\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n".as_bytes(),
    );
    let mut member = Object::new();
    member.insert("etag", "\"1\"");
    member.insert("uid", "/dav/praca/stand.ics");
    member.insert("kind", "VEVENT");
    member.insert(
        "data",
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:stand\r\nDTSTART:20261014T080000Z\r\nDTEND:20261014T081500Z\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nSUMMARY:Zażółć gęślą jaźń\r\nLOCATION:Sala B\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:stand\r\nRECURRENCE-ID:20261021T080000Z\r\nDTSTART:20261021T090000Z\r\nSUMMARY:Zażółć gęślą jaźń (później)\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    );
    let mut resources = Object::new();
    resources.insert("/dav/praca/stand.ics", member);
    let mut state = Object::new();
    state.insert("version", 1);
    state.insert("resources", resources);
    state.insert("syncedAt", "2026-10-14T09:00:00");
    write_bytes(
        &folder.join("c-1.state.json"),
        to_json(&Value::Object(state), JsonFormat::Compact).as_bytes(),
    );

    let r = sandbox.run(&dir, &["calendar", "list"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let list = r.array("calendars");
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].get("kind").to_qstring(), "subscription");
    assert_eq!(list[0].get("name").to_qstring(), "Święta");
    assert_eq!(list[1].get("account").to_qstring(), "jan @ chmura");
    assert!(!list[1].get("alarms").to_bool());
    assert!(list[1].get("tasks").to_bool());
    assert!(!r.out.contains("sekret"));
    assert!(!r.out.contains("tajny.example.pl"));

    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "events",
            "--from",
            "2026-10-14",
            "--to",
            "2026-11-30",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let events = r.array("events");
    assert_eq!(events.len(), 4);
    assert_eq!(events[0].get("title").to_qstring(), "Zażółć gęślą jaźń");
    assert_eq!(
        events[1].get("title").to_qstring(),
        "Zażółć gęślą jaźń (później)"
    );
    assert_eq!(events[3].get("title").to_qstring(), "Święto Niepodległości");
    assert!(events[3].get("allDay").to_bool());
    assert_eq!(events[3].get("end").to_qstring(), "2026-11-11");
    assert_eq!(events[0].get("location").to_qstring(), "Sala B");
    assert!(events[0].get("recurring").to_bool());

    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "events",
            "--from",
            "2026-10-14",
            "--to",
            "2026-11-30",
            "--calendar",
            "święta",
        ],
    );
    assert_eq!(r.array("events").len(), 1);

    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "events",
            "--from",
            "2026-10-14",
            "--to",
            "2026-11-30",
            "--limit",
            "2",
        ],
    );
    assert_eq!(r.array("events").len(), 2);
    assert!(r.flag("truncated"));

    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "events",
            "--from",
            "2026-11-30",
            "--to",
            "2026-10-14",
        ],
    );
    assert_eq!(r.error_code(), "bad_range");

    let r = sandbox.run(
        &dir,
        &[
            "--format",
            "text",
            "calendar",
            "events",
            "--from",
            "2026-10-14",
            "--to",
            "2026-10-14",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.out.contains("Zażółć gęślą jaźń"));

    let bare = sandbox.vault(&[("Notatka.md", "- x\n")]);
    assert!(
        sandbox
            .run(&bare, &["calendar", "list"])
            .array("calendars")
            .is_empty()
    );
    assert!(
        sandbox
            .run(&bare, &["calendar", "events"])
            .array("events")
            .is_empty()
    );
}

#[test]
fn calendar_invites_and_organizer_checks() {
    let mut sandbox = Sandbox::new("cal-invites");
    let (dir, state_dir) = sandbox.calendar_notebook("");
    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "add",
            "Przegląd",
            "--start",
            "2026-12-01 10:00",
            "--calendar",
            "Praca",
            "--invite",
            "Ala@example.pl; ola@example.pl, ala@example.pl",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let invitees: Vec<String> = r
        .result("event")
        .get("invitees")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(Value::to_qstring)
        .collect();
    assert_eq!(invitees, vec!["ala@example.pl", "ola@example.pl"]);
    let review = r.text("uid");

    let r = sandbox.run(
        &dir,
        &["calendar", "edit", &review, "--invite", "ala@example.pl"],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let inbox = inbox_of(&state_dir);
    let last = inbox.last().expect("inbox entry");
    assert_eq!(last.value("invitees").at(0).to_qstring(), "ala@example.pl");
    assert_eq!(last.value("addresses").at(0).to_qstring(), "jan@example.pl");

    let r = sandbox.run(
        &dir,
        &["--dry-run", "calendar", "edit", &review, "--invite", ""],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.result("event").get("invitees").is_undefined());

    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "edit",
            "zaproszenie",
            "--invite",
            "ala@example.pl",
        ],
    );
    assert_eq!(r.error_code(), "not_organizer");
}

#[test]
fn calendar_changes_lifecycle_and_answers() {
    use brulion_cli::context::Settings;

    let mut sandbox = Sandbox::new("cal-changes");
    let (dir, state_dir) = sandbox.calendar_notebook("");
    let state_file = state_dir.join("calendars/c-1.state.json");
    let state_before = std::fs::read(&state_file).expect("state before");

    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "add",
            "Obiad z Zosią",
            "--start",
            "2026-10-20 13:00",
            "--end",
            "14:30",
            "--location",
            "Kraków, Rynek",
            "--reminder",
            "15m",
            "--every",
            "co tydzień",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("queued"));
    assert_eq!(r.text("kind"), "create");
    assert_eq!(r.text("calendar"), "Praca");
    let uid = r.text("uid");
    assert!(uid.starts_with("brulion-event-"), "{uid}");
    assert_eq!(
        r.result("event").get("start").to_qstring(),
        "2026-10-20T13:00"
    );
    assert_eq!(
        r.result("event").get("end").to_qstring(),
        "2026-10-20T14:30"
    );
    assert_eq!(r.result("event").get("rule").to_qstring(), "every week");
    assert_eq!(r.result("event").get("reminderMinutes").to_integer(), 15);
    assert_eq!(
        r.result("event").get("location").to_qstring(),
        "Kraków, Rynek"
    );
    assert!(!r.result("app").get("running").to_bool());
    assert_eq!(
        std::fs::read(&state_file).expect("state unchanged"),
        state_before
    );

    let inbox = inbox_of(&state_dir);
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].value("start").to_qstring(), "2026-10-20T13:00");
    assert_eq!(inbox[0].value("end").to_qstring(), "14:30");

    // Shown as pending before app consumes inbox.
    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "events",
            "--from",
            "2026-10-20",
            "--to",
            "2026-10-20",
        ],
    );
    let events = r.array("events");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].get("title").to_qstring(), "Obiad z Zosią");
    assert!(events[0].get("pending").to_bool());

    // Edit moves day, keeps time and length.
    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "edit",
            &uid,
            "--title",
            "Obiad z Zosią i Kubą",
            "--start",
            "2026-10-21",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.result("event").get("start").to_qstring(),
        "2026-10-21T13:00"
    );
    assert_eq!(
        r.result("event").get("end").to_qstring(),
        "2026-10-21T14:30"
    );

    // All-day event.
    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "add",
            "Wigilia",
            "--start",
            "2026-12-24",
            "--calendar",
            "praca",
        ],
    );
    assert!(r.result("event").get("allDay").to_bool());
    assert_eq!(r.result("event").get("end").to_qstring(), "2026-12-24");

    // Edit one occurrence by date.
    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "edit",
            "stand",
            "--occurrence",
            "2026-10-21",
            "--start",
            "10:00",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("instance"), "20261021T080000");
    assert_eq!(
        r.result("event").get("start").to_qstring(),
        "2026-10-21T10:00"
    );
    assert_eq!(
        r.result("event").get("end").to_qstring(),
        "2026-10-21T10:15"
    );
    assert!(
        !inbox_of(&state_dir)
            .last()
            .expect("inbox")
            .contains_key("addresses")
    );

    // Reminder, clear recurrence & location, description from stdin.
    let r = sandbox.run_with_input(
        &dir,
        &[
            "calendar",
            "edit",
            "rada",
            "--reminder",
            "1w",
            "--every",
            "none",
            "--location",
            "",
            "--stdin",
        ],
        "Druga linia\nżółw".as_bytes(),
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.result("event").get("reminderMinutes").to_integer(), 10080);
    assert_eq!(
        r.result("event").get("description").to_qstring(),
        "Druga linia\nżółw"
    );
    assert!(r.result("event").get("location").is_undefined());
    assert!(r.result("event").get("rule").is_undefined());

    let r = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "calendar",
            "edit",
            "rada",
            "--reminder",
            "2 godz",
        ],
    );
    assert_eq!(r.result("event").get("reminderMinutes").to_integer(), 120);
    assert_eq!(
        r.result("event").get("description").to_qstring(),
        "Druga linia\nżółw"
    );

    let r = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "calendar",
            "add",
            "Spotkanie",
            "z",
            "Łucją",
            "--start",
            "jutro",
        ],
    );
    assert_eq!(
        r.result("event").get("title").to_qstring(),
        "Spotkanie z Łucją"
    );

    // Delete occurrence & whole event (destructive).
    assert_eq!(
        sandbox
            .run(
                &dir,
                &[
                    "calendar",
                    "delete",
                    "stand",
                    "--occurrence",
                    "20261104T080000"
                ]
            )
            .code,
        7
    );
    assert_eq!(
        sandbox
            .run(
                &dir,
                &[
                    "--allow-destructive",
                    "calendar",
                    "delete",
                    "stand",
                    "--occurrence",
                    "20261104T080000",
                ],
            )
            .code,
        0
    );
    assert_eq!(
        sandbox
            .run(&dir, &["--allow-destructive", "calendar", "delete", "rada"])
            .code,
        0
    );
    assert_eq!(inbox_of(&state_dir).len(), 7);

    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "events",
            "--from",
            "2026-10-14",
            "--to",
            "2026-11-30",
        ],
    );
    let titles: Vec<String> = r
        .array("events")
        .iter()
        .map(|e| {
            format!(
                "{} {}",
                e.get("start").to_qstring(),
                e.get("title").to_qstring()
            )
        })
        .collect();
    assert_eq!(
        titles,
        vec![
            "2026-10-14T08:00 Zażółć gęślą jaźń",
            "2026-10-21T10:00 Zażółć gęślą jaźń",
            "2026-10-21T13:00 Obiad z Zosią i Kubą",
            "2026-10-28T09:00 Zażółć (później)",
            "2026-10-28T13:00 Obiad z Zosią i Kubą",
            "2026-11-04T13:00 Obiad z Zosią i Kubą",
            "2026-11-11 Święto Niepodległości",
            "2026-11-11T13:00 Obiad z Zosią i Kubą",
            "2026-11-18T13:00 Obiad z Zosią i Kubą",
            "2026-11-25T13:00 Obiad z Zosią i Kubą",
        ]
    );

    // Invitation answer: without outbox -> replySent: false & RFC 6638 note; with outbox -> true.
    let r = sandbox.run(&dir, &["calendar", "answer", "zaproszenie", "accept"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("answer"), "accepted");
    assert!(!r.flag("replySent"));
    let r = sandbox.run(
        &dir,
        &[
            "--format",
            "text",
            "--dry-run",
            "calendar",
            "answer",
            "zaproszenie",
            "accept",
        ],
    );
    assert!(r.out.contains("RFC 6638"), "{}", r.out);

    let settings_file = state_dir.join("calendars/calendars.json");
    let updated = std::fs::read_to_string(&settings_file)
        .expect("settings")
        .replace(
            "\"user\":\"jan\"",
            "\"user\":\"jan\",\"outbox\":\"https://dav.example.pl/dav/outbox/jan/\"",
        );
    write_bytes(&settings_file, updated.as_bytes());
    let r = sandbox.run(
        &dir,
        &["--dry-run", "calendar", "answer", "zaproszenie", "accept"],
    );
    assert!(r.flag("replySent"));

    // Not invited, bad occurrence, invalid answer.
    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "answer",
            "stand",
            "tentative",
            "--occurrence",
            "2026-10-21",
        ],
    );
    assert_eq!(r.error_detail("reason").to_qstring(), "not_invited");
    assert_eq!(
        sandbox
            .run(
                &dir,
                &[
                    "calendar",
                    "answer",
                    "stand",
                    "tentative",
                    "--occurrence",
                    "2026-10-22"
                ],
            )
            .error_code(),
        "occurrence_not_found"
    );
    let r = sandbox.run(&dir, &["calendar", "answer", "zaproszenie", "później"]);
    assert_eq!((r.code, r.error_code()), (2, "no_answer".to_owned()));
    assert_eq!(inbox_of(&state_dir).len(), 8);

    // Text output formatting & app.sameNotebook from real INI settings.
    let r = sandbox.run(
        &dir,
        &[
            "--format",
            "text",
            "--dry-run",
            "calendar",
            "add",
            "Zebranie",
            "--start",
            "2026-10-22 10:00",
        ],
    );
    assert!(
        r.out.contains("Praca: “Zebranie” 2026-10-22 10:00–11:00"),
        "{}",
        r.out
    );
    let r = sandbox.run(
        &dir,
        &[
            "--format",
            "text",
            "--dry-run",
            "calendar",
            "add",
            "Urlop",
            "--start",
            "2026-12-21",
            "--end",
            "2026-12-23",
        ],
    );
    assert!(
        r.out.contains("Praca: “Urlop” 2026-12-21 – 2026-12-23\n"),
        "{}",
        r.out
    );

    let mut ini = sandbox.ini_settings(None);
    assert!(ini.set_variant(
        "vaults/current",
        SettingsValue::String(dir.to_string_lossy().replace('\\', "/")),
    ));
    let r = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "calendar",
            "add",
            "Koniec",
            "--start",
            "2026-12-30",
        ],
    );
    assert!(!r.result("app").get("running").to_bool());
    assert!(r.result("app").get("sameNotebook").to_bool());

    #[cfg(unix)]
    {
        let key = instance::key_for(
            &sandbox.app_data_dir().to_string_lossy(),
            &sandbox.runtime_dir().to_string_lossy(),
        );
        let _app = StandInApp::start(&key);
        let r = sandbox.run(
            &dir,
            &[
                "--format",
                "text",
                "calendar",
                "add",
                "Teraz",
                "--start",
                "2026-12-31",
            ],
        );
        assert!(r.out.contains("The app takes it now"), "{}", r.out);
    }
}

/// `calendar add --every` that is no recurrence: its examples name German beside English and
/// Polish, and every one of them is a recurrence (or "none") `calendar add` accepts.
#[test]
fn calendar_recurrence_examples_name_german() {
    let mut sandbox = Sandbox::new("cal-every-de");
    let (dir, _) = sandbox.calendar_notebook("");
    let add = |every: &str| {
        sandbox.run(
            &dir,
            &[
                "--dry-run",
                "calendar",
                "add",
                "Zahnarzt – Łódź",
                "--start",
                "2026-10-20 13:00",
                "--every",
                every,
            ],
        )
    };
    let r = add("manchmal");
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
    for wanted in [
        "jede Woche",
        "jeden Werktag",
        "co tydzień",
        "every weekday",
        "none",
    ] {
        assert!(
            examples.iter().any(|e| e == wanted),
            "{wanted}: {examples:?}"
        );
    }
    for example in &examples {
        let r = add(example);
        assert_eq!(r.code, 0, "{example}: {}", r.describe());
    }
    let r = add("jede Woche");
    assert_eq!(r.result("event").get("rule").to_qstring(), "every week");
}

#[test]
fn calendar_events_limit_choice_and_refusals() {
    let mut sandbox = Sandbox::new("cal-choice");

    // Daily recurrence truncated at default 200.
    let (dir, _) = sandbox.calendar_notebook("");
    assert_eq!(
        sandbox
            .run(
                &dir,
                &[
                    "calendar",
                    "add",
                    "Codziennie",
                    "--start",
                    "2026-10-14 07:00",
                    "--every",
                    "co dzień",
                ],
            )
            .code,
        0
    );
    let r = sandbox.run(
        &dir,
        &[
            "calendar",
            "events",
            "--from",
            "2026-10-14",
            "--to",
            "2027-12-31",
        ],
    );
    assert_eq!(r.array("events").len(), 200);
    assert!(r.flag("truncated"));

    // Two writable calendars -> exit 4 calendar_required.
    let (dir_two, _) = sandbox.calendar_notebook("two");
    let r = sandbox.run(
        &dir_two,
        &["calendar", "add", "Spotkanie", "--start", "jutro 10:00"],
    );
    assert_eq!(
        (r.code, r.error_code()),
        (4, "calendar_required".to_owned())
    );
    let r = sandbox.run(
        &dir_two,
        &[
            "calendar",
            "add",
            "Spotkanie",
            "--start",
            "jutro 10:00",
            "--calendar",
            "dom",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("calendarId"), "c-4");

    // None writable -> exit 7 calendar_read_only.
    let (dir_none, _) = sandbox.calendar_notebook("none");
    let r = sandbox.run(
        &dir_none,
        &["calendar", "add", "Spotkanie", "--start", "jutro 10:00"],
    );
    assert_eq!(
        (r.code, r.error_code()),
        (7, "calendar_read_only".to_owned())
    );

    // Inbox blocked by a regular file -> exit 1 io_error.
    let (dir_io, state_io) = sandbox.calendar_notebook("");
    write_bytes(&state_io.join("calendars/inbox"), b"nie folder");
    let r = sandbox.run(
        &dir_io,
        &["calendar", "add", "Spotkanie", "--start", "jutro 10:00"],
    );
    assert_eq!((r.code, r.error_code()), (1, "io_error".to_owned()));

    // Refusals table (all 12 rows of calendarChangesRefused_data).
    let (dir_ref, _) = sandbox.calendar_notebook("");
    let rows: &[(&[&str], i32, &str, &str)] = &[
        (
            &[
                "calendar",
                "add",
                "Spotkanie",
                "--start",
                "2026-10-20 13:00",
                "--calendar",
                "Święta",
            ],
            7,
            "calendar_read_only",
            "subscription",
        ),
        (
            &["calendar", "edit", "s1", "--title", "x"],
            7,
            "calendar_read_only",
            "subscription",
        ),
        (
            &[
                "calendar",
                "add",
                "Spotkanie",
                "--start",
                "2026-10-20 13:00",
                "--calendar",
                "Wspólny",
            ],
            7,
            "calendar_read_only",
            "read_only",
        ),
        (
            &[
                "calendar",
                "add",
                "Spotkanie",
                "--start",
                "2026-10-20 13:00",
                "--calendar",
                "tylko zadania",
            ],
            7,
            "calendar_read_only",
            "events_hidden",
        ),
        (
            &[
                "calendar",
                "add",
                "Spotkanie",
                "--start",
                "2026-10-20 13:00",
                "--calendar",
                "Żaden",
            ],
            3,
            "calendar_not_found",
            "",
        ),
        (
            &["calendar", "edit", "brak", "--title", "x"],
            3,
            "event_not_found",
            "",
        ),
        (
            &[
                "calendar",
                "edit",
                "stand",
                "--occurrence",
                "2026-10-15",
                "--title",
                "x",
            ],
            3,
            "occurrence_not_found",
            "",
        ),
        (
            &[
                "calendar",
                "edit",
                "stand",
                "--occurrence",
                "2026-10-21",
                "--every",
                "co dzień",
            ],
            2,
            "occurrence_rule",
            "occurrence_rule",
        ),
        (
            &[
                "calendar",
                "add",
                "Spotkanie",
                "--start",
                "2026-10-20 13:00",
                "--end",
                "2026-10-19",
            ],
            2,
            "end_before_start",
            "end_before_start",
        ),
        (
            &[
                "calendar",
                "add",
                "Spotkanie",
                "--start",
                "2026-10-20 13:00",
                "--all-day",
            ],
            2,
            "all_day_with_time",
            "all_day_with_time",
        ),
        (
            &[
                "calendar",
                "add",
                "Spotkanie",
                "--start",
                "2026-10-20 13:00",
                "--all-day",
                "--timed",
            ],
            2,
            "bad_arguments",
            "",
        ),
        (
            &["calendar", "add", "Spotkanie", "--start", "żółw"],
            6,
            "date_not_understood",
            "",
        ),
    ];
    for &(args, exit, code, reason) in rows {
        let r = sandbox.run(&dir_ref, args);
        assert_eq!(
            (r.code, r.error_code()),
            (exit, code.to_owned()),
            "{args:?}: {}",
            r.describe()
        );
        if !reason.is_empty() {
            assert_eq!(r.error_detail("reason").to_qstring(), reason, "{args:?}");
        }
    }
}

// ---- App commands: local validation (all platforms) ---------------------------------------------

#[test]
fn app_local_refusals_dry_run_and_hooks_serve() {
    let sandbox = Sandbox::new("app-local");
    let r = sandbox.cli(&["app", "state"]);
    assert_eq!((r.code, r.error_code()), (5, "app_not_running".to_owned()));
    assert!(
        r.error_detail("hint")
            .to_qstring()
            .contains("--remote-control")
    );

    assert_eq!(
        (
            sandbox.cli(&["app", "click"]).code,
            sandbox.cli(&["app", "click"]).error_code()
        ),
        (2, "bad_target".to_owned())
    );
    assert_eq!(
        sandbox
            .cli(&["app", "click", "h1", "--x", "5", "--y", "6"])
            .code,
        2
    );
    assert_eq!(sandbox.cli(&["app", "navigate", "{zły"]).code, 2);
    assert_eq!(sandbox.cli(&["app", "find"]).code, 2);
    assert_eq!(sandbox.cli(&["app", "scroll"]).code, 2);
    assert_eq!(
        sandbox
            .cli(&["app", "theme", "--tokens", "{\"bgg\": \"#000\"}"])
            .error_code(),
        "bad_tokens"
    );
    assert_eq!(sandbox.cli(&["app", "theme", "--tokens", "[1]"]).code, 2);
    assert_eq!(
        sandbox
            .cli(&["app", "theme", "--tokens", "{\"radius\": 4}", "--clear"])
            .code,
        2
    );
    assert_eq!(
        sandbox
            .cli(&["app", "contributions", "--slot", "nigdzie"])
            .error_code(),
        "bad_slot"
    );
    assert_eq!(
        sandbox
            .cli(&["app", "chat", "send", "AI/Plan", "hi", "--queue", "--steer"])
            .error_code(),
        "bad_args"
    );
    let hooks_no_grant = sandbox.cli(&["app", "hooks", "serve"]);
    assert_eq!(hooks_no_grant.code, 5, "{}", hooks_no_grant.describe());
    assert_eq!(hooks_no_grant.error_code(), "no_grant");

    // Dry-run and read-only checks.
    let r = sandbox.cli(&["--dry-run", "app", "click", "h3", "--button", "right"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("method"), "click");
    assert_eq!(r.result("params").get("handle").to_qstring(), "h3");
    assert_eq!(r.result("params").get("button").to_qstring(), "right");
    assert_eq!(sandbox.cli(&["--read-only", "app", "type", "żółw"]).code, 7);
    let r = sandbox.cli(&[
        "--dry-run",
        "app",
        "paste",
        "--html",
        "<ul><li>żółw</li></ul>",
        "--text",
        "żółw",
    ]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("method"), "paste");
    assert_eq!(
        r.result("params").get("html").to_qstring(),
        "<ul><li>żółw</li></ul>"
    );
    assert_eq!(r.result("params").get("text").to_qstring(), "żółw");
    assert!(r.result("params").get("plain").is_undefined());
    let r = sandbox.cli(&["--dry-run", "app", "paste", "--text", "ą", "--plain"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.result("params").get("plain").to_bool());
    assert_eq!(
        sandbox.cli(&["app", "paste"]).error_code(),
        "missing_argument"
    );
    assert_eq!(
        sandbox
            .cli(&["app", "paste", "--html", "<b>ą</b>", "--plain"])
            .error_code(),
        "missing_argument"
    );
    assert_eq!(
        sandbox
            .cli(&["--read-only", "app", "paste", "--text", "żółw"])
            .code,
        7
    );
    let shot = sandbox
        .root
        .join("zdjęcie.png")
        .to_string_lossy()
        .into_owned();
    let r = sandbox.cli(&["--read-only", "app", "screenshot", &shot]);
    assert_eq!((r.code, r.error_code()), (7, "read_only".to_owned()));
}

// ---- App commands: live Unix socket stand-ins ---------------------------------------------------

#[cfg(unix)]
#[test]
fn app_open_over_single_instance_socket() {
    let mut sandbox = Sandbox::new("app-open");
    let dir = sandbox.vault(&[("Dom.md", "- a\n- b\n")]);
    let dir_str = dir.to_string_lossy().into_owned();

    let r = sandbox.run(&dir, &["app", "open", "Dom"]);
    assert_eq!((r.code, r.error_code()), (5, "app_not_running".to_owned()));
    assert!(!r.error_detail("gui").get("running").to_bool());

    let key = instance::key_for(
        &sandbox.app_data_dir().to_string_lossy(),
        &sandbox.runtime_dir().to_string_lossy(),
    );
    let app = StandInApp::start(&key);

    // `info` sees the running app.
    let info = sandbox.run(&dir, &["info"]);
    assert_eq!(info.code, 0, "{}", info.describe());
    assert!(info.result("gui").get("running").to_bool());

    let r = sandbox.run(&dir, &["app", "open", "Dom.md#L2"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("via"), "message");

    let r = sandbox.cli(&["app", "capture"]);
    assert_eq!(r.code, 0, "{}", r.describe());

    let deadline = Instant::now() + Duration::from_secs(2);
    while app.messages().len() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let msgs = app.messages();
    assert_eq!(msgs.len(), 2);
    let open = parse_message(&msgs[0]).expect("open message");
    assert_eq!(open.verb, "open");
    assert_eq!(open.payload.value("vault").to_qstring(), dir_str);
    assert_eq!(open.payload.value("route").get("view").to_qstring(), "page");
    assert_eq!(
        open.payload.value("route").get("path").to_qstring(),
        "Dom.md"
    );
    assert_eq!(open.payload.value("route").get("line").to_integer(), 1);
    assert_eq!(msgs[1], b"capture");
}

#[cfg(unix)]
#[test]
fn app_remote_control_live_changes_grants_and_mcp_screenshot() {
    let sandbox = Sandbox::new("app-rc");
    let key = instance::key_for(
        &sandbox.app_data_dir().to_string_lossy(),
        &sandbox.runtime_dir().to_string_lossy(),
    );
    let _app = StandInApp::start(&key);

    // App running without remote control -> remote_control_off.
    let r = sandbox.cli(&["app", "state"]);
    assert_eq!(
        (r.code, r.error_code()),
        (5, "remote_control_off".to_owned())
    );
    assert!(r.error_message().contains("--remote-control"));

    let png_path = sandbox.root.join("shot.png");
    let png_bytes = b"\x89PNG\r\n\x1a\nfake-png-body";
    write_bytes(&png_path, png_bytes);
    let png_str = png_path.to_string_lossy().into_owned();
    let png_for_handler = png_str.clone();

    let (control, _) = StandInControl::start(
        &control_key_for(&key),
        true,
        &[],
        Box::new(move |req| {
            let luau_key = if req.method == "load" {
                "source"
            } else {
                "code"
            };
            let luau = req.params.value(luau_key).to_qstring();
            if (req.method == "eval" || req.method == "load") && luau.contains("błąd") {
                let mut o = Object::new();
                o.insert("ok", false);
                o.insert("error", "live:1: błąd składni");
                o.insert("line", 1);
                return ControlAnswer::Ok(Value::Object(o));
            }
            if req.method == "eval" || req.method == "load" {
                let mut o = Object::new();
                o.insert("ok", true);
                o.insert("method", req.method.as_str());
                o.insert("params", req.params.clone());
                return ControlAnswer::Ok(Value::Object(o));
            }
            if req.method == "screenshot" {
                let mut o = Object::new();
                o.insert("path", png_for_handler.as_str());
                o.insert("width", 100);
                o.insert("height", 80);
                return ControlAnswer::Ok(Value::Object(o));
            }
            let mut o = Object::new();
            o.insert("method", req.method.as_str());
            o.insert("params", req.params.clone());
            ControlAnswer::Ok(Value::Object(o))
        }),
    );

    // Exercise live-change commands. `app eval` routes Blood Scratch / REPL snippets over IPC `eval`.
    let r = sandbox.cli(&["app", "eval", "brulion.today()"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.result("method").to_qstring(), "eval", "{}", r.describe());
    let r = sandbox.cli(&["app", "eval", "błąd"]);
    assert_eq!((r.code, r.error_code()), (6, "extension_error".to_owned()));
    assert_eq!(sandbox.cli(&["app", "theme", "--clear"]).code, 0);
    assert_eq!(
        sandbox
            .cli(&["app", "contributions", "--slot", "toolbar"])
            .code,
        0
    );
    assert_eq!(
        sandbox
            .cli(&[
                "app",
                "inspect",
                "h5",
                "--depth",
                "2",
                "--properties",
                "--limit",
                "10"
            ])
            .code,
        0
    );
    assert_eq!(
        sandbox
            .cli(&["app", "set-property", "h5", "opacity", "0.5"])
            .code,
        0
    );
    assert_eq!(sandbox.cli(&["app", "set", "density", "compact"]).code, 0);
    assert_eq!(
        sandbox
            .cli(&["app", "events", "--since", "7", "--wait", "100"])
            .code,
        0
    );
    assert_eq!(
        sandbox.cli(&["app", "revert", "--who", "Claude Code"]).code,
        0
    );

    // Read-only refuses mutating commands, allows read-only ones.
    for args in [
        &["--read-only", "app", "eval", "return 1"][..],
        &["--read-only", "app", "set", "density", "compact"][..],
        &["--read-only", "app", "theme", "--clear"][..],
        &["--read-only", "app", "revert"][..],
    ] {
        assert_eq!(sandbox.cli(args).code, 7, "{args:?}");
    }
    for word in [
        "inspect",
        "events",
        "console",
        "changes",
        "extensions",
        "settings",
        "contributions",
    ] {
        assert_eq!(sandbox.cli(&["--read-only", "app", word]).code, 0, "{word}");
    }

    // MCP over stdio: load with file path refused, eval forwards to IPC eval, screenshot attaches PNG image content.
    let mcp_input = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"brulion_app_load\",\"arguments\":{\"id\":\"zywy\",\"wasm\":\"/tmp/x.wasm\"}}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"brulion_app_eval\",\"arguments\":{\"code\":\"brulion.today()\"}}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"brulion_app_screenshot\",\"arguments\":{}}}\n",
    );
    let r = sandbox.spawn(&["mcp", "--app-control"], mcp_input.as_bytes(), &[]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let lines: Vec<&str> = r.out.trim().lines().collect();
    assert_eq!(lines.len(), 4, "{}", r.out);
    let load_resp = parse(lines[1].as_bytes()).expect("load json");
    assert!(load_resp.get("result").get("isError").to_bool());
    assert_eq!(
        load_resp
            .get("result")
            .get("structuredContent")
            .get("error")
            .get("code")
            .to_qstring(),
        "bad_arguments"
    );
    let eval_resp = parse(lines[2].as_bytes()).expect("eval json");
    assert!(!eval_resp.get("result").get("isError").to_bool());
    assert_eq!(
        eval_resp
            .get("result")
            .get("structuredContent")
            .get("result")
            .get("method")
            .to_qstring(),
        "eval"
    );
    let shot_resp = parse(lines[3].as_bytes()).expect("screenshot json");
    assert!(!shot_resp.get("result").get("isError").to_bool());
    let content = shot_resp
        .get("result")
        .get("content")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(content.len(), 2, "expected text + image content");
    assert_eq!(content[1].get("type").to_qstring(), "image");
    assert_eq!(content[1].get("mimeType").to_qstring(), "image/png");
    assert_eq!(
        content[1].get("data").to_qstring(),
        brulion_crypto::encode_base64(png_bytes)
    );
    drop(control);

    // Grants-only server (`open: false`): without token -> remote_control_off; with token -> ok.
    let (granted_control, tokens) = StandInControl::start(
        &control_key_for(&key),
        false,
        &[("Claude Code", GrantScope::Full)],
        Box::new(|req| {
            let mut o = Object::new();
            o.insert("ok", true);
            o.insert("method", req.method.as_str());
            o.insert("client", req.client.as_str());
            o.insert("granted", req.granted);
            ControlAnswer::Ok(Value::Object(o))
        }),
    );
    let token = &tokens[0];
    let r = sandbox.cli(&["app", "state"]);
    assert_eq!(
        (r.code, r.error_code()),
        (5, "remote_control_off".to_owned())
    );
    let r = sandbox.cli(&["app", "open", "today"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("via"), "message");

    let r = sandbox.spawn(
        &["app", "set", "density", "compact"],
        b"",
        &[
            ("BRULION_APP_TOKEN", token.as_str()),
            ("BRULION_APP_CLIENT", "inna nazwa"),
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let reqs = granted_control.requests();
    let last = reqs.last().expect("set request");
    assert_eq!(last.method, "set");
    assert_eq!(last.client, "Claude Code");
    assert!(last.granted);

    let bad_token = "0".repeat(64);
    let r = sandbox.spawn(
        &["app", "state"],
        b"",
        &[("BRULION_APP_TOKEN", bad_token.as_str())],
    );
    assert_eq!((r.code, r.error_code()), (5, "unauthorized".to_owned()));
}

#[cfg(unix)]
#[test]
fn app_through_a_tunnel() {
    let mut sandbox = Sandbox::new("app-tunnel");
    let dir = sandbox.vault(&[("Dom.md", "- a\n")]);
    let dir_str = dir.to_string_lossy().into_owned();

    let desktop_key = instance::key_for(
        &sandbox.app_data_dir().to_string_lossy(),
        &sandbox.runtime_dir().to_string_lossy(),
    );
    let desktop = StandInApp::start(&desktop_key);
    let (desktop_ctrl, _) = StandInControl::start(
        &control_key_for(&desktop_key),
        true,
        &[],
        Box::new(|_| ControlAnswer::Ok(Value::Object(Object::new()))),
    );

    let tunnel_key = sandbox
        .runtime_dir()
        .join("brulion-acp-test")
        .to_string_lossy()
        .into_owned();
    let (tunnel, tokens) = StandInControl::start(
        &tunnel_key,
        false,
        &[("Claude Code", GrantScope::Full)],
        Box::new(|req| {
            if req.method == "hello" {
                let mut o = Object::new();
                o.insert("granted", true);
                o.insert("device", "Pixel 9");
                return ControlAnswer::Ok(Value::Object(o));
            }
            if req.method == "state" {
                let mut v = Object::new();
                v.insert("path", "/data/Notatki");
                let mut o = Object::new();
                o.insert("ready", true);
                o.insert("vault", v);
                return ControlAnswer::Ok(Value::Object(o));
            }
            let mut o = Object::new();
            o.insert("method", req.method.as_str());
            o.insert("params", req.params.clone());
            ControlAnswer::Ok(Value::Object(o))
        }),
    );
    let token = tokens[0].clone();
    let env: &[(&str, &str)] = &[
        ("BRULION_APP_SOCKET", &tunnel_key),
        ("BRULION_APP_TOKEN", &token),
        ("BRULION_APP_CLIENT", "Claude Code"),
        ("BRULION_APP_DEVICE", "Pixel 9"),
    ];

    let r = sandbox.spawn(&["app", "state"], b"", env);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.result("vault").get("path").to_qstring(), "/data/Notatki");

    let r = sandbox.spawn(&["app", "today"], b"", env);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(tunnel.requests().last().expect("req").method, "open");

    let before = tunnel.requests().len();
    let r = sandbox.spawn(&["--vault", &dir_str, "app", "open", "Dom"], b"", env);
    assert_eq!(r.code, 0, "{}", r.describe());
    let methods: Vec<String> = tunnel.requests()[before..]
        .iter()
        .map(|req| req.method.clone())
        .collect();
    assert_eq!(methods, vec!["hello", "open"]);

    // Capture without text refused on another device.
    let r = sandbox.spawn(&["app", "capture"], b"", env);
    assert_eq!(r.code, 2, "{}", r.describe());
    assert!(r.error_message().contains("Pixel 9"));
    assert_eq!(
        sandbox
            .spawn(&["app", "capture", "Kupić mleko jutro o 9"], b"", env)
            .code,
        0
    );

    // request-secret forces delivery="value" through a tunnel and refuses --delivery file.
    let r = sandbox.spawn(
        &["app", "chat", "request-secret", "Token GitHuba"],
        b"",
        env,
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        tunnel
            .requests()
            .last()
            .expect("req")
            .params
            .value("delivery")
            .to_qstring(),
        "value"
    );
    let r = sandbox.spawn(
        &["app", "chat", "request-secret", "PIN", "--delivery", "file"],
        b"",
        env,
    );
    assert_eq!((r.code, r.error_code()), (2, "no_file_here".to_owned()));
    assert!(r.error_message().contains("Pixel 9"));

    // MCP initialize instructions name the tunnelled device.
    let init_line = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-06-18\",\"capabilities\":{},\"clientInfo\":{\"name\":\"test\",\"version\":\"1\"}}}\n";
    let r = sandbox.spawn(
        &["--vault", &dir_str, "mcp", "--app-control"],
        init_line.as_bytes(),
        env,
    );
    let instructions = r.result("instructions").to_qstring();
    assert!(
        instructions.contains("device \"Pixel 9\""),
        "{instructions}"
    );
    assert!(instructions.contains("acp serve"), "{instructions}");
    assert!(
        !instructions.contains("running on this desktop"),
        "{instructions}"
    );

    // Nothing touched the desktop app.
    assert!(desktop.messages().is_empty());
    assert!(desktop_ctrl.requests().is_empty());

    // Tunnel stopped -> exit 5 app_not_reached reason no_tunnel.
    drop(tunnel);
    let r = sandbox.spawn(&["app", "state"], b"", env);
    assert_eq!((r.code, r.error_code()), (5, "app_not_reached".to_owned()));
    assert_eq!(r.error_detail("reason").to_qstring(), "no_tunnel");
    assert!(r.error_message().contains("Pixel 9"));
    assert!(desktop_ctrl.requests().is_empty());
}

#[cfg(unix)]
#[test]
fn app_chat_commands_and_chat_grant() {
    let sandbox = Sandbox::new("app-chat");
    let key = instance::key_for(
        &sandbox.app_data_dir().to_string_lossy(),
        &sandbox.runtime_dir().to_string_lossy(),
    );
    let _app = StandInApp::start(&key);
    let (control, tokens) = StandInControl::start(
        &control_key_for(&key),
        true,
        &[("Agent", GrantScope::Chat)],
        Box::new(|req| {
            let path = req.params.value("path").to_qstring();
            match req.method.as_str() {
                "chatStart" => {
                    let mut o = Object::new();
                    o.insert("path", "AI/2026-11-22 Zapytaj Codexa.md");
                    o.insert("state", "running");
                    ControlAnswer::Ok(Value::Object(o))
                }
                "chatWait" if path.contains("błąd") => {
                    let mut o = Object::new();
                    o.insert("path", path);
                    o.insert("state", "failed");
                    o.insert("failure", "Agent padł");
                    ControlAnswer::Ok(Value::Object(o))
                }
                "chatWait" if path.contains("pytanie") => {
                    let mut q = Object::new();
                    q.insert("text", "Kodeks asks: Write Zgoda.md");
                    q.insert("options", vec![Value::from("Allow"), Value::from("Reject")]);
                    let mut o = Object::new();
                    o.insert("path", path);
                    o.insert("state", "asking");
                    o.insert("question", q);
                    ControlAnswer::Ok(Value::Object(o))
                }
                "chatWait" if path.contains("długo") => {
                    let mut d = Object::new();
                    d.insert("path", path);
                    d.insert("state", "running");
                    ControlAnswer::Fail("timeout".to_owned(), "Its turn still runs".to_owned(), d)
                }
                "chatWait" => {
                    let mut ans = Object::new();
                    ans.insert("position", 1);
                    ans.insert("text", "Plan jest dobry.");
                    let mut o = Object::new();
                    o.insert("path", path);
                    o.insert("state", "idle");
                    o.insert("answer", ans);
                    ControlAnswer::Ok(Value::Object(o))
                }
                "chatResume" if path.contains("pusta") => ControlAnswer::Fail(
                    "not_held".to_owned(),
                    "Nothing held".to_owned(),
                    Object::new(),
                ),
                "chatOption" if req.params.value("value").to_qstring() == "gpt" => {
                    let mut d = Object::new();
                    d.insert("values", vec![Value::from("opus")]);
                    ControlAnswer::Fail("bad_option".to_owned(), "gpt is no value".to_owned(), d)
                }
                "chatSend" if path.contains("zajęta") => {
                    let mut d = Object::new();
                    d.insert("state", "running");
                    ControlAnswer::Fail("busy".to_owned(), "Its turn runs".to_owned(), d)
                }
                "chatRequestSecret"
                    if req.params.value("label").to_qstring().contains("odmowa") =>
                {
                    let mut d = Object::new();
                    d.insert("reason", "cancelled");
                    ControlAnswer::Fail(
                        "refused".to_owned(),
                        "The user did not give it".to_owned(),
                        d,
                    )
                }
                _ => {
                    let mut o = Object::new();
                    o.insert("method", req.method.as_str());
                    o.insert("params", req.params.clone());
                    o.insert("granted", req.granted);
                    o.insert("chatOnly", req.chat_only);
                    ControlAnswer::Ok(Value::Object(o))
                }
            }
        }),
    );

    // Start + --wait on one connection.
    let r = sandbox.cli(&[
        "app",
        "chat",
        "start",
        "Druga",
        "opinia,",
        "proszę",
        "--partner",
        "acp:codex",
        "--page",
        "Dom",
        "--wait",
        "--timeout",
        "5000",
    ]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("state"), "idle");
    assert_eq!(
        r.result("answer").get("text").to_qstring(),
        "Plan jest dobry."
    );
    let reqs = control.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].method, "chatStart");
    assert_eq!(reqs[1].method, "chatWait");

    // Wait outcomes -> exit codes 1, 5, 3, and send busy -> 4.
    let r = sandbox.cli(&["app", "chat", "wait", "AI/błąd"]);
    assert_eq!((r.code, r.error_code()), (1, "turn_failed".to_owned()));
    let r = sandbox.cli(&["app", "chat", "wait", "pytanie"]);
    assert_eq!((r.code, r.error_code()), (5, "waiting_for_user".to_owned()));
    let r = sandbox.cli(&["app", "chat", "wait", "długo", "--timeout", "100"]);
    assert_eq!((r.code, r.error_code()), (3, "timeout".to_owned()));
    let r = sandbox.cli(&["app", "chat", "send", "zajęta", "I", "jeszcze"]);
    assert_eq!((r.code, r.error_code()), (4, "busy".to_owned()));
    assert_eq!(sandbox.cli(&["app", "chat", "resume", "pusta"]).code, 4);
    assert_eq!(
        sandbox
            .cli(&["app", "chat", "option", "AI/Plan", "model", "gpt"])
            .code,
        2
    );
    assert_eq!(
        sandbox
            .cli(&["app", "chat", "request-secret", "odmowa"])
            .code,
        7
    );

    // Pictures sent as base64; missing file refused locally (exit 2).
    let photo = sandbox.root.join("zdjęcie łąki.png");
    write_bytes(&photo, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
    let photo_str = photo.to_string_lossy().into_owned();
    let r = sandbox.cli(&[
        "app",
        "chat",
        "send",
        "AI/Plan",
        "Co",
        "tu",
        "jest?",
        "--pictures",
        &photo_str,
    ]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let pics = control
        .requests()
        .last()
        .expect("send")
        .params
        .value("pictures")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(pics.len(), 1);
    assert_eq!(pics[0].get("name").to_qstring(), "zdjęcie łąki.png");
    assert_eq!(
        sandbox
            .cli(&[
                "app",
                "chat",
                "send",
                "AI/Plan",
                "x",
                "--pictures",
                "/nie/ma.png"
            ])
            .error_code(),
        "bad_pictures"
    );
    // A file that is only called a picture is refused here too: the app hears nothing of it.
    let drawing = sandbox.root.join("rysunek.png");
    write_bytes(
        &drawing,
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>",
    );
    let asked = control.requests().len();
    let r = sandbox.cli(&[
        "app",
        "chat",
        "send",
        "AI/Plan",
        "x",
        "--pictures",
        &drawing.to_string_lossy(),
    ]);
    assert_eq!((r.code, r.error_code()), (2, "bad_pictures".to_owned()));
    assert_eq!(control.requests().len(), asked);

    // Chat schedules & notify & chat-only grant.
    let chat_token = &tokens[0];
    let r = sandbox.spawn(
        &[
            "app",
            "chat",
            "schedule",
            "add",
            "Raport",
            "--when",
            "every day 08:00",
            "--continue",
        ],
        b"",
        &[("BRULION_APP_CHAT_TOKEN", chat_token.as_str())],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.flag("granted"));
    assert!(r.flag("chatOnly"));
    assert_eq!(r.result("params").get("prompt").to_qstring(), "Raport");
    assert_eq!(
        r.result("params").get("destination").to_qstring(),
        "continue"
    );
    assert_eq!(sandbox.cli(&["app", "chat", "notify", "Gotowe!"]).code, 0);
    assert_eq!(sandbox.cli(&["app", "chat", "partners"]).code, 0);
    assert_eq!(sandbox.cli(&["app", "chat", "list"]).code, 0);
    assert_eq!(
        sandbox
            .cli(&["app", "chat", "read", "AI/Plan", "--limit", "5"])
            .code,
        0
    );
    assert_eq!(sandbox.cli(&["app", "chat", "stop", "AI/Plan"]).code, 0);
    assert_eq!(
        sandbox
            .cli(&["app", "chat", "live", "--since", "42", "--timeout", "10"])
            .code,
        0
    );
}

// ---- Property tests -----------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn prop_ini_settings_roundtrip_language_and_vault(
        lang in prop_oneof![Just("en"), Just("pl"), Just("de")],
        folder in "[A-Za-z][A-Za-z0-9]{2,10}",
    ) {
        use brulion_cli::context::Settings;

        let sandbox = Sandbox::new(&format!("prop-ini-{folder}"));
        let dir = sandbox.root.join(&folder);
        std::fs::create_dir_all(&dir).expect("vault dir");
        let dir_str = dir.to_string_lossy().replace('\\', "/");
        let mut ini = sandbox.ini_settings(None);
        prop_assert!(ini.set_variant("ui/language", SettingsValue::String(lang.to_owned())));
        prop_assert!(ini.set_variant("vaults/current", SettingsValue::String(dir_str.clone())));
        let r = sandbox.cli(&["info"]);
        prop_assert_eq!(r.code, 0);
        prop_assert_eq!(r.text("language"), lang);
        prop_assert_eq!(r.json.value("vault").to_qstring(), dir_str);
    }

    #[test]
    fn prop_calendar_add_events_are_pending_and_state_untouched(
        title in "[A-Za-z][A-Za-z0-9 ]{2,14}",
        day in 15u8..28u8,
    ) {
        let mut sandbox = Sandbox::new("prop-cal");
        let (dir, state_dir) = sandbox.calendar_notebook("");
        let state_file = state_dir.join("calendars/c-1.state.json");
        let before = std::fs::read(&state_file).expect("state before");
        let date = format!("2026-10-{day:02}");
        let start = format!("{date} 15:00");
        let r = sandbox.run(&dir, &["calendar", "add", &title, "--start", &start]);
        prop_assert_eq!(r.code, 0);
        prop_assert!(r.flag("queued"));
        prop_assert_eq!(std::fs::read(&state_file).expect("state after"), before);
        let events = sandbox
            .run(&dir, &["calendar", "events", "--from", &date, "--to", &date])
            .array("events");
        let expected_title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let found = events.iter().any(|e| {
            e.get("title").to_qstring() == expected_title && e.get("pending").to_bool()
        });
        prop_assert!(found);
    }
}
