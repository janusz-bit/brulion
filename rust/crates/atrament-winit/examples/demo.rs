//! A text field and a button in a winit window — what the host does, by hand:
//! `cargo run -p atrament-winit --example demo` (never on someone's screen: `check-window.sh`).
use std::path::Path;

use atrament_base::{Size, rgb};
use atrament_text::FontCollection;
use atrament_ui::textinput::{TextInput, TextInputOptions};
use atrament_ui::*;
use atrament_winit::{HostOptions, run};

struct Demo {
    field: Entity<TextInput>,
    clicks: u32,
}

impl Render for Demo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex_col()
            .gap(12.0)
            .p(20.0)
            .bg(rgb(0xf6f7f9))
            .font_family("Brulion Inter")
            .text_size(15.0)
            .child(div().text_size(20.0).font_bold().child("Atrament na winit"))
            .child(
                div()
                    .w(320.0)
                    .p(6.0)
                    .border(1.0)
                    .border_color(rgb(0xc8ccd4))
                    .rounded(6.0)
                    .bg(rgb(0xffffff))
                    .child(self.field.clone()),
            )
            .child(
                div()
                    .id("count")
                    .px(14.0)
                    .py(8.0)
                    .rounded(8.0)
                    .bg(rgb(0x3b6fd8))
                    .text_color(rgb(0xffffff))
                    .cursor_pointer()
                    .on_click(cx.listener(|d: &mut Demo, _: &ClickEvent, _, cx| {
                        d.clicks += 1;
                        cx.notify();
                    }))
                    .child(format!("Kliknięto {} razy", self.clicks)),
            )
    }
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
    let mut fonts = FontCollection::new();
    for f in [
        "ui/BrulionInter-Regular.ttf",
        "ui/BrulionInter-Bold.ttf",
        "BrulionEmoji.ttf",
    ] {
        fonts.add_font_file(dir.join(f));
    }
    fonts.set_fallback_families(&["Brulion Emoji"]);
    let check = std::env::args().any(|a| a == "--check");
    let report = run(
        HostOptions {
            title: "Atrament — demo".into(),
            size: Size {
                width: 480.0,
                height: 260.0,
            },
            check,
            ..HostOptions::default()
        },
        fonts,
        |app| {
            app.new_entity(|cx| Demo {
                field: cx.new_entity(|cx| {
                    TextInput::new(
                        cx,
                        TextInputOptions {
                            placeholder: "Zażółć gęślą jaźń".into(),
                            ..Default::default()
                        },
                    )
                }),
                clicks: 0,
            })
            .view()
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
