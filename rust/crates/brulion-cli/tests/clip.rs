//! The Web Clipper in `brulion-cli-rs` (`tests/cli/tst_cli_clip.cpp`, docs/CLIPPER.md):
//! `clip save` (article with pictures from a local 127.0.0.1 HTTP server into a new page, the
//! journal and a heading's section — untouched bytes and CRLF kept — journal link, preview and
//! dry-run writing nothing, refusals), the native messaging host (`clip host`, browser launch
//! arguments, hello/folders/pages/headings/preview/clip with progress, multi-notebook routing,
//! unknown notebook, malformed/oversized/truncated frames), and host manifests (`clip install` /
//! `status` / `uninstall` / `manifest` in a private home).

use std::collections::HashMap;
use std::io::{BufReader, Cursor, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use brulion_cli::context::{Context, Settings};
use brulion_cli::{Streams, run as run_in_process};
use brulion_clipper::{FrameDecoder, MAX_INCOMING_BYTES, Os, current_os, encode_frame};
use brulion_qt::base64;
use brulion_qtjson::{Object, Value, parse};

const NOW: &str = "2026-11-20 18:30";
const TIME_LIMIT: Duration = Duration::from_secs(20);
const ARTYKUL_HTML: &str = include_str!("../../../../tests/data/clipper/fixtures/artykul.html");

fn png_bytes() -> Vec<u8> {
    base64::decode_lenient(
        b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNgAAIAAAUAAen63NgAAAAASUVORK5CYII=",
    )
}

/// Minimal HTTP/1.1 file server on `127.0.0.1` for picture download tests.
struct FileServer {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FileServer {
    fn start(files: HashMap<String, Vec<u8>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local addr").port();
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let path = req
                            .lines()
                            .next()
                            .and_then(|l| l.split_whitespace().nth(1))
                            .unwrap_or("");
                        if let Some(body) = files.get(path) {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.write_all(body);
                        } else {
                            let _ = stream.write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                        }
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            stop,
            thread: Some(thread),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }
}

impl Drop for FileServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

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

impl Sandbox {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("brulion-cli-clip-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home/run")).expect("private home");
        Sandbox { root, notebooks: 0 }
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn command(&self, args: &[&str], extra: &[(&str, &str)]) -> Command {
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
            .env_remove("APPIMAGE")
            .env_remove("LC_ALL")
            .env_remove("LC_MESSAGES")
            .env_remove("LANGUAGE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (name, value) in extra {
            command.env(name, value);
        }
        command
    }

    fn spawn(&self, args: &[&str], input: &[u8], extra: &[(&str, &str)]) -> Run {
        let mut child = self
            .command(args, extra)
            .spawn()
            .expect("the binary starts");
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
                break child.wait().expect("killed child");
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        if let Some(w) = writer {
            let _ = w.join();
        }
        let stdout = reader.map(|r| r.join().unwrap_or_default());
        let out = String::from_utf8_lossy(&stdout.unwrap_or_default()).into_owned();
        assert!(!timed_out, "{args:?} timed out; output: {out}");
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

    fn run(&self, vault: &str, args: &[&str]) -> Run {
        self.run_with(vault, args, b"")
    }

    fn run_with(&self, vault: &str, args: &[&str], input: &[u8]) -> Run {
        let mut all = vec!["--vault", vault, "--now", NOW];
        all.extend_from_slice(args);
        self.spawn(&all, input, &[])
    }

    fn vault(&mut self, files: &[(&str, &str)]) -> String {
        self.notebooks += 1;
        let dir = self.root.join(format!("Notatnik {}", self.notebooks));
        std::fs::create_dir_all(&dir).expect("notebook dir");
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
        std::fs::create_dir_all(parent).expect("parent dir");
    }
    std::fs::write(file, bytes).expect("write file");
}

fn read(dir: &str, name: &str) -> Vec<u8> {
    std::fs::read(Path::new(dir).join(name)).unwrap_or_default()
}

fn read_text(dir: &str, name: &str) -> String {
    String::from_utf8(read(dir, name)).expect("UTF-8")
}

fn exists(dir: &str, name: &str) -> bool {
    Path::new(dir).join(name).exists()
}

/// Interactive native-messaging host subprocess for framing tests.
struct HostProcess {
    child: Child,
    stdin: Option<std::process::ChildStdin>,
    stdout: Option<std::process::ChildStdout>,
    decoder: FrameDecoder,
}

impl HostProcess {
    fn spawn(sandbox: &Sandbox, args: &[&str], extra: &[(&str, &str)]) -> Self {
        let mut child = sandbox.command(args, extra).spawn().expect("host starts");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        Self {
            child,
            stdin,
            stdout,
            decoder: FrameDecoder::default(),
        }
    }

    fn send(&mut self, msg: &Object) {
        let frame = encode_frame(msg, MAX_INCOMING_BYTES as usize);
        self.send_raw(&frame);
    }

    fn send_raw(&mut self, bytes: &[u8]) {
        if let Some(stdin) = self.stdin.as_mut() {
            let _ = stdin.write_all(bytes);
            let _ = stdin.flush();
        }
    }

    /// Close stdin, read all remaining frames from stdout, and return `(exit_code, frames)`.
    fn finish_and_read_all(mut self) -> (i32, Vec<Object>) {
        drop(self.stdin.take());
        let mut out_bytes = Vec::new();
        if let Some(mut stdout) = self.stdout.take() {
            let _ = stdout.read_to_end(&mut out_bytes);
        }
        let status = self.child.wait().expect("host waits");
        self.decoder.feed(&out_bytes);
        let mut frames = Vec::new();
        while let Some(f) = self.decoder.next_frame() {
            frames.push(f.message);
        }
        (status.code().unwrap_or(-2), frames)
    }
}

impl Drop for HostProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn json_obj(raw: &str) -> Object {
    match parse(raw.as_bytes()) {
        Ok(Value::Object(o)) => o,
        other => panic!("expected JSON object, got {other:?}"),
    }
}

#[test]
fn article_into_new_page() {
    let mut files = HashMap::new();
    files.insert(
        "/artykuly/zdjecia/zolw-ma%C5%82y.jpg".to_owned(),
        png_bytes(),
    );
    let server = FileServer::start(files);

    let mut sandbox = Sandbox::new("article-new-page");
    let dir = sandbox.vault(&[]);
    let url = server.url("/artykuly/zolw-stepowy.html");
    let r = sandbox.run_with(
        &dir,
        &[
            "clip",
            "save",
            "--url",
            &url,
            "--title",
            "Żółw stepowy: w ogrodzie?",
            "--author",
            "Zofia Łęcka",
            "--published",
            "2026-11-19T08:15:00+01:00",
            "--tags",
            "gady, ogród zimą",
            "--folder",
            "Wycinki/Przyroda",
            "--journal-link",
            "--stdin",
        ],
        ARTYKUL_HTML.as_bytes(),
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(
        r.text("path"),
        "Wycinki/Przyroda/Żółw stepowy w ogrodzie.md"
    );
    assert!(r.flag("created"));
    assert_eq!(r.text("template"), "brulion");
    let pictures = r.result("pictures");
    assert_eq!(pictures.get("saved").to_integer(), 1);
    let failed = pictures
        .get("failed")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].get("reason").to_qstring(), "http");

    let page = read_text(&dir, "Wycinki/Przyroda/Żółw stepowy w ogrodzie.md");
    assert!(
        page.starts_with(&format!(
            "---\nsource: {url}\nauthor: Zofia Łęcka\npublished: 2026-11-19\n\
             clipped: 2026-11-20 18:30\ntags: [gady, ogród zimą]\n---\n\n"
        )),
        "{page}"
    );
    assert!(
        page.contains("![[zolw-mały.png]]\n\n*Żółw na trawie. Fot.*"),
        "{page}"
    );
    assert!(page.contains("```python\ndef temperatura(c):"), "{page}");
    assert!(page.contains("![](http://127.0.0.1:"), "{page}");
    assert!(!page.contains("tracker"), "{page}");
    assert_eq!(read(&dir, "assets/zolw-mały.png"), png_bytes());

    let journal = r.result("journal");
    assert_eq!(journal.get("path").to_qstring(), "journals/2026-11-20.md");
    assert_eq!(
        read_text(&dir, "journals/2026-11-20.md"),
        "- [[Żółw stepowy w ogrodzie]]\n"
    );

    // The same title again: a new page, never the first one.
    let again = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--url",
            &url,
            "--title",
            "żółw stepowy w ogrodzie",
            "--folder",
            "Wycinki/Przyroda",
            "--no-pictures",
            "--html",
            "<p>Inny</p>",
        ],
    );
    assert_eq!(again.code, 0, "{}", again.describe());
    assert_eq!(
        again.text("path"),
        "Wycinki/Przyroda/żółw stepowy w ogrodzie 2.md"
    );
}

/// A clip for a day whose page is encrypted, or whose link would go there: refused before anything
/// is made.
#[test]
fn an_encrypted_day_takes_no_clip() {
    let encrypted = "journals/2026-11-20.mdenc";
    let mut sandbox = Sandbox::new("encrypted-day");
    let dir = sandbox.vault(&[(encrypted, "{}")]);
    let place = ["--place", "journal"];
    let link = ["--folder", "Wycinki", "--journal-link"];
    for where_ in [&place[..], &link[..]] {
        let mut args = vec!["clip", "save", "--title", "Żółw", "--html", "<p>gad</p>"];
        args.extend_from_slice(where_);
        let r = sandbox.run(&dir, &args);
        assert_eq!(r.code, 4, "{where_:?}: {}", r.describe());
        assert!(r.out.contains("note_encrypted"), "{}", r.describe());
        assert!(r.out.contains(encrypted), "{}", r.describe());
        assert_eq!(read_text(&dir, encrypted), "{}");
        let made = |name: &str| std::path::Path::new(&dir).join(name).exists();
        assert!(!made("journals/2026-11-20.md"), "{where_:?}");
        assert!(!made("Wycinki"), "{where_:?}");
    }
}

#[test]
fn into_journal_and_heading() {
    let journal = "- [ ] Zadanie\r\n- \r\n";
    let reading = "# Czytelnia\r\n\r\n## Do przeczytania\r\n- [Stary](https://a.example/)\r\n\r\n## Przeczytane\r\n- nic\r\n";
    let mut sandbox = Sandbox::new("journal-heading");
    let dir = sandbox.vault(&[
        ("journals/2026-11-20.md", journal),
        ("Czytelnia.md", reading),
    ]);

    let r = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--place",
            "journal",
            "--url",
            "https://przyroda.example/a",
            "--title",
            "Żółw [stepowy]",
            "--selection",
            "<p>gad, który <b>źle znosi</b> chłód</p>",
            "--tags",
            "gady",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("template"), "link");
    assert_eq!(
        read_text(&dir, "journals/2026-11-20.md"),
        "- [ ] Zadanie\r\n- [Żółw \\[stepowy\\]](https://przyroda.example/a) #gady\r\n  > gad, który **źle znosi** chłód\r\n"
    );

    let r = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--page",
            "Czytelnia",
            "--heading",
            "Do przeczytania",
            "--url",
            "https://b.example/x",
            "--title",
            "Nowy",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Czytelnia.md");
    assert_eq!(
        read_text(&dir, "Czytelnia.md"),
        "# Czytelnia\r\n\r\n## Do przeczytania\r\n- [Stary](https://a.example/)\r\n- [Nowy](https://b.example/x)\r\n\r\n## Przeczytane\r\n- nic\r\n"
    );

    // An article with the Brulion template in the journal: its frontmatter as the block's properties.
    let r = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--place",
            "journal",
            "--template",
            "brulion",
            "--url",
            "https://c.example/",
            "--html",
            "<p>Akapit pierwszy.</p><p>Drugi.</p>",
            "--no-pictures",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    let j = read_text(&dir, "journals/2026-11-20.md");
    assert!(
        j.ends_with(
            "- Akapit pierwszy.\r\n  source:: https://c.example/\r\n  clipped:: 2026-11-20 18:30\r\n  \r\n  Drugi.\r\n"
        ),
        "{j:?}"
    );

    // A heading the page does not have, a page that is not there.
    let r = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--page",
            "Czytelnia",
            "--heading",
            "Brak",
            "--url",
            "https://b.example/",
        ],
    );
    assert_eq!((r.code, r.error_code()), (3, "under_not_found".to_owned()));
    let r = sandbox.run(
        &dir,
        &["clip", "save", "--page", "Nie ma", "--heading", "X"],
    );
    assert_eq!(r.code, 3, "{}", r.describe());
}

/// A page that is there and cannot be read (`chmod 200`) is no missing page and no empty one: a
/// clip under its heading, a clip with it as the template, and the host's `headings` of it fail
/// with `io_error` naming it, and nothing is written.
#[cfg(unix)]
#[test]
fn unreadable_page_is_an_io_error() {
    use std::os::unix::fs::PermissionsExt;

    let mut sandbox = Sandbox::new("unreadable");
    let page = "# Czytelnia\r\n\r\n## Do przeczytania\r\n- Zażółć gęślą jaźń\r\n";
    let template = "# {{title}}\r\nŹródło: {{url}}\r\n";
    let dir = sandbox.vault(&[("Czytelnia.md", page), ("templates/Łąka.md", template)]);
    let files = ["Czytelnia.md", "templates/Łąka.md"];
    let set_mode = |mode: u32| {
        for name in files {
            let file = Path::new(&dir).join(name);
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).expect("chmod");
        }
    };
    set_mode(0o200);
    if std::fs::read(Path::new(&dir).join("Czytelnia.md")).is_ok() {
        // (root reads it anyway: nothing to check)
        set_mode(0o644);
        return;
    }
    let under_heading = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--page",
            "Czytelnia",
            "--heading",
            "Do przeczytania",
            "--url",
            "https://przyroda.example/żółw",
            "--title",
            "Żółw",
        ],
    );
    let with_template = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--place",
            "journal",
            "--template",
            "templates/Łąka",
            "--url",
            "https://przyroda.example/łąka",
            "--title",
            "Łąka",
        ],
    );
    let mut host = HostProcess::spawn(&sandbox, &["clip", "host"], &[("BRULION_VAULT", &dir)]);
    host.send(&json_obj(
        r#"{"type":"headings","id":1,"page":"Czytelnia.md"}"#,
    ));
    let (host_code, replies) = host.finish_and_read_all();
    set_mode(0o644);
    for (path, r) in [
        ("Czytelnia.md", &under_heading),
        ("templates/Łąka.md", &with_template),
    ] {
        assert_ne!(r.code, 0, "{}", r.describe());
        assert_eq!(r.error_code(), "io_error", "{}", r.describe());
        let error = r.json.value("error");
        assert_eq!(error.get("details").get("path").to_qstring(), path);
        assert!(
            error.get("message").to_qstring().contains(path),
            "{}",
            r.describe()
        );
    }
    assert_eq!(host_code, 0);
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].value("type").to_qstring(), "error");
    assert_eq!(replies[0].value("code").to_qstring(), "io_error");
    assert_eq!(
        replies[0].value("details").get("path").to_qstring(),
        "Czytelnia.md"
    );
    assert_eq!(read(&dir, "Czytelnia.md"), page.as_bytes());
    assert_eq!(read(&dir, "templates/Łąka.md"), template.as_bytes());
    assert!(!exists(&dir, "journals/2026-11-20.md"));
}

#[test]
fn preview_and_dry_run_write_nothing() {
    let mut sandbox = Sandbox::new("preview-dry-run");
    let dir = sandbox.vault(&[]);
    let r = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--preview",
            "--url",
            "https://a.example/",
            "--title",
            "Podgląd",
            "--html",
            "<h2>Śródtytuł</h2><p>Tekst <img src=\"/a.png\" alt=\"A\"></p>",
            "--template",
            "joplin",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Podgląd.md");
    assert!(
        r.text("markdown")
            .contains("## Śródtytuł\n\nTekst ![A](https://a.example/a.png)"),
        "{}",
        r.out
    );

    let r = sandbox.run(
        &dir,
        &[
            "--dry-run",
            "clip",
            "save",
            "--url",
            "https://a.example/",
            "--title",
            "Próba",
            "--html",
            "<p>x</p>",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert!(r.text("diff").contains("+++ b/Próba.md"));
    let entries: Vec<_> = std::fs::read_dir(&dir).expect("read dir").collect();
    assert!(entries.is_empty());

    // Read-only: refused.
    let r = sandbox.run(&dir, &["--read-only", "clip", "save", "--html", "<p>x</p>"]);
    assert_eq!(r.code, 7, "{}", r.describe());
}

#[test]
fn refusals() {
    let mut sandbox = Sandbox::new("refusals");
    let dir = sandbox.vault(&[]);
    let r = sandbox.run(
        &dir,
        &["clip", "save", "--folder", "../poza", "--html", "<p>x</p>"],
    );
    assert_eq!((r.code, r.error_code()), (2, "bad_folder".to_owned()));
    let r = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--folder",
            ".git/hooks",
            "--html",
            "<p>x</p>",
        ],
    );
    assert_eq!(r.error_code(), "bad_folder");
    let r = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--template",
            "nie-ma-takiego",
            "--html",
            "<p>x</p>",
        ],
    );
    assert_eq!(r.code, 3, "{}", r.describe());
    // A title that walks out of the folder is only a name.
    let r = sandbox.run(
        &dir,
        &[
            "clip",
            "save",
            "--title",
            "../../etc/passwd",
            "--html",
            "<p>x</p>",
            "--folder",
            "Wycinki",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.text("path"), "Wycinki/etc passwd.md");
    assert!(exists(&dir, "Wycinki/etc passwd.md"));
}

/// Custom settings for in-process multi-notebook host testing (the INI reader `brulion-qsettings`
/// is not merged yet).
struct AppNotebooks {
    current: String,
    recent: Vec<String>,
}

impl Settings for AppNotebooks {
    fn value(&self, key: &str) -> Option<String> {
        (key == "vaults/current" && !self.current.is_empty()).then(|| self.current.clone())
    }

    fn recent_vaults(&self) -> Vec<String> {
        self.recent.clone()
    }
}

#[test]
fn host_multi_notebook_in_process() {
    let mut sandbox = Sandbox::new("host-multi");
    let dir = sandbox.vault(&[
        (
            "Czytelnia.md",
            "# Czytelnia\n\n## Do przeczytania\n- a\n### Pilne\n",
        ),
        ("Projekty/Dom.md", "x\n"),
        ("templates/Przepis.md", "# {{title}}\n{{content}}\n"),
    ]);
    let other = sandbox.vault(&[]);
    let home_env = sandbox.home().to_string_lossy().into_owned();

    let clip_json = r#"{"kind":"selection","url":"https://przyroda.example/a","title":"Żółw","selectionHtml":"<p>gad</p>","place":{"kind":"heading","page":"Czytelnia.md","heading":"Do przeczytania"}}"#;
    let requests = [
        json_obj(r#"{"type":"hello","id":1}"#),
        json_obj(r#"{"type":"pages","id":"p","query":"czyt"}"#),
        json_obj(r#"{"type":"headings","id":3,"page":"Czytelnia.md"}"#),
        json_obj(&format!(
            r#"{{"type":"preview","id":4,"clip":{clip_json}}}"#
        )),
        json_obj(&format!(
            r#"{{"type":"clip","id":5,"clip":{clip_json},"progress":true}}"#
        )),
        json_obj(&format!(
            r#"{{"type":"clip","id":6,"vault":"{}","clip":{{"kind":"bookmark","url":"https://d.example/","place":{{"kind":"journal"}}}}}}"#,
            other.replace('\\', "\\\\")
        )),
        json_obj(&format!(
            r#"{{"type":"folders","id":7,"vault":"{}"}}"#,
            sandbox.root.to_string_lossy().replace('\\', "\\\\")
        )),
        json_obj(r#"{"type":"clip","id":8,"clip":{"place":{"folder":"../../x"}}}"#),
        json_obj(r#"{"type":"rm -rf","id":9}"#),
    ];
    let mut input = Vec::new();
    for msg in &requests {
        input.extend_from_slice(&encode_frame(msg, MAX_INCOMING_BYTES as usize));
    }
    // Malformed frame followed by a bad headings path.
    input.extend_from_slice(b"\x05\x00\x00\x00{oops");
    input.extend_from_slice(&encode_frame(
        &json_obj(r#"{"type":"headings","id":10,"page":"../../etc/passwd"}"#),
        MAX_INCOMING_BYTES as usize,
    ));

    let ctx = Context::new()
        .with_settings(Box::new(AppNotebooks {
            current: dir.clone(),
            recent: vec![dir.clone(), other.clone()],
        }))
        .with_environment(Box::new(move |name| match name {
            "HOME" => Some(home_env.clone()),
            "XDG_CONFIG_HOME" => Some(format!("{home_env}/config")),
            "XDG_DATA_HOME" => Some(format!("{home_env}/data")),
            "XDG_CACHE_HOME" => Some(format!("{home_env}/cache")),
            _ => None,
        }));
    let mut stdin = BufReader::new(Cursor::new(input));
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let argv = [
        "brulion-cli-rs".to_owned(),
        "--now".to_owned(),
        NOW.to_owned(),
        "clip".to_owned(),
        "host".to_owned(),
    ];
    let code = run_in_process(
        &argv,
        ctx,
        &mut Streams {
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            stdout_is_terminal: false,
            stderr_is_terminal: false,
        },
    );
    assert_eq!(code, 0);

    let mut decoder = FrameDecoder::default();
    decoder.feed(&stdout);
    let mut replies = Vec::new();
    while let Some(f) = decoder.next_frame() {
        replies.push(f.message);
    }
    assert_eq!(replies.len(), 11);

    // 0: hello
    assert_eq!(replies[0].value("type").to_qstring(), "hello");
    assert_eq!(replies[0].value("id").to_integer(), 1);
    assert_eq!(replies[0].value("protocol").to_integer(), 1);
    assert_eq!(
        replies[0].value("notebooks").as_array().map(Vec::len),
        Some(2)
    );
    assert_eq!(replies[0].value("notebook").get("path").to_qstring(), dir);
    assert!(
        replies[0]
            .value("folders")
            .as_array()
            .is_some_and(|fs| fs.iter().any(|f| f.to_qstring() == "Projekty"))
    );
    let templates = replies[0]
        .value("templates")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(templates[0].get("id").to_qstring(), "brulion");
    assert_eq!(
        templates.last().unwrap().get("page").to_qstring(),
        "templates/Przepis.md"
    );

    // 1: pages
    assert_eq!(
        replies[1].value("pages").at(0).get("path").to_qstring(),
        "Czytelnia.md"
    );
    // 2: headings
    assert_eq!(
        replies[2].value("headings").as_array().map(Vec::len),
        Some(3)
    );
    assert_eq!(
        replies[2].value("headings").at(1).get("text").to_qstring(),
        "Do przeczytania"
    );
    // 3: preview
    assert_eq!(replies[3].value("type").to_qstring(), "preview");
    assert_eq!(
        replies[3].value("result").get("markdown").to_qstring(),
        "[Żółw](https://przyroda.example/a)\n> gad\n"
    );
    // 4: clip
    assert_eq!(replies[4].value("type").to_qstring(), "clip");
    assert_eq!(
        replies[4].value("result").get("path").to_qstring(),
        "Czytelnia.md"
    );
    assert_eq!(
        read_text(&dir, "Czytelnia.md"),
        "# Czytelnia\n\n## Do przeczytania\n- a\n### Pilne\n- [Żółw](https://przyroda.example/a)\n  > gad\n"
    );
    // 5: clip into `other`
    assert_eq!(
        replies[5].value("result").get("path").to_qstring(),
        "journals/2026-11-20.md"
    );
    assert!(exists(&other, "journals/2026-11-20.md"));
    // 6: unknown notebook
    assert_eq!(replies[6].value("type").to_qstring(), "error");
    assert_eq!(replies[6].value("code").to_qstring(), "unknown_notebook");
    // 7..10: hostile / malformed frames
    assert_eq!(replies[7].value("code").to_qstring(), "bad_folder");
    assert_eq!(replies[8].value("code").to_qstring(), "unknown_type");
    assert_eq!(replies[9].value("code").to_qstring(), "invalid_json");
    assert_eq!(replies[10].value("type").to_qstring(), "error");
}

#[test]
fn host_ends_on_oversized_and_truncated_frames() {
    let mut sandbox = Sandbox::new("host-frames");
    let dir = sandbox.vault(&[]);

    let mut h = HostProcess::spawn(&sandbox, &["clip", "host"], &[("BRULION_VAULT", &dir)]);
    let mut oversized = vec![0xffu8, 0xff, 0xff, 0x7f];
    oversized.extend(std::iter::repeat_n(b'x', 100));
    h.send_raw(&oversized);
    let (code, replies) = h.finish_and_read_all();
    assert_eq!(code, 2);
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].value("code").to_qstring(), "too_large");

    let mut cut = HostProcess::spawn(&sandbox, &["clip", "host"], &[("BRULION_VAULT", &dir)]);
    cut.send_raw(b"\x20\x00\x00\x00{\"type\":");
    let (code, replies) = cut.finish_and_read_all();
    assert_eq!(code, 2);
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].value("code").to_qstring(), "truncated");
}

#[test]
fn browsers_start_the_host() {
    let mut sandbox = Sandbox::new("browser-launch");
    let dir = sandbox.vault(&[]);
    let firefox_manifest = format!(
        "{}/.mozilla/native-messaging-hosts/io.github.januszbit.brulion.json",
        sandbox.home().to_string_lossy()
    );
    let launches: Vec<Vec<&str>> = vec![
        vec!["chrome-extension://calcbkckojhmdfecpcohaangneahmkgg/"],
        vec![&firefox_manifest, "brulion-clipper@januszbit.github.io"],
    ];
    for args in launches {
        let mut h = HostProcess::spawn(&sandbox, &args, &[("BRULION_VAULT", &dir)]);
        h.send(&json_obj(r#"{"type":"hello","id":"x"}"#));
        let (code, replies) = h.finish_and_read_all();
        assert_eq!(code, 0, "{args:?}");
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].value("type").to_qstring(), "hello");
        assert_eq!(replies[0].value("notebook").get("path").to_qstring(), dir);
    }
}

#[test]
fn host_without_notebook() {
    let sandbox = Sandbox::new("host-no-vault");
    let mut h = HostProcess::spawn(&sandbox, &["clip", "host"], &[]);
    h.send(&json_obj(r#"{"type":"hello","id":1}"#));
    let (code, replies) = h.finish_and_read_all();
    assert_eq!(code, 0);
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].value("type").to_qstring(), "hello");
    assert_eq!(
        replies[0].value("notebookError").get("code").to_qstring(),
        "no_vault"
    );
}

#[test]
fn install_status_uninstall() {
    if current_os() != Os::Linux {
        return;
    }
    let sandbox = Sandbox::new("install-status");
    let program = PathBuf::from(env!("CARGO_BIN_EXE_brulion-cli-rs"))
        .to_string_lossy()
        .into_owned();

    // No browser in the private home: nothing installed, said so.
    let r = sandbox.cli(&["clip", "install"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("installed").len(), 0);
    assert_eq!(r.array("skipped").len(), 5);

    // Chromium found (its profile folder), Firefox named.
    std::fs::create_dir_all(sandbox.home().join("config/chromium")).expect("chromium dir");
    let r = sandbox.cli(&[
        "clip",
        "install",
        "--browser",
        "chromium,firefox",
        "--extension-id",
        "abcdefghijklmnopabcdefghijklmnop",
    ]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("installed").len(), 2);

    let chromium = sandbox
        .home()
        .join("config/chromium/NativeMessagingHosts/io.github.januszbit.brulion.json");
    let firefox = sandbox
        .home()
        .join(".mozilla/native-messaging-hosts/io.github.januszbit.brulion.json");
    let cm = parse(&std::fs::read(&chromium).expect("chromium manifest")).expect("json");
    assert_eq!(cm.get("path").to_qstring(), program);
    assert_eq!(cm.get("allowed_origins").as_array().map(Vec::len), Some(2));
    let fm = parse(&std::fs::read(&firefox).expect("firefox manifest")).expect("json");
    assert_eq!(
        fm.get("allowed_extensions")
            .as_array()
            .cloned()
            .unwrap_or_default(),
        vec![Value::from("brulion-clipper@januszbit.github.io")]
    );

    let r = sandbox.cli(&["clip", "status"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let mut connected = 0;
    for b in r.array("browsers") {
        if b.get("installed").to_bool() {
            connected += 1;
            assert!(b.get("programExists").to_bool());
            assert!(b.get("thisProgram").to_bool());
            assert!(b.get("extensionAllowed").to_bool());
        }
    }
    assert_eq!(connected, 2);

    // Another program's manifest of another name stays.
    let foreign = sandbox
        .home()
        .join(".mozilla/native-messaging-hosts/org.example.other.json");
    write_file(&foreign, br#"{"name":"org.example.other"}"#);
    let r = sandbox.cli(&["clip", "uninstall"]);
    assert_eq!(r.code, 0, "{}", r.describe());
    assert_eq!(r.array("removed").len(), 2);
    assert!(!chromium.exists());
    assert!(!firefox.exists());
    assert!(foreign.exists());

    let r = sandbox.cli(&["clip", "install", "--browser", "opera"]);
    assert_eq!((r.code, r.error_code()), (2, "unknown_browser".to_owned()));
}

#[test]
fn manifest_for_packages() {
    let sandbox = Sandbox::new("manifest");
    let r = sandbox.cli(&[
        "clip",
        "manifest",
        "firefox",
        "--program",
        "/run/current-system/sw/bin/brulion-cli",
    ]);
    assert_eq!(r.code, 0, "{}", r.describe());
    let m = parse(r.out.as_bytes()).expect("manifest json");
    assert_eq!(m.get("name").to_qstring(), "io.github.januszbit.brulion");
    assert_eq!(
        m.get("path").to_qstring(),
        "/run/current-system/sw/bin/brulion-cli"
    );
    assert_eq!(m.get("type").to_qstring(), "stdio");
    assert!(!m.get("allowed_extensions").is_undefined());
}

#[test]
fn clip_archive_refuses_loopback_private_and_read_only() {
    let mut sandbox = Sandbox::new("clip_archive_guards");
    let dir = sandbox.vault(&[]);
    for blocked in [
        "http://127.0.0.1:8080/secret",
        "http://localhost/admin",
        "http://192.168.1.1/status",
        "https://user:pass@example.org/post",
        "file:///etc/passwd",
    ] {
        let r = sandbox.run_with(&dir, &["clip", "archive", blocked, "--preview"], &[]);
        assert_ne!(
            r.code,
            0,
            "expected refusal for {blocked}: {}",
            r.describe()
        );
        assert_eq!(r.error_code(), "invalid_url", "{}", r.describe());
    }

    let ro = sandbox.run_with(
        &dir,
        &["--read-only", "clip", "archive", "https://example.org/post"],
        &[],
    );
    assert_ne!(ro.code, 0, "expected read-only refusal: {}", ro.describe());
    assert_eq!(ro.error_code(), "read_only", "{}", ro.describe());
}

#[test]
fn clip_archive_is_exposed_as_mcp_tool() {
    let default_policy = brulion_cli::mcp::McpPolicy::default();
    let found = brulion_cli::mcp::find_tool("brulion_clip_archive", &default_policy);
    assert!(
        found.is_some(),
        "expected brulion_clip_archive in MCP tools"
    );

    let read_only_policy = brulion_cli::mcp::McpPolicy {
        read_only: true,
        ..default_policy
    };
    assert!(
        brulion_cli::mcp::find_tool("brulion_clip_archive", &read_only_policy).is_none(),
        "write tool brulion_clip_archive must not be offered under read_only"
    );
}
