//! Embedded audio and video on Linux: what GStreamer needs to play a notebook's files
//! (docs/TAURI.md "Embedded audio and video on Linux").
//!
//! WebKitGTK plays `<audio>` and `<video>` through GStreamer, and a note's recording is an
//! `asset://localhost/<file>` address. WebKit hands GStreamer only the URI schemes on its own
//! list (`http`, `https`, `blob`, …) plus the ones named in `WEBKIT_GST_ALLOWED_URI_PROTOCOLS`,
//! and GStreamer then needs a source element for the scheme: Tauri's `libgsttauriasset.so`, which
//! reads the file itself. The bundler of the Tauri CLI puts that plugin into the `.deb` and the
//! `.rpm` (`<prefix>/lib/Brulion/gstreamer-1.0`), nixpkgs' `cargo-tauri.hook` puts it on the
//! wrapper's plugin path — but only Tauri 2.13's runtime tells WebKit and GStreamer about it.
//! Until this workspace's `tauri` is that version, this module does the same before the runtime
//! starts; both doing it is harmless (each adds what is missing).
//!
//! Both are environment variables, read by the page's process when it first plays something, so
//! they are set before the WebView (and every thread) exists.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The asset protocol's scheme (`asset://localhost/…`), as WebKit and GStreamer name it.
const ASSET_SCHEME: &str = "asset";
/// Where the bundler installs the plugin: `<prefix>/lib/<product name>/gstreamer-1.0`
/// (`productName` of tauri.conf.json; the bundler falls back to the binary's name).
const PRODUCT_NAME: &str = "Brulion";
const PLUGIN_FOLDER: &str = "gstreamer-1.0";

const ALLOWED_PROTOCOLS_VAR: &str = "WEBKIT_GST_ALLOWED_URI_PROTOCOLS";
const PLUGIN_PATH_VAR: &str = "GST_PLUGIN_PATH";

/// `WEBKIT_GST_ALLOWED_URI_PROTOCOLS` with `asset` in it: `None` when it is listed already.
/// WebKit reads a comma-separated list (nixpkgs' wrapper writes a colon between entries, so a
/// name between colons counts as listed too).
fn with_asset_protocol(current: Option<&str>) -> Option<String> {
    let current = current.unwrap_or_default();
    let listed = current
        .split([',', ':'])
        .any(|protocol| protocol.trim().eq_ignore_ascii_case(ASSET_SCHEME));
    if listed {
        None
    } else if current.trim().is_empty() {
        Some(ASSET_SCHEME.to_owned())
    } else {
        Some(format!("{current},{ASSET_SCHEME}"))
    }
}

/// The folder a package installed the asset plugin into, next to the binary `exe`
/// (`<prefix>/bin/brulion` → `<prefix>/lib/Brulion/gstreamer-1.0`), when it is there.
fn packaged_plugin_dir(exe: &Path) -> Option<PathBuf> {
    let lib = exe.parent()?.parent()?.join("lib");
    let binary_name = exe
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    [Some(PRODUCT_NAME.to_owned()), binary_name]
        .into_iter()
        .flatten()
        .map(|name| lib.join(name).join(PLUGIN_FOLDER))
        .find(|dir| dir.is_dir())
}

/// `GST_PLUGIN_PATH` with `dir` first, keeping what the user or a launcher listed: `None` when
/// `dir` is listed already (or the list cannot be written as one value).
fn with_plugin_dir(current: Option<&OsStr>, dir: &Path) -> Option<OsString> {
    let mut path: Vec<PathBuf> = current
        .map(|value| std::env::split_paths(value).collect())
        .unwrap_or_default();
    if path.iter().any(|listed| listed == dir) {
        return None;
    }
    path.insert(0, dir.to_path_buf());
    std::env::join_paths(path).ok()
}

/// Whether a package manager put this binary where it is. Only then is `../lib` next to it the
/// package's own: a binary run from `/tmp/x/bin` would load plugins — code — from `/tmp/x/lib`,
/// which any local user may have made.
fn is_packaged() -> bool {
    use tauri::utils::config::BundleType;
    matches!(
        tauri::utils::platform::bundle_type(),
        Some(BundleType::Deb | BundleType::Rpm)
    )
}

/// Lets a note's audio and video play: allows `asset://` for GStreamer in WebKit, and points
/// GStreamer at the asset plugin a `.deb` or `.rpm` installed. (An AppImage and a Nix package
/// list their plugin folders themselves; a development build takes the plugin from the
/// environment: docs/TAURI.md.)
///
/// Call it first thing in the process, before the WebView and any thread exist.
#[allow(unsafe_code)]
pub fn prepare_environment() {
    if is_packaged()
        && let Some(dir) = std::env::current_exe()
            .ok()
            .as_deref()
            .and_then(packaged_plugin_dir)
        && let Some(path) = with_plugin_dir(std::env::var_os(PLUGIN_PATH_VAR).as_deref(), &dir)
    {
        // SAFETY: the first statement of `run()`: no other thread reads or writes the
        // environment yet (the same holds for `main`'s own LC_NUMERIC pinning before it).
        unsafe { std::env::set_var(PLUGIN_PATH_VAR, path) };
    }
    let allowed = std::env::var(ALLOWED_PROTOCOLS_VAR).ok();
    if let Some(allowed) = with_asset_protocol(allowed.as_deref()) {
        // SAFETY: as above.
        unsafe { std::env::set_var(ALLOWED_PROTOCOLS_VAR, allowed) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_is_added_to_the_allowed_protocols_once() {
        assert_eq!(with_asset_protocol(None).as_deref(), Some("asset"));
        assert_eq!(with_asset_protocol(Some("")).as_deref(), Some("asset"));
        assert_eq!(with_asset_protocol(Some("  ")).as_deref(), Some("asset"));
        assert_eq!(
            with_asset_protocol(Some("rtsp,dvb")).as_deref(),
            Some("rtsp,dvb,asset")
        );
        // Listed already: by the user, by Tauri's own runtime, or by nixpkgs' wrapper, which
        // joins with a colon.
        assert_eq!(with_asset_protocol(Some("asset")), None);
        assert_eq!(with_asset_protocol(Some("rtsp, Asset ")), None);
        assert_eq!(with_asset_protocol(Some("asset:rtsp")), None);
        // A longer name that only contains it is another protocol.
        assert_eq!(
            with_asset_protocol(Some("assets")).as_deref(),
            Some("assets,asset")
        );
    }

    #[test]
    fn the_packaged_plugin_folder_is_found_next_to_the_binary() {
        let root = tempfile::tempdir().expect("temp dir");
        let prefix = root.path().join("usr");
        let exe = prefix.join("bin").join("brulion");
        std::fs::create_dir_all(exe.parent().expect("bin")).expect("bin dir");
        // Nothing installed: no folder.
        assert_eq!(packaged_plugin_dir(&exe), None);
        // A file of that name is not a plugin folder.
        std::fs::create_dir_all(prefix.join("lib").join("brulion")).expect("lib dir");
        std::fs::write(prefix.join("lib").join("brulion").join(PLUGIN_FOLDER), b"").expect("file");
        assert_eq!(packaged_plugin_dir(&exe), None);
        // The folder named after the binary (a bundle without `productName`).
        std::fs::remove_file(prefix.join("lib").join("brulion").join(PLUGIN_FOLDER)).expect("rm");
        let by_binary = prefix.join("lib").join("brulion").join(PLUGIN_FOLDER);
        std::fs::create_dir_all(&by_binary).expect("plugin dir");
        assert_eq!(packaged_plugin_dir(&exe), Some(by_binary));
        // The product's folder wins — with a name beyond ASCII beside it untouched.
        let by_product = prefix.join("lib").join(PRODUCT_NAME).join(PLUGIN_FOLDER);
        std::fs::create_dir_all(&by_product).expect("plugin dir");
        std::fs::create_dir_all(prefix.join("lib").join("Żółw").join(PLUGIN_FOLDER))
            .expect("other");
        assert_eq!(packaged_plugin_dir(&exe), Some(by_product));
        // A binary with no folder above it has no package around it.
        assert_eq!(packaged_plugin_dir(Path::new("brulion")), None);
    }

    #[test]
    fn the_plugin_folder_goes_first_and_is_listed_once() {
        let dir = Path::new("/usr/lib/Brulion/gstreamer-1.0");
        assert_eq!(
            with_plugin_dir(None, dir),
            Some(OsString::from("/usr/lib/Brulion/gstreamer-1.0"))
        );
        assert_eq!(
            with_plugin_dir(Some(OsStr::new("/opt/gst:/home/ąę/wtyczki")), dir),
            Some(OsString::from(
                "/usr/lib/Brulion/gstreamer-1.0:/opt/gst:/home/ąę/wtyczki"
            ))
        );
        assert_eq!(
            with_plugin_dir(
                Some(OsStr::new("/opt/gst:/usr/lib/Brulion/gstreamer-1.0")),
                dir
            ),
            None
        );
    }

    #[test]
    fn the_product_name_is_the_bundles() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        assert_eq!(config["productName"].as_str(), Some(PRODUCT_NAME));
    }
}
