//! A text field alone in a window, for the input-method tests through a real compositor
//! (`tests/sway.rs`): its state printed on every change — `text: …`, `marked: a..b` or
//! `marked: none`, `caret: n` (UTF-8 bytes) — until the window closes or stdin ends.

use std::path::Path;

use atrament_base::Size;
use atrament_text::FontCollection;
use atrament_ui::textinput::{TextInput, TextInputOptions};
use atrament_ui::*;
use atrament_winit::{HostOptions, run};

struct View {
    input: Entity<TextInput>,
    _watch: Subscription,
    last: String,
}

impl Render for View {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(16.0)
            .bg(atrament_base::WHITE)
            .child(div().w_full().h(40.0).child(self.input.view()))
    }
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
    let mut fonts = FontCollection::new();
    for f in ["ui/BrulionInter-Regular.ttf", "BrulionEmoji.ttf"] {
        fonts.add_font_file(dir.join(f));
    }
    fonts.set_fallback_families(&["Brulion Emoji"]);
    // (The test ends it by closing stdin.)
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        std::process::exit(0);
    });
    run(
        HostOptions {
            title: "Atrament — pole".into(),
            size: Size {
                width: 400.0,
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
                        placeholder: "Szukaj".into(),
                        ..Default::default()
                    },
                )
            });
            app.new_entity(|cx| {
                let watch = cx.observe(&input, |this: &mut View, cx| {
                    let field = this.input.read(cx);
                    let marked = field
                        .marked_range()
                        .map_or("none".to_string(), |r| format!("{}..{}", r.start, r.end));
                    let line = format!(
                        "text: {}\nmarked: {marked}\ncaret: {}",
                        field.text(),
                        field.selection().focus
                    );
                    if line != this.last {
                        println!("{line}");
                        use std::io::Write;
                        let _ = std::io::stdout().flush();
                        this.last = line;
                    }
                });
                View {
                    input,
                    _watch: watch,
                    last: String::new(),
                }
            })
            .view()
        },
    );
}
