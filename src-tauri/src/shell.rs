//! Essential native shell commands and filesystem helpers shared with the watcher.

#![forbid(unsafe_code)]

use std::collections::hash_map::RandomState;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager, Runtime};

use crate::paths::{TEMP_PREFIX, err, validate_root};

/// Runs blocking filesystem work on Tauri's blocking thread pool.
pub async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| format!("EIO: background task failed: {e}"))?
}

/// Metadata of a walked (not followed) entry as vault listings report it: files and directories
/// as they are, a symlink to a file with the target's metadata. `None` for symlinks to
/// directories, broken links and special files (sockets, FIFOs, devices).
pub fn listable_metadata(entry: &walkdir::DirEntry) -> Option<fs::Metadata> {
    let ft = entry.file_type();
    if ft.is_symlink() {
        fs::metadata(entry.path()).ok().filter(|m| m.is_file())
    } else if ft.is_file() || ft.is_dir() {
        entry
            .metadata()
            .map_err(|e| log::warn!("cannot stat {}: {e}", entry.path().display()))
            .ok()
    } else {
        None
    }
}

static PROBE_SEQ: AtomicU64 = AtomicU64::new(0);

fn create_probe_temp(dir: &Path) -> io::Result<(PathBuf, File)> {
    for _ in 0..32 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(PROBE_SEQ.fetch_add(1, Ordering::Relaxed));
        if let Ok(d) = SystemTime::now().duration_since(UNIX_EPOCH) {
            h.write_u128(d.as_nanos());
        }
        let path = dir.join(format!("{TEMP_PREFIX}{:016x}", h.finish()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate a temporary file name",
    ))
}

/// True when files can be created in `dir` (created if missing; a directory created only for
/// the probe is removed again when it turns out to be unusable).
pub fn dir_is_writable(dir: &Path) -> bool {
    let existed = dir.is_dir();
    if !existed && fs::create_dir_all(dir).is_err() {
        return false;
    }
    let ok = match create_probe_temp(dir) {
        Ok((tmp, file)) => {
            drop(file);
            fs::remove_file(&tmp).is_ok()
        }
        Err(_) => false,
    };
    if !ok && !existed {
        let _ = fs::remove_dir(dir);
    }
    ok
}

/// Resolves `<app_data_dir>/files/share-in` (or `<app_data_dir>/share-in` when `app_data_dir`
/// already ends with `files`), matching Android `ShareActivity`'s `files/share-in` inbox.
pub fn share_in_dir_from_app_data(app_data_dir: &Path) -> PathBuf {
    let files_dir = if app_data_dir.file_name().and_then(|n| n.to_str()) == Some("files") {
        app_data_dir.to_path_buf()
    } else {
        app_data_dir.join("files")
    };
    files_dir.join("share-in")
}

/// Grants recursive read-only asset-protocol access strictly to `<app_data_dir>/files/share-in`
/// (never the parent `app_data_dir` or `files` directory).
pub fn allow_share_in_assets_for_dir<R: Runtime>(
    app: &AppHandle<R>,
    app_data_dir: &Path,
) -> Result<(), String> {
    let share_in = share_in_dir_from_app_data(app_data_dir);
    app.asset_protocol_scope()
        .allow_directory(&share_in, true)
        .map_err(|e| err("EINVAL", e, &share_in.to_string_lossy()))
}

/// Grants recursive read-only asset-protocol access to the app's `files/share-in` directory.
pub fn allow_share_in_assets_sync<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let Ok(data_dir) = app.path().app_data_dir() else {
        return Ok(());
    };
    allow_share_in_assets_for_dir(app, &data_dir)
}

/// Synchronous helper granting recursive read-only asset-protocol access to a validated vault root
/// and the narrow `files/share-in` intake directory.
pub fn allow_vault_assets_sync<R: Runtime>(app: &AppHandle<R>, root: &str) -> Result<(), String> {
    let path = validate_root(root)?;
    app.asset_protocol_scope()
        .allow_directory(&path, true)
        .map_err(|e| err("EINVAL", e, root))?;
    if let Err(e) = allow_share_in_assets_sync(app) {
        log::warn!("cannot allow share-in assets: {e}");
    }
    Ok(())
}

/// Lets the webview load files of the vault through the asset protocol (`convertFileSrc`),
/// e.g. images embedded in notes. Read-only, recursive, dot-folders excluded by Tauri.
#[tauri::command]
pub async fn allow_vault_assets<R: Runtime>(app: AppHandle<R>, root: String) -> Result<(), String> {
    allow_vault_assets_sync(&app, &root)
}

/// `default_vault_dir` — desktop: `~/Brulion` (falling back to `<app data>/Brulion`); Android:
/// `/storage/emulated/0/Brulion` when shared storage is writable (all-files access granted), else
/// `<app data>/Brulion` (or existing legacy `<app data>/vault` on upgrades).
#[tauri::command]
pub async fn default_vault_dir<R: Runtime>(app: AppHandle<R>) -> Result<String, String> {
    blocking(move || {
        let dir = default_vault_path(&app)?;
        dir.into_os_string()
            .into_string()
            .map_err(|p| err("EINVAL", "path is not valid UTF-8", &p.to_string_lossy()))
    })
    .await
}

fn resolve_private_app_vault(app_data: &Path) -> PathBuf {
    let legacy = app_data.join("vault");
    if legacy.join(".brulion").is_dir() || legacy.join("journals").is_dir() {
        legacy
    } else {
        app_data.join("Brulion")
    }
}

#[cfg(not(target_os = "android"))]
pub(crate) fn default_vault_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    if let Ok(home) = app.path().home_dir() {
        return Ok(home.join("Brulion"));
    }
    let data = app
        .path()
        .app_data_dir()
        .map_err(|e| err("ENOENT", format!("vault directory not found ({e})"), "~"))?;
    Ok(resolve_private_app_vault(&data))
}

#[cfg(not(target_os = "android"))]
pub(crate) fn default_vault_path_for_startup<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<PathBuf, String> {
    default_vault_path(app)
}

#[cfg(target_os = "android")]
pub(crate) fn default_vault_path_for_startup<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<PathBuf, String> {
    let shared_root = Path::new("/storage/emulated/0");
    let shared = shared_root.join("Brulion");
    if (shared.is_dir() && dir_is_writable(&shared))
        || (shared_root.is_dir() && dir_is_writable(shared_root))
    {
        return Ok(shared);
    }
    let app_data = app
        .path()
        .app_data_dir()
        .map_err(|e| err("EIO", e, "app data dir"))?;
    Ok(resolve_private_app_vault(&app_data))
}

#[cfg(target_os = "android")]
pub(crate) fn default_vault_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let shared = PathBuf::from("/storage/emulated/0/Brulion");
    if dir_is_writable(&shared) {
        return Ok(shared);
    }
    let app_data = app
        .path()
        .app_data_dir()
        .map_err(|e| err("EIO", e, "app data dir"))?;
    let private = resolve_private_app_vault(&app_data);
    fs::create_dir_all(&private)
        .map_err(|e| crate::paths::io_err(&e, &private.to_string_lossy()))?;
    Ok(private)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_files(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(TEMP_PREFIX))
            .collect()
    }

    #[test]
    fn writable_probe() {
        let dir = tempfile::tempdir().unwrap();
        let fresh = dir.path().join("Brulion");
        assert!(dir_is_writable(&fresh));
        assert!(fresh.is_dir());
        assert!(temp_files(&fresh).is_empty());
        assert!(dir_is_writable(&fresh), "existing folder");
        fs::write(dir.path().join("plik"), "").unwrap();
        assert!(!dir_is_writable(&dir.path().join("plik/x")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let ro = dir.path().join("ro");
            fs::create_dir(&ro).unwrap();
            fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).unwrap();
            // Root ignores permission bits; only assert when the probe can tell.
            if fs::write(ro.join("t"), "").is_err() {
                assert!(!dir_is_writable(&ro.join("sub")));
                assert!(!ro.join("sub").exists());
            }
            fs::set_permissions(&ro, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn private_app_vault_prefers_brulion_and_preserves_legacy_vault() {
        let dir = tempfile::tempdir().unwrap();
        let app_data = dir.path();

        // Fresh install uses `<app_data>/Brulion`
        assert_eq!(
            resolve_private_app_vault(app_data),
            app_data.join("Brulion")
        );

        // An empty stray `vault` directory does not override the Brulion default
        fs::create_dir(app_data.join("vault")).unwrap();
        assert_eq!(
            resolve_private_app_vault(app_data),
            app_data.join("Brulion")
        );

        // Legacy install with `vault/journals` stays on `vault` to preserve user data
        fs::create_dir(app_data.join("vault/journals")).unwrap();
        assert_eq!(resolve_private_app_vault(app_data), app_data.join("vault"));

        // Legacy install with `vault/.brulion` also stays on `vault`
        fs::remove_dir(app_data.join("vault/journals")).unwrap();
        fs::create_dir(app_data.join("vault/.brulion")).unwrap();
        assert_eq!(resolve_private_app_vault(app_data), app_data.join("vault"));
    }

    #[test]
    fn asset_protocol_scope_allows_share_in_and_rejects_siblings() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let vault_dir = tmp.path().join("Notatnik");
        fs::create_dir_all(&vault_dir).expect("vault dir");

        let app = tauri::test::mock_app();
        allow_vault_assets_sync(app.handle(), vault_dir.to_str().unwrap())
            .expect("allow vault assets");

        let app_data = app.path().app_data_dir().expect("app_data_dir");
        let files_dir = if app_data.file_name().and_then(|n| n.to_str()) == Some("files") {
            app_data.clone()
        } else {
            app_data.join("files")
        };
        let share_in_img = files_dir.join("share-in/1700000000-1/0/zdjęcie ż.png");
        let share_in_pdf = files_dir.join("share-in/1700000000-1/1/zażółć.pdf");
        let sibling_in_files = files_dir.join("secret.png");
        let sibling_prefix = files_dir.join("share-in-evil/payload.png");
        let sibling_in_data = app_data.join("shell-state.json");
        let sibling_vaults = app_data.join("vaults/deadbeef/applock.json");

        let scope = app.asset_protocol_scope();
        assert!(
            scope.is_allowed(&share_in_img),
            "shared image in share-in/ must be allowed: {}",
            share_in_img.display()
        );
        assert!(
            scope.is_allowed(&share_in_pdf),
            "shared PDF in share-in/ must be allowed: {}",
            share_in_pdf.display()
        );
        assert!(
            !scope.is_allowed(&sibling_in_files),
            "sibling file under files/ outside share-in/ must be rejected"
        );
        assert!(
            !scope.is_allowed(&sibling_prefix),
            "sibling share-in-evil/ directory must be rejected"
        );
        assert!(
            !scope.is_allowed(&sibling_in_data),
            "shell-state.json in app_data_dir must be rejected"
        );
        assert!(
            !scope.is_allowed(&sibling_vaults),
            "vaults/applock.json in app_data_dir must be rejected"
        );
    }

    #[test]
    fn allow_share_in_assets_for_dir_allows_existing_and_future_files_and_symlinks() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let real_data = tmp.path().join("data_real/io.github.januszbit.brulion");
        fs::create_dir_all(&real_data).expect("real_data");
        fs::write(real_data.join("shell-state.json"), b"{}").expect("shell-state");
        fs::create_dir_all(real_data.join("files/share-in-evil")).expect("evil dir");
        fs::write(real_data.join("files/share-in-evil/bad.png"), b"x").expect("bad");
        fs::write(real_data.join("files/outside.pdf"), b"pdf").expect("outside");

        #[cfg(unix)]
        let data_dir = {
            let link_parent = tmp.path().join("user0");
            fs::create_dir_all(&link_parent).expect("link_parent");
            let link = link_parent.join("io.github.januszbit.brulion");
            std::os::unix::fs::symlink(&real_data, &link).expect("symlink");
            link
        };
        #[cfg(not(unix))]
        let data_dir = real_data.clone();

        let app = tauri::test::mock_app();
        // Scoped BEFORE `files/share-in` directory exists on disk.
        allow_share_in_assets_for_dir(app.handle(), &data_dir).expect("scope share-in");

        let batch_dir = data_dir.join("files/share-in/1700000001-2/0");
        fs::create_dir_all(&batch_dir).expect("batch dir");
        let img = batch_dir.join("zdjęcie ż.png");
        fs::write(&img, b"\x89PNG\r\n").expect("img");
        let pdf = data_dir.join("files/share-in/1700000001-2/1/zażółć.pdf");
        fs::create_dir_all(pdf.parent().unwrap()).expect("pdf dir");
        fs::write(&pdf, b"%PDF-1.4").expect("pdf");

        let scope = app.asset_protocol_scope();
        assert!(
            scope.is_allowed(&img),
            "image via symlinked dataDir allowed"
        );
        assert!(
            scope.is_allowed(real_data.join("files/share-in/1700000001-2/0/zdjęcie ż.png")),
            "image via canonical dataDir allowed"
        );
        assert!(scope.is_allowed(&pdf), "PDF inside share-in allowed");
        assert!(
            !scope.is_allowed(data_dir.join("shell-state.json")),
            "shell-state.json outside share-in rejected"
        );
        assert!(
            !scope.is_allowed(data_dir.join("files/outside.pdf")),
            "files/outside.pdf outside share-in rejected"
        );
        assert!(
            !scope.is_allowed(data_dir.join("files/share-in-evil/bad.png")),
            "share-in-evil outside share-in rejected"
        );

        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("valid tauri.conf");
        let allow = conf["app"]["security"]["assetProtocol"]["scope"]["allow"]
            .as_array()
            .expect("assetProtocol.scope.allow array");
        assert!(
            allow
                .iter()
                .any(|v| v.as_str() == Some("$APPDATA/files/share-in/**")),
            "tauri.conf.json must allow $APPDATA/files/share-in/**"
        );
        assert!(
            !allow.iter().any(|v| matches!(
                v.as_str(),
                Some("$APPDATA" | "$APPDATA/**" | "$APPCONFIG/**")
            )),
            "tauri.conf.json must never expose all of $APPDATA"
        );
    }
}
