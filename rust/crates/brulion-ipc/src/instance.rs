//! The single instance's key (`SingleInstance::keyFor`): where the socket of one Brulion per user
//! session is, as a function of its app data folder.

use sha1::{Digest, Sha1};

use crate::Platform;
use crate::client::INSTANCE_VARIABLE;
use crate::profile::app_data_dir;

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

/// The user's private runtime folder for `platform` from `get`:
/// - Linux / Windows / Android: `$XDG_RUNTIME_DIR` (`""` when unset — never `/tmp`).
/// - macOS: `$XDG_RUNTIME_DIR`, else `$TMPDIR` (macOS gives every user a private `0700` folder
///   under `/var/folders/…`, which [`crate::protocol::folder_problem`] still verifies).
pub fn runtime_folder_for(platform: Platform, get: impl Fn(&str) -> Option<String>) -> String {
    let var = |name: &str| get(name).filter(|v| !v.is_empty());
    match platform {
        Platform::MacOs => var("XDG_RUNTIME_DIR")
            .or_else(|| var("TMPDIR"))
            .unwrap_or_default(),
        Platform::Linux | Platform::Windows | Platform::Android => {
            var("XDG_RUNTIME_DIR").unwrap_or_default()
        }
    }
}

/// The user's runtime folder from the process's environment; "" without one.
pub fn runtime_folder() -> String {
    runtime_folder_for(Platform::current(), |name| std::env::var(name).ok())
}

/// Computes the single-instance key shared by the desktop app and `brulion-cli`:
/// honors `BRULION_APP_INSTANCE` when non-empty, otherwise hashes [`app_data_dir`] inside
/// [`runtime_folder_for`].
pub fn single_instance_key(
    platform: Platform,
    get: impl Fn(&str) -> Option<String>,
    environment_profile: &str,
) -> String {
    if let Some(named) = get(INSTANCE_VARIABLE) {
        let trimmed = named.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    let data = app_data_dir(platform, &get, environment_profile);
    let runtime = runtime_folder_for(platform, &get);
    key_for(&data, &runtime)
}
