//! The single instance's key (`SingleInstance::keyFor`): where the socket of one Brulion per user
//! session is, as a function of its app data folder.

use sha1::{Digest, Sha1};

/// The server name for an app data folder: `brulion-` and the first 16 hexadecimal digits of the
/// SHA-1 of the folder's cleaned path (instances with other data folders — tests, a portable
/// copy — do not see each other), in the user's private runtime folder `runtime` (the socket
/// goes only there: without one — `runtime` empty — the key is the bare name, which `listen()`
/// refuses, because in the shared temp folder another user could create the name first).
/// Windows' key is a named pipe whose name holds the user's temp folder (`runtime` is that).
pub fn key_for(app_data_dir: &str, runtime: &str) -> String {
    let hash = Sha1::digest(brulion_qt::clean_path(app_data_dir).as_bytes());
    let hex: String = hash.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let name = format!("brulion-{hex}");
    if runtime.is_empty() {
        return name;
    }
    let folder = brulion_qt::clean_path(runtime);
    if folder.ends_with('/') {
        format!("{folder}{name}")
    } else {
        format!("{folder}/{name}")
    }
}

/// The user's runtime folder (`$XDG_RUNTIME_DIR`) from the process's environment; "" without one.
pub fn runtime_folder() -> String {
    std::env::var("XDG_RUNTIME_DIR").unwrap_or_default()
}
