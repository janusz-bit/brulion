//! The portal's file picker (`filechooser`): the options a request becomes, the Request object's
//! path, file:// URIs as paths; and the whole exchange with a fake xdg-desktop-portal on a
//! private session bus — OpenFile and SaveFile answered through the Request's Response signal
//! (chosen files with Polish names, a cancel, an answer at once), a bus without a portal. Skipped
//! without dbus-daemon on PATH.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use atrament_freedesktop::filechooser::*;
use atrament_ui::platform::{FilePickKind, FilePickRequest};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

#[test]
fn request_paths_and_uris() {
    assert_eq!(
        request_path(":1.42", "atrament3"),
        "/org/freedesktop/portal/desktop/request/1_42/atrament3"
    );
    assert_eq!(
        path_from_uri("file:///home/ola/Notatki/za%C5%BC%C3%B3%C5%82%C4%87%20ja%C5%BA%C5%84.md"),
        "/home/ola/Notatki/zażółć jaźń.md"
    );
    assert_eq!(path_from_uri("file://localhost/tmp/a%2Fb"), "/tmp/a/b");
    // Malformed escapes stay as they are; bytes that are no UTF-8: the URI.
    assert_eq!(path_from_uri("file:///tmp/100%"), "/tmp/100%");
    assert_eq!(path_from_uri("file:///tmp/%zz"), "/tmp/%zz");
    assert_eq!(path_from_uri("file:///tmp/%ff"), "file:///tmp/%ff");
    assert_eq!(path_from_uri("file://host-only"), "file://host-only");
    // Not a local file: the URI.
    assert_eq!(
        path_from_uri("sftp://serwer/dom/ł.txt"),
        "sftp://serwer/dom/ł.txt"
    );
}

#[test]
fn options_from_a_request() {
    let get = |o: &HashMap<&str, OwnedValue>, k: &str| o.get(k).map(|v| format!("{:?}", **v));
    let mut r = FilePickRequest {
        mime_types: vec!["image/*".into(), "application/pdf".into()],
        title: "Wybierz obraz".into(),
        ..FilePickRequest::default()
    };
    let o = portal_options(&r, "atrament1");
    assert!(get(&o, "handle_token").unwrap().contains("atrament1"));
    assert!(get(&o, "multiple").is_none() && get(&o, "directory").is_none());
    let filters = get(&o, "filters").expect("the types as a filter");
    assert!(filters.contains("image/*") && filters.contains("application/pdf"));
    r.kind = FilePickKind::OpenFiles;
    assert!(
        get(&portal_options(&r, "t"), "multiple")
            .unwrap()
            .contains("true")
    );
    r.kind = FilePickKind::OpenFolder;
    let o = portal_options(&r, "t");
    assert!(get(&o, "directory").unwrap().contains("true"));
    assert!(get(&o, "filters").is_none(), "a folder has no types");
    r.kind = FilePickKind::SaveFile;
    r.suggested_name = "Notatka — środa.md".into();
    r.mime_types.clear();
    let o = portal_options(&r, "t");
    assert!(
        get(&o, "current_name")
            .unwrap()
            .contains("Notatka — środa.md")
    );
    assert!(get(&o, "filters").is_none());
}

/// A session bus of its own that activates nothing (as tests/appearance.rs's).
struct Bus {
    daemon: Child,
    address: String,
    dir: PathBuf,
}

impl Bus {
    fn start(name: &str) -> Option<Bus> {
        let dir =
            std::env::temp_dir().join(format!("atrament-fc-bus-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        let config = dir.join("bus.conf");
        std::fs::write(
            &config,
            "<busconfig>\n  <type>session</type>\n  <listen>unix:tmpdir=/tmp</listen>\n  \
             <policy context=\"default\">\n    <allow send_destination=\"*\" eavesdrop=\"true\"/>\n    \
             <allow eavesdrop=\"true\"/>\n    <allow own=\"*\"/>\n  </policy>\n</busconfig>\n",
        )
        .ok()?;
        let mut daemon = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let mut line = String::new();
        BufReader::new(daemon.stdout.take()?)
            .read_line(&mut line)
            .ok()?;
        Some(Bus {
            daemon,
            address: line.trim().to_string(),
            dir,
        })
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What the fake portal answers next, and what it was asked.
#[derive(Default)]
struct Script {
    code: u32,
    uris: Vec<String>,
    /// The answer before the call returns (a portal that answers at once).
    at_once: bool,
    asked: Vec<(String, String, String, Vec<String>)>,
}

struct FakeChooser {
    script: Arc<Mutex<Script>>,
}

impl FakeChooser {
    fn answer(
        &self,
        method: &str,
        header: &zbus::message::Header<'_>,
        conn: &zbus::Connection,
        parent: &str,
        title: &str,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
        let token = match options.get("handle_token").map(|v| &**v) {
            Some(Value::Str(s)) => s.to_string(),
            _ => "t".into(),
        };
        let path = request_path(&sender, &token);
        let mut keys: Vec<String> = options.keys().cloned().collect();
        keys.sort();
        let (code, uris, at_once) = {
            let mut s = self.script.lock().unwrap();
            s.asked
                .push((method.into(), parent.into(), title.into(), keys));
            (s.code, s.uris.clone(), s.at_once)
        };
        let emit = {
            let (conn, path, sender) = (conn.clone(), path.clone(), sender.clone());
            move || {
                let mut results: HashMap<&str, Value<'_>> = HashMap::new();
                results.insert("uris", Value::from(uris.clone()));
                let _ = zbus::block_on(conn.emit_signal(
                    Some(sender.as_str()),
                    ObjectPath::try_from(path.as_str()).unwrap(),
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(code, results),
                ));
            }
        };
        if at_once {
            emit();
        } else {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                emit();
            });
        }
        Ok(OwnedObjectPath::try_from(path).unwrap())
    }
}

#[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
impl FakeChooser {
    async fn open_file(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
        parent: &str,
        title: &str,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        self.answer("OpenFile", &header, conn, parent, title, options)
    }
    async fn save_file(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
        parent: &str,
        title: &str,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        self.answer("SaveFile", &header, conn, parent, title, options)
    }
}

#[test]
fn picked_through_the_portal() {
    let Some(bus) = Bus::start("portal") else {
        eprintln!("SKIP: no dbus-daemon on PATH");
        return;
    };
    assert!(!portal_available(&bus.address), "no portal yet");
    let script: Arc<Mutex<Script>> = Arc::default();
    let _served = zbus::blocking::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .serve_at(
            "/org/freedesktop/portal/desktop",
            FakeChooser {
                script: script.clone(),
            },
        )
        .unwrap()
        .name("org.freedesktop.portal.Desktop")
        .unwrap()
        .build()
        .expect("the portal served");
    assert!(portal_available(&bus.address));

    // Two files with Polish names.
    script.lock().unwrap().uris = vec![
        "file:///home/ola/Notatki/za%C5%BC%C3%B3%C5%82%C4%87.md".into(),
        "file:///home/ola/Zdj%C4%99cia/%C5%BC%C3%B3%C5%82w.png".into(),
    ];
    let request = FilePickRequest {
        kind: FilePickKind::OpenFiles,
        title: "Wybierz pliki".into(),
        mime_types: vec!["text/markdown".into(), "image/png".into()],
        ..FilePickRequest::default()
    };
    let chosen = pick_files_portal(&bus.address, "x11:1a00004", &request, "atrament1");
    assert_eq!(
        chosen,
        Some(vec![
            "/home/ola/Notatki/zażółć.md".to_string(),
            "/home/ola/Zdjęcia/żółw.png".to_string()
        ])
    );
    {
        let s = script.lock().unwrap();
        let (method, parent, title, keys) = &s.asked[0];
        assert_eq!(
            (method.as_str(), parent.as_str(), title.as_str()),
            ("OpenFile", "x11:1a00004", "Wybierz pliki")
        );
        assert_eq!(keys, &["filters", "handle_token", "modal", "multiple"]);
    }

    // Cancelled: nothing chosen.
    script.lock().unwrap().code = 1;
    assert_eq!(
        pick_files_portal(&bus.address, "", &request, "atrament2"),
        Some(vec![])
    );

    // Saving, answered before the call returns: still heard.
    {
        let mut s = script.lock().unwrap();
        s.code = 0;
        s.at_once = true;
        s.uris = vec!["file:///tmp/Notatka%20%E2%80%94%20%C5%9Broda.md".into()];
    }
    let save = FilePickRequest {
        kind: FilePickKind::SaveFile,
        title: "Zapisz jako".into(),
        suggested_name: "Notatka — środa.md".into(),
        ..FilePickRequest::default()
    };
    assert_eq!(
        pick_files_portal(&bus.address, "", &save, "atrament3"),
        Some(vec!["/tmp/Notatka — środa.md".to_string()])
    );
    let s = script.lock().unwrap();
    assert_eq!(s.asked[2].0, "SaveFile");
    assert_eq!(s.asked[2].3, ["current_name", "handle_token", "modal"]);
}

#[test]
fn no_portal_no_picker() {
    let Some(bus) = Bus::start("none") else {
        eprintln!("SKIP: no dbus-daemon on PATH");
        return;
    };
    assert!(!portal_available(&bus.address));
    assert_eq!(
        pick_files_portal(&bus.address, "", &FilePickRequest::default(), "t"),
        None
    );
    assert!(!portal_available("unix:path=/nonexistent/atrament-bus"));
}
