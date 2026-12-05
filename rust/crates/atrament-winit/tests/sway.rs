//! The input method through a real compositor (tst_atrament_wayland_sway's
//! inputMethodComposesPolish, for the winit host): a headless sway — wlroots, a seat, text-input-v3
//! and input-method-v2 — and this test as the seat's user, a virtual pointer
//! (wlr-virtual-pointer) and an input method (input-method-v2), as a person and fcitx5 would be.
//! The field (`examples/ime_field.rs`) runs in a child process on the compositor; what the input
//! method composes, commits and deletes reaches it through the host's own text-input-v3
//! (`textinput.rs`; winit's has no surrounding text) and the input handler, the field prints its
//! state, and the input method reads the text around the caret back.
//!
//! Run by `check-ime.sh` (which builds the example and puts sway on PATH); skipped when
//! `ATRAMENT_IME_APP` is not set.
#![cfg(freedesktop)]

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, delegate_noop};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_manager_v2, zwp_input_method_v2,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1, zwlr_virtual_pointer_v1,
};

const WIDTH: u32 = 1024;
const HEIGHT: u32 = 768;

/// A headless sway on a socket of its own (no outputs nor input devices of the machine's).
struct Sway {
    child: Child,
    runtime: PathBuf,
    socket: String,
}

impl Sway {
    fn start() -> Sway {
        let runtime = std::env::temp_dir().join(format!("atr-sway-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&runtime);
        std::fs::create_dir_all(&runtime).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700)).unwrap();
        let config = runtime.join("sway.conf");
        std::fs::write(
            &config,
            format!(
                "output HEADLESS-1 resolution {WIDTH}x{HEIGHT} position 0 0\n\
                 default_border none\nfocus_follows_mouse no\n"
            ),
        )
        .unwrap();
        let log = std::fs::File::create(runtime.join("sway.log")).unwrap();
        let child = Command::new("sway")
            .arg("-c")
            .arg(&config)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("SWAYSOCK")
            .env("XDG_RUNTIME_DIR", &runtime)
            .env("WLR_BACKENDS", "headless")
            .env("WLR_RENDERER", "pixman")
            .env("WLR_LIBINPUT_NO_DEVICES", "1")
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("sway on PATH (nix shell nixpkgs#sway)");
        // (Killed and waited for by Drop, the failure below included.)
        let mut sway = Sway {
            child,
            runtime,
            socket: String::new(),
        };
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let socket = std::fs::read_dir(&sway.runtime).ok().and_then(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .find(|n| n.starts_with("wayland-") && !n.ends_with(".lock"))
            });
            if let Some(socket) = socket {
                sway.socket = socket;
                return sway;
            }
            assert!(Instant::now() < until, "sway did not start");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn socket_path(&self) -> PathBuf {
        self.runtime.join(&self.socket)
    }
}

impl Drop for Sway {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.runtime);
    }
}

/// The field in a child process, its printed lines collected.
struct Field {
    child: Child,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Field {
    fn start(app: &Path, sway: &Sway) -> Field {
        let mut child = Command::new(app)
            .env_remove("DISPLAY")
            .env("XDG_RUNTIME_DIR", &sway.runtime)
            .env("WAYLAND_DISPLAY", &sway.socket)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the field example");
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let out = child.stdout.take().unwrap();
        let kept = lines.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                kept.lock().unwrap().push(line);
            }
        });
        Field { child, lines }
    }

    /// The field's last state: (text, marked, caret).
    fn state(&self) -> Option<(String, String, String)> {
        let lines = self.lines.lock().unwrap();
        let n = lines.len();
        if n < 3 {
            return None;
        }
        let strip = |l: &str, p: &str| l.strip_prefix(p).map(str::to_string);
        Some((
            strip(&lines[n - 3], "text: ")?,
            strip(&lines[n - 2], "marked: ")?,
            strip(&lines[n - 1], "caret: ")?,
        ))
    }
}

impl Drop for Field {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The input method's state as its events build it (applied at `done`).
#[derive(Default)]
struct ImState {
    active: bool,
    pending_active: bool,
    done: u32,
    /// The text around the caret the field told (text, cursor, anchor).
    surrounding: Option<(String, u32, u32)>,
    pending_surrounding: Option<(String, u32, u32)>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for ImState {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwp_input_method_v2::ZwpInputMethodV2, ()> for ImState {
    fn event(
        s: &mut Self,
        _: &zwp_input_method_v2::ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_input_method_v2::Event;
        match event {
            Event::Activate => s.pending_active = true,
            Event::Deactivate => s.pending_active = false,
            Event::SurroundingText {
                text,
                cursor,
                anchor,
            } => s.pending_surrounding = Some((text, cursor, anchor)),
            Event::Done => {
                s.active = s.pending_active;
                if let Some(t) = s.pending_surrounding.take() {
                    s.surrounding = Some(t);
                }
                s.done += 1;
            }
            _ => {}
        }
    }
}

delegate_noop!(ImState: ignore wl_seat::WlSeat);
delegate_noop!(ImState: zwp_input_method_manager_v2::ZwpInputMethodManagerV2);
delegate_noop!(ImState: zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1);
delegate_noop!(ImState: zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1);

/// The seat's user: a virtual pointer and an input method on sway's seat.
struct Seat {
    queue: EventQueue<ImState>,
    state: ImState,
    pointer: zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
    im: zwp_input_method_v2::ZwpInputMethodV2,
    time: u32,
}

impl Seat {
    fn connect(sway: &Sway) -> Seat {
        let stream = UnixStream::connect(sway.socket_path()).expect("sway's socket");
        let conn = Connection::from_socket(stream).expect("a connection");
        let (globals, queue) = registry_queue_init::<ImState>(&conn).expect("the globals");
        let qh = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=7, ()).expect("a seat");
        let pointers: zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 =
            globals.bind(&qh, 1..=2, ()).expect("wlr-virtual-pointer");
        let ims: zwp_input_method_manager_v2::ZwpInputMethodManagerV2 =
            globals.bind(&qh, 1..=1, ()).expect("input-method-v2");
        let pointer = pointers.create_virtual_pointer(Some(&seat), &qh, ());
        let im = ims.get_input_method(&seat, &qh, ());
        let mut s = Seat {
            queue,
            state: ImState::default(),
            pointer,
            im,
            time: 1,
        };
        s.sync();
        s
    }

    fn sync(&mut self) {
        self.queue.roundtrip(&mut self.state).expect("a roundtrip");
    }

    fn click(&mut self, x: u32, y: u32) {
        use wayland_client::protocol::wl_pointer::ButtonState;
        self.time += 10;
        self.pointer.motion_absolute(self.time, x, y, WIDTH, HEIGHT);
        self.pointer.frame();
        const BTN_LEFT: u32 = 0x110;
        self.pointer
            .button(self.time, BTN_LEFT, ButtonState::Pressed);
        self.pointer.frame();
        self.time += 10;
        self.pointer
            .button(self.time, BTN_LEFT, ButtonState::Released);
        self.pointer.frame();
        self.sync();
    }

    /// Commits what was set, naming the last done seen (a commit naming an older one is the
    /// compositor's to drop).
    fn commit(&mut self) {
        self.im.commit(self.state.done);
        self.sync();
    }
}

fn until(mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

#[test]
fn input_method_composes_polish() {
    let Some(app) = std::env::var_os("ATRAMENT_IME_APP").map(PathBuf::from) else {
        eprintln!("SKIP: ATRAMENT_IME_APP not set (check-ime.sh runs this)");
        return;
    };
    let sway = Sway::start();
    let field = Field::start(&app, &sway);
    let mut seat = Seat::connect(&sway);
    // The field focused by a click (the window fills the output; the field is at y 16..56): the
    // compositor enables its text input, the input method is activated.
    assert!(
        until(|| {
            seat.click(200, 36);
            seat.state.active
        }),
        "the input method was never activated"
    );
    // The preedit: shown in the field, marked, the caret after its first letter (bytes).
    let before = seat.state.done;
    seat.im.set_preedit_string("żó".into(), 2, 2);
    seat.commit();
    assert!(
        until(|| {
            seat.sync();
            field.state() == Some(("żó".into(), "0..4".into(), "2".into()))
                && seat.state.done > before
        }),
        "{:?}",
        field.state()
    );
    // Committed (longer than the preedit was): the text once, nothing marked, the caret at its
    // end.
    seat.im.commit_string("żółw".into());
    seat.commit();
    assert!(
        until(|| {
            seat.sync();
            field.state() == Some(("żółw".into(), "none".into(), "7".into()))
        }),
        "{:?}",
        field.state()
    );
    // The input method reads the text around the caret (the host's own text-input-v3: winit
    // 0.30's sends none).
    assert!(
        until(|| {
            seat.sync();
            seat.state.surrounding == Some(("żółw".into(), 7, 7))
        }),
        "{:?}",
        seat.state.surrounding
    );
    // An autocorrection: the "w" before the caret replaced (delete_surrounding_text, then the
    // commit, in one done).
    seat.im.delete_surrounding_text(1, 0);
    seat.im.commit_string("ć".into());
    seat.commit();
    assert!(
        until(|| {
            seat.sync();
            field.state() == Some(("żółć".into(), "none".into(), "8".into()))
        }),
        "{:?}",
        field.state()
    );
    assert!(
        until(|| {
            seat.sync();
            seat.state.surrounding == Some(("żółć".into(), 8, 8))
        }),
        "the input method told the new text: {:?}",
        seat.state.surrounding
    );
    eprintln!("the field composed and committed: {:?}", field.state());
    // The field gone: the input method deactivated.
    drop(field);
    assert!(
        until(|| {
            seat.sync();
            !seat.state.active
        }),
        "still active"
    );
}
