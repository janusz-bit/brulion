//! Atrament on winit (docs/RUST.md Phase 8): the desktop host for Linux (Wayland and X11 through
//! winit), the first of the platforms atrament-rs runs on — an `atrament_ui::App`'s windows as
//! winit windows, their frames presented through wgpu (atrament-gpu), input translated (keys with
//! the layout's text: dead keys and compose included, the mouse with double and triple clicks,
//! the wheel, fingers, pinches), the input method (winit's `Ime`: preedit, commit, the candidate
//! window's place), and AccessKit's adapter (AT-SPI on Linux) fed with each frame's semantic tree,
//! its actions dispatched back. Windows, Android and the browser are the next wave's.

mod clipboard;
#[cfg(freedesktop)]
mod desktop;
pub mod host;
pub mod ime;
pub mod keys;
#[cfg(target_arch = "wasm32")]
mod web;
pub mod webinput;
#[cfg(windows)]
mod windows;
pub mod winpure;

pub use host::{HostOptions, run};

/// A parameter of the page's URL (the web: `?section=1`).
#[cfg(target_arch = "wasm32")]
pub fn page_param(name: &str) -> Option<String> {
    web::query_param(name)
}
