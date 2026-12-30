//! Vault-jailed desktop OS integration actions: reveal notes and folders in the host file
//! manager and open regular vault files in the operating system's default application.
//!
//! Security boundary: every entrypoint checks `AppBackend::is_locked()` first, accepts only a
//! vault-relative UTF-8 `/`-separated path (`rel_path`, empty only when `allow_root == true`),
//! rejects NUL bytes, backslashes, absolute paths, raw or percent-decoded `..` traversal,
//! hidden internal paths (`.brulion/`, `.git/`, `.trash/`, dotfiles/dotdirs), and canonical
//! symlink escapes outside the active notebook root before invoking any OS launcher.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use brulion_publish::selection::is_hidden_path;
use tauri::{AppHandle, Manager, Runtime};

use crate::backend::AppBackend;
use crate::paths::{
    io_err, normalize_root_str, rel_from_abs, resolve, resolve_entry, validate_root,
};

/// A validated path strictly contained within the active notebook root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedVaultEntry {
    #[cfg_attr(
        all(any(target_os = "android", target_os = "ios"), not(test)),
        allow(dead_code)
    )]
    pub canonical_path: PathBuf,
    pub rel: String,
    pub is_dir: bool,
    pub is_file: bool,
}

/// The operating system whose "open in default app" launcher is planned.
#[cfg(any(not(any(target_os = "android", target_os = "ios")), test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostOs {
    Windows,
    MacOs,
    OtherUnix,
}

#[cfg(any(not(any(target_os = "android", target_os = "ios")), test))]
impl HostOs {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(crate) fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::OtherUnix
        }
    }
}

/// How opening a regular vault file in the OS default app launches without invoking a shell.
/// Matches the safe `system_open_plan` pattern in `src-tauri/src/code_tools.rs`.
#[cfg(any(not(any(target_os = "android", target_os = "ios")), test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SystemOpenPlan {
    /// Spawn `program` with `args` directly (zero shell interpolation).
    Spawn {
        program: &'static str,
        args: Vec<String>,
    },
    /// Hand the path to the OS shell API (`ShellExecuteExW` on Windows via
    /// `tauri_plugin_opener::open_path`), never through `cmd.exe`.
    ShellExecute { path: String },
}

#[cfg(any(not(any(target_os = "android", target_os = "ios")), test))]
pub(crate) fn system_open_plan(os: HostOs, target: &str) -> SystemOpenPlan {
    match os {
        HostOs::Windows => SystemOpenPlan::ShellExecute {
            path: target.to_owned(),
        },
        HostOs::MacOs => SystemOpenPlan::Spawn {
            program: "open",
            args: vec![target.to_owned()],
        },
        HostOs::OtherUnix => SystemOpenPlan::Spawn {
            program: "xdg-open",
            args: vec![target.to_owned()],
        },
    }
}

fn percent_decode_path(raw: &str) -> Option<String> {
    if !raw.contains('%') {
        return None;
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let decoded = String::from_utf8(out).ok()?;
    (decoded != raw).then_some(decoded)
}

fn reject_unsafe_rel_syntax(
    candidate: &str,
    display_raw: &str,
    check_hidden: bool,
) -> Result<(), String> {
    if candidate.contains('\0') {
        return Err("EINVAL: path must not contain NUL bytes".to_owned());
    }
    // Reject backslashes explicitly: on Linux `normalize_rel` treats `\` as a normal filename
    // character, which would otherwise let `..\secret` slip past lexical traversal checks.
    if candidate.contains('\\') {
        return Err(format!(
            "EINVAL: backslashes are not allowed in vault-relative paths: {display_raw}"
        ));
    }
    if Path::new(candidate).is_absolute() || candidate.starts_with('/') {
        return Err(format!(
            "EINVAL: absolute paths are not allowed (expected vault-relative path): {display_raw}"
        ));
    }
    if candidate.split('/').any(|seg| seg == "..") {
        return Err(format!(
            "EINVAL: path traversal is not allowed: {display_raw}"
        ));
    }
    if check_hidden && !candidate.is_empty() && is_hidden_path(candidate) {
        return Err(format!(
            "EINVAL: hidden notebook paths cannot be accessed: {display_raw}"
        ));
    }
    Ok(())
}

/// Validates and canonically resolves `rel_path` inside `vault_root`.
///
/// Allows `""` (the notebook root itself) only when `allow_root` is `true`.
pub(crate) fn resolve_vault_entry_jailed(
    vault_root: &str,
    rel_path: &str,
    allow_root: bool,
) -> Result<ResolvedVaultEntry, String> {
    let raw = rel_path.trim();
    reject_unsafe_rel_syntax(raw, raw, false)?;
    if let Some(decoded) = percent_decode_path(raw) {
        reject_unsafe_rel_syntax(decoded.trim(), raw, true)?;
    }

    let root_path = validate_root(vault_root)?;
    let root_norm = normalize_root_str(&root_path.to_string_lossy());
    let canonical_root = fs::canonicalize(&root_path).map_err(|e| io_err(&e, vault_root))?;

    let resolved = if raw.is_empty() {
        if !allow_root {
            return Err("EINVAL: path must not be empty".to_owned());
        }
        resolve(&root_norm, "")?
    } else if allow_root {
        resolve(&root_norm, raw)?
    } else {
        resolve_entry(&root_norm, raw)?
    };

    if !resolved.rel.is_empty() && is_hidden_path(&resolved.rel) {
        return Err(format!(
            "EINVAL: hidden notebook paths cannot be accessed: {}",
            resolved.rel
        ));
    }

    let canonical_target =
        fs::canonicalize(&resolved.abs).map_err(|e| io_err(&e, &resolved.rel))?;
    if !canonical_target.starts_with(&canonical_root) {
        return Err(format!(
            "EINVAL: path escapes active vault root: {}",
            resolved.rel
        ));
    }
    if let Some(canonical_rel) = rel_from_abs(&canonical_root, &canonical_target)
        && is_hidden_path(&canonical_rel)
    {
        return Err(format!(
            "EINVAL: hidden notebook paths cannot be accessed: {}",
            resolved.rel
        ));
    }

    let meta = fs::metadata(&canonical_target).map_err(|e| io_err(&e, &resolved.rel))?;
    Ok(ResolvedVaultEntry {
        canonical_path: canonical_target,
        rel: resolved.rel,
        is_dir: meta.is_dir(),
        is_file: meta.is_file(),
    })
}

/// Checks App Lock first and returns the active vault root when unlocked.
pub(crate) fn active_vault_root_unlocked<R: Runtime>(app: &AppHandle<R>) -> Result<String, String> {
    let state = app
        .try_state::<Mutex<AppBackend>>()
        .ok_or_else(|| "Backend state is not initialized".to_owned())?;
    let backend = state.lock().unwrap_or_else(|e| e.into_inner());
    if backend.is_locked() {
        return Err("EACCES: app is locked".to_owned());
    }
    backend
        .active_vault_path()
        .map(str::to_owned)
        .ok_or_else(|| "No active notebook is open".to_owned())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn reveal_entry_desktop<R: Runtime>(
    app: &AppHandle<R>,
    entry: &ResolvedVaultEntry,
) -> Result<bool, String> {
    use tauri_plugin_opener::OpenerExt;

    if entry.is_file {
        app.opener()
            .reveal_item_in_dir(&entry.canonical_path)
            .map_err(|e| format!("Could not reveal item in file manager: {e}"))?;
    } else {
        let target_str = entry.canonical_path.to_string_lossy();
        app.opener()
            .open_path(target_str.as_ref(), None::<&str>)
            .map_err(|e| format!("Could not open folder in file manager: {e}"))?;
    }
    Ok(true)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn open_file_desktop(canonical_path: &Path) -> Result<bool, String> {
    use std::process::{Command, Stdio};

    let target_str = canonical_path.to_string_lossy();
    if target_str.starts_with('-') {
        return Err("EINVAL: unsafe target path starting with '-'".to_owned());
    }
    match system_open_plan(HostOs::current(), target_str.as_ref()) {
        SystemOpenPlan::Spawn { program, args } => {
            Command::new(program)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("Could not open file in default application: {e}"))?;
        }
        SystemOpenPlan::ShellExecute { path } => {
            tauri_plugin_opener::open_path(&path, None::<&str>)
                .map_err(|e| format!("Could not open file in default application: {e}"))?;
        }
    }
    Ok(true)
}

/// Opens the active notebook root folder in the OS file manager (used by the desktop tray).
/// Re-checks `backend.is_locked()` before touching the filesystem.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) fn open_active_vault_root<R: Runtime>(app: &AppHandle<R>) -> Result<bool, String> {
    let vault_root = active_vault_root_unlocked(app)?;
    let entry = resolve_vault_entry_jailed(&vault_root, "", true)?;
    if !entry.is_dir {
        return Err("EINVAL: active notebook root is not a directory".to_owned());
    }
    reveal_entry_desktop(app, &entry)
}

/// Reveals a notebook note, folder, or root (`""`) in the desktop OS file manager.
/// Refuses when App Lock is engaged or when called on mobile.
#[tauri::command]
pub async fn vault_reveal_path<R: Runtime>(
    app: AppHandle<R>,
    rel_path: String,
) -> Result<bool, String> {
    crate::startup::wait_ready(&app).await?;
    let vault_root = active_vault_root_unlocked(&app)?;

    let resolved = tauri::async_runtime::spawn_blocking(move || {
        resolve_vault_entry_jailed(&vault_root, &rel_path, true)
    })
    .await
    .map_err(|e| format!("EIO: path lookup task failed: {e}"))??;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        reveal_entry_desktop(&app, &resolved)
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = resolved;
        Err(
            "unsupported: revealing paths in the file manager is not supported on mobile"
                .to_owned(),
        )
    }
}

/// Opens a regular notebook file in the desktop OS default application (zero shell).
/// Refuses directories, hidden/traversal paths, App Lock, and mobile platforms.
#[tauri::command]
pub async fn vault_open_external_file<R: Runtime>(
    app: AppHandle<R>,
    rel_path: String,
) -> Result<bool, String> {
    crate::startup::wait_ready(&app).await?;
    let vault_root = active_vault_root_unlocked(&app)?;

    let resolved = tauri::async_runtime::spawn_blocking(move || {
        let entry = resolve_vault_entry_jailed(&vault_root, &rel_path, false)?;
        if entry.is_dir {
            return Err(format!(
                "EISDIR: expected a regular file inside vault: {}",
                entry.rel
            ));
        }
        if !entry.is_file {
            return Err(format!(
                "EINVAL: expected a regular file inside vault: {}",
                entry.rel
            ));
        }
        Ok(entry)
    })
    .await
    .map_err(|e| format!("EIO: path lookup task failed: {e}"))??;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        open_file_desktop(&resolved.canonical_path)
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = resolved;
        Err("unsupported: opening files in an external app is not supported on mobile".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn resolves_polish_note_folder_and_root_when_allowed() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path();
        let folder = root.join("Projekty");
        fs::create_dir_all(&folder).expect("mkdir Projekty");
        let note = folder.join("Żółw.md");
        fs::write(&note, "# Żółw\n").expect("write note");

        let root_str = root.to_string_lossy();

        let root_entry = resolve_vault_entry_jailed(&root_str, "", true).expect("root allowed");
        assert!(root_entry.is_dir);
        assert_eq!(root_entry.rel, "");
        assert_eq!(
            root_entry.canonical_path,
            fs::canonicalize(root).expect("canonical root")
        );

        let root_err = resolve_vault_entry_jailed(&root_str, "", false).unwrap_err();
        assert!(root_err.starts_with("EINVAL:"), "got: {root_err}");

        let note_entry =
            resolve_vault_entry_jailed(&root_str, "Projekty/Żółw.md", false).expect("polish note");
        assert!(note_entry.is_file);
        assert!(!note_entry.is_dir);
        assert_eq!(note_entry.rel, "Projekty/Żółw.md");
        assert_eq!(
            note_entry.canonical_path,
            fs::canonicalize(&note).expect("canonical note")
        );

        let folder_entry =
            resolve_vault_entry_jailed(&root_str, "Projekty", false).expect("folder");
        assert!(folder_entry.is_dir);
        assert!(!folder_entry.is_file);
        assert_eq!(folder_entry.rel, "Projekty");
    }

    #[test]
    fn rejects_traversal_backslash_percent_hidden_and_symlink_escapes() {
        let dir = tempdir().expect("tempdir");
        let vault = dir.path().join("vault");
        let outside = dir.path().join("outside");
        fs::create_dir_all(vault.join("Projekty")).expect("mkdir Projekty");
        fs::create_dir_all(vault.join(".brulion")).expect("mkdir .brulion");
        fs::create_dir_all(vault.join(".git")).expect("mkdir .git");
        fs::create_dir_all(vault.join(".trash")).expect("mkdir .trash");
        fs::create_dir_all(&outside).expect("mkdir outside");

        fs::write(vault.join(".brulion/config.json"), "{}").expect("write config");
        fs::write(vault.join(".git/config"), "").expect("write git config");
        fs::write(vault.join(".trash/old.md"), "old").expect("write trash");
        fs::write(vault.join(".secret"), "s").expect("write dotfile");
        let outside_file = outside.join("secret.md");
        fs::write(&outside_file, "secret").expect("write outside");

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside_file, vault.join("Projekty/escape.md"))
                .expect("symlink outside");
            std::os::unix::fs::symlink(
                vault.join(".brulion/config.json"),
                vault.join("Projekty/hidden_link.md"),
            )
            .expect("symlink hidden");
        }

        let root_str = vault.to_string_lossy();
        let bad_paths = [
            "../outside/secret.md",
            "Projekty/../../outside/secret.md",
            "..\\outside\\secret.md",
            "Projekty\\..\\..\\outside\\secret.md",
            "%2e%2e/outside/secret.md",
            "%2E%2E%2Foutside%2Fsecret.md",
            "Projekty/%2e%2e/%2e%2e/outside/secret.md",
            "Projekty/%5c..%5coutside",
            "/etc/passwd",
            "\\etc\\passwd",
            "Projekty/a\0b.md",
            "Projekty/a%00b.md",
            ".brulion/config.json",
            ".brulion",
            ".git/config",
            ".trash/old.md",
            ".secret",
            "%2ebrulion/config.json",
            "Projekty/escape.md",
            "Projekty/hidden_link.md",
        ];

        for bad in bad_paths {
            let res = resolve_vault_entry_jailed(&root_str, bad, true);
            assert!(res.is_err(), "expected rejection for `{bad}`, got {res:?}");
            let err = res.unwrap_err();
            assert!(
                err.starts_with("EINVAL:"),
                "expected EINVAL for `{bad}`, got: {err}"
            );
        }

        // Non-existent valid relative path maps to ENOENT.
        let missing =
            resolve_vault_entry_jailed(&root_str, "Projekty/Nie ma żółwia.md", false).unwrap_err();
        assert!(missing.starts_with("ENOENT:"), "got: {missing}");
    }

    #[test]
    fn system_open_plan_avoids_shell_on_every_platform() {
        assert_eq!(
            system_open_plan(HostOs::Windows, "C:\\Vault\\x&calc.md"),
            SystemOpenPlan::ShellExecute {
                path: "C:\\Vault\\x&calc.md".to_owned(),
            }
        );
        assert_eq!(
            system_open_plan(HostOs::MacOs, "/tmp/Vault/Żółw.md"),
            SystemOpenPlan::Spawn {
                program: "open",
                args: vec!["/tmp/Vault/Żółw.md".to_owned()],
            }
        );
        assert_eq!(
            system_open_plan(HostOs::OtherUnix, "/tmp/Vault/Żółw.md"),
            SystemOpenPlan::Spawn {
                program: "xdg-open",
                args: vec!["/tmp/Vault/Żółw.md".to_owned()],
            }
        );
    }

    #[test]
    fn commands_refuse_when_app_is_locked() {
        let dir = tempdir().expect("tempdir");
        let vault = dir.path().join("vault");
        fs::create_dir_all(&vault).expect("mkdir vault");
        fs::write(vault.join("Notatka.md"), "# Notatka\n").expect("write note");
        fs::create_dir_all(vault.join("Folder")).expect("mkdir Folder");

        let app = tauri::test::mock_app();
        app.manage(crate::startup::StartupGate::new());
        app.state::<crate::startup::StartupGate>().mark_ready();
        let mut backend = AppBackend::new();
        backend
            .dispatch(
                "vault.open",
                serde_json::json!({ "path": vault.to_string_lossy() }),
            )
            .expect("open vault");
        backend
            .dispatch(
                "lock.configure",
                serde_json::json!({ "newPassphrase": "test-pin-1234" }),
            )
            .expect("configure lock pin");
        backend
            .dispatch("lock.lock", serde_json::json!({}))
            .expect("lock app");
        assert!(backend.is_locked());
        app.manage(Mutex::new(backend));

        let reveal_err = tauri::async_runtime::block_on(vault_reveal_path(
            app.handle().clone(),
            "Notatka.md".into(),
        ))
        .unwrap_err();
        assert!(reveal_err.starts_with("EACCES:"), "got: {reveal_err}");

        let open_err = tauri::async_runtime::block_on(vault_open_external_file(
            app.handle().clone(),
            "Notatka.md".into(),
        ))
        .unwrap_err();
        assert!(open_err.starts_with("EACCES:"), "got: {open_err}");

        // Unlock and verify directory rejection for vault_open_external_file.
        {
            let state = app.state::<Mutex<AppBackend>>();
            let mut b = state.lock().unwrap();
            b.dispatch(
                "lock.unlock",
                serde_json::json!({ "passphrase": "test-pin-1234" }),
            )
            .expect("unlock");
            assert!(!b.is_locked());
        }
        let dir_err = tauri::async_runtime::block_on(vault_open_external_file(
            app.handle().clone(),
            "Folder".into(),
        ))
        .unwrap_err();
        assert!(dir_err.starts_with("EISDIR:"), "got: {dir_err}");
    }
}
