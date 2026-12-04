//! The desktop's file picker through xdg-desktop-portal's FileChooser (GNOME's, KDE's, wlroots'
//! own dialogs; sandboxed or not): OpenFile or SaveFile on the portal, then the Request object's
//! Response signal with the chosen URIs — a call that returns when the user is done, so the host
//! makes it on a thread of its own.
//!
//! The Request's path is known before the call (the handle token and the bus name), so the
//! answer is listened for before it is asked: a portal that answers at once is not missed.

use std::collections::HashMap;

use atrament_ui::platform::{FilePickKind, FilePickRequest};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const FILE_CHOOSER: &str = "org.freedesktop.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.portal.Request";

fn bus(address: &str) -> Option<Connection> {
    if address.is_empty() {
        Connection::session().ok()
    } else {
        zbus::blocking::connection::Builder::address(address)
            .ok()?
            .build()
            .ok()
    }
}

/// Whether a portal answers on the session bus (`address` for tests; empty: the session's):
/// running, or one the bus starts when asked.
pub fn portal_available(address: &str) -> bool {
    let Some(bus) = bus(address) else {
        return false;
    };
    let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&bus) else {
        return false;
    };
    let Ok(name) = zbus::names::BusName::try_from(PORTAL) else {
        return false;
    };
    dbus.name_has_owner(name).unwrap_or(false)
        || dbus
            .list_activatable_names()
            .is_ok_and(|names| names.iter().any(|n| n.as_str() == PORTAL))
}

/// The Request object's path for `token` on the connection named `unique` (":1.42" → "1_42").
pub fn request_path(unique: &str, token: &str) -> String {
    let sender: String = unique
        .trim_start_matches(':')
        .chars()
        .map(|c| if c == '.' { '_' } else { c })
        .collect();
    format!("{PATH}/request/{sender}/{token}")
}

/// A `file://` URI's path, percent-decoded (UTF-8); any other URI as it is (a portal's document
/// store gives file:// URIs; a remote location may not).
pub fn path_from_uri(uri: &str) -> String {
    let Some(rest) = uri.strip_prefix("file://") else {
        return uri.to_string();
    };
    // (file://host/path: the host is this machine's or empty.)
    let path = match rest.find('/') {
        Some(i) => &rest[i..],
        None => return uri.to_string(),
    };
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| uri.to_string())
}

/// The portal's options for a request: its handle token, several files, a folder, the MIME
/// types as one filter, a file's name to save as.
pub fn portal_options(request: &FilePickRequest, token: &str) -> HashMap<&'static str, OwnedValue> {
    let mut o: HashMap<&'static str, OwnedValue> = HashMap::new();
    let v = |x: Value<'_>| OwnedValue::try_from(x).expect("a plain value");
    o.insert("handle_token", v(Value::from(token)));
    o.insert("modal", v(Value::Bool(true)));
    match request.kind {
        FilePickKind::OpenFiles => {
            o.insert("multiple", v(Value::Bool(true)));
        }
        FilePickKind::OpenFolder => {
            o.insert("directory", v(Value::Bool(true)));
        }
        FilePickKind::SaveFile if !request.suggested_name.is_empty() => {
            o.insert(
                "current_name",
                v(Value::from(request.suggested_name.as_str())),
            );
        }
        _ => {}
    }
    if !request.mime_types.is_empty() && request.kind != FilePickKind::OpenFolder {
        // a(sa(us)): one filter, named by its types, each a MIME type (1).
        let patterns: Vec<(u32, String)> =
            request.mime_types.iter().map(|m| (1, m.clone())).collect();
        let filters = vec![(request.mime_types.join(", "), patterns)];
        o.insert("filters", v(Value::from(filters)));
    }
    o
}

/// The user's choice through the portal (`parent`: "x11:<hex id>" or empty): the chosen files'
/// paths (URIs where they are no local files); empty when cancelled; none when the portal could
/// not be asked. Blocks until the dialog is closed.
pub fn pick_files_portal(
    address: &str,
    parent: &str,
    request: &FilePickRequest,
    token: &str,
) -> Option<Vec<String>> {
    let bus = bus(address)?;
    let unique = bus.unique_name()?.to_string();
    let listen = |path: &str| -> Option<zbus::blocking::proxy::SignalIterator<'static>> {
        let proxy = zbus::blocking::Proxy::new_owned(
            bus.clone(),
            PORTAL.to_string(),
            path.to_string(),
            REQUEST.to_string(),
        )
        .ok()?;
        proxy.receive_signal("Response").ok()
    };
    let predicted = request_path(&unique, token);
    let mut responses = listen(&predicted)?;
    let method = if request.kind == FilePickKind::SaveFile {
        "SaveFile"
    } else {
        "OpenFile"
    };
    let reply = bus
        .call_method(
            Some(PORTAL),
            PATH,
            Some(FILE_CHOOSER),
            method,
            &(
                parent,
                request.title.as_str(),
                portal_options(request, token),
            ),
        )
        .ok()?;
    let handle: OwnedObjectPath = reply.body().deserialize().ok()?;
    if handle.as_str() != predicted {
        // (An old portal's own path.)
        responses = listen(handle.as_str())?;
    }
    let signal = responses.next()?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = signal.body().deserialize().ok()?;
    if code != 0 {
        return Some(Vec::new());
    }
    let uris: Vec<String> = results
        .get("uris")
        .and_then(|v| Vec::<String>::try_from(v.try_clone().ok()?).ok())
        .unwrap_or_default();
    Some(uris.iter().map(|u| path_from_uri(u)).collect())
}
