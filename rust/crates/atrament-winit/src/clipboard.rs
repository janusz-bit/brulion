//! The system's clipboard and primary selection for the winit host (`wayland/waylandclipboard.cpp`,
//! `x11/x11clipboard.cpp`): on Wayland the seat's selection through the window's own connection
//! (smithay-clipboard: a thread with its own event queue on winit's `wl_display`, the
//! primary-selection protocol beside wl_data_device), on X11 the CLIPBOARD and PRIMARY selections
//! through a connection of its own (x11-clipboard: a thread owns what was written and answers
//! other clients' requests). Elsewhere (no display: the tests' headless runs) the app's own
//! memory, as before.

use std::cell::RefCell;

#[cfg(freedesktop)]
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

/// How long a read from another X client may take (x11clipboard.cpp's).
#[cfg(freedesktop)]
const X11_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(1000);

#[cfg(not(freedesktop))]
pub(crate) enum System {}

#[cfg(freedesktop)]
pub(crate) enum System {
    /// (Dropped before winit's display: `Host` takes it out when the loop ends.)
    Wayland(smithay_clipboard::Clipboard),
    X11(Box<x11_clipboard::Clipboard>),
}

/// The clipboard and the primary selection: the system's once a window gave its display, the
/// app's memory until then.
#[derive(Default)]
pub(crate) struct Clipboards {
    system: RefCell<Option<System>>,
    clipboard: RefCell<Option<String>>,
    primary: RefCell<Option<String>>,
}

impl Clipboards {
    /// Connects to the display `window` is on (once; nothing for another kind of display).
    #[cfg(not(freedesktop))]
    pub(crate) fn attach(&self, _window: &winit::window::Window) {}

    #[cfg(freedesktop)]
    pub(crate) fn attach(&self, window: &winit::window::Window) {
        if self.system.borrow().is_some() || std::env::var_os("ATRAMENT_MEMORY_CLIPBOARD").is_some()
        {
            return;
        }
        let Ok(handle) = window.display_handle() else {
            return;
        };
        let system = match handle.as_raw() {
            RawDisplayHandle::Wayland(w) => {
                // SAFETY: the pointer is winit's `wl_display`, alive for as long as the event
                // loop; the clipboard is dropped before the loop (`Clipboards::detach`, called by
                // the host when `run_app` returns, before the event loop is dropped).
                #[allow(unsafe_code)]
                let c = unsafe { smithay_clipboard::Clipboard::new(w.display.as_ptr()) };
                Some(System::Wayland(c))
            }
            RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_) => x11_clipboard::Clipboard::new()
                .ok()
                .map(|c| System::X11(Box::new(c))),
            _ => None,
        };
        *self.system.borrow_mut() = system;
        if std::env::var_os("ATRAMENT_DEBUG").is_some() {
            eprintln!("clipboards: {}", self.kind());
        }
    }

    /// Lets go of the display (before winit closes it).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn detach(&self) {
        self.system.borrow_mut().take();
    }

    #[cfg_attr(not(freedesktop), allow(dead_code))]
    pub(crate) fn kind(&self) -> &'static str {
        match &*self.system.borrow() {
            #[cfg(freedesktop)]
            Some(System::Wayland(_)) => "wayland",
            #[cfg(freedesktop)]
            Some(System::X11(_)) => "x11",
            #[cfg(not(freedesktop))]
            Some(_) => "system",
            None => "memory",
        }
    }

    pub(crate) fn write(&self, text: &str, primary: bool) {
        match &*self.system.borrow() {
            #[cfg(not(freedesktop))]
            Some(_) => {}
            #[cfg(freedesktop)]
            Some(System::Wayland(c)) => {
                if primary {
                    c.store_primary(text);
                } else {
                    c.store(text);
                }
            }
            #[cfg(freedesktop)]
            Some(System::X11(c)) => {
                let a = &c.setter.atoms;
                let selection = if primary { a.primary } else { a.clipboard };
                let _ = c.store(selection, a.utf8_string, text.as_bytes());
            }
            None => {
                // Windows' clipboard (no primary selection there: the app's memory keeps it).
                #[cfg(windows)]
                if !primary {
                    crate::windows::write_clipboard(text);
                    return;
                }
                let slot = if primary {
                    &self.primary
                } else {
                    &self.clipboard
                };
                *slot.borrow_mut() = Some(text.to_string());
                // The page's: the system clipboard through the async API (the page reads it back
                // from a `paste` event, never on its own).
                #[cfg(target_arch = "wasm32")]
                if !primary {
                    crate::web::write_clipboard(text);
                }
            }
        }
    }

    /// A paste's text (the web's `paste` event): the clipboard now, as the app reads it next.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn paste(&self, text: &str) {
        *self.clipboard.borrow_mut() = Some(text.to_string());
    }

    /// None: nothing there (or no text in it).
    pub(crate) fn read(&self, primary: bool) -> Option<String> {
        match &*self.system.borrow() {
            #[cfg(not(freedesktop))]
            Some(_) => None,
            #[cfg(freedesktop)]
            Some(System::Wayland(c)) => {
                let text = if primary { c.load_primary() } else { c.load() };
                text.ok()
            }
            #[cfg(freedesktop)]
            Some(System::X11(c)) => {
                let a = &c.getter.atoms;
                let selection = if primary { a.primary } else { a.clipboard };
                let bytes = c
                    .load(selection, a.utf8_string, a.property, X11_READ_TIMEOUT)
                    .ok()?;
                // (An empty answer: no owner, or one with no text.)
                (!bytes.is_empty()).then(|| String::from_utf8_lossy(&bytes).into_owned())
            }
            None => {
                #[cfg(windows)]
                if !primary {
                    return crate::windows::read_clipboard();
                }
                let slot = if primary {
                    &self.primary
                } else {
                    &self.clipboard
                };
                slot.borrow().clone()
            }
        }
    }
}
