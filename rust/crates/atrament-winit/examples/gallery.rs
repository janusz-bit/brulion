//! The gallery in a winit window (Wayland or X11, whichever the session has): wgpu on its
//! surface, input, the input method and AccessKit through the host.
//! `cargo run -p atrament-winit --example gallery [-- --section 1] [--check] [--run-for 10]
//! [--decorations client|server]`.
//!
//! `--check` draws one frame, draws it again offscreen and with the CPU renderer, compares the
//! two (within 2 per channel) and exits — run under Xvfb or a headless compositor
//! (`check-window.sh`), never on someone's screen. `--run-for` keeps it open that many seconds
//! (the AT-SPI check reads its tree meanwhile: `check-atspi.sh`).

use std::path::Path;
use std::time::Duration;

use atrament_base::Size;
use atrament_ui::controls::{ControlLook, TitleBarWords, title_bar, window_edges};
use atrament_ui::gallery::{Gallery, gallery_fonts};
use atrament_ui::platform::Decorations;
use atrament_ui::*;
use atrament_winit::{HostOptions, run};

/// The gallery in its window: with its own title bar and edges where the system draws no frame
/// (GNOME's and weston's Wayland: client-side decorations).
struct Framed {
    gallery: Entity<Gallery>,
}

impl Render for Framed {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let (client, buttons, maximized) = match window.platform_window() {
            Some(p) => (
                p.decorations() == Decorations::Client,
                p.title_bar_buttons(),
                p.is_maximized(),
            ),
            None => (false, Default::default(), false),
        };
        if !client {
            return div().size_full().child(self.gallery.view());
        }
        let look = ControlLook::default();
        let framed = div()
            .flex_col()
            .size_full()
            .bg(atrament_base::rgb(0xf6f5f2))
            .child(title_bar(
                "title-bar",
                "Atrament — galeria",
                &buttons,
                maximized,
                |_, _| std::process::exit(0),
                &TitleBarWords::default(),
                &look,
            ))
            .child(div().flex_1().min_h(0.0).child(self.gallery.view()));
        window_edges(framed, 6.0, 14.0)
    }
}

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn main() {
    let fonts = gallery_fonts(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts"));
    let section: usize = arg("--section").and_then(|s| s.parse().ok()).unwrap_or(0);
    let report = run(
        HostOptions {
            title: "Atrament — galeria".into(),
            size: Size {
                width: 1100.0,
                height: 800.0,
            },
            check: std::env::args().any(|a| a == "--check"),
            run_for: arg("--run-for")
                .and_then(|s| s.parse().ok())
                .map(Duration::from_secs_f64),
            decorations: match arg("--decorations").as_deref() {
                Some("client") => Some(Decorations::Client),
                Some("server") => Some(Decorations::Server),
                _ => None,
            },
        },
        fonts,
        move |app| {
            let gallery = app.new_entity(Gallery::new);
            gallery.update(app, |g, _| g.section = section);
            app.new_entity(|_| Framed { gallery }).view()
        },
    );
    match report {
        Some(Ok(r)) => println!("{r}"),
        Some(Err(r)) => {
            eprintln!("{r}");
            std::process::exit(1);
        }
        None => {}
    }
}
