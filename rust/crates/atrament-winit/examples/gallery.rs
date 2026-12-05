//! The gallery in a winit window (Wayland or X11, whichever the session has): wgpu on its
//! surface, input, the input method and AccessKit through the host.
//! `cargo run -p atrament-winit --example gallery [-- --section 1] [--check] [--run-for 10]
//! [--decorations client|server] [--size 1280x800]`; on the web the same as the page's query
//! (`?section=1&size=1280x800&renderer=webgl2`, `web/build-web.sh`).
//!
//! On the web `?check=services` shows a page of the platform's services instead (`web/check-web.mjs`):
//! pictures decoded by the browser against the own decoder, a button that opens the file picker,
//! each result a console line starting `atrament-check:`.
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

#[cfg(target_arch = "wasm32")]
#[path = "common/embedded_fonts.rs"]
mod embedded_fonts;

/// The web's services, scripted for check-web.mjs.
#[cfg(target_arch = "wasm32")]
mod services {
    use atrament_ui::platform::{FilePickKind, FilePickRequest};
    use atrament_ui::*;
    use atrament_winit::web_log;

    const PICTURES: [(&str, &[u8]); 3] = [
        (
            "png-opaque",
            include_bytes!("../../atrament-image/tests/data/png-opaque.png"),
        ),
        (
            "png-translucent",
            include_bytes!("../../atrament-image/tests/data/png-translucent.png"),
        ),
        (
            "jpeg-small",
            include_bytes!("../../atrament-image/tests/data/jpeg-small.jpg"),
        ),
    ];
    /// A 2×1 GIF (red, blue; Pillow's): a format only the browser reads here.
    const GIF: &[u8] = &[
        0x47, 0x49, 0x46, 0x38, 0x37, 0x61, 0x02, 0x00, 0x01, 0x00, 0x81, 0x00, 0x00, 0xff, 0x00,
        0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00,
        0x02, 0x00, 0x01, 0x00, 0x00, 0x08, 0x05, 0x00, 0x01, 0x04, 0x08, 0x08, 0x00, 0x3b,
    ];

    pub struct Services;

    impl Render for Services {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().p(20.0).bg(atrament_base::WHITE).child(
                div()
                    .id("pick")
                    .w(240.0)
                    .h(48.0)
                    .bg(atrament_base::rgb(0xdde3ff))
                    .on_click(|_, _, cx| {
                        let shown = cx.pick_files(
                            &FilePickRequest {
                                kind: FilePickKind::OpenFiles,
                                title: "Wybierz pliki".into(),
                                ..FilePickRequest::default()
                            },
                            |urls, _| {
                                web_log(&format!("atrament-check: picked {}", urls.join(" ")))
                            },
                        );
                        web_log(&format!("atrament-check: picker shown {shown}"));
                    })
                    .child("Wybierz pliki"),
            )
        }
    }

    /// Each picture decoded by the browser and by atrament-image: their sizes and largest
    /// difference (premultiplied RGBA); one within a side; the GIF's pixels.
    pub fn start(app: &mut App) {
        for (name, bytes) in PICTURES {
            let own = atrament_image::Decoder.decode(bytes, 0);
            app.decode_image_async(bytes, 0, move |d, _| {
                let line = match (d, own) {
                    (Some(d), Some(o)) => {
                        let largest = d
                            .pixels
                            .iter()
                            .zip(&o.pixels)
                            .map(|(a, b)| a.abs_diff(*b))
                            .max()
                            .unwrap_or(255);
                        format!(
                            "{name} {}x{} own {}x{} largest {largest}",
                            d.width, d.height, o.width, o.height
                        )
                    }
                    (d, o) => format!("{name} browser {} own {}", d.is_some(), o.is_some()),
                };
                web_log(&format!("atrament-check: decoded {line}"));
            });
        }
        // Within a side: the size scaled.
        app.decode_image_async(PICTURES[0].1, 16, |d, _| {
            let size = d.map_or("none".into(), |d| format!("{}x{}", d.width, d.height));
            web_log(&format!("atrament-check: decoded scaled {size}"));
        });
        app.decode_image_async(GIF, 0, |d, _| {
            let line = match d {
                Some(d) => format!("gif {}x{} {:?}", d.width, d.height, d.pixels),
                None => "gif none".into(),
            };
            web_log(&format!("atrament-check: decoded {line}"));
        });
    }
}

fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    let fonts = gallery_fonts(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts"));
    #[cfg(target_arch = "wasm32")]
    let fonts = embedded_fonts::gallery_fonts();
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
            ..HostOptions::default()
        },
        fonts,
        move |app| {
            #[cfg(target_arch = "wasm32")]
            if atrament_winit::page_param("check").as_deref() == Some("services") {
                services::start(app);
                return app.new_entity(|_| services::Services).view();
            }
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
