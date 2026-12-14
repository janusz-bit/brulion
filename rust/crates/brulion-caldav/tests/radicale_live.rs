//! Live CalDAV integration tests against a real Radicale server and real `brulion-cli-rs` binary.
//!
//! Driven by `scripts/caldav-radicale-test.sh`, which launches an isolated ephemeral Radicale on
//! `127.0.0.1` and passes `BRULION_RADICALE_URL`, `BRULION_RADICALE_USER`,
//! `BRULION_RADICALE_PASSWORD`, and `BRULION_CLI_BIN`. Marked `#[ignore]` so regular
//! `cargo test --workspace` compiles them without requiring a running Radicale daemon.

#![forbid(unsafe_code)]

mod common;

use std::cell::RefCell;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use brulion_caldav::calendarsync::{CalendarRunReport, CalendarSync};
use brulion_caldav::client::{CalDavClient, ChangeSet, Discovery, RemoteResource, WriteResult};
use brulion_caldav::eventchange::{event_fields, events_of, pending_intents};
use brulion_caldav::files::CalendarFiles;
use brulion_caldav::store::{Account, CalendarEntry, CalendarSettings, CalendarStore};
use brulion_index::VaultIndex;
use brulion_notebook::dialect_config;
use brulion_qtjson::{Object, Value, parse};
use brulion_qurl::Url;
use brulion_sync::errors::WebDavError;
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::Callback;
use brulion_vault::fs::{CreateError, FsWriter, Kind, Meta, Replaced, Target, VaultFs};
use brulion_vault::{Vault, VaultClock};
use common::Loop;
use jiff::Timestamp;
use jiff::civil::{date, time};
use jiff::tz::TimeZone;
use regex::Regex;

const HTTP_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_HEADER_BYTES: usize = 64 * 1024;
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

// ---- Ephemeral temp directory -------------------------------------------------------------------

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("brulion-{prefix}-{}-{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create ephemeral test directory");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

// ---- Safe loopback HTTP/1.1 HttpTransport over std::net::TcpStream ------------------------------

#[derive(Clone)]
struct TcpHttpTransport {
    loop_: Loop,
}

impl TcpHttpTransport {
    fn new(loop_: Loop) -> Rc<Self> {
        Rc::new(Self { loop_ })
    }
}

fn is_loopback_host(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1" | "[::1]"
    )
}

fn request_target(url: &Url) -> String {
    let encoded = url.to_encoded();
    let after = encoded.find("://").map_or(0, |i| i + 3);
    match encoded[after..].find('/') {
        Some(slash) => encoded[after + slash..].to_owned(),
        None => "/".to_owned(),
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn decode_chunked(raw: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    loop {
        let rest = raw.get(pos..).ok_or_else(|| "truncated chunk".to_owned())?;
        let crlf = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| "missing chunk size CRLF".to_owned())?;
        let line = std::str::from_utf8(&rest[..crlf])
            .map_err(|e| format!("invalid chunk size utf-8: {e}"))?;
        let hex = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex, 16)
            .map_err(|e| format!("invalid chunk size {hex:?}: {e}"))?;
        pos += crlf + 2;
        if size == 0 {
            break;
        }
        if out.len().saturating_add(size) > limit {
            return Err("chunked body exceeds limit".to_owned());
        }
        let end = pos
            .checked_add(size)
            .ok_or_else(|| "chunk size overflow".to_owned())?;
        let chunk = raw
            .get(pos..end)
            .ok_or_else(|| "truncated chunk payload".to_owned())?;
        out.extend_from_slice(chunk);
        pos = end;
        if raw.get(pos..pos + 2) != Some(b"\r\n") {
            return Err("missing chunk trailing CRLF".to_owned());
        }
        pos += 2;
    }
    Ok(out)
}

fn execute_http(request: &TransportRequest) -> TransportResponse {
    let parsed = Url::new(&request.url);
    if !parsed.scheme().eq_ignore_ascii_case("http") {
        return TransportResponse {
            network_error: format!("unsupported scheme for loopback test: {}", parsed.scheme()),
            ..TransportResponse::default()
        };
    }
    let host = parsed.host();
    if !is_loopback_host(&host) {
        return TransportResponse {
            network_error: format!("refusing non-loopback host in test transport: {host}"),
            ..TransportResponse::default()
        };
    }
    let port: u16 = if parsed.port() > 0 {
        u16::try_from(parsed.port()).unwrap_or(80)
    } else {
        80
    };
    let timeout = if request.timeout_ms > 0 {
        Duration::from_millis(u64::try_from(request.timeout_ms).unwrap_or(15_000)).min(HTTP_TIMEOUT)
    } else {
        HTTP_TIMEOUT
    };
    let Ok(mut addrs) = (host.as_str(), port).to_socket_addrs() else {
        return TransportResponse {
            network_error: format!("could not resolve {host}:{port}"),
            ..TransportResponse::default()
        };
    };
    let Some(addr) = addrs.next() else {
        return TransportResponse {
            network_error: format!("no address for {host}:{port}"),
            ..TransportResponse::default()
        };
    };
    let mut stream = match TcpStream::connect_timeout(&addr, timeout) {
        Ok(s) => s,
        Err(e) => {
            return TransportResponse {
                timed_out: e.kind() == std::io::ErrorKind::TimedOut,
                network_error: e.to_string(),
                ..TransportResponse::default()
            };
        }
    };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let target = request_target(&parsed);
    let host_header = if port == 80 {
        host.clone()
    } else {
        format!("{host}:{port}")
    };
    let mut head = format!(
        "{} {target} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\nContent-Length: {}\r\n",
        request.method,
        request.body.len()
    );
    for (name, value) in &request.headers {
        if name.eq_ignore_ascii_case("host")
            || name.eq_ignore_ascii_case("connection")
            || name.eq_ignore_ascii_case("content-length")
        {
            continue;
        }
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    if let Err(e) = stream.write_all(head.as_bytes()) {
        return TransportResponse {
            network_error: e.to_string(),
            ..TransportResponse::default()
        };
    }
    if !request.body.is_empty()
        && let Err(e) = stream.write_all(&request.body)
    {
        return TransportResponse {
            network_error: e.to_string(),
            ..TransportResponse::default()
        };
    }

    let limit = usize::try_from(request.body_limit()).unwrap_or(64 * 1024 * 1024);
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    let mut header_end = None;
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if header_end.is_none() {
                    if let Some(pos) = find_header_end(&raw) {
                        header_end = Some(pos);
                    } else if raw.len() > MAX_HEADER_BYTES {
                        return TransportResponse {
                            network_error: "HTTP response headers too large".to_owned(),
                            ..TransportResponse::default()
                        };
                    }
                }
                if let Some(hend) = header_end
                    && raw.len().saturating_sub(hend + 4) > limit.saturating_add(1024 * 1024)
                {
                    return TransportResponse::oversized(
                        &request.method,
                        &request.url,
                        request.max_body_bytes,
                    );
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return TransportResponse {
                    timed_out: true,
                    network_error: e.to_string(),
                    ..TransportResponse::default()
                };
            }
            Err(e) => {
                return TransportResponse {
                    network_error: e.to_string(),
                    ..TransportResponse::default()
                };
            }
        }
    }

    let Some(hend) = header_end else {
        return TransportResponse {
            network_error: "incomplete HTTP response headers".to_owned(),
            ..TransportResponse::default()
        };
    };
    let head_text = String::from_utf8_lossy(&raw[..hend]);
    let mut lines = head_text.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status: i32 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if status == 0 {
        return TransportResponse {
            network_error: format!("malformed HTTP status line: {status_line:?}"),
            ..TransportResponse::default()
        };
    }

    let mut resp = TransportResponse {
        status,
        protocol: "http/1.1".to_owned(),
        ..TransportResponse::default()
    };
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let key = name.trim().to_ascii_lowercase();
            let val = value.trim().to_owned();
            resp.headers
                .entry(key)
                .and_modify(|existing| {
                    existing.push_str(", ");
                    existing.push_str(&val);
                })
                .or_insert(val);
        }
    }

    let body_bytes = &raw[hend + 4..];
    if request.method.eq_ignore_ascii_case("HEAD") || matches!(status, 204 | 304) {
        return resp;
    }
    let chunked = resp
        .header("transfer-encoding")
        .to_ascii_lowercase()
        .contains("chunked");
    if chunked {
        match decode_chunked(body_bytes, limit) {
            Ok(decoded) => resp.body = decoded,
            Err(e) => {
                return TransportResponse {
                    network_error: e,
                    ..TransportResponse::default()
                };
            }
        }
    } else if let Ok(len) = resp.header("content-length").trim().parse::<usize>() {
        if len > limit {
            return TransportResponse::oversized(
                &request.method,
                &request.url,
                request.max_body_bytes,
            );
        }
        resp.body = body_bytes[..body_bytes.len().min(len)].to_vec();
    } else {
        if body_bytes.len() > limit {
            return TransportResponse::oversized(
                &request.method,
                &request.url,
                request.max_body_bytes,
            );
        }
        resp.body = body_bytes.to_vec();
    }
    resp
}

impl HttpTransport for TcpHttpTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let response = execute_http(&request);
        self.loop_.post(move || done(response));
    }
}

// ---- On-disk CalendarFiles and VaultFs (compiles with default features, no Cargo.toml edit) -----

#[derive(Debug, Default)]
struct DiskCalendarFiles;

impl CalendarFiles for DiskCalendarFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        fs::read(path).ok()
    }

    fn size(&self, path: &str) -> Option<u64> {
        fs::metadata(path).ok().map(|m| m.len())
    }

    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }

    fn make_private_folder(&self, folder: &str) -> bool {
        fs::create_dir_all(folder).is_ok()
    }

    fn write_private(&self, path: &str, data: &[u8]) -> bool {
        if let Some(parent) = Path::new(path).parent()
            && fs::create_dir_all(parent).is_err()
        {
            return false;
        }
        let tmp = format!("{path}.tmp-{}", std::process::id());
        if fs::write(&tmp, data).is_err() {
            return false;
        }
        if fs::rename(&tmp, path).is_err() {
            let _ = fs::remove_file(&tmp);
            return false;
        }
        true
    }

    fn remove(&self, path: &str) {
        let _ = fs::remove_file(path);
    }

    fn list_json(&self, folder: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(folder) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".json"))
            .collect();
        names.sort();
        names
    }
}

#[derive(Debug)]
struct DiskVaultFs {
    start: Instant,
}

impl DiskVaultFs {
    fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

struct DiskWriter(File);

impl Write for DiskWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

impl FsWriter for DiskWriter {
    fn sync(&mut self) -> Result<(), String> {
        self.0.sync_data().map_err(|e| e.to_string())
    }
}

fn system_time_ms(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(e) => -(e.duration().as_millis() as i64),
    }
}

fn meta_target(meta: &fs::Metadata, path: &str) -> Target {
    let kind = if meta.is_dir() {
        Kind::Dir
    } else if meta.is_file() {
        Kind::File
    } else {
        Kind::Other
    };
    let readable = if kind == Kind::Dir {
        fs::read_dir(path).is_ok()
    } else {
        true
    };
    let writable = !meta.permissions().readonly();
    let modified = meta.modified().ok();
    Target {
        kind,
        size: meta.len() as i64,
        mtime_ms: modified.map_or(0, system_time_ms),
        fine_mtime: None,
        ctime_ms: None,
        birth_ms: meta.created().ok().map(system_time_ms),
        readable,
        writable,
        executable: true,
    }
}

impl VaultFs for DiskVaultFs {
    fn metadata(&self, path: &str) -> Option<Meta> {
        let own = fs::symlink_metadata(path).ok()?;
        let is_symlink = own.file_type().is_symlink();
        let target = if is_symlink {
            fs::metadata(path).ok().map(|m| meta_target(&m, path))
        } else {
            Some(meta_target(&own, path))
        };
        Some(Meta { is_symlink, target })
    }

    fn canonical_path(&self, path: &str) -> Option<String> {
        let p = fs::canonicalize(path).ok()?;
        Some(p.to_str()?.replace('\\', "/"))
    }

    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if let Some(name) = entry.file_name().to_str() {
                out.push(name.to_owned());
            }
        }
        Ok(out)
    }

    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if meta.is_dir() {
            return Err(format!("{path}: is a directory"));
        }
        if meta.len() > limit {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        (&mut file)
            .take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        Ok((bytes.len() as u64 <= limit).then_some(bytes))
    }

    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        Ok(Box::new(File::open(path).map_err(|e| e.to_string())?))
    }

    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map(|f| Box::new(DiskWriter(f)) as Box<dyn FsWriter>)
            .map_err(|e| CreateError {
                exists: e.kind() == std::io::ErrorKind::AlreadyExists,
                message: e.to_string(),
            })
    }

    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
        File::create(path)
            .map(|f| Box::new(DiskWriter(f)) as Box<dyn FsWriter>)
            .map_err(|e| e.to_string())
    }

    fn sync_file(&self, path: &str) -> Result<(), String> {
        let file = OpenOptions::new()
            .write(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        file.sync_data().map_err(|e| e.to_string())
    }

    fn copy_permissions(&self, from: &str, to: &str) {
        if let Ok(meta) = fs::metadata(from) {
            let _ = fs::set_permissions(to, meta.permissions());
        }
    }

    fn rename(&self, from: &str, to: &str) -> bool {
        if fs::symlink_metadata(to).is_ok() && from.to_lowercase() != to.to_lowercase() {
            return false;
        }
        fs::rename(from, to).is_ok()
    }

    fn replace(&self, from: &str, to: &str) -> Replaced {
        match fs::rename(from, to) {
            Ok(()) => Replaced::Done,
            Err(e) => Replaced::Failed(e.to_string()),
        }
    }

    fn remove_file(&self, path: &str) -> bool {
        fs::remove_file(path).is_ok()
    }

    fn remove_dir(&self, path: &str) -> bool {
        fs::remove_dir(path).is_ok()
    }

    fn remove_dir_all(&self, path: &str) -> bool {
        fs::remove_dir_all(path).is_ok()
    }

    fn create_dir(&self, path: &str) -> bool {
        fs::create_dir(path).is_ok()
    }

    fn create_dir_all(&self, path: &str) -> bool {
        fs::create_dir_all(path).is_ok()
    }

    fn storage_id(&self, _path: &str) -> String {
        String::new()
    }

    fn monotonic_ns(&self) -> u64 {
        self.start.elapsed().as_nanos() as u64
    }

    fn sleep_ms(&self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

struct FixedClock {
    ms: i64,
    zone: TimeZone,
}

impl VaultClock for FixedClock {
    fn now_ms(&self) -> i64 {
        self.ms
    }

    fn time_zone(&self) -> TimeZone {
        self.zone.clone()
    }
}

// ---- Environment, CLI, and CalDAV helpers -------------------------------------------------------

struct RadicaleEnv {
    url: String,
    user: String,
    password: String,
    cli_bin: PathBuf,
}

impl RadicaleEnv {
    fn load() -> Self {
        let url = std::env::var("BRULION_RADICALE_URL")
            .expect("BRULION_RADICALE_URL must be set (run scripts/caldav-radicale-test.sh)");
        let user = std::env::var("BRULION_RADICALE_USER")
            .expect("BRULION_RADICALE_USER must be set (run scripts/caldav-radicale-test.sh)");
        let password = std::env::var("BRULION_RADICALE_PASSWORD")
            .expect("BRULION_RADICALE_PASSWORD must be set (run scripts/caldav-radicale-test.sh)");
        let cli_bin = PathBuf::from(
            std::env::var("BRULION_CLI_BIN")
                .expect("BRULION_CLI_BIN must be set (run scripts/caldav-radicale-test.sh)"),
        );
        assert!(
            cli_bin.is_file(),
            "BRULION_CLI_BIN does not exist: {}",
            cli_bin.display()
        );
        Self {
            url,
            user,
            password,
            cli_bin,
        }
    }
}

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("Europe/Warsaw zone available")
}

fn warsaw_ts(y: i16, m: i8, d: i8, h: i8, min: i8) -> Timestamp {
    date(y, m, d)
        .to_datetime(time(h, min, 0, 0))
        .to_zoned_datetime(warsaw())
        .unwrap()
        .timestamp()
}

struct CliOutput {
    code: i32,
    json: Object,
    stdout: String,
    stderr: String,
}

impl CliOutput {
    fn result(&self, key: &str) -> &Value {
        self.json.value("result").get(key)
    }

    fn assert_ok(&self, context: &str) {
        assert_eq!(
            self.code, 0,
            "{context}: brulion-cli failed (exit {})\nstdout: {}\nstderr: {}",
            self.code, self.stdout, self.stderr
        );
        assert!(
            self.json.value("ok").to_bool(),
            "{context}: JSON envelope ok != true\nstdout: {}\nstderr: {}",
            self.stdout,
            self.stderr
        );
    }
}

fn run_cli(
    cli_bin: &Path,
    sandbox_home: &Path,
    vault: &Path,
    state_dir: &Path,
    args: &[&str],
) -> CliOutput {
    let run_dir = sandbox_home.join("run");
    fs::create_dir_all(&run_dir).expect("create isolated runtime dir");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&run_dir, fs::Permissions::from_mode(0o700));
    }
    let vault_str = vault.to_string_lossy().into_owned();
    let state_str = state_dir.to_string_lossy().into_owned();
    let mut cmd = Command::new(cli_bin);
    cmd.arg("--vault")
        .arg(&vault_str)
        .arg("--state-dir")
        .arg(&state_str)
        .arg("--now")
        .arg("2026-11-20 10:00")
        .args(args)
        .env("HOME", sandbox_home)
        .env("USERPROFILE", sandbox_home)
        .env("XDG_CONFIG_HOME", sandbox_home.join("config"))
        .env("APPDATA", sandbox_home.join("config"))
        .env("XDG_DATA_HOME", sandbox_home.join("data"))
        .env("XDG_STATE_HOME", sandbox_home.join("state"))
        .env("XDG_CACHE_HOME", sandbox_home.join("cache"))
        .env("XDG_RUNTIME_DIR", &run_dir)
        .env("TZ", "Europe/Warsaw")
        .env("LANG", "C.UTF-8")
        .env_remove("BRULION_VAULT")
        .env_remove("BRULION_PROFILE")
        .env_remove("BRULION_APP_TOKEN")
        .env_remove("BRULION_APP_SOCKET")
        .env_remove("LC_ALL")
        .env_remove("LC_MESSAGES")
        .env_remove("LANGUAGE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let output = cmd.output().expect("spawn brulion-cli-rs");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let json = parse(stdout.as_bytes())
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    CliOutput {
        code: output.status.code().unwrap_or(-1),
        json,
        stdout,
        stderr,
    }
}

fn run_discover(loop_: &Loop, client: &CalDavClient) -> Discovery {
    let out = Rc::new(RefCell::new(None));
    let out2 = Rc::clone(&out);
    client.discover(move |d| *out2.borrow_mut() = Some(d));
    loop_.drain();
    out.borrow_mut().take().expect("discovery answered")
}

fn run_changes(loop_: &Loop, client: &CalDavClient, calendar: &Url, token: &str) -> ChangeSet {
    let out = Rc::new(RefCell::new(None));
    let out2 = Rc::clone(&out);
    client.changes(calendar, token, move |c| *out2.borrow_mut() = Some(c));
    loop_.drain();
    out.borrow_mut().take().expect("changes answered")
}

fn run_fetch(
    loop_: &Loop,
    client: &CalDavClient,
    calendar: &Url,
    paths: &[String],
) -> (Vec<RemoteResource>, WebDavError) {
    let out = Rc::new(RefCell::new(None));
    let out2 = Rc::clone(&out);
    client.fetch(calendar, paths, move |r, e| {
        *out2.borrow_mut() = Some((r, e))
    });
    loop_.drain();
    out.borrow_mut().take().expect("fetch answered")
}

fn run_put(
    loop_: &Loop,
    client: &CalDavClient,
    path: &str,
    data: &[u8],
    if_match: &str,
) -> WriteResult {
    let out = Rc::new(RefCell::new(None));
    let out2 = Rc::clone(&out);
    client.put(path, data, if_match, move |r| *out2.borrow_mut() = Some(r));
    loop_.drain();
    out.borrow_mut().take().expect("put answered")
}

fn run_sync(loop_: &Loop, sync: &CalendarSync) -> CalendarRunReport {
    let out = Rc::new(RefCell::new(None));
    let out2 = Rc::clone(&out);
    sync.run(true, false, move |r| *out2.borrow_mut() = Some(r.clone()));
    loop_.drain();
    out.borrow_mut().take().expect("calendar sync finished")
}

fn reindex_disk_vault(vault: &Rc<RefCell<Vault>>, index: &Rc<RefCell<VaultIndex>>) {
    let mut v = vault.borrow_mut();
    v.rescan();
    let md = v.markdown_files();
    let mut idx = index.borrow_mut();
    for f in md {
        if let Some(text) = v.read_text(&f.path) {
            idx.update(&f.path, &text);
        }
    }
}

// ---- Live Radicale tests ------------------------------------------------------------------------

#[test]
#[ignore = "requires live Radicale; run scripts/caldav-radicale-test.sh"]
fn radicale_live_tasks_bidirectional_with_cli() {
    let env = RadicaleEnv::load();
    let loop_ = Loop::new();
    let transport: Rc<dyn HttpTransport> = TcpHttpTransport::new(loop_.clone());
    let client = CalDavClient::new(
        Rc::clone(&transport),
        &Url::new(&env.url),
        &env.user,
        &env.password,
    );

    // 1. Real Radicale CalDAV discovery.
    let found = run_discover(&loop_, &client);
    assert!(
        !found.error.is_error(),
        "Radicale discovery failed: {}",
        found.error.message
    );
    let zadania = found
        .calendars
        .iter()
        .find(|c| c.name == "Zadania")
        .unwrap_or_else(|| {
            panic!(
                "calendar 'Zadania' not found in discovery: {:?}",
                found.calendars
            )
        });
    assert!(zadania.holds_tasks(), "Zadania must support VTODO");
    assert!(
        !zadania.sync_token.is_empty(),
        "Radicale must return a DAV:sync-token"
    );
    assert!(
        found.addresses.contains(&format!("/{}/", env.user)),
        "expected principal address /{}/ in {:?}",
        env.user,
        found.addresses
    );

    // 2. Ephemeral on-disk notebook + state folder shared between CalendarSync and brulion-cli-rs.
    let tmp = TempDir::new("radicale-tasks");
    let vault_dir = tmp.path().join("notes");
    let state_dir = tmp.path().join("state");
    let cli_home = tmp.path().join("home");
    let cal_dir = state_dir.join("calendars");
    fs::create_dir_all(&vault_dir).unwrap();
    fs::create_dir_all(&cal_dir).unwrap();
    fs::create_dir_all(&cli_home).unwrap();

    let now = warsaw_ts(2026, 11, 20, 10, 0);
    let mut vault_raw = Vault::new(
        &vault_dir.to_string_lossy(),
        &state_dir.to_string_lossy(),
        Arc::new(DiskVaultFs::new()),
        Arc::new(FixedClock {
            ms: now.as_millisecond(),
            zone: warsaw(),
        }),
    );
    vault_raw.open().expect("open disk vault");
    let dialect = dialect_config(vault_raw.config());
    let vault = Rc::new(RefCell::new(vault_raw));
    let index = Rc::new(RefCell::new(VaultIndex::new(dialect)));

    let store = Rc::new(RefCell::new(CalendarStore::new(
        &cal_dir.to_string_lossy(),
        Rc::new(DiskCalendarFiles),
    )));
    let mut settings = CalendarSettings::default();
    settings.accounts.push(Account {
        id: "a-1".to_owned(),
        server: env.url.clone(),
        user: env.user.clone(),
        principal_url: found.principal_url.clone(),
        home_url: found.home_url.clone(),
        addresses: found.addresses.clone(),
        ..Account::default()
    });
    settings.calendars.push(CalendarEntry {
        id: "c-1".to_owned(),
        account: "a-1".to_owned(),
        url: zadania.url.clone(),
        name: zadania.name.clone(),
        sync_tasks: true,
        show_events: false,
        task_page: "Kalendarze/Zadania.md".to_owned(),
        ..CalendarEntry::default()
    });
    store.borrow_mut().save_settings(&settings);

    let sync = CalendarSync::new(Rc::clone(&store), loop_.post_fn());
    sync.set_vault(Some(&vault), Some(&index));
    sync.set_transports(Some(Rc::clone(&transport)), None);
    let password = env.password.clone();
    sync.set_passwords(move |_| password.clone());
    sync.set_zone(Some(warsaw()));
    sync.set_clock(move || now);

    // 3. First sync downloads the seeded Polish VTODO from Radicale into Kalendarze/Zadania.md.
    let report = run_sync(&loop_, &sync);
    assert!(
        !report.error.is_error(),
        "initial task sync failed: {}",
        report.error.message
    );
    assert_eq!(report.downloaded, 1, "expected 1 seeded task downloaded");

    let page_read = run_cli(
        &env.cli_bin,
        &cli_home,
        &vault_dir,
        &state_dir,
        &["page", "read", "Kalendarze/Zadania.md"],
    );
    page_read.assert_ok("page read after initial sync");
    let page_text = page_read.result("content").to_qstring();
    let page_hash = page_read.result("hash").to_qstring();
    assert!(
        page_text.contains("- [ ] Kupić żółty ser 📅 2026-11-21 ^c"),
        "unexpected initial task page: {page_text}"
    );

    let task_list = run_cli(
        &env.cli_bin,
        &cli_home,
        &vault_dir,
        &state_dir,
        &["task", "list", "--page", "Kalendarze/Zadania.md"],
    );
    task_list.assert_ok("task list after initial sync");
    let listed_tasks = task_list
        .result("items")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        listed_tasks.len(),
        1,
        "expected 1 task in CLI task list: {}",
        task_list.stdout
    );
    assert!(
        listed_tasks[0]
            .get("text")
            .to_qstring()
            .contains("Kupić żółty ser")
    );

    // 4. Edit existing task via brulion-cli page write (with full Polish diacritics ąćęłńóśźż)
    //    and add a second task with due time + reminder via brulion-cli task add.
    let edited_text = page_text.replace("Kupić żółty ser", "Kupić żółty ser i masło — ąćęłńóśźż");
    assert_ne!(edited_text, page_text);
    let page_write = run_cli(
        &env.cli_bin,
        &cli_home,
        &vault_dir,
        &state_dir,
        &[
            "--allow-destructive",
            "page",
            "write",
            "Kalendarze/Zadania.md",
            "--expect-hash",
            &page_hash,
            "--content",
            &edited_text,
        ],
    );
    page_write.assert_ok("page write edited Polish task");

    let task_add = run_cli(
        &env.cli_bin,
        &cli_home,
        &vault_dir,
        &state_dir,
        &[
            "task",
            "add",
            "Zadzwonić do Łucji",
            "--page",
            "Kalendarze/Zadania.md",
            "--due",
            "2026-11-22 18:00",
            "--remind",
            "2026-11-22 17:30",
        ],
    );
    task_add.assert_ok("task add second Polish task");

    // Re-scan disk vault so CalendarSync sees brulion-cli's disk writes.
    reindex_disk_vault(&vault, &index);
    let report = run_sync(&loop_, &sync);
    assert!(
        !report.error.is_error(),
        "upload sync failed: {}",
        report.error.message
    );
    assert_eq!(report.uploaded, 2, "expected 2 uploaded tasks: {report:?}");

    // Immediately syncing again must be a clean no-op (ETag + sync-token stability).
    reindex_disk_vault(&vault, &index);
    let quiet = run_sync(&loop_, &sync);
    assert!(!quiet.error.is_error(), "{}", quiet.error.message);
    assert_eq!(
        quiet.uploaded + quiet.downloaded + quiet.deleted_local + quiet.deleted_remote,
        0,
        "second sync should be idempotent: {quiet:?}"
    );

    // 5. Verify on real Radicale directly, then simulate another CalDAV client nesting
    //    `Zadzwonić do Łucji` under `Kupić żółty ser` via RELATED-TO and adding `ĄĆĘŁŃÓŚŹŻ`.
    let cal_url = Url::new(&zadania.url);
    let changes = run_changes(&loop_, &client, &cal_url, "");
    assert!(!changes.error.is_error(), "{}", changes.error.message);
    let paths: Vec<String> = changes.changed.into_iter().map(|r| r.path).collect();
    assert_eq!(paths.len(), 2, "Radicale should hold 2 VTODOs: {paths:?}");
    let (fetched, fetch_err) = run_fetch(&loop_, &client, &cal_url, &paths);
    assert!(!fetch_err.is_error(), "{}", fetch_err.message);

    let cheese = fetched
        .iter()
        .find(|r| String::from_utf8_lossy(&r.data).contains("Kupić żółty ser i masło — ąćęłńóśźż"))
        .expect("edited cheese VTODO present on Radicale");
    let call = fetched
        .iter()
        .find(|r| String::from_utf8_lossy(&r.data).contains("SUMMARY:Zadzwonić do Łucji"))
        .expect("new call VTODO present on Radicale");
    let call_text = String::from_utf8_lossy(&call.data);
    assert!(
        call_text.contains("BEGIN:VALARM"),
        "expected VALARM on Radicale: {call_text}"
    );
    assert!(
        call_text.contains("BEGIN:VTIMEZONE"),
        "expected VTIMEZONE on Radicale: {call_text}"
    );

    let uid_re = Regex::new(r"\r?\nUID:([^\r\n]+)").unwrap();
    let cheese_text = String::from_utf8_lossy(&cheese.data);
    let cheese_uid = uid_re
        .captures(&cheese_text)
        .expect("cheese UID")
        .get(1)
        .unwrap()
        .as_str();
    let nested_ics = call_text
        .replace(
            "SUMMARY:Zadzwonić do Łucji",
            "SUMMARY:Zadzwonić do Łucji (ĄĆĘŁŃÓŚŹŻ)",
        )
        .replace(
            "END:VTODO",
            &format!("RELATED-TO;RELTYPE=PARENT:{cheese_uid}\r\nEND:VTODO"),
        );
    let put_res = run_put(
        &loop_,
        &client,
        &call.path,
        nested_ics.as_bytes(),
        &call.etag,
    );
    assert!(
        !put_res.error.is_error(),
        "remote CalDAV PUT failed: {}",
        put_res.error.message
    );

    // 6. Pull remote edit back into Brulion and verify via brulion-cli-rs page read.
    reindex_disk_vault(&vault, &index);
    let report = run_sync(&loop_, &sync);
    assert!(!report.error.is_error(), "{}", report.error.message);
    assert_eq!(report.downloaded, 1, "expected 1 remote update downloaded");

    let final_page = run_cli(
        &env.cli_bin,
        &cli_home,
        &vault_dir,
        &state_dir,
        &["page", "read", "Kalendarze/Zadania.md"],
    );
    final_page.assert_ok("page read after remote nesting");
    let final_text = final_page.result("content").to_qstring();
    let nested_re = Regex::new(
        r"- \[ \] Kupić żółty ser i masło — ąćęłńóśźż[^\n]*\n\t- \[ \] Zadzwonić do Łucji \(ĄĆĘŁŃÓŚŹŻ\)",
    )
    .unwrap();
    assert!(
        nested_re.is_match(&final_text),
        "expected nested Polish subtask after remote RELATED-TO sync:\n{final_text}"
    );

    reindex_disk_vault(&vault, &index);
    let quiet = run_sync(&loop_, &sync);
    assert!(!quiet.error.is_error(), "{}", quiet.error.message);
    assert_eq!(quiet.uploaded + quiet.downloaded, 0);
}

#[test]
#[ignore = "requires live Radicale; run scripts/caldav-radicale-test.sh"]
fn radicale_live_events_two_devices_via_cli() {
    let env = RadicaleEnv::load();
    let loop_ = Loop::new();
    let transport: Rc<dyn HttpTransport> = TcpHttpTransport::new(loop_.clone());
    let client = CalDavClient::new(
        Rc::clone(&transport),
        &Url::new(&env.url),
        &env.user,
        &env.password,
    );

    let found = run_discover(&loop_, &client);
    assert!(
        !found.error.is_error(),
        "Radicale discovery failed: {}",
        found.error.message
    );
    let spotkania = found
        .calendars
        .iter()
        .find(|c| c.name == "Spotkania")
        .unwrap_or_else(|| {
            panic!(
                "calendar 'Spotkania' not found in discovery: {:?}",
                found.calendars
            )
        });
    assert!(spotkania.holds_events(), "Spotkania must support VEVENT");

    struct EventDevice {
        _tmp: TempDir,
        vault_dir: PathBuf,
        state_dir: PathBuf,
        cli_home: PathBuf,
        store: Rc<RefCell<CalendarStore>>,
        sync: CalendarSync,
    }

    let make_device = |label: &str| -> EventDevice {
        let tmp = TempDir::new(&format!("radicale-events-{label}"));
        let vault_dir = tmp.path().join("notes");
        let state_dir = tmp.path().join("state");
        let cli_home = tmp.path().join("home");
        let cal_dir = state_dir.join("calendars");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(&cal_dir).unwrap();
        fs::create_dir_all(&cli_home).unwrap();
        fs::write(vault_dir.join("Notatka.md"), "- notatka\n").unwrap();

        let store = Rc::new(RefCell::new(CalendarStore::new(
            &cal_dir.to_string_lossy(),
            Rc::new(DiskCalendarFiles),
        )));
        let mut settings = CalendarSettings::default();
        settings.accounts.push(Account {
            id: "a-1".to_owned(),
            server: env.url.clone(),
            user: env.user.clone(),
            principal_url: found.principal_url.clone(),
            home_url: found.home_url.clone(),
            addresses: found.addresses.clone(),
            ..Account::default()
        });
        settings.calendars.push(CalendarEntry {
            id: "c-1".to_owned(),
            account: "a-1".to_owned(),
            url: spotkania.url.clone(),
            name: spotkania.name.clone(),
            show_events: true,
            sync_tasks: false,
            ..CalendarEntry::default()
        });
        store.borrow_mut().save_settings(&settings);

        let sync = CalendarSync::new(Rc::clone(&store), loop_.post_fn());
        sync.set_transports(Some(Rc::clone(&transport)), None);
        let password = env.password.clone();
        sync.set_passwords(move |_| password.clone());
        sync.set_zone(Some(warsaw()));
        sync.set_clock(|| warsaw_ts(2026, 12, 1, 8, 0));

        EventDevice {
            _tmp: tmp,
            vault_dir,
            state_dir,
            cli_home,
            store,
            sync,
        }
    };

    let dev_a = make_device("a");
    let dev_b = make_device("b");

    // 1. Device A syncs the seeded recurring daily Stand-up from real Radicale.
    let report = run_sync(&loop_, &dev_a.sync);
    assert!(!report.error.is_error(), "{}", report.error.message);

    let list_a = run_cli(
        &env.cli_bin,
        &dev_a.cli_home,
        &dev_a.vault_dir,
        &dev_a.state_dir,
        &["calendar", "list"],
    );
    list_a.assert_ok("calendar list on device A");
    let cals = list_a
        .result("calendars")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(cals.len(), 1);
    assert_eq!(cals[0].get("kind").to_qstring(), "caldav");
    assert_eq!(cals[0].get("name").to_qstring(), "Spotkania");

    let initial_a = run_cli(
        &env.cli_bin,
        &dev_a.cli_home,
        &dev_a.vault_dir,
        &dev_a.state_dir,
        &[
            "calendar",
            "events",
            "--from",
            "2026-12-01",
            "--to",
            "2026-12-03",
        ],
    );
    initial_a.assert_ok("initial calendar events on device A");
    assert_eq!(
        initial_a
            .result("events")
            .as_array()
            .map(Vec::len)
            .unwrap_or(0),
        3,
        "expected 3 seeded Stand-up occurrences: {}",
        initial_a.stdout
    );

    // 2. Device A creates a Polish event, reschedules one recurring occurrence, and deletes
    //    another occurrence — all through real `brulion-cli-rs calendar` commands!
    let added = run_cli(
        &env.cli_bin,
        &dev_a.cli_home,
        &dev_a.vault_dir,
        &dev_a.state_dir,
        &[
            "calendar",
            "add",
            "Obiad z Zosią — żurek (ąćęłńóśźż)",
            "--calendar",
            "Spotkania",
            "--start",
            "2026-12-04 13:00",
            "--end",
            "14:30",
            "--location",
            "Kraków, Rynek Główny",
            "--reminder",
            "15m",
        ],
    );
    added.assert_ok("brulion-cli calendar add");
    assert!(added.result("queued").to_bool());
    let lunch_uid = added.result("uid").to_qstring();
    assert!(!lunch_uid.is_empty(), "calendar add must return uid");

    let moved_occ = run_cli(
        &env.cli_bin,
        &dev_a.cli_home,
        &dev_a.vault_dir,
        &dev_a.state_dir,
        &[
            "calendar",
            "edit",
            "stand",
            "--calendar",
            "Spotkania",
            "--occurrence",
            "20261202T093000@Europe/Warsaw",
            "--start",
            "10:30",
        ],
    );
    moved_occ.assert_ok("brulion-cli calendar edit occurrence");

    let deleted_occ = run_cli(
        &env.cli_bin,
        &dev_a.cli_home,
        &dev_a.vault_dir,
        &dev_a.state_dir,
        &[
            "--allow-destructive",
            "calendar",
            "delete",
            "stand",
            "--calendar",
            "Spotkania",
            "--occurrence",
            "20261203T093000@Europe/Warsaw",
        ],
    );
    deleted_occ.assert_ok("brulion-cli calendar delete occurrence");

    let folder_a = dev_a.store.borrow().folder().to_owned();
    assert_eq!(
        pending_intents(&DiskCalendarFiles, &folder_a, 1000).len(),
        3,
        "brulion-cli should have queued 3 inbox intents"
    );

    // 3. Device A syncs all 3 CLI intents to real Radicale (2 members: lunch + updated stand.ics).
    let report = run_sync(&loop_, &dev_a.sync);
    assert!(
        !report.error.is_error(),
        "device A sync failed: {}",
        report.error.message
    );
    assert_eq!(report.uploaded, 2, "expected 2 uploaded VEVENT members");
    assert!(
        pending_intents(&DiskCalendarFiles, &folder_a, 1000).is_empty(),
        "device A inbox should be drained"
    );
    assert!(
        dev_a.store.borrow().state("c-1").outbox.is_empty(),
        "device A outbox should be drained"
    );

    // 4. Device B syncs from real Radicale and inspects events via `brulion-cli calendar events`.
    let report = run_sync(&loop_, &dev_b.sync);
    assert!(
        !report.error.is_error(),
        "device B sync failed: {}",
        report.error.message
    );

    let events_b = run_cli(
        &env.cli_bin,
        &dev_b.cli_home,
        &dev_b.vault_dir,
        &dev_b.state_dir,
        &[
            "calendar",
            "events",
            "--from",
            "2026-12-01",
            "--to",
            "2026-12-04",
        ],
    );
    events_b.assert_ok("calendar events on device B");
    let rows_b = events_b
        .result("events")
        .as_array()
        .cloned()
        .unwrap_or_default();
    let summaries_b: Vec<String> = rows_b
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
        summaries_b,
        vec![
            "2026-12-01T09:30 Stand-up",
            "2026-12-02T10:30 Stand-up",
            "2026-12-04T09:30 Stand-up",
            "2026-12-04T13:00 Obiad z Zosią — żurek (ąćęłńóśźż)",
        ],
        "unexpected events synced to device B: {}",
        events_b.stdout
    );
    assert_eq!(rows_b[3].get("end").to_qstring(), "2026-12-04T14:30");
    assert_eq!(
        rows_b[3].get("location").to_qstring(),
        "Kraków, Rynek Główny"
    );
    // Also verify VALARM round-tripped intact through Radicale.
    let there = events_of(&dev_b.store.borrow().state("c-1"));
    let fields = event_fields(&there, &lunch_uid, None, &warsaw()).expect("lunch on device B");
    assert_eq!(fields.edit.reminder_minutes, 15);
    assert_eq!(fields.edit.end_time, Some(time(14, 30, 0, 0)));

    // 5. Move lunch a day forward via brulion-cli on A -> Radicale -> verify via brulion-cli on B.
    let moved_lunch = run_cli(
        &env.cli_bin,
        &dev_a.cli_home,
        &dev_a.vault_dir,
        &dev_a.state_dir,
        &[
            "calendar",
            "edit",
            &lunch_uid,
            "--calendar",
            "Spotkania",
            "--start",
            "2026-12-05",
        ],
    );
    moved_lunch.assert_ok("brulion-cli move lunch");
    assert_eq!(dev_a.sync.take_inbox(), 1);
    assert!(!run_sync(&loop_, &dev_a.sync).error.is_error());
    assert!(!run_sync(&loop_, &dev_b.sync).error.is_error());

    let day5_b = run_cli(
        &env.cli_bin,
        &dev_b.cli_home,
        &dev_b.vault_dir,
        &dev_b.state_dir,
        &[
            "calendar",
            "events",
            "--from",
            "2026-12-05",
            "--to",
            "2026-12-05",
        ],
    );
    day5_b.assert_ok("calendar events on day 5 for device B");
    let day5_rows = day5_b
        .result("events")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        day5_rows.iter().any(|e| {
            e.get("uid").to_qstring() == lunch_uid
                && e.get("start").to_qstring() == "2026-12-05T13:00"
                && e.get("title").to_qstring() == "Obiad z Zosią — żurek (ąćęłńóśźż)"
        }),
        "expected moved lunch on 2026-12-05 13:00 on device B: {}",
        day5_b.stdout
    );

    // 6. Delete lunch via brulion-cli on A -> Radicale -> verify deleted on B.
    let deleted_lunch = run_cli(
        &env.cli_bin,
        &dev_a.cli_home,
        &dev_a.vault_dir,
        &dev_a.state_dir,
        &[
            "--allow-destructive",
            "calendar",
            "delete",
            &lunch_uid,
            "--calendar",
            "Spotkania",
        ],
    );
    deleted_lunch.assert_ok("brulion-cli delete lunch");
    assert!(!run_sync(&loop_, &dev_a.sync).error.is_error());
    assert!(!run_sync(&loop_, &dev_b.sync).error.is_error());

    let after_del_b = run_cli(
        &env.cli_bin,
        &dev_b.cli_home,
        &dev_b.vault_dir,
        &dev_b.state_dir,
        &[
            "calendar",
            "events",
            "--from",
            "2026-12-01",
            "--to",
            "2026-12-06",
        ],
    );
    after_del_b.assert_ok("calendar events after delete on device B");
    let remaining = after_del_b
        .result("events")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        !remaining
            .iter()
            .any(|e| e.get("uid").to_qstring() == lunch_uid),
        "deleted lunch still appeared on device B: {}",
        after_del_b.stdout
    );
}
