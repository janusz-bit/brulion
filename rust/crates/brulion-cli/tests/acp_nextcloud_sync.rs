//! `acp serve --nextcloud …` really syncs the notebook with Nextcloud: the real command, its real
//! sync runner and HTTP transport against a fake Nextcloud WebDAV server on the loopback
//! interface (a thread answering with `brulion-sync`'s folder WebDAV answers over a temporary
//! folder), with `GET /acp/v1/info` read the way a paired phone reads it.

use std::fs;
use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use brulion_acp::Scopes;
use brulion_cli::{Context, Streams, run};
use brulion_cli_serve::acp::host::{HostStateStore, PairedDevice, secret_hash};
use brulion_qtjson::{Object, Value, parse};
use brulion_sync::folderstorage::LocalFolderStorage;
use brulion_sync::foldertransport::answer;
use brulion_sync::http::TransportRequest;
use brulion_sync::{basic_auth, decode_segment};

const USER: &str = "jan";
const PASSWORD: &str = "app-pass-Zażółć-7Qx!";
const DEVICE_TOKEN: &str = "tok-sync-123";
const BASE_PATH: &str = "/remote.php/dav/files/jan/Notatki";
const LOCAL_NOTE: &str = "Zażółć gęślą jaźń.md";
const REMOTE_NOTE: &str = "Z chmury łódź.md";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-cli-acp-nextcloud-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn join(&self, rel: &str) -> PathBuf {
        self.path.join(rel)
    }

    fn join_str(&self, rel: &str) -> String {
        self.join(rel).to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// One request the fake Nextcloud received.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    authorization: String,
}

/// What the fake Nextcloud answers.
#[derive(Debug, Clone, Copy)]
enum Mode {
    /// WebDAV over the folder.
    Dav,
    /// Every request answered with this status.
    Status(u16),
}

struct FakeNextcloud {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl FakeNextcloud {
    fn start(folder: &Path, mode: Mode) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake Nextcloud");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("addr").port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let root = folder.to_string_lossy().into_owned();
        let (seen_in, stop_in) = (Arc::clone(&seen), Arc::clone(&stop));
        let handle = thread::spawn(move || {
            let storage = LocalFolderStorage::new(&root);
            while !stop_in.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        serve_connection(stream, port, &storage, mode, &seen_in);
                    }
                    Err(_) => thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        Self {
            port,
            seen,
            stop,
            handle: Some(handle),
        }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().expect("lock seen").clone()
    }
}

impl Drop for FakeNextcloud {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Answers the requests of one connection (keep-alive) until the client closes it.
fn serve_connection(
    stream: TcpStream,
    port: u16,
    storage: &LocalFolderStorage,
    mode: Mode,
    seen: &Mutex<Vec<Seen>>,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut writer = stream.try_clone().expect("clone stream");
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap_or_default().to_owned();
        let target = parts.next().unwrap_or_default().to_owned();
        let mut headers: Vec<(String, String)> = Vec::new();
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h).unwrap_or(0) == 0 {
                return;
            }
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((name, value)) = h.split_once(':') {
                headers.push((name.trim().to_owned(), value.trim().to_owned()));
            }
        }
        let header = |name: &str| {
            headers
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let length: usize = header("content-length").parse().unwrap_or(0);
        let mut body = vec![0u8; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        seen.lock().expect("lock seen").push(Seen {
            method: method.clone(),
            path: target.clone(),
            authorization: header("authorization"),
        });

        let (status, resp_headers, resp_body) = match mode {
            Mode::Status(code) => (code, Vec::new(), b"refused".to_vec()),
            Mode::Dav => {
                let mut request =
                    TransportRequest::new(&method, &format!("http://127.0.0.1:{port}{target}"));
                request.headers = headers.clone();
                request.body = body;
                let r = answer(storage, BASE_PATH, &mut request);
                let headers: Vec<(String, String)> = r.headers.into_iter().collect();
                (u16::try_from(r.status).unwrap_or(500), headers, r.body)
            }
        };
        let mut out = format!(
            "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n",
            resp_body.len()
        );
        for (name, value) in resp_headers {
            if !name.eq_ignore_ascii_case("content-length") {
                out.push_str(&format!("{name}: {value}\r\n"));
            }
        }
        out.push_str("\r\n");
        let mut bytes = out.into_bytes();
        if method != "HEAD" {
            bytes.extend_from_slice(&resp_body);
        }
        if writer.write_all(&bytes).is_err() {
            return;
        }
    }
}

fn http_get_loopback(port: u16, path: &str) -> String {
    let addr = format!("127.0.0.1:{port}");
    let mut stream = TcpStream::connect(&addr).expect("connect loopback server");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set read timeout");
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {DEVICE_TOKEN}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).expect("write HTTP GET");
    let mut resp = Vec::new();
    let _ = stream.read_to_end(&mut resp);
    String::from_utf8_lossy(&resp).into_owned()
}

fn info_sync(port: u16) -> Object {
    let raw = http_get_loopback(port, "/acp/v1/info");
    let body = raw
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .unwrap_or_default();
    match parse(body.as_bytes()) {
        Ok(Value::Object(o)) => o.value("sync").to_object(),
        _ => Object::new(),
    }
}

struct Served {
    code: i32,
    stdout: String,
    stderr: String,
    /// The last `info.sync` read while serving.
    sync: Object,
}

/// Runs `acp serve --nextcloud <server> …` until `GET info` says a sync run finished (or 30 s).
fn serve_until_synced(tmp: &TempDir, server: &str) -> Served {
    let vault = tmp.join_str("Notatki");
    let state_dir = tmp.join_str("state");
    let state_file = tmp.join_str("state/acp-remote.json");
    let password_file = tmp.join("nextcloud-password");
    fs::write(&password_file, format!("{PASSWORD}\n")).expect("write password file");

    let mut store = HostStateStore::with_std_fs(state_file.as_str());
    store
        .update(|s| {
            s.devices.push(PairedDevice {
                id: "dev_sync".to_owned(),
                name: "Telefon".to_owned(),
                token_hash: secret_hash(DEVICE_TOKEN),
                created_ms: Some(1_791_970_000_000),
                last_used_ms: Some(1_791_970_000_000),
                scopes: Scopes::ALL,
            });
            true
        })
        .expect("seed paired device");

    let stop = Arc::new(AtomicBool::new(false));
    let last_sync: Arc<Mutex<Object>> = Arc::new(Mutex::new(Object::new()));
    let client: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
    let (stop_in, last_in, client_in) = (
        Arc::clone(&stop),
        Arc::clone(&last_sync),
        Arc::clone(&client),
    );
    let ctx = Context::new()
        .with_environment(Box::new(|_| None))
        .with_stop_signal(stop)
        .with_on_listening(Box::new(move |port| {
            let (stop_flag, last) = (Arc::clone(&stop_in), Arc::clone(&last_in));
            let handle = thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(30);
                while Instant::now() < deadline {
                    let sync = info_sync(port);
                    let done = !sync.value("running").to_bool() && sync.contains_key("last");
                    *last.lock().expect("lock sync") = sync;
                    if done {
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                stop_flag.store(true, Ordering::Relaxed);
            });
            *client_in.lock().expect("lock client") = Some(handle);
        }));

    let argv: Vec<String> = [
        "brulion-cli",
        "acp",
        "serve",
        "--vault",
        &vault,
        "--state-dir",
        &state_dir,
        "--state-file",
        &state_file,
        "--agent",
        "claude",
        "--port",
        "0",
        "--nextcloud",
        server,
        "--nextcloud-user",
        USER,
        "--nextcloud-folder",
        "Notatki",
        "--nextcloud-password-file",
        &password_file.to_string_lossy(),
        "--device-name",
        "serwer",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    let mut input = Cursor::new(Vec::new());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = {
        let mut streams = Streams {
            stdin: &mut input,
            stdout: &mut out,
            stderr: &mut err,
            stdout_is_terminal: false,
            stderr_is_terminal: false,
        };
        run(&argv, ctx, &mut streams)
    };
    if let Some(handle) = client.lock().expect("lock client").take() {
        handle.join().expect("join info client");
    }
    let sync = last_sync.lock().expect("lock sync").clone();
    Served {
        code,
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr: String::from_utf8_lossy(&err).into_owned(),
        sync,
    }
}

fn decoded(path: &str) -> String {
    path.split('/')
        .map(decode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

#[test]
fn acp_serve_nextcloud_uploads_downloads_and_reports_the_run() {
    let tmp = TempDir::new("ok");
    let vault = tmp.join("Notatki");
    fs::create_dir_all(&vault).expect("mkdir vault");
    fs::write(
        vault.join(LOCAL_NOTE),
        "# Zażółć\n\nTreść z serwera agentów.\n",
    )
    .expect("local note");
    let remote = tmp.join("nextcloud");
    fs::create_dir_all(&remote).expect("mkdir remote");
    fs::write(remote.join(REMOTE_NOTE), "# Łódź\n\nNotatka z telefonu.\n").expect("remote note");

    let nextcloud = FakeNextcloud::start(&remote, Mode::Dav);
    let served = serve_until_synced(&tmp, &nextcloud.url());
    let seen = nextcloud.seen();

    assert_eq!(
        served.code, 0,
        "stdout={} stderr={}",
        served.stdout, served.stderr
    );
    assert!(
        !seen.is_empty(),
        "no request reached Nextcloud; stderr={}",
        served.stderr
    );
    let expected_auth = basic_auth(USER, PASSWORD);
    for s in &seen {
        assert_eq!(s.authorization, expected_auth, "{s:?}");
        assert!(s.path.starts_with(BASE_PATH), "{s:?}");
    }
    let uploaded = seen
        .iter()
        .any(|s| s.method == "PUT" && decoded(&s.path) == format!("{BASE_PATH}/{LOCAL_NOTE}"));
    assert!(uploaded, "no PUT of the Polish note: {seen:?}");
    assert_eq!(
        fs::read_to_string(remote.join(LOCAL_NOTE)).expect("uploaded note on Nextcloud"),
        "# Zażółć\n\nTreść z serwera agentów.\n"
    );
    assert_eq!(
        fs::read_to_string(vault.join(REMOTE_NOTE)).expect("downloaded note in the notebook"),
        "# Łódź\n\nNotatka z telefonu.\n"
    );

    let sync = &served.sync;
    assert!(sync.value("enabled").to_bool(), "{sync:?}");
    assert!(
        !sync.value("running").to_bool(),
        "sync never finished: {sync:?}"
    );
    assert!(
        sync.value("ok").to_bool(),
        "{sync:?} stderr={}",
        served.stderr
    );
    assert!(!sync.value("last").to_qstring().is_empty(), "{sync:?}");
    assert!(sync.value("uploaded").to_int() >= 1, "{sync:?}");
    assert!(sync.value("downloaded").to_int() >= 1, "{sync:?}");
    assert!(!sync.contains_key("error"), "{sync:?}");
    assert!(!served.stderr.contains(PASSWORD), "{}", served.stderr);
    assert!(!served.stdout.contains(PASSWORD), "{}", served.stdout);
}

#[test]
fn acp_serve_nextcloud_reports_a_refused_password_without_leaking_it() {
    for status in [401u16, 500] {
        let tmp = TempDir::new(&format!("refused-{status}"));
        let vault = tmp.join("Notatki");
        fs::create_dir_all(&vault).expect("mkdir vault");
        fs::write(vault.join(LOCAL_NOTE), "# Zażółć\n").expect("local note");
        let remote = tmp.join("nextcloud");
        fs::create_dir_all(&remote).expect("mkdir remote");

        let nextcloud = FakeNextcloud::start(&remote, Mode::Status(status));
        let served = serve_until_synced(&tmp, &nextcloud.url());
        let seen = nextcloud.seen();

        assert_eq!(
            served.code, 0,
            "stdout={} stderr={}",
            served.stdout, served.stderr
        );
        assert!(!seen.is_empty(), "no request reached Nextcloud ({status})");
        assert_eq!(seen[0].authorization, basic_auth(USER, PASSWORD));
        let sync = &served.sync;
        assert!(
            !sync.value("running").to_bool(),
            "sync never finished ({status}): {sync:?}"
        );
        assert!(sync.contains_key("last"), "{sync:?}");
        assert!(!sync.value("ok").to_bool(), "{status}: {sync:?}");
        let error = sync.value("error").to_qstring();
        assert!(!error.is_empty(), "{status}: {sync:?}");
        assert!(
            served.stderr.contains("sync:") && served.stderr.contains("failed"),
            "{status}: the failure is not logged: {}",
            served.stderr
        );
        assert!(
            served.stderr.contains(&error),
            "{status}: code not logged: {}",
            served.stderr
        );
        assert!(!served.stderr.contains(PASSWORD), "{}", served.stderr);
        assert!(!served.stdout.contains(PASSWORD), "{}", served.stdout);
        assert!(!fs::exists(remote.join(LOCAL_NOTE)).unwrap_or(true));
    }
}
