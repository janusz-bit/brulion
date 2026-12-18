//! The shipped `brulion-cli-rs` binary publishing to a WebDAV server over real HTTP: the binary's
//! own default HTTP driver (`main.rs` plugs in `brulion_cli::http_driver`), not a test double.
//!
//! The server is a small in-memory WebDAV folder on the loopback (PROPFIND, MKCOL, PUT, DELETE,
//! GET with Basic authentication, ETags, `If-Match` / `If-None-Match`), recording every request.
//! The notebook, the user name and the passwords carry Polish letters (`ąćęłńóśźż`).
//!
//! Before the default driver existed every `publish run` to a remote target ended with `network`
//! (`Context::new()` had no `Http`): these tests failed with exit 5 and `"network"`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use brulion_qtjson::{Object, parse};
use brulion_sync::davxml::{DavResource, write_multistatus};

const DAV_USER: &str = "użytkownik-łąka";
const DAV_PASSWORD: &str = "hasło-żółć-ąęśćńó";

/// One request the server saw.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    /// Decoded path.
    path: String,
    authorization: String,
    if_none_match: String,
    body: Vec<u8>,
    status: u16,
}

#[derive(Default)]
struct Store {
    files: BTreeMap<String, (Vec<u8>, u64)>,
    dirs: BTreeSet<String>,
    next_etag: u64,
    seen: Vec<Seen>,
}

struct Server {
    port: u16,
    store: Arc<Mutex<Store>>,
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&text[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode(path: &str) -> String {
    let mut out = String::new();
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Server {
    fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let port = listener.local_addr().expect("its address").port();
        let store = Arc::new(Mutex::new(Store::default()));
        store.lock().unwrap().dirs.insert("/dav".to_owned());
        let shared = Arc::clone(&store);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let store = Arc::clone(&shared);
                thread::spawn(move || handle(stream, &store));
            }
        });
        Server { port, store }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/dav/", self.port)
    }

    fn seen(&self) -> Vec<Seen> {
        self.store.lock().unwrap().seen.clone()
    }

    fn clear_seen(&self) {
        self.store.lock().unwrap().seen.clear();
    }
}

fn handle(stream: TcpStream, store: &Mutex<Store>) {
    let mut reader = BufReader::new(stream.try_clone().expect("a clone"));
    let mut writer = stream;
    {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let mut parts = line.split_whitespace();
        let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
            return;
        };
        let (method, target) = (method.to_owned(), target.to_owned());
        let mut headers = BTreeMap::new();
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                break;
            }
            if let Some((n, v)) = h.split_once(':') {
                headers.insert(n.trim().to_ascii_lowercase(), v.trim().to_owned());
            }
        }
        let length: usize = headers
            .get("content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let path = percent_decode(target.split('?').next().unwrap_or(""));
        let header = |name: &str| headers.get(name).cloned().unwrap_or_default();
        let expected = format!(
            "Basic {}",
            base64(format!("{DAV_USER}:{DAV_PASSWORD}").as_bytes())
        );
        let (status, extra, answer) = if header("authorization") != expected {
            (
                401,
                vec![("WWW-Authenticate", "Basic realm=\"dav\"".to_owned())],
                Vec::new(),
            )
        } else {
            respond(store, &method, &path, &header, &body)
        };
        store.lock().unwrap().seen.push(Seen {
            method: method.clone(),
            path,
            authorization: header("authorization"),
            if_none_match: header("if-none-match"),
            body,
            status,
        });
        let mut head = format!(
            "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
            if method == "HEAD" { 0 } else { answer.len() }
        );
        for (n, v) in extra {
            head.push_str(&format!("{n}: {v}\r\n"));
        }
        head.push_str("\r\n");
        let _ = writer.write_all(head.as_bytes());
        if method != "HEAD" {
            let _ = writer.write_all(&answer);
        }
        let _ = writer.flush();
    }
}

type Answer = (u16, Vec<(&'static str, String)>, Vec<u8>);

fn respond(
    store: &Mutex<Store>,
    method: &str,
    path: &str,
    header: &dyn Fn(&str) -> String,
    body: &[u8],
) -> Answer {
    let mut store = store.lock().unwrap();
    let key = path.trim_end_matches('/').to_owned();
    let parent = key.rsplit_once('/').map_or("", |(p, _)| p).to_owned();
    match method {
        "PROPFIND" => {
            if !store.dirs.contains(&key) {
                return (404, Vec::new(), Vec::new());
            }
            let mut resources = vec![DavResource {
                href: format!("{}/", percent_encode(&key)),
                is_collection: true,
                etag: "dir".to_owned(),
                ..DavResource::default()
            }];
            let depth1 = header("depth") != "0";
            if depth1 {
                let child_of = |p: &str| p.rsplit_once('/').is_some_and(|(d, _)| d == key);
                for dir in store.dirs.iter().filter(|d| child_of(d)) {
                    resources.push(DavResource {
                        href: format!("{}/", percent_encode(dir)),
                        is_collection: true,
                        etag: "dir".to_owned(),
                        ..DavResource::default()
                    });
                }
                for (file, (data, etag)) in store.files.iter().filter(|(f, _)| child_of(f)) {
                    resources.push(DavResource {
                        href: percent_encode(file),
                        etag: format!("e{etag}"),
                        size: i64::try_from(data.len()).unwrap_or(0),
                        mtime: 1_700_000_000_000,
                        ..DavResource::default()
                    });
                }
            }
            (
                207,
                vec![("Content-Type", "application/xml; charset=utf-8".to_owned())],
                write_multistatus(&resources),
            )
        }
        "MKCOL" => {
            if store.dirs.contains(&key) || store.files.contains_key(&key) {
                (405, Vec::new(), Vec::new())
            } else if !store.dirs.contains(&parent) {
                (409, Vec::new(), Vec::new())
            } else {
                store.dirs.insert(key);
                (201, Vec::new(), Vec::new())
            }
        }
        "PUT" => {
            if !store.dirs.contains(&parent) {
                return (409, Vec::new(), Vec::new());
            }
            let existing = store.files.get(&key).map(|(_, e)| *e);
            let none_match = header("if-none-match");
            let if_match = header("if-match");
            if (none_match == "*" && existing.is_some())
                || (!if_match.is_empty()
                    && existing.map(|e| format!("\"e{e}\"")).as_deref() != Some(&if_match))
            {
                return (412, Vec::new(), Vec::new());
            }
            store.next_etag += 1;
            let etag = store.next_etag;
            store.files.insert(key, (body.to_vec(), etag));
            (
                if existing.is_some() { 204 } else { 201 },
                vec![("ETag", format!("\"e{etag}\""))],
                Vec::new(),
            )
        }
        "DELETE" => {
            if store.files.remove(&key).is_some() {
                (204, Vec::new(), Vec::new())
            } else {
                (404, Vec::new(), Vec::new())
            }
        }
        "GET" | "HEAD" => match store.files.get(&key) {
            Some((data, etag)) => (200, vec![("ETag", format!("\"e{etag}\""))], data.clone()),
            None => (404, Vec::new(), Vec::new()),
        },
        _ => (405, Vec::new(), Vec::new()),
    }
}

// ---- Driving the binary -------------------------------------------------------------------------

struct Workspace {
    root: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Workspace {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("publish-binary-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).expect("a home");
        Workspace { root }
    }

    fn vault(&self) -> PathBuf {
        self.root.join("Notatnik łąkowy")
    }

    fn write(&self, relative: &str, content: &[u8]) {
        let path = self.vault().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).expect("folders");
        std::fs::write(path, content).expect("a file");
    }

    /// Runs the shipped binary; `stdin` goes to its standard input.
    fn cli(&self, args: &[&str], stdin: &str) -> (i32, String, Object) {
        let home = self.root.join("home");
        let mut child = Command::new(env!("CARGO_BIN_EXE_brulion-cli-rs"))
            .env_clear()
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("LANGUAGE", "en")
            .env("LC_ALL", "C.UTF-8")
            .arg("--vault")
            .arg(self.vault())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the binary starts");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .expect("its input");
        let output = child.wait_with_output().expect("it ends");
        let out = String::from_utf8_lossy(&output.stdout).into_owned();
        let json = parse(out.as_bytes())
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        (output.status.code().unwrap_or(-1), out, json)
    }

    /// Adds the target "Rodzina" with its password, selecting the folder `Blog`.
    fn add_target(&self, server: &Server, password: &str) {
        let url = server.url();
        let secret = format!("{password}\n");
        let steps: Vec<(Vec<&str>, &str)> = vec![
            (
                vec![
                    "publish",
                    "add",
                    "webdav",
                    "Rodzina",
                    "--url",
                    &url,
                    "--username",
                    DAV_USER,
                ],
                "",
            ),
            (
                vec!["publish", "include", "Rodzina", "--folder", "Blog"],
                "",
            ),
            (vec!["publish", "secret", "Rodzina", "--stdin"], &secret),
        ];
        for (args, input) in steps {
            let (code, out, _) = self.cli(&args, input);
            assert_eq!(code, 0, "{args:?}: {out}");
        }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn notebook(ws: &Workspace) {
    let (code, out, _) = ws.cli(&["init", ws.vault().to_str().unwrap()], "");
    assert_eq!(code, 0, "{out}");
    ws.write(
        "Blog/Pierwszy wpis.md",
        "# Pierwszy wpis\n\nZażółć gęślą jaźń, zobacz [[Drugi wpis]].\n".as_bytes(),
    );
    ws.write(
        "Blog/Drugi wpis.md",
        "# Drugi wpis\n\nŁódź, Śląsk, żółć.\n".as_bytes(),
    );
}

fn done(json: &Object, key: &str) -> i64 {
    json.value("result").get("done").get(key).to_integer()
}

#[test]
fn publish_run_uploads_to_webdav_over_real_http() {
    let server = Server::start();
    let ws = Workspace::new("upload");
    notebook(&ws);
    ws.add_target(&server, DAV_PASSWORD);

    let (code, out, json) = ws.cli(&["publish", "run", "Rodzina"], "");
    assert_eq!(code, 0, "publish run: {out}");
    assert!(done(&json, "uploaded") >= 3, "{out}");

    let seen = server.seen();
    let puts: Vec<&Seen> = seen.iter().filter(|s| s.method == "PUT").collect();
    assert!(puts.len() >= 3, "{seen:#?}");
    let expected = format!(
        "Basic {}",
        base64(format!("{DAV_USER}:{DAV_PASSWORD}").as_bytes())
    );
    for request in &seen {
        assert_eq!(request.authorization, expected, "{request:?}");
    }
    // A new file is uploaded only if nobody else created it meanwhile.
    for put in &puts {
        assert_eq!(put.if_none_match, "*", "{put:?}");
        assert_eq!(put.status, 201, "{put:?}");
    }
    // The notes' Polish text arrives byte for byte in some uploaded page.
    let uploaded_text: Vec<String> = puts
        .iter()
        .map(|p| String::from_utf8_lossy(&p.body).into_owned())
        .collect();
    assert!(
        uploaded_text
            .iter()
            .any(|t| t.contains("Zażółć gęślą jaźń")),
        "no page with the Polish text: {:?}",
        puts.iter().map(|p| &p.path).collect::<Vec<_>>()
    );
    assert!(
        server
            .store
            .lock()
            .unwrap()
            .files
            .keys()
            .any(|k| k.contains("pierwszy-wpis") || k.contains("Pierwszy")),
        "{:?}",
        server
            .store
            .lock()
            .unwrap()
            .files
            .keys()
            .collect::<Vec<_>>()
    );

    // The second run finds everything in place: nothing is written again.
    server.clear_seen();
    let (code, out, json) = ws.cli(&["publish", "run", "Rodzina"], "");
    assert_eq!(code, 0, "second publish run: {out}");
    assert_eq!(done(&json, "uploaded"), 0, "{out}");
    assert_eq!(done(&json, "updated"), 0, "{out}");
    assert!(done(&json, "unchanged") >= 3, "{out}");
    assert!(
        server.seen().iter().all(|s| s.method != "PUT"),
        "{:#?}",
        server.seen()
    );
}

#[test]
fn a_refused_password_is_an_answer_not_a_network_failure() {
    let server = Server::start();
    let ws = Workspace::new("auth");
    notebook(&ws);
    ws.add_target(&server, "złe-hasło");

    let (code, out, _) = ws.cli(&["publish", "run", "Rodzina"], "");
    assert_ne!(code, 0, "{out}");
    // The server's 401 reached the publisher as a status (auth), not as "network".
    assert!(
        !out.contains("\"network\"") && server.seen().iter().any(|s| s.status == 401),
        "{out} / {:#?}",
        server.seen()
    );
}
