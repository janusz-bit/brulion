//! Live Syncthing integration tests against real two-instance Syncthing daemons and `brulion-cli-rs`.
//!
//! Driven by `scripts/syncthing-conflict-test.sh`, which launches two isolated Syncthing daemons
//! over `127.0.0.1`, mutates a Brulion SVG drawing, an Obsidian `.excalidraw.md` drawing, a
//! Polish UTF-8 Markdown note, and a JSON Canvas on both sides while paused, resumes them until
//! real `*.sync-conflict-*` copies appear on both devices, and invokes these tests.
//! Marked `#[ignore]` so regular `cargo test --workspace` compiles them without running daemons.

#![forbid(unsafe_code)]

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use brulion_canvas::{
    is_canvas_path, merge_canvas_files, merge_counts as canvas_merge_counts, read_canvas,
};
use brulion_drawing::drawingfile::{
    FileFormat, looks_like_drawing_file, read_drawing_file, reads_back, write_drawing_file,
};
use brulion_drawing::merge::{
    MergeBase, contains_drawing, keeps_markdown_of, merge as merge_drawings, merge_counts,
    same_drawing,
};
use brulion_drawing::model::editable as drawing_editable;
use brulion_drawing::svgwrite::SvgOptions;
use brulion_qtjson::{Object, parse};
use brulion_qurl::Url;
use brulion_sync::conflicts::{ConflictSource, find_conflicts};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::merge::{MergeHunk, merge3};
use brulion_sync::remote::Callback;
use brulion_sync::syncthing::SyncthingClient;
use brulion_vault::types::FileStat;
use common::engine::EventLoop;
use common::webdav::{Mono, await_};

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

struct TcpHttpTransport {
    lp: Rc<EventLoop>,
}

impl TcpHttpTransport {
    fn new(lp: &Rc<EventLoop>) -> Rc<Self> {
        Rc::new(Self { lp: Rc::clone(lp) })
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
            resp.headers
                .insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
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
        resp.body = body_bytes[..body_bytes.len().min(len)].to_vec();
    } else {
        resp.body = body_bytes.to_vec();
    }
    resp
}

impl HttpTransport for TcpHttpTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let response = execute_http(&request);
        self.lp.push(Box::new(move || done(response)));
    }
}

// ---- Filesystem and CLI helpers -----------------------------------------------------------------

fn copy_vault_without_st_dirs(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("create destination vault dir");
    for entry in fs::read_dir(src).expect("read source vault dir") {
        let entry = entry.expect("dir entry");
        let name = entry.file_name();
        if let Some(s) = name.to_str()
            && s.starts_with(".st")
        {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        let ty = entry.file_type().expect("file type");
        if ty.is_dir() {
            copy_vault_without_st_dirs(&from, &to);
        } else if ty.is_file() {
            fs::copy(&from, &to).expect("copy vault file");
        }
    }
}

fn collect_file_stats(root: &Path, cur: &Path, out: &mut Vec<FileStat>) {
    for entry in fs::read_dir(cur).expect("read working vault dir") {
        let entry = entry.expect("dir entry");
        let name = entry.file_name();
        if let Some(s) = name.to_str()
            && s.starts_with(".st")
        {
            continue;
        }
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .expect("relative path")
            .to_string_lossy()
            .replace('\\', "/");
        let meta = entry.metadata().expect("metadata");
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as i64);
        if meta.is_dir() {
            out.push(FileStat::new(&rel, true, 0, mtime));
            collect_file_stats(root, &path, out);
        } else if meta.is_file() {
            out.push(FileStat::new(&rel, false, meta.len() as i64, mtime));
        }
    }
}

fn scan_stats(root: &Path) -> Vec<FileStat> {
    let mut out = Vec::new();
    collect_file_stats(root, root, &mut out);
    out
}

/// An encrypted note (`.mdenc`) and its conflict copy are never merged: brulion-app-shell's
/// `syncthing_encrypted_live` checks them (and resolves the copy into `.trash/`).
fn without_encrypted_notes(stats: Vec<FileStat>) -> Vec<FileStat> {
    stats
        .into_iter()
        .filter(|s| !s.path.ends_with(".mdenc"))
        .collect()
}

fn stroke_ids(bytes: &[u8]) -> BTreeSet<String> {
    let parsed = read_drawing_file(bytes).expect("valid drawing file");
    parsed.drawing.strokes.into_iter().map(|s| s.id).collect()
}

fn run_cli(
    cli_bin: &Path,
    sandbox_home: &Path,
    vault: &Path,
    args: &[&str],
) -> (i32, Object, String, String) {
    let run_dir = sandbox_home.join("run");
    fs::create_dir_all(&run_dir).expect("create runtime dir");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&run_dir, fs::Permissions::from_mode(0o700));
    }
    let vault_str = vault.to_string_lossy().into_owned();
    let output = Command::new(cli_bin)
        .arg("--vault")
        .arg(&vault_str)
        .arg("--no-history")
        .args(args)
        .env("HOME", sandbox_home)
        .env("USERPROFILE", sandbox_home)
        .env("XDG_CONFIG_HOME", sandbox_home.join("config"))
        .env("APPDATA", sandbox_home.join("config"))
        .env("XDG_DATA_HOME", sandbox_home.join("data"))
        .env("XDG_STATE_HOME", sandbox_home.join("state"))
        .env("XDG_CACHE_HOME", sandbox_home.join("cache"))
        .env("XDG_RUNTIME_DIR", &run_dir)
        .env("LANG", "C.UTF-8")
        .env_remove("BRULION_VAULT")
        .env_remove("BRULION_PROFILE")
        .env_remove("LC_ALL")
        .env_remove("LC_MESSAGES")
        .env_remove("LANGUAGE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn brulion-cli-rs");

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let json = parse(stdout.as_bytes())
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    (output.status.code().unwrap_or(-1), json, stdout, stderr)
}

// ---- Live Syncthing tests -----------------------------------------------------------------------

#[test]
#[ignore = "requires live Syncthing; run scripts/syncthing-conflict-test.sh"]
fn syncthing_live_rest_api() {
    let url = std::env::var("BRULION_SYNCTHING_URL")
        .expect("BRULION_SYNCTHING_URL must be set (run scripts/syncthing-conflict-test.sh)");
    let api_key = std::env::var("BRULION_SYNCTHING_API_KEY")
        .expect("BRULION_SYNCTHING_API_KEY must be set (run scripts/syncthing-conflict-test.sh)");
    let folder_id = std::env::var("BRULION_SYNCTHING_FOLDER_ID")
        .expect("BRULION_SYNCTHING_FOLDER_ID must be set");
    let vault_dir = std::env::var("BRULION_SYNCTHING_VAULT_DIR")
        .expect("BRULION_SYNCTHING_VAULT_DIR must be set");

    let lp = EventLoop::new();
    let transport: Rc<dyn HttpTransport> = TcpHttpTransport::new(&lp);
    let client = SyncthingClient::new(
        &api_key,
        Some(transport),
        &url,
        lp.post(),
        Mono::default().now_fn(),
    );

    assert!(await_(&lp, |cb| client.ping(cb)), "Syncthing ping failed");

    let folders = await_(&lp, |cb| client.folders(cb));
    assert!(
        !folders.error.is_error(),
        "Syncthing /rest/config/folders failed: {}",
        folders.error.message
    );
    assert!(
        folders.folders.iter().any(|f| f.id == folder_id),
        "folder {folder_id} missing from {:?}",
        folders.folders
    );

    let note_path = format!("{vault_dir}/Notatki/Zażółć gęślą jaźń.md");
    let (matched, match_err) = await_(&lp, |cb| client.find_folder_for_path(&note_path, cb));
    assert!(!match_err.is_error(), "{}", match_err.message);
    assert_eq!(
        matched.as_ref().map(|f| f.id.as_str()),
        Some(folder_id.as_str()),
        "find_folder_for_path should match {folder_id} for {note_path}"
    );

    let conns = await_(&lp, |cb| client.connections(cb));
    assert!(!conns.error.is_error(), "{}", conns.error.message);
    assert!(
        conns.connected >= 1,
        "expected >= 1 connected Syncthing peer, got {}",
        conns.connected
    );

    let st = await_(&lp, |cb| client.status(&folder_id, cb));
    assert!(st.error.is_empty(), "status error: {}", st.error);
    assert_eq!(st.state, "idle", "expected idle folder status: {st:?}");
    assert_eq!(st.errors, 0, "expected 0 folder errors: {st:?}");
    assert_eq!(st.completion, 100.0, "expected 100% completion: {st:?}");
    assert!(st.connected.unwrap_or(0) >= 1);
}

#[test]
#[ignore = "requires live Syncthing; run scripts/syncthing-conflict-test.sh"]
fn syncthing_live_conflict_merge_drawings_and_notes() {
    let conflict_dir = PathBuf::from(std::env::var("BRULION_SYNCTHING_CONFLICT_DIR").expect(
        "BRULION_SYNCTHING_CONFLICT_DIR must be set (run scripts/syncthing-conflict-test.sh)",
    ));
    let note_base_path = PathBuf::from(
        std::env::var("BRULION_SYNCTHING_NOTE_BASE_FILE")
            .expect("BRULION_SYNCTHING_NOTE_BASE_FILE must be set"),
    );
    let canvas_base_path = PathBuf::from(
        std::env::var("BRULION_SYNCTHING_CANVAS_BASE_FILE")
            .expect("BRULION_SYNCTHING_CANVAS_BASE_FILE must be set"),
    );
    let cli_bin =
        PathBuf::from(std::env::var("BRULION_CLI_BIN").expect("BRULION_CLI_BIN must be set"));
    assert!(
        conflict_dir.is_dir(),
        "missing conflict dir: {}",
        conflict_dir.display()
    );
    assert!(
        note_base_path.is_file(),
        "missing base note: {}",
        note_base_path.display()
    );
    assert!(
        canvas_base_path.is_file(),
        "missing base canvas: {}",
        canvas_base_path.display()
    );
    assert!(
        cli_bin.is_file(),
        "missing brulion-cli-rs: {}",
        cli_bin.display()
    );

    let note_base = fs::read_to_string(&note_base_path).expect("read base note");
    let canvas_base = fs::read_to_string(&canvas_base_path).expect("read base canvas");

    // Work on an isolated copy of the live Syncthing folder so the running daemons are untouched.
    let tmp = TempDir::new("syncthing-merge");
    let work_vault = tmp.path().join("vault");
    let cli_home = tmp.path().join("home");
    fs::create_dir_all(&cli_home).unwrap();
    copy_vault_without_st_dirs(&conflict_dir, &work_vault);

    let stats = without_encrypted_notes(scan_stats(&work_vault));
    let conflicts = find_conflicts(&stats);
    assert_eq!(
        conflicts.len(),
        4,
        "expected exactly 4 real Syncthing conflict copies (SVG, Excalidraw MD, Polish MD, JSON Canvas), got: {conflicts:?}"
    );

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1_761_650_000_000, |d| d.as_millis() as i64);

    let mut merged_svg = false;
    let mut merged_excalidraw = false;
    let mut merged_note = false;
    let mut merged_canvas = false;

    for conflict in &conflicts {
        assert_eq!(conflict.source, ConflictSource::Syncthing);
        assert!(
            conflict.copy.contains(".sync-conflict-"),
            "unexpected conflict filename: {}",
            conflict.copy
        );
        assert!(!conflict.time.is_empty(), "conflict time must be parsed");
        assert!(
            !conflict.device.is_empty(),
            "conflict device id must be parsed"
        );

        let orig_path = work_vault.join(&conflict.original);
        let copy_path = work_vault.join(&conflict.copy);
        assert!(
            orig_path.is_file(),
            "original missing: {}",
            orig_path.display()
        );
        assert!(copy_path.is_file(), "copy missing: {}", copy_path.display());

        let ours_bytes = fs::read(&orig_path).expect("read original");
        let theirs_bytes = fs::read(&copy_path).expect("read conflict copy");

        if looks_like_drawing_file(&conflict.original, &ours_bytes) {
            let mine = read_drawing_file(&ours_bytes).expect("parse original drawing");
            let other = read_drawing_file(&theirs_bytes).expect("parse conflict copy drawing");
            assert_eq!(mine.format, other.format);
            assert!(mine.writable && other.writable);
            assert!(drawing_editable(&mine.drawing) && drawing_editable(&other.drawing));
            assert!(
                !same_drawing(&mine.drawing, &other.drawing),
                "conflict copies should genuinely diverge for {}",
                conflict.original
            );
            assert!(
                !contains_drawing(&mine.drawing, &other.drawing),
                "conflict copy should not already be contained in original for {}",
                conflict.original
            );
            assert!(
                keeps_markdown_of(&mine, &other),
                "Excalidraw surrounding notes should match for {}",
                conflict.original
            );

            let expected_ids: BTreeSet<String> = stroke_ids(&ours_bytes)
                .into_iter()
                .chain(stroke_ids(&theirs_bytes))
                .collect();

            let merged =
                merge_drawings(&MergeBase::default(), &other.drawing, mine.drawing.clone());
            let counts = merge_counts(&mine.drawing, &other.drawing, &merged);
            assert!(
                counts.only_ours > 0 && counts.only_theirs > 0,
                "expected unique strokes on both sides for {}: {counts:?}",
                conflict.original
            );
            assert_eq!(counts.merged, expected_ids.len());
            assert!(reads_back(&mine, &merged, now_ms));

            let out_bytes = write_drawing_file(&mine, &merged, now_ms, &SvgOptions::default());
            assert!(
                !out_bytes.is_empty(),
                "merged drawing bytes must be non-empty"
            );
            fs::write(&orig_path, &out_bytes).expect("write merged drawing");
            fs::remove_file(&copy_path).expect("remove merged drawing conflict copy");

            let reread = read_drawing_file(&fs::read(&orig_path).unwrap()).expect("re-read merged");
            assert_eq!(reread.format, mine.format);
            let actual_ids: BTreeSet<String> = reread
                .drawing
                .strokes
                .iter()
                .map(|s| s.id.clone())
                .collect();
            assert_eq!(
                actual_ids, expected_ids,
                "merged drawing must contain exact union of strokes from both Syncthing devices"
            );

            match reread.format {
                FileFormat::Svg => {
                    assert_eq!(conflict.original, "assets/Szkic ćwiczebny.svg");
                    merged_svg = true;
                }
                FileFormat::ExcalidrawMarkdown => {
                    assert_eq!(
                        conflict.original,
                        "Excalidraw/Szkic ogrodu łąka.excalidraw.md"
                    );
                    assert!(
                        actual_ids.contains("kreska-z-laptopa-ąćęł"),
                        "missing device A Polish stroke id: {actual_ids:?}"
                    );
                    assert!(
                        actual_ids.contains("kreska-z-telefonu-ńóśźż"),
                        "missing device B Polish stroke id: {actual_ids:?}"
                    );
                    let text = String::from_utf8(out_bytes).expect("UTF-8 excalidraw md");
                    assert!(
                        text.contains("Notatka z tyłu: Zażółć gęślą jaźń"),
                        "Excalidraw surrounding Polish note was lost"
                    );
                    merged_excalidraw = true;
                }
                FileFormat::Excalidraw => panic!("unexpected .excalidraw conflict"),
            }
        } else if is_canvas_path(&conflict.original) {
            // JSON Canvas conflict with Polish UTF-8 cards, field-level edit, deletion, and edges.
            assert_eq!(conflict.original, "Tablice/Plan ogródka żółć.canvas");
            let ours_text = String::from_utf8(ours_bytes).expect("UTF-8 original canvas");
            let theirs_text = String::from_utf8(theirs_bytes).expect("UTF-8 conflict copy canvas");
            assert_ne!(ours_text, theirs_text, "both devices must have diverged");
            assert_ne!(ours_text, canvas_base);
            assert_ne!(theirs_text, canvas_base);

            let ours_canvas = read_canvas(&ours_text).expect("parse original canvas");
            let theirs_canvas = read_canvas(&theirs_text).expect("parse conflict copy canvas");

            let merged_text = merge_canvas_files(&canvas_base, &ours_text, &theirs_text)
                .expect("3-way merge of JSON Canvas conflict");

            fs::write(&orig_path, merged_text.as_bytes()).expect("write merged canvas");
            fs::remove_file(&copy_path).expect("remove merged canvas conflict copy");

            let reread_text = fs::read_to_string(&orig_path).expect("re-read merged canvas");
            let merged = read_canvas(&reread_text).expect("parse merged canvas");
            let counts = canvas_merge_counts(&ours_canvas, &theirs_canvas, &merged);
            assert!(
                counts.only_ours > 0 && counts.only_theirs > 0 && counts.changed > 0,
                "expected unique and changed canvas items on both sides: {counts:?}"
            );
            // Six cards and four edges: with the base, the card deleted on device A stays deleted.
            assert_eq!(counts.merged, 10, "{counts:?}");

            let node = |id: &str| {
                merged
                    .node(id)
                    .unwrap_or_else(|| panic!("missing card {id} in {reread_text}"))
            };
            // Card edited on both devices (text on laptop, position on phone) keeps both fields.
            let bed = node("grzadka");
            assert_eq!(bed.text, "Grządka warzywna: ąćęłńóśźż + pomidory (laptop)");
            assert_eq!((bed.x, bed.y), (-40.0, -120.0));
            assert_eq!(node("sciezka").text, "Ścieżka żwirowa (poszerzyć w środę)");
            assert_eq!(
                node("szklarnia-laptop-ąćęł").text,
                "Szklarnia z laptopa: ąćęłńóśźż"
            );
            assert_eq!(
                node("oczko-telefon-ńóśźż").text,
                "Oczko wodne z telefonu: ĄĆĘŁŃÓŚŹŻ"
            );
            assert!(
                merged.node("kompost").is_none(),
                "deleted card must stay deleted: {reread_text}"
            );

            let actual_nodes: BTreeSet<&str> = merged.nodes.iter().map(|n| n.id.as_str()).collect();
            assert_eq!(
                actual_nodes,
                BTreeSet::from([
                    "altana",
                    "grzadka",
                    "oczko-telefon-ńóśźż",
                    "sciezka",
                    "studnia",
                    "szklarnia-laptop-ąćęł",
                ])
            );
            let actual_edges: BTreeSet<&str> = merged.edges.iter().map(|e| e.id.as_str()).collect();
            assert_eq!(
                actual_edges,
                BTreeSet::from([
                    "altana-oczko",
                    "grzadka-sciezka",
                    "grzadka-szklarnia",
                    "sciezka-altana",
                ])
            );
            assert!(
                reread_text.contains("Dojście: żółć"),
                "canvas edge Polish label was lost: {reread_text}"
            );
            merged_canvas = true;
        } else {
            // Markdown note conflict with Polish UTF-8 diacritics (ąćęłńóśźż / ĄĆĘŁŃÓŚŹŻ).
            assert_eq!(conflict.original, "Notatki/Zażółć gęślą jaźń.md");
            let ours_text = String::from_utf8(ours_bytes).expect("UTF-8 original note");
            let theirs_text = String::from_utf8(theirs_bytes).expect("UTF-8 conflict copy note");
            assert_ne!(ours_text, theirs_text, "both devices must have diverged");
            assert_ne!(ours_text, note_base);
            assert_ne!(theirs_text, note_base);

            let merged = merge3(&note_base, &ours_text, &theirs_text);
            assert!(
                merged.clean,
                "expected clean 3-way merge of disjoint Polish edits, got hunks: {:?}",
                merged.hunks
            );
            assert!(merged.text.contains("Zażółć gęślą jaźń — ąćęłńóśźż"));
            assert!(merged.text.contains("Kupić żółty ser, ćwikłę i ogórki"));
            assert!(merged.text.contains("Sprawdzić łącze światłowodowe"));
            assert!(merged.text.contains("Odebrać książkę od Łucji w środę"));
            assert!(merged.text.contains("Dodać notatkę z laptopa: ąćęłńóśźż"));
            assert!(merged.text.contains("Dopisać z telefonu: ĄĆĘŁŃÓŚŹŻ"));

            fs::write(&orig_path, merged.text.as_bytes()).expect("write merged note");
            fs::remove_file(&copy_path).expect("remove merged note conflict copy");
            merged_note = true;
        }
    }

    assert!(merged_svg, "Brulion SVG drawing conflict was not merged");
    assert!(
        merged_excalidraw,
        "Obsidian Excalidraw Markdown drawing conflict was not merged"
    );
    assert!(merged_note, "Polish Markdown note conflict was not merged");
    assert!(merged_canvas, "JSON Canvas conflict was not merged");

    // Verify zero conflicts remain after resolution.
    let after_stats = without_encrypted_notes(scan_stats(&work_vault));
    let remaining = find_conflicts(&after_stats);
    assert!(
        remaining.is_empty(),
        "expected 0 conflicts after merge, still found: {remaining:?}"
    );

    // Verify real brulion-cli-rs reads the merged Polish note cleanly and lists no conflict copies.
    let (code, read_json, stdout, stderr) = run_cli(
        &cli_bin,
        &cli_home,
        &work_vault,
        &["page", "read", "Notatki/Zażółć gęślą jaźń.md"],
    );
    assert_eq!(code, 0, "brulion-cli page read failed:\n{stdout}\n{stderr}");
    let content = read_json.value("result").get("content").to_qstring();
    assert!(
        content.contains("Kupić żółty ser, ćwikłę i ogórki"),
        "{content}"
    );
    assert!(
        content.contains("Odebrać książkę od Łucji w środę"),
        "{content}"
    );
    assert!(
        content.contains("Dodać notatkę z laptopa: ąćęłńóśźż"),
        "{content}"
    );
    assert!(
        content.contains("Dopisać z telefonu: ĄĆĘŁŃÓŚŹŻ"),
        "{content}"
    );

    let (code, list_json, stdout, stderr) =
        run_cli(&cli_bin, &cli_home, &work_vault, &["page", "list"]);
    assert_eq!(code, 0, "brulion-cli page list failed:\n{stdout}\n{stderr}");
    let pages = list_json
        .value("result")
        .get("pages")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        !pages
            .iter()
            .any(|p| p.get("path").to_qstring().contains(".sync-conflict-")),
        "conflict copy still listed by brulion-cli: {stdout}"
    );

    // Also verify same-line Polish collision is flagged by merge3 (never silently lost).
    let colliding = merge3(
        "- [ ] Kupić żółty ser\n",
        "- [ ] Kupić żółty ser kozi (ąćęł)\n",
        "- [ ] Kupić żółty ser owczy (ńóśźż)\n",
    );
    assert!(!colliding.clean, "same-line edit must produce a conflict");
    assert!(colliding.hunks.iter().any(|h| matches!(
        h,
        MergeHunk::Conflict { local, remote, .. }
            if local == &["- [ ] Kupić żółty ser kozi (ąćęł)"]
                && remote == &["- [ ] Kupić żółty ser owczy (ńóśźż)"]
    )));

    // Malformed JSON canvas must be refused (never silently overwriting a valid version).
    assert!(
        merge_canvas_files(&canvas_base, "{broken json", &canvas_base).is_none(),
        "malformed canvas JSON must return None"
    );
}
