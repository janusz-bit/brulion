//! The typography of Atrament's gallery (src/atrament/gallery/gallery.cpp, section 0) in GPUI:
//! the same texts, fonts and sizes, for side-by-side screenshots (docs/GPUI-EVALUATION.md "Text").

use gpui::{Context, FontWeight, IntoElement, Render, Window, div, prelude::*, px, rgb};

use crate::view::{BODY, MONO};

const PARAGRAPH: &str = "Zażółć gęślą jaźń. Brulion to notatki w zwykłych plikach Markdown: dziennik, zadania, \
przypomnienia i obliczenia — wszystko offline. Ten akapit łamie się w kolumnie, której szerokość zmieniasz \
przyciskami poniżej; tekst kształtuje HarfBuzz, a glify rysuje własny rasteryzator.";

pub struct Sample;

fn card() -> gpui::Div {
    div().flex().flex_col().gap(px(10.)).p(px(16.)).rounded(px(10.)).bg(rgb(0x1c1d20)).border_1().border_color(rgb(0x2f3136))
}

fn label(s: &'static str) -> gpui::Div {
    div().text_size(px(12.)).text_color(rgb(0x6b6e76)).child(s)
}

impl Render for Sample {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(0x151618))
            .text_color(rgb(0xe9e9ec))
            .font_family(BODY)
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(div().text_size(px(22.)).font_weight(FontWeight::BOLD).child("Typografia (GPUI)"))
            .child(
                card()
                    .child(label("Emoji i symbole (zapasowe kroje)"))
                    .child(div().text_size(px(20.)).child("✅ ⭐ 📅 🔔 💡 🚀 · ∑ ∫ √ ≈ ≠ ∞")),
            )
            .child(
                card()
                    .child(div().w(px(360.)).text_size(px(15.)).line_height(px(15. * 1.55)).child(PARAGRAPH))
                    .child(
                        div()
                            .w(px(360.))
                            .font_family("Brulion Literata")
                            .text_size(px(17.))
                            .line_height(px(17. * 1.5))
                            .text_color(rgb(0xd8d4cc))
                            .child("„Pisz, ile wlezie — brulion wszystko zniesie.” Literata, krój do czytania długich notatek."),
                    ),
            )
            .child(
                card()
                    .child(label("Rozmiary"))
                    .child(div().text_size(px(32.)).font_weight(FontWeight::BOLD).child("Nagłówek 32"))
                    .child(div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child("Nagłówek 24"))
                    .child(div().text_size(px(18.)).font_weight(FontWeight::MEDIUM).child("Nagłówek 18"))
                    .child(div().text_size(px(12.)).text_color(rgb(0x9a9ca4)).child("Drobny tekst 12 · ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ")),
            )
            .child(
                card().child(label("Kod")).child(
                    div()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(rgb(0x111214))
                        .font_family(MONO)
                        .text_size(px(13.))
                        .line_height(px(13. * 1.5))
                        .text_color(rgb(0xc9d1ff))
                        .child("div().flexCol().gap(8).p(16)")
                        .child("    .child(u\"Cześć, świecie!\");"),
                ),
            )
    }
}
