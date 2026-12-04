//! The gallery (`src/atrament/gallery`, docs/ATRAMENT.md M0): every Atrament element in Brulion's
//! graphite look, for developing the framework and for comparing renderers — and atrament-rs with
//! the C++ engine: drawn by both, its frames are compared within 2 levels per channel
//! (`tests/gallery.rs` with the C++ gallery's screenshots, `examples/gallery_png.rs`).

use std::f32::consts::PI;
use std::path::Path;

use atrament_base::{Color, Corners, Edges, Point, Rect, TRANSPARENT, TextRange, WHITE, rgb, rgba};
use atrament_scene::Background;
use atrament_text::{FontCollection, FontWeight};

use crate::accessibility::Role;
use crate::app::{Context, Entity, FocusHandle, Render};
use crate::controls::{ControlLook, segmented, slider, switch_control};
use crate::div::{Div, canvas, div};
use crate::element::{AnyElement, ElementId, IntoElement};
use crate::events::ClickEvent;
use crate::list::uniform_list;
use crate::platform::InputPurpose;
use crate::style::{BoxShadow, Styled, TextBackground, TextStyleRefinement, UnderlineStyle};
use crate::text::{InlineObjectPaint, InlineObjectSize, text};
use crate::textinput::{TextInput, TextInputOptions};
use crate::window::Window;

/// Brulion's graphite look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub background: Color,
    pub surface: Color,
    pub raised: Color,
    pub hover: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_text: Color,
    pub danger: Color,
    pub success: Color,
    pub warning: Color,
}

pub const THEME: Theme = Theme {
    background: rgb(0x151618),
    surface: rgb(0x1c1d20),
    raised: rgb(0x24262a),
    hover: rgb(0x2c2e33),
    border: rgb(0x2f3136),
    text: rgb(0xe9e9ec),
    muted: rgb(0x9a9ca4),
    faint: rgb(0x6b6e76),
    accent: rgb(0x8b93ff),
    accent_hover: rgb(0xa1a7ff),
    accent_text: rgb(0x101114),
    danger: rgb(0xf0716b),
    success: rgb(0x5fd08a),
    warning: rgb(0xf2c14e),
};

/// The gallery's fonts: every font of `fonts/ui` and `fonts` (the source tree's `assets/fonts`),
/// with Brulion Emoji, Brulion Math and Brulion Inter as the fallbacks (the C++ gallery's).
pub fn gallery_fonts(fonts: &Path) -> FontCollection {
    let mut collection = FontCollection::new();
    for dir in [fonts.join("ui"), fonts.to_path_buf()] {
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        files.retain(|p| p.extension().is_some_and(|e| e == "ttf" || e == "otf"));
        files.sort();
        for f in files {
            collection.add_font_file(f);
        }
    }
    collection.set_fallback_families(&["Brulion Emoji", "Brulion Math", "Brulion Inter"]);
    collection
}

const SECTIONS: [&str; 4] = ["Typografia", "Kontrolki", "Długa lista", "Rysowanie"];
const SECTION_ICONS: [&str; 4] = ["Aa", "◉", "≡", "✏"];

fn shadow_md() -> [BoxShadow; 2] {
    [
        BoxShadow {
            color: rgba(0x0000001a),
            offset: Point { x: 0.0, y: 4.0 },
            blur_radius: 6.0,
            spread_radius: -1.0,
        },
        BoxShadow {
            color: rgba(0x00000014),
            offset: Point { x: 0.0, y: 2.0 },
            blur_radius: 4.0,
            spread_radius: -2.0,
        },
    ]
}

fn card() -> Div {
    let t = THEME;
    let [a, b] = shadow_md();
    div()
        .flex_col()
        .gap(10.0)
        .p(16.0)
        .bg(t.surface)
        .border(1.0)
        .border_color(t.border)
        .rounded(14.0)
        .shadow(a)
        .shadow(b)
}

fn heading(title: &str, subtitle: &str) -> Div {
    let t = THEME;
    div()
        .flex_col()
        .gap(4.0)
        .child(
            div()
                .role(Role::Heading)
                .aria_level(1)
                .text_size(22.0)
                .font_semibold()
                .text_color(t.text)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(13.0)
                .text_color(t.muted)
                .child(subtitle.to_string()),
        )
}

fn number(v: f64, decimals: usize) -> String {
    format!("{v:.decimals$}")
}

pub struct Gallery {
    pub section: usize,
    pub counter: u32,
    pub liked: bool,
    pub selected_row: usize,
    pub column_width: f32,
    pub sync_on: bool,
    pub theme_choice: usize,
    pub text_scale: f32,
    focus: FocusHandle,
    switch_focus: FocusHandle,
    choice_focus: FocusHandle,
    slider_focus: FocusHandle,
    search: Entity<TextInput>,
    note: Entity<TextInput>,
}

impl std::fmt::Debug for Gallery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gallery")
            .field("section", &self.section)
            .finish()
    }
}

impl Gallery {
    pub fn new(cx: &mut Context<Gallery>) -> Gallery {
        Gallery {
            section: 0,
            counter: 0,
            liked: false,
            selected_row: 3,
            column_width: 360.0,
            sync_on: true,
            theme_choice: 2,
            text_scale: 100.0,
            focus: cx.focus_handle(),
            switch_focus: cx.focus_handle(),
            choice_focus: cx.focus_handle(),
            slider_focus: cx.focus_handle(),
            search: cx.new_entity(|cx| {
                TextInput::new(
                    cx,
                    TextInputOptions {
                        placeholder: "Szukaj w notatkach…".into(),
                        label: "Szukaj".into(),
                        ..Default::default()
                    },
                )
            }),
            note: cx.new_entity(|cx| {
                TextInput::new(
                    cx,
                    TextInputOptions {
                        placeholder: "Napisz coś…".into(),
                        multiline: true,
                        purpose: InputPurpose::Multiline,
                        text: "Jutro o 9 zadzwonić do Łucji.\nKupić: chleb, masło, żurek.".into(),
                        label: "Notatka".into(),
                        ..Default::default()
                    },
                )
            }),
        }
    }

    pub fn search(&self) -> &Entity<TextInput> {
        &self.search
    }

    fn sidebar(&mut self, window: &mut Window, cx: &mut Context<Gallery>) -> Div {
        let t = THEME;
        let compact = window.viewport_size().width < 640.0;
        let items: Vec<Div> = (0..4)
            .map(|i| {
                let selected = self.section == i;
                div()
                    .id(ElementId::indexed("section", i as u64))
                    .flex_row()
                    .items_center()
                    .gap(10.0)
                    .px(12.0)
                    .h(38.0)
                    .rounded(10.0)
                    .cursor_pointer()
                    .text_color(if selected { t.text } else { t.muted })
                    .when(selected, |d| d.bg(t.raised))
                    .hover(|s| s.background = Some(Background::solid(THEME.hover)))
                    .on_click(cx.listener(move |g: &mut Gallery, _: &ClickEvent, _, cx| {
                        g.section = i;
                        cx.notify();
                    }))
                    .role(Role::Tab)
                    .selected(selected)
                    .when(compact, |d| d.aria_label(SECTIONS[i]))
                    .child(
                        div()
                            .aria_hidden(true)
                            .w(22.0)
                            .text_center()
                            .text_color(if selected { t.accent } else { t.faint })
                            .child(SECTION_ICONS[i]),
                    )
                    .when(!compact, |d| {
                        d.child(div().font_medium().child(SECTIONS[i]))
                    })
            })
            .collect();
        let tabs = div()
            .flex_col()
            .gap(4.0)
            .role(Role::TabList)
            .aria_label("Sekcje")
            .children(items);
        if compact {
            return div()
                .w(48.0)
                .flex_shrink_0()
                .flex_col()
                .gap(4.0)
                .py(14.0)
                .px(1.0)
                .bg(t.surface)
                .border_r(1.0)
                .border_color(t.border)
                .child(tabs);
        }
        div()
            .w(220.0)
            .flex_shrink_0()
            .flex_col()
            .gap(4.0)
            .p(14.0)
            .bg(t.surface)
            .border_r(1.0)
            .border_color(t.border)
            .child(
                div()
                    .flex_row()
                    .items_center()
                    .gap(10.0)
                    .px(8.0)
                    .pb(18.0)
                    .pt(4.0)
                    .child(div().size(30.0).rounded(9.0).background(Background::linear(
                        135.0,
                        t.accent,
                        rgb(0xc58bff),
                    )))
                    .child(
                        div()
                            .flex_col()
                            .child(div().text_size(16.0).font_bold().child("Atrament"))
                            .child(
                                div()
                                    .text_size(11.0)
                                    .text_color(t.faint)
                                    .child("Brulion UI · M0"),
                            ),
                    ),
            )
            .child(tabs)
    }

    fn typography(&mut self, cx: &mut Context<Gallery>) -> Div {
        let t = THEME;
        let paragraph = "Zażółć gęślą jaźń. Brulion to notatki w zwykłych plikach Markdown: dziennik, zadania, przypomnienia \
i obliczenia — wszystko offline. Ten akapit łamie się w kolumnie, której szerokość zmieniasz \
przyciskami poniżej; tekst kształtuje HarfBuzz, a glify rysuje własny rasteryzator.";
        let width_button = |label: &'static str, delta: f32, cx: &mut Context<Gallery>| {
            div()
                .id(label)
                .px(10.0)
                .py(5.0)
                .rounded(8.0)
                .bg(t.raised)
                .border(1.0)
                .border_color(t.border)
                .cursor_pointer()
                .hover(|s| s.background = Some(Background::solid(THEME.hover)))
                .on_click(cx.listener(move |g: &mut Gallery, _: &ClickEvent, _, cx| {
                    g.column_width = (g.column_width + delta).clamp(160.0, 900.0);
                    cx.notify();
                }))
                .aria_label(if delta < 0.0 { "Węziej" } else { "Szerzej" })
                .child(label)
        };
        let bold = TextStyleRefinement {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let accent = TextStyleRefinement {
            color: Some(t.accent),
            underline: Some(Some(UnderlineStyle::default())),
            ..Default::default()
        };
        let misspelt = TextStyleRefinement {
            underline: Some(Some(UnderlineStyle {
                color: t.danger,
                thickness: 1.0,
                wavy: true,
            })),
            ..Default::default()
        };
        let mark = TextStyleRefinement {
            background: Some(Some(TextBackground {
                color: rgba(0xf2c14e40),
                radius: 3.0,
                ..Default::default()
            })),
            ..Default::default()
        };
        let struck = TextStyleRefinement {
            strikethrough: Some(true),
            color: Some(t.muted),
            ..Default::default()
        };
        let rich =
            "Pogrubienie, link, błont ortograficzny, zakreślenie i skreślenie w jednym akapicie.";
        // The C++ gallery's UTF-16 ranges as the text's byte ranges.
        let utf16 = |a: usize, b: usize| {
            let byte = |u: usize| {
                let mut n = 0;
                for (i, c) in rich.char_indices() {
                    if n >= u {
                        return i;
                    }
                    n += c.len_utf16();
                }
                rich.len()
            };
            TextRange::new(byte(a), byte(b))
        };
        let shapes = "\u{FFFC} Zadanie na jutro: #projekt, kod fn(ąę) i ważne zdanie z pogrubieniem \
w środku, a na koniec\u{00a0}spotkanie z całym zespołem w czwartek\u{00a0}— chip, który się zawija.";
        let range_of = |piece: &str| {
            let at = shapes.find(piece).expect("in the text");
            TextRange::new(at, at + piece.len())
        };
        let tag = TextStyleRefinement {
            color: Some(rgb(0x8fe3a6)),
            background: Some(Some(TextBackground {
                color: rgba(0x5fd08a2e),
                radius: 0.0,
                pill: true,
                padding_x: 2.0,
                ..Default::default()
            })),
            ..Default::default()
        };
        let code = TextStyleRefinement {
            font_family: Some("Brulion JetBrains Mono".into()),
            color: Some(rgb(0xc9d1ff)),
            background: Some(Some(TextBackground {
                color: rgba(0x8b93ff26),
                radius: 4.0,
                pill: false,
                padding_x: 2.0,
                ..Default::default()
            })),
            ..Default::default()
        };
        let highlight = TextStyleRefinement {
            background: Some(Some(TextBackground {
                color: rgba(0xf2c14e40),
                radius: 3.0,
                ..Default::default()
            })),
            ..Default::default()
        };
        let chip = TextStyleRefinement {
            color: Some(rgb(0xc9b8ff)),
            background: Some(Some(TextBackground {
                color: rgba(0x8b93ff33),
                radius: 0.0,
                pill: true,
                padding_x: 3.0,
                ..Default::default()
            })),
            ..Default::default()
        };
        let checkbox = std::rc::Rc::new(
            |p: &InlineObjectPaint, w: &mut Window, _: &mut crate::app::App| {
                let th = THEME;
                let b = p.bounds;
                w.paint_quad(
                    b,
                    Some(Background::solid(th.accent)),
                    Edges::default(),
                    TRANSPARENT,
                    Corners::all(3.0),
                );
                w.paint_path(th.accent_text, |path| {
                    let s = b.width();
                    let at = |x: f32, y: f32| Point {
                        x: b.left() + s * x,
                        y: b.top() + s * y,
                    };
                    path.move_to(at(0.22, 0.52));
                    path.line_to(at(0.42, 0.72));
                    path.line_to(at(0.80, 0.30));
                    path.line_to(at(0.70, 0.20));
                    path.line_to(at(0.42, 0.52));
                    path.line_to(at(0.32, 0.42));
                    path.close();
                });
            },
        );
        let column = self.column_width;
        let (narrower, wider) = (
            width_button("− węziej", -40.0, cx),
            width_button("+ szerzej", 40.0, cx),
        );
        div()
            .flex_col()
            .gap(20.0)
            .child(heading("Typografia", "Inter, Literata i JetBrains Mono · kształtowanie HarfBuzz · łamanie wierszy"))
            .child(
                card()
                    .child(
                        div()
                            .flex_row()
                            .items_center()
                            .gap(8.0)
                            .child(narrower)
                            .child(wider)
                            .child(div().text_color(t.muted).text_size(12.0).child(format!("{} px", number(column as f64, 0)))),
                    )
                    .child(div().w(column).text_size(15.0).leading(1.55).child(paragraph))
                    .child(
                        div()
                            .w(column)
                            .font_family("Brulion Literata")
                            .text_size(17.0)
                            .leading(1.5)
                            .text_color(rgb(0xd8d4cc))
                            .child("„Pisz, ile wlezie — brulion wszystko zniesie.” Literata, krój do czytania długich notatek."),
                    ),
            )
            .child(
                card().child(div().text_size(12.0).text_color(t.faint).child("Style w jednym akapicie")).child(
                    text(rich)
                        .span(utf16(0, 11), bold.clone())
                        .span(utf16(13, 17), accent)
                        .span(utf16(19, 24), misspelt)
                        .span(utf16(40, 51), mark)
                        .span(utf16(54, 64), struck),
                ),
            )
            .child(
                card()
                    .child(div().text_size(12.0).text_color(t.faint).child("Kształty pod tekstem i obiekt w wierszu"))
                    .child(
                        div().w(column).text_size(15.0).leading(1.6).child(
                            text(shapes)
                                .inline_object(
                                    range_of("\u{FFFC}"),
                                    InlineObjectSize {
                                        width: 0.95,
                                        ascent: 0.8,
                                        descent: 0.15,
                                        em: true,
                                    },
                                    Some(checkbox),
                                )
                                .span(range_of("#projekt"), tag)
                                .span(range_of("fn(ąę)"), code)
                                .span(range_of("ważne zdanie z pogrubieniem w środku"), highlight)
                                .span(range_of("pogrubieniem"), bold)
                                .span(range_of("\u{00a0}spotkanie z całym zespołem w czwartek\u{00a0}"), chip),
                        ),
                    ),
            )
            .child(
                card()
                    .child(div().text_size(12.0).text_color(t.faint).child("Rozmiary"))
                    .child(div().text_size(32.0).font_bold().child("Nagłówek 32"))
                    .child(div().text_size(24.0).font_semibold().child("Nagłówek 24"))
                    .child(div().text_size(18.0).font_medium().child("Nagłówek 18"))
                    .child(div().text_size(12.0).text_color(t.muted).child("Drobny tekst 12 · ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ")),
            )
            .child(
                card().child(div().text_size(12.0).text_color(t.faint).child("Kod")).child(
                    div()
                        .p(12.0)
                        .rounded(8.0)
                        .bg(rgb(0x111214))
                        .font_family("Brulion JetBrains Mono")
                        .text_size(13.0)
                        .leading(1.5)
                        .text_color(rgb(0xc9d1ff))
                        .whitespace_nowrap()
                        .child("div().flexCol().gap(8).p(16)\n    .child(u\"Cześć, świecie!\");"),
                ),
            )
            .child(
                card()
                    .child(div().text_size(12.0).text_color(t.faint).child("Emoji i symbole (zapasowe kroje)"))
                    .child(div().text_size(20.0).child("✅ ⭐ 📅 🔔 💡 🚀 · ∑ ∫ √ ≈ ≠ ∞")),
            )
    }

    fn settings_controls(&mut self, cx: &mut Context<Gallery>) -> Div {
        let t = THEME;
        let look = ControlLook {
            text: t.text,
            track_off: t.faint,
            track_on: t.accent,
            knob: t.text,
            band: t.surface,
            band_border: t.border,
            raised: t.raised,
            raised_border: t.border,
            rail: t.border,
            fill: t.accent,
            ..ControlLook::default()
        };
        let scale = format!("{} %", self.text_scale as i32);
        card()
            .child(
                div()
                    .text_size(12.0)
                    .text_color(t.faint)
                    .child("Ustawienia: przełącznik, wybór, suwak (controls.h)"),
            )
            .child(
                switch_control(
                    "sync",
                    self.sync_on,
                    "Synchronizacja w tle",
                    None,
                    cx.listener(|g: &mut Gallery, on: &bool, _, cx| {
                        g.sync_on = *on;
                        cx.notify();
                    }),
                    &look,
                )
                .track_focus(&self.switch_focus),
            )
            .child(
                segmented(
                    "theme",
                    &["Jasny", "Ciemny", "Systemowy"],
                    self.theme_choice,
                    "Motyw",
                    cx.listener(|g: &mut Gallery, i: &usize, _, cx| {
                        g.theme_choice = *i;
                        cx.notify();
                    }),
                    &look,
                    None,
                )
                .track_focus(&self.choice_focus),
            )
            .child(
                div()
                    .text_color(t.muted)
                    .child(format!("Rozmiar tekstu: {scale}")),
            )
            .child(
                slider(
                    "scale",
                    self.text_scale,
                    80.0,
                    150.0,
                    10.0,
                    "Rozmiar tekstu",
                    cx.listener(|g: &mut Gallery, v: &f32, _, cx| {
                        g.text_scale = *v;
                        cx.notify();
                    }),
                    &look,
                    Some(&scale),
                )
                .track_focus(&self.slider_focus),
            )
    }

    fn controls(&mut self, window: &mut Window, cx: &mut Context<Gallery>) -> Div {
        let t = THEME;
        let button = |id: &str, label: &str, bg: Color, fg: Color, hover: Color| {
            div()
                .id(id)
                .px(16.0)
                .h(36.0)
                .flex_row()
                .items_center()
                .rounded(10.0)
                .bg(bg)
                .text_color(fg)
                .font_medium()
                .cursor_pointer()
                .hover(move |s| s.background = Some(Background::solid(hover)))
                .active(|s| s.opacity = 0.8)
                .role(Role::Button)
                .child(label.to_string())
        };
        let tags = [
            "#praca",
            "#dom",
            "#pomysły",
            "#zdrowie",
            "#książki",
            "#podróże",
            "#kod",
        ];
        let chips: Vec<Div> = tags
            .iter()
            .enumerate()
            .map(|(i, tag)| {
                div()
                    .id(ElementId::indexed("chip", i as u64))
                    .px(10.0)
                    .py(4.0)
                    .rounded_full()
                    .bg(t.raised)
                    .border(1.0)
                    .border_color(t.border)
                    .text_size(12.0)
                    .text_color(t.muted)
                    .hover(|s| {
                        s.border_color = THEME.accent;
                        s.text.color = Some(THEME.text);
                    })
                    .child(*tag)
            })
            .collect();
        let focused = self.focus.is_focused(window);
        let search_focused = self.search.read(cx).focus_handle().is_focused(window);
        let note_focused = self.note.read(cx).focus_handle().is_focused(window);
        let settings = self.settings_controls(cx);
        div()
            .flex_col()
            .gap(20.0)
            .child(heading(
                "Kontrolki",
                "Najechanie, naciśnięcie, fokus i klawiatura — bez QML",
            ))
            .child(settings)
            .child(
                card()
                    .child(
                        div()
                            .flex_row()
                            .gap(10.0)
                            .flex_wrap()
                            .child(
                                button(
                                    "primary",
                                    "Zapisz",
                                    t.accent,
                                    t.accent_text,
                                    t.accent_hover,
                                )
                                .on_click(cx.listener(
                                    |g: &mut Gallery, _: &ClickEvent, _, cx| {
                                        g.counter += 1;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                button("secondary", "Anuluj", t.raised, t.text, t.hover)
                                    .border(1.0)
                                    .border_color(t.border),
                            )
                            .child(button(
                                "danger",
                                "Usuń",
                                rgba(0xf0716b26),
                                t.danger,
                                rgba(0xf0716b40),
                            ))
                            .child(
                                button(
                                    "like",
                                    "❤ Lubię",
                                    if self.liked {
                                        rgba(0xf0716b33)
                                    } else {
                                        t.raised
                                    },
                                    if self.liked { t.danger } else { t.text },
                                    t.hover,
                                )
                                .checked(self.liked)
                                .aria_label("Lubię")
                                .on_click(cx.listener(
                                    |g: &mut Gallery, _: &ClickEvent, _, cx| {
                                        g.liked = !g.liked;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .text_color(t.muted)
                            .child(format!("Zapisano {} razy", self.counter)),
                    ),
            )
            .child(
                card()
                    .child(
                        div()
                            .text_size(12.0)
                            .text_color(t.faint)
                            .child("Fokus i klawisze: kliknij pole, potem Enter lub spacja"),
                    )
                    .child(
                        div()
                            .id("focusable")
                            .track_focus(&self.focus)
                            .px(14.0)
                            .py(10.0)
                            .rounded(10.0)
                            .bg(t.raised)
                            .border(2.0)
                            .border_color(if focused { t.accent } else { t.border })
                            .cursor_pointer()
                            .on_click(cx.listener(|g: &mut Gallery, e: &ClickEvent, _, cx| {
                                if e.is_keyboard || e.from_accessibility {
                                    g.counter += 1;
                                    cx.notify();
                                }
                            }))
                            .child(if focused {
                                "Ma fokus — Enter dodaje"
                            } else {
                                "Bez fokusu"
                            }),
                    ),
            )
            .child(
                card()
                    .child(
                        div()
                            .text_size(12.0)
                            .text_color(t.faint)
                            .child("Pola tekstowe (IME, schowek, cofanie)"),
                    )
                    .child(
                        div()
                            .px(12.0)
                            .py(9.0)
                            .rounded(10.0)
                            .bg(t.raised)
                            .border(1.0)
                            .border_color(if search_focused { t.accent } else { t.border })
                            .child(self.search.clone()),
                    )
                    .child(
                        div()
                            .px(12.0)
                            .py(9.0)
                            .rounded(10.0)
                            .bg(t.raised)
                            .border(1.0)
                            .border_color(if note_focused { t.accent } else { t.border })
                            .leading(1.5)
                            .child(self.note.clone()),
                    ),
            )
            .child(
                card()
                    .child(
                        div()
                            .text_size(12.0)
                            .text_color(t.faint)
                            .child("Etykiety (zawijanie flex-wrap)"),
                    )
                    .child(div().flex_row().flex_wrap().gap(8.0).children(chips)),
            )
            .child(
                div()
                    .flex_row()
                    .gap(16.0)
                    .flex_wrap()
                    .child(
                        div()
                            .w(260.0)
                            .h(140.0)
                            .rounded(16.0)
                            .background(Background::linear(135.0, rgb(0x6d74ff), rgb(0xd27bff)))
                            .shadow_lg()
                            .p(18.0)
                            .flex_col()
                            .justify_end()
                            .child(
                                div()
                                    .text_size(18.0)
                                    .font_bold()
                                    .text_color(WHITE)
                                    .child("Gradient"),
                            )
                            .child(
                                div()
                                    .text_size(12.0)
                                    .text_color(rgba(0xffffffcc))
                                    .child("135° · cień lg"),
                            ),
                    )
                    .child(
                        div()
                            .w(260.0)
                            .h(140.0)
                            .rounded(16.0)
                            .bg(t.surface)
                            .border(1.0)
                            .border_color(t.border)
                            .p(18.0)
                            .flex_row()
                            .items_center()
                            .gap(14.0)
                            .child(
                                div()
                                    .size(56.0)
                                    .rounded_full()
                                    .background(Background::linear(
                                        200.0,
                                        t.success,
                                        rgb(0x3aa0ff),
                                    )),
                            )
                            .child(
                                div()
                                    .flex_col()
                                    .gap(2.0)
                                    .child(div().font_semibold().child("Janek Brulion"))
                                    .child(
                                        div()
                                            .text_size(12.0)
                                            .text_color(t.muted)
                                            .child("zalogowany · 3 urządzenia"),
                                    ),
                            ),
                    ),
            )
    }

    fn long_list(&mut self, cx: &mut Context<Gallery>) -> Div {
        let t = THEME;
        let selected_row = self.selected_row;
        let me = cx.entity_id();
        div()
            .flex_col()
            .gap(20.0)
            .h(620.0)
            .child(heading(
                "Długa lista",
                "100 000 wierszy — w klatce istnieją tylko widoczne",
            ))
            .child(
                uniform_list("rows", 100_000, move |i, _, _| {
                    let th = THEME;
                    let selected = selected_row == i;
                    let task = i % 3 == 0;
                    let mut marker = div()
                        .aria_hidden(true)
                        .size(16.0)
                        .rounded(if task { 4.0 } else { 8.0 })
                        .border(if task { 1.5 } else { 0.0 })
                        .border_color(th.muted);
                    if !task {
                        marker = marker.size(6.0).mx(5.0).bg(th.faint);
                    }
                    div()
                        .id(ElementId::indexed("row", i as u64))
                        .flex_row()
                        .items_center()
                        .gap(12.0)
                        .px(14.0)
                        .h(40.0)
                        .border_b(1.0)
                        .border_color(th.border)
                        .when(selected, |d| d.bg(rgba(0x8b93ff1f)))
                        .selected(selected)
                        .hover(|s| s.background = Some(Background::solid(THEME.raised)))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.update_entity::<Gallery, _>(me, |g, cx| {
                                g.selected_row = i;
                                cx.notify();
                            });
                        })
                        .child(marker)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .child(format!(
                                    "{}{} — jutro o 9 zadzwonić do Łucji w sprawie żółwia",
                                    if task { "Zadanie " } else { "Notatka " },
                                    i + 1
                                )),
                        )
                        .child(
                            div()
                                .text_size(12.0)
                                .text_color(th.faint)
                                .child(format!("{} lis", i % 28 + 1)),
                        )
                        .into_any()
                })
                .item_height(40.0)
                .aria_label("Notatki")
                .flex_1()
                .rounded(14.0)
                .bg(t.surface)
                .border(1.0)
                .border_color(t.border),
            )
    }

    fn drawing(&mut self) -> Div {
        let t = THEME;
        let wave = canvas(|b: Rect, w: &mut Window, _| {
            let th = THEME;
            for i in 1..4 {
                let y = b.top() + b.height() * i as f32 / 4.0;
                w.paint_quad(
                    Rect::from_xywh(b.left(), y, b.width(), 1.0),
                    Some(Background::solid(th.border)),
                    Edges::default(),
                    TRANSPARENT,
                    Corners::default(),
                );
            }
            let f = |x: f32| {
                let u = (x - b.left()) / b.width();
                b.top() + b.height() * (0.55 - 0.3 * (u * 6.2).sin() * (-u * 0.8).exp())
            };
            w.paint_path(rgba(0x8b93ff33), |p| {
                p.move_to(Point {
                    x: b.left(),
                    y: b.bottom(),
                });
                let mut x = b.left();
                while x <= b.right() {
                    p.line_to(Point { x, y: f(x) });
                    x += 4.0;
                }
                p.line_to(Point {
                    x: b.right(),
                    y: b.bottom(),
                });
                p.close();
            });
            w.paint_path(th.accent, |p| {
                p.move_to(Point {
                    x: b.left(),
                    y: f(b.left()) - 1.25,
                });
                let mut x = b.left();
                while x <= b.right() {
                    p.line_to(Point { x, y: f(x) - 1.25 });
                    x += 4.0;
                }
                let mut x = b.right();
                while x >= b.left() {
                    p.line_to(Point { x, y: f(x) + 1.25 });
                    x -= 4.0;
                }
                p.close();
            });
        })
        .h(220.0)
        .w_full();
        let ring = canvas(|b: Rect, w: &mut Window, _| {
            let th = THEME;
            let c = b.center();
            let r = b.width().min(b.height()) / 2.0 - 4.0;
            let parts = [0.42, 0.27, 0.19, 0.12];
            let colors = [th.accent, th.success, th.warning, th.danger];
            let mut a = -PI / 2.0;
            for i in 0..4 {
                let a1 = a + parts[i] * 2.0 * PI - 0.04;
                w.paint_path(colors[i], |p| {
                    p.arc_to(c, r, a, a1);
                    p.arc_to(c, r * 0.62, a1, a);
                    p.close();
                });
                a = a1 + 0.04;
            }
        })
        .size(180.0);
        div()
            .flex_col()
            .gap(20.0)
            .child(heading("Rysowanie", "Ścieżki, łuki i krzywe — wypełnianie bez QPainter"))
            .child(card().role(Role::Image).aria_label("Wykres: fala, która gaśnie").child(wave))
            .child(
                div()
                    .flex_row()
                    .gap(16.0)
                    .child(
                        card()
                            .w(240.0)
                            .items_center()
                            .role(Role::Image)
                            .aria_label("Wykres pierścieniowy: 42 %, 27 %, 19 % i 12 %")
                            .child(ring),
                    )
                    .child(card().flex_1().child(div().text_color(t.muted).leading(1.5).child(
                        "Każdy kształt to ścieżka spłaszczona do odcinków i wypełniona regułą non-zero \
z antyaliasingiem pokrycia — tym samym kodem, którym rasteryzujemy glify.",
                    ))),
            )
    }

    fn footer(&self, window: &Window) -> Div {
        let t = THEME;
        let s = window.last_frame_stats();
        // Statistics that change with every frame: left out of the accessibility tree.
        div()
            .aria_hidden(true)
            .flex_row()
            .items_center()
            .overflow_hidden()
            .gap(18.0)
            .px(16.0)
            .h(30.0)
            .bg(t.surface)
            .border_t(1.0)
            .border_color(t.border)
            .text_size(11.0)
            .text_color(t.faint)
            .font_family("Brulion JetBrains Mono")
            .child(format!("klatka {}", window.frame_count()))
            .child(format!("{} prymitywów", s.primitives))
            .child(format!("{} węzłów układu", s.layout_nodes))
            .child(format!("budowa {} ms", number(s.build_micros / 1000.0, 2)))
            .child(format!(
                "raster {} ms",
                number(s.present_micros / 1000.0, 2)
            ))
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = THEME;
        let content: AnyElement = match self.section {
            0 => self.typography(cx).into_any(),
            1 => self.controls(window, cx).into_any(),
            2 => self.long_list(cx).into_any(),
            _ => self.drawing().into_any(),
        };
        let narrow = window.viewport_size().width < 640.0;
        let sidebar = self.sidebar(window, cx);
        div()
            .size_full()
            .flex_col()
            .bg(t.background)
            .font_family("Brulion Inter")
            .text_color(t.text)
            .text_size(14.0)
            .child(
                div().flex_row().flex_1().min_h(0.0).child(sidebar).child(
                    div()
                        .id("content")
                        .flex_1()
                        .min_w_0()
                        .flex_col()
                        .overflow_y_scroll()
                        .p(if narrow { 12.0 } else { 28.0 })
                        .gap(20.0)
                        .child(content),
                ),
            )
            .child(self.footer(window))
    }
}
