//! `brulion-app-io`'s [`ConflictResolver`] over the shell's open [`Vault`] (`conflicts.list`,
//! `conflicts.resolve` for every conflict copy except shared comments under `.brulion/comments/`).
//!
//! The resolver picks the merge base among the original's `History` versions
//! ([`brulion_app_io::conflictresolver::pick_merge_base`]), merges Markdown/text 3-way, JSON
//! Canvas boards by node and drawings (`.svg`, `.excalidraw`, Obsidian `.excalidraw.md`) by
//! element, and refuses a decision taken on versions that changed since they were read. Every
//! resolved copy goes to the vault's trash (`Vault::remove` → `.trash/`), and every version a
//! decision replaces stays in `History`.
//!
//! The notebook's settings (`.brulion/config.json`) and the agents' threads
//! (`.brulion/chats/*.json`) are JSON the app reads back: "both" merges them key by key and
//! thread by thread (never two texts one after the other), and a merged text must still be one.

use std::cell::RefCell;

use brulion_app_io::conflictresolver::{
    ConflictDetails, ConflictEvent, ConflictKind, ConflictResolver, ConflictSummary,
    ConflictSyncHost,
};
use brulion_app_io::host::WorkspaceHost;
use brulion_canvas::{is_canvas_path, read_canvas};
use brulion_drawing::drawingfile::{looks_like_drawing_file, read_drawing_file};
use brulion_index::VaultIndex;
use brulion_markdown::{join_versions, merge_note_versions};
use brulion_qtjson::{Value as QtJsonValue, parse as parse_qt_json};
use brulion_sync::merge::merge_json3;
use brulion_sync::syncengine::is_sync_text_path;
use brulion_util::paths;
use brulion_vault::config::{VAULT_CONFIG_PATH, VaultConfig, is_chat_data_file};
use brulion_vault::fs::local_time;
use brulion_vault::history::HistoryEntry;
use brulion_vault::{ChangeSource, Vault};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::agent_threads::merge_thread;
use crate::protocol::{AgentThread, ConflictResolutionChoice, RpcError};

/// One conflict copy as the shell found it (`workspace_tools::parse_conflict_copy`).
#[derive(Debug, Clone)]
pub(crate) struct ConflictCopy {
    pub original: String,
    pub copy: String,
    pub time: String,
}

/// The files of a text conflict that are not valid UTF-8 (Windows-1250, …).
#[derive(Debug, Default)]
struct ForeignText {
    original: bool,
    /// The copy's bytes, when it is one.
    copy: Option<Vec<u8>>,
}

/// The vault lent to one resolver run, shared by its workspace and sync seams.
struct VaultConflicts<'v> {
    vault: RefCell<&'v mut Vault>,
    conflict: ConflictSummary,
    now_ms: i64,
    tz: TimeZone,
}

impl<'v> VaultConflicts<'v> {
    fn new(vault: &'v mut Vault, conflict: &ConflictCopy, now_ms: i64, tz: &TimeZone) -> Self {
        Self {
            vault: RefCell::new(vault),
            conflict: ConflictSummary {
                title: paths::page_title(&conflict.original).to_owned(),
                original: conflict.original.clone(),
                copy: conflict.copy.clone(),
                time: conflict.time.clone(),
                device: String::new(),
                source: "syncthing".to_owned(),
            },
            now_ms,
            tz: tz.clone(),
        }
    }

    fn listed(&self, original: &str, copy: &str) -> bool {
        paths::normalize(original) == self.conflict.original
            && paths::normalize(copy) == self.conflict.copy
    }

    fn is_drawing(&self, path: &str) -> bool {
        let bytes = self.vault.borrow_mut().read_binary(path);
        bytes.is_some_and(|b| looks_like_drawing_file(path, &b))
    }

    fn kind(&self) -> ConflictKind {
        let c = &self.conflict;
        if self.is_drawing(&c.copy) || self.is_drawing(&c.original) {
            ConflictKind::Drawing
        } else if is_canvas_path(&c.original) {
            ConflictKind::Canvas
        } else if is_sync_text_path(&c.copy) {
            ConflictKind::Text
        } else {
            ConflictKind::Binary
        }
    }

    /// Which of the two files, read as text, is not valid UTF-8.
    fn foreign_text(&self, kind: ConflictKind) -> ForeignText {
        if !matches!(kind, ConflictKind::Text | ConflictKind::Canvas) {
            return ForeignText::default();
        }
        let bytes_of = |path: &str| {
            let bytes = self.vault.borrow_mut().read_binary(path);
            bytes.filter(|b| std::str::from_utf8(b).is_err())
        };
        ForeignText {
            original: bytes_of(&self.conflict.original).is_some(),
            copy: bytes_of(&self.conflict.copy),
        }
    }

    fn error(&self) -> String {
        self.vault.borrow().error_string().to_owned()
    }

    /// Writes `original` with the replaced version recorded in `History` however recent its last
    /// snapshot is (the version a conflict decision replaces must stay restorable).
    fn write_unthrottled(&self, write: impl FnOnce(&mut Vault) -> bool) -> bool {
        let mut vault = self.vault.borrow_mut();
        let history = vault.history().cloned();
        let policy = history.as_ref().map(|h| {
            let policy = h.policy();
            let mut immediate = policy;
            immediate.throttle_seconds = 0;
            h.set_policy(immediate);
            policy
        });
        let ok = write(&mut vault);
        if let (Some(h), Some(policy)) = (history, policy) {
            h.set_policy(policy);
        }
        ok
    }
}

struct Workspace<'a, 'v>(&'a VaultConflicts<'v>);

impl Workspace<'_, '_> {
    fn result(&self, ok: bool) -> Result<(), String> {
        if ok { Ok(()) } else { Err(self.0.error()) }
    }
}

impl WorkspaceHost for Workspace<'_, '_> {
    fn is_open(&self) -> bool {
        self.0.vault.borrow().is_open()
    }
    fn vault_name(&self) -> String {
        paths::basename(self.0.vault.borrow().root_path()).to_owned()
    }
    fn vault_root(&self) -> String {
        self.0.vault.borrow().root_path().to_owned()
    }
    fn state_dir(&self) -> String {
        self.0.vault.borrow().device_state_path().to_owned()
    }
    fn app_data_dir(&self) -> String {
        String::new()
    }
    fn config(&self) -> VaultConfig {
        self.0.vault.borrow().config().clone()
    }
    fn files(&self) -> Vec<String> {
        let files = self.0.vault.borrow_mut().files();
        files.into_iter().map(|f| f.path).collect()
    }
    fn folders(&self) -> Vec<String> {
        let folders = self.0.vault.borrow_mut().folders();
        folders.into_iter().map(|f| f.path).collect()
    }
    fn exists(&self, path: &str) -> bool {
        self.0.vault.borrow_mut().exists(path)
    }
    fn file_size(&self, path: &str) -> Option<i64> {
        self.0.vault.borrow_mut().stat(path).map(|s| s.size)
    }
    fn read_text(&self, path: &str) -> Option<String> {
        self.0.vault.borrow_mut().read_text(path)
    }
    fn read_binary(&self, path: &str) -> Option<Vec<u8>> {
        self.0.vault.borrow_mut().read_binary(path)
    }
    fn write_text(&mut self, path: &str, text: &str, source: ChangeSource) -> Result<(), String> {
        let ok = self.0.vault.borrow_mut().write_text(path, text, source);
        self.result(ok)
    }
    fn write_binary(
        &mut self,
        path: &str,
        data: &[u8],
        source: ChangeSource,
    ) -> Result<(), String> {
        let ok = self.0.vault.borrow_mut().write_binary(path, data, source);
        self.result(ok)
    }
    fn remove(&mut self, path: &str, source: ChangeSource) -> Result<(), String> {
        let ok = self.0.vault.borrow_mut().remove(path, source);
        self.result(ok)
    }
    fn rename(&mut self, from: &str, to: &str, source: ChangeSource) -> Result<(), String> {
        let ok = self.0.vault.borrow_mut().rename(from, to, source);
        self.result(ok)
    }
    fn list_history(&self, path: &str) -> Vec<HistoryEntry> {
        let vault = self.0.vault.borrow();
        vault.history().map(|h| h.list(path)).unwrap_or_default()
    }
    fn read_history(&self, id: &str) -> Option<String> {
        let vault = self.0.vault.borrow();
        vault.history().and_then(|h| h.read(id))
    }
    fn local_time_from_ms(&self, ms: i64) -> DateTime {
        local_time(ms, &self.0.tz).unwrap_or_default()
    }
    fn index(&self) -> Option<&VaultIndex> {
        None
    }
    fn now_local(&self) -> DateTime {
        self.local_time_from_ms(self.0.now_ms)
    }
    fn now_utc_ms(&self) -> i64 {
        self.0.now_ms
    }
    fn time_zone(&self) -> TimeZone {
        self.0.tz.clone()
    }
}

struct Sync<'a, 'v>(&'a VaultConflicts<'v>);

impl ConflictSyncHost for Sync<'_, '_> {
    fn conflicts(&self) -> Vec<ConflictSummary> {
        let copy = &self.0.conflict.copy;
        if self.0.vault.borrow_mut().exists(copy) {
            vec![self.0.conflict.clone()]
        } else {
            Vec::new()
        }
    }

    fn conflict_details(&self, copy_path: &str) -> Option<ConflictDetails> {
        let summary = &self.0.conflict;
        if paths::normalize(copy_path) != summary.copy {
            return None;
        }
        let kind = self.0.kind();
        let mut vault = self.0.vault.borrow_mut();
        if !vault.exists(&summary.copy) {
            return None;
        }
        let textual = matches!(kind, ConflictKind::Text | ConflictKind::Canvas);
        let ours = vault.read_text(&summary.original).filter(|_| textual);
        let theirs = vault.read_text(&summary.copy).filter(|_| textual);
        Some(ConflictDetails {
            original_exists: Some(vault.exists(&summary.original)),
            original: summary.original.clone(),
            copy: summary.copy.clone(),
            title: summary.title.clone(),
            time: summary.time.clone(),
            device: summary.device.clone(),
            source: summary.source.clone(),
            kind,
            ours: ours.unwrap_or_default(),
            theirs: theirs.unwrap_or_default(),
        })
    }

    /// Moves the copy to the vault's trash (`.trash/`), never deleting it for good.
    fn discard_conflict_copy(&mut self, copy_path: &str) -> bool {
        if paths::normalize(copy_path) != self.0.conflict.copy {
            return false;
        }
        self.0
            .vault
            .borrow_mut()
            .remove(&self.0.conflict.copy, ChangeSource::User)
    }

    fn resolve_conflict(&mut self, original: &str, copy: &str, text: &str) -> bool {
        if !self.0.listed(original, copy) {
            return false;
        }
        let same = self.0.vault.borrow_mut().read_text(original).as_deref() == Some(text);
        let written = same
            || self
                .0
                .write_unthrottled(|v| v.write_text(original, text, ChangeSource::User));
        written && self.discard_conflict_copy(copy)
    }

    fn resolve_conflict_bytes(
        &mut self,
        original: &str,
        copy: &str,
        bytes: &[u8],
        trash_copy: bool,
    ) -> bool {
        if !self.0.listed(original, copy) {
            return false;
        }
        let same = self.0.vault.borrow_mut().read_binary(original).as_deref() == Some(bytes);
        let written = same
            || self
                .0
                .write_unthrottled(|v| v.write_binary(original, bytes, ChangeSource::User));
        written && (!trash_copy || self.discard_conflict_copy(copy))
    }
}

/// The `History` version of the original the resolver merges over (text and canvas conflicts),
/// if one is a plausible common ancestor of both versions.
pub(crate) fn merge_base(
    vault: &mut Vault,
    conflict: &ConflictCopy,
    now_ms: i64,
    tz: &TimeZone,
) -> Option<String> {
    let host = VaultConflicts::new(vault, conflict, now_ms, tz);
    let ws = Workspace(&host);
    let sync = Sync(&host);
    let mut resolver = ConflictResolver::new();
    resolver.set_copy(&conflict.copy, Some(&ws), Some(&sync));
    resolver.has_base().then(|| resolver.base().to_owned())
}

/// Resolves one conflict copy with `choice` through the [`ConflictResolver`].
pub(crate) fn resolve(
    vault: &mut Vault,
    conflict: &ConflictCopy,
    choice: ConflictResolutionChoice,
    merged_content: Option<&str>,
    now_ms: i64,
    tz: &TimeZone,
) -> Result<(), RpcError> {
    let host = VaultConflicts::new(vault, conflict, now_ms, tz);
    let mut ws = Workspace(&host);
    let mut sync = Sync(&host);
    let mut r = ConflictResolver::new();
    r.set_copy(&conflict.copy, Some(&ws), Some(&sync));
    if !r.loaded() {
        return Err(RpcError::not_found(format!(
            "Conflict copy not found: {}",
            conflict.copy
        )));
    }
    let _ = r.take_events();
    // The resolver holds texts, decoded with U+FFFD where a file is not UTF-8: such a file is
    // taken over as the bytes it is, and never written back joined with another one.
    let foreign = host.foreign_text(r.kind());

    let ok = match choice {
        ConflictResolutionChoice::Local => r.keep_mine(&ws, &mut sync),
        ConflictResolutionChoice::Remote => match foreign.copy {
            Some(bytes) => {
                sync.resolve_conflict_bytes(&conflict.original, &conflict.copy, &bytes, true)
            }
            None => r.keep_copy(&mut ws, &mut sync),
        },
        ConflictResolutionChoice::Both if foreign.original || foreign.copy.is_some() => {
            return Err(RpcError::invalid_params(
                "one of the two files is not UTF-8 text and cannot be joined with the other; keep one version",
            ));
        }
        ConflictResolutionChoice::Both => keep_both(&mut r, &ws, &mut sync)?,
        ConflictResolutionChoice::Merged => {
            let Some(text) = merged_content else {
                return Err(RpcError::invalid_params(
                    "mergedContent is required when choice is 'merged'",
                ));
            };
            match r.kind() {
                ConflictKind::Text => {
                    if let Some(json) = app_json(&conflict.original)
                        && !json.accepts(text)
                    {
                        return Err(RpcError::invalid_params(json.not_accepted()));
                    }
                    r.apply_merged(text, &ws, &mut sync)
                }
                ConflictKind::Canvas => {
                    read_canvas(text).map_err(|e| {
                        RpcError::invalid_params(format!(
                            "mergedContent is not a JSON Canvas: {e:?}"
                        ))
                    })?;
                    sync.resolve_conflict(&conflict.original, &conflict.copy, text)
                }
                ConflictKind::Drawing => {
                    read_drawing_file(text.as_bytes()).map_err(|e| {
                        RpcError::invalid_params(format!("mergedContent is not a drawing: {e:?}"))
                    })?;
                    sync.resolve_conflict_bytes(
                        &conflict.original,
                        &conflict.copy,
                        text.as_bytes(),
                        true,
                    )
                }
                _ => {
                    return Err(RpcError::invalid_params(
                        "a binary file cannot be merged as text; keep one version",
                    ));
                }
            }
        }
    };
    if ok {
        return Ok(());
    }
    let failed = r.take_events().into_iter().find_map(|e| match e {
        ConflictEvent::Failed(message) => Some(message),
        _ => None,
    });
    Err(RpcError::io(failed.unwrap_or_else(|| host.error())))
}

/// "Keep both": the resolver's merge of both versions — drawings by element, canvases by node,
/// the notebook's settings by key and agents' threads by message ([`AppJson::merge_both`]),
/// other text 3-way over the `History` base, or, with no clean merge, both texts one after the
/// other — a note's under one frontmatter with the properties of both ([`merge_note_versions`]).
fn keep_both(
    r: &mut ConflictResolver,
    ws: &Workspace<'_, '_>,
    sync: &mut Sync<'_, '_>,
) -> Result<bool, RpcError> {
    let nothing_new = r.identical() || r.copy_is_older();
    let json = r.conflict().and_then(|c| app_json(&c.original));
    if r.kind() == ConflictKind::Text
        && let Some(json) = json
    {
        if nothing_new {
            return Ok(r.keep_mine(ws, sync));
        }
        let Some(merged) = json.merge_both(r) else {
            return Err(RpcError::invalid_params(json.cannot_merge()));
        };
        return Ok(r.apply_merged(&merged, ws, sync));
    }
    Ok(match r.kind() {
        ConflictKind::Drawing if r.can_merge_drawings() => r.merge_drawings(ws, sync),
        ConflictKind::Canvas if r.can_merge_canvases() => r.merge_canvases(ws, sync),
        ConflictKind::Drawing | ConflictKind::Canvas | ConflictKind::Text if nothing_new => {
            r.keep_mine(ws, sync)
        }
        ConflictKind::Drawing => {
            return Err(RpcError::invalid_params(
                "these drawings cannot be merged automatically; keep one version",
            ));
        }
        ConflictKind::Canvas => {
            return Err(RpcError::invalid_params(
                "these canvases cannot be merged automatically; keep one version",
            ));
        }
        ConflictKind::Text => {
            let original = r.conflict().map_or("", |c| c.original.as_str());
            let merged = if r.has_base() && r.clean() {
                r.merged().to_owned()
            } else if paths::is_markdown(original) {
                merge_note_versions(r.ours(), r.theirs())
            } else {
                join_versions(r.ours(), r.theirs())
            };
            r.apply_merged(&merged, ws, sync)
        }
        _ => {
            return Err(RpcError::invalid_params(
                "a binary file cannot keep both versions in one file; keep one version",
            ));
        }
    })
}

/// A file of the settings folder the app reads back as JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppJson {
    /// `.brulion/config.json`: a JSON object.
    Settings,
    /// `.brulion/chats/<name>.json`: an agents' thread.
    Thread,
}

fn app_json(original: &str) -> Option<AppJson> {
    if original == VAULT_CONFIG_PATH {
        Some(AppJson::Settings)
    } else if is_chat_data_file(original) {
        Some(AppJson::Thread)
    } else {
        None
    }
}

fn json_object(text: &str) -> bool {
    let json = text.strip_prefix('\u{feff}').unwrap_or(text);
    matches!(parse_qt_json(json.as_bytes()), Ok(QtJsonValue::Object(_)))
}

fn thread(text: &str) -> Option<AgentThread> {
    let json = text.strip_prefix('\u{feff}').unwrap_or(text);
    serde_json::from_str::<AgentThread>(json)
        .ok()
        .filter(|t| !t.id.trim().is_empty())
}

impl AppJson {
    /// `text` can take the file's place: the app can read it back.
    fn accepts(self, text: &str) -> bool {
        match self {
            AppJson::Settings => json_object(text),
            AppJson::Thread => thread(text).is_some(),
        }
    }

    fn not_accepted(self) -> &'static str {
        match self {
            AppJson::Settings => "mergedContent is not a JSON object of the notebook's settings",
            AppJson::Thread => "mergedContent is not an agents' thread",
        }
    }

    fn cannot_merge(self) -> &'static str {
        match self {
            AppJson::Settings => {
                "these settings give one key two values; keep one version or merge them by hand"
            }
            AppJson::Thread => "these versions are not the same thread; keep one version",
        }
    }

    /// Both versions in one file, or `None` when one of them would be lost: the settings key by
    /// key (a key both changed, to different values, cannot hold both); a thread message by
    /// message ([`merge_thread`]: every message either side has).
    fn merge_both(self, r: &ConflictResolver) -> Option<String> {
        match self {
            AppJson::Settings => {
                if r.has_base() && r.clean() && json_object(r.merged()) {
                    return Some(r.merged().to_owned());
                }
                let base = if r.has_base() { r.base() } else { "" };
                let mine_first = merge_json3(base, r.ours(), r.theirs())?;
                let theirs_first = merge_json3(base, r.theirs(), r.ours())?;
                (mine_first == theirs_first).then_some(mine_first)
            }
            AppJson::Thread => {
                let ours = thread(r.ours())?;
                let theirs = thread(r.theirs())?;
                if ours.id != theirs.id {
                    return None;
                }
                serde_json::to_string_pretty(&merge_thread(&ours, &theirs, None)).ok()
            }
        }
    }
}
