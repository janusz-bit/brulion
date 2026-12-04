//! Files dropped from another app (winit's file drops: X11's XDND, Windows' OLE drop target) as
//! Atrament's drag offer and data: a `text/uri-list` of `file://` URIs (percent-encoded) beside
//! the paths, as the other platforms give them.

use atrament_ui::platform::{DragData, DragOffer, DropAction, drop_actions};

/// What a drag of files offers: their URIs, to be copied.
pub fn file_offer() -> DragOffer {
    DragOffer {
        mime_types: vec!["text/uri-list".into()],
        allowed: drop_actions(&[DropAction::Copy]),
    }
}

/// A path as a `file://` URI (RFC 8089: the path's bytes percent-encoded but the unreserved and
/// `/`).
pub fn file_uri(path: &str) -> String {
    let mut out = String::from("file://");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The dropped files' data: the paths, and their URIs as `text/uri-list` (CRLF after each).
pub fn file_data(paths: &[String]) -> DragData {
    let list: String = paths.iter().map(|p| file_uri(p) + "\r\n").collect();
    DragData {
        texts: vec![("text/uri-list".into(), list)],
        files: paths.to_vec(),
    }
}
