//! Vault path safety and shared DTOs.
//!
//! Every path-based shell command receives `root` (absolute folder of the vault) and a `VaultPath`
//! (relative, `/`-separated). [`resolve`] joins them and rejects anything that could escape the
//! root lexically: absolute paths, `..`, root/prefix components. Errors are formatted as
//! `"<CODE>: <message>: <path>"` (POSIX-style code first).

#![forbid(unsafe_code)]

use std::fs::{self, Metadata, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use brulion_app_shell::RecentVault;
use serde::{Deserialize, Serialize};

/// Directory names that are never listed or reported by the watcher.
pub const SKIPPED_DIRS: &[&str] = &[".git", "node_modules"];

/// Prefix of the temp files used for atomic writes.
pub const TEMP_PREFIX: &str = ".brulion-tmp-";

/// File name inside the platform config directory storing persisted recent/last vault state.
pub const VAULT_STATE_FILE: &str = "shell-state.json";

/// Maximum number of recent vaults persisted across restarts.
pub const MAX_RECENT_VAULTS: usize = 10;

/// Persisted Tauri shell vault history (`lastVault` + `recentVaults`), stored under the
/// desktop/mobile config directory and fed into [`brulion_app_shell::AppShell`] on startup.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedVaultState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_vault: Option<String>,
    #[serde(default)]
    pub recent_vaults: Vec<RecentVault>,
}

impl PersistedVaultState {
    /// Sanitizes loaded or updated entries: normalizes paths, drops empty entries, deduplicates
    /// keeping the first (most recent) occurrence, and caps at [`MAX_RECENT_VAULTS`].
    pub fn normalize(&mut self) {
        self.last_vault = self
            .last_vault
            .take()
            .map(|p| normalize_root_str(&p))
            .filter(|p| !p.is_empty());

        let mut deduped: Vec<RecentVault> = Vec::with_capacity(self.recent_vaults.len());
        for mut entry in self.recent_vaults.drain(..) {
            entry.path = normalize_root_str(&entry.path);
            if entry.path.is_empty() {
                continue;
            }
            if !deduped.iter().any(|existing| existing.path == entry.path) {
                deduped.push(entry);
            }
            if deduped.len() >= MAX_RECENT_VAULTS {
                break;
            }
        }
        self.recent_vaults = deduped;
    }

    /// Merges live `recent` entries ahead of persisted entries, deduplicating and capping at
    /// [`MAX_RECENT_VAULTS`].
    pub fn merge_recent(&mut self, live: &[RecentVault]) {
        let mut merged = Vec::with_capacity(live.len() + self.recent_vaults.len());
        merged.extend(live.iter().cloned());
        merged.extend(self.recent_vaults.drain(..));
        self.recent_vaults = merged;
        self.normalize();
    }
}

/// Normalizes a vault root path string to `/`-separated form without redundant separators or
/// trailing slashes.
pub fn normalize_root_str(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed.is_empty() {
        return String::new();
    }
    let has_leading_slash = trimmed.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in trimmed.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !has_leading_slash {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    if has_leading_slash {
        if parts.is_empty() {
            "/".to_owned()
        } else {
            format!("/{}", parts.join("/"))
        }
    } else {
        parts.join("/")
    }
}

/// Returns the persisted shell state file path inside `config_dir`.
pub fn vault_state_path(config_dir: &Path) -> PathBuf {
    config_dir.join(VAULT_STATE_FILE)
}

/// Loads persisted vault history from `path`, returning an empty default if missing or corrupt.
pub fn load_vault_state(path: &Path) -> PersistedVaultState {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return PersistedVaultState::default(),
        Err(e) => {
            log::warn!("cannot read vault state {}: {e}", path.display());
            return PersistedVaultState::default();
        }
    };
    match serde_json::from_str::<PersistedVaultState>(&raw) {
        Ok(mut state) => {
            state.normalize();
            state
        }
        Err(e) => {
            log::warn!("ignoring corrupt vault state {}: {e}", path.display());
            PersistedVaultState::default()
        }
    }
}

static STATE_SAVE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Atomically persists `state` to `path` via a temporary sibling file and rename.
pub fn save_vault_state(path: &Path, state: &PersistedVaultState) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| io_err(&e, &parent.to_string_lossy()))?;

    let payload = serde_json::to_string_pretty(state).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode vault state: {e}"),
            &path.to_string_lossy(),
        )
    })?;

    let pid = std::process::id();
    let mut tmp_path = None;
    let mut file = None;
    for _ in 0..32 {
        let seq = STATE_SAVE_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!("{TEMP_PREFIX}state-{pid}-{seq}.json"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(f) => {
                tmp_path = Some(candidate);
                file = Some(f);
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_err(&e, &candidate.to_string_lossy())),
        }
    }
    let (tmp_path, mut file) = match (tmp_path, file) {
        (Some(p), Some(f)) => (p, f),
        _ => {
            return Err(err(
                "EEXIST",
                "could not allocate a temporary state file",
                &path.to_string_lossy(),
            ));
        }
    };

    let write_res = file
        .write_all(payload.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &tmp_path.to_string_lossy()));
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &path.to_string_lossy()));
    }
    Ok(())
}

/// `FileStatDto` of the IPC contract.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileStatDto {
    pub path: String,
    pub kind: EntryKind,
    pub size: u64,
    /// Modification time in ms since the Unix epoch.
    pub mtime: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    File,
    Dir,
}

impl FileStatDto {
    pub fn from_metadata(path: String, meta: &Metadata) -> Self {
        let is_dir = meta.is_dir();
        FileStatDto {
            path,
            kind: if is_dir {
                EntryKind::Dir
            } else {
                EntryKind::File
            },
            size: if is_dir { 0 } else { meta.len() },
            mtime: mtime_ms(meta),
        }
    }
}

/// Modification time in whole milliseconds (0 when unavailable or before 1970).
pub fn mtime_ms(meta: &Metadata) -> f64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

/// Error string `"<CODE>: <message>: <path>"`.
pub fn err(code: &str, message: impl std::fmt::Display, path: &str) -> String {
    format!("{code}: {message}: {path}")
}

/// Maps an io error to the frontend's error format.
pub fn io_err(e: &io::Error, path: &str) -> String {
    err(io_code(e), e, path)
}

/// POSIX-style code for an io error.
pub fn io_code(e: &io::Error) -> &'static str {
    use io::ErrorKind as K;
    match e.kind() {
        K::NotFound => "ENOENT",
        K::AlreadyExists => "EEXIST",
        K::IsADirectory => "EISDIR",
        K::NotADirectory => "ENOTDIR",
        K::DirectoryNotEmpty => "ENOTEMPTY",
        K::InvalidInput | K::InvalidData | K::InvalidFilename => "EINVAL",
        K::PermissionDenied => "EACCES",
        K::StorageFull => "ENOSPC",
        K::ReadOnlyFilesystem => "EROFS",
        K::CrossesDevices => "EXDEV",
        _ => "EIO",
    }
}

/// Validates the vault root: non-empty, absolute, no `..` components.
pub fn validate_root(root: &str) -> Result<PathBuf, String> {
    if root.is_empty() {
        return Err(err("EINVAL", "vault root must not be empty", root));
    }
    if root.contains('\0') {
        return Err(err("EINVAL", "vault root contains a NUL byte", root));
    }
    let path = Path::new(root);
    if !path.is_absolute() {
        return Err(err("EINVAL", "vault root must be an absolute path", root));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(err("EINVAL", "vault root must not contain '..'", root));
    }
    Ok(path.to_path_buf())
}

/// Normalises a relative vault path into its components: `.` and empty segments are dropped;
/// absolute paths, `..`, root and prefix components are rejected.
pub fn normalize_rel(rel: &str) -> Result<Vec<&str>, String> {
    if rel.contains('\0') {
        return Err(err("EINVAL", "path contains a NUL byte", rel));
    }
    let path = Path::new(rel);
    if path.is_absolute() || path.has_root() {
        return Err(err("EINVAL", "path must be relative to the vault", rel));
    }
    let mut parts = Vec::new();
    for c in path.components() {
        match c {
            Component::Normal(s) => match s.to_str() {
                Some(s) => parts.push(s),
                None => return Err(err("EINVAL", "path is not valid UTF-8", rel)),
            },
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(err("EINVAL", "path must not contain '..'", rel));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(err("EINVAL", "path must be relative to the vault", rel));
            }
        }
    }
    Ok(parts)
}

/// A resolved vault entry: absolute path plus the normalised `VaultPath`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub abs: PathBuf,
    /// Normalised relative path (`""` for the root itself).
    pub rel: String,
}

/// Joins `root` and `rel` safely. An empty `rel` resolves to the root itself.
pub fn resolve(root: &str, rel: &str) -> Result<Resolved, String> {
    let root_path = validate_root(root)?;
    let parts = normalize_rel(rel)?;
    let mut abs = root_path;
    for p in &parts {
        abs.push(p);
    }
    Ok(Resolved {
        abs,
        rel: parts.join("/"),
    })
}

/// Like [`resolve`], but `rel` must name an entry inside the root (not the root itself).
pub fn resolve_entry(root: &str, rel: &str) -> Result<Resolved, String> {
    let r = resolve(root, rel)?;
    if r.rel.is_empty() {
        return Err(err("EINVAL", "path must not be empty", rel));
    }
    Ok(r)
}

/// `abs` relative to `root` as a `/`-separated VaultPath. `None` when outside the root,
/// equal to the root, or not valid UTF-8.
pub fn rel_from_abs(root: &Path, abs: &Path) -> Option<String> {
    let rest = abs.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for c in rest.components() {
        match c {
            Component::Normal(s) => parts.push(s.to_str()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// True for file names of temp files written by Brulion or Syncthing while saving.
pub fn is_temp_name(name: &str) -> bool {
    name.starts_with(TEMP_PREFIX)
        || (name.starts_with("~syncthing~") && name.ends_with(".tmp"))
        || (name.starts_with(".syncthing.") && name.ends_with(".tmp"))
}

/// True for VaultPaths the watcher never reports: anything inside (or being) `.git` /
/// `node_modules`, and temp files.
pub fn is_ignored_rel(rel: &str) -> bool {
    let mut segments = rel.split('/').peekable();
    while let Some(seg) = segments.next() {
        if SKIPPED_DIRS.contains(&seg) {
            return true;
        }
        if segments.peek().is_none() && is_temp_name(seg) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_normal_paths() {
        let r = resolve("/vault", "notes/a.md").unwrap();
        assert_eq!(r.abs, PathBuf::from("/vault/notes/a.md"));
        assert_eq!(r.rel, "notes/a.md");
    }

    #[test]
    fn normalises_redundant_segments() {
        let r = resolve("/vault/", "./notes//dzień ąćęłńóśźż.md").unwrap();
        assert_eq!(r.abs, PathBuf::from("/vault/notes/dzień ąćęłńóśźż.md"));
        assert_eq!(r.rel, "notes/dzień ąćęłńóśźż.md");
        assert_eq!(resolve("/vault", "a/./b/").unwrap().rel, "a/b");
    }

    #[test]
    fn empty_rel_is_the_root_but_not_an_entry() {
        let r = resolve("/vault", "").unwrap();
        assert_eq!(r.abs, PathBuf::from("/vault"));
        assert_eq!(r.rel, "");
        assert_eq!(resolve("/vault", ".").unwrap().rel, "");
        assert!(
            resolve_entry("/vault", "")
                .unwrap_err()
                .starts_with("EINVAL")
        );
        assert!(resolve_entry("/vault", "./").is_err());
        assert!(resolve_entry("/vault", "a.md").is_ok());
    }

    #[test]
    fn rejects_escapes() {
        for bad in [
            "../etc/passwd",
            "notes/../../x",
            "notes/..",
            "..",
            "/etc/passwd",
            "/",
            "a/\0b",
        ] {
            let e = resolve("/vault", bad).unwrap_err();
            assert!(e.starts_with("EINVAL: "), "{bad:?} -> {e}");
        }
    }

    #[test]
    fn rejects_bad_roots() {
        assert!(resolve("", "a.md").unwrap_err().contains("empty"));
        assert!(resolve("vault", "a.md").unwrap_err().contains("absolute"));
        assert!(resolve("./vault", "a.md").is_err());
        assert!(
            resolve("/home/../vault", "a.md")
                .unwrap_err()
                .contains("..")
        );
    }

    #[test]
    fn dot_names_that_are_not_traversal_are_fine() {
        assert_eq!(resolve("/v", "..md").unwrap().rel, "..md");
        assert_eq!(resolve("/v", ".trash/a.md").unwrap().rel, ".trash/a.md");
        assert_eq!(resolve("/v", "a..b/c").unwrap().rel, "a..b/c");
    }

    #[test]
    fn rel_from_abs_works() {
        let root = Path::new("/vault");
        assert_eq!(
            rel_from_abs(root, Path::new("/vault/a/b.md")).as_deref(),
            Some("a/b.md")
        );
        assert_eq!(rel_from_abs(root, Path::new("/vault")), None);
        assert_eq!(rel_from_abs(root, Path::new("/other/a.md")), None);
        assert_eq!(rel_from_abs(root, Path::new("/vaultx/a.md")), None);
    }

    #[test]
    fn temp_and_ignored_names() {
        assert!(is_temp_name(".brulion-tmp-0123abcd"));
        assert!(is_temp_name("~syncthing~notatka.md.tmp"));
        assert!(is_temp_name(".syncthing.notatka.md.tmp"));
        assert!(!is_temp_name("notatka.md"));
        assert!(!is_temp_name(".syncthing.md"));
        assert!(is_ignored_rel(".git"));
        assert!(is_ignored_rel(".git/HEAD"));
        assert!(is_ignored_rel("projekt/node_modules/x/index.js"));
        assert!(is_ignored_rel("notes/.brulion-tmp-1"));
        assert!(!is_ignored_rel("notes/a.md"));
        assert!(!is_ignored_rel(".gitignore"));
        assert!(!is_ignored_rel(".brulion-tmp-dir/a.md"));
    }

    #[test]
    fn io_errors_carry_posix_codes() {
        let e = io::Error::from(io::ErrorKind::NotFound);
        let s = io_err(&e, "a.md");
        assert!(s.starts_with("ENOENT: "));
        assert!(s.ends_with(": a.md"));
        assert_eq!(
            io_code(&io::Error::from(io::ErrorKind::AlreadyExists)),
            "EEXIST"
        );
        assert_eq!(io_code(&io::Error::other("x")), "EIO");
    }

    #[test]
    fn dto_serialises_like_the_contract() {
        let dto = FileStatDto {
            path: "a.md".into(),
            kind: EntryKind::File,
            size: 3,
            mtime: 1_700_000_000_123.0,
        };
        let v = serde_json::to_value(&dto).unwrap();
        assert_eq!(
            v,
            serde_json::json!({ "path": "a.md", "kind": "file", "size": 3, "mtime": 1_700_000_000_123.0 })
        );
    }

    #[test]
    fn normalize_root_str_handles_unix_and_windows_separators() {
        assert_eq!(
            normalize_root_str("/home/jan//Brulion/"),
            "/home/jan/Brulion"
        );
        assert_eq!(
            normalize_root_str("C:\\Users\\jan\\Brulion\\"),
            "C:/Users/jan/Brulion"
        );
        assert_eq!(normalize_root_str("/"), "/");
        assert_eq!(normalize_root_str("   "), "");
    }

    #[test]
    fn persisted_vault_state_roundtrips_and_recovers_from_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault_state_path(dir.path());
        assert_eq!(load_vault_state(&path), PersistedVaultState::default());

        let mut state = PersistedVaultState {
            last_vault: Some("/vault/b/".into()),
            recent_vaults: vec![
                RecentVault {
                    name: "B".into(),
                    path: "/vault/b/".into(),
                    last_opened: "2026-12-07".into(),
                    sync_label: Some("Local".into()),
                },
                RecentVault {
                    name: "A".into(),
                    path: "/vault/a".into(),
                    last_opened: "2026-12-06".into(),
                    sync_label: None,
                },
                RecentVault {
                    name: "B dup".into(),
                    path: "/vault/b".into(),
                    last_opened: "2026-12-05".into(),
                    sync_label: None,
                },
            ],
        };
        state.normalize();
        save_vault_state(&path, &state).unwrap();

        let loaded = load_vault_state(&path);
        assert_eq!(loaded.last_vault.as_deref(), Some("/vault/b"));
        assert_eq!(loaded.recent_vaults.len(), 2);
        assert_eq!(loaded.recent_vaults[0].path, "/vault/b");
        assert_eq!(loaded.recent_vaults[1].path, "/vault/a");

        // Corrupt JSON gracefully falls back to an empty state.
        fs::write(&path, "{not valid json").unwrap();
        assert_eq!(load_vault_state(&path), PersistedVaultState::default());
    }
}
