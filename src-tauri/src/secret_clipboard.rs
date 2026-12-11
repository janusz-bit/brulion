//! A secret on the clipboard: a recovery key, a token, a link that carries one.
//!
//! Clipboard managers keep what is copied: KDE's Klipper for days and across restarts, Windows'
//! clipboard history and its cloud clipboard, the programs that watch the pasteboard on macOS.
//! A secret copied through `clipboard_copy_secret` goes onto the clipboard together with the
//! platform's word that it is one, which those managers honour:
//!
//! * Linux: the `x-kde-passwordManagerHint` target with the value `secret` — KDE's convention,
//!   set by password managers and read by GNOME's and other clipboard managers too. Through
//!   GTK's own clipboard, so that it works wherever copying from the app works (X11, Wayland).
//! * Windows: `ExcludeClipboardContentFromMonitorProcessing` — neither the clipboard history
//!   nor the cloud clipboard nor a monitoring program takes it (`arboard`).
//! * macOS: the pasteboard's concealed type, nspasteboard.org's convention (`arboard`).
//!
//! Android has its own way, in the `brulion-android` plugin (`copy_sensitive_clipboard`: the
//! system then shows no preview of the text). Nothing is cleared after a time: a key is copied
//! to be pasted somewhere, and how long that takes is the user's to say.

#![forbid(unsafe_code)]

use tauri::{AppHandle, Runtime};

/// Copies `text` as a secret. Fails with the reason when the clipboard cannot be written (the
/// page then copies it the ordinary way, which is better than not at all).
#[tauri::command]
pub async fn clipboard_copy_secret<R: Runtime>(
    app: AppHandle<R>,
    text: String,
) -> Result<(), String> {
    copy(&app, text)
}

#[cfg(target_os = "linux")]
fn copy<R: Runtime>(app: &AppHandle<R>, text: String) -> Result<(), String> {
    use std::sync::mpsc;
    use std::time::Duration;

    // GTK is the main thread's; a command like this one runs elsewhere.
    let (tx, rx) = mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(linux::set(text));
    })
    .map_err(|e| format!("the main thread cannot be reached: {e}"))?;
    rx.recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the clipboard did not answer in time".to_owned())?
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn copy<R: Runtime>(_app: &AppHandle<R>, text: String) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    #[cfg(target_os = "windows")]
    let set = {
        use arboard::SetExtWindows;
        // `ExcludeClipboardContentFromMonitorProcessing`: with it nothing of the clipboard goes
        // into the history or to the user's other devices, so the two narrower marks are not set.
        clipboard.set().exclude_from_monitoring()
    };
    #[cfg(target_os = "macos")]
    let set = {
        use arboard::SetExtApple;
        clipboard.set().exclude_from_history()
    };
    set.text(text).map_err(|e| e.to_string())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn copy<R: Runtime>(_app: &AppHandle<R>, _text: String) -> Result<(), String> {
    Err("not available on this platform".to_owned())
}

#[cfg(target_os = "linux")]
mod linux {
    use gtk::{Clipboard, TargetEntry, TargetFlags};

    /// The target clipboard managers look for, and the value that says "do not keep this".
    pub(super) const HINT_TARGET: &str = "x-kde-passwordManagerHint";
    pub(super) const HINT_VALUE: &[u8] = b"secret";
    /// The targets GTK offers for a text (`gtk_target_list_add_text_targets` for UTF-8).
    pub(super) const TEXT_TARGETS: &[&str] = &[
        "UTF8_STRING",
        "COMPOUND_TEXT",
        "TEXT",
        "STRING",
        "text/plain;charset=utf-8",
        "text/plain",
    ];
    const TEXT: u32 = 0;
    const HINT: u32 = 1;

    /// Puts `text` on the clipboard with the hint beside it. On the main thread.
    pub(super) fn set(text: String) -> Result<(), String> {
        let clipboard = Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
        let mut targets: Vec<TargetEntry> = TEXT_TARGETS
            .iter()
            .map(|target| TargetEntry::new(target, TargetFlags::empty(), TEXT))
            .collect();
        targets.push(TargetEntry::new(HINT_TARGET, TargetFlags::empty(), HINT));
        // The clipboard asks for the data when somebody pastes (or a manager looks): the text in
        // the form asked for, or the hint. It is not handed to a clipboard manager to keep when
        // the app ends (`set_can_store` is left alone): a secret goes with the app.
        let offered = clipboard.set_with_data(&targets, move |_, data, info| {
            if info == HINT {
                data.set(&data.target(), 8, HINT_VALUE);
            } else {
                data.set_text(&text);
            }
        });
        if offered {
            Ok(())
        } else {
            Err("the clipboard refused the text".to_owned())
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::linux::{HINT_TARGET, HINT_VALUE, TEXT_TARGETS};

    #[test]
    fn the_hint_is_kdes_and_the_text_is_offered_as_utf8() {
        // What Klipper, GPaste, CopyQ and others compare with, letter for letter.
        assert_eq!(HINT_TARGET, "x-kde-passwordManagerHint");
        assert_eq!(HINT_VALUE, b"secret");
        assert!(TEXT_TARGETS.contains(&"UTF8_STRING"));
        assert!(TEXT_TARGETS.contains(&"text/plain;charset=utf-8"));
        assert!(!TEXT_TARGETS.contains(&HINT_TARGET));
    }
}
