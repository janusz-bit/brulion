//! The main window's picture, for the remote control's `screenshot` (docs/CLI.md "Remote
//! control"): what the WebView itself drew, read from it directly — not the screen, so it works
//! on a display nobody sees (Xvfb in CI, a Wayland session that does not let programs read the
//! screen) and never shows another window.
//!
//! Linux: WebKitGTK's snapshot of the visible part of the page, encoded as PNG with gdk-pixbuf.
//! Other platforms answer [`CaptureError::Unsupported`] for now.

#![forbid(unsafe_code)]

use std::time::Duration;

use tauri::{Runtime, WebviewWindow};

/// A window's picture as a PNG file's bytes, with its size in pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowPicture {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Why there is no picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    /// This platform's WebView is not read yet.
    Unsupported,
    /// The WebView did not answer in time.
    Timeout,
    /// The WebView or the encoder refused.
    Failed(String),
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CaptureError::Unsupported => f.write_str("not available on this platform"),
            CaptureError::Timeout => f.write_str("the WebView did not answer in time"),
            CaptureError::Failed(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for CaptureError {}

/// The picture of what `window`'s WebView shows now. Waits up to `timeout` for the WebView; must
/// not be called on the main thread (the WebView answers there).
pub fn capture_window<R: Runtime>(
    window: &WebviewWindow<R>,
    timeout: Duration,
) -> Result<WindowPicture, CaptureError> {
    #[cfg(target_os = "linux")]
    {
        linux::capture(window, timeout)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, timeout);
        Err(CaptureError::Unsupported)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::mpsc;
    use std::time::Duration;

    use gtk::cairo::{ImageSurface, Surface};
    use tauri::{Runtime, WebviewWindow};
    use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt, gio};

    use super::{CaptureError, WindowPicture};

    pub(super) fn capture<R: Runtime>(
        window: &WebviewWindow<R>,
        timeout: Duration,
    ) -> Result<WindowPicture, CaptureError> {
        let (tx, rx) = mpsc::channel::<Result<WindowPicture, CaptureError>>();
        window
            .with_webview(move |platform| {
                // On the main thread: the snapshot is asked for here and its answer comes here.
                platform.inner().snapshot(
                    SnapshotRegion::Visible,
                    SnapshotOptions::NONE,
                    None::<&gio::Cancellable>,
                    move |result| {
                        let picture = result
                            .map_err(|e| CaptureError::Failed(format!("WebKitGTK snapshot: {e}")))
                            .and_then(encode_png);
                        let _ = tx.send(picture);
                    },
                );
            })
            .map_err(|e| CaptureError::Failed(format!("the WebView cannot be reached: {e}")))?;
        rx.recv_timeout(timeout)
            .map_err(|_| CaptureError::Timeout)?
    }

    /// A snapshot as PNG. gdk-pixbuf does the encoding (and turns cairo's premultiplied pixels
    /// back into plain ones): cairo's own PNG writer is a feature Tauri's cairo-rs is built
    /// without. Runs on the main thread, where GDK may be used.
    pub(super) fn encode_png(surface: Surface) -> Result<WindowPicture, CaptureError> {
        let image = ImageSurface::try_from(surface)
            .map_err(|_| CaptureError::Failed("the snapshot is no image".to_owned()))?;
        let (width, height) = (image.width(), image.height());
        if width <= 0 || height <= 0 {
            return Err(CaptureError::Failed("the snapshot is empty".to_owned()));
        }
        let pixbuf = gtk::gdk::pixbuf_get_from_surface(&image, 0, 0, width, height)
            .ok_or_else(|| CaptureError::Failed("the snapshot cannot be read".to_owned()))?;
        let png = pixbuf
            .save_to_bufferv("png", &[])
            .map_err(|e| CaptureError::Failed(format!("PNG encoding: {e}")))?;
        Ok(WindowPicture {
            png,
            width: width.unsigned_abs(),
            height: height.unsigned_abs(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_error_display_and_window_picture_preserve_details_and_polish_utf8() {
        assert_eq!(
            CaptureError::Unsupported.to_string(),
            "not available on this platform"
        );
        assert_eq!(
            CaptureError::Timeout.to_string(),
            "the WebView did not answer in time"
        );
        let failed = CaptureError::Failed("Błąd zrzutu ekranu — żółć".to_owned());
        assert_eq!(failed.to_string(), "Błąd zrzutu ekranu — żółć");
        assert_eq!(failed.clone(), failed);
        assert_ne!(CaptureError::Unsupported, CaptureError::Timeout);

        // Verify `std::error::Error` trait implementation.
        let err_ref: &dyn std::error::Error = &failed;
        assert!(err_ref.source().is_none());

        let pic = WindowPicture {
            png: vec![0x89, b'P', b'N', b'G'],
            width: 1280,
            height: 720,
        };
        assert_eq!(pic.clone(), pic);
        assert_eq!(pic.width, 1280);
        assert_eq!(pic.height, 720);
    }
}
