//! AI-powered thread title regeneration (`src/app/shell/chattitles.cpp`).
//!
//! Uses `brulion-codeai` (`title_context`, `thread_title`, `read_title`) to ask the configured
//! AI model for a concise updated title from a conversation's messages and current name, then
//! renames the page when a distinct valid title is returned. One request per conversation at a
//! time; closing the notebook cancels all pending requests.

use std::collections::HashMap;

use brulion_ai::Reply as AiReply;
use brulion_chat::parse as parse_chat;
use brulion_codeai::{read_title, thread_title, title_context};
use brulion_tr::tr;
use brulion_util::unicode::to_lower;

use crate::host::{AiCompletionHost, ChatHost, NotebookHost};

/// Outcome of a title regeneration request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TitleOutcome {
    /// Conversation was renamed to `new_path`.
    Renamed { new_path: String },
    /// AI kept the existing title (or the sanitized name resolved to the same path).
    Unchanged,
    /// Request or rename failed with a localized explanation.
    Failed(String),
}

/// Result returned by the rename callback passed to [`TitleRegenerator::on_reply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenameOutcome {
    /// Conversation was renamed to the new path.
    Renamed(String),
    /// Sanitized title resolved to the same path.
    Unchanged,
    /// The conversation no longer exists (renamed, moved, or deleted meanwhile).
    Missing,
    /// Another conversation already has that title.
    Conflict,
}

/// Events emitted by [`TitleRegenerator`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TitleEvent {
    /// In-flight regeneration set changed.
    TitlesChanged,
    /// A title regeneration request completed.
    Regenerated {
        path: String,
        new_path: String,
        status: String,
        error: String,
    },
}

#[derive(Debug, Clone, Copy)]
struct PendingTitle {
    request_id: u64,
    handle: u64,
}

/// Tracks in-flight AI title regeneration requests per conversation.
#[derive(Debug, Default)]
pub struct TitleRegenerator {
    pending: HashMap<String, PendingTitle>,
    by_handle: HashMap<u64, (String, u64)>,
    next_id: u64,
    serial: u64,
    events: Vec<TitleEvent>,
}

impl TitleRegenerator {
    /// Creates a new title regenerator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Monotonic serial bumped whenever in-flight requests change.
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// Drains emitted events in order.
    pub fn take_events(&mut self) -> Vec<TitleEvent> {
        std::mem::take(&mut self.events)
    }

    /// Whether the built-in AI is configured so title regeneration is available.
    pub fn can_regenerate(ai: &dyn AiCompletionHost) -> bool {
        ai.ai_usable()
    }

    /// Whether `path` currently has a title regeneration in flight.
    pub fn regenerating(&self, path: &str) -> bool {
        !path.is_empty() && self.pending.contains_key(&to_lower(path))
    }

    /// Extracts the bounded conversation context sent to [`thread_title`].
    pub fn thread_context(path: &str, host: &dyn NotebookHost) -> String {
        if path.is_empty() {
            return String::new();
        }
        match host.read(path) {
            Some(content) => title_context(&parse_chat(&content)),
            None => String::new(),
        }
    }

    /// Starts an AI title regeneration for `path`.
    ///
    /// Returns `Some(handle)` if started, or `None` if AI is unavailable, the conversation has no
    /// text context, or a request for `path` is already running.
    pub fn regenerate(
        &mut self,
        path: &str,
        current_name: &str,
        project_name: &str,
        host: &mut dyn ChatHost,
    ) -> Option<u64> {
        let key = to_lower(path);
        if path.is_empty() || !host.ai_usable() || self.pending.contains_key(&key) {
            return None;
        }
        let context = Self::thread_context(path, host);
        if context.is_empty() {
            return None;
        }
        let request = thread_title(current_name, project_name, &context);
        let handle = host.ai_send(request).ok()?;
        self.next_id += 1;
        let request_id = self.next_id;
        self.pending
            .insert(key, PendingTitle { request_id, handle });
        self.by_handle.insert(handle, (path.to_owned(), request_id));
        self.serial = self.serial.wrapping_add(1);
        self.events.push(TitleEvent::TitlesChanged);
        Some(handle)
    }

    /// Delivers the AI reply for an in-flight handle.
    ///
    /// `apply(path, new_title)` checks existence and performs the rename, returning a
    /// [`RenameOutcome`].
    pub fn on_reply(
        &mut self,
        handle: u64,
        reply: &AiReply,
        mut apply: impl FnMut(&str, &str) -> RenameOutcome,
    ) -> Option<(String, TitleOutcome)> {
        let (path, request_id) = self.by_handle.remove(&handle)?;
        let key = to_lower(&path);
        if !self
            .pending
            .get(&key)
            .is_some_and(|p| p.request_id == request_id)
        {
            return None;
        }
        self.pending.remove(&key);
        self.serial = self.serial.wrapping_add(1);
        self.events.push(TitleEvent::TitlesChanged);

        let fail = |events: &mut Vec<TitleEvent>, path: &str, why: String| {
            events.push(TitleEvent::Regenerated {
                path: path.to_owned(),
                new_path: path.to_owned(),
                status: "failed".to_owned(),
                error: why.clone(),
            });
            Some((path.to_owned(), TitleOutcome::Failed(why)))
        };

        if !reply.ok {
            return fail(&mut self.events, &path, reply.error.clone());
        }
        let title = read_title(&reply.text);
        if title.is_empty() {
            return fail(
                &mut self.events,
                &path,
                tr!(
                    "brulion::shell::WorkspaceChats",
                    "The AI gave no title: try again."
                ),
            );
        }
        match apply(&path, &title) {
            RenameOutcome::Missing => fail(
                &mut self.events,
                &path,
                tr!(
                    "brulion::shell::WorkspaceChats",
                    "The thread was renamed or moved meanwhile."
                ),
            ),
            RenameOutcome::Conflict => fail(
                &mut self.events,
                &path,
                tr!(
                    "brulion::shell::WorkspaceChats",
                    "Another conversation is named “%1” already.",
                    title
                ),
            ),
            RenameOutcome::Unchanged => {
                self.events.push(TitleEvent::Regenerated {
                    path: path.clone(),
                    new_path: path.clone(),
                    status: "unchanged".to_owned(),
                    error: String::new(),
                });
                Some((path, TitleOutcome::Unchanged))
            }
            RenameOutcome::Renamed(new_path) => {
                self.events.push(TitleEvent::Regenerated {
                    path: path.clone(),
                    new_path: new_path.clone(),
                    status: "renamed".to_owned(),
                    error: String::new(),
                });
                Some((path, TitleOutcome::Renamed { new_path }))
            }
        }
    }

    /// Cancels every pending title request (e.g. when the notebook is closed).
    pub fn stop_all(&mut self, ai: &mut dyn AiCompletionHost) {
        if self.pending.is_empty() {
            return;
        }
        let old = std::mem::take(&mut self.pending);
        self.by_handle.clear();
        for item in old.into_values() {
            ai.ai_cancel(item.handle);
        }
        self.serial = self.serial.wrapping_add(1);
        self.events.push(TitleEvent::TitlesChanged);
    }

    /// Whether `handle` belongs to an active title regeneration request.
    pub fn owns_handle(&self, handle: u64) -> bool {
        self.by_handle.contains_key(&handle)
    }
}
