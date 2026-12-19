//! Where a notebook's publishing targets and their manifests live on this device: the notebook's
//! device state folder (the app and brulion-cli share it), never the notebook itself (a synced or
//! imported notebook cannot name a server to send notes to) — `store.h`, `store.cpp`:
//!
//! * `<state>/publish/targets.json` — `[targets with their last status]` ([`crate::target`])
//! * `<state>/publish/<target id>.json` — the target's manifest ([`crate::manifest`])
//!
//! Read from disk on every call, written through a temporary file renamed over the old one (the
//! app and the command line may both write). Secrets — the GitHub token, a WebDAV or Nextcloud
//! password, a Nextcloud link's password, the password of protected pages — are owner-only files
//! in the app's data folder ([`secret_file`]), never in these files.
//!
//! The file system is `std::fs`: the host of a platform without one (the browser) keeps the store
//! in memory (`PublishStore::new("")`).

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_qt::{dir_file_path, from_utf8};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

use crate::manifest::{PublishManifest, manifest_from_json, manifest_to_json};
use crate::target::{
    PublishStatus, PublishTarget, ensure_protect_salt, target_from_json, target_to_json,
};

/// A target id that may name a file ("t" + hex digits, as `new_target_id` makes them; letters,
/// digits, '-' and '_' from elsewhere).
fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The object a JSON file holds (an empty one for a file that is missing, damaged or no object).
fn read_json(file: &str) -> Value {
    match fs::read(file).ok().and_then(|bytes| parse(&bytes).ok()) {
        Some(value) if value.is_object() => value,
        _ => Value::Object(Object::new()),
    }
}

/// `data` written to `file` through a temporary file in the same folder (`QSaveFile`).
pub(crate) fn write_atomic(file: &str, data: &[u8], restricted: bool) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    let temp = format!("{file}.{}.{seq}.tmp", std::process::id());
    let written = (|| -> std::io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if restricted {
            use std::os::unix::fs::OpenOptionsExt;
            // Restricted before the secret is written; the rename keeps the permissions.
            options.mode(0o600);
        }
        let mut out = options.open(&temp)?;
        out.write_all(data)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&temp, file)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    let _ = restricted;
    written
}

fn write_json(file: &str, value: Object) -> bool {
    if let Some(dir) = Path::new(file).parent()
        && fs::create_dir_all(dir).is_err()
    {
        return false;
    }
    let text = to_json(&Value::Object(value), JsonFormat::Indented);
    write_atomic(file, text.as_bytes(), false).is_ok()
}

/// Targets and manifests of a notebook on this device.
#[derive(Debug, Default)]
pub struct PublishStore {
    folder: String,
    // In memory (no state folder).
    memory_targets: Vec<PublishTarget>,
    memory_manifests: BTreeMap<String, PublishManifest>,
}

impl PublishStore {
    /// `state_dir`: the notebook's device state folder ("" = in memory only).
    pub fn new(state_dir: &str) -> Self {
        PublishStore {
            folder: if state_dir.is_empty() {
                String::new()
            } else {
                dir_file_path(state_dir, "publish")
            },
            ..PublishStore::default()
        }
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    fn targets_file(&self) -> String {
        format!("{}/targets.json", self.folder)
    }

    fn manifest_file(&self, id: &str) -> String {
        format!("{}/{id}.json", self.folder)
    }

    /// The targets, in the order they were added.
    pub fn targets(&self) -> Vec<PublishTarget> {
        if self.folder.is_empty() {
            return self.memory_targets.clone();
        }
        let mut out: Vec<PublishTarget> = Vec::new();
        let document = read_json(&self.targets_file());
        if let Some(list) = document.get("targets").as_array() {
            for v in list {
                let t = target_from_json(v);
                if is_safe_id(&t.id) && out.iter().all(|o| o.id != t.id) {
                    out.push(t);
                }
            }
        }
        out
    }

    pub fn target(&self, id: &str) -> Option<PublishTarget> {
        self.targets().into_iter().find(|t| t.id == id)
    }

    fn write_targets(&mut self, list: &[PublishTarget]) -> bool {
        if self.folder.is_empty() {
            self.memory_targets = list.to_vec();
            return true;
        }
        let array: Vec<Value> = list
            .iter()
            .map(|t| Value::Object(target_to_json(t)))
            .collect();
        let mut o = Object::new();
        o.insert("version", 1);
        o.insert("targets", array);
        write_json(&self.targets_file(), o)
    }

    /// Add `target`, or replace the one with its id (a protected one gets its salt:
    /// [`ensure_protect_salt`]). False when it cannot be written.
    pub fn save_target(&mut self, saved: &PublishTarget) -> bool {
        if !is_safe_id(&saved.id) {
            return false;
        }
        let mut target = saved.clone();
        ensure_protect_salt(&mut target); // a protected target always has its salt in the store
        let mut list = self.targets();
        match list.iter_mut().find(|t| t.id == target.id) {
            Some(slot) => *slot = target,
            None => list.push(target),
        }
        self.write_targets(&list)
    }

    /// Remove a target and its manifest.
    pub fn remove_target(&mut self, id: &str) -> bool {
        let mut list = self.targets();
        let before = list.len();
        list.retain(|t| t.id != id);
        if list.len() == before {
            return false;
        }
        if self.folder.is_empty() {
            self.memory_manifests.remove(id);
        } else if is_safe_id(id) {
            let _ = fs::remove_file(self.manifest_file(id));
        }
        self.write_targets(&list)
    }

    /// The target's last status (kept with the target).
    pub fn set_status(&mut self, id: &str, status: &PublishStatus) -> bool {
        let mut list = self.targets();
        let Some(target) = list.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        target.last = status.clone();
        self.write_targets(&list)
    }

    /// The manifest of a target (empty when none).
    pub fn manifest(&self, id: &str) -> PublishManifest {
        if self.folder.is_empty() {
            return self.memory_manifests.get(id).cloned().unwrap_or_default();
        }
        if !is_safe_id(id) {
            return PublishManifest::default();
        }
        manifest_from_json(&read_json(&self.manifest_file(id)))
    }

    pub fn save_manifest(&mut self, id: &str, manifest: &PublishManifest) -> bool {
        if !is_safe_id(id) {
            return false;
        }
        if self.folder.is_empty() {
            self.memory_manifests
                .insert(id.to_owned(), manifest.clone());
            return true;
        }
        let file = self.manifest_file(id);
        if manifest.is_empty() {
            return !Path::new(&file).exists() || fs::remove_file(&file).is_ok();
        }
        write_json(&file, manifest_to_json(manifest))
    }
}

/// The owner-only file of a target's secret in the app's data folder:
/// `<appData>/secrets/publish-<id>` (`which` "password": WebDAV / Nextcloud),
/// `<appData>/secrets/publish-<id>-share` ("share": the Nextcloud link's password) or
/// `<appData>/secrets/publish-<id>-pages` ("pages": the password of protected pages). "" for an
/// id that is no file name.
pub fn secret_file(app_data_dir: &str, target_id: &str, which: &str) -> String {
    if !is_safe_id(target_id) || app_data_dir.is_empty() {
        return String::new();
    }
    let suffix = match which {
        "share" => "-share",
        "pages" => "-pages",
        _ => "",
    };
    format!("{app_data_dir}/secrets/publish-{target_id}{suffix}")
}

/// The GitHub token's file, shared with the notebooks from GitHub: `<appData>/secrets/github-token`.
pub fn github_token_file(app_data_dir: &str) -> String {
    if app_data_dir.is_empty() {
        String::new()
    } else {
        format!("{app_data_dir}/secrets/github-token")
    }
}

/// Keep `value` in `file` (0600, its folder 0700); "" removes the file. False on I/O errors.
pub fn write_secret(file: &str, value: &str) -> bool {
    if file.is_empty() {
        return false;
    }
    if value.is_empty() {
        return !Path::new(file).exists() || fs::remove_file(file).is_ok();
    }
    let Some(dir) = Path::new(file).parent() else {
        return false;
    };
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    if write_atomic(file, value.as_bytes(), true).is_err() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(file, fs::Permissions::from_mode(0o600));
    }
    true
}

/// The secret in `file`, trimmed ("" when there is none).
pub fn read_secret(file: &str) -> String {
    if file.is_empty() {
        return String::new();
    }
    fs::read(file)
        .map(|bytes| from_utf8(&bytes).trim().to_owned())
        .unwrap_or_default()
}
