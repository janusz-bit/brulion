//! One brulion-cli command line run in-process with an HTTP stack: a loopback HTTP/1.1 client over
//! `std::net::TcpStream`, plugged in with `Context::with_http`. The shipped binary carries no HTTP
//! stack of its own (docs/RUST.md, "Differences from the C++"), so `scripts/webdav-publish-test.sh`
//! runs `publish run` through this `#[ignore]` test against a real WebDAV server (Apache httpd
//! with mod_dav): the same command, selection, site build, password protection, `Publisher` and
//! `WebDavClient` — only the bytes travel through this client instead of the app's.
//!
//! The command line: `BRULION_LIVE_CLI_ARGS` (a JSON array, without the program's name); its
//! standard output goes to `BRULION_LIVE_CLI_OUT`, its exit code to `BRULION_LIVE_CLI_OUT.code`.
//! The folders (HOME, XDG_*) are the process's environment, as for the binary.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::{Cursor, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::rc::Rc;
use std::time::Duration;

use brulion_cli::context::{Context, HttpDriver};
use brulion_cli::run::{Streams, run as run_cli};
use brulion_host::{
    Header, Http, HttpCallback, HttpError, HttpRequest, HttpResponse, HttpResult, RequestId,
};

const TIMEOUT: Duration = Duration::from_secs(30);
/// The largest response read (a listing of a small site, a page).
const MAX_RESPONSE: usize = 64 << 20;

/// Requests wait in a queue; [`LoopbackHttp::step`] sends one and calls its callback, so a
/// callback never runs inside `send` (the [`Http`] contract).
#[derive(Default)]
struct LoopbackHttp {
    next: Cell<u64>,
    queue: RefCell<VecDeque<(u64, HttpRequest, HttpCallback)>>,
    cancelled: RefCell<VecDeque<HttpCallback>>,
}

impl Http for LoopbackHttp {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        let id = self.next.get() + 1;
        self.next.set(id);
        self.queue.borrow_mut().push_back((id, request, done));
        RequestId(id)
    }

    fn cancel(&self, id: RequestId) {
        let mut queue = self.queue.borrow_mut();
        if let Some(at) = queue.iter().position(|(i, _, _)| *i == id.0) {
            let (_, _, done) = queue.remove(at).expect("a queued request");
            self.cancelled.borrow_mut().push_back(done);
        }
    }
}

impl LoopbackHttp {
    fn step(&self) -> bool {
        if let Some(done) = self.cancelled.borrow_mut().pop_front() {
            done(Err(HttpError::Cancelled));
            return true;
        }
        let next = self.queue.borrow_mut().pop_front();
        let Some((_, request, done)) = next else {
            return false;
        };
        done(send(&request));
        true
    }
}

/// `http://host[:port]/path?query` → (host, port, request target); loopback hosts only.
fn split_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("only http:// on the loopback here: {url}"))?;
    let (authority, path) = match rest.find('/') {
        Some(slash) => (&rest[..slash], &rest[slash..]),
        None => (rest, "/"),
    };
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !host.ends_with(']') || authority.starts_with('[') => (
            host.to_owned(),
            port.parse::<u16>()
                .map_err(|e| format!("port of {url}: {e}"))?,
        ),
        _ => (authority.to_owned(), 80),
    };
    if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]") {
        return Err(format!("not a loopback host: {host}"));
    }
    // A target is ASCII: anything else percent-encoded as its UTF-8 bytes.
    let mut target = String::new();
    for b in path.bytes() {
        if b.is_ascii_graphic() {
            target.push(b as char);
        } else {
            target.push_str(&format!("%{b:02X}"));
        }
    }
    Ok((host, port, target))
}

fn header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn dechunk(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0;
    loop {
        let rest = &raw[pos.min(raw.len())..];
        let line_end = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("a chunk size without its line end")?;
        let size_text = std::str::from_utf8(&rest[..line_end]).map_err(|e| e.to_string())?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|e| format!("chunk size {size_text:?}: {e}"))?;
        pos += line_end + 2;
        if size == 0 {
            return Ok(out);
        }
        let chunk = raw.get(pos..pos + size).ok_or("a chunk cut short")?;
        out.extend_from_slice(chunk);
        pos += size + 2;
    }
}

fn send(request: &HttpRequest) -> HttpResult {
    let (host, port, target) = split_url(&request.url).map_err(HttpError::Network)?;
    let address = (host.trim_matches(['[', ']']), port)
        .to_socket_addrs()
        .map_err(|e| HttpError::Network(e.to_string()))?
        .next()
        .ok_or_else(|| HttpError::Network(format!("no address for {host}")))?;
    let timeout = if request.timeout_ms > 0 {
        Duration::from_millis(u64::from(request.timeout_ms)).min(TIMEOUT)
    } else {
        TIMEOUT
    };
    let mut stream = TcpStream::connect_timeout(&address, timeout).map_err(|e| {
        if e.kind() == std::io::ErrorKind::TimedOut {
            HttpError::Timeout
        } else {
            HttpError::Network(e.to_string())
        }
    })?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let mut head = format!(
        "{} {target} HTTP/1.1\r\nHost: {host}:{port}\r\n",
        request.method
    );
    for h in &request.headers {
        let lower = h.name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "host" | "content-length" | "connection" | "transfer-encoding"
        ) {
            continue;
        }
        head.push_str(&format!("{}: {}\r\n", h.name, h.value));
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        request.body.len()
    ));
    let io = |e: std::io::Error| {
        if matches!(
            e.kind(),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
        ) {
            HttpError::Timeout
        } else {
            HttpError::Network(e.to_string())
        }
    };
    stream.write_all(head.as_bytes()).map_err(io)?;
    stream.write_all(&request.body).map_err(io)?;
    stream.flush().map_err(io)?;

    let mut raw = Vec::new();
    Read::by_ref(&mut stream)
        .take(MAX_RESPONSE as u64)
        .read_to_end(&mut raw)
        .map_err(io)?;
    let end = header_end(&raw).ok_or_else(|| HttpError::Network("no response head".into()))?;
    let head_text = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut lines = head_text.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| HttpError::Network(format!("status line {status_line:?}")))?;
    let headers: Vec<Header> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| Header::new(n.trim(), v.trim()))
        .collect();
    let body_raw = &raw[end + 4..];
    let chunked = headers.iter().any(|h| {
        h.name.eq_ignore_ascii_case("transfer-encoding")
            && h.value.to_ascii_lowercase().contains("chunked")
    });
    let body = if request.method == "HEAD" || status == 204 || status == 304 {
        Vec::new()
    } else if chunked {
        dechunk(body_raw).map_err(HttpError::Network)?
    } else if let Some(length) = headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case("content-length"))
        .and_then(|h| h.value.parse::<usize>().ok())
    {
        body_raw
            .get(..length)
            .ok_or_else(|| HttpError::Network("a body cut short".into()))?
            .to_vec()
    } else {
        body_raw.to_vec()
    };
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

fn env(name: &str) -> String {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => value,
        _ => panic!("{name} is not set (run scripts/webdav-publish-test.sh)"),
    }
}

#[test]
#[ignore = "requires a live WebDAV server; run scripts/webdav-publish-test.sh"]
fn cli_over_loopback_http() {
    let args = brulion_qtjson::parse(env("BRULION_LIVE_CLI_ARGS").as_bytes())
        .ok()
        .and_then(|v| v.as_array().cloned())
        .expect("BRULION_LIVE_CLI_ARGS: a JSON array of strings");
    let out_file = env("BRULION_LIVE_CLI_OUT");
    let mut argv = vec!["brulion-cli".to_owned()];
    argv.extend(args.iter().map(|a| a.to_qstring()));

    let http = Rc::new(LoopbackHttp::default());
    let stepper = Rc::clone(&http);
    let ctx = Context::new().with_http(HttpDriver {
        http: Rc::clone(&http) as Rc<dyn Http>,
        step: Box::new(move || stepper.step()),
    });
    let mut stdin = Cursor::new(Vec::new());
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = {
        let mut streams = Streams {
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            stdout_is_terminal: false,
            stderr_is_terminal: false,
        };
        run_cli(&argv, ctx, &mut streams)
    };
    std::fs::write(&out_file, &stdout).expect("the command's output");
    std::fs::write(format!("{out_file}.code"), code.to_string()).expect("its exit code");
    std::io::stderr().write_all(&stderr).ok();
}
