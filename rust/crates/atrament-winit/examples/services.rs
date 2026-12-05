//! The platform's services through the winit host, scripted for `check-services.sh` (never on
//! someone's screen): a small window with a field, then — once it has been shown —
//!
//! * `--copy TEXT`, `--select TEXT`: written to the system's clipboard and primary selection;
//! * `--wait FILE`: until FILE exists (another client has read and written meanwhile), then the
//!   clipboard and the primary selection read back and printed (`clipboard: …`, `primary: …`);
//! * `--open URL`: handed to the desktop (xdg-open);
//! * `--decode FILE`: decoded by the platform's decoder, its sides printed;
//! * `--drops`: waits for files dropped from another app (`tests/x11dnd.rs` drags them), prints
//!   what the window was offered (`offered: …`) and what was dropped (`dropped: …`);
//!
//! the desktop's appearance and decorations printed, then it exits (`ATRAMENT_DEBUG=1`: the
//! clipboards' kind, `wayland` or `x11`, on stderr).

use std::path::Path;
use std::time::Duration;

use atrament_base::Size;
use atrament_text::FontCollection;
use atrament_ui::textinput::{TextInput, TextInputOptions};
use atrament_ui::*;
use atrament_winit::{HostOptions, run};

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

struct Field {
    input: Entity<TextInput>,
}

impl Render for Field {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(16.0)
            .bg(atrament_base::WHITE)
            .on_drag_over(|offer, _, _, _| {
                println!("offered: {}", offer.mime_types.join(" "));
                use std::io::Write;
                let _ = std::io::stdout().flush();
                if offer.mime_types.iter().any(|m| m == "text/uri-list") {
                    platform::DropAction::Copy
                } else {
                    platform::DropAction::None
                }
            })
            .on_drop(|data, action, _, _, app| {
                let uris = data
                    .texts
                    .iter()
                    .find(|(m, _)| m == "text/uri-list")
                    .map_or("", |(_, t)| t.as_str());
                println!(
                    "dropped: {action:?} files={} uris={}",
                    data.files.join("|"),
                    uris.trim_end().replace("\r\n", " ")
                );
                finish(app);
                true
            })
            .child(self.input.view())
    }
}

/// Until `file` exists (every 50 ms), then the clipboards read and printed, and the app ends.
fn wait_then_read(app: &mut App, file: String) {
    if !Path::new(&file).exists() {
        app.set_timeout(Duration::from_millis(50), move |app| {
            wait_then_read(app, file)
        })
        .detach();
        return;
    }
    println!(
        "clipboard: {}",
        app.read_from_clipboard().unwrap_or_else(|| "(none)".into())
    );
    println!(
        "primary: {}",
        app.read_from_primary_selection()
            .unwrap_or_else(|| "(none)".into())
    );
    finish(app);
}

fn finish(app: &mut App) {
    for id in app.window_ids() {
        app.update_window(id, |w, _| {
            println!("appearance: {:?}", w.appearance());
            if let Some(p) = w.platform_window() {
                println!(
                    "decorations: {:?}, buttons: {:?}",
                    p.decorations(),
                    p.title_bar_buttons()
                );
            }
        });
    }
    use std::io::Write;
    let _ = std::io::stdout().flush();
    std::process::exit(0);
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
    let mut fonts = FontCollection::new();
    for f in ["ui/BrulionInter-Regular.ttf", "BrulionEmoji.ttf"] {
        fonts.add_font_file(dir.join(f));
    }
    fonts.set_fallback_families(&["Brulion Emoji"]);
    run(
        HostOptions {
            title: "Atrament — usługi".into(),
            size: Size {
                width: 420.0,
                height: 120.0,
            },
            ..HostOptions::default()
        },
        fonts,
        |app| {
            let input = app.new_entity(|cx| {
                TextInput::new(
                    cx,
                    TextInputOptions {
                        placeholder: "Zażółć gęślą jaźń".into(),
                        ..Default::default()
                    },
                )
            });
            // (After the window has been shown and focused: a Wayland selection needs the seat's
            // serial of an event the window had.)
            app.set_timeout(Duration::from_millis(400), |app| {
                if let Some(t) = arg("--copy") {
                    app.write_to_clipboard(&t);
                }
                if let Some(t) = arg("--select") {
                    app.write_to_primary_selection(&t);
                }
                if let Some(u) = arg("--open") {
                    println!("opened: {}", app.open_url(&u));
                }
                if let Some(f) = arg("--decode") {
                    let bytes = std::fs::read(&f).unwrap_or_default();
                    match app.decode_image(&bytes, 0) {
                        Some(d) => println!("decoded: {}×{}", d.width, d.height),
                        None => println!("decoded: nothing"),
                    }
                }
                use std::io::Write;
                let _ = std::io::stdout().flush();
                match arg("--wait") {
                    Some(file) => wait_then_read(app, file),
                    None if std::env::args().any(|a| a == "--drops") => {}
                    None => finish(app),
                }
            })
            .detach();
            app.new_entity(|_| Field { input }).view()
        },
    );
}
