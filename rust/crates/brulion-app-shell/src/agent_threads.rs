//! Agents' threads (`.brulion/chats/*.json`) changed in two places at once: here, in memory, and
//! on disk — a sync brought another device's revision of the same thread. The two are combined
//! against the revision this app last read or wrote (its [`ThreadBase`]), so neither side's
//! change is lost:
//!
//! * a message only one side has is kept (messages are only ever added to a thread or changed,
//!   never removed), in the order its own side has it;
//! * a message both sides have, or a field of the thread (title, state …), takes the side that
//!   changed it since the base; when both did, or no base is known, the more recently updated
//!   side.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use brulion_util::paths;
use brulion_vault::config::is_chat_thread_path;
use brulion_vault::{ChangeSource, VaultEvent};

use crate::protocol::{AgentMessage, AgentMode, AgentThread, AgentThreadState};

/// The largest thread file read (the same limit as loading the threads).
pub(crate) const THREAD_FILE_LIMIT: u64 = 8 * 1024 * 1024;

/// What a thread was when this app last read it from, or wrote it to, its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ThreadBase {
    title: String,
    project: String,
    branch: Option<String>,
    model: String,
    mode: AgentMode,
    state: AgentThreadState,
    unread: Option<bool>,
    branch_label: Option<String>,
    /// Each message's fingerprint by its id.
    messages: HashMap<String, u64>,
}

impl ThreadBase {
    pub(crate) fn of(thread: &AgentThread) -> Self {
        Self {
            title: thread.title.clone(),
            project: thread.project.clone(),
            branch: thread.branch.clone(),
            model: thread.model.clone(),
            mode: thread.mode,
            state: thread.state,
            unread: thread.unread,
            branch_label: thread.branch_label.clone(),
            messages: thread
                .messages
                .iter()
                .map(|m| (m.id.clone(), fingerprint(m)))
                .collect(),
        }
    }
}

/// A thread's file in `.brulion/chats/` and what it held when this app last read or wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ThreadFile {
    /// The file's name in the folder.
    pub name: String,
    pub base: ThreadBase,
}

fn fingerprint(message: &AgentMessage) -> u64 {
    let mut hasher = DefaultHasher::new();
    serde_json::to_vec(message)
        .unwrap_or_default()
        .hash(&mut hasher);
    hasher.finish()
}

/// `ours` combined with `theirs`, two revisions of one thread, against `base` (what both started
/// from, when known). The result's message order is `ours`', with every message only `theirs`
/// has placed right after the message it follows there.
pub(crate) fn merge_thread(
    ours: &AgentThread,
    theirs: &AgentThread,
    base: Option<&ThreadBase>,
) -> AgentThread {
    let theirs_newer = theirs.updated_at_ms > ours.updated_at_ms;
    // A field takes `theirs` when only they changed it since the base.
    fn pick<T: Clone + PartialEq>(ours: &T, theirs: &T, base: Option<&T>, theirs_newer: bool) -> T {
        let take_theirs = match base {
            Some(base) if ours == base => true,
            Some(base) if theirs == base => false,
            _ => theirs_newer,
        };
        if take_theirs {
            theirs.clone()
        } else {
            ours.clone()
        }
    }

    let mut merged = ours.clone();
    merged.title = pick(
        &ours.title,
        &theirs.title,
        base.map(|b| &b.title),
        theirs_newer,
    );
    merged.project = pick(
        &ours.project,
        &theirs.project,
        base.map(|b| &b.project),
        theirs_newer,
    );
    merged.branch = pick(
        &ours.branch,
        &theirs.branch,
        base.map(|b| &b.branch),
        theirs_newer,
    );
    merged.model = pick(
        &ours.model,
        &theirs.model,
        base.map(|b| &b.model),
        theirs_newer,
    );
    merged.mode = pick(
        &ours.mode,
        &theirs.mode,
        base.map(|b| &b.mode),
        theirs_newer,
    );
    merged.state = pick(
        &ours.state,
        &theirs.state,
        base.map(|b| &b.state),
        theirs_newer,
    );
    merged.unread = pick(
        &ours.unread,
        &theirs.unread,
        base.map(|b| &b.unread),
        theirs_newer,
    );
    merged.branch_label = pick(
        &ours.branch_label,
        &theirs.branch_label,
        base.map(|b| &b.branch_label),
        theirs_newer,
    );
    merged.parent_thread_id = ours
        .parent_thread_id
        .clone()
        .or_else(|| theirs.parent_thread_id.clone());
    merged.fork_from_message_id = ours
        .fork_from_message_id
        .clone()
        .or_else(|| theirs.fork_from_message_id.clone());
    merged.changed_files_count = ours.changed_files_count.max(theirs.changed_files_count);
    if theirs_newer {
        merged.updated_at_ms = theirs.updated_at_ms;
        merged.updated_ago = theirs.updated_ago.clone();
    }
    merged.messages = merge_messages(ours, theirs, base, theirs_newer);
    merged
}

fn merge_messages(
    ours: &AgentThread,
    theirs: &AgentThread,
    base: Option<&ThreadBase>,
    theirs_newer: bool,
) -> Vec<AgentMessage> {
    let mut merged: Vec<AgentMessage> = ours.messages.clone();
    let mut placed: HashSet<String> = merged.iter().map(|m| m.id.clone()).collect();
    // Where the next message only `theirs` has goes: right after the last of theirs placed.
    let mut next = 0;
    for message in &theirs.messages {
        if placed.contains(&message.id) {
            let Some(pos) = merged.iter().position(|m| m.id == message.id) else {
                continue;
            };
            if merged[pos] != *message {
                let base_print = base.and_then(|b| b.messages.get(&message.id));
                let take_theirs = match base_print {
                    Some(print) if fingerprint(&merged[pos]) == *print => true,
                    Some(print) if fingerprint(message) == *print => false,
                    _ => theirs_newer,
                };
                if take_theirs {
                    merged[pos] = message.clone();
                }
            }
            next = pos + 1;
        } else {
            merged.insert(next, message.clone());
            placed.insert(message.id.clone());
            next += 1;
        }
    }
    merged
}

/// `path` (vault-relative) is an agents' thread: a file in `.brulion/chats/`, or an old `AI/`
/// conversation (docs/SYNTAX.md §14).
fn is_thread_path(path: &str) -> bool {
    !path.is_empty()
        && (is_chat_thread_path(path)
            || (paths::is_markdown(path) && brulion_chat::in_folder(path)))
}

/// The vault reports that a sync or another program changed an agents' thread.
pub(crate) fn events_change_threads(events: &[VaultEvent]) -> bool {
    events.iter().any(|event| match event {
        VaultEvent::Changed { changes, .. } => changes.iter().any(|change| {
            matches!(change.source, ChangeSource::Sync | ChangeSource::External)
                && (is_thread_path(&change.path) || is_thread_path(&change.old_path))
        }),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::AgentMessageRole;
    use brulion_vault::{ChangeType, VaultChange};

    fn message(id: &str, text: &str) -> AgentMessage {
        AgentMessage {
            id: id.to_string(),
            role: AgentMessageRole::User,
            text: text.to_string(),
            timestamp: "12:00".to_string(),
            thinking: None,
            work_log: None,
            plan: None,
            approval: None,
            changed_files: None,
            proposed_changes: None,
            question: None,
            drawings: None,
        }
    }

    fn thread(title: &str, updated_at_ms: i64, messages: &[(&str, &str)]) -> AgentThread {
        AgentThread {
            id: "wątek-1".to_string(),
            title: title.to_string(),
            project: "Notatki".to_string(),
            branch: None,
            model: "Brulion AI".to_string(),
            mode: AgentMode::Notes,
            state: AgentThreadState::Idle,
            updated_ago: format!("{updated_at_ms}"),
            unread: None,
            changed_files_count: 0,
            messages: messages
                .iter()
                .map(|(id, text)| message(id, text))
                .collect(),
            parent_thread_id: None,
            fork_from_message_id: None,
            branch_label: None,
            updated_at_ms,
        }
    }

    fn ids(thread: &AgentThread) -> Vec<&str> {
        thread.messages.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn messages_of_both_sides_are_kept_in_order() {
        let base = thread("Żółw", 1, &[("a", "Cześć")]);
        let ours = thread("Żółw", 3, &[("a", "Cześć"), ("o1", "tu"), ("o2", "tu 2")]);
        let theirs = thread("Żółw", 2, &[("t0", "przed"), ("a", "Cześć"), ("t1", "tam")]);
        let merged = merge_thread(&ours, &theirs, Some(&ThreadBase::of(&base)));
        assert_eq!(ids(&merged), vec!["t0", "a", "t1", "o1", "o2"]);
        assert_eq!(merged.updated_at_ms, 3);
    }

    #[test]
    fn a_side_that_changed_a_field_or_message_since_the_base_wins() {
        let base = thread("Żółw", 1, &[("a", "Cześć")]);
        let ours = thread("Żółw", 5, &[("a", "Cześć"), ("o", "nowa")]);
        let mut theirs = thread("Ślimak — ąę", 2, &[("a", "Cześć, poprawione")]);
        theirs.state = AgentThreadState::Waiting;
        let merged = merge_thread(&ours, &theirs, Some(&ThreadBase::of(&base)));
        assert_eq!(merged.title, "Ślimak — ąę", "only theirs renamed it");
        assert_eq!(merged.state, AgentThreadState::Waiting);
        assert_eq!(merged.messages[0].text, "Cześć, poprawione");
        assert_eq!(ids(&merged), vec!["a", "o"]);

        // Ours changed what theirs did not: ours stays though theirs is newer.
        let ours = thread("Mój tytuł", 2, &[("a", "Moja poprawka")]);
        let theirs = thread("Żółw", 9, &[("a", "Cześć"), ("t", "tam")]);
        let merged = merge_thread(&ours, &theirs, Some(&ThreadBase::of(&base)));
        assert_eq!(merged.title, "Mój tytuł");
        assert_eq!(merged.messages[0].text, "Moja poprawka");
        assert_eq!(ids(&merged), vec!["a", "t"]);
        assert_eq!(merged.updated_at_ms, 9);
        assert_eq!(merged.updated_ago, "9");
    }

    #[test]
    fn without_a_base_or_when_both_changed_the_newer_side_wins() {
        let ours = thread("Nasz", 2, &[("a", "nasza")]);
        let theirs = thread("Ich", 3, &[("a", "ich")]);
        let merged = merge_thread(&ours, &theirs, None);
        assert_eq!(merged.title, "Ich");
        assert_eq!(merged.messages[0].text, "ich");

        let base = thread("Bazowy", 1, &[("a", "bazowa")]);
        let merged = merge_thread(&theirs, &ours, Some(&ThreadBase::of(&base)));
        assert_eq!(merged.title, "Ich", "both renamed: the newer one");
        assert_eq!(merged.messages[0].text, "ich");
    }

    #[test]
    fn merging_an_older_copy_of_itself_changes_nothing() {
        let base = thread("Żółw", 1, &[("a", "Cześć")]);
        let mut ours = thread("Żółw", 4, &[("a", "Cześć"), ("b", "dalej")]);
        ours.changed_files_count = 2;
        assert_eq!(
            merge_thread(&ours, &base, Some(&ThreadBase::of(&base))),
            ours
        );
        assert_eq!(merge_thread(&ours, &base, None), ours);
    }

    #[test]
    fn only_synced_or_external_changes_of_threads_count() {
        let changed = |path: &str, source| VaultEvent::Changed {
            changes: vec![VaultChange::new(ChangeType::Modified, path, source)],
            ticket: 0,
        };
        assert!(events_change_threads(&[changed(
            ".brulion/chats/wątek-1.json",
            ChangeSource::Sync
        )]));
        assert!(events_change_threads(&[changed(
            ".brulion/chats/x.json",
            ChangeSource::External
        )]));
        assert!(events_change_threads(&[changed(
            "AI/2026-12-07 Żółw.md",
            ChangeSource::Sync
        )]));
        assert!(events_change_threads(&[VaultEvent::Changed {
            changes: vec![VaultChange::renamed(
                "Archiwum/x.json",
                ".brulion/chats/x.json",
                ChangeSource::Sync,
            )],
            ticket: 0,
        }]));
        assert!(!events_change_threads(&[changed(
            ".brulion/chats/x.json",
            ChangeSource::User
        )]));
        assert!(!events_change_threads(&[changed(
            "Notatki/żółw.md",
            ChangeSource::Sync
        )]));
        assert!(!events_change_threads(&[VaultEvent::ConfigChanged]));
    }
}
