//! Agent thread disk persistence, sync reload merging, owed-turn saving, and encryption guards.

use std::collections::{HashMap, HashSet};

use brulion_dates::clock_time;
use brulion_host::Clock;
use brulion_markdown::is_encrypted_note_path;
use brulion_notebook::delete_path;
use brulion_util::paths;
use brulion_vault::config::CHATS_FOLDER;
use brulion_vault::{ChangeSource, Replaced, VaultFs};

use crate::agent_threads::{THREAD_FILE_LIMIT, ThreadBase, ThreadFile, merge_thread};
use crate::protocol::{
    AgentMessage, AgentMessageRole, AgentMode, AgentThread, AgentThreadState,
    AgentsRecordTurnParams, ShellEvent, VaultChangeReason,
};
use crate::security::strip_encrypted_extension;
use crate::vault_ops::save_favorite;
use crate::workspace_tools::conflict_original;

use super::*;

/// Outcome of persisting owed agent turns directly into a notebook's `.brulion/chats/` folder
/// on exit (when another notebook is open or App Lock is engaged).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PersistOwedTurnsOutcome {
    /// Turns successfully merged and atomically persisted into their thread files.
    pub persisted: usize,
    /// Turns skipped because their thread no longer exists in that notebook (e.g. deleted).
    pub gone: usize,
    /// Turns refused or failed (e.g. encrypted thread file, invalid vault root, or I/O error).
    pub refused: usize,
}

/// Returns `true` when raw file bytes represent an encrypted payload (Brulion E2EE `BRLN` /
/// published `BRL1` binary header, or a non-blank Meld Encrypt `.mdenc` JSON envelope).
pub(super) fn is_encrypted_thread_payload(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"BRLN") || bytes.starts_with(b"BRL1") {
        return true;
    }
    std::str::from_utf8(bytes).ok().is_some_and(|text| {
        brulion_encryption::meld::read_note_file(text).is_ok_and(|note| !note.blank)
    })
}

/// Normalizes a filename for case- and NFC/NFD-insensitive sibling comparison.
pub(super) fn fold_thread_filename(name: &str) -> String {
    brulion_util::unicode::nfc(name).to_lowercase()
}

/// Returns `true` when `dir` already contains an encrypted `.mdenc`/`.encrypted` sibling for
/// `candidate` (e.g. `thread-1.json.mdenc`, `thread-1.mdenc`, `thread-1.encrypted`, in any case
/// or Unicode normalization form).
pub(super) fn has_encrypted_thread_sibling(fs: &dyn VaultFs, dir: &str, candidate: &str) -> bool {
    let cand_full = fold_thread_filename(candidate);
    let cand_stem = fold_thread_filename(candidate.strip_suffix(".json").unwrap_or(candidate));
    let Ok(entries) = fs.read_dir(dir) else {
        return false;
    };
    entries.into_iter().any(|entry| {
        if !is_encrypted_note_path(&entry) {
            return false;
        }
        let stripped = fold_thread_filename(strip_encrypted_extension(&entry));
        stripped == cand_full || stripped == cand_stem
    })
}

/// For legacy `ai-note-<hash>` threads imported from `AI/*.md`, returns `true` if `vault_root`
/// keeps a matching encrypted `AI/*.mdenc` / `AI/*.encrypted` note so we never write a plaintext
/// `.brulion/chats/*.json` copy beside it.
pub(super) fn has_encrypted_legacy_ai_note(
    fs: &dyn VaultFs,
    vault_root: &str,
    thread_id: &str,
) -> bool {
    if !thread_id.starts_with("ai-note-") || vault_root.is_empty() {
        return false;
    }
    let root = vault_root.trim_end_matches('/');
    let Ok(top_entries) = fs.read_dir(root) else {
        return false;
    };
    for top in top_entries {
        if !top.eq_ignore_ascii_case("ai") {
            continue;
        }
        let ai_dir = format!("{root}/{top}");
        let Ok(entries) = fs.read_dir(&ai_dir) else {
            continue;
        };
        for entry in entries {
            if !is_encrypted_note_path(&entry) {
                continue;
            }
            let stem = strip_encrypted_extension(&entry);
            let md_rel = format!("{top}/{stem}.md");
            if format!("ai-note-{}", brulion_text::content_hash(&md_rel)) == thread_id {
                return true;
            }
            let canonical_rel = format!("AI/{stem}.md");
            if format!("ai-note-{}", brulion_text::content_hash(&canonical_rel)) == thread_id {
                return true;
            }
        }
    }
    false
}

/// Reads persisted `.brulion/chats/*.json` threads from `vault_root`, prioritizing canonical files
/// over sync conflict copies so conflict copies stay untouched and original filenames win.
pub(super) fn load_chat_json_threads(
    fs: &dyn VaultFs,
    vault_root: &str,
) -> (
    Vec<AgentThread>,
    HashMap<String, ThreadFile>,
    HashSet<String>,
) {
    let dir = AppShell::chats_dir_for_root(vault_root);
    let mut loaded: Vec<AgentThread> = Vec::new();
    let mut files: HashMap<String, ThreadFile> = HashMap::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    if let Ok(names) = fs.read_dir(&dir) {
        let mut entries: Vec<(String, Option<String>)> = names
            .into_iter()
            .filter(|name| name.ends_with(".json") && !name.starts_with('.'))
            .map(|name| {
                let original = conflict_original(&format!("{CHATS_FOLDER}/{name}"))
                    .map(|original| paths::basename(&original).to_owned());
                (name, original)
            })
            .collect();
        entries.sort_by(|(a, a_original), (b, b_original)| {
            a_original
                .is_some()
                .cmp(&b_original.is_some())
                .then_with(|| a.cmp(b))
        });
        for (name, original) in entries {
            let path = format!("{dir}/{name}");
            let Ok(Some(bytes)) = fs.read(&path, THREAD_FILE_LIMIT) else {
                continue;
            };
            if let Ok(thread) = serde_json::from_slice::<AgentThread>(&bytes)
                && !thread.id.trim().is_empty()
                && seen_ids.insert(thread.id.clone())
            {
                files.insert(
                    thread.id.clone(),
                    ThreadFile {
                        name: original.unwrap_or(name),
                        base: ThreadBase::of(&thread),
                    },
                );
                loaded.push(thread);
            }
        }
    }
    (loaded, files, seen_ids)
}

/// Resolves the target filename for `thread_id` in `dir`, refusing any write over or beside an
/// encrypted thread file, sync conflict copy, or another thread's file.
pub(super) fn agent_thread_file_in_dir(
    fs: &dyn VaultFs,
    vault_root: &str,
    dir: &str,
    thread_files: &HashMap<String, ThreadFile>,
    thread_id: &str,
) -> Option<(String, Option<AgentThread>)> {
    if has_encrypted_legacy_ai_note(fs, vault_root, thread_id) {
        return None;
    }
    let preferred = AppShell::safe_chat_filename(thread_id);
    let stem = preferred.trim_end_matches(".json").to_string();
    let known = thread_files.get(thread_id).map(|file| file.name.clone());
    if let Some(ref known_name) = known
        && (is_encrypted_note_path(known_name) || has_encrypted_thread_sibling(fs, dir, known_name))
    {
        return None;
    }
    if is_encrypted_note_path(&preferred) || has_encrypted_thread_sibling(fs, dir, &preferred) {
        return None;
    }
    let candidates = known
        .iter()
        .cloned()
        .chain(std::iter::once(preferred.clone()))
        .chain((2..100).map(|n| format!("{stem}-{n}.json")));
    for name in candidates {
        if is_encrypted_note_path(&name)
            || conflict_original(&format!("{CHATS_FOLDER}/{name}")).is_some()
        {
            continue;
        }
        let path = format!("{dir}/{name}");
        if fs.metadata(&path).is_none() {
            return Some((name, None));
        }
        if let Ok(Some(bytes)) = fs.read(&path, THREAD_FILE_LIMIT) {
            if let Ok(on_disk) = serde_json::from_slice::<AgentThread>(&bytes)
                && on_disk.id == thread_id
            {
                return Some((name, Some(on_disk)));
            }
            if is_encrypted_thread_payload(&bytes)
                && (known.as_deref() == Some(name.as_str()) || name == preferred)
            {
                return None;
            }
        }
    }
    None
}

/// Atomically merges and persists `thread` into `vault_root/.brulion/chats/`, returning `None`
/// if the file is encrypted or cannot be safely written.
pub(super) fn persist_agent_thread_in_dir(
    fs: &dyn VaultFs,
    vault_root: &str,
    thread_files: &mut HashMap<String, ThreadFile>,
    thread: &AgentThread,
    withdrawn: Option<&str>,
) -> Option<AgentThread> {
    let dir = AppShell::chats_dir_for_root(vault_root);
    if !fs.create_dir_all(&dir) {
        return None;
    }
    let (fname, mut on_disk) =
        agent_thread_file_in_dir(fs, vault_root, &dir, thread_files, &thread.id)?;
    if let (Some(id), Some(on_disk)) = (withdrawn, &mut on_disk) {
        on_disk.messages.retain(|m| m.id != id);
    }
    let written = match on_disk {
        Some(on_disk) if on_disk != *thread => {
            let base = thread_files.get(&thread.id).map(|f| &f.base);
            merge_thread(thread, &on_disk, base)
        }
        _ => thread.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&written).ok()?;
    let final_path = format!("{dir}/{fname}");
    let tmp_path = format!("{dir}/.{fname}.tmp");
    let replaced = if let Ok(mut writer) = fs.create_truncate(&tmp_path)
        && std::io::Write::write_all(&mut *writer, &bytes).is_ok()
        && writer.sync().is_ok()
    {
        drop(writer);
        matches!(fs.replace(&tmp_path, &final_path), Replaced::Done)
    } else {
        false
    };
    if replaced {
        thread_files.insert(
            written.id.clone(),
            ThreadFile {
                name: fname,
                base: ThreadBase::of(&written),
            },
        );
        Some(written)
    } else {
        let _ = fs.remove_file(&tmp_path);
        None
    }
}

impl AppShell {
    pub(super) fn chats_dir_for_root(vault_root: &str) -> String {
        format!("{}/.brulion/chats", vault_root.trim_end_matches('/'))
    }

    pub(super) fn safe_chat_filename(thread_id: &str) -> String {
        let mut clean: String = thread_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(64)
            .collect();
        if clean.is_empty() {
            clean = "thread".to_string();
        }
        format!("{clean}.json")
    }

    /// The notebook's agents' threads, with the file of each one read from `.brulion/chats/`.
    ///
    /// The threads' own files are read first, in name order, then the conflict copies a sync
    /// left beside them (`<name>.conflict-<device>-<stamp>.json`,
    /// `<name>.sync-conflict-….json`), so a thread's own file always wins over a copy holding the
    /// same thread, whatever order the folder lists them in. Such a copy stays where it is, for
    /// the Sync Center (`conflicts.list`) to resolve. A copy whose thread has no file of its own
    /// is read — its thread is never lost — and the thread is written back to the copy's
    /// original, never into the copy.
    pub(super) fn load_persisted_agent_threads(
        &mut self,
        vault_root: &str,
    ) -> (Vec<AgentThread>, HashMap<String, ThreadFile>) {
        let (mut loaded, files, mut seen_ids) =
            load_chat_json_threads(self.fs.as_ref(), vault_root);

        // Also import legacy `AI/*.md` conversations written by pre-Rust Brulion (docs/SYNTAX.md §14)
        // when no `.brulion/chats/*.json` thread with the same deterministic ID already exists.
        let default_notes_project = self.default_agent_project(AgentMode::Notes);
        if let Some(open) = self.open.as_mut() {
            let mut ai_files: Vec<(String, i64)> = open
                .vault
                .files()
                .into_iter()
                .filter(|stat| {
                    stat.path.ends_with(".md")
                        && !stat.path.starts_with(".trash/")
                        && brulion_chat::in_folder(&stat.path)
                })
                .map(|stat| (stat.path, stat.mtime))
                .collect();
            ai_files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

            for (path, mtime_ms) in ai_files {
                let id = format!("ai-note-{}", brulion_text::content_hash(&path));
                if seen_ids.contains(&id) {
                    continue;
                }
                let Some(content) = open.vault.read_text(&path) else {
                    continue;
                };
                let conv = brulion_chat::parse(&content);
                if conv.archived || conv.messages.is_empty() {
                    continue;
                }
                let stem = path
                    .trim_end_matches(".md")
                    .rsplit('/')
                    .next()
                    .unwrap_or(&path);
                let (date_part, topic) = brulion_chat::split_title(stem);
                let title = if !topic.trim().is_empty() {
                    topic
                } else {
                    stem.to_string()
                };
                let has_code_context = !conv.project.is_empty()
                    || !conv.worktree.is_empty()
                    || !conv.branch.is_empty();
                let mode = if has_code_context {
                    AgentMode::Build
                } else {
                    AgentMode::Notes
                };
                let project = if !conv.project.is_empty() {
                    conv.project.clone()
                } else {
                    default_notes_project.clone()
                };
                let branch = (!conv.branch.is_empty()).then(|| conv.branch.clone());
                let worktree_path = (!conv.worktree.is_empty()).then(|| conv.worktree.clone());
                let env_mode = if worktree_path.is_some() {
                    Some("worktree".to_string())
                } else if mode == AgentMode::Notes {
                    Some("notes".to_string())
                } else {
                    None
                };
                let target_device_id = (!conv.computer.is_empty()).then(|| conv.computer.clone());
                let notes_access = (mode == AgentMode::Notes).then_some(true);
                let model = if !conv.partner.is_empty() {
                    conv.partner.clone()
                } else {
                    "Brulion AI".to_string()
                };
                let mut messages = Vec::with_capacity(conv.messages.len());
                let mut last_time_label = date_part;
                for (idx, msg) in conv.messages.iter().enumerate() {
                    let ts = msg
                        .time
                        .map(|dt| {
                            format!(
                                "{:04}-{:02}-{:02} {:02}:{:02}",
                                dt.year(),
                                dt.month(),
                                dt.day(),
                                dt.hour(),
                                dt.minute()
                            )
                        })
                        .unwrap_or_default();
                    if !ts.is_empty() {
                        last_time_label = ts.clone();
                    }
                    messages.push(AgentMessage {
                        id: format!("{id}-m{}", idx + 1),
                        role: match msg.role {
                            brulion_chat::Role::User => AgentMessageRole::User,
                            brulion_chat::Role::Assistant => AgentMessageRole::Assistant,
                        },
                        text: msg.text.clone(),
                        timestamp: ts,
                        thinking: None,
                        work_log: None,
                        plan: None,
                        approval: None,
                        changed_files: None,
                        proposed_changes: None,
                        question: None,
                        drawings: None,
                        plugin_events: None,
                    });
                }
                seen_ids.insert(id.clone());
                loaded.push(AgentThread {
                    id,
                    title,
                    project,
                    branch,
                    model,
                    mode,
                    state: AgentThreadState::Idle,
                    updated_ago: last_time_label,
                    unread: None,
                    changed_files_count: 0,
                    messages,
                    parent_thread_id: None,
                    fork_from_message_id: None,
                    branch_label: None,
                    updated_at_ms: mtime_ms,
                    notes_access,
                    acp_agent_id: None,
                    acp_session_id: None,
                    worktree_path,
                    env_mode,
                    target_device_id,
                    preset_id: None,
                    switched_tools: std::collections::BTreeMap::new(),
                });
            }
        }

        loaded.sort_by(|a, b| {
            b.updated_at_ms
                .cmp(&a.updated_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        (loaded, files)
    }

    /// Follows the threads read again from disk (`files`: their files): a thread in memory and
    /// on disk is the two combined against what this app last read or wrote
    /// ([`merge_thread`]), so a sync's revision shows and nothing changed here is lost.
    pub(super) fn merge_refreshed_agent_threads(
        &mut self,
        disk_threads: Vec<AgentThread>,
        files: HashMap<String, ThreadFile>,
    ) {
        let mut by_id: HashMap<String, AgentThread> = disk_threads
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect();
        let mut merged: Vec<AgentThread> = Vec::with_capacity(by_id.len() + 2);

        for existing in &self.agent_threads {
            let active_in_memory = matches!(
                existing.state,
                AgentThreadState::Working | AgentThreadState::Waiting
            );
            if let Some(disk) = by_id.remove(&existing.id) {
                let base = self.agent_thread_files.get(&existing.id).map(|f| &f.base);
                merged.push(merge_thread(existing, &disk, base));
            } else if active_in_memory {
                merged.push(existing.clone());
            }
        }
        merged.extend(by_id.into_values());
        merged.sort_by(|a, b| {
            b.updated_at_ms
                .cmp(&a.updated_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        self.agent_threads = merged;
        self.agent_thread_files = files;
    }

    /// Reads the threads again when, during the request just handled, the vault reported that a
    /// sync or another program changed one; tells the app (`agent.status`) about each thread
    /// that changed or went away.
    pub(super) fn follow_changed_agent_threads(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if !std::mem::take(&mut open.threads_changed) {
            return;
        }
        self.reload_agent_threads(None);
    }

    /// Reads the threads again and combines them with the ones in memory
    /// ([`Self::merge_refreshed_agent_threads`]); tells the app (`agent.status`) about each
    /// thread that changed or went away. `decided`: the thread file (a vault path) a decision on
    /// its conflict copy just wrote (`conflicts.resolve`) — the thread it holds is taken as it is
    /// there, never combined again with the version in memory the decision replaced.
    pub(super) fn reload_agent_threads(&mut self, decided: Option<&str>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let root = open.vault.root_path().to_string();
        let before = self.agent_threads.clone();
        let (disk_threads, files) = self.load_persisted_agent_threads(&root);
        if let Some(decided) = decided {
            let name = paths::basename(decided);
            let ids: HashSet<&String> = files
                .iter()
                .filter(|(_, file)| file.name == name)
                .map(|(id, _)| id)
                .collect();
            self.agent_threads
                .retain(|thread| !ids.contains(&thread.id));
            self.agent_thread_files.retain(|id, _| !ids.contains(id));
        }
        self.merge_refreshed_agent_threads(disk_threads, files);
        let mut changed: Vec<(String, AgentThreadState)> = self
            .agent_threads
            .iter()
            .filter(|thread| !before.contains(thread))
            .map(|thread| (thread.id.clone(), thread.state))
            .collect();
        changed.extend(
            before
                .iter()
                .filter(|old| !self.agent_threads.iter().any(|t| t.id == old.id))
                .map(|old| (old.id.clone(), AgentThreadState::Idle)),
        );
        let (waiting_count, running_count) = self.agent_counts();
        for (thread_id, state) in changed {
            self.emit(ShellEvent::AgentStatus {
                thread_id,
                state,
                waiting_count,
                running_count,
            });
        }
    }

    /// The file `thread_id` is written to in `dir` and the thread it holds now: the file the
    /// thread was read from or last written to, else one named after the id that is free or
    /// holds this thread — never another thread's file, never a conflict copy, and never a file
    /// (or sibling) kept encrypted by the notebook. `None` when no such safe name is found.
    pub(super) fn agent_thread_file(
        &self,
        dir: &str,
        thread_id: &str,
    ) -> Option<(String, Option<AgentThread>)> {
        let root = self
            .open
            .as_ref()
            .map(|o| o.vault.root_path())
            .unwrap_or_default();
        agent_thread_file_in_dir(
            self.fs.as_ref(),
            root,
            dir,
            &self.agent_thread_files,
            thread_id,
        )
    }

    /// Writes `thread` to its file in `.brulion/chats/` and returns what was written. When the
    /// file holds a revision this app has not seen (a sync brought another device's), the two
    /// are combined first ([`merge_thread`]) and the thread in memory becomes the result: a
    /// newer revision on disk is never overwritten with an older one.
    pub(super) fn persist_agent_thread(&mut self, thread: &AgentThread) -> AgentThread {
        self.persist_agent_thread_without(thread, None)
    }

    /// Writes `thread`; the message `withdrawn` goes from its file as well, where two revisions
    /// together otherwise keep every message of both ([`merge_thread`]). Refuses to write
    /// plaintext over or beside an encrypted thread file.
    pub(super) fn persist_agent_thread_without(
        &mut self,
        thread: &AgentThread,
        withdrawn: Option<&str>,
    ) -> AgentThread {
        let Some(root) = self.open.as_ref().map(|o| o.vault.root_path().to_string()) else {
            return thread.clone();
        };
        let Some(written) = persist_agent_thread_in_dir(
            self.fs.as_ref(),
            &root,
            &mut self.agent_thread_files,
            thread,
            withdrawn,
        ) else {
            return thread.clone();
        };
        if written != *thread
            && let Some(slot) = self.agent_threads.iter_mut().find(|t| t.id == thread.id)
        {
            *slot = written.clone();
        }
        written
    }

    /// Persists owed `agents.recordTurn` payloads directly into `vault_root/.brulion/chats/`
    /// without switching the open notebook or unlocking App Lock (used on app exit).
    ///
    /// * Existing threads are merged against on-disk revisions (preserving concurrent sync edits);
    ///   sync conflict copies are left untouched.
    /// * Deleted/missing threads are skipped (`gone`) and never resurrected.
    /// * Encrypted thread files or `.mdenc`/`.encrypted` siblings are refused (`refused`) without
    ///   writing any plaintext beside them.
    pub fn persist_owed_agent_turns(
        fs: &dyn VaultFs,
        clock: &dyn Clock,
        vault_root: &str,
        turns: &[AgentsRecordTurnParams],
    ) -> PersistOwedTurnsOutcome {
        let mut outcome = PersistOwedTurnsOutcome::default();
        if turns.is_empty() {
            return outcome;
        }
        let trimmed_root = vault_root.trim();
        if trimmed_root.is_empty() || !fs.metadata(trimmed_root).is_some_and(|m| m.is_dir()) {
            outcome.refused = turns.len();
            return outcome;
        }
        let (mut threads, mut thread_files, _) = load_chat_json_threads(fs, trimmed_root);
        let mut id_counter: u64 = 0;

        for params in turns {
            let Some(thread_id) = params
                .thread_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                outcome.refused += 1;
                continue;
            };
            let Some(pos) = threads.iter().position(|t| t.id == thread_id) else {
                let dir = Self::chats_dir_for_root(trimmed_root);
                let preferred = Self::safe_chat_filename(thread_id);
                let pref_path = format!("{dir}/{preferred}");
                let is_encrypted = has_encrypted_legacy_ai_note(fs, trimmed_root, thread_id)
                    || has_encrypted_thread_sibling(fs, &dir, &preferred)
                    || fs
                        .read(&pref_path, THREAD_FILE_LIMIT)
                        .ok()
                        .flatten()
                        .is_some_and(|b| is_encrypted_thread_payload(&b));
                if is_encrypted {
                    outcome.refused += 1;
                } else {
                    outcome.gone += 1;
                }
                continue;
            };
            let now_ms = clock.now_utc_ms();
            let now_label = clock_time(clock.now_local().time());
            let mut next_msg_id = || loop {
                let candidate = Self::fresh_unique_id(clock, &mut id_counter, "msg");
                let collides = threads
                    .iter()
                    .any(|t| t.messages.iter().any(|m| m.id == candidate));
                if !collides {
                    return candidate;
                }
            };
            let mut updated = threads[pos].clone();
            let withdrawn = apply_record_turn_to_thread(
                &mut updated,
                params.clone(),
                now_ms,
                now_label,
                &mut next_msg_id,
            );
            match persist_agent_thread_in_dir(
                fs,
                trimmed_root,
                &mut thread_files,
                &updated,
                withdrawn.as_deref(),
            ) {
                Some(written) => {
                    threads[pos] = written;
                    outcome.persisted += 1;
                }
                None => {
                    outcome.refused += 1;
                }
            }
        }
        outcome
    }

    /// Removes the thread's file: the one it was read from or written to, or the one named
    /// after its id when that holds this thread — never another thread's file. For legacy
    /// `ai-note-*` threads imported from `AI/*.md`, also moves the matching Markdown note to
    /// `.trash/` so it does not resurrect on reload.
    pub(super) fn delete_persisted_agent_thread(&mut self, thread_id: &str) {
        let Some(root) = self.open.as_ref().map(|o| o.vault.root_path().to_string()) else {
            return;
        };
        let dir = Self::chats_dir_for_root(&root);
        if let Some((name, Some(_))) = self.agent_thread_file(&dir, thread_id) {
            let _ = self.fs.remove_file(&format!("{dir}/{name}"));
        }
        self.agent_thread_files.remove(thread_id);

        if thread_id.starts_with("ai-note-")
            && let Some(open) = self.open.as_mut()
        {
            let matching_paths: Vec<String> = open
                .vault
                .files()
                .into_iter()
                .filter(|stat| {
                    stat.path.ends_with(".md")
                        && !stat.path.starts_with(".trash/")
                        && brulion_chat::in_folder(&stat.path)
                        && format!("ai-note-{}", brulion_text::content_hash(&stat.path))
                            == thread_id
                })
                .map(|stat| stat.path)
                .collect();
            let mut trashed_any = false;
            for ai_path in matching_paths {
                let deleted = delete_path(&mut open.vault, &ai_path, ChangeSource::User);
                if !deleted.trash_path.is_empty() {
                    trashed_any = true;
                    if open.favorites.remove(&ai_path) {
                        save_favorite(&mut open.vault, &ai_path, false);
                    }
                    self.sessions.remove(&ai_path);
                    self.security.lock_page(&ai_path);
                }
            }
            if trashed_any {
                open.sync_events();
                let vault_path = open.vault.root_path().to_string();
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
            }
        }
    }
}

#[cfg(test)]
mod agent_thread_sync_tests {
    use super::*;
    use crate::protocol::AgentsListResult;
    use brulion_host::testing::FixedClock;
    use brulion_vault::MemFs;
    use serde_json::json;

    const VAULT: &str = "/notatnik";

    fn shell_over(fs: &MemFs) -> AppShell {
        let clock = Arc::new(FixedClock::new(
            jiff::civil::date(2026, 12, 7).at(14, 0, 0, 0),
            1_796_652_000_000,
        ));
        AppShell::new(
            Arc::new(fs.clone()),
            clock,
            ShellConfig {
                language: UiLanguage::Pl,
                vault_path: Some(VAULT.to_string()),
                ..ShellConfig::default()
            },
        )
    }

    fn thread(title: &str, texts: &[&str]) -> String {
        json!({
            "id": "wątek-z-telefonu",
            "title": title,
            "project": "Notatki",
            "model": "Brulion AI",
            "mode": "notes",
            "state": "idle",
            "updatedAgo": "12:00",
            "changedFilesCount": 0,
            "updatedAtMs": 1_700_000_000_000_i64,
            "messages": texts
                .iter()
                .enumerate()
                .map(|(i, text)| json!({ "id": format!("m{i}"), "role": "user", "text": text, "timestamp": "12:00" }))
                .collect::<Vec<_>>(),
        })
        .to_string()
    }

    fn listed(shell: &mut AppShell) -> Vec<AgentThread> {
        let list: AgentsListResult =
            serde_json::from_value(shell.handle_rpc("agents.list", json!({})).unwrap()).unwrap();
        list.threads
    }

    fn statuses(shell: &mut AppShell) -> Vec<String> {
        shell
            .drain_events()
            .into_iter()
            .filter_map(|event| match event {
                ShellEvent::AgentStatus { thread_id, .. } => Some(thread_id),
                _ => None,
            })
            .collect()
    }

    /// Writes `.brulion/chats/wątek-z-telefonu.json` through the open notebook's vault as `source`,
    /// then handles a request whose handler follows the vault's events (`page.write`).
    fn write_through_vault(shell: &mut AppShell, content: &str, source: ChangeSource) {
        let open = shell.open.as_mut().unwrap();
        assert!(
            open.vault
                .write_text(".brulion/chats/wątek-z-telefonu.json", content, source)
        );
        shell
            .handle_rpc(
                "page.write",
                json!({ "pageId": "Notatka.md", "content": "Żółta notatka\n" }),
            )
            .unwrap();
    }

    #[test]
    fn a_thread_a_sync_writes_through_the_vault_is_followed_after_the_request() {
        let fs = MemFs::new();
        fs.mkdir_p(VAULT);
        assert!(fs.write_file(&format!("{VAULT}/Notatka.md"), "Notatka\n".as_bytes(), None));
        let mut shell = shell_over(&fs);
        assert!(listed(&mut shell).is_empty());
        shell.drain_events();

        write_through_vault(
            &mut shell,
            &thread("Wątek z telefonu — ąćęłńóśźż", &["Cześć, żółwiu"]),
            ChangeSource::Sync,
        );
        assert_eq!(statuses(&mut shell), vec!["wątek-z-telefonu".to_string()]);
        let threads = listed(&mut shell);
        assert_eq!(threads.len(), 1, "{threads:?}");
        assert_eq!(threads[0].title, "Wątek z telefonu — ąćęłńóśźż");

        // The next revision the sync brings shows too.
        write_through_vault(
            &mut shell,
            &thread(
                "Wątek z telefonu — ąćęłńóśźż",
                &["Cześć, żółwiu", "Gęślą jaźń"],
            ),
            ChangeSource::External,
        );
        assert_eq!(statuses(&mut shell), vec!["wątek-z-telefonu".to_string()]);
        let threads = listed(&mut shell);
        assert_eq!(threads[0].messages.len(), 2);
        assert_eq!(threads[0].messages[1].text, "Gęślą jaźń");

        // A request that changes no thread tells nothing about threads.
        shell
            .handle_rpc(
                "page.write",
                json!({ "pageId": "Notatka.md", "content": "Inna treść\n" }),
            )
            .unwrap();
        assert!(statuses(&mut shell).is_empty());
    }
}
