//! Atrament on winit (docs/RUST.md Phase 8): the desktop host for Linux (Wayland and X11 through
//! winit), the first of the platforms atrament-rs runs on — an `atrament_ui::App`'s windows as
//! winit windows, their frames presented through wgpu (atrament-gpu), input translated (keys with
//! the layout's text: dead keys and compose included, the mouse with double and triple clicks,
//! the wheel, fingers, pinches), the input method (winit's `Ime`: preedit, commit, the candidate
//! window's place), and AccessKit's adapter (AT-SPI on Linux) fed with each frame's semantic tree,
//! its actions dispatched back. Windows, Android and the browser are the next wave's.

#[cfg(target_os = "android")]
mod android;
pub mod androidime;
mod clipboard;
#[cfg(freedesktop)]
mod desktop;
pub mod drops;
pub mod host;
pub mod ime;
pub mod imeedit;
pub mod keys;
#[cfg(freedesktop)]
mod textinput;
#[cfg(target_arch = "wasm32")]
mod web;
pub mod webaccessibility;
pub mod webinput;
#[cfg(windows)]
mod windows;

/// Windows' file dialog for a request, modal on the calling thread (the host's `pick_files` runs
/// it on a thread of its own; the Wine check drives it).
#[cfg(windows)]
#[doc(hidden)]
pub fn windows_pick_files(request: &atrament_ui::platform::FilePickRequest) -> Option<Vec<String>> {
    windows::pick_files(request)
}
pub mod winpure;

pub use host::{HostOptions, run};

/// A parameter of the page's URL (the web: `?section=1`).
#[cfg(target_arch = "wasm32")]
pub fn page_param(name: &str) -> Option<String> {
    web::query_param(name)
}

/// The string extra `name` of the intent that started the activity (a check's script: `am start
/// --es atrament.check services`); none on a plain NativeActivity.
#[cfg(target_os = "android")]
pub fn android_intent_extra(
    app: &winit::platform::android::activity::AndroidApp,
    name: &str,
) -> Option<String> {
    android::Jni::new(app)?.intent_extra(name)
}

/// A line on the page's console (the web checks read it).
#[cfg(target_arch = "wasm32")]
pub fn web_log(text: &str) {
    web::log(text)
}
