//! The gallery in a winit window (Wayland or X11, whichever the session has): wgpu on its
//! surface, input, the input method and AccessKit through the host.
//! `cargo run -p atrament-winit --example gallery [-- --section 1] [--check] [--run-for 10]`.
//!
//! `--check` draws one frame, draws it again offscreen and with the CPU renderer, compares the
//! two (within 2 per channel) and exits — run under Xvfb or a headless compositor
//! (`check-window.sh`), never on someone's screen. `--run-for` keeps it open that many seconds
//! (the AT-SPI check reads its tree meanwhile: `check-atspi.sh`).

use std::path::Path;
use std::time::Duration;

use atrament_base::Size;
use atrament_ui::gallery::{Gallery, gallery_fonts};
use atrament_winit::{HostOptions, run};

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
        },
        fonts,
        move |app| {
            let g = app.new_entity(Gallery::new);
            g.update(app, |g, _| g.section = section);
            g.view()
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
