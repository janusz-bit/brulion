//! Files dragged in from another app on X11 (XDND), through the winit host: this test is the
//! other app — a source window owning XdndSelection that sends XdndEnter, XdndPosition and
//! XdndDrop to the services example's window (`--drops`) and answers its request for the
//! `text/uri-list` — as a file manager would. The app prints what it was offered and what was
//! dropped (two files with Polish names: their paths and their URIs).
//!
//! Run by `check-services.sh` under Xvfb; skipped when `ATRAMENT_DND_APP` is not set.
#![cfg(freedesktop)]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

fn atom(c: &RustConnection, name: &str) -> Atom {
    c.intern_atom(false, name.as_bytes())
        .unwrap()
        .reply()
        .unwrap()
        .atom
}

/// The top-level window that says it takes XDND drops (winit's), with its place on the root.
fn xdnd_window(
    c: &RustConnection,
    root: Window,
    aware: Atom,
) -> Option<(Window, i16, i16, u16, u16)> {
    let tree = c.query_tree(root).ok()?.reply().ok()?;
    for w in tree.children {
        let p = c
            .get_property(false, w, aware, AtomEnum::ANY, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        if p.value_len > 0 {
            let g = c.get_geometry(w).ok()?.reply().ok()?;
            let t = c.translate_coordinates(w, root, 0, 0).ok()?.reply().ok()?;
            return Some((w, t.dst_x, t.dst_y, g.width, g.height));
        }
    }
    None
}

fn client_message(c: &RustConnection, to: Window, kind: Atom, data: [u32; 5]) {
    let event = ClientMessageEvent::new(32, to, kind, data);
    c.send_event(false, to, EventMask::NO_EVENT, event).unwrap();
    c.flush().unwrap();
}

#[test]
fn files_dropped_from_another_app() {
    let Some(app) = std::env::var_os("ATRAMENT_DND_APP") else {
        eprintln!("SKIP: ATRAMENT_DND_APP not set (check-services.sh runs this)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("atr-dnd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files = [dir.join("notatka-żółć.md"), dir.join("lista zakupów.txt")];
    for f in &files {
        std::fs::write(f, "Zażółć gęślą jaźń\n").unwrap();
    }
    let mut child = Command::new(app)
        .arg("--drops")
        .env_remove("WAYLAND_DISPLAY")
        .stdout(Stdio::piped())
        .spawn()
        .expect("the services example");
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    {
        let (out, kept) = (child.stdout.take().unwrap(), lines.clone());
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                kept.lock().unwrap().push(l);
            }
        });
    }
    let line = |prefix: &str| {
        lines
            .lock()
            .unwrap()
            .iter()
            .find(|l| l.starts_with(prefix))
            .cloned()
    };
    let (c, screen) = RustConnection::connect(None).expect("an X display");
    let root = c.setup().roots[screen].root;
    let aware = atom(&c, "XdndAware");
    let target = {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(t) = xdnd_window(&c, root, aware) {
                break t;
            }
            assert!(Instant::now() < end, "no XDND-aware window appeared");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let (window, x, y, w, h) = target;
    // The source: a window of ours (never mapped) owning the drag's selection.
    let source = c.generate_id().unwrap();
    c.create_window(
        0,
        source,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new(),
    )
    .unwrap();
    let selection = atom(&c, "XdndSelection");
    let uri_list = atom(&c, "text/uri-list");
    c.set_selection_owner(source, selection, x11rb::CURRENT_TIME)
        .unwrap();
    let uris: String = files
        .iter()
        .map(|f| {
            let mut u = String::from("file://");
            for b in f.to_string_lossy().bytes() {
                if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
                    u.push(b as char);
                } else {
                    u.push_str(&format!("%{b:02X}"));
                }
            }
            u + "\r\n"
        })
        .collect();
    let (enter, position, drop, status, finished, copy) = (
        atom(&c, "XdndEnter"),
        atom(&c, "XdndPosition"),
        atom(&c, "XdndDrop"),
        atom(&c, "XdndStatus"),
        atom(&c, "XdndFinished"),
        atom(&c, "XdndActionCopy"),
    );
    client_message(&c, window, enter, [source, 5 << 24, uri_list, 0, 0]);
    let at = ((x as u32 + w as u32 / 2) << 16) | (y as u32 + h as u32 / 2);
    client_message(&c, window, position, [source, 0, at, 0, copy]);
    // The target's status and its request for the data, answered; then the drop once the app
    // was offered the files; then its finish.
    let end = Instant::now() + Duration::from_secs(20);
    let (mut accepted, mut served, mut dropped, mut done) = (false, false, false, false);
    while !done && Instant::now() < end {
        while let Some(e) = c.poll_for_event().unwrap() {
            match e {
                Event::ClientMessage(m) if m.type_ == status => {
                    accepted |= m.data.as_data32()[1] & 1 == 1;
                }
                Event::ClientMessage(m) if m.type_ == finished => {
                    assert_eq!(m.data.as_data32()[1] & 1, 1, "the drop accepted");
                    done = true;
                }
                Event::SelectionRequest(r) if r.selection == selection => {
                    let ok = r.target == uri_list;
                    if ok {
                        c.change_property8(
                            PropMode::REPLACE,
                            r.requestor,
                            r.property,
                            uri_list,
                            uris.as_bytes(),
                        )
                        .unwrap();
                    }
                    let reply = SelectionNotifyEvent {
                        response_type: SELECTION_NOTIFY_EVENT,
                        sequence: 0,
                        time: r.time,
                        requestor: r.requestor,
                        selection: r.selection,
                        target: r.target,
                        property: if ok { r.property } else { x11rb::NONE },
                    };
                    c.send_event(false, r.requestor, EventMask::NO_EVENT, reply)
                        .unwrap();
                    c.flush().unwrap();
                    served = true;
                }
                _ => {}
            }
        }
        if accepted && served && !dropped && line("offered:").is_some() {
            client_message(&c, window, drop, [source, 0, 0, 0, 0]);
            dropped = true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(accepted, "the window accepted the drag");
    assert!(served, "the window asked for the files");
    assert!(done, "the drop finished");
    let end = Instant::now() + Duration::from_secs(10);
    while line("dropped:").is_none() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(line("offered:").as_deref(), Some("offered: text/uri-list"));
    let paths: Vec<String> = files
        .iter()
        .map(|f| f.to_string_lossy().into_owned())
        .collect();
    let want = format!(
        "dropped: Copy files={} uris={}",
        paths.join("|"),
        uris.trim_end().replace("\r\n", " ")
    );
    assert_eq!(line("dropped:"), Some(want));
}
