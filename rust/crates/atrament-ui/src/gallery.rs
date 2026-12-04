//! A small gallery of what the first slice of atrament-ui draws — the C++ gallery's opening in
//! spirit (`src/atrament/gallery`): a heading, a card with a shadow, Polish text that wraps,
//! buttons that count clicks and take the focus, a list. Drawn by the tests (CPU and GPU) and by
//! `examples/gallery.rs` in a winit window.

use std::cell::RefCell;
use std::rc::Rc;

use atrament_base::{Color, rgb, rgba};

use crate::div::{Div, div};
use crate::semantics::Role;
use crate::text::text;
use crate::window::FocusHandle;

/// What the gallery remembers between frames.
#[derive(Debug)]
pub struct GalleryState {
    pub clicks: u32,
    pub checked: bool,
    pub save: FocusHandle,
    pub cancel: FocusHandle,
    pub check: FocusHandle,
}

impl Default for GalleryState {
    fn default() -> Self {
        GalleryState {
            clicks: 0,
            checked: false,
            save: FocusHandle::new(),
            cancel: FocusHandle::new(),
            check: FocusHandle::new(),
        }
    }
}

const INK: u32 = 0x1d2433;
const ACCENT: u32 = 0x3b6fd8;

fn button(label: &str, primary: bool, focus: &FocusHandle) -> Div {
    let (background, color) = if primary {
        (rgb(ACCENT), rgb(0xffffff))
    } else {
        (rgb(0xeef1f6), rgb(INK))
    };
    div()
        .px_py(14.0, 8.0)
        .rounded(8.0)
        .bg(background)
        .border(1.0, rgba(0x1d243326))
        .track_focus(focus)
        .role(Role::Button)
        .label(label)
        .child(text(label).size(14.0).color(color).nowrap())
}

/// The gallery for a window of any size.
pub fn gallery(state: &Rc<RefCell<GalleryState>>) -> Div {
    let s = state.borrow();
    let counter = format!("Kliknięto: {}", s.clicks);
    let save = {
        let state = state.clone();
        button("Zapisz", true, &s.save).on_click(move |_| state.borrow_mut().clicks += 1)
    };
    let cancel = {
        let state = state.clone();
        button("Anuluj", false, &s.cancel).on_click(move |_| state.borrow_mut().clicks = 0)
    };
    let check = {
        let state = state.clone();
        // The box: filled with the accent and a white tick when checked.
        let tick = div()
            .w(18.0)
            .h(18.0)
            .rounded(4.0)
            .justify_center()
            .items_center();
        let tick = if s.checked {
            tick.bg(rgb(ACCENT))
                .child(text("✓").size(13.0).bold().color(rgb(0xffffff)).nowrap())
        } else {
            tick.bg(rgb(0xffffff)).border(1.5, rgb(0x8a93a6))
        };
        div()
            .flex_row()
            .items_center()
            .gap(8.0)
            .track_focus(&s.check)
            .role(Role::CheckBox)
            .label("Przypomnij jutro o 9:00")
            .toggled(s.checked)
            .on_click(move |_| {
                let mut s = state.borrow_mut();
                s.checked = !s.checked;
            })
            .child(tick)
            .child(text("Przypomnij jutro o 9:00").size(14.0).color(rgb(INK)))
    };
    let items = [
        "Zakupy: chleb, masło, jaja",
        "Spotkanie z Łucją — 14:30",
        "Termin: piątek 📅",
    ];
    div()
        .flex_col()
        .size_full()
        .p(20.0)
        .gap(16.0)
        .bg(rgb(0xf6f7fb))
        .child(
            text("Atrament w Ruście")
                .size(24.0)
                .bold()
                .color(rgb(INK))
                .heading(),
        )
        .child(
            div()
                .flex_col()
                .p(16.0)
                .gap(12.0)
                .rounded(12.0)
                .bg(rgb(0xffffff))
                .border(1.0, rgba(0x1d24331a))
                .shadow(
                    12.0,
                    Color {
                        r: 0.1,
                        g: 0.13,
                        b: 0.2,
                        a: 0.18,
                    },
                )
                .role(Role::Group)
                .label("Notatka")
                .child(
                    text("Zażółć gęślą jaźń")
                        .size(18.0)
                        .color(rgb(INK))
                        .heading(),
                )
                .child(
                    text(
                        "Brulion trzyma notatki w zwykłych plikach Markdown. Ten akapit \
                         zawija się do szerokości karty, a każdy znak — ą, ć, ę, ł, ń, ó, ś, \
                         ź, ż — rysuje ta sama czcionka na procesorze i na karcie graficznej.",
                    )
                    .size(14.0)
                    .color(rgb(0x3a4256)),
                )
                .child(check)
                .child(
                    div()
                        .flex_row()
                        .items_center()
                        .gap(10.0)
                        .child(save)
                        .child(cancel)
                        .child(text(counter).size(13.0).color(rgb(0x5b6478)).nowrap()),
                ),
        )
        .child(
            div()
                .flex_col()
                .gap(6.0)
                .role(Role::List)
                .label("Lista")
                .children(items.iter().map(|item| {
                    div()
                        .px_py(10.0, 6.0)
                        .rounded(6.0)
                        .gradient(90.0, rgb(0xe8eefc), rgb(0xf6f7fb))
                        .role(Role::ListItem)
                        .label(item)
                        .child(text(*item).size(14.0).color(rgb(INK)))
                })),
        )
}
