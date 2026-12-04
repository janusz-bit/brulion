//! The gallery in a winit window (Wayland or X11, whichever the session has): wgpu on its
//! surface, input, the input method and AccessKit through the host.
//! `cargo run -p atrament-winit --example gallery [-- --section 1] [--check] [--run-for 10]
//! [--decorations client|server] [--size 1280x800]`; on the web the same as the page's query
//! (`?section=1&size=1280x800&renderer=webgl2`, `web/build-web.sh`).
//!
//! `--check` draws one frame, draws it again offscreen and with the CPU renderer, compares the
//! two (within 2 per channel) and exits — run under Xvfb or a headless compositor
//! (`check-window.sh`), never on someone's screen. `--run-for` keeps it open that many seconds
//! (the AT-SPI check reads its tree meanwhile: `check-atspi.sh`).

#[cfg_attr(target_arch = "wasm32", allow(unused_imports))]
use std::path::Path;
use std::time::Duration;

use atrament_base::Size;
use atrament_ui::controls::{ControlLook, TitleBarWords, title_bar, window_edges};
#[cfg_attr(target_arch = "wasm32", allow(unused_imports))]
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

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

/// The gallery's fonts in the page itself (the web has no folder to read): the same files in the
/// order `gallery_fonts` reads them.
#[cfg(target_arch = "wasm32")]
fn web_fonts() -> atrament_text::FontCollection {
    macro_rules! font {
        ($f:literal) => {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../assets/fonts/",
                $f
            )) as &'static [u8]
        };
    }
    let files: [&'static [u8]; 14] = [
        font!("ui/BrulionInter-Bold.ttf"),
        font!("ui/BrulionInter-BoldItalic.ttf"),
        font!("ui/BrulionInter-Italic.ttf"),
        font!("ui/BrulionInter-Medium.ttf"),
        font!("ui/BrulionInter-Regular.ttf"),
        font!("ui/BrulionInter-SemiBold.ttf"),
        font!("ui/BrulionJetBrainsMono-Bold.ttf"),
        font!("ui/BrulionJetBrainsMono-Regular.ttf"),
        font!("ui/BrulionLiterata-Bold.ttf"),
        font!("ui/BrulionLiterata-BoldItalic.ttf"),
        font!("ui/BrulionLiterata-Italic.ttf"),
        font!("ui/BrulionLiterata-Regular.ttf"),
        font!("BrulionEmoji.ttf"),
        font!("BrulionMath.otf"),
    ];
    let mut collection = atrament_text::FontCollection::new();
    for f in files {
        collection.add_font_data(std::sync::Arc::new(f.to_vec()));
    }
    collection.set_fallback_families(&["Brulion Emoji", "Brulion Math", "Brulion Inter"]);
    collection
}

fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    let fonts = gallery_fonts(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts"));
    #[cfg(target_arch = "wasm32")]
    let fonts = web_fonts();
    #[cfg(target_arch = "wasm32")]
    let arg = |name: &str| atrament_winit::page_param(name.trim_start_matches('-'));
    let section: usize = arg("--section").and_then(|s| s.parse().ok()).unwrap_or(0);
    let report = run(
        HostOptions {
            title: "Atrament — galeria".into(),
            size: arg("--size")
                .and_then(|s| {
                    let (w, h) = s.split_once('x')?;
                    Some(Size {
                        width: w.parse().ok()?,
                        height: h.parse().ok()?,
                    })
                })
                .unwrap_or(Size {
                    width: 1100.0,
                    height: 800.0,
                }),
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
